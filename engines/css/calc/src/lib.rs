//! Math functions (`calc()`, `min()`, `round()`, `sin()`, ...) as specified values.
//!
//! Ported from Stylo `values/specified/calc.rs` and `values/generics/calc.rs` (MPL-2.0),
//! with the per-type entry points of `values/specified/{length,number,percentage,angle,
//! time,resolution,mod}.rs`: the function is parsed into a tree, simplified and sorted,
//! type-checked against what the property accepts, and serialized as Stylo serializes the
//! specified value (keeping the tree, e.g. `calc(1px + 2px)` is `calc(3px)`).
#![forbid(unsafe_code)]
pub use anchor::{Anchors, anchor_function, anchor_size_function};
pub use color::{ColorMath, ColorMathType, color_component, percentage};
use cssparser::Parser;
pub use leaf::dimension;
pub use length::{border_spacing, corner_radius, length_percentage};
pub use number::{
    animation_iteration_count, column_count, length_or_number, number, opacity, svg_opacity, time,
};
pub use wega_css_syntax::Specified;

mod anchor;
mod color;
mod leaf;
mod length;
mod node;
mod number;
mod parse;
mod resolve;
mod serialize;
mod simplify;
mod types;

use parse::{Context, Function, is_unported};
use types::{BaseType, CalcType};

/// What a math function must resolve to, and which units it may contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcKind {
    /// `<length>`: percentages are invalid.
    Length,
    /// `<length-percentage>`: percentages resolve against a length.
    LengthPercentage,
    /// `<number>`.
    Number,
    /// The `<number>` of `line-height`: percentages are allowed and resolve against a
    /// length, so `calc(10% / 20%)` is a number (Stylo `parse_line_height_number`).
    LineHeightNumber,
    /// `<integer>`: a math function resolving to a number (rounded at computed time).
    Integer,
    /// `<percentage>`.
    Percentage,
    /// `<angle>`.
    Angle,
    /// `<time>`.
    Time,
    /// `<resolution>`.
    Resolution,
    /// `<number> | <percentage>` (Stylo `NumberOrPercentage`).
    NumberPercentage,
    /// `<angle> | <percentage>` (Stylo `AngleOrPercentage`).
    AnglePercentage,
}

/// Parse one math function (the whole `value` is the function, e.g. "calc(1px + 2%)");
/// serialize as Stylo's specified value. Non-negative ranges are not checked: Stylo clamps
/// math functions at computed-value time.
pub fn math_function(value: &str, kind: CalcKind) -> Specified {
    math_function_in(value, kind, true)
}

/// [`math_function`] outside an element (a media or container query): tree-counting
/// functions are invalid there.
pub fn math_function_without_element(value: &str, kind: CalcKind) -> Specified {
    math_function_in(value, kind, false)
}

fn math_function_in(value: &str, kind: CalcKind, element: bool) -> Specified {
    let percentage = || {
        parse_as(
            value,
            element,
            Some(Some(BaseType::Percent)),
            CalcType::Percentage,
        )
    };
    match kind {
        CalcKind::Length => parse_as(value, element, None, CalcType::Length),
        CalcKind::LengthPercentage => parse_as(
            value,
            element,
            Some(Some(BaseType::Length)),
            CalcType::Length,
        ),
        CalcKind::Number | CalcKind::Integer => parse_as(value, element, None, CalcType::Number),
        CalcKind::LineHeightNumber => parse_as(
            value,
            element,
            Some(Some(BaseType::Length)),
            CalcType::Number,
        ),
        CalcKind::Percentage => percentage(),
        CalcKind::Angle => parse_as(value, element, None, CalcType::Angle),
        CalcKind::Time => parse_as(value, element, None, CalcType::Time),
        CalcKind::Resolution => parse_as(value, element, None, CalcType::Resolution),
        // Stylo tries a percentage first, then the other type.
        CalcKind::NumberPercentage => match percentage() {
            Specified::Parsed(None) => parse_as(
                value,
                element,
                Some(Some(BaseType::Percent)),
                CalcType::Number,
            ),
            other => other,
        },
        CalcKind::AnglePercentage => match percentage() {
            Specified::Parsed(None) => parse_as(value, element, None, CalcType::Angle),
            other => other,
        },
    }
}

