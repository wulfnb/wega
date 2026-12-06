//! Simplification and sorting of a calculation tree.
//!
//! Ported from Stylo `values/generics/calc.rs` (`simplify_and_sort_direct_children`,
//! `simplify_and_sort`, MPL-2.0), with typed arithmetic on (products of dimensions fold
//! when every factor is known in its canonical unit).
//! <https://drafts.csswg.org/css-values-4/#calc-simplification>
use super::anchor::Side;
use super::leaf::Leaf;
use super::node::{MinMaxOp, Node, RoundingStrategy};
use super::types::NumericType;
use std::cmp::Ordering;
use std::mem;

impl Node {
    /// Simplifies and sorts the whole tree, children first.
    pub(crate) fn simplify_and_sort(&mut self) {
        self.visit_depth_first(&mut |node| node.simplify_and_sort_direct_children());
    }

    /// Simplifies this node, assuming its children are already simplified.
    fn simplify_and_sort_direct_children(&mut self) {
        if let Some(node) = self.simplified() {
            *self = node;
        }
    }

    /// The node replacing this one, if it simplifies; `None` also stops at a value not
    /// known at parse time (Stylo `value_or_stop!`).
    fn simplified(&mut self) -> Option<Node> {
        match self {
            Node::Clamp { min, center, max } => simplify_clamp(min, center, max),
            Node::Round {
                strategy,
                value,
                step,
            } => simplify_round(*strategy, value, step),
            Node::ModRem {
                dividend,
                divisor,
                op,
            } => {
                let op = *op;
                dividend.try_op(divisor, |a, b| op.apply(a, b)).ok()
            }
            Node::MinMax(children, op) => simplify_min_max(children, *op),
            Node::Sum(children) => simplify_sum(children),
            Node::Product(children) => simplify_product(children),
            Node::Sin(child) => unary(child, Leaf::as_number_or_angle_radians, |v| {
                Leaf::Number(v.sin())
            }),
            Node::Cos(child) => unary(child, Leaf::as_number_or_angle_radians, |v| {
                Leaf::Number(v.cos())
            }),
            Node::Tan(child) => unary(child, Leaf::as_number_or_angle_radians, |v| {
                Leaf::Number(v.tan())
            }),
            Node::Asin(child) => unary(child, Leaf::as_number, |v| {
                Leaf::new_angle_from_radians(v.asin())
            }),
            Node::Acos(child) => unary(child, Leaf::as_number, |v| {
                Leaf::new_angle_from_radians(v.acos())
            }),
            Node::Atan(child) => unary(child, Leaf::as_number, |v| {
                Leaf::new_angle_from_radians(v.atan())
            }),
            Node::Atan2(a, b) => match (&**a, &**b) {
                (Node::Leaf(la), Node::Leaf(lb)) if la.is_same_unit_as(lb) => Some(Node::Leaf(
                    Leaf::new_angle_from_radians(la.unitless_value()?.atan2(lb.unitless_value()?)),
                )),
                _ => None,
            },
            Node::Pow(a, b) => match (a.as_leaf(), b.as_leaf()) {
                (Some(la), Some(lb)) => match (la.as_number(), lb.as_number()) {
                    (Some(a), Some(b)) => Some(Node::Leaf(Leaf::Number(a.powf(b)))),
                    _ => None,
                },
                _ => None,
            },
            Node::Sqrt(child) => unary(child, Leaf::as_number, |v| Leaf::Number(v.sqrt())),
            Node::Hypot(children) => simplify_hypot(children),
            Node::Log(a, b) => simplify_log(a, b.as_deref()),
            Node::Exp(child) => unary(child, Leaf::as_number, |v| Leaf::Number(v.exp())),
            Node::Abs(child) => match &mut **child {
                Node::Leaf(leaf) => {
                    leaf.map(f32::abs).ok()?;
                    Some(take(child))
                }
                _ => None,
            },
            Node::Progress {
                clamp,
                value,
                start,
                end,
            } => {
                let (Some(value), Some(start), Some(end)) =
                    (value.as_leaf(), start.as_leaf(), end.as_leaf())
                else {
                    return None;
                };
                if !value.is_same_unit_as(start) || !value.is_same_unit_as(end) {
                    return None;
                }
                Some(Node::Leaf(Leaf::Number(super::node::progress(
                    *clamp,
                    value.unitless_value()?,
                    start.unitless_value()?,
                    end.unitless_value()?,
                ))))
            }
            Node::Sign(child) => match &**child {
                Node::Leaf(leaf) => Leaf::sign_from(leaf).ok().map(Node::Leaf),
                _ => None,
            },
            Node::Negate(child) => match &mut **child {
                // A negated leaf is the leaf with its value negated.
                Node::Leaf(leaf) => {
                    leaf.map(std::ops::Neg::neg).ok()?;
                    Some(take(child))
                }
                // A double negation is the inner value.
                Node::Negate(value) => Some(take(value)),
                _ => None,
            },
            Node::Invert(child) => {
                let number = child
                    .as_leaf()
                    .is_some_and(|l| l.numeric_type().is_number());
                match &mut **child {
                    // The reciprocal of a number (not a percentage or dimension).
                    Node::Leaf(leaf) if number => {
                        leaf.map(|v| 1.0 / v).ok()?;
                        Some(take(child))
                    }
                    // A double inversion is the inner value.
                    Node::Invert(value) => Some(take(value)),
                    _ => None,
                }
            }
            Node::Leaf(leaf) => {
                leaf.simplify();
                None
            }
            // Only the side of an `anchor()`, or else its fallback (as Stylo does).
            Node::Anchor(anchor) => {
                if let Side::Percentage(side) = &mut anchor.side {
                    side.simplify_and_sort();
                } else if let Some(fallback) = &mut anchor.fallback {
                    fallback.node.simplify_and_sort();
                }
                None
            }
            Node::AnchorSize(anchor) => {
                if let Some(fallback) = &mut anchor.fallback {
                    fallback.node.simplify_and_sort();
                }
                None
            }
        }
    }
}

