//! Math functions: `calc()`, `min()`, `max()`, `clamp()`.
use crate::*;
use cssparser::{ParseError, Parser, Token};
type Error = ParseError<()>;

// Length expressions retain dimensional terms until the containing block is known.
/// A unitless `calc()`/`min()`/`max()`/`clamp()` result, e.g. `calc(10 * -1)`.
pub fn calc_number(css: &str) -> Option<f64> {
    match parse_math(css)? {
        Quantity::Number(n) if n.is_finite() => Some(n),
        _ => None,
    }
}

pub fn calc_length(css: &str) -> Option<Length> {
    match parse_math(css)? {
        Quantity::Number(0.0) => Some(Length::Calc([0.0; 4])),
        Quantity::Number(_) => None,
        Quantity::Length(v) => Some(Length::Calc(v)),
        Quantity::Clamp(v) => Some(Length::Clamp(v.map(|v| v.map(|x| x as f32)))),
    }
}

fn parse_math(css: &str) -> Option<Quantity> {
    let mut p = Parser::new(css);
    p.parse_entirely(|p| {
        let name = p.expect_function()?.to_ascii_lowercase();
        p.parse_nested_block(|p| math_function(&name, p, 0))
    })
    .ok()
}

/// The arguments of `calc()`, `min()`, `max()` or `clamp()`.
fn math_function(name: &str, p: &mut Parser<'_>, depth: usize) -> Result<Quantity, Error> {
    let error = || ParseError::unexpected_token();
    if name == "calc" {
        return expression(p, depth);
    }
    if !matches!(name, "min" | "max" | "clamp") {
        return Err(error());
    }
    let args = p.parse_comma_separated(|p| expression(p, depth))?;
    if name == "clamp" && args.len() != 3 {
        return Err(error());
    }
    let pick = |values: &[f64]| match (name, values) {
        ("clamp", [lo, value, hi]) => value.min(*hi).max(*lo),
        ("min", _) => values.iter().copied().fold(f64::INFINITY, f64::min),
        _ => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    };
    let numbers = args.iter().map(|q| match q {
        Quantity::Number(n) => Some(*n),
        _ => None,
    });
    if let Some(numbers) = numbers.collect::<Option<Vec<f64>>>() {
        return Ok(Quantity::Number(pick(&numbers)));
    }
    // A bare zero counts as a length here.
    let args = args.into_iter().map(|q| match q {
        Quantity::Number(0.0) => Ok(Quantity::Length([0.0; 4])),
        Quantity::Number(_) => Err(error()),
        q => Ok(q),
    });
    let args = args.collect::<Result<Vec<_>, _>>()?;
    let pixels = args.iter().map(|q| match q {
        Quantity::Length([px, 0.0, 0.0, 0.0]) => Some(*px),
        _ => None,
    });
    if let Some(pixels) = pixels.collect::<Option<Vec<f64>>>() {
        return Ok(Quantity::Length([pick(&pixels), 0.0, 0.0, 0.0]));
    }
    let bound = |v: f64| [v, 0.0, 0.0, 0.0];
    let (inf, neg) = (bound(f64::INFINITY), bound(f64::NEG_INFINITY));
    use Quantity::{Clamp, Length as Linear};
    Ok(match (name, args.as_slice()) {
        ("clamp", [Linear(lo), Linear(value), Linear(hi)]) => Clamp([*lo, *value, *hi]),
        ("min" | "max", [only]) => *only,
        // One of the two is already bounded on the other side.
        ("min", [Clamp([lo, v, hi]), Linear(a), ..] | [Linear(a), Clamp([lo, v, hi]), ..])
            if *hi == inf =>
        {
            Clamp([*lo, *v, *a])
        }
        ("max", [Clamp([lo, v, hi]), Linear(a), ..] | [Linear(a), Clamp([lo, v, hi]), ..])
            if *lo == neg =>
        {
            Clamp([*a, *v, *hi])
        }
        // Mixed-unit lists beyond two arguments keep the first pair.
        ("min", [Linear(a), Linear(b), ..]) => Clamp([neg, *a, *b]),
        ("max", [Linear(a), Linear(b), ..]) => Clamp([*a, *b, inf]),
        _ => return Err(error()),
    })
}

/// A value while its expression is parsed. Lengths are linear `[px, %, em, rem]` terms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Quantity {
    Number(f64),
    Length([f64; 4]),
    /// `clamp(lo, value, hi)`; it stays one when a length is added or it is scaled.
    Clamp([[f64; 4]; 3]),
}

