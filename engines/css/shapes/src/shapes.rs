//! `<basic-shape>` functions: `inset()`, `xywh()`, `rect()`, `circle()`, `ellipse()`,
//! `polygon()`, `path()` (and `shape()`, in its own module).
//!
//! Ported from Stylo `values/specified/basic_shape.rs` (`BasicShape::parse` and the
//! per-function argument parsers), `values/generics/basic_shape.rs` (their `ToCss`),
//! `values/specified/border.rs` (`BorderRadius::parse`), `values/generics/border.rs` and
//! `values/generics/rect.rs` (`Rect` parsing and serialization), MPL-2.0.
use crate::parse::{Cx, Lp, R, invalid, keyword, lp, word};
use crate::position::at_position;
use crate::shape_function::shape;
use crate::svg_path::path_data;
use cssparser::Parser;

/// Whether fill rules are parsed (`clip-path`) or ignored (`offset-path`, whose shapes are
/// outlines; Stylo `ShapeType`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapeType {
    Filled,
    Outline,
}

/// A `<basic-shape>` function, serialized. `shape()` is behind
/// `layout.css.basic-shape-shape.enabled`, which Wega enables.
pub(crate) fn basic_shape(cx: &Cx, p: &mut Parser<'_>, shape_type: ShapeType) -> R<String> {
    let name = p.expect_function()?.to_ascii_lowercase();
    p.parse_nested_block(|p| match name.as_str() {
        "inset" => inset(cx, p),
        "xywh" => xywh(cx, p),
        "rect" => rect(cx, p),
        "circle" => circle(cx, p),
        "ellipse" => ellipse(cx, p),
        "polygon" => polygon(cx, p, shape_type),
        "path" => path(p, shape_type),
        "shape" => shape(cx, p, shape_type),
        _ => invalid(),
    })
}

