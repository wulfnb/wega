//! The native CSSOM rule tree (`wega-css-cssom`) against Stylo's: for every stylesheet in a
//! corpus, each top-level rule's type and `cssText` must match, and so must the results of
//! `insertRule()` / `deleteRule()` sequences. Selectors, media lists and container
//! conditions, all native (`wega-css-selectors`, `wega-css-queries`).
use super::cssom_descriptor_corpus::DESCRIPTOR_SHEETS;
use super::*;
use wega_css_cssom::{Context, CssomError as TreeError, Namespaces, StyleSheet};
use wega_css_native_values::NativeFirst;

fn document(css: &str) -> (WegaDocument, NodeKey) {
    let html = format!("<!doctype html><style>{css}</style>");
    let doc = WegaDocument::from_html(&html, DocumentSetup::default());
    let owner = doc.stylesheet_owner_nodes().next().expect("a stylesheet");
    (doc, owner)
}

/// Stylo's top-level rules: `(type, cssText)`.
fn stylo_rules(doc: &WegaDocument, owner: NodeKey) -> Vec<(u16, String)> {
    let count = doc.stylo_rule_count(owner).unwrap_or(0);
    (0..count)
        .filter_map(|i| doc.stylo_rule_info(owner, i))
        .map(|info| (info.rule_type, info.css_text))
        .collect()
}

/// The native serializers of selectors, media lists and container conditions, with the
/// engine's value engine (native values, Stylo for values not ported).
struct NativeParts {
    values: NativeFirst<inline::StyloValues>,
}

impl Context for NativeParts {
    fn values(&self) -> &dyn wega_css_parser::ValueEngine {
        &self.values
    }
    fn selectors(&self, text: &str, nested: bool, namespaces: &Namespaces) -> Option<String> {
        wega_css_selectors::with_namespaces(|| {
            if let Some(url) = &namespaces.default {
                wega_css_selectors::declare_namespace(None, url);
            }
            for (prefix, url) in &namespaces.prefixes {
                wega_css_selectors::declare_namespace(Some(prefix), url);
            }
            if nested {
                wega_css_selectors::serialize_nested_selector_list(text)
            } else {
                wega_css_selectors::serialize_selector_list(text)
            }
        })
    }
    fn media_list(&self, text: &str) -> String {
        match wega_css_queries::media_query_list(text) {
            wega_css_queries::Specified::Parsed(css) => css.unwrap_or_default(),
            wega_css_queries::Specified::Unported => unreachable!("unported media list {text}"),
        }
    }
    fn container_condition(&self, text: &str) -> Option<String> {
        match wega_css_queries::container_condition(text) {
            wega_css_queries::Specified::Parsed(css) => css,
            wega_css_queries::Specified::Unported => unreachable!("unported container {text}"),
        }
    }
}

pub(super) const SHEETS: &[&str] = &[
    "a { color: red }",
    "a{color:red;background:blue}",
    "a, b > c { margin: 1px 2px; color: red !important }",
    "a { }",
    "a { color: red; nope: 1; width: 10px }",
    "@media screen { a { color: red } }",
    "@media screen and (min-width: 100px), print { a { color: red } b { color: blue } }",
    "@media { }",
    "@supports (display: grid) { a { display: grid } }",
    "@supports not (color: red) { }",
    "@supports (a: b) or ( color : red ) { a { color: red } }",
    "@import url(a.css);",
    "@import 'a.css' screen;",
    "@import url(a.css) layer;",
    "@import url(a.css) layer(x.y) supports(display: grid) print;",
    "@import url(a.css) supports((display: grid) and (color: red));",
    "@namespace url(http://example.com/ns);",
    "@namespace svg url(http://www.w3.org/2000/svg); svg|a { color: red }",
    "@layer a;",
    "@layer a, b.c;",
    "@layer { a { color: red } }",
    "@layer x { @layer y { a { color: red } } }",
    "@layer a, b { }",
    "@keyframes foo { from { opacity: 0 } to { opacity: 1 } }",
    "@keyframes \"foo bar\" { 50% { color: red } }",
    "@keyframes foo { 0%, 100% { color: red } 50% { color: blue !important; animation-name: x } }",
    "@keyframes none { }",
    "@-webkit-keyframes foo { 10% { width: 1px } }",
    "@container (min-width: 100px) { a { color: red } }",
    "@container card (width > 10px) { }",
    "a { color: red; &:hover { color: blue } }",
    "a { & b { color: red } color: blue }",
    "a { > b { color: red } }",
    "a { @media screen { color: red } }",
    "a { color: red; @media screen { b { color: blue } } width: 1px }",
    "a { @font-face { font-family: x } }",
    "@media screen { @supports (color: red) { a { color: red } } }",
    "a { color: red } @import url(a.css); b { color: blue }",
    "@namespace url(x); @import url(a.css);",
    "@charset \"utf-8\"; a { color: red }",
    "@unknown foo { a { color: red } } b { color: blue }",
    "a { color: red } } b { color: blue }",
    "@layer a; @import url(a.css); a { color: red }",
    "a { --x: 1px; --y: { a: b }; color: var(--x) }",
    "a { margin: 1px; margin-top: 2px }",
    "a { background: red; background-color: blue !important }",
];

