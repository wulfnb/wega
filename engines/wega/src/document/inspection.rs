//! Read-only inspection mapping; no style resolution or retained CSS state.
use super::*;
use crate::native_engine::NativeDocument;
use std::ops::Deref;
use std::{fmt::Write, time::Instant};
use wega_dom::{DocumentView, NodeKey, NodeKind, NodeView, inspect::*};

fn text(value: &str) -> (String, bool) {
    BoundedCss::preview(value)
}
fn declarations_page(
    block: &wega_css_parser::DeclarationBlock,
    offset: u32,
    start: Instant,
    page: &mut StylePage,
) -> Result<(), StyleReadError> {
    let count = block.declarations.len();
    if offset as usize > count {
        return Err(StyleReadError::Invalid);
    }
    page.total = count.min(u32::MAX as usize) as u32;
    for decl in block
        .declarations
        .iter()
        .skip(offset as usize)
        .take(STYLE_PAGE)
    {
        BoundedCss::check(start)?;
        let mut name = BoundedCss::new(start);
        let _ = name.write_str(&decl.property);
        let mut value = BoundedCss::new(start);
        let _ = value.write_str(&decl.value);
        page.items.push(StyleItem::Declaration(Declaration {
            name: name.text,
            value: value.text,
            important: decl.important,
            truncated: name.truncated || value.truncated,
        }));
    }
    page.next =
        (offset as usize + page.items.len() < count).then_some(offset + page.items.len() as u32);
    Ok(())
}

