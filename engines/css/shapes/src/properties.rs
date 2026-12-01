//! The longhands: `clip-path`, `offset-path` (with `ray()`) and `d`.
//!
//! Ported from Stylo `values/specified/basic_shape.rs` (`Parse for ClipPath`,
//! `parse_shape_or_box`), `values/generics/basic_shape.rs` (`GenericClipPath`,
//! `ShapeGeometryBox`, `ShapeBox`), `values/specified/motion.rs` (`Parse for OffsetPath`,
//! `OffsetPathFunction`, `RayFunction`, `CoordBox`), `values/generics/motion.rs` (their
//! `ToCss`) and `values/specified/svg.rs` (`DProperty`), MPL-2.0.
use crate::parse::{Cx, R, angle, invalid, keyword, run, url, word};
use crate::position::position;
use crate::shapes::{ShapeType, basic_shape};
use crate::svg_path::path_data;
use cssparser::Parser;
use wega_css_specified::Specified;

/// `<geometry-box>` keywords (Stylo `ShapeGeometryBox`, `ShapeBox`).
const GEOMETRY_BOXES: &[&str] = &[
    "margin-box",
    "border-box",
    "padding-box",
    "content-box",
    "fill-box",
    "stroke-box",
    "view-box",
];

/// `<coord-box>` keywords (Stylo `CoordBox`).
const COORD_BOXES: &[&str] = &[
    "content-box",
    "padding-box",
    "border-box",
    "fill-box",
    "stroke-box",
    "view-box",
];

/// `<shape> || <box>` (Stylo `parse_shape_or_box` and the `OffsetPath` loop): the shape is
/// retried only after a box, and the box is written unless it is `border-box`.
fn shape_or_box(
    cx: &Cx,
    p: &mut Parser<'_>,
    boxes: &[&'static str],
    shape: impl Fn(&Cx, &mut Parser<'_>) -> R<String>,
) -> R<String> {
    let mut found = None;
    let mut found_box = None;
    loop {
        if found.is_none() {
            found = p.try_parse(|p| shape(cx, p)).ok();
        }
        if found_box.is_none() {
            found_box = p.try_parse(|p| keyword(p, boxes)).ok();
            if found_box.is_some() {
                continue;
            }
        }
        break;
    }
    match (found, found_box) {
        (Some(shape), Some(b)) if b != "border-box" => Ok(format!("{shape} {b}")),
        (Some(shape), _) => Ok(shape),
        (None, Some(b)) => Ok(b.to_owned()),
        (None, None) => invalid(),
    }
}

/// `clip-path`: `none`, a `url()`, or `<basic-shape> || <geometry-box>`.
pub fn clip_path(value: &str) -> Specified {
    run(value, |cx, p| {
        if word(p, "none") {
            return Ok("none".into());
        }
        if let Ok(url) = p.try_parse(url) {
            return Ok(url);
        }
        shape_or_box(cx, p, GEOMETRY_BOXES, |cx, p| {
            basic_shape(cx, p, ShapeType::Filled)
        })
    })
}

/// `ray([<angle> && <ray-size>? && contain? && [at <position>]?])`'s arguments.
fn ray(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let mut ray_angle = None;
    let mut size = None;
    let mut contain = false;
    let mut at = None;
    loop {
        if ray_angle.is_none() {
            ray_angle = p.try_parse(|p| angle(cx, p)).ok();
        }
        if size.is_none() {
            size = p
                .try_parse(|p| {
                    keyword(
                        p,
                        &[
                            "closest-side",
                            "closest-corner",
                            "farthest-side",
                            "farthest-corner",
                            "sides",
                        ],
                    )
                })
                .ok();
            if size.is_some() {
                continue;
            }
        }
        if !contain {
            contain = word(p, "contain");
            if contain {
                continue;
            }
        }
        if at.is_none() && word(p, "at") {
            at = Some(position(cx, p)?.css());
            continue;
        }
        break;
    }
    let Some(ray_angle) = ray_angle else {
        return invalid();
    };
    let mut css = format!("ray({}", ray_angle.css);
    if let Some(size) = size.filter(|s| *s != "closest-side") {
        css.push(' ');
        css.push_str(size);
    }
    if contain {
        css.push_str(" contain");
    }
    if let Some(at) = at {
        css.push_str(" at ");
        css.push_str(&at);
    }
    css.push(')');
    Ok(css)
}

/// `<offset-path>`: `ray()` or an outline `<basic-shape>` (fill rules not parsed).
/// `url()` is behind `layout.css.motion-path-url.enabled`, which is off.
fn offset_path_function(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let is_ray = p.try_parse(|p| p.expect_function_matching("ray")).is_ok();
    if is_ray {
        return p.parse_nested_block(|p| ray(cx, p));
    }
    basic_shape(cx, p, ShapeType::Outline)
}

/// `offset-path`: `none` or `<offset-path> || <coord-box>`.
pub fn offset_path(value: &str) -> Specified {
    run(value, |cx, p| {
        if word(p, "none") {
            return Ok("none".into());
        }
        shape_or_box(cx, p, COORD_BOXES, offset_path_function)
    })
}

/// `d`: `none` or `path(<string>)`, the path data possibly empty.
pub fn d(value: &str) -> Specified {
    run(value, |_, p| {
        if word(p, "none") {
            return Ok("none".into());
        }
        p.expect_function_matching("path")?;
        let data = p.parse_nested_block(|p| Ok(p.expect_string()?.clone()))?;
        match path_data(&data, true) {
            Some(data) => Ok(format!("path(\"{data}\")")),
            None => invalid(),
        }
    })
}
