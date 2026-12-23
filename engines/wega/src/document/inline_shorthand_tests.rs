//! Native shorthands against Stylo: each value in a corpus must expand to the longhands
//! Stylo expands it to, and serializing Stylo's longhands back must give Stylo's shorthand
//! text.
use super::*;
use crate::document::stylo_oracle::{StyloValues, initialize_style_parsing};
use wega_css_parser::{ValueEngine, properties_table::SHORTHANDS};

const CORPUS: &[&str] = &[
    "",
    "perspective(-1)",
    "perspective(0)",
    "perspective(1e39)",
    "perspective(calc(500))",
    "perspective(500 1)",
    "scale(2) perspective(1.5)",
    "0",
    "1e39",
    "1e39px",
    "calc(500)",
    "auto",
    "no-ellipsis",
    "-webkit-legacy",
    "2 -webkit-legacy",
    "1px solid ButtonFace",
    "1px solid ActiveBorder",
    "Window",
    "Menu url(a)",
    "ScrollBar",
    "CanvasText 1px",
    "1e39px solid red",
    "rotate(0)",
    "rotate(-1turn) scale(1.3,1.3)",
    "translate(-50%,-50%)",
    "translateX(0) translateZ(0)",
    "perspective(500)",
    "500",
    "calc( 0.6rem / 2 )",
    "calc(1px + 10%) 2px / 3px",
    "-3",
    "perspective(500px) rotateY(10deg)",
    "initial",
    "inherit",
    "unset",
    "revert",
    "none",
    "auto",
    "normal",
    "0",
    "1",
    "1 2",
    // `-webkit-line-clamp`.
    "2 auto",
    "2.5",
    "+3",
    "NONE",
    "none 2",
    "calc(2)",
    "1 2 3",
    "10px",
    "-10px",
    "10px 20px",
    "10px 20px 30px",
    "10px 20px 30px 40px",
    "10px 20px 30px 40px 50px",
    "10px auto",
    "auto auto",
    "5% 1em",
    "10px / 20px",
    "1px 2px 3px 4px / 5px 6px",
    "red",
    "red blue",
    "solid",
    "solid red",
    "1px solid red",
    "red solid 1px",
    "thin dotted",
    "medium double currentcolor",
    "1px solid",
    "solid solid",
    "1px 2px solid",
    "auto solid red",
    "underline",
    "underline overline wavy red",
    "underline 2px dotted",
    "hidden",
    "hidden scroll",
    "visible clip",
    "contain",
    "contain none",
    "center",
    "start end",
    "center stretch",
    "baseline",
    "first baseline",
    "last baseline center",
    "safe center",
    "normal normal",
    "1 / 2",
    "1 / 2 / 3 / 4",
    "span 2 / auto",
    "a / b",
    "a",
    "1",
    "1 1",
    "1 1 0",
    "2 2 10%",
    "0 0 auto",
    "content",
    "row wrap",
    "column-reverse",
    "wrap-reverse row",
    "pre",
    "nowrap",
    "pre-wrap",
    "collapse",
    "preserve nowrap",
    "url(a.png)",
    "url(a.png) no-repeat",
    "red url(a.png) repeat-x fixed 10px 20px / cover padding-box",
    "url(a.png), red",
    "red, url(a.png)",
    "left top",
    "center center",
    "right 10px bottom 20px",
    "10px 20px, 30px 40px",
    "no-repeat center / contain",
    "border-box",
    "padding-box border-box",
    "border-box text",
    "all",
    "opacity 1s",
    "opacity 1s ease-in 2s",
    "all 1s, color 2s linear",
    "1s 2s",
    "none 1s",
    "opacity",
    "allow-discrete",
    "foo 1s infinite alternate",
    "1s foo ease-in-out 2s 3 reverse both paused",
    "foo, bar",
    "none 1s, foo",
    "inside",
    "outside square",
    "none inside",
    "url(a.png) none",
    "disc",
    "middle",
    "sub",
    "top",
    "10px 2",
    "2 10px",
    "auto 10px",
    "small-caps",
    "italic bold 12px/1.5 serif",
    "12px serif",
    "bold 12px Arial, sans-serif",
    "caption",
    "small-caps 700 condensed 10px/2 monospace",
    "round",
    "scroll",
    "fixed",
    "1px 2px 3px 4px 5px",
    "calc(1px) 2px",
    "rgb(1, 2, 3) solid",
    "1px solid rgb(1 2 3 / 50%)",
    "dotted dashed",
    "dotted dashed solid double",
    "red green blue yellow",
    "1px, 2px",
    "none / none",
    "10px / 20px",
    "[a] 10px [b] / [c] 1fr",
    "[a] [b] 10px / 20px",
    "[a] none / 10px",
    "repeat(2, 10px) / auto",
    "\"a b\" \"c d\"",
    "\"a b\" 10px \"c d\" 20px / 1fr 2fr",
    "[x] \"a\" 10px [y] [z] \"b\" [w]",
    "\"a\" [y] [z] 10px \"b\"",
    "\"a\" / repeat(2, 1fr)",
    "\"a b\" \"c\"",
    "\"a\" repeat(2, 10px)",
    "auto-flow / 10px",
    "auto-flow dense 10px / 1fr",
    "dense auto-flow / none",
    "10px / auto-flow",
    "10px / auto-flow dense 20px 30px",
    "10px / dense",
    "auto-flow 10px",
    "auto-flow auto-flow / 10px",
    "none / auto-flow",
    "repeat(auto-fill, 10px) / auto-flow",
    "subgrid / 10px",
];

