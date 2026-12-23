//! Native `CSS.supports(conditionText)` against Stylo's `SupportsCondition`: every
//! condition in the corpus must evaluate the same.
use super::*;
use style::parser::ParserContext;
use style::stylesheets::supports_rule::parse_condition_or_declaration;
use style::{
    context::QuirksMode,
    stylesheets::{CssRuleType, Origin},
};
use style_traits::ParsingMode;

fn stylo_supports(url: &style::stylesheets::UrlExtraData, condition: &str) -> bool {
    let mut parser = cssparser::Parser::new(condition);
    let Ok(condition) = parser.parse_entirely(parse_condition_or_declaration) else {
        return false;
    };
    let context = ParserContext::new(
        Origin::Author,
        url,
        Some(CssRuleType::Style),
        ParsingMode::DEFAULT,
        QuirksMode::NoQuirks,
        Default::default(),
        None,
        None,
        Default::default(),
    );
    condition.eval(&context)
}

const CORPUS: &[&str] = &[
    "",
    "display: grid",
    "container-type:size",
    "container-type:scroll-state",
    "container-type: inline-size",
    "display:grid",
    "(display: grid)",
    "( display : grid )",
    "(display: grid !important)",
    "(display: grid ! important)",
    "(display: grid !IMPORTANT)",
    "(display: grid !foo)",
    "(display: grid !important x)",
    "(display: grid) and (color: red)",
    "(display: grid) or (colour: red)",
    "(display: grid) and (color: red) or (width: 1px)",
    "not (display: grid)",
    "not (display: nope)",
    "not(display: grid)",
    "not display: grid",
    "(not (display: grid))",
    "((display: grid) and (color: red))",
    "(display: grid) and ((color: red) or (x: y))",
    "(display: nope)",
    "(nope: grid)",
    "(display:)",
    "(--x: )",
    "(--x:)",
    "(--x: a b c)",
    "(--x: {a})",
    "(--x: a;b)",
    "--x: 1",
    "(color: var(--x))",
    "(color: var(--x) !important)",
    "(color: initial)",
    "(color: INHERIT)",
    "(-webkit-transform: none)",
    "(margin: 1px 2px)",
    "(margin: 1px 2px 3px 4px 5px)",
    "(font: 12px serif)",
    "(background: red url(a.png))",
    "(width: calc(1px + 2%))",
    "(color: rgb(1 2 3 / 50%))",
    "(color: color-mix(in srgb, red, blue))",
    "(grid-template-columns: repeat(2, 1fr))",
    "selector(a)",
    "selector(a > b)",
    "selector(a, b)",
    "selector(:hover)",
    "selector(::before)",
    "selector(:is(a, b))",
    "selector(:nope)",
    "selector(:is(a, :nope))",
    "selector(::-webkit-unknown-pseudo-element)",
    "selector(:is(::after))",
    "selector(:where(::first-line))",
    "selector(:has(:has(.a)))",
    "selector(:has(:is(:has(.a))))",
    "selector(::before)",
    "selector(a::after)",
    "selector(:where(:nope))",
    "selector(:not(:nope))",
    "selector(a:hover::before)",
    "selector(svg|a)",
    "selector(*|a)",
    "selector()",
    "selector(a) and (display: grid)",
    "at-rule(@media)",
    "at-rule(@container)",
    "at-rule(@page)",
    "at-rule(@scope)",
    "at-rule(@property)",
    "at-rule(@nope)",
    "at-rule(media)",
    "at-rule(@media, @page)",
    "named-feature(single-axis-scroll-container)",
    "named-feature(nope)",
    "font-tech(color-colrv1)",
    "font-format(woff2)",
    "foo(bar)",
    "(foo bar)",
    "(foo) or (display: grid)",
    "foo",
    "display",
    "(display)",
    "(display: grid",
    "(display: grid) and",
    "and (display: grid)",
    "(display: grid) AND (color: red)",
    "(display: grid) andx (color: red)",
    "(display: grid)(color: red)",
    "(display: grid) or not (color: red)",
    "[display: grid]",
    "(display: 'unterminated",
    "(display: grid; color: red)",
    "display: grid; color: red",
];

/// Wega's native selector engine implements `:has()`, which this Stylo build leaves off.
const WEGA_ONLY: &[&str] = &["selector(:has(a))", "selector(a:has(> b))"];

#[test]
fn native_supports_matches_stylo() {
    crate::document::stylo_oracle::initialize_style_parsing();
    let doc = WegaDocument::from_html("", DocumentSetup::default());
    let url: style::stylesheets::UrlExtraData = doc.url().clone().into();
    let mismatches: Vec<String> = CORPUS
        .iter()
        .filter(|c| !WEGA_ONLY.contains(c))
        .filter_map(|c| {
            let (ours, theirs) = (doc.css_supports_condition(c), stylo_supports(&url, c));
            (ours != theirs).then(|| format!("{c:?}: native {ours}, Stylo {theirs}"))
        })
        .collect();
    for c in WEGA_ONLY {
        assert!(doc.css_supports_condition(c), "{c}");
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

/// `@supports` preludes serialize as Stylo serializes a `SupportsCondition`.
#[test]
fn native_supports_serialize_as_stylo_does() {
    use style::stylesheets::supports_rule::SupportsCondition;
    use style_traits::ToCss;
    let extra = [
        "( color : red )",
        "(color:red)  and  (width:1px)",
        "not ( display : grid ) ",
        "(a /* c */ b)",
        "foo( bar )",
        "selector( a  >  b )",
        "at-rule( @MEDIA )",
        "NAMED-FEATURE(Single-Axis-Scroll-Container)",
        "((x: y) or (z: w)) and not (q: r)",
    ];
    let mut mismatches = Vec::new();
    for text in CORPUS.iter().chain(extra.iter()) {
        let theirs = cssparser::Parser::new(text)
            .parse_entirely(|p| SupportsCondition::parse(p))
            .ok()
            .map(|c| c.to_css_string());
        let ours = wega_css_supports::Condition::parse(text).map(|c| c.to_css());
        if ours != theirs {
            mismatches.push(format!("{text:?}: native {ours:?}, Stylo {theirs:?}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
