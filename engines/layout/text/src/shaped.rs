//! Shaped paragraphs, kept so that the same text is shaped once.
//!
//! A paragraph is broken into lines several times: for its minimum and maximum width, and at
//! the width it gets. All of them, and the next flushes, start from the same shaped text as
//! long as nothing in the paragraph changes.
//!
//! Reference (concepts, not code): Blink `inline_node.cc` (reuse of `ShapeResult`).
use crate::*;
use parley::{InlineBox, Layout};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

pub(crate) type Style = TextStyle<'static, 'static, TextBrush>;
type Fonts = Arc<Mutex<FontContext>>;

#[derive(PartialEq)]
enum Part {
    Open(Box<Style>),
    Close,
    /// Text up to this byte of [`Paragraph::text`].
    Text(usize),
    Box(InlineBox),
}

/// What the shaper gets: everything its result depends on, except the fonts.
#[derive(PartialEq)]
pub(crate) struct Paragraph {
    root: Style,
    parts: Vec<Part>,
    text: String,
}

impl Paragraph {
    pub(crate) fn new(root: Style) -> Self {
        Self {
            root,
            parts: Vec::new(),
            text: String::new(),
        }
    }
    pub(crate) fn push_style_span(&mut self, style: Style) {
        self.parts.push(Part::Open(Box::new(style)));
    }
    pub(crate) fn pop_style_span(&mut self) {
        self.parts.push(Part::Close);
    }
    pub(crate) fn push_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.parts.push(Part::Text(self.text.len()));
    }
    pub(crate) fn push_inline_box(&mut self, inline_box: InlineBox) {
        self.parts.push(Part::Box(inline_box));
    }

    /// Paragraphs with the same key are compared in full.
    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        self.parts.len().hash(&mut hasher);
        let node = self.parts.iter().find_map(|part| match part {
            Part::Open(style) => Some(style.brush.node.map(|key| key.as_u64())),
            _ => None,
        });
        node.hash(&mut hasher);
        hasher.finish()
    }

    fn shape(&self, fonts: &mut FontContext, layouts: &mut LayoutContext<TextBrush>) -> Shaped {
        let mut builder = layouts.tree_builder(fonts, 1.0, true, &self.root);
        let mut start = 0;
        for part in &self.parts {
            match part {
                Part::Open(style) => builder.push_style_span((**style).clone()),
                Part::Close => builder.pop_style_span(),
                Part::Text(end) => {
                    builder.push_text(&self.text[start..*end]);
                    start = *end;
                }
                Part::Box(inline_box) => builder.push_inline_box(inline_box.clone()),
            }
        }
        let (layout, text) = builder.build();
        Shaped {
            layout,
            empty: text.is_empty(),
            ends_with_break: text.ends_with('\n'),
        }
    }
}

/// Shaped text. Each use breaks its lines anew.
pub(crate) struct Shaped {
    pub(crate) layout: Layout<TextBrush>,
    /// Whether nothing is left of the text once white space is collapsed.
    pub(crate) empty: bool,
    pub(crate) ends_with_break: bool,
}

struct Entry {
    paragraph: Paragraph,
    shaped: Shaped,
    round: u64,
}

/// The paragraphs of one document, from one flush to the next.
#[derive(Default)]
pub struct ShapeCache {
    entries: HashMap<u64, Vec<Entry>>,
    round: u64,
    fonts: Option<(Fonts, u64)>,
    /// Paragraphs shaped in the last flush.
    pub shaped: usize,
}

/// How often a font was added to any document.
static FONT_CHANGES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CACHE: RefCell<Option<ShapeCache>> = const { RefCell::new(None) };
}

/// A font was added to a document: text may look different now.
pub fn fonts_changed() {
    FONT_CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// Start a flush: shape with `fonts`, and reuse what `cache` holds until [`finish_shaping`].
pub fn start_shaping(fonts: Fonts, mut cache: ShapeCache) {
    let changes = FONT_CHANGES.load(Ordering::Relaxed);
    let same = |(known, at): &(Fonts, u64)| Arc::ptr_eq(known, &fonts) && *at == changes;
    if !cache.fonts.as_ref().is_some_and(same) {
        cache.entries.clear();
    }
    cache.round += 1;
    cache.shaped = 0;
    if let Ok(guard) = fonts.lock() {
        TEXT.with(|cx| cx.borrow_mut().0 = guard.clone());
        families::reset();
    }
    cache.fonts = Some((fonts, changes));
    CACHE.with(|c| *c.borrow_mut() = Some(cache));
}

/// End the flush and take the cache back, without the paragraphs that are gone.
pub fn finish_shaping() -> ShapeCache {
    let mut cache = CACHE.with(|c| c.borrow_mut().take()).unwrap_or_default();
    let round = cache.round;
    cache.entries.retain(|_, entries| {
        entries.retain(|entry| entry.round == round);
        !entries.is_empty()
    });
    cache
}

/// Shape `paragraph`, or take what an earlier call made of it.
pub(crate) fn with_shaped<R>(
    paragraph: Paragraph,
    fonts: &mut FontContext,
    layouts: &mut LayoutContext<TextBrush>,
    read: impl FnOnce(&mut Shaped) -> R,
) -> R {
    let key = paragraph.key();
    let known = CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        let entries = cache.as_mut()?.entries.get_mut(&key)?;
        let at = entries.iter().position(|e| e.paragraph == paragraph)?;
        Some(entries.swap_remove(at))
    });
    let mut entry = known.unwrap_or_else(|| {
        CACHE.with(|c| {
            if let Some(cache) = &mut *c.borrow_mut() {
                cache.shaped += 1;
            }
        });
        Entry {
            shaped: paragraph.shape(fonts, layouts),
            paragraph,
            round: 0,
        }
    });
    let result = read(&mut entry.shaped);
    CACHE.with(|c| {
        if let Some(cache) = &mut *c.borrow_mut() {
            entry.round = cache.round;
            cache.entries.entry(key).or_default().push(entry);
        }
    });
    result
}
