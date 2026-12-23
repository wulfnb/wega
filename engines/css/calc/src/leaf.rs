//! Leaves of a calculation tree: numbers, percentages and dimensions with their units.
//!
//! Ported from Stylo `values/specified/calc.rs` (`Leaf` and its `CalcNodeLeaf` impl),
//! `values/generics/calc.rs` (`SortKey`, `CalcNodeLeaf` defaults), the `NoCalc*` types of
//! `values/specified/{length,angle,time,resolution,number,percentage}.rs` and
//! `serialize_specified_dimension` of `values/mod.rs` (MPL-2.0).
use super::types::{BaseType, CalcType, NumericType};
use cssparser::ToCss;
use std::cmp::Ordering;
use std::f32::consts::PI;

/// The order in which the children of a sum serialize (Stylo `SortKey`).
/// <https://drafts.csswg.org/css-values-4/#sort-a-calculations-children>
///
/// Kept whole for Stylo's order, though the Servo build has no container query units and
/// times always simplify to seconds.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SortKey {
    Number,
    Percentage,
    Cap,
    Ch,
    Cqb,
    Cqh,
    Cqi,
    Cqmax,
    Cqmin,
    Cqw,
    Deg,
    Dppx,
    Dvb,
    Dvh,
    Dvi,
    Dvmax,
    Dvmin,
    Dvw,
    Em,
    Ex,
    Ic,
    Lh,
    Lvb,
    Lvh,
    Lvi,
    Lvmax,
    Lvmin,
    Lvw,
    Ms,
    Px,
    Rcap,
    Rch,
    Rem,
    Rex,
    Ric,
    Rlh,
    S,
    Svb,
    Svh,
    Svi,
    Svmax,
    Svmin,
    Svw,
    Vb,
    Vh,
    Vi,
    Vmax,
    Vmin,
    Vw,
    ColorComponent,
    Other,
}

const PX_PER_IN: f32 = 96.;
const PX_PER_CM: f32 = PX_PER_IN / 2.54;
const PX_PER_MM: f32 = PX_PER_IN / 25.4;
const PX_PER_Q: f32 = PX_PER_MM / 4.;
const PX_PER_PT: f32 = PX_PER_IN / 72.;
const PX_PER_PC: f32 = PX_PER_PT * 12.;

/// Length units of the Servo build of Stylo (`LengthUnit::from_str_with_flags`): name,
/// sort key, and px per unit for absolute units. Container query units are Gecko-only.
const LENGTH_UNITS: &[(&str, SortKey, Option<f32>)] = &[
    ("px", SortKey::Px, Some(1.0)),
    ("in", SortKey::Px, Some(PX_PER_IN)),
    ("cm", SortKey::Px, Some(PX_PER_CM)),
    ("mm", SortKey::Px, Some(PX_PER_MM)),
    ("q", SortKey::Px, Some(PX_PER_Q)),
    ("pt", SortKey::Px, Some(PX_PER_PT)),
    ("pc", SortKey::Px, Some(PX_PER_PC)),
    ("em", SortKey::Em, None),
    ("ex", SortKey::Ex, None),
    ("rex", SortKey::Rex, None),
    ("ch", SortKey::Ch, None),
    ("rch", SortKey::Rch, None),
    ("cap", SortKey::Cap, None),
    ("rcap", SortKey::Rcap, None),
    ("ic", SortKey::Ic, None),
    ("ric", SortKey::Ric, None),
    ("rem", SortKey::Rem, None),
    ("lh", SortKey::Lh, None),
    ("rlh", SortKey::Rlh, None),
    ("vw", SortKey::Vw, None),
    ("svw", SortKey::Svw, None),
    ("lvw", SortKey::Lvw, None),
    ("dvw", SortKey::Dvw, None),
    ("vh", SortKey::Vh, None),
    ("svh", SortKey::Svh, None),
    ("lvh", SortKey::Lvh, None),
    ("dvh", SortKey::Dvh, None),
    ("vmin", SortKey::Vmin, None),
    ("svmin", SortKey::Svmin, None),
    ("lvmin", SortKey::Lvmin, None),
    ("dvmin", SortKey::Dvmin, None),
    ("vmax", SortKey::Vmax, None),
    ("svmax", SortKey::Svmax, None),
    ("lvmax", SortKey::Lvmax, None),
    ("dvmax", SortKey::Dvmax, None),
    ("vb", SortKey::Vb, None),
    ("svb", SortKey::Svb, None),
    ("lvb", SortKey::Lvb, None),
    ("dvb", SortKey::Dvb, None),
    ("vi", SortKey::Vi, None),
    ("svi", SortKey::Svi, None),
    ("lvi", SortKey::Lvi, None),
    ("dvi", SortKey::Dvi, None),
];

