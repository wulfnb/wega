//! `@property`: the `syntax`, `inherits` and `initial-value` descriptors, the rule's
//! validity, and its serialization.
//!
//! Ported from Stylo `properties_and_values/rule.rs` (`parse_property_block`,
//! `PropertyRegistration::validate_initial_value`, `Inherits`, `PropertyRuleName`),
//! `properties_and_values/syntax/{mod,data_type,ascii}.rs` (the syntax string),
//! `properties/property_descriptors.toml` with the generated `Descriptors` of
//! `properties/properties.mako.rs`, and `custom_properties.rs` (`VariableValue::parse`, the
//! initial value's text) (MPL-2.0). The initial value is checked against the syntax by
//! [`crate::property_value`].
//!
//! The rule is dropped when `syntax` or `inherits` is missing (or invalid), or when the
//! initial value is missing for a syntax other than `*`, is a CSS-wide keyword, or does not
//! match the syntax with computationally independent values.
use crate::font_face::{Outcome, PResult, Unported, invalid};
use crate::property_value::{self, Check};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Delimiter, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, Token,
};

/// A data type name of a syntax component (Stylo `DataType`).
pub(crate) const DATA_TYPES: &[&str] = &[
    "length",
    "number",
    "percentage",
    "length-percentage",
    "color",
    "image",
    "url",
    "integer",
    "angle",
    "time",
    "resolution",
    "transform-function",
    "custom-ident",
    "transform-list",
    "string",
];

/// A syntax component's name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Name {
    /// One of [`DATA_TYPES`].
    DataType(&'static str),
    /// A `<custom-ident>`, unescaped.
    Ident(String),
}

/// A syntax component's multiplier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Multiplier {
    /// `+`: space-separated.
    Space,
    /// `#`: comma-separated.
    Comma,
}

/// A syntax component (Stylo `Component`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Component {
    pub name: Name,
    pub multiplier: Option<Multiplier>,
}

/// A `<custom-ident>`: not a CSS-wide keyword or `default` (Stylo `CustomIdent::is_valid`).
pub(crate) fn is_custom_ident(ident: &str) -> bool {
    !is_css_wide_keyword(ident) && !ident.eq_ignore_ascii_case("default")
}

/// Stylo `CSSWideKeyword::from_ident` (`revert-rule` is behind a pref that is on).
pub(crate) fn is_css_wide_keyword(ident: &str) -> bool {
    [
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "revert-rule",
    ]
    .iter()
    .any(|k| ident.eq_ignore_ascii_case(k))
}

/// Parse a syntax string: `None` if invalid, no components for the universal syntax (Stylo
/// `Descriptor::from_str`).
pub(crate) fn syntax(css: &str) -> Option<Vec<Component>> {
    let input = css.trim_ascii();
    if input.is_empty() {
        return None;
    }
    if input == "*" {
        return Some(Vec::new());
    }
    let bytes = input.as_bytes();
    let mut position = 0;
    let skip_whitespace = |position: &mut usize| {
        while bytes.get(*position).is_some_and(u8::is_ascii_whitespace) {
            *position += 1;
        }
    };
    let mut components = Vec::new();
    loop {
        skip_whitespace(&mut position);
        let name = match bytes.get(position)? {
            b'<' => {
                let start = position + 1;
                let end = start + input[start..].find('>')?;
                position = end + 1;
                let ty = DATA_TYPES.iter().find(|t| **t == &input[start..end])?;
                Name::DataType(ty)
            }
            _ => {
                let mut parser = Parser::new(&input[position..]);
                let ident = parser.expect_ident().ok()?.to_string();
                if !is_custom_ident(&ident) {
                    return None;
                }
                position += parser.position().byte_index();
                Name::Ident(ident)
            }
        };
        let multiplier = match (&name, bytes.get(position)) {
            (Name::DataType("transform-list"), _) => None,
            (_, Some(b'+')) => Some(Multiplier::Space),
            (_, Some(b'#')) => Some(Multiplier::Comma),
            _ => None,
        };
        if multiplier.is_some() {
            position += 1;
        }
        components.push(Component { name, multiplier });
        skip_whitespace(&mut position);
        match bytes.get(position) {
            None => return Some(components),
            Some(b'|') => position += 1,
            Some(_) => return None,
        }
    }
}

/// An `initial-value`: its text (Stylo `VariableValue::css`) and what checking it found.
struct InitialValue {
    css: String,
    unported: bool,
}

