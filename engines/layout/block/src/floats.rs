//! Floats in block and inline formatting contexts, and boxes beside them (CSS 2.1 §9.5).
use crate::*;
use std::collections::HashMap;

fn margin_size(b: &LayoutBox) -> Size {
    Size {
        width: b.border_box.width + b.margin.left + b.margin.right,
        height: b.border_box.height + b.margin.top + b.margin.bottom,
    }
}

/// Lay out a float whose highest position is the top of `area`, and place it.
pub(crate) fn layout_float(
    float: &mut LayoutBox,
    area: Rect,
    positioned: Rect,
    floats: &Floats,
    ctx: &LayoutContext,
) {
    layout_box(float, area, positioned, ctx);
    let is_left = float.style.float == Float::Left;
    let at = floats.place(area, area.y, margin_size(float), is_left, float.style.clear);
    translate_tree(float, at.x - area.x, at.y - area.y);
}

/// Lay out the inline children of `b` in lines beside `floats`. Returns the content height.
pub(crate) fn layout_lines(
    b: &mut LayoutBox,
    content: Rect,
    positioned: Rect,
    floats: &Floats,
    ctx: &LayoutContext,
) -> f64 {
    let mut area = FloatArea {
        floats,
        content,
        inside: HashMap::new(),
    };
    for child in &mut b.children {
        prepare_inline(child, content, positioned, ctx, &mut area.inside);
    }
    let layout = layout_inline_formatting_context(&mut b.children, content.width, &b.style, &area);
    b.lines = layout.lines;
    assign_inline_geometry(&mut b.children, &b.lines, content.x, content.y);
    if !layout.placed.is_empty() {
        for child in &mut b.children {
            move_floats(child, content, &layout.placed);
        }
    }
    let line_start = empty_line_start(b, content.width);
    for child in &mut b.children {
        static_in_lines(child, line_start, &layout.static_points);
    }
    layout.height
}

/// Lay out the atomic boxes and floats in inline content, before their positions are known.
fn prepare_inline(
    b: &mut LayoutBox,
    cb: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
    inside: &mut HashMap<u64, InlineFloat>,
) {
    if b.is_out_of_flow() {
        return;
    }
    let key = b.node.map(|k| k.as_u64()).unwrap_or(0);
    let clear = b.style.clear;
    if b.is_floating() {
        layout_box(b, cb, positioned, ctx);
        let size = Some((margin_size(b), b.style.float == Float::Left));
        inside.insert(key, InlineFloat { size, clear });
    } else if b.is_atomic_inline() || b.form_state.is_some() || b.replaced_size().is_some() {
        layout_box(b, cb, positioned, ctx);
    } else {
        if b.box_type == BoxType::Inline {
            // As in the space its lines reserve for them, percentages count as zero.
            let (fs, rfs) = (b.style.font_size, ctx.font_size_root);
            b.padding = resolve_insets(&b.style.padding, 0.0, fs, rfs);
            b.margin = resolve_insets(&b.style.margin, 0.0, fs, rfs);
            b.border = Insets {
                top: b.style.borders.top.width,
                right: b.style.borders.right.width,
                bottom: b.style.borders.bottom.width,
                left: b.style.borders.left.width,
            };
        }
        // `<br clear>`: the next line starts below the floats.
        if b.box_type == BoxType::Inline && b.text_content.is_some() && clear != (false, false) {
            inside.insert(key, InlineFloat { size: None, clear });
        }
        for child in &mut b.children {
            prepare_inline(child, cb, positioned, ctx, inside);
        }
    }
}

/// Record the static positions of the out-of-flow boxes in inline content.
fn static_in_lines(b: &mut LayoutBox, line_start: f64, points: &HashMap<u64, StaticPoint>) {
    if b.is_out_of_flow() {
        let inline_level = b.style.display.is_inline_level();
        let point = b.node.and_then(|k| points.get(&k.as_u64()));
        let (x, y) = match point {
            Some(p) if inline_level => (p.x, p.top),
            // A block-level box would start its own line, below the text before it.
            Some(p) if p.x > p.line_start + 0.5 => (0.0, p.bottom),
            Some(p) => (0.0, p.top),
            None if inline_level => (line_start, 0.0),
            None => (0.0, 0.0),
        };
        b.static_position = StaticPosition {
            x,
            y,
            end: (0.0, 0.0),
        };
    } else if b.box_type == BoxType::Inline {
        for child in &mut b.children {
            static_in_lines(child, line_start, points);
        }
    }
}

fn move_floats(b: &mut LayoutBox, laid_out_at: Rect, placed: &HashMap<u64, Point>) {
    if b.is_floating() {
        if let Some(at) = b.node.and_then(|k| placed.get(&k.as_u64())) {
            translate_tree(b, at.x - laid_out_at.x, at.y - laid_out_at.y);
        }
    } else if b.box_type == BoxType::Inline {
        for child in &mut b.children {
            move_floats(child, laid_out_at, placed);
        }
    }
}

/// Lay out a box that must not overlap floats (a new formatting context, a table, a replaced
/// element): beside them if it fits, otherwise below. Returns how far it moved down from `cb`.
pub(crate) fn layout_beside_floats(
    b: &mut LayoutBox,
    cb: Rect,
    positioned: Rect,
    floats: &Floats,
    ctx: &LayoutContext,
) -> f64 {
    let margins = resolve_insets(
        &b.style.margin,
        cb.width,
        b.style.font_size,
        ctx.font_size_root,
    );
    let offset = collapsed_top(b, cb.width, ctx);
    let mut y = cb.y;
    let mut height = 1.0;
    for _ in 0..64 {
        let top = y + offset;
        // The box's own margins may lie under a float.
        let intrusion = |height: f64| {
            let (left, right) = floats.edges(cb, top, top + height);
            (
                (left - cb.x - margins.left).max(0.0),
                (cb.right() - right - margins.right).max(0.0),
            )
        };
        let (left, right) = intrusion(height);
        let beside = Rect {
            x: cb.x + left,
            y,
            width: (cb.width - left - right).max(0.0),
            height: cb.height,
        };
        layout_box(b, beside, positioned, ctx);
        let free = left == 0.0 && right == 0.0;
        // Only the border box has to stay clear of the floats.
        let (from, to) = floats.edges(cb, top, top + height);
        let start = beside.x + margins.left;
        let fits = |width: f64| start + 0.5 >= from && start + width <= to + 0.5;
        let least = if b.style.width == Length::Auto && b.replaced_size().is_none() {
            intrinsic_width(b, true)
                + b.border.left
                + b.border.right
                + b.padding.left
                + b.padding.right
        } else {
            0.0
        };
        if !free && !fits(b.border_box.width.max(least)) {
            let Some(next) = floats.next_bottom(top) else {
                break;
            };
            y = next - offset;
            height = 1.0;
            continue;
        }
        // The laid out height may reach a wider float further down.
        let used = b.border_box.height.max(1.0);
        if used > height && intrusion(used) != (left, right) {
            height = used;
            continue;
        }
        break;
    }
    y - cb.y
}
