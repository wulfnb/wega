//! Grid placement values (`grid-row-start` and the other line longhands).
//!
//! Ported from Stylo `values/generics/grid.rs` (`GridLine`, MPL-2.0).
use super::{Specified, custom_ident};
use cssparser::Token;

/// `auto | <custom-ident> | [ <integer> && <custom-ident>? ] | [ span && [ <integer> ||
/// <custom-ident> ] ]`, serialized as Stylo does (`span 1 a` is `span a`).
pub fn grid_line(value: &str) -> Specified {
    let mut parser = cssparser::Parser::new(value);
    // Each token, and the serialization of each integer math function.
    let mut tokens = Vec::new();
    let mut math = Vec::new();
    loop {
        let start = parser.position();
        let Ok(token) = parser.next().cloned() else {
            break;
        };
        if let Token::Function(name) = &token {
            if !wega_css_syntax::MATH_FUNCTIONS
                .iter()
                .any(|f| name.eq_ignore_ascii_case(f))
            {
                return Specified::Parsed(None);
            }
            let _ = parser.parse_nested_block(|p| {
                while p.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(())
            });
            match wega_css_calc::math_function(
                parser.slice_from(start),
                wega_css_calc::CalcKind::Integer,
            ) {
                // Stylo's checks for 0 and 1 (`Integer::get`) see literals only.
                Specified::Parsed(Some(css)) => math.push((css, None)),
                other => return other,
            }
        }
        tokens.push(token);
    }
    let mut math = math.into_iter();
    if let [Token::Ident(i)] = tokens.as_slice()
        && i.eq_ignore_ascii_case("auto")
    {
        return Specified::Parsed(Some("auto".into()));
    }
    let (mut span, mut line, mut ident) = (false, None::<(String, Option<i32>)>, None::<String>);
    let mut value_before_span = false;
    for token in &tokens {
        match token {
            Token::Ident(i) if i.eq_ignore_ascii_case("span") => {
                if span {
                    return Specified::Parsed(None);
                }
                value_before_span = line.is_some() || ident.is_some();
                span = true;
            }
            Token::Number {
                int_value: Some(_), ..
            }
            | Token::Function(_) => {
                let (css, n) = match token {
                    Token::Number {
                        int_value: Some(n), ..
                    } => (n.to_string(), Some(*n)),
                    _ => math.next().expect("one per math function"),
                };
                if value_before_span || line.is_some() || n == Some(0) {
                    return Specified::Parsed(None);
                }
                line = Some((css, n));
            }
            Token::Ident(i) => {
                if value_before_span || ident.is_some() {
                    return Specified::Parsed(None);
                }
                match custom_ident(i, &["auto"]) {
                    Some(name) => ident = Some(name),
                    None => return Specified::Parsed(None),
                }
            }
            _ => return Specified::Parsed(None),
        }
    }
    if tokens.len() > 3 || (line.is_none() && ident.is_none()) {
        return Specified::Parsed(None);
    }
    if span && line.as_ref().is_some_and(|(_, n)| n.is_some_and(|n| n < 1)) {
        return Specified::Parsed(None);
    }
    let mut out = Vec::new();
    if span {
        out.push("span".to_owned());
        if let Some((css, n)) = line
            && !(n == Some(1) && ident.is_some())
        {
            out.push(css);
        }
    } else if let Some((css, _)) = line {
        out.push(css);
    }
    out.extend(ident);
    Specified::Parsed(Some(out.join(" ")))
}

/// `grid-auto-flow`: `[ row | column ] || dense`, serialized as Stylo does (`row dense` and
/// `dense` are `dense`).
pub fn grid_auto_flow(value: &str) -> Specified {
    let Some(words) = super::idents(value) else {
        return Specified::Parsed(None);
    };
    let (mut row, mut column, mut dense) = (false, false, false);
    for w in &words {
        let flag = match w.as_str() {
            "row" => &mut row,
            "column" => &mut column,
            "dense" => &mut dense,
            _ => return Specified::Parsed(None),
        };
        if *flag {
            return Specified::Parsed(None);
        }
        *flag = true;
    }
    Specified::Parsed(match (row, column, dense) {
        (false, false, false) | (true, true, _) => None,
        (_, false, true) => Some("dense".into()),
        (true, false, false) => Some("row".into()),
        (false, true, d) => Some(if d { "column dense" } else { "column" }.into()),
    })
}
