//! Containers, margin collapsing and constraint helpers for the block formatting context.
use crate::*;

// Initialize the container through the same block sizing/positioning code used
// elsewhere; layout algorithms below only decide the positions of its contents.
pub fn init_container(b: &mut LayoutBox, cb: Rect, positioned: Rect, ctx: &LayoutContext) -> Rect {
    // Inline-level containers and auto-width tables shrink to fit their contents. Measure while the
    // children are still attached; the container is then sized without them.
    let width = b.style.width;
    let absolute = matches!(b.style.position, Position::Absolute | Position::Fixed);
    let table = b.box_type == BoxType::Table;
    // Two insets stretch an out-of-flow box, but not a table.
    let shrinks = if absolute {
        table || b.style.left == Length::Auto || b.style.right == Length::Auto
    } else {
        b.inline_level || b.is_floating() || table
    };
    let from_height = b.style.height != Length::Auto && b.has_preferred_ratio();
    if (shrinks || from_height || b.style.width_of_content.is_some())
        && width == Length::Auto
        && !(b.height_from_insets() && b.has_preferred_ratio())
    {
        let space = if absolute {
            let containing = positioned_containing_block(b, positioned, ctx);
            available_width(b, cb, containing, ctx.font_size_root)
        } else {
            cb.width
        };
        let size = b.frame_size(cb.width);
        let frame = size.width;
        let margin = resolve_insets(
            &b.style.margin,
            cb.width,
            b.style.font_size,
            ctx.font_size_root,
        );
        let available = (space - frame - margin.left - margin.right).max(0.0);
        let fit = ratio_width(b, size, Some(cb.height), None, || {
            width_of_content(b, available).unwrap_or_else(|| {
                intrinsic_width(b, false)
                    .min(available)
                    .max(intrinsic_width(b, true))
            })
        });
        let extra = if b.style.box_sizing == BoxSizing::BorderBox {
            frame
        } else {
            0.0
        };
        b.style.width = Length::Px(fit + extra);
    }
    let children = std::mem::take(&mut b.children);
    layout_block_or_flow(b, cb, positioned, ctx);
    b.children = children;
    b.style.width = width;
    b.content_box()
}

/// Whether the height of a container does not depend on its contents.
pub fn has_definite_height(b: &LayoutBox) -> bool {
    b.style.height != Length::Auto || b.height_from_insets()
}

/// The content height of a container of automatic height with contents of this `height`: as its
/// aspect ratio asks, within its `min-height` and `max-height`.
pub fn constrained_height(b: &LayoutBox, height: f64, cb: Rect, ctx: &LayoutContext) -> f64 {
    let frame = b.border.left + b.border.right + b.padding.left + b.padding.right;
    let height = ratio_height(b, b.border_box.width - frame, height);
    limited_height(b, height, cb, ctx)
}

/// The automatic height of a box with contents of this `height` in a content box of this
/// `width`: what its aspect ratio asks, or more to hold the contents (CSS Sizing 4 §5.1.1).
pub(crate) fn ratio_height(b: &LayoutBox, width: f64, height: f64) -> f64 {
    let frame = Size {
        width: b.border.left + b.border.right + b.padding.left + b.padding.right,
        height: b.border.top + b.border.bottom + b.padding.top + b.padding.bottom,
    };
    match b.preferred_ratio(frame) {
        Some(ratio) if b.grows_with_contents(b.style.min_height, b.style.overflow_y) => {
            ratio.height(width).max(height)
        }
        Some(ratio) => ratio.height(width),
        None => height,
    }
}

/// A content `height` within `min-height` and `max-height`.
pub(crate) fn limited_height(b: &LayoutBox, height: f64, cb: Rect, ctx: &LayoutContext) -> f64 {
    let s = &b.style;
    let (fs, rfs) = (s.font_size, ctx.font_size_root);
    let frame = b.border.top + b.border.bottom + b.padding.top + b.padding.bottom;
    let limit = |l| content_constraint(l, frame, s.box_sizing, cb.height, fs, rfs);
    let (min, max) = (limit(s.min_height), limit(s.max_height));
    clamp_dimension(height, min, max, cb.height, fs, rfs)
}

/// Whether the bottom margin of a block collapses with that of its last child (CSS 2.1 §8.3.1).
pub(crate) fn collapses_bottom(b: &LayoutBox, width: f64, ctx: &LayoutContext) -> bool {
    let (fs, rfs) = (b.style.font_size, ctx.font_size_root);
    !b.establishes_bfc()
        && b.style.height == Length::Auto
        && !b.has_preferred_ratio()
        && b.style.min_height.resolve(0.0, fs, rfs) == 0.0
        && b.style.borders.bottom.width == 0.0
        && b.style.padding.bottom.resolve(width, fs, rfs) == 0.0
}

pub fn collapse_margins(a: f64, b: f64) -> f64 {
    a.max(b).max(0.0) + a.min(b).min(0.0)
}

pub fn collapses_top(b: &LayoutBox, width: f64, ctx: &LayoutContext) -> bool {
    !b.establishes_bfc()
        && b.style.borders.top.width == 0.0
        && b.style
            .padding
            .top
            .resolve(width, b.style.font_size, ctx.font_size_root)
            == 0.0
        && b.children
            .iter()
            .position(|c| !c.is_out_of_flow() && !c.is_floating())
            .is_some_and(|i| {
                let (before, child) = (&b.children[..i], &b.children[i]);
                // Clearance separates the margins (CSS 2.1 §8.3.1).
                let clears = before.iter().filter(|c| c.is_floating()).any(|c| {
                    let (left, right) = child.style.clear;
                    if c.style.float == Float::Left {
                        left
                    } else {
                        right
                    }
                });
                !clears && matches!(child.box_type, BoxType::Block | BoxType::AnonymousBlock)
            })
}

pub fn collapsed_top(b: &LayoutBox, width: f64, ctx: &LayoutContext) -> f64 {
    let own = b
        .style
        .margin
        .top
        .resolve(width, b.style.font_size, ctx.font_size_root);
    if collapses_top(b, width, ctx) {
        let child = b
            .children
            .iter()
            .find(|c| !c.is_out_of_flow() && !c.is_floating())
            .unwrap();
        collapse_margins(own, collapsed_top(child, width, ctx))
    } else {
        own
    }
}

pub fn content_constraint(
    length: Length,
    extra: f64,
    sizing: BoxSizing,
    parent: f64,
    fs: f64,
    rfs: f64,
) -> Length {
    if length == Length::Auto || sizing == BoxSizing::ContentBox {
        length
    } else {
        Length::Px((length.resolve(parent, fs, rfs) - extra).max(0.0))
    }
}
