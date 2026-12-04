//! Media and container conditions: `not`, `and`, `or`, parentheses and
//! `<general-enclosed>`.
//!
//! Ported from Stylo `queries/condition.rs` (`QueryCondition`, `OperationParser`,
//! `try_parse_block`, `consume_any_value`; MPL-2.0). With Wega's preferences `style()` and
//! `-moz-pref()` never parse (style queries are disabled and author sheets are not chrome),
//! and custom media (`(--foo)`) is disabled, so all three are `<general-enclosed>`.
use cssparser::{Parser, Token};

use crate::expression::FeatureExpression;
use crate::features::FeatureType;
use crate::{Context, ParseResult, error};

/// A binary `and` or `or` operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    /// `and`
    And,
    /// `or`
    Or,
}

impl Operator {
    fn as_str(self) -> &'static str {
        match self {
            Operator::And => "and",
            Operator::Or => "or",
        }
    }
}

/// A media or container condition (Stylo `QueryCondition`).
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// A feature expression, which includes its parentheses.
    Feature(FeatureExpression),
    /// `not <in-parens>`.
    Not(Box<Condition>),
    /// Two or more conditions joined by one operator.
    Operation(Vec<Condition>, Operator),
    /// A condition in parentheses.
    InParens(Box<Condition>),
    /// `<general-enclosed>`: a function or parenthesis block that is not a known condition,
    /// kept as written (it evaluates to unknown).
    GeneralEnclosed(String),
}

impl Condition {
    /// The condition as Stylo serializes it.
    pub fn to_css(&self) -> String {
        match self {
            Condition::Feature(feature) => feature.to_css(),
            Condition::Not(inner) => format!("not {}", inner.to_css()),
            Condition::InParens(inner) => format!("({})", inner.to_css()),
            Condition::Operation(list, op) => {
                let parts: Vec<String> = list.iter().map(Condition::to_css).collect();
                parts.join(&format!(" {} ", op.as_str()))
            }
            Condition::GeneralEnclosed(text) => text.clone(),
        }
    }

    /// `<media-condition>` (or `<media-condition-without-or>` when `!allow_or`); Stylo
    /// `OperationParser::parse_internal`.
    pub(crate) fn parse<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: FeatureType,
        allow_or: bool,
    ) -> ParseResult<Self> {
        if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
            let inner = Self::parse_in_parens(cx, input, ty)?;
            return Ok(Condition::Not(Box::new(inner)));
        }
        let first = Self::parse_in_parens(cx, input, ty)?;
        let Ok(operator) = input.try_parse(parse_operator) else {
            return Ok(first);
        };
        if !allow_or && operator == Operator::Or {
            return error(input);
        }
        let mut conditions = vec![first, Self::parse_in_parens(cx, input, ty)?];
        loop {
            if input
                .try_parse(|i| i.expect_ident_matching(operator.as_str()))
                .is_err()
            {
                return Ok(Condition::Operation(conditions, operator));
            }
            conditions.push(Self::parse_in_parens(cx, input, ty)?);
        }
    }

    /// `<media-in-parens>`: a condition or feature in parentheses, or `<general-enclosed>`.
    fn parse_in_parens<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: FeatureType,
    ) -> ParseResult<Self> {
        input.skip_whitespace();
        let start = input.position();
        match *input.next()? {
            Token::ParenthesisBlock => {
                let nested = input.try_parse(|i| {
                    i.parse_nested_block(|i| Self::parse_in_parenthesis_block(cx, i, ty))
                });
                if let Ok(nested) = nested {
                    return Ok(nested);
                }
            }
            // `style()` and `-moz-pref()` are disabled, so every function is
            // `<general-enclosed>`.
            Token::Function(_) => {}
            _ => return error(input),
        }
        input.parse_nested_block(|i| i.expect_no_error_token().map_err(Into::into))?;
        Ok(Condition::GeneralEnclosed(
            input.slice_from(start).to_owned(),
        ))
    }

    /// The inside of a parenthesis block: a feature, else a nested condition.
    fn parse_in_parenthesis_block<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: FeatureType,
    ) -> ParseResult<Self> {
        let feature_error =
            match input.try_parse(|i| FeatureExpression::parse_in_parenthesis_block(cx, i, ty)) {
                Ok(expression) => return Ok(Condition::Feature(expression)),
                Err(e) => e,
            };
        if let Ok(inner) = Self::parse(cx, input, ty, true) {
            return Ok(Condition::InParens(Box::new(inner)));
        }
        Err(feature_error)
    }
}

/// `and` or `or`, any ASCII case.
fn parse_operator<'i>(input: &mut Parser<'i>) -> ParseResult<Operator> {
    let ident = input.expect_ident()?;
    if ident.eq_ignore_ascii_case("and") {
        Ok(Operator::And)
    } else if ident.eq_ignore_ascii_case("or") {
        Ok(Operator::Or)
    } else {
        error(input)
    }
}
