//! Boxes for generated content: `::before` and `::after` (CSS 2.1 §12, CSS Content 3).
//!
//! A generated box carries a key derived from its element ([`NodeKey::before`]), so inline
//! layout can tell the boxes of one element apart, while lookups in the document (images,
//! form controls, scrolling) find nothing for it.
//!
//! Not generated yet: `counter()`, `counters()`, images in `content`, and `::marker`.
use crate::*;
use wega_dom::{DocumentView, NodeKey, NodeKind, NodeView};

pub(crate) struct GeneratedContent<'a, D> {
    doc: &'a D,
    sheets: &'a [&'a StyleSheet],
    media: Option<&'a MediaContext>,
    /// Whether an author sheet generates content at all.
    authored: bool,
    /// Open quotes so far, in document order (CSS 2.1 §12.3.2).
    quote_depth: usize,
}

impl<'a, D: DocumentView> GeneratedContent<'a, D> {
    pub(crate) fn new(
        doc: &'a D,
        sheets: &'a [&'a StyleSheet],
        media: Option<&'a MediaContext>,
    ) -> Self {
        Self {
            doc,
            sheets,
            media,
            authored: sheets_generate_content(sheets),
            quote_depth: 0,
        }
    }

    /// The boxes for the generated box `key`, whose element has the style `element`: none, one,
    /// or its bare text for `display: contents`. Call in document order.
    pub(crate) fn boxes(&mut self, key: NodeKey, element: &ComputedStyle) -> Vec<LayoutBox> {
        let originating = key.originating();
        let Some(pseudo) = key.pseudo_element() else {
            return Vec::new();
        };
        let Some(node) = self.doc.node(originating) else {
            return Vec::new();
        };
        if node.kind() != NodeKind::Element {
            return Vec::new();
        }
        let tag = node.element_name().map(|n| n.local).unwrap_or_default();
        if replaced(tag) || !(self.authored || tag.eq_ignore_ascii_case("q")) {
            return Vec::new();
        }
        let Some(style) = generated_style(
            self.doc,
            originating,
            pseudo,
            element,
            self.sheets,
            self.media,
        ) else {
            return Vec::new();
        };
        let text = self.text(&style);
        generated_boxes(key, style, text)
    }

    fn text(&mut self, style: &ComputedStyle) -> String {
        let Content::Items(items) = &style.content else {
            return String::new();
        };
        let mut out = String::new();
        for item in items {
            match item {
                ContentItem::Text(text) => out.push_str(text),
                ContentItem::OpenQuote => {
                    out.push_str(style.quotes.at(self.quote_depth).0);
                    self.quote_depth += 1;
                }
                ContentItem::NoOpenQuote => self.quote_depth += 1,
                // A close quote without an open one generates nothing.
                ContentItem::CloseQuote if self.quote_depth > 0 => {
                    self.quote_depth -= 1;
                    out.push_str(style.quotes.at(self.quote_depth).1);
                }
                ContentItem::CloseQuote => {}
                ContentItem::NoCloseQuote => self.quote_depth = self.quote_depth.saturating_sub(1),
            }
        }
        out
    }
}

/// Elements whose content is replaced or drawn by the control have no generated boxes.
fn replaced(tag: &str) -> bool {
    [
        "img", "input", "textarea", "select", "br", "wbr", "svg", "canvas", "video", "audio",
        "iframe", "embed", "object",
    ]
    .iter()
    .any(|t| tag.eq_ignore_ascii_case(t))
}

fn generated_boxes(key: NodeKey, style: ComputedStyle, text: String) -> Vec<LayoutBox> {
    let Some(mut box_type) = display_box_type(style.display) else {
        return Vec::new();
    };
    // White space alone makes no item, row or cell (`content: " "; display: table`).
    let blank = matches!(
        style.white_space,
        WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine
    ) && text
        .chars()
        .all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c'));
    let wrappers: &[BoxType] = match box_type {
        BoxType::Flex | BoxType::Grid => &[BoxType::AnonymousBlock],
        BoxType::Table => &[BoxType::TableCell, BoxType::TableRow],
        BoxType::TableRow => &[BoxType::TableCell],
        _ => &[],
    };
    let mut children = Vec::new();
    if !text.is_empty() && (wrappers.is_empty() || !blank) {
        let mut text_style = style.clone();
        text_style.position = Position::Static;
        let mut content = LayoutBox::new(Some(key), BoxType::Text, text_style);
        content.text_content = Some(text);
        for wrapper in wrappers {
            let mut anonymous = LayoutBox::new(None, *wrapper, anonymous_style(&style));
            anonymous.children.push(content);
            content = anonymous;
        }
        children.push(content);
    }
    if style.display == Display::Contents {
        return children;
    }
    // Floats are blockified (CSS 2.1 §9.7).
    let floating = style.float != Float::None
        && !matches!(style.position, Position::Absolute | Position::Fixed);
    if floating && matches!(box_type, BoxType::Inline | BoxType::InlineBlock) {
        box_type = BoxType::Block;
    }
    let inline_level = !floating
        && matches!(
            style.display,
            Display::InlineFlex | Display::InlineGrid | Display::InlineTable
        );
    let mut generated = LayoutBox::new(Some(key), box_type, style);
    generated.inline_level = inline_level;
    generated.children = children;
    vec![generated]
}
