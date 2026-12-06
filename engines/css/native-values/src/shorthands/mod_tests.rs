//! Tests for `shorthands`: parsing to longhands and serialization, with expectations from
//! WPT (`css/cssom/shorthand-values.html`, `css/*/parsing/*-shorthand.html`,
//! `css/css-backgrounds/parsing/*`) unless a comment says they follow Stylo instead.
use super::*;
use crate::NativeFirst;
use wega_css_parser::{DeclarationBlock, ValueEngine};

/// A fallback that marks every value it is asked to parse.
struct Never;
impl ValueEngine for Never {
    fn parse(&self, property: &str, _: &str) -> Option<Vec<(String, String)>> {
        Some(vec![(format!("fallback-{property}"), String::new())])
    }
    fn serialize_shorthand(&self, _: &str, _: &[&str]) -> Option<String> {
        Some("FALLBACK".into())
    }
}

/// The longhand values `name: value` sets; panics if unported.
fn values(name: &str, value: &str) -> Option<Vec<String>> {
    match parse_shorthand(name, value) {
        Shorthand::Parsed(parsed) => parsed.map(|v| v.into_iter().map(|(_, v)| v).collect()),
        Shorthand::Unported => panic!("{name}: {value} is unported"),
    }
}

fn unported(name: &str, value: &str) -> bool {
    matches!(parse_shorthand(name, value), Shorthand::Unported)
}

/// `name: value` parsed natively and serialized back (`style.<name>`).
fn round_trip(name: &str, value: &str) -> String {
    let values = values(name, value).unwrap_or_else(|| panic!("{name}: {value} is invalid"));
    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
    serialize_shorthand(name, &refs)
        .expect("ported")
        .unwrap_or_default()
}

/// `cssText` after parsing `css` with native values only.
fn css_text(css: &str) -> String {
    let engine = NativeFirst(Never);
    DeclarationBlock::parse(css, &engine).to_css(&engine)
}

#[test]
fn four_sides_and_two_values() {
    assert_eq!(
        values("margin", "1px 2px 3px").unwrap(),
        ["1px", "2px", "3px", "2px"]
    );
    assert_eq!(round_trip("margin", "1px 2px 3px 2px"), "1px 2px 3px");
    assert_eq!(round_trip("inset", "1px 2px 3px 4px"), "1px 2px 3px 4px");
    assert_eq!(round_trip("inset", "1px 2px 1px"), "1px 2px");
    assert_eq!(round_trip("inset", "1px 1px"), "1px");
    assert_eq!(round_trip("padding", "0 5%"), "0px 5%");
    assert_eq!(values("padding", "-1px"), None);
    assert_eq!(values("margin", "1px 2px 3px 4px 5px"), None);
    assert_eq!(values("margin", "auto foo"), None);
    assert_eq!(round_trip("border-style", "solid DOTTED"), "solid dotted");
    assert_eq!(round_trip("border-color", "red red red red"), "red");
    assert_eq!(round_trip("margin-block", "20% auto"), "20% auto");
    assert_eq!(round_trip("margin-inline", "30% 30%"), "30%");
    assert_eq!(round_trip("overflow", "scroll hidden"), "scroll hidden");
    assert_eq!(round_trip("overflow", "overlay"), "auto");
    assert_eq!(round_trip("margin", "calc(1px + 2%)"), "calc(2% + 1px)");
    // Anchor functions are invalid while anchor positioning is off, as in Stylo.
    assert_eq!(values("margin", "1px anchor-size(width)"), None);
    assert_eq!(values("margin", "1px rgb(1, 2, 3)"), None);
}

