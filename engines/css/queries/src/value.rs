//! Feature values: `<length>`, `<number>`, `<ratio>`, `<resolution>` and keywords.
//!
//! Ported from Stylo `queries/feature_expression.rs` (`QueryExpressionValue::parse` and
//! `to_css`), `values/specified/length.rs` (`Length::parse`, `NoCalcLength`),
//! `values/specified/number.rs`, `values/specified/ratio.rs`,
//! `values/generics/ratio.rs`, `values/specified/resolution.rs` and
//! `values::serialize_specified_dimension` (MPL-2.0). Math functions are parsed and
//! serialized by `wega-css-calc`.
use cssparser::{Parser, ToCss, Token};
use wega_css_calc::{CalcKind, math_function_without_element};
use wega_css_syntax::{MATH_FUNCTIONS, Specified};

use crate::features::ValueType;
use crate::{Context, ParseResult, error};

/// Length units of Stylo's `NoCalcLength` in the Servo build (container units are
/// Gecko-only), in serialization form. Media queries allow font-relative units.
const LENGTH_UNITS: &[&str] = &[
    "px", "in", "cm", "mm", "q", "pt", "pc", "em", "ex", "rex", "ch", "rch", "cap", "rcap", "ic",
    "ric", "rem", "lh", "rlh", "vw", "svw", "lvw", "dvw", "vh", "svh", "lvh", "dvh", "vmin",
    "svmin", "lvmin", "dvmin", "vmax", "svmax", "lvmax", "dvmax", "vb", "svb", "lvb", "dvb", "vi",
    "svi", "lvi", "dvi",
];

/// Resolution units (Stylo `ResolutionUnit`), in serialization form.
const RESOLUTION_UNITS: &[&str] = &["dpi", "x", "dppx", "dpcm"];

/// A feature value (Stylo `QueryExpressionValue`, the variants the Servo build parses).
#[derive(Clone, Debug, PartialEq)]
pub enum FeatureValue {
    /// A length in a unit of `LENGTH_UNITS` (a unitless zero is `0px`).
    Length(f32, &'static str),
    /// A number.
    Number(f32),
    /// A ratio of two non-negative numbers (each a [`FeatureValue::Number`] or a
    /// [`FeatureValue::Math`]); a missing second number is 1.
    Ratio(Box<FeatureValue>, Box<FeatureValue>),
    /// A non-negative resolution in a unit of `RESOLUTION_UNITS`.
    Resolution(f32, &'static str),
    /// A keyword of the feature, in serialization form.
    Keyword(&'static str),
    /// A math function, serialized as Stylo's specified value.
    Math(String),
}

impl FeatureValue {
    /// Parses a value of `ty` (Stylo `QueryExpressionValue::parse`).
    pub(crate) fn parse<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: ValueType,
    ) -> ParseResult<Self> {
        match ty {
            ValueType::Length => parse_length(cx, input),
            ValueType::Number => parse_number(cx, input, false),
            ValueType::Ratio => {
                let first = parse_number(cx, input, true)?;
                let second = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                    parse_number(cx, input, true)?
                } else {
                    FeatureValue::Number(1.0)
                };
                Ok(FeatureValue::Ratio(Box::new(first), Box::new(second)))
            }
            ValueType::Resolution => parse_resolution(cx, input),
            ValueType::Keyword(keywords) => {
                let ident = input.expect_ident()?;
                match keywords.iter().find(|k| ident.eq_ignore_ascii_case(k)) {
                    Some(keyword) => Ok(FeatureValue::Keyword(keyword)),
                    None => error(input),
                }
            }
        }
    }

    /// The value as Stylo serializes it.
    pub fn to_css(&self) -> String {
        match self {
            FeatureValue::Length(value, unit) | FeatureValue::Resolution(value, unit) => {
                dimension(*value, unit)
            }
            FeatureValue::Number(value) => dimension(*value, ""),
            FeatureValue::Ratio(a, b) => format!("{} / {}", a.to_css(), b.to_css()),
            FeatureValue::Keyword(keyword) => (*keyword).to_owned(),
            FeatureValue::Math(css) => css.clone(),
        }
    }
}

/// `Length::parse`: any dimension in a length unit, a unitless zero, or a math function.
fn parse_length<'i>(cx: &Context, input: &mut Parser<'i>) -> ParseResult<FeatureValue> {
    input.skip_whitespace();
    let start = input.position();
    match input.next()?.clone() {
        Token::Dimension { value, unit, .. } => {
            match LENGTH_UNITS.iter().find(|u| unit.eq_ignore_ascii_case(u)) {
                Some(unit) => Ok(FeatureValue::Length(value, unit)),
                None => error(input),
            }
        }
        Token::Number { value, .. } if value == 0.0 => Ok(FeatureValue::Length(value, "px")),
        Token::Function(name) => parse_math(cx, input, start, &name, CalcKind::Length),
        _ => error(input),
    }
}

