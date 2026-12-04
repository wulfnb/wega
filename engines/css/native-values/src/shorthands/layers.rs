//! Layered shorthands: `background`, `background-position`, `mask` and `mask-position`.
//!
//! Ported from Stylo 0.22.0 `properties/shorthands.rs` (`background`,
//! `background_position`, `mask`, `mask_position`), with `<position>` from
//! `values/specified/position.rs` and `<bg-size>` from `values/specified/background.rs`
//! (MPL-2.0).
use super::{Cursor, Fail, Out, layers, refine, row, split_commas, try_one, words};
use wega_css_specified::{length_percentage, position_xy, serialize_position as position_css};

/// The initial `background-color` (Stylo `Color::transparent()`, which has no authored
/// keyword, so `transparent` written by an author differs from it).
const TRANSPARENT: &str = "rgba(0, 0, 0, 0)";

/// The longest run of components (at most four) that is a `<position>`: its horizontal and
/// vertical components, consumed.
fn parse_position(c: &mut Cursor, three_value: bool) -> Out<Option<(String, String)>> {
    let available = c.parts.len() - c.at;
    for count in (1..=available.min(4)).rev() {
        let text = c.parts[c.at..c.at + count].join(" ");
        match position_xy(&text, three_value) {
            Ok(Some(xy)) => {
                c.at += count;
                return Ok(Some(xy));
            }
            Ok(None) => {}
            Err(_) => return Err(Fail::Unported),
        }
    }
    Ok(None)
}

/// `<bg-size>` (Stylo `BackgroundSize::parse`): a width and an optional height, each `auto`
/// or a non-negative length-percentage, or `cover` or `contain`.
fn parse_size(c: &mut Cursor) -> Out<Option<String>> {
    let part = |text: &str| {
        let parsed = length_percentage(text, &["auto"], false, true);
        refine("LengthPercentageOrAuto", text, parsed)
    };
    if let Some(width) = c.with(1, part)? {
        let height = c.with(1, part)?.unwrap_or_else(|| "auto".into());
        // The height is written unless both are `auto`.
        return Ok(Some(if width == "auto" && height == "auto" {
            width
        } else {
            format!("{width} {height}")
        }));
    }
    for keyword in ["cover", "contain"] {
        if c.ident(keyword) {
            return Ok(Some(keyword.into()));
        }
    }
    Ok(None)
}

/// `/ <bg-size>` after a position, or nothing consumed.
fn parse_slash_size(c: &mut Cursor) -> Out<Option<String>> {
    let start = c.at;
    if c.delim('/') {
        if let Some(size) = parse_size(c)? {
            return Ok(Some(size));
        }
        c.at = start;
    }
    Ok(None)
}

/// `background`: comma-separated layers, the color only in the last.
pub(super) fn background(value: &str) -> Out<Vec<String>> {
    let items = split_commas(value).ok_or(Fail::Invalid)?;
    let mut color = None;
    // Position x, position y, repeat, attachment, image, size, origin, clip.
    let mut lists: [Vec<String>; 8] = Default::default();
    for item in &items {
        if color.is_some() {
            return Err(Fail::Invalid);
        }
        let mut c = Cursor::new(item)?;
        let (mut image, mut position, mut size, mut repeat) = (None, None, None, None);
        let (mut attachment, mut origin, mut clip) = (None, None, None);
        loop {
            try_one!(color, c.longhand("background-color", 1));
            if position.is_none()
                && let Some(xy) = parse_position(&mut c, true)?
            {
                position = Some(xy);
                size = parse_slash_size(&mut c)?;
                continue;
            }
            try_one!(image, c.longhand("background-image", 1));
            try_one!(repeat, c.longhand("background-repeat", 2));
            try_one!(attachment, c.longhand("background-attachment", 1));
            try_one!(origin, c.longhand("background-origin", 1));
            try_one!(clip, c.longhand("background-clip", 1));
            break;
        }
        if c.at == 0 {
            return Err(Fail::Invalid);
        }
        c.finish(())?;
        if clip.is_none() {
            clip.clone_from(&origin);
        }
        let (x, y) = position.unwrap_or_else(|| ("0%".into(), "0%".into()));
        let layer = [
            x,
            y,
            repeat.unwrap_or_else(|| "repeat".into()),
            attachment.unwrap_or_else(|| "scroll".into()),
            image.unwrap_or_else(|| "none".into()),
            size.unwrap_or_else(|| "auto".into()),
            origin.unwrap_or_else(|| "padding-box".into()),
            clip.unwrap_or_else(|| "border-box".into()),
        ];
        for (list, value) in lists.iter_mut().zip(layer) {
            list.push(value);
        }
    }
    let mut out = vec![color.unwrap_or_else(|| TRANSPARENT.into())];
    out.extend(lists.iter().map(|l| l.join(", ")));
    Ok(out)
}

