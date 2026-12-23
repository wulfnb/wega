//! Easing functions (`animation-timing-function`, `transition-timing-function`).
//!
//! Ported from Stylo `values/{specified,generics}/easing.rs` and `piecewise_linear.rs`
//! (MPL-2.0). As there, a math function must be known at parse time.
use super::Specified;
use cssparser::{ParseError, Parser, ToCss, Token};
use wega_css_calc::{ColorMathType, color_component};

type PResult<T> = Result<T, ParseError<()>>;

fn invalid<T>() -> PResult<T> {
    Err(ParseError::unexpected_token())
}

/// One easing function, serialized as Stylo does.
pub fn timing_function(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    let result = parser.parse_entirely(|p| -> PResult<String> {
        match p.next()?.clone() {
            Token::Ident(ident) => {
                let lower = ident.to_ascii_lowercase();
                Ok(match lower.as_str() {
                    "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out" => lower,
                    "step-start" => "steps(1, start)".into(),
                    "step-end" => "steps(1)".into(),
                    _ => return invalid(),
                })
            }
            Token::Function(name) => {
                let name = name.to_ascii_lowercase();
                p.parse_nested_block(|p| match name.as_str() {
                    "cubic-bezier" => cubic_bezier(p),
                    "steps" => steps(p),
                    "linear" => linear(p),
                    _ => invalid(),
                })
            }
            _ => invalid(),
        }
    });
    Specified::Parsed(result.ok())
}

/// A math function (its name just consumed) of type `ty`: its serialization and value.
fn math(p: &mut Parser<'_>, name: &str, ty: ColorMathType) -> PResult<(String, f32)> {
    let percentages = ty == ColorMathType::Percentage;
    match color_component(p, name, percentages, false, &[]) {
        Some(math) if math.ty == ty => match math.value {
            Some(value) => Ok((math.css, value)),
            None => invalid(),
        },
        _ => invalid(),
    }
}

/// A number: its serialization and value.
fn number(p: &mut Parser<'_>) -> PResult<(String, f32)> {
    match p.next()?.clone() {
        Token::Number { value, .. } => Ok((value.to_css_string(), value)),
        Token::Function(name) => math(p, &name, ColorMathType::Number),
        _ => invalid(),
    }
}

/// A percentage, divided by 100.
fn percentage(p: &mut Parser<'_>) -> PResult<f32> {
    match p.next()?.clone() {
        Token::Percentage { unit_value, .. } => Ok(unit_value),
        Token::Function(name) => math(p, &name, ColorMathType::Percentage).map(|(_, value)| value),
        _ => invalid(),
    }
}

fn cubic_bezier(p: &mut Parser<'_>) -> PResult<String> {
    let mut css = Vec::with_capacity(4);
    for i in 0..4 {
        if i > 0 {
            p.expect_comma()?;
        }
        let (text, value) = number(p)?;
        // The x coordinates are the first and third numbers.
        if i % 2 == 0 && !(0.0..=1.0).contains(&value) {
            return invalid();
        }
        css.push(text);
    }
    Ok(format!("cubic-bezier({})", css.join(", ")))
}

fn steps(p: &mut Parser<'_>) -> PResult<String> {
    let (count, value) = match p.next()?.clone() {
        Token::Number {
            int_value: Some(n), ..
        } if n >= 1 => (n.to_string(), n),
        // The range of a math function is not checked here; it rounds to an integer.
        Token::Function(name) => {
            let (css, value) = math(p, &name, ColorMathType::Number)?;
            (css, (value + 0.5).floor() as i32)
        }
        _ => return invalid(),
    };
    let position = if p.try_parse(|p| p.expect_comma()).is_ok() {
        let ident = p.expect_ident()?.to_ascii_lowercase();
        match ident.as_str() {
            "jump-start" | "jump-end" | "jump-none" | "jump-both" | "start" | "end" => ident,
            _ => return invalid(),
        }
    } else {
        "end".into()
    };
    if position == "jump-none" && value <= 1 {
        return invalid();
    }
    Ok(if position == "end" || position == "jump-end" {
        format!("steps({count})")
    } else {
        format!("steps({count}, {position})")
    })
}

/// `linear()`: every stop is serialized with its resolved input.
fn linear(p: &mut Parser<'_>) -> PResult<String> {
    let mut stops: Vec<(f32, Option<f32>)> = Vec::new();
    let items = p.parse_comma_separated(|p| {
        let mut start = p.try_parse(percentage).ok();
        let mut end = p.try_parse(percentage).ok();
        let (_, output) = number(p)?;
        if start.is_none() {
            start = p.try_parse(percentage).ok();
            end = p.try_parse(percentage).ok();
        }
        stops.push((output, start));
        if end.is_some() {
            stops.push((output, end));
        }
        Ok::<_, ParseError<()>>(())
    })?;
    // One stop is invalid, even if it makes two points.
    if items.len() < 2 {
        return invalid();
    }
    let css: Vec<String> = resolve_inputs(&stops)
        .iter()
        .zip(&stops)
        .map(|(x, (y, _))| format!("{} {}%", y.to_css_string(), (x * 100.0).to_css_string()))
        .collect();
    Ok(format!("linear({})", css.join(", ")))
}

/// The input of each stop (Stylo `PiecewiseLinearFunctionBuilder`): the first defaults to 0
/// and the last to 1, inputs never decrease, and the missing ones are spread evenly.
fn resolve_inputs(stops: &[(f32, Option<f32>)]) -> Vec<f32> {
    let mut largest: Option<f32> = None;
    let mut inputs: Vec<Option<f32>> = Vec::with_capacity(stops.len());
    for (i, (_, x)) in stops.iter().enumerate() {
        let x = x.filter(|x| x.is_finite()).or((i == 0).then_some(0.0));
        let x = x.map(|x| largest.map_or(x, |l| x.max(l)));
        largest = x.or(largest);
        inputs.push(x);
    }
    if let Some(last) = inputs.last_mut() {
        last.get_or_insert(largest.filter(|x| *x > 1.0).unwrap_or(1.0));
    }
    let mut out: Vec<f32> = Vec::with_capacity(inputs.len());
    for (i, x) in inputs.iter().enumerate() {
        let Some(x) = *x else { continue };
        let missing = i - out.len();
        if let Some(&start) = out.last().filter(|_| missing > 0) {
            let increment = (x - start) / (missing + 1) as f32;
            out.extend((1..=missing).map(|j| increment * j as f32 + start));
        }
        out.push(x);
    }
    out
}
