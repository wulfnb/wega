//! Generated content values: `content`, quotes, counters and list markers.
//!
//! Ported from Stylo `values/specified/list.rs` (`Quotes`, `ListStyleType`),
//! `values/{specified,generics}/counters.rs` (`CounterPair`, `Content`) and `counter_style/`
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
            }) => Some(n.max(i32::MIN + 1).to_string()),
            Ok(Token::Function(f))
                if wega_css_syntax::MATH_FUNCTIONS
                    .iter()
                    .any(|m| f.eq_ignore_ascii_case(m)) =>
            {
                let start = state.position();
                let _ = parser.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                match wega_css_calc::math_function(
                    parser.slice_from(start),
                    wega_css_calc::CalcKind::Integer,
                ) {
                    Specified::Parsed(Some(css)) => Some(css),
                    other => return other,
                }
            }
            // The next counter of a `counter-reset`.
            Ok(Token::Function(f)) if f.eq_ignore_ascii_case("reversed") => {
                parser.reset(&state);
                None
            }
            Ok(Token::Function(_)) => return Specified::Parsed(None),
            _ => {
                parser.reset(&state);
                None
            }
        };
        out.push(match (reversed, number) {
            (true, None) => format!("reversed({name})"),
            (true, Some(n)) => format!("reversed({name}) {n}"),
            (false, n) => format!("{name} {}", n.unwrap_or_else(|| default.to_string())),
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

/// `list-style-type`: `none`, a counter style name, `symbols()` or a `<string>`.
pub fn list_style_type(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    let parsed = match parser.next().cloned() {
        Ok(Token::QuotedString(s)) => {
            let mut out = String::new();
            cssparser::serialize_string(&s, &mut out).ok().map(|_| out)
        }
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("none") => Some("none".into()),
        Ok(Token::Ident(i)) => counter_style_name(&i),
        Ok(Token::Function(f)) if f.eq_ignore_ascii_case("symbols") => symbols(&mut parser),
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}

/// A `<counter-style-name>`: predefined names lowercase, others as a `<custom-ident>`.
fn counter_style_name(ident: &str) -> Option<String> {
    match PREDEFINED.iter().find(|n| ident.eq_ignore_ascii_case(n)) {
        Some(name) => Some((*name).to_owned()),
        None => custom_ident(ident, &["none"]),
    }
}

/// The arguments of `symbols()` (the parser is just past its name) and the function,
/// serialized (Stylo `CounterStyle::Symbols`): an optional type (`symbolic`, the default,
/// omitted) and one or more strings, at least two for `alphabetic` and `numeric`.
fn symbols(p: &mut Parser<'_>) -> Option<String> {
    const TYPES: &[&str] = &["cyclic", "numeric", "alphabetic", "symbolic", "fixed"];
    p.parse_nested_block(|p| {
        let ty = p
            .try_parse(|p| {
                let i = p.expect_ident()?.clone();
                TYPES
                    .iter()
                    .find(|t| i.eq_ignore_ascii_case(t))
                    .copied()
                    .ok_or_else(|| p.new_error_for_next_token::<()>())
            })
            .unwrap_or("symbolic");
        let mut strings = Vec::new();
        while !p.is_exhausted() {
            let s = p.expect_string()?.clone();
            let mut out = String::new();
            cssparser::serialize_string(&s, &mut out).map_err(|_| p.new_error_for_next_token())?;
            strings.push(out);
        }
        if strings.is_empty() || (matches!(ty, "alphabetic" | "numeric") && strings.len() < 2) {
            return Err(p.new_error_for_next_token());
        }
        let mut out = String::from("symbols(");
        if ty != "symbolic" {
            out.push_str(ty);
            out.push(' ');
        }
        out.push_str(&strings.join(" "));
        out.push(')');
        Ok::<_, cssparser::ParseError<()>>(out)
    })
    .ok()
}

/// The arguments of `counter()` / `counters()`, serialized, or `Err(true)` when unported.
fn counter_function(p: &mut Parser<'_>, separator: bool) -> Result<String, bool> {
    let name = p.expect_ident().map_err(|_| false)?.clone();
    let mut out = custom_ident(&name, &[]).ok_or(false)?;
    if separator {
        p.expect_comma().map_err(|_| false)?;
        let string = p.expect_string().map_err(|_| false)?.clone();
        out.push_str(", ");
        cssparser::serialize_string(&string, &mut out).map_err(|_| false)?;
    }
    if p.try_parse(|p| p.expect_comma()).is_ok() {
        let style = match p.next().cloned() {
            Ok(Token::Ident(i)) => counter_style_name(&i).ok_or(false)?,
            Ok(Token::Function(f)) if f.eq_ignore_ascii_case("symbols") => {
                symbols(p).ok_or(false)?
            }
            _ => return Err(false),
        };
        if style != "decimal" {
            out.push_str(", ");
            out.push_str(&style);
        }
    }
    if !p.is_exhausted() {
        return Err(false);
    }
    Ok(out)
}

/// `content`: `normal`, `none`, or strings, images, counters and quote keywords, with
/// strings and counters as alternative text after a `/`. `image` parses an image (the
/// gradients live in a crate that builds on this one).
pub fn content(value: &str, image: impl Fn(&str) -> Specified) -> Specified {
    let mut parser = Parser::new(value);
    if let Ok(word) = parser.try_parse(|p| {
        let word = p.expect_ident()?.to_ascii_lowercase();
        match word.as_str() {
            "normal" | "none" => Ok(word),
            _ => Err(p.new_error_for_next_token::<()>()),
        }
    }) {
        return Specified::Parsed(parser.is_exhausted().then_some(word));
    }
    let mut items: Vec<String> = Vec::new();
    let mut alt_start = None;
    loop {
        let start = parser.position();
        let Ok(token) = parser.next().cloned() else {
            break;
        };
        let alt = alt_start.is_some();
        let item = match token {
            Token::QuotedString(s) => {
                let mut out = String::new();
                cssparser::serialize_string(&s, &mut out).ok().map(|_| out)
            }
            Token::UnquotedUrl(_) if !alt => match image(parser.slice_from(start)) {
                Specified::Parsed(parsed) => parsed,
                Specified::Unported => return Specified::Unported,
            },
            Token::Function(name) if !alt => {
                let name = name.to_ascii_lowercase();
                let nested = parser.parse_nested_block(|p| {
                    Ok::<_, cssparser::ParseError<()>>(match name.as_str() {
                        "counter" => counter_function(p, false).map(|a| format!("counter({a})")),
                        "counters" => counter_function(p, true).map(|a| format!("counters({a})")),
                        _ => {
                            while p.next().is_ok() {}
                            Err(true)
                        }
                    })
                });
                match nested {
                    Ok(Ok(item)) => Some(item),
                    Ok(Err(false)) | Err(_) => None,
                    // Any other function is an image (a `url()`, gradient, `image-set()`…).
                    Ok(Err(true)) => match image(parser.slice_from(start)) {
                        Specified::Parsed(parsed) => parsed,
                        Specified::Unported => return Specified::Unported,
                    },
                }
            }
            Token::Ident(word) if !alt => {
                let word = word.to_ascii_lowercase();
                matches!(
                    word.as_str(),
                    "open-quote" | "close-quote" | "no-open-quote" | "no-close-quote"
                )
                .then_some(word)
            }
            Token::Delim('/') if !alt && !items.is_empty() => {
                alt_start = Some(items.len());
                continue;
            }
            _ => None,
        };
        let Some(item) = item else {
            return Specified::Parsed(None);
        };
        items.push(item);
    }
    if items.is_empty() {
        return Specified::Parsed(None);
    }
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        if Some(i) == alt_start {
            out.push_str(" /");
        }
        if i != 0 {
            out.push(' ');
        }
        out.push_str(item);
    }
    Specified::Parsed(Some(out))
}