#[test]
fn borders() {
    let border = |v: &str| values("border", v).unwrap();
    assert_eq!(border("1px solid red")[..3], ["1px", "solid", "red"]);
    assert_eq!(border("red")[..3], ["medium", "none", "red"]);
    assert_eq!(border("red")[12..], ["0", "stretch", "100%", "none", "1"]);
    assert_eq!(values("border", "solid solid"), None);
    assert_eq!(values("border", "1px foo"), None);
    assert_eq!(border("1px solid rgb(1 2 3)")[2], "rgb(1, 2, 3)");
    assert!(unported("border", "1px solid rgb(calc(1) 2 3)"));
    assert_eq!(round_trip("border", "red 1px"), "1px red");
    assert_eq!(round_trip("border", "none"), "medium");
    assert_eq!(round_trip("border-top", "dotted"), "dotted");
    assert_eq!(round_trip("border-inline", "thin currentColor"), "thin");
    // WPT `css/cssom/shorthand-values.html`.
    assert_eq!(css_text("border: 1px; border-top: 1px;"), "border: 1px;");
    assert_eq!(css_text("border: 1px solid red;"), "border: 1px solid red;");
    assert_eq!(
        css_text("border: solid; border-style: dotted"),
        "border: dotted;"
    );
    assert_eq!(
        css_text("border-top: 1px; border-right: 2px; border-bottom: 3px; border-left: 4px;"),
        "border-width: 1px 2px 3px 4px; border-style: none; border-color: currentcolor;"
    );
    assert_eq!(
        css_text("border: 1px; border-top-color: red;"),
        "border-width: 1px; border-style: none; border-color: red currentcolor currentcolor; \
         border-image: none;"
    );
    assert_eq!(
        css_text("border: 1px; border-top: 2px;"),
        "border-width: 2px 1px 1px; border-style: none; border-color: currentcolor; \
         border-image: none;"
    );
}

#[test]
fn border_image_serialization() {
    let ser = |v: &[&str]| border::serialize_border_image(v);
    assert_eq!(ser(&["0", "stretch", "100%", "none", "1"]), "none");
    assert_eq!(
        ser(&["0", "round", "100%", "url(\"a\")", "1"]),
        "url(\"a\") round"
    );
    assert_eq!(ser(&["1px", "stretch", "10", "none", "1"]), "10 / / 1px");
    assert_eq!(ser(&["0", "stretch", "100%", "none", "2"]), "100% / 2");
}

#[test]
fn border_radius() {
    assert_eq!(
        values("border-radius", "1px 2px / 3px").unwrap(),
        ["1px 3px", "2px 3px", "1px 3px", "2px 3px"]
    );
    assert_eq!(
        round_trip("border-radius", "1px 2px / 3px"),
        "1px 2px / 3px"
    );
    assert_eq!(round_trip("border-radius", "5%"), "5%");
    assert_eq!(
        round_trip("border-radius", "1px 2px 3px 4px / 1px 2px 3px 4px"),
        "1px 2px 3px 4px"
    );
    assert_eq!(values("border-radius", "1px /"), None);
    assert_eq!(values("border-radius", "-1px"), None);
}

#[test]
fn gap_place_and_grid_lines() {
    assert_eq!(round_trip("gap", "normal 10px"), "normal 10px");
    assert_eq!(round_trip("gap", "5%"), "5%");
    assert_eq!(
        values("place-content", "first baseline").unwrap(),
        ["baseline", "start"]
    );
    assert_eq!(
        round_trip("place-content", "center space-between"),
        "center space-between"
    );
    assert_eq!(round_trip("place-items", "safe center"), "safe center");
    assert_eq!(
        values("place-items", "center legacy").unwrap(),
        ["center", "legacy"]
    );
    assert_eq!(
        values("place-items", "start legacy left").unwrap(),
        ["start", "legacy left"]
    );
    assert_eq!(values("place-items", "legacy"), None);
    assert_eq!(round_trip("place-self", "auto auto"), "auto");
    assert_eq!(values("place-content", "left"), None);
    // WPT `css/css-grid/parsing/grid-{area,row,column}-shorthand.html`.
    assert_eq!(values("grid-area", "a / b").unwrap(), ["a", "a", "b", "b"]);
    assert_eq!(
        values("grid-area", "1 / 2 / 3 / 4").unwrap(),
        ["1", "3", "2", "4"]
    );
    assert_eq!(values("grid-area", "auto").unwrap(), ["auto"; 4]);
    assert_eq!(values("grid-row", "one / 2").unwrap(), ["one", "2"]);
    assert_eq!(
        values("grid-row", "1 two / four 3").unwrap(),
        ["1 two", "3 four"]
    );
    assert_eq!(values("grid-column", "5 span").unwrap(), ["span 5", "auto"]);
    assert_eq!(round_trip("grid-area", "a / b / a / b"), "a / b");
    assert_eq!(round_trip("grid-area", "a"), "a");
    assert_eq!(round_trip("grid-area", "1 / 2"), "1 / 2");
    assert_eq!(round_trip("grid-area", "1 / auto / 3"), "1 / auto / 3");
    assert_eq!(round_trip("grid-row", "a / a"), "a");
    assert_eq!(round_trip("grid-row", "1 / auto"), "1");
    assert_eq!(values("grid-row", "1 / 2 / 3"), None);
    assert_eq!(values("grid-row", "1 /"), None);
}

