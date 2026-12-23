//! The shared result type and token helpers of Wega's CSSOM value parsers
//! (`wega-css-specified`, `wega-css-calc`, `wega-css-color` and the crates built on them).
//!
//! A parser returns [`Specified`]: a serialized value, invalid, or not ported yet (so a
//! caller can fall back to another engine for the grammar parts not covered).
#![forbid(unsafe_code)]
use cssparser::Parser;

/// Math functions, whose results may be lengths (Stylo `MathFunction`).
pub const MATH_FUNCTIONS: &[&str] = &[
    "calc",
    "-webkit-calc",
    "min",
    "max",
    "clamp",
    "round",
    "mod",
    "rem",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "pow",
    "sqrt",
    "hypot",
    "log",
    "exp",
    "abs",
    "sign",
    "progress",
    "sibling-count",
    "sibling-index",
];

/// The result of parsing one specified value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Specified {
    /// Parsed: the serialized specified value, or `None` if invalid.
    Parsed(Option<String>),
    /// Valid syntax this module does not handle yet (math functions and the like).
    Unported,
}

impl From<Option<String>> for Specified {
    fn from(value: Option<String>) -> Self {
        Specified::Parsed(value)
    }
}

/// A single token of `value`, or `None` if there are more (or none).
pub fn single_token(value: &str) -> Option<cssparser::Token<'_>> {
    let mut parser = Parser::new(value);
    let token = parser.next().ok()?.clone();
    parser.is_exhausted().then_some(token)
}

/// `text` without surrounding whitespace, keeping a space that a trailing backslash escapes.
pub fn trim(text: &str) -> &str {
    let text = text.trim_start();
    let end = text.trim_end();
    let backslashes = end.len() - end.trim_end_matches('\\').len();
    match text[end.len()..].chars().next() {
        Some(c) if backslashes % 2 == 1 => &text[..end.len() + c.len_utf8()],
        _ => end,
    }
}

/// The top-level components of `value` (a function or block is one component), trimmed,
/// or `None` on a tokenizer error.
pub fn components(value: &str) -> Option<Vec<String>> {
    let mut parser = Parser::new(value);
    let mut parts = Vec::new();
    while !parser.is_exhausted() {
        let start = parser.position();
        let block = matches!(
            parser.next().ok()?,
            cssparser::Token::Function(_)
                | cssparser::Token::ParenthesisBlock
                | cssparser::Token::SquareBracketBlock
                | cssparser::Token::CurlyBracketBlock
        );
        if block {
            // Consume the whole block so the part is the complete function.
            parser
                .parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                })
                .ok()?;
        }
        parts.push(trim(parser.slice_from(start)).to_owned());
    }
    Some(parts)
}

/// The idents of `value` as written, or `None` if it holds anything else.
pub fn idents_raw(value: &str) -> Option<Vec<String>> {
    let mut parser = Parser::new(value);
    let mut out = Vec::new();
    while !parser.is_exhausted() {
        out.push(parser.expect_ident().ok()?.to_string());
    }
    Some(out)
}

/// The idents of `value`, lowercased, or `None` if it holds anything else.
pub fn idents(value: &str) -> Option<Vec<String>> {
    let mut parser = Parser::new(value);
    let mut out = Vec::new();
    while !parser.is_exhausted() {
        out.push(parser.expect_ident().ok()?.to_ascii_lowercase());
    }
    Some(out)
}

/// A `<custom-ident>` serialized as an identifier, or `None` for a CSS-wide keyword, `default`,
/// or one of `excluding` (any ASCII case), as Stylo's `CustomIdent::from_ident`.
pub fn custom_ident(ident: &str, excluding: &[&str]) -> Option<String> {
    const RESERVED: &[&str] = &[
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "default",
    ];
    if RESERVED
        .iter()
        .chain(excluding)
        .any(|k| ident.eq_ignore_ascii_case(k))
    {
        return None;
    }
    let mut out = String::new();
    cssparser::serialize_identifier(ident, &mut out).ok()?;
    Some(out)
}

/// A comma-separated list when `is_list` (each item parsed by `item`), else one item.
pub fn list(is_list: bool, value: &str, item: impl Fn(&str) -> Specified) -> Specified {
    if !is_list {
        return item(value);
    }
    let mut items = Vec::new();
    let mut parser = Parser::new(value);
    let parsed: Result<Vec<String>, cssparser::ParseError<()>> =
        parser.parse_comma_separated(|p| {
            let start = p.position();
            while p.next().is_ok() {}
            Ok(p.slice_from(start).trim().to_owned())
        });
    let Ok(parts) = parsed else {
        return Specified::Parsed(None);
    };
    for part in parts {
        match item(&part) {
            Specified::Parsed(Some(v)) => items.push(v),
            other => return other,
        }
    }
    Specified::Parsed(Some(items.join(", ")))
}

/// One or two values (Stylo `Size2D`), the second written only when it differs.
pub fn pair(value: &str, item: impl Fn(&str) -> Specified) -> Specified {
    let Some(parts) = components(value) else {
        return Specified::Unported;
    };
    let parsed: Vec<Specified> = parts.iter().map(|p| item(p)).collect();
    match parsed.as_slice() {
        [Specified::Parsed(Some(a))] => Specified::Parsed(Some(a.clone())),
        [Specified::Parsed(Some(a)), Specified::Parsed(Some(b))] => {
            Specified::Parsed(Some(if a == b {
                a.clone()
            } else {
                format!("{a} {b}")
            }))
        }
        [_, _] | [_] if parsed.iter().any(|p| matches!(p, Specified::Parsed(None))) => {
            Specified::Parsed(None)
        }
        _ => Specified::Unported,
    }
}
