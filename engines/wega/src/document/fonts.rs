//! Web fonts: the files of `@font-face` rules and of script's `FontFace` objects.
use super::resources::{Handler, Message, request};
use super::*;
use parley::fontique::{Blob, FontInfoOverride, FontStyle, FontWeight};
use wega_css_parser::FontFaceRule;
use wega_network::document::net::Bytes;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Unknown,
    Woff,
    Woff2,
    Other,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Loading,
    Loaded,
    Failed,
}

pub(super) struct WebFont {
    face: FontFaceRule,
    base: Url,
    /// Made by script, so not one of the document's `@font-face` rules.
    script: bool,
    status: Status,
    /// The next source of `face` to try.
    next: usize,
}

fn format_of(name: &str) -> Option<Format> {
    match name.to_ascii_lowercase().as_str() {
        "woff2" => Some(Format::Woff2),
        "woff" => Some(Format::Woff),
        "truetype" | "ttf" | "opentype" | "otf" | "collection" => Some(Format::Other),
        "svg" | "embedded-opentype" | "eot" => None,
        _ => Some(Format::Unknown),
    }
}

/// The plain font in `bytes`; empty if it is not a font.
fn decode(format: Format, bytes: Bytes) -> Bytes {
    let format = match (format, bytes.get(..4)) {
        (Format::Unknown, Some(b"wOFF")) => Format::Woff,
        (Format::Unknown, Some(b"wOF2")) => Format::Woff2,
        (Format::Unknown, Some(b"OTTO" | b"\0\x01\0\0" | b"true")) => Format::Other,
        (format, _) => format,
    };
    let decoded = match format {
        Format::Woff => wuff::decompress_woff1(&bytes).ok(),
        Format::Woff2 => wuff::decompress_woff2(&bytes).ok(),
        Format::Unknown => return Bytes::new(),
        Format::Other => None,
    };
    decoded.map_or(bytes, Bytes::from)
}

fn style_of(style: &str) -> Option<FontStyle> {
    let mut words = style.split_whitespace();
    let angle = |w: Option<&str>| w.and_then(|a| a.strip_suffix("deg")?.parse::<f32>().ok());
    match words.next()?.to_ascii_lowercase().as_str() {
        "italic" => Some(FontStyle::Italic),
        "normal" => Some(FontStyle::Normal),
        "oblique" => {
            let min = angle(words.next()).unwrap_or(14.0);
            let max = angle(words.next()).unwrap_or(min);
            Some(if min == 0.0 && max == 0.0 {
                FontStyle::Normal
            } else {
                FontStyle::Oblique(Some(min))
            })
        }
        _ => None,
    }
}

fn script_face(family: &str, source: &str, weight: &str, style: &str) -> FontFaceRule {
    let mut face = wega_css_parser::font_face_rule(&format!(
        "font-weight:{weight};font-style:{style};src:{source}"
    ));
    face.font_family = family.to_owned();
    face
}

impl WegaDocument {
    /// Load the font of an `@font-face` rule, once per rule.
    pub(super) fn fetch_font(&self, face: &FontFaceRule, base: &Url) {
        let known = |font: &WebFont| !font.script && font.face == *face && font.base == *base;
        if face.font_family.is_empty() || self.web_fonts.borrow().iter().any(known) {
            return;
        }
        self.start_font(face.clone(), base.clone(), false);
    }

    /// Load a font for script (`FontFace.load()`) and return its number in `web_font_list`.
    pub fn load_web_font(&self, family: &str, source: &str, weight: &str, style: &str) -> usize {
        let face = script_face(family, source, weight, style);
        self.start_font(face, self.tree.base_url().clone(), true)
    }

