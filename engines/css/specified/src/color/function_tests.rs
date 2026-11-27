//! Absolute color functions: `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`,
//! `oklch()` and `color()`. Expected strings are from WPT `css/css-color/parsing`
//! (`color-valid.html`, `color-valid-{rgb,hsl,hwb,lab,color-function}.html`) unless noted.
use super::color;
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
fn legacy_rgb() {
    ok("rgb(2, 3, 4)", "rgb(2, 3, 4)");
    ok("rgb(100%, 0%, 0%)", "rgb(255, 0, 0)");
    ok("rgba(2, 3, 4, 0.5)", "rgba(2, 3, 4, 0.5)");
    ok("rgba(2, 3, 4, 50%)", "rgba(2, 3, 4, 0.5)");
    ok("rgb(-2, 3, 4)", "rgb(0, 3, 4)");
    ok("rgb(100, 200, 300)", "rgb(100, 200, 255)");
    ok("rgb(20, 10, 0, -10)", "rgba(20, 10, 0, 0)");
    ok("rgb(100%, 200%, 300%)", "rgb(255, 255, 255)");
    ok("rgb(500, 0, 0)", "rgb(255, 0, 0)");
    ok("rgb(-500, 64, 128)", "rgb(0, 64, 128)");
    ok("RGBA(1, 2, 3)", "rgb(1, 2, 3)");
    ok("rgb(1.4, 1.5, 2.5)", "rgb(1, 2, 3)");
    // Two decimals, or three when two change the 8-bit alpha (cssparser).
    ok("rgba(0, 0, 0, 0.123)", "rgba(0, 0, 0, 0.12)");
    ok("rgba(0, 0, 0, 0.506)", "rgba(0, 0, 0, 0.506)");
    ok("rgba(0, 0, 0, 0.1234)", "rgba(0, 0, 0, 0.12)");
    ok("rgba(0, 0, 0, 0.5001)", "rgba(0, 0, 0, 0.5)");
    // Mixed numbers and percentages, or `none`, are not the legacy syntax.
    invalid("rgb(255, 50%, 0)");
    invalid("rgb(50%, 255, 0)");
    invalid("rgb(1, 2, none)");
    invalid("rgb(1, 2, 3, none)");
    invalid("rgb(1, 2 3)");
    invalid("rgb(1, 2, 3 / 0.5)");
    invalid("rgb(1, 2)");
    invalid("rgb(1, 2, 3, 4, 5)");
    invalid("rgb(1deg, 2, 3)");
}

#[test]
fn modern_rgb() {
    ok("rgb(-2 3 4)", "rgb(0, 3, 4)");
    ok("rgb(-20% 20% 40%)", "rgb(0, 51, 102)");
    ok("rgb(257 30 40)", "rgb(255, 30, 40)");
    ok("rgb(250% 20% 40%)", "rgb(255, 51, 102)");
    ok("rgba(-2 3 4 / .5)", "rgba(0, 3, 4, 0.5)");
    ok("rgba(-20% 20% 40% / 50%)", "rgba(0, 51, 102, 0.5)");
    ok("rgba(257 30 40 / 50%)", "rgba(255, 30, 40, 0.5)");
    ok("rgb(250% 51 40%)", "rgb(255, 51, 102)");
    ok("rgb(255 20% 102)", "rgb(255, 51, 102)");
    ok("rgb(0 0 0 / 1)", "rgb(0, 0, 0)");
    ok("rgb(0 0 0 / 2)", "rgb(0, 0, 0)");
    ok("rgb(0 0 0 / -1)", "rgba(0, 0, 0, 0)");
    // Stylo keeps the legacy sRGB form, which has no `none`: a `none` channel is 0 and a
    // `none` alpha is 0. WPT expects `color(srgb none none none)` and the like.
    ok("rgb(none none none)", "rgb(0, 0, 0)");
    ok("rgb(none none none / none)", "rgba(0, 0, 0, 0)");
    ok("rgb(128 none none)", "rgb(128, 0, 0)");
    ok("rgba(20% none none / none)", "rgba(51, 0, 0, 0)");
    ok("rgb(none none none / .5)", "rgba(0, 0, 0, 0.5)");
    invalid("rgb(1 2)");
    invalid("rgb(1 2 3 4)");
    invalid("rgb(1 2 3 /)");
    invalid("rgb(1 2 3 / 4 5)");
    invalid("rgb(1 2 3 / 0.5, 1)");
    invalid("rgb(r g b)");
    invalid("rgb(1 2 3deg)");
    invalid("rgb(from)");
}

