//! Absolutely positioned and fixed boxes (CSS 2.1 §10.1, §10.3.7, CSS Positioned Layout 3 §4).
//!
//! A containing block lays out all of its positioned descendants, however deep, once its own
//! size is final. Until then normal flow only records their static positions.
use crate::*;

/// Finish a box whose size and in-flow contents are final: lay out the positioned descendants
/// it contains, and update its scrollable overflow.
pub fn finish_box(b: &mut LayoutBox, ctx: &LayoutContext) {
    let extent = if !b.style.contains_positioned() {
        None
    } else {
        let cb = b.padding_box();
        layout_positioned_descendants(b, cb, ctx)
    };
    update_overflow(b);
    extend_overflow(b, extent);
}

/// Lay out the positioned descendants of `b` that no box inside it contains, in `cb`. Returns
/// the right and bottom edges they reach.
pub fn layout_positioned_descendants(
    b: &mut LayoutBox,
    cb: Rect,
    ctx: &LayoutContext,
) -> Option<Point> {
    let mut extent = None;
    let content = b.content_box();
    place(&mut b.children, content, cb, &ctx.isolated(), &mut extent);
    extent
}

/// Make `b` scroll as far as the positioned boxes that reach `extent`.
pub fn extend_overflow(b: &mut LayoutBox, extent: Option<Point>) {
    if let Some(extent) = extent {
        let padding = b.padding_box();
        b.scroll_width = b.scroll_width.max(extent.x - padding.x);
        b.scroll_height = b.scroll_height.max(extent.y - padding.y);
    }
}

fn place(
    children: &mut [LayoutBox],
    content: Rect,
    cb: Rect,
    ctx: &LayoutContext,
    extent: &mut Option<Point>,
) {
    for child in children {
        let positioned = child.style.contains_positioned();
        if child.is_out_of_flow() {
            layout_box(child, content, cb, ctx);
            if child.style.position == Position::Absolute {
                let (mut right, mut bottom) = (child.border_box.right(), child.border_box.bottom());
                if child.style.overflow_x == Overflow::Visible {
                    right = right.max(child.border_box.x + child.scroll_width);
                }
                if child.style.overflow_y == Overflow::Visible {
                    bottom = bottom.max(child.border_box.y + child.scroll_height);
                }
                let reach = extent.get_or_insert(Point {
                    x: right,
                    y: bottom,
                });
                reach.x = reach.x.max(right + child.margin.right);
                reach.y = reach.y.max(bottom + child.margin.bottom);
            }
        } else if child.box_type == BoxType::Inline {
            // A positioned inline box contains them in the bounds of its fragments.
            let cb = match (positioned, child.fragments.is_empty()) {
                (false, _) => cb,
                (true, false) => child.padding_box(),
                // Without text it has no fragments: assume the start of the block.
                (true, true) => Rect {
                    width: 0.0,
                    height: 0.0,
                    ..content
                },
            };
            place(&mut child.children, content, cb, ctx, extent);
        } else if is_row_or_group(child) {
            // Tables place these themselves, so they have not laid out what they contain.
            let cb = if positioned { child.border_box } else { cb };
            let content = child.border_box;
            place(&mut child.children, content, cb, ctx, extent);
        } else if !positioned && child.box_type != BoxType::Text {
            let content = child.content_box();
            place(&mut child.children, content, cb, ctx, extent);
        }
    }
}

fn is_row_or_group(b: &LayoutBox) -> bool {
    !b.is_floating()
        && matches!(
            b.style.display,
            Display::TableRow
                | Display::TableRowGroup
                | Display::TableHeaderGroup
                | Display::TableFooterGroup
        )
}

/// The containing block of `b` itself if it is out of flow.
pub(crate) fn positioned_containing_block(
    b: &LayoutBox,
    positioned: Rect,
    ctx: &LayoutContext,
) -> Rect {
    if b.style.position == Position::Fixed {
        Rect {
            x: 0.0,
            y: 0.0,
            width: ctx.viewport_width,
            height: ctx.viewport_height,
        }
    } else {
        positioned
    }
}

/// The width an out-of-flow box can take up from its `left`, `right` or static position on,
/// margins included.
pub(crate) fn available_width(b: &LayoutBox, parent_content: Rect, cb: Rect, rfs: f64) -> f64 {
    let resolve = |l: Length| l.resolve(cb.width, b.style.font_size, rfs);
    let taken = match (b.style.left != Length::Auto, b.style.right != Length::Auto) {
        (true, true) => resolve(b.style.left) + resolve(b.style.right),
        (true, false) => resolve(b.style.left),
        (false, true) => resolve(b.style.right),
        (false, false) => {
            let at = parent_content.x + b.static_position.x;
            if b.static_position.end.0 == 0.0 {
                at - cb.x
            } else if b.static_position.end.0 == 1.0 {
                cb.right() - at
            } else {
                0.0
            }
        }
    };
    (cb.width - taken.max(0.0)).max(0.0)
}

/// How inline content of `b` that takes up no space is aligned in `width`.
pub(crate) fn empty_line_start(b: &LayoutBox, width: f64) -> f64 {
    match b.style.text_align {
        TextAlign::Center => width / 2.0,
        TextAlign::Right => width,
        _ if b.style.direction_rtl => width,
        _ => 0.0,
    }
}

/// The static position of `child` between block-level siblings: `y` below the top of a content
/// box of this `width`, where a line without content would start at `line_start`.
pub(crate) fn static_in_block(
    child: &mut LayoutBox,
    rtl: bool,
    line_start: f64,
    width: f64,
    y: f64,
) {
    let block_start = if rtl { width } else { 0.0 };
    child.static_position = StaticPosition {
        x: if child.style.display.is_inline_level() {
            line_start
        } else {
            block_start
        },
        y,
        end: (if rtl { 1.0 } else { 0.0 }, 0.0),
    };
}
