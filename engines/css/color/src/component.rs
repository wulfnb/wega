//! A single color component: `none`, a number, percentage or angle, or a channel keyword of
//! a relative color (`r`, `h`, `alpha`, ...).
//!
//! Ported from Stylo `color/component.rs` and the component parsers of `color/parsing.rs`
//! (MPL-2.0). Math functions are parsed by `wega-css-calc`.
use cssparser::{ParseError, Parser, ToCss, Token};
use wega_css_calc::{ColorMath, ColorMathType};

pub(super) type PResult<T> = Result<T, ParseError<()>>;

/// The channel keywords a component may hold (Stylo `ChannelKeyword`).
pub(super) type Channels = &'static [&'static str];

/// No channel keywords: an absolute color.
pub(super) const NO_CHANNELS: Channels = &[];
/// sRGB colors: `rgb()` and the RGB spaces of `color()`.
pub(super) const RGB: Channels = &["r", "g", "b", "alpha"];
/// `hsl()`.
pub(super) const HSL: Channels = &["h", "s", "l", "alpha"];
/// `hwb()`.
pub(super) const HWB: Channels = &["h", "w", "b", "alpha"];
/// `lab()` and `oklab()`.
pub(super) const LAB: Channels = &["l", "a", "b", "alpha"];
/// `lch()` and `oklch()`.
pub(super) const LCH: Channels = &["l", "c", "h", "alpha"];
/// The XYZ spaces of `color()`.
pub(super) const XYZ: Channels = &["x", "y", "z", "alpha"];
/// `alpha()`.
pub(super) const ALPHA: Channels = &["alpha"];

/// A component value (Stylo `NumberOrPercentageComponent` / `NumberOrAngleComponent`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Value {
    Number(f32),
    /// The value divided by 100.
    Percentage(f32),
    /// In degrees.
    Angle(f32),
}

impl Value {
    /// The value as a number; percentages are relative to `basis`, angles in degrees.
    pub(super) fn to_number(self, basis: f32) -> f32 {
        match self {
            Value::Number(v) | Value::Angle(v) => v,
            Value::Percentage(v) => v * basis,
        }
    }

    fn write(self, out: &mut String) {
        let (value, unit) = match self {
            Value::Number(v) => (v, ""),
            Value::Percentage(v) => (v * 100., "%"),
            Value::Angle(v) => (v, "deg"),
        };
        // An out-of-range literal is infinite: Stylo writes the nearest finite number here,
        // not a `calc()` keyword.
        out.push_str(&value.to_css_string());
        out.push_str(unit);
    }
}

/// One component of a color function (Stylo `ColorComponent`).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Component {
    None,
    Value(Value),
    Channel(&'static str),
    Calc(ColorMath),
    /// An alpha that was not written.
    AlphaOmitted,
}

impl Component {
    pub(super) fn is_none(&self) -> bool {
        matches!(self, Component::None)
    }

    /// The value, with an omitted alpha as 1 and `none` as `Ok(None)`; `Err` when it is not
    /// known at parse time (Stylo `resolve`).
    pub(super) fn resolve(&self) -> Result<Option<Value>, ()> {
        Ok(match self {
            Component::Value(v) => Some(*v),
            Component::AlphaOmitted => Some(Value::Number(1.0)),
            Component::None => None,
            Component::Channel(_) => return Err(()),
            Component::Calc(math) => {
                let value = math.value.ok_or(())?;
                Some(match math.ty {
                    ColorMathType::Number => Value::Number(value),
                    ColorMathType::Percentage => Value::Percentage(value),
                    ColorMathType::Angle => Value::Angle(value),
                })
            }
        })
    }

    /// Whether this is (or resolves to) a number.
    pub(super) fn could_be_number(&self) -> bool {
        match self {
            Component::None | Component::AlphaOmitted | Component::Channel(_) => true,
            Component::Value(v) => matches!(v, Value::Number(_)),
            Component::Calc(math) => math.ty == ColorMathType::Number,
        }
    }

    /// Whether this is (or resolves to) a percentage; channel keywords are numbers.
    pub(super) fn could_be_percentage(&self) -> bool {
        match self {
            Component::None | Component::AlphaOmitted => true,
            Component::Channel(_) => false,
            Component::Value(v) => matches!(v, Value::Percentage(_)),
            Component::Calc(math) => math.ty == ColorMathType::Percentage,
        }
    }

