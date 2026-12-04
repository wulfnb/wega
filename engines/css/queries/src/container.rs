//! `@container` preludes: a comma-separated list of container conditions, each an optional
//! container name followed by an optional condition.
//!
//! Ported from Stylo `stylesheets/container_rule.rs` (`ContainerConditions`,
//! `ContainerCondition::parse`), `stylesheets/rule_parser.rs` (the `@container` prelude),
//! `ContainerName::parse_for_query` in `values/specified/box.rs` and
//! `CustomIdent::from_ident` in `values/mod.rs` (MPL-2.0).
use cssparser::Parser;

use crate::condition::Condition;
use crate::features::FeatureType;
use crate::{Context, ParseResult, Unported, error};

/// Names that are not `<custom-ident>`s (the CSS-wide keywords, with `revert-rule` enabled,
/// and `default`), plus those `@container` excludes.
const INVALID_NAMES: &[&str] = &[
    "initial",
    "inherit",
    "unset",
    "revert",
    "revert-layer",
    "revert-rule",
    "default",
    "none",
    "not",
    "or",
    "and",
];

/// One container condition (Stylo `ContainerCondition`).
#[derive(Clone, Debug, PartialEq)]
pub struct ContainerCondition {
    /// The container name, as written.
    pub name: Option<String>,
    /// The size query.
    pub condition: Option<Condition>,
}

impl ContainerCondition {
    /// The condition as Stylo serializes it: the name and condition separated by a space.
    pub fn to_css(&self) -> String {
        let mut out = String::new();
        if let Some(name) = &self.name {
            let _ = cssparser::serialize_identifier(name, &mut out);
        }
        if let Some(condition) = &self.condition {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&condition.to_css());
        }
        out
    }

    fn parse<'i>(cx: &Context, input: &mut Parser<'i>) -> ParseResult<Self> {
        let name = input
            .try_parse(|i| -> ParseResult<String> {
                let ident = i.expect_ident()?.clone();
                if INVALID_NAMES.iter().any(|k| ident.eq_ignore_ascii_case(k)) {
                    return error(i);
                }
                Ok(ident.to_string())
            })
            .ok();
        let condition = input
            .try_parse(|i| Condition::parse(cx, i, FeatureType::Container, true))
            .ok();
        if name.is_none() && condition.is_none() {
            return error(input);
        }
        Ok(ContainerCondition { name, condition })
    }
}

/// The conditions of an `@container` rule (Stylo `ContainerConditions`).
#[derive(Clone, Debug, PartialEq)]
pub struct ContainerConditions(pub Vec<ContainerCondition>);

impl ContainerConditions {
    /// Parses an `@container` prelude: `Ok(None)` when invalid, [`Unported`] when a feature
    /// value uses a math function `wega-css-calc` does not port.
    pub fn parse(text: &str) -> Result<Option<Self>, Unported> {
        let mut input = Parser::new(text);
        let cx = Context::default();
        let conditions = input
            .parse_comma_separated(|i| ContainerCondition::parse(&cx, i))
            .ok()
            .map(ContainerConditions);
        cx.finish(conditions)
    }

    /// The prelude as Stylo serializes it: the conditions joined by `, `.
    pub fn to_css(&self) -> String {
        let parts: Vec<String> = self.0.iter().map(ContainerCondition::to_css).collect();
        parts.join(", ")
    }
}
