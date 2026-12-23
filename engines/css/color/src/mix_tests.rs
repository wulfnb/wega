//! `color-mix()`. Expected strings are from WPT `css/css-color/parsing`
//! (`color-valid-color-mix-function.html`, `color-invalid-color-mix-function.html`) unless
//! noted.
use super::color;
use crate::Specified;

fn ok(input: &str, expected: &str) {
    assert_eq!(
        color(input),
        Specified::Parsed(Some(expected.to_owned())),
        "{input}"
    );
}

fn same(input: &str) {
    ok(input, input);
}

fn invalid(input: &str) {
    assert_eq!(color(input), Specified::Parsed(None), "{input}");
}

#[test]
fn interpolation_methods() {
    same("color-mix(in srgb, red, blue)");
    same("color-mix(in hsl, currentcolor, blue)");
    ok(
        "color-mix(in lch decreasing hue, red, hsl(120, 100%, 50%))",
        "color-mix(in lch decreasing hue, red, rgb(0, 255, 0))",
    );
    // `in oklab` is the default, and `shorter hue` the default hue method: both omitted.
    ok("color-mix(in oklab, red, blue)", "color-mix(red, blue)");
    ok("color-mix(in OKLab, red, blue)", "color-mix(red, blue)");
    ok(
        "color-mix(in hsl shorter hue, red, blue)",
        "color-mix(in hsl, red, blue)",
    );
    ok(
        "color-mix(in oklch shorter hue, red, blue)",
        "color-mix(in oklch, red, blue)",
    );
    for method in ["longer", "increasing", "decreasing", "specified"] {
        for space in ["hsl", "hwb", "lch", "oklch"] {
            same(&format!("color-mix(in {space} {method} hue, red, blue)"));
        }
    }
    ok(
        "color-mix(in HSL LONGER HUE, red, blue)",
        "color-mix(in hsl longer hue, red, blue)",
    );
    for space in [
        "srgb",
        "srgb-linear",
        "display-p3",
        "display-p3-linear",
        "a98-rgb",
        "prophoto-rgb",
        "rec2020",
        "xyz-d50",
        "xyz-d65",
    ] {
        same(&format!(
            "color-mix(in {space}, color({space} 0.1 0.2 0.3) 25%, color({space} 0.5 0.6 0.7) 75%)"
        ));
    }
    ok(
        "color-mix(in xyz, color(xyz .1 .2 .3), color(xyz .5 .6 .7))",
        "color-mix(in xyz-d65, color(xyz-d65 0.1 0.2 0.3), color(xyz-d65 0.5 0.6 0.7))",
    );
    ok(
        "color-mix(hsl(120deg 10% 20%), hsl(30deg 30% 40%))",
        "color-mix(rgb(46, 56, 46), rgb(133, 102, 71))",
    );
    ok(
        "color-mix(hwb(120deg 10% 20%), hwb(30deg 30% 40%))",
        "color-mix(rgb(26, 204, 26), rgb(153, 115, 77))",
    );
    same("color-mix(lch(10 20 30), lch(50 60 70))");
    same("color-mix(oklab(0.1 0.2 0.3), oklab(0.5 0.6 0.7))");
}

#[test]
fn colors_are_serialized_as_specified() {
    ok(
        "color-mix(in hsl, hsl(120deg 10% 20%) 25%, hsl(30deg 30% 40%))",
        "color-mix(in hsl, rgb(46, 56, 46) 25%, rgb(133, 102, 71) 75%)",
    );
    ok(
        "color-mix(in hsl, hsl(120deg 10% 20% / .4), hsl(30deg 30% 40% / .8))",
        "color-mix(in hsl, rgba(46, 56, 46, 0.4), rgba(133, 102, 71, 0.8))",
    );
    ok(
        "color-mix(in hwb, hwb(120deg 10% 20%), 25% hwb(30deg 30% 40% / .8))",
        "color-mix(in hwb, rgb(26, 204, 26) 75%, rgba(153, 115, 77, 0.8) 25%)",
    );
    ok(
        "color-mix(in lch, lch(10 20 30deg / .4) 30%, lch(50 60 70deg / .8) 90%)",
        "color-mix(in lch, lch(10 20 30 / 0.4) 30%, lch(50 60 70 / 0.8) 90%)",
    );
    ok(
        "color-mix(in lch, lch(none 20 30deg), lch(50 none 70deg))",
        "color-mix(in lch, lch(none 20 30), lch(50 none 70))",
    );
    ok(
        "color-mix(in oklch, oklch(10% 20 30deg) 0%, oklch(50% 60 70deg) 0%)",
        "color-mix(in oklch, oklch(0.1 20 30) 0%, oklch(0.5 60 70) 0%)",
    );
    ok(
        "color-mix(in oklab, oklab(0.1 0.2 0.3 / .4) 0%, oklab(0.5 0.6 0.7 / .8))",
        "color-mix(oklab(0.1 0.2 0.3 / 0.4) 0%, oklab(0.5 0.6 0.7 / 0.8) 100%)",
    );
    ok(
        "color-mix(in hsl, oklab(100 0.365 -0.16) 100%, rgb(0, 0, 0) 0%)",
        "color-mix(in hsl, oklab(1 0.365 -0.16) 100%, rgb(0, 0, 0) 0%)",
    );
    same("color-mix(in hsl, color(display-p3 0 1 0) 100%, rgb(0, 0, 0) 0%)");
    // Stylo resolves `hsl(none ...)` to legacy `rgb()` (WPT keeps `hsl(none none none)`).
    ok(
        "color-mix(in hsl, hsl(none none none), hsl(30deg 40% 80%))",
        "color-mix(in hsl, rgb(0, 0, 0), rgb(224, 204, 184))",
    );
    ok(
        "color-mix(in srgb, color-mix(red, blue) 20%, light-dark(red, blue))",
        "color-mix(in srgb, color-mix(red, blue) 20%, light-dark(red, blue) 80%)",
    );
    same("color-mix(in srgb, rgb(from red r g b), canvastext)");
}

