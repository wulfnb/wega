//! Relative colors (`from <color>`) and `alpha()`, kept as written. Expected strings are
//! from WPT `css/css-color/parsing` (`color-valid-relative-color.html`,
//! `color-invalid-relative-color.html`, `alpha-color-parsing-valid.html`) unless noted.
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
fn relative_rgb() {
    for function in ["rgb", "rgba", "RGB"] {
        let ok = |input: &str, expected: &str| ok(&format!("{function}({input})"), expected);
        ok("from rebeccapurple r g b", "rgb(from rebeccapurple r g b)");
        ok(
            "from rebeccapurple r g b / alpha",
            "rgb(from rebeccapurple r g b / alpha)",
        );
        ok(
            "from rgb(20%, 40%, 60%, 80%) r g b / alpha",
            "rgb(from rgba(51, 102, 153, 0.8) r g b / alpha)",
        );
        ok(
            "from hsl(120deg 20% 50% / .5) r g b / alpha",
            "rgb(from rgba(102, 153, 102, 0.5) r g b / alpha)",
        );
        ok(
            "from rgb(from rebeccapurple r g b) r g b",
            "rgb(from rgb(from rebeccapurple r g b) r g b)",
        );
        ok(
            "from rebeccapurple 0 0 0 / 0",
            "rgb(from rebeccapurple 0 0 0 / 0)",
        );
        // An alpha of 1 is kept: it differs from the omitted alpha (the origin's).
        ok(
            "from rebeccapurple r g b / 1",
            "rgb(from rebeccapurple r g b / 1)",
        );
        ok(
            "from rebeccapurple 25 g b / alpha",
            "rgb(from rebeccapurple 25 g b / alpha)",
        );
        // WPT expects `0.20`, fuzzily.
        ok(
            "from rgb(20%, 40%, 60%, 80%) r g b / .20",
            "rgb(from rgba(51, 102, 153, 0.8) r g b / 0.2)",
        );
        ok(
            "from rebeccapurple r g b / 20%",
            "rgb(from rebeccapurple r g b / 20%)",
        );
        ok(
            "from rebeccapurple b alpha r / g",
            "rgb(from rebeccapurple b alpha r / g)",
        );
        ok(
            "from rebeccapurple alpha alpha alpha / alpha",
            "rgb(from rebeccapurple alpha alpha alpha / alpha)",
        );
        ok(
            "from rebeccapurple r 20% 10",
            "rgb(from rebeccapurple r 20% 10)",
        );
        ok(
            "from rebeccapurple none none none / none",
            "rgb(from rebeccapurple none none none / none)",
        );
        // Stylo serializes the origin `rgb(none none none)` as legacy `rgb()`; WPT expects
        // `color(srgb none none none)`.
        ok(
            "from rgb(none none none) r g b",
            "rgb(from rgb(0, 0, 0) r g b)",
        );
        ok("from currentColor r g b", "rgb(from currentcolor r g b)");
        ok("FROM Red R G B", "rgb(from red r g b)");
        ok(
            "from color-mix(in srgb, red, red) r g b / alpha",
            "rgb(from color-mix(in srgb, red, red) r g b / alpha)",
        );
    }
    invalid("rgb(from rebeccapurple r 10deg 10)");
    invalid("rgb(from rebeccapurple red g b)");
    invalid("rgb(from rebeccapurple l g b)");
    invalid("rgb(from rebeccapurple, r, g, b)");
    invalid("rgba(from rgb(10%, 20%, 30%, 40%), r, g, b, alpha)");
    invalid("rgb(0 0 0 / alpha)");
    invalid("rgb(r g b)");
    invalid("rgb(from rebeccapurple r g)");
    invalid("rgb(from r g b)");
    invalid("rgb(from foo r g b)");
}

