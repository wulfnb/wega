//! The calculation tree: typing, negation, mapping and comparison.
//!
//! Ported from Stylo `values/generics/calc.rs` (`GenericCalcNode`, MPL-2.0), without the
//! `progress()`, `anchor()` and `anchor-size()` nodes. Typing and resolution follow
//! `layout.css.calc-typed-arithmetic.enabled`, which is on in Stylo 0.22.
use super::anchor::{CalcAnchor, CalcAnchorSize};
use super::leaf::{Leaf, SortKey};
use super::types::{BaseType, CalcType, NumericType};
use std::cmp::Ordering;
use std::mem;

/// `min()` or `max()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MinMaxOp {
    Min,
    Max,
}

/// `mod()` or `rem()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModRemOp {
    Mod,
    Rem,
}

impl ModRemOp {
    pub(crate) fn apply(self, dividend: f32, divisor: f32) -> f32 {
        // In mod(A, B) only, if B is infinite and A has opposite sign to B (including an
        // oppositely-signed zero), the result is NaN.
        if self == Self::Mod
            && divisor.is_infinite()
            && dividend.is_sign_negative() != divisor.is_sign_negative()
        {
            return f32::NAN;
        }
        let (r, same_sign_as) = match self {
            Self::Mod => (dividend - divisor * (dividend / divisor).floor(), divisor),
            Self::Rem => (dividend - divisor * (dividend / divisor).trunc(), dividend),
        };
        if r == 0.0 && same_sign_as.is_sign_negative() {
            -0.0
        } else {
            r
        }
    }
}

/// The strategy of `round()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoundingStrategy {
    Nearest,
    Up,
    Down,
    ToZero,
}

/// A node of a calculation tree (Stylo `GenericCalcNode<Leaf>`).
#[derive(Clone, Debug)]
pub(crate) enum Node {
    Leaf(Leaf),
    Negate(Box<Node>),
    Invert(Box<Node>),
    Sum(Vec<Node>),
    Product(Vec<Node>),
    MinMax(Vec<Node>, MinMaxOp),
    Clamp {
        min: Box<Node>,
        center: Box<Node>,
        max: Box<Node>,
    },
    Round {
        strategy: RoundingStrategy,
        value: Box<Node>,
        step: Box<Node>,
    },
    ModRem {
        dividend: Box<Node>,
        divisor: Box<Node>,
        op: ModRemOp,
    },
    Sin(Box<Node>),
    Cos(Box<Node>),
    Tan(Box<Node>),
    Asin(Box<Node>),
    Acos(Box<Node>),
    Atan(Box<Node>),
    Atan2(Box<Node>, Box<Node>),
    Pow(Box<Node>, Box<Node>),
    Sqrt(Box<Node>),
    Hypot(Vec<Node>),
    Log(Box<Node>, Option<Box<Node>>),
    Exp(Box<Node>),
    Abs(Box<Node>),
    Sign(Box<Node>),
    Anchor(Box<CalcAnchor>),
    AnchorSize(Box<CalcAnchorSize>),
    /// `progress([no-clamp] value, start, end)`.
    Progress {
        clamp: bool,
        value: Box<Node>,
        start: Box<Node>,
        end: Box<Node>,
    },
}

/// `progress()`'s result (Stylo `ProgressClampingMode::evaluate`): NaN is 0, and clamped to
/// `[0, 1]` unless `no-clamp`.
pub(crate) fn progress(clamp: bool, value: f32, start: f32, end: f32) -> f32 {
    if start == end && clamp {
        return 0.0;
    }
    let progress = (value - start) / (end - start);
    let progress = if progress.is_nan() { 0.0 } else { progress };
    if clamp {
        progress.clamp(0.0, 1.0)
    } else {
        progress
    }
}

/// The type all of `children` can be added as.
fn add_types(children: &[Node]) -> Result<NumericType, ()> {
    let mut ty = children.first().ok_or(())?.numeric_type()?;
    for child in &children[1..] {
        ty = NumericType::add_two_types(&ty, &child.numeric_type()?)?;
    }
    Ok(ty)
}

