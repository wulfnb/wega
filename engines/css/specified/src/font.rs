//! Font and text metrics values.
//!
//! Ported from Stylo `values/specified/{font,text}.rs` (MPL-2.0).
use super::{Specified, length_percentage, single_token};
use cssparser::{ToCss, Token};

/// `line-height`: `normal`, a non-negative number (kept unitless, so `0` stays `0`), or a
/// non-negative length-percentage.
pub fn line_height(value: &str) -> Specified {
    match single_token(value) {
        Some(Token::Number { value, .. }) if value.is_finite() => {
            Specified::Parsed((value >= 0.0).then(|| value.to_css_string()))
        }
        _ => length_percentage(value, &["normal"], false, true),
    }
}

/// `font-weight`: a number from 1 to 1000, or `normal`, `bold`, `bolder`, `lighter`.
pub fn font_weight(value: &str) -> Specified {
    match single_token(value) {
        Some(Token::Number { value, .. }) if value.is_finite() => Specified::Parsed(
            (1.0..=1000.0)
                .contains(&value)
                .then(|| value.to_css_string()),
        ),
        Some(Token::Ident(ident)) => match ["normal", "bold", "bolder", "lighter"]
            .iter()
            .find(|k| ident.eq_ignore_ascii_case(k))
        {
            Some(k) => Specified::Parsed(Some((*k).to_owned())),
            None => Specified::Unported,
        },
        _ => Specified::Unported,
    }
}

/// `font-size`: a non-negative length-percentage, an absolute size keyword, `smaller` or
/// `larger` (Stylo `FontSize`).
pub fn font_size(value: &str) -> Specified {
    const KEYWORDS: &[&str] = &[
        "xx-small",
        "x-small",
        "small",
        "medium",
        "large",
        "x-large",
        "xx-large",
        "xxx-large",
        "smaller",
        "larger",
    ];
    match single_token(value) {
        Some(Token::Ident(i)) => Specified::Parsed(
            KEYWORDS
                .iter()
                .find(|k| i.eq_ignore_ascii_case(k))
                .map(|k| (*k).to_owned()),
        ),
        _ => length_percentage(value, &[], false, true),
    }
}

/// `font-style`: `normal`, `italic` or `oblique [<angle>]?` (-90deg to 90deg). An exact
/// `0deg` angle serializes as `normal`, the default 14deg as plain `oblique`.
pub fn font_style(value: &str) -> Specified {
    let mut parser = cssparser::Parser::new(value);
    let Ok(word) = parser.expect_ident().map(|i| i.to_ascii_lowercase()) else {
        return Specified::Parsed(None);
    };
    match word.as_str() {
        "normal" | "italic" if parser.is_exhausted() => return Specified::Parsed(Some(word)),
        "oblique" => {}
        _ => return Specified::Parsed(None),
    }
    if parser.is_exhausted() {
        return Specified::Parsed(Some("oblique".into()));
    }
    let (value, unit) = match parser.next().cloned() {
        Ok(Token::Dimension { value, unit, .. }) => (value, unit.to_ascii_lowercase()),
        Ok(Token::Function(_)) => return Specified::Unported,
        _ => return Specified::Parsed(None),
    };
    let degrees = match unit.as_str() {
        "deg" => value,
        "grad" => value * 0.9,
        "rad" => value.to_degrees(),
        "turn" => value * 360.0,
        _ => return Specified::Parsed(None),
    };
    if !parser.is_exhausted() || !(-90.0..=90.0).contains(&degrees) {
        return Specified::Parsed(None);
    }
    Specified::Parsed(Some(match (value, unit.as_str()) {
        (0.0, "deg") => "normal".into(),
        (14.0, "deg") => "oblique".into(),
        _ => format!("oblique {}{unit}", value.to_css_string()),
    }))
}

/// `font-width`: a non-negative percentage or a width keyword (Stylo `FontWidth`).
pub fn font_width(value: &str) -> Specified {
    const KEYWORDS: &[&str] = &[
        "normal",
        "condensed",
        "ultra-condensed",
        "extra-condensed",
        "semi-condensed",
        "semi-expanded",
        "expanded",
        "extra-expanded",
        "ultra-expanded",
    ];
    match single_token(value) {
        Some(Token::Ident(i)) => Specified::Parsed(
            KEYWORDS
                .iter()
                .find(|k| i.eq_ignore_ascii_case(k))
                .map(|k| (*k).to_owned()),
        ),
        Some(Token::Percentage { unit_value, .. }) if unit_value.is_finite() => Specified::Parsed(
            (unit_value >= 0.0).then(|| format!("{}%", (unit_value * 100.0).to_css_string())),
        ),
        Some(Token::Function(_)) => Specified::Unported,
        _ => Specified::Parsed(None),
    }
}

