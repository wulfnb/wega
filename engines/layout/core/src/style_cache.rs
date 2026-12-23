//! Computed styles kept from one flush to the next.
//!
//! A change of the document makes the styles stale that it can affect (`wega-css-invalidation`);
//! the box tree reuses all others. A stale element makes its descendants stale, which inherit
//! from it.
//!
//! Reference (concepts, not code): Stylo `traversal.rs` and `data.rs` (`RestyleData`).
use crate::*;
use std::collections::{HashMap, HashSet};
pub use wega_css_invalidation::State;
use wega_css_invalidation::{Dependencies, Scope};
use wega_dom::{
    DocumentView, NodeKey, NodeView,
    changes::{Change, ChangeKind},
};
use wega_style::user_agent;

#[derive(Default)]
pub struct StyleCache {
    /// The styles of the elements in the last box tree, with the parent they had.
    elements: HashMap<NodeKey, (Option<NodeKey>, SharedStyle)>,
    /// The styles of the generated boxes in it, by their own key.
    generated: HashMap<NodeKey, SharedStyle>,
    /// The elements to style anew, with their descendants.
    stale: HashSet<NodeKey>,
    dependencies: Dependencies,
    /// The elements with a state in the last box tree.
    states: HashSet<(State, NodeKey)>,
    /// Elements styled for the last box tree.
    pub styled: usize,
}

impl StyleCache {
    /// Forget all styles: style sheets, media features or anything else may have changed.
    pub fn clear(&mut self) {
        self.elements.clear();
        self.generated.clear();
        self.stale.clear();
    }

    /// Start over with these style sheets.
    pub fn set_sheets(&mut self, sheets: &[&StyleSheet]) {
        self.clear();
        self.dependencies = Dependencies::default();
        for sheet in sheets.iter().copied().chain([user_agent()]) {
            for selector in sheet.rules.iter().flat_map(|rule| &rule.selectors) {
                self.dependencies.add(selector);
            }
        }
    }

    /// The elements that have a state now: under the pointer, focused or active.
    pub fn set_states<D: DocumentView>(&mut self, doc: &D, states: HashSet<(State, NodeKey)>) {
        let old = std::mem::replace(&mut self.states, states);
        let changed: Vec<_> = old.symmetric_difference(&self.states).copied().collect();
        for (state, key) in changed {
            let Some(node) = doc.node(key) else {
                continue;
            };
            let Some(name) = node.element_name() else {
                continue;
            };
            let (id, class) = (node.attr("id"), node.attr("class"));
            let scope = self.dependencies.state(state, name.local, id, class);
            self.mark(doc, scope, Some(key));
        }
    }

    /// The live value of a form control changed.
    pub fn controls_changed(&mut self) {
        if self.dependencies.controls {
            self.clear();
        }
    }

    pub fn document_changed<'a, D: DocumentView>(
        &mut self,
        doc: &D,
        changes: impl Iterator<Item = &'a Change>,
    ) {
        for change in changes {
            // Whatever left the document is not in the next box tree.
            let Some(node) = doc.node(change.key) else {
                continue;
            };
            let (scope, at) = match &change.kind {
                ChangeKind::Children => (self.dependencies.children(), Some(change.key)),
                ChangeKind::Text => (self.dependencies.text(), node.parent()),
                ChangeKind::Attribute(name, old) => {
                    let scope = self
                        .dependencies
                        .attribute(name, old.as_deref(), node.attr(name));
                    (scope, Some(change.key))
                }
                ChangeKind::Attributes => (Scope::Document, None),
            };
            self.mark(doc, scope, at);
        }
    }

    /// Make the styles stale that a change at the node `at` affects.
    fn mark<D: DocumentView>(&mut self, doc: &D, scope: Scope, at: Option<NodeKey>) {
        let stale = match scope {
            Scope::Nothing => None,
            Scope::Element => at,
            Scope::Parent => at.and_then(|key| doc.node(key)?.parent().or(Some(key))),
            Scope::Document => return self.clear(),
        };
        self.stale.extend(stale);
    }
}

/// The styles of one box tree while it is built.
pub(crate) struct Styles<'a> {
    cache: &'a mut StyleCache,
    old: StyleCache,
    /// Prepares each new style for layout.
    finish: &'a dyn Fn(&mut SharedStyle),
}

impl<'a> Styles<'a> {
    pub(crate) fn new(cache: &'a mut StyleCache, finish: &'a dyn Fn(&mut SharedStyle)) -> Self {
        let old = StyleCache {
            elements: std::mem::take(&mut cache.elements),
            generated: std::mem::take(&mut cache.generated),
            stale: std::mem::take(&mut cache.stale),
            ..Default::default()
        };
        cache.styled = 0;
        Self { cache, old, finish }
    }

    /// Whether `key` itself was marked, for nodes without a style of their own.
    pub(crate) fn is_stale(&self, key: NodeKey) -> bool {
        self.old.stale.contains(&key)
    }

    /// The style of the element `key` and whether it is new. `inherited` says so of its parent.
    pub(crate) fn element(
        &mut self,
        key: NodeKey,
        parent: Option<NodeKey>,
        inherited: bool,
        resolve: impl FnOnce() -> ComputedStyle,
    ) -> (SharedStyle, bool) {
        let known = self.old.elements.remove(&key);
        let known = known.filter(|(at, _)| !inherited && *at == parent && !self.is_stale(key));
        let (style, new) = match known {
            Some((_, style)) => (style, false),
            None => {
                self.cache.styled += 1;
                (self.finished(resolve()), true)
            }
        };
        self.cache.elements.insert(key, (parent, style.clone()));
        (style, new)
    }

    fn finished(&self, style: ComputedStyle) -> SharedStyle {
        let mut style = style.into();
        (self.finish)(&mut style);
        style
    }

    /// The style of the generated box `key`, if there is one. `new` is that of its element.
    pub(crate) fn generated(
        &mut self,
        key: NodeKey,
        new: bool,
        resolve: impl FnOnce() -> Option<ComputedStyle>,
    ) -> Option<SharedStyle> {
        let style = if new {
            resolve().map(|style| self.finished(style))
        } else {
            self.old.generated.remove(&key)
        }?;
        self.cache.generated.insert(key, style.clone());
        Some(style)
    }
}
