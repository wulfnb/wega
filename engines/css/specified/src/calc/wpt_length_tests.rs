//! Specified serializations from WPT `css/css-values/*-serialize.html` (lengths); each
//! expectation matches Stylo.
use crate::Specified;
use crate::calc::{CalcKind, math_function};

/// From `calc-infinity-nan-serialize-length.html`, `minmax-length-percent-serialize.html`, `minmax-length-serialize.html`, `minmax-percentage-serialize.html`.
const LENGTHPERCENTAGE: &[(&str, &str)] = &[
    ("min(1px)", "calc(1px)"),
    ("min(1in)", "calc(96px)"),
    ("max(1px)", "calc(1px)"),
    ("max(1in)", "calc(96px)"),
    ("min(1PX)", "calc(1px)"),
    ("min(50px, 1in + 1px)", "calc(50px)"),
    ("max(50px, 1in + 1px)", "calc(97px)"),
    ("calc(1px + min(1in, 100px))", "calc(97px)"),
    ("calc(1px + max(1in, 100px))", "calc(101px)"),
    ("min(1px, 1em)", "min(1px, 1em)"),
    (
        "calc(min(1px, 1in) + max(100px + 1em, 10px + 1in) + 1px)",
        "calc(2px + max(1em + 100px, 106px))",
    ),
    (
        "calc(2 * (.2 * min(1em, 1px)) + 1px)",
        "calc(1px + (0.4 * min(1em, 1px)))",
    ),
    ("min(1% + 1px)", "calc(1% + 1px)"),
    ("min(1px + 1%)", "calc(1% + 1px)"),
    ("max(1px + 1%)", "calc(1% + 1px)"),
    ("min(1px, 2px)", "calc(1px)"),
    ("min(20px, 10%)", "min(20px, 10%)"),
    ("min(1em, 10%)", "min(1em, 10%)"),
    ("min(10%, 20px)", "min(10%, 20px)"),
    ("min(10%, 1em)", "min(10%, 1em)"),
    ("max(20px, 10%)", "max(20px, 10%)"),
    ("max(1em, 10%)", "max(1em, 10%)"),
    ("max(10%, 20px)", "max(10%, 20px)"),
    ("max(10%, 1em)", "max(10%, 1em)"),
    ("min(10% + 30px, 5em + 5%)", "min(10% + 30px, 5% + 5em)"),
    ("max(10% + 30px, 5em + 5%)", "max(10% + 30px, 5% + 5em)"),
    (
        "calc(min(10% + 1px) + max(1em + 10%) + min(10% + 20px))",
        "calc(30% + 1em + 21px)",
    ),
    (
        "calc(1em + max(10% + 20px) + 5% + min(1em + 10%) + 10px)",
        "calc(25% + 2em + 30px)",
    ),
    (
        "max((min(10%, 30px) + 10px) * 2 + 10px, 5em + 5%)",
        "max(10px + (2 * (10px + min(10%, 30px))), 5% + 5em)",
    ),
    ("min(1%)", "calc(1%)"),
    ("max(1%)", "calc(1%)"),
    ("min(1%, 2%, 3%)", "min(1%, 2%, 3%)"),
    ("min(3%, 2%, 1%)", "min(3%, 2%, 1%)"),
    ("min(-1%, 1%)", "min(-1%, 1%)"),
    ("min(-0%, 0%)", "min(0%, 0%)"),
    ("max(1%, 2%, 3%)", "max(1%, 2%, 3%)"),
    ("max(3%, 2%, 1%)", "max(3%, 2%, 1%)"),
    ("max(-1%, 1%)", "max(-1%, 1%)"),
    ("max(-0%, 0%)", "max(0%, 0%)"),
    (
        "calc(min(1%, 2%) + max(3%, 4%) + 10%)",
        "calc(10% + min(1%, 2%) + max(3%, 4%))",
    ),
    ("calc(1px * NaN)", "calc(NaN * 1px)"),
    ("calc(1% * NaN)", "calc(NaN * 1%)"),
    ("calc(1in * NaN)", "calc(NaN * 1px)"),
    ("calc(1cm * NaN)", "calc(NaN * 1px)"),
    ("calc(1mm * NaN)", "calc(NaN * 1px)"),
    ("calc(1q * NaN)", "calc(NaN * 1px)"),
    ("calc(1pt * NaN)", "calc(NaN * 1px)"),
    ("calc(1pc * NaN)", "calc(NaN * 1px)"),
    ("calc(1px * nan)", "calc(NaN * 1px)"),
    ("calc(1px * infinity / infinity)", "calc(NaN * 1px)"),
    ("calc(1px * 0 * infinity)", "calc(NaN * 1px)"),
    ("calc(1px * (infinity + -infinity))", "calc(NaN * 1px)"),
    ("calc(1px * (-infinity + infinity))", "calc(NaN * 1px)"),
    ("calc(1px * (infinity - infinity))", "calc(NaN * 1px)"),
    ("calc(1px * infinity)", "calc(infinity * 1px)"),
    ("calc(1px * -infinity)", "calc(-infinity * 1px)"),
    ("calc(1% * infinity)", "calc(infinity * 1%)"),
    ("calc(1% * -infinity)", "calc(-infinity * 1%)"),
    ("calc(1px * iNFinIty)", "calc(infinity * 1px)"),
    ("calc(1px * (infinity + infinity))", "calc(infinity * 1px)"),
    (
        "calc(1px * (-infinity + -infinity))",
        "calc(-infinity * 1px)",
    ),
    ("calc(1px * 1/infinity)", "calc(0px)"),
    ("calc(1px * infinity * infinity)", "calc(infinity * 1px)"),
    ("calc(1px * -infinity * -infinity)", "calc(infinity * 1px)"),
    ("calc(1 * max(INFinity*3px, 0px))", "calc(infinity * 1px)"),
    ("calc(1 * min(inFInity*4px, 0px))", "calc(0px)"),
    ("calc(1 * max(nAn*2px, 0px))", "calc(NaN * 1px)"),
    ("calc(1 * min(nan*3px, 0px))", "calc(NaN * 1px)"),
    (
        "calc(1 * clamp(-INFINITY*20px, 0px, infiniTY*10px))",
        "calc(0px)",
    ),
    ("calc(1px * max(NaN, min(0,10)))", "calc(NaN * 1px)"),
    ("calc(1px * clamp(NaN, 0, 10))", "calc(NaN * 1px)"),
    ("calc(1px * max(0, min(10, NaN)))", "calc(NaN * 1px)"),
    ("calc(1px * clamp(0, 10, NaN))", "calc(NaN * 1px)"),
    ("calc(1px * max(0, min(NaN, 10)))", "calc(NaN * 1px)"),
    ("calc(1px * clamp(0, NaN, 10))", "calc(NaN * 1px)"),
    ("calc(1px * clamp(-Infinity, 0, infinity))", "calc(0px)"),
    ("calc(1px * clamp(-inFinity, infinity, 10))", "calc(10px)"),
    ("calc(1 * min(NaN * 1pt, NaN * 1cm))", "calc(NaN * 1px)"),
    ("calc(1 * max(NaN * 1cm, NaN * 2Q))", "calc(NaN * 1px)"),
];

