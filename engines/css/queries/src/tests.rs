//! Serialization checks; `wega-engine`'s `media_queries_serialize_as_stylo_does` test
//! compares a larger corpus with Stylo itself.
use super::*;

fn media(text: &str) -> String {
    match media_query_list(text) {
        Specified::Parsed(Some(css)) => css,
        other => panic!("{text:?}: {other:?}"),
    }
}

fn container(text: &str) -> Option<String> {
    match container_condition(text) {
        Specified::Parsed(css) => css,
        Specified::Unported => panic!("{text:?}: unported"),
    }
}

#[test]
fn media_lists() {
    let cases = [
        ("", ""),
        ("  ", ""),
        ("SCREEN", "screen"),
        ("all", "all"),
        ("only screen and (COLOR)", "only screen and (COLOR)"),
        (
            "only screen and (HOVER: Hover)",
            "only screen and (hover: hover)",
        ),
        (
            "not print, (min-width:100PX)",
            "not print, (min-width: 100px)",
        ),
        ("all and (width>=10px)", "(width >= 10px)"),
        ("(100px<width<=200px)", "(100px < width <= 200px)"),
        ("(aspect-ratio: 16/9)", "(aspect-ratio: 16 / 9)"),
        ("(min-aspect-ratio: 2)", "(min-aspect-ratio: 2 / 1)"),
        ("(resolution: 2X)", "(resolution: 2x)"),
        (
            "(-webkit-min-device-pixel-ratio: 2)",
            "(-webkit-min-device-pixel-ratio: 2)",
        ),
        ("(device-pixel-ratio: 2)", "(device-pixel-ratio: 2)"),
        ("(width: 0)", "(width: 0px)"),
        ("(width: 10)", "(width: 10)"),
        ("screen and (color) or (hover)", "not all"),
        ("(color) or (hover)", "(color) or (hover)"),
        ("not (color)", "not (color)"),
        ("foo(bar), (unknown: 1)", "foo(bar), (unknown: 1)"),
        ("screen,", "screen, not all"),
        ("(width: calc(10px + 2px))", "(width: calc(12px))"),
    ];
    for (text, expected) in cases {
        assert_eq!(media(text), expected, "{text:?}");
    }
    assert!(MediaList::parse("").unwrap().is_empty());
}

#[test]
fn container_preludes() {
    let cases = [
        ("", None),
        ("card", Some("card")),
        ("card (width > 10px)", Some("card (width > 10px)")),
        (
            "(inline-size >= 1px) and (orientation: PORTRAIT)",
            Some("(inline-size >= 1px) and (orientation: portrait)"),
        ),
        ("none (width)", None),
        ("a, b (height)", Some("a, b (height)")),
        ("a b", None),
        ("style(--x: 1)", Some("style(--x: 1)")),
    ];
    for (text, expected) in cases {
        assert_eq!(container(text).as_deref(), expected, "{text:?}");
    }
}
