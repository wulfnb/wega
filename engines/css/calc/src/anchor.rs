//! `anchor()` and `anchor-size()`, inside math functions and as whole values.
//!
//! Ported from Stylo `values/generics/{position,length,calc}.rs` (`GenericAnchorFunction`,
//! `GenericAnchorSizeFunction`, `GenericAnchorFunctionFallback`) and
//! `values/specified/{calc,position}.rs` (`parse_in_calc`, `parse_anchor_function_fallback`,
//! `AnchorFunction::parse`), MPL-2.0. Whether a property takes them is the caller's call
//! (Stylo: `inset` both, sizes and margins `anchor-size()` only).
use super::leaf::Leaf;
use super::node::Node;
use super::parse::{Context, Error, invalid, parse_argument};
use super::types::{BaseType, CalcType};
use cssparser::{Parser, Token};
use wega_css_syntax::Specified;

/// `AnchorSideKeyword`.
const SIDES: &[&str] = &[
    "inside",
    "outside",
    "top",
    "left",
    "right",
    "bottom",
    "start",
    "end",
    "self-start",
    "self-end",
    "center",
];

/// `AnchorSizeKeyword` (without the `None` placeholder).
const SIZES: &[&str] = &[
    "width",
    "height",
    "block",
    "inline",
    "self-block",
    "self-inline",
];

/// Which anchor functions a math function may hold (Stylo `AdditionalFunctions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchors {
    /// `anchor()` (inset properties).
    pub anchor: bool,
    /// `anchor-size()` (inset, size and margin properties).
    pub anchor_size: bool,
}

/// The side of an `anchor()`: a keyword, or a percentage between `start` and `end`.
#[derive(Clone, Debug)]
pub(crate) enum Side<P> {
    Keyword(&'static str),
    Percentage(P),
}

/// An `anchor()` (Stylo `GenericAnchorFunction`), with its side and fallback types.
#[derive(Clone, Debug)]
pub(crate) struct AnchorFunction<P, F> {
    pub(crate) target: Option<String>,
    pub(crate) side: Side<P>,
    pub(crate) fallback: Option<F>,
}

/// An `anchor-size()` (Stylo `GenericAnchorSizeFunction`).
#[derive(Clone, Debug)]
pub(crate) struct AnchorSizeFunction<F> {
    pub(crate) target: Option<String>,
    pub(crate) size: Option<&'static str>,
    pub(crate) fallback: Option<F>,
}

/// The fallback of an anchor function inside a math function (Stylo
/// `GenericAnchorFunctionFallback`): a lone length or percentage, or a calculation that
/// serializes with its own `calc()`.
#[derive(Clone, Debug)]
pub(crate) struct Fallback {
    pub(crate) node: Node,
    pub(crate) is_calc: bool,
}

/// An `anchor()` inside a math function.
pub(crate) type CalcAnchor = AnchorFunction<Box<Node>, Fallback>;
/// An `anchor-size()` inside a math function.
pub(crate) type CalcAnchorSize = AnchorSizeFunction<Fallback>;

fn keyword(input: &mut Parser<'_>, keywords: &[&'static str]) -> Result<&'static str, Error> {
    let ident = input.expect_ident()?;
    keywords
        .iter()
        .find(|k| ident.eq_ignore_ascii_case(k))
        .copied()
        .ok_or_else(invalid)
}

/// A `<dashed-ident>`, serialized.
fn dashed_ident(input: &mut Parser<'_>) -> Result<String, Error> {
    let ident = input.expect_ident()?;
    if !ident.starts_with("--") {
        return Err(invalid());
    }
    let mut out = String::new();
    cssparser::serialize_identifier(ident, &mut out).map_err(|_| invalid())?;
    Ok(out)
}

