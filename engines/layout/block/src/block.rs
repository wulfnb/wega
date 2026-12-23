//! Block formatting context, floats and positioned children.
use crate::*;

pub fn layout_block_or_flow(
    box_node: &mut LayoutBox,
    containing_block: Rect,
    positioned_cb: Rect,
    ctx: &LayoutContext,
) {
    let (fs, rfs) = (box_node.style.font_size, ctx.font_size_root);
    let (cb_w, cb_h) = (containing_block.width, containing_block.height);

    box_node.padding = resolve_insets(&box_node.style.padding, cb_w, fs, rfs);
    box_node.border = Insets {
        top: box_node.style.borders.top.width,
        right: box_node.style.borders.right.width,
        bottom: box_node.style.borders.bottom.width,
        left: box_node.style.borders.left.width,
    };
    box_node.margin = resolve_insets(&box_node.style.margin, cb_w, fs, rfs);
    // Margins do not collapse out of flex and grid items, which `ctx` isolates.
    let collapse_children = ctx.floats.is_some() && collapses_top(box_node, cb_w, ctx);
    box_node.flow_margin_top = if collapse_children {
        collapsed_top(box_node, cb_w, ctx)
    } else {
        box_node.margin.top
    };

    box_node.flow_margin_bottom = box_node.margin.bottom;

    let total_border_w = box_node.border.left + box_node.border.right;
    let total_padding_w = box_node.padding.left + box_node.padding.right;
    let total_border_h = box_node.border.top + box_node.border.bottom;
    let total_padding_h = box_node.padding.top + box_node.padding.bottom;

    let is_absolute =
        box_node.style.position == Position::Absolute || box_node.style.position == Position::Fixed;
    let effective_cb = if is_absolute {
        positioned_containing_block(box_node, positioned_cb, ctx)
    } else {
        containing_block
    };

    // 1. Resolve content width
    let mut content_w = match box_node.style.width {
        Length::Px(px) => {
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (px - total_border_w - total_padding_w).max(0.0)
            } else {
                px
            }
        }
        Length::Percent(pct) => {
            let total = effective_cb.width * (pct / 100.0);
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (total - total_border_w - total_padding_w).max(0.0)
            } else {
                total
            }
        }
        Length::Auto if box_node.style.width_of_content.is_some() => {
            let frame =
                box_node.margin.left + box_node.margin.right + total_border_w + total_padding_w;
            let room = (effective_cb.width - frame).max(0.0);
            width_of_content(box_node, room).unwrap_or(room)
        }
        Length::Auto => {
            if is_absolute {
                // If both left and right are specified, width is stretch
                if box_node.style.left != Length::Auto && box_node.style.right != Length::Auto {
                    let left_v = box_node.style.left.resolve(effective_cb.width, fs, rfs);
                    let right_v = box_node.style.right.resolve(effective_cb.width, fs, rfs);
                    (effective_cb.width
                        - left_v
                        - right_v
                        - box_node.margin.left
                        - box_node.margin.right
                        - total_border_w
                        - total_padding_w)
                        .max(0.0)
                } else {
                    let available = available_width(box_node, containing_block, effective_cb, rfs)
                        - box_node.margin.left
                        - box_node.margin.right
                        - total_border_w
                        - total_padding_w;
                    intrinsic_width(box_node, false)
                        .min(available)
                        .max(intrinsic_width(box_node, true))
                }
            } else if !box_node.inline_level
                && !box_node.is_floating()
                && matches!(
                    box_node.box_type,
                    BoxType::Block
                        | BoxType::AnonymousBlock
                        | BoxType::TableCell
                        | BoxType::Flex
                        | BoxType::Grid
                )
            {
                (cb_w
                    - box_node.margin.left
                    - box_node.margin.right
                    - total_border_w
                    - total_padding_w)
                    .max(0.0)
            } else {
                intrinsic_width(box_node, false)
                    .min(cb_w)
                    .max(intrinsic_width(box_node, true))
            }
        }
        Length::Em(_)
        | Length::Rem(_)
        | Length::Calc(_)
        | Length::Clamp(_)
        | Length::Vw(_)
        | Length::Vh(_) => {
            let width = box_node.style.width.resolve(cb_w, fs, rfs);
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (width - total_border_w - total_padding_w).max(0.0)
            } else {
                width
            }
        }
    };

    if box_node.style.width == Length::Auto
        && let Some((iw, ih)) = box_node.replaced_size()
    {
        if box_node.style.height != Length::Auto {
            content_w =
                box_node.style.height.resolve(effective_cb.height, fs, rfs) * iw / ih.max(1.0);
        } else {
            content_w = iw;
        }
    }
    if let Some(ref form) = box_node.form_state
        && matches!(
            form.kind,
            Some(FormControlKind::Checkbox | FormControlKind::Radio)
        )
        && box_node.style.width == Length::Auto
    {
        content_w = 13.0;
    }
    // Apply min-width and max-width constraints
    content_w = clamp_dimension(
        content_w,
        content_constraint(
            box_node.style.min_width,
            total_border_w + total_padding_w,
            box_node.style.box_sizing,
            effective_cb.width,
            fs,
            rfs,
        ),
        content_constraint(
            box_node.style.max_width,
            total_border_w + total_padding_w,
            box_node.style.box_sizing,
            effective_cb.width,
            fs,
            rfs,
        ),
        effective_cb.width,
        fs,
        rfs,
    );

    let border_box_w = content_w + total_border_w + total_padding_w;

    // Auto margins use the final constrained width. A block whose auto width
    // was reduced by max-width still distributes its remaining inline space.
    let block_axis = matches!(
        box_node.box_type,
        BoxType::Block | BoxType::AnonymousBlock | BoxType::Flex | BoxType::Grid | BoxType::Table
    );
    if !is_absolute && (box_node.style.width != Length::Auto || block_axis) {
        let remaining =
            (cb_w - border_box_w - box_node.margin.left - box_node.margin.right).max(0.0);
        match (
            box_node.style.margin.left == Length::Auto,
            box_node.style.margin.right == Length::Auto,
        ) {
            (true, true) => {
                box_node.margin.left = remaining / 2.0;
                box_node.margin.right = remaining / 2.0;
            }
            (true, false) => box_node.margin.left = remaining,
            (false, true) => box_node.margin.right = remaining,
            _ => {}
        }
    }
    // Between two insets, auto margins take the space a definite width leaves (§10.3.7).
    if is_absolute
        && box_node.style.width != Length::Auto
        && box_node.style.left != Length::Auto
        && box_node.style.right != Length::Auto
    {
        let free = available_width(box_node, containing_block, effective_cb, rfs)
            - border_box_w
            - box_node.margin.left
            - box_node.margin.right;
        let margin = &mut box_node.margin;
        match (
            box_node.style.margin.left == Length::Auto,
            box_node.style.margin.right == Length::Auto,
        ) {
            // A box that is too wide sticks out at the end.
            (true, true) => {
                margin.left = (free / 2.0).max(0.0);
                margin.right = free - margin.left;
            }
            (true, false) => margin.left = free,
            (false, true) => margin.right = free,
            _ => {}
        }
    }
    // 2. Resolve X coordinate
    let x = if is_absolute {
        if box_node.style.left != Length::Auto {
            effective_cb.x
                + box_node.style.left.resolve(effective_cb.width, fs, rfs)
                + box_node.margin.left
        } else if box_node.style.right != Length::Auto {
            effective_cb.x + effective_cb.width
                - box_node.style.right.resolve(effective_cb.width, fs, rfs)
                - box_node.margin.right
                - border_box_w
        } else {
            let margin_box = border_box_w + box_node.margin.left + box_node.margin.right;
            containing_block.x + box_node.static_position.x
                - box_node.static_position.end.0 * margin_box
                + box_node.margin.left
        }
    } else {
        containing_block.x + box_node.margin.left
    };

    // 3. Resolve Y coordinate
    let y = if is_absolute {
        if box_node.style.top != Length::Auto {
            effective_cb.y
                + box_node.style.top.resolve(effective_cb.height, fs, rfs)
                + box_node.margin.top
        } else if box_node.style.bottom != Length::Auto {
            effective_cb.y + effective_cb.height
                - box_node.style.bottom.resolve(effective_cb.height, fs, rfs)
                - box_node.margin.bottom
        } else {
            containing_block.y + box_node.static_position.y + box_node.margin.top
        }
    } else {
        containing_block.y + box_node.flow_margin_top
    };

    box_node.border_box.x = x;
    box_node.border_box.y = y;
    box_node.border_box.width = border_box_w;
    box_node.border_box.height = if box_node.style.height == Length::Auto {
        0.0
    } else {
        let h = box_node.style.height.resolve(effective_cb.height, fs, rfs);
        let frame = total_border_h + total_padding_h;
        let outer = box_node.style.box_sizing == BoxSizing::BorderBox;
        let content = if outer { (h - frame).max(0.0) } else { h };
        constrained_height(box_node, content, effective_cb, ctx) + frame
    };

    // Determine positioned containing block for children
    let this_is_pos = box_node.style.contains_positioned();
    let next_positioned_cb = if this_is_pos {
        box_node.padding_box()
    } else {
        positioned_cb
    };

    let is_inline_level = |c: &LayoutBox| {
        c.box_type == BoxType::Inline || c.box_type == BoxType::Text || c.is_atomic_inline()
    };
    // Out-of-flow children do not decide the kind of formatting context.
    let mut in_flow = box_node
        .children
        .iter()
        .filter(|c| !c.is_out_of_flow() && !c.is_floating());
    let is_ifc = in_flow.clone().next().is_some() && in_flow.all(is_inline_level);

    let own_floats = Floats::default();
    let floats = ctx
        .floats
        .filter(|_| !box_node.establishes_bfc())
        .unwrap_or(&own_floats);
    let collapse_bottom = ctx.floats.is_some() && collapses_bottom(box_node, cb_w, ctx);
    let ctx = &ctx.isolated();

    let mut content_h = if let Some((iw, ih)) = box_node.replaced_size() {
        if box_node.style.height != Length::Auto {
            box_node.style.height.resolve(effective_cb.height, fs, rfs)
        } else {
            content_w * ih / iw.max(1.0)
        }
    } else {
        0.0
    };

    if is_ifc {
        let inner_x = x + box_node.border.left + box_node.padding.left;
        let inner_y = y + box_node.border.top + box_node.padding.top;
        let inner_cb = Rect {
            x: inner_x,
            y: inner_y,
            width: content_w,
            height: box_node.content_box().height,
        };
        content_h = layout_lines(box_node, inner_cb, next_positioned_cb, floats, ctx);
    } else {
        let mut cursor_y = y + box_node.border.top + box_node.padding.top;
        let inner_cb_x = x + box_node.border.left + box_node.padding.left;
        let inner_cb = Rect {
            x: inner_cb_x,
            y: cursor_y,
            width: content_w,
            height: box_node.content_box().height,
        };
        let line_start = empty_line_start(box_node, content_w);
        let rtl = box_node.style.direction_rtl;
        let mut previous_bottom: f64 = 0.0;
        let mut first = true;
        // Whether the margin above comes from an empty block with clearance.
        let mut after_clearance = false;
        for child in &mut box_node.children {
            if child.is_out_of_flow() {
                static_in_block(child, rtl, line_start, content_w, cursor_y - inner_cb.y);
                continue;
            }
            if child.is_floating() {
                let at = Rect {
                    y: cursor_y,
                    ..inner_cb
                };
                layout_float(child, at, next_positioned_cb, floats, ctx);
                continue;
            }
            let top = collapsed_top(child, content_w, ctx);
            if !first {
                cursor_y += collapse_margins(previous_bottom, top) - previous_bottom - top;
            }
            // The child's border box starts at `child_y + top`, or lower to clear floats.
            let mut child_y = cursor_y - if first && collapse_children { top } else { 0.0 };
            let cleared = floats.clearance(child.style.clear);
            let has_clearance = cleared > child_y + top;
            if has_clearance {
                cursor_y += cleared - (child_y + top);
                child_y = cleared - top;
            }
            let child_cb = Rect {
                y: child_y,
                ..inner_cb
            };
            if child.establishes_bfc() && !floats.is_empty() {
                let moved = layout_beside_floats(child, child_cb, next_positioned_cb, floats, ctx);
                cursor_y += moved;
            } else {
                let flow = LayoutContext {
                    floats: Some(floats),
                    ..*ctx
                };
                layout_box(child, child_cb, next_positioned_cb, &flow);
            }

            // The margins of an empty block collapse into one, which collapses with those around.
            after_clearance = child.collapses_through && (has_clearance || after_clearance);
            if child.collapses_through && !(first && collapse_children) && !has_clearance {
                let own = collapse_margins(child.flow_margin_top, child.flow_margin_bottom);
                // The border box of the child starts at `cursor_y + top`.
                let (above, merged) = if first {
                    (top, own)
                } else {
                    let above = collapse_margins(previous_bottom, top);
                    (above, collapse_margins(previous_bottom, own))
                };
                cursor_y += top - above + merged;
                previous_bottom = merged;
                content_h = cursor_y - inner_cb.y;
                first = false;
                continue;
            }
            let child_outer_h = child.border_box.height
                + child.flow_margin_bottom
                + if first && collapse_children {
                    0.0
                } else {
                    child.flow_margin_top
                };
            cursor_y += child_outer_h;
            content_h = cursor_y - inner_cb.y;
            previous_bottom = child.flow_margin_bottom;
            first = false;
        }
        // Margins that collapsed with those of a box with clearance stay inside (§8.3.1).
        if collapse_bottom && !first && !after_clearance {
            content_h -= previous_bottom;
            box_node.flow_margin_bottom =
                collapse_margins(box_node.flow_margin_bottom, previous_bottom);
        }
    }
    // A formatting context root grows to contain its floats (CSS 2.1 §10.6.7).
    if !own_floats.is_empty() {
        let content_y = y + box_node.border.top + box_node.padding.top;
        content_h = content_h.max(own_floats.bottom().unwrap_or(content_y) - content_y);
    }

    // 4. Resolve content height
    let mut final_content_h = match box_node.style.height {
        Length::Px(px) => {
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (px - total_border_h - total_padding_h).max(0.0)
            } else {
                px
            }
        }
        Length::Percent(pct) => {
            let total = effective_cb.height * (pct / 100.0);
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (total - total_border_h - total_padding_h).max(0.0)
            } else {
                total
            }
        }
        Length::Auto => {
            if let Some(ref form) = box_node.form_state {
                if matches!(
                    form.kind,
                    Some(FormControlKind::Checkbox | FormControlKind::Radio)
                ) {
                    13.0
                } else if !matches!(
                    form.kind,
                    Some(FormControlKind::TextInput {
                        is_textarea: true,
                        ..
                    })
                ) && content_h < box_node.style.line_height
                    && !is_absolute
                {
                    // Empty single-line controls keep one line of height.
                    box_node.style.line_height
                } else if is_absolute
                    && box_node.style.top != Length::Auto
                    && box_node.style.bottom != Length::Auto
                {
                    let top_v = box_node.style.top.resolve(effective_cb.height, fs, rfs);
                    let bottom_v = box_node.style.bottom.resolve(effective_cb.height, fs, rfs);
                    (effective_cb.height
                        - top_v
                        - bottom_v
                        - box_node.margin.top
                        - box_node.margin.bottom
                        - total_border_h
                        - total_padding_h)
                        .max(0.0)
                } else {
                    content_h
                }
            } else if is_absolute
                && box_node.style.top != Length::Auto
                && box_node.style.bottom != Length::Auto
            {
                let top_v = box_node.style.top.resolve(effective_cb.height, fs, rfs);
                let bottom_v = box_node.style.bottom.resolve(effective_cb.height, fs, rfs);
                (effective_cb.height
                    - top_v
                    - bottom_v
                    - box_node.margin.top
                    - box_node.margin.bottom
                    - total_border_h
                    - total_padding_h)
                    .max(0.0)
            } else {
                content_h
            }
        }
        Length::Em(_)
        | Length::Rem(_)
        | Length::Calc(_)
        | Length::Clamp(_)
        | Length::Vw(_)
        | Length::Vh(_) => {
            let height = box_node.style.height.resolve(cb_h, fs, rfs);
            if box_node.style.box_sizing == BoxSizing::BorderBox {
                (height - total_border_h - total_padding_h).max(0.0)
            } else {
                height
            }
        }
    };

    // Apply min-height and max-height constraints
    final_content_h = clamp_dimension(
        final_content_h,
        content_constraint(
            box_node.style.min_height,
            total_border_h + total_padding_h,
            box_node.style.box_sizing,
            effective_cb.height,
            fs,
            rfs,
        ),
        content_constraint(
            box_node.style.max_height,
            total_border_h + total_padding_h,
            box_node.style.box_sizing,
            effective_cb.height,
            fs,
            rfs,
        ),
        effective_cb.height,
        fs,
        rfs,
    );

    let border_box_h = final_content_h + total_border_h + total_padding_h;
    box_node.collapses_through = collapse_bottom
        && border_box_h == 0.0
        && total_border_h + total_padding_h == 0.0
        && box_node.lines.is_empty();
    box_node.border_box.height = border_box_h;
    center_control_text(box_node);

    // If absolute element was positioned by bottom only, adjust y now that height is known
    if is_absolute && box_node.style.top == Length::Auto && box_node.style.bottom != Length::Auto {
        box_node.border_box.y = effective_cb.y + effective_cb.height
            - box_node.style.bottom.resolve(effective_cb.height, fs, rfs)
            - box_node.margin.bottom
            - border_box_h;
    }
    if is_absolute && box_node.style.top == Length::Auto && box_node.style.bottom == Length::Auto {
        let margin_box = border_box_h + box_node.margin.top + box_node.margin.bottom;
        box_node.border_box.y -= box_node.static_position.end.1 * margin_box;
    }
    // Auto margins center a box of definite height between `top` and `bottom` (§10.6.4).
    if is_absolute
        && box_node.style.height != Length::Auto
        && box_node.style.top != Length::Auto
        && box_node.style.bottom != Length::Auto
    {
        let free = effective_cb.height
            - box_node.style.top.resolve(effective_cb.height, fs, rfs)
            - box_node.style.bottom.resolve(effective_cb.height, fs, rfs)
            - border_box_h
            - box_node.margin.top
            - box_node.margin.bottom;
        let margin = &mut box_node.margin;
        match (
            box_node.style.margin.top == Length::Auto,
            box_node.style.margin.bottom == Length::Auto,
        ) {
            (true, true) => (margin.top, margin.bottom) = (free / 2.0, free / 2.0),
            (true, false) => margin.top = free,
            (false, true) => margin.bottom = free,
            _ => {}
        }
        if box_node.style.margin.top == Length::Auto {
            box_node.border_box.y += box_node.margin.top;
        }
    }

    // 5. Apply relative positioning offsets
    if box_node.style.position == Position::Relative {
        if box_node.style.left != Length::Auto {
            let left_off = box_node.style.left.resolve(cb_w, fs, rfs);
            box_node.border_box.x += left_off;
        } else if box_node.style.right != Length::Auto {
            let right_off = box_node.style.right.resolve(cb_w, fs, rfs);
            box_node.border_box.x -= right_off;
        }

        if box_node.style.top != Length::Auto {
            let top_off = box_node.style.top.resolve(cb_h, fs, rfs);
            box_node.border_box.y += top_off;
        } else if box_node.style.bottom != Length::Auto {
            let bottom_off = box_node.style.bottom.resolve(cb_h, fs, rfs);
            box_node.border_box.y -= bottom_off;
        }
    }

    // Move descendants with relative/bottom positioning; local line geometry
    // stays relative to its owning block.
    let dx = box_node.border_box.x - x;
    let dy = box_node.border_box.y - y;
    for child in &mut box_node.children {
        if !matches!(child.style.position, Position::Absolute | Position::Fixed) {
            translate_tree(child, dx, dy);
        }
    }
    finish_box(box_node, ctx);
}
