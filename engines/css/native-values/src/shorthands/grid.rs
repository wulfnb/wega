//! `grid-template` and `grid`, ported from Stylo `properties/shorthands.rs`
//! (`grid_template::parse_grid_template`, `serialize_grid_template`, `grid::parse_value`
//! and its `ToCss`) (MPL-2.0). `subgrid` and `masonry` are behind preferences the Servo
//! build leaves off.
use super::{Fail, Out};
use cssparser::{Parser, Token};
use wega_css_layout_values::{
    AreaRows, GridFail, TrackList, TrackValue, grid_auto_flow, grid_template, implicit_tracks,
    line_names, names_css, track_list, track_size,
};
use wega_css_specified::{Specified, components, single_token};

impl From<GridFail> for Fail {
    fn from(fail: GridFail) -> Self {
        match fail {
            GridFail::Invalid => Fail::Invalid,
            GridFail::Unported => Fail::Unported,
        }
    }
}

fn specified(value: Specified) -> Out<String> {
    match value {
        Specified::Parsed(Some(v)) => Ok(v),
        Specified::Parsed(None) => Err(Fail::Invalid),
        Specified::Unported => Err(Fail::Unported),
    }
}

fn is_ident(part: &str, keyword: &str) -> bool {
    matches!(single_token(part), Some(Token::Ident(i)) if i.eq_ignore_ascii_case(keyword))
}

fn is_slash(part: &str) -> bool {
    matches!(single_token(part), Some(Token::Delim('/')))
}

fn string(part: &str) -> Option<String> {
    match single_token(part) {
        Some(Token::QuotedString(s)) => Some(s.to_string()),
        _ => None,
    }
}

/// `[<line-names>]` if `part` is one; invalid names are an error.
fn names(part: Option<&String>) -> Out<Option<Vec<String>>> {
    match part.and_then(|p| line_names(p)) {
        Some(names) => Ok(Some(names?)),
        None => Ok(None),
    }
}

/// `grid-template`: rows, columns and areas (Stylo `parse_grid_template`).
fn parse_template(parts: &[String]) -> Out<[String; 3]> {
    if let [only] = parts
        && is_ident(only, "none")
    {
        return Ok(["none".into(), "none".into(), "none".into()]);
    }
    let mut at = 0;
    let first = names(parts.first())?;
    at += usize::from(first.is_some());
    let first = first.unwrap_or_default();
    let mut rows = AreaRows::default();
    let starts_areas = parts
        .get(at)
        .and_then(|p| string(p))
        .is_some_and(|s| rows.push(&s));
    if !starts_areas {
        // `<track-list> / <track-list>`, or `none` on either side.
        let slash = parts
            .iter()
            .position(|p| is_slash(p))
            .ok_or(Fail::Invalid)?;
        let left = &parts[at..slash];
        let rows = if let [only] = left
            && is_ident(only, "none")
        {
            // Stylo drops line names before `none`.
            "none".to_owned()
        } else {
            let mut list = track_list(&left.join(" "))?;
            if !first.is_empty() {
                if !list.values[0].names.is_empty() {
                    return Err(Fail::Invalid);
                }
                list.values[0].names = first;
            }
            list.to_css()
        };
        let columns = specified(grid_template(&parts[slash + 1..].join(" ")))?;
        return Ok([rows, columns, "none".into()]);
    }
    at += 1;
    let mut values: Vec<TrackValue> = Vec::new();
    let mut before = first;
    loop {
        let size = match parts.get(at).map(|p| track_size(p)) {
            Some(Ok((size, _))) => {
                at += 1;
                size
            }
            Some(Err(GridFail::Unported)) => return Err(Fail::Unported),
            _ => "auto".to_owned(),
        };
        values.push(TrackValue {
            names: std::mem::take(&mut before),
            css: size,
            repeat: false,
        });
        let mut after = names(parts.get(at))?.unwrap_or_default();
        at += usize::from(parts.get(at).is_some_and(|p| line_names(p).is_some()));
        let more = names(parts.get(at))?;
        at += usize::from(more.is_some());
        let next_row = parts
            .get(at)
            .and_then(|p| string(p))
            .is_some_and(|s| rows.push(&s));
        if next_row {
            at += 1;
            after.extend(more.unwrap_or_default());
            before = after;
            continue;
        }
        if more.is_some() {
            return Err(Fail::Invalid);
        }
        before = after;
        break;
    }
    let rows_list = TrackList {
        values,
        trailing: before,
    };
    let columns = match parts.get(at) {
        None => "none".to_owned(),
        Some(p) if is_slash(p) => {
            let list = track_list(&parts[at + 1..].join(" "))?;
            if !list.is_explicit() {
                return Err(Fail::Invalid);
            }
            list.to_css()
        }
        Some(_) => return Err(Fail::Invalid),
    };
    Ok([rows_list.to_css(), columns, rows.strings().join(" ")])
}

pub(super) fn grid_template_shorthand(value: &str) -> Out<Vec<String>> {
    let parts = components(value).ok_or(Fail::Invalid)?;
    Ok(parse_template(&parts)?.into())
}

