//! Parsing of math functions into a calculation tree.
//!
//! Ported from Stylo `values/specified/calc.rs` (`CalcNode::parse`, `parse_argument`,
//! `parse_product`, `parse_one`, `MathFunction`, MPL-2.0). Substitution functions are reported
//! as [`Unported`].
use super::anchor::Anchors;
use super::leaf::{Leaf, TreeCounting};
use super::node::{MinMaxOp, ModRemOp, Node, RoundingStrategy};
use super::types::{BaseType, NumericType};
use cssparser::{ParseError, ParseErrorKind, Parser, Token};

/// Valid syntax this port does not handle; the caller falls back to Stylo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unported;

pub(crate) type Error = ParseError<Unported>;

/// Whether `error` reports unported syntax rather than invalid syntax.
pub(crate) fn is_unported(error: &Error) -> bool {
    matches!(error.kind, ParseErrorKind::Custom(Unported))
}

pub(crate) fn invalid() -> Error {
    ParseError::unexpected_token()
}

pub(crate) fn unported() -> Error {
    ParseError::custom(Unported)
}

/// The math functions Stylo parses (`MathFunction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Function {
    Calc,
    Min,
    Max,
    Clamp,
    Round,
    Mod,
    Rem,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Pow,
    Sqrt,
    Hypot,
    Log,
    Exp,
    Abs,
    Sign,
    Progress,
    SiblingCount,
    SiblingIndex,
}

impl Function {
    /// The math function called `name`; functions Stylo may parse but this port does not
    /// (or that are substituted before parsing) are [`Unported`].
    pub(crate) fn from_name(name: &str) -> Result<Self, Error> {
        let name = name.to_ascii_lowercase();
        Ok(match name.as_str() {
            "calc" => Self::Calc,
            "min" => Self::Min,
            "max" => Self::Max,
            "clamp" => Self::Clamp,
            "round" => Self::Round,
            "mod" => Self::Mod,
            "rem" => Self::Rem,
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "tan" => Self::Tan,
            "asin" => Self::Asin,
            "acos" => Self::Acos,
            "atan" => Self::Atan,
            "atan2" => Self::Atan2,
            "pow" => Self::Pow,
            "sqrt" => Self::Sqrt,
            "hypot" => Self::Hypot,
            "log" => Self::Log,
            "exp" => Self::Exp,
            "abs" => Self::Abs,
            "sign" => Self::Sign,
            "progress" => Self::Progress,
            "sibling-count" => Self::SiblingCount,
            "sibling-index" => Self::SiblingIndex,
            "var" | "env" | "attr" => return Err(unported()),
            _ => return Err(invalid()),
        })
    }
}

/// What a calculation may contain (Stylo `CalcParseFlags`).
pub(crate) struct Context {
    /// `None` if percentages are not allowed, else their percent hint.
    pub(crate) percentage: Option<Option<BaseType>>,
    /// Whether the value belongs to an element (a declaration, not a media query), so
    /// tree-counting functions are allowed (Stylo `has_element_context`).
    pub(crate) element: bool,
    /// The anchor functions allowed (Stylo `additional_functions`).
    pub(crate) anchors: Anchors,
    /// The channel keywords allowed as numbers (Stylo `color_components`).
    pub(crate) channels: &'static [&'static str],
}

impl Context {
    pub(crate) fn new(percentage: Option<Option<BaseType>>, element: bool) -> Self {
        Self {
            percentage,
            element,
            anchors: Anchors::default(),
            channels: &[],
        }
    }
}

