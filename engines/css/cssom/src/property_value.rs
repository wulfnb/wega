//! Whether an `@property` initial value is valid for its syntax and computationally
//! independent.
//!
//! Ported from Stylo `properties_and_values/rule.rs`
//! (`PropertyRegistration::validate_initial_value`) and `properties_and_values/value.rs`
//! (`SpecifiedValue::parse` with `AllowComputationallyDependent::No`, the syntax-component
//! parser and its multipliers), with the per-type parsers of `values/specified/{length,
//! angle,time,resolution,percentage,color,image}.rs` and `url/servo.rs` (MPL-2.0).
//!
//! Every data type takes one component value, except the transform types, which are not
//! ported. Math functions, gradients and other image functions are not ported either; colors
//! are checked by `wega-css-color`.
use crate::font_face::{PResult, invalid, is_math_function, is_unported, unported};
use crate::property_rule::{Component, Multiplier, Name, is_css_wide_keyword, is_custom_ident};
use cssparser::{BasicParseErrorKind, ParseError, Parser, Token};
use wega_css_specified::Specified;

/// The result of checking an initial value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check {
    Valid,
    Invalid,
    Unported,
}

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

/// One component value of data type `ty`.
fn data_type(ty: &str, input: &mut Parser<'_>) -> PResult<()> {
    match ty {
        "transform-function" | "transform-list" => return unported(),
        "url" => return url(input),
        "image" => {
            if input.try_parse(url).is_ok() {
                return Ok(());
            }
            return match input.next()? {
                Token::Function(_) => unported(),
                _ => invalid(),
            };
        }
        "color" => {
            input.skip_whitespace();
            let start = input.position();
            if matches!(
                input.next()?,
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
            ) {
                input.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok(())
                })?;
            }
            return match wega_css_specified::color(input.slice_from(start)) {
                Specified::Parsed(Some(_)) => Ok(()),
                Specified::Parsed(None) => invalid(),
                Specified::Unported => unported(),
            };
        }
        _ => {}
    }
    let token = input.next()?.clone();
    let valid = match (ty, &token) {
        (_, Token::Function(name)) if is_math_function(name) && ty != "string" => {
            return if ty == "custom-ident" {
                invalid()
            } else {
                unported()
            };
        }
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
fn one(component: &Component, input: &mut Parser<'_>) -> PResult<()> {
    match &component.name {
        Name::DataType(ty) => data_type(ty, input),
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
fn value(component: &Component, input: &mut Parser<'_>) -> PResult<()> {
    one(component, input)?;
    if let Some(multiplier) = component.multiplier {
        while separator(multiplier, input)? {
            one(component, input)?;
        }
    }
    Ok(())
}

/// Check initial value `css` (with no substitution functions) against the syntax
/// `components` (the universal syntax when empty).
pub(crate) fn check(css: &str, components: &[Component]) -> Check {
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
        return Check::Invalid;
    }
    if components.is_empty() {
        return Check::Valid;
    }
    for component in components {
        match input.try_parse(|p| p.parse_entirely(|p| value(component, p))) {
            Ok(()) => return Check::Valid,
            Err(e) if is_unported(&e) => return Check::Unported,
            Err(_) => {}
        }
    }
    Check::Invalid
}
