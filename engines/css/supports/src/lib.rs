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

/// A parsed `<supports-condition>` (Stylo `SupportsCondition`), evaluated with a
/// [`SupportsContext`] and serialized as Stylo serializes it (declarations, selectors and
/// unknown syntax as written).
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    Not(Box<Condition>),
    Parenthesized(Box<Condition>),
    And(Vec<Condition>),
    Or(Vec<Condition>),
    /// `property: value [!important]`, as written inside the parentheses.
    Declaration(String),
    /// The argument of `selector()`, as written.
    Selector(String),
    /// The name of `at-rule(@name)`.
    AtRule(String),
    /// The keyword of `named-feature()`, lowercase.
    NamedFeature(String),
    /// `<general-enclosed>`, as written: always false.
    FutureSyntax(String),
}

impl Condition {
    /// `@supports <condition>`: the whole text as a condition (no bare declaration).
    pub fn parse(text: &str) -> Option<Condition> {
        Parser::new(text).parse_entirely(condition).ok()
    }

    /// A condition, or failing that a bare declaration (`CSS.supports(conditionText)`).
    pub fn parse_condition_or_declaration(text: &str) -> Option<Condition> {
        Parser::new(text)
            .parse_entirely(condition_or_declaration)
            .ok()
    }

    /// Whether the condition holds (Stylo `SupportsCondition::eval`).
    pub fn eval(&self, cx: &impl SupportsContext) -> bool {
        match self {
            Condition::Not(c) => !c.eval(cx),
            Condition::Parenthesized(c) => c.eval(cx),
            Condition::And(all) => all.iter().all(|c| c.eval(cx)),
            Condition::Or(any) => any.iter().any(|c| c.eval(cx)),
            Condition::Declaration(text) => declaration(text, cx),
            Condition::Selector(text) => cx.selector(text),
            Condition::AtRule(name) => AT_RULES.iter().any(|r| name.eq_ignore_ascii_case(r)),
            // The Servo build supports no named feature.
            Condition::NamedFeature(_) | Condition::FutureSyntax(_) => false,
        }
    }

    /// Serialized as Stylo serializes a `SupportsCondition`.
    pub fn to_css(&self) -> String {
        let join = |all: &[Condition], sep: &str| {
            all.iter()
                .map(Condition::to_css)
                .collect::<Vec<_>>()
                .join(sep)
        };
        match self {
            Condition::Not(c) => format!("not {}", c.to_css()),
            Condition::Parenthesized(c) => format!("({})", c.to_css()),
            Condition::And(all) => join(all, " and "),
            Condition::Or(any) => join(any, " or "),
            Condition::Declaration(text) | Condition::FutureSyntax(text) => text.clone(),
            Condition::Selector(text) => format!("selector({text})"),
            Condition::AtRule(name) => {
                let mut out = String::from("at-rule(@");
                let _ = cssparser::serialize_identifier(name, &mut out);
                out.push(')');
                out
            }
            Condition::NamedFeature(name) => format!("named-feature({name})"),
        }
    }
}

/// `CSS.supports(conditionText)`: a `<supports-condition>` or a bare declaration.
pub fn supports(condition: &str, cx: &impl SupportsContext) -> bool {
    Condition::parse_condition_or_declaration(condition).is_some_and(|c| c.eval(cx))
}

/// A condition, or failing that a declaration (Stylo `parse_condition_or_declaration`).
fn condition_or_declaration(input: &mut Parser<'_>) -> Result<Condition, Error> {
    if let Ok(result) = input.try_parse(condition) {
        return Ok(result);
    }
    let start = input.position();
    input.expect_ident()?;
    input.expect_colon()?;
    input.expect_no_error_token()?;
    Ok(Condition::Declaration(input.slice_from(start).to_owned()))
}

/// `not <in-parens>`, or `<in-parens>` joined by one of `and` / `or`.
fn condition(input: &mut Parser<'_>) -> Result<Condition, Error> {
    if input.try_parse(|p| p.expect_ident_matching("not")).is_ok() {
        return Ok(Condition::Not(Box::new(in_parens(input)?)));
    }
    let first = in_parens(input)?;
    let and = match input.next() {
        Err(_) => return Ok(first),
        Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("and") => true,
        Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("or") => false,
        Ok(_) => return Err(input.new_error_for_next_token()),
    };
    let keyword = if and { "and" } else { "or" };
    let mut all = vec![first];
    loop {
        all.push(in_parens(input)?);
        if input
            .try_parse(|p| p.expect_ident_matching(keyword))
            .is_err()
        {
            return Ok(if and {
                Condition::And(all)
            } else {
                Condition::Or(all)
            });
        }
    }
}

/// `( <condition or declaration> )`, a supports function, or anything else in parentheses
/// or a function (`<general-enclosed>`).
fn in_parens(input: &mut Parser<'_>) -> Result<Condition, Error> {
    input.skip_whitespace();
    let start = input.position();
    match input.next()?.clone() {
        Token::ParenthesisBlock => {
            let nested = input.try_parse(|p| p.parse_nested_block(condition_or_declaration));
            if let Ok(inner) = nested {
                return Ok(Condition::Parenthesized(Box::new(inner)));
            }
        }
        Token::Function(name) => {
            let nested = input.try_parse(|p| p.parse_nested_block(|p| function(&name, p)));
            if let Ok(result) = nested {
                return Ok(result);
            }
        }
        _ => return Err(input.new_error_for_next_token()),
    }
    input.parse_nested_block(|p| p.expect_no_error_token().map_err(Into::into))?;
    Ok(Condition::FutureSyntax(input.slice_from(start).to_owned()))
}

/// `selector()`, `at-rule()` and `named-feature()` (`font-format()` and `font-tech()` are
/// behind a preference that is off, so they are `<general-enclosed>`).
fn function(name: &str, input: &mut Parser<'_>) -> Result<Condition, Error> {
    if name.eq_ignore_ascii_case("selector") {
        let start = input.position();
        input.expect_no_error_token()?;
        return Ok(Condition::Selector(input.slice_from(start).to_owned()));
    }
    if name.eq_ignore_ascii_case("at-rule") {
        return match input.next()? {
            Token::AtKeyword(keyword) => Ok(Condition::AtRule(keyword.to_string())),
            _ => Err(input.new_error_for_next_token()),
        };
    }
    if name.eq_ignore_ascii_case("named-feature") {
        let feature = input.expect_ident()?.clone();
        return [
            "anchor-position-follows-transforms",
            "single-axis-scroll-container",
        ]
        .into_iter()
        .find(|f| feature.eq_ignore_ascii_case(f))
        .map(|f| Condition::NamedFeature(f.to_owned()))
        .ok_or_else(|| input.new_error_for_next_token());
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
