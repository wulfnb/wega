//! Math functions inside colors: the channels and alpha of a color function, where the
//! channel keywords of a relative color are numbers, and the percentages of `color-mix()`.
//!
//! Ported from Stylo `color/component.rs` (`ColorComponent::parse`, `resolve`) and
//! `values/specified/percentage.rs` (`parse_zero_to_a_hundred`) (MPL-2.0).
use super::node::Node;
use super::parse::{self, Context, Function};
use super::types::{BaseType, CalcType};
use cssparser::Parser;

/// What a math function in a color resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMathType {
    Number,
    /// The value divided by 100.
    Percentage,
    /// In degrees.
    Angle,
}

/// A math function in a color, as Stylo keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorMath {
    /// The serialized function.
    pub css: String,
    pub ty: ColorMathType,
    /// The value, if it is known at parse time (no channel keyword or relative unit).
    pub value: Option<f32>,
}

/// Parses the arguments of the function `name`, just consumed, and simplifies the tree.
fn tree(
    input: &mut Parser<'_>,
    name: &str,
    percentages: bool,
    channels: &'static [&'static str],
) -> Option<(Node, CalcType)> {
    let mut cx = Context::new(percentages.then_some(Some(BaseType::Percent)), true);
    cx.channels = channels;
    let function = Function::from_name(name).ok()?;
    let mut node = parse::parse(&cx, input, function).ok()?;
    node.simplify_and_sort();
    let ty = node.numeric_type().ok()?.as_calc_type().ok()?;
    Some((node, ty))
}

/// The math function `name` (its token just consumed) as a color component: a number, or a
/// percentage when `percentages`, or an angle when `angles`. `channels` are the channel
/// keywords allowed in it. `None` when it is invalid.
pub fn color_component(
    input: &mut Parser<'_>,
    name: &str,
    percentages: bool,
    angles: bool,
    channels: &'static [&'static str],
) -> Option<ColorMath> {
    let (node, ty) = tree(input, name, percentages, channels)?;
    let ty = match ty {
        CalcType::Number => ColorMathType::Number,
        CalcType::Percentage => ColorMathType::Percentage,
        CalcType::Angle if angles => ColorMathType::Angle,
        _ => return None,
    };
    let value = node.resolve().ok().and_then(|leaf| leaf.canonical_value());
    Some(ColorMath {
        css: node.to_css(),
        ty,
        value,
    })
}

/// The math function `name` (its token just consumed) as a `<percentage>` that is known at
/// parse time: its serialization and its value clamped to [0, 1].
pub fn percentage(input: &mut Parser<'_>, name: &str) -> Option<(String, f32)> {
    let (node, ty) = tree(input, name, true, &[])?;
    let value = node.as_leaf()?.canonical_value()?;
    (ty == CalcType::Percentage).then(|| (node.to_css(), value.clamp(0.0, 1.0)))
}
