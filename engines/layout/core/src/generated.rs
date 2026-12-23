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
    context: StyleContext<'a>,
    /// Whether an author sheet generates content at all.
    authored: bool,
    /// Open quotes so far, in document order (CSS 2.1 §12.3.2).
    quote_depth: usize,
}

impl<'a, D: DocumentView> GeneratedContent<'a, D> {
    pub(crate) fn new(doc: &'a D, context: StyleContext<'a>) -> Self {
        Self {
            doc,
            context,
            authored: sheets_generate_content(context.sheets),
            quote_depth: 0,
        }
    }

    /// The style of the generated box `key`, whose element has the style `element`, or `None` if
    /// there is no such box.
    pub(crate) fn style(
        &self,
        key: NodeKey,
        element: &ComputedStyle,
        ancestors: &AncestorFilter,
    ) -> Option<ComputedStyle> {
        let context = StyleContext {
            ancestors: Some(ancestors),
            ..self.context
        };
        let originating = key.originating();
        let pseudo = key.pseudo_element()?;
        let node = self.doc.node(originating)?;
        if node.kind() != NodeKind::Element {
            return None;
        }
        let tag = node.element_name().map(|n| n.local).unwrap_or_default();
        if replaced(tag) || !(self.authored || tag.eq_ignore_ascii_case("q")) {
            return None;
        }
        generated_style(self.doc, originating, pseudo, element, &context)
    }

    /// The boxes for the generated box `key` with this `style`: one, or its bare text for
    /// `display: contents`. Call in document order.
    pub(crate) fn boxes(&mut self, key: NodeKey, style: SharedStyle) -> Vec<LayoutBox> {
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

fn generated_boxes(key: NodeKey, style: SharedStyle, text: String) -> Vec<LayoutBox> {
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
    let needs_item = matches!(box_type, BoxType::Flex | BoxType::Grid)
        || is_table_part(style.display)
        || box_type == BoxType::Table;
    let mut children = Vec::new();
    if !text.is_empty() && !(needs_item && blank) {
        let mut text_style = style.clone();
        if style.position != Position::Static {
            text_style.position = Position::Static;
        }
        let mut content = LayoutBox::new(Some(key), BoxType::Text, text_style);
        content.text_content = Some(text);
        children.push(content);
    }
    if style.display == Display::Contents {
        return children;
    }
    // Floats and positioned boxes are blockified (CSS 2.1 §9.7).
    let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
    let floating = style.float != Float::None && !positioned;
    if floating && matches!(box_type, BoxType::Inline | BoxType::InlineBlock)
        || (floating || positioned) && is_table_part(style.display)
    {
        box_type = BoxType::Block;
    }
    let children = fix_table_children(box_type, &style, children);
    let children = arrange_children(box_type, &style, children);
    let inline_level = !floating
        && matches!(
            style.display,
            Display::InlineFlex | Display::InlineGrid | Display::InlineTable
        );
    let mut generated = LayoutBox::new(Some(key), box_type, style);
    generated.inline_level = inline_level;
    generated.children = children;
    if box_type == BoxType::Table {
        resolve_table_borders(&mut generated);
    }
    vec![generated]
}