/// From `clamp-length-serialize.html`, `clamp-partial-serialize.tentative.html`.
const LENGTH: &[(&str, &str)] = &[
    ("clamp(1px, 2px, 3px)", "calc(2px)"),
    ("clamp(1px, 2px, clamp(2px, 3px, 4px))", "calc(2px)"),
    ("clamp(10px, 5px, 30px)", "calc(10px)"),
    ("clamp(10px, 35px, 30px)", "calc(30px)"),
    ("clamp(10px, 35px , 30px)", "calc(30px)"),
    ("clamp(10px, 35px /*foo*/, 30px)", "calc(30px)"),
    ("clamp(10px /* foo */ , 35px, 30px)", "calc(30px)"),
    ("clamp(10px , 35px, 30px)", "calc(30px)"),
    ("clamp(30px, 100px, 20px)", "calc(30px)"),
    ("clamp(-30px, -20px, -10px)", "calc(-20px)"),
    ("clamp(-30px, -100px, -10px)", "calc(-30px)"),
    ("clamp(-30px, 100px, -10px)", "calc(-10px)"),
    ("clamp(-10px, 100px, -30px)", "calc(-10px)"),
    ("clamp(-10px, -100px, -30px)", "calc(-10px)"),
    ("calc(0px + clamp(10px, 20px, 30px))", "calc(20px)"),
    ("calc(0px - clamp(10px, 20px, 30px))", "calc(-20px)"),
    ("calc(0px + clamp(30px, 100px, 20px))", "calc(30px)"),
    ("calc(0px - clamp(30px, 100px, 20px))", "calc(-30px)"),
    ("clamp(1px, 1em, 1vh)", "clamp(1px, 1em, 1vh)"),
    ("clamp(-18px, 3vw, -3vw)", "clamp(-18px, 3vw, -3vw)"),
    (
        "calc(0px + clamp(1px, 1em, 1vh))",
        "calc(0px + clamp(1px, 1em, 1vh))",
    ),
    (
        "calc(0px - clamp(1px, 1em, 1vh))",
        "calc(0px - clamp(1px, 1em, 1vh))",
    ),
    ("clamp(none, 33px, 30px)", "calc(30px)"),
    ("clamp(33px, 30px, none)", "calc(33px)"),
    ("clamp(none, 30px, none)", "calc(30px)"),
    ("clamp(none, 2px, 3em)", "min(2px, 3em)"),
    ("clamp(1em, 2px, none)", "max(1em, 2px)"),
    (
        "clamp(1px, 2px, clamp(none, 4px, 5em))",
        "clamp(1px, 2px, min(4px, 5em))",
    ),
    (
        "clamp(1px, 2px, clamp(3em, 4px, none))",
        "clamp(1px, 2px, max(3em, 4px))",
    ),
    (
        "clamp(clamp(none, 2em, 3px), 4px, clamp(none, 6px, 7em))",
        "clamp(min(2em, 3px), 4px, min(6px, 7em))",
    ),
    (
        "clamp(clamp(1em, 2px, none), 4px, clamp(none, 6px, 7em))",
        "clamp(max(1em, 2px), 4px, min(6px, 7em))",
    ),
    (
        "clamp(clamp(none, 2em, 3px), 4px, clamp(5em, 6px, none))",
        "clamp(min(2em, 3px), 4px, max(5em, 6px))",
    ),
    (
        "clamp(clamp(none, 2em, none), 4px, clamp(none, 6em, none))",
        "clamp(2em, 4px, 6em)",
    ),
];

#[test]
fn wpt_specified_serialization() {
    let tables: &[(CalcKind, &[(&str, &str)])] = &[
        (CalcKind::LengthPercentage, LENGTHPERCENTAGE),
        (CalcKind::Length, LENGTH),
    ];
    for (kind, cases) in tables {
        for (value, expected) in *cases {
            let expected = Specified::Parsed(Some((*expected).to_owned()));
            assert_eq!(math_function(value, *kind), expected, "{value} as {kind:?}");
        }
    }
}
