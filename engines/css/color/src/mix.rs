//! `color-mix()`, kept as written apart from normalized percentages.
//!
//! Ported from Stylo `values/specified/color.rs` (`ColorMix::parse`),
//! `values/generics/color.rs` (`ColorMix::to_css`) and `color/mix.rs`
//! (`ColorInterpolationMethod`) (MPL-2.0).
use super::absolute::ColorSpace;
use super::component::{PResult, attempt, is_math_function, unported};
use cssparser::{ParseError, Parser, ToCss, Token};

/// A hue interpolation method (Stylo `HueInterpolationMethod`).
const HUE_METHODS: &[&str] = &["shorter", "longer", "increasing", "decreasing", "specified"];

/// `in <color-space> [<hue-interpolation-method> hue]?`, serialized (the `shorter` hue
/// method, the default, is not written).
fn interpolation(input: &mut Parser) -> PResult<String> {
    input.expect_ident_matching("in")?;
    let space =
        ColorSpace::parse(input.expect_ident()?).ok_or_else(ParseError::unexpected_token)?;
    // Unless written, the hue method is `shorter` (and is not serialized).
    let mut hue = "shorter";
    if space.is_polar() {
        let method = input.try_parse(|input| -> PResult<&'static str> {
            let ident = input.expect_ident()?.clone();
            let method = HUE_METHODS
                .iter()
                .find(|m| ident.eq_ignore_ascii_case(m))
                .ok_or_else(ParseError::unexpected_token)?;
            input.expect_ident_matching("hue")?;
            Ok(method)
        });
        if let Ok(method) = method {
            hue = method;
        }
    }
    let mut out = format!("in {}", space.name());
    if hue != "shorter" {
        out.push_str(&format!(" {hue} hue"));
    }
    Ok(out)
}

/// A `<color-interpolation-method>` (Stylo `ColorInterpolationMethod::parse`), serialized,
/// consumed only when it parses.
pub fn interpolation_method(input: &mut Parser) -> Option<String> {
    input.try_parse(interpolation).ok()
}

/// [`interpolation`], or `None` for the default (`in oklab`, which is omitted).
fn parse_interpolation(input: &mut Parser) -> PResult<Option<String>> {
    let method = interpolation(input)?;
    Ok((method != "in oklab").then_some(method))
}

/// A percentage in [0%, 100%] (Stylo `Percentage::parse_zero_to_a_hundred`), as a unit
/// value; a math function is [`super::component::Unported`].
fn parse_percentage(input: &mut Parser) -> PResult<f32> {
    match input.next()?.clone() {
        Token::Percentage { unit_value, .. } if (0.0..=1.0).contains(&unit_value) => Ok(unit_value),
        Token::Function(name) if is_math_function(&name) => unported(),
        _ => Err(ParseError::unexpected_token()),
    }
}

/// Parse `color-mix(...)` (the function token included) and serialize it.
pub(super) fn parse(input: &mut Parser) -> PResult<String> {
    input.expect_function_matching("color-mix")?;
    input.parse_nested_block(|input| {
        // The interpolation method may be omitted, for `in oklab`.
        let interpolation = attempt(input, |input| {
            let interpolation = parse_interpolation(input)?;
            input.expect_comma()?;
            Ok(interpolation)
        })?
        .flatten();

        // `layout.css.color-mix-multi-color.enabled` is true: one or more items.
        let mut items: Vec<(String, Option<f32>)> = Vec::new();
        loop {
            let mut percentage = attempt(input, parse_percentage)?;
            let color = super::parse_color(input)?;
            if percentage.is_none() {
                percentage = attempt(input, parse_percentage)?;
            }
            items.push((color, percentage));
            if input.try_parse(|i| i.expect_comma()).is_err() {
                break;
            }
        }

        // Normalize the omitted percentages (css-values-5 "normalize mix percentages").
        let (mut sum_specified, mut missing) = (0.0f32, 0usize);
        for (_, percentage) in &items {
            match percentage {
                Some(p) => sum_specified += p,
                None => missing += 1,
            }
        }
        let default = match missing {
            0 => None,
            m if m == items.len() => Some(1.0 / items.len() as f32),
            m => Some((1.0 - sum_specified) / m as f32),
        };
        let percentages: Vec<f32> = items
            .iter()
            .map(|(_, p)| p.or(default).unwrap_or_default())
            .collect();

        let mut out = String::from("color-mix(");
        if let Some(interpolation) = interpolation {
            out.push_str(&interpolation);
            out.push_str(", ");
        }
        // Every percentage is omitted when all equal 100% / N.
        let uniform = 1.0 / items.len() as f32;
        let omit_all = percentages.iter().all(|p| *p == uniform);
        for (i, ((color, _), percentage)) in items.iter().zip(&percentages).enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(color);
            if !omit_all {
                out.push(' ');
                let _ = (percentage * 100.).to_css(&mut out);
                out.push('%');
            }
        }
        out.push(')');
        Ok(out)
    })
}
