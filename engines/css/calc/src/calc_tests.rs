use super::{CalcKind, math_function};
use crate::Specified;
use CalcKind::*;

fn check(cases: &[(&str, CalcKind, &str)]) {
    for (value, kind, expected) in cases {
        assert_eq!(
            math_function(value, *kind),
            Specified::Parsed(Some((*expected).to_owned())),
            "{value} as {kind:?}"
        );
    }
}

fn check_invalid(cases: &[(&str, CalcKind)]) {
    for (value, kind) in cases {
        assert_eq!(
            math_function(value, *kind),
            Specified::Parsed(None),
            "{value} as {kind:?}"
        );
    }
}

fn check_unported(cases: &[(&str, CalcKind)]) {
    for (value, kind) in cases {
        assert_eq!(
            math_function(value, *kind),
            Specified::Unported,
            "{value} as {kind:?}"
        );
    }
}

/// Sum ordering, from WPT `calc-serialization.html` and `calc-serialization-002.html`.
#[test]
fn sum_order() {
    check(&[
        (
            "calc(10px + 1vmin + 10%)",
            LengthPercentage,
            "calc(10% + 10px + 1vmin)",
        ),
        ("calc(10px + 1vmin)", Length, "calc(10px + 1vmin)"),
        ("calc(10px + 1em)", Length, "calc(1em + 10px)"),
        ("calc(1vmin - 10px)", Length, "calc(-10px + 1vmin)"),
        ("calc(-10px + 1em)", Length, "calc(1em - 10px)"),
        ("calc(-10px)", Length, "calc(-10px)"),
        (
            "calc(1vh + 2px + 3%)",
            LengthPercentage,
            "calc(3% + 2px + 1vh)",
        ),
        ("calc(-8px + 9em + 1vh)", Length, "calc(9em - 8px + 1vh)"),
        (
            "calc(1pc + 1in + 1vh + 10%)",
            LengthPercentage,
            "calc(10% + 112px + 1vh)",
        ),
        (
            "calc(25.4q + 1vh + 12%)",
            LengthPercentage,
            "calc(12% + 24px + 1vh)",
        ),
        (
            "calc(1em + 1.27cm + 13% + 3em)",
            LengthPercentage,
            "calc(13% + 4em + 48px)",
        ),
        (
            "calc(15vw + 16vmin - 17vh)",
            Length,
            "calc(-17vh + 16vmin + 15vw)",
        ),
        ("calc(9pt + calc(9rem + 10px))", Length, "calc(22px + 9rem)"),
        ("calc(5pt + 5em + 4pt + 3em)", Length, "calc(8em + 12px)"),
        // WPT `calc-dimension-serialization-order.html` (without the Gecko-only cq* units).
        (
            "calc(1vw + 1rlh + 1px + 1lh + 1ic + 1ex + 1em + 1dvw + 1ch + 1cap + 3%)",
            LengthPercentage,
            "calc(3% + 1cap + 1ch + 1dvw + 1em + 1ex + 1ic + 1lh + 1px + 1rlh + 1vw)",
        ),
    ]);
}

