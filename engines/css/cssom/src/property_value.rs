//! Whether an `@property` initial value is valid for its syntax and computationally
//! independent.
//!
//! Ported from Stylo `properties_and_values/rule.rs`
//! (`PropertyRegistration::validate_initial_value`) and `properties_and_values/value.rs`
//! (`SpecifiedValue::parse` with `AllowComputationallyDependent::No`, the syntax-component
//! parser and its multipliers), with the per-type parsers of `values/specified/{length,
//! angle,time,resolution,percentage,color,image}.rs` and `url/servo.rs` (MPL-2.0).
//!
//! Every data type takes one component value, except the transform types. Images and
//! transforms are checked by the context's value engine, as values of `border-image-source`
//! and `transform`.
use crate::Context;
use crate::font_face::{PResult, invalid, math_with, skip_block};
use crate::property_rule::{Component, Multiplier, Name, is_css_wide_keyword, is_custom_ident};
use cssparser::{BasicParseErrorKind, ParseError, Parser, Token};
use wega_css_calc::{CalcKind, math_function};
use wega_css_specified::Specified;

/// Length units without font-relative ones (computationally dependent) and without container
/// query units (Gecko only), as Stylo `LengthUnit::from_str_with_flags`.
const LENGTH_UNITS: &[&str] = &[
    "px", "in", "cm", "mm", "q", "pt", "pc", "vw", "svw", "lvw", "dvw", "vh", "svh", "lvh", "dvh",
    "vmin", "svmin", "lvmin", "dvmin", "vmax", "svmax", "lvmax", "dvmax", "vb", "svb", "lvb",
    "dvb", "vi", "svi", "lvi", "dvi",
];

fn has_unit(unit: &str, units: &[&str]) -> bool {
    units.iter().any(|u| unit.eq_ignore_ascii_case(u))
}

/// `url()` (Stylo `CssUrl::parse` through `Parser::expect_url`).
fn url(input: &mut Parser<'_>) -> PResult<()> {
    input.expect_url()?;
    Ok(())
}

/// Whether `css` holds a unit that depends on the element (font-relative or container query
/// units), at any depth. Percentages do not count.
fn is_dependent(css: &str) -> bool {
    fn walk(input: &mut Parser<'_>) -> PResult<bool> {
        while let Ok(token) = input.next().cloned() {
            let found = match token {
                Token::Dimension { unit, .. } => {
                    !has_unit(&unit, LENGTH_UNITS)
                        && ![
                            "deg", "grad", "rad", "turn", "s", "ms", "dpi", "dpcm", "dppx", "x",
                        ]
                        .iter()
                        .any(|u| unit.eq_ignore_ascii_case(u))
                }
                Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock => input.parse_nested_block(walk)?,
                _ => false,
            };
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }
    walk(&mut Parser::new(css)).unwrap_or(true)
}

/// The text of the next function, with its arguments; nothing is consumed if there is none.
fn function<'i>(input: &mut Parser<'i>) -> PResult<&'i str> {
    input.try_parse(|p| {
        p.skip_whitespace();
        let start = p.position();
        p.expect_function()?;
        skip_block(p)?;
        Ok(p.slice_from(start))
    })
}

/// A function that is a valid, independent value of `property`.
fn function_of(property: &str, input: &mut Parser<'_>, cx: &dyn Context) -> PResult<()> {
    let text = function(input)?;
    if !is_dependent(text) && cx.values().parse(property, text).is_some() {
        Ok(())
    } else {
        invalid()
    }
}

/// Stylo `Transform::parse`: `none`, or functions separated by optional whitespace.
fn transform(input: &mut Parser<'_>, cx: &dyn Context) -> PResult<()> {
    if input.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
        return Ok(());
    }
    function_of("transform", input, cx)?;
    loop {
        input.skip_whitespace();
        if input
            .try_parse(|p| function_of("transform", p, cx))
            .is_err()
        {
            return Ok(());
        }
    }
}