/// `Number::parse` (or `NonNegativeNumber::parse` when `non_negative`).
fn parse_number<'i>(
    cx: &Context,
    input: &mut Parser<'i>,
    non_negative: bool,
) -> ParseResult<FeatureValue> {
    input.skip_whitespace();
    let start = input.position();
    match input.next()?.clone() {
        Token::Number { value, .. } if !non_negative || value >= 0.0 => {
            Ok(FeatureValue::Number(value))
        }
        Token::Function(name) => parse_math(cx, input, start, &name, CalcKind::Number),
        _ => error(input),
    }
}

/// `Resolution::parse`: a non-negative dimension in a resolution unit, or a math function.
fn parse_resolution<'i>(cx: &Context, input: &mut Parser<'i>) -> ParseResult<FeatureValue> {
    input.skip_whitespace();
    let start = input.position();
    match input.next()?.clone() {
        Token::Dimension { value, unit, .. } if value >= 0.0 => {
            match RESOLUTION_UNITS
                .iter()
                .find(|u| unit.eq_ignore_ascii_case(u))
            {
                Some(unit) => Ok(FeatureValue::Resolution(value, unit)),
                None => error(input),
            }
        }
        Token::Function(name) => parse_math(cx, input, start, &name, CalcKind::Resolution),
        _ => error(input),
    }
}

/// A math function whose function token was just consumed (it started at `start`),
/// checked and serialized by `wega-css-calc`.
fn parse_math<'i>(
    cx: &Context,
    input: &mut Parser<'i>,
    start: cssparser::SourcePosition,
    name: &str,
    kind: CalcKind,
) -> ParseResult<FeatureValue> {
    // Stylo 0.22's `MathFunction` has no `-webkit-calc()`.
    let known = MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f));
    if !known || name.eq_ignore_ascii_case("-webkit-calc") {
        return error(input);
    }
    input.parse_nested_block(|i| {
        while i.next().is_ok() {}
        Ok::<_, crate::ParseError>(())
    })?;
    match math_function_without_element(input.slice_from(start), kind) {
        Specified::Parsed(Some(css)) => Ok(FeatureValue::Math(css)),
        Specified::Parsed(None) => error(input),
        Specified::Unported => {
            cx.unported.set(true);
            error(input)
        }
    }
}

/// Stylo `serialize_specified_dimension` for a value that is not a math function: infinite
/// and NaN values serialize as keywords, multiplied by one unit when there is a unit.
fn dimension(value: f32, unit: &str) -> String {
    let mut out = if value.is_nan() {
        "NaN".to_owned()
    } else if value == f32::INFINITY {
        "infinity".to_owned()
    } else if value == f32::NEG_INFINITY {
        "-infinity".to_owned()
    } else {
        value.to_css_string()
    };
    if !value.is_finite() && !unit.is_empty() {
        out.push_str(" * 1");
    }
    out.push_str(unit);
    out
}
