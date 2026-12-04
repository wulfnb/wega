//! `-webkit-gradient(linear | radial, …)`, which Stylo rewrites into a modern linear or
//! radial gradient: the two points become a direction (linear) or a centre (radial), each
//! stop becomes a percentage, and the stops are sorted.
//!
//! Ported from Stylo `values/specified/image.rs` (`Gradient::parse_webkit_gradient_argument`,
//! `parse_webkit_gradient_stops`) and the gradient serialization of
//! `values/generics/image.rs`, MPL-2.0. Math functions in numbers are left to the fallback.
use crate::parse::{Cx, R, invalid, number, word};
use cssparser::{Parser, Token};
use std::cmp::Ordering;
use wega_css_specified::{MATH_FUNCTIONS, Specified, color};

/// One coordinate of a point (Stylo's `Component`).
#[derive(Clone, Copy)]
enum Component {
    Center,
    Number(f32),
    /// A fraction.
    Percentage(f32),
    Side(&'static str, bool),
}

impl Component {
    /// The coordinate as a number or a fraction, for comparing points.
    fn key(self) -> (bool, f32) {
        match self {
            Component::Center => (true, 0.5),
            Component::Number(n) => (false, n),
            Component::Percentage(p) => (true, p),
            Component::Side(_, end) => (true, if end { 1.0 } else { 0.0 }),
        }
    }

    fn cmp(self, other: Self) -> Option<Ordering> {
        let ((a_percent, a), (b_percent, b)) = (self.key(), other.key());
        if a_percent != b_percent {
            return None;
        }
        a.partial_cmp(&b)
    }

    /// The coordinate as a position component of a radial gradient's centre.
    fn css(self) -> String {
        match self {
            Component::Center => "center".into(),
            Component::Number(n) => format!("{}px", number(n)),
            Component::Percentage(p) => format!("{}%", number(p * 100.0)),
            Component::Side(side, _) => side.into(),
        }
    }

    fn is_center(self) -> bool {
        match self {
            Component::Center => true,
            Component::Percentage(p) => p == 0.5,
            _ => false,
        }
    }
}

fn is_math(name: &str) -> bool {
    MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f))
}

/// A `<number>` or `<percentage>` (a fraction for a percentage).
fn number_or_percentage(cx: &Cx, p: &mut Parser<'_>) -> R<Component> {
    match p.next()?.clone() {
        Token::Number { value, .. } => Ok(Component::Number(value)),
        Token::Percentage { unit_value, .. } => Ok(Component::Percentage(unit_value)),
        Token::Function(name) if is_math(&name) => cx.unported(),
        _ => invalid(),
    }
}

/// `center | <number> | <percentage> | <side>`, with the sides `[start, end]`.
fn component(cx: &Cx, p: &mut Parser<'_>, sides: [&'static str; 2]) -> R<Component> {
    if word(p, "center") {
        return Ok(Component::Center);
    }
    if let Ok(c) = p.try_parse(|p| number_or_percentage(cx, p)) {
        return Ok(c);
    }
    let ident = p.expect_ident()?.clone();
    match sides.iter().position(|s| ident.eq_ignore_ascii_case(s)) {
        Some(i) => Ok(Component::Side(sides[i], i == 1)),
        None => invalid(),
    }
}

fn point(cx: &Cx, p: &mut Parser<'_>) -> R<(Component, Component)> {
    let x = component(cx, p, ["left", "right"])?;
    let y = component(cx, p, ["top", "bottom"])?;
    Ok((x, y))
}

/// The direction from the first point to the second, or `None` downwards (omitted).
fn direction(
    first: (Component, Component),
    second: (Component, Component),
) -> Option<&'static str> {
    use Ordering::*;
    let (Some(h), Some(v)) = (first.0.cmp(second.0), first.1.cmp(second.1)) else {
        return None;
    };
    match (h, v) {
        (Less, Less) => Some("to right bottom"),
        (Less, Equal) => Some("to right"),
        (Less, Greater) => Some("to right top"),
        (Equal, Greater) => Some("to top"),
        (Equal, Equal | Less) => None,
        (Greater, Less) => Some("to left bottom"),
        (Greater, Equal) => Some("to left"),
        (Greater, Greater) => Some("to left top"),
    }
}

