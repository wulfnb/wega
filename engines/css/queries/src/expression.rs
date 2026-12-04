//! Feature expressions: `(width)`, `(min-width: 100px)`, `(width >= 100px)` and
//! `(100px < width <= 200px)`.
//!
//! Ported from Stylo `queries/feature_expression.rs` (`QueryFeatureExpression`, `Operator`,
//! `LegacyRange`, `QueryFeatureExpressionKind`; MPL-2.0). Style-range queries
//! (`QueryStyleRange`) belong to `style()`, which Wega's preferences disable.
use cssparser::{Parser, Token};

use crate::features::{Feature, FeatureType};
use crate::value::FeatureValue;
use crate::{Context, ParseResult, error};

/// A comparison in range syntax (Stylo `feature_expression::Operator`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeOperator {
    /// `=`
    Equal,
    /// `>`
    GreaterThan,
    /// `>=`
    GreaterThanEqual,
    /// `<`
    LessThan,
    /// `<=`
    LessThanEqual,
}

impl RangeOperator {
    /// The operator as written in CSS.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::LessThan => "<",
            Self::LessThanEqual => "<=",
            Self::GreaterThan => ">",
            Self::GreaterThanEqual => ">=",
        }
    }

    /// Whether `self` may be followed by `right` in `value op name op value`.
    fn is_compatible_with(self, right: Self) -> bool {
        match self {
            Self::Equal => false,
            Self::GreaterThan | Self::GreaterThanEqual => {
                matches!(right, Self::GreaterThan | Self::GreaterThanEqual)
            }
            Self::LessThan | Self::LessThanEqual => {
                matches!(right, Self::LessThan | Self::LessThanEqual)
            }
        }
    }

    /// `=`, `<`, `<=`, `>` or `>=`, with no whitespace (but possibly a comment) before `=`.
    fn parse<'i>(input: &mut Parser<'i>) -> ParseResult<Self> {
        let operator = match *input.next()? {
            Token::Delim('=') => return Ok(Self::Equal),
            Token::Delim('>') => Self::GreaterThan,
            Token::Delim('<') => Self::LessThan,
            _ => return error(input),
        };
        let equal = input
            .try_parse(|i| match i.next_including_whitespace() {
                Ok(Token::Delim('=')) => Ok(()),
                _ => Err(()),
            })
            .is_ok();
        Ok(match (operator, equal) {
            (Self::GreaterThan, true) => Self::GreaterThanEqual,
            (Self::LessThan, true) => Self::LessThanEqual,
            (operator, _) => operator,
        })
    }
}

/// A `min-` or `max-` prefix (Stylo `LegacyRange`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyRange {
    /// `min-`: at least the value.
    Min,
    /// `max-`: at most the value.
    Max,
}

/// What a feature expression compares (Stylo `QueryFeatureExpressionKind`).
#[derive(Clone, Debug, PartialEq)]
pub enum ExpressionKind {
    /// Just the feature name: `(color)`.
    Empty,
    /// `(name: value)`.
    Single(FeatureValue),
    /// `(min-name: value)` or `(max-name: value)`.
    LegacyRange(LegacyRange, FeatureValue),
    /// Range syntax: `value op name`, `name op value` or `value op name op value`.
    Range {
        /// The value and operator left of the name.
        left: Option<(RangeOperator, FeatureValue)>,
        /// The operator and value right of the name.
        right: Option<(RangeOperator, FeatureValue)>,
    },
}

/// A feature expression, with its parentheses (Stylo `QueryFeatureExpression`).
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureExpression {
    /// The feature.
    pub feature: &'static Feature,
    /// What it is compared with.
    pub kind: ExpressionKind,
}

impl FeatureExpression {
    /// The expression as Stylo serializes it.
    pub fn to_css(&self) -> String {
        let mut out = String::from("(");
        match &self.kind {
            ExpressionKind::Empty => self.write_name(&mut out),
            ExpressionKind::Single(value) | ExpressionKind::LegacyRange(_, value) => {
                self.write_name(&mut out);
                out.push_str(": ");
                out.push_str(&value.to_css());
            }
            ExpressionKind::Range { left, right } => {
                if let Some((op, value)) = left {
                    out.push_str(&value.to_css());
                    out.push(' ');
                    out.push_str(op.as_str());
                    out.push(' ');
                }
                self.write_name(&mut out);
                if let Some((op, value)) = right {
                    out.push(' ');
                    out.push_str(op.as_str());
                    out.push(' ');
                    out.push_str(&value.to_css());
                }
            }
        }
        out.push(')');
        out
    }

