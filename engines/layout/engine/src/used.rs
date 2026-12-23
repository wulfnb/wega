//! Viewport units and font metrics in computed styles.
//!
//! Reference (concepts, not code): Stylo `values/specified/length.rs` (`ViewportPercentageLength`).
use crate::*;

/// Lengths beyond this lose the precision that layout needs.
const LIMIT: f64 = 16_777_216.0;

macro_rules! lengths {
    ($s:expr $(, $m:tt)?) => {
        [
            &$($m)? $s.width,
            &$($m)? $s.height,
            &$($m)? $s.min_width,
            &$($m)? $s.max_width,
            &$($m)? $s.min_height,
            &$($m)? $s.max_height,
            &$($m)? $s.top,
            &$($m)? $s.left,
            &$($m)? $s.right,
            &$($m)? $s.bottom,
            &$($m)? $s.flex_basis,
            &$($m)? $s.transform_origin.0,
            &$($m)? $s.transform_origin.1,
            &$($m)? $s.margin.top,
            &$($m)? $s.margin.right,
            &$($m)? $s.margin.bottom,
            &$($m)? $s.margin.left,
            &$($m)? $s.padding.top,
            &$($m)? $s.padding.right,
            &$($m)? $s.padding.bottom,
            &$($m)? $s.padding.left,
        ]
    };
}

/// Resolve viewport units, `line-height: normal` and `font-size-adjust`. Doing it again
/// changes nothing. A shared style is only copied if there is something to resolve.
pub fn resolve_used_values(style: &mut SharedStyle, viewport_width: f64, viewport_height: f64) {
    let font_scale = wega_layout_text::font_scale(style);
    if style.font_scale != font_scale {
        style.font_scale = font_scale;
    }
    if style.line_height_normal {
        let line_height = wega_layout_text::normal_line_height(style);
        if style.line_height != line_height {
            style.line_height = line_height;
        }
    }
    let s = &**style;
    let tracks = [
        &s.grid_template_columns,
        &s.grid_template_rows,
        &s.grid_auto_columns,
        &s.grid_auto_rows,
    ];
    if !lengths!(s).into_iter().any(unresolved)
        && !tracks.into_iter().flatten().any(unresolved_track)
    {
        return;
    }
    let resolve = |l: &mut Length| {
        *l = match *l {
            Length::Vw(v) => Length::Px(v * viewport_width / 100.0),
            Length::Vh(v) => Length::Px(v * viewport_height / 100.0),
            Length::Px(v) => Length::Px(v.clamp(-LIMIT, LIMIT)),
            l => l,
        };
    };
    let s = &mut **style;
    lengths!(s, mut).into_iter().for_each(resolve);
    s.grid_template_columns
        .iter_mut()
        .chain(&mut s.grid_template_rows)
        .chain(&mut s.grid_auto_columns)
        .chain(&mut s.grid_auto_rows)
        .for_each(|t| resolve_track(t, &resolve));
}

fn unresolved(l: &Length) -> bool {
    match *l {
        Length::Vw(_) | Length::Vh(_) => true,
        Length::Px(v) => v.abs() > LIMIT,
        _ => false,
    }
}

fn unresolved_track(t: &GridTrack) -> bool {
    match t {
        GridTrack::Length(l) | GridTrack::FitContent(l) => unresolved(l),
        GridTrack::MinMax(min, max) => unresolved_track(min) || unresolved_track(max),
        GridTrack::AutoRepeat { tracks, .. } => tracks.iter().any(unresolved_track),
        _ => false,
    }
}

fn resolve_track(t: &mut GridTrack, resolve: &impl Fn(&mut Length)) {
    match t {
        GridTrack::Length(l) | GridTrack::FitContent(l) => resolve(l),
        GridTrack::MinMax(min, max) => {
            resolve_track(min, resolve);
            resolve_track(max, resolve);
        }
        GridTrack::AutoRepeat { tracks, .. } => {
            tracks.iter_mut().for_each(|t| resolve_track(t, resolve));
        }
        _ => {}
    }
}
