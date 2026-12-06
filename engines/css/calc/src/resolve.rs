//! Resolution of a calculation tree to a single value, where it is known at parse time.
//!
//! Ported from Stylo `values/generics/calc.rs` (`resolve`, `resolve_internal`) and
//! `values/mod.rs` (`calc_min`, `calc_max`) (MPL-2.0), with
//! `layout.css.calc-typed-arithmetic.enabled` on as in Stylo 0.22.
use super::leaf::{Leaf, calc_sign};
use super::node::{MinMaxOp, Node, RoundingStrategy};
use super::types::{CalcType, NumericType};

impl Node {
    /// Resolves this node into a leaf in its type's canonical unit, if possible.
    pub(crate) fn resolve(&self) -> Result<Leaf, ()> {
        let (value, ty) = self.resolve_internal()?;
        Leaf::new_from_typed_value(value, &ty)
    }

    fn resolve_internal(&self) -> Result<(f32, NumericType), ()> {
        let unary_number = |c: &Node, f: fn(f32) -> f32| -> Result<(f32, NumericType), ()> {
            let (value, ty) = c.resolve_internal()?;
            if !ty.is_number() {
                return Err(());
            }
            Ok((f(value), NumericType::number()))
        };
        let inverse_trig = |c: &Node, f: fn(f32) -> f32| -> Result<(f32, NumericType), ()> {
            let (value, ty) = c.resolve_internal()?;
            if !ty.is_number() {
                return Err(());
            }
            Ok((f(value).to_degrees(), NumericType::angle()))
        };
        let trig = |c: &Node, f: fn(f32) -> f32| -> Result<(f32, NumericType), ()> {
            let (value, ty) = c.resolve_internal()?;
            let radians = match ty.as_calc_type()? {
                CalcType::Number => value,
                CalcType::Angle => value.to_radians(),
                _ => return Err(()),
            };
            Ok((f(radians), NumericType::number()))
        };
        match self {
            Node::Leaf(l) => Ok((l.canonical_value().ok_or(())?, l.numeric_type())),
            Node::Negate(child) => {
                let (value, ty) = child.resolve_internal()?;
                Ok((-value, ty))
            }
            Node::Invert(child) => {
                let (value, mut ty) = child.resolve_internal()?;
                ty.invert();
                Ok((1.0 / value, ty))
            }
            Node::Sum(children) => {
                let (mut value, mut ty) = children[0].resolve_internal()?;
                for child in &children[1..] {
                    let (right, right_ty) = child.resolve_internal()?;
                    value += right;
                    ty = NumericType::add_two_types(&ty, &right_ty)?;
                }
                Ok((value, ty))
            }
            Node::Product(children) => {
                let (mut value, mut ty) = children[0].resolve_internal()?;
                for child in &children[1..] {
                    let (right, right_ty) = child.resolve_internal()?;
                    value *= right;
                    ty = NumericType::multiply_two_types(&ty, &right_ty)?;
                }
                Ok((value, ty))
            }
            Node::MinMax(children, op) => {
                let (mut value, mut ty) = children.first().ok_or(())?.resolve_internal()?;
                if value.is_nan() {
                    return Ok((value, ty));
                }
                for child in &children[1..] {
                    let (candidate, candidate_ty) = child.resolve_internal()?;
                    ty = NumericType::add_two_types(&ty, &candidate_ty)?;
                    if candidate.is_nan() {
                        value = candidate;
                        break;
                    }
                    value = match op {
                        MinMaxOp::Min => calc_min(value, candidate),
                        MinMaxOp::Max => calc_max(value, candidate),
                    };
                }
                Ok((value, ty))
            }
            Node::Clamp { min, center, max } => {
                let (min, min_ty) = min.resolve_internal()?;
                let (center, center_ty) = center.resolve_internal()?;
                let (max, max_ty) = max.resolve_internal()?;
                let ty = NumericType::add_two_types(&min_ty, &center_ty)?;
                let ty = NumericType::add_two_types(&ty, &max_ty)?;
                for v in [min, center, max] {
                    if v.is_nan() {
                        return Ok((v, ty));
                    }
                }
                Ok((calc_max(min, calc_min(center, max)), ty))
            }
            Node::Round {
                strategy,
                value,
                step,
            } => {
                let (value, value_ty) = value.resolve_internal()?;
                let (step, step_ty) = step.resolve_internal()?;
                let ty = NumericType::add_two_types(&value_ty, &step_ty)?;
                Ok((round(*strategy, value, step), ty))
            }
            Node::ModRem {
                dividend,
                divisor,
                op,
            } => {
                let (dividend, dividend_ty) = dividend.resolve_internal()?;
                let (divisor, divisor_ty) = divisor.resolve_internal()?;
                let ty = NumericType::add_two_types(&dividend_ty, &divisor_ty)?;
                Ok((op.apply(dividend, divisor), ty))
            }
            Node::Sin(c) => trig(c, f32::sin),
            Node::Cos(c) => trig(c, f32::cos),
            Node::Tan(c) => trig(c, f32::tan),
            Node::Asin(c) => inverse_trig(c, f32::asin),
            Node::Acos(c) => inverse_trig(c, f32::acos),
            Node::Atan(c) => inverse_trig(c, f32::atan),
            Node::Atan2(a, b) => {
                let (a, a_ty) = a.resolve_internal()?;
                let (b, b_ty) = b.resolve_internal()?;
                NumericType::add_two_types(&a_ty, &b_ty)?;
                Ok((a.atan2(b).to_degrees(), NumericType::angle()))
            }
            Node::Pow(a, b) => {
                let (a, a_ty) = a.resolve_internal()?;
                let (b, b_ty) = b.resolve_internal()?;
                if !a_ty.is_number() || !b_ty.is_number() {
                    return Err(());
                }
                Ok((a.powf(b), NumericType::number()))
            }
            Node::Sqrt(c) => unary_number(c, f32::sqrt),
            Node::Exp(c) => unary_number(c, f32::exp),
            Node::Hypot(children) => {
                let (value, mut ty) = children[0].resolve_internal()?;
                let mut value = value.powi(2);
                for child in &children[1..] {
                    let (child_value, child_ty) = child.resolve_internal()?;
                    ty = NumericType::add_two_types(&ty, &child_ty)?;
                    value += child_value.powi(2);
                }
                Ok((value.sqrt(), ty))
            }
            Node::Log(a, b) => {
                let (a, a_ty) = a.resolve_internal()?;
                if !a_ty.is_number() {
                    return Err(());
                }
                let value = match b {
                    Some(b) => {
                        let (b, b_ty) = b.resolve_internal()?;
                        if !b_ty.is_number() {
                            return Err(());
                        }
                        a.log(b)
                    }
                    None => a.ln(),
                };
                Ok((value, NumericType::number()))
            }
            Node::Abs(c) => {
                let (value, ty) = c.resolve_internal()?;
                Ok((value.abs(), ty))
            }
            Node::Sign(c) => {
                let (value, _) = c.resolve_internal()?;
                Ok((calc_sign(value), NumericType::number()))
            }
            Node::Progress {
                clamp,
                value,
                start,
                end,
            } => {
                let (value, value_ty) = value.resolve_internal()?;
                let (start, start_ty) = start.resolve_internal()?;
                let (end, end_ty) = end.resolve_internal()?;
                NumericType::add_two_types(&value_ty, &start_ty)?;
                NumericType::add_two_types(&value_ty, &end_ty)?;
                NumericType::add_two_types(&start_ty, &end_ty)?;
                Ok((
                    super::node::progress(*clamp, value, start, end),
                    NumericType::number(),
                ))
            }
            Node::Anchor(_) | Node::AnchorSize(_) => Err(()),
        }
    }
}

