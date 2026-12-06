//! Media query lists and container conditions, parsed and serialized as Stylo 0.22's Servo
//! build does for `@media` and `@import` preludes, `MediaList.mediaText` and `@container`
//! preludes.
//!
//! Ported from Stylo (MPL-2.0): `media_queries/media_list.rs`, `media_queries/media_query.rs`,
//! `queries/condition.rs`, `queries/feature_expression.rs`, `queries/feature.rs`,
//! `queries/values.rs`, `servo/media_features.rs`, `stylesheets/container_rule.rs` and
//! `ContainerName` from `values/specified/box.rs`. Each module names its source.
//!
//! The preferences are those of Wega's Stylo: container queries are enabled, while style
//! queries (`style()`), custom media (`(--foo)`) and chrome-only features (`-moz-pref()`)
//! are not, so those parse as `<general-enclosed>` and keep their source text. Evaluation
//! lives in `wega-css-parser`; the AST here only carries what it would need.
#![forbid(unsafe_code)]

mod condition;
mod container;
mod expression;
mod features;
mod media;
mod value;

use std::cell::Cell;

pub use condition::{Condition, Operator};
pub use container::{ContainerCondition, ContainerConditions};
pub use expression::{ExpressionKind, FeatureExpression, LegacyRange, RangeOperator};
pub use features::{CONTAINER_FEATURES, Feature, FeatureType, MEDIA_FEATURES, ValueType};
pub use media::{MediaList, MediaQuery, MediaType, Qualifier};
pub use value::FeatureValue;
pub use wega_css_syntax::Specified;

/// A math function inside a feature value that `wega-css-calc` does not port yet (typed
/// arithmetic, `progress()`, tree-counting functions, ...): the caller should fall back to
/// Stylo for the whole list or prelude.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unported;

/// Parse state shared by the parsers: records that an unported math function was met, even
/// where the error that it caused was swallowed (as a `<general-enclosed>` term).
#[derive(Default)]
pub(crate) struct Context {
    unported: Cell<bool>,
}

impl Context {
    fn finish<T>(&self, value: T) -> Result<T, Unported> {
        if self.unported.get() {
            Err(Unported)
        } else {
            Ok(value)
        }
    }
}

pub(crate) type ParseError = cssparser::ParseError<()>;
pub(crate) type ParseResult<T> = Result<T, ParseError>;

/// A parse error (the position is not tracked: errors are never reported).
pub(crate) fn error<T>(_: &cssparser::Parser) -> ParseResult<T> {
    Err(ParseError::custom(()))
}

/// The serialization of a media query list (Stylo `MediaList::parse` then `to_css`): invalid
/// queries become `not all`, and an empty list serializes as the empty string. Never
/// `Parsed(None)`; [`Specified::Unported`] when a feature value uses a math function that is
/// not ported.
pub fn media_query_list(text: &str) -> Specified {
    match MediaList::parse(text) {
        Ok(list) => Specified::Parsed(Some(list.to_css())),
        Err(Unported) => Specified::Unported,
    }
}

/// The serialization of an `@container` prelude (Stylo `ContainerConditions`), or
/// `Parsed(None)` when the prelude is invalid; [`Specified::Unported`] when a feature value
/// uses a math function that is not ported.
pub fn container_condition(text: &str) -> Specified {
    match ContainerConditions::parse(text) {
        Ok(Some(conditions)) => Specified::Parsed(Some(conditions.to_css())),
        Ok(None) => Specified::Parsed(None),
        Err(Unported) => Specified::Unported,
    }
}

#[cfg(test)]
mod tests;
