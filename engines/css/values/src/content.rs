//! Generated content: `content` and `quotes`.
//!
//! Reference (concepts, not code): Stylo `values/generics/counters.rs` (`Content`) and
//! `values/specified/list.rs` (`Quotes`).
use cssparser::{Parser, Token};

/// One item of a `content` list.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentItem {
    Text(String),
    OpenQuote,
    CloseQuote,
    /// `no-open-quote`: changes the quote depth only.
    NoOpenQuote,
    /// `no-close-quote`: changes the quote depth only.
    NoCloseQuote,
}

/// `content`. On `::before` and `::after`, `normal` computes to `none`: no box.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Content {
    #[default]
    Normal,
    None,
    Items(Vec<ContentItem>),
}

impl Content {
    /// Parse a value whose `attr()` and `var()` are already substituted. `None` for syntax
    /// errors, and for `counter()`, `counters()` and images, which are not generated yet:
    /// the stylesheet then reports the declaration instead of dropping it silently.
    pub fn parse(value: &str) -> Option<Self> {
        let mut parser = Parser::new(value);
        let mut items = Vec::new();
        while !parser.is_exhausted() {
            let item = match parser.next().ok()? {
                Token::QuotedString(text) => ContentItem::Text(text.to_string()),
                Token::Ident(word) => match word.to_ascii_lowercase().as_str() {
                    word @ ("normal" | "none") => {
                        let keyword = if word == "none" {
                            Self::None
                        } else {
                            Self::Normal
                        };
                        return (items.is_empty() && parser.is_exhausted()).then_some(keyword);
                    }
                    "open-quote" => ContentItem::OpenQuote,
                    "close-quote" => ContentItem::CloseQuote,
                    "no-open-quote" => ContentItem::NoOpenQuote,
                    "no-close-quote" => ContentItem::NoCloseQuote,
                    _ => return None,
                },
                // Alternative text for assistive technology (CSS Content 3 §2.1).
                Token::Delim('/') if !items.is_empty() => {
                    let mut strings = 0;
                    while !parser.is_exhausted() {
                        let Token::QuotedString(_) = parser.next().ok()? else {
                            return None;
                        };
                        strings += 1;
                    }
                    return (strings > 0).then_some(Self::Items(items));
                }
                _ => return None,
            };
            items.push(item);
        }
        (!items.is_empty()).then_some(Self::Items(items))
    }
}

/// `quotes`. Inherited.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Quotes {
    /// Typographic quotes. The content language is not considered yet.
    #[default]
    Auto,
    None,
    /// `(open, close)` per nesting level; deeper levels repeat the last pair.
    Pairs(Vec<(String, String)>),
}

impl Quotes {
    pub fn parse(value: &str) -> Option<Self> {
        let mut parser = Parser::new(value);
        if let Ok(word) = parser.try_parse(|p| p.expect_ident().cloned()) {
            let quotes = match word.to_ascii_lowercase().as_str() {
                "auto" => Self::Auto,
                "none" => Self::None,
                _ => return None,
            };
            return parser.is_exhausted().then_some(quotes);
        }
        let mut pairs = Vec::new();
        while !parser.is_exhausted() {
            let open = parser.expect_string().ok()?.to_string();
            let close = parser.expect_string().ok()?.to_string();
            pairs.push((open, close));
        }
        (!pairs.is_empty()).then_some(Self::Pairs(pairs))
    }

    /// The `(open, close)` marks at a nesting `depth` counted from zero.
    pub fn at(&self, depth: usize) -> (&str, &str) {
        match self {
            Self::Auto if depth == 0 => ("\u{201c}", "\u{201d}"),
            Self::Auto => ("\u{2018}", "\u{2019}"),
            Self::None => ("", ""),
            Self::Pairs(pairs) => pairs
                .get(depth)
                .or(pairs.last())
                .map_or(("", ""), |(open, close)| (open, close)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_lists() {
        let text = |s: &str| ContentItem::Text(s.into());
        assert_eq!(Content::parse("none"), Some(Content::None));
        assert_eq!(Content::parse("NORMAL"), Some(Content::Normal));
        assert_eq!(Content::parse("''"), Some(Content::Items(vec![text("")])));
        assert_eq!(
            Content::parse(r#""\f101" 'b' open-quote"#),
            Some(Content::Items(vec![
                text("\u{f101}"),
                text("b"),
                ContentItem::OpenQuote
            ]))
        );
        assert_eq!(
            Content::parse("'x' / 'alt'"),
            Some(Content::Items(vec![text("x")]))
        );
        for invalid in [
            "",
            "none 'x'",
            "'x' none",
            "word",
            "'x' /",
            "/ 'x'",
            "counter(a)",
            "url(a.png)",
        ] {
            assert_eq!(Content::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn quote_pairs_repeat_the_last_level() {
        let quotes = Quotes::parse("'<' '>' '[' ']'").unwrap();
        assert_eq!(quotes.at(0), ("<", ">"));
        assert_eq!(quotes.at(5), ("[", "]"));
        assert_eq!(Quotes::parse("none").unwrap().at(0), ("", ""));
        assert_eq!(Quotes::parse("'<'"), None);
    }
}
