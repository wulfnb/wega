//! Pseudo-classes that follow the pointer and the focus.
//!
//! These change often, for whole chains of ancestors. An element restyles only if a compound
//! selector with the pseudo-class could match it by its tag, id and classes.
//!
//! Reference (concepts, not code): Stylo `invalidation/element/state_and_attributes.rs`.
use crate::Scope;
use wega_css_selectors::{CompoundSelector, SimpleSelector};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Hover,
    Focus,
    FocusWithin,
    Active,
}

impl State {
    pub(crate) fn of(part: &SimpleSelector) -> Option<Self> {
        Some(match part {
            SimpleSelector::Hover => Self::Hover,
            SimpleSelector::Focus => Self::Focus,
            SimpleSelector::FocusWithin => Self::FocusWithin,
            SimpleSelector::Active => Self::Active,
            _ => return None,
        })
    }
}

/// What an element needs to match a compound selector.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Subject {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

impl Subject {
    /// These and also the names in `compound`.
    pub(crate) fn and(&self, compound: &CompoundSelector) -> Self {
        let mut all = self.clone();
        for part in &compound.components {
            match part {
                SimpleSelector::Type(tag) => all.tag = Some(tag.clone()),
                SimpleSelector::Id(id) => all.id = Some(id.clone()),
                SimpleSelector::Class(class) => all.classes.push(class.clone()),
                // Without an alternative, `:where(.group)` asks for the same as `.group`.
                SimpleSelector::Is(list) | SimpleSelector::Where(list) => {
                    if let [only] = &list[..]
                        && let Some((compound, _)) = only.items.last()
                    {
                        all = all.and(compound);
                    }
                }
                _ => {}
            }
        }
        all
    }
}

/// A compound selector with a state, and what the element that gains or loses it affects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StateRule {
    pub(crate) state: State,
    pub(crate) subject: Subject,
    pub(crate) scope: Scope,
}

impl StateRule {
    /// The scope if an element with these properties gains or loses `state`.
    pub(crate) fn scope(
        &self,
        state: State,
        tag: &str,
        id: Option<&str>,
        class: Option<&str>,
    ) -> Scope {
        let classes = class.unwrap_or_default();
        let has = |wanted: &String| classes.split_ascii_whitespace().any(|c| c == wanted);
        let subject = &self.subject;
        let tag_fits = |t: &String| t.eq_ignore_ascii_case(tag);
        let matches = self.state == state
            && subject.tag.as_ref().is_none_or(tag_fits)
            && subject.id.as_ref().is_none_or(|i| id == Some(i))
            && subject.classes.iter().all(has);
        if matches { self.scope } else { Scope::Nothing }
    }
}