/// Distribution, negation, and nodes kept as functions inside a sum.
#[test]
fn simplification() {
    check(&[
        ("calc(1px - 2em)", Length, "calc(-2em + 1px)"),
        ("calc(2em - (1px + 3em))", Length, "calc(-1em - 1px)"),
        ("calc(2 * (1px + 1em))", Length, "calc(2em + 2px)"),
        ("calc((1px + 1em) / 2)", Length, "calc(0.5em + 0.5px)"),
        (
            "calc((1px + 1em) / 0)",
            Length,
            "calc(infinity * 1em + infinity * 1px)",
        ),
        ("calc(1em * sign(1px))", Length, "calc(1em)"),
        (
            "calc(10px * sign(1em - 1px))",
            Length,
            "calc(10px * sign(1em - 1px))",
        ),
        (
            "calc(1px - min(1em, 2px))",
            Length,
            "calc(1px + max(-1em, -2px))",
        ),
        (
            "calc(1px - clamp(1px, 1em, 2px))",
            Length,
            "calc(1px + clamp(-2px, -1em, -1px))",
        ),
        (
            "calc(1px - clamp(3px, 1em, 2px))",
            Length,
            "calc(1px - clamp(3px, 1em, 2px))",
        ),
        (
            "calc(1px - round(1em, 1px))",
            Length,
            "calc(1px - round(1em, 1px))",
        ),
        (
            "calc(1px - round(up, 1em, 1px))",
            Length,
            "calc(1px + round(down, -1em, 1px))",
        ),
        (
            "calc(1px - mod(1em, 1px))",
            Length,
            "calc(1px + mod(-1em, -1px))",
        ),
        ("calc(1px - abs(1em))", Length, "calc(-1em + 1px)"),
        (
            "calc(1px - hypot(1em, 1px))",
            Length,
            "calc(1px + hypot(-1em, -1px))",
        ),
        ("calc(1 / sin(1))", Number, "calc(1.1884)"),
        ("calc(2 / (1 + sign(1em)))", Number, "calc(1)"),
        ("calc(2 / sign(1em))", Number, "calc(2)"),
        ("calc(1 / (2 / sign(1em)))", Number, "calc(0.5)"),
        ("calc(1em * 1)", Length, "calc(1em)"),
        ("calc(1 * 1em * 2)", Length, "calc(2em)"),
        ("calc(1em / 3)", Length, "calc(0.333333em)"),
        ("calc(1px / 1)", Length, "calc(1px)"),
        ("calc(1 / 1 * 1px)", Length, "calc(1px)"),
        ("min(1em, 2em, 1px)", Length, "min(1em, 2em, 1px)"),
        ("max(1px, 2px)", Length, "calc(2px)"),
        ("atan2(1px, 1em)", Angle, "atan2(1px, 1em)"),
        ("calc( 1px + 2px )", Length, "calc(3px)"),
        ("CALC(1PX)", Length, "calc(1px)"),
    ]);
}

/// Signed zero, infinity, NaN and constants.
#[test]
fn special_values() {
    check(&[
        ("calc(-0)", Number, "calc(0)"),
        ("calc(1px + -0px)", Length, "calc(1px)"),
        ("calc(1em + -0px)", Length, "calc(1em - 0px)"),
        ("calc(-infinity * 1em)", Length, "calc(-infinity * 1em)"),
        (
            "calc(1em - infinity * 1px)",
            Length,
            "calc(1em - infinity * 1px)",
        ),
        ("calc(e)", Number, "calc(2.71828)"),
        ("calc(PI)", Number, "calc(3.14159)"),
        // WPT `signs-abs-serialize.html` expects `calc(inFinity)`; Stylo writes the keyword
        // in lowercase.
        ("calc(abs(inFinity))", Number, "calc(infinity)"),
        // WPT `calc-infinity-nan-serialize-length.html` expects the function kept with NaN
        // arguments; Stylo folds a min() whose first argument is NaN, and drops `1 *`.
        (
            "calc(1 * min(NaN * 2px, NaN * 4em))",
            LengthPercentage,
            "calc(NaN * 1px)",
        ),
        (
            "calc(1 * clamp(NaN * 2em, NaN * 4px, NaN * 8pt))",
            LengthPercentage,
            "clamp(NaN * 1em, NaN * 1px, NaN * 1px)",
        ),
    ]);
}

/// Stylo writes no `calc()` wrapper around a function at the root (WPT
/// `calc-complex-unresolved-serialize.html` expects one).
#[test]
fn root_function_without_calc_wrapper() {
    check(&[
        (
            "calc(pow(2, sign(1em - 18px)))",
            Integer,
            "pow(2, sign(1em - 18px))",
        ),
        (
            "calc(pow(sign(1em - 18px), 2))",
            Integer,
            "pow(sign(1em - 18px), 2)",
        ),
        ("calc(min(1em, 1px))", Length, "min(1em, 1px)"),
    ]);
}

