//! `position-area` and `position-try-fallbacks`. Expected strings follow Stylo's
//! canonicalization (and WPT `css/css-anchor-position/parsing`).
use super::{position_area, position_try_fallbacks};
use crate::Specified;

fn area(input: &str, expected: &str) {
    assert_eq!(
        position_area(input),
        Specified::Parsed(Some(expected.to_owned())),
        "{input}"
    );
}

fn area_invalid(input: &str) {
    assert_eq!(position_area(input), Specified::Parsed(None), "{input}");
}

fn fallbacks(input: &str, expected: &str) {
    assert_eq!(
        position_try_fallbacks(input),
        Specified::Parsed(Some(expected.to_owned())),
        "{input}"
    );
}

fn fallbacks_invalid(input: &str) {
    assert_eq!(
        position_try_fallbacks(input),
        Specified::Parsed(None),
        "{input}"
    );
}

#[test]
fn single_keywords() {
    for keyword in [
        "none",
        "center",
        "span-all",
        "start",
        "end",
        "self-start",
        "span-self-end",
        "left",
        "span-bottom",
        "x-start",
        "span-y-end",
        "block-start",
        "span-inline-end",
        "self-x-end",
        "span-self-block-start",
    ] {
        area(keyword, keyword);
    }
    area("TOP", "top");
    area("Span-All", "span-all");
}

#[test]
fn physical_pairs_put_the_horizontal_keyword_first() {
    area("left top", "left top");
    area("top left", "left top");
    area("bottom span-right", "span-right bottom");
    area("x-start y-end", "x-start y-end");
    area("y-end x-start", "x-start y-end");
    // Physical keywords mix with flow-relative physical-axis ones.
    area("top x-end", "x-end top");
    area("left y-start", "left y-start");
}

#[test]
fn span_all_is_dropped_from_ordered_pairs() {
    area("top span-all", "top");
    area("span-all top", "top");
    area("left span-all", "left");
    area("block-start span-all", "block-start");
    area("span-all self-inline-end", "self-inline-end");
    // Inferred pairs keep it.
    area("start span-all", "start span-all");
    area("span-all end", "span-all end");
}

#[test]
fn center_pairs() {
    area("center top", "center top");
    area("top center", "center top");
    area("left center", "left center");
    area("center left", "left center");
    area("center center", "center");
    area("center start", "center start");
    area("start center", "start center");
    area("center span-all", "center span-all");
}

#[test]
fn logical_and_inferred_pairs() {
    area("block-start inline-end", "block-start inline-end");
    area("inline-end block-start", "block-start inline-end");
    area(
        "self-inline-start self-block-end",
        "self-block-end self-inline-start",
    );
    area("start end", "start end");
    area("end start", "end start");
    area("start start", "start");
    area("self-start span-self-end", "self-start span-self-end");
}

#[test]
fn invalid_area_combinations() {
    for input in [
        "",
        "left right",
        "top bottom",
        "x-start left",
        "block-start block-end",
        "block-start top",
        "self-block-start inline-end",
        "start self-end",
        "start top",
        "none top",
        "top none",
        "none none",
        "left top center",
        "foo",
        "top 1px",
        "top,",
        "flip-block",
        "--a",
    ] {
        area_invalid(input);
    }
}

#[test]
fn fallback_tactics_and_names() {
    fallbacks("none", "none");
    fallbacks("NONE", "none");
    fallbacks("flip-block", "flip-block");
    fallbacks("FLIP-X flip-y", "flip-x flip-y");
    fallbacks(
        "flip-start flip-inline flip-block flip-x flip-y",
        "flip-start flip-inline flip-block flip-x flip-y",
    );
    fallbacks("--foo", "--foo");
    fallbacks("--Foo flip-inline", "--Foo flip-inline");
    fallbacks("flip-inline --foo", "--foo flip-inline");
    fallbacks("flip-block flip-x --a", "--a flip-block flip-x");
    fallbacks("--", "--");
}

#[test]
fn fallback_lists_and_areas() {
    fallbacks("--a, --b", "--a, --b");
    fallbacks("--a,flip-block,top left", "--a, flip-block, left top");
    fallbacks("span-all top", "top");
    fallbacks("center", "center");
    fallbacks("start end, flip-y --b", "start end, --b flip-y");
}

#[test]
fn invalid_fallbacks() {
    for input in [
        "",
        "none, --a",
        "--a, none",
        "--a --b",
        "flip-block flip-block",
        "flip-block --a flip-inline",
        "--a flip-x flip-x",
        "foo",
        "-a",
        "top --a",
        "--a top",
        "top flip-block",
        "left right",
        "--a,",
        ",--a",
        "--a,,--b",
        "\"--a\"",
        "anchor(--a top)",
    ] {
        fallbacks_invalid(input);
    }
}