impl Node {
    /// A placeholder used while moving nodes around.
    pub(crate) fn dummy() -> Self {
        Node::MinMax(Vec::new(), MinMaxOp::Max)
    }

    /// Sets every leaf to `value` (e.g. `calc(1px * NaN)` keeps its unit).
    pub(crate) fn coerce_to_value(&mut self, value: f32) -> Result<(), ()> {
        self.map(|_| value)
    }

    /// Whether a product distributes over this node.
    pub(crate) fn is_product_distributive(&self) -> bool {
        match self {
            // A value not known at parse time cannot take the product.
            Node::Leaf(l) => l.unitless_value().is_some(),
            Node::Sum(children) => children.iter().all(Node::is_product_distributive),
            _ => false,
        }
    }

    /// The numeric type of this node, if valid (it may still not be a valid CSS type).
    pub(crate) fn numeric_type(&self) -> Result<NumericType, ()> {
        Ok(match self {
            Node::Leaf(l) => l.numeric_type(),
            Node::Negate(child) | Node::Abs(child) => child.numeric_type()?,
            Node::Sum(children) | Node::MinMax(children, _) | Node::Hypot(children) => {
                add_types(children)?
            }
            Node::Product(children) => {
                let mut ty = children.first().ok_or(())?.numeric_type()?;
                for child in &children[1..] {
                    ty = NumericType::multiply_two_types(&ty, &child.numeric_type()?)?;
                }
                ty
            }
            Node::Clamp { min, center, max } => {
                let ty = NumericType::add_two_types(&min.numeric_type()?, &center.numeric_type()?)?;
                NumericType::add_two_types(&ty, &max.numeric_type()?)?
            }
            Node::Round { value, step, .. } => {
                NumericType::add_two_types(&value.numeric_type()?, &step.numeric_type()?)?
            }
            Node::ModRem {
                dividend, divisor, ..
            } => NumericType::add_two_types(&dividend.numeric_type()?, &divisor.numeric_type()?)?,
            Node::Sign(child) => {
                child.numeric_type()?;
                NumericType::number()
            }
            Node::Anchor(_) | Node::AnchorSize(_) => {
                NumericType::length().with_percent_hint(BaseType::Length)
            }
            Node::Progress {
                value, start, end, ..
            } => {
                let value = value.numeric_type()?;
                NumericType::add_two_types(&value, &start.numeric_type()?)?;
                NumericType::add_two_types(&value, &end.numeric_type()?)?;
                NumericType::number()
            }
            Node::Sin(child) | Node::Cos(child) | Node::Tan(child) => {
                let ty = child.numeric_type_as_calc_type()?;
                if ty != CalcType::Number && ty != CalcType::Angle {
                    return Err(());
                }
                NumericType::number()
            }
            Node::Asin(child) | Node::Acos(child) | Node::Atan(child) => {
                if child.numeric_type_as_calc_type()? != CalcType::Number {
                    return Err(());
                }
                NumericType::angle()
            }
            Node::Atan2(a, b) => {
                NumericType::add_two_types(&a.numeric_type()?, &b.numeric_type()?)?;
                NumericType::angle()
            }
            Node::Pow(a, b) => {
                if a.numeric_type_as_calc_type()? != CalcType::Number
                    || b.numeric_type_as_calc_type()? != CalcType::Number
                {
                    return Err(());
                }
                NumericType::number()
            }
            Node::Invert(child) => {
                let mut ty = child.numeric_type()?;
                ty.invert();
                ty
            }
            Node::Sqrt(child) | Node::Exp(child) => {
                if child.numeric_type_as_calc_type()? != CalcType::Number {
                    return Err(());
                }
                NumericType::number()
            }
            Node::Log(a, b) => {
                let b_ty = match b {
                    Some(b) => b.numeric_type_as_calc_type()?,
                    None => CalcType::Number,
                };
                if a.numeric_type_as_calc_type()? != CalcType::Number || b_ty != CalcType::Number {
                    return Err(());
                }
                NumericType::number()
            }
        })
    }

    pub(crate) fn numeric_type_as_calc_type(&self) -> Result<CalcType, ()> {
        self.numeric_type()?.as_calc_type()
    }

