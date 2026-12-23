//! Flexbox.
use crate::*;

/// One flex line after its items are flexed and measured, before cross placement.
struct FlexLine {
    items: Vec<usize>,
    available: f64,
    /// Main-axis offset of the first item and the extra space between items
    /// (`justify-content`).
    offset: f64,
    extra: f64,
    /// The line's cross size, after `align-content: stretch`.
    cross: f64,
    /// The size of each `auto` margin along the main axis.
    auto_margin: f64,
    /// The shared baseline of its baseline-aligned items, from the cross-start edge.
    ascent: f64,
}

/// How many margins of an item along one axis are `auto`.
fn auto_margins(c: &LayoutBox, horizontal: bool) -> usize {
    let m = &c.style.margin;
    let sides = if horizontal {
        [m.left, m.right]
    } else {
        [m.top, m.bottom]
    };
    sides.iter().filter(|l| **l == Length::Auto).count()
}

/// The border box width of an item of automatic width in a row, as wide as its contents.
fn max_content_width(c: &LayoutBox, available: f64, ctx: &LayoutContext) -> Option<f64> {
    if c.style.width != Length::Auto || c.replaced_size().is_some() {
        return None;
    }
    let content = width_of_content(c, available).unwrap_or_else(|| intrinsic_width(c, false));
    Some(content + horizontal_frame(c, available, ctx))
}

fn horizontal_frame(c: &LayoutBox, available: f64, ctx: &LayoutContext) -> f64 {
    let s = &c.style;
    let padding = resolve_insets(&s.padding, available, s.font_size, ctx.font_size_root);
    padding.left + padding.right + s.borders.left.width + s.borders.right.width
}

/// The border box width of an item in a column that does not stretch: it fits the contents
/// (CSS Flexbox 1 §9.4). `None` leaves it to the block layout of the item.
fn column_item_width(
    c: &LayoutBox,
    align_items: AlignItems,
    available: f64,
    ctx: &LayoutContext,
) -> Option<f64> {
    let s = &c.style;
    let align = s.align_self.unwrap_or(align_items);
    let stretches = align == AlignItems::Stretch && auto_margins(c, true) == 0;
    if s.width != Length::Auto || c.replaced_size().is_some() || stretches {
        return None;
    }
    let margin = resolve_insets(&s.margin, available, s.font_size, ctx.font_size_root);
    let frame = horizontal_frame(c, available, ctx);
    let room = (available - margin.left - margin.right - frame).max(0.0);
    let content = width_of_content(c, room).unwrap_or_else(|| {
        let fit = intrinsic_width(c, false).min(room);
        fit.max(intrinsic_width(c, true))
    });
    Some(content + frame)
}

