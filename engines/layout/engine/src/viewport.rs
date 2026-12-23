//! Layout entry point: viewport units, viewport overflow and indefinite percentages.
use crate::*;

/// Resolve viewport units, propagate viewport overflow and indefinite percentage heights,
/// then lay out `root` in the initial containing block.
pub(crate) fn layout_root(root: &mut LayoutBox, ctx: &CoreContext) {
    fn units(b: &mut LayoutBox, ctx: &CoreContext) {
        resolve_used_values(&mut b.style, ctx.viewport_width, ctx.viewport_height);
        for c in &mut b.children {
            units(c, ctx);
        }
    }
    units(root, ctx);
    propagate_viewport_overflow(root);
    indefinite_percent_heights(root, true, ctx);
    let containing_block = Rect {
        x: 0.0,
        y: 0.0,
        width: ctx.viewport_width,
        height: ctx.viewport_height,
    };
    layout_box(root, containing_block, containing_block, ctx);
    let extent = layout_positioned_descendants(root, containing_block, ctx);
    if let Some(html) = root.children.iter_mut().find(|c| c.is_root) {
        extend_overflow(html, extent);
    }
    extend_overflow(root, extent);
}

/// CSS 2.1 §10.5 / css-sizing-3 §5.1: a percentage `height` (or `min-height`,
/// `max-height`) whose containing block's height is not definite behaves as
/// `auto` (`0` / `none`). The root element resolves against the initial
/// containing block, which is the viewport. Absolutely positioned boxes keep
/// their percentages because they resolve against a positioned padding box,
/// which is sized before they are laid out.
///
/// Reference: Stylo/Taffy treat these as "indefinite" through `MaybeResolve`
/// (`stylo_taffy/convert.rs`, `taffy::util::resolve`).
pub(crate) fn indefinite_percent_heights(b: &mut LayoutBox, definite: bool, ctx: &CoreContext) {
    // A grid item resolves them against its area, whose height is always known in the end.
    let container_definite = definite;
    let definite = definite || b.box_type == BoxType::Grid;
    let (item_align, column) = (b.style.align_items, is_column(b));
    for c in &mut b.children {
        let absolute = matches!(c.style.position, Position::Absolute | Position::Fixed);
        let s = &c.style;
        let percent = [s.height, s.min_height, s.max_height]
            .into_iter()
            .any(has_percent);
        if !percent {
            // Nothing to change, so the style stays shared.
        } else if c.is_root {
            // The html element (a child of the document box).
            let s = &mut *c.style;
            for l in [&mut s.height, &mut s.min_height, &mut s.max_height] {
                if let Length::Percent(p) = *l {
                    *l = Length::Px(p * ctx.viewport_height / 100.0);
                }
            }
        } else if !definite && !absolute {
            let s = &mut c.style;
            if has_percent(s.height) {
                s.height = Length::Auto;
            }
            if has_percent(s.min_height) {
                s.min_height = Length::Px(0.0);
            }
            if has_percent(s.max_height) {
                s.max_height = Length::Auto;
            }
        }
        let s = &c.style;
        let child_definite = match s.height {
            Length::Auto => {
                c.has_preferred_ratio()
                    || absolute && s.top != Length::Auto && s.bottom != Length::Auto
                    || matches!(c.box_type, BoxType::TableCell)
                    // Anonymous wrappers are transparent for percentage resolution.
                    || (c.node.is_none() && definite && !c.is_root)
                    || match b.box_type {
                        BoxType::Flex if column => container_definite,
                        BoxType::Flex | BoxType::Grid => is_stretched(c, item_align),
                        _ => false,
                    }
            }
            l => !has_percent(l) || definite || absolute,
        };
        indefinite_percent_heights(c, child_definite, ctx);
    }
}

fn is_column(b: &LayoutBox) -> bool {
    let row = matches!(
        b.style.flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
    );
    row == b.style.writing_mode.is_vertical()
}

/// Whether an item of automatic height is as high as its line or area.
fn is_stretched(b: &LayoutBox, all: AlignItems) -> bool {
    let s = &b.style;
    s.align_self.unwrap_or(all).stretches()
        && s.margin.top != Length::Auto
        && s.margin.bottom != Length::Auto
}

/// css-overflow-3 §3.3: `overflow` on the root element, or on `body` when the
/// root's is `visible`, applies to the viewport, not to the element's box. So
/// neither box clips its content (Google sets `body{overflow:hidden;height:100%}`).
pub(crate) fn propagate_viewport_overflow(root: &mut LayoutBox) {
    let visible = |b: &LayoutBox| {
        b.style.overflow_x == Overflow::Visible && b.style.overflow_y == Overflow::Visible
    };
    let Some(html) = root.children.iter_mut().find(|c| c.is_root) else {
        return;
    };
    let html_visible = visible(html);
    let mut viewport = (html.style.overflow_x, html.style.overflow_y);
    html.style.overflow_x = Overflow::Visible;
    html.style.overflow_y = Overflow::Visible;
    if html_visible && let Some(body) = html.children.iter_mut().find(|c| c.is_body) {
        viewport = (body.style.overflow_x, body.style.overflow_y);
        body.style.overflow_x = Overflow::Visible;
        body.style.overflow_y = Overflow::Visible;
    }
    root.viewport_overflow = viewport;
}
