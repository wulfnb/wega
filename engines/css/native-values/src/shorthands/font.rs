//! `font` and `font-variant`.
//!
//! Ported from Stylo 0.22.0 `properties/shorthands.rs` (`font`, `font_variant`, Servo build)
//! with `FontWidthKeyword::from_percentage` from `values/specified/font.rs` (MPL-2.0).
use super::{Cursor, Fail, Out, try_one, words};

/// Longhands the `font` shorthand only resets, with their initial values: optical sizing,
/// variation settings, kerning, feature settings, language override.
const FONT_RESET: [&str; 5] = ["auto", "normal", "auto", "normal", "normal"];

/// `font-width` keywords and their percentages (Stylo `FontWidthKeyword`).
const WIDTHS: [(&str, &str); 9] = [
    ("ultra-condensed", "50%"),
    ("extra-condensed", "62.5%"),
    ("condensed", "75%"),
    ("semi-condensed", "87.5%"),
    ("normal", "100%"),
    ("semi-expanded", "112.5%"),
    ("expanded", "125%"),
    ("extra-expanded", "150%"),
    ("ultra-expanded", "200%"),
];

/// `font`: `[ style || variant-caps || weight || width ]? size [ / line-height ]? family`,
/// with `normal` standing for any of the first four (at most four of them in all).
pub(super) fn font(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let mut normals = 0;
    let (mut style, mut caps, mut weight, mut width) = (None, None, None, None);
    let size = loop {
        if c.ident("normal") {
            normals += 1;
            continue;
        }
        try_one!(style, c.longhand("font-style", 2));
        try_one!(weight, c.longhand("font-weight", 1));
        if caps.is_none() && c.ident("small-caps") {
            caps = Some("small-caps".to_owned());
            continue;
        }
        if width.is_none()
            && let Some((keyword, _)) = WIDTHS.iter().find(|(k, _)| c.ident(k))
        {
            width = Some((*keyword).to_owned());
            continue;
        }
        break c.require("font-size", 1)?;
    };
    let line_height = if c.delim('/') {
        c.require("line-height", 1)?
    } else {
        "normal".to_owned()
    };
    let given = [&style, &caps, &weight, &width]
        .iter()
        .filter(|v| v.is_some())
        .count();
    if given + normals > 4 || c.done() {
        return Err(Fail::Invalid);
    }
    let family = super::whole("font-family", &c.rest())?;
    let normal = || "normal".to_owned();
    let mut out = vec![
        style.unwrap_or_else(normal),
        // Alternates, caps, east asian, ligatures, numeric, position.
        normal(),
        caps.unwrap_or_else(normal),
        normal(),
        normal(),
        normal(),
        normal(),
        weight.unwrap_or_else(normal),
        width.unwrap_or_else(normal),
        size,
        line_height,
        family,
    ];
    out.extend(FONT_RESET.map(String::from));
    Ok(out)
}

/// `font` from style, the six variant longhands, weight, width, size, line height, family,
/// and the reset-only longhands: only when the reset-only and variant longhands are initial
/// (except `small-caps`) and the width is a keyword.
pub(super) fn serialize_font(values: &[&str]) -> Option<String> {
    let [
        style,
        alternates,
        caps,
        east_asian,
        ligatures,
        numeric,
        position,
    ] = std::array::from_fn(|i| values[i]);
    let [weight, width, size, line_height, family] = std::array::from_fn(|i| values[7 + i]);
    if values[12..] != FONT_RESET {
        return None;
    }
    if [alternates, east_asian, ligatures, numeric, position]
        .iter()
        .any(|v| *v != "normal")
    {
        return None;
    }
    let width = WIDTHS
        .iter()
        .find(|(keyword, percent)| width == *keyword || width == *percent)
        .map(|(keyword, _)| *keyword)?;
    if caps != "normal" && caps != "small-caps" {
        return None;
    }
    let mut out = words([
        if style != "normal" { style } else { "" },
        if caps != "normal" { caps } else { "" },
        if weight != "normal" && weight != "400" {
            weight
        } else {
            ""
        },
        if width != "normal" { width } else { "" },
        size,
    ]);
    if line_height != "normal" {
        out.push_str(" / ");
        out.push_str(line_height);
    }
    out.push(' ');
    out.push_str(family);
    Some(out)
}

/// `font-variant`: `normal`, `none` (no ligatures), or the variant longhands in any order.
pub(super) fn font_variant(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let normal = || "normal".to_owned();
    if c.ident("normal") {
        return c.finish(vec![normal(); 6]);
    }
    if c.ident("none") {
        let mut out = vec![normal(); 6];
        out[3] = "none".into();
        return c.finish(out);
    }
    let (mut ligatures, mut caps, mut alternates) = (None, None, None);
    let (mut numeric, mut east_asian, mut position) = (None, None, None);
    loop {
        if c.ident("normal") || c.ident("none") {
            return Err(Fail::Invalid);
        }
        try_one!(ligatures, c.longhand("font-variant-ligatures", 4));
        try_one!(caps, c.longhand("font-variant-caps", 1));
        try_one!(alternates, c.longhand("font-variant-alternates", 1));
        try_one!(numeric, c.longhand("font-variant-numeric", 5));
        try_one!(east_asian, c.longhand("font-variant-east-asian", 3));
        try_one!(position, c.longhand("font-variant-position", 1));
        break;
    }
    if c.at == 0 {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        alternates.unwrap_or_else(normal),
        caps.unwrap_or_else(normal),
        east_asian.unwrap_or_else(normal),
        ligatures.unwrap_or_else(normal),
        numeric.unwrap_or_else(normal),
        position.unwrap_or_else(normal),
    ])
}

/// `font-variant` from alternates, caps, east asian, ligatures, numeric and position.
pub(super) fn serialize_font_variant(values: &[&str]) -> Option<String> {
    let [alternates, caps, east_asian, ligatures, numeric, position] =
        std::array::from_fn(|i| values[i]);
    let normals = values.iter().filter(|v| **v == "normal").count();
    if normals == 6 {
        return Some("normal".into());
    }
    if ligatures == "none" {
        return (normals == 5).then(|| "none".into());
    }
    Some(words(
        [ligatures, caps, alternates, numeric, east_asian, position]
            .into_iter()
            .filter(|v| *v != "normal"),
    ))
}