    fn write_name(&self, out: &mut String) {
        if self.feature.webkit_prefix {
            out.push_str("-webkit-");
        }
        match self.kind {
            ExpressionKind::LegacyRange(LegacyRange::Min, _) => out.push_str("min-"),
            ExpressionKind::LegacyRange(LegacyRange::Max, _) => out.push_str("max-"),
            _ => {}
        }
        out.push_str(self.feature.name);
    }

    /// Parses a feature name with its prefixes (Stylo `parse_feature_name`); consumes one
    /// token even on failure.
    fn parse_feature_name<'i>(
        input: &mut Parser<'i>,
        ty: FeatureType,
    ) -> ParseResult<(&'static Feature, Option<LegacyRange>)> {
        let ident = input.expect_ident()?.clone();
        let mut name: &str = &ident;
        let mut webkit = false;
        if strip_prefix_ignore_case(&mut name, "-webkit-") {
            webkit = true;
        }
        let range = if strip_prefix_ignore_case(&mut name, "min-") {
            Some(LegacyRange::Min)
        } else if strip_prefix_ignore_case(&mut name, "max-") {
            Some(LegacyRange::Max)
        } else {
            None
        };
        let Some(feature) = ty.find(&name.to_ascii_lowercase()) else {
            return error(input);
        };
        if (feature.webkit_prefix && !webkit) || (range.is_some() && !feature.allows_ranges) {
            return error(input);
        }
        Ok((feature, range))
    }

    /// `(value op name)` or `(value op name op value)` (Stylo `parse_multi_range_syntax`).
    fn parse_multi_range<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: FeatureType,
    ) -> ParseResult<Self> {
        let start = input.state();
        // Find the feature name first, to know how to parse the values.
        let feature = loop {
            if let Ok((feature, range)) = Self::parse_feature_name(input, ty) {
                if range.is_some() {
                    return error(input);
                }
                break feature;
            }
            if input.is_exhausted() {
                return error(input);
            }
        };
        input.reset(&start);
        let left_value = FeatureValue::parse(cx, input, feature.value)?;
        let left_op = RangeOperator::parse(input)?;
        Self::parse_feature_name(input, ty)?;
        let right = match input.try_parse(RangeOperator::parse).ok() {
            Some(op) => {
                if !left_op.is_compatible_with(op) {
                    return error(input);
                }
                Some((op, FeatureValue::parse(cx, input, feature.value)?))
            }
            None => None,
        };
        let kind = ExpressionKind::Range {
            left: Some((left_op, left_value)),
            right,
        };
        Ok(Self { feature, kind })
    }

    /// Parses the inside of a parenthesis block (Stylo `parse_in_parenthesis_block`).
    pub(crate) fn parse_in_parenthesis_block<'i>(
        cx: &Context,
        input: &mut Parser<'i>,
        ty: FeatureType,
    ) -> ParseResult<Self> {
        let (feature, range) = match input.try_parse(|i| Self::parse_feature_name(i, ty)) {
            Ok(found) => found,
            Err(e) => {
                if let Ok(expression) = Self::parse_multi_range(cx, input, ty) {
                    return Ok(expression);
                }
                return Err(e);
            }
        };
        let operator = input.try_parse(|i| {
            if i.try_parse(|i| i.expect_colon()).is_ok() {
                return Ok(None);
            }
            RangeOperator::parse(i).map(Some)
        });
        let Ok(operator) = operator else {
            // `(name)`; a `min-`/`max-` name needs a value.
            if range.is_some() {
                return error(input);
            }
            let kind = ExpressionKind::Empty;
            return Ok(Self { feature, kind });
        };
        let value = FeatureValue::parse(cx, input, feature.value)?;
        let kind = match (range, operator) {
            (Some(_), Some(_)) => return error(input),
            (Some(range), None) => ExpressionKind::LegacyRange(range, value),
            (None, Some(op)) => {
                if !feature.allows_ranges {
                    return error(input);
                }
                ExpressionKind::Range {
                    left: None,
                    right: Some((op, value)),
                }
            }
            (None, None) => ExpressionKind::Single(value),
        };
        Ok(Self { feature, kind })
    }
}

/// Removes `prefix` (ASCII case-insensitively) from the start of `name`.
fn strip_prefix_ignore_case(name: &mut &str, prefix: &str) -> bool {
    match name.get(..prefix.len()) {
        Some(head) if head.eq_ignore_ascii_case(prefix) => {
            *name = &name[prefix.len()..];
            true
        }
        _ => false,
    }
}
