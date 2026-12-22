//! Native selector serialization (`wega_css_selectors::serialize_selector_list`) against
//! Stylo's: for every selector in the corpus, the text Stylo serializes for `<sel> {}` (and for
//! a nested `a { <sel> {} }`) must equal the native one, and both must agree on validity.
//! Wega's extensions, which the Servo build of Stylo rejects, are checked against the
//! serialization the `selectors` crate gives them.
use super::serialize_corpus::*;
use style::context::QuirksMode;
use style::media_queries::MediaList;
use style::servo_arc::Arc;
use style::shared_lock::SharedRwLock;
use style::stylesheets::{AllowImportRules, CssRule, Origin, Stylesheet, StylesheetInDocument};
use wega_css_selectors::{
    declare_namespace, serialize_nested_selector_list, serialize_selector_list, with_namespaces,
};

const NAMESPACES: &str = "@namespace x url(http://x.test/); @namespace Up url(http://up.test/);";

/// Stylo's selector text for the first style rule of `css`, or for its first nested one.
fn stylo(css: &str, nested: bool) -> Option<String> {
    use cssparser::ToCss;
    let lock = SharedRwLock::new();
    let url = url::Url::parse("https://example.test/").unwrap();
    let sheet = Stylesheet::from_str(
        css,
        url.into(),
        Origin::Author,
        Arc::new(lock.wrap(MediaList::empty())),
        lock.clone(),
        None,
        None,
        QuirksMode::NoQuirks,
        AllowImportRules::Yes,
    );
    let guard = lock.read();
    let rules = sheet.contents(&guard).rules(&guard).to_vec();
    rules.iter().find_map(|r| {
        let CssRule::Style(style) = r else {
            return None;
        };
        let style = style.read_with(&guard);
        if !nested {
            return Some(style.selectors.to_css_string());
        }
        let children = style.rules.as_ref()?.read_with(&guard);
        children.0.iter().find_map(|r| match r {
            CssRule::Style(s) => Some(s.read_with(&guard).selectors.to_css_string()),
            _ => None,
        })
    })
}

fn native(selector: &str, prefixes: &[(Option<&str>, &str)], nested: bool) -> Option<String> {
    with_namespaces(|| {
        for (prefix, url) in prefixes {
            declare_namespace(*prefix, url);
        }
        if nested {
            serialize_nested_selector_list(selector)
        } else {
            serialize_selector_list(selector)
        }
    })
}

/// Selectors only Wega accepts (the Servo build of Stylo rejects them), with the native
/// serialization, which follows the `selectors` crate.
const EXTENSIONS: &[(&str, &str)] = &[
    // `layout.css.has-selector.enabled` is off in the Servo build.
    (":has(a)", ":has(a)"),
    (":has(> a)", ":has(> a)"),
    (":has(+ a, ~ b, c d)", ":has(+ a, ~ b, c d)"),
    ("a:has( >  b.c ,.d)", "a:has(> b.c, .d)"),
    (":has(*)", ":has(*)"),
    (":has(:is(a, :x))", ":has(:is(a, :x))"),
    (":has(&)", ":has(&)"),
    (":not(:has(a))", ":not(:has(a))"),
    // `layout.css.nth-child-of.enabled` is off in the Servo build.
    (":nth-child(2n+1 of .a)", ":nth-child(2n+1 of .a)"),
    (
        ":nth-last-child(odd of a, b)",
        ":nth-last-child(2n+1 of a, b)",
    ),
    (":nth-child(1 OF a b)", ":nth-child(1 of a b)"),
    // Pseudo-classes the Servo build does not implement.
    (":in-range", ":in-range"),
    (":target-within", ":target-within"),
    (":-webkit-autofill", ":-webkit-autofill"),
    (":DIR(LTR)", ":dir(ltr)"),
    (":host-context(a.b)", ":host-context(a.b)"),
    (":matches(a, b)", ":is(a, b)"),
    (":-webkit-any(a)", ":is(a)"),
    // Pseudo-elements the Servo build does not implement.
    ("::first-line", "::first-line"),
    (":dir(ltr)", ":dir(ltr)"),
    (":host-context(a)", ":host-context(a)"),
    (":matches(a)", ":is(a)"),
    (":First-Line", "::first-line"),
    ("::-webkit-scrollbar", "::-webkit-scrollbar"),
    ("::-WEBKIT-Thumb", "::-webkit-thumb"),
    ("::-webkit-foo(bar)", "::-webkit-foo(bar)"),
    ("::highlight( x )", "::highlight(x)"),
    ("::cue", "::cue"),
    ("::cue(a)", "::cue(a)"),
    ("::picker(select)", "::picker(select)"),
    ("::view-transition-group(*)", "::view-transition-group(*)"),
    ("::scroll-button(*)", "::scroll-button(*)"),
    ("::view-transition", "::view-transition"),
    ("::grammar-error", "::grammar-error"),
    ("::spelling-error", "::spelling-error"),
    ("::checkmark", "::checkmark"),
    ("::picker-icon", "::picker-icon"),
    ("::column", "::column"),
    ("::scroll-marker", "::scroll-marker"),
    ("::scroll-marker-group", "::scroll-marker-group"),
    (":first-line", "::first-line"),
    (":dir(rtl)", ":dir(rtl)"),
    ("::highlight(x)", "::highlight(x)"),
    ("::target-text", "::target-text"),
    ("a::first-line", "a::first-line"),
    ("*::first-line", "::first-line"),
];