/// `auto-flow` and `dense` in either order, at most two words, `auto-flow` required:
/// the `grid-auto-flow` value and the words consumed.
fn auto_flow(parts: &[String], row: bool) -> Out<(String, usize)> {
    let (mut flow, mut dense, mut used) = (false, false, 0);
    for part in parts.iter().take(2) {
        if is_ident(part, "auto-flow") {
            flow = true;
        } else if is_ident(part, "dense") {
            dense = true;
        } else {
            break;
        }
        used += 1;
    }
    if !flow {
        return Err(Fail::Invalid);
    }
    let words = match (row, dense) {
        (true, false) => "row",
        (true, true) => "row dense",
        (false, false) => "column",
        (false, true) => "column dense",
    };
    Ok((specified(grid_auto_flow(words))?, used))
}

/// Implicit tracks from `parts`, `auto` when there are none.
fn implicit(parts: &[String]) -> Out<String> {
    if parts.is_empty() {
        return Ok("auto".into());
    }
    specified(implicit_tracks(&parts.join(" ")))
}

/// `grid`: a `grid-template`, or one axis' template with `auto-flow` on the other.
pub(super) fn grid(value: &str) -> Out<Vec<String>> {
    let parts = components(value).ok_or(Fail::Invalid)?;
    let auto = || "auto".to_owned();
    match parse_template(&parts) {
        Ok([rows, columns, areas]) => {
            return Ok(vec![rows, columns, areas, auto(), auto(), "row".into()]);
        }
        Err(Fail::Unported) => return Err(Fail::Unported),
        Err(Fail::Invalid) => {}
    }
    let slash = parts
        .iter()
        .position(|p| is_slash(p))
        .ok_or(Fail::Invalid)?;
    let (left, right) = (&parts[..slash], &parts[slash + 1..]);
    match grid_template(&left.join(" ")) {
        // `<template-rows> / auto-flow && dense? <auto-columns>?`
        Specified::Parsed(Some(rows)) => {
            let (flow, used) = auto_flow(right, false)?;
            let columns = implicit(&right[used..])?;
            Ok(vec![
                rows,
                "none".into(),
                "none".into(),
                auto(),
                columns,
                flow,
            ])
        }
        Specified::Unported => Err(Fail::Unported),
        // `auto-flow && dense? <auto-rows>? / <template-columns>`
        Specified::Parsed(None) => {
            let (flow, used) = auto_flow(left, true)?;
            let rows = implicit(&left[used..])?;
            let columns = specified(grid_template(&right.join(" ")))?;
            Ok(vec![
                "none".into(),
                columns,
                "none".into(),
                rows,
                auto(),
                flow,
            ])
        }
    }
}

/// The quoted strings of a `grid-template-areas` value.
fn area_strings(areas: &str) -> Vec<String> {
    let mut parser = Parser::new(areas);
    let mut out = Vec::new();
    while let Ok(token) = parser.next() {
        if let Token::QuotedString(s) = token {
            let mut css = String::new();
            if cssparser::serialize_string(s, &mut css).is_ok() {
                out.push(css);
            }
        }
    }
    out
}

/// `grid-template` from its longhands (Stylo `serialize_grid_template`); `None` when they
/// cannot be expressed.
pub(super) fn serialize_template(rows: &str, columns: &str, areas: &str) -> Option<String> {
    if areas == "none" {
        if rows == "none" && columns == "none" {
            return Some("none".into());
        }
        return Some(format!("{rows} / {columns}"));
    }
    let strings = area_strings(areas);
    let list = track_list(rows).ok()?;
    if strings.len() != list.values.len() || !list.is_explicit() {
        return None;
    }
    let columns_list = match columns {
        "none" => None,
        _ => Some(track_list(columns).ok().filter(TrackList::is_explicit)?),
    };
    let mut out = String::new();
    for (i, (string, value)) in strings.iter().zip(&list.values).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if !value.names.is_empty() {
            out.push_str(&names_css(&value.names));
            out.push(' ');
        }
        out.push_str(string);
        if value.css != "auto" {
            out.push(' ');
            out.push_str(&value.css);
        }
    }
    if !list.trailing.is_empty() {
        out.push(' ');
        out.push_str(&names_css(&list.trailing));
    }
    if let Some(columns) = columns_list {
        out.push_str(" / ");
        out.push_str(&columns.to_css());
    }
    Some(out)
}

/// `grid` from its longhands, in the shorthand's order.
pub(super) fn serialize_grid(v: &[&str]) -> Option<String> {
    let [rows, columns, areas, auto_rows, auto_columns, flow] = v else {
        return None;
    };
    if *auto_rows == "auto" && *auto_columns == "auto" && *flow == "row" {
        return serialize_template(rows, columns, areas);
    }
    if *areas != "none" {
        return None;
    }
    let explicit = |list: &str| list == "none" || track_list(list).is_ok_and(|l| l.is_explicit());
    let dense = flow.ends_with("dense");
    let mut out = String::new();
    if flow.starts_with("column") {
        if *auto_rows != "auto" || *columns != "none" || !explicit(rows) {
            return None;
        }
        out.push_str(rows);
        out.push_str(" / auto-flow");
        if dense {
            out.push_str(" dense");
        }
        if *auto_columns != "auto" {
            out.push(' ');
            out.push_str(auto_columns);
        }
        return Some(out);
    }
    if *auto_columns != "auto" || *rows != "none" || !explicit(columns) {
        return None;
    }
    out.push_str("auto-flow");
    if dense {
        out.push_str(" dense");
    }
    if *auto_rows != "auto" {
        out.push(' ');
        out.push_str(auto_rows);
    }
    out.push_str(" / ");
    out.push_str(columns);
    Some(out)
}
