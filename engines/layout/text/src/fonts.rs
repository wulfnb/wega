//! The fonts text is shaped with, and the metrics `line-height: normal` takes from them.
use super::*;

/// Metrics of the first available font of a style at its glyph size, in px.
#[derive(Clone, Copy)]
struct Metrics {
    line_height: f64,
    x_height: f64,
}

/// The used value of `line-height: normal` for the font of `style`, rounded as in Chrome.
pub fn normal_line_height(style: &ComputedStyle) -> f64 {
    let size = style.font_size * style.font_scale;
    let font = (&*style.font_family, style.font_weight, style.font_italic);
    metrics(font, size).map_or(size * 1.25, |m| m.line_height)
}

/// Glyph size over `font-size` under the `font-size-adjust` of `style`.
pub fn font_scale(style: &ComputedStyle) -> f64 {
    let aspect = |font| {
        metrics(font, 1000.0)
            .map(|m| m.x_height / 1000.0)
            .filter(|a| *a > 0.0)
    };
    let own = (&*style.font_family, style.font_weight, style.font_italic);
    let wanted = match &style.font_size_adjust {
        None | Some(FontSizeAdjust::FromOwnFont) => return 1.0,
        Some(FontSizeAdjust::Ratio(ratio)) => Some(*ratio),
        Some(FontSizeAdjust::FromFont(font)) => aspect((&*font.0, font.1, font.2)),
    };
    wanted
        .zip(aspect(own))
        .map_or(1.0, |(wanted, own)| wanted / own)
}

fn metrics(font: (&str, f32, bool), size: f64) -> Option<Metrics> {
    type Key = (String, u32, bool, u64);
    thread_local! {
        static CACHE: RefCell<std::collections::HashMap<Key, Option<Metrics>>> = RefCell::default();
    }
    if FONT_SOURCE.with(|s| s.borrow().is_none()) {
        configure_fonts(None);
    }
    let (family, weight, italic) = font;
    TEXT.with(|cx| {
        let (fonts, layouts) = &mut *cx.borrow_mut();
        // Fonts of the page can arrive under a name that was looked up before.
        let families = fonts.collection.family_names().count() as u64;
        let key = (
            family.to_owned(),
            weight.to_bits(),
            italic,
            size.to_bits() ^ families.rotate_left(48),
        );
        if let Some(found) = CACHE.with(|c| c.borrow().get(&key).copied()) {
            return found;
        }
        let root = TextStyle::<TextBrush> {
            font_family: family_list(family),
            font_size: size as f32,
            font_weight: parley::FontWeight::new(weight),
            font_style: if italic {
                parley::FontStyle::Italic
            } else {
                parley::FontStyle::Normal
            },
            line_height: parley::LineHeight::MetricsRelative(1.0),
            ..Default::default()
        };
        let mut builder = layouts.tree_builder(fonts, 1.0, false, &root);
        builder.push_text("x");
        let (mut shaped, _) = builder.build();
        shaped.break_all_lines(None);
        let found = shaped
            .lines()
            .next()
            .and_then(|line| line.runs().next().map(|run| *run.font_metrics()))
            .map(|m| Metrics {
                line_height: f64::from(
                    m.ascent.round() + m.descent.round() + m.leading.max(0.0).round(),
                ),
                x_height: f64::from(m.x_height.unwrap_or(m.ascent * 0.56)),
            });
        CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if cache.len() > 4096 {
                cache.clear();
            }
            cache.insert(key, found);
        });
        found
    })
}

/// A `font-family` list that ends with the browser's standard font, `serif`. Without it, a
/// list of missing fonts would fall back to whichever font the system lists first.
pub(crate) fn family_list(families: &str) -> parley::FontFamily<'static> {
    parley::FontFamily::Source(format!("{families}, serif").into())
}

/// Construct only the supplied broker fonts; system discovery is used solely
/// when the embedding browser explicitly supplies no broker font source.
pub fn font_context(source: Option<&[Vec<u8>]>) -> FontContext {
    if let Some(bytes) = source {
        use parley::fontique::{Blob, Collection, CollectionOptions, GenericFamily, SourceCache};
        let mut fonts = FontContext {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: SourceCache::new_shared(),
        };
        for (index, font) in bytes.iter().enumerate() {
            let registered = fonts
                .collection
                .register_fonts(Blob::new(std::sync::Arc::new(font.clone()) as _), None);
            let ids: Vec<_> = registered.iter().map(|(id, _)| *id).collect();
            let generic = match index {
                0 => GenericFamily::SansSerif,
                1 => GenericFamily::Serif,
                _ => GenericFamily::Monospace,
            };
            fonts
                .collection
                .append_generic_families(generic, ids.iter().copied());
            if index == 0 {
                fonts
                    .collection
                    .append_generic_families(GenericFamily::SystemUi, ids.iter().copied());
            }
        }
        fonts
    } else {
        let mut fonts = FontContext::new();
        prefer_browser_defaults(&mut fonts);
        fonts
    }
}

/// Put the fonts Chrome uses for `sans-serif` and `serif`, or their metric equivalents, before
/// the generic fonts of the system. Pages are made with these widths in mind.
fn prefer_browser_defaults(fonts: &mut FontContext) {
    use parley::fontique::GenericFamily;
    let defaults = [
        (
            GenericFamily::SansSerif,
            ["Arial", "Liberation Sans", "Arimo"],
        ),
        (
            GenericFamily::Serif,
            ["Times New Roman", "Liberation Serif", "Tinos"],
        ),
    ];
    for (generic, names) in defaults {
        let collection = &mut fonts.collection;
        let found = names
            .into_iter()
            .find_map(|name| collection.family_id(name));
        let Some(preferred) = found else { continue };
        let others: Vec<_> = collection
            .generic_families(generic)
            .filter(|id| *id != preferred)
            .collect();
        let families = std::iter::once(preferred).chain(others);
        collection.set_generic_families(generic, families);
    }
}
