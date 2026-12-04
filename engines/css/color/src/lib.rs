//! Color values: `<color>` as Stylo parses and serializes specified colors.
//!
//! Ported from Stylo `values/specified/color.rs` (the specified `Color`: keywords, system
//! colors, `color-mix()`, `light-dark()`, `contrast-color()`) and `color/parsing.rs`
//! (`parse_color_with`) (MPL-2.0). Color keywords keep their (lowercased) keyword; hex
//! colors and color functions without an origin color are resolved at parse time and
//! serialized as absolute colors; relative colors (`from <color>`), `color-mix()` and the
//! other functions are kept as written. Math functions inside a color are
//! [`Specified::Unported`].
#![forbid(unsafe_code)]
use cssparser::{
    ParseError, Parser, Token,
    color::{parse_hash_color, parse_named_color},
};
pub use mix::interpolation_method;
pub use wega_css_syntax::Specified;
use wega_css_syntax::single_token;

mod absolute;
mod component;
mod function;
mod mix;

use absolute::AbsoluteColor;
use component::{PResult, attempt, is_unported};

#[cfg(test)]
#[path = "function_tests.rs"]
mod function_tests;
#[cfg(test)]
#[path = "keyword_tests.rs"]
mod keyword_tests;
#[cfg(test)]
#[path = "mix_tests.rs"]
mod mix_tests;
#[cfg(test)]
#[path = "relative_tests.rs"]
mod relative_tests;

/// The system colors of Stylo's Servo build (`SystemColor`, `feature = "servo"`).
const SYSTEM_COLORS: &[&str] = &[
    "accentcolor",
    "accentcolortext",
    "activetext",
    "linktext",
    "visitedtext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    // Deprecated system colors.
    "activeborder",
    "inactiveborder",
    "threeddarkshadow",
    "threedhighlight",
    "threedlightshadow",
    "threedshadow",
    "windowframe",
    "buttonhighlight",
    "buttonshadow",
    "threedface",
    "activecaption",
    "appworkspace",
    "background",
    "inactivecaption",
    "infobackground",
    "menu",
    "scrollbar",
    "window",
    "captiontext",
    "infotext",
    "menutext",
    "windowtext",
    "inactivecaptiontext",
];

/// A `<color>`, serialized as Stylo serializes specified colors. A math function in it is
/// [`Specified::Unported`], and so is an invalid value that the hashless hex quirk would
/// accept (whether the document is in quirks mode is not known here).
pub fn color(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    match parser.parse_entirely(parse_color) {
        Ok(serialized) => Specified::Parsed(Some(serialized)),
        Err(e) if is_unported(&e) => Specified::Unported,
        Err(_) if is_quirky_color(value) => Specified::Unported,
        Err(_) => Specified::Parsed(None),
    }
}

/// Parse one color and serialize it (Stylo `Color::parse_internal`, preserving authored
/// keywords).
fn parse_color(input: &mut Parser) -> PResult<String> {
    let error = match input.try_parse(parse_color_with) {
        Ok(serialized) => return Ok(serialized),
        Err(e) if is_unported(&e) => return Err(e),
        Err(e) => e,
    };
    let system = input.try_parse(|i| -> PResult<String> {
        let ident = i.expect_ident()?;
        SYSTEM_COLORS
            .iter()
            .find(|c| ident.eq_ignore_ascii_case(c))
            .map(|c| (*c).to_owned())
            .ok_or_else(ParseError::unexpected_token)
    });
    if let Ok(system) = system {
        return Ok(system);
    }
    if let Some(mix) = attempt(input, mix::parse)? {
        return Ok(mix);
    }
    let light_dark = attempt(input, |i| {
        i.expect_function_matching("light-dark")?;
        i.parse_nested_block(|i| {
            let light = parse_color(i)?;
            i.expect_comma()?;
            let dark = parse_color(i)?;
            Ok(format!("light-dark({light}, {dark})"))
        })
    })?;
    if let Some(light_dark) = light_dark {
        return Ok(light_dark);
    }
    let contrast = attempt(input, |i| {
        i.expect_function_matching("contrast-color")?;
        i.parse_nested_block(|i| Ok(format!("contrast-color({})", parse_color(i)?)))
    })?;
    contrast.ok_or(error)
}