/// One component value of data type `ty`.
fn data_type(ty: &str, input: &mut Parser<'_>, cx: &dyn Context) -> PResult<()> {
    let math_kind = match ty {
        "transform-function" => return transform(input, cx),
        "transform-list" => {
            transform(input, cx)?;
            while separator(Multiplier::Space, input)? {
                transform(input, cx)?;
            }
            return Ok(());
        }
        "url" => return url(input),
        "image" => {
            if input.try_parse(url).is_ok() {
                return Ok(());
            }
            return function_of("border-image-source", input, cx);
        }
        "color" => {
            input.skip_whitespace();
            let start = input.position();
            if matches!(
                input.next()?,
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
            ) {
                skip_block(input)?;
            }
            let text = input.slice_from(start);
            return match wega_css_specified::color(text) {
                Specified::Parsed(Some(_)) if !is_dependent(text) => Ok(()),
                _ => invalid(),
            };
        }
        "length" => Some(CalcKind::Length),
        "length-percentage" => Some(CalcKind::LengthPercentage),
        "percentage" => Some(CalcKind::Percentage),
        "number" => Some(CalcKind::Number),
        "integer" => Some(CalcKind::Integer),
        "angle" => Some(CalcKind::Angle),
        "time" => Some(CalcKind::Time),
        "resolution" => Some(CalcKind::Resolution),
        _ => None,
    };
    if let Some(kind) = math_kind {
        let independent_math = input.try_parse(|p| {
            p.skip_whitespace();
            let start = p.position();
            math_with(p, |text| math_function(text, kind))?;
            if is_dependent(p.slice_from(start)) {
                return invalid();
            }
            Ok(())
        });
        if independent_math.is_ok() {
            return Ok(());
        }
    }
    let token = input.next()?.clone();
    let valid = match (ty, &token) {
        ("length" | "length-percentage", Token::Dimension { unit, .. }) => {
            has_unit(unit, LENGTH_UNITS)
        }
        ("length" | "length-percentage", Token::Number { value, .. }) => *value == 0.0,
        ("percentage" | "length-percentage", Token::Percentage { .. }) => true,
        ("number", Token::Number { .. }) => true,
        ("integer", Token::Number { int_value, .. }) => int_value.is_some(),
        ("angle", Token::Dimension { unit, .. }) => has_unit(unit, &["deg", "grad", "rad", "turn"]),
        ("time", Token::Dimension { unit, .. }) => has_unit(unit, &["s", "ms"]),
        ("resolution", Token::Dimension { value, unit, .. }) => {
            *value >= 0.0 && has_unit(unit, &["dpi", "dpcm", "dppx", "x"])
        }
        ("custom-ident", Token::Ident(ident)) => is_custom_ident(ident),
        ("string", Token::QuotedString(_)) => true,
        _ => false,
    };
    if valid { Ok(()) } else { invalid() }
}

/// One component value of `component`, without its multiplier.
fn one(component: &Component, input: &mut Parser<'_>, cx: &dyn Context) -> PResult<()> {
    match &component.name {
        Name::DataType(ty) => data_type(ty, input, cx),
        Name::Ident(name) => {
            let ident = input.expect_ident()?;
            if is_custom_ident(ident) && ident.as_ref() == name.as_str() {
                Ok(())
            } else {
                invalid()
            }
        }
    }
}

/// A separator of `multiplier`'s list; `Ok(false)` at the end of the input.
fn separator(multiplier: Multiplier, input: &mut Parser<'_>) -> PResult<bool> {
    let result = match multiplier {
        Multiplier::Space => input.expect_whitespace().map(|_| ()),
        Multiplier::Comma => input.expect_comma(),
    };
    match result {
        Err(e) if e.kind == BasicParseErrorKind::EndOfInput => Ok(false),
        Err(e) => Err(e.into()),
        Ok(()) if multiplier == Multiplier::Space && input.is_exhausted() => Ok(false),
        Ok(()) => Ok(true),
    }
}

/// A value of `component` with its multiplier (Stylo `Parser::parse_value`).
fn value(component: &Component, input: &mut Parser<'_>, cx: &dyn Context) -> PResult<()> {
    one(component, input, cx)?;
    if let Some(multiplier) = component.multiplier {
        while separator(multiplier, input)? {
            one(component, input, cx)?;
        }
    }
    Ok(())
}

/// Whether initial value `css` (with no substitution functions) matches the syntax
/// `components` (the universal syntax when empty).
pub(crate) fn is_valid(css: &str, components: &[Component], cx: &dyn Context) -> bool {
    let mut input = Parser::new(css);
    input.skip_whitespace();
    let wide = input.try_parse(|p| {
        let ident = p.expect_ident()?.clone();
        p.expect_exhausted()?;
        if is_css_wide_keyword(&ident) {
            Ok(())
        } else {
            Err(ParseError::<()>::unexpected_token())
        }
    });
    if wide.is_ok() {
        return false;
    }
    components.is_empty()
        || components.iter().any(|component| {
            input
                .try_parse(|p| p.parse_entirely(|p| value(component, p, cx)))
                .is_ok()
        })
}
