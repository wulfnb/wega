//! The `shape()` function: `shape(<fill-rule>? from <position>, <shape-command>#)`.
//!
//! Ported from Stylo `values/specified/basic_shape.rs` (`Shape::parse_function_arguments`,
//! `ShapeCommand::parse`, `ControlPoint::parse`, `CommandEndPoint::parse`,
//! `AxisEndPoint::parse_hline`/`parse_vline`) and `values/generics/basic_shape.rs` (their
//! `ToCss`), MPL-2.0.
use crate::parse::{Cx, R, angle, invalid, keyword, lp, word};
use crate::position::position;
use crate::shapes::{ShapeType, evenodd};
use cssparser::Parser;

/// `shape()`'s arguments, serialized as the whole function.
pub(crate) fn shape(cx: &Cx, p: &mut Parser<'_>, shape_type: ShapeType) -> R<String> {
    let evenodd = evenodd(p, shape_type, false);
    let mut first = true;
    let commands = p.parse_comma_separated(|p| {
        if first {
            first = false;
            p.expect_ident_matching("from")?;
            return Ok(position(cx, p)?.css());
        }
        command(cx, p)
    })?;
    // A start point and at least one command.
    if commands.len() < 2 {
        return invalid();
    }
    let fill = if evenodd { "evenodd " } else { "" };
    Ok(format!(
        "shape({fill}from {}, {})",
        commands[0],
        commands[1..].join(", ")
    ))
}

/// A `<coordinate-pair>`, serialized `x y`.
fn coordinate_pair(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let x = lp(cx, p, false)?.css;
    let y = lp(cx, p, false)?.css;
    Ok(format!("{x} {y}"))
}

/// `by` (relative) or `to` (absolute): whether it is `to`.
fn by_to(p: &mut Parser<'_>) -> R<bool> {
    Ok(keyword(p, &["by", "to"])? == "to")
}

/// `<command-end-point> = to <position> | by <coordinate-pair>`: serialized, and whether
/// it is absolute.
fn end_point(cx: &Cx, p: &mut Parser<'_>) -> R<(String, bool)> {
    if by_to(p)? {
        Ok((format!("to {}", position(cx, p)?.css()), true))
    } else {
        Ok((format!("by {}", coordinate_pair(cx, p)?), false))
    }
}

/// `<control-point> = <position> | <coordinate-pair> [from [start | end | origin]]?`; a
/// position only after an absolute end point. The default reference (`origin` after an
/// absolute end point, `start` after a relative one) is not written.
fn control_point(cx: &Cx, p: &mut Parser<'_>, absolute: bool) -> R<String> {
    let coord = p.try_parse(|p| coordinate_pair(cx, p));
    if absolute && coord.is_err() {
        return Ok(position(cx, p)?.css());
    }
    let coord = coord?;
    let default = if absolute { "origin" } else { "start" };
    let mut reference = default;
    if word(p, "from") {
        reference = keyword(p, &["start", "end", "origin"])?;
    }
    if reference == default {
        Ok(coord)
    } else {
        Ok(format!("{coord} from {reference}"))
    }
}

/// The end point of `hline` (`horizontal`) or `vline`: `by <length-percentage>` or
/// `to [<length-percentage> | <keyword>]`, keywords of the other axis rejected.
fn axis_end_point(cx: &Cx, p: &mut Parser<'_>, horizontal: bool) -> R<String> {
    if !by_to(p)? {
        return Ok(format!("by {}", lp(cx, p, false)?.css));
    }
    if let Ok(l) = p.try_parse(|p| lp(cx, p, false)) {
        return Ok(format!("to {}", l.css));
    }
    let word = keyword(
        p,
        &[
            "center", "left", "right", "top", "bottom", "x-start", "x-end", "y-start", "y-end",
        ],
    )?;
    let other_axis: &[&str] = if horizontal {
        &["top", "bottom", "y-start", "y-end"]
    } else {
        &["left", "right", "x-start", "x-end"]
    };
    if other_axis.contains(&word) {
        return invalid();
    }
    Ok(format!("to {word}"))
}

/// One `<shape-command>`, serialized.
fn command(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let name = p.expect_ident()?.to_ascii_lowercase();
    Ok(match name.as_str() {
        "close" => "close".into(),
        "move" | "line" => format!("{name} {}", end_point(cx, p)?.0),
        "hline" => format!("hline {}", axis_end_point(cx, p, true)?),
        "vline" => format!("vline {}", axis_end_point(cx, p, false)?),
        "curve" => {
            let (point, absolute) = end_point(cx, p)?;
            p.expect_ident_matching("with")?;
            let control1 = control_point(cx, p, absolute)?;
            if p.try_parse(|p| p.expect_delim('/')).is_ok() {
                let control2 = control_point(cx, p, absolute)?;
                format!("curve {point} with {control1} / {control2}")
            } else {
                format!("curve {point} with {control1}")
            }
        }
        "smooth" => {
            let (point, absolute) = end_point(cx, p)?;
            if word(p, "with") {
                let control2 = control_point(cx, p, absolute)?;
                format!("smooth {point} with {control2}")
            } else {
                format!("smooth {point}")
            }
        }
        "arc" => arc(cx, p)?,
        _ => return invalid(),
    })
}

/// `arc <command-end-point> of <length-percentage>{1,2} [<arc-sweep> || <arc-size> ||
/// rotate <angle>]?`; defaults (`ccw`, `small`, a zero angle) are not written.
fn arc(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let (point, _) = end_point(cx, p)?;
    p.expect_ident_matching("of")?;
    let rx = lp(cx, p, false)?.css;
    let ry = p.try_parse(|p| lp(cx, p, false)).ok();
    let mut sweep = None;
    let mut size = None;
    let mut rotate = None;
    // Stylo's loop: the sweep is retried only after a size or rotation.
    loop {
        if sweep.is_none() {
            sweep = p.try_parse(|p| keyword(p, &["ccw", "cw"])).ok();
        }
        if size.is_none() {
            size = p.try_parse(|p| keyword(p, &["small", "large"])).ok();
            if size.is_some() {
                continue;
            }
        }
        if rotate.is_none() && word(p, "rotate") {
            rotate = Some(angle(cx, p)?);
            continue;
        }
        break;
    }
    let mut css = format!("arc {point} of {rx}");
    if let Some(ry) = ry {
        css.push(' ');
        css.push_str(&ry.css);
    }
    if sweep == Some("cw") {
        css.push_str(" cw");
    }
    if size == Some("large") {
        css.push_str(" large");
    }
    if let Some(rotate) = rotate.filter(|a| !a.zero) {
        css.push_str(" rotate ");
        css.push_str(&rotate.css);
    }
    Ok(css)
}