const ANGLE_UNITS: &[&str] = &["deg", "grad", "rad", "turn"];
const TIME_UNITS: &[&str] = &["s", "ms"];
const RESOLUTION_UNITS: &[&str] = &["dpi", "dppx", "dpcm", "x"];

/// The canonical (lowercase) spelling of `unit` if it is one of `units`.
fn find(units: &[&'static str], unit: &str) -> Option<&'static str> {
    units.iter().copied().find(|u| u.eq_ignore_ascii_case(unit))
}

fn length_unit(unit: &str) -> Option<&'static (&'static str, SortKey, Option<f32>)> {
    LENGTH_UNITS.iter().find(|u| u.0 == unit)
}

/// A tree-counting function (Stylo `TreeCountingFunction`), a number known only once the
/// element is.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) enum TreeCounting {
    SiblingCount,
    SiblingIndex,
}

/// A leaf of a calculation tree (Stylo `Leaf`). Units are stored
/// as their canonical lowercase names.
#[derive(Clone, Debug)]
pub(crate) enum Leaf {
    Length {
        unit: &'static str,
        value: f32,
    },
    Angle {
        unit: &'static str,
        value: f32,
    },
    Time {
        unit: &'static str,
        value: f32,
    },
    Resolution {
        unit: &'static str,
        value: f32,
    },
    /// A percentage as a unit value (`50%` is `0.5`) with its percent hint.
    Percentage {
        value: f32,
        hint: Option<BaseType>,
    },
    Number(f32),
    TreeCounting(TreeCounting),
    /// A channel keyword of a relative color (`r`, `alpha`, ...): a number known only once
    /// the origin color is.
    ColorComponent(&'static str),
}

impl Leaf {
    /// A dimension token as a length, angle, time or resolution, in that order.
    pub(crate) fn from_dimension(value: f32, unit: &str) -> Option<Self> {
        if let Some((name, ..)) = LENGTH_UNITS.iter().find(|u| u.0.eq_ignore_ascii_case(unit)) {
            return Some(Leaf::Length { unit: name, value });
        }
        if let Some(unit) = find(ANGLE_UNITS, unit) {
            return Some(Leaf::Angle { unit, value });
        }
        if let Some(unit) = find(TIME_UNITS, unit) {
            return Some(Leaf::Time { unit, value });
        }
        find(RESOLUTION_UNITS, unit).map(|unit| Leaf::Resolution { unit, value })
    }

    fn px(value: f32) -> Self {
        Leaf::Length { unit: "px", value }
    }

    fn deg(value: f32) -> Self {
        Leaf::Angle { unit: "deg", value }
    }

    fn seconds(value: f32) -> Self {
        Leaf::Time { unit: "s", value }
    }

    fn dppx(value: f32) -> Self {
        Leaf::Resolution {
            unit: "dppx",
            value,
        }
    }

    /// The px value of an absolute length (`NoCalcLength::to_px_if_absolute`).
    fn length_px(unit: &str, value: f32) -> Option<f32> {
        length_unit(unit)
            .and_then(|u| u.2)
            .map(|factor| value * factor)
    }

    fn angle_degrees(unit: &str, value: f32) -> f32 {
        match unit {
            "rad" => value * (180.0 / PI),
            "turn" => value * 360.0,
            "grad" => value * (180.0 / 200.0),
            _ => value,
        }
    }

    fn time_seconds(unit: &str, value: f32) -> f32 {
        if unit == "ms" { value / 1000.0 } else { value }
    }

    fn resolution_dppx(unit: &str, value: f32) -> f32 {
        match unit {
            "x" | "dppx" => value,
            "dpcm" => value * 2.54 / 96.0,
            _ => value / 96.0,
        }
    }

