//! `border-image` longhands: slice, width, outset and repeat.
//!
//! Ported from Stylo `values/specified/border.rs` (`BorderImageSlice`,
//! `BorderImageSideWidth`, `BorderImageRepeat`), `values/generics/border.rs` and
//! `values/generics/rect.rs` (`Rect`) (MPL-2.0).
use super::{
    CalcKind, Specified, components, length_or_number, length_percentage, number, single_token,
};
use cssparser::{ToCss, Token};
use wega_css_calc::number_or_math;

/// One to four values for the four sides, serialized as briefly as `Rect` does.
fn rect(parts: &[String], item: impl Fn(&str) -> Specified) -> Specified {
    if parts.is_empty() || parts.len() > 4 {
        return Specified::Parsed(None);
    }
    let mut values = Vec::new();
    for part in parts {
        match item(part) {
            Specified::Parsed(Some(v)) => values.push(v),
            other => return other,
        }
    }
    let side = |i: usize| -> &str {
        match (values.len(), i) {
            (1, _) => &values[0],
            (2, 0 | 2) | (3, 0) => &values[0],
            (2, _) | (3, 1 | 3) => &values[1],
            (3, _) => &values[2],
            _ => &values[i],
        }
    };
    let (top, right, bottom, left) = (side(0), side(1), side(2), side(3));
    let mut out = top.to_owned();
    if top == bottom && right == left && top == right {
        return Specified::Parsed(Some(out));
    }
    out = format!("{out} {right}");
    if top == bottom && right == left {
        return Specified::Parsed(Some(out));
    }
    out = format!("{out} {bottom}");
    if right == left {
        return Specified::Parsed(Some(out));
    }
    Specified::Parsed(Some(format!("{out} {left}")))
}

/// A non-negative `<number>` or `<percentage>`.
fn number_or_percentage(part: &str) -> Specified {
    match single_token(part) {
        Some(Token::Percentage { unit_value, .. }) => Specified::Parsed(
            (unit_value >= 0.0).then(|| format!("{}%", (unit_value * 100.0).to_css_string())),
        ),
        Some(Token::Number { .. }) => number("NonNegativeNumber", part),
        Some(Token::Function(name))
            if wega_css_syntax::MATH_FUNCTIONS
                .iter()
                .any(|f| name.eq_ignore_ascii_case(f)) =>
        {
            wega_css_calc::math_function(part, CalcKind::NumberPercentage)
        }
        _ => Specified::Parsed(None),
    }
}

/// `border-image-slice`: one to four numbers or percentages and an optional `fill`
/// (before or after), serialized last.
pub fn border_image_slice(value: &str) -> Specified {
    let Some(mut parts) = components(value) else {
        return Specified::Parsed(None);
    };
    let is_fill = |p: &String| p.eq_ignore_ascii_case("fill");
    let fill = match (
        parts.first().is_some_and(is_fill),
        parts.last().is_some_and(is_fill),
    ) {
        (true, _) => {
            parts.remove(0);
            true
        }
        (false, true) => {
            parts.pop();
            true
        }
        _ => false,
    };
    match rect(&parts, number_or_percentage) {
        Specified::Parsed(Some(v)) if fill => Specified::Parsed(Some(format!("{v} fill"))),
        other => other,
    }
}

/// `border-image-width`: one to four of a non-negative number, a non-negative
/// length-percentage or `auto`.
pub fn border_image_width(value: &str) -> Specified {
    let Some(parts) = components(value) else {
        return Specified::Parsed(None);
    };
    rect(&parts, |part| {
        if let Some(math) = number_or_math(part, CalcKind::LengthPercentage) {
            return math;
        }
        match single_token(part) {
            Some(Token::Number { .. }) => number("NonNegativeNumber", part),
            _ => length_percentage(part, &["auto"], false, true),
        }
    })
}

/// `border-image-outset`: one to four non-negative numbers or lengths.
pub fn border_image_outset(value: &str) -> Specified {
    let Some(parts) = components(value) else {
        return Specified::Parsed(None);
    };
    rect(&parts, length_or_number)
}

/// `border-image-repeat`: one or two of `stretch`, `repeat`, `round` and `space`, the
/// second written only when it differs.
pub fn border_image_repeat(value: &str) -> Specified {
    let Some(words) = super::idents(value) else {
        return Specified::Parsed(None);
    };
    let known = |w: &String| ["stretch", "repeat", "round", "space"].contains(&w.as_str());
    match words.as_slice() {
        [a] if known(a) => Specified::Parsed(Some(a.clone())),
        [a, b] if known(a) && known(b) => Specified::Parsed(Some(if a == b {
            a.clone()
        } else {
            format!("{a} {b}")
        })),
        _ => Specified::Parsed(None),
    }
}
