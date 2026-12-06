//! Box-side and two-axis shorthands: the generated `four_sides` and `two_properties` kinds,
//! `border-radius`, `gap`, `place-*` and the grid placement shorthands.
//!
//! Ported from Stylo 0.22.0 `properties/helpers.mako.rs` (`four_sides_shorthand`,
//! `two_properties_shorthand`), `values/generics/rect.rs` (`Rect::parse_with`, `ToCss for
//! Rect`), `values/generics/border.rs` (`BorderRadius::serialize_rects`) and
//! `properties/shorthands.rs` (`border_radius`, `gap`, `place_*`, `grid_row`, `grid_column`,
//! `grid_area`; MPL-2.0).
use super::{Cursor, Fail, Out, refine, whole};
use wega_css_specified::{
    CalcKind, Specified, components, length_percentage, math_function, single_token,
};

/// `Rect::parse_with`: one to four values for top, right, bottom and left.
fn parse_rect(
    c: &mut Cursor,
    parse: impl Fn(&mut Cursor) -> Out<Option<String>>,
) -> Out<[String; 4]> {
    let first = parse(c)?.ok_or(Fail::Invalid)?;
    let Some(second) = parse(c)? else {
        return Ok([first.clone(), first.clone(), first.clone(), first]);
    };
    let Some(third) = parse(c)? else {
        return Ok([first.clone(), second.clone(), first, second]);
    };
    let Some(fourth) = parse(c)? else {
        return Ok([first, second.clone(), third, second]);
    };
    Ok([first, second, third, fourth])
}

/// A `four_sides` shorthand whose longhands all have the type of `longhand`.
pub(super) fn four_sides(longhand: &str, value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let rect = parse_rect(&mut c, |c| c.longhand(longhand, 1))?;
    c.finish(rect.to_vec())
}

/// `ToCss for Rect`: top, then right, bottom and left as far as needed.
pub(super) fn rect(top: &str, right: &str, bottom: &str, left: &str) -> String {
    let same_vertical = top == bottom;
    let same_horizontal = right == left;
    if same_vertical && same_horizontal && top == right {
        top.to_owned()
    } else if same_vertical && same_horizontal {
        format!("{top} {right}")
    } else if same_horizontal {
        format!("{top} {right} {bottom}")
    } else {
        format!("{top} {right} {bottom} {left}")
    }
}

/// A `two_properties` shorthand: the first value, and a second one that defaults to it.
pub(super) fn two_properties(longhand: &str, value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let first = c.require(longhand, 1)?;
    let second = c.longhand(longhand, 1)?.unwrap_or_else(|| first.clone());
    c.finish(vec![first, second])
}

/// The first value, then the second if it differs.
pub(super) fn pair(first: &str, second: &str) -> String {
    if first == second {
        first.to_owned()
    } else {
        format!("{first} {second}")
    }
}

/// `gap`: `row-gap`, then a `column-gap` that defaults to it.
pub(super) fn gap(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let row = c.require("row-gap", 1)?;
    let column = c.longhand("column-gap", 1)?.unwrap_or_else(|| row.clone());
    c.finish(vec![row, column])
}

/// `place-content`, `place-self` and `place-items`: the `align-*` value (block axis), then
/// the `justify-*` value (inline axis), which defaults to the first. For `place-content`, a
/// `<baseline-position>` is not valid on the inline axis, so it defaults to `start`.
pub(super) fn place(longhands: &[&str], value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let align = c.require(longhands[0], 2)?;
    let justify = match c.longhand(longhands[1], 2)? {
        Some(justify) => justify,
        None if longhands[0] == "align-content"
            && (align == "baseline" || align == "last baseline") =>
        {
            "start".to_owned()
        }
        None => align.clone(),
    };
    c.finish(vec![align, justify])
}

/// A corner radius length (`NonNegativeLengthPercentage`).
fn radius(c: &mut Cursor) -> Out<Option<String>> {
    c.with(1, |text| {
        let parsed = match length_percentage(text, &[], false, true) {
            Specified::Unported => math_function(text, CalcKind::LengthPercentage),
            parsed => parsed,
        };
        refine("NonNegativeLengthPercentage", text, parsed)
    })
}

/// `border-radius` (Stylo `BorderRadius::parse`): one to four widths, then optionally `/`
/// and one to four heights.
pub(super) fn border_radius(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let widths = parse_rect(&mut c, radius)?;
    let heights = if c.delim('/') {
        parse_rect(&mut c, radius)?
    } else {
        widths.clone()
    };
    // Each corner is a `Size2D`, its height written only when it differs.
    let corners = widths
        .iter()
        .zip(&heights)
        .map(|(w, h)| pair(w, h))
        .collect();
    c.finish(corners)
}

