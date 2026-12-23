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

#[test]
fn font_face_descriptors() {
    assert_eq!(
        css(
            r#"@font-face { src: bogus, url(a) format(woff2); font-stretch: 50% 50%; font-family: "x" }"#
        ),
        [r#"@font-face { font-family: "x"; src: url("a") format(woff2); font-width: 50%; }"#]
    );
    assert_eq!(
        css("@font-face { font-style: oblique 0deg 0deg; font-weight: 100 900 }"),
        ["@font-face { font-style: normal; font-weight: 100 900; }"]
    );
    assert_eq!(
        css("@font-face { font-weight: calc(1 + 2); size-adjust: calc(1px) }"),
        ["@font-face { font-weight: calc(3); }"]
    );
}

#[test]
fn property_rules() {
    assert_eq!(
        css("@property --x { initial-value: 1px; syntax: '<length>+'; inherits: TRUE }"),
        [r#"@property --x { syntax: "<length>+"; inherits: true; initial-value: 1px; }"#]
    );
    assert!(
        css("@property --x { syntax: '<length>'; inherits: false; initial-value: 1em }").is_empty()
    );
    assert!(css("@property --x { syntax: '<length>'; inherits: false }").is_empty());
    assert!(css("@property --x { syntax: '*' }").is_empty());
}

#[test]
fn font_feature_values() {
    assert_eq!(
        css(r#"@font-feature-values A, "B c" { @styleset { x: 1 2 } @swash { y: 1; y: 3 } }"#),
        ["@font-feature-values A, \"B c\" {\n@swash {\ny: 3;\n}\n@styleset {\nx: 1 2;\n}\n}"]
    );
}

#[test]
fn imports_stop_at_the_first_other_rule() {
    let urls = |css| -> Vec<String> {
        StyleSheet::imports(css, &Echo)
            .into_iter()
            .filter_map(|r| match r {
                CssRule::Import { url, .. } => Some(url),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        urls("@charset 'x'; @layer a; @import 'a'; @import url(b) print;"),
        ["a", "b"]
    );
    assert_eq!(urls("@import 'a'; @namespace url(n); @import 'b';"), ["a"]);
    assert_eq!(urls("p {} @import 'a';"), Vec::<String>::new());
    assert_eq!(urls("@bogus; @import 'a';"), ["a"]);
}

#[test]
fn dropped_parts_are_reported() {
    #[derive(Default)]
    struct Report(std::cell::RefCell<Vec<(DroppedKind, String, u32, u32)>>);
    impl Context for Report {
        fn values(&self) -> &dyn ValueEngine {
            &Echo
        }
        fn selectors(&self, text: &str, nested: bool, ns: &Namespaces) -> Option<String> {
            Echo.selectors(text, nested, ns)
        }
        fn media_list(&self, text: &str) -> String {
            Echo.media_list(text)
        }
        fn container_condition(&self, text: &str) -> Option<String> {
            Echo.container_condition(text)
        }
        fn dropped(&self, part: Dropped<'_>) {
            let (line, column) = (part.location.line, part.location.column);
            let css = part.css.trim().to_owned();
            self.0.borrow_mut().push((part.kind, css, line, column));
        }
    }
    let report = Report::default();
    StyleSheet::parse(
        "bad { x: y }\na { color: red;\n  color: bad; }\n@font-face { src: 1 }\n@keyframes k { x {} }",
        &report,
    );
    use DroppedKind::*;
    let expected = [
        (Rule, "bad {", 0, 1),
        (Declaration, "color: bad;", 2, 3),
        (FontFaceDescriptor, "src: 1", 3, 14),
        (KeyframeRule, "x {", 4, 16),
    ];
    let dropped = report.0.into_inner();
    assert_eq!(dropped.len(), expected.len(), "{dropped:?}");
    for (got, (kind, css, line, column)) in dropped.iter().zip(expected) {
        assert_eq!((got.0, got.2, got.3), (kind, line, column), "{got:?}");
        assert!(got.1.starts_with(css.trim_end_matches(" {")), "{got:?}");
    }
}
