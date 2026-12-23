//! The matched declarations of one element: their rank, the `revert` keywords, and custom
//! properties.
//!
//! Reference (concepts, not code): Stylo `rule_cascade.rs` and `custom_properties.rs`.
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};
use wega_css_parser::*;

/// A declaration that applies to the element, with its rank in the cascade.
#[derive(Debug, Clone)]
pub(crate) struct MatchedDecl<'a> {
    pub declaration: Cow<'a, Declaration>,
    /// 0 = UA, 1 = Author, 2 = Inline
    pub origin: u8,
    pub specificity: (usize, usize, usize),
    pub source_order: usize,
    /// Cascade layer rank for author rules; unlayered rules rank highest.
    pub layer: u32,
    /// The style rule (per matching selector) the declaration came from, for `revert-rule`.
    pub rule: usize,
}

impl std::ops::Deref for MatchedDecl<'_> {
    type Target = Declaration;
    fn deref(&self) -> &Declaration {
        &self.declaration
    }
}

/// The custom properties of an element while its declarations apply: those of its parent and
/// what differs. Frameworks reset dozens of them on every element, mostly to what they were.
pub(crate) struct Variables {
    pub inherited: Arc<BTreeMap<String, String>>,
    pub changes: BTreeMap<String, Option<String>>,
}

impl Variables {
    pub fn get(&self, name: &str) -> Option<&str> {
        match self.changes.get(name) {
            Some(change) => change.as_deref(),
            None => self.inherited.get(name).map(String::as_str),
        }
    }

    pub fn set(&mut self, name: &str, value: Option<&str>) {
        if self.inherited.get(name).map(String::as_str) == value {
            self.changes.remove(name);
        } else {
            self.changes
                .insert(name.to_owned(), value.map(str::to_owned));
        }
    }

    /// The computed values. Without changes they are those of the parent.
    pub fn finish(self) -> Arc<BTreeMap<String, String>> {
        let mut map = self.inherited;
        if self.changes.is_empty() {
            return map;
        }
        let values = Arc::make_mut(&mut map);
        let changed: Vec<String> = self.changes.keys().cloned().collect();
        for (name, value) in self.changes {
            match value {
                Some(value) => values.insert(name, value),
                None => values.remove(&name),
            };
        }
        resolve_variables(values, &changed);
        map
    }
}

/// Resolve `revert`, `revert-layer` and `revert-rule` (CSS Cascade 5 §7.3–7.4).
///
/// Declarations are in cascade order and are applied in turn, each overriding the last. A
/// revert keyword for a property removes the earlier declarations for it in the scope it
/// rolls back: `revert` its origin (and the ones above it), `revert-layer` its layer in
/// its origin, `revert-rule` its own rule. What remains below is the reverted value; with
/// nothing below, the property keeps its inherited or initial value, as `unset` does.
pub(crate) fn apply_reverts(matched: Vec<MatchedDecl<'_>>) -> Vec<MatchedDecl<'_>> {
    let mut out: Vec<MatchedDecl<'_>> = Vec::with_capacity(matched.len());
    for decl in matched {
        let keyword = decl.value.trim();
        if !keyword
            .get(..6)
            .is_some_and(|start| start.eq_ignore_ascii_case("revert"))
        {
            out.push(decl);
            continue;
        }
        let keyword = keyword.to_ascii_lowercase();
        let rolled_back: Box<dyn Fn(&MatchedDecl<'_>) -> bool> = match keyword.as_str() {
            // Author and inline declarations both roll back to the user-agent origin.
            "revert" => {
                let origin = decl.origin;
                Box::new(move |d| d.origin >= origin.min(1))
            }
            "revert-layer" => {
                let (origin, layer) = (decl.origin, decl.layer);
                Box::new(move |d| d.origin == origin && d.layer == layer)
            }
            "revert-rule" => {
                let rule = decl.rule;
                Box::new(move |d| d.rule == rule)
            }
            _ => {
                out.push(decl);
                continue;
            }
        };
        out.retain(|d| d.property != decl.property || !rolled_back(d));
    }
    out
}
