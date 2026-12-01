//! Specified serializations from WPT `css/css-values/*-serialize.html` (numbers); each
//! expectation matches Stylo.
use crate::Specified;
use crate::calc::{CalcKind, math_function};

/// From `calc-infinity-nan-serialize-number.html`, `exp-log-serialize.html`, `hypot-pow-sqrt-serialize.html`, `minmax-number-serialize.html`, `round-mod-rem-serialize.html`, `signs-abs-serialize.html`.
const NUMBER: &[(&str, &str)] = &[
    ("min(.1)", "calc(0.1)"),
    ("max(.1)", "calc(0.1)"),
    ("min(.1, .2, .3)", "calc(0.1)"),
    ("max(.1, .2, .3)", "calc(0.3)"),
    ("min(.3, .2, .1)", "calc(0.1)"),
    ("max(.3, .2, .1)", "calc(0.3)"),
    ("calc(min(.1) + min(.2))", "calc(0.3)"),
    ("calc(max(.1) + max(.2))", "calc(0.3)"),
    ("calc(.1 + min(.1))", "calc(0.2)"),
    ("calc(max(.1) + .1)", "calc(0.2)"),
    ("round(1.1,1)", "calc(1)"),
    ("mod(1,1)", "calc(0)"),
    ("rem(1,1)", "calc(0)"),
    ("calc(round(1,0))", "calc(NaN)"),
    ("calc(mod(1,0))", "calc(NaN)"),
    ("calc(rem(1,0))", "calc(NaN)"),
    ("exp(0)", "calc(1)"),
    ("log(1)", "calc(0)"),
    ("calc(exp(0) + log(1) + log(1))", "calc(1)"),
    ("calc(log(1) + 0.5)", "calc(0.5)"),
    ("pow(1,1)", "calc(1)"),
    ("hypot(1)", "calc(1)"),
    ("sqrt(1)", "calc(1)"),
    ("calc(pow(1,1) - 0.5)", "calc(0.5)"),
    ("calc(hypot(1) * 0.5)", "calc(0.5)"),
    ("calc(sqrt(1) - 1)", "calc(0)"),
    ("abs(1)", "calc(1)"),
    ("sign(.1)", "calc(1)"),
    ("abs(1 + 2 + 3)", "calc(6)"),
    ("sign(1 + 2 + 3)", "calc(1)"),
    ("calc(abs(1) + abs(2))", "calc(3)"),
    ("calc(sign(.1) + sign(.2))", "calc(2)"),
    ("calc(1 + abs(1))", "calc(2)"),
    ("calc(sign(.1) + 1)", "calc(2)"),
    ("calc(abs(infinity))", "calc(infinity)"),
    ("calc(sign(infinity))", "calc(1)"),
    ("abs(infinity)", "calc(infinity)"),
    ("calc(abs(-infinity))", "calc(infinity)"),
    ("calc(sign(-1 * infinity))", "calc(-1)"),
    ("calc(sign(-1 * NaN))", "calc(NaN)"),
    ("calc(sign(1 * NaN))", "calc(NaN)"),
    ("calc(NaN)", "calc(NaN)"),
    ("calc(infinity)", "calc(infinity)"),
    ("calc(-infinity)", "calc(-infinity)"),
    ("calc(1 * NaN)", "calc(NaN)"),
    ("calc(1 * nan)", "calc(NaN)"),
    ("calc(1 * infinity / infinity)", "calc(NaN)"),
    ("calc(1 * 0 * infinity)", "calc(NaN)"),
    ("calc(1 * (infinity + -infinity))", "calc(NaN)"),
    ("calc(1 * (-infinity + infinity))", "calc(NaN)"),
    ("calc(1 * (infinity - infinity))", "calc(NaN)"),
    ("calc(1 * infinity)", "calc(infinity)"),
    ("calc(1 * -infinity)", "calc(-infinity)"),
    ("calc(1 * iNFinIty)", "calc(infinity)"),
    ("calc(1 * (infinity + infinity))", "calc(infinity)"),
    ("calc(1 * (-infinity + -infinity))", "calc(-infinity)"),
    ("calc(1 * 1/infinity)", "calc(0)"),
    ("calc(1 * infinity * infinity)", "calc(infinity)"),
    ("calc(1 * -infinity * -infinity)", "calc(infinity)"),
    ("calc(1 * max(INFinity*3, 0))", "calc(infinity)"),
    ("calc(1 * min(inFInity*4, 0))", "calc(0)"),
    ("calc(1 * max(nAn*2, 0))", "calc(NaN)"),
    ("calc(1 * min(nan*3, 0))", "calc(NaN)"),
    ("calc(1 * clamp(-INFINITY*20, 0, infiniTY*10))", "calc(0)"),
    ("calc(1 * max(NaN, min(0,10)))", "calc(NaN)"),
    ("calc(1 * clamp(NaN, 0, 10))", "calc(NaN)"),
    ("calc(1 * max(0, min(10, NaN)))", "calc(NaN)"),
    ("calc(1 * clamp(0, 10, NaN))", "calc(NaN)"),
    ("calc(1 * max(0, min(NaN, 10)))", "calc(NaN)"),
    ("calc(1 * clamp(0, NaN, 10))", "calc(NaN)"),
    ("calc(1 * clamp(-Infinity, 0, infinity))", "calc(0)"),
    ("calc(1 * clamp(-inFinity, infinity, 10))", "calc(10)"),
];

#[test]
fn wpt_specified_serialization() {
    let tables: &[(CalcKind, &[(&str, &str)])] = &[(CalcKind::Number, NUMBER)];
    for (kind, cases) in tables {
        for (value, expected) in *cases {
            let expected = Specified::Parsed(Some((*expected).to_owned()));
            assert_eq!(math_function(value, *kind), expected, "{value} as {kind:?}");
        }
    }
}
