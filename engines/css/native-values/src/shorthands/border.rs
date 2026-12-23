//! Border-like shorthands: `border` and its side and flow-relative forms, `border-image`,
//! `outline`, `columns` and `text-decoration`.
//!
//! Ported from Stylo 0.22.0 `properties/shorthands.rs` (`parse_border`,
//! `serialize_directional_border`, `border`, `border_block`, `border_inline`,
//! `border_image`, `outline`, `columns`, `text_decoration`) and the generated
//! `single_border_shorthand` of `properties/helpers.mako.rs` (MPL-2.0).
use super::{Cursor, Fail, Out, try_one, words};

/// The initial specified values of the `border-image` longhands (outset, repeat, slice,
/// source, width), as Stylo serializes them; `border` resets them.
const BORDER_IMAGE_INITIAL: [&str; 5] = ["0", "stretch", "100%", "none", "1"];

/// Stylo `parse_border`: a width, a style and a color in any order, at least one; the
/// longhands named `<prefix>-width`, `-style` and `-color` give the value types.
fn parse_border(c: &mut Cursor, width_longhand: &str) -> Out<[String; 3]> {
    let prefix = width_longhand.trim_end_matches("-width");
    let (style_longhand, color_longhand) = (format!("{prefix}-style"), format!("{prefix}-color"));
    let (mut width, mut style, mut color) = (None, None, None);
    loop {
        try_one!(width, c.longhand(width_longhand, 1));
        try_one!(style, c.longhand(&style_longhand, 1));
        try_one!(color, c.longhand(&color_longhand, 1));
        break;
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(Fail::Invalid);
    }
    Ok([
        width.unwrap_or_else(|| "medium".into()),
        style.unwrap_or_else(|| "none".into()),
        color.unwrap_or_else(|| "currentcolor".into()),
    ])
}

/// `border-top` and the other `single_border` shorthands: width, style and color.
pub(super) fn single_border(width_longhand: &str, value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let side = parse_border(&mut c, width_longhand)?;
    c.finish(side.to_vec())
}

/// `border-block` and `border-inline`: one border for both sides.
pub(super) fn logical_border(width_longhand: &str, value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let side = parse_border(&mut c, width_longhand)?;
    c.finish([side.clone(), side].concat())
}

/// `border`: every side, and `border-image` reset to its initial value.
pub(super) fn border(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let side = parse_border(&mut c, "border-top-width")?;
    let mut out: Vec<String> = side.iter().cycle().take(12).cloned().collect();
    out.extend(BORDER_IMAGE_INITIAL.iter().map(|v| (*v).to_owned()));
    c.finish(out)
}

/// Stylo `serialize_directional_border`: the width, style and color that differ from
/// `medium`, `none` and `currentcolor`, or the width when none does.
pub(super) fn directional(width: &str, style: &str, color: &str) -> String {
    let has_width = width != "medium";
    let has_style = style != "none";
    let has_color = color != "currentcolor";
    if !has_width && !has_style && !has_color {
        return width.to_owned();
    }
    words([
        if has_width { width } else { "" },
        if has_style { style } else { "" },
        if has_color { color } else { "" },
    ])
}

/// `border`: only when `border-image` is initial and all sides are equal. (`border-block`
/// and `border-inline` serialize their start side whatever the end side is, as Stylo does.)
pub(super) fn serialize_border(values: &[&str]) -> Option<String> {
    if values[12..] != BORDER_IMAGE_INITIAL {
        return None;
    }
    let sides: Vec<&[&str]> = values[..12].chunks(3).collect();
    if sides.iter().any(|side| *side != sides[0]) {
        return None;
    }
    Some(directional(sides[3][0], sides[3][1], sides[3][2]))
}

/// `border-image`: source, slice with optional `/ width` and `/ outset`, and repeat, in any
/// order of source, slice group and repeat.
pub(super) fn border_image(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let [mut outset, mut repeat, mut slice, mut source, mut width] =
        BORDER_IMAGE_INITIAL.map(|v| v.to_owned());
    let (mut parsed_slice, mut parsed_source, mut parsed_repeat) = (false, false, false);
    loop {
        if !parsed_slice && let Some(value) = c.longhand("border-image-slice", 5)? {
            parsed_slice = true;
            slice = value;
            let start = c.at;
            if c.delim('/') {
                let w = c.longhand("border-image-width", 4)?;
                let after_width = c.at;
                let o = if c.delim('/') {
                    let o = c.longhand("border-image-outset", 4)?;
                    if o.is_none() {
                        c.at = after_width;
                    }
                    o
                } else {
                    None
                };
                if w.is_none() && o.is_none() {
                    c.at = start;
                }
                if let Some(w) = w {
                    width = w;
                }
                if let Some(o) = o {
                    outset = o;
                }
            }
            continue;
        }
        if !parsed_source && let Some(value) = c.longhand("border-image-source", 1)? {
            parsed_source = true;
            source = value;
            continue;
        }
        if !parsed_repeat && let Some(value) = c.longhand("border-image-repeat", 2)? {
            parsed_repeat = true;
            repeat = value;
            continue;
        }
        break;
    }
    if !parsed_slice && !parsed_source && !parsed_repeat {
        return Err(Fail::Invalid);
    }
    c.finish(vec![outset, repeat, slice, source, width])
}

