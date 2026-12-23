//! Grid containers: sizing the tracks for the items, then placing the items in their areas.
//!
//! Reference (concepts, not code): CSS Grid 2 §6, §10–12 and Taffy `compute/grid`.
use crate::*;
use std::ops::Range;

pub fn layout_grid(b: &mut LayoutBox, cb: Rect, positioned: Rect, ctx: &LayoutContext) {
    let inner = init_container(b, cb, positioned, ctx);
    let definite_height = has_definite_height(b);
    let (row_gap, column_gap) = b
        .style
        .gaps(inner.width, definite_height.then_some(inner.height));
    let basis = |size, gap| TrackBasis {
        size,
        gap,
        font_size: b.style.font_size,
        root_font_size: ctx.font_size_root,
    };
    let across = basis(Some(inner.width), column_gap);
    let mut down = basis(definite_height.then_some(inner.height), row_gap);
    let grid = GridStructure::new(b, &across, &down);
    let positioned = if b.style.contains_positioned() {
        b.padding_box()
    } else {
        positioned
    };

    let justify = b.style.justify_content;
    let justify = justify.along(true, false, b.style.direction_rtl);
    let asked = column_contributions(b, &grid, &across, 0);
    let space = GridSpace::Definite(inner.width);
    let widths = size_tracks(&grid.columns, &asked, space, &across, stretches(justify));
    let columns = Lines::new(&grid.columns, &widths, column_gap, inner.width, justify);

    // The height of each item in its columns decides the rows.
    let container = b.style.clone();
    for item in &grid.items {
        let c = &mut b.children[item.child];
        let area = Rect {
            width: columns.size(item.column),
            ..inner
        };
        let width = item_width(c, &container, area.width, ctx);
        with_indefinite_heights(c, |c| forced_size(c, area, positioned, ctx, width, None));
    }
    let shims = baseline_shims(b, &grid);
    let asked: Vec<Contribution> = grid
        .items
        .iter()
        .zip(&shims)
        .map(|(item, shim)| row_contribution(&b.children[item.child], item, &grid, &down, *shim))
        .collect();
    let align = distribution(b.style.align_content);
    let size_rows =
        |space, basis: &TrackBasis| size_tracks(&grid.rows, &asked, space, basis, stretches(align));
    let mut height = inner.height;
    let heights = if definite_height {
        size_rows(GridSpace::Definite(height), &down)
    } else {
        let natural = size_rows(GridSpace::MaxContent, &down);
        let gutters = gutters(&grid.rows.collapsed, 0..natural.len(), row_gap);
        let content = natural.iter().sum::<f64>() + gutters;
        height = constrained_height(b, content, cb, ctx);
        // Tracks can grow into a `min-height`, and percentages are known now. A `max-height`
        // does not shrink them.
        if height > content + 1e-6 || grid.rows.tracks.iter().any(is_percentage) {
            down.size = Some(height);
            size_rows(GridSpace::Definite(height), &down)
        } else {
            natural
        }
    };
    let rows = Lines::new(&grid.rows, &heights, row_gap, height, align);

    for (item, shim) in grid.items.iter().zip(shims) {
        let c = &mut b.children[item.child];
        let mut area = Rect {
            x: inner.x + columns.start(item.column),
            y: inner.y + rows.start(item.row),
            width: columns.size(item.column),
            height: rows.size(item.row),
        };
        if container.direction_rtl {
            area.x = inner.x + inner.width - columns.start(item.column) - area.width;
        }
        place_item(c, &container, area, (inner, positioned), shim, ctx);
    }
    if !definite_height {
        b.border_box.height =
            height + b.border.top + b.border.bottom + b.padding.top + b.padding.bottom;
    }
    // An out-of-flow child is aligned in the content box (§10.2).
    let content = b.content_box();
    for c in b.children.iter_mut().filter(|c| c.is_out_of_flow()) {
        let end = |own: Option<AlignItems>, all| match own.unwrap_or(all) {
            AlignItems::Center => 0.5,
            AlignItems::FlexEnd => 1.0,
            _ => 0.0,
        };
        let mut x = end(c.style.justify_self, container.justify_items);
        if container.direction_rtl {
            x = 1.0 - x;
        }
        let y = end(c.style.align_self, container.align_items);
        c.static_position = StaticPosition {
            x: content.width * x,
            y: content.height * y,
            end: (x, y),
        };
    }
    finish_box(b, ctx);
}

fn is_percentage(track: &GridTrack) -> bool {
    match track {
        GridTrack::Length(l) | GridTrack::FitContent(l) => has_percent(*l),
        GridTrack::MinMax(min, max) => is_percentage(min) || is_percentage(max),
        _ => false,
    }
}

fn stretches(content: JustifyContent) -> bool {
    matches!(content, JustifyContent::Normal | JustifyContent::Stretch)
}