#[test]
fn outline_columns_text_decoration() {
    assert_eq!(
        values("outline", "2px dotted blue").unwrap(),
        ["blue", "dotted", "2px"]
    );
    // Stylo writes color, style, width (WPT `shorthand-values.html` expects
    // `2px dotted blue`).
    assert_eq!(round_trip("outline", "2px dotted blue"), "blue dotted 2px");
    assert_eq!(round_trip("outline", "none"), "none");
    assert_eq!(round_trip("outline", "auto"), "auto");
    assert_eq!(values("outline", "hidden"), None);
    assert_eq!(values("columns", "auto 3").unwrap(), ["auto", "3"]);
    assert_eq!(values("columns", "10px").unwrap(), ["10px", "auto"]);
    assert_eq!(values("columns", "auto auto auto"), None);
    assert_eq!(round_trip("columns", "3 10em"), "10em 3");
    assert_eq!(round_trip("columns", "auto"), "auto");
    assert_eq!(
        values("text-decoration", "overline underline dotted").unwrap(),
        ["currentcolor", "underline overline", "dotted", "auto"]
    );
    assert_eq!(round_trip("text-decoration", "none"), "none");
    assert_eq!(round_trip("text-decoration", "red"), "red");
    assert_eq!(
        round_trip("text-decoration", "underline 2px wavy"),
        "underline 2px wavy"
    );
}

#[test]
fn flex_white_space_list_style_vertical_align() {
    // WPT `css/css-flexbox/parsing/flex-shorthand.html`.
    assert_eq!(values("flex", "none").unwrap(), ["0", "0", "auto"]);
    assert_eq!(values("flex", "1").unwrap(), ["1", "1", "0%"]);
    assert_eq!(values("flex", "2 3").unwrap(), ["2", "3", "0%"]);
    assert_eq!(values("flex", "4 5 6px").unwrap(), ["4", "5", "6px"]);
    assert_eq!(values("flex", "7% 8").unwrap(), ["8", "1", "7%"]);
    assert_eq!(values("flex", "8 auto").unwrap(), ["8", "1", "auto"]);
    assert_eq!(values("flex", "content").unwrap(), ["1", "1", "content"]);
    assert_eq!(values("flex", "auto 1 2").unwrap(), ["1", "2", "auto"]);
    assert_eq!(values("flex", "0 auto").unwrap(), ["0", "1", "auto"]);
    assert_eq!(round_trip("flex", "auto"), "1 1 auto");
    assert_eq!(
        values("flex", "0 fit-content").unwrap(),
        ["0", "1", "fit-content"]
    );
    // WPT `css/css-flexbox/parsing/flex-flow-shorthand.html`.
    assert_eq!(
        values("flex-flow", "nowrap column").unwrap(),
        ["column", "nowrap"]
    );
    assert_eq!(
        values("flex-flow", "wrap row-reverse").unwrap(),
        ["row-reverse", "wrap"]
    );
    assert_eq!(round_trip("flex-flow", "wrap"), "wrap");
    assert_eq!(round_trip("flex-flow", "row nowrap"), "row");
    assert_eq!(
        round_trip("flex-flow", "column wrap-reverse"),
        "column wrap-reverse"
    );
    assert_eq!(values("flex-flow", "row column"), None);
    assert_eq!(
        values("white-space", "pre").unwrap(),
        ["nowrap", "preserve"]
    );
    assert_eq!(values("white-space", "normal nowrap"), None);
    assert_eq!(round_trip("white-space", "nowrap"), "nowrap");
    assert_eq!(round_trip("white-space", "preserve nowrap"), "pre");
    assert_eq!(
        round_trip("white-space", "break-spaces nowrap"),
        "break-spaces nowrap"
    );
    assert_eq!(
        values("list-style", "none").unwrap(),
        ["outside", "none", "none"]
    );
    assert_eq!(round_trip("list-style", "inside none"), "inside none");
    assert_eq!(values("list-style", "none none none"), None);
    assert_eq!(
        boxes::serialize_list_style(&["inside", "none", "circle"]),
        "inside circle"
    );
    assert_eq!(
        boxes::serialize_list_style(&["outside", "none", "outside"]),
        "outside outside"
    );
    assert_eq!(
        values("vertical-align", "middle").unwrap(),
        ["middle", "0px", "auto"]
    );
    assert_eq!(round_trip("vertical-align", "last baseline"), "last");
    assert_eq!(round_trip("vertical-align", "baseline"), "baseline");
}

