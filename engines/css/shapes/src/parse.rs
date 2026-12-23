//! Shared parsing helpers: the parse context that records unported parts, and the leaf
//! values (`<length-percentage>`, `<angle>`, `url()`, keywords) as Stylo parses them.
//!
//! Ported from Stylo `values/specified/length.rs` (`LengthPercentage::parse`),
//! `values/specified/angle.rs` (`Angle::parse`) and `url/mod.rs` (`CssUrl::parse`),
//! MPL-2.0. The leaf serialization itself is `wega-css-specified`'s.
use cssparser::{ParseError, Parser, ToCss, Token};
use std::cell::Cell;
use wega_css_specified::{CalcKind, MATH_FUNCTIONS, Specified, length_percentage, math_function};

/// A parse result; the error carries no detail (Stylo's error kinds are not observable).
pub(crate) type R<T> = Result<T, ParseError<()>>;

/// An invalid value.
pub(crate) fn invalid<T>() -> R<T> {
    Err(ParseError::custom(()))
}

/// The parse context: whether a part not ported here was met (even in a branch that was
/// later abandoned), in which case the whole value is left to the fallback engine.
#[derive(Default)]
pub(crate) struct Cx {
    unported: Cell<bool>,
}

impl Cx {
    /// Records an unported part and fails the current branch.
    pub(crate) fn unported<T>(&self) -> R<T> {
        self.unported.set(true);
        invalid()
    }
}

/// Parses the whole `value` with `f`, serialized; leftover input is invalid. Values with
/// substitution functions are left to the fallback.
pub(crate) fn run(value: &str, f: impl FnOnce(&Cx, &mut Parser<'_>) -> R<String>) -> Specified {
    let lower = value.to_ascii_lowercase();
    if ["var(", "env(", "attr("].iter().any(|f| lower.contains(f)) {
        return Specified::Unported;
    }
    let cx = Cx::default();
    let mut parser = Parser::new(value);
    let result = parser.parse_entirely(|p| f(&cx, p));
    if cx.unported.get() {
        return Specified::Unported;
    }
    Specified::Parsed(result.ok())
}

/// The value of one token whose specified-value identity is a number with a unit.
#[derive(Clone, Debug, PartialEq)]
enum Key {
    /// A plain dimension or percentage: the value (a percentage as a fraction) and the
    /// lowercase unit (`%` for percentages).
    Dim(f32, String),
    /// A math function, compared by its serialization.
    Calc(String),
}

/// A specified `<length-percentage>`: its serialization, and what Stylo's `PartialEq` and
/// `is_zero` see.
#[derive(Clone, Debug)]
pub(crate) struct Lp {
    pub(crate) css: String,
    key: Key,
}

impl PartialEq for Lp {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Lp {
    /// Stylo's `Zero::is_zero`: a zero length or percentage; math functions never are.
    pub(crate) fn is_zero(&self) -> bool {
        matches!(self.key, Key::Dim(v, _) if v == 0.0)
    }

    /// A literal `50%` (Stylo's `PositionComponent::is_center` test).
    pub(crate) fn is_half(&self) -> bool {
        matches!(&self.key, Key::Dim(v, unit) if *v == 0.5 && unit == "%")
    }
}

/// Consumes one component (a function with its arguments, or one token) and returns the
/// token and the component's text.
pub(crate) fn component<'i>(p: &mut Parser<'i>) -> R<(Token<'i>, &'i str)> {
    let start = p.position();
    let token = p.next()?.clone();
    if let Token::Function(_) = token {
        p.parse_nested_block(|p| {
            while p.next().is_ok() {}
            Ok::<_, ParseError<()>>(())
        })?;
    }
    Ok((token, p.slice_from(start).trim()))
}

fn is_math(name: &str) -> bool {
    MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f))
}

/// A math function of `kind`, serialized.
fn math(cx: &Cx, name: &str, text: &str, kind: CalcKind) -> R<String> {
    if !is_math(name) {
        return invalid();
    }
    match math_function(text, kind) {
        Specified::Parsed(Some(css)) => Ok(css),
        Specified::Parsed(None) => invalid(),
        Specified::Unported => cx.unported(),
    }
}

/// The length units `wega_css_specified::length_percentage` serializes (Stylo's
/// `NoCalcLength` in the Servo build).
const LENGTH_UNITS: &[&str] = &[
    "px", "in", "cm", "mm", "q", "pt", "pc", "em", "ex", "ch", "cap", "ic", "rem", "rex", "rch",
    "rcap", "ric", "lh", "rlh", "vw", "vh", "vmin", "vmax", "vb", "vi", "svw", "svh", "svmin",
    "svmax", "svb", "svi", "lvw", "lvh", "lvmin", "lvmax", "lvb", "lvi", "dvw", "dvh", "dvmin",
    "dvmax", "dvb", "dvi",
];