/// Folds a one-argument function of a leaf whose value `get` can read.
fn unary(
    child: &Node,
    get: fn(&Leaf) -> Option<f32>,
    fold: impl FnOnce(f32) -> Leaf,
) -> Option<Node> {
    child.as_leaf().and_then(get).map(|v| Node::Leaf(fold(v)))
}

fn take(node: &mut Node) -> Node {
    mem::replace(node, Node::dummy())
}

/// `clamp()` is `max(min, min(center, max))`.
fn simplify_clamp(min: &mut Node, center: &mut Node, max: &mut Node) -> Option<Node> {
    // If min is more than center, it always wins.
    if min.compare(center)? == Ordering::Greater {
        return Some(take(min));
    }
    if max.compare(center)? == Ordering::Less {
        // max is less than center: the result is `max(min, max)`.
        if max.compare(min)? == Ordering::Less {
            return Some(take(min));
        }
        return Some(take(max));
    }
    Some(take(center))
}

/// `is_*_leaf`: whether `node` is a leaf for which `f` holds; `None` (stop simplifying) for a
/// leaf whose value is not known at parse time.
fn is(node: &Node, f: fn(&Leaf) -> Option<bool>) -> Option<bool> {
    node.as_leaf().map_or(Some(false), f)
}

fn simplify_round(strategy: RoundingStrategy, value: &mut Node, step: &mut Node) -> Option<Node> {
    if is(step, Leaf::is_zero)? {
        value.coerce_to_value(f32::NAN).ok()?;
        return Some(take(value));
    }
    if is(value, Leaf::is_infinite)? && is(step, Leaf::is_infinite)? {
        value.coerce_to_value(f32::NAN).ok()?;
        return Some(take(value));
    }
    if is(value, Leaf::is_infinite)? {
        return Some(take(value));
    }
    if is(step, Leaf::is_infinite)? {
        let negative = is(value, Leaf::is_negative)?;
        let zero = is(value, Leaf::is_zero)?;
        match strategy {
            RoundingStrategy::Nearest | RoundingStrategy::ToZero => {
                value.coerce_to_value(0.0).ok()?;
            }
            RoundingStrategy::Up => {
                if !negative && !zero {
                    value.coerce_to_value(f32::INFINITY).ok()?;
                } else if negative || !zero {
                    value.coerce_to_value(0.0).ok()?;
                }
            }
            RoundingStrategy::Down => {
                if negative && !zero {
                    value.coerce_to_value(-f32::INFINITY).ok()?;
                } else if !negative || !zero {
                    value.coerce_to_value(0.0).ok()?;
                }
            }
        }
        return Some(take(value));
    }

    if is(step, Leaf::is_negative)? {
        step.negate();
    }

    let remainder = value.try_op(step, std::ops::Rem::rem).ok()?;
    if is(&remainder, Leaf::is_zero)? {
        return Some(take(value));
    }

    let (lower_bound, upper_bound) = if is(value, Leaf::is_negative)? {
        let upper_bound = value.try_op(&remainder, std::ops::Sub::sub).ok()?;
        let lower_bound = upper_bound.try_op(step, std::ops::Sub::sub).ok()?;
        (lower_bound, upper_bound)
    } else {
        let lower_bound = value.try_op(&remainder, std::ops::Sub::sub).ok()?;
        let upper_bound = lower_bound.try_op(step, std::ops::Add::add).ok()?;
        (lower_bound, upper_bound)
    };

    Some(match strategy {
        RoundingStrategy::Nearest => {
            let lower_diff = value.try_op(&lower_bound, std::ops::Sub::sub).ok()?;
            let upper_diff = upper_bound.try_op(value, std::ops::Sub::sub).ok()?;
            // In case of a tie, use the upper bound.
            if lower_diff.lt(&upper_diff) {
                lower_bound
            } else {
                upper_bound
            }
        }
        RoundingStrategy::Up => upper_bound,
        RoundingStrategy::Down => lower_bound,
        RoundingStrategy::ToZero => {
            let mut lower_diff = lower_bound.clone();
            let mut upper_diff = upper_bound.clone();
            if is(&lower_diff, Leaf::is_negative)? {
                lower_diff.negate();
            }
            if is(&upper_diff, Leaf::is_negative)? {
                upper_diff.negate();
            }
            // In case of a tie, use the upper bound.
            if lower_diff.lt(&upper_diff) {
                lower_bound
            } else {
                upper_bound
            }
        }
    })
}