#[test]
fn hsl() {
    ok("hsl(120, 100%, 50%)", "rgb(0, 255, 0)");
    ok("hsla(120, 100%, 50%, 0.25)", "rgba(0, 255, 0, 0.25)");
    ok("hsl(120 30% 50%)", "rgb(89, 166, 89)");
    ok("hsl(120 30% 50% / 0.5)", "rgba(89, 166, 89, 0.5)");
    ok("hsl(0 0% 0%)", "rgb(0, 0, 0)");
    ok("hsl(0 0% 0% / 0)", "rgba(0, 0, 0, 0)");
    ok("hsla(0 0% 0%)", "rgb(0, 0, 0)");
    ok("hsl(120 0% 50%)", "rgb(128, 128, 128)");
    ok("hsl(120 100% 50% / 0)", "rgba(0, 255, 0, 0)");
    ok("hsl(0 100% 50%)", "rgb(255, 0, 0)");
    ok("hsl(120 30 50)", "rgb(89, 166, 89)");
    ok("hsl(120 30% 50 / 0.5)", "rgba(89, 166, 89, 0.5)");
    ok("hsl(120 30 50% / 0.5)", "rgba(89, 166, 89, 0.5)");
    ok("hsl(0 -50% 40%)", "rgb(102, 102, 102)");
    ok("hsl(30 -50 60)", "rgb(153, 153, 153)");
    ok("hsl(120deg 100% 50%)", "rgb(0, 255, 0)");
    ok("hsl(0.5turn 100% 50%)", "rgb(0, 255, 255)");
    ok("hsl(200grad 100% 50%)", "rgb(0, 255, 255)");
    ok("hsl(3.14159rad 100% 50%)", "rgb(0, 255, 255)");
    ok("hsl(-240 100% 50%)", "rgb(0, 255, 0)");
    ok("hsl(480, 100%, 50%)", "rgb(0, 255, 0)");
    ok("hsl(120, 100%, 50%, 50%)", "rgba(0, 255, 0, 0.5)");
    // Stylo resolves `none` to 0 in the legacy `rgb()` form (WPT keeps `hsl(...none...)`).
    ok("hsl(none none none)", "rgb(0, 0, 0)");
    ok("hsl(none none none / none)", "rgba(0, 0, 0, 0)");
    ok("hsl(120 80% none)", "rgb(0, 0, 0)");
    ok("hsl(120 none 50%)", "rgb(128, 128, 128)");
    ok("hsl(120 100% 50% / none)", "rgba(0, 255, 0, 0)");
    ok("hsl(none 100% 50%)", "rgb(255, 0, 0)");
    invalid("hsl(120, 100, 50)");
    invalid("hsl(120, 100%, 50)");
    invalid("hsl(120%, 100%, 50%)");
    invalid("hsl(none, 100%, 50%)");
    invalid("hsl(120, none, 50%)");
    invalid("hsl(120 100% 50% 0.5)");
    invalid("hsl(120px 100% 50%)");
}

#[test]
fn hwb() {
    ok("hwb(120 30% 50%)", "rgb(77, 128, 77)");
    ok("hwb(120 30% 50% / 0.5)", "rgba(77, 128, 77, 0.5)");
    ok("hwb(0 0% 0%)", "rgb(255, 0, 0)");
    ok("hwb(0 0% 0% / 0)", "rgba(255, 0, 0, 0)");
    ok("hwb(120 0% 0%)", "rgb(0, 255, 0)");
    ok("hwb(120 80% 0%)", "rgb(204, 255, 204)");
    ok("hwb(120 0% 50%)", "rgb(0, 128, 0)");
    ok("hwb(120 30% 50% / 0)", "rgba(77, 128, 77, 0)");
    ok("hwb(0 100% 50% / 0)", "rgba(170, 170, 170, 0)");
    ok("hwb(120 30 50)", "rgb(77, 128, 77)");
    ok("hwb(120 30% 50 / 0.5)", "rgba(77, 128, 77, 0.5)");
    // 0.5 * 255 = 127.5 rounds up.
    ok("hwb(320deg 30% 40%)", "rgb(153, 77, 128)");
    // Stylo resolves `none` to 0 (WPT keeps `hwb(...none...)`).
    ok("hwb(none none none)", "rgb(255, 0, 0)");
    ok("hwb(120 80% none)", "rgb(204, 255, 204)");
    ok("hwb(120 30% 50% / none)", "rgba(77, 128, 77, 0)");
    invalid("hwb(120, 30%, 50%)");
    invalid("hwb(120 30%)");
}