#[test]
fn native_shorthands_match_stylo() {
    initialize_style_parsing();
    let stylo = StyloValues {
        url: url::Url::parse("https://example.test/").unwrap().into(),
    };
    let native = Native;
    let mut mismatches = Vec::new();
    let mut compared = 0;
    for shorthand in SHORTHANDS {
        if stylo.property_id(shorthand.name).is_none() {
            continue;
        }
        for value in CORPUS.iter().chain(super::tests::CORPUS) {
            // `block.rs` expands CSS-wide keywords before any value engine sees them.
            if ["initial", "inherit", "unset", "revert"].contains(value) {
                continue;
            }
            let theirs = stylo.parse(shorthand.name, value);
            let ours = native.parse(shorthand.name, value);
            compared += 1;
            let sorted = |v: Option<Vec<(String, String)>>| {
                v.map(|mut v| {
                    v.sort();
                    v
                })
            };
            if sorted(ours.clone()) != sorted(theirs.clone()) {
                mismatches.push(format!(
                    "parse {}: {value:?}: native {ours:?}, Stylo {theirs:?}",
                    shorthand.name
                ));
                continue;
            }
            // Serialize Stylo's own longhands back into the shorthand.
            let Some(longhands) = theirs else { continue };
            let values: Option<Vec<&str>> = shorthand
                .longhands
                .iter()
                .map(|name| {
                    longhands
                        .iter()
                        .find(|(n, _)| n == name)
                        .map(|(_, v)| v.as_str())
                })
                .collect();
            let Some(values) = values else { continue };
            // Stylo writes an infinite literal as `infinity * 1px` and a NaN never equals
            // itself, so it cannot read those longhands back.
            if values
                .iter()
                .any(|v| v.contains("infinity") || v.contains("NaN"))
            {
                continue;
            }
            let ours = native.serialize_shorthand(shorthand.name, &values);
            compared += 1;
            let theirs = stylo.serialize_shorthand(shorthand.name, &values);
            if ours != theirs {
                mismatches.push(format!(
                    "serialize {}: {values:?}: native {ours:?}, Stylo {theirs:?}",
                    shorthand.name
                ));
            }
        }
    }
    assert!(compared > 500, "only {compared} native results compared");
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
