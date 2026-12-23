//! `font-family` lists as the shaper gets them.
//!
//! A generic family stands for every font of the system that fits it, often hundreds, and the
//! shaper copies them all for each span. Its first font is enough for text that font has
//! glyphs for.
use parley::{FontContext, FontFamily, FontFamilyName, fontique};
use std::{cell::RefCell, collections::HashMap};

const GENERICS: [fontique::GenericFamily; 4] = [
    fontique::GenericFamily::SansSerif,
    fontique::GenericFamily::Serif,
    fontique::GenericFamily::Monospace,
    fontique::GenericFamily::SystemUi,
];

thread_local! {
    /// The first font of each generic family that has glyphs for all [`is_simple`] text.
    static FIRST: RefCell<Option<Vec<(fontique::GenericFamily, String)>>> =
        const { RefCell::new(None) };
    /// Which of the fonts looked at have those glyphs. This outlives [`reset`].
    static COVERS: RefCell<HashMap<fontique::FamilyId, bool>> = RefCell::default();
}

/// Latin letters, digits and common punctuation.
fn is_simple(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='~' | '\u{a0}'..='\u{ac}' | '\u{ae}'..='\u{17f}'
        | '\u{2013}' | '\u{2014}' | '\u{2018}'..='\u{201a}' | '\u{201c}'..='\u{201e}'
        | '\u{2022}' | '\u{2026}' | '\u{20ac}')
}

/// Forget the fonts after the collection changed.
pub(crate) fn reset() {
    FIRST.with(|f| *f.borrow_mut() = None);
}

/// Look up the fonts [`family_list`] names, unless they are known.
pub(crate) fn prepare(fonts: &mut FontContext) {
    if FIRST.with(|f| f.borrow().is_some()) {
        return;
    }
    let first = GENERICS
        .into_iter()
        .filter_map(|generic| Some((generic, first_font(fonts, generic)?)))
        .collect();
    FIRST.with(|f| *f.borrow_mut() = Some(first));
}

fn first_font(fonts: &mut FontContext, generic: fontique::GenericFamily) -> Option<String> {
    let collection = &mut fonts.collection;
    let id = collection.generic_families(generic).next()?;
    let name = collection.family_name(id)?.to_owned();
    // A font of the page can have taken the name.
    if collection.family_id(&name) != Some(id) {
        return None;
    }
    let known = COVERS.with(|c| c.borrow().get(&id).copied());
    let covers = known.unwrap_or_else(|| {
        let covers = covers_simple_text(fonts, id);
        COVERS.with(|c| c.borrow_mut().insert(id, covers));
        covers
    });
    covers.then_some(name)
}

fn covers_simple_text(fonts: &mut FontContext, id: fontique::FamilyId) -> bool {
    let mut query = fonts.collection.query(&mut fonts.source_cache);
    query.set_families([id]);
    let Some(font) = query.first_available_font() else {
        return false;
    };
    let Some(charmap) = font.charmap() else {
        return false;
    };
    // Control characters have no glyphs in any font.
    (' '..='\u{20ac}')
        .filter(|c| is_simple(*c))
        .all(|c| charmap.map(c).is_some_and(|glyph| glyph != 0))
}

/// The `font-family` list for `text`, ending with the browser's standard font, `serif`. Without
/// it, a list of missing fonts would fall back to whichever font the system lists first.
pub(crate) fn family_list(families: &str, text: &str) -> FontFamily<'static> {
    let source = format!("{families}, serif");
    if text.chars().all(is_simple)
        && let Ok(mut list) = FontFamilyName::parse_css_list(&source)
            .map(|name| name.map(FontFamilyName::into_owned))
            .collect::<Result<Vec<_>, _>>()
    {
        FIRST.with(|first| {
            let first = first.borrow();
            for name in &mut list {
                if let FontFamilyName::Generic(generic) = name
                    && let Some((_, font)) = first.iter().flatten().find(|(g, _)| g == generic)
                {
                    *name = FontFamilyName::Named(font.clone().into());
                }
            }
        });
        return FontFamily::List(list.into());
    }
    FontFamily::Source(source.into())
}
