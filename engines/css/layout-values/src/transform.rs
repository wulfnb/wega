//! Transforms: `transform` (function list), `rotate`, `scale`, `translate`,
//! `transform-origin`.
//!
//! Ported from Stylo `values/specified/transform.rs`, `values/generics/transform.rs` and
//! `values/specified/angle.rs` and `values/specified/number.rs` (MPL-2.0).
use super::{CalcKind, MATH_FUNCTIONS, Specified, length_percentage, math_function};
use cssparser::{ParseError, Parser, Token};

/// A failure while parsing: invalid, or a part not ported yet.
#[derive(Debug)]
enum Fail {
    Invalid,
    Unported,
}

type R<T> = Result<T, Fail>;

impl From<cssparser::BasicParseError> for Fail {
    fn from(_: cssparser::BasicParseError) -> Self {
        Fail::Invalid
    }
}

impl From<ParseError<()>> for Fail {
    fn from(_: ParseError<()>) -> Self {
        Fail::Invalid
    }
}

fn n(v: f32) -> String {
    wega_css_calc::dimension(v, "")
}

/// A literal number.
fn number(p: &mut Parser<'_>) -> R<f32> {
    match p.next()?.clone() {
        Token::Number { value, .. } => Ok(value),
        Token::Function(_) => Err(Fail::Unported),
        _ => Err(Fail::Invalid),
    }
}

/// `<number> | <percentage>` as a number (`50%` is `0.5`).
fn number_or_percentage(p: &mut Parser<'_>) -> R<f32> {
    match p.next()?.clone() {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value),
        Token::Function(_) => Err(Fail::Unported),
        _ => Err(Fail::Invalid),
    }
}

/// An angle: value and lowercase unit; a unitless zero is `0deg` when `unitless_zero`.
fn angle(p: &mut Parser<'_>, unitless_zero: bool) -> R<(f32, String)> {
    match p.next()?.clone() {
        Token::Dimension { value, unit, .. } => {
            let unit = unit.to_ascii_lowercase();
            if ["deg", "grad", "rad", "turn"].contains(&unit.as_str()) {
                Ok((value, unit))
            } else {
                Err(Fail::Invalid)
            }
        }
        Token::Number { value, .. } if value == 0.0 && unitless_zero => Ok((0.0, "deg".into())),
        Token::Function(_) => Err(Fail::Unported),
        _ => Err(Fail::Invalid),
    }
}

/// A math function of type `kind` if one is next (`None`, nothing consumed, otherwise).
fn math(p: &mut Parser<'_>, kind: CalcKind) -> Option<R<String>> {
    let state = p.state();
    match p.next() {
        Ok(Token::Function(name)) if is_math(name) => {}
        _ => {
            p.reset(&state);
            return None;
        }
    }
    let consumed = p.parse_nested_block(|p| {
        while p.next().is_ok() {}
        Ok::<_, ParseError<()>>(())
    });
    if consumed.is_err() {
        return Some(Err(Fail::Invalid));
    }
    Some(
        match math_function(p.slice_from(state.position()).trim(), kind) {
            Specified::Parsed(Some(css)) => Ok(css),
            Specified::Parsed(None) => Err(Fail::Invalid),
            Specified::Unported => Err(Fail::Unported),
        },
    )
}

/// A number or percentage (as a number), or a math function of either.
/// A literal percentage becomes a number; so does a math one in a transform function
/// (`to_number`), as Stylo's `NumberOrPercentage::to_number` (a math function that is not a
/// single percentage is then left to the fallback).
fn factor_as(p: &mut Parser<'_>, to_number: bool) -> R<String> {
    let Some(css) = math(p, CalcKind::NumberPercentage) else {
        return number_or_percentage(p).map(n);
    };
    let css = css?;
    if !to_number {
        return Ok(css);
    }
    match css.strip_prefix("calc(").and_then(|c| c.strip_suffix("%)")) {
        Some(percent) => match percent.parse::<f32>() {
            Ok(v) => Ok(format!("calc({})", n(v / 100.0))),
            Err(_) => Err(Fail::Unported),
        },
        None if css.contains('%') => Err(Fail::Unported),
        None => Ok(css),
    }
}