impl Quantity {
    fn scaled(self, scale: f64) -> Self {
        let terms = |v: [f64; 4]| v.map(|x| x * scale);
        match self {
            Self::Number(v) => Self::Number(v * scale),
            Self::Length(v) => Self::Length(terms(v)),
            Self::Clamp(_) if scale == 0.0 => Self::Length([0.0; 4]),
            Self::Clamp([lo, v, hi]) if scale < 0.0 => Self::Clamp([hi, v, lo].map(terms)),
            Self::Clamp(v) => Self::Clamp(v.map(terms)),
        }
    }
    fn plus(self, other: Self) -> Option<Self> {
        let sum = |a: [f64; 4], b: [f64; 4]| std::array::from_fn(|i| a[i] + b[i]);
        Some(match (self, other) {
            (Self::Number(a), Self::Number(b)) => Self::Number(a + b),
            (Self::Length(a), Self::Length(b)) => Self::Length(sum(a, b)),
            (Self::Clamp(c), Self::Length(l)) | (Self::Length(l), Self::Clamp(c)) => {
                Self::Clamp(c.map(|v| sum(v, l)))
            }
            _ => return None,
        })
    }
}

pub(crate) fn expression(p: &mut Parser<'_>, depth: usize) -> Result<Quantity, Error> {
    let mut a = product(p, depth)?;
    while !p.is_exhausted() {
        let op = match p.next()? {
            Token::Delim('+') => 1.0,
            Token::Delim('-') => -1.0,
            _ => return Err(ParseError::unexpected_token()),
        };
        let b = product(p, depth)?;
        a = a
            .plus(b.scaled(op))
            .ok_or_else(ParseError::unexpected_token)?;
    }
    Ok(a)
}

pub(crate) fn product(p: &mut Parser<'_>, depth: usize) -> Result<Quantity, Error> {
    let mut a = atom(p, depth)?;
    loop {
        let state = p.state();
        let op = match p.next() {
            Ok(Token::Delim('*')) => '*',
            Ok(Token::Delim('/')) => '/',
            _ => {
                p.reset(&state);
                break;
            }
        };
        let b = atom(p, depth)?;
        let (quantity, scale) = match (a, b, op) {
            (a, Quantity::Number(b), '*') => (a, b),
            (Quantity::Number(a), b, '*') => (b, a),
            (a, Quantity::Number(b), '/') if b != 0.0 => (a, 1.0 / b),
            _ => return Err(ParseError::unexpected_token()),
        };
        a = quantity.scaled(scale);
    }
    Ok(a)
}

pub(crate) fn atom(p: &mut Parser<'_>, depth: usize) -> Result<Quantity, Error> {
    if depth > 32 {
        return Err(ParseError::unexpected_token());
    }
    let mut terms = [0.0; 4];
    match p.next()?.clone() {
        Token::Number { value, .. } if value.is_finite() => {
            return Ok(Quantity::Number(value as f64));
        }
        Token::Percentage { unit_value, .. } if unit_value.is_finite() => {
            terms[1] = unit_value as f64 * 100.0
        }
        Token::Dimension { value, unit, .. } if value.is_finite() => {
            match Length::parse(&format!("{value}{unit}")).map(viewport_px) {
                Some(Length::Px(v)) => terms[0] = v,
                Some(Length::Em(v)) => terms[2] = v,
                Some(Length::Rem(v)) => terms[3] = v,
                _ => return Err(ParseError::unexpected_token()),
            }
        }
        Token::ParenthesisBlock => return p.parse_nested_block(|p| expression(p, depth + 1)),
        Token::Function(f) => {
            let name = f.to_ascii_lowercase();
            return p.parse_nested_block(|p| math_function(&name, p, depth + 1));
        }
        _ => return Err(ParseError::unexpected_token()),
    }
    Ok(Quantity::Length(terms))
}

/// Skip the rest of `input`, rejecting parse-error tokens.
pub fn consume(input: &mut Parser<'_>) -> Result<(), Error> {
    consume_at(input, 0)
}

pub(crate) fn consume_at(input: &mut Parser<'_>, depth: usize) -> Result<(), Error> {
    if depth > 64 {
        return Err(ParseError::unexpected_token());
    }
    while !input.is_exhausted() {
        let token = input.next()?.clone();
        if token.is_parse_error() {
            return Err(ParseError::unexpected_token());
        }
        if matches!(
            token,
            Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock
        ) {
            input.parse_nested_block(|p| consume_at(p, depth + 1))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_lengths_nest_in_other_math() {
        let at = |css: &str, parent: f64| calc_length(css).unwrap().resolve(parent, 10.0, 16.0);
        assert_eq!(at("calc(clamp(20rem, 25%, 26rem) / 2)", 1400.0), 175.0);
        assert_eq!(at("calc(100% - min(50%, 30px))", 100.0), 70.0);
        assert_eq!(at("calc(100% - min(50%, 30px))", 40.0), 20.0);
        assert_eq!(at("min(max(20px, 10%), 5em)", 1000.0), 50.0);
        assert_eq!(at("max(10px, 20px)", 0.0), 20.0);
        assert_eq!(calc_number("calc(2 * max(1, 3))"), Some(6.0));
        assert_eq!(calc_length("calc(1px + 2)"), None);
    }
}