fn simplify_min_max(children: &mut [Node], op: MinMaxOp) -> Option<Node> {
    let winning_order = match op {
        MinMaxOp::Min => Ordering::Less,
        MinMaxOp::Max => Ordering::Greater,
    };
    if is(&children[0], Leaf::is_nan)? {
        return Some(take(&mut children[0]));
    }
    let mut result = 0;
    for i in 1..children.len() {
        if is(&children[i], Leaf::is_nan)? {
            return Some(take(&mut children[i]));
        }
        // Children that cannot be compared keep the function as is.
        if children[i].compare(&children[result])? == winning_order {
            result = i;
        }
    }
    Some(take(&mut children[result]))
}

fn simplify_sum(children_slot: &mut Vec<Node>) -> Option<Node> {
    // A single child was already simplified: lift it up.
    if children_slot.len() == 1 {
        return Some(take(&mut children_slot[0]));
    }
    let mut children = mem::take(children_slot);
    merge_nested(&mut children, |n| matches!(n, Node::Sum(_)));
    // Sort by spec order, then merge neighbours with compatible units.
    children.sort_unstable_by_key(Node::sort_key);
    children.dedup_by(|a, b| b.try_sum_in_place(a).is_ok());
    if children.len() == 1 {
        return children.pop();
    }
    *children_slot = children;
    None
}

fn simplify_product(children_slot: &mut Vec<Node>) -> Option<Node> {
    if children_slot.len() == 1 {
        return Some(take(&mut children_slot[0]));
    }
    let mut children = mem::take(children_slot);
    merge_nested(&mut children, |n| matches!(n, Node::Product(_)));
    children.sort_unstable_by_key(Node::sort_key);
    children.dedup_by(|right, left| left.try_product_in_place(right));
    if children.len() == 1 {
        return children.pop();
    }
    if let Some(folded) = fold_typed_product(&children) {
        return Some(folded);
    }
    *children_slot = children;
    None
}

/// "If root contains only numeric values and/or Invert nodes containing numeric values, and
/// multiplying the types of all the children [...] results in a type that matches any of the
/// types that a math function can resolve to, return the result of multiplying all the values
/// of the children [...], expressed in the result's canonical unit."
fn fold_typed_product(children: &[Node]) -> Option<Node> {
    let mut result = 1.0;
    let mut ty = NumericType::number();
    for child in children {
        let (leaf, inverted) = match child {
            Node::Leaf(leaf) => (leaf, false),
            Node::Invert(inner) => (inner.as_leaf()?, true),
            _ => return None,
        };
        let value = leaf.canonical_value()?;
        let mut child_ty = leaf.numeric_type();
        if inverted {
            child_ty.invert();
            result *= 1.0 / value;
        } else {
            result *= value;
        }
        ty = NumericType::multiply_two_types(&ty, &child_ty).ok()?;
    }
    Leaf::new_from_typed_value(result, &ty).ok().map(Node::Leaf)
}

/// Lifts the children of nested sums (or products) into `children`, the way Stylo does
/// (`swap_remove` in reverse index order, then append).
fn merge_nested(children: &mut Vec<Node>, is_nested: fn(&Node) -> bool) {
    let nested: Vec<usize> = (0..children.len())
        .filter(|&i| is_nested(&children[i]))
        .collect();
    for i in nested.into_iter().rev() {
        if let Node::Sum(kids) | Node::Product(kids) = children.swap_remove(i) {
            children.extend(kids);
        }
    }
}

fn simplify_hypot(children: &[Node]) -> Option<Node> {
    let mut result = children[0].try_op(&children[0], std::ops::Mul::mul).ok()?;
    for child in &children[1..] {
        let square = child.try_op(child, std::ops::Mul::mul).ok()?;
        result = result.try_op(&square, std::ops::Add::add).ok()?;
    }
    result.try_op(&result, |a, _| a.sqrt()).ok()
}

fn simplify_log(a: &Node, b: Option<&Node>) -> Option<Node> {
    let a = a.as_leaf()?.as_number()?;
    let value = match b {
        Some(b) => a.log(b.as_leaf()?.as_number()?),
        None => a.ln(),
    };
    Some(Node::Leaf(Leaf::Number(value)))
}
