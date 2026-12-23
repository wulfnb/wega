//! `color-mix()`, kept as written apart from normalized percentages.
//!
//! Ported from Stylo `values/specified/color.rs` (`ColorMix::parse`),
//! `values/generics/color.rs` (`ColorMix::to_css`) and `color/mix.rs`
//! (`ColorInterpolationMethod`) (MPL-2.0).
use super::absolute::ColorSpace;
use super::component::PResult;
use cssparser::{ParseError, Parser, Token};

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

/// A percentage in [0%, 100%] (Stylo `Percentage::parse_zero_to_a_hundred`): its unit value,
/// with its serialization when it is a math function.
type Percentage = (f32, Option<String>);

fn parse_percentage(input: &mut Parser) -> PResult<Percentage> {
    match input.next()?.clone() {
        Token::Percentage { unit_value, .. } if (0.0..=1.0).contains(&unit_value) => {
            Ok((unit_value, None))
        }
        Token::Function(name) => wega_css_calc::percentage(input, &name)
            .map(|(css, value)| (value, Some(css)))
            .ok_or_else(ParseError::unexpected_token),
        _ => Err(ParseError::unexpected_token()),
    }
}

/// Parse `color-mix(...)` (the function token included) and serialize it.
pub(super) fn parse(input: &mut Parser) -> PResult<String> {
    input.expect_function_matching("color-mix")?;
    input.parse_nested_block(|input| {
        // The interpolation method may be omitted, for `in oklab`.
        let interpolation = input
            .try_parse(|input| -> PResult<_> {
                let interpolation = parse_interpolation(input)?;
                input.expect_comma()?;
                Ok(interpolation)
            })
            .ok()
            .flatten();

        // `layout.css.color-mix-multi-color.enabled` is true: one or more items.
        let mut items: Vec<(String, Option<Percentage>)> = Vec::new();
        loop {
            let mut percentage = input.try_parse(parse_percentage).ok();
            let color = super::parse_color(input)?;
            if percentage.is_none() {
                percentage = input.try_parse(parse_percentage).ok();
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
                Some((p, _)) => sum_specified += p,
                None => missing += 1,
            }
        }
        // Next to a math function, an omitted percentage stays omitted.
        let any_math = items.iter().any(|(_, p)| matches!(p, Some((_, Some(_)))));
        let default = match missing {
            _ if any_math => None,
            0 => None,
            m if m == items.len() => Some(1.0 / items.len() as f32),
            m => Some((1.0 - sum_specified) / m as f32),
        };
        if let Some(default) = default {
            for (_, percentage) in &mut items {
                percentage.get_or_insert((default, None));
            }
        }

        let mut out = String::from("color-mix(");
        if let Some(interpolation) = interpolation {
            out.push_str(&interpolation);
            out.push_str(", ");
        }
        // Every percentage is omitted when all equal 100% / N.
        let uniform = 1.0 / items.len() as f32;
        let omit_all = items
            .iter()
            .all(|(_, p)| matches!(p, Some((p, None)) if *p == uniform));
        for (i, (color, percentage)) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(color);
            if let Some((value, math)) = percentage
                && !omit_all
            {
                out.push(' ');
                match math {
                    Some(css) => out.push_str(css),
                    None => out.push_str(&wega_css_calc::dimension(value * 100., "%")),
                }
            }
        }
        out.push(')');
        Ok(out)
    })
}
