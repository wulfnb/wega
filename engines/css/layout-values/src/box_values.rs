//! `display`, ported from Stylo `values/specified/box.rs` (MPL-2.0; `Display`,
//! `DisplayKeyword`, Servo build): outside, inside and list-item parts, serialized in
//! Stylo's canonical form (`block flex` is `flex`, `inline flow-root` is `inline-block`).
use super::idents;

/// Parse and serialize a `display` value, or `None` if invalid.
pub fn display(value: &str) -> Option<String> {
    #[derive(Clone, Copy, PartialEq)]
    enum Out {
        None,
        Inline,
        Block,
        TableCaption,
        InternalTable,
    }
    let words = idents(value).filter(|w| !w.is_empty())?;
    let full = |w: &str| -> Option<(Out, &'static str)> {
        Some(match w {
            "none" => (Out::None, "none"),
            "contents" => (Out::None, "contents"),
            "inline-block" => (Out::Inline, "flow-root"),
            "inline-table" => (Out::Inline, "table"),
            "-webkit-flex" => (Out::Block, "flex"),
            "inline-flex" | "-webkit-inline-flex" => (Out::Inline, "flex"),
            "inline-grid" => (Out::Inline, "grid"),
            "table-caption" => (Out::TableCaption, "flow"),
            "table-row-group" | "table-header-group" | "table-footer-group" | "table-column"
            | "table-column-group" | "table-row" | "table-cell" => {
                (Out::InternalTable, table_inside(w))
            }
            _ => return None,
        })
    };
    let (outside, inside, list_item) = match words.as_slice() {
        [w] if full(w).is_some() => {
            let (o, i) = full(w)?;
            (o, i, false)
        }
        _ => {
            let (mut outside, mut inside, mut list_item) = (None, None, false);
            for w in &words {
                match w.as_str() {
                    "block" | "inline" if outside.is_none() => {
                        outside = Some(if w == "block" {
                            Out::Block
                        } else {
                            Out::Inline
                        })
                    }
                    "list-item" if !list_item => list_item = true,
                    "flow" | "flex" | "flow-root" | "table" | "grid" if inside.is_none() => {
                        inside = Some(match w.as_str() {
                            "flow" => "flow",
                            "flex" => "flex",
                            "flow-root" => "flow-root",
                            "table" => "table",
                            _ => "grid",
                        })
                    }
                    _ => return None,
                }
            }
            let inside = inside.unwrap_or("flow");
            if list_item && inside != "flow" {
                return None;
            }
            (outside.unwrap_or(Out::Block), inside, list_item)
        }
    };
    let outside_name = |o: Out| match o {
        Out::Inline => "inline",
        _ => "block",
    };
    Some(match (outside, inside, list_item) {
        (Out::Block | Out::Inline, "flow", false) => outside_name(outside).to_owned(),
        (Out::Inline, "flow-root", false) => "inline-block".into(),
        (Out::TableCaption, _, _) => "table-caption".into(),
        (Out::Inline, "grid", _) => "inline-grid".into(),
        (Out::Inline, "flex", _) => "inline-flex".into(),
        (Out::Inline, "table", _) => "inline-table".into(),
        (_, inside, true) => {
            let mut out = String::new();
            if outside != Out::Block {
                out.push_str(outside_name(outside));
                out.push(' ');
            }
            if inside != "flow" {
                out.push_str(inside);
                out.push(' ');
            }
            out.push_str("list-item");
            out
        }
        (_, inside, false) => inside.to_owned(),
    })
}

fn table_inside(word: &str) -> &'static str {
    match word {
        "table-row-group" => "table-row-group",
        "table-header-group" => "table-header-group",
        "table-footer-group" => "table-footer-group",
        "table-column" => "table-column",
        "table-column-group" => "table-column-group",
        "table-row" => "table-row",
        _ => "table-cell",
    }
}

