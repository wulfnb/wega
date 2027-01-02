//! Authorized resource requests and document-thread application. No local fetcher.
use super::cssom::{NativeContext, Reporting, Sheet, report_dropped};
use super::*;
use wega_css_cssom::{CssRule, Dropped, DroppedKind, ImportLayer, StyleSheet};
use wega_css_native_values::Native;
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
        sheet: Sheet,
    },
    /// An `@import`ed sheet's text, by its requested URL, with its final URL.
    Import {
        requested: Url,
        final_url: Url,
        text: String,
    },
    Image(Url, Image),
    /// A font file by its requested URL, decoded; empty if it could not be fetched.
    Font(Url, Bytes),
}
pub(super) struct Handler<F>(pub(super) F);
impl<F: FnOnce(String, Bytes) + Send + Sync + 'static> NetHandler for Handler<F> {
    fn bytes(self: Box<Self>, url: String, bytes: Bytes) {
        (self.0)(url, bytes);
    }
}
pub(super) fn request(
    url: Url,
    signal: Option<&AbortSignal>,
    destination: &'static str,
) -> Request {
    let mut request = Request::get(url);
    request.signal = signal.cloned();
    request
        .headers
        .insert("sec-fetch-dest", destination.parse().unwrap());
    request
}
#[derive(Clone)]
pub(super) struct Loader {
    pub(super) tx: mpsc::Sender<Message>,
    pub(super) doc_id: usize,
    pub(super) signal: Option<AbortSignal>,
}
impl WegaDocument {
    pub(super) fn loader(&self) -> Loader {
        Loader {
            tx: self.tx.clone(),
            doc_id: self.root().as_u64() as usize,
            signal: self.signal.clone(),
        }
    }
    /// The imported sheets the parsed `rules` apply, for the cascade (depth first, as
    /// `(text, base URL, media lists)`), requesting those not fetched yet.
    pub(super) fn import_pieces(
        &self,
        rules: &[CssRule],
        base: &Url,
        depth: usize,
        media: &[String],
        out: &mut Vec<(String, Url, Vec<String>)>,
    ) {
        if depth >= 8 {
            return;
        }
        for import in rules {
            let CssRule::Import {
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
            if *layer != ImportLayer::None
                || supports
                    .as_ref()
                    .is_some_and(|c| !c.eval(&super::inline::Supports))
            {
                continue;
            }
            let Ok(url) = base.join(url) else { continue };
            let loaded = self.imports.borrow().get(&url).cloned();
            match loaded {
                Some(Some((final_url, child))) => {
                    let mut media = media.to_vec();
                    media.extend((!import_media.is_empty()).then(|| import_media.clone()));
                    let rules = StyleSheet::imports(&child, &NativeContext);
                    self.import_pieces(&rules, &final_url, depth + 1, &media, out);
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
                // Only to report what the sheet's parsing drops.
                StyleSheet::parse(&text, &Reporting(&final_url));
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
        for sheet in self.sheets.values() {
            self.import_pieces(&sheet.tree.rules, &sheet.url, 0, &[], &mut Vec::new());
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
        self.set_sheet(key, Sheet::parse(&source, self.url().clone()));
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
            self.sheets.remove(&key);
            self.stylesheet_requests.insert(key, requested.to_string());
            if let Some(net) = &self.net {
                let loader = self.loader();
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
                        let _ = loader.tx.send(Message::Sheet {
                            key,
                            requested: requested_copy,
                            sheet: Sheet::parse(css, base),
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
            let url = self.url();
            wega_css_parser::DeclarationBlock::report_dropped(
                &style,
                &Native,
                &mut |css, location| {
                    let kind = DroppedKind::Declaration;
                    report_dropped(
                        url,
                        Dropped {
                            kind,
                            css,
                            location,
                        },
                    );
                },
            );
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
    /// The size of the image at `url`, or `None` until it is decoded. Starts loading it when it
    /// is not known yet, also for an `<img>` outside the document.
    pub fn load_image(&mut self, url: Url) -> Option<(f64, f64)> {
        self.image(url).map(|image| match image {
            Image::Raster(image) => (f64::from(image.width), f64::from(image.height)),
            Image::Svg(image) => {
                let size = image.tree.size();
                (f64::from(size.width()), f64::from(size.height()))
            }
        })
    }
    /// The size of the image at `url` if it is decoded; never loads it.
    pub fn image_size(&mut self, url: &Url) -> Option<(f64, f64)> {
        self.images.get(url)?.as_ref()?;
        self.load_image(url.clone())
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
            .retain(|key, _| self.tree.node(key.originating()).is_some());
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
                    self.set_sheet(key, sheet);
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
                Message::Font(url, bytes) => self.font_arrived(&url, bytes),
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
                b.svg = wega_image::svg_source(self, key).and_then(|(s, elements)| {
                    let mut svg = wega_image::decode_svg_with_options(
                        s.as_bytes(),
                        &usvg::Options {
                            fontdb: self.svg_fonts.clone(),
                            ..Default::default()
                        },
                    )?;
                    svg.locate(&elements);
                    Some(svg)
                });
            }
            if let Some(url) = self
                .node(key)
                // Other elements' `src` is a document, a script or media.
                .filter(|n| {
                    n.element_name()
                        .is_some_and(|e| matches!(e.local, "img" | "input" | "embed"))
                })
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