#[test]
fn lab_and_oklab() {
    ok("lab(0 0 0)", "lab(0 0 0)");
    ok("lab(0 0 0 / 1)", "lab(0 0 0)");
    ok("lab(0 0 0 / 0.5)", "lab(0 0 0 / 0.5)");
    ok("lab(20 0 10/0.5)", "lab(20 0 10 / 0.5)");
    ok("lab(20 0 10/50%)", "lab(20 0 10 / 0.5)");
    ok("lab(400 0 10/50%)", "lab(100 0 10 / 0.5)");
    ok("lab(50 -160 160)", "lab(50 -160 160)");
    ok("lab(0 0 0 / -10%)", "lab(0 0 0 / 0)");
    ok("lab(0 0 0 / 110%)", "lab(0 0 0)");
    ok("lab(-40 0 0)", "lab(0 0 0)");
    ok("lab(50% 50% -20%)", "lab(50 62.5 -25)");
    ok("lab(50 -20% -20%)", "lab(50 -25 -25)");
    ok("lab(none none none / none)", "lab(none none none / none)");
    ok("lab(none none none)", "lab(none none none)");
    ok("lab(20 none none / none)", "lab(20 none none / none)");
    ok("lab(none none none / 0.5)", "lab(none none none / 0.5)");
    ok("lab(0 0 0 / none)", "lab(0 0 0 / none)");
    ok("lab(20% -50% 90%/0.5)", "lab(20 -62.5 112.5 / 0.5)");
    ok(
        "LAB(29.2345% 39.3825 20.0664)",
        "lab(29.2345 39.3825 20.0664)",
    );

    ok("oklab(0 0 0)", "oklab(0 0 0)");
    ok("oklab(0 0 0 / 0.5)", "oklab(0 0 0 / 0.5)");
    ok("oklab(0.2 0 0.1/50%)", "oklab(0.2 0 0.1 / 0.5)");
    ok("oklab(4 0 0.1/50%)", "oklab(1 0 0.1 / 0.5)");
    ok("oklab(0.5 -1.6 1.6)", "oklab(0.5 -1.6 1.6)");
    ok("oklab(0 0 0 / 300%)", "oklab(0 0 0)");
    ok("oklab(-0.4 0 0)", "oklab(0 0 0)");
    ok("oklab(50% 50% -20%)", "oklab(0.5 0.2 -0.08)");
    ok("oklab(0.5 -20% -20%)", "oklab(0.5 -0.08 -0.08)");
    ok("oklab(0.2 none none / none)", "oklab(0.2 none none / none)");
    ok("oklab(20% 70% -80%/0.5)", "oklab(0.2 0.28 -0.32 / 0.5)");
    invalid("lab(0 0)");
    invalid("lab(0, 0, 0)");
    invalid("lab(0 0 0deg)");
    invalid("oklab(0 0 0 0)");
}

