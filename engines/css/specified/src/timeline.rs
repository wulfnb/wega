//! Scroll-driven animation values: `animation-timeline` and `animation-range-*` items.
//!
//! Ported from Stylo `values/{specified,generics}/animation.rs` (`AnimationTimeline`,
//! `TimelineIdent`, `AnimationRangeValue`, `TimelineRangeName`, `ScrollFunction`,
//! `ViewFunction`, `ViewTimelineInset`) (MPL-2.0).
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
            let view = f.eq_ignore_ascii_case("view");
            let inner = parser.parse_nested_block(|p| {
                let start = p.position();
                while p.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).to_owned())
            });
            let Ok(inner) = inner else {
                return Specified::Parsed(None);
            };
            match if view {
                view_function(&inner)
            } else {
                scroll_function(&inner)
            } {
                Ok(css) => css,
                Err(unported) => return unported,
            }
        }
        _ => None,
    };
    Specified::Parsed(parsed.filter(|_| parser.is_exhausted()))
}

const AXES: &[&str] = &["block", "inline", "x", "y"];

fn keyword(part: &str, words: &[&str]) -> Option<String> {
    match super::single_token(part) {
        Some(Token::Ident(i)) => words
            .iter()
            .find(|w| i.eq_ignore_ascii_case(w))
            .map(|w| (*w).to_owned()),
        _ => None,
    }
}

/// `scroll( [ <scroller> || <axis> ]? )`, defaults (`nearest`, `block`) omitted.
fn scroll_function(inner: &str) -> Result<Option<String>, Specified> {
    let Some(parts) = super::components(inner) else {
        return Ok(None);
    };
    let (mut scroller, mut axis) = (None, None);
    for part in &parts {
        if scroller.is_none()
            && let Some(s) = keyword(part, &["nearest", "root", "self"])
        {
            scroller = Some(s);
        } else if axis.is_none()
            && let Some(a) = keyword(part, AXES)
        {
            axis = Some(a);
        } else {
            return Ok(None);
        }
    }
    let args: Vec<String> = [
        scroller.filter(|s| s != "nearest"),
        axis.filter(|a| a != "block"),
    ]
    .into_iter()
    .flatten()
    .collect();
    Ok(Some(format!("scroll({})", args.join(" "))))
}

/// `view( [ <axis> || <'view-timeline-inset'> ]? )`: the inset is one or two of `auto` or a
/// length-percentage (the second written only when it differs), omitted when both are `auto`.
fn view_function(inner: &str) -> Result<Option<String>, Specified> {
    let Some(parts) = super::components(inner) else {
        return Ok(None);
    };
    let inset_part = |part: &str| -> Result<Option<String>, Specified> {
        match length_percentage(part, &["auto"], true, true) {
            Specified::Parsed(v) => Ok(v),
            Specified::Unported => Err(Specified::Unported),
        }
    };
    let (mut axis, mut inset) = (None, None::<Vec<String>>);
    let mut i = 0;
    while i < parts.len() {
        if axis.is_none()
            && let Some(a) = keyword(&parts[i], AXES)
        {
            axis = Some(a);
            i += 1;
            continue;
        }
        if inset.is_some() {
            return Ok(None);
        }
        let Some(start) = inset_part(&parts[i])? else {
            return Ok(None);
        };
        let mut values = vec![start];
        if let Some(next) = parts.get(i + 1)
            && let Some(end) = inset_part(next)?
        {
            values.push(end);
        }
        i += values.len();
        inset = Some(values);
    }
    let mut args: Vec<String> = axis.filter(|a| a != "block").into_iter().collect();
    if let Some(values) = inset {
        let (start, end) = (&values[0], values.get(1).unwrap_or(&values[0]));
        if !(start == "auto" && end == "auto") {
            args.push(start.clone());
            if end != start {
                args.push(end.clone());
            }
        }
    }
    Ok(Some(format!("view({})", args.join(" "))))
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