#[test]
fn backgrounds() {
    let bg = |v: &str| values("background", v).unwrap();
    assert_eq!(
        bg("purple url(\"https://example.com/\") repeat-x top left"),
        [
            "purple",
            "left",
            "top",
            "repeat-x",
            "scroll",
            "url(\"https://example.com/\")",
            "auto",
            "padding-box",
            "border-box"
        ]
    );
    assert_eq!(bg("content-box")[7..], ["content-box", "content-box"]);
    assert_eq!(bg("red")[0], "red");
    assert_eq!(bg("none")[0], "rgba(0, 0, 0, 0)");
    assert_eq!(values("background", "red, none"), None);
    assert_eq!(values("background", "0 0 / foo"), None);
    // WPT `css/css-backgrounds/parsing/background-shorthand-serialization.html`.
    assert_eq!(round_trip("background", "yellow"), "yellow");
    assert_eq!(
        round_trip("background", "url(\"/favicon.ico\") no-repeat"),
        "url(\"/favicon.ico\") no-repeat"
    );
    assert_eq!(
        round_trip("background", "url(\"/favicon.ico\") 0% 0% / 10rem"),
        "url(\"/favicon.ico\") 0% 0% / 10rem auto"
    );
    assert_eq!(
        round_trip(
            "background",
            "url(\"/favicon.ico\") left top no-repeat, url(\"/favicon.ico\") center / 100% 100% no-repeat, url(\"/favicon.ico\") white"
        ),
        "url(\"/favicon.ico\") left top no-repeat, url(\"/favicon.ico\") center center / 100% 100% no-repeat, url(\"/favicon.ico\") white"
    );
    assert_eq!(round_trip("background", "none"), "none");
    assert_eq!(round_trip("background", "0% 0%"), "none");
    assert_eq!(round_trip("background", "transparent"), "transparent");
    assert_eq!(
        round_trip("background", "border-box padding-box"),
        "border-box padding-box"
    );
    assert_eq!(
        round_trip("background", "linear-gradient(red, blue)"),
        "linear-gradient(red, blue)"
    );
    assert_eq!(
        round_trip("background", "image-set(url(a.png) 1x)"),
        "image-set(url(\"a.png\") 1x)"
    );
    // WPT `css/css-backgrounds/parsing/background-position-valid.html`.
    let pos = |v: &str| round_trip("background-position", v);
    assert_eq!(pos("1px"), "1px center");
    assert_eq!(pos("center left"), "left center");
    assert_eq!(pos("center right 7%"), "right 7% center");
    assert_eq!(pos("top 17px right 18px"), "right 18px top 17px");
    assert_eq!(pos("bottom 16% left"), "left bottom 16%");
    assert_eq!(pos("left 10px center, top"), "left 10px center, center top");
    assert_eq!(values("mask-position", "left 10px top"), None);
    assert_eq!(
        values("mask", "url(\"m.svg\") 10px 10px / 5px").unwrap()[5..],
        ["10px", "10px", "5px auto", "url(\"m.svg\")"]
    );
    assert_eq!(round_trip("mask", "none"), "none");
    assert_eq!(
        round_trip("mask", "url(\"m.svg\") luminance"),
        "url(\"m.svg\") luminance"
    );
    assert_eq!(round_trip("mask", "padding-box"), "padding-box");
    // Stylo omits a `border-box` clip after another origin, though the clip then reads back
    // as the origin (WPT expects `padding-box border-box`).
    assert_eq!(round_trip("mask", "padding-box border-box"), "padding-box");
    assert_eq!(
        round_trip("mask", "border-box content-box"),
        "border-box content-box"
    );
}

