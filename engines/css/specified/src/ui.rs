//! User interface values: cursors.
//!
//! Ported from Stylo `values/{specified,generics}/ui.rs` (`Cursor`, `CursorImage`,
//! `CursorKind`, MPL-2.0).
use super::{Specified, image};
use cssparser::{Parser, Token};

/// Stylo's `CursorKind` keywords, with its `-moz-` parse aliases.
const CURSOR_KINDS: &[&str] = &[
    "none",
    "default",
    "pointer",
    "context-menu",
    "help",
    "progress",
    "wait",
    "cell",
    "crosshair",
    "text",
    "vertical-text",
    "alias",
    "copy",
    "move",
    "no-drop",
    "not-allowed",
    "grab",
    "grabbing",
    "e-resize",
    "n-resize",
    "ne-resize",
    "nw-resize",
    "s-resize",
    "se-resize",
    "sw-resize",
    "w-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
    "col-resize",
    "row-resize",
    "all-scroll",
    "zoom-in",
    "zoom-out",
    "auto",
];

/// `cursor`: `url()` images, each with an optional `<number> <number>` hotspot and a
/// comma, then a cursor keyword.
pub fn cursor(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    let mut out = String::new();
    loop {
        let start = parser.position();
        let token = match parser.next().cloned() {
            Ok(token) => token,
            Err(_) => return Specified::Parsed(None),
        };
        if let Token::Ident(word) = &token {
            let word = word.to_ascii_lowercase();
            let alias = word
                .strip_prefix("-moz-")
                .filter(|w| matches!(*w, "grab" | "grabbing" | "zoom-in" | "zoom-out"));
            let keyword = alias.or(CURSOR_KINDS.contains(&word.as_str()).then_some(&*word));
            let Some(keyword) = keyword.filter(|_| parser.is_exhausted()) else {
                return Specified::Parsed(None);
            };
            out.push_str(keyword);
            return Specified::Parsed(Some(out));
        }
        // `Some(true)` for a URL still to parse, `Some(false)` for an image set written out.
        let is_url = match &token {
            Token::UnquotedUrl(_) => Some(true),
            Token::Function(f) if f.eq_ignore_ascii_case("url") => {
                let _ = parser.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                Some(true)
            }
            // `image-set()` of URLs (Stylo `Image::parse_only_url`); no other image.
            Token::Function(f)
                if f.eq_ignore_ascii_case("image-set")
                    || f.eq_ignore_ascii_case("-webkit-image-set") =>
            {
                let inner = parser.parse_nested_block(|p| {
                    let start = p.position();
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).to_owned())
                });
                let Ok(inner) = inner else {
                    return Specified::Parsed(None);
                };
                let url_only = |v: &str| match image(v) {
                    Specified::Unported => Specified::Parsed(None),
                    parsed => parsed,
                };
                match super::image_set(&inner, url_only) {
                    Specified::Parsed(Some(set)) => out.push_str(&set),
                    other => return other,
                }
                Some(false)
            }
            _ => None,
        };
        let Some(is_url) = is_url else {
            return Specified::Parsed(None);
        };
        if is_url {
            match image(parser.slice_from(start)) {
                Specified::Parsed(Some(url)) => out.push_str(&url),
                Specified::Unported => return Specified::Unported,
                Specified::Parsed(None) => return Specified::Parsed(None),
            }
        }
        let mut hotspot = Vec::new();
        while hotspot.len() < 2 {
            let state = parser.state();
            match parser.next().cloned() {
                Ok(Token::Number { value, .. }) => {
                    hotspot.push(wega_css_calc::dimension(value, ""))
                }
                Ok(Token::Function(name))
                    if super::MATH_FUNCTIONS
                        .iter()
                        .any(|f| name.eq_ignore_ascii_case(f)) =>
                {
                    let start = state.position();
                    if parser
                        .parse_nested_block(|p| {
                            while p.next().is_ok() {}
                            Ok::<_, cssparser::ParseError<()>>(())
                        })
                        .is_err()
                    {
                        return Specified::Parsed(None);
                    }
                    match super::math_function(parser.slice_from(start), super::CalcKind::Number) {
                        Specified::Parsed(Some(n)) => hotspot.push(n),
                        other => return other,
                    }
                }
                _ => {
                    parser.reset(&state);
                    break;
                }
            }
        }
        match hotspot.as_slice() {
            [] => {}
            [x, y] => out.push_str(&format!(" {x} {y}")),
            _ => return Specified::Parsed(None),
        }
        if parser.expect_comma().is_err() {
            return Specified::Parsed(None);
        }
        out.push_str(", ");
    }
}