/// `flex-wrap`: `nowrap | [ wrap | wrap-reverse ] || balance`, serialized as Stylo's
/// `FlexWrap` bitflags (`wrap balance` is `balance`). Ported from Stylo
/// `values/specified/position.rs`; `balance` is enabled because Wega lays it out.
pub fn flex_wrap(value: &str) -> Option<String> {
    let words = idents(value).filter(|w| !w.is_empty())?;
    if let [w] = words.as_slice()
        && w == "nowrap"
    {
        return Some("nowrap".into());
    }
    let (mut wrap, mut reverse, mut balance) = (false, false, false);
    for w in &words {
        let flag = match w.as_str() {
            "wrap" => &mut wrap,
            "wrap-reverse" => &mut reverse,
            "balance" => &mut balance,
            _ => return None,
        };
        if *flag {
            return None;
        }
        *flag = true;
    }
    if wrap && reverse {
        return None;
    }
    let parts: Vec<&str> = [
        (wrap && !balance, "wrap"),
        (reverse, "wrap-reverse"),
        (balance, "balance"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| *name)
    .collect();
    Some(parts.join(" "))
}

/// `aspect-ratio`: `auto || <ratio>`, written `auto` first and the ratio as `a / b` (a single
/// number gains `/ 1`). Ported from Stylo `AspectRatio` and `Ratio` (MPL-2.0).
pub fn aspect_ratio(value: &str) -> super::Specified {
    use cssparser::{ParseError, Parser, ToCss, Token};
    let unported = std::cell::Cell::new(false);
    // A non-negative number, or a math function (clamped once computed).
    let number = |p: &mut Parser<'_>| -> Result<String, ParseError<()>> {
        let start = p.position();
        match p.next()?.clone() {
            Token::Number { value, .. } if value >= 0.0 && value.is_finite() => {
                Ok(value.to_css_string())
            }
            Token::Function(name)
                if wega_css_syntax::MATH_FUNCTIONS
                    .iter()
                    .any(|f| name.eq_ignore_ascii_case(f)) =>
            {
                p.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, ParseError<()>>(())
                })?;
                match super::math_function(p.slice_from(start), super::CalcKind::Number) {
                    super::Specified::Parsed(Some(css)) => Ok(css),
                    super::Specified::Parsed(None) => Err(ParseError::unexpected_token()),
                    super::Specified::Unported => {
                        unported.set(true);
                        Err(ParseError::unexpected_token())
                    }
                }
            }
            Token::Function(_) => {
                unported.set(true);
                Err(ParseError::unexpected_token())
            }
            _ => Err(ParseError::unexpected_token()),
        }
    };
    let ratio = |p: &mut Parser<'_>| -> Result<String, ParseError<()>> {
        let a = number(p)?;
        let b = match p.try_parse(|p| p.expect_delim('/')) {
            Ok(()) => number(p)?,
            Err(_) => "1".to_owned(),
        };
        Ok(format!("{a} / {b}"))
    };
    let auto = |p: &mut Parser<'_>| p.try_parse(|p| p.expect_ident_matching("auto")).is_ok();
    let parsed = Parser::new(value).parse_entirely(|p| {
        let mut is_auto = auto(p);
        let ratio = p.try_parse(ratio).ok();
        if !is_auto {
            is_auto = auto(p);
        }
        match (is_auto, ratio) {
            (false, None) => Err(ParseError::<()>::unexpected_token()),
            (true, None) => Ok("auto".to_owned()),
            (false, Some(r)) => Ok(r),
            (true, Some(r)) => Ok(format!("auto {r}")),
        }
    });
    match parsed {
        _ if unported.get() => super::Specified::Unported,
        Ok(css) => super::Specified::Parsed(Some(css)),
        Err(_) => super::Specified::Parsed(None),
    }
}

