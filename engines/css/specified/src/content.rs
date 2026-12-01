//! Generated content values: quotes, counters and list markers.
//!
//! Ported from Stylo `values/specified/list.rs` (`Quotes`, `ListStyleType`),
//! `values/{specified,generics}/counters.rs` (`CounterPair`) and `counter_style/`
//! (`CounterStyle`, the predefined names) (MPL-2.0).
use super::{Specified, custom_ident};
use cssparser::{Parser, Token};

/// `quotes`: `auto`, `none` or pairs of opening and closing `<string>`s.
pub fn quotes(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    if let Ok(word) = parser.try_parse(|p| p.expect_ident().cloned()) {
        let word = word.to_ascii_lowercase();
        let ok = matches!(word.as_str(), "auto" | "none") && parser.is_exhausted();
        return Specified::Parsed(ok.then_some(word));
    }
    let mut strings = Vec::new();
    while !parser.is_exhausted() {
        let Ok(Token::QuotedString(s)) = parser.next().cloned() else {
            return Specified::Parsed(None);
        };
        let mut out = String::new();
        if cssparser::serialize_string(&s, &mut out).is_err() {
            return Specified::Parsed(None);
        }
        strings.push(out);
    }
    let ok = !strings.is_empty() && strings.len() % 2 == 0;
    Specified::Parsed(ok.then(|| strings.join(" ")))
}

/// `counter-increment` (default `1`), `counter-reset` (`reset`, default `0`, also
/// `reversed(<name>)`) or `counter-set` (default `0`): `none` or names each with an optional
/// `<integer>`, serialized with the value written out.
pub fn counters(value: &str, default: i32, reset: bool) -> Specified {
    let mut parser = Parser::new(value);
    if parser
        .try_parse(|p| p.expect_ident_matching("none"))
        .is_ok()
    {
        return Specified::Parsed(parser.is_exhausted().then(|| "none".into()));
    }
    let mut out = Vec::new();
    while !parser.is_exhausted() {
        let name = match parser.next().cloned() {
            Ok(Token::Ident(i)) => custom_ident(&i, &["none"]).map(|n| (n, false)),
            Ok(Token::Function(f)) if reset && f.eq_ignore_ascii_case("reversed") => parser
                .parse_nested_block(|p| {
                    let name = p.expect_ident()?.clone();
                    p.expect_exhausted()?;
                    Ok::<_, cssparser::ParseError<()>>(name)
                })
                .ok()
                .and_then(|n| custom_ident(&n, &["none"]))
                .map(|n| (n, true)),
            _ => None,
        };
        let Some((name, reversed)) = name else {
            return Specified::Parsed(None);
        };
        let state = parser.state();
        let number = match parser.next().cloned() {
            Ok(Token::Number {
                int_value: Some(n), ..
            }) => Some(n.max(i32::MIN + 1)),
            // The next counter of a `counter-reset`.
            Ok(Token::Function(f)) if f.eq_ignore_ascii_case("reversed") => {
                parser.reset(&state);
                None
            }
            Ok(Token::Function(_)) => return Specified::Unported,
            _ => {
                parser.reset(&state);
                None
            }
        };
        out.push(match (reversed, number) {
            (true, None) => format!("reversed({name})"),
            (true, Some(n)) => format!("reversed({name}) {n}"),
            (false, n) => format!("{name} {}", n.unwrap_or(default)),
        });
    }
    Specified::Parsed((!out.is_empty()).then(|| out.join(" ")))
}

/// Counter style names Stylo predefines, matched in any ASCII case and serialized lowercase.
const PREDEFINED: &[&str] = &[
    "decimal",
    "decimal-leading-zero",
    "arabic-indic",
    "armenian",
    "upper-armenian",
    "lower-armenian",
    "bengali",
    "cambodian",
    "khmer",
    "cjk-decimal",
    "devanagari",
    "georgian",
    "gujarati",
    "gurmukhi",
    "hebrew",
    "kannada",
    "lao",
    "malayalam",
    "mongolian",
    "myanmar",
    "oriya",
    "persian",
    "lower-roman",
    "upper-roman",
    "tamil",
    "telugu",
    "thai",
    "tibetan",
    "lower-alpha",
    "lower-latin",
    "upper-alpha",
    "upper-latin",
    "cjk-earthly-branch",
    "cjk-heavenly-stem",
    "lower-greek",
    "hiragana",
    "hiragana-iroha",
    "katakana",
    "katakana-iroha",
    "disc",
    "circle",
    "square",
    "disclosure-open",
    "disclosure-closed",
    "japanese-informal",
    "japanese-formal",
    "korean-hangul-formal",
    "korean-hanja-informal",
    "korean-hanja-formal",
    "simp-chinese-informal",
    "simp-chinese-formal",
    "trad-chinese-informal",
    "trad-chinese-formal",
    "cjk-ideographic",
    "ethiopic-numeric",
];

/// `list-style-type`: `none`, a counter style name or a `<string>`; `symbols()` is
/// [`Specified::Unported`].
pub fn list_style_type(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    let parsed = match parser.next().cloned() {
        Ok(Token::QuotedString(s)) => {
            let mut out = String::new();
            cssparser::serialize_string(&s, &mut out).ok().map(|_| out)
        }
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("none") => Some("none".into()),
        Ok(Token::Ident(i)) => match PREDEFINED.iter().find(|n| i.eq_ignore_ascii_case(n)) {
            Some(name) => Some((*name).to_owned()),
            None => custom_ident(&i, &["none"]),
        },
        Ok(Token::Function(_)) => return Specified::Unported,
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}