/// Unit canonicalization.
#[test]
fn units() {
    check(&[
        ("calc(1dpcm)", Resolution, "calc(0.0264583dppx)"),
        ("calc(96dpi)", Resolution, "calc(1dppx)"),
        ("calc(2x)", Resolution, "calc(2dppx)"),
        ("calc(1ms + 1s)", Time, "calc(1.001s)"),
        ("calc(500ms)", Time, "calc(0.5s)"),
        ("calc(1Q)", Length, "calc(0.944882px)"),
        ("calc(1turn)", Angle, "calc(360deg)"),
        ("calc(10deg + 1turn)", Angle, "calc(370deg)"),
    ]);
}

/// The per-kind type checks and percentage contexts.
#[test]
fn kinds() {
    check(&[
        ("calc(50% + 1px)", LengthPercentage, "calc(50% + 1px)"),
        ("calc(50%)", LengthPercentage, "calc(50%)"),
        ("calc(50%)", Percentage, "calc(50%)"),
        ("calc(50% * 2)", Percentage, "calc(100%)"),
        ("calc(50%)", NumberPercentage, "calc(50%)"),
        ("calc(2 * 3)", NumberPercentage, "calc(6)"),
        ("calc(sign(50%))", NumberPercentage, "calc(1)"),
        ("calc(10%)", AnglePercentage, "calc(10%)"),
        ("calc(10deg + 1turn)", AnglePercentage, "calc(370deg)"),
        ("round(1.5)", Integer, "calc(2)"),
        ("calc(1.5)", Integer, "calc(1.5)"),
        ("calc(-5)", Integer, "calc(-5)"),
        // Ranges are clamped at computed-value time, not rejected.
        ("calc(-1px)", Length, "calc(-1px)"),
        ("clamp(none, 1px, none)", Length, "calc(1px)"),
        ("clamp(none, 1em, 2px)", Length, "min(1em, 2px)"),
        ("clamp(1em, 2px, none)", Length, "max(1em, 2px)"),
    ]);
    check_invalid(&[
        ("calc(50% + 1px)", Length),
        ("calc(50%)", Number),
        ("calc(50% + 1)", NumberPercentage),
        ("calc(sign(50%))", Number),
        ("calc(10deg + 10%)", AnglePercentage),
        ("calc(1px)", Number),
        ("calc(1s)", Angle),
        ("calc(1deg)", Time),
        ("calc(1px)", Resolution),
        ("calc(1px)", Percentage),
        ("calc(1)", Length),
    ]);
}

#[test]
fn invalid_syntax() {
    check_invalid(&[
        ("calc()", Length),
        ("calc(1px+2px)", Length),
        ("calc(1px +2px)", Length),
        ("calc(1px 2px)", Length),
        ("calc(foo(1px))", Length),
        ("calc(foo)", Number),
        ("calc(1cqw)", Length),
        ("calc(1px * 2px)", Length),
        ("calc(2 / 1px)", Length),
        ("calc(1px - sin(1em / 1px))", Length),
        ("calc(1em * (2 / 1px))", Length),
        ("round(nearest, 1px, 1px, 1px)", Length),
        ("clamp(1px, 2px)", Length),
        ("min()", Length),
    ]);
}

/// What this port leaves to Stylo.
/// Typed arithmetic: products of dimensions fold when every factor has a canonical value.
#[test]
fn typed_arithmetic() {
    check(&[
        ("calc(1px * 2px / 1px)", Length, "calc(2px)"),
        ("calc(1px / 1px)", Number, "calc(1)"),
        ("calc(1in / 1px)", Number, "calc(96)"),
        ("calc(1s / 1ms)", Number, "calc(1000)"),
        ("calc(10% / 20%)", LineHeightNumber, "calc(10% / 20%)"),
        ("calc(1em / 1px)", Number, "calc(1em / 1px)"),
    ]);
    check_invalid(&[("calc(1px * 1px)", Length), ("calc(1px / 1s)", Number)]);
}