fn factor(p: &mut Parser<'_>) -> R<String> {
    factor_as(p, true)
}

/// The value of a serialized factor (`2`, `calc(2)`).
fn factor_value(css: &str) -> Option<f32> {
    css.strip_prefix("calc(")
        .and_then(|c| c.strip_suffix(')'))
        .unwrap_or(css)
        .parse()
        .ok()
}

/// An angle, serialized, and its value in its unit unless it is a math function.
fn any_angle(p: &mut Parser<'_>, unitless_zero: bool) -> R<(String, Option<f32>)> {
    match math(p, CalcKind::Angle) {
        Some(css) => Ok((css?, None)),
        None => angle(p, unitless_zero).map(|a| (angle_css(&a), Some(a.0))),
    }
}

/// An angle, serialized.
fn angle_text(p: &mut Parser<'_>) -> R<String> {
    any_angle(p, true).map(|(css, _)| css)
}

fn angle_css((value, unit): &(f32, String)) -> String {
    wega_css_calc::dimension(*value, unit)
}

fn is_math(name: &str) -> bool {
    MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f))
}

/// A length-percentage (`percent`) or length, negative values allowed; a math function
/// keeps its expression (ranges are clamped only once computed).
fn length(p: &mut Parser<'_>, percent: bool) -> R<String> {
    let start = p.position();
    let math = match p.next()?.clone() {
        Token::Function(name) if is_math(&name) => {
            p.parse_nested_block(|p| {
                while p.next().is_ok() {}
                Ok::<_, ParseError<()>>(())
            })?;
            true
        }
        Token::Function(_) => return Err(Fail::Unported),
        _ => false,
    };
    let text = p.slice_from(start).trim();
    let parsed = if math {
        let kind = if percent {
            CalcKind::LengthPercentage
        } else {
            CalcKind::Length
        };
        math_function(text, kind)
    } else {
        length_percentage(text, &[], true, percent)
    };
    match parsed {
        Specified::Parsed(Some(css)) => Ok(css),
        Specified::Parsed(None) => Err(Fail::Invalid),
        Specified::Unported => Err(Fail::Unported),
    }
}

/// A non-negative length.
fn non_negative_length(p: &mut Parser<'_>) -> R<String> {
    let css = length(p, false)?;
    if css.starts_with('-') {
        return Err(Fail::Invalid);
    }
    Ok(css)
}

/// A non-negative number as a length in pixels (Stylo `AllowQuirks::Always`).
fn unitless_length(p: &mut Parser<'_>) -> Result<String, ParseError<()>> {
    match p.next()? {
        Token::Number { value, .. } if *value >= 0.0 => Ok(wega_css_calc::dimension(*value, "px")),
        _ => Err(ParseError::unexpected_token()),
    }
}

/// `-webkit-perspective`: a number is a length in pixels; anything else is a value of
/// `perspective` (Stylo `Perspective::parse_legacy`).
pub fn legacy_perspective(value: &str) -> Option<String> {
    Parser::new(value).parse_entirely(unitless_length).ok()
}

/// Whether a serialized length-percentage is zero and not a percentage.
fn zero_no_percent(css: &str) -> bool {
    !css.ends_with('%')
        && css.trim_start_matches('-').starts_with('0')
        && css
            .trim_start_matches(['-', '0', '.'])
            .chars()
            .all(|c| c.is_ascii_alphabetic())
}

fn comma(p: &mut Parser<'_>) -> R<()> {
    p.expect_comma()?;
    Ok(())
}

fn numbers(p: &mut Parser<'_>, count: usize) -> R<Vec<String>> {
    let mut out = Vec::new();
    for i in 0..count {
        if i > 0 {
            comma(p)?;
        }
        out.push(match math(p, CalcKind::Number) {
            Some(css) => css?,
            None => n(number(p)?),
        });
    }
    Ok(out)
}