/// A non-negative `<number>` (a radius).
fn radius(cx: &Cx, p: &mut Parser<'_>) -> R<f32> {
    match number_or_percentage(cx, p)? {
        Component::Number(n) if n >= 0.0 => Ok(n),
        _ => invalid(),
    }
}

/// `, from(<color>) | to(<color>) | color-stop(<number> | <percentage>, <color>)`…, sorted
/// by position and serialized; `reverse` mirrors the positions (a shrinking radial).
fn stops(cx: &Cx, p: &mut Parser<'_>, reverse: bool) -> R<Vec<String>> {
    let mut items: Vec<(String, f32)> = p
        .try_parse(|p| {
            p.expect_comma()?;
            p.parse_comma_separated(|p| {
                let function = p.expect_function()?.clone();
                p.parse_nested_block(|p| {
                    let position = if function.eq_ignore_ascii_case("color-stop") {
                        let position = match number_or_percentage(cx, p)? {
                            Component::Number(n) | Component::Percentage(n) => n,
                            _ => unreachable!("a number or percentage"),
                        };
                        p.expect_comma()?;
                        position
                    } else if function.eq_ignore_ascii_case("from") {
                        0.0
                    } else if function.eq_ignore_ascii_case("to") {
                        1.0
                    } else {
                        return invalid();
                    };
                    let start = p.position();
                    while p.next().is_ok() {}
                    let color = match color(p.slice_from(start)) {
                        Specified::Parsed(Some(css)) => css,
                        Specified::Parsed(None) => return invalid(),
                        Specified::Unported => return cx.unported(),
                    };
                    if color.eq_ignore_ascii_case("currentcolor") {
                        return invalid();
                    }
                    Ok((color, if reverse { 1.0 - position } else { position }))
                })
            })
        })
        .unwrap_or_default();
    match items.len() {
        // Stylo's `Color::transparent()`, an rgba value rather than the keyword.
        0 => {
            let transparent = || "rgba(0, 0, 0, 0)".to_owned();
            items = vec![(transparent(), 0.0), (transparent(), 1.0)];
        }
        1 => items.push(items[0].clone()),
        _ => items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal)),
    }
    Ok(items
        .into_iter()
        .map(|(color, position)| format!("{color} {}%", number(position * 100.0)))
        .collect())
}

/// The arguments of `-webkit-gradient()`, as the modern gradient Stylo makes of them.
pub(crate) fn webkit_gradient(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let kind = p.expect_ident()?.clone();
    p.expect_comma()?;
    let (name, mut parts) = if kind.eq_ignore_ascii_case("linear") {
        let first = point(cx, p)?;
        p.expect_comma()?;
        let second = point(cx, p)?;
        let direction = direction(first, second).map(String::from);
        ("linear-gradient", direction.into_iter().collect::<Vec<_>>())
    } else if kind.eq_ignore_ascii_case("radial") {
        let first = point(cx, p)?;
        p.expect_comma()?;
        let first_radius = radius(cx, p)?;
        p.expect_comma()?;
        let second = point(cx, p)?;
        p.expect_comma()?;
        let second_radius = radius(cx, p)?;
        let (reverse, (x, y), radius) = if second_radius >= first_radius {
            (false, second, second_radius)
        } else {
            (true, first, first_radius)
        };
        let mut shape = format!("{}px", number(radius));
        if !(x.is_center() && y.is_center()) {
            shape.push_str(&format!(" at {} {}", x.css(), y.css()));
        }
        let stops = stops(cx, p, reverse)?;
        return Ok(format!("radial-gradient({shape}, {})", stops.join(", ")));
    } else {
        return invalid();
    };
    parts.extend(stops(cx, p, false)?);
    Ok(format!("{name}({})", parts.join(", ")))
}