fn distribution(align: AlignContent) -> JustifyContent {
    match align {
        AlignContent::Normal => JustifyContent::Normal,
        AlignContent::Stretch => JustifyContent::Stretch,
        AlignContent::FlexStart => JustifyContent::FlexStart,
        AlignContent::FlexEnd => JustifyContent::FlexEnd,
        AlignContent::Center => JustifyContent::Center,
        AlignContent::SpaceBetween => JustifyContent::SpaceBetween,
        AlignContent::SpaceAround => JustifyContent::SpaceAround,
        AlignContent::SpaceEvenly => JustifyContent::SpaceEvenly,
    }
}

/// Where the tracks of an axis start and end in the content box.
struct Lines(Vec<Range<f64>>);

impl Lines {
    fn new(
        axis: &GridAxis,
        sizes: &[f64],
        gap: f64,
        available: f64,
        content: JustifyContent,
    ) -> Self {
        let used = sizes.iter().sum::<f64>() + gutters(&axis.collapsed, 0..sizes.len(), gap);
        let shown = axis.collapsed.iter().filter(|c| !**c).count() as f64;
        let free = available - used;
        let room = free.max(0.0);
        let (lead, between) = match content {
            JustifyContent::FlexEnd => (free, 0.0),
            JustifyContent::Center => (free / 2.0, 0.0),
            JustifyContent::SpaceBetween if shown > 1.0 => (0.0, room / (shown - 1.0)),
            JustifyContent::SpaceAround if shown > 0.0 => (room / shown / 2.0, room / shown),
            JustifyContent::SpaceEvenly => (room / (shown + 1.0), room / (shown + 1.0)),
            _ => (0.0, 0.0),
        };
        let (mut at, mut first) = (lead, true);
        let mut lines = Vec::with_capacity(sizes.len());
        for (size, collapsed) in sizes.iter().zip(&axis.collapsed) {
            // The gutters on both sides of a collapsed track coincide.
            if !collapsed {
                if !first {
                    at += gap + between;
                }
                first = false;
            }
            lines.push(at..at + size);
            at += size;
        }
        Self(lines)
    }
    fn start(&self, span: GridSpan) -> f64 {
        self.0[span.start].start
    }
    fn size(&self, span: GridSpan) -> f64 {
        self.0[span.start + span.count - 1].end - self.start(span)
    }
}

/// Boxes with a size or ratio of their own, which `normal` alignment does not stretch (§6.2).
fn has_natural_size(c: &LayoutBox) -> bool {
    let checkable = c.form_state.as_ref().is_some_and(|form| {
        matches!(
            form.kind,
            Some(FormControlKind::Checkbox | FormControlKind::Radio)
        )
    });
    c.replaced_size().is_some() || c.has_preferred_ratio() || checkable
}

fn alignment(c: &LayoutBox, own: Option<AlignItems>, all: AlignItems) -> AlignItems {
    match own.unwrap_or(all) {
        AlignItems::Normal if has_natural_size(c) => AlignItems::FlexStart,
        AlignItems::Normal => AlignItems::Stretch,
        align => align,
    }
}

/// The border box width to force on an item in an area of this `width`.
fn item_width(
    c: &LayoutBox,
    container: &ComputedStyle,
    width: f64,
    ctx: &LayoutContext,
) -> Option<f64> {
    if c.style.width != Length::Auto {
        return None;
    }
    let s = &c.style;
    let margin = resolve_insets(&s.margin, width, s.font_size, ctx.font_size_root);
    let room = (width - margin.left - margin.right).max(0.0);
    let size = c.frame_size(width);
    let frame = size.width;
    if let Some(content) = width_of_content(c, (room - frame).max(0.0)) {
        return Some(content + frame);
    }
    let auto_margin = s.margin.left == Length::Auto || s.margin.right == Length::Auto;
    let replaced = c.replaced_size().is_some();
    // Block layout makes the width of a box with a ratio follow its height, if it has one.
    let normal = s.justify_self.unwrap_or(container.justify_items) == AlignItems::Normal;
    if normal && !auto_margin && !replaced && c.has_preferred_ratio() {
        return None;
    }
    let align = alignment(c, s.justify_self, container.justify_items);
    if align == AlignItems::Stretch && !auto_margin {
        return Some(room);
    }
    if replaced || !c.has_preferred_ratio() && has_natural_size(c) {
        return None;
    }
    let fit = ratio_width(c, size, None, None, || {
        let fit = intrinsic_width(c, false).min((room - frame).max(0.0));
        fit.max(intrinsic_width(c, true))
    });
    Some(fit + frame)
}