/// CSS `min()` of two values, with -0 below +0.
fn calc_min(a: f32, b: f32) -> f32 {
    match (a.is_sign_negative(), b.is_sign_negative()) {
        (true, false) => a,
        (false, true) => b,
        _ => a.min(b),
    }
}

/// CSS `max()` of two values, with +0 above -0.
fn calc_max(a: f32, b: f32) -> f32 {
    match (a.is_sign_negative(), b.is_sign_negative()) {
        (true, false) => b,
        (false, true) => a,
        _ => a.max(b),
    }
}

/// `round()` of resolved values (the resolution branch of Stylo `resolve_internal`).
fn round(strategy: RoundingStrategy, mut value: f32, step: f32) -> f32 {
    let step = step.abs();
    if step == 0.0 {
        value = f32::NAN;
    } else if value.is_infinite() {
        if step.is_infinite() {
            value = f32::NAN;
        }
    } else if step.is_infinite() {
        value =
            match strategy {
                RoundingStrategy::Nearest | RoundingStrategy::ToZero => {
                    if value.is_sign_negative() { -0.0 } else { 0.0 }
                }
                RoundingStrategy::Up => {
                    if !value.is_sign_negative() && value != 0.0 {
                        f32::INFINITY
                    } else if !value.is_sign_negative() && value == 0.0 {
                        value
                    } else {
                        -0.0
                    }
                }
                RoundingStrategy::Down => {
                    if value.is_sign_negative() && value != 0.0 {
                        -f32::INFINITY
                    } else if value.is_sign_negative() && value == 0.0 {
                        value
                    } else {
                        0.0
                    }
                }
            };
    } else {
        let div = value / step;
        let lower_bound = div.floor() * step;
        let upper_bound = div.ceil() * step;
        value = match strategy {
            RoundingStrategy::Nearest => {
                if value - lower_bound < upper_bound - value {
                    lower_bound
                } else {
                    upper_bound
                }
            }
            RoundingStrategy::Up => upper_bound,
            RoundingStrategy::Down => lower_bound,
            RoundingStrategy::ToZero => {
                if lower_bound.abs() < upper_bound.abs() {
                    lower_bound
                } else {
                    upper_bound
                }
            }
        };
    }
    value
}