/// `border-image` from outset, repeat, slice, source and width: the parts that differ from
/// their initial values (the slice when a width or outset follows), or the source.
pub(super) fn serialize_border_image(values: &[&str]) -> String {
    let [outset, repeat, slice, source, width] =
        [values[0], values[1], values[2], values[3], values[4]];
    let has_source = source != BORDER_IMAGE_INITIAL[3];
    let has_slice = slice != BORDER_IMAGE_INITIAL[2];
    let has_outset = outset != BORDER_IMAGE_INITIAL[0];
    let has_width = width != BORDER_IMAGE_INITIAL[4];
    let has_repeat = repeat != BORDER_IMAGE_INITIAL[1];
    let has_any = has_source || has_slice || has_outset || has_width || has_repeat;
    let mut out = String::new();
    if has_source || !has_any {
        out.push_str(source);
        if !has_any {
            return out;
        }
    }
    let needs_slice = has_slice || has_width || has_outset;
    if needs_slice {
        if has_source {
            out.push(' ');
        }
        out.push_str(slice);
        if has_width || has_outset {
            out.push_str(" /");
            if has_width {
                out.push(' ');
                out.push_str(width);
            }
            if has_outset {
                out.push_str(" / ");
                out.push_str(outset);
            }
        }
    }
    if has_repeat {
        if has_source || needs_slice {
            out.push(' ');
        }
        out.push_str(repeat);
    }
    out
}

/// `outline`: a color, a style and a width in any order, at least one.
pub(super) fn outline(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let (mut color, mut style, mut width) = (None, None, None);
    loop {
        try_one!(color, c.longhand("outline-color", 1));
        try_one!(style, c.longhand("outline-style", 1));
        try_one!(width, c.longhand("outline-width", 1));
        break;
    }
    if color.is_none() && style.is_none() && width.is_none() {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        color.unwrap_or_else(|| "currentcolor".into()),
        style.unwrap_or_else(|| "none".into()),
        width.unwrap_or_else(|| "medium".into()),
    ])
}

/// `outline` from color, style and width: those not initial, in that order, or the style.
pub(super) fn serialize_outline(values: &[&str]) -> String {
    let (color, style, width) = (values[0], values[1], values[2]);
    let out = words([
        if color != "currentcolor" { color } else { "" },
        if style != "none" { style } else { "" },
        if width != "medium" { width } else { "" },
    ]);
    if out.is_empty() {
        style.to_owned()
    } else {
        out
    }
}

/// `columns`: `column-width` and `column-count` in any order, `auto` standing for either;
/// one or two values.
pub(super) fn columns(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let (mut count, mut width, mut autos) = (None, None, 0);
    loop {
        if c.ident("auto") {
            autos += 1;
            continue;
        }
        try_one!(count, c.longhand("column-count", 1));
        try_one!(width, c.longhand("column-width", 1));
        break;
    }
    let values = autos + usize::from(count.is_some()) + usize::from(width.is_some());
    if values == 0 || values > 2 {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        width.unwrap_or_else(|| "auto".into()),
        count.unwrap_or_else(|| "auto".into()),
    ])
}

/// `columns` from `column-width` and `column-count`.
pub(super) fn serialize_columns(values: &[&str]) -> String {
    let (width, count) = (values[0], values[1]);
    if width == "auto" {
        count.to_owned()
    } else if count == "auto" {
        width.to_owned()
    } else {
        format!("{width} {count}")
    }
}

/// `text-decoration`: line, style, color and thickness in any order, at least one.
pub(super) fn text_decoration(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let (mut line, mut style, mut color, mut thickness) = (None, None, None, None);
    loop {
        try_one!(line, c.longhand("text-decoration-line", 4));
        try_one!(style, c.longhand("text-decoration-style", 1));
        try_one!(color, c.longhand("text-decoration-color", 1));
        try_one!(thickness, c.longhand("text-decoration-thickness", 1));
        break;
    }
    if line.is_none() && style.is_none() && color.is_none() && thickness.is_none() {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        color.unwrap_or_else(|| "currentcolor".into()),
        line.unwrap_or_else(|| "none".into()),
        style.unwrap_or_else(|| "solid".into()),
        thickness.unwrap_or_else(|| "auto".into()),
    ])
}

/// `text-decoration` from color, line, style and thickness: the line unless it is `none`
/// next to other values, then the thickness, style and color that are not initial.
pub(super) fn serialize_text_decoration(values: &[&str]) -> String {
    let (color, line, style, thickness) = (values[0], values[1], values[2], values[3]);
    let solid = style == "solid";
    let current_color = color == "currentcolor";
    let auto_thickness = thickness == "auto";
    let write_line = (solid && current_color && auto_thickness) || line != "none";
    words([
        if write_line { line } else { "" },
        if auto_thickness { "" } else { thickness },
        if solid { "" } else { style },
        if current_color { "" } else { color },
    ])
}