/// The arguments of `anchor()`, whose name was just consumed: `<dashed-ident>? <side>
/// <dashed-ident>?` (one name at most), then `, <fallback>`.
fn parse_anchor<'i, P, F>(
    input: &mut Parser<'i>,
    side: impl FnOnce(&mut Parser<'i>) -> Result<P, Error>,
    fallback: impl FnOnce(&mut Parser<'i>) -> Result<F, Error>,
) -> Result<AnchorFunction<P, F>, Error> {
    input.parse_nested_block(|i| {
        let target = i.try_parse(dashed_ident).ok();
        let side = match i.try_parse(|i| keyword(i, SIDES)) {
            Ok(k) => Side::Keyword(k),
            Err(_) => Side::Percentage(side(i)?),
        };
        let target = target.or_else(|| i.try_parse(dashed_ident).ok());
        let fallback = i
            .try_parse(|i| {
                i.expect_comma()?;
                fallback(i)
            })
            .ok();
        Ok(AnchorFunction {
            target,
            side,
            fallback,
        })
    })
}

/// The arguments of `anchor-size()`, whose name was just consumed (Stylo `parse_inner`):
/// `<dashed-ident>? <size>? <dashed-ident>?`, then the fallback, after a comma only when
/// something came before it.
fn parse_anchor_size<'i, F>(
    input: &mut Parser<'i>,
    fallback: impl FnOnce(&mut Parser<'i>) -> Result<F, Error>,
) -> Result<AnchorSizeFunction<F>, Error> {
    input.parse_nested_block(|i| {
        let mut target = i.try_parse(dashed_ident).ok();
        let size = i.try_parse(|i| keyword(i, SIZES)).ok();
        if target.is_none() {
            target = i.try_parse(dashed_ident).ok();
        }
        let previous = target.is_some() || size.is_some();
        let fallback = i
            .try_parse(|i| {
                if previous {
                    i.expect_comma()?;
                }
                fallback(i)
            })
            .ok();
        Ok(AnchorSizeFunction {
            target,
            size,
            fallback,
        })
    })
}

/// Stylo `parse_anchor_function_fallback`: a lone length or percentage, else a calculation
/// resolving to a length-percentage (with the anchor functions `anchors` allows).
fn calc_fallback(
    cx: &Context,
    anchors: Anchors,
    input: &mut Parser<'_>,
) -> Result<Fallback, Error> {
    let single = input.try_parse(|i| -> Result<Leaf, Error> {
        Ok(match i.next()?.clone() {
            Token::Number { value: 0.0, .. } => Leaf::Length {
                unit: "px",
                value: 0.0,
            },
            Token::Dimension { value, unit, .. } => match Leaf::from_dimension(value, &unit) {
                Some(leaf @ Leaf::Length { .. }) => leaf,
                _ => return Err(invalid()),
            },
            Token::Percentage { unit_value, .. } => Leaf::Percentage {
                value: unit_value,
                hint: Some(BaseType::Length),
            },
            _ => return Err(invalid()),
        })
    });
    if let Ok(leaf) = single {
        return Ok(Fallback {
            node: Node::Leaf(leaf),
            is_calc: false,
        });
    }
    let cx = Context {
        channels: &[],
        percentage: Some(Some(BaseType::Length)),
        element: cx.element,
        anchors,
    };
    let mut node = parse_argument(&cx, input)?;
    node.simplify_and_sort();
    match node.numeric_type_as_calc_type() {
        Ok(CalcType::Length | CalcType::Percentage) => Ok(Fallback {
            node,
            is_calc: true,
        }),
        _ => Err(invalid()),
    }
}

/// `anchor()` inside a math function (Stylo `GenericAnchorFunction::parse_in_calc`).
pub(crate) fn parse_in_calc(cx: &Context, input: &mut Parser<'_>) -> Result<Node, Error> {
    let side_cx = Context {
        channels: &[],
        percentage: Some(Some(BaseType::Percent)),
        element: cx.element,
        anchors: Anchors::default(),
    };
    let anchor = parse_anchor(
        input,
        |i| parse_argument(&side_cx, i).map(Box::new),
        |i| calc_fallback(cx, cx.anchors, i),
    )?;
    Ok(Node::Anchor(Box::new(anchor)))
}

/// `anchor-size()` inside a math function.
pub(crate) fn parse_size_in_calc(cx: &Context, input: &mut Parser<'_>) -> Result<Node, Error> {
    let anchors = Anchors {
        anchor: false,
        anchor_size: true,
    };
    let anchor = parse_anchor_size(input, |i| calc_fallback(cx, anchors, i))?;
    Ok(Node::AnchorSize(Box::new(anchor)))
}

impl<P, F> AnchorFunction<P, F> {
    pub(crate) fn to_css(
        &self,
        dest: &mut String,
        side: impl FnOnce(&P, &mut String),
        fallback: impl FnOnce(&F, &mut String),
    ) {
        dest.push_str("anchor(");
        if let Some(target) = &self.target {
            dest.push_str(target);
            dest.push(' ');
        }
        match &self.side {
            Side::Keyword(k) => dest.push_str(k),
            Side::Percentage(p) => side(p, dest),
        }
        if let Some(f) = &self.fallback {
            dest.push_str(", ");
            fallback(f, dest);
        }
        dest.push(')');
    }
}

impl<F> AnchorSizeFunction<F> {
    pub(crate) fn to_css(&self, dest: &mut String, fallback: impl FnOnce(&F, &mut String)) {
        dest.push_str("anchor-size(");
        let mut previous = false;
        if let Some(target) = &self.target {
            dest.push_str(target);
            previous = true;
        }
        if let Some(size) = self.size {
            if previous {
                dest.push(' ');
            }
            dest.push_str(size);
            previous = true;
        }
        if let Some(f) = &self.fallback {
            if previous {
                dest.push_str(", ");
            }
            fallback(f, dest);
        }
        dest.push(')');
    }
}

/// The rest of the input, for a fallback parsed by the caller.
fn rest(input: &mut Parser<'_>) -> String {
    let start = input.position();
    while input.next().is_ok() {}
    input.slice_from(start).trim().to_owned()
}

/// A [`Specified`] from the caller as a parse result (unported syntax stays unported).
fn specified(value: Specified) -> Result<String, Error> {
    match value {
        Specified::Parsed(Some(css)) => Ok(css),
        Specified::Parsed(None) => Err(invalid()),
        Specified::Unported => Err(super::parse::unported()),
    }
}

/// How a whole-value anchor function went.
fn finish(result: Result<String, Error>) -> Specified {
    match result {
        Ok(css) => Specified::Parsed(Some(css)),
        Err(e) if super::parse::is_unported(&e) => Specified::Unported,
        Err(_) => Specified::Parsed(None),
    }
}

/// A whole `anchor()` value (Stylo `AnchorFunction::parse`): the side percentage is a
/// `<percentage>` or a math function resolving to one, and `fallback` parses what follows
/// the comma (for `inset`, a length-percentage or another anchor function).
pub fn anchor_function(value: &str, fallback: &dyn Fn(&str) -> Specified) -> Specified {
    let mut parser = Parser::new(value);
    finish(parser.parse_entirely(|p| {
        p.expect_function_matching("anchor")?;
        let anchor = parse_anchor(
            p,
            |i| {
                let start = i.position();
                match i.next()?.clone() {
                    Token::Percentage { unit_value, .. } => {
                        Ok(super::dimension(unit_value * 100.0, "%"))
                    }
                    Token::Function(_) => {
                        i.parse_nested_block(|i| {
                            while i.next().is_ok() {}
                            Ok::<_, Error>(())
                        })?;
                        let text = i.slice_from(start).trim().to_owned();
                        specified(super::math_function(&text, super::CalcKind::Percentage))
                    }
                    _ => Err(invalid()),
                }
            },
            |i| specified(fallback(&rest(i))),
        )?;
        let mut out = String::new();
        anchor.to_css(&mut out, |p, d| d.push_str(p), |f, d| d.push_str(f));
        Ok(out)
    }))
}

/// A whole `anchor-size()` value: `fallback` parses the fallback (for sizes, margins and
/// insets, the property's own value).
pub fn anchor_size_function(value: &str, fallback: &dyn Fn(&str) -> Specified) -> Specified {
    let mut parser = Parser::new(value);
    finish(parser.parse_entirely(|p| {
        p.expect_function_matching("anchor-size")?;
        let anchor = parse_anchor_size(p, |i| {
            let text = rest(i);
            if text.is_empty() {
                return Err(invalid());
            }
            specified(fallback(&text))
        })?;
        let mut out = String::new();
        anchor.to_css(&mut out, |f, d| d.push_str(f));
        Ok(out)
    }))
}