/// `Rect::parse_with`: one to four values, the missing ones copied from the others.
fn rect_of<T: Clone>(
    cx: &Cx,
    p: &mut Parser<'_>,
    parse: impl Fn(&Cx, &mut Parser<'_>) -> R<T>,
) -> R<[T; 4]> {
    let first = parse(cx, p)?;
    let Ok(second) = p.try_parse(|p| parse(cx, p)) else {
        return Ok([first.clone(), first.clone(), first.clone(), first]);
    };
    let Ok(third) = p.try_parse(|p| parse(cx, p)) else {
        return Ok([first.clone(), second.clone(), first, second]);
    };
    let Ok(fourth) = p.try_parse(|p| parse(cx, p)) else {
        return Ok([first, second.clone(), third, second]);
    };
    Ok([first, second, third, fourth])
}

/// `ToCss for Rect`: trailing values equal to their opposite side are omitted.
fn rect_css(r: &[Lp; 4]) -> String {
    let css = |i: usize| r[i].css.as_str();
    let same_vertical = r[0] == r[2];
    let same_horizontal = r[1] == r[3];
    if same_vertical && same_horizontal && r[0] == r[1] {
        css(0).to_owned()
    } else if same_vertical && same_horizontal {
        format!("{} {}", css(0), css(1))
    } else if same_horizontal {
        format!("{} {} {}", css(0), css(1), css(2))
    } else {
        format!("{} {} {} {}", css(0), css(1), css(2), css(3))
    }
}

/// An optional `round <border-radius>` (Stylo `parse_round`), serialized with its leading
/// space; nothing when every radius is zero.
fn round(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    if !word(p, "round") {
        return Ok(String::new());
    }
    let radius = |cx: &Cx, p: &mut Parser<'_>| lp(cx, p, true);
    let widths = rect_of(cx, p, radius)?;
    let heights = if p.try_parse(|p| p.expect_delim('/')).is_ok() {
        rect_of(cx, p, radius)?
    } else {
        widths.clone()
    };
    if widths.iter().chain(&heights).all(Lp::is_zero) {
        return Ok(String::new());
    }
    let mut css = format!(" round {}", rect_css(&widths));
    if widths != heights {
        css.push_str(" / ");
        css.push_str(&rect_css(&heights));
    }
    Ok(css)
}

/// `inset(<length-percentage>{1,4} [round <border-radius>]?)`.
fn inset(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let rect = rect_of(cx, p, |cx, p| lp(cx, p, false))?;
    let round = round(cx, p)?;
    Ok(format!("inset({}{round})", rect_css(&rect)))
}

/// `xywh(<length-percentage>{2} <length-percentage [0,∞]>{2} [round <border-radius>]?)`.
fn xywh(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let x = lp(cx, p, false)?.css;
    let y = lp(cx, p, false)?.css;
    let width = lp(cx, p, true)?.css;
    let height = lp(cx, p, true)?.css;
    let round = round(cx, p)?;
    Ok(format!("xywh({x} {y} {width} {height}{round})"))
}

/// `rect([<length-percentage> | auto]{4} [round <border-radius>]?)`, all four written.
fn rect(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let mut edges = Vec::with_capacity(4);
    for _ in 0..4 {
        edges.push(match p.try_parse(|p| lp(cx, p, false)) {
            Ok(l) => l.css,
            Err(_) => keyword(p, &["auto"])?.to_owned(),
        });
    }
    let round = round(cx, p)?;
    Ok(format!("rect({}{round})", edges.join(" ")))
}

const CLOSEST_SIDE: &str = "closest-side";

/// A `<shape-radius>` (Stylo `ShapeRadius`): a non-negative length-percentage or a keyword.
/// `corners` allows the corner keywords (`layout.css.ellipse-corners.enabled` is off, so
/// only `circle()` does).
fn shape_radius(cx: &Cx, p: &mut Parser<'_>, corners: bool) -> R<String> {
    if let Ok(l) = p.try_parse(|p| lp(cx, p, true)) {
        return Ok(l.css);
    }
    let radius = keyword(
        p,
        &[
            CLOSEST_SIDE,
            "farthest-side",
            "farthest-corner",
            "closest-corner",
        ],
    )?;
    if !corners && radius.ends_with("-corner") {
        return invalid();
    }
    Ok(radius.to_owned())
}

/// The function's closing arguments: the radii (unless all default) and `at <position>`.
fn with_position(name: &str, radii: Option<String>, position: Option<String>) -> String {
    let parts: Vec<String> = radii
        .into_iter()
        .chain(position.map(|p| format!("at {p}")))
        .collect();
    format!("{name}({})", parts.join(" "))
}

/// `circle(<shape-radius>? [at <position>]?)`; the default radius is not written.
fn circle(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let radius = p.try_parse(|p| shape_radius(cx, p, true)).ok();
    let position = at_position(cx, p)?;
    let radius = radius.filter(|r| r != CLOSEST_SIDE);
    Ok(with_position("circle", radius, position))
}

/// `ellipse([<shape-radius>{2}]? [at <position>]?)`; both radii are written unless both
/// are the default.
fn ellipse(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let radii = p
        .try_parse(|p| {
            let x = shape_radius(cx, p, false)?;
            let y = shape_radius(cx, p, false)?;
            R::Ok((x, y))
        })
        .ok();
    let position = at_position(cx, p)?;
    let radii = radii
        .filter(|(x, y)| x != CLOSEST_SIDE || y != CLOSEST_SIDE)
        .map(|(x, y)| format!("{x} {y}"));
    Ok(with_position("ellipse", radii, position))
}

/// An optional `<fill-rule>` (followed by a comma when `comma`), for filled shapes only
/// (Stylo `parse_fill_rule`); whether it is `evenodd` (the default `nonzero` is not
/// written).
pub(crate) fn evenodd(p: &mut Parser<'_>, shape_type: ShapeType, comma: bool) -> bool {
    if shape_type == ShapeType::Outline {
        return false;
    }
    p.try_parse(|p| {
        let rule = keyword(p, &["nonzero", "evenodd"])?;
        if comma {
            p.expect_comma()?;
        }
        Ok::<_, cssparser::ParseError<()>>(rule == "evenodd")
    })
    .unwrap_or(false)
}

/// `polygon(<fill-rule>? , [<length-percentage> <length-percentage>]#)`.
fn polygon(cx: &Cx, p: &mut Parser<'_>, shape_type: ShapeType) -> R<String> {
    let evenodd = evenodd(p, shape_type, true);
    let points = p.parse_comma_separated(|p| {
        let x = lp(cx, p, false)?.css;
        let y = lp(cx, p, false)?.css;
        Ok(format!("{x} {y}"))
    })?;
    let fill = if evenodd { "evenodd, " } else { "" };
    Ok(format!("polygon({fill}{})", points.join(", ")))
}

/// `path(<fill-rule>? , <string>)`: non-empty SVG path data, written back quoted.
fn path(p: &mut Parser<'_>, shape_type: ShapeType) -> R<String> {
    let evenodd = evenodd(p, shape_type, true);
    let data = p.expect_string()?.clone();
    let Some(data) = path_data(&data, false) else {
        return invalid();
    };
    let fill = if evenodd { "evenodd, " } else { "" };
    Ok(format!("path({fill}\"{data}\")"))
}