fn tree(css: &str, cx: &NativeParts) -> StyleSheet {
    StyleSheet::parse(css, cx)
}

fn native_rules(sheet: &StyleSheet, cx: &NativeParts) -> Vec<(u16, String)> {
    sheet
        .rules
        .iter()
        .map(|r| (r.rule_type(), r.to_css(cx)))
        .collect()
}

fn parts(doc: &WegaDocument) -> NativeParts {
    NativeParts {
        values: NativeFirst(inline::StyloValues {
            url: doc.url().clone().into(),
        }),
    }
}

/// Sheets whose rule tree is still [`wega_css_cssom::CssRule::Unported`], with the reason;
/// every other sheet of the corpus must be native.
const UNPORTED: &[&str] = &[
    // The transform data types of `@property` initial values are not ported.
    r#"@property --x { syntax: '<transform-list>+'; inherits: false; initial-value: none }"#,
    r#"@property --x { syntax: '<transform-function>'; inherits: false; initial-value: scale(2) }"#,
    // Math functions in descriptor values are not ported.
    r#"@font-face { font-weight: calc(100 + 200) }"#,
    r#"@property --x { syntax: '<length>'; inherits: false; initial-value: calc(1px + 2px) }"#,
    // Substitution functions in an initial value are not ported.
    r#"@property --x { syntax: '*'; inherits: false; initial-value: var(--y) }"#,
];

/// Wega's Stylo loader creates `@import` sheets without their media list, so Stylo drops
/// the media from `cssText`; the native tree keeps it, as CSSOM requires.
const IMPORT_MEDIA: &[&str] = &[
    "@import 'a.css' screen;",
    "@import url(a.css) layer(x.y) supports(display: grid) print;",
];

