//! The native CSSOM rule tree (`wega-css-cssom`) against Stylo's: for every stylesheet in a
//! corpus, each top-level rule's type and `cssText` must match, and so must the results of
//! `insertRule()` / `deleteRule()` sequences. Selectors, media lists and container
//! conditions, all native (`wega-css-selectors`, `wega-css-queries`).
use super::cssom::NativeContext;
use super::cssom_descriptor_corpus::DESCRIPTOR_SHEETS;
use super::stylo_oracle::StyloSheet;
use super::*;
use wega_css_cssom::{CssomError as TreeError, StyleSheet};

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

fn native_rules(sheet: &StyleSheet) -> Vec<(u16, String)> {
    sheet
        .rules
        .iter()
        .map(|r| (r.rule_type(), r.to_css(&NativeContext)))
        .collect()
}

/// The oracle's loader creates `@import` sheets without their media list, so Stylo drops
/// the media from `cssText`; the native tree keeps it, as CSSOM requires.
const IMPORT_MEDIA: &[&str] = &[
    "@import 'a.css' screen;",
    "@import url(a.css) layer(x.y) supports(display: grid) print;",
];

#[test]
fn native_rule_tree_matches_stylo() {
    let mut mismatches = Vec::new();
    for css in SHEETS.iter().chain(DESCRIPTOR_SHEETS) {
        let ours = native_rules(&StyleSheet::parse(css, &NativeContext));
        let theirs = StyloSheet::parse(css).rules();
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
    let mut mismatches = Vec::new();
    for (css, edits) in EDITS {
        let mut stylo = StyloSheet::parse(css);
        let mut sheet = StyleSheet::parse(css, &NativeContext);
        for (rule, index) in edits.iter() {
            let (ours, theirs) = match rule {
                Some(rule) => (
                    sheet.insert_rule(rule, *index, &NativeContext).map(|_| ()),
                    stylo.insert(rule, *index),
                ),
                None => (sheet.delete_rule(*index), stylo.delete(*index)),
            };
            let ours = ours.map_err(TreeError::dom_exception_name);
            let (rules, expected) = (native_rules(&sheet), stylo.rules());
            if ours != theirs || rules != expected {
                mismatches.push(format!(
                    "{css:?} {rule:?}@{index}: native {ours:?} {rules:?}\n  Stylo {theirs:?} {expected:?}"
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
/// walking the tree from `path`, one line per rule or declaration.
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
            .expect("a page")
            .items
    };
    for item in read(StyleRead::Rules {
        owner,
        path: path.clone(),
    }) {
        let StyleItem::Rule(rule) = item else {
            continue;
        };
        let at = rule.source.map(|s| (s.line, s.column));
        out.push(format!(
            "{:?} {} {:?} {at:?}",
            rule.path,
            rule.kind,
            rule.selector.unwrap_or_default()
        ));
        for item in read(StyleRead::Declarations {
            owner,
            path: rule.path.clone(),
        }) {
            if let StyleItem::Declaration(decl) = item {
                out.push(format!("  {}: {}", decl.name, decl.value));
            }
        }
        if rule.children > 0 {
            devtools_reads(doc, owner, rule.path, out);
        }
    }
}

/// The expected lines were recorded while these reads were compared with the same walk of
/// Stylo's rule tree.
#[test]
fn devtools_reads_walk_the_rule_tree() {
    let css = "a {\n  color: red;\n  & b { opacity: 0 }\n  c: d\n}\n\n  @media print {\n x, y { gap: 1px 2px } }";
    let html = format!("<!doctype html><style>{css}</style>");
    let doc = WegaDocument::from_html(&html, DocumentSetup::default());
    let owner = doc.stylesheet_owner_nodes().next().expect("a stylesheet");
    let mut reads = Vec::new();
    devtools_reads(&doc, owner, Vec::new(), &mut reads);
    assert_eq!(
        reads,
        [
            r#"[0] style "a" Some((1, 1))"#,
            "  color: red",
            r#"[0, 0] style "& b" Some((3, 3))"#,
            "  opacity: 0",
            r#"[1] media "print" None"#,
            r#"[1, 0] style "x, y" Some((8, 2))"#,
            "  row-gap: 1px",
            "  column-gap: 2px",
        ]
    );
}

/// The HTML parser appends a `<style>` element's text in pieces; the sheet is parsed for
/// the empty element, the first piece and when the element closes, not for each piece.
#[test]
fn a_style_element_is_not_parsed_for_every_piece_of_text() {
    let css = "a { color: red }\n".repeat(200);
    let doc = WegaDocument::from_html(
        &format!("<!doctype html><style>{css}</style>"),
        DocumentSetup::default(),
    );
    let owner = doc.stylesheet_owner_nodes().next().expect("a stylesheet");
    assert_eq!(doc.stylesheet_rule_count(owner), Some(200));
    assert!(
        doc.stylesheet_generation() <= 3,
        "parsed {} times",
        doc.stylesheet_generation()
    );
}
