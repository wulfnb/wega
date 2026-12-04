//! `transition` and `animation`.
//!
//! Ported from Stylo 0.22.0 `properties/shorthands.rs` (`transition`, `animation`) with the
//! keyword checks of `values/specified/{easing,animation}.rs` (`match_keywords`; MPL-2.0).
use super::{Cursor, Fail, Out, layers, one, row, split_commas, try_one, words};
use wega_css_specified::Specified;

/// `0s` and `0ms` (Stylo `Time::is_zero`).
fn zero_time(time: &str) -> bool {
    time == "0s" || time == "0ms"
}

/// A `<single-transition-property>`: a property name or another identifier other than
/// `none` (Stylo `TransitionProperty::parse`).
fn transition_property(c: &mut Cursor) -> Out<Option<String>> {
    c.with(1, |text| match wega_css_specified::single_token(text) {
        Some(cssparser::Token::Ident(i)) if !i.eq_ignore_ascii_case("none") => {
            one("transition-property", text)
        }
        _ => Specified::Parsed(None),
    })
}

/// `transition`: comma-separated transitions, each of duration, easing function, delay,
/// behavior and property in any order; `none` is a property only in a lone transition.
pub(super) fn transition(value: &str) -> Out<Vec<String>> {
    let items = split_commas(value).ok_or(Fail::Invalid)?;
    // Property, duration, timing function, delay, behavior.
    let mut lists: [Vec<String>; 5] = Default::default();
    let mut has_none = false;
    for (i, item) in items.iter().enumerate() {
        if has_none {
            return Err(Fail::Invalid);
        }
        let mut c = Cursor::new(item)?;
        let (mut property, mut duration, mut timing, mut delay, mut behavior) =
            (None, None, None, None, None);
        loop {
            try_one!(duration, c.longhand("transition-duration", 1));
            try_one!(timing, c.longhand("transition-timing-function", 1));
            try_one!(delay, c.longhand("transition-delay", 1));
            try_one!(behavior, c.longhand("transition-behavior", 1));
            if property.is_none() {
                if let Some(p) = transition_property(&mut c)? {
                    property = Some(p);
                    continue;
                }
                if i == 0 && c.ident("none") {
                    property = Some("none".to_owned());
                    continue;
                }
            }
            break;
        }
        if c.at == 0 {
            return Err(Fail::Invalid);
        }
        c.finish(())?;
        has_none = property.as_deref() == Some("none");
        let transition = [
            property.unwrap_or_else(|| "all".into()),
            duration.unwrap_or_else(|| "0s".into()),
            timing.unwrap_or_else(|| "ease".into()),
            delay.unwrap_or_else(|| "0s".into()),
            behavior.unwrap_or_else(|| "normal".into()),
        ];
        for (list, value) in lists.iter_mut().zip(transition) {
            list.push(value);
        }
    }
    Ok(lists.iter().map(|l| l.join(", ")).collect())
}

/// `transition` from property, duration, timing function, delay and behavior lists of the
/// same length: per transition, the property unless it is `all` next to other values, the
/// duration when there is a duration or delay, then the values that are not initial.
pub(super) fn serialize_transition(values: &[&str]) -> Option<String> {
    let lists = layers(values)?;
    let mut out = Vec::new();
    for i in 0..lists[0].len() {
        let [property, duration, timing, delay, behavior] = row(&lists, i);
        let has_duration = !zero_time(duration);
        let has_timing = timing != "ease";
        let has_delay = !zero_time(delay);
        let has_behavior = behavior != "normal";
        let has_any = has_duration || has_timing || has_delay || has_behavior;
        out.push(words([
            if property != "all" || !has_any {
                property
            } else {
                ""
            },
            if has_duration || has_delay {
                duration
            } else {
                ""
            },
            if has_timing { timing } else { "" },
            if has_delay { delay } else { "" },
            if has_behavior { behavior } else { "" },
        ]));
    }
    Some(out.join(", "))
}