    pub(crate) fn numeric_type(&self) -> NumericType {
        match self {
            Leaf::Length { .. } => NumericType::length(),
            Leaf::Angle { .. } => NumericType::angle(),
            Leaf::Time { .. } => NumericType::time(),
            Leaf::Resolution { .. } => NumericType::resolution(),
            Leaf::Percentage { hint, .. } => match hint {
                Some(hint) => NumericType::percent().with_percent_hint(*hint),
                None => NumericType::percent(),
            },
            Leaf::Number(_) | Leaf::TreeCounting(_) | Leaf::ColorComponent(_) => {
                NumericType::number()
            }
        }
    }

    /// The value in its own unit, but angles in degrees, times in seconds and resolutions in
    /// dppx (Stylo `unitless_value`).
    pub(crate) fn unitless_value(&self) -> Option<f32> {
        Some(match *self {
            Leaf::Length { value, .. } => value,
            Leaf::Percentage { value, .. } => value,
            Leaf::Number(value) => value,
            Leaf::Resolution { unit, value } => Self::resolution_dppx(unit, value),
            Leaf::Angle { unit, value } => Self::angle_degrees(unit, value),
            Leaf::Time { unit, value } => Self::time_seconds(unit, value),
            Leaf::TreeCounting(_) | Leaf::ColorComponent(_) => return None,
        })
    }

    /// The value in the canonical unit of its type, if known at parse time.
    pub(crate) fn canonical_value(&self) -> Option<f32> {
        match *self {
            Leaf::Length { unit, value } => Self::length_px(unit, value),
            Leaf::Percentage { value, hint } => (hint == Some(BaseType::Percent)).then_some(value),
            _ => self.unitless_value(),
        }
    }

