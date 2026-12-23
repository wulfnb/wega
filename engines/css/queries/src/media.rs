//! Media queries and media query lists.
//!
//! Ported from Stylo `media_queries/media_query.rs` (`MediaQuery`, `Qualifier`,
//! `MediaType`, `MediaQueryType`) and `media_queries/media_list.rs` (`MediaList::parse`;
//! MPL-2.0).
use cssparser::{Delimiter, Parser, Token};

use crate::condition::Condition;
use crate::features::FeatureType;
use crate::{Context, ParseResult, Unported, error};

/// `only` or `not` before a media type (Stylo `Qualifier`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qualifier {
    /// `only`: hides the query from legacy user agents.
    Only,
    /// `not`: negates the query.
    Not,
}

/// The media type of a query (Stylo `MediaQueryType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaType {
    /// `all`, or no media type.
    All,
    /// Any other media type, in ASCII lowercase (unknown types never match).
    Concrete(String),
}

impl MediaType {
    /// Stylo `MediaQueryType::parse`: the keywords `not`, `or`, `and`, `only` and `layer` are
    /// not media types.
    fn parse(ident: &str) -> Option<Self> {
        if ident.eq_ignore_ascii_case("all") {
            return Some(MediaType::All);
        }
        if ["not", "or", "and", "only", "layer"]
            .iter()
            .any(|k| ident.eq_ignore_ascii_case(k))
        {
            return None;
        }
        Some(MediaType::Concrete(ident.to_ascii_lowercase()))
    }
}

/// A media query (Stylo `MediaQuery`).
#[derive(Clone, Debug, PartialEq)]
pub struct MediaQuery {
    /// The `only` or `not` qualifier.
    pub qualifier: Option<Qualifier>,
    /// The media type.
    pub media_type: MediaType,
    /// The condition; it has no top-level `or` when there is a media type.
    pub condition: Option<Condition>,
}

impl MediaQuery {
    /// `not all`, which replaces a query that fails to parse.
    pub fn never_matching() -> Self {
        MediaQuery {
            qualifier: Some(Qualifier::Not),
            media_type: MediaType::All,
            condition: None,
        }
    }

    /// The query as Stylo serializes it.
    pub fn to_css(&self) -> String {
        let mut out = String::new();
        match self.qualifier {
            Some(Qualifier::Only) => out.push_str("only "),
            Some(Qualifier::Not) => out.push_str("not "),
            None => {}
        }
        match &self.media_type {
            // `all` is written only when needed: `(min-width: 40px)`, not
            // `all and (min-width: 40px)`.
            MediaType::All => {
                if self.qualifier.is_some() || self.condition.is_none() {
                    out.push_str("all");
                }
            }
            MediaType::Concrete(name) => {
                let _ = cssparser::serialize_identifier(name, &mut out);
            }
        }
        let Some(condition) = &self.condition else {
            return out;
        };
        if self.media_type != MediaType::All || self.qualifier.is_some() {
            out.push_str(" and ");
        }
        out.push_str(&condition.to_css());
        out
    }

    /// Stylo `MediaQuery::parse`.
    fn parse<'i>(cx: &Context, input: &mut Parser<'i>) -> ParseResult<Self> {
        let (qualifier, explicit_type) = input
            .try_parse(|i| -> Result<_, ()> {
                let qualifier = i.try_parse(parse_qualifier).ok();
                let ident = i.expect_ident().map_err(|_| ())?;
                let media_type = MediaType::parse(ident).ok_or(())?;
                Ok((qualifier, Some(media_type)))
            })
            .unwrap_or_default();
        let condition = if explicit_type.is_none() {
            Some(Condition::parse(cx, input, FeatureType::Media, true)?)
        } else if input.try_parse(|i| i.expect_ident_matching("and")).is_ok() {
            Some(Condition::parse(cx, input, FeatureType::Media, false)?)
        } else {
            None
        };
        Ok(MediaQuery {
            qualifier,
            media_type: explicit_type.unwrap_or(MediaType::All),
            condition,
        })
    }
}

fn parse_qualifier<'i>(input: &mut Parser<'i>) -> ParseResult<Qualifier> {
    let ident = input.expect_ident()?;
    if ident.eq_ignore_ascii_case("only") {
        Ok(Qualifier::Only)
    } else if ident.eq_ignore_ascii_case("not") {
        Ok(Qualifier::Not)
    } else {
        error(input)
    }
}

/// A media query list (Stylo `MediaList`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaList {
    /// The queries; an invalid query is [`MediaQuery::never_matching`].
    pub media_queries: Vec<MediaQuery>,
}

impl MediaList {
    /// Parses a media query list (Stylo `MediaList::parse`): never fails, but
    /// [`Unported`] when a feature value uses a math function `wega-css-calc` does not port.
    pub fn parse(text: &str) -> Result<Self, Unported> {
        let mut input = Parser::new(text);
        let cx = Context::default();
        let list = Self::parse_from(&cx, &mut input);
        cx.finish(list)
    }

    fn parse_from(cx: &Context, input: &mut Parser) -> Self {
        let mut media_queries = Vec::new();
        if input.is_exhausted() {
            return MediaList { media_queries };
        }
        loop {
            let query = input
                .parse_until_before(Delimiter::Comma, |i| MediaQuery::parse(cx, i))
                .unwrap_or_else(|_| MediaQuery::never_matching());
            media_queries.push(query);
            match input.next() {
                Ok(Token::Comma) => {}
                _ => break,
            }
        }
        MediaList { media_queries }
    }

    /// Whether the list has no queries (it then matches everything).
    pub fn is_empty(&self) -> bool {
        self.media_queries.is_empty()
    }

    /// The list as Stylo serializes it: the queries joined by `, `.
    pub fn to_css(&self) -> String {
        let parts: Vec<String> = self.media_queries.iter().map(MediaQuery::to_css).collect();
        parts.join(", ")
    }
}
