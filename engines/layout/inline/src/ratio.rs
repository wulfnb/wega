//! Automatic widths of boxes with a preferred aspect ratio (CSS Sizing 4 §5.1).
//!
//! Reference (concepts, not code): Chromium `ComputeInlineSizeForFragment` and
//! `ComputeTransferredMinMaxInlineSizes` in `layout/length_utils.cc`.
use crate::*;

/// The content width of `b`, whose `width` is `auto`: what the ratio makes of its height, or
/// else `otherwise` within the limits its `min-height` and `max-height` put on the width.
///
/// The height is that of the style, with percentages of `containing` if that is known, or a
/// content height `given` by the container or the insets.
#[inline(never)]
pub fn ratio_width(
    b: &LayoutBox,
    frame: Size,
    containing: Option<f64>,
    given: Option<f64>,
    otherwise: impl FnOnce() -> f64,
) -> f64 {
    let Some(ratio) = b.preferred_ratio(frame) else {
        return otherwise();
    };
    let s = &b.style;
    let content = |l: Length| {
        if l == Length::Auto || (has_percent(l) && containing.is_none()) {
            return None;
        }
        let size = l.resolve(containing.unwrap_or(0.0), s.font_size, s.root_font_size);
        let inside = s.box_sizing == BoxSizing::BorderBox;
        Some(if inside { size - frame.height } else { size }.max(0.0))
    };
    let (least, most) = (content(s.min_height), content(s.max_height));
    let limited = |height: f64| {
        let height = height.min(most.unwrap_or(f64::INFINITY));
        height.max(least.unwrap_or(0.0))
    };
    let Some(height) = given.or_else(|| content(s.height)) else {
        let most = most.map_or(f64::INFINITY, |h| ratio.width(h));
        let least = least.map_or(0.0, |h| ratio.width(h));
        return otherwise().min(most).max(least);
    };
    let width = ratio.width(limited(height));
    if b.grows_with_contents(s.min_width, s.overflow_x) {
        width.max(intrinsic_width(b, true))
    } else {
        width
    }
}
