//! Style invalidation: which elements a document change can restyle.
//!
//! [`Dependencies`] collects what the selectors of all style sheets look at. A change of
//! anything else restyles only the element itself and what inherits from it. The answers may
//! cover too much, never too little.
//!
//! Reference (concepts, not code): Stylo `invalidation/element/invalidation_map.rs` and
//! `restyle_hints.rs`. Stylo finds the dependent elements one by one; here a change that a
//! selector looks at restyles the contents of the parent, which holds all siblings.
#![forbid(unsafe_code)]
use std::collections::HashSet;
use wega_css_selectors::{Combinator, ComplexSelector, SimpleSelector};

mod states;
pub use states::State;
use states::{StateRule, Subject};

/// The elements a change can restyle, always with all of their descendants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Nothing,
    /// The changed element.
    Element,
    /// The parent of the changed element.
    Parent,
    Document,
}

/// Where a selector stands.
#[derive(Clone, Default)]
struct Place {
    in_has: bool,
    /// The selector, or one around it, looks at siblings.
    beside: bool,
    /// What the selectors around it ask of the same element.
    subject: Subject,
}

#[derive(Debug, Clone, Default)]
struct Names {
    ids: HashSet<String>,
    classes: HashSet<String>,
    /// Lowercase local names.
    attributes: HashSet<String>,
}

/// What a set of selectors depends on.
#[derive(Debug, Clone, Default)]
pub struct Dependencies {
    names: Names,
    /// The part of it inside `:has()`, which looks from any ancestor or sibling.
    in_has: Names,
    has: bool,
    empty: bool,
    /// The position among siblings, or the siblings themselves.
    siblings: bool,
    states: Vec<StateRule>,
    /// Pseudo-classes for the live value of a form control.
    pub controls: bool,
}

impl Dependencies {
    pub fn add(&mut self, selector: &ComplexSelector) {
        self.collect(selector, &Place::default());
    }

    fn collect(&mut self, selector: &ComplexSelector, place: &Place) {
        let sibling =
            |c: &Option<Combinator>| matches!(c, Some(Combinator::Adjacent | Combinator::Sibling));
        let looks = selector.items.iter().any(|(_, c)| sibling(c));
        self.siblings |= looks;
        for (index, (compound, _)) in selector.items.iter().enumerate() {
            // Only the last compound is about the element that the selector around it is about.
            let last = index + 1 == selector.items.len();
            let outer = if last {
                place.subject.clone()
            } else {
                Subject::default()
            };
            let place = Place {
                in_has: place.in_has,
                beside: place.beside || looks,
                subject: outer.and(compound),
            };
            for part in &compound.components {
                if let Some(state) = State::of(part) {
                    let scope = match (place.in_has, place.beside) {
                        (true, _) => Scope::Document,
                        (_, true) => Scope::Parent,
                        _ => Scope::Element,
                    };
                    let subject = place.subject.clone();
                    let rule = StateRule {
                        state,
                        subject,
                        scope,
                    };
                    if !self.states.contains(&rule) {
                        self.states.push(rule);
                    }
                }
                self.part(part, &place);
            }
        }
    }

