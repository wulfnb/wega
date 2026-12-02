// Modified by Wega contributors, 2026: opt-in CSS parse-error diagnostics.
//! CSSOM stylesheet access (`document.styleSheets`, `CSSStyleSheet`, its top-level
//! `cssRules`) backed by stylo's stylesheet objects, for sheets the native rule tree
//! does not port. Stylesheets are identified by the `NodeKey` of their owner node.

use style::shared_lock::{SharedRwLockReadGuard, ToCssWithGuard};
use style::stylesheets::{
    AllowImportRules, CssRule, CssRuleTypes, RulesMutateError, StylesheetInDocument,
};
use style_traits::{CssStringWriter, ToCss};

use wega_dom::NodeKey;

use super::WegaDocument;
use super::resources::StylesheetLoader;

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

impl From<RulesMutateError> for CssomError {
    fn from(err: RulesMutateError) -> Self {
        match err {
            RulesMutateError::Syntax => Self::Syntax,
            RulesMutateError::IndexSize => Self::IndexSize,
            RulesMutateError::HierarchyRequest => Self::HierarchyRequest,
            RulesMutateError::InvalidState => Self::InvalidState,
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

impl WegaDocument {
    pub fn stylesheet_url(&self, node_id: NodeKey) -> Option<url::Url> {
        let sheet = self.nodes_to_stylesheet.get(&node_id)?;
        Some((*sheet.contents(&self.guard.read()).url_data.0).clone())
    }
    /// Serialize the authoritative rules for the native renderer. Imported
    /// sheets are included only after the existing authorized loader completed.
    /// This is a rendering bridge, never a script-visible cross-origin read.
    ///
    /// The native engine gets the author's original text while the sheet is unchanged
    /// since it loaded, so rules Stylo rejects (`:has()`, unknown properties) still reach
    /// it. Once script changes the rules, or an `@import` completes, the serialization
    /// differs from the one recorded at load, and the serialization is used.
    pub fn native_stylesheet_text(&self, node_id: NodeKey) -> Option<String> {
        let serialized = self.serialized_stylesheet(node_id)?;
        match self.native_sources.get(&node_id) {
            Some((source, at_load)) if *at_load == serialized => Some(source.clone()),
            _ => Some(serialized),
        }
    }
    /// Record a sheet's original text with its serialization at load.
    pub(super) fn record_native_source(&mut self, node_id: NodeKey, source: String) {
        self.build_native_tree(node_id, &source);
        match self.serialized_stylesheet(node_id) {
            Some(at_load) if source.len() <= 8 * 1024 * 1024 => {
                self.native_sources.insert(node_id, (source, at_load));
            }
            _ => {
                self.native_sources.remove(&node_id);
            }
        }
    }
    fn serialized_stylesheet(&self, node_id: NodeKey) -> Option<String> {
        fn append(
            rules: &[CssRule],
            guard: &SharedRwLockReadGuard,
            out: &mut String,
            depth: usize,
            remaining: &mut usize,
        ) {
            if depth > 8 {
                return;
            }
            for rule in rules {
                if *remaining == 0 || out.len() > 8 * 1024 * 1024 {
                    break;
                }
                *remaining -= 1;
                if let CssRule::Import(import) = rule {
                    let import = import.read_with(guard);
                    if !matches!(
                        import.layer,
                        style::stylesheets::import_rule::ImportLayer::None
                    ) {
                        continue;
                    }
                    let media = import
                        .stylesheet
                        .media(guard)
                        .map(|m| m.to_css_string())
                        .unwrap_or_default();
                    if !media.is_empty() {
                        out.push_str("@media ");
                        out.push_str(&media);
                        out.push('{');
                    }
                    append(
                        import.stylesheet.rules(guard),
                        guard,
                        out,
                        depth + 1,
                        remaining,
                    );
                    if !media.is_empty() {
                        out.push('}');
                    }
                } else {
                    let _ = rule.to_css(guard, out);
                    out.push('\n');
                }
            }
        }
        let sheet = self.nodes_to_stylesheet.get(&node_id)?;
        let guard = self.guard.read();
        let mut text = String::new();
        append(
            sheet.contents(&guard).rules(&guard),
            &guard,
            &mut text,
            0,
            &mut 16384,
        );
        Some(text)
    }
    /// The owner nodes (`<style>` / `<link>` elements) of the document's author
    /// stylesheets (`document.styleSheets`).
    ///
    /// Ordered by node id, which matches document order for stylesheets
    /// created while parsing (and is the order the stylist uses too, see
    /// `add_stylesheet_for_node`).
    pub fn stylesheet_owner_nodes(&self) -> impl Iterator<Item = NodeKey> + '_ {
        self.nodes_to_stylesheet.keys().copied()
    }

    /// Whether `node_id` currently owns a stylesheet
    pub fn node_has_stylesheet(&self, node_id: NodeKey) -> bool {
        self.nodes_to_stylesheet.contains_key(&node_id)
    }

    /// A counter which changes whenever the set of stylesheets (or the
    /// stylesheet object owned by some node) changes. CSSOM wrappers use it to
    /// detect that rule data cached on the script side is stale.
    pub fn stylesheet_generation(&self) -> u64 {
        self.stylesheet_generation
    }

    /// Whether the stylesheet owned by `node_id` has been disabled through the
    /// CSSOM (`CSSStyleSheet.disabled` / `HTMLStyleElement.disabled` /
    /// `HTMLLinkElement.disabled`). `false` if the node owns no stylesheet.
    pub fn stylesheet_disabled(&self, node_id: NodeKey) -> bool {
        self.nodes_to_stylesheet
            .get(&node_id)
            .is_some_and(|sheet| sheet.0.disabled())
    }

    /// Set the disabled flag of the stylesheet owned by `node_id`. A disabled
    /// stylesheet stays associated with its owner node but its rules no longer
    /// apply to the document.
    ///
    /// Returns `false` if the node owns no stylesheet.
    pub fn set_stylesheet_disabled(&mut self, node_id: NodeKey, disabled: bool) -> bool {
        let Some(sheet) = self.nodes_to_stylesheet.get(&node_id) else {
            return false;
        };
        if sheet.0.set_disabled(disabled) {
            self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        }
        true
    }

    fn stylesheet_loader(&self) -> StylesheetLoader {
        self.loader()
    }

    /// The number of top-level rules (`CSSRuleList.length`)
    pub(super) fn stylo_rule_count(&self, node_id: NodeKey) -> Option<usize> {
        let sheet = self.nodes_to_stylesheet.get(&node_id)?;
        let guard = self.guard.read();
        Some(sheet.contents(&guard).rules(&guard).len())
    }

    /// The CSSOM-visible attributes of the top-level rule at `index`
    pub(super) fn stylo_rule_info(&self, node_id: NodeKey, index: usize) -> Option<CssRuleInfo> {
        let sheet = self.nodes_to_stylesheet.get(&node_id)?;
        let guard = self.guard.read();
        let rule = sheet.contents(&guard).rules(&guard).get(index)?;
        let mut css_text = CssStringWriter::new();
        let _ = rule.to_css(&guard, &mut css_text);
        Some(CssRuleInfo {
            rule_type: rule.rule_type() as u16,
            css_text,
        })
    }

    /// Insert a rule parsed from `rule` at `index` of the top-level rule list
    /// (`CSSStyleSheet.insertRule`). Returns the index of the inserted rule.
    pub(super) fn stylo_insert_rule(
        &mut self,
        node_id: NodeKey,
        rule: &str,
        index: usize,
    ) -> Result<usize, CssomError> {
        let sheet = self
            .nodes_to_stylesheet
            .get(&node_id)
            .ok_or(CssomError::NotFound)?
            .clone();
        let loader = self.stylesheet_loader();
        let lock = &self.guard;
        let rules = sheet.contents(&lock.read()).rules.clone();
        let new_rule = {
            let guard = lock.read();
            rules.read_with(&guard).parse_rule_for_insert(
                lock,
                rule,
                sheet.contents(&guard),
                index,
                CssRuleTypes::default(),
                None,
                Some(&loader),
                AllowImportRules::Yes,
            )?
        };
        rules
            .write_with(&mut lock.write())
            .0
            .insert(index, new_rule.clone());
        self.fetch_fonts(std::iter::once(&new_rule));
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        Ok(index)
    }

    /// Remove the top-level rule at `index` (`CSSStyleSheet.deleteRule`).
    pub(super) fn stylo_delete_rule(
        &mut self,
        node_id: NodeKey,
        index: usize,
    ) -> Result<(), CssomError> {
        let sheet = self
            .nodes_to_stylesheet
            .get(&node_id)
            .ok_or(CssomError::NotFound)?
            .clone();
        let rules = sheet.contents(&self.guard.read()).rules.clone();
        rules
            .write_with(&mut self.guard.write())
            .remove_rule(index)?;
        self.stylesheet_generation = self.stylesheet_generation.wrapping_add(1);
        Ok(())
    }
}
