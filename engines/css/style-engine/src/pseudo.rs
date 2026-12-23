//! Styles of the generated `::before` and `::after` boxes.
//!
//! Reference (concepts, not code): Stylo `style_resolver.rs` (`resolve_pseudo_style`) and
//! `selector_parser.rs` (eager pseudo-elements).
use crate::*;
use wega_css_parser::*;
use wega_css_values::{Content, Display};
use wega_dom::{DocumentView, NodeKey};

/// Whether any of the sheets sets `content` on a `::before` or `::after`. When none does,
/// only the user-agent rules for `q` generate boxes.
pub fn sheets_generate_content(sheets: &[&StyleSheet]) -> bool {
    sheets.iter().flat_map(|s| &s.rules).any(|rule| {
        sets_content(rule)
            && rule
                .selectors
                .iter()
                .any(|s| matches!(s.pseudo_element(), Some("before" | "after")))
    })
}

fn sets_content(rule: &Rule) -> bool {
    rule.declarations.iter().any(|d| d.property == "content")
}

/// The computed style of `pseudo` (`"before"` or `"after"`) of the element `node_key`, whose
/// own computed style is `element`.
pub fn resolve_pseudo_style<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    pseudo: &str,
    element: &ComputedStyle,
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
) -> ComputedStyle {
    let context = StyleContext {
        sheets: author_sheets,
        media: media_ctx,
        ancestors: None,
    };
    cascade(doc, node_key, Some(element), &context, Some(pseudo))
}

/// [`resolve_pseudo_style`] when the pseudo-element generates a box. Most elements have no
/// matching `content` declaration, which is checked before running the cascade.
pub fn generated_style<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    pseudo: &str,
    element: &ComputedStyle,
    context: &StyleContext<'_>,
) -> Option<ComputedStyle> {
    let node = doc.node(node_key)?;
    let matches = |sheet: &StyleSheet| {
        candidate_rules(&node, sheet, context.ancestors, Some(pseudo))
            .into_iter()
            .any(|rule| {
                sets_content(rule)
                    && rule
                        .selectors
                        .iter()
                        .any(|s| s.matches_pseudo_element(doc, node_key, pseudo))
            })
    };
    if !context.sheets.iter().any(|s| matches(s)) && !matches(user_agent()) {
        return None;
    }
    let style = cascade(doc, node_key, Some(element), context, Some(pseudo));
    let boxed = matches!(style.content, Content::Items(_)) && style.display != Display::None;
    boxed.then_some(style)
}