    pub(crate) fn is_same_unit_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Leaf::Length { unit: a, .. }, Leaf::Length { unit: b, .. })
            | (Leaf::Angle { unit: a, .. }, Leaf::Angle { unit: b, .. })
            | (Leaf::Time { unit: a, .. }, Leaf::Time { unit: b, .. })
            | (Leaf::Resolution { unit: a, .. }, Leaf::Resolution { unit: b, .. }) => a == b,
            (Leaf::Percentage { .. }, Leaf::Percentage { .. })
            | (Leaf::Number(_), Leaf::Number(_))
            | (Leaf::TreeCounting(_), Leaf::TreeCounting(_))
            | (Leaf::ColorComponent(_), Leaf::ColorComponent(_)) => true,
            _ => false,
        }
    }

    fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    pub(crate) fn as_percentage_hint(&self) -> Option<Option<BaseType>> {
        match *self {
            Leaf::Percentage { hint, .. } => Some(hint),
            _ => None,
        }
    }

    pub(crate) fn as_angle_radians(&self) -> Option<f32> {
        match *self {
            Leaf::Angle { unit, value } => Some(Self::angle_degrees(unit, value) * (PI / 180.0)),
            _ => None,
        }
    }

    pub(crate) fn as_number(&self) -> Option<f32> {
        match *self {
            Leaf::Number(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn as_number_or_angle_radians(&self) -> Option<f32> {
        self.as_number().or_else(|| self.as_angle_radians())
    }

    pub(crate) fn new_angle_from_radians(radians: f32) -> Self {
        Self::deg(radians.to_degrees())
    }

    /// A leaf holding `value` in the canonical unit of `numeric_type`.
    pub(crate) fn new_from_typed_value(value: f32, numeric_type: &NumericType) -> Result<Self, ()> {
        Ok(match numeric_type.as_calc_type()? {
            CalcType::Number => Leaf::Number(value),
            CalcType::Length => Self::px(value),
            CalcType::Angle => Self::deg(value),
            CalcType::Time => Self::seconds(value),
            CalcType::Resolution => Self::dppx(value),
            CalcType::Percentage => Leaf::Percentage {
                value,
                hint: numeric_type.percent_hint(),
            },
        })
    }

    /// `None` when the value is not known at parse time.
    pub(crate) fn is_negative(&self) -> Option<bool> {
        self.unitless_value().map(|v| v.is_sign_negative())
    }

    /// `None` when the value is not known at parse time.
    pub(crate) fn is_infinite(&self) -> Option<bool> {
        self.unitless_value().map(|v| v.is_infinite())
    }

    /// `None` when the value is not known at parse time.
    pub(crate) fn is_zero(&self) -> Option<bool> {
        self.unitless_value().map(|v| v == 0.0)
    }

    /// `None` when the value is not known at parse time.
    pub(crate) fn is_nan(&self) -> Option<bool> {
        self.unitless_value().map(|v| v.is_nan())
    }

    /// `NoCalcNumber::get`: NaN as zero, clamped to the finite range.
    fn number_get(value: f32) -> f32 {
        let value = if value.is_nan() { 0.0 } else { value };
        value.clamp(f32::MIN, f32::MAX)
    }

    pub(crate) fn compare(&self, other: &Self) -> Option<Ordering> {
        if !self.same_kind(other) {
            return None;
        }
        // Percentages that resolve against some other basis value cannot be compared.
        if matches!(self, Leaf::Percentage { hint, .. } if *hint != Some(BaseType::Percent)) {
            return None;
        }
        let self_negative = self.is_negative().unwrap_or(false);
        if self_negative != other.is_negative().unwrap_or(false) {
            return Some(if self_negative {
                Ordering::Less
            } else {
                Ordering::Greater
            });
        }
        match (self, other) {
            (Leaf::Length { unit: ua, value: a }, Leaf::Length { unit: ub, value: b }) => {
                if let (Some(a), Some(b)) = (Self::length_px(ua, *a), Self::length_px(ub, *b)) {
                    return a.partial_cmp(&b);
                }
                if ua != ub {
                    return None;
                }
                a.partial_cmp(b)
            }
            (Leaf::Number(a), Leaf::Number(b)) => {
                Self::number_get(*a).partial_cmp(&Self::number_get(*b))
            }
            (Leaf::TreeCounting(a), Leaf::TreeCounting(b)) => a.partial_cmp(b),
            _ => self.unitless_value()?.partial_cmp(&other.unitless_value()?),
        }
    }

    pub(crate) fn sort_key(&self) -> SortKey {
        match *self {
            Leaf::Number(..) => SortKey::Number,
            Leaf::Percentage { .. } => SortKey::Percentage,
            Leaf::Time { .. } => SortKey::S,
            Leaf::Resolution { .. } => SortKey::Dppx,
            Leaf::Angle { .. } => SortKey::Deg,
            Leaf::Length { unit, .. } => length_unit(unit).map_or(SortKey::Other, |u| u.1),
            Leaf::TreeCounting(_) => SortKey::Other,
            Leaf::ColorComponent(_) => SortKey::ColorComponent,
        }
    }

    /// Converts absolute lengths, angles, times and resolutions to their canonical unit.
    pub(crate) fn simplify(&mut self) {
        *self = match *self {
            Leaf::Length { unit, value } => match Self::length_px(unit, value) {
                Some(px) => Self::px(px),
                None => return,
            },
            Leaf::Resolution { unit, value } => Self::dppx(Self::resolution_dppx(unit, value)),
            Leaf::Time { unit, value } => Self::seconds(Self::time_seconds(unit, value)),
            Leaf::Angle { unit, value } => Self::deg(Self::angle_degrees(unit, value)),
            Leaf::Percentage { .. }
            | Leaf::Number(_)
            | Leaf::TreeCounting(_)
            | Leaf::ColorComponent(_) => return,
        };
    }

    /// `x + y` into `self`, if both have compatible units.
    pub(crate) fn try_sum_in_place(&mut self, other: &Self) -> Result<(), ()> {
        *self = self.try_op(other, std::ops::Add::add)?;
        Ok(())
    }

    /// Applies `op` to two leaves of the same kind (and, for relative lengths, unit).
    pub(crate) fn try_op(&self, other: &Self, op: impl Fn(f32, f32) -> f32) -> Result<Self, ()> {
        if !self.same_kind(other) {
            return Err(());
        }
        Ok(match (self, other) {
            (Leaf::Number(a), Leaf::Number(b)) => Leaf::Number(op(*a, *b)),
            (Leaf::Percentage { value: a, hint }, Leaf::Percentage { value: b, .. }) => {
                Leaf::Percentage {
                    value: op(*a, *b),
                    hint: *hint,
                }
            }
            (Leaf::Length { unit: ua, value: a }, Leaf::Length { unit: ub, value: b }) => {
                if let (Some(a), Some(b)) = (Self::length_px(ua, *a), Self::length_px(ub, *b)) {
                    return Ok(Self::px(op(a, b)));
                }
                if ua != ub {
                    return Err(());
                }
                Leaf::Length {
                    unit: ua,
                    value: op(*a, *b),
                }
            }
            (Leaf::Angle { unit: ua, value: a }, Leaf::Angle { unit: ub, value: b }) => {
                Self::deg(op(Self::angle_degrees(ua, *a), Self::angle_degrees(ub, *b)))
            }
            (Leaf::Time { unit: ua, value: a }, Leaf::Time { unit: ub, value: b }) => {
                Self::seconds(op(Self::time_seconds(ua, *a), Self::time_seconds(ub, *b)))
            }
            (Leaf::Resolution { unit: ua, value: a }, Leaf::Resolution { unit: ub, value: b }) => {
                Self::dppx(op(
                    Self::resolution_dppx(ua, *a),
                    Self::resolution_dppx(ub, *b),
                ))
            }
            _ => return Err(()),
        })
    }

    /// Maps the value with `op`, converting to the canonical unit where Stylo does; fails
    /// for a value not known at parse time.
    pub(crate) fn map(&mut self, mut op: impl FnMut(f32) -> f32) -> Result<(), ()> {
        *self = match *self {
            Leaf::Length { unit, value } => match Self::length_px(unit, value) {
                Some(px) => Self::px(op(px)),
                None => Leaf::Length {
                    unit,
                    value: op(value),
                },
            },
            Leaf::Angle { unit, value } => Self::deg(op(Self::angle_degrees(unit, value))),
            Leaf::Time { unit, value } => Self::seconds(op(Self::time_seconds(unit, value))),
            Leaf::Resolution { unit, value } => Self::dppx(op(Self::resolution_dppx(unit, value))),
            Leaf::Percentage { value, hint } => Leaf::Percentage {
                value: op(value),
                hint,
            },
            Leaf::Number(value) => Leaf::Number(op(value)),
            Leaf::TreeCounting(_) | Leaf::ColorComponent(_) => return Err(()),
        };
        Ok(())
    }

    /// The `sign()` of a leaf as a number leaf, if known at parse time.
    pub(crate) fn sign_from(leaf: &Self) -> Result<Self, ()> {
        if leaf
            .as_percentage_hint()
            .is_some_and(|hint| hint != Some(BaseType::Percent))
        {
            return Err(());
        }
        Ok(Leaf::Number(calc_sign(leaf.unitless_value().ok_or(())?)))
    }

    /// The leaf as Stylo serializes it, in its own unit.
    pub(crate) fn to_css(&self) -> String {
        match *self {
            Leaf::Length { unit, value }
            | Leaf::Angle { unit, value }
            | Leaf::Time { unit, value }
            | Leaf::Resolution { unit, value } => dimension(value, unit),
            Leaf::Percentage { value, .. } => dimension(value * 100., "%"),
            Leaf::Number(value) => dimension(value, ""),
            Leaf::TreeCounting(TreeCounting::SiblingCount) => "sibling-count()".to_owned(),
            Leaf::TreeCounting(TreeCounting::SiblingIndex) => "sibling-index()".to_owned(),
            Leaf::ColorComponent(name) => name.to_owned(),
        }
    }
}

/// `sign()`: +0 or -0 for zeros, NaN for NaN, else ±1 (Stylo `calc_sign`).
pub(crate) fn calc_sign(value: f32) -> f32 {
    if value.is_nan() {
        f32::NAN
    } else if value == 0.0 {
        value
    } else if value.is_sign_negative() {
        -1.0
    } else {
        1.0
    }
}

/// Stylo `serialize_specified_dimension` without the calc wrapper: infinite and NaN values
/// serialize as keywords, multiplied by one unit when there is a unit.
pub fn dimension(value: f32, unit: &str) -> String {
    let mut out = if value.is_nan() {
        "NaN".to_owned()
    } else if value == f32::INFINITY {
        "infinity".to_owned()
    } else if value == f32::NEG_INFINITY {
        "-infinity".to_owned()
    } else {
        value.to_css_string()
    };
    if !value.is_finite() && !unit.is_empty() {
        out.push_str(" * 1");
    }
    out.push_str(unit);
    out
}