    /// Negates the node in place, distributing where possible.
    pub(crate) fn negate(&mut self) {
        fn wrap_self_in_negate(s: &mut Node) {
            let result = mem::replace(s, Node::dummy());
            *s = Node::Negate(Box::new(result));
        }

        match self {
            Node::Leaf(leaf) => {
                if leaf.map(std::ops::Neg::neg).is_err() {
                    wrap_self_in_negate(self);
                }
            }
            Node::Negate(value) => {
                let result = mem::replace(value.as_mut(), Node::dummy());
                *self = result;
            }
            Node::Invert(_) | Node::Product(_) => wrap_self_in_negate(self),
            Node::Sum(children) | Node::Hypot(children) => {
                children.iter_mut().for_each(Node::negate);
            }
            Node::MinMax(children, op) => {
                children.iter_mut().for_each(Node::negate);
                *op = match *op {
                    MinMaxOp::Min => MinMaxOp::Max,
                    MinMaxOp::Max => MinMaxOp::Min,
                };
            }
            Node::Clamp { min, center, max } => {
                if min.lte(max) {
                    min.negate();
                    center.negate();
                    max.negate();
                    mem::swap(min, max);
                } else {
                    wrap_self_in_negate(self);
                }
            }
            Node::Round {
                strategy,
                value,
                step,
            } => {
                match *strategy {
                    // Nearest would swap the tie-breaking direction, so wrap instead.
                    RoundingStrategy::Nearest => {
                        wrap_self_in_negate(self);
                        return;
                    }
                    RoundingStrategy::Up => *strategy = RoundingStrategy::Down,
                    RoundingStrategy::Down => *strategy = RoundingStrategy::Up,
                    RoundingStrategy::ToZero => (),
                }
                value.negate();
                step.negate();
            }
            Node::ModRem {
                dividend, divisor, ..
            } => {
                dividend.negate();
                divisor.negate();
            }
            Node::Sign(child) => child.negate(),
            Node::Sin(..)
            | Node::Cos(..)
            | Node::Tan(..)
            | Node::Asin(..)
            | Node::Acos(..)
            | Node::Atan(..)
            | Node::Atan2(..)
            | Node::Pow(..)
            | Node::Sqrt(..)
            | Node::Log(..)
            | Node::Exp(..)
            | Node::Abs(..)
            | Node::Progress { .. }
            | Node::Anchor(_)
            | Node::AnchorSize(_) => wrap_self_in_negate(self),
        }
    }

    pub(crate) fn sort_key(&self) -> SortKey {
        match self {
            Node::Leaf(l) => l.sort_key(),
            Node::Anchor(_) | Node::AnchorSize(_) => SortKey::Px,
            _ => SortKey::Other,
        }
    }

    pub(crate) fn as_leaf(&self) -> Option<&Leaf> {
        match self {
            Node::Leaf(l) => Some(l),
            _ => None,
        }
    }

    /// `x + y` into `self`, for two leaves.
    pub(crate) fn try_sum_in_place(&mut self, other: &Self) -> Result<(), ()> {
        match (self, other) {
            (Node::Leaf(one), Node::Leaf(other)) => one.try_sum_in_place(other),
            _ => Err(()),
        }
    }

    /// `x * y` into `self`, when one side resolves to a number.
    pub(crate) fn try_product_in_place(&mut self, other: &mut Self) -> bool {
        if let Some(number) = other.resolve().ok().and_then(|r| r.as_number()) {
            if number == 1.0 {
                return true;
            }
            if self.is_product_distributive() {
                return self.map(|v| v * number).is_ok();
            }
        }
        if let Some(number) = self.resolve().ok().and_then(|r| r.as_number()) {
            if number == 1.0 {
                mem::swap(self, other);
                return true;
            }
            if other.is_product_distributive() {
                if other.map(|v| v * number).is_err() {
                    return false;
                }
                mem::swap(self, other);
                return true;
            }
        }
        false
    }

    /// Applies `op` to two leaves.
    pub(crate) fn try_op(&self, other: &Self, op: impl Fn(f32, f32) -> f32) -> Result<Self, ()> {
        match (self, other) {
            (Node::Leaf(one), Node::Leaf(other)) => Ok(Node::Leaf(one.try_op(other, op)?)),
            _ => Err(()),
        }
    }