fn nested(rule: &wega_css_cssom::CssRule) -> Option<&[wega_css_cssom::CssRule]> {
    use wega_css_cssom::CssRule as R;
    match rule {
        R::Style { rules, .. }
        | R::Media { rules, .. }
        | R::Supports { rules, .. }
        | R::LayerBlock { rules, .. } => Some(rules),
        _ => None,
    }
}
/// A page of the rule list, or of the declarations of the rule, at `path`.
fn read_rules(
    sheet: &super::cssom::Sheet,
    query: &StyleRead,
    path: &[u32],
    offset: u32,
    start: Instant,
    page: &mut StylePage,
) -> Result<(), StyleReadError> {
    use wega_css_cssom::CssRule as R;
    let mut list = &sheet.tree.rules[..];
    for (i, index) in path.iter().enumerate() {
        BoundedCss::check(start)?;
        let rule = list.get(*index as usize).ok_or(StyleReadError::Stale)?;
        if matches!(query, StyleRead::Declarations { .. }) && i + 1 == path.len() {
            match rule {
                R::Style { block, .. } => declarations_page(block, offset, start, page)?,
                _ => page.availability = Availability::Unsupported,
            }
            return Ok(());
        }
        list = nested(rule).ok_or(StyleReadError::Invalid)?;
    }
    if matches!(query, StyleRead::Declarations { .. }) {
        page.availability = Availability::Unsupported;
        return Ok(());
    }
    if offset as usize > list.len() {
        return Err(StyleReadError::Invalid);
    }
    page.total = list.len().min(u32::MAX as usize) as u32;
    for (index, rule) in list
        .iter()
        .enumerate()
        .skip(offset as usize)
        .take(STYLE_PAGE)
    {
        BoundedCss::check(start)?;
        let mut rule_path = path.to_vec();
        rule_path.push(index as u32);
        if rule_path.len() > STYLE_PATH {
            return Err(StyleReadError::Depth);
        }
        let (mut selector, mut source, mut declarations, mut truncated) = (None, None, 0, false);
        let mut bounded = |css: &str| {
            let mut out = BoundedCss::new(start);
            let _ = out.write_str(css);
            truncated |= out.truncated;
            Some(out.text)
        };
        let kind = match rule {
            R::Style {
                selectors,
                block,
                location,
                ..
            } => {
                selector = bounded(selectors);
                declarations = block.declarations.len().min(u32::MAX as usize) as u32;
                let (url, t) = text(sheet.url.as_str());
                truncated |= t;
                source = Some(SourceLocation {
                    url,
                    line: location.line + 1,
                    column: location.column,
                });
                "style"
            }
            R::Media { media, .. } => {
                selector = bounded(media);
                "media"
            }
            R::Supports { .. } => "supports",
            R::LayerBlock { .. } => "layer",
            R::Import { .. } => "import (child sheet unsupported)",
            R::FontFace(_) => "font-face (declarations unsupported)",
            _ => "unsupported rule kind",
        };
        let children = nested(rule).map_or(0, |r| r.len().min(u32::MAX as usize) as u32);
        page.items.push(StyleItem::Rule(RuleInfo {
            path: rule_path,
            kind: kind.into(),
            selector,
            children,
            declarations,
            source,
            truncated,
        }));
    }
    page.next = (offset + (page.items.len() as u32) < page.total)
        .then_some(offset + page.items.len() as u32);
    Ok(())
}
fn connected(doc: &DocumentRead, key: NodeKey, start: Instant) -> Result<(), StyleReadError> {
    let mut at = key;
    for _ in 0..=128 {
        BoundedCss::check(start)?;
        let node = doc.node(at).ok_or(StyleReadError::Stale)?;
        if node.kind() == NodeKind::AnonymousBlock {
            return Err(StyleReadError::Stale);
        }
        if at == doc.root() {
            return Ok(());
        }
        at = node.parent().ok_or(StyleReadError::Stale)?;
    }
    Err(StyleReadError::Depth)
}
/// Bounded scalar longhands only. Arbitrary list/custom properties may require
/// cloning unbounded vectors in the vendor computed-value serializer.
const COMPUTED: &[&str] = &[
    "color",
    "background-color",
    "display",
    "position",
    "width",
    "height",
    "min-width",
    "min-height",
    "max-width",
    "max-height",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "font-size",
    "font-weight",
    "line-height",
    "opacity",
    "box-sizing",
];
fn computed(
    d: &DocumentRead,
    key: NodeKey,
    offset: u32,
    start: Instant,
    page: &mut StylePage,
) -> Result<(), StyleReadError> {
    let Some(style) = d.native.and_then(|n| n.find_box(key)).map(|b| &b.style) else {
        page.availability = Availability::NotComputed;
        return Ok(());
    };
    if offset as usize > COMPUTED.len() {
        return Err(StyleReadError::Invalid);
    }
    page.total = COMPUTED.len() as u32;
    page.availability = Availability::Cached;
    for name in COMPUTED.iter().skip(offset as usize).take(STYLE_PAGE) {
        BoundedCss::check(start)?;
        let mut out = BoundedCss::new(start);
        if let Some(value) = wega_style::computed::scalar(style, name) {
            let _ = out.write_str(&value);
        }
        page.items.push(StyleItem::Declaration(Declaration {
            name: (*name).into(),
            value: out.text,
            important: false,
            truncated: out.truncated,
        }));
    }
    page.next = (offset as usize + page.items.len() < COMPUTED.len())
        .then_some(offset + page.items.len() as u32);
    Ok(())
}
impl StyleInspect for DocumentRead<'_> {
    fn style_generation(&self) -> u64 {
        self.stylesheet_generation()
    }
    fn read_style(&self, query: &StyleRead, offset: u32) -> Result<StylePage, StyleReadError> {
        let start = Instant::now();
        let mut page = StylePage {
            availability: Availability::Available,
            layout_pending: self.layout_pending(),
            generation: self.stylesheet_generation(),
            total: 0,
            next: None,
            items: vec![],
            truncated: false,
        };
        match query {
            StyleRead::Computed(key) | StyleRead::Inline(key) | StyleRead::Matched(key) => {
                connected(self, *key, start)?;
                let node = self.node(*key).ok_or(StyleReadError::Stale)?;
                if node.element_name().is_none() {
                    page.availability = Availability::Unsupported;
                    return Ok(page);
                }
                match query {
                    StyleRead::Computed(_) => computed(self, *key, offset, start, &mut page)?,
                    StyleRead::Inline(_) => {
                        let block = self
                            .doc
                            .inline_block(node.attr("style").unwrap_or_default());
                        declarations_page(&block, offset, start, &mut page)?;
                    }
                    _ => page.availability = Availability::Unsupported,
                }
            }
            StyleRead::Sheets => {
                if offset as usize > STYLE_SHEETS {
                    return Err(StyleReadError::Invalid);
                }
                for (index, (&owner, sheet)) in
                    self.doc.sheets.iter().enumerate().take(STYLE_SHEETS + 1)
                {
                    BoundedCss::check(start)?;
                    if index == STYLE_SHEETS {
                        page.truncated = true;
                        break;
                    }
                    page.total = index as u32 + 1;
                    if index < offset as usize || page.items.len() == STYLE_PAGE {
                        continue;
                    }
                    let (url, truncated) = text(sheet.url.as_str());
                    page.items.push(StyleItem::Sheet(SheetInfo {
                        owner,
                        url,
                        disabled: sheet.disabled,
                        rules: sheet.tree.rules.len().min(u32::MAX as usize) as u32,
                        truncated,
                    }));
                }
                if offset > page.total {
                    return Err(StyleReadError::Invalid);
                }
                page.next = (offset + (page.items.len() as u32) < page.total)
                    .then_some(offset + page.items.len() as u32);
            }
            StyleRead::Rules { owner, path } | StyleRead::Declarations { owner, path } => {
                if path.len() > STYLE_PATH {
                    return Err(StyleReadError::Depth);
                }
                connected(self, *owner, start)?;
                // Bounded: never scan an arbitrary number of stylesheets to resolve an
                // untrusted owner key.
                let (_, sheet) = self
                    .doc
                    .sheets
                    .iter()
                    .take(STYLE_SHEETS)
                    .find(|(id, _)| *id == owner)
                    .ok_or(StyleReadError::Stale)?;
                read_rules(sheet, query, path, offset, start, &mut page)?;
            }
        }
        BoundedCss::check(start)?;
        Ok(page)
    }
}

pub(crate) struct DocumentRead<'a> {
    pub doc: &'a WegaDocument,
    pub native: Option<&'a NativeDocument>,
}
impl Deref for DocumentRead<'_> {
    type Target = WegaDocument;
    fn deref(&self) -> &WegaDocument {
        self.doc
    }
}
impl DocumentView for DocumentRead<'_> {
    type Node<'a>
        = wega_dom::document::DocumentNode<'a>
    where
        Self: 'a;
    fn node(&self, key: NodeKey) -> Option<Self::Node<'_>> {
        self.doc.node(key)
    }
    fn root(&self) -> NodeKey {
        self.doc.root()
    }
    fn base_url(&self) -> &Url {
        self.doc.base_url()
    }
    fn element_by_id(&self, id: &str) -> Option<NodeKey> {
        self.doc.element_by_id(id)
    }
    fn elements_named(&self, name: &str) -> Vec<NodeKey> {
        self.doc.elements_named(name)
    }
    fn is_filled(&self, key: NodeKey) -> bool {
        self.doc.is_filled(key)
    }
    fn version(&self) -> Option<u64> {
        self.doc.version()
    }
}
impl MutationClock for DocumentRead<'_> {
    fn mutation_epoch(&self) -> MutationEpoch {
        self.doc.mutation_epoch()
    }
}
impl DocumentRead<'_> {
    fn layout_pending(&self) -> bool {
        self.native.is_none_or(|n| n.is_dirty())
    }
}
