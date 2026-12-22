//! CSSOM stylesheet access (`document.styleSheets`, `CSSStyleSheet` and its top-level
//! `cssRules`) on the native rule tree (`wega-css-cssom`), which the cascade, font loading,
//! `@import` and DevTools inspection read too. Stylesheets are identified by the `NodeKey`
//! of their owner node.
use super::*;
use crate::diagnostics::{Category, Diagnostic};
use wega_css_cssom::{
    Context, CssomError as TreeError, Dropped, DroppedKind, Namespaces, StyleSheet,
};
use wega_css_native_values::Native;
use wega_css_queries::Specified;

/// The stylesheet of a `<style>` or `<link>` element.
pub(super) struct Sheet {
    /// The base URL of the sheet's own URLs.
    pub(super) url: Url,
    pub(super) tree: StyleSheet,
    pub(super) disabled: bool,
}

impl Sheet {
    /// Parses a sheet's text, reporting what it drops.
    pub(super) fn parse(css: &str, url: Url) -> Self {
        let tree = StyleSheet::parse(css, &Reporting(&url));
        Self {
            url,
            tree,
            disabled: false,
        }
    }
}

/// Errors from CSSOM mutation operations, mirroring the `DOMException` names
/// which the corresponding JavaScript APIs throw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssomError {
    /// The owner node has no associated stylesheet, or the rule path does not
    /// resolve to a rule (list).
    NotFound,
    /// `SyntaxError`
    Syntax,
    /// `IndexSizeError`
    IndexSize,
    /// `HierarchyRequestError`
    HierarchyRequest,
    /// `InvalidStateError`
    InvalidState,
    /// `NotSupportedError`
    NotSupported,
}

impl CssomError {
    /// The `DOMException` name corresponding to this error
    pub fn dom_exception_name(self) -> &'static str {
        match self {
            Self::NotFound => "NotFoundError",
            Self::Syntax => "SyntaxError",
            Self::IndexSize => "IndexSizeError",
            Self::HierarchyRequest => "HierarchyRequestError",
            Self::InvalidState => "InvalidStateError",
            Self::NotSupported => "NotSupportedError",
        }
    }
}

impl From<TreeError> for CssomError {
    fn from(error: TreeError) -> Self {
        match error {
            TreeError::Syntax => Self::Syntax,
            TreeError::IndexSize => Self::IndexSize,
            TreeError::HierarchyRequest => Self::HierarchyRequest,
            TreeError::InvalidState => Self::InvalidState,
        }
    }
}

/// A snapshot of the CSSOM-visible attributes of a rule
#[derive(Debug, Clone)]
pub struct CssRuleInfo {
    /// The legacy `CSSRule.type` constant (0 for rules without one)
    pub rule_type: u16,
    /// `CSSRule.cssText`
    pub css_text: String,
}

/// Wega's value, selector and media query parsers for the rule tree.
pub(super) struct NativeContext;

impl Context for NativeContext {
    fn values(&self) -> &dyn wega_css_parser::ValueEngine {
        &Native
    }
    fn selectors(&self, text: &str, nested: bool, namespaces: &Namespaces) -> Option<String> {
        wega_css_selectors::with_namespaces(|| {
            if let Some(url) = &namespaces.default {
                wega_css_selectors::declare_namespace(None, url);
            }
            for (prefix, url) in &namespaces.prefixes {
                wega_css_selectors::declare_namespace(Some(prefix), url);
            }
            if nested {
                wega_css_selectors::serialize_nested_selector_list(text)
            } else {
                wega_css_selectors::serialize_selector_list(text)
            }
        })
    }
    fn media_list(&self, text: &str) -> String {
        match wega_css_queries::media_query_list(text) {
            Specified::Parsed(css) => css.unwrap_or_default(),
            Specified::Unported => "not all".into(),
        }
    }
    fn container_condition(&self, text: &str) -> Option<String> {
        match wega_css_queries::container_condition(text) {
            Specified::Parsed(css) => css,
            Specified::Unported => None,
        }
    }
}

/// [`NativeContext`], reporting the parts of the sheet at this URL that parsing drops.
pub(super) struct Reporting<'a>(pub(super) &'a Url);

impl Context for Reporting<'_> {
    fn values(&self) -> &dyn wega_css_parser::ValueEngine {
        NativeContext.values()
    }
    fn selectors(&self, text: &str, nested: bool, namespaces: &Namespaces) -> Option<String> {
        NativeContext.selectors(text, nested, namespaces)
    }
    fn media_list(&self, text: &str) -> String {
        NativeContext.media_list(text)
    }
    fn container_condition(&self, text: &str) -> Option<String> {
        NativeContext.container_condition(text)
    }
    fn dropped(&self, part: Dropped<'_>) {
        report_dropped(self.0, part);
    }
}