/// `progress()`, folded when its three arguments share a unit (Stylo's simplification).
#[test]
fn progress() {
    check(&[
        ("progress(1px, 0px, 2px)", Number, "calc(0.5)"),
        ("progress(3px, 0px, 2px)", Number, "calc(1)"),
        ("progress(no-clamp 3px, 0px, 2px)", Number, "calc(1.5)"),
        ("progress(1px, 1px, 1px)", Number, "calc(0)"),
        ("progress(1em, 0px, 2px)", Number, "progress(1em, 0px, 2px)"),
        (
            "calc(1px * progress(1in, 0px, 192px))",
            Length,
            "calc(0.5px)",
        ),
        ("log(2, progress(1, 0, 2))", Number, "calc(-1)"),
    ]);
    check_invalid(&[
        ("progress(1px, 0s, 2px)", Number),
        ("progress(1px, 2px)", Number),
    ]);
}

/// Anchor functions, only where the caller allows them (Stylo `AdditionalFunctions`).
#[test]
fn anchors() {
    use super::{Anchors, length_percentage_with_anchors as with};
    let both = Anchors {
        anchor: true,
        anchor_size: true,
    };
    let size = Anchors {
        anchor: false,
        anchor_size: true,
    };
    check_invalid(&[
        ("calc(anchor(--a top))", Length),
        ("calc(anchor-size(width))", Length),
    ]);
    assert_eq!(
        with("calc(anchor(--a top) + 1px)", both),
        Specified::Parsed(Some("calc(anchor(--a top) + 1px)".into()))
    );
    assert_eq!(with("calc(anchor(top))", size), Specified::Parsed(None));
    assert_eq!(
        with("calc(anchor-size(width) / 2)", size),
        Specified::Parsed(Some("calc(0.5 * anchor-size(width))".into()))
    );
    // A lone fallback length stays as written; a calculation, simplified when parsed, keeps
    // its `calc()`.
    assert_eq!(
        with("calc(anchor(top, 0) + anchor(50%, calc(1px + 2px)))", both),
        Specified::Parsed(Some(
            "calc(anchor(top, 0px) + anchor(calc(50%), calc(3px)))".into()
        ))
    );
}

/// Tree-counting functions: numbers known once the element is, so nothing folds into them.
#[test]
fn tree_counting() {
    check(&[
        (
            "calc(pow(2, sibling-index()))",
            Integer,
            "pow(2, sibling-index())",
        ),
        ("sibling-count()", Integer, "sibling-count()"),
        (
            "calc(sibling-index() * 1px)",
            Length,
            "calc(1px * sibling-index())",
        ),
        (
            "calc(-1 * sibling-index())",
            Number,
            "calc(-1 * sibling-index())",
        ),
    ]);
    check_invalid(&[
        ("sibling-index(1)", Number),
        ("calc(sibling-index() * 1px)", Number),
    ]);
    assert_eq!(
        super::math_function_without_element("sibling-index()", Number),
        Specified::Parsed(None)
    );
}

/// Stylo `Angle::neg` on a calc angle: the tree negated in place, not simplified again.
#[test]
fn negated() {
    use super::negated_math_function;
    let negated = |v| negated_math_function(v, Angle);
    assert_eq!(
        negated("calc(10deg)"),
        Specified::Parsed(Some("calc(-10deg)".into()))
    );
    assert_eq!(
        negated("calc(10deg * sibling-index() - 1turn)"),
        Specified::Parsed(Some("calc(360deg - (10deg * sibling-index()))".into()))
    );
    // A product is wrapped (Stylo's release build writes the root Negate this way).
    assert_eq!(
        negated("calc(sibling-index() * 1deg)"),
        Specified::Parsed(Some("(-1 * (1deg * sibling-index()))".into()))
    );
    assert_eq!(negated("calc(1px)"), Specified::Parsed(None));
}

#[test]
fn unported() {
    check_unported(&[
        // Functions behind prefs, needing an element, or substituted before parsing.
        ("anchor-size(width)", Length),
        ("calc(var(--x))", Length),
        ("calc(env(foo) + 1px)", Length),
        ("calc(attr(x type(<length>)))", Length),
        // Not a math function at all.
        ("var(--x)", Length),
        ("rgb(1 2 3)", Length),
        ("1px", Length),
    ]);
}