/// `border-radius` from its corners (top-left, top-right, bottom-right, bottom-left), each
/// `width [height]`.
pub(super) fn serialize_border_radius(values: &[&str]) -> Option<String> {
    let mut widths = Vec::new();
    let mut heights = Vec::new();
    for value in values {
        let parts = components(value)?;
        let (w, h) = match parts.as_slice() {
            [w] => (w.clone(), w.clone()),
            [w, h] => (w.clone(), h.clone()),
            _ => return None,
        };
        widths.push(w);
        heights.push(h);
    }
    let widths_css = rect(&widths[0], &widths[1], &widths[2], &widths[3]);
    if widths == heights {
        return Some(widths_css);
    }
    let heights_css = rect(&heights[0], &heights[1], &heights[2], &heights[3]);
    Some(format!("{widths_css} / {heights_css}"))
}

/// The `/`-separated `<grid-line>` values of a grid placement shorthand, each serialized
/// as `grid-row-start` serializes it, or invalid when there are more than `max`.
fn grid_lines(value: &str, max: usize) -> Out<Vec<String>> {
    let parts = components(value).ok_or(Fail::Invalid)?;
    let mut segments: Vec<Vec<String>> = vec![Vec::new()];
    for part in parts {
        if matches!(single_token(&part), Some(cssparser::Token::Delim('/'))) {
            segments.push(Vec::new());
        } else if let Some(last) = segments.last_mut() {
            last.push(part);
        }
    }
    if segments.len() > max {
        return Err(Fail::Invalid);
    }
    segments
        .iter()
        .map(|segment| {
            if segment.is_empty() {
                return Err(Fail::Invalid);
            }
            whole("grid-row-start", &segment.join(" "))
        })
        .collect()
}

/// Whether a serialized `<grid-line>` is a lone `<custom-ident>` (Stylo `is_ident_only`).
fn ident_only(line: &str) -> bool {
    matches!(single_token(line), Some(cssparser::Token::Ident(_))) && line != "auto"
}

/// The line an omitted end line takes from `line` (Stylo `line_with_ident_from`): the same
/// name when `line` is a name, else `auto`.
fn omitted_from(line: &str) -> String {
    if ident_only(line) {
        line.to_owned()
    } else {
        "auto".to_owned()
    }
}

/// `GridLine::can_omit`: whether `other` can be left out after `line`.
fn can_omit(line: &str, other: &str) -> bool {
    if ident_only(line) {
        line == other
    } else {
        other == "auto"
    }
}

/// `grid-row` and `grid-column`: a start line and an optional `/ end` line.
pub(super) fn grid_line_pair(value: &str) -> Out<Vec<String>> {
    let lines = grid_lines(value, 2)?;
    let end = lines
        .get(1)
        .cloned()
        .unwrap_or_else(|| omitted_from(&lines[0]));
    Ok(vec![lines[0].clone(), end])
}

pub(super) fn serialize_grid_line_pair(start: &str, end: &str) -> String {
    if can_omit(start, end) {
        start.to_owned()
    } else {
        format!("{start} / {end}")
    }
}

/// `grid-area`: row-start, column-start, row-end and column-end, separated by `/`; omitted
/// lines take their name from the opposite start line.
pub(super) fn grid_area(value: &str) -> Out<Vec<String>> {
    let lines = grid_lines(value, 4)?;
    let row_start = lines[0].clone();
    let column_start = lines
        .get(1)
        .cloned()
        .unwrap_or_else(|| omitted_from(&row_start));
    let row_end = lines
        .get(2)
        .cloned()
        .unwrap_or_else(|| omitted_from(&row_start));
    let column_end = lines
        .get(3)
        .cloned()
        .unwrap_or_else(|| omitted_from(&column_start));
    // Longhand order: row-start, row-end, column-start, column-end.
    Ok(vec![row_start, row_end, column_start, column_end])
}

/// `grid-area` from row-start, row-end, column-start and column-end.
pub(super) fn serialize_grid_area(values: &[&str]) -> String {
    let (row_start, row_end, column_start, column_end) =
        (values[0], values[1], values[2], values[3]);
    let mut trailing = 3;
    if can_omit(column_start, column_end) {
        trailing -= 1;
        if can_omit(row_start, row_end) {
            trailing -= 1;
            if can_omit(row_start, column_start) {
                trailing -= 1;
            }
        }
    }
    let mut out = row_start.to_owned();
    for value in [column_start, row_end, column_end].iter().take(trailing) {
        out.push_str(" / ");
        out.push_str(value);
    }
    out
}