pub fn layout_flex(b: &mut LayoutBox, cb: Rect, positioned: Rect, ctx: &LayoutContext) {
    let inner = init_container(b, cb, positioned, ctx);
    // `row` follows the inline axis and `column` the block axis (CSS Flexbox 1 §5.1). In a
    // vertical writing mode the inline axis is vertical: top to bottom, or bottom to top in
    // `sideways-lr`, and `direction: rtl` reverses it. Its block axis runs right to left in
    // `vertical-rl`/`sideways-rl` and left to right in `vertical-lr`/`sideways-lr`.
    let wm = b.style.writing_mode;
    let rtl = b.style.direction_rtl;
    let row_like = matches!(
        b.style.flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
    );
    let inline_reversed = if wm.is_vertical() {
        wm.inline_bottom_to_top() != rtl
    } else {
        rtl
    };
    let block_reversed = matches!(wm, WritingMode::VerticalRl | WritingMode::SidewaysRl);
    // `is_row`: the main axis is physically horizontal.
    let is_row = row_like != wm.is_vertical();
    let reverse = matches!(
        b.style.flex_direction,
        FlexDirection::RowReverse | FlexDirection::ColumnReverse
    ) != if row_like {
        inline_reversed
    } else {
        block_reversed
    };
    let direction_reversed = matches!(
        b.style.flex_direction,
        FlexDirection::RowReverse | FlexDirection::ColumnReverse
    );
    let justify = b.style.justify_content;
    let justify = justify.along(row_like, direction_reversed, rtl);
    // Cross-start is at the physical right or bottom; `wrap-reverse` swaps the cross edges.
    let cross_reversed = if row_like {
        block_reversed
    } else {
        inline_reversed
    } != b.style.flex_wrap_reverse;
    let definite_height = has_definite_height(b);
    // In a vertical writing mode the width is the block size: when it is `auto` it fits the
    // content, so the cross size of a vertical main axis is not known until lines are laid
    // out (CSS Writing Modes 4 §7.3).
    let content_width = wm.is_vertical() && !is_row && b.style.width == Length::Auto;
    let main_available = if is_row {
        inner.width
    } else if definite_height {
        inner.height
    } else {
        f64::INFINITY
    };
    // `column-gap` separates items along a `row`-like main axis and `row-gap` separates its
    // lines, whatever the writing mode (CSS Box Alignment 3 §8.1).
    let (row_gap, column_gap) = b
        .style
        .gaps(inner.width, definite_height.then_some(inner.height));
    let (main_gap, cross_gap) = if row_like {
        (column_gap, row_gap)
    } else {
        (row_gap, column_gap)
    };
    let positioned = if b.style.contains_positioned() {
        b.padding_box()
    } else {
        positioned
    };
    let mut bases = vec![0.0; b.children.len()];
    let mut outers: Vec<(usize, f64)> = Vec::new();
    for (i, c) in b.children.iter_mut().enumerate() {
        if matches!(c.style.position, Position::Absolute | Position::Fixed) {
            continue;
        }
        let natural = if is_row {
            max_content_width(c, inner.width, ctx)
        } else {
            column_item_width(c, b.style.align_items, inner.width, ctx)
        };
        with_indefinite_contents(c, |c| forced_size(c, inner, positioned, ctx, natural, None));
        // Percentage bases resolve to content when the container main size
        // is indefinite (including 0% from flex:1). Resolving against zero
        // collapses nested auto-height columns and overlaps following content.
        let indefinite_basis = !main_available.is_finite()
            && match c.style.flex_basis {
                Length::Percent(_) => true,
                Length::Calc(v) => v[1] != 0.0,
                Length::Clamp(v) => v.iter().any(|t| t[1] != 0.0),
                _ => false,
            };
        let base = if c.style.flex_basis != Length::Auto && !indefinite_basis {
            c.style.flex_basis.resolve(
                if is_row { inner.width } else { inner.height },
                c.style.font_size,
                ctx.font_size_root,
            ) + if c.style.box_sizing == BoxSizing::ContentBox {
                if is_row {
                    c.padding.left + c.padding.right + c.border.left + c.border.right
                } else {
                    c.padding.top + c.padding.bottom + c.border.top + c.border.bottom
                }
            } else {
                0.0
            }
        } else if is_row {
            c.border_box.width
        } else {
            c.border_box.height
        };
        bases[i] = base;
        let outer = base
            + if is_row {
                c.margin.left + c.margin.right
            } else {
                c.margin.top + c.margin.bottom
            };
        outers.push((i, outer));
    }
    let line_items: Vec<Vec<usize>> = if !b.style.flex_wrap {
        vec![outers.iter().map(|(i, _)| *i).collect()]
    } else {
        let sizes: Vec<f64> = outers.iter().map(|(_, o)| *o).collect();
        let counts = if b.style.flex_balance {
            balanced_line_counts(&sizes, main_available, main_gap)
        } else {
            greedy_line_counts(&sizes, main_available, main_gap)
        };
        let mut items = outers.iter().map(|(i, _)| *i);
        counts
            .into_iter()
            .map(|n| items.by_ref().take(n).collect())
            .collect()
    };

    // Flex and measure each line.
    let mut sizes = bases.clone();
    let mut frozen = vec![false; b.children.len()];
    let mut lines: Vec<FlexLine> = Vec::new();
    for line in line_items {
        if line.is_empty() {
            continue;
        }
        let margin_sum: f64 = line
            .iter()
            .map(|i| {
                let c = &b.children[*i];
                if is_row {
                    c.margin.left + c.margin.right
                } else {
                    c.margin.top + c.margin.bottom
                }
            })
            .sum();
        let available = if main_available.is_finite() {
            main_available
        } else {
            // The content height within `min-height` and `max-height`.
            let hypothetical = |i: &usize| {
                let c = &b.children[*i];
                let limit = |min| border_main_limit(c, 0.0, is_row, min, ctx);
                bases[*i].min(limit(false)).max(limit(true))
            };
            let content = line.iter().map(hypothetical).sum::<f64>()
                + margin_sum
                + main_gap * (line.len() - 1) as f64;
            constrained_height(b, content, cb, ctx)
        };
        let target_space = (available - margin_sum - main_gap * (line.len() - 1) as f64).max(0.0);
        let growing = target_space > line.iter().map(|i| bases[*i]).sum::<f64>();
        for i in &line {
            sizes[*i] = bases[*i];
            frozen[*i] = false;
        }
        // Freeze at min/max constraints, then redistribute only among flexible
        // items. Each pass freezes at least one item or finishes.
        for _ in 0..=line.len() {
            let free = target_space
                - line
                    .iter()
                    .map(|i| if frozen[*i] { sizes[*i] } else { bases[*i] })
                    .sum::<f64>();
            let factors: f64 = line
                .iter()
                .filter(|i| !frozen[**i])
                .map(|i| {
                    let c = &b.children[*i];
                    if growing {
                        c.style.flex_grow
                    } else {
                        c.style.flex_shrink * bases[*i]
                    }
                })
                .sum();
            let mut violation = false;
            for i in &line {
                if frozen[*i] {
                    continue;
                }
                let c = &b.children[*i];
                let factor = if growing {
                    c.style.flex_grow
                } else {
                    c.style.flex_shrink * bases[*i]
                };
                let proposed = bases[*i]
                    + if factors > 0.0 {
                        free * factor / factors
                    } else {
                        0.0
                    };
                let min = border_main_limit(c, available, is_row, true, ctx);
                let max = border_main_limit(c, available, is_row, false, ctx).max(min);
                sizes[*i] = proposed.clamp(min, max);
                if (sizes[*i] - proposed).abs() > 0.001 {
                    frozen[*i] = true;
                    violation = true;
                }
            }
            if !violation {
                break;
            }
        }
        let occupied = line.iter().map(|i| sizes[*i]).sum::<f64>()
            + margin_sum
            + main_gap * (line.len() - 1) as f64;
        // Auto margins take the free space before `justify-content` does (§8.1).
        let free = available - occupied;
        let autos: usize = line
            .iter()
            .map(|i| auto_margins(&b.children[*i], is_row))
            .sum();
        let auto_margin = if autos > 0 {
            free.max(0.0) / autos as f64
        } else {
            0.0
        };
        let n = line.len() as f64;
        let free = if autos > 0 { free.min(0.0) } else { free };
        let room = free.max(0.0);
        let (offset, extra) = match justify {
            JustifyContent::FlexEnd => (free, 0.0),
            JustifyContent::Center => (free / 2.0, 0.0),
            JustifyContent::SpaceBetween if n > 1.0 => (0.0, room / (n - 1.0)),
            JustifyContent::SpaceAround => (room / (2.0 * n), room / n),
            JustifyContent::SpaceEvenly => (room / (n + 1.0), room / (n + 1.0)),
            _ => (0.0, 0.0),
        };
        // A single-line container's line is as large as the container's cross size.
        let mut cross: f64 = if !b.style.flex_wrap {
            if is_row && definite_height {
                inner.height
            } else if !is_row && !content_width {
                inner.width
            } else {
                0.0
            }
        } else {
            0.0
        };
        // Baseline-aligned items share a baseline, which can make the line taller (§9.4).
        let (mut ascent, mut descent) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for i in &line {
            let c = &mut b.children[*i];
            if is_row {
                let width = Some(sizes[*i]);
                with_indefinite_contents(c, |c| {
                    forced_size(c, inner, positioned, ctx, width, None)
                });
            } else {
                let width = column_item_width(c, b.style.align_items, inner.width, ctx);
                forced_size(c, inner, positioned, ctx, width, Some(sizes[*i]));
            }
            cross = cross.max(if is_row {
                c.border_box.height + c.margin.top + c.margin.bottom
            } else {
                c.border_box.width + c.margin.left + c.margin.right
            });
            let align = c.style.align_self.unwrap_or(b.style.align_items);
            if is_row && align == AlignItems::Baseline {
                let above = baseline_offset(c);
                ascent = ascent.max(above);
                descent = descent.max(c.border_box.height + c.margin.top + c.margin.bottom - above);
            }
        }
        cross = cross.max(ascent + descent);
        if is_row && !definite_height && !b.style.flex_wrap {
            cross = constrained_height(b, cross, cb, ctx);
        }
        lines.push(FlexLine {
            items: line,
            available,
            offset,
            extra,
            cross,
            auto_margin,
            ascent,
        });
    }

    // `align-content` distributes the container's free cross space among the lines of a
    // multi-line container (CSS Flexbox 1 §8.4); `normal` behaves as `stretch`.
    let n = lines.len() as f64;
    let lines_cross: f64 =
        lines.iter().map(|l| l.cross).sum::<f64>() + cross_gap * (n - 1.0).max(0.0);
    let definite_cross = if is_row {
        // A `min-height` or `max-height` can leave free space, too.
        let height = if definite_height {
            inner.height
        } else {
            constrained_height(b, lines_cross, cb, ctx)
        };
        Some(height)
    } else {
        (!content_width).then_some(inner.width)
    };
    let (mut lead, mut between) = (0.0, 0.0);
    if b.style.flex_wrap
        && let Some(container_cross) = definite_cross
        && n > 0.0
    {
        let free = container_cross - lines_cross;
        match b.style.align_content {
            AlignContent::Normal | AlignContent::Stretch if free > 0.0 => {
                for line in &mut lines {
                    line.cross += free / n;
                }
            }
            AlignContent::FlexEnd => lead = free,
            AlignContent::Center => lead = free / 2.0,
            AlignContent::SpaceBetween if free > 0.0 && n > 1.0 => between = free / (n - 1.0),
            AlignContent::SpaceAround if free > 0.0 => {
                between = free / n;
                lead = between / 2.0;
            }
            AlignContent::SpaceEvenly if free > 0.0 => {
                between = free / (n + 1.0);
                lead = between;
            }
            // Negative free space centers `space-around` and `space-evenly` lines.
            AlignContent::SpaceAround | AlignContent::SpaceEvenly => lead = free / 2.0,
            _ => {}
        }
    }
    let total_cross = definite_cross
        .filter(|_| b.style.flex_wrap)
        .unwrap_or(lines.iter().map(|l| l.cross).sum::<f64>() + cross_gap * (n - 1.0).max(0.0));
    let cross_origin = if is_row { inner.y } else { inner.x };

    // Place the items.
    let mut cross_cursor = lead;
    let mut total_main: f64 = 0.0;
    for line in lines {
        let cross = line.cross;
        let origin = if is_row { inner.x } else { inner.y };
        let mut cursor = if reverse {
            origin + line.available - line.offset
        } else {
            origin + line.offset
        };
        for i in line.items {
            let c = &mut b.children[i];
            let align = c.style.align_self.unwrap_or(b.style.align_items);
            let cross_autos = auto_margins(c, !is_row);
            let auto_cross = if is_row {
                c.style.height == Length::Auto
            } else {
                c.style.width == Length::Auto && c.style.width_of_content.is_none()
            };
            if align == AlignItems::Stretch && auto_cross && cross_autos == 0 {
                let size = if is_row {
                    (cross - c.margin.top - c.margin.bottom).max(0.0)
                } else {
                    (cross - c.margin.left - c.margin.right).max(0.0)
                };
                forced_size(
                    c,
                    inner,
                    positioned,
                    ctx,
                    if is_row { Some(sizes[i]) } else { Some(size) },
                    if is_row { Some(size) } else { Some(sizes[i]) },
                );
            }
            let given = |l: Length| {
                if l == Length::Auto {
                    line.auto_margin
                } else {
                    0.0
                }
            };
            let margin = &c.style.margin;
            let (before, after) = if is_row {
                (
                    c.margin.left + given(margin.left),
                    c.margin.right + given(margin.right),
                )
            } else {
                (
                    c.margin.top + given(margin.top),
                    c.margin.bottom + given(margin.bottom),
                )
            };
            // Whether the margin at the physical left or top across the line is `auto`.
            let cross_first = if is_row { margin.top } else { margin.left } == Length::Auto;
            // Margins on the cross-start and cross-end sides.
            let (mut cross_before, mut cross_after) = if is_row {
                (c.margin.top, c.margin.bottom)
            } else {
                (c.margin.left, c.margin.right)
            };
            if cross_reversed {
                std::mem::swap(&mut cross_before, &mut cross_after);
            }
            let cross_size = if is_row {
                c.border_box.height
            } else {
                c.border_box.width
            };
            let extra_cross = cross - cross_size - cross_before - cross_after;
            let auto_before = if cross_reversed {
                cross_autos == 2 || !cross_first
            } else {
                cross_first
            };
            // Distance from the container's cross-start edge to the item's cross-start edge.
            let logical = cross_cursor
                + cross_before
                + match align {
                    _ if cross_autos > 0 && auto_before => {
                        extra_cross.max(0.0) / cross_autos as f64
                    }
                    _ if cross_autos > 0 => 0.0,
                    AlignItems::Center => extra_cross / 2.0,
                    AlignItems::FlexEnd => extra_cross,
                    AlignItems::Baseline if is_row && !cross_reversed => {
                        line.ascent - baseline_offset(c)
                    }
                    _ => 0.0,
                };
            let cross_pos = if cross_reversed {
                cross_origin + total_cross - logical - cross_size
            } else {
                cross_origin + logical
            };
            let main = if reverse {
                cursor -= after + sizes[i];
                cursor
            } else {
                cursor + before
            };
            let (x, y) = if is_row {
                (main, cross_pos)
            } else {
                (cross_pos, main)
            };
            // A relatively positioned item keeps its offset from there.
            let (from_x, from_y) = (inner.x + c.margin.left, inner.y + c.margin.top);
            translate_tree(c, x - from_x, y - from_y);
            if reverse {
                cursor -= before + main_gap + line.extra;
            } else {
                cursor += before + sizes[i] + after + main_gap + line.extra;
            }
        }
        cross_cursor += cross + cross_gap + between;
        total_main = total_main.max(line.available);
    }
    if !definite_height {
        let height = if is_row { total_cross } else { total_main };
        let height = constrained_height(b, height, cb, ctx);
        b.border_box.height =
            height + b.border.top + b.border.bottom + b.padding.top + b.padding.bottom;
    }
    if content_width {
        b.border_box.width =
            total_cross + b.border.left + b.border.right + b.padding.left + b.padding.right;
    }
    // An out-of-flow child is placed as if it were the only item (CSS Flexbox 1 §4.1).
    let content = b.content_box();
    let main_end = match justify {
        JustifyContent::FlexEnd => 1.0,
        JustifyContent::Center | JustifyContent::SpaceAround | JustifyContent::SpaceEvenly => 0.5,
        _ => 0.0,
    };
    let main_end = if reverse { 1.0 - main_end } else { main_end };
    for c in b.children.iter_mut().filter(|c| c.is_out_of_flow()) {
        let cross_end = match c.style.align_self.unwrap_or(b.style.align_items) {
            AlignItems::Center => 0.5,
            AlignItems::FlexEnd => 1.0,
            _ => 0.0,
        };
        let cross_end = if cross_reversed {
            1.0 - cross_end
        } else {
            cross_end
        };
        let end = if is_row {
            (main_end, cross_end)
        } else {
            (cross_end, main_end)
        };
        c.static_position = StaticPosition {
            x: content.width * end.0,
            y: content.height * end.1,
            end,
        };
    }
    finish_box(b, ctx);
}