#[test]
fn relative_hsl_and_hwb() {
    same("hsl(from rebeccapurple h s l)");
    ok(
        "hsla(from rgb(20%, 40%, 60%, 80%) h s l / alpha)",
        "hsl(from rgba(51, 102, 153, 0.8) h s l / alpha)",
    );
    same("hsl(from hsl(from rebeccapurple h s l) h s l)");
    same("hsl(from rebeccapurple 0deg 0% 0%)");
    same("hsl(from rebeccapurple 25 s l / alpha)");
    same("hsl(from rebeccapurple 25deg s l / alpha)");
    // Angles serialize in degrees.
    ok("hsl(from red 0.5turn s l)", "hsl(from red 180deg s l)");
    ok("hsl(from red 100grad s l)", "hsl(from red 90deg s l)");
    ok(
        "hsl(from rebeccapurple h s l / .25)",
        "hsl(from rebeccapurple h s l / 0.25)",
    );
    same("hsl(from rebeccapurple h alpha l / s)");
    same("hsl(from rebeccapurple none s l / alpha)");
    ok(
        "hsl(from hsl(none 20% 50% / .5) h s l / alpha)",
        "hsl(from rgba(153, 102, 102, 0.5) h s l / alpha)",
    );
    invalid("hsl(from rebeccapurple 10% s l)");
    invalid("hsl(from rebeccapurple hue s l)");
    invalid("hsl(from rebeccapurple h g b)");
    invalid("hsl(from rebeccapurple, h, s, l)");

    same("hwb(from rebeccapurple h w b)");
    same("hwb(from rebeccapurple 0deg 0% 0%)");
    same("hwb(from rebeccapurple h w w / w)");
    ok(
        "hwb(from rgb(20%, 40%, 60%, 80%) h alpha w / b)",
        "hwb(from rgba(51, 102, 153, 0.8) h alpha w / b)",
    );
    ok(
        "hwb(from hwb(120deg 20% 50% / .5) none w b / alpha)",
        "hwb(from rgba(51, 128, 51, 0.5) none w b / alpha)",
    );
    same("hwb(from color-mix(in srgb, red, red) h w b / alpha)");
    invalid("hwb(from rebeccapurple 10% w b)");
    invalid("hwb(from rebeccapurple x w b)");
}

#[test]
fn relative_lab_and_lch() {
    for space in ["lab", "oklab"] {
        same(&format!("{space}(from {space}(0.25 0.2 0.5) l a b)"));
        same(&format!(
            "{space}(from {space}(from {space}(0.25 0.2 0.5) l a b) l a b)"
        ));
        same(&format!("{space}(from {space}(0.25 0.2 0.5) l a a / a)"));
        same(&format!(
            "{space}(from {space}(0.25 0.2 0.5) none none none / none)"
        ));
        same(&format!("{space}(from currentcolor l a b)"));
        invalid(&format!("{space}(from {space}(.25 20 50) l 10deg 10)"));
        invalid(&format!("{space}(from {space}(.25 20 50) lightness a b)"));
        invalid(&format!("{space}(from {space}(.25 20 50) h g b)"));
    }
    ok(
        "lab(from lab(200 300 400 / 500%) l a b / alpha)",
        "lab(from lab(100 300 400) l a b / alpha)",
    );
    ok(
        "lab(from lab(0.7 45 30 / 40%) -200 -300 -400 / -500)",
        "lab(from lab(0.7 45 30 / 0.4) -200 -300 -400 / -500)",
    );
    same("oklab(from color(display-p3 0 0 0) l a b / alpha)");
    same("oklab(from oklab(0.25 none 0.5) l a b)");

    for space in ["lch", "oklch"] {
        same(&format!("{space}(from {space}(0.7 0.45 30) l c h / alpha)"));
        same(&format!(
            "{space}(from {space}(0.7 0.45 30) l c 25deg / alpha)"
        ));
        same(&format!("{space}(from {space}(0.7 0.45 30) l c c / alpha)"));
        same(&format!("{space}(from {space}(0.7 none 30) l c h)"));
        invalid(&format!("{space}(from {space}(.70 45 30) l 10deg h)"));
        invalid(&format!("{space}(from {space}(.70 45 30) l c 10%)"));
        invalid(&format!("{space}(from {space}(.70 45 30) l g b)"));
    }
    ok(
        "lch(from lch(-200 -300 -400 / -500%) l c h / alpha)",
        "lch(from lch(0 0 320 / 0) l c h / alpha)",
    );
    ok(
        "oklch(from oklch(-2 -3 -400 / -500%) l c h / alpha)",
        "oklch(from oklch(0 0 320 / 0) l c h / alpha)",
    );
    ok(
        "lch(from lch(0.7 45 30 / 40%) -200 -300 -400 / -500)",
        "lch(from lch(0.7 45 30 / 0.4) -200 -300 -400 / -500)",
    );
}