/// `corner-*-shape`: a shape keyword or `superellipse(<number> | infinity | -infinity)`
/// (Stylo `CornerShape`, ported from `values/specified/corner_shape.rs`).
pub fn corner_shape(value: &str) -> super::Specified {
    use super::Specified;
    const KEYWORDS: &[&str] = &["round", "scoop", "bevel", "notch", "square", "squircle"];
    let mut parser = cssparser::Parser::new(value);
    let parsed = match parser.next().cloned() {
        Ok(cssparser::Token::Ident(word)) => {
            let word = word.to_ascii_lowercase();
            KEYWORDS.contains(&word.as_str()).then_some(word)
        }
        Ok(cssparser::Token::Function(name)) if name.eq_ignore_ascii_case("superellipse") => {
            let arg = parser.parse_nested_block(|p| {
                let token = p.next()?.clone();
                p.expect_exhausted()?;
                Ok::<_, cssparser::ParseError<()>>(token)
            });
            match arg {
                Ok(cssparser::Token::Ident(word)) => ["infinity", "-infinity"]
                    .into_iter()
                    .find(|k| word.eq_ignore_ascii_case(k))
                    .map(|k| format!("superellipse({k})")),
                Ok(cssparser::Token::Number { value, .. }) => {
                    use cssparser::ToCss;
                    Some(format!("superellipse({})", value.to_css_string()))
                }
                Ok(cssparser::Token::Function(_)) => return Specified::Unported,
                _ => None,
            }
        }
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}

/// `overflow-clip-margin`: a visual box and a non-negative length, in either order;
/// `padding-box` is omitted and so is a zero length after another box (Stylo
/// `OverflowClipMargin`, ported from `values/{specified,generics}/box.rs`).
pub fn overflow_clip_margin(value: &str) -> super::Specified {
    use super::Specified;
    let Some(parts) = super::components(value) else {
        return Specified::Parsed(None);
    };
    let (mut offset, mut visual_box) = (None, None);
    for part in &parts {
        let lower = part.to_ascii_lowercase();
        if ["content-box", "padding-box", "border-box"].contains(&lower.as_str()) {
            if visual_box.replace(lower).is_some() {
                return Specified::Parsed(None);
            }
            continue;
        }
        match super::length_percentage(part, &[], false, false) {
            Specified::Parsed(Some(v)) if offset.is_none() => offset = Some(v),
            Specified::Unported if part.contains('(') => return Specified::Unported,
            _ => return Specified::Parsed(None),
        }
    }
    if parts.is_empty() || parts.len() > 2 {
        return Specified::Parsed(None);
    }
    let offset = offset.unwrap_or_else(|| "0px".into());
    let zero = offset.trim_start_matches(['-', '+']).starts_with('0')
        && offset
            .trim_start_matches(['-', '+', '0', '.'])
            .starts_with(char::is_alphabetic);
    Specified::Parsed(Some(match visual_box.as_deref() {
        None | Some("padding-box") => offset,
        Some(b) if zero => b.to_owned(),
        Some(b) => format!("{b} {offset}"),
    }))
}

/// `line-clamp`: `none`, or a positive line count and/or `auto`, a block ellipsis
/// (`ellipsis`, `no-ellipsis` or a `<string>`) and `-webkit-legacy`, which is not
/// serialized while its preference is off (Stylo `LineClamp`, from
/// `values/{specified,generics}/box.rs`).
pub fn line_clamp(value: &str) -> super::Specified {
    use super::Specified;
    use cssparser::Token;
    let mut parser = cssparser::Parser::new(value);
    if parser
        .try_parse(|p| p.expect_ident_matching("none"))
        .is_ok()
    {
        return Specified::Parsed(parser.is_exhausted().then(|| "none".into()));
    }
    let (mut lines, mut auto, mut ellipsis) = (None, false, None);
    let mut legacy = false;
    // The line count and `auto` form one group, before or after the ellipsis.
    let mut group_closed = false;
    while !parser.is_exhausted() {
        let token = parser.next().cloned();
        let open = !legacy && !group_closed;
        match token {
            Ok(Token::Number {
                int_value: Some(n), ..
            }) if open && lines.is_none() && n >= 1 => lines = Some(n.to_string()),
            // A math function is clamped to at least one once computed.
            Ok(Token::Function(name))
                if open
                    && lines.is_none()
                    && wega_css_syntax::MATH_FUNCTIONS
                        .iter()
                        .any(|f| name.eq_ignore_ascii_case(f)) =>
            {
                let start = parser.position();
                let consumed = parser.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                let text = format!("{name}({}", parser.slice_from(start));
                if consumed.is_err() {
                    return Specified::Parsed(None);
                }
                match super::math_function(&text, super::CalcKind::Integer) {
                    Specified::Parsed(Some(css)) => lines = Some(css),
                    other => return other,
                }
            }
            Ok(Token::Ident(w)) if open && !auto && w.eq_ignore_ascii_case("auto") => auto = true,
            Ok(Token::Ident(w))
                if !legacy
                    && ellipsis.is_none()
                    && (w.eq_ignore_ascii_case("ellipsis")
                        || w.eq_ignore_ascii_case("no-ellipsis")) =>
            {
                group_closed = lines.is_some() || auto;
                ellipsis = Some(w.to_ascii_lowercase())
            }
            Ok(Token::QuotedString(s)) if !legacy && ellipsis.is_none() => {
                let mut out = String::new();
                if cssparser::serialize_string(&s, &mut out).is_err() {
                    return Specified::Parsed(None);
                }
                group_closed = lines.is_some() || auto;
                ellipsis = Some(out)
            }
            Ok(Token::Ident(w))
                if !legacy
                    && w.eq_ignore_ascii_case("-webkit-legacy")
                    && (lines.is_some() || auto || ellipsis.is_some()) =>
            {
                legacy = true
            }
            Ok(Token::Function(_)) => return Specified::Unported,
            _ => return Specified::Parsed(None),
        }
    }
    if lines.is_none() && !auto && ellipsis.is_none() {
        return Specified::Parsed(None);
    }
    let mut out = Vec::new();
    match lines {
        Some(n) => out.push(n),
        None => auto = true,
    }
    if auto {
        out.push("auto".to_owned());
    }
    out.extend(ellipsis.filter(|e| e != "ellipsis"));
    Specified::Parsed(Some(out.join(" ")))
}

#[cfg(test)]
mod display_tests {
    use super::display;

    #[test]
    fn display_serializes_canonically() {
        for (input, output) in [
            ("BLOCK", Some("block")),
            ("block flow", Some("block")),
            ("flow", Some("block")),
            ("inline flow-root", Some("inline-block")),
            ("block flex", Some("flex")),
            ("inline flex", Some("inline-flex")),
            ("-webkit-flex", Some("flex")),
            ("flow-root", Some("flow-root")),
            ("list-item", Some("list-item")),
            ("list-item block flow", Some("list-item")),
            ("inline list-item", Some("inline list-item")),
            ("table-cell", Some("table-cell")),
            ("none", Some("none")),
            ("contents", Some("contents")),
            ("flex list-item", None),
            ("block block", None),
            ("none block", None),
            ("ruby", None),
            ("", None),
        ] {
            assert_eq!(display(input).as_deref(), output, "{input}");
        }
    }
}