/// One transform function, serialized as Stylo's `TransformOperation`.
fn function(name: &str, p: &mut Parser<'_>) -> R<String> {
    let optional_comma = |p: &mut Parser<'_>| p.try_parse(|p| p.expect_comma()).is_ok();
    Ok(match name {
        "matrix" => format!("matrix({})", numbers(p, 6)?.join(", ")),
        "matrix3d" => format!("matrix3d({})", numbers(p, 16)?.join(", ")),
        "translate" => {
            let x = length(p, true)?;
            if optional_comma(p) {
                let y = length(p, true)?;
                if zero_no_percent(&y) {
                    format!("translate({x})")
                } else {
                    format!("translate({x}, {y})")
                }
            } else {
                format!("translate({x})")
            }
        }
        "translatex" => format!("translateX({})", length(p, true)?),
        "translatey" => format!("translateY({})", length(p, true)?),
        "translatez" => format!("translateZ({})", length(p, false)?),
        "translate3d" => {
            let x = length(p, true)?;
            comma(p)?;
            let y = length(p, true)?;
            comma(p)?;
            let z = length(p, false)?;
            format!("translate3d({x}, {y}, {z})")
        }
        "scale" => {
            let x = factor(p)?;
            let y = if optional_comma(p) {
                factor(p)?
            } else {
                x.clone()
            };
            if x == y {
                format!("scale({x})")
            } else {
                format!("scale({x}, {y})")
            }
        }
        "scalex" => format!("scaleX({})", factor(p)?),
        "scaley" => format!("scaleY({})", factor(p)?),
        "scalez" => format!("scaleZ({})", factor(p)?),
        "scale3d" => {
            let x = factor(p)?;
            comma(p)?;
            let y = factor(p)?;
            comma(p)?;
            let z = factor(p)?;
            format!("scale3d({x}, {y}, {z})")
        }
        "rotate" => format!("rotate({})", angle_text(p)?),
        "rotatex" => format!("rotateX({})", angle_text(p)?),
        "rotatey" => format!("rotateY({})", angle_text(p)?),
        "rotatez" => format!("rotateZ({})", angle_text(p)?),
        "rotate3d" => {
            let axis = numbers(p, 3)?;
            comma(p)?;
            format!("rotate3d({}, {})", axis.join(", "), angle_text(p)?)
        }
        "skew" => {
            let x = angle_text(p)?;
            if optional_comma(p) {
                let (y, value) = any_angle(p, true)?;
                if value == Some(0.0) {
                    format!("skew({x})")
                } else {
                    format!("skew({x}, {y})")
                }
            } else {
                format!("skew({x})")
            }
        }
        "skewx" => format!("skewX({})", angle_text(p)?),
        "skewy" => format!("skewY({})", angle_text(p)?),
        "perspective" => {
            if p.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
                "perspective(none)".into()
            } else {
                format!("perspective({})", non_negative_length(p)?)
            }
        }
        _ => return Err(Fail::Invalid),
    })
}

fn finish(result: R<String>) -> Specified {
    match result {
        Ok(css) => Specified::Parsed(Some(css)),
        Err(Fail::Invalid) => Specified::Parsed(None),
        Err(Fail::Unported) => Specified::Unported,
    }
}

