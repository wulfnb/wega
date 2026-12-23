//! Style caches. Phase 5 of the CSS engine modularization plan.
//!
//! [`SelectorMap`] buckets rules by the rightmost compound of their selectors (id, else
//! class, else tag), so the cascade only tests rules that can match an element. It returns
//! candidate rule indices in source order; callers still run full selector matching.
//!
//! [`AncestorFilter`] drops candidates whose selectors need an ancestor the element lacks.
//!
//! Reference (concepts, not code): Stylo `selector_map.rs`.
#![forbid(unsafe_code)]
mod ancestors;
pub use ancestors::AncestorFilter;
use std::collections::HashMap;
use wega_css_selectors::{ComplexSelector, SimpleSelector};

/// A selector of the rule at `index`, and what its ancestors must have.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    index: usize,
    ancestors: Box<[u32]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectorMap {
    /// Number of rules indexed; a different count means the map is stale.
    rule_count: usize,
    /// Selectors whose subject is an element.
    elements: Buckets,
    /// Selectors by the pseudo-element they end in. They never match an element itself.
    pseudo_elements: HashMap<String, Buckets>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Buckets {
    ids: HashMap<String, Vec<Entry>>,
    classes: HashMap<String, Vec<Entry>>,
    /// Lowercase local names (type selectors match ASCII case-insensitively).
    tags: HashMap<String, Vec<Entry>>,
    /// Rules with a selector that has no id, class or type in its subject.
    universal: Vec<Entry>,
}

enum Key<'a> {
    Id(&'a str),
    Class(&'a str),
    Tag(String),
    Universal,
}

fn key(selector: &ComplexSelector) -> Key<'_> {
    let Some((subject, _)) = selector.items.last() else {
        return Key::Universal;
    };
    let parts = &subject.components;
    if let Some(id) = parts.iter().find_map(|p| match p {
        SimpleSelector::Id(id) => Some(id.as_str()),
        _ => None,
    }) {
        return Key::Id(id);
    }
    if let Some(class) = parts.iter().find_map(|p| match p {
        SimpleSelector::Class(c) => Some(c.as_str()),
        _ => None,
    }) {
        return Key::Class(class);
    }
    if let Some(tag) = parts.iter().find_map(|p| match p {
        SimpleSelector::Type(t) => Some(t.to_ascii_lowercase()),
        _ => None,
    }) {
        return Key::Tag(tag);
    }
    Key::Universal
}

impl SelectorMap {
    /// Index rules, each given as its selector list, in source order.
    pub fn build<'a>(rules: impl IntoIterator<Item = &'a [ComplexSelector]>) -> Self {
        let mut map = Self::default();
        for (index, selectors) in rules.into_iter().enumerate() {
            map.rule_count = index + 1;
            for selector in selectors {
                let buckets = match selector.pseudo_element() {
                    Some(name) => map.pseudo_elements.entry(name.to_owned()).or_default(),
                    None => &mut map.elements,
                };
                let bucket = match key(selector) {
                    Key::Id(id) => buckets.ids.entry(id.to_owned()).or_default(),
                    Key::Class(c) => buckets.classes.entry(c.to_owned()).or_default(),
                    Key::Tag(t) => buckets.tags.entry(t).or_default(),
                    Key::Universal => &mut buckets.universal,
                };
                let ancestors = ancestors::required_ancestors(selector).into();
                let entry = Entry { index, ancestors };
                if bucket.last() != Some(&entry) {
                    bucket.push(entry);
                }
            }
        }
        map
    }

    /// Whether the map indexes exactly `rule_count` rules.
    pub fn covers(&self, rule_count: usize) -> bool {
        self.rule_count == rule_count
    }

    /// Indices of the rules that may match an element, or its `pseudo` element, ascending and without duplicates.
    /// `ancestors` holds the ancestors of the element, if known.
    pub fn candidates<'a>(
        &self,
        id: Option<&str>,
        classes: impl Iterator<Item = &'a str>,
        local_name: &str,
        ancestors: Option<&AncestorFilter>,
        pseudo: Option<&str>,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        let buckets = match pseudo {
            None => &self.elements,
            Some(name) => match self.pseudo_elements.get(name) {
                Some(buckets) => buckets,
                None => return out,
            },
        };
        let mut add = |entries: &[Entry]| {
            let possible = |e: &&Entry| ancestors.is_none_or(|a| a.may_match(&e.ancestors));
            out.extend(entries.iter().filter(possible).map(|e| e.index));
        };
        add(&buckets.universal);
        if let Some(rules) = id.and_then(|id| buckets.ids.get(id)) {
            add(rules);
        }
        for class in classes {
            if let Some(rules) = buckets.classes.get(class) {
                add(rules);
            }
        }
        if let Some(rules) = buckets.tags.get(&local_name.to_ascii_lowercase()) {
            add(rules);
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wega_css_selectors::parse_selector_list;

    fn map(rules: &[&str]) -> SelectorMap {
        let parsed: Vec<_> = rules.iter().map(|r| parse_selector_list(r)).collect();
        SelectorMap::build(parsed.iter().map(Vec::as_slice))
    }

    #[test]
    fn candidates_follow_the_subject_compound_in_source_order() {
        let m = map(&[
            "#main",
            ".card",
            "DIV",
            "p span.note",
            "*",
            "a, .card",
            ":hover",
        ]);
        assert!(m.covers(7));
        assert_eq!(
            m.candidates(None, ["card"].into_iter(), "div", None, None),
            vec![1, 2, 4, 5, 6]
        );
        assert_eq!(
            m.candidates(Some("main"), std::iter::empty(), "SECTION", None, None),
            vec![0, 4, 6]
        );
        assert_eq!(
            m.candidates(None, ["note"].into_iter(), "span", None, None),
            vec![3, 4, 6]
        );
        assert_eq!(
            m.candidates(None, std::iter::empty(), "a", None, None),
            vec![4, 5, 6]
        );
    }

    #[test]
    fn rules_whose_ancestors_are_missing_are_no_candidates() {
        let m = map(&[
            ".nav a",
            "#side > ul a",
            "a",
            "NAV a",
            ".x + .y a",
            ".nav a, .other a",
            ":is(.gone) a",
        ]);
        let html = AncestorFilter::default().with_element(None, std::iter::empty(), "html");
        let inside = html.with_element(Some("top"), ["nav", "y"].into_iter(), "nav");
        let find = |filter| m.candidates(None, std::iter::empty(), "a", Some(filter), None);
        assert_eq!(find(&html), vec![2, 6]);
        // The sibling `.x` is not an ancestor, so it is not asked for.
        assert_eq!(find(&inside), vec![0, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn pseudo_element_rules_are_apart() {
        let m = map(&["p::before", ".x", ".x::before, .x::after", "::placeholder"]);
        let find = |pseudo| m.candidates(None, ["x"].into_iter(), "p", None, pseudo);
        assert_eq!(find(None), vec![1]);
        assert_eq!(find(Some("before")), vec![0, 2]);
        assert_eq!(find(Some("after")), vec![2]);
        assert_eq!(find(Some("marker")), Vec::<usize>::new());
    }
}