/// Emit the CSS diagnostic for a part of the sheet or style attribute at `url`.
pub(super) fn report_dropped(url: &Url, part: Dropped<'_>) {
    let what = match part.kind {
        DroppedKind::Declaration => "Unsupported property declaration",
        DroppedKind::FontFaceDescriptor => "Unsupported @font-face descriptor declaration",
        DroppedKind::PropertyDescriptor => "Unsupported @property descriptor declaration",
        DroppedKind::FontFeatureValues => "Invalid @font-feature-values part",
        DroppedKind::KeyframeRule => "Invalid keyframe rule",
        DroppedKind::Rule => "Invalid rule",
    };
    let mut diagnostic = Diagnostic::error(
        Category::Css,
        format!("{what}: '{}'", part.css),
        Some(url.to_string()),
    );
    diagnostic.severity = "warning".into();
    diagnostic.line = Some(u64::from(part.location.line) + 1);
    diagnostic.column = Some(part.location.column);
    diagnostic.emit();
}

impl WegaDocument {
    pub(super) fn set_sheet(&mut self, node_id: NodeKey, sheet: Sheet) {
        self.sheets.insert(node_id, sheet);
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        self.request_imports();
    }

    /// The base URL of the stylesheet owned by `node_id`.
    pub fn stylesheet_url(&self, node_id: NodeKey) -> Option<Url> {
        Some(self.sheets.get(&node_id)?.url.clone())
    }

    /// The owner nodes (`<style>` / `<link>` elements) of the document's author
    /// stylesheets (`document.styleSheets`), ordered by node id, which matches document
    /// order for stylesheets created while parsing.
    pub fn stylesheet_owner_nodes(&self) -> impl Iterator<Item = NodeKey> + '_ {
        self.sheets.keys().copied()
    }

    /// Whether `node_id` currently owns a stylesheet
    pub fn node_has_stylesheet(&self, node_id: NodeKey) -> bool {
        self.sheets.contains_key(&node_id)
    }

    /// A counter which changes whenever the set of stylesheets (or the rules of one)
    /// changes. CSSOM wrappers use it to detect that rule data cached on the script side
    /// is stale.
    pub fn stylesheet_generation(&self) -> u64 {
        self.stylesheet_generation
    }

    /// Whether the stylesheet owned by `node_id` has been disabled through the
    /// CSSOM (`CSSStyleSheet.disabled` / `HTMLStyleElement.disabled` /
    /// `HTMLLinkElement.disabled`). `false` if the node owns no stylesheet.
    pub fn stylesheet_disabled(&self, node_id: NodeKey) -> bool {
        self.sheets.get(&node_id).is_some_and(|s| s.disabled)
    }

    /// Set the disabled flag of the stylesheet owned by `node_id`. A disabled
    /// stylesheet stays associated with its owner node but its rules no longer
    /// apply to the document.
    ///
    /// Returns `false` if the node owns no stylesheet.
    pub fn set_stylesheet_disabled(&mut self, node_id: NodeKey, disabled: bool) -> bool {
        let Some(sheet) = self.sheets.get_mut(&node_id) else {
            return false;
        };
        if std::mem::replace(&mut sheet.disabled, disabled) != disabled {
            self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        }
        true
    }

    /// `cssRules.length` of the sheet owned by `node_id`.
    pub fn stylesheet_rule_count(&self, node_id: NodeKey) -> Option<usize> {
        Some(self.sheets.get(&node_id)?.tree.rules.len())
    }

    /// The CSSOM-visible attributes of the rule at `index`.
    pub fn stylesheet_rule_info(&self, node_id: NodeKey, index: usize) -> Option<CssRuleInfo> {
        let rule = self.sheets.get(&node_id)?.tree.rules.get(index)?;
        Some(CssRuleInfo {
            rule_type: rule.rule_type(),
            css_text: rule.to_css(&NativeContext),
        })
    }

    /// `insertRule(rule, index)`: the index of the inserted rule.
    pub fn stylesheet_insert_rule(
        &mut self,
        node_id: NodeKey,
        rule: &str,
        index: usize,
    ) -> Result<usize, CssomError> {
        let sheet = self.sheets.get_mut(&node_id).ok_or(CssomError::NotFound)?;
        let index = sheet.tree.insert_rule(rule, index, &NativeContext)?;
        let base = sheet.url.clone();
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        // Start an inserted `@font-face` download now rather than at the next style pass.
        for face in &wega_css_parser::StyleSheet::parse(rule).font_faces {
            self.fetch_font(face, &base);
        }
        Ok(index)
    }

    /// `deleteRule(index)`.
    pub fn stylesheet_delete_rule(
        &mut self,
        node_id: NodeKey,
        index: usize,
    ) -> Result<(), CssomError> {
        let sheet = self.sheets.get_mut(&node_id).ok_or(CssomError::NotFound)?;
        sheet.tree.delete_rule(index)?;
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        Ok(())
    }
}
