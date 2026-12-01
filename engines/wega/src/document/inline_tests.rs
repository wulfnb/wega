//! Native CSSOM values against Stylo: for every longhand, each value in a corpus of edge
//! cases must serialize exactly as Stylo serializes it, or be left to Stylo (unported).
use super::*;
use wega_css_parser::{
    ValueEngine,
    properties_table::{KEYWORD_TYPES, LONGHANDS},
};

/// Marks values the native engine does not handle, so only native results are compared.
struct Unported;
const UNPORTED: &str = "\u{0}unported";
impl ValueEngine for Unported {
    fn parse(&self, _: &str, _: &str) -> Option<Vec<(String, String)>> {
        Some(vec![(UNPORTED.into(), String::new())])
    }
    fn serialize_shorthand(&self, _: &str, _: &[&str]) -> Option<String> {
        None
    }
}

const CORPUS: &[&str] = &[
    "0",
    "1",
    "-1",
    "2",
    "1.5",
    "-0.5",
    "1e3",
    "1000",
    "1001",
    "0.0001",
    "10px",
    "-10px",
    "0px",
    "1.25EM",
    "3rem",
    "2vw",
    "1q",
    "5%",
    "-5%",
    "0%",
    "150%",
    "1s",
    "-2ms",
    "0s",
    "1deg",
    "1fr",
    "calc(1px)",
    "calc(1px + 2%)",
    "min(1px, 2px)",
    "auto",
    "none",
    "normal",
    "AUTO",
    "Normal",
    "hidden",
    "solid",
    "dotted",
    "inset",
    "center",
    "left",
    "right",
    "top",
    "bottom",
    "left 10px",
    "right -5%",
    "center center",
    "10px 20px",
    "10px 10px",
    "1px 2px 3px",
    "red",
    "RED",
    "transparent",
    "currentColor",
    "#abc",
    "#abcd",
    "#aabbcc",
    "#aabbcc80",
    "#12345",
    "rgb(1,2,3)",
    "rgba(1, 2, 3, 0.5)",
    "rgb(1 2 3 / 50%)",
    "rgb(10% 20% 30%)",
    "rgb(none 2 3)",
    "rgb(300 -2 3.5)",
    "hsl(120 50% 50%)",
    "hsla(120deg, 50%, 50%, .3)",
    "hsl(0.5turn 10% 20% / 0)",
    "hwb(90 10% 20%)",
    "lab(50% 20 -30)",
    "lch(50 30 270 / 0.4)",
    "oklab(0.5 0.1 -0.1)",
    "oklch(60% 0.2 120deg)",
    "color(srgb 0.1 0.2 0.3)",
    "color(display-p3 1 0 0 / 50%)",
    "color(xyz-d65 0.2 0.3 0.4)",
    "color(rec2020 none 0.5 1)",
    "rgb(from red r g b)",
    "hsl(from #abc h s l / alpha)",
    "oklch(from blue l c h)",
    "color-mix(in srgb, red, blue)",
    "color-mix(in oklch longer hue, red 30%, blue)",
    "color-mix(in lab, red 10%, blue 10%)",
    "light-dark(red, blue)",
    "POINTER",
    "-moz-grab",
    "-moz-pointer",
    "url(a.png), auto",
    "url(a.png) 1 2, url('b.cur'), move",
    "url(a.png) 1, auto",
    "url(a.png)",
    "url(a.png) 1.5 -2, auto",
    "pointer, auto",
    "DISC",
    "Lower-Roman",
    "my-Style",
    "\"-\"",
    "symbols(cyclic \"*\")",
    "foo 2 bar",
    "foo -3 bar baz 4",
    "reversed(foo)",
    "reversed(foo) 3 bar",
    "reversed(none)",
    "foo reversed(bar)",
    "foo 1.5",
    "foo -2147483648",
    "foo calc(1)",
    "none 1",
    "\"en\"",
    "\"en \"",
    "\"abcde\"",
    "\"\"",
    "\"a\" \"b\"",
    "\"a\" \"b\" \"c\"",
    "\"\u{ab}\" \"\u{bb}\" '<' '>'",
    "auto-add",
    "add(2)",
    "add(-1)",
    "add(1.5)",
    "ADD(3)",
    "match-element",
    "foo bar",
    "none foo",
    "red blue",
    "red auto",
    "sub",
    "super",
    "center",
    "calc(10px)",
    "calc(10px + 5%)",
    "calc(-5px)",
    "calc(2 * 3)",
    "calc(1.5)",
    "round(1.5)",
    "min(10px, 5em)",
    "max(1px, 2%, 3vw)",
    "clamp(1px, 2em, 3rem)",
    "calc(1s + 100ms)",
    "calc(10px * 2px)",
    "calc(1px + 1)",
    "calc(1in)",
    "calc(pi * 1px)",
    "1cqw",
    "calc(1cqw)",
    "calc(10px) calc(2%)",
    "\"liga\"",
    "\"liga\" 1",
    "\"liga\" 0, \"kern\" on",
    "\"liga\" off",
    "\"liga\" 2",
    "\"liga\" -1",
    "\"liga\" 1.5",
    "\"lig\"",
    "\"wght\" 400",
    "\"wght\" 1.5, \"wdth\" -2",
    "\"wght\"",
    "'wght' 1e3",
    "currentcolor",
    "Canvas",
    "transparent",
    "rgb(1,2)",
    "hsl(1 2 3)",
    "url(a.png)",
    "url('a b.png')",
    "none, none",
    "url(a.png), none",
    "repeat-x",
    "repeat no-repeat",
    "space round",
    "cover",
    "contain",
    "auto auto",
    "10px auto",
    "border-box",
    "padding-box text",
    "text",
    "infinite",
    "2, infinite",
    "1s, 2s",
    "1s,",
    "wrap",
    "nowrap",
    "wrap-reverse",
    "balance",
    "wrap balance",
    "balance wrap-reverse",
    "wrap wrap",
    "flex",
    "inline flex",
    "block flow",
    "list-item",
    "grid",
    "contents",
    "inline-grid",
    "baseline",
    "first baseline",
    "last baseline",
    "safe center",
    "unsafe end",
    "space-between",
    "stretch",
    "legacy left",
    "flat",
    "preserve-3d",
    "static",
    "sticky",
    "nonzero",
    "evenodd",
    "context-fill-opacity",
    "context-stroke-opacity",
    "thin",
    "medium",
    "thick",
    "outset",
    "groove",
    "double",
    "-3px",
    "0.5px",
    "4",
    "8 ",
    "bold",
    "bolder",
    "lighter",
    "400",
    "0.5",
    "foo",
    "foo bar",
    "!",
    "1px !",
    "",
];

