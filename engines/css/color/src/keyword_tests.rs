//! Color keywords, hex colors, system colors, `light-dark()`, `contrast-color()` and the
//! entry points' error handling. Expected strings are from WPT `css/css-color/parsing`
//! (`color-valid.html`, `color-valid-system-color.html`,
//! `color-valid-contrast-color-function.html`, ...) unless noted.
use super::{caret_color, color};
use crate::Specified;

fn ok(input: &str, expected: &str) {
    assert_eq!(
        color(input),
        Specified::Parsed(Some(expected.to_owned())),
        "{input}"
    );
}

fn invalid(input: &str) {
    assert_eq!(color(input), Specified::Parsed(None), "{input}");
}

#[test]
fn keywords_keep_their_lowercase_name() {
    ok("currentcolor", "currentcolor");
    ok("currentColor", "currentcolor");
    ok("transparent", "transparent");
    ok("TRANSPARENT", "transparent");
    ok("red", "red");
    ok("magenta", "magenta");
    ok("RebeccaPurple", "rebeccapurple");
    ok("  red  ", "red");
    // An escaped keyword serializes unescaped.
    ok("r\\65 d", "red");
}

#[test]
fn hex_colors_serialize_as_legacy_rgb() {
    ok("#234", "rgb(34, 51, 68)");
    ok("#FEDCBA", "rgb(254, 220, 186)");
    ok("#00000080", "rgba(0, 0, 0, 0.5)");
    ok("#0000", "rgba(0, 0, 0, 0)");
    ok("#fff8", "rgba(255, 255, 255, 0.533)");
    ok("#000000ff", "rgb(0, 0, 0)");
    invalid("#12");
    invalid("#12345");
    invalid("#ggg");
}

#[test]
fn system_colors() {
    for (input, expected) in [
        ("ActiveText", "activetext"),
        ("ButtonBorder", "buttonborder"),
        ("ButtonFace", "buttonface"),
        ("ButtonText", "buttontext"),
        ("Canvas", "canvas"),
        ("CanvasText", "canvastext"),
        ("Field", "field"),
        ("FieldText", "fieldtext"),
        ("GrayText", "graytext"),
        ("Highlight", "highlight"),
        ("HighlightText", "highlighttext"),
        ("LinkText", "linktext"),
        ("Mark", "mark"),
        ("MarkText", "marktext"),
        ("VisitedText", "visitedtext"),
        ("SelectedItem", "selecteditem"),
        ("SelectedItemText", "selecteditemtext"),
        ("AccentColor", "accentcolor"),
        ("AccentColorText", "accentcolortext"),
        // Deprecated system colors.
        ("ThreeDDarkShadow", "threeddarkshadow"),
        ("InactiveCaptionText", "inactivecaptiontext"),
        ("Menu", "menu"),
    ] {
        ok(input, expected);
    }
    // Gecko-only system colors are not in Stylo's Servo build.
    invalid("-moz-field");
    invalid("-moz-dialog");
}

#[test]
fn light_dark_and_contrast_color() {
    ok("light-dark(black, white)", "light-dark(black, white)");
    ok(
        "light-dark(#000 , hsl(0 0% 100%))",
        "light-dark(rgb(0, 0, 0), rgb(255, 255, 255))",
    );
    ok(
        "LIGHT-DARK(light-dark(red, Blue), currentColor)",
        "light-dark(light-dark(red, blue), currentcolor)",
    );
    invalid("light-dark(black)");
    invalid("light-dark(black, white, red)");
    invalid("light-dark(black white)");

    for value in [
        "contrast-color(white)",
        "contrast-color(pink)",
        "contrast-color(color(srgb 1 0 1 / 0.5))",
        "contrast-color(lab(0.2 0.5 0.2))",
        "contrast-color(color(srgb 10 10 10))",
        "contrast-color(color(srgb -10 -10 -10))",
        "contrast-color(contrast-color(pink))",
        "contrast-color(currentcolor)",
        "color-mix(contrast-color(blue) 100%, purple 0%)",
        "rgb(from contrast-color(blue) r g b)",
        "contrast-color(color-mix(blue, green))",
        "contrast-color(rgb(from blue r g b))",
        "contrast-color(buttonface)",
        "contrast-color(transparent)",
        "contrast-color(rgba(255, 255, 255, 0.2))",
    ] {
        ok(value, value);
    }
    invalid("contrast-color()");
    invalid("contrast-color(red, blue)");
    invalid("contrast-color(red max)");
}

#[test]
fn invalid_colors() {
    for value in [
        "",
        "auto",
        "none",
        "redd",
        "red blue",
        "red,",
        "1px",
        "currentcolor red",
        "foo(1 2 3)",
        "rgb",
        "'red'",
    ] {
        invalid(value);
    }
}

#[test]
fn quirky_values_are_invalid() {
    // No hashless hex quirk: values parse as in a no-quirks document.
    for quirky in ["ff0000", "123", "123abc", "abc", "1e3", "1234567", "12px34"] {
        invalid(quirky);
    }
}

#[test]
fn math_in_colors() {
    for (value, expected) in [
        ("rgb(calc(255) 0 0)", "rgb(255, 0, 0)"),
        ("hsl(120 calc(50%) 50%)", "rgb(64, 191, 64)"),
        ("rgb(0 0 0 / calc(1 / 4))", "rgba(0, 0, 0, 0.25)"),
        (
            "color-mix(red calc(20%), blue)",
            "color-mix(red calc(20%), blue)",
        ),
        (
            "rgb(from red calc(r / 2) g b)",
            "rgb(from red calc(0.5 * r) g b)",
        ),
        (
            "light-dark(rgb(0 0 min(1, 2)), red)",
            "light-dark(rgb(0, 0, 1), red)",
        ),
        ("rgb(1e39 0 0)", "rgb(255, 0, 0)"),
        // Not known at parse time: kept as written.
        ("rgb(sibling-index() 0 0)", "rgb(sibling-index() 0 0)"),
    ] {
        assert_eq!(
            color(value),
            Specified::Parsed(Some(expected.into())),
            "{value}"
        );
    }
    // Channel keywords need an origin color; a component is not a length.
    for value in [
        "rgb(calc(r) 0 0)",
        "rgb(calc(1px) 0 0)",
        "hsl(calc(10%) 0% 0%)",
    ] {
        invalid(value);
    }
}

#[test]
fn caret_color_is_auto_or_a_color() {
    assert_eq!(caret_color("AUTO"), Specified::Parsed(Some("auto".into())));
    assert_eq!(
        caret_color("hsl(0 100% 50%)"),
        Specified::Parsed(Some("rgb(255, 0, 0)".into()))
    );
    assert_eq!(caret_color("auto red"), Specified::Parsed(None));
}
