use super::*;
use wega_css_selectors::parse_selector_list;

fn dependencies(selectors: &str) -> Dependencies {
    let mut out = Dependencies::default();
    for selector in parse_selector_list(selectors) {
        out.add(&selector);
    }
    out
}

#[test]
fn unknown_names_restyle_only_the_element() {
    let d = dependencies(".a > b, #x, [data-y=z], a:hover");
    assert_eq!(d.attribute("style", None, None), Scope::Element);
    assert_eq!(d.attribute("data-y", None, None), Scope::Parent);
    assert_eq!(d.attribute("DATA-Y", None, None), Scope::Parent);
    assert_eq!(d.children(), Scope::Nothing);
    assert_eq!(d.text(), Scope::Nothing);
    assert_eq!(dependencies("a + b").children(), Scope::Element);
    assert_eq!(dependencies("li:last-child").children(), Scope::Element);
    assert!(!d.controls);
}

#[test]
fn classes_and_ids_count_when_a_selector_names_what_changed() {
    let d = dependencies("p .a, #x ~ i");
    let class = |old, new| d.attribute("class", Some(old), Some(new));
    assert_eq!(class("a b", "a c"), Scope::Element);
    assert_eq!(class("a b", "b"), Scope::Parent);
    assert_eq!(class("", "c a"), Scope::Parent);
    assert_eq!(d.attribute("class", None, Some("c")), Scope::Parent);
    assert_eq!(d.attribute("id", Some("x"), None), Scope::Parent);
    assert_eq!(d.attribute("id", Some("y"), Some("z")), Scope::Element);
    let d = dependencies("[class~=a]");
    let changed = d.attribute("class", Some("b"), Some("c"));
    assert_eq!(changed, Scope::Parent);
}

#[test]
fn has_and_empty_reach_further() {
    let d = dependencies("div:has(> .open) p, .shut");
    let class = |old, new| d.attribute("class", Some(old), Some(new));
    assert_eq!(class("", "open"), Scope::Document);
    assert_eq!(class("", "shut"), Scope::Parent);
    assert_eq!(d.children(), Scope::Document);
    let d = dependencies("p:not(:empty) + i");
    assert_eq!(d.children(), Scope::Parent);
    assert_eq!(d.text(), Scope::Parent);
}

#[test]
fn a_state_matters_where_a_selector_with_it_could_match() {
    let d = dependencies("a:hover, .menu:hover .sub, #x:focus + p, p:not(:active), i:has(b:hover)");
    let hover = |tag, class| d.state(State::Hover, tag, None, class);
    assert_eq!(hover("a", None), Scope::Element);
    assert_eq!(hover("A", Some("z")), Scope::Element);
    assert_eq!(hover("div", Some("menus")), Scope::Nothing);
    assert_eq!(hover("div", Some("big menu")), Scope::Element);
    assert_eq!(hover("b", None), Scope::Document);
    let focus = |state, id| d.state(state, "div", Some(id), None);
    assert_eq!(focus(State::Focus, "x"), Scope::Parent);
    assert_eq!(focus(State::Focus, "y"), Scope::Nothing);
    assert_eq!(focus(State::FocusWithin, "x"), Scope::Nothing);
    // What is around `:not()` counts, but not for the ancestors inside it.
    let active = |d: &Dependencies, tag| d.state(State::Active, tag, None, None);
    assert_eq!(active(&d, "p"), Scope::Element);
    assert_eq!(active(&d, "div"), Scope::Nothing);
    let d = dependencies(".x:is(:where(.group):active *), b:is(i, u):active");
    assert_eq!(active(&d, "div"), Scope::Nothing);
    assert_eq!(active(&d, "b"), Scope::Element);
    let group = d.state(State::Active, "div", None, Some("group"));
    assert_eq!(group, Scope::Element);
    let d = dependencies("p:is(:active i)");
    assert_eq!(active(&d, "div"), Scope::Element);
    let d = dependencies("li:nth-child(2 of .a:hover)");
    assert_eq!(d.state(State::Hover, "li", None, Some("a")), Scope::Parent);
}

#[test]
fn state_pseudo_classes_follow_their_attributes() {
    let d = dependencies("input:is(:checked, :disabled), a:link, :placeholder-shown");
    for name in ["checked", "disabled", "href", "value"] {
        assert_eq!(d.attribute(name, None, None), Scope::Parent, "{name}");
    }
    assert!(d.controls);
}
