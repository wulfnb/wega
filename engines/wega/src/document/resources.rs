//! Authorized resource requests and document-thread application. No local fetcher.
use super::*;
use ::selectors::context::QuirksMode;
use style::{
    media_queries::MediaList,
    shared_lock::Locked,
    stylesheets::{
        AllowImportRules, ImportRule, Origin, Stylesheet, StylesheetLoader as Loader, UrlExtraData,
        import_rule::{ImportLayer, ImportSheet, ImportSupportsCondition},
    },
    values::{CssUrl, SourceLocation},
};
use wega_image::{RasterImageData, SvgImageData};
use wega_network::document::net::{Bytes, NetHandler, Request};

#[derive(Clone)]
pub(super) enum Image {
    Raster(RasterImageData),
    Svg(SvgImageData),
}
pub(super) enum Message {
    Sheet {
        key: NodeKey,
        requested: Url,
        sheet: DocumentStyleSheet,
        /// The fetched text, which the native style engine parses itself.
        source: String,
    },
    /// An `@import`ed sheet's text, by its requested URL, with its final URL.
    Import {
        requested: Url,
        final_url: Url,
        text: String,
    },
    Image(Url, Image),
    Font(Bytes, FontOverrides),
}
struct Handler<F>(F);
impl<F: FnOnce(String, Bytes) + Send + Sync + 'static> NetHandler for Handler<F> {
    fn bytes(self: Box<Self>, url: String, bytes: Bytes) {
        (self.0)(url, bytes);
    }
}
fn request(url: Url, signal: Option<&AbortSignal>, destination: &'static str) -> Request {
    let mut request = Request::get(url);
    request.signal = signal.cloned();
    request
        .headers
        .insert("sec-fetch-dest", destination.parse().unwrap());
    request
}
#[derive(Clone)]
pub(super) struct StylesheetLoader {
    tx: mpsc::Sender<Message>,
    doc_id: usize,
    signal: Option<AbortSignal>,
}
/// Stylo's sheets keep `@import` rules for the CSSOM only: the document fetches imported
/// sheets itself (`import_pieces`).
impl Loader for StylesheetLoader {
    fn request_stylesheet(
        &self,
        url: CssUrl,
        location: SourceLocation,
        lock: &SharedRwLock,
        _: StyleArc<Locked<MediaList>>,
        supports: Option<ImportSupportsCondition>,
        layer: ImportLayer,
    ) -> StyleArc<Locked<ImportRule>> {
        StyleArc::new(lock.wrap(ImportRule {
            url,
            stylesheet: ImportSheet::new_pending(),
            supports,
            layer,
            source_location: location,
        }))
    }
}
pub(super) struct CssReporter;
impl style::error_reporting::ParseErrorReporter for CssReporter {
    fn report_error(
        &self,
        url: &UrlExtraData,
        location: cssparser::SourceLocation,
        error: style::error_reporting::ContextualParseError,
    ) {
        let message = error.to_string();
        let event = serde_json::json!({"category":"css","severity":"warning","message":message.chars().take(16384).collect::<String>(),"url":url.as_str().chars().take(8192).collect::<String>(),"line":location.line as u64+1,"column":location.column,"truncated":message.chars().count()>16384});
        eprintln!("WEGA_DIAGNOSTIC\t{event}");
    }
}
impl WegaDocument {
    pub(super) fn loader(&self) -> StylesheetLoader {
        StylesheetLoader {
            tx: self.tx.clone(),
            doc_id: self.root().as_u64() as usize,
            signal: self.signal.clone(),
        }
    }
    /// A stylesheet's pieces for the native cascade: each imported sheet it applies
    /// (depth first, as `(text, base URL, media lists)`), requesting those not fetched yet.
    pub(super) fn import_pieces(
        &self,
        text: &str,
        base: &Url,
        depth: usize,
        media: &[String],
        out: &mut Vec<(String, Url, Vec<String>)>,
    ) {
        let imports = wega_css_cssom::StyleSheet::imports(text, &self.native_context());
        self.import_rule_pieces(&imports, base, depth, media, out);
    }
    /// [`Self::import_pieces`] for a sheet's parsed rules (only its `@import` rules count).
    pub(super) fn import_rule_pieces(
        &self,
        rules: &[wega_css_cssom::CssRule],
        base: &Url,
        depth: usize,
        media: &[String],
        out: &mut Vec<(String, Url, Vec<String>)>,
    ) {
        if depth >= 8 {
            return;
        }
        for import in rules {
            let wega_css_cssom::CssRule::Import {
                url,
                layer,
                supports,
                media: import_media,
            } = import
            else {
                continue;
            };
            // ponytail: layered imports are skipped, as before; cascade layers for imported
            // sheets need the native cascade to take a layer per sheet.
            if *layer != wega_css_cssom::ImportLayer::None
                || supports
                    .as_ref()
                    .is_some_and(|c| !c.eval(&super::inline::Supports(self)))
            {
                continue;
            }
            let Ok(url) = base.join(url) else { continue };
            let loaded = self.imports.borrow().get(&url).cloned();
            match loaded {
                Some(Some((final_url, child))) => {
                    let mut media = media.to_vec();
                    media.extend((!import_media.is_empty()).then(|| import_media.clone()));
                    self.import_pieces(&child, &final_url, depth + 1, &media, out);
                    out.push((child, final_url, media));
                }
                Some(None) => {}
                None => self.fetch_import(url),
            }
        }
    }
    fn fetch_import(&self, requested: Url) {
        self.imports.borrow_mut().insert(requested.clone(), None);
        let Some(net) = &self.net else { return };
        let loader = self.loader();
        net.fetch(
            loader.doc_id,
            request(requested.clone(), self.signal.as_ref(), "style"),
            Box::new(Handler(move |final_url: String, bytes: Bytes| {
                if loader.signal.as_ref().is_some_and(AbortSignal::aborted) {
                    return;
                }
                let Ok(text) = String::from_utf8(bytes.to_vec()) else {
                    return;
                };
                let final_url = Url::parse(&final_url).unwrap_or_else(|_| requested.clone());
                // ponytail: Stylo parses the sheet only to report its CSS errors, as it does
                // for every other sheet; native diagnostics replace this with Stylo.
                let lock = SharedRwLock::new();
                Stylesheet::from_str(
                    &text,
                    final_url.clone().into(),
                    Origin::Author,
                    StyleArc::new(lock.wrap(MediaList::empty())),
                    lock,
                    None,
                    Some(&CssReporter),
                    QuirksMode::NoQuirks,
                    AllowImportRules::Yes,
                );
                let _ = loader.tx.send(Message::Import {
                    requested,
                    final_url,
                    text,
                });
            })),
        );
    }
    /// Request the imported sheets of every stylesheet that are not fetched yet.
    pub(super) fn request_imports(&self) {
        for key in self.stylesheet_owner_nodes() {
            let (Some(text), Some(url)) =
                (self.native_stylesheet_text(key), self.stylesheet_url(key))
            else {
                continue;
            };
            self.import_pieces(&text, &url, 0, &[], &mut Vec::new());
        }
    }
    pub(super) fn refresh_style(&mut self, key: NodeKey) {
        if !self
            .node(key)
            .and_then(NodeView::element_name)
            .is_some_and(|n| n.local == "style")
        {
            return;
        }
        let source = wega_dom::content::text_content(self, key).unwrap_or_default();
        if self
            .inline_sources
            .get(&key)
            .is_some_and(|(old, generation)| {
                *old == source && *generation == self.stylesheet_generation
            })
        {
            return;
        }
        let sheet = Stylesheet::from_str(
            &source,
            self.url().clone().into(),
            Origin::Author,
            StyleArc::new(self.guard.wrap(MediaList::empty())),
            self.guard.clone(),
            Some(&self.loader()),
            Some(&CssReporter),
            QuirksMode::NoQuirks,
            AllowImportRules::Yes,
        );
        self.nodes_to_stylesheet
            .insert(key, DocumentStyleSheet(StyleArc::new(sheet)));
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        self.record_native_source(key, source.clone());
        self.inline_sources
            .insert(key, (source, self.stylesheet_generation));
    }
    pub(super) fn discover_resources(&mut self, key: NodeKey) {
        let Some(node) = self.node(key) else { return };
        let Some(name) = node.element_name() else {
            return;
        };
        let style = node.attr("style").map(|s| s.to_owned());
        if name.local == "link"
            && node.attr("rel").is_some_and(|r| {
                r.split_ascii_whitespace()
                    .any(|r| r.eq_ignore_ascii_case("stylesheet"))
            })
        {
            let Some(requested) = node.attr("href").and_then(|v| self.url().join(v).ok()) else {
                return;
            };
            if self
                .stylesheet_requests
                .get(&key)
                .is_some_and(|u| u == requested.as_str())
            {
                return;
            }
            self.nodes_to_stylesheet.remove(&key);
            self.native_trees.remove(&key);
            self.stylesheet_requests.insert(key, requested.to_string());
            if let Some(net) = &self.net {
                let loader = self.loader();
                let lock = self.guard.clone();
                let requested_copy = requested.clone();
                net.fetch(
                    loader.doc_id,
                    request(requested, self.signal.as_ref(), "style"),
                    Box::new(Handler(move |final_url: String, bytes: Bytes| {
                        if loader.signal.as_ref().is_some_and(AbortSignal::aborted) {
                            return;
                        }
                        let Ok(css) = std::str::from_utf8(&bytes) else {
                            return;
                        };
                        let base =
                            Url::parse(&final_url).unwrap_or_else(|_| requested_copy.clone());
                        let sheet = Stylesheet::from_str(
                            css,
                            base.into(),
                            Origin::Author,
                            StyleArc::new(lock.wrap(MediaList::empty())),
                            lock.clone(),
                            Some(&loader),
                            Some(&CssReporter),
                            QuirksMode::NoQuirks,
                            AllowImportRules::Yes,
                        );
                        let _ = loader.tx.send(Message::Sheet {
                            key,
                            requested: requested_copy,
                            sheet: DocumentStyleSheet(StyleArc::new(sheet)),
                            source: css.to_owned(),
                        });
                    })),
                );
            }
        } else if name.local == "img" {
            if let Some(url) = node.attr("src").and_then(|v| self.url().join(v).ok()) {
                self.image_users.insert(key, url.clone());
                self.image(url);
            }
        }
        if let Some(style) = style {
            let _ = self.parse_style_attr_block(&style);
        }
    }
    fn image(&mut self, url: Url) -> Option<Image> {
        if let Some(image) = self.images.get(&url) {
            return image.clone();
        }
        self.images.insert(url.clone(), None);
        if let Some(net) = &self.net {
            let tx = self.tx.clone();
            let signal = self.signal.clone();
            let requested = url.clone();
            let svg_fonts = self.svg_fonts.clone();
            net.fetch(
                self.root().as_u64() as usize,
                request(url, self.signal.as_ref(), "image"),
                Box::new(Handler(move |_: String, bytes: Bytes| {
                    if signal.as_ref().is_some_and(AbortSignal::aborted) {
                        return;
                    }
                    use wega_image::{RasterDecodeError, decode_raster};
                    let image = match decode_raster(&bytes) {
                        Ok(image) => Image::Raster(RasterImageData::new(
                            image.width,
                            image.height,
                            image.data,
                        )),
                        Err(RasterDecodeError::Rejected(_)) => return,
                        Err(RasterDecodeError::Format(_)) => {
                            let Ok(image) = SvgImageData::from_data(
                                &bytes,
                                &usvg::Options {
                                    fontdb: svg_fonts,
                                    ..Default::default()
                                },
                            ) else {
                                return;
                            };
                            Image::Svg(image)
                        }
                    };
                    let _ = tx.send(Message::Image(requested, image));
                })),
            );
        }
        None
    }
    pub fn release_image_cache(&mut self) {
        self.image_users.retain(|key, url| {
            self.tree
                .node(*key)
                .and_then(|n| n.attr("src"))
                .and_then(|v| self.tree.base_url().join(v).ok())
                .as_ref()
                == Some(url)
        });
        self.background_users
            .retain(|key, _| self.tree.node(*key).is_some());
        let used: HashSet<_> = self
            .image_users
            .values()
            .chain(self.background_users.values())
            .collect();
        self.images
            .retain(|url, image| image.is_none() || used.contains(url));
    }
    pub fn handle_messages(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            if self.signal.as_ref().is_some_and(AbortSignal::aborted) {
                continue;
            }
            self.resource_generation = self.resource_generation.wrapping_add(1);
            match message {
                Message::Sheet {
                    key,
                    requested,
                    sheet,
                    source,
                } => {
                    if self
                        .node(key)
                        .and_then(|n| n.attr("href"))
                        .and_then(|v| self.url().join(v).ok())
                        .as_ref()
                        != Some(&requested)
                    {
                        continue;
                    }
                    self.nodes_to_stylesheet.insert(key, sheet);
                    self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
                    self.record_native_source(key, source);
                }
                Message::Import {
                    requested,
                    final_url,
                    text,
                } => {
                    self.imports
                        .borrow_mut()
                        .insert(requested, Some((final_url, text)));
                    self.request_imports();
                }
                Message::Image(url, image) => {
                    self.images.insert(url, Some(image));
                }
                Message::Font(bytes, info) => {
                    let mut fonts = self
                        .fonts
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let override_info = parley::fontique::FontInfoOverride {
                        family_name: info.family_name.as_deref(),
                        weight: info.weight.map(parley::fontique::FontWeight::new),
                        style: info.style,
                        ..Default::default()
                    };
                    fonts.collection.register_fonts(
                        parley::fontique::Blob::new(Arc::new(bytes)),
                        Some(override_info),
                    );
                }
            }
        }
    }
    pub(super) fn attach_images(&mut self, b: &mut LayoutBox) {
        fn set(b: &mut LayoutBox, image: Image, background: bool) {
            match image {
                Image::Raster(image) => {
                    let image = peniko::ImageData {
                        data: image.data,
                        format: peniko::ImageFormat::Rgba8,
                        alpha_type: peniko::ImageAlphaType::Alpha,
                        width: image.width,
                        height: image.height,
                    };
                    if background {
                        b.background_image = Some(image);
                    } else {
                        b.image = Some(image);
                    }
                }
                Image::Svg(image) => {
                    let image = wega_image::SvgGraphic::from_decoded(
                        image.tree,
                        image.intrinsic_dimensions.view_box,
                        image.intrinsic_dimensions.preserve_aspect_ratio,
                        image.intrinsic_dimensions.degenerate_view_box,
                    );
                    if background {
                        b.background_svg = Some(image);
                    } else {
                        b.svg = Some(image);
                    }
                }
            }
        }
        if let Some(key) = b.node {
            if self
                .node(key)
                .and_then(NodeView::element_name)
                .is_some_and(|n| n.local == "svg")
            {
                b.svg = wega_image::svg_source(self, key).and_then(|s| {
                    wega_image::decode_svg_with_options(
                        s.as_bytes(),
                        &usvg::Options {
                            fontdb: self.svg_fonts.clone(),
                            ..Default::default()
                        },
                    )
                });
            }
            if let Some(url) = self
                .node(key)
                .and_then(|n| n.attr("src"))
                .and_then(|v| self.url().join(v).ok())
                && let Some(image) = self.image(url)
            {
                set(b, image, false);
            }
        }
        if let Some(url) = b
            .style
            .background_image
            .as_ref()
            .and_then(|v| self.url().join(v).ok())
        {
            if let Some(key) = b.node {
                self.background_users.insert(key, url.clone());
            }
            if let Some(image) = self.image(url) {
                set(b, image, true);
            }
        }
        for child in &mut b.children {
            self.attach_images(child);
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct FontOverrides {
    family_name: Option<String>,
    weight: Option<f32>,
    style: Option<parley::fontique::FontStyle>,
}
impl WegaDocument {
    /// Download an `@font-face`'s first source in a supported format, once per URL, and
    /// register it with the font context under the rule's family, weight and style.
    pub(super) fn fetch_font(&self, face: &wega_css_parser::FontFaceRule, base: &Url) {
        use parley::fontique::FontStyle;
        #[derive(Clone, Copy, PartialEq)]
        enum Format {
            None,
            Woff,
            Woff2,
            Other,
        }
        let Some(net) = &self.net else { return };
        if face.font_family.is_empty() {
            return;
        }
        let format_of = |name: &str| match name.to_ascii_lowercase().as_str() {
            "woff2" => Some(Format::Woff2),
            "woff" => Some(Format::Woff),
            "truetype" | "ttf" | "opentype" | "otf" | "collection" => Some(Format::Other),
            "svg" | "embedded-opentype" | "eot" => None,
            _ => Some(Format::None),
        };
        let source = face.src.iter().find_map(|source| {
            let mut format = format_of(source.format.as_deref().unwrap_or(""))?;
            if format == Format::None
                && let Some((_, extension)) = source.url.rsplit_once('.')
            {
                format = format_of(extension)?;
            }
            Some((base.join(&source.url).ok()?, format))
        });
        let Some((url, format)) = source else { return };
        if !self.font_requests.borrow_mut().insert(url.clone()) {
            return;
        }
        let style = face.font_style.as_deref().and_then(|style| {
            let mut words = style.split_whitespace();
            let angle =
                |w: Option<&str>| w.and_then(|a| a.strip_suffix("deg")?.parse::<f32>().ok());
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
        });
        let overrides = FontOverrides {
            family_name: Some(face.font_family.clone()),
            weight: face.font_weight.map(f32::from),
            style,
        };
        let loader = self.loader();
        net.fetch(
            loader.doc_id,
            request(url, loader.signal.as_ref(), "font"),
            Box::new(Handler(move |_: String, mut bytes: Bytes| {
                if loader.signal.as_ref().is_some_and(AbortSignal::aborted) {
                    return;
                }
                let format = match (format, bytes.get(..4)) {
                    (Format::None, Some(b"wOFF")) => Format::Woff,
                    (Format::None, Some(b"wOF2")) => Format::Woff2,
                    (Format::None, Some(b"OTTO" | b"\0\x01\0\0" | b"true")) => Format::Other,
                    (format, _) => format,
                };
                let decoded = match format {
                    Format::Woff => wuff::decompress_woff1(&bytes).ok(),
                    Format::Woff2 => wuff::decompress_woff2(&bytes).ok(),
                    Format::None => return,
                    Format::Other => None,
                };
                if let Some(decoded) = decoded {
                    bytes = Bytes::from(decoded);
                }
                let _ = loader.tx.send(Message::Font(bytes, overrides));
            })),
        );
    }
}
