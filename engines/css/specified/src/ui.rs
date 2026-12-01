//! User interface values: cursors.
//!
//! Ported from Stylo `values/{specified,generics}/ui.rs` (`Cursor`, `CursorImage`,
//! `CursorKind`, MPL-2.0).
use super::{Specified, image};
use cssparser::{Parser, ToCss, Token};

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
        let is_url = match &token {
            Token::UnquotedUrl(_) => true,
            Token::Function(f) if f.eq_ignore_ascii_case("url") => {
                let _ = parser.parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                true
            }
            Token::Function(_) => return Specified::Unported,
            _ => false,
        };
        let url = match is_url.then(|| image(parser.slice_from(start))) {
            Some(Specified::Parsed(Some(url))) => url,
            Some(Specified::Unported) => return Specified::Unported,
            _ => return Specified::Parsed(None),
        };
        out.push_str(&url);
        let mut hotspot = Vec::new();
        while hotspot.len() < 2 {
            let state = parser.state();
            match parser.next().cloned() {
                Ok(Token::Number { value, .. }) => hotspot.push(value),
                Ok(Token::Function(_)) => return Specified::Unported,
                _ => {
                    parser.reset(&state);
                    break;
                }
            }
        }
        match hotspot.as_slice() {
            [] => {}
            [x, y] => out.push_str(&format!(" {} {}", x.to_css_string(), y.to_css_string())),
            _ => return Specified::Parsed(None),
        }
        if parser.expect_comma().is_err() {
            return Specified::Parsed(None);
        }
        out.push_str(", ");
    }
}
