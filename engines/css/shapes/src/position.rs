//! `<position>` inside shape functions: parsed from a token stream (it stops where the
//! position ends, as `at <position>` and `to <position>` need), the three-value form rejected.
//!
//! Ported from Stylo `values/specified/position.rs` (`Position::parse`,
//! `Position::parse_three_value_quirky`, `PositionComponent::parse_quirky`,
//! `ToCss for Position`), MPL-2.0: the same alternatives tried in the same order.
use crate::parse::{Cx, Lp, R, invalid, keyword, lp, word};
use cssparser::Parser;

const H: [&str; 2] = ["left", "right"];
const V: [&str; 2] = ["top", "bottom"];

/// One axis of a position (Stylo `PositionComponent`).
#[derive(Clone, Debug, PartialEq)]
enum Component {
    Center,
    Length(Lp),
    /// A side keyword with an optional offset.
    Side(&'static str, Option<Lp>),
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
            Component::Length(l) => l.css.clone(),
            Component::Side(side, None) => (*side).into(),
            Component::Side(side, Some(l)) => format!("{side} {}", l.css),
        }
    }
}

/// A specified `<position>`.
#[derive(Clone, Debug)]
pub(crate) struct Position {
    x: Component,
    y: Component,
}

impl Component {
    /// Stylo `PositionComponent::is_center`: `center`, or 50% from either side.
    fn is_center(&self) -> bool {
        match self {
            Component::Center => true,
            Component::Length(l) | Component::Side(_, Some(l)) => l.is_half(),
            Component::Side(_, None) => false,
        }
    }
}

impl Position {
    /// Stylo `Position::is_center`.
    pub(crate) fn is_center(&self) -> bool {
        self.x.is_center() && self.y.is_center()
    }

    /// `ToCss for Position`: a side with an offset next to a plain length gets the other
    /// axis's start side.
    pub(crate) fn css(&self) -> String {
        use Component::*;
        match (&self.x, &self.y) {
            (x @ Side(_, Some(_)), Length(y)) => format!("{} top {}", x.css(), y.css),
            (Length(x), y @ Side(_, Some(_))) => format!("left {} {}", x.css, y.css()),
            (x, y) => format!("{} {}", x.css(), y.css()),
        }
    }
}

/// `PositionComponent::parse_quirky` (no quirks) with side keywords `sides`.
fn component(cx: &Cx, p: &mut Parser<'_>, sides: &[&'static str]) -> R<Component> {
    if word(p, "center") {
        return Ok(Component::Center);
    }
    if let Ok(l) = p.try_parse(|p| lp(cx, p, false)) {
        return Ok(Component::Length(l));
    }
    let side = keyword(p, sides)?;
    let offset = p.try_parse(|p| lp(cx, p, false)).ok();
    Ok(Component::Side(side, offset))
}

/// `Position::parse_three_value_quirky` (no quirks).
fn three_value(cx: &Cx, p: &mut Parser<'_>) -> R<Position> {
    use Component::*;
    let new = |x, y| Ok(Position { x, y });
    match p.try_parse(|p| component(cx, p, &H)) {
        Ok(Center) => {
            if let Ok(y) = p.try_parse(|p| component(cx, p, &V)) {
                return new(Center, y);
            }
            let x = p.try_parse(|p| component(cx, p, &H)).unwrap_or(Center);
            return new(x, Center);
        }
        Ok(Side(x_side, offset)) => {
            if word(p, "center") {
                return new(Side(x_side, offset), Center);
            }
            if let Ok(y_side) = p.try_parse(|p| keyword(p, &V)) {
                let y_offset = p.try_parse(|p| lp(cx, p, false)).ok();
                return new(Side(x_side, offset), Side(y_side, y_offset));
            }
            return new(Side(x_side, None), offset.map_or(Center, Length));
        }
        Ok(x @ Length(_)) => {
            if let Ok(y_side) = p.try_parse(|p| keyword(p, &V)) {
                return new(x, Side(y_side, None));
            }
            if let Ok(y) = p.try_parse(|p| lp(cx, p, false)) {
                return new(x, Length(y));
            }
            let _ = word(p, "center");
            return new(x, Center);
        }
        Err(_) => {}
    }
    let y_side = keyword(p, &V)?;
    let rest = p.try_parse(|p| {
        let y_offset = p.try_parse(|p| lp(cx, p, false)).ok();
        if let Ok(x_side) = p.try_parse(|p| keyword(p, &H)) {
            let x_offset = p.try_parse(|p| lp(cx, p, false)).ok();
            return Ok((y_offset, Side(x_side, x_offset)));
        }
        if !word(p, "center") {
            return invalid();
        }
        Ok((y_offset, Center))
    });
    match rest {
        Ok((y_offset, x)) => new(x, Side(y_side, y_offset)),
        Err(_) => new(Center, Side(y_side, None)),
    }
}

/// `Position::parse`: the three-value form is invalid.
pub(crate) fn position(cx: &Cx, p: &mut Parser<'_>) -> R<Position> {
    let position = three_value(cx, p)?;
    if position.x.count() != position.y.count() {
        return invalid();
    }
    Ok(position)
}

/// An optional `at <position>` (Stylo `parse_at_position`), serialized without `at`.
pub(crate) fn at_position(cx: &Cx, p: &mut Parser<'_>) -> R<Option<String>> {
    if word(p, "at") {
        return position(cx, p).map(|pos| Some(pos.css()));
    }
    Ok(None)
}
