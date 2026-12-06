//! `<gradient>`: `linear-gradient()`, `radial-gradient()`, `conic-gradient()`, their
//! `repeating-` forms and the `-webkit-` prefixed linear and radial forms.
//!
//! Ported from Stylo `values/specified/image.rs` (`Gradient::parse`, `parse_linear`,
//! `parse_radial`, `parse_conic`, `LineDirection::parse`, `EndingShape::parse`,
//! `ShapeExtent::parse_with_compat_mode`, `GradientItem::parse_comma_separated`,
//! `ColorStop::parse`, `default_color_interpolation_method`) and
//! `values/generics/image.rs` (`ToCss for Gradient`, `LineDirection::to_css`,
//! `ToCss for Circle`), MPL-2.0, the Servo build (no `-moz-` gradients).
//!
//! `-webkit-gradient()` is in `webkit_gradient.rs`. Stops whose color decides the default
//! interpolation method in ways the serialization does not show (`color-mix()`,
//! `light-dark()`, relative colors) are left to the fallback.
use crate::parse::{Cx, R, angle, component, invalid, keyword, lp, non_negative_length, run, word};
use crate::position::position;
use cssparser::{Delimiter, Parser, Token};
use wega_css_specified::{
    MATH_FUNCTIONS, Specified, color, interpolation_method, length_percentage,
};

#[derive(Clone, Copy, PartialEq)]
enum Compat {
    Modern,
    WebKit,
}

/// `image(<color>)` (Stylo `Image::Image`).
fn image_color(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let start = p.position();
    while p.next().is_ok() {}
    match color(p.slice_from(start)) {
        Specified::Parsed(Some(c)) => Ok(format!("image({c})")),
        Specified::Parsed(None) => invalid(),
        Specified::Unported => cx.unported(),
    }
}

/// `paint(<ident>, <argument>#?)` (Stylo `PaintWorklet`): each argument is kept as written,
/// like a custom property value.
fn paint(p: &mut Parser<'_>) -> R<String> {
    let mut out = String::from("paint(");
    let name = p.expect_ident()?.clone();
    cssparser::serialize_identifier(&name, &mut out).or_else(|_| invalid())?;
    if p.try_parse(|p| p.expect_comma()).is_ok() {
        let arguments = p.parse_comma_separated(|p| {
            let start = p.position();
            while p.next().is_ok() {}
            Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).trim().to_owned())
        })?;
        for argument in arguments {
            out.push_str(", ");
            out.push_str(&argument);
        }
    }
    out.push(')');
    Ok(out)
}

/// A `<gradient>`, `image()` or `paint()`, or invalid.
pub fn gradient(value: &str) -> Specified {
    run(value, |cx, p| {
        let name = p.expect_function()?.to_ascii_lowercase();
        if name == "-webkit-gradient" {
            return p.parse_nested_block(|p| crate::webkit_gradient::webkit_gradient(cx, p));
        }
        let (compat, rest) = match name.strip_prefix("-webkit-") {
            Some(rest) => (Compat::WebKit, rest),
            None => (Compat::Modern, name.as_str()),
        };
        let (repeating, kind) = match rest.strip_prefix("repeating-") {
            Some(kind) => (true, kind),
            None => (false, rest),
        };
        let body = match (kind, compat) {
            ("linear-gradient", _) => p.parse_nested_block(|p| linear(cx, p, compat))?,
            ("radial-gradient", _) => p.parse_nested_block(|p| radial(cx, p, compat))?,
            ("conic-gradient", Compat::Modern) => p.parse_nested_block(|p| conic(cx, p))?,
            ("image", Compat::Modern) => return p.parse_nested_block(|p| image_color(cx, p)),
            ("paint", Compat::Modern) => return p.parse_nested_block(paint),
            // `cross-fade()` and `light-dark()` images are behind preferences that are off.
            _ => return invalid(),
        };
        let mut out = String::new();
        if compat == Compat::WebKit {
            out.push_str("-webkit-");
        }
        if repeating {
            out.push_str("repeating-");
        }
        out.push_str(&body);
        Ok(out)
    })
}

/// The stops' default interpolation method, and the written one unless it is that default.
fn method(written: Option<String>, modern: bool) -> Option<String> {
    let default = if modern { "in oklab" } else { "in srgb" };
    written.filter(|m| m != default)
}