/// How far down each baseline-aligned item moves to share the baseline of its row (§10.6).
fn baseline_shims(b: &LayoutBox, grid: &GridStructure) -> Vec<f64> {
    let ascent = |item: &GridItem| {
        let c = &b.children[item.child];
        let align = c.style.align_self.unwrap_or(b.style.align_items);
        (align == AlignItems::Baseline).then(|| baseline_offset(c))
    };
    let ascents: Vec<Option<f64>> = grid.items.iter().map(ascent).collect();
    let mut rows = vec![0.0_f64; grid.rows.tracks.len()];
    for (item, ascent) in grid.items.iter().zip(&ascents) {
        let row = &mut rows[item.row.start];
        *row = row.max(ascent.unwrap_or(0.0));
    }
    let shims = grid.items.iter().zip(ascents);
    shims
        .map(|(item, ascent)| ascent.map_or(0.0, |a| rows[item.row.start] - a))
        .collect()
}

/// What a laid out item asks of its rows.
fn row_contribution(
    c: &LayoutBox,
    item: &GridItem,
    grid: &GridStructure,
    basis: &TrackBasis,
    shim: f64,
) -> Contribution {
    let outer = c.border_box.height + c.margin.top + c.margin.bottom + shim;
    let tracks = &grid.rows.tracks[item.row.range()];
    let minimum = if c.style.height != Length::Auto && !has_percent(c.style.height) {
        outer
    } else {
        let own = definite(c.style.min_height, c).unwrap_or(0.0);
        let frame = c.border.top + c.border.bottom + c.padding.top + c.padding.bottom;
        let own = if c.style.box_sizing == BoxSizing::BorderBox {
            own.max(frame)
        } else {
            own + frame
        };
        let least = own + c.margin.top + c.margin.bottom;
        let automatic = c.style.min_height == Length::Auto && !clips(c.style.overflow_y);
        automatic_minimum(tracks, basis, automatic, least, outer)
    };
    Contribution {
        span: item.row,
        minimum,
        min_content: outer,
        max_content: outer,
    }
}

/// Whether a relatively positioned child moves by a percentage of the height of `c`.
fn offsets_by_percentage(c: &LayoutBox) -> bool {
    c.children.iter().any(|child| {
        child.style.position == Position::Relative
            && (has_percent(child.style.top) || has_percent(child.style.bottom))
    })
}

/// Give an item its final size and place in `area`.
fn place_item(
    c: &mut LayoutBox,
    container: &ComputedStyle,
    area: Rect,
    (inner, positioned): (Rect, Rect),
    shim: f64,
    ctx: &LayoutContext,
) {
    let s = &c.style;
    let auto = |l: Length| l == Length::Auto;
    let (left, right) = (auto(s.margin.left), auto(s.margin.right));
    let (top, bottom) = (auto(s.margin.top), auto(s.margin.bottom));
    let align = alignment(c, s.align_self, container.align_items);
    let stretched = (align == AlignItems::Stretch && auto(s.height) && !top && !bottom)
        .then(|| (area.height - c.margin.top - c.margin.bottom).max(0.0));
    let own = [s.height, s.min_height, s.max_height, s.top, s.bottom];
    let percentages =
        own.into_iter().any(has_percent) || (stretched.is_some() && offsets_by_percentage(c));
    let changes = stretched.is_some_and(|h| (h - c.border_box.height).abs() > 1e-6);
    // The first layout stands unless the height is different now.
    let mut from = inner;
    if percentages || changes {
        let mut width = item_width(c, container, area.width, ctx);
        // The width follows a height that was asked for, unless it was asked for as well.
        if let Some(height) = stretched
            && c.style.width == Length::Auto
            && alignment(c, c.style.justify_self, container.justify_items) != AlignItems::Stretch
            && c.has_preferred_ratio()
        {
            let frame = c.frame_size(area.width);
            let content = (height - frame.height).max(0.0);
            let auto = || c.border_box.width - frame.width;
            width = Some(ratio_width(c, frame, None, Some(content), auto) + frame.width);
        }
        forced_size(c, area, positioned, ctx, width, stretched);
        from = area;
    }
    let share = |free: f64, start: bool, end: bool, align: AlignItems| match (start, end) {
        (true, true) => free.max(0.0) / 2.0,
        (true, false) => free.max(0.0),
        (false, true) => 0.0,
        _ => match align {
            AlignItems::Center => free / 2.0,
            AlignItems::FlexEnd => free,
            _ => 0.0,
        },
    };
    let free = area.width - c.border_box.width - c.margin.left - c.margin.right;
    let justify = alignment(c, c.style.justify_self, container.justify_items);
    let dx = if container.direction_rtl {
        free - share(free, right, left, justify)
    } else {
        share(free, left, right, justify)
    };
    let free = area.height - c.border_box.height - c.margin.top - c.margin.bottom;
    let dy = shim + share(free, top, bottom, align);
    translate_tree(c, area.x + dx - from.x, area.y + dy - from.y);
}