/// `LengthPercentage::parse` (or `NonNegativeLengthPercentage::parse` when `non_negative`).
/// Math functions keep their expression; ranges in them are clamped only once computed.
pub(crate) fn lp(cx: &Cx, p: &mut Parser<'_>, non_negative: bool) -> R<Lp> {
    lp_with(cx, p, non_negative, true)
}

/// `NonNegativeLength::parse`: [`lp`] without percentages.
pub(crate) fn non_negative_length(cx: &Cx, p: &mut Parser<'_>) -> R<Lp> {
    lp_with(cx, p, true, false)
}

fn lp_with(cx: &Cx, p: &mut Parser<'_>, non_negative: bool, percent: bool) -> R<Lp> {
    let (token, text) = component(p)?;
    let kind = if percent {
        CalcKind::LengthPercentage
    } else {
        CalcKind::Length
    };
    let key = match &token {
        Token::Function(name) => {
            let css = math(cx, name, text, kind)?;
            return Ok(Lp {
                key: Key::Calc(css.clone()),
                css,
            });
        }
        // `-0` would serialize from Stylo's `from_px(-0.)`; not worth porting.
        Token::Number { value, .. } if *value == 0.0 && value.is_sign_negative() => {
            return cx.unported();
        }
        Token::Number { value, .. } if *value == 0.0 => Key::Dim(0.0, "px".into()),
        Token::Dimension { value, unit, .. } => {
            let unit = unit.to_ascii_lowercase();
            if !LENGTH_UNITS.contains(&unit.as_str()) {
                // Container query units are left to Stylo; anything else is no length.
                return if unit.starts_with("cq") {
                    cx.unported()
                } else {
                    invalid()
                };
            }
            Key::Dim(*value, unit)
        }
        Token::Percentage { unit_value, .. } if percent => Key::Dim(*unit_value, "%".into()),
        _ => return invalid(),
    };
    match length_percentage(text, &[], !non_negative, percent) {
        Specified::Parsed(Some(css)) => Ok(Lp { css, key }),
        Specified::Parsed(None) => invalid(),
        Specified::Unported => cx.unported(),
    }
}

/// A specified `<angle>` (`Angle::parse`, no unitless zero): serialization and whether it
/// is a literal zero (Stylo's `is_zero`; math functions never are).
pub(crate) struct Angle {
    pub(crate) css: String,
    pub(crate) zero: bool,
    /// The angle in degrees as Stylo computes it (`NoCalcAngle::degrees`), `None` for math.
    pub(crate) degrees: Option<f32>,
}

pub(crate) fn angle(cx: &Cx, p: &mut Parser<'_>) -> R<Angle> {
    let (token, text) = component(p)?;
    match &token {
        Token::Function(name) => Ok(Angle {
            css: math(cx, name, text, CalcKind::Angle)?,
            zero: false,
            degrees: None,
        }),
        Token::Dimension { value, unit, .. } => {
            let unit = unit.to_ascii_lowercase();
            if !["deg", "grad", "rad", "turn"].contains(&unit.as_str()) {
                return invalid();
            }
            if !value.is_finite() {
                return cx.unported();
            }
            let degrees = match unit.as_str() {
                "deg" => *value,
                "rad" => value * (180.0 / std::f32::consts::PI),
                "turn" => value * 360.0,
                _ => value * (180.0 / 200.0),
            };
            Ok(Angle {
                css: format!("{}{unit}", value.to_css_string()),
                zero: *value == 0.0,
                degrees: Some(degrees),
            })
        }
        _ => invalid(),
    }
}

/// A `url()` (`CssUrl::parse`), serialized with the authored URL as a CSS string.
pub(crate) fn url(p: &mut Parser<'_>) -> R<String> {
    let url = p.expect_url()?;
    let mut out = String::from("url(");
    cssparser::serialize_string(&url, &mut out).map_err(|_| ParseError::custom(()))?;
    out.push(')');
    Ok(out)
}

/// One of `words` (ASCII case-insensitive), as a derived `Parse` for a keyword enum.
pub(crate) fn keyword(p: &mut Parser<'_>, words: &[&'static str]) -> R<&'static str> {
    let ident = p.expect_ident()?;
    match words.iter().find(|w| ident.eq_ignore_ascii_case(w)) {
        Some(word) => Ok(word),
        None => invalid(),
    }
}

/// Whether the next token is the ident `word` (consumed if so).
pub(crate) fn word(p: &mut Parser<'_>, word: &str) -> bool {
    p.try_parse(|p| p.expect_ident_matching(word)).is_ok()
}

/// A plain number as Stylo's `CSSFloat::to_css` writes it.
pub(crate) fn number(v: f32) -> String {
    v.to_css_string()
}
