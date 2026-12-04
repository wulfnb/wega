//! The CSSOM on the native rule tree (`wega-css-cssom`): `cssRules`, `cssText`,
//! `insertRule()` and `deleteRule()` for each stylesheet the tree fully supports.
//!
//! Each sheet's tree is parsed from the same source text the native cascade receives, and
//! DevTools inspection reads it. Edits are mirrored onto Stylo's sheet, which still drives
//! font loading and `@import` until those move to the native model. A sheet with a rule or a media
//! query the tree does not port yet keeps the Stylo-backed CSSOM.
use super::cssom::{CssRuleInfo, CssomError};
use super::*;
use std::cell::Cell;
use wega_css_cssom::{Context, CssomError as TreeError, Namespaces, StyleSheet};
use wega_css_native_values::NativeFirst;
use wega_css_queries::Specified;

/// The native serializers, with the engine's value engine. A media list or container
/// condition the native parser does not port marks the sheet as unported.
pub(super) struct NativeContext {
    values: NativeFirst<inline::StyloValues>,
    pub(super) unported: Cell<bool>,
}

impl NativeContext {
    fn port(&self, value: Specified) -> Option<String> {
        match value {
            Specified::Parsed(css) => css,
            Specified::Unported => {
                self.unported.set(true);
                None
            }
        }
    }
}

impl Context for NativeContext {
    fn values(&self) -> &dyn wega_css_parser::ValueEngine {
        &self.values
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
        self.port(wega_css_queries::media_query_list(text))
            .unwrap_or_default()
    }
    fn container_condition(&self, text: &str) -> Option<String> {
        self.port(wega_css_queries::container_condition(text))
    }
}

fn error(error: TreeError) -> CssomError {
    match error {
        TreeError::Syntax => CssomError::Syntax,
        TreeError::IndexSize => CssomError::IndexSize,
        TreeError::HierarchyRequest => CssomError::HierarchyRequest,
        TreeError::InvalidState => CssomError::InvalidState,
    }
}

impl WegaDocument {
    pub(super) fn native_context(&self) -> NativeContext {
        NativeContext {
            values: NativeFirst(inline::StyloValues {
                url: self.url().clone().into(),
            }),
            unported: Cell::new(false),
        }
    }

    /// Parse the sheet owned by `node_id` into the native tree, or drop the tree when the
    /// sheet uses something the tree does not port yet.
    pub(super) fn build_native_tree(&mut self, node_id: NodeKey, source: &str) {
        let cx = self.native_context();
        let sheet = StyleSheet::parse(source, &cx);
        if sheet.is_unported() || cx.unported.get() {
            self.native_trees.remove(&node_id);
        } else {
            self.native_trees.insert(node_id, sheet);
        }
    }

    /// `cssRules.length` of the sheet owned by `node_id`.
    pub fn stylesheet_rule_count(&self, node_id: NodeKey) -> Option<usize> {
        match self.native_trees.get(&node_id) {
            Some(tree) => Some(tree.rules.len()),
            None => self.stylo_rule_count(node_id),
        }
    }

    /// The CSSOM-visible attributes of the rule at `index`.
    pub fn stylesheet_rule_info(&self, node_id: NodeKey, index: usize) -> Option<CssRuleInfo> {
        let Some(tree) = self.native_trees.get(&node_id) else {
            return self.stylo_rule_info(node_id, index);
        };
        let rule = tree.rules.get(index)?;
        Some(CssRuleInfo {
            rule_type: rule.rule_type(),
            css_text: rule.to_css(&self.native_context()),
        })
    }

    /// `insertRule(rule, index)`; the native tree answers for a sheet it holds, and Stylo's
    /// sheet gets the same edit.
    pub fn stylesheet_insert_rule(
        &mut self,
        node_id: NodeKey,
        rule: &str,
        index: usize,
    ) -> Result<usize, CssomError> {
        let inserted = self.insert_rule(node_id, rule, index);
        // Start an inserted `@font-face` download now rather than at the next style pass.
        if inserted.is_ok()
            && let Some(base) = self.stylesheet_url(node_id)
        {
            for face in &wega_css_parser::StyleSheet::parse(rule).font_faces {
                self.fetch_font(face, &base);
            }
        }
        inserted
    }

    fn insert_rule(
        &mut self,
        node_id: NodeKey,
        rule: &str,
        index: usize,
    ) -> Result<usize, CssomError> {
        if !self.native_trees.contains_key(&node_id) {
            return self.stylo_insert_rule(node_id, rule, index);
        }
        let cx = self.native_context();
        let tree = self.native_trees.get_mut(&node_id).expect("checked above");
        let native = tree.insert_rule(rule, index, &cx).map_err(error);
        let unported = cx.unported.get() || tree.is_unported();
        if native.is_err() && !unported {
            return native;
        }
        let stylo = self.stylo_insert_rule(node_id, rule, index);
        if unported || stylo.is_err() {
            // The trees disagree or the rule is not ported: Stylo's sheet answers from now on.
            self.native_trees.remove(&node_id);
            return stylo;
        }
        native
    }

    /// `deleteRule(index)`.
    pub fn stylesheet_delete_rule(
        &mut self,
        node_id: NodeKey,
        index: usize,
    ) -> Result<(), CssomError> {
        let Some(tree) = self.native_trees.get_mut(&node_id) else {
            return self.stylo_delete_rule(node_id, index);
        };
        tree.delete_rule(index).map_err(error)?;
        let stylo = self.stylo_delete_rule(node_id, index);
        if stylo.is_err() {
            self.native_trees.remove(&node_id);
        }
        stylo
    }
}