    pub(super) fn write(&self, out: &mut String) {
        match self {
            Component::None => out.push_str("none"),
            Component::Value(v) => v.write(out),
            Component::Calc(math) => out.push_str(&math.css),
            Component::Channel(name) => out.push_str(name),
            Component::AlphaOmitted => debug_assert!(false, "an omitted alpha is not written"),
        }
    }
}

/// What a component accepts besides `none` and channel keywords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A number: a percentage token parses (its type is checked after), but a math function
    /// may not hold percentages.
    Number,
    NumberOrPercentage,
    NumberOrAngle,
}

/// Degrees per unit, as Stylo's `NoCalcAngle::degrees`.
fn angle_degrees(value: f32, unit: &str) -> Option<f32> {
    const DEG_PER_RAD: f32 = 180.0 / std::f32::consts::PI;
    const DEG_PER_TURN: f32 = 360.0;
    const DEG_PER_GRAD: f32 = 180.0 / 200.0;
    Some(match unit.to_ascii_lowercase().as_str() {
        "deg" => value,
        "rad" => value * DEG_PER_RAD,
        "turn" => value * DEG_PER_TURN,
        "grad" => value * DEG_PER_GRAD,
        _ => return None,
    })
}

/// Parse one component (Stylo `ColorComponent::parse`).
pub(super) fn parse(
    input: &mut Parser,
    allow_none: bool,
    channels: Channels,
    kind: Kind,
) -> PResult<Component> {
    match input.next()?.clone() {
        Token::Ident(ident) if allow_none && ident.eq_ignore_ascii_case("none") => {
            Ok(Component::None)
        }
        Token::Ident(ident) => channels
            .iter()
            .find(|c| ident.eq_ignore_ascii_case(c))
            .map(|c| Component::Channel(c))
            .ok_or_else(ParseError::unexpected_token),
        Token::Function(name) => wega_css_calc::color_component(
            input,
            &name,
            kind == Kind::NumberOrPercentage,
            kind == Kind::NumberOrAngle,
            channels,
        )
        .map(Component::Calc)
        .ok_or_else(ParseError::unexpected_token),
        Token::Number { value, .. } => Ok(Component::Value(Value::Number(value))),
        Token::Percentage { unit_value, .. } if kind != Kind::NumberOrAngle => {
            Ok(Component::Value(Value::Percentage(unit_value)))
        }
        Token::Dimension { value, unit, .. } if kind == Kind::NumberOrAngle => {
            match angle_degrees(value, &unit) {
                Some(degrees) => Ok(Component::Value(Value::Angle(degrees))),
                None => Err(ParseError::unexpected_token()),
            }
        }
        _ => Err(ParseError::unexpected_token()),
    }
}

/// A `<number> | <percentage>` (or `none`, or a channel keyword).
pub(super) fn number_or_percentage(
    input: &mut Parser,
    allow_none: bool,
    channels: Channels,
) -> PResult<Component> {
    parse(input, allow_none, channels, Kind::NumberOrPercentage)
}

/// A `<number> | <angle>` (or `none`, or a channel keyword).
pub(super) fn number_or_angle(
    input: &mut Parser,
    allow_none: bool,
    channels: Channels,
) -> PResult<Component> {
    parse(input, allow_none, channels, Kind::NumberOrAngle)
}

/// A `<percentage>` (Stylo `parse_percentage`).
pub(super) fn percentage(
    input: &mut Parser,
    allow_none: bool,
    channels: Channels,
) -> PResult<Component> {
    let value = number_or_percentage(input, allow_none, channels)?;
    if value.could_be_percentage() {
        Ok(value)
    } else {
        Err(ParseError::unexpected_token())
    }
}

/// A `<number>` (Stylo `parse_number`).
pub(super) fn number(
    input: &mut Parser,
    allow_none: bool,
    channels: Channels,
) -> PResult<Component> {
    let value = parse(input, allow_none, channels, Kind::Number)?;
    if value.could_be_number() {
        Ok(value)
    } else {
        Err(ParseError::unexpected_token())
    }
}

/// The alpha of the legacy comma syntax: `, <alpha>` or nothing.
pub(super) fn legacy_alpha(input: &mut Parser) -> PResult<Component> {
    if input.is_exhausted() {
        return Ok(Component::AlphaOmitted);
    }
    input.expect_comma()?;
    number_or_percentage(input, false, NO_CHANNELS)
}

/// The alpha of the modern syntax: `/ <alpha>` or nothing.
pub(super) fn modern_alpha(input: &mut Parser, channels: Channels) -> PResult<Component> {
    if input.is_exhausted() {
        return Ok(Component::AlphaOmitted);
    }
    input.expect_delim('/')?;
    number_or_percentage(input, true, channels)
}