/// A `<length-percentage>` math function that may hold the anchor functions `anchors`
/// allows (Stylo `parse_length_or_percentage` with `AllowAnchorPositioningFunctions`).
pub fn length_percentage_with_anchors(value: &str, anchors: Anchors) -> Specified {
    let mut cx = Context::new(Some(Some(BaseType::Length)), true);
    cx.anchors = anchors;
    parse_with(value, &cx, CalcType::Length)
}

/// A math function of type `kind`, negated as Stylo negates a specified calc value
/// (`CalcNode::negate` on the parsed tree, without simplifying again), e.g. the angle of
/// `rotate: -1 0 0 calc(…)`.
pub fn negated_math_function(value: &str, kind: CalcKind) -> Specified {
    let Specified::Parsed(Some(_)) = math_function(value, kind) else {
        return math_function(value, kind);
    };
    let (percentage, wanted) = match kind {
        CalcKind::Angle => (None, CalcType::Angle),
        CalcKind::Number => (None, CalcType::Number),
        _ => return Specified::Unported,
    };
    let cx = Context::new(percentage, true);
    let mut parser = Parser::new(value);
    let node = parser.parse_entirely(|p| {
        let name = p.expect_function()?.clone();
        let function = Function::from_name(&name)?;
        parse::parse(&cx, p, function)
    });
    let Ok(mut node) = node else {
        return Specified::Unported;
    };
    node.simplify_and_sort();
    debug_assert!(node.numeric_type_as_calc_type() == Ok(wanted));
    node.negate();
    Specified::Parsed(Some(node.to_css()))
}

/// A math function where a `<number>` is tried before `other` (Stylo's order for
/// `<number> | <length>` types such as `border-image-width`), or `None` if `value` is not
/// a single math function.
pub fn number_or_math(value: &str, other: CalcKind) -> Option<Specified> {
    let is_math = matches!(wega_css_syntax::single_token(value), Some(cssparser::Token::Function(name))
        if wega_css_syntax::MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)));
    is_math.then(|| match math_function(value, CalcKind::Number) {
        Specified::Parsed(None) => math_function(value, other),
        number => number,
    })
}

/// Whether a tree of type `ty` is accepted where `wanted` is expected (a
/// `<length-percentage>` accepts a percentage too).
fn accepts(wanted: CalcType, percentage: Option<Option<BaseType>>, ty: CalcType) -> bool {
    ty == wanted
        || (wanted == CalcType::Length
            && percentage == Some(Some(BaseType::Length))
            && ty == CalcType::Percentage)
}

/// Parses `value` as a math function with the given percentage context, and checks that it
/// resolves to `wanted`.
fn parse_as(
    value: &str,
    element: bool,
    percentage: Option<Option<BaseType>>,
    wanted: CalcType,
) -> Specified {
    parse_with(value, &Context::new(percentage, element), wanted)
}

/// [`parse_as`] with a prepared context.
fn parse_with(value: &str, cx: &Context, wanted: CalcType) -> Specified {
    let percentage = cx.percentage;
    let mut parser = Parser::new(value);
    let result = parser.parse_entirely(|p| {
        let name = match p.next()? {
            cssparser::Token::Function(name) => name.clone(),
            // Not a math function at all: leave it to the caller's fallback.
            _ => return Err(cssparser::ParseError::custom(parse::Unported)),
        };
        let function = Function::from_name(&name).map_err(|e| {
            if is_unported(&e) {
                e
            } else {
                // Another function: it may belong to another part of the grammar.
                cssparser::ParseError::custom(parse::Unported)
            }
        })?;
        parse::parse(cx, p, function)
    });
    let mut node = match result {
        Ok(node) => node,
        Err(e) if is_unported(&e) => return Specified::Unported,
        Err(_) => return Specified::Parsed(None),
    };
    let check = |ty: Result<CalcType, ()>| ty.is_ok_and(|ty| accepts(wanted, percentage, ty));
    node.simplify_and_sort();
    if !check(node.numeric_type_as_calc_type()) {
        return Specified::Parsed(None);
    }
    Specified::Parsed(Some(node.to_css()))
}

#[cfg(test)]
#[path = "calc_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "wpt_dimension_tests.rs"]
mod wpt_dimension_tests;
#[cfg(test)]
#[path = "wpt_invalid_number_tests.rs"]
mod wpt_invalid_number_tests;
#[cfg(test)]
#[path = "wpt_invalid_tests.rs"]
mod wpt_invalid_tests;
#[cfg(test)]
#[path = "wpt_length_tests.rs"]
mod wpt_length_tests;
#[cfg(test)]
#[path = "wpt_number_tests.rs"]
mod wpt_number_tests;