/// Retries `thing`, but lets unported syntax through instead of backtracking.
fn try_parse<'i, T>(
    input: &mut Parser<'i>,
    thing: impl FnOnce(&mut Parser<'i>) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    match input.try_parse(thing) {
        Ok(value) => Ok(Some(value)),
        Err(e) if is_unported(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

/// Parses the arguments of `function`, whose name was just consumed.
pub(crate) fn parse(
    cx: &Context,
    input: &mut Parser<'_>,
    function: Function,
) -> Result<Node, Error> {
    input.parse_nested_block(|input| {
        let consistent = |nodes: &[&Node]| -> Result<(), Error> {
            let mut ty = nodes[0].numeric_type().map_err(|()| invalid())?;
            for node in &nodes[1..] {
                let node_ty = node.numeric_type().map_err(|()| invalid())?;
                ty = NumericType::add_two_types(&ty, &node_ty).map_err(|()| invalid())?;
            }
            ty.as_calc_type().map(|_| ()).map_err(|()| invalid())
        };
        let boxed = |cx: &Context, input: &mut Parser<'_>| parse_argument(cx, input).map(Box::new);
        let second = |cx: &Context, input: &mut Parser<'_>| -> Result<Box<Node>, Error> {
            input.expect_comma()?;
            boxed(cx, input)
        };

        Ok(match function {
            Function::Calc => parse_argument(cx, input)?,
            Function::Progress => {
                let clamp = input
                    .try_parse(|i| i.expect_ident_matching("no-clamp"))
                    .is_err();
                let value = boxed(cx, input)?;
                let start = second(cx, input)?;
                let end = second(cx, input)?;
                consistent(&[&value, &start])?;
                consistent(&[&value, &end])?;
                consistent(&[&start, &end])?;
                Node::Progress {
                    clamp,
                    value,
                    start,
                    end,
                }
            }
            Function::SiblingCount | Function::SiblingIndex => {
                if !cx.element {
                    return Err(invalid());
                }
                input.expect_exhausted()?;
                Node::Leaf(Leaf::TreeCounting(match function {
                    Function::SiblingCount => TreeCounting::SiblingCount,
                    _ => TreeCounting::SiblingIndex,
                }))
            }
            Function::Clamp => {
                let none = |input: &mut Parser<'_>| {
                    input.try_parse(|i| i.expect_ident_matching("none")).is_ok()
                };
                let min = if none(input) {
                    None
                } else {
                    Some(parse_argument(cx, input)?)
                };
                input.expect_comma()?;
                let center = parse_argument(cx, input)?;
                input.expect_comma()?;
                let max = if none(input) {
                    None
                } else {
                    Some(parse_argument(cx, input)?)
                };
                // clamp(MIN, VAL, none) is max(MIN, VAL); clamp(none, VAL, MAX) is
                // min(VAL, MAX); clamp(none, VAL, none) is VAL.
                match (min, max) {
                    (None, None) => center,
                    (None, Some(max)) => {
                        consistent(&[&center, &max])?;
                        Node::MinMax(vec![center, max], MinMaxOp::Min)
                    }
                    (Some(min), None) => {
                        consistent(&[&min, &center])?;
                        Node::MinMax(vec![min, center], MinMaxOp::Max)
                    }
                    (Some(min), Some(max)) => {
                        consistent(&[&min, &center])?;
                        consistent(&[&center, &max])?;
                        consistent(&[&min, &max])?;
                        Node::Clamp {
                            min: Box::new(min),
                            center: Box::new(center),
                            max: Box::new(max),
                        }
                    }
                }
            }
            Function::Round => {
                let strategy = input
                    .try_parse(|i| {
                        let ident = i.expect_ident()?;
                        Ok::<_, Error>(match ident.to_ascii_lowercase().as_str() {
                            "nearest" => RoundingStrategy::Nearest,
                            "up" => RoundingStrategy::Up,
                            "down" => RoundingStrategy::Down,
                            "to-zero" => RoundingStrategy::ToZero,
                            _ => return Err(invalid()),
                        })
                    })
                    .ok();
                if strategy.is_some() {
                    input.expect_comma()?;
                }
                let value = parse_argument(cx, input)?;
                // <step> defaults to the number 1.
                let step = try_parse(input, |i| second(cx, i))?
                    .unwrap_or_else(|| Box::new(Node::Leaf(Leaf::Number(1.0))));
                consistent(&[&value, &step])?;
                Node::Round {
                    strategy: strategy.unwrap_or(RoundingStrategy::Nearest),
                    value: Box::new(value),
                    step,
                }
            }
            Function::Mod | Function::Rem => {
                let dividend = boxed(cx, input)?;
                let divisor = second(cx, input)?;
                consistent(&[&dividend, &divisor])?;
                let op = if function == Function::Mod {
                    ModRemOp::Mod
                } else {
                    ModRemOp::Rem
                };
                Node::ModRem {
                    dividend,
                    divisor,
                    op,
                }
            }
            Function::Min | Function::Max | Function::Hypot => {
                let arguments = input.parse_comma_separated(|i| parse_argument(cx, i))?;
                consistent(&arguments.iter().collect::<Vec<_>>())?;
                match function {
                    Function::Min => Node::MinMax(arguments, MinMaxOp::Min),
                    Function::Max => Node::MinMax(arguments, MinMaxOp::Max),
                    _ => Node::Hypot(arguments),
                }
            }
            Function::Sin => Node::Sin(boxed(cx, input)?),
            Function::Cos => Node::Cos(boxed(cx, input)?),
            Function::Tan => Node::Tan(boxed(cx, input)?),
            Function::Asin => Node::Asin(boxed(cx, input)?),
            Function::Acos => Node::Acos(boxed(cx, input)?),
            Function::Atan => Node::Atan(boxed(cx, input)?),
            Function::Atan2 => {
                let a = boxed(cx, input)?;
                let b = second(cx, input)?;
                consistent(&[&a, &b])?;
                Node::Atan2(a, b)
            }
            Function::Pow => {
                let a = boxed(cx, input)?;
                Node::Pow(a, second(cx, input)?)
            }
            Function::Sqrt => Node::Sqrt(boxed(cx, input)?),
            Function::Log => {
                let a = boxed(cx, input)?;
                Node::Log(a, try_parse(input, |i| second(cx, i))?)
            }
            Function::Exp => Node::Exp(boxed(cx, input)?),
            Function::Abs => Node::Abs(boxed(cx, input)?),
            Function::Sign => Node::Sign(boxed(cx, input)?),
        })
    })
}