#[test]
fn relative_color_function() {
    for space in [
        "srgb",
        "srgb-linear",
        "display-p3",
        "display-p3-linear",
        "a98-rgb",
        "prophoto-rgb",
        "rec2020",
    ] {
        same(&format!(
            "color(from color({space} 0.7 0.5 0.3) {space} r g b)"
        ));
        ok(
            &format!("color(from color({space} 0.7 0.5 0.3 / 40%) {space} r g 20% / alpha)"),
            &format!("color(from color({space} 0.7 0.5 0.3 / 0.4) {space} r g 20% / alpha)"),
        );
        same(&format!(
            "color(from color(from color({space} 0.7 0.5 0.3) {space} r g b) {space} r g b)"
        ));
        invalid(&format!(
            "color(from color({space} 0.7 0.5 0.3) {space} x y z)"
        ));
        invalid(&format!(
            "color(from color({space} 0.7 0.5 0.3) {space} r g b / 10deg)"
        ));
    }
    for space in ["xyz-d50", "xyz-d65"] {
        same(&format!(
            "color(from color({space} 7 -20.5 100) {space} x y z / alpha)"
        ));
        invalid(&format!(
            "color(from color({space} 7 -20.5 100) {space} r y z)"
        ));
    }
    ok(
        "color(from color(xyz 7 -20.5 100) xyz x y z)",
        "color(from color(xyz-d65 7 -20.5 100) xyz-d65 x y z)",
    );
    // Any origin color, in another space.
    same("color(from red display-p3 r g b)");
    invalid("color(srgb from red r g b)");
    invalid("color(from red r g b)");
}

#[test]
fn alpha_function() {
    for value in [
        "alpha(from red / 0.5)",
        "alpha(from blue / 1)",
        "alpha(from green / 0)",
        "alpha(from rgba(0, 0, 0, 0.5) / 1)",
        "alpha(from currentcolor / 1)",
        "alpha(from currentcolor / 100%)",
        "alpha(from alpha(from currentcolor / 0.5) / 1)",
        "alpha(from red / 50%)",
        "alpha(from red / 0%)",
        "alpha(from red / none)",
        "alpha(from currentcolor / alpha)",
        "color-mix(in srgb, alpha(from red / 0.5), blue)",
        "rgb(from alpha(from currentcolor / 0.5) r g b)",
        "alpha(from color-mix(in srgb, red, blue) / 0.5)",
        "alpha(from rgb(from red r g b) / 0.8)",
        "alpha(from color(display-p3 1 0 0) / 0.5)",
        "alpha(from lab(50 20 -30) / 0.5)",
        "alpha(from oklch(0.5 0.2 120) / 0.5)",
        "alpha(from red / 2)",
        "alpha(from red / -1)",
        "alpha(from rgba(255, 0, 0, 0.8) / alpha)",
        "alpha(from color(srgb 1 0 0) / 50%)",
        "alpha(from oklab(0.5 0.2 -0.3) / 0.5)",
        "rgb(from alpha(from red / 0.5) r g b / alpha)",
        "color(from alpha(from currentcolor / 0.5) display-p3 r g b / alpha)",
    ] {
        same(value);
    }
    ok(
        "alpha(from lch(50% 20 30) / 0.5)",
        "alpha(from lch(50 20 30) / 0.5)",
    );
    ok(
        "alpha(from hsl(120 50% 50%) / 0.5)",
        "alpha(from rgb(64, 191, 64) / 0.5)",
    );
    ok(
        "alpha(from ActiveText / 0.5)",
        "alpha(from activetext / 0.5)",
    );
    invalid("alpha(from red)");
    invalid("alpha(red / 0.5)");
    invalid("alpha(from red / r)");
    invalid("alpha(from red 0.5)");
    invalid("alpha(from red / 0.5 0.5)");
}