    /// Maps every leaf value with `op`, failing on nodes that are not linear.
    pub(crate) fn map(&mut self, mut op: impl FnMut(f32) -> f32) -> Result<(), ()> {
        fn map_internal(node: &mut Node, op: &mut impl FnMut(f32) -> f32) -> Result<(), ()> {
            match node {
                Node::Leaf(l) => l.map(op),
                Node::Negate(v) | Node::Invert(v) | Node::Abs(v) | Node::Sign(v) => {
                    map_internal(v, op)
                }
                Node::Sum(children)
                | Node::Product(children)
                | Node::MinMax(children, _)
                | Node::Hypot(children) => {
                    for child in children {
                        map_internal(child, op)?;
                    }
                    Ok(())
                }
                Node::Clamp { min, center, max } => {
                    map_internal(min, op)?;
                    map_internal(center, op)?;
                    map_internal(max, op)
                }
                Node::Round { value, step, .. } => {
                    map_internal(value, op)?;
                    map_internal(step, op)
                }
                Node::ModRem {
                    dividend, divisor, ..
                } => {
                    map_internal(dividend, op)?;
                    map_internal(divisor, op)
                }
                // Nonlinear: 2 * sin(x) != sin(2 * x).
                Node::Sin(_)
                | Node::Cos(_)
                | Node::Tan(_)
                | Node::Asin(_)
                | Node::Acos(_)
                | Node::Atan(_)
                | Node::Atan2(..)
                | Node::Pow(..)
                | Node::Sqrt(_)
                | Node::Log(..)
                | Node::Exp(_)
                | Node::Progress { .. }
                | Node::Anchor(_)
                | Node::AnchorSize(_) => Err(()),
            }
        }
        map_internal(self, &mut op)
    }

    /// Visits every node, children first.
    pub(crate) fn visit_depth_first(&mut self, f: &mut impl FnMut(&mut Node)) {
        match self {
            Node::Clamp { min, center, max } => {
                min.visit_depth_first(f);
                center.visit_depth_first(f);
                max.visit_depth_first(f);
            }
            Node::Round { value, step, .. } => {
                value.visit_depth_first(f);
                step.visit_depth_first(f);
            }
            Node::ModRem {
                dividend, divisor, ..
            } => {
                dividend.visit_depth_first(f);
                divisor.visit_depth_first(f);
            }
            Node::Sum(children)
            | Node::Product(children)
            | Node::MinMax(children, _)
            | Node::Hypot(children) => {
                for child in children {
                    child.visit_depth_first(f);
                }
            }
            Node::Negate(v)
            | Node::Invert(v)
            | Node::Sin(v)
            | Node::Cos(v)
            | Node::Tan(v)
            | Node::Asin(v)
            | Node::Acos(v)
            | Node::Atan(v)
            | Node::Sqrt(v)
            | Node::Exp(v)
            | Node::Abs(v)
            | Node::Sign(v) => v.visit_depth_first(f),
            Node::Atan2(a, b) | Node::Pow(a, b) => {
                a.visit_depth_first(f);
                b.visit_depth_first(f);
            }
            Node::Log(a, b) => {
                a.visit_depth_first(f);
                if let Some(b) = b {
                    b.visit_depth_first(f);
                }
            }
            Node::Progress {
                value, start, end, ..
            } => {
                value.visit_depth_first(f);
                start.visit_depth_first(f);
                end.visit_depth_first(f);
            }
            Node::Leaf(..) | Node::Anchor(_) | Node::AnchorSize(_) => {}
        }
        f(self);
    }

    pub(crate) fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Node::Leaf(one), Node::Leaf(other)) => one.compare(other),
            _ => None,
        }
    }

    pub(crate) fn lt(&self, other: &Self) -> bool {
        self.compare(other) == Some(Ordering::Less)
    }

    fn lte(&self, other: &Self) -> bool {
        matches!(self.compare(other), Some(Ordering::Less | Ordering::Equal))
    }
}
