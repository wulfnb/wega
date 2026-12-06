//! Serialization of a calculation tree.
//!
//! Ported from Stylo `values/generics/calc.rs` (`to_css_impl`, MPL-2.0).
//! <https://drafts.csswg.org/css-values/#calc-serialize>
use super::leaf::Leaf;
use super::node::{MinMaxOp, ModRemOp, Node, RoundingStrategy};

/// Where a node is serialized (Stylo `ArgumentLevel`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    /// The root of a calculation tree.
    CalculationRoot,
    /// The root of a function argument, e.g. `10` and `20` in `min(10, 20)`.
    ArgumentRoot,
    /// Anything else.
    Nested,
}

impl super::anchor::Fallback {
    /// Stylo `GenericAnchorFunctionFallback::to_css`.
    fn to_css(&self, dest: &mut String) {
        let level = if self.is_calc {
            Level::CalculationRoot
        } else {
            Level::ArgumentRoot
        };
        self.node.to_css_impl(dest, level);
    }
}

impl Node {
    /// The tree as Stylo serializes a specified math function.
    pub(crate) fn to_css(&self) -> String {
        let mut out = String::new();
        self.to_css_impl(&mut out, Level::CalculationRoot);
        out
    }

    fn to_css_impl(&self, dest: &mut String, level: Level) {
        let opening = match self {
            Node::MinMax(_, MinMaxOp::Max) => Some("max("),
            Node::MinMax(_, MinMaxOp::Min) => Some("min("),
            Node::Clamp { .. } => Some("clamp("),
            Node::Round { strategy, .. } => Some(match strategy {
                RoundingStrategy::Nearest => "round(",
                RoundingStrategy::Up => "round(up, ",
                RoundingStrategy::Down => "round(down, ",
                RoundingStrategy::ToZero => "round(to-zero, ",
            }),
            Node::ModRem {
                op: ModRemOp::Mod, ..
            } => Some("mod("),
            Node::ModRem {
                op: ModRemOp::Rem, ..
            } => Some("rem("),
            Node::Sin(_) => Some("sin("),
            Node::Cos(_) => Some("cos("),
            Node::Tan(_) => Some("tan("),
            Node::Asin(_) => Some("asin("),
            Node::Acos(_) => Some("acos("),
            Node::Atan(_) => Some("atan("),
            Node::Atan2(..) => Some("atan2("),
            Node::Pow(..) => Some("pow("),
            Node::Sqrt(_) => Some("sqrt("),
            Node::Hypot(_) => Some("hypot("),
            Node::Log(..) => Some("log("),
            Node::Exp(_) => Some("exp("),
            Node::Abs(_) => Some("abs("),
            Node::Sign(_) => Some("sign("),
            Node::Progress { .. } => Some("progress("),
            // Negate nodes are written by their parent sum; Stylo never roots a tree in one.
            Node::Negate(_) => Some("(-1 * "),
            Node::Invert(_) if level == Level::CalculationRoot => Some("calc(1 / "),
            Node::Invert(_) => Some("(1 / "),
            Node::Sum(_) | Node::Product(_) => match level {
                Level::CalculationRoot => Some("calc("),
                Level::ArgumentRoot => None,
                Level::Nested => Some("("),
            },
            // A tree-counting function is its own function at the root.
            Node::Leaf(Leaf::TreeCounting(_)) => None,
            Node::Leaf(_) if level == Level::CalculationRoot => Some("calc("),
            Node::Leaf(_) | Node::Anchor(_) | Node::AnchorSize(_) => None,
        };
        if let Some(opening) = opening {
            dest.push_str(opening);
        }

        let args = |dest: &mut String, nodes: &[&Node]| {
            for (i, node) in nodes.iter().enumerate() {
                if i > 0 {
                    dest.push_str(", ");
                }
                node.to_css_impl(dest, Level::ArgumentRoot);
            }
        };

        match self {
            Node::MinMax(children, _) | Node::Hypot(children) => {
                args(dest, &children.iter().collect::<Vec<_>>());
            }
            Node::Negate(value) | Node::Invert(value) => value.to_css_impl(dest, Level::Nested),
            Node::Sum(children) => {
                for (i, child) in children.iter().enumerate() {
                    if i == 0 {
                        child.to_css_impl(dest, Level::Nested);
                        continue;
                    }
                    match child {
                        Node::Leaf(l) if l.is_negative() == Some(true) => {
                            dest.push_str(" - ");
                            let mut negated = l.clone();
                            let _ = negated.map(std::ops::Neg::neg);
                            dest.push_str(&negated.to_css());
                        }
                        Node::Leaf(l) => {
                            dest.push_str(" + ");
                            dest.push_str(&l.to_css());
                        }
                        Node::Negate(n) => {
                            dest.push_str(" - ");
                            n.to_css_impl(dest, Level::Nested);
                        }
                        _ => {
                            dest.push_str(" + ");
                            child.to_css_impl(dest, Level::Nested);
                        }
                    }
                }
            }
            Node::Product(children) => {
                for (i, child) in children.iter().enumerate() {
                    if i == 0 {
                        child.to_css_impl(dest, Level::Nested);
                        continue;
                    }
                    match child {
                        Node::Invert(n) => {
                            dest.push_str(" / ");
                            n.to_css_impl(dest, Level::Nested);
                        }
                        _ => {
                            dest.push_str(" * ");
                            child.to_css_impl(dest, Level::Nested);
                        }
                    }
                }
            }
            Node::Clamp { min, center, max } => args(dest, &[min, center, max]),
            Node::Round { value, step, .. } => args(dest, &[value, step]),
            Node::ModRem {
                dividend, divisor, ..
            } => args(dest, &[dividend, divisor]),
            Node::Sin(v)
            | Node::Cos(v)
            | Node::Tan(v)
            | Node::Asin(v)
            | Node::Acos(v)
            | Node::Atan(v)
            | Node::Sqrt(v)
            | Node::Exp(v)
            | Node::Abs(v)
            | Node::Sign(v) => args(dest, &[v]),
            Node::Atan2(a, b) | Node::Pow(a, b) => args(dest, &[a, b]),
            Node::Log(a, b) => match b {
                Some(b) => args(dest, &[a, b]),
                None => args(dest, &[a]),
            },
            Node::Progress {
                clamp,
                value,
                start,
                end,
            } => {
                if !clamp {
                    dest.push_str("no-clamp ");
                }
                args(dest, &[value, start, end]);
            }
            Node::Leaf(l) => dest.push_str(&l.to_css()),
            Node::Anchor(anchor) => anchor.to_css(
                dest,
                |side, dest| side.to_css_impl(dest, Level::CalculationRoot),
                |fallback, dest| fallback.to_css(dest),
            ),
            Node::AnchorSize(anchor) => anchor.to_css(dest, |fallback, dest| fallback.to_css(dest)),
        }

        if opening.is_some() {
            dest.push(')');
        }
    }
}