/// Run `f` over the whole value; leftover input is invalid.
fn entirely(value: &str, f: impl FnOnce(&mut Parser<'_>) -> R<String>) -> Specified {
    let mut parser = Parser::new(value);
    let result = f(&mut parser).and_then(|css| {
        if parser.is_exhausted() {
            Ok(css)
        } else {
            Err(Fail::Invalid)
        }
    });
    finish(result)
}

/// `transform`: `none` or a space-separated list of transform functions.
pub fn transform(value: &str) -> Specified {
    transform_list(value, false)
}

/// `-webkit-transform`: [`transform`] where `perspective()` also takes a number, in pixels
/// (Stylo `Transform::parse_legacy`).
pub fn legacy_transform(value: &str) -> Specified {
    transform_list(value, true)
}

fn transform_list(value: &str, unitless_perspective: bool) -> Specified {
    entirely(value, |p| {
        if p.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            return Ok("none".into());
        }
        let mut out = Vec::new();
        while !p.is_exhausted() {
            let name = match p.next()?.clone() {
                Token::Function(name) => name.to_ascii_lowercase(),
                _ => return Err(Fail::Invalid),
            };
            let mut inner = Err(Fail::Invalid);
            p.parse_nested_block(|p| {
                let pixels = (unitless_perspective && name == "perspective")
                    .then(|| p.try_parse(unitless_length).ok())
                    .flatten();
                let css = match pixels {
                    Some(pixels) => Ok(format!("perspective({pixels})")),
                    None => function(&name, p),
                };
                inner = css.and_then(|css| {
                    if p.is_exhausted() {
                        Ok(css)
                    } else {
                        Err(Fail::Invalid)
                    }
                });
                while p.next().is_ok() {}
                Ok::<_, ParseError<()>>(())
            })?;
            out.push(inner?);
        }
        if out.is_empty() {
            return Err(Fail::Invalid);
        }
        Ok(out.join(" "))
    })
}

/// `rotate`: `none`, an angle, or an axis (`x`, `y`, `z` or three numbers) and an angle in
/// either order, serialized as Stylo does (axis-aligned axes as keywords or a bare angle).
pub fn rotate(value: &str) -> Specified {
    /// An angle or a number: a literal, or a math function kept as Stylo serializes it.
    enum Part<T> {
        Literal(T),
        Math(String),
    }
    fn math_part<T>(p: &mut Parser<'_>, kind: CalcKind) -> Option<R<Part<T>>> {
        let start = p.position();
        math(p, kind).map(|r| r.map(|_| Part::Math(p.slice_from(start).trim().to_owned())))
    }
    let angle_part = |p: &mut Parser<'_>| -> R<Part<(f32, String)>> {
        match math_part(p, CalcKind::Angle) {
            Some(part) => part,
            None => angle(p, false).map(Part::Literal),
        }
    };
    let number_part = |p: &mut Parser<'_>| -> R<Part<f32>> {
        match math_part(p, CalcKind::Number) {
            Some(part) => part,
            None => number(p).map(Part::Literal),
        }
    };
    let math_css = |source: &str, kind: CalcKind, negate: bool| -> R<String> {
        let parsed = if negate {
            wega_css_calc::negated_math_function(source, kind)
        } else {
            math_function(source, kind)
        };
        match parsed {
            Specified::Parsed(Some(css)) => Ok(css),
            Specified::Parsed(None) => Err(Fail::Invalid),
            Specified::Unported => Err(Fail::Unported),
        }
    };
    entirely(value, |p| {
        if p.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            return Ok("none".into());
        }
        let first = p.try_parse(|p| angle_part(p).map_err(|_| p.new_error_for_next_token::<()>()));
        let axis = p
            .try_parse(|p| {
                let ident = p.expect_ident()?.to_ascii_lowercase();
                let axis = match ident.as_str() {
                    "x" => [1.0, 0.0, 0.0],
                    "y" => [0.0, 1.0, 0.0],
                    "z" => [0.0, 0.0, 1.0],
                    _ => return Err(p.new_error_for_next_token::<()>()),
                };
                Ok(axis.map(Part::Literal))
            })
            .or_else(|_| {
                p.try_parse(|p| {
                    let mut parts = Vec::with_capacity(3);
                    for _ in 0..3 {
                        parts.push(number_part(p).map_err(|_| p.new_error_for_next_token::<()>())?);
                    }
                    let [x, y, z]: [Part<f32>; 3] = parts.try_into().ok().expect("three parts");
                    Ok::<_, ParseError<()>>([x, y, z])
                })
            })
            .ok();
        let angle = match first {
            Ok(a) => a,
            Err(_) => angle_part(p)?,
        };
        let angle_css = |negate: bool| -> R<String> {
            match &angle {
                Part::Literal((value, unit)) => Ok(angle_css(&(
                    if negate { -value } else { *value },
                    unit.clone(),
                ))),
                Part::Math(source) => math_css(source, CalcKind::Angle, negate),
            }
        };
        let Some(axis) = axis else {
            return angle_css(false);
        };
        let number_css = |part: &Part<f32>| -> R<String> {
            match part {
                Part::Literal(v) => Ok(n(*v)),
                Part::Math(source) => math_css(source, CalcKind::Number, false),
            }
        };
        let general = || -> R<String> {
            Ok(format!(
                "{} {} {} {}",
                number_css(&axis[0])?,
                number_css(&axis[1])?,
                number_css(&axis[2])?,
                angle_css(false)?
            ))
        };
        // A math function in the axis is never zero nor parallel to an axis (Stylo compares
        // only literal numbers).
        let [Part::Literal(x), Part::Literal(y), Part::Literal(z)] = axis else {
            return general();
        };
        // `|a × b|² ≈ 0` with euclid's f32 epsilon, as Stylo's `is_parallel_to`.
        let parallel = |[ax, ay, az]: [f32; 3]| {
            let c = [y * az - z * ay, z * ax - x * az, x * ay - y * ax];
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).abs() <= 1e-6
        };
        if x == 0.0 && y == 0.0 && z == 0.0 {
            general()
        } else if parallel([1.0, 0.0, 0.0]) {
            Ok(format!("x {}", angle_css(x < 0.0)?))
        } else if parallel([0.0, 1.0, 0.0]) {
            Ok(format!("y {}", angle_css(y < 0.0)?))
        } else if parallel([0.0, 0.0, 1.0]) {
            angle_css(z < 0.0)
        } else {
            general()
        }
    })
}