/// Deliberate differences: `(longhand, value)` Wega accepts where this Stylo build does not.
const WEGA_ONLY: &[(&str, &str)] = &[
    // Grid layout is behind a preference that is off in Stylo's Servo build; Wega lays it out.
    ("display", "grid"),
    ("display", "inline-grid"),
    // `flex-wrap: balance` is likewise behind a preference; Wega's flex layout balances lines.
    ("flex-wrap", "balance"),
    ("flex-wrap", "wrap balance"),
    ("flex-wrap", "balance wrap-reverse"),
    // Standard keywords Stylo compiles only into Gecko builds (WPT expects them valid).
    ("alignment-baseline", "alphabetic"),
    ("alignment-baseline", "ideographic"),
    ("alignment-baseline", "central"),
    ("alignment-baseline", "mathematical"),
    ("alignment-baseline", "hanging"),
    ("image-rendering", "smooth"),
    ("image-rendering", "optimizespeed"),
    ("image-rendering", "optimizequality"),
    ("pointer-events", "visiblepainted"),
    ("pointer-events", "visiblefill"),
    ("pointer-events", "visiblestroke"),
    ("pointer-events", "visible"),
    ("pointer-events", "painted"),
    ("pointer-events", "fill"),
    ("pointer-events", "stroke"),
    ("pointer-events", "all"),
    ("word-break", "break-word"),
];

#[test]
fn native_values_serialize_as_stylo_does() {
    crate::document::initialize_style_parsing();
    let stylo = StyloValues {
        url: url::Url::parse("https://example.test/").unwrap().into(),
    };
    let native = NativeFirst(Unported);
    let mut mismatches = Vec::new();
    for longhand in LONGHANDS {
        // Longhands this Stylo build does not support at all are Wega's call, not a mismatch.
        if stylo.property_id(longhand.name).is_none() {
            continue;
        }
        // Every keyword the generated table knows for this longhand, with the corpus.
        let base = longhand.value_type.rsplit("::").next().unwrap_or_default();
        let keywords = KEYWORD_TYPES
            .iter()
            .filter(|(name, _)| *name == base)
            .flat_map(|(_, variants)| variants.iter())
            .flat_map(|(keyword, aliases)| std::iter::once(keyword).chain(aliases.iter()))
            .chain(longhand.keywords.iter())
            .copied();
        for value in keywords.chain(CORPUS.iter().copied()) {
            let value = &value;
            let ours = native.parse(longhand.name, value);
            if ours
                .as_ref()
                .is_some_and(|v| v.iter().any(|(n, _)| n == UNPORTED))
            {
                continue;
            }
            if WEGA_ONLY.contains(&(longhand.name, *value)) {
                continue;
            }
            let theirs = stylo.parse(longhand.name, value);
            if ours != theirs {
                mismatches.push(format!(
                    "{}: {value:?}: native {ours:?}, Stylo {theirs:?}",
                    longhand.name
                ));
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
