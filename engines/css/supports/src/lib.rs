//! `<supports-condition>` evaluation for `CSS.supports(conditionText)`, as Stylo's Servo
//! build parses and evaluates it.
//!
//! Ported from Stylo `stylesheets/supports_rule.rs` (`SupportsCondition`, `Declaration`,
//! `RawSelector`, `AtRuleKeyword`, `NamedFeature`) and the at-rule names of
//! `stylesheets/rule_parser.rs` (`AtRuleType::from_name`) (MPL-2.0). Whether a declaration
//! or a selector is valid is the caller's [`SupportsContext`]; this crate owns the grammar.
#![forbid(unsafe_code)]
use cssparser::{Delimiter, ParseError, Parser, Token};

type Error = ParseError<()>;

/// What a supports condition asks the style engine.
pub trait SupportsContext {
    /// Whether `value` (without `!important`) is valid for `property`, which may be a
    /// custom property or an alias.
    fn declaration(&self, property: &str, value: &str) -> bool;
    /// Whether `selector` parses as one complex selector.
    fn selector(&self, selector: &str) -> bool;
}

/// At-rules the Servo build of Stylo parses, with Wega's preferences (`container` is on;
/// `custom-media`, `scope`, `starting-style`, `position-try`, `view-transition` and
/// `font-palette-values` are behind preferences that are off; `counter-style`, `page`,
/// `-moz-keyframes` and `-moz-document` are Gecko-only).
const AT_RULES: &[&str] = &[
    "font-face",
    "font-feature-values",
    "media",
    "container",
    "supports",
    "keyframes",
    "-webkit-keyframes",
    "property",
    "import",
    "namespace",
    "layer",
];

/// `CSS.supports(conditionText)`: a `<supports-condition>` or a bare declaration.
pub fn supports(condition: &str, cx: &impl SupportsContext) -> bool {
    Parser::new(condition)
        .parse_entirely(|p| condition_or_declaration(p, cx))
        .unwrap_or(false)
}

/// A condition, or failing that a declaration (Stylo `parse_condition_or_declaration`).
fn condition_or_declaration(
    input: &mut Parser<'_>,
    cx: &impl SupportsContext,
) -> Result<bool, Error> {
    if let Ok(result) = input.try_parse(|p| condition(p, cx)) {
        return Ok(result);
    }
    let start = input.position();
    input.expect_ident()?;
    input.expect_colon()?;
    input.expect_no_error_token()?;
    Ok(declaration(input.slice_from(start), cx))
}

/// `not <in-parens>`, or `<in-parens>` joined by one of `and` / `or`.
fn condition(input: &mut Parser<'_>, cx: &impl SupportsContext) -> Result<bool, Error> {
    if input.try_parse(|p| p.expect_ident_matching("not")).is_ok() {
        return Ok(!in_parens(input, cx)?);
    }
    let first = in_parens(input, cx)?;
    let and = match input.next() {
        Err(_) => return Ok(first),
        Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("and") => true,
        Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("or") => false,
        Ok(_) => return Err(input.new_error_for_next_token()),
    };
    let keyword = if and { "and" } else { "or" };
    let mut result = first;
    loop {
        let next = in_parens(input, cx)?;
        result = if and { result && next } else { result || next };
        if input
            .try_parse(|p| p.expect_ident_matching(keyword))
            .is_err()
        {
            return Ok(result);
        }
    }
}

/// `( <condition or declaration> )`, a supports function, or anything else in parentheses
/// or a function (`<general-enclosed>`, false).
fn in_parens(input: &mut Parser<'_>, cx: &impl SupportsContext) -> Result<bool, Error> {
    input.skip_whitespace();
    match input.next()?.clone() {
        Token::ParenthesisBlock => {
            let nested =
                input.try_parse(|p| p.parse_nested_block(|p| condition_or_declaration(p, cx)));
            if let Ok(result) = nested {
                return Ok(result);
            }
        }
        Token::Function(name) => {
            let nested = input.try_parse(|p| p.parse_nested_block(|p| function(&name, p, cx)));
            if let Ok(result) = nested {
                return Ok(result);
            }
        }
        _ => return Err(input.new_error_for_next_token()),
    }
    input.parse_nested_block(|p| p.expect_no_error_token().map_err(Into::into))?;
    Ok(false)
}

/// `selector()`, `at-rule()` and `named-feature()` (`font-format()` and `font-tech()` are
/// behind a preference that is off, so they are `<general-enclosed>`).
fn function(name: &str, input: &mut Parser<'_>, cx: &impl SupportsContext) -> Result<bool, Error> {
    if name.eq_ignore_ascii_case("selector") {
        let start = input.position();
        input.expect_no_error_token()?;
        return Ok(cx.selector(input.slice_from(start)));
    }
    if name.eq_ignore_ascii_case("at-rule") {
        let keyword = match input.next()? {
            Token::AtKeyword(keyword) => keyword.clone(),
            _ => return Err(input.new_error_for_next_token()),
        };
        return Ok(AT_RULES.iter().any(|r| keyword.eq_ignore_ascii_case(r)));
    }
    if name.eq_ignore_ascii_case("named-feature") {
        // Parsed, but no named feature is supported by the Servo build.
        let feature = input.expect_ident()?.clone();
        return if [
            "anchor-position-follows-transforms",
            "single-axis-scroll-container",
        ]
        .iter()
        .any(|f| feature.eq_ignore_ascii_case(f))
        {
            Ok(false)
        } else {
            Err(input.new_error_for_next_token())
        };
    }
    Err(input.new_error_for_next_token())
}

/// `property: value [!important]` (Stylo `Declaration::eval`).
fn declaration(text: &str, cx: &impl SupportsContext) -> bool {
    let mut input = Parser::new(text);
    input
        .parse_entirely(|p| {
            let property = p.expect_ident_cloned()?;
            p.expect_colon()?;
            let start = p.position();
            p.parse_until_before(Delimiter::Bang, |p| {
                while p.next().is_ok() {}
                Ok::<_, Error>(())
            })?;
            let value = p.slice_from(start).trim().to_owned();
            let _ = p.try_parse(|p| {
                p.expect_delim('!')?;
                p.expect_ident_matching("important")
            });
            Ok::<_, Error>((property, value))
        })
        .is_ok_and(|(property, value)| cx.declaration(&property, &value))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