/// `scale`: `none` or one to three numbers or percentages (as numbers); `y` is written when it
/// differs from `x` or `z` is not 1, `z` when it is not 1.
pub fn scale(value: &str) -> Specified {
    entirely(value, |p| {
        if p.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            return Ok("none".into());
        }
        // An optional factor; an unported one is not swallowed.
        let optional = |p: &mut Parser<'_>| -> R<Option<String>> {
            if p.is_exhausted() {
                return Ok(None);
            }
            let state = p.state();
            match factor_as(p, false) {
                Ok(f) => Ok(Some(f)),
                Err(Fail::Unported) => Err(Fail::Unported),
                Err(Fail::Invalid) => {
                    p.reset(&state);
                    Ok(None)
                }
            }
        };
        let x = factor_as(p, false)?;
        let (y, z) = match optional(p)? {
            Some(y) => (y, optional(p)?.unwrap_or_else(|| "1".into())),
            None => (x.clone(), "1".into()),
        };
        // `z` is compared by value, `x` and `y` as specified (`calc(2)` is not `2`).
        let z_is_one = factor_value(&z) == Some(1.0);
        let mut out = x.clone();
        if !z_is_one || x != y {
            out.push(' ');
            out.push_str(&y);
        }
        if !z_is_one {
            out.push(' ');
            out.push_str(&z);
        }
        Ok(out)
    })
}

/// `translate`: `none` or `<length-percentage> [<length-percentage> <length>?]?`; trailing
/// zeros are omitted (a zero percentage `y` is kept).
pub fn translate(value: &str) -> Specified {
    if has_non_math_function(value) {
        return Specified::Unported;
    }
    entirely(value, |p| {
        if p.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            return Ok("none".into());
        }
        let x = length(p, true)?;
        let y = p
            .try_parse(|p| length(p, true).map_err(|_| p.new_error_for_next_token::<()>()))
            .ok();
        let z = y.as_ref().and_then(|_| {
            p.try_parse(|p| length(p, false).map_err(|_| p.new_error_for_next_token::<()>()))
                .ok()
        });
        let z_zero = z.as_deref().is_none_or(zero_no_percent);
        let y_zero = y.as_deref().is_none_or(zero_no_percent);
        let mut out = x;
        if !(y_zero && z_zero) {
            out.push(' ');
            out.push_str(y.as_deref().unwrap_or("0px"));
        }
        if !z_zero {
            out.push(' ');
            out.push_str(z.as_deref().unwrap_or("0px"));
        }
        Ok(out)
    })
}

