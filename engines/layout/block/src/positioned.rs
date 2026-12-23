//! Absolutely positioned and fixed children, laid out once their container is final.
use crate::*;

/// Lay out the out-of-flow children of `b`, whose own containing block is `outer`.
pub(crate) fn layout_positioned_children(b: &mut LayoutBox, outer: Rect, ctx: &LayoutContext) {
    let positioned = if b.style.position != Position::Static {
        b.padding_box()
    } else {
        outer
    };
    let content = b.content_box();
    for child in &mut b.children {
        if child.is_out_of_flow() {
            layout_box(child, content, positioned, ctx);
        } else if child.box_type == BoxType::Inline {
            layout_positioned_in_inline(child, content, positioned, ctx);
        }
    }
}

/// Lay out the absolutely positioned descendants of an inline box. A positioned inline box is
/// their containing block: the bounds of its fragments, inside the borders (CSS 2.1 §10.1).
fn layout_positioned_in_inline(
    inline: &mut LayoutBox,
    content: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
) {
    let containing = inline.style.position != Position::Static;
    let positioned = if containing && inline.fragments.is_empty() {
        // An inline box without text has no fragments: assume the start of the block.
        Rect {
            width: 0.0,
            height: 0.0,
            ..content
        }
    } else if containing {
        inline.padding_box()
    } else {
        positioned
    };
    for child in &mut inline.children {
        if child.is_out_of_flow() {
            layout_box(child, content, positioned, ctx);
        } else if child.box_type == BoxType::Inline {
            layout_positioned_in_inline(child, content, positioned, ctx);
        }
    }
}