/// A sum of products, e.g. `2 + 3 * 100%`.
pub(crate) fn parse_argument(cx: &Context, input: &mut Parser<'_>) -> Result<Node, Error> {
    let mut sum = vec![parse_product(cx, input)?];
    loop {
        let start = input.state();
        match input.next_including_whitespace() {
            Ok(Token::WhiteSpace(_)) => {
                if input.is_exhausted() {
                    break; // Trailing whitespace.
                }
                let negate = match *input.next()? {
                    Token::Delim('+') => false,
                    Token::Delim('-') => true,
                    _ => {
                        input.reset(&start);
                        break;
                    }
                };
                let mut rhs = parse_product(cx, input)?;
                if negate {
                    rhs.negate();
                }
                let last = sum.last_mut().expect("sum starts with a node");
                if last.try_sum_in_place(&rhs).is_err() {
                    sum.push(rhs);
                }
            }
            _ => {
                input.reset(&start);
                break;
            }
        }
    }
    Ok(if sum.len() == 1 {
        sum.pop().expect("one node")
    } else {
        Node::Sum(sum)
    })
}

/// A product, e.g. `2 * 2`, stopping before anything that is not `*` or `/`.
fn parse_product(cx: &Context, input: &mut Parser<'_>) -> Result<Node, Error> {
    let mut product = vec![parse_one(cx, input)?];
    loop {
        let start = input.state();
        match input.next() {
            Ok(Token::Delim('*')) => {
                let mut rhs = parse_one(cx, input)?;
                let last = product.last_mut().expect("product starts with a node");
                if !last.try_product_in_place(&mut rhs) {
                    product.push(rhs);
                }
            }
            Ok(Token::Delim('/')) => {
                let rhs = parse_one(cx, input)?;
                let left = product.last_mut().expect("product starts with a node");
                // Divide in place by a number when the left side distributes; otherwise
                // keep the divisor as an Invert node.
                let number = rhs.resolve().ok().and_then(|r| r.as_number());
                match number {
                    Some(number) if number != 1.0 && left.is_product_distributive() => {
                        left.map(|l| l / number).map_err(|()| invalid())?;
                    }
                    _ => product.push(Node::Invert(Box::new(rhs))),
                }
            }
            _ => {
                input.reset(&start);
                break;
            }
        }
    }
    Ok(if product.len() == 1 {
        product.pop().expect("one node")
    } else {
        Node::Product(product)
    })
}

/// One value: a number, dimension, percentage, constant, parenthesized sum or math function.
fn parse_one(cx: &Context, input: &mut Parser<'_>) -> Result<Node, Error> {
    let token = input.next()?.clone();
    Ok(Node::Leaf(match token {
        Token::Number { value, .. } => Leaf::Number(value),
        Token::Dimension { value, unit, .. } => {
            Leaf::from_dimension(value, &unit).ok_or_else(invalid)?
        }
        Token::Percentage { unit_value, .. } => match cx.percentage {
            Some(hint) => Leaf::Percentage {
                value: unit_value,
                hint,
            },
            None => return Err(invalid()),
        },
        Token::ParenthesisBlock => {
            return input.parse_nested_block(|input| parse_argument(cx, input));
        }
        Token::Function(name) if cx.anchors.anchor && name.eq_ignore_ascii_case("anchor") => {
            return super::anchor::parse_in_calc(cx, input);
        }
        Token::Function(name)
            if cx.anchors.anchor_size && name.eq_ignore_ascii_case("anchor-size") =>
        {
            return super::anchor::parse_size_in_calc(cx, input);
        }
        Token::Function(name) => {
            let function = Function::from_name(&name)?;
            return parse(cx, input, function);
        }
        Token::Ident(ident)
            if let Some(channel) = cx.channels.iter().find(|c| ident.eq_ignore_ascii_case(c)) =>
        {
            Leaf::ColorComponent(channel)
        }
        Token::Ident(ident) => Leaf::Number(match ident.to_ascii_lowercase().as_str() {
            "e" => std::f32::consts::E,
            "pi" => std::f32::consts::PI,
            "infinity" => f32::INFINITY,
            "-infinity" => f32::NEG_INFINITY,
            "nan" => f32::NAN,
            _ => return Err(invalid()),
        }),
        _ => return Err(invalid()),
    }))
}