/// Whether `value` has a top-level function other than a math function.
fn has_non_math_function(value: &str) -> bool {
    has_function_where(value, |name| !is_math(name))
}

fn has_function_where(value: &str, matches: fn(&str) -> bool) -> bool {
    let mut parser = Parser::new(value);
    while let Ok(token) = parser.next() {
        if let Token::Function(name) = token
            && matches(name)
        {
            return true;
        }
    }
    false
}

/// `transform-origin`: an x component, a y component and a depth length (Stylo
/// `TransformOrigin`), written as all three.
pub fn transform_origin(value: &str) -> Specified {
    #[derive(Clone)]
    enum C {
        Center,
        Length(String),
        Side(&'static str),
    }
    fn css(c: &C) -> String {
        match c {
            C::Center => "center".into(),
            C::Length(l) => l.clone(),
            C::Side(s) => (*s).into(),
        }
    }
    fn word(p: &mut Parser<'_>, words: &[&'static str]) -> Option<&'static str> {
        p.try_parse(|p| {
            let ident = p.expect_ident()?.to_ascii_lowercase();
            words
                .iter()
                .find(|w| **w == ident)
                .copied()
                .ok_or_else(|| p.new_error_for_next_token::<()>())
        })
        .ok()
    }
    fn lp(p: &mut Parser<'_>, percent: bool) -> Option<String> {
        p.try_parse(|p| length(p, percent).map_err(|_| p.new_error_for_next_token::<()>()))
            .ok()
    }
    /// `OriginComponent`: `center`, a length-percentage, or a side keyword.
    fn component(p: &mut Parser<'_>, sides: &[&'static str]) -> Option<C> {
        if word(p, &["center"]).is_some() {
            return Some(C::Center);
        }
        if let Some(l) = lp(p, true) {
            return Some(C::Length(l));
        }
        word(p, sides).map(C::Side)
    }
    const H: [&str; 2] = ["left", "right"];
    const V: [&str; 2] = ["top", "bottom"];
    // A math function the native code cannot simplify (`sibling-index()`) is left to the
    // fallback: the parse below would take it for a missing component.
    let unported_math = wega_css_syntax::components(value).is_some_and(|parts| {
        parts.iter().any(|part| {
            matches!(wega_css_syntax::single_token(part), Some(Token::Function(name)) if is_math(&name))
                && matches!(math_function(part, CalcKind::LengthPercentage), Specified::Unported)
        })
    });
    if unported_math || has_non_math_function(value) {
        return Specified::Unported;
    }
    entirely(value, |p| {
        let depth = |p: &mut Parser<'_>| lp(p, false).unwrap_or_else(|| "0px".into());
        let (x, y, z) = match p
            .try_parse(|p| component(p, &H).ok_or_else(|| p.new_error_for_next_token::<()>()))
        {
            Ok(C::Center) => {
                if let Some(y) = component(p, &V) {
                    let z = depth(p);
                    (C::Center, y, z)
                } else if let Some(side) = word(p, &H) {
                    let z = depth(p);
                    (C::Side(side), C::Center, z)
                } else {
                    (C::Center, C::Center, "0px".into())
                }
            }
            Ok(x) => match component(p, &V) {
                Some(y) => {
                    let z = depth(p);
                    (x, y, z)
                }
                None => (x, C::Center, "0px".into()),
            },
            Err(_) => {
                let y = C::Side(word(p, &V).ok_or(Fail::Invalid)?);
                if let Some(side) = word(p, &H) {
                    let z = depth(p);
                    (C::Side(side), y, z)
                } else if word(p, &["center"]).is_some() {
                    let z = depth(p);
                    (C::Center, y, z)
                } else {
                    (C::Center, y, "0px".into())
                }
            }
        };
        Ok(format!("{} {} {z}", css(&x), css(&y)))
    })
}
