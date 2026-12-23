//! The sizes flex items ask for (CSS Flexbox 1 §4.5, §9.2).
use crate::*;

/// How many margins of an item along one axis are `auto`.
pub(crate) fn auto_margins(c: &LayoutBox, horizontal: bool) -> usize {
    let m = &c.style.margin;
    let sides = if horizontal {
        [m.left, m.right]
    } else {
        [m.top, m.bottom]
    };
    sides.iter().filter(|l| **l == Length::Auto).count()
}

/// The border box width of an item of automatic width in a row: as wide as its contents, or as
/// its aspect ratio makes it at the content height `stretched` or its own (§9.2, 3B).
pub(crate) fn max_content_width(c: &LayoutBox, inner: Rect, stretched: Option<f64>) -> Option<f64> {
    let plain = c.replaced_size().is_some() && stretched.is_none();
    if c.style.width != Length::Auto || plain {
        return None;
    }
    let frame = c.frame_size(inner.width);
    let content = ratio_width(c, frame, Some(inner.height), stretched, || {
        width_of_content(c, inner.width).unwrap_or_else(|| intrinsic_width(c, false))
    });
    Some(content + frame.width)
}

/// The content height of an item with an aspect ratio that stretches to the known height of a
/// single line, which counts as definite (CSS Flexbox 1 §9.8).
pub(crate) fn stretched_height(c: &LayoutBox, all: AlignItems, inner: Rect) -> Option<f64> {
    let s = &c.style;
    let stretches = s.align_self.unwrap_or(all).stretches()
        && s.height == Length::Auto
        && auto_margins(c, false) == 0;
    (stretches && c.has_preferred_ratio()).then(|| {
        let margin = resolve_insets(&s.margin, inner.width, s.font_size, s.root_font_size);
        let frame = c.frame_size(inner.width).height;
        (inner.height - margin.top - margin.bottom - frame).max(0.0)
    })
}

/// The border box width of an item in a column that does not stretch: it fits the contents
/// (CSS Flexbox 1 §9.4). `None` leaves it to the block layout of the item, also when the width
/// of the container is not `known` yet.
pub(crate) fn column_item_width(
    c: &LayoutBox,
    align_items: AlignItems,
    available: f64,
    known: bool,
    ctx: &LayoutContext,
) -> Option<f64> {
    let s = &c.style;
    let align = s.align_self.unwrap_or(align_items);
    let stretches = align.stretches() && auto_margins(c, true) == 0;
    // A stretched width decides the height of an item with an aspect ratio, not the other way.
    let follows = !(stretches && known && c.has_preferred_ratio());
    if s.width != Length::Auto || (follows && (stretches || c.replaced_size().is_some())) {
        return None;
    }
    let margin = resolve_insets(&s.margin, available, s.font_size, ctx.font_size_root);
    let frame = c.frame_size(available);
    let room = (available - margin.left - margin.right - frame.width).max(0.0);
    if stretches {
        return Some(room + frame.width);
    }
    let content = ratio_width(c, frame, None, None, || {
        width_of_content(c, room).unwrap_or_else(|| {
            let fit = intrinsic_width(c, false).min(room);
            fit.max(intrinsic_width(c, true))
        })
    });
    Some(content + frame.width)
}

/// The smallest (`min`) or largest border box size of an item along the main axis, in a
/// container of `main` size with the content box `inner` (§4.5).
pub(crate) fn border_main_limit(
    c: &LayoutBox,
    main: f64,
    inner: Rect,
    is_row: bool,
    min: bool,
    stretched: Option<f64>,
) -> f64 {
    let s = &c.style;
    let extra = if is_row {
        c.padding.left + c.padding.right + c.border.left + c.border.right
    } else {
        c.padding.top + c.padding.bottom + c.border.top + c.border.bottom
    };
    let border_box = |length: Length| {
        let size = length.resolve(main, s.font_size, s.root_font_size);
        let inside = s.box_sizing == BoxSizing::BorderBox;
        (size + if inside { 0.0 } else { extra }).max(0.0)
    };
    let (least, most, size) = if is_row {
        (s.min_width, s.max_width, s.width)
    } else {
        (s.min_height, s.max_height, s.height)
    };
    let length = if min { least } else { most };
    if length != Length::Auto {
        return border_box(length);
    }
    if !min {
        return f64::INFINITY;
    }
    // Scroll containers can shrink to nothing.
    let scrolls = |o| matches!(o, Overflow::Hidden | Overflow::Auto | Overflow::Scroll);
    if scrolls(s.overflow_x) || scrolls(s.overflow_y) {
        return 0.0;
    }
    if !is_row {
        return c.border_box.height;
    }
    // As wide as the contents, or as an aspect ratio makes it at a known height, but no wider
    // than the item asks to be. Unbreakable text would else displace its siblings.
    let frame = c.frame_size(inner.width);
    let content = ratio_width(c, frame, Some(inner.height), stretched, || {
        intrinsic_width(c, true)
    });
    let limit = |l| (l != Length::Auto).then(|| border_box(l));
    let least = (content + extra).min(limit(size).unwrap_or(f64::INFINITY));
    if c.replaced_size().is_some() {
        least.min(limit(most).unwrap_or(f64::INFINITY))
    } else {
        least
    }
}