/// `[prelude, ]items`, with the method after the prelude as Stylo writes it.
fn finish(name: &str, prelude: Vec<String>, method: Option<String>, items: Vec<String>) -> String {
    let mut head = prelude.join(" ");
    if let Some(method) = method {
        if !head.is_empty() {
            head.push(' ');
        }
        head.push_str(&method);
    }
    let mut parts = Vec::new();
    if !head.is_empty() {
        parts.push(head);
    }
    parts.extend(items);
    format!("{name}({})", parts.join(", "))
}

/// An angle that may be a unitless zero (`Angle::parse_with_unitless`).
fn angle_unitless(cx: &Cx, p: &mut Parser<'_>) -> R<crate::parse::Angle> {
    if p.try_parse(|p| match p.next()? {
        Token::Number { value, .. } if *value == 0.0 => Ok(()),
        _ => invalid(),
    })
    .is_ok()
    {
        return Ok(crate::parse::Angle {
            css: "0deg".into(),
            zero: true,
            degrees: Some(0.0),
        });
    }
    angle(cx, p)
}

fn is_math(name: &str) -> bool {
    MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f))
}

const H: [&str; 2] = ["left", "right"];
const V: [&str; 2] = ["top", "bottom"];

/// `LineDirection::parse`, serialized, or `None` when it points downwards (omitted).
fn line_direction(cx: &Cx, p: &mut Parser<'_>, compat: Compat) -> R<Option<String>> {
    if let Ok(a) = p.try_parse(|p| angle_unitless(cx, p)) {
        return Ok((a.degrees != Some(180.0)).then_some(a.css));
    }
    p.try_parse(|p| {
        let to = word(p, "to");
        match compat {
            Compat::Modern if !to => return invalid(),
            Compat::WebKit if to => return invalid(),
            _ => {}
        }
        let keywords = if let Ok(x) = p.try_parse(|p| keyword(p, &H)) {
            match p.try_parse(|p| keyword(p, &V)) {
                Ok(y) => format!("{x} {y}"),
                Err(_) => x.into(),
            }
        } else {
            let y = keyword(p, &V)?;
            match p.try_parse(|p| keyword(p, &H)) {
                Ok(x) => format!("{x} {y}"),
                Err(_) => y.into(),
            }
        };
        let downwards = match compat {
            Compat::Modern => keywords == "bottom",
            Compat::WebKit => keywords == "top",
        };
        Ok(match (downwards, compat) {
            (true, _) => None,
            (false, Compat::Modern) => Some(format!("to {keywords}")),
            (false, Compat::WebKit) => Some(keywords),
        })
    })
}

/// One color of a stop, and whether it is in a modern syntax (the default interpolation
/// method then is `oklab` rather than `srgb`).
fn stop_color(cx: &Cx, p: &mut Parser<'_>) -> R<(String, bool)> {
    let (_, text) = component(p)?;
    let css = match color(text) {
        Specified::Parsed(Some(css)) => css,
        Specified::Parsed(None) => return invalid(),
        Specified::Unported => return cx.unported(),
    };
    let lower = css.to_ascii_lowercase();
    if ["color-mix(", "light-dark(", "contrast-color("]
        .iter()
        .any(|f| lower.starts_with(f))
        || lower.contains("(from ")
    {
        return cx.unported();
    }
    let modern = ["lab(", "lch(", "oklab(", "oklch(", "color("]
        .iter()
        .any(|f| lower.starts_with(f));
    Ok((css, modern))
}