/// `animation`: comma-separated animations, each of duration, easing function, delay,
/// iteration count, direction, fill mode, play state and name in any order (keywords go to
/// the other longhands before the name). The timeline and ranges are reset.
pub(super) fn animation(value: &str) -> Out<Vec<String>> {
    let items = split_commas(value).ok_or(Fail::Invalid)?;
    // Name, duration, timing function, delay, iteration count, direction, fill mode, play
    // state.
    let mut lists: [Vec<String>; 8] = Default::default();
    for item in &items {
        let mut c = Cursor::new(item)?;
        let (mut name, mut duration, mut timing, mut delay) = (None, None, None, None);
        let (mut count, mut direction, mut fill, mut play) = (None, None, None, None);
        loop {
            try_one!(duration, c.longhand("animation-duration", 1));
            try_one!(timing, c.longhand("animation-timing-function", 1));
            try_one!(delay, c.longhand("animation-delay", 1));
            try_one!(count, c.longhand("animation-iteration-count", 1));
            try_one!(direction, c.longhand("animation-direction", 1));
            try_one!(fill, c.longhand("animation-fill-mode", 1));
            try_one!(play, c.longhand("animation-play-state", 1));
            try_one!(name, c.longhand("animation-name", 1));
            break;
        }
        if c.at == 0 {
            return Err(Fail::Invalid);
        }
        c.finish(())?;
        let animation = [
            name.unwrap_or_else(|| "none".into()),
            // `auto`, serialized as `0s` while scroll-driven animations are disabled.
            duration.unwrap_or_else(|| "0s".into()),
            timing.unwrap_or_else(|| "ease".into()),
            delay.unwrap_or_else(|| "0s".into()),
            count.unwrap_or_else(|| "1".into()),
            direction.unwrap_or_else(|| "normal".into()),
            fill.unwrap_or_else(|| "none".into()),
            play.unwrap_or_else(|| "running".into()),
        ];
        for (list, value) in lists.iter_mut().zip(animation) {
            list.push(value);
        }
    }
    let mut out: Vec<String> = lists.iter().map(|l| l.join(", ")).collect();
    out.extend(["auto", "normal", "normal"].map(String::from));
    Ok(out)
}

/// Whether an animation name is one of `keywords` (Stylo `match_keywords`; a quoted name
/// is never a keyword since a keyword name serializes as an identifier).
fn names_keyword(name: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|k| name.eq_ignore_ascii_case(k))
}

/// `animation` from its longhands (name, duration, timing function, delay, iteration count,
/// direction, fill mode, play state, timeline, range start, range end): only with the
/// initial timeline and ranges and lists of the same length.
pub(super) fn serialize_animation(values: &[&str]) -> Option<String> {
    if values[8] != "auto" || values[9] != "normal" || values[10] != "normal" {
        return None;
    }
    let lists = layers(&values[..8])?;
    let mut out = Vec::new();
    for i in 0..lists[0].len() {
        let [name, duration, timing, delay, count, direction, fill, play] = row(&lists, i);
        let has_duration = duration != "auto" && !zero_time(duration);
        let has_timing = timing != "ease";
        let has_delay = !zero_time(delay);
        let has_count = count != "1";
        let has_direction = direction != "normal";
        let has_fill = fill != "none";
        let has_play = play != "running";
        let named = |keywords: &[&str]| name != "none" && names_keyword(name, keywords);
        let timing_name = named(&["linear", "ease", "ease-in", "ease-out", "ease-in-out"]);
        let direction_name = named(&["normal", "reverse", "alternate", "alternate-reverse"]);
        let fill_name = named(&["none", "forwards", "backwards", "both"]);
        let play_name = named(&["running", "paused"]);
        let mut parts = words([
            if has_duration || has_delay {
                duration
            } else {
                ""
            },
            if has_timing || timing_name {
                timing
            } else {
                ""
            },
            if has_delay { delay } else { "" },
            if has_count { count } else { "" },
            if has_direction || direction_name {
                direction
            } else {
                ""
            },
            if has_fill || fill_name { fill } else { "" },
            if has_play || play_name { play } else { "" },
        ]);
        if name != "none" || parts.is_empty() {
            parts = words([parts.as_str(), name]);
        }
        out.push(parts);
    }
    Some(out.join(", "))
}
