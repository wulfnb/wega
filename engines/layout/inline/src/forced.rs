//! Layout of items and cells at the size their container decides, and its reuse.
//!
//! Containers lay their items out to measure them and again in place. The second layout is
//! skipped if it would give the same result (see [`LayoutCache`]).
use crate::*;

/// Give `b` the size it had when it was measured with the same inputs, or lay it out with its
/// percentage heights hidden. Only its size is up to date afterwards, not its contents.
pub fn measure_item(
    b: &mut LayoutBox,
    cb: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
    width: Option<f64>,
) {
    // The percentages are always hidden here, whether a box outside did that already or not.
    let inputs = LayoutInputs {
        indefinite: true,
        ..inputs(b, cb, ctx, width, None)
    };
    if let Some(known) = b.cache.measured.as_deref().filter(|m| m.inputs == inputs) {
        b.border_box.width = known.border_box.width;
        b.border_box.height = known.border_box.height;
        (b.padding, b.border, b.margin) = (known.padding, known.border, known.margin);
        return;
    }
    with_indefinite_contents(b, |b| forced_size(b, cb, positioned, ctx, width, None));
    let layout = b.cache.layout.as_deref();
    b.cache.measured = layout.map(|l| Box::new(Measured { inputs, ..*l }));
}

fn inputs(
    b: &LayoutBox,
    cb: Rect,
    ctx: &LayoutContext,
    width: Option<f64>,
    height: Option<f64>,
) -> LayoutInputs {
    LayoutInputs {
        containing: Size {
            width: cb.width,
            height: cb.height,
        },
        viewport: Size {
            width: ctx.viewport_width,
            height: ctx.viewport_height,
        },
        width,
        height,
        heights: [b.style.height, b.style.min_height, b.style.max_height],
        indefinite: b.cache.indefinite,
    }
}

/// Move the contents of `b` into place if they were laid out as `inputs` ask.
fn reuse(b: &mut LayoutBox, cb: Rect, inputs: &LayoutInputs) -> bool {
    let Some(last) = b.cache.layout.as_deref().copied() else {
        return false;
    };
    let height = if is_same(&last, inputs) {
        last.border_box.height
    } else if same_but_height(&last, inputs) && ignores_height(b) {
        let Some(natural) = last.natural_height else {
            return false;
        };
        let height = match inputs.height {
            Some(height) => height
                .max(last.padding.top + last.padding.bottom + last.border.top + last.border.bottom),
            None if b.style.height == Length::Auto => natural,
            None => return false,
        };
        // Other containers share out a height that differs from their natural one.
        if !is_plain_block(b) && (height != natural || last.border_box.height != natural) {
            return false;
        }
        height
    } else {
        return false;
    };
    // Fixed boxes with a static position do not move along (see `translate_tree`).
    if has_fixed(b) {
        return false;
    }
    if last.shift != 0.0 {
        move_contents(b, -last.shift);
    }
    let (x, y) = (cb.x + last.border_box.x, cb.y + last.border_box.y);
    translate_tree(b, x - b.border_box.x, y - b.border_box.y);
    b.border_box.width = last.border_box.width;
    b.border_box.height = height;
    (b.padding, b.border, b.margin) = (last.padding, last.border, last.margin);
    if height != last.border_box.height {
        update_overflow(b);
    }
    b.cache.layout = Some(Box::new(Measured {
        inputs: *inputs,
        border_box: Rect {
            height,
            ..last.border_box
        },
        shift: 0.0,
        ..last
    }));
    true
}

/// Whether a layout with `inputs` differs from the `last` one at most by the height. A box that
/// is told to be as wide as it was lays its contents out the same way.
fn same_but_height(last: &Measured, inputs: &LayoutInputs) -> bool {
    same_width(last, inputs)
        && last.inputs.containing.width == inputs.containing.width
        && last.inputs.viewport == inputs.viewport
        && !last.inputs.indefinite
        && !inputs.indefinite
}

fn same_width(last: &Measured, inputs: &LayoutInputs) -> bool {
    last.inputs.width == inputs.width || inputs.width == Some(last.border_box.width)
}

fn is_same(last: &Measured, inputs: &LayoutInputs) -> bool {
    let width = inputs.width;
    same_width(last, inputs)
        && LayoutInputs {
            width,
            ..last.inputs
        } == *inputs
}

fn is_plain_block(b: &LayoutBox) -> bool {
    matches!(
        b.box_type,
        BoxType::Block | BoxType::AnonymousBlock | BoxType::TableCell
    )
}