/// Walk a declaration value as Stylo `parse_declaration_value_block` does: bad tokens and
/// unbalanced closing tokens are invalid; unclosed blocks or comments (which Stylo closes in
/// the text) and substitution functions (whose references Stylo records) are not ported.
fn walk<'i>(input: &mut Parser<'i>, unported: &mut bool) -> PResult<()> {
    loop {
        let start = input.position();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return Ok(());
        };
        let nested = match token {
            Token::Comment(_) => {
                *unported |= !input.slice_from(start).ends_with("*/");
                false
            }
            Token::BadUrl(_)
            | Token::BadString(_)
            | Token::CloseParenthesis
            | Token::CloseSquareBracket
            | Token::CloseCurlyBracket => return invalid(),
            Token::Function(name) => {
                *unported |= ["var", "env", "attr"]
                    .iter()
                    .any(|f| name.eq_ignore_ascii_case(f));
                true
            }
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => true,
            _ => false,
        };
        if nested {
            let mut end = None;
            input.parse_nested_block(|p| {
                walk(p, unported)?;
                end = Some(p.position());
                Ok(())
            })?;
            *unported |= end == Some(input.position());
        }
    }
}

/// Stylo `InitialValue::parse`.
fn initial_value(input: &mut Parser<'_>) -> PResult<InitialValue> {
    input.skip_whitespace();
    let start = input.position();
    let mut unported = false;
    input.parse_until_before(Delimiter::Bang | Delimiter::Semicolon, |p| {
        walk(p, &mut unported)
    })?;
    let css = input.slice_from(start).trim_ascii().to_owned();
    Ok(InitialValue { css, unported })
}

/// A `@property` rule's descriptors, serialized.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyRule {
    /// The property name with its `--` prefix, serialized.
    pub name: String,
    pub syntax: String,
    pub inherits: String,
    pub initial_value: Option<String>,
}

impl PropertyRule {
    /// `cssText` (Stylo `PropertyRegistration::to_css`).
    pub fn to_css(&self) -> String {
        let mut out = format!(
            "@property {} {{ syntax: {}; inherits: {}; ",
            self.name, self.syntax, self.inherits
        );
        if let Some(value) = &self.initial_value {
            out.push_str(&format!("initial-value: {value}; "));
        }
        out.push('}');
        out
    }
}

#[derive(Default)]
struct Descriptors {
    syntax: Option<(String, Vec<Component>)>,
    inherits: Option<String>,
    initial_value: Option<InitialValue>,
}

impl<'i> AtRuleParser<'i> for Descriptors {
    type Prelude = ();
    type AtRule = ();
    type Error = Unported;
}

impl<'i> QualifiedRuleParser<'i> for Descriptors {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = Unported;
}

impl<'i> DeclarationParser<'i> for Descriptors {
    type Declaration = ();
    type Error = Unported;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> PResult<()> {
        if name.eq_ignore_ascii_case("syntax") {
            input
                .parse_entirely(|p| {
                    let text = p.expect_string()?.clone();
                    let components = syntax(&text).ok_or_else(ParseError::unexpected_token)?;
                    let mut serialized = String::new();
                    let _ = cssparser::serialize_string(&text, &mut serialized);
                    Ok((serialized, components))
                })
                .map(|s| self.syntax = Some(s))
        } else if name.eq_ignore_ascii_case("inherits") {
            input
                .parse_entirely(|p| {
                    let ident = p.expect_ident()?;
                    ["true", "false"]
                        .iter()
                        .find(|k| ident.eq_ignore_ascii_case(k))
                        .map(|k| (*k).to_owned())
                        .ok_or_else(ParseError::unexpected_token)
                })
                .map(|s| self.inherits = Some(s))
        } else if name.eq_ignore_ascii_case("initial-value") {
            input
                .parse_entirely(initial_value)
                .map(|v| self.initial_value = Some(v))
        } else {
            invalid()
        }
    }
}

impl<'i> RuleBodyItemParser<'i, (), Unported> for Descriptors {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

/// `@property` prelude: a custom property name, serialized with its `--`.
pub(crate) fn name(input: &mut Parser<'_>) -> PResult<String> {
    let ident = input.expect_ident()?;
    match ident.strip_prefix("--") {
        Some(name) if !name.is_empty() => {
            let mut out = String::from("--");
            let _ = cssparser::serialize_name(name, &mut out);
            Ok(out)
        }
        _ => invalid(),
    }
}

/// The block of a `@property` rule (Stylo `parse_property_block`).
pub(crate) fn parse(name: String, input: &mut Parser<'_>) -> Outcome<PropertyRule> {
    let mut parser = Descriptors::default();
    let mut body = RuleBodyParser::new(input, &mut parser);
    while body.next().is_some() {}
    let (Some((syntax, components)), Some(inherits)) = (parser.syntax, parser.inherits) else {
        return Outcome::Invalid;
    };
    let initial = parser.initial_value;
    let check = match &initial {
        None if components.is_empty() => Check::Valid,
        None => Check::Invalid,
        Some(value) if value.unported => Check::Unported,
        Some(value) => property_value::check(&value.css, &components),
    };
    match check {
        Check::Valid => Outcome::Rule(PropertyRule {
            name,
            syntax,
            inherits,
            initial_value: initial.map(|v| v.css),
        }),
        Check::Invalid => Outcome::Invalid,
        Check::Unported => Outcome::Unported,
    }
}