/// A hex color, a color keyword or a color function (Stylo `parse_color_with`).
fn parse_color_with(input: &mut Parser) -> PResult<String> {
    match input.next()?.clone() {
        Token::Hash(hex) | Token::IDHash(hex) => {
            let (r, g, b, alpha) =
                parse_hash_color(hex.as_bytes()).map_err(|()| ParseError::unexpected_token())?;
            Ok(AbsoluteColor::srgb_legacy(r, g, b, alpha).serialize())
        }
        Token::Ident(ident) => {
            // Keywords serialize as written, lowercased.
            let lower = ident.to_ascii_lowercase();
            if lower == "transparent"
                || lower == "currentcolor"
                || parse_named_color(&lower).is_ok()
            {
                Ok(lower)
            } else {
                Err(ParseError::unexpected_token())
            }
        }
        Token::Function(name) => input
            .parse_nested_block(|arguments| Ok(function::parse(&name, arguments)?.to_specified())),
        _ => Err(ParseError::unexpected_token()),
    }
}

/// Whether `value` is a `<quirky-color>`, a hex color without its `#` (Stylo
/// `Color::parse_quirky_color`).
fn is_quirky_color(value: &str) -> bool {
    let (number, unit) = match single_token(value) {
        Some(Token::Ident(ident)) => {
            return (ident.len() == 3 || ident.len() == 6)
                && parse_hash_color(ident.as_bytes()).is_ok();
        }
        Some(Token::Number {
            int_value: Some(n), ..
        }) => (n, String::new()),
        Some(Token::Dimension {
            int_value: Some(n),
            unit,
            ..
        }) => (n, unit.to_string()),
        _ => return false,
    };
    if !(0..=999_999).contains(&number) {
        return false;
    }
    let digits = number.to_string();
    let Some(padding) = 6usize.checked_sub(digits.len() + unit.len()) else {
        return false;
    };
    let hex = format!("{}{digits}{unit}", "0".repeat(padding));
    parse_hash_color(hex.as_bytes()).is_ok()
}

/// `caret-color`: `auto` or a color (Stylo `CaretColor`).
pub fn caret_color(value: &str) -> Specified {
    match single_token(value) {
        Some(Token::Ident(i)) if i.eq_ignore_ascii_case("auto") => {
            Specified::Parsed(Some("auto".into()))
        }
        _ => color(value),
    }
}

/// `color-scheme`: `normal`, or one or more names with `only` at the start or the end,
/// serialized as the names then `only` (Stylo `ColorScheme`).
pub fn color_scheme(value: &str) -> Specified {
    let Some(words) = wega_css_syntax::idents_raw(value) else {
        return Specified::Parsed(None);
    };
    if let [one] = words.as_slice()
        && one.eq_ignore_ascii_case("normal")
    {
        return Specified::Parsed(Some("normal".into()));
    }
    let (mut names, mut only) = (Vec::new(), false);
    for (i, word) in words.iter().enumerate() {
        if word.eq_ignore_ascii_case("normal") {
            return Specified::Parsed(None);
        }
        if word.eq_ignore_ascii_case("only") {
            // Only at the start, or as the last word.
            if only || (!names.is_empty() && i + 1 != words.len()) {
                return Specified::Parsed(None);
            }
            only = true;
            continue;
        }
        match wega_css_syntax::custom_ident(word, &[]) {
            Some(name) => names.push(name),
            None => return Specified::Parsed(None),
        }
    }
    if names.is_empty() {
        return Specified::Parsed(None);
    }
    let mut out = names.join(" ");
    if only {
        out.push_str(" only");
    }
    Specified::Parsed(Some(out))
}

/// `scrollbar-color`: `auto` or a thumb color then a track color (Stylo `ScrollbarColor`).
pub fn scrollbar_color(value: &str) -> Specified {
    if let Some(Token::Ident(i)) = single_token(value)
        && i.eq_ignore_ascii_case("auto")
    {
        return Specified::Parsed(Some("auto".into()));
    }
    let Some(parts) = wega_css_syntax::components(value) else {
        return Specified::Unported;
    };
    let [thumb, track] = parts.as_slice() else {
        return Specified::Parsed(None);
    };
    match (color(thumb), color(track)) {
        (Specified::Parsed(Some(a)), Specified::Parsed(Some(b))) => {
            Specified::Parsed(Some(format!("{a} {b}")))
        }
        (Specified::Parsed(None), _) | (_, Specified::Parsed(None)) => Specified::Parsed(None),
        _ => Specified::Unported,
    }
}
