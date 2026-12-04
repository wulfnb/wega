//! The native cascade's sheet built from the rule tree (`wega_css_cssom::StyleSheet::cascade`)
//! against the cascade parsing the same text (`wega_css_parser::StyleSheet::parse`), over the
//! CSSOM corpora and the `<style>` sheets of the real-site fixtures.
//!
//! The tree's selectors and media lists are serialized and parsed again, so a redundant `*`
//! in a compound or `all and` in a query can drop out, with the same meaning. Two
//! differences are intended, because the tree follows Stylo:
//! - a rule whose selectors all use a `-webkit-` pseudo-element Stylo rejects (such as
//!   `::-webkit-scrollbar-thumb:hover`) is dropped; it never matched an element;
//! - invalid `@property` rules register nothing (CSS Properties and Values API 1 §3), and
//!   `@property` registrations are not compared;
//! - `@font-face` descriptors are validated and serialized as Stylo does (`font-weight: 4e2`
//!   is `400`, a family list or an unsupported `format()` is invalid), so faces are compared
//!   by family and sources, which fonts load by, outside the descriptor corpus, which is
//!   mostly such edge cases;
//! - a media feature the text parser could not read (`Unknown`, such as one with `calc()`)
//!   is parsed from the tree's serialization.
use super::cssom_descriptor_corpus::DESCRIPTOR_SHEETS;
use super::cssom_tree_tests::SHEETS;
use super::*;

/// A rule as the cascade sees it, without redundant `*` and `all`.
fn normalized(rule: &wega_css_parser::Rule) -> String {
    format!("{rule:?}").replace("Universal, ", "").replace(
        "negated: false, media_type: Some(All)",
        "negated: false, media_type: None",
    )
}

/// Whether every selector of `rule` uses a `-webkit-` pseudo-element.
fn webkit_pseudo_element(rule: &wega_css_parser::Rule) -> bool {
    rule.selectors.iter().all(|s| {
        s.items.iter().any(|(compound, _)| {
            compound.components.iter().any(|c| {
                matches!(c, wega_css_selectors::SimpleSelector::PseudoElement(name)
                    if name.starts_with("-webkit-"))
            })
        })
    })
}

/// The `<style>` contents of the site fixtures.
fn site_sheets() -> Vec<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut sheets = Vec::new();
    for dir in ["site_corpus", "real_world"] {
        let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "html") {
                continue;
            }
            let html = std::fs::read_to_string(&path).unwrap_or_default();
            let mut rest = html.as_str();
            while let Some(open) = rest.find("<style") {
                let Some(body) = rest[open..].find('>').map(|i| open + i + 1) else {
                    break;
                };
                let Some(close) = rest[body..].find("</style>").map(|i| body + i) else {
                    break;
                };
                sheets.push(rest[body..close].to_owned());
                rest = &rest[close..];
            }
        }
    }
    sheets
}

#[test]
fn cascade_from_tree_matches_cascade_from_text() {
    crate::document::initialize_style_parsing();
    let doc = WegaDocument::from_html("<!doctype html>", DocumentSetup::default());
    let sites = site_sheets();
    assert!(sites.len() > 5, "site fixtures have <style> sheets");
    let (mut compared, mut mismatches) = (0, Vec::new());
    let sheets = SHEETS
        .iter()
        .chain(DESCRIPTOR_SHEETS)
        .map(|s| s.to_string())
        .chain(sites);
    for css in sheets {
        let cx = doc.native_context();
        let tree = wega_css_cssom::StyleSheet::parse(&css, &cx);
        if tree.is_unported() || cx.unported.get() {
            continue;
        }
        compared += 1;
        let (native, mut text) = (tree.cascade(), wega_css_parser::StyleSheet::parse(&css));
        let native_rules: Vec<_> = native.rules.iter().map(normalized).collect();
        text.rules
            .retain(|r| !webkit_pseudo_element(r) || native_rules.contains(&normalized(r)));
        let short: String = css.chars().take(160).collect();
        if native.rules.len() != text.rules.len() {
            let i = native
                .rules
                .iter()
                .zip(&text.rules)
                .position(|(a, b)| a.selectors != b.selectors)
                .unwrap_or(native.rules.len().min(text.rules.len()));
            mismatches.push(format!(
                "{short}\n  rule count {} != {}, first difference at {i}:\n  tree {:?}\n  text {:?}",
                native.rules.len(),
                text.rules.len(),
                native.rules.get(i).map(|r| &r.selectors),
                text.rules.get(i).map(|r| &r.selectors),
            ));
            continue;
        }
        if let Some((i, (a, b))) =
            native
                .rules
                .iter()
                .zip(&text.rules)
                .enumerate()
                .find(|(_, (a, b))| {
                    normalized(a) != normalized(b) && !format!("{:?}", b.media).contains("Unknown(")
                })
        {
            mismatches.push(format!("{short}\n  rule {i}:\n  tree {a:?}\n  text {b:?}"));
            continue;
        }
        let faces = |s: &wega_css_parser::StyleSheet| {
            s.font_faces
                .iter()
                .map(|f| (f.font_family.clone(), f.src.clone()))
                .collect::<Vec<_>>()
        };
        if !DESCRIPTOR_SHEETS.contains(&css.as_str()) && faces(&native) != faces(&text) {
            mismatches.push(format!(
                "{short}\n  font faces {:?} != {:?}",
                native.font_faces, text.font_faces
            ));
        }
    }
    assert!(compared > 100, "only {compared} sheets compared");
    assert!(
        mismatches.is_empty(),
        "{} of {compared} sheets differ:\n{}",
        mismatches.len(),
        mismatches.join("\n\n")
    );
}
