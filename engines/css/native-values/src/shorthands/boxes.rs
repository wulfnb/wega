//! Flex, white-space, list and vertical alignment shorthands.
//!
//! Ported from Stylo 0.22.0 `properties/shorthands.rs` (`flex`, `flex_flow`, `white_space`,
//! `list_style`, `vertical_align`; MPL-2.0).
use super::{Cursor, Fail, Out, try_one, words};

/// `flex`: `none`, or `<flex-grow> <flex-shrink>?` and `<flex-basis>` in either order, at
/// least one; omitted, grow and shrink are `1` and the basis `0%`.
pub(super) fn flex(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    if c.ident("none") {
        return c.finish(vec!["0".into(), "0".into(), "auto".into()]);
    }
    let (mut grow, mut shrink, mut basis) = (None, None, None);
    loop {
        if grow.is_none()
            && let Some(g) = c.longhand("flex-grow", 1)?
        {
            grow = Some(g);
            shrink = c.longhand("flex-shrink", 1)?;
            continue;
        }
        try_one!(basis, c.longhand("flex-basis", 1));
        break;
    }
    if grow.is_none() && basis.is_none() {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        grow.unwrap_or_else(|| "1".into()),
        shrink.unwrap_or_else(|| "1".into()),
        basis.unwrap_or_else(|| "0%".into()),
    ])
}

/// `flex-flow`: `flex-direction` and `flex-wrap` in either order, at least one.
pub(super) fn flex_flow(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let (mut direction, mut wrap) = (None, None);
    loop {
        try_one!(direction, c.longhand("flex-direction", 1));
        try_one!(wrap, c.longhand("flex-wrap", 2));
        break;
    }
    if direction.is_none() && wrap.is_none() {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        direction.unwrap_or_else(|| "row".into()),
        wrap.unwrap_or_else(|| "nowrap".into()),
    ])
}

/// `flex-flow` from direction and wrap: the wrap alone after the initial direction.
pub(super) fn serialize_flex_flow(values: &[&str]) -> String {
    let (direction, wrap) = (values[0], values[1]);
    if direction == "row" && wrap != "nowrap" {
        wrap.to_owned()
    } else if wrap != "nowrap" {
        format!("{direction} {wrap}")
    } else {
        direction.to_owned()
    }
}

/// `white-space`: `normal`, `pre`, `pre-wrap` or `pre-line` alone, or `text-wrap-mode` and
/// `white-space-collapse` in either order, at least one.
pub(super) fn white_space(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    for (keyword, mode, collapse) in [
        ("normal", "wrap", "collapse"),
        ("pre", "nowrap", "preserve"),
        ("pre-wrap", "wrap", "preserve"),
        ("pre-line", "wrap", "preserve-breaks"),
    ] {
        if c.ident(keyword) {
            return c.finish(vec![mode.into(), collapse.into()]);
        }
    }
    let (mut mode, mut collapse) = (None, None);
    loop {
        try_one!(mode, c.longhand("text-wrap-mode", 1));
        try_one!(collapse, c.longhand("white-space-collapse", 1));
        break;
    }
    if mode.is_none() && collapse.is_none() {
        return Err(Fail::Invalid);
    }
    c.finish(vec![
        mode.unwrap_or_else(|| "wrap".into()),
        collapse.unwrap_or_else(|| "collapse".into()),
    ])
}

/// `white-space` from `text-wrap-mode` and `white-space-collapse`: a legacy keyword when one
/// matches, else the values that are not initial.
pub(super) fn serialize_white_space(values: &[&str]) -> String {
    let (mode, collapse) = (values[0], values[1]);
    match (mode, collapse) {
        ("wrap", "collapse") => return "normal".into(),
        ("wrap", "preserve") => return "pre-wrap".into(),
        ("wrap", "preserve-breaks") => return "pre-line".into(),
        ("nowrap", "preserve") => return "pre".into(),
        _ => {}
    }
    words([
        if collapse != "collapse" { collapse } else { "" },
        if mode != "wrap" { mode } else { "" },
    ])
}

/// `list-style`: position, image and type in any order; `none` sets whichever of image and
/// type is not given.
pub(super) fn list_style(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let mut nones = 0;
    let (mut image, mut position, mut kind) = (None, None, None);
    loop {
        if c.ident("none") {
            nones += 1;
            if nones > 2 {
                return Err(Fail::Invalid);
            }
            continue;
        }
        try_one!(image, c.longhand("list-style-image", 1));
        try_one!(position, c.longhand("list-style-position", 1));
        // The type accepts any identifier (a counter style), so it is tried last.
        try_one!(kind, c.longhand("list-style-type", 1));
        break;
    }
    let parsed_any = nones > 0 || image.is_some() || position.is_some() || kind.is_some();
    if !parsed_any {
        return Err(Fail::Invalid);
    }
    let position = position.unwrap_or_else(|| "outside".into());
    let none = || "none".to_owned();
    let (image, kind) = match (nones, kind, image) {
        (2, None, None) => (none(), none()),
        (1, None, Some(image)) => (image, none()),
        (1, Some(kind), None) => (none(), kind),
        (1, None, None) => (none(), none()),
        (0, kind, image) => (
            image.unwrap_or_else(none),
            kind.unwrap_or_else(|| "disc".into()),
        ),
        _ => return Err(Fail::Invalid),
    };
    c.finish(vec![position, image, kind])
}

/// `list-style` from position, image and type: those not initial (the position also before
/// a counter style named `outside`), or the position.
pub(super) fn serialize_list_style(values: &[&str]) -> String {
    let (position, image, kind) = (values[0], values[1], values[2]);
    let out = words([
        if position != "outside" || kind == "outside" {
            position
        } else {
            ""
        },
        if image != "none" { image } else { "" },
        if kind != "disc" { kind } else { "" },
    ]);
    if out.is_empty() {
        position.to_owned()
    } else {
        out
    }
}

/// `vertical-align`: `baseline-source` (not `auto`), `alignment-baseline` and
/// `baseline-shift` in any order, at least one.
pub(super) fn vertical_align(value: &str) -> Out<Vec<String>> {
    let mut c = Cursor::new(value)?;
    let (mut source, mut alignment, mut shift) = (None, None, None);
    loop {
        if source.is_none()
            && let Some(keyword) = ["first", "last"].into_iter().find(|k| c.ident(k))
        {
            source = Some(keyword.to_owned());
            continue;
        }
        try_one!(alignment, c.longhand("alignment-baseline", 1));
        try_one!(shift, c.longhand("baseline-shift", 1));
        break;
    }
    if source.is_none() && alignment.is_none() && shift.is_none() {
        return Err(Fail::Invalid);
    }
    // Longhand order: alignment-baseline, baseline-shift, baseline-source.
    c.finish(vec![
        alignment.unwrap_or_else(|| "baseline".into()),
        shift.unwrap_or_else(|| "0px".into()),
        source.unwrap_or_else(|| "auto".into()),
    ])
}

/// `vertical-align` from alignment-baseline, baseline-shift and baseline-source.
pub(super) fn serialize_vertical_align(values: &[&str]) -> String {
    let (alignment, shift, source) = (values[0], values[1], values[2]);
    let out = words([
        if source != "auto" { source } else { "" },
        if alignment != "baseline" {
            alignment
        } else {
            ""
        },
        if shift != "0px" { shift } else { "" },
    ]);
    if out.is_empty() {
        alignment.to_owned()
    } else {
        out
    }
}
