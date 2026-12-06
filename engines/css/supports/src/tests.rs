use super::*;

/// Supports `color` with any non-empty value and `--custom` properties, and `a`, `b` as
/// selectors.
struct Fake;
impl SupportsContext for Fake {
    fn declaration(&self, property: &str, value: &str) -> bool {
        property.starts_with("--") || (property.eq_ignore_ascii_case("color") && !value.is_empty())
    }
    fn selector(&self, selector: &str) -> bool {
        matches!(selector.trim(), "a" | "b")
    }
}

fn yes(text: &str) -> bool {
    supports(text, &Fake)
}

#[test]
fn declarations() {
    assert!(yes("color: red"));
    assert!(yes("(color: red)"));
    assert!(yes("( color : red !important )"));
    assert!(yes("(--x: )"));
    assert!(!yes("(color: red !foo)"));
    assert!(!yes("(color: red !important x)"));
    assert!(!yes("(colour: red)"));
    assert!(!yes("(color:)"));
}

#[test]
fn combinators() {
    assert!(yes("(color: red) and (color: blue)"));
    assert!(yes("(colour: red) or (color: blue)"));
    assert!(yes("not (colour: red)"));
    assert!(!yes("(color: red) and (color: blue) or (color: green)"));
    assert!(!yes("not (color: red) and (color: red)"));
    assert!(yes("((color: red) and (color: red)) or (x: y)"));
    assert!(!yes("(color: red) and"));
}

#[test]
fn functions_and_general_enclosed() {
    assert!(yes("selector(a)"));
    assert!(!yes("selector(c)"));
    assert!(yes("at-rule(@media)"));
    assert!(yes("at-rule(@CONTAINER)"));
    assert!(!yes("at-rule(@page)"));
    assert!(!yes("at-rule(media)"));
    assert!(!yes("named-feature(single-axis-scroll-container)"));
    assert!(!yes("font-tech(color-colrv1)"));
    assert!(!yes("(unknown syntax here)"));
    assert!(yes("(unknown syntax) or (color: red)"));
    assert!(!yes("foo"));
    assert!(!yes(""));
}