/// `GradientItem::parse_comma_separated`: color stops (a second position repeats the
/// stop) and interpolation hints, serialized, and whether a stop color is modern.
fn items(
    cx: &Cx,
    p: &mut Parser<'_>,
    pos: impl Fn(&Cx, &mut Parser<'_>) -> R<String> + Copy,
) -> R<(Vec<String>, bool)> {
    let (mut items, mut modern, mut seen_stop) = (Vec::new(), false, false);
    loop {
        p.parse_until_before(Delimiter::Comma, |p| {
            if seen_stop && let Ok(hint) = p.try_parse(|p| pos(cx, p)) {
                seen_stop = false;
                items.push(hint);
                return Ok(());
            }
            let (color, m) = stop_color(cx, p)?;
            modern |= m;
            match p.try_parse(|p| pos(cx, p)) {
                Ok(first) => {
                    items.push(format!("{color} {first}"));
                    if let Ok(second) = p.try_parse(|p| pos(cx, p)) {
                        items.push(format!("{color} {second}"));
                    }
                }
                Err(_) => items.push(color),
            }
            seen_stop = true;
            Ok(())
        })?;
        match p.next() {
            Err(_) => break,
            Ok(Token::Comma) => continue,
            Ok(_) => return invalid(),
        }
    }
    if !seen_stop || items.is_empty() {
        return invalid();
    }
    Ok((items, modern))
}

fn lp_stop(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    lp(cx, p, false).map(|l| l.css)
}

fn linear(cx: &Cx, p: &mut Parser<'_>, compat: Compat) -> R<String> {
    let mut written = interpolation_method(p);
    let direction = p.try_parse(|p| line_direction(cx, p, compat)).ok();
    if direction.is_some() && written.is_none() {
        written = interpolation_method(p);
    }
    if written.is_some() || direction.is_some() {
        p.expect_comma()?;
    }
    let (items, modern) = items(cx, p, lp_stop)?;
    let prelude = direction.flatten().into_iter().collect();
    Ok(finish(
        "linear-gradient",
        prelude,
        method(written, modern),
        items,
    ))
}

/// `ShapeExtent::parse_with_compat_mode`.
fn extent(p: &mut Parser<'_>, compat: Compat) -> R<&'static str> {
    let k = keyword(
        p,
        &[
            "closest-side",
            "farthest-side",
            "closest-corner",
            "farthest-corner",
            "contain",
            "cover",
        ],
    )?;
    match (k, compat) {
        ("contain" | "cover", Compat::Modern) => invalid(),
        ("contain", _) => Ok("closest-side"),
        ("cover", _) => Ok("farthest-corner"),
        (k, _) => Ok(k),
    }
}

/// An ending shape, serialized as Stylo writes it (`None`: the default ellipse, omitted).
enum Shape {
    Circle(Option<&'static str>),
    CircleRadius(String),
    Ellipse(&'static str),
    Radii(String, String),
}

impl Shape {
    fn css(&self) -> Option<String> {
        match self {
            Shape::Circle(None | Some("farthest-corner")) => Some("circle".into()),
            Shape::Circle(Some(k)) => Some(format!("circle {k}")),
            Shape::CircleRadius(l) => Some(l.clone()),
            Shape::Ellipse("farthest-corner") => None,
            Shape::Ellipse(k) => Some((*k).into()),
            Shape::Radii(x, y) => Some(format!("{x} {y}")),
        }
    }
}

/// A non-negative `<length-percentage>`.
fn nn_lp(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    lp(cx, p, true).map(|l| l.css)
}

/// `EndingShape::parse`.
fn ending_shape(cx: &Cx, p: &mut Parser<'_>, compat: Compat) -> R<Shape> {
    let modern = compat == Compat::Modern;
    if let Ok(k) = p.try_parse(|p| extent(p, compat)) {
        if word(p, "circle") {
            return Ok(Shape::Circle(Some(k)));
        }
        let _ = word(p, "ellipse");
        return Ok(Shape::Ellipse(k));
    }
    if word(p, "circle") {
        if let Ok(k) = p.try_parse(|p| extent(p, compat)) {
            return Ok(Shape::Circle(Some(k)));
        }
        if modern && let Ok(l) = p.try_parse(|p| non_negative_length(cx, p)) {
            return Ok(Shape::CircleRadius(l.css));
        }
        return Ok(Shape::Circle(None));
    }
    if word(p, "ellipse") {
        if let Ok(k) = p.try_parse(|p| extent(p, compat)) {
            return Ok(Shape::Ellipse(k));
        }
        if modern
            && let Ok((x, y)) =
                p.try_parse(|p| Ok::<_, cssparser::ParseError<()>>((nn_lp(cx, p)?, nn_lp(cx, p)?)))
        {
            return Ok(Shape::Radii(x, y));
        }
        return Ok(Shape::Ellipse("farthest-corner"));
    }
    if let Ok(length) = p.try_parse(|p| non_negative_length(cx, p)) {
        if let Ok(y) = p.try_parse(|p| nn_lp(cx, p)) {
            if modern {
                let _ = word(p, "ellipse");
            }
            return Ok(Shape::Radii(length.css, y));
        }
        if modern {
            let y = p.try_parse(|p| {
                p.expect_ident_matching("ellipse")?;
                nn_lp(cx, p)
            });
            if let Ok(y) = y {
                return Ok(Shape::Radii(length.css, y));
            }
            let _ = word(p, "circle");
        }
        return Ok(Shape::CircleRadius(length.css));
    }
    p.try_parse(|p| {
        let (token, text) = component(p)?;
        let x = match token {
            Token::Percentage { unit_value, .. } if unit_value >= 0.0 => {
                match length_percentage(text, &[], false, true) {
                    Specified::Parsed(Some(css)) => css,
                    _ => return invalid(),
                }
            }
            // ponytail: a math function as the first radius is left to the fallback.
            Token::Function(name) if is_math(&name) => return cx.unported(),
            _ => return invalid(),
        };
        let y = match p.try_parse(|p| nn_lp(cx, p)) {
            Ok(y) => {
                if modern {
                    let _ = word(p, "ellipse");
                }
                y
            }
            Err(_) => {
                if modern {
                    p.expect_ident_matching("ellipse")?;
                }
                nn_lp(cx, p)?
            }
        };
        Ok(Shape::Radii(x, y))
    })
}

fn radial(cx: &Cx, p: &mut Parser<'_>, compat: Compat) -> R<String> {
    let mut written = interpolation_method(p);
    let (shape, position) = match compat {
        Compat::Modern => {
            let shape = p.try_parse(|p| ending_shape(cx, p, compat)).ok();
            let position = p
                .try_parse(|p| {
                    p.expect_ident_matching("at")?;
                    position(cx, p)
                })
                .ok();
            (shape, position)
        }
        Compat::WebKit => {
            let position = p.try_parse(|p| position(cx, p)).ok();
            let shape = p
                .try_parse(|p| {
                    if position.is_some() {
                        p.expect_comma()?;
                    }
                    ending_shape(cx, p, compat)
                })
                .ok();
            (shape, position)
        }
    };
    let has_shape_or_position = shape.is_some() || position.is_some();
    if has_shape_or_position && written.is_none() {
        written = interpolation_method(p);
    }
    if has_shape_or_position || written.is_some() {
        p.expect_comma()?;
    }
    let (items, modern) = items(cx, p, lp_stop)?;
    let shape = shape.and_then(|s| s.css());
    let position = position.filter(|p| !p.is_center()).map(|p| p.css());
    let prelude = match compat {
        Compat::Modern => shape
            .into_iter()
            .chain(position.map(|p| format!("at {p}")))
            .collect(),
        // The legacy syntax separates its position and shape with a comma.
        Compat::WebKit => match (position, shape) {
            (Some(p), Some(s)) => vec![format!("{p}, {s}")],
            (p, s) => p.into_iter().chain(s).collect(),
        },
    };
    Ok(finish(
        "radial-gradient",
        prelude,
        method(written, modern),
        items,
    ))
}

/// `AngleOrPercentage::parse_with_unitless`.
fn angle_or_percentage(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    if let Ok(a) = p.try_parse(|p| angle_unitless(cx, p)) {
        return Ok(a.css);
    }
    let (token, text) = component(p)?;
    match token {
        Token::Percentage { .. } => match length_percentage(text, &[], true, true) {
            Specified::Parsed(Some(css)) => Ok(css),
            _ => invalid(),
        },
        // ponytail: a percentage math function is left to the fallback.
        Token::Function(name) if is_math(&name) => cx.unported(),
        _ => invalid(),
    }
}

fn conic(cx: &Cx, p: &mut Parser<'_>) -> R<String> {
    let mut written = interpolation_method(p);
    let angle = p
        .try_parse(|p| {
            p.expect_ident_matching("from")?;
            angle_unitless(cx, p)
        })
        .ok();
    let position = p
        .try_parse(|p| {
            p.expect_ident_matching("at")?;
            position(cx, p)
        })
        .ok();
    let has_angle_or_position = angle.is_some() || position.is_some();
    if has_angle_or_position && written.is_none() {
        written = interpolation_method(p);
    }
    if has_angle_or_position || written.is_some() {
        p.expect_comma()?;
    }
    let (items, modern) = items(cx, p, angle_or_percentage)?;
    let prelude = angle
        .filter(|a| !a.zero)
        .map(|a| format!("from {}", a.css))
        .into_iter()
        .chain(
            position
                .filter(|p| !p.is_center())
                .map(|p| format!("at {}", p.css())),
        )
        .collect();
    Ok(finish(
        "conic-gradient",
        prelude,
        method(written, modern),
        items,
    ))
}