    fn part(&mut self, part: &SimpleSelector, place: &Place) {
        let in_has = place.in_has;
        use SimpleSelector as S;
        let attributes: &[&str] = match part {
            S::Class(class) => {
                self.insert(in_has, |names| &mut names.classes, class);
                &[]
            }
            S::Id(id) => {
                self.insert(in_has, |names| &mut names.ids, id);
                &[]
            }
            S::AttrPresent(name) | S::AttrEquals(name, _) | S::AttrMatch(name, ..) => {
                // A prefixed name (`ns|name`) counts by its local part.
                let local = name.rsplit('|').next().unwrap_or(name);
                let local = local.to_ascii_lowercase();
                self.insert(in_has, |names| &mut names.attributes, &local);
                &[]
            }
            S::FirstChild | S::LastChild | S::OnlyChild | S::NthChild(..) | S::NthOfType(..) => {
                self.siblings = true;
                &[]
            }
            S::Is(list) | S::Where(list) | S::Not(list) => {
                for selector in list {
                    self.collect(selector, place);
                }
                &[]
            }
            S::NthChildOf(_, _, _, list) => {
                self.siblings = true;
                let place = Place {
                    in_has,
                    beside: true,
                    subject: Subject::default(),
                };
                for selector in list {
                    self.collect(selector, &place);
                }
                &[]
            }
            S::Has(list) => {
                self.has = true;
                let place = Place {
                    in_has: true,
                    ..Default::default()
                };
                for (_, selector) in list {
                    self.collect(selector, &place);
                }
                &[]
            }
            S::Checked => {
                self.controls = true;
                &["checked", "selected", "type"]
            }
            S::PlaceholderShown => {
                self.controls = true;
                &["placeholder", "value", "type"]
            }
            S::Empty => {
                self.empty = true;
                &[]
            }
            S::Disabled | S::Enabled => &["disabled"],
            S::Link => &["href"],
            S::Lang(_) => &["lang"],
            S::Optional => &["required", "type"],
            S::ReadOnly(_) => &["readonly", "disabled", "contenteditable", "type"],
            // `states` has the first four. A pseudo-element follows its element; the others
            // look at nothing that changes.
            S::Hover
            | S::Focus
            | S::FocusWithin
            | S::Active
            | S::Universal
            | S::Type(_)
            | S::Namespace(_)
            | S::Root
            | S::Scope
            | S::Never
            | S::PseudoElement(_) => &[],
        };
        for name in attributes {
            self.insert(in_has, |names| &mut names.attributes, name);
        }
    }

    fn insert(&mut self, in_has: bool, set: fn(&mut Names) -> &mut HashSet<String>, name: &str) {
        set(&mut self.names).insert(name.to_owned());
        if in_has {
            set(&mut self.in_has).insert(name.to_owned());
        }
    }

    /// The scope of a change of the attribute `name`. The old value matters for `class` and
    /// `id`; without it any class or id may have changed.
    pub fn attribute(&self, name: &str, old: Option<&str>, new: Option<&str>) -> Scope {
        let name = name.to_ascii_lowercase();
        let looks = |names: &Names| {
            if names.attributes.contains(&name) {
                return true;
            }
            let (known, list) = match name.as_str() {
                "class" => (&names.classes, true),
                "id" => (&names.ids, false),
                _ => return false,
            };
            let Some(old) = old else {
                return !known.is_empty();
            };
            let values = |value: &str| -> HashSet<String> {
                if list {
                    value.split_ascii_whitespace().map(str::to_owned).collect()
                } else {
                    HashSet::from([value.to_owned()])
                }
            };
            let (old, new) = (values(old), values(new.unwrap_or_default()));
            old.symmetric_difference(&new).any(|v| known.contains(v))
        };
        if looks(&self.in_has) {
            Scope::Document
        } else if looks(&self.names) {
            Scope::Parent
        } else {
            Scope::Element
        }
    }

    /// The scope if an element with this tag, id and class attribute gains or loses `state`.
    pub fn state(&self, state: State, tag: &str, id: Option<&str>, class: Option<&str>) -> Scope {
        let scopes = self.states.iter().map(|r| r.scope(state, tag, id, class));
        scopes.max().unwrap_or(Scope::Nothing)
    }

    /// The scope, from the parent, of a change of its children. Children that are new there
    /// need a style in any case.
    pub fn children(&self) -> Scope {
        if self.has {
            Scope::Document
        } else if self.empty {
            Scope::Parent
        } else if self.siblings {
            Scope::Element
        } else {
            Scope::Nothing
        }
    }

    /// The scope, from the parent, of a change of the text in it.
    pub fn text(&self) -> Scope {
        if self.empty {
            self.children()
        } else {
            Scope::Nothing
        }
    }
}

#[cfg(test)]
mod tests;