/// Selectors in a `@namespace` context (`x` and `Up` declared).
const NAMESPACED: &[&str] = &[
    "x|a",
    "x|*",
    "x|*.a",
    "*|a",
    "|a",
    "*|*",
    "Up|a",
    "up|a",
    "x|A",
    "[x|a]",
    "[x|a=b i]",
    "[Up|a]",
    "[up|a]",
    "x|",
    "x |a",
    "x| a",
    ":is(x|a)",
    ":not(x|*)",
    "x|a::before",
    "x|*::before",
    "*|*::before",
    "y|a",
    "[y|a]",
];

/// Selectors with `x` as the default namespace too.
const DEFAULT_NAMESPACED: &[&str] = &[
    "a",
    "*",
    ".a",
    "*|a",
    "*|*",
    "|a",
    "x|a",
    "x|*",
    "Up|a",
    "Up|*",
    "::before",
    "*::before",
    ":is(a)",
    ":is(.a)",
    ":not(*)",
    ":host",
    ":host(.a)",
    "a .b",
    ":hover",
    "*.a",
];

/// Nested-rule selectors (`a { <sel> {} }`).
const NESTED: &[&str] = &[
    "&",
    "& b",
    "&.b",
    "b",
    ".b",
    "b c",
    "> b",
    "+ b",
    "~ b",
    ">b",
    "> b > c",
    "b &",
    "b & c",
    "&&",
    ":is(&)",
    ":is(b &)",
    ":is(b)",
    ":is(:x &)",
    ":is(:x)",
    ":not(&)",
    "& > b",
    "&:hover",
    ":hover",
    "::before",
    "&::before",
    "*",
    "*::before",
    "b, c",
    "b, &",
    "> b, ~ c",
    ".b, & .c",
    "b::before",
    "&|b",
    "> &",
    "> > b",
    ":is(b, :x(&))",
    "[a]",
    "#b",
    "& b, c",
    ":host",
    ":host(&)",
    "::part(x)",
    "::slotted(&)",
    "*|b",
    "|b",
];

const NESTED_EXTENSIONS: &[(&str, &str)] = &[
    (":has(&)", ":has(&)"),
    (":has(b)", "& :has(b)"),
    ("> b:has(c)", "& > b:has(c)"),
    (":nth-child(2 of &)", ":nth-child(2 of &)"),
    ("::first-line", "& ::first-line"),
];

fn compare(corpus: &[&str], prelude: &str, prefixes: &[(Option<&str>, &str)], nested: bool) {
    crate::document::stylo_oracle::initialize_style_parsing();
    let mut mismatches = Vec::new();
    for selector in corpus {
        let css = if nested {
            format!("{prelude} a {{ {selector} {{}} }}")
        } else {
            format!("{prelude} {selector} {{}}")
        };
        let expected = stylo(&css, nested);
        let actual = native(selector, prefixes, nested);
        if expected != actual {
            mismatches.push(format!(
                "{selector:?}: stylo {expected:?}, native {actual:?}"
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

fn check_extensions(corpus: &[(&str, &str)], nested: bool) {
    crate::document::stylo_oracle::initialize_style_parsing();
    for (selector, serialized) in corpus {
        let css = if nested {
            format!("a {{ {selector} {{}} }}")
        } else {
            format!("{selector} {{}}")
        };
        assert_eq!(stylo(&css, nested), None, "Stylo now accepts {selector:?}");
        let actual = native(selector, &[], nested);
        assert_eq!(actual.as_deref(), Some(*serialized), "{selector:?}");
    }
}

#[test]
fn selector_text_matches_stylo() {
    let corpus: Vec<&str> = CORPUS
        .iter()
        .copied()
        .filter(|s| !EXTENSIONS.iter().any(|(e, _)| e == s))
        .collect();
    compare(&corpus, "", &[], false);
}

#[test]
fn namespaced_selector_text_matches_stylo() {
    let prefixes = [
        (Some("x"), "http://x.test/"),
        (Some("Up"), "http://up.test/"),
    ];
    compare(NAMESPACED, NAMESPACES, &prefixes, false);
    let mut with_default = prefixes.to_vec();
    with_default.push((None, "http://x.test/"));
    let prelude = format!("{NAMESPACES} @namespace url(http://x.test/);");
    compare(DEFAULT_NAMESPACED, &prelude, &with_default, false);
}

#[test]
fn nested_selector_text_matches_stylo() {
    compare(NESTED, "", &[], true);
}

#[test]
fn wega_extensions_serialize_like_the_selectors_crate() {
    check_extensions(EXTENSIONS, false);
    check_extensions(NESTED_EXTENSIONS, true);
}
