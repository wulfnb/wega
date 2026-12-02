use super::*;
use wega_css_parser::ValueEngine;

/// Values, selectors and media as written; `bad` selectors and containers are invalid.
struct Echo;
impl ValueEngine for Echo {
    fn parse(&self, property: &str, value: &str) -> Option<Vec<(String, String)>> {
        (value != "bad").then(|| vec![(property.to_owned(), value.to_owned())])
    }
    fn serialize_shorthand(&self, _: &str, _: &[&str]) -> Option<String> {
        None
    }
}
impl Context for Echo {
    fn values(&self) -> &dyn ValueEngine {
        self
    }
    fn selectors(&self, text: &str, _: bool, _: &Namespaces) -> Option<String> {
        (text != "bad").then(|| text.to_owned())
    }
    fn media_list(&self, text: &str) -> String {
        text.to_owned()
    }
    fn container_condition(&self, text: &str) -> Option<String> {
        (text != "bad").then(|| text.to_owned())
    }
}

fn css(sheet: &str) -> Vec<String> {
    StyleSheet::parse(sheet, &Echo)
        .rules
        .iter()
        .map(|r| r.to_css(&Echo))
        .collect()
}

#[test]
fn style_rules_and_nesting() {
    assert_eq!(
        css("a { color: red } bad {} b {}"),
        ["a { color: red; }", "b { }"]
    );
    assert_eq!(
        css("a { color: red; & b { color: blue } width: 1px }"),
        ["a {\n  color: red;\n  & b { color: blue; }\n  width: 1px;\n}"]
    );
    assert_eq!(css("a { color: bad }"), ["a { }"]);
}

#[test]
fn ordering_states() {
    assert_eq!(css("a {} @import url(x);"), ["a { }"]);
    assert_eq!(css("@layer a; @import url(x); @namespace url(y);").len(), 3);
    assert_eq!(css("@namespace url(y); @import url(x);").len(), 1);
}

#[test]
fn insert_and_delete() {
    let mut sheet = StyleSheet::parse("@import url(x); a {}", &Echo);
    assert_eq!(
        sheet.insert_rule("b {}", 0, &Echo),
        Err(CssomError::HierarchyRequest)
    );
    assert_eq!(
        sheet.insert_rule("b {}", 3, &Echo),
        Err(CssomError::IndexSize)
    );
    assert_eq!(
        sheet.insert_rule("bad {}", 1, &Echo),
        Err(CssomError::Syntax)
    );
    assert_eq!(sheet.insert_rule("b {}", 2, &Echo), Ok(2));
    assert_eq!(sheet.delete_rule(3), Err(CssomError::IndexSize));
    assert_eq!(sheet.delete_rule(0), Ok(()));
    assert_eq!(sheet.rules.len(), 2);
}