#[test]
fn percentages_are_normalized() {
    for (input, expected) in [
        ("red 50%,       blue 50%", "red, blue"),
        ("red 10%,       blue 90%", "red 10%, blue 90%"),
        ("red 50%,       blue 40%", "red 50%, blue 40%"),
        ("red 30%,       blue 40%", "red 30%, blue 40%"),
        ("red 75%,       blue 75%", "red 75%, blue 75%"),
        ("red 0% ,       blue 0%", "red 0%, blue 0%"),
        ("red 50%,       blue", "red, blue"),
        ("red 10%,       blue", "red 10%, blue 90%"),
        ("red,           blue 50%", "red, blue"),
        ("red,           blue 90%", "red 10%, blue 90%"),
        ("red,           blue", "red, blue"),
        ("70% red, 50% blue", "red 70%, blue 50%"),
        ("red 12.5%, blue 37.5%", "red 12.5%, blue 37.5%"),
        ("red", "red"),
        ("red 100%", "red"),
        ("red 50%", "red 50%"),
        ("red 0%", "red 0%"),
        ("red, green, blue", "red, green, blue"),
        (
            "red 50%, green 30%, blue 20%",
            "red 50%, green 30%, blue 20%",
        ),
        (
            "red 30%, green 60%, blue 90%",
            "red 30%, green 60%, blue 90%",
        ),
        ("red 60%, green, blue 40%", "red 60%, green 0%, blue 40%"),
        ("red 50%, green, blue", "red 50%, green 25%, blue 25%"),
        ("red, green 25%, blue 25%", "red 50%, green 25%, blue 25%"),
        ("red, green, blue, white", "red, green, blue, white"),
        ("currentcolor, red, blue", "currentcolor, red, blue"),
        ("red 0%, green 0%, blue 0%", "red 0%, green 0%, blue 0%"),
        // Stylo does not clamp the share of an omitted percentage at 0% (WPT expects
        // `green 0%` here).
        ("red 60%, green, blue 50%", "red 60%, green -10%, blue 50%"),
    ] {
        ok(
            &format!("color-mix(in srgb, {input})"),
            &format!("color-mix(in srgb, {expected})"),
        );
    }
}

#[test]
fn invalid_mixes() {
    for value in [
        "color-mix(in hsl, hsl(120deg 10% 20%) -10%, hsl(30deg 30% 40%))",
        "color-mix(in hsl, hsl(120deg 10% 20%) 150%, hsl(30deg 30% 40%))",
        "color-mix(in hsl hue, red, blue)",
        "color-mix(in hsl shorter, red, blue)",
        "color-mix(in hsl foo, red, blue)",
        "color-mix(in hsl red, blue)",
        "color-mix(in hsl, red blue)",
        "color-mix(red, blue, in hsl)",
        "color-mix(in srgb, red, blue blue)",
        "color-mix(in srgb longer hue, red, blue)",
        "color-mix(in lab longer hue, red, blue)",
        "color-mix(in srgb, red -10%, green 50%, blue)",
        "color-mix(in srgb, red 150%, green 50%, blue)",
        "color-mix(in srgb, red 10% 20%, blue)",
        "color-mix(in srgb, 10% red 20%, blue)",
        "color-mix(in foo, red, blue)",
        "color-mix(in srgb)",
        "color-mix()",
        "color-mix(in srgb, red,)",
        "color-mix(in srgb, , red)",
        "color-mix(in, red, blue)",
        "color-mix(in srgb red, blue)",
    ] {
        invalid(value);
    }
}
