//! Scroll-driven animation values: `animation-timeline` and `animation-range-*` items.
//!
//! Ported from Stylo `values/{specified,generics}/animation.rs` (`AnimationTimeline`,
//! `TimelineIdent`, `AnimationRangeValue`, `TimelineRangeName`) (MPL-2.0). `scroll()` and
//! `view()` are [`Specified::Unported`].
use super::{CalcKind, MATH_FUNCTIONS, Specified, length_percentage, math_function};
use cssparser::{Parser, Token};

/// One `animation-timeline`: `auto`, `none`, a `<dashed-ident>`, `scroll()` or `view()`.
pub fn animation_timeline(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    let parsed = match parser.next().cloned() {
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("auto") => Some("auto".to_owned()),
        Ok(Token::Ident(i)) if i.eq_ignore_ascii_case("none") => Some("none".to_owned()),
        Ok(Token::Ident(i)) if i.starts_with("--") => {
            let mut out = String::new();
            cssparser::serialize_identifier(&i, &mut out)
                .ok()
                .map(|_| out)
        }
        Ok(Token::Function(f))
            if f.eq_ignore_ascii_case("scroll") || f.eq_ignore_ascii_case("view") =>
        {
            return Specified::Unported;
        }
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}

/// A `<length-percentage>` (math functions included) as `(serialized, percentage)`.
fn length(part: &str) -> Result<Option<(String, Option<f32>)>, ()> {
    let mut parser = Parser::new(part);
    let percentage = match parser.next() {
        Ok(Token::Percentage { unit_value, .. }) => Some(*unit_value),
        Ok(Token::Function(name))
            if MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) =>
        {
            return match math_function(part, CalcKind::LengthPercentage) {
                Specified::Parsed(v) => Ok(v.map(|v| (v, None))),
                Specified::Unported => Err(()),
            };
        }
        _ => None,
    };
    match length_percentage(part, &[], true, true) {
        Specified::Parsed(v) => Ok(v.map(|v| (v, percentage))),
        // Keywords and unknown units.
        Specified::Unported => Ok(None),
    }
}

/// One `animation-range-start` (`default` 0) or `animation-range-end` (`default` 1):
/// `normal`, a `<length-percentage>`, or a range name with an optional
/// `<length-percentage>` omitted when it is the default percentage.
pub fn animation_range(value: &str, default: f32) -> Specified {
    const NAMES: &[&str] = &[
        "cover",
        "contain",
        "entry",
        "exit",
        "entry-crossing",
        "exit-crossing",
        "scroll",
    ];
    let Some(parts) = super::components(value) else {
        return Specified::Parsed(None);
    };
    let first = parts.first().map(|p| p.to_ascii_lowercase());
    match (first.as_deref(), parts.len()) {
        (Some("normal"), 1) => return Specified::Parsed(Some("normal".into())),
        (Some(name), 1 | 2) if NAMES.contains(&name) => {
            let Some(offset) = parts.get(1) else {
                return Specified::Parsed(Some(name.to_owned()));
            };
            return match length(offset) {
                Ok(Some((_, Some(p)))) if p == default => Specified::Parsed(Some(name.to_owned())),
                Ok(Some((css, _))) => Specified::Parsed(Some(format!("{name} {css}"))),
                Ok(None) => Specified::Parsed(None),
                Err(()) => Specified::Unported,
            };
        }
        (Some(_), 1) => {}
        _ => return Specified::Parsed(None),
    }
    match length(&parts[0]) {
        Ok(v) => Specified::Parsed(v.map(|(css, _)| css)),
        Err(()) => Specified::Unported,
    }
}