/// `font-family`: a comma-separated list of quoted names, generic families, or names made of
/// identifiers, serialized as Stylo does (`SingleFontFamily`, `FamilyName`).
pub fn font_family(value: &str) -> Specified {
    const GENERICS: &[(&str, &str)] = &[
        ("serif", "serif"),
        ("sans-serif", "sans-serif"),
        ("monospace", "monospace"),
        ("-moz-fixed", "monospace"),
        ("cursive", "cursive"),
        ("fantasy", "fantasy"),
        ("system-ui", "system-ui"),
    ];
    let quote = |name: &str| {
        let mut out = String::new();
        cssparser::serialize_string(name, &mut out).ok()?;
        Some(out)
    };
    let mut parser = cssparser::Parser::new(value);
    let families = parser.parse_entirely(|p| {
        p.parse_comma_separated(|p| {
            let fail = cssparser::ParseError::<()>::unexpected_token;
            if let Ok(s) = p.try_parse(|p| p.expect_string_cloned()) {
                return quote(&s).ok_or_else(fail);
            }
            if let Ok(generic) = p.try_parse(|p| {
                let ident = p.expect_ident()?.clone();
                GENERICS
                    .iter()
                    .find(|(k, _)| ident.eq_ignore_ascii_case(k))
                    .map(|(_, css)| (*css).to_owned())
                    .ok_or_else(fail)
            }) {
                return Ok(generic);
            }
            let first = p.expect_ident()?.to_string();
            let reserved = ["inherit", "initial", "unset", "revert", "default"]
                .iter()
                .any(|k| first.eq_ignore_ascii_case(k));
            let mut words = vec![first];
            if reserved {
                words.push(p.expect_ident()?.to_string());
            }
            while let Ok(ident) = p.try_parse(|p| p.expect_ident_cloned()) {
                words.push(ident.to_string());
            }
            if words.iter().any(|w| w.contains(' ')) {
                return quote(&words.join(" ")).ok_or_else(fail);
            }
            let mut out = Vec::new();
            for word in &words {
                let mut ident = String::new();
                cssparser::serialize_identifier(word, &mut ident).map_err(|_| fail())?;
                out.push(ident);
            }
            Ok(out.join(" "))
        })
    });
    Specified::Parsed(families.ok().map(|f| f.join(", ")))
}

/// `font-feature-settings` (`integers`) or `font-variation-settings`: `normal` or a comma
/// list of a four-character `<string>` tag and a value (Stylo `FontSettings`). A feature
/// value is a non-negative `<integer>`, `on` or `off`, and the default `1` is omitted.
pub fn font_settings(value: &str, integers: bool) -> Specified {
    let mut parser = cssparser::Parser::new(value);
    if parser
        .try_parse(|p| p.expect_ident_matching("normal"))
        .is_ok()
    {
        return Specified::Parsed(parser.is_exhausted().then(|| "normal".into()));
    }
    let mut unported = false;
    let items = parser.parse_comma_separated(|p| {
        let tag = p.expect_string()?.to_string();
        if tag.len() != 4 || tag.bytes().any(|c| !(b' '..=b'~').contains(&c)) {
            return Err(p.new_error_for_next_token::<()>());
        }
        let mut out = String::new();
        cssparser::serialize_string(&tag, &mut out)
            .map_err(|_| p.new_error_for_next_token::<()>())?;
        let value = match p.next().cloned() {
            Ok(Token::Number {
                int_value: Some(i), ..
            }) if integers && i >= 0 => Some(i.to_string()),
            Ok(Token::Number { value, .. }) if !integers => Some(value.to_css_string()),
            Ok(Token::Ident(word)) if integers && word.eq_ignore_ascii_case("on") => None,
            Ok(Token::Ident(word)) if integers && word.eq_ignore_ascii_case("off") => {
                Some("0".into())
            }
            Ok(Token::Function(_)) => {
                unported = true;
                return Err(p.new_error_for_next_token::<()>());
            }
            Err(_) if integers => None,
            _ => return Err(p.new_error_for_next_token::<()>()),
        };
        if let Some(value) = value.filter(|v| v != "1" || !integers) {
            out.push(' ');
            out.push_str(&value);
        }
        Ok(out)
    });
    match items {
        _ if unported => Specified::Unported,
        Ok(items) => Specified::Parsed(Some(items.join(", "))),
        Err(_) => Specified::Parsed(None),
    }
}

/// `font-language-override`: `normal` or a 1–4 character ASCII `<string>`, serialized with
/// trailing spaces dropped (Stylo `FontLanguageOverride`).
pub fn font_language_override(value: &str) -> Specified {
    let mut parser = cssparser::Parser::new(value);
    let tag = match parser.next().cloned() {
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("normal") => "normal".to_owned(),
        Ok(Token::QuotedString(s)) if !s.is_empty() && s.len() <= 4 && s.is_ascii() => {
            let mut out = String::new();
            if cssparser::serialize_string(s.trim_end(), &mut out).is_err() {
                return Specified::Parsed(None);
            }
            out
        }
        _ => return Specified::Parsed(None),
    };
    Specified::Parsed(parser.is_exhausted().then_some(tag))
}

/// `math-depth`: `auto-add`, an `<integer>` or `add(<integer>)` (Stylo `MathDepth`).
pub fn math_depth(value: &str) -> Specified {
    let mut parser = cssparser::Parser::new(value);
    let parsed = match parser.next().cloned() {
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("auto-add") => Some("auto-add".to_owned()),
        Ok(Token::Number {
            int_value: Some(n), ..
        }) => Some(n.to_string()),
        Ok(Token::Function(name)) if name.eq_ignore_ascii_case("add") => {
            let inner = parser.parse_nested_block(|p| {
                let token = p.next()?.clone();
                p.expect_exhausted()?;
                Ok::<_, cssparser::ParseError<()>>(token)
            });
            match inner {
                Ok(Token::Number {
                    int_value: Some(n), ..
                }) => Some(format!("add({n})")),
                Ok(Token::Function(_)) => return Specified::Unported,
                _ => None,
            }
        }
        Ok(Token::Function(_)) => return Specified::Unported,
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}