    /// Like `load_web_font`, from a font file that script already has.
    pub fn add_web_font(&mut self, family: &str, bytes: Bytes, weight: &str, style: &str) -> usize {
        let id = self.web_fonts.borrow().len();
        self.web_fonts.borrow_mut().push(WebFont {
            face: script_face(family, "", weight, style),
            base: self.tree.base_url().clone(),
            script: true,
            status: Status::Loading,
            next: 0,
        });
        self.resource_generation = self.resource_generation.wrapping_add(1);
        self.register_font(id, &decode(Format::Unknown, bytes));
        id
    }

    /// Every web font with its state, for `document.fonts`.
    pub fn web_font_list(&self) -> serde_json::Value {
        let fonts = self.web_fonts.borrow();
        let list = fonts.iter().map(|font| {
            serde_json::json!({
                "family": font.face.font_family,
                "weight": font.face.font_weight,
                "style": font.face.font_style,
                "script": font.script,
                "status": match font.status {
                    Status::Loading => "loading",
                    Status::Loaded => "loaded",
                    Status::Failed => "error",
                },
            })
        });
        list.collect()
    }

    fn start_font(&self, face: FontFaceRule, base: Url, script: bool) -> usize {
        let mut fonts = self.web_fonts.borrow_mut();
        fonts.push(WebFont {
            face,
            base,
            script,
            status: Status::Loading,
            next: 0,
        });
        let id = fonts.len() - 1;
        drop(fonts);
        self.try_next_source(id);
        id
    }

    /// Request the font's next source in a supported format, or give the font up.
    fn try_next_source(&self, id: usize) {
        let mut fonts = self.web_fonts.borrow_mut();
        let font = &mut fonts[id];
        let source = loop {
            let Some(source) = font.face.src.get(font.next) else {
                break None;
            };
            font.next += 1;
            let mut format = format_of(source.format.as_deref().unwrap_or(""));
            if format == Some(Format::Unknown)
                && let Some((_, extension)) = source.url.rsplit_once('.')
            {
                format = format_of(extension);
            }
            if let (Some(format), Ok(url)) = (format, font.base.join(&source.url)) {
                break Some((url, format));
            }
        };
        let (Some((url, format)), Some(net)) = (source, &self.net) else {
            font.status = Status::Failed;
            return;
        };
        font.status = Status::Loading;
        drop(fonts);
        // Rules often share a file: each weight of a variable font names the same one.
        let mut requests = self.font_requests.borrow_mut();
        let waiting = requests.entry(url.clone()).or_default();
        waiting.push(id);
        if waiting.len() > 1 {
            return;
        }
        drop(requests);
        let loader = self.loader();
        net.fetch(
            loader.doc_id,
            request(url.clone(), loader.signal.as_ref(), "font"),
            Box::new(Handler(move |_: String, bytes: Bytes| {
                if loader.signal.as_ref().is_some_and(AbortSignal::aborted) {
                    return;
                }
                let _ = loader.tx.send(Message::Font(url, decode(format, bytes)));
            })),
        );
    }

    pub(super) fn font_arrived(&mut self, url: &Url, bytes: Bytes) {
        let waiting = self.font_requests.borrow_mut().remove(url);
        for id in waiting.unwrap_or_default() {
            if !self.register_font(id, &bytes) {
                self.try_next_source(id);
            }
        }
    }

    /// Give the text layout a font file under its face's family, weight and style.
    fn register_font(&self, id: usize, bytes: &Bytes) -> bool {
        let mut fonts = self.web_fonts.borrow_mut();
        let font = &mut fonts[id];
        let info = FontInfoOverride {
            family_name: Some(&font.face.font_family),
            weight: font.face.font_weight.map(|w| FontWeight::new(w.into())),
            style: font.face.font_style.as_deref().and_then(style_of),
            ..Default::default()
        };
        let added = self
            .fonts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .collection
            .register_fonts(Blob::new(Arc::new(bytes.clone())), Some(info));
        let loaded = added.iter().any(|(_, fonts)| !fonts.is_empty());
        font.status = if loaded {
            wega_layout::text::fonts_changed();
            Status::Loaded
        } else {
            Status::Failed
        };
        loaded
    }
}