/// Whether nothing in `b` depends on its height, or on that of its containing block: a plain
/// block at any height, another container as long as it has its natural height.
fn ignores_height(b: &LayoutBox) -> bool {
    let s = &b.style;
    let row = matches!(
        s.flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
    ) && !s.writing_mode.is_vertical();
    let container = match b.box_type {
        BoxType::Flex => row && s.row_gap_percent == 0.0,
        BoxType::Grid => {
            s.grid_template_rows.is_empty()
                && s.grid_auto_rows.is_empty()
                && s.row_gap_percent == 0.0
        }
        BoxType::Table => true,
        _ => is_plain_block(b),
    };
    container
        && b.form_state.is_none()
        && !b.has_preferred_ratio()
        && b.replaced_size().is_none()
        && matches!(s.min_height, Length::Auto | Length::Px(0.0))
        && s.max_height == Length::Auto
        && !has_percent(s.top)
        && !has_percent(s.bottom)
        && !(s.contains_positioned() && has_positioned(b))
        && !contents_have_percentages(b)
}

fn has_positioned(b: &LayoutBox) -> bool {
    b.children
        .iter()
        .any(|c| c.is_out_of_flow() || has_positioned(c))
}

fn has_fixed(b: &LayoutBox) -> bool {
    b.children
        .iter()
        .any(|c| c.style.position == Position::Fixed || has_fixed(c))
}

/// Whether a height in `b` is a percentage of its automatic height.
fn contents_have_percentages(b: &LayoutBox) -> bool {
    b.children.iter().filter(|c| !c.is_out_of_flow()).any(|c| {
        let s = &c.style;
        [s.height, s.min_height, s.max_height, s.top, s.bottom]
            .into_iter()
            .any(has_percent)
            || (s.height == Length::Auto && contents_have_percentages(c))
    })
}

/// Move the contents of `b` down inside it.
pub fn move_contents(b: &mut LayoutBox, dy: f64) {
    if dy == 0.0 {
        return;
    }
    let contained = b.style.contains_positioned();
    for child in &mut b.children {
        let is_static = child.style.top == Length::Auto && child.style.bottom == Length::Auto;
        if child.is_out_of_flow() {
            child.static_position.y += dy;
            if !(contained && is_static) {
                continue;
            }
        }
        translate_tree(child, 0.0, dy);
    }
    for line in &mut b.lines {
        line.rect.y += dy;
        line.baseline += dy;
        for inline in &mut line.inline_boxes {
            inline.rect.y += dy;
        }
        for run in &mut line.text_runs {
            run.rect.y += dy;
            for glyph in &mut run.glyphs {
                glyph.y += dy as f32;
            }
        }
    }
    if let Some(layout) = &mut b.cache.layout {
        layout.shift += dy;
    }
}

/// Lay out an item or cell whose container decides its size, a border box. The container also
/// shares out its auto margins, which are zero here.
pub fn forced_size(
    b: &mut LayoutBox,
    cb: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
    width: Option<f64>,
    height: Option<f64>,
) {
    let inputs = inputs(b, cb, ctx, width, height);
    if reuse(b, cb, &inputs) {
        return;
    }
    // The natural height stays known when only the height changes.
    let known = b
        .cache
        .layout
        .as_deref()
        .filter(|l| same_but_height(l, &inputs) && ignores_height(b))
        .and_then(|l| l.natural_height);
    b.cache.layout = None;
    lay_out(b, cb, positioned, ctx, width, height);
    let natural =
        (height.is_none() && b.style.height == Length::Auto).then_some(b.border_box.height);
    b.cache.layout = Some(Box::new(Measured {
        inputs,
        border_box: Rect {
            x: b.border_box.x - cb.x,
            y: b.border_box.y - cb.y,
            ..b.border_box
        },
        padding: b.padding,
        border: b.border,
        margin: b.margin,
        natural_height: natural.or(known),
        shift: 0.0,
    }));
}

fn lay_out(
    b: &mut LayoutBox,
    cb: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
    width: Option<f64>,
    height: Option<f64>,
) {
    let old = (b.style.width, b.style.height);
    if let Some(w) = width {
        let padding = resolve_insets(
            &b.style.padding,
            cb.width,
            b.style.font_size,
            ctx.font_size_root,
        );
        let extra = if b.style.box_sizing == BoxSizing::BorderBox {
            0.0
        } else {
            padding.left + padding.right + b.style.borders.left.width + b.style.borders.right.width
        };
        b.style.width = Length::Px((w - extra).max(0.0));
    }
    if let Some(h) = height {
        let padding = resolve_insets(
            &b.style.padding,
            cb.width,
            b.style.font_size,
            ctx.font_size_root,
        );
        let extra = if b.style.box_sizing == BoxSizing::BorderBox {
            0.0
        } else {
            padding.top + padding.bottom + b.style.borders.top.width + b.style.borders.bottom.width
        };
        b.style.height = Length::Px((h - extra).max(0.0));
    }
    let margin = b.style.margin;
    let m = &mut b.style.margin;
    for side in [&mut m.top, &mut m.right, &mut m.bottom, &mut m.left] {
        if *side == Length::Auto {
            *side = Length::Px(0.0);
        }
    }
    layout_box(b, cb, positioned, ctx);
    b.style.margin = margin;
    b.style.width = old.0;
    b.style.height = old.1;
}