/// `background` from color, position x and y, repeat, attachment, image, size, origin and
/// clip: per layer, the values that are not initial (the color in the last layer), or the
/// image.
pub(super) fn serialize_background(values: &[&str]) -> Option<String> {
    let color = values[0];
    let lists = layers(&values[1..])?;
    let len = lists[0].len();
    let mut out = Vec::new();
    for i in 0..len {
        let [x, y, repeat, attachment, image, size, origin, clip] = row(&lists, i);
        let mut position = String::new();
        if x != "0%" || y != "0%" || size != "auto" {
            position = position_css(x, y);
            if size != "auto" {
                position = format!("{position} / {size}");
            }
        }
        let boxes = origin != "padding-box" || clip != "border-box";
        let layer = words([
            if image != "none" { image } else { "" },
            &position,
            if repeat != "repeat" { repeat } else { "" },
            if attachment != "scroll" {
                attachment
            } else {
                ""
            },
            if boxes { origin } else { "" },
            if boxes && clip != origin { clip } else { "" },
            if i == len - 1 && color != TRANSPARENT {
                color
            } else {
                ""
            },
        ]);
        out.push(if layer.is_empty() {
            image.to_owned()
        } else {
            layer
        });
    }
    Some(out.join(", "))
}

/// `background-position` and `mask-position`: comma-separated positions, each set as the
/// `-x` and `-y` longhands. `three_value` allows the three-value syntax (backgrounds only).
pub(super) fn position(value: &str, three_value: bool) -> Out<Vec<String>> {
    let items = split_commas(value).ok_or(Fail::Invalid)?;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for item in &items {
        match position_xy(item, three_value) {
            Ok(Some((x, y))) => {
                xs.push(x);
                ys.push(y);
            }
            Ok(None) => return Err(Fail::Invalid),
            Err(_) => return Err(Fail::Unported),
        }
    }
    Ok(vec![xs.join(", "), ys.join(", ")])
}

/// `background-position` and `mask-position` from their `-x` and `-y` lists.
pub(super) fn serialize_position(values: &[&str]) -> Option<String> {
    let lists = layers(values)?;
    let positions: Vec<String> = lists[0]
        .iter()
        .zip(&lists[1])
        .map(|(x, y)| position_css(x, y))
        .collect();
    Some(positions.join(", "))
}

/// `mask`: comma-separated layers.
pub(super) fn mask(value: &str) -> Out<Vec<String>> {
    let items = split_commas(value).ok_or(Fail::Invalid)?;
    // Mode, repeat, clip, origin, composite, position x, position y, size, image.
    let mut lists: [Vec<String>; 9] = Default::default();
    for item in &items {
        let mut c = Cursor::new(item)?;
        let (mut image, mut mode, mut position, mut size, mut repeat) =
            (None, None, None, None, None);
        let (mut origin, mut clip, mut composite) = (None, None, None);
        loop {
            try_one!(image, c.longhand("mask-image", 1));
            if position.is_none()
                && let Some(xy) = parse_position(&mut c, false)?
            {
                position = Some(xy);
                size = parse_slash_size(&mut c)?;
                continue;
            }
            try_one!(repeat, c.longhand("mask-repeat", 2));
            try_one!(origin, c.longhand("mask-origin", 1));
            try_one!(clip, c.longhand("mask-clip", 1));
            try_one!(composite, c.longhand("mask-composite", 1));
            try_one!(mode, c.longhand("mask-mode", 1));
            break;
        }
        if c.at == 0 {
            return Err(Fail::Invalid);
        }
        c.finish(())?;
        if clip.is_none() {
            clip.clone_from(&origin);
        }
        let (x, y) = position.unwrap_or_else(|| ("0%".into(), "0%".into()));
        let layer = [
            mode.unwrap_or_else(|| "match-source".into()),
            repeat.unwrap_or_else(|| "repeat".into()),
            clip.unwrap_or_else(|| "border-box".into()),
            origin.unwrap_or_else(|| "border-box".into()),
            composite.unwrap_or_else(|| "add".into()),
            x,
            y,
            size.unwrap_or_else(|| "auto".into()),
            image.unwrap_or_else(|| "none".into()),
        ];
        for (list, value) in lists.iter_mut().zip(layer) {
            list.push(value);
        }
    }
    Ok(lists.iter().map(|l| l.join(", ")).collect())
}

/// `mask` from mode, repeat, clip, origin, composite, position x and y, size and image.
pub(super) fn serialize_mask(values: &[&str]) -> Option<String> {
    let lists = layers(values)?;
    let mut out = String::new();
    for i in 0..lists[0].len() {
        let [mode, repeat, clip, origin, composite, x, y, size, image] = row(&lists, i);
        if i > 0 {
            out.push_str(", ");
        }
        let has_image = image != "none";
        let has_mode = mode != "match-source";
        let has_size = size != "auto";
        let has_repeat = repeat != "repeat";
        let has_composite = composite != "add";
        let has_other = has_image || has_mode || has_size || has_repeat || has_composite;
        let has_position = x != "0%" || y != "0%";
        let has_origin = origin != "border-box";
        let has_clip = clip != "border-box";
        if !has_other && !has_position && !has_origin && !has_clip {
            // Stylo returns here, leaving out any later layers.
            out.push_str(image);
            return Some(out);
        }
        let mut position = String::new();
        if has_position || has_size {
            position = position_css(x, y);
            if has_size {
                position = format!("{position} / {size}");
            }
        }
        out.push_str(&words([
            if has_image { image } else { "" },
            &position,
            if has_repeat { repeat } else { "" },
            if has_origin || has_clip { origin } else { "" },
            if has_clip && clip != origin { clip } else { "" },
            if has_composite { composite } else { "" },
            if has_mode { mode } else { "" },
        ]));
    }
    Some(out)
}