#[test]
fn native_rule_tree_matches_stylo() {
    crate::document::initialize_style_parsing();
    let mut mismatches = Vec::new();
    for css in SHEETS.iter().chain(DESCRIPTOR_SHEETS) {
        let (doc, owner) = document(css);
        let cx = parts(&doc);
        let sheet = tree(css, &cx);
        if sheet.is_unported() {
            if !UNPORTED.contains(css) {
                mismatches.push(format!("{css:?}: still unported"));
            }
            continue;
        }
        let (ours, theirs) = (native_rules(&sheet, &cx), stylo_rules(&doc, owner));
        if ours != theirs && !IMPORT_MEDIA.contains(css) {
            mismatches.push(format!("{css:?}:\n  native {ours:?}\n  Stylo  {theirs:?}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

/// An insert (`Some(rule)`) or delete (`None`) at an index.
type Edit = (Option<&'static str>, usize);

/// Each sheet with the edits applied to it in order.
const EDITS: &[(&str, &[Edit])] = &[
    (
        "a { color: red }",
        &[(Some("b { color: blue }"), 0), (Some("c {}"), 2), (None, 1)],
    ),
    (
        "a {}",
        &[
            (Some("b {}"), 5),
            (None, 3),
            (Some("not a rule"), 0),
            (Some("a {} b {}"), 0),
        ],
    ),
    (
        "a {}",
        &[
            (Some("@import url(x.css);"), 1),
            (Some("@import url(x.css);"), 0),
        ],
    ),
    (
        "@import url(x.css); a {}",
        &[
            (Some("@namespace url(y);"), 1),
            (Some("@import url(z.css);"), 2),
        ],
    ),
    (
        "@namespace url(x); a {}",
        &[(None, 0), (Some("@namespace p url(y);"), 1)],
    ),
    ("@namespace url(x);", &[(None, 0)]),
    (
        "@layer a; @import url(x.css);",
        &[
            (Some("@layer b;"), 1),
            (Some("@layer c;"), 0),
            (Some("@layer {}"), 1),
        ],
    ),
    (
        "a {}",
        &[
            (Some("@charset \"x\";"), 0),
            (Some("@media print { b {} }"), 1),
        ],
    ),
    (
        "",
        &[
            (Some("@namespace svg url(http://www.w3.org/2000/svg);"), 0),
            (Some("svg|a { color: red }"), 1),
        ],
    ),
];

#[test]
fn native_rule_edits_match_stylo() {
    crate::document::initialize_style_parsing();
    let mut mismatches = Vec::new();
    for (css, edits) in EDITS {
        let (mut doc, owner) = document(css);
        let cx = parts(&doc);
        let mut sheet = tree(css, &cx);
        for (rule, index) in edits.iter() {
            let (ours, theirs) = match rule {
                Some(rule) => (
                    sheet.insert_rule(rule, *index, &cx).map(|_| ()),
                    doc.stylo_insert_rule(owner, rule, *index).map(|_| ()),
                ),
                None => (
                    sheet.delete_rule(*index),
                    doc.stylo_delete_rule(owner, *index),
                ),
            };
            let ours = ours.map_err(TreeError::dom_exception_name);
            let theirs = theirs.map_err(|e| e.dom_exception_name());
            let (rules, stylo) = (native_rules(&sheet, &cx), stylo_rules(&doc, owner));
            if ours != theirs || rules != stylo {
                mismatches.push(format!(
                    "{css:?} {rule:?}@{index}: native {ours:?} {rules:?}\n  Stylo {theirs:?} {stylo:?}"
                ));
                break;
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

/// Every DevTools read of a sheet (rule lists at each depth, style rule declarations),
/// walking the tree from `path`, as `{:?}` lines.
fn devtools_reads(doc: &WegaDocument, owner: NodeKey, path: Vec<u32>, out: &mut Vec<String>) {
    use super::inspection::DocumentRead;
    use wega_dom::inspect::{StyleInspect, StyleItem, StyleRead, StyleReadError};
    let view = DocumentRead { doc, native: None };
    // Reads have a wall-clock budget; a loaded test machine can exceed it.
    let read = |query: StyleRead| {
        (0..10)
            .map(|_| view.read_style(&query, 0))
            .find(|page| !matches!(page, Err(StyleReadError::Timeout)))
            .expect("a read within the budget")
    };
    let page = read(StyleRead::Rules {
        owner,
        path: path.clone(),
    });
    out.push(format!("{path:?} {page:?}"));
    for item in page.map(|p| p.items).unwrap_or_default() {
        if let StyleItem::Rule(rule) = item {
            let decls = read(StyleRead::Declarations {
                owner,
                path: rule.path.clone(),
            });
            out.push(format!("{:?} {decls:?}", rule.path));
            if rule.children > 0 {
                devtools_reads(doc, owner, rule.path, out);
            }
        }
    }
}

#[test]
fn devtools_reads_native_tree_as_stylo() {
    crate::document::initialize_style_parsing();
    let mut mismatches = Vec::new();
    let nested = [
        "a {\n  color: red;\n  & b { margin: 0 }\n  c: d\n}\n\n  @media print {\n x, y { padding: 1px 2px } }",
        "@layer l { @supports (display: grid) { a { display: grid } } }",
    ];
    for css in SHEETS.iter().chain(DESCRIPTOR_SHEETS).chain(&nested) {
        let (mut doc, owner) = document(css);
        if !doc.native_trees.contains_key(&owner) {
            continue;
        }
        let mut ours = Vec::new();
        devtools_reads(&doc, owner, Vec::new(), &mut ours);
        doc.native_trees.remove(&owner);
        let mut theirs = Vec::new();
        devtools_reads(&doc, owner, Vec::new(), &mut theirs);
        if ours != theirs && !IMPORT_MEDIA.contains(css) {
            mismatches.push(format!(
                "{css:?}:\n  native {ours:#?}\n  Stylo  {theirs:#?}"
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
