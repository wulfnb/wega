//! `<position>` (`object-position`, `perspective-origin`): one to four components, the
//! three-value form rejected.
//!
//! Ported from Stylo `values/specified/position.rs` (`Position::parse_three_value_quirky`,
//! `ToCss for Position`, MPL-2.0): the same alternatives tried in the same order.
use super::{Specified, components, length_percentage};

#[derive(Clone, PartialEq)]
enum Component {
    Center,
    Length(String),
    /// A side keyword with an optional offset.
    Side(&'static str, Option<String>),
}

impl Component {
    fn count(&self) -> usize {
        match self {
            Component::Side(_, Some(_)) => 2,
            _ => 1,
        }
    }
    fn css(&self) -> String {
        match self {
            Component::Center => "center".into(),
            Component::Length(lp) => lp.clone(),
            Component::Side(side, None) => (*side).into(),
            Component::Side(side, Some(lp)) => format!("{side} {lp}"),
        }
    }
}

/// A token: a keyword, a length-percentage, or neither.
#[derive(Clone)]
enum Part {
    Word(String),
    Length(String),
    Other,
}

struct Cursor {
    parts: Vec<Part>,
    at: usize,
}

const H: [&str; 2] = ["left", "right"];
const V: [&str; 2] = ["top", "bottom"];

impl Cursor {
    fn word(&mut self, options: &[&'static str]) -> Option<&'static str> {
        let Some(Part::Word(w)) = self.parts.get(self.at) else {
            return None;
        };
        let found = options.iter().find(|o| w == *o).copied()?;
        self.at += 1;
        Some(found)
    }
    fn length(&mut self) -> Option<String> {
        let Some(Part::Length(l)) = self.parts.get(self.at) else {
            return None;
        };
        let l = l.clone();
        self.at += 1;
        Some(l)
    }
    /// `PositionComponent::parse` with side keywords `sides`.
    fn component(&mut self, sides: [&'static str; 2]) -> Option<Component> {
        if self.word(&["center"]).is_some() {
            return Some(Component::Center);
        }
        if let Some(l) = self.length() {
            return Some(Component::Length(l));
        }
        let side = self.word(&sides)?;
        Some(Component::Side(side, self.length()))
    }
    fn attempt<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.at;
        let result = f(self);
        if result.is_none() {
            self.at = start;
        }
        result
    }
}

fn parse(c: &mut Cursor) -> Option<(Component, Component)> {
    use Component::*;
    match c.attempt(|c| c.component(H)) {
        Some(Center) => {
            if let Some(y) = c.attempt(|c| c.component(V)) {
                return Some((Center, y));
            }
            let x = c.attempt(|c| c.component(H)).unwrap_or(Center);
            return Some((x, Center));
        }
        Some(Side(xk, lp)) => {
            if c.word(&["center"]).is_some() {
                return Some((Side(xk, lp), Center));
            }
            if let Some(yk) = c.word(&V) {
                let ylp = c.length();
                return Some((Side(xk, lp), Side(yk, ylp)));
            }
            return Some((Side(xk, None), lp.map_or(Center, Length)));
        }
        Some(Length(x)) => {
            if let Some(yk) = c.word(&V) {
                return Some((Length(x), Side(yk, None)));
            }
            if let Some(y) = c.length() {
                return Some((Length(x), Length(y)));
            }
            let _ = c.word(&["center"]);
            return Some((Length(x), Center));
        }
        None => {}
    }
    let yk = c.word(&V)?;
    let rest = c.attempt(|c| {
        let ylp = c.length();
        if let Some(xk) = c.word(&H) {
            let xlp = c.length();
            return Some((ylp, Side(xk, xlp)));
        }
        c.word(&["center"])?;
        Some((ylp, Center))
    });
    Some(match rest {
        Some((ylp, x)) => (x, Side(yk, ylp)),
        None => (Center, Side(yk, None)),
    })
}

/// A `<position>`, serialized as Stylo does.
pub fn position(value: &str) -> Specified {
    match position_xy(value, false) {
        Ok(Some((x, y))) => Specified::Parsed(Some(serialize_position(&x, &y))),
        Ok(None) => Specified::Parsed(None),
        Err(NotPorted) => Specified::Unported,
    }
}

/// Math functions, whose results may be lengths (Stylo `MathFunction`).
pub const MATH_FUNCTIONS: &[&str] = &[
    "calc",
    "-webkit-calc",
    "min",
    "max",
    "clamp",
    "round",
    "mod",
    "rem",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "pow",
    "sqrt",
    "hypot",
    "log",
    "exp",
    "abs",
    "sign",
    "progress",
    "sibling-count",
    "sibling-index",
];

/// A value with math functions, which are not ported yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotPorted;

/// The horizontal and vertical components of a `<position>`, each serialized as Stylo's
/// `PositionComponent` (`center`, a length-percentage, or a side with an optional offset),
/// or `Ok(None)` if invalid. `three_value` allows the three-value syntax (as
/// `background-position` does; `Position::parse` rejects it). `Err(NotPorted)` for math functions,
/// which are not ported.
pub fn position_xy(value: &str, three_value: bool) -> Result<Option<(String, String)>, NotPorted> {
    use cssparser::Token;
    let Some(raw) = components(value) else {
        return Ok(None);
    };
    let mut parts = Vec::new();
    for part in &raw {
        let lower = part.to_ascii_lowercase();
        if ["center", "left", "right", "top", "bottom"].contains(&lower.as_str()) {
            parts.push(Part::Word(lower));
            continue;
        }
        parts.push(match super::single_token(part) {
            Some(Token::Function(name))
                if MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) =>
            {
                return Err(NotPorted);
            }
            Some(Token::Dimension { .. } | Token::Percentage { .. } | Token::Number { .. }) => {
                match length_percentage(part, &[], true, true) {
                    Specified::Parsed(Some(l)) => Part::Length(l),
                    // Unitless numbers other than zero are lengths only in quirks mode, and
                    // unknown units are no lengths.
                    _ => Part::Other,
                }
            }
            _ => Part::Other,
        });
    }
    let mut cursor = Cursor { parts, at: 0 };
    let Some((x, y)) = parse(&mut cursor) else {
        return Ok(None);
    };
    if cursor.at != cursor.parts.len() || (!three_value && x.count() != y.count()) {
        return Ok(None);
    }
    Ok(Some((x.css(), y.css())))
}

/// A position from its serialized components, as Stylo's `ToCss for Position`: a side with
/// an offset next to a plain length-percentage gets the other axis's start side.
pub fn serialize_position(x: &str, y: &str) -> String {
    const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];
    let side_offset = |c: &str| {
        c.split_once(' ')
            .is_some_and(|(side, _)| SIDES.contains(&side))
    };
    let plain_length = |c: &str| !side_offset(c) && c != "center" && !SIDES.contains(&c);
    if side_offset(x) && plain_length(y) {
        format!("{x} top {y}")
    } else if plain_length(x) && side_offset(y) {
        format!("left {x} {y}")
    } else {
        format!("{x} {y}")
    }
}