#[test]
fn lch_and_oklch() {
    ok("lch(0 0 0deg)", "lch(0 0 0)");
    ok("lch(0 0 0deg / 1)", "lch(0 0 0)");
    ok("lch(100 230 0deg / 0.5)", "lch(100 230 0 / 0.5)");
    ok("lch(20 50 20deg/50%)", "lch(20 50 20 / 0.5)");
    ok("lch(10 20 20deg / -10%)", "lch(10 20 20 / 0)");
    ok("lch(10 20 1.28rad)", "lch(10 20 73.3386)");
    ok("lch(10 20 380deg)", "lch(10 20 20)");
    ok("lch(10 20 -340deg)", "lch(10 20 20)");
    ok("lch(10 20 740deg)", "lch(10 20 20)");
    ok("lch(10 20 -700deg)", "lch(10 20 20)");
    ok("lch(-40 0 0)", "lch(0 0 0)");
    ok("lch(20 -20 0)", "lch(20 0 0)");
    ok("lch(10 20 -700)", "lch(10 20 20)");
    ok("lch(50% 50% 20)", "lch(50 75 20)");
    ok("lch(0.5 -20% -20)", "lch(0.5 0 340)");
    ok("lch(none none none / none)", "lch(none none none / none)");
    ok("lch(20 none none / none)", "lch(20 none none / none)");
    ok("lch(20% 80% 10/0.5)", "lch(20 120 10 / 0.5)");

    ok("oklch(0 0 0deg)", "oklch(0 0 0)");
    ok("oklch(1 2.3 0deg / 0.5)", "oklch(1 2.3 0 / 0.5)");
    ok("oklch(0.2 0.5 20deg/50%)", "oklch(0.2 0.5 20 / 0.5)");
    ok("oklch(0.1 0.2 20deg / 110%)", "oklch(0.1 0.2 20)");
    ok("oklch(0.1 0.2 1.28rad)", "oklch(0.1 0.2 73.3386)");
    ok("oklch(0.1 0.2 -340deg)", "oklch(0.1 0.2 20)");
    ok("oklch(-4 0 0)", "oklch(0 0 0)");
    ok("oklch(0.2 -0.2 0)", "oklch(0.2 0 0)");
    ok("oklch(50% 50% 20)", "oklch(0.5 0.2 20)");
    ok("oklch(0.5 -20% -20)", "oklch(0.5 0 340)");
    ok("oklch(0 0 0 / none)", "oklch(0 0 0 / none)");
    ok("oklch(20% 60% 10/0.5)", "oklch(0.2 0.24 10 / 0.5)");
    invalid("lch(0 0 0%)");
    invalid("oklch(0 0deg 0)");
}

#[test]
fn color_function() {
    for space in [
        "srgb",
        "srgb-linear",
        "a98-rgb",
        "rec2020",
        "prophoto-rgb",
        "display-p3",
        "display-p3-linear",
        "xyz",
        "xyz-d50",
        "xyz-d65",
    ] {
        let out = if space == "xyz" { "xyz-d65" } else { space };
        let check = |input: &str, expected: &str| {
            ok(
                &format!("color({space} {input})"),
                &format!("color({out} {expected})"),
            )
        };
        check("0% 0% 0%", "0 0 0");
        check("10% 10% 10%", "0.1 0.1 0.1");
        check(".2 .2 25%", "0.2 0.2 0.25");
        check("0 0 0 / 1", "0 0 0");
        check("0% 0 0 / 0.5", "0 0 0 / 0.5");
        check("20% 0 10/0.5", "0.2 0 10 / 0.5");
        check("20% 0 10/50%", "0.2 0 10 / 0.5");
        check("400% 0 10/50%", "4 0 10 / 0.5");
        check("50% -160 160", "0.5 -160 160");
        check("0 0 0 / -10%", "0 0 0 / 0");
        check("0 0 0 / 300%", "0 0 0");
        check("200 200 200 / 200", "200 200 200");
        check("-200 -200 -200 / -200", "-200 -200 -200 / 0");
        check("200% 200% 200%", "2 2 2");
        check("-200% -200% -200% / -200%", "-2 -2 -2 / 0");
        check("none none none / none", "none none none / none");
        check("none none none", "none none none");
        check("10% none none / none", "0.1 none none / none");
        check("0 0 0 / none", "0 0 0 / none");
    }
    ok("COLOR(SRGB 1 0 0)", "color(srgb 1 0 0)");
    ok(
        "color(srgb 0.691 0.139 0.259)",
        "color(srgb 0.691 0.139 0.259)",
    );
    invalid("color(srgb 0 0)");
    invalid("color(srgb 0 0 0 0)");
    invalid("color(srgb, 0, 0, 0)");
    invalid("color(hsl 0 0 0)");
    invalid("color(lab 0 0 0)");
    invalid("color(unknown 0 0 0)");
    invalid("color(0 0 0)");
    invalid("color(srgb 0deg 0 0)");
}