#[test]
fn transitions_and_animations() {
    assert_eq!(
        values("transition", "opacity 1s ease-in 2s").unwrap(),
        ["opacity", "1s", "ease-in", "2s", "normal"]
    );
    assert_eq!(values("transition", "none").unwrap()[0], "none");
    assert_eq!(values("transition", "none, opacity"), None);
    assert_eq!(values("transition", "opacity, none"), None);
    assert_eq!(round_trip("transition", "all"), "all");
    assert_eq!(round_trip("transition", "1s"), "1s");
    assert_eq!(round_trip("transition", "2s 0s linear"), "2s linear");
    assert_eq!(
        round_trip("transition", "width 0s 1s, height allow-discrete"),
        "width 0s 1s, height allow-discrete"
    );
    assert_eq!(
        values("animation", "foo 1s infinite").unwrap(),
        [
            "foo", "1s", "ease", "0s", "infinite", "normal", "none", "running", "auto", "normal",
            "normal"
        ]
    );
    // `none` is a fill mode before it is a name.
    assert_eq!(
        values("animation", "none").unwrap()[..7],
        ["none", "0s", "ease", "0s", "1", "normal", "none"]
    );
    assert_eq!(
        round_trip("animation", "foo 1s infinite"),
        "1s infinite foo"
    );
    assert_eq!(round_trip("animation", "none"), "none");
    // The second easing keyword is the name, so the easing is written too.
    assert_eq!(round_trip("animation", "ease 0s linear"), "ease linear");
    assert_eq!(round_trip("animation", "a, b 2s paused"), "a, 2s paused b");
}

#[test]
fn fonts() {
    assert_eq!(values("font-variant", "normal").unwrap(), ["normal"; 6]);
    assert_eq!(round_trip("font-variant", "none"), "none");
    let mut font = vec![
        "italic",
        "normal",
        "small-caps",
        "normal",
        "normal",
        "normal",
        "normal",
    ];
    font.extend([
        "bold", "75%", "12px", "1.5", "serif", "auto", "normal", "auto", "normal", "normal",
    ]);
    assert_eq!(
        font::serialize_font(&font).as_deref(),
        Some("italic small-caps bold condensed 12px / 1.5 serif")
    );
    font[8] = "80%";
    assert_eq!(font::serialize_font(&font), None);
}

#[test]
fn block_round_trips() {
    assert_eq!(
        css_text("margin-top: 1px; margin-right: 2px; margin-bottom: 3px; margin-left: 4px;"),
        "margin: 1px 2px 3px 4px;"
    );
    assert_eq!(
        css_text("overflow-x: scroll; overflow-y: hidden;"),
        "overflow: scroll hidden;"
    );
    assert_eq!(css_text("gap: 1px; flex: 1"), "gap: 1px; flex: 1 1 0%;");
    assert_eq!(css_text("all: initial"), "all: initial;");
    assert_eq!(css_text("all: red"), "");
}

#[test]
fn grid_templates() {
    assert_eq!(
        values("grid-template", "\"a b\" 10px [x] \"c d\" / 1fr 2fr").unwrap(),
        ["10px [x] auto", "1fr 2fr", "\"a b\" \"c d\""]
    );
    assert_eq!(
        values("grid-template", "[a] 10px / auto").unwrap(),
        ["[a] 10px", "auto", "none"]
    );
    assert_eq!(values("grid-template", "[a] [b] 10px / auto"), None);
    assert_eq!(values("grid-template", "\"a\" / repeat(2, 1fr)"), None);
    assert_eq!(round_trip("grid-template", "none"), "none");
    assert_eq!(
        round_trip("grid-template", "\"a\" auto [x] / 10px"),
        "\"a\" [x] / 10px"
    );
    assert_eq!(
        values("grid", "auto-flow dense 10px / 1fr").unwrap(),
        ["none", "1fr", "none", "10px", "auto", "dense"]
    );
    assert_eq!(
        round_trip("grid", "10px / auto-flow 20px"),
        "10px / auto-flow 20px"
    );
    assert_eq!(values("grid", "10px / dense"), None);
}
