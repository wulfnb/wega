//! Qualified names, type selectors and attribute selectors for [`crate::serialize`].
//!
//! Ported from the `selectors` crate 0.41.0 (`src/parser.rs`: `parse_qualified_name`,
//! `parse_type_selector`, `parse_attribute_selector`, `ToCss for Component` and
//! `AttrSelectorWithOptionalNamespace`) and Stylo 0.22.0 (`AtomString` serialization), both
//! MPL-2.0.
use crate::parser::{default_namespace, prefixed_namespace};
use crate::serialize::{Component, Kind, PResult, identifier, invalid, state::AFTER_PSEUDO};
use cssparser::{BasicParseErrorKind, ParseError, ParseErrorKind, Parser, Token};
use std::fmt::Write;

/// `ToCss for AtomString`: a quoted CSS string.
fn string(value: &str) -> String {
    let mut out = String::from('"');
    let _ = cssparser::CssStringWriter::new(&mut out).write_str(value);
    out.push('"');
    out
}

#[allow(clippy::enum_variant_names)] // The `selectors` crate's names.
enum QNamePrefix {
    ImplicitNoNamespace,
    ImplicitAnyNamespace,
    ImplicitDefaultNamespace,
    ExplicitNoNamespace,
    ExplicitAnyNamespace,
    /// The prefix as written, and its namespace URL.
    ExplicitNamespace(String, String),
}

/// `parse_qualified_name`: `None` when not a qualified name; a `None` local name is `*`.
fn parse_qualified_name(
    input: &mut Parser<'_>,
    in_attr_selector: bool,
) -> PResult<Option<(QNamePrefix, Option<String>)>> {
    let implicit = |local: Option<String>| {
        let prefix = match default_namespace() {
            Some(_) => QNamePrefix::ImplicitDefaultNamespace,
            None => QNamePrefix::ImplicitAnyNamespace,
        };
        Ok(Some((prefix, local)))
    };
    let explicit = |input: &mut Parser<'_>, prefix| match input.next_including_whitespace() {
        Ok(Token::Delim('*')) if !in_attr_selector => Ok(Some((prefix, None))),
        Ok(Token::Ident(local)) => Ok(Some((prefix, Some(local.to_string())))),
        Ok(_) => invalid(),
        Err(e) => Err(e.into()),
    };
    let start = input.state();
    match input.next_including_whitespace() {
        Ok(Token::Ident(value)) => {
            let value = value.to_string();
            let after_ident = input.state();
            if let Ok(Token::Delim('|')) = input.next_including_whitespace() {
                let url = prefixed_namespace(&value).ok_or_else(ParseError::unexpected_token)?;
                return explicit(input, QNamePrefix::ExplicitNamespace(value, url));
            }
            input.reset(&after_ident);
            if in_attr_selector {
                Ok(Some((QNamePrefix::ImplicitNoNamespace, Some(value))))
            } else {
                implicit(Some(value))
            }
        }
        Ok(Token::Delim('*')) => {
            let after_star = input.state();
            match input.next_including_whitespace() {
                Ok(Token::Delim('|')) => explicit(input, QNamePrefix::ExplicitAnyNamespace),
                _ if !in_attr_selector => {
                    input.reset(&after_star);
                    implicit(None)
                }
                Err(e) => Err(e.into()),
                Ok(_) => invalid(),
            }
        }
        Ok(Token::Delim('|')) => explicit(input, QNamePrefix::ExplicitNoNamespace),
        Ok(_) => {
            input.reset(&start);
            Ok(None)
        }
        Err(e) => {
            input.reset(&start);
            Err(e.into())
        }
    }
}

/// `parse_type_selector`: whether a type or universal selector was parsed.
pub(crate) fn parse_type_selector(
    input: &mut Parser<'_>,
    state: u16,
    components: &mut Vec<Component>,
) -> PResult<bool> {
    let (prefix, local) = match parse_qualified_name(input, false) {
        Err(ParseError {
            kind: ParseErrorKind::Basic(BasicParseErrorKind::EndOfInput),
        })
        | Ok(None) => return Ok(false),
        Ok(Some(name)) => name,
        Err(e) => return Err(e),
    };
    if state & AFTER_PSEUDO != 0 {
        return invalid();
    }
    let namespace = |kind, text: String| Component::Simple(kind, text);
    match prefix {
        QNamePrefix::ImplicitAnyNamespace => {}
        QNamePrefix::ImplicitDefaultNamespace => {
            components.push(namespace(Kind::DefaultNamespace, String::new()))
        }
        QNamePrefix::ExplicitNamespace(prefix, url) => {
            components.push(if default_namespace().as_ref() == Some(&url) {
                namespace(Kind::DefaultNamespace, String::new())
            } else {
                namespace(Kind::ExplicitNamespace, identifier(&prefix) + "|")
            })
        }
        QNamePrefix::ExplicitNoNamespace => {
            components.push(namespace(Kind::ExplicitNamespace, "|".into()))
        }
        QNamePrefix::ExplicitAnyNamespace => {
            if default_namespace().is_some() {
                components.push(namespace(Kind::ExplicitNamespace, "*|".into()))
            }
        }
        QNamePrefix::ImplicitNoNamespace => unreachable!(),
    }
    components.push(match local {
        Some(name) => Component::Simple(Kind::Other, identifier(&name)),
        None => Component::Simple(Kind::Universal, "*".into()),
    });
    Ok(true)
}

/// `parse_attribute_selector`, inside the brackets.
pub(crate) fn parse_attribute_selector(input: &mut Parser<'_>) -> PResult<String> {
    input.skip_whitespace();
    let (prefix, local) = match parse_qualified_name(input, true)? {
        Some((prefix, Some(local))) => (prefix, local),
        _ => return invalid(),
    };
    let mut out = String::from("[");
    match prefix {
        QNamePrefix::ExplicitNamespace(prefix, _) => {
            out += &identifier(&prefix);
            out.push('|');
        }
        QNamePrefix::ExplicitAnyNamespace => out.push_str("*|"),
        _ => {}
    }
    out += &identifier(&local);
    let operator = match input.next() {
        Err(_) => return Ok(out + "]"),
        Ok(Token::Delim('=')) => "=",
        Ok(Token::IncludeMatch) => "~=",
        Ok(Token::DashMatch) => "|=",
        Ok(Token::PrefixMatch) => "^=",
        Ok(Token::SubstringMatch) => "*=",
        Ok(Token::SuffixMatch) => "$=",
        Ok(_) => return invalid(),
    };
    out.push_str(operator);
    out += &string(&input.expect_ident_or_string()?.clone());
    match input.next() {
        Err(_) => {}
        Ok(Token::Ident(flag)) if flag.eq_ignore_ascii_case("i") => out.push_str(" i"),
        Ok(Token::Ident(flag)) if flag.eq_ignore_ascii_case("s") => out.push_str(" s"),
        Ok(_) => return invalid(),
    }
    Ok(out + "]")
}
