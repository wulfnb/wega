//! Table layout: captions, column widths, row heights, and the boxes of rows, row groups and
//! columns.
//!
//! Reference (concepts, not code): CSS 2.1 §17.4–17.5 and Servo `layout/table/layout.rs`.
use crate::{borders::place_borders, *};

/// The horizontal and vertical lines of the grid, in document coordinates.
pub(crate) struct Tracks {
    /// `(start, size)` of each column; right-to-left tables count from the right.
    pub columns: Vec<(f64, f64)>,
    pub rows: Vec<(f64, f64)>,
}

impl Tracks {
    /// The rectangle of consecutive columns and rows.
    fn rect(&self, column: usize, columns: usize, row: usize, rows: usize) -> Rect {
        let span = |tracks: &[(f64, f64)]| {
            let start = tracks.iter().map(|t| t.0).fold(f64::INFINITY, f64::min);
            let end = tracks.iter().map(|t| t.0 + t.1).fold(start, f64::max);
            (start, end - start)
        };
        let (x, width) = span(&self.columns[column..column + columns]);
        let (y, height) = span(&self.rows[row..row + rows]);
        Rect {
            x,
            y,
            width,
            height,
        }
    }
}

pub fn layout_table(b: &mut LayoutBox, cb: Rect, positioned: Rect, ctx: &LayoutContext) {
    let grid = TableGrid::new(b);
    let mut inner = init_container(b, cb, positioned, ctx);
    let columns = TableColumns::measure(b, &grid, inner.width, 0);
    // A table is never narrower than its columns and captions, whatever its `width` says.
    let needed = columns.min_width().max(columns.caption);
    if inner.width + 0.001 < needed {
        let style = (b.style.width, b.style.max_width, b.style.box_sizing);
        b.style.width = Length::Px(needed);
        b.style.max_width = Length::Auto;
        b.style.box_sizing = BoxSizing::ContentBox;
        inner = init_container(b, cb, positioned, ctx);
        (b.style.width, b.style.max_width, b.style.box_sizing) = style;
    }
    let widths = columns.distribute(inner.width);
    let hidden: Vec<bool> = columns.columns.iter().map(|c| c.hidden).collect();
    let spacing = b.style.border_spacing;
    // Collapsed columns take their width and spacing out of the table (CSS Tables 3 §3.10).
    let shown = widths.iter().zip(&hidden).filter(|(_, hidden)| !**hidden);
    let shown: f64 = shown.map(|(width, _)| width + spacing.0).sum();
    if hidden.contains(&true) && shown + spacing.0 < inner.width {
        b.border_box.width -= inner.width - shown - spacing.0;
        inner.width = shown + spacing.0;
    }
    let positioned = if !b.style.contains_positioned() {
        positioned
    } else {
        b.padding_box()
    };
    let outer = b.border_box;
    let above = captions(b, false, outer.y, outer, positioned, ctx);
    inner.y += above;
    let columns = column_tracks(&widths, &hidden, inner, spacing.0, b.style.direction_rtl);
    let rows = Rows::measure(b, &grid, &columns, inner, positioned, ctx);
    let heights = rows.grown(b, &grid, inner.height - spacing.1);
    let mut y = inner.y + if heights.is_empty() { 0.0 } else { spacing.1 };
    let rows_track = heights
        .iter()
        .enumerate()
        .map(|(r, height)| {
            let start = y;
            if !grid.row(b, r).style.visibility_collapse {
                y += height + spacing.1;
            }
            (start, *height)
        })
        .collect();
    let tracks = Tracks {
        columns,
        rows: rows_track,
    };
    place_parts(b, &grid, &tracks);
    place_cells(b, &grid, &tracks, &rows, positioned, ctx);
    let content = (y - inner.y).max(inner.height);
    let frame = b.padding.top + b.padding.bottom + b.border.top + b.border.bottom;
    let grid_box = Rect {
        y: outer.y + above,
        height: content + frame,
        ..outer
    };
    let below = captions(b, true, grid_box.bottom(), outer, positioned, ctx);
    b.border_box.height = above + grid_box.height + below;
    if above + below > 0.0 {
        b.table.get_or_insert_default().grid = Some(grid_box);
    }
    place_borders(b, &grid, &tracks);
    finish_box(b, ctx);
}

/// Lay out the captions on one side from `y` on; returns their height with margins.
fn captions(
    b: &mut LayoutBox,
    bottom: bool,
    y: f64,
    outer: Rect,
    positioned: Rect,
    ctx: &LayoutContext,
) -> f64 {
    let mut height = 0.0;
    for caption in &mut b.children {
        if !caption.is_caption() || caption.style.caption_bottom != bottom {
            continue;
        }
        let cb = Rect {
            y: y + height,
            height: 0.0,
            ..outer
        };
        // The margins of a caption do not collapse with anything.
        let style = &caption.style;
        let margin = resolve_insets(
            &style.margin,
            outer.width,
            style.font_size,
            ctx.font_size_root,
        );
        caption.flow_margin_top = margin.top;
        layout_box(caption, cb, positioned, ctx);
        height += margin.top + caption.border_box.height + margin.bottom;
    }
    height
}

fn column_tracks(
    widths: &[f64],
    hidden: &[bool],
    inner: Rect,
    spacing: f64,
    rtl: bool,
) -> Vec<(f64, f64)> {
    let mut x = spacing;
    widths
        .iter()
        .zip(hidden)
        .map(|(width, hidden)| {
            let start = if rtl {
                inner.right() - x - width
            } else {
                inner.x + x
            };
            if !hidden {
                x += width + spacing;
            }
            (start, *width)
        })
        .collect()
}

/// What the cells of a table need: the height of each row, and how each cell's content is
/// moved down inside it.
struct Rows {
    heights: Vec<f64>,
    /// The baseline shared by the baseline-aligned cells of each row, from the row's top.
    baselines: Vec<f64>,
    /// For each cell, its height without stretching and its baseline from its top.
    cells: Vec<(f64, f64)>,
}

impl Rows {
    fn measure(
        b: &mut LayoutBox,
        grid: &TableGrid,
        columns: &[(f64, f64)],
        inner: Rect,
        positioned: Rect,
        ctx: &LayoutContext,
    ) -> Self {
        let count = grid.rows.len();
        let spacing = b.style.border_spacing.1;
        let mut out = Self {
            heights: vec![0.0; count],
            baselines: vec![0.0; count],
            cells: Vec::with_capacity(grid.cells.len()),
        };
        let mut wanted = Vec::with_capacity(grid.cells.len());
        for at in &grid.cells {
            let width = Tracks {
                columns: columns.to_vec(),
                rows: vec![(0.0, 0.0)],
            }
            .rect(at.column, at.columns, 0, 1)
            .width;
            let cell = grid.cell_mut(b, at);
            // `height` is a minimum for a cell, and `vertical-align` needs the natural height.
            let height = std::mem::replace(&mut cell.style.height, Length::Auto);
            let cb = Rect { width, ..inner };
            forced_size(cell, cb, positioned, ctx, Some(width), None);
            cell.style.height = height;
            let natural = cell.border_box.height;
            let frame =
                cell.padding.top + cell.padding.bottom + cell.border.top + cell.border.bottom;
            let authored = definite(height, cell).map_or(0.0, |h| {
                if cell.style.box_sizing == BoxSizing::BorderBox {
                    h
                } else {
                    h + frame
                }
            });
            let content_bottom = natural - cell.padding.bottom - cell.border.bottom;
            let baseline =
                first_baseline(cell).map_or(content_bottom, |line| line - cell.border_box.y);
            out.cells.push((natural, baseline));
            wanted.push(natural.max(authored));
            if is_baseline(cell) {
                out.baselines[at.row] = out.baselines[at.row].max(baseline);
            }
        }
        for (r, height) in out.heights.iter_mut().enumerate() {
            let row = grid.row(b, r);
            *height = definite(row.style.height, row).unwrap_or(0.0);
        }
        // How far a cell reaches below the top of its row.
        let extent = |b: &LayoutBox, i: usize, at: &GridCell| {
            let (natural, baseline) = out.cells[i];
            if is_baseline(grid.cell(b, at)) {
                wanted[i].max(out.baselines[at.row] + natural - baseline)
            } else {
                wanted[i]
            }
        };
        let mut heights = std::mem::take(&mut out.heights);
        for (i, at) in grid.cells.iter().enumerate().filter(|(_, c)| c.rows == 1) {
            heights[at.row] = heights[at.row].max(extent(b, i, at));
        }
        let mut spanning: Vec<_> = grid.cells.iter().enumerate().collect();
        spanning.retain(|(_, c)| c.rows > 1);
        spanning.sort_by_key(|(_, c)| c.rows);
        for (i, at) in spanning {
            let need = extent(b, i, at) - spacing * (at.rows - 1) as f64;
            grow(b, grid, &mut heights, at.row..at.row + at.rows, need);
        }
        // A row group's `height` is a minimum for its rows together.
        for (i, section) in b.children.iter().enumerate() {
            let rows: Vec<usize> = (0..count)
                .filter(|r| grid.rows[*r].section == Some(i))
                .collect();
            if let (Some(first), Some(height)) =
                (rows.first(), definite(section.style.height, section))
            {
                let need = height - spacing * (rows.len() - 1) as f64;
                grow(b, grid, &mut heights, *first..first + rows.len(), need);
            }
        }
        for (r, height) in heights.iter_mut().enumerate() {
            if grid.row(b, r).style.visibility_collapse {
                *height = 0.0;
            }
        }
        out.heights = heights;
        out
    }

    /// The row heights once they fill `available`, the authored height of the table.
    fn grown(&self, b: &LayoutBox, grid: &TableGrid, available: f64) -> Vec<f64> {
        let mut heights = self.heights.clone();
        let count = heights.len();
        let shown = (0..count).filter(|r| !grid.row(b, *r).style.visibility_collapse);
        let spacing = b.style.border_spacing.1 * shown.count() as f64;
        let need = available - spacing;
        // Percentages of the table's height come first, as far as there is spare height.
        let mut spare = need - heights.iter().sum::<f64>();
        for (r, height) in heights.iter_mut().enumerate() {
            if let Length::Percent(p) = grid.row(b, r).style.height {
                let more = (need * p / 100.0 - *height).clamp(0.0, spare.max(0.0));
                *height += more;
                spare -= more;
            }
        }
        grow(b, grid, &mut heights, 0..count, need);
        heights
    }
}

/// Raise the heights of `rows` to a sum of `need`: rows without an authored height first, in
/// proportion to their heights.
fn grow(
    b: &LayoutBox,
    grid: &TableGrid,
    heights: &mut [f64],
    rows: std::ops::Range<usize>,
    need: f64,
) {
    let missing = need - heights[rows.clone()].iter().sum::<f64>();
    let shown: Vec<usize> = rows
        .filter(|r| !grid.row(b, *r).style.visibility_collapse)
        .collect();
    if missing <= 0.0 || shown.is_empty() {
        return;
    }
    let auto: Vec<usize> = shown
        .iter()
        .copied()
        .filter(|r| grid.row(b, *r).style.height == Length::Auto)
        .collect();
    let rows = if auto.is_empty() { shown } else { auto };
    let total: f64 = rows.iter().map(|r| heights[*r]).sum();
    let even = 1.0 / rows.len() as f64;
    for r in rows {
        heights[r] += missing
            * if total > 0.0 {
                heights[r] / total
            } else {
                even
            };
    }
}

/// `vertical-align` values without a meaning for cells act as `baseline` (CSS 2.1 §17.5.3).
fn is_baseline(cell: &LayoutBox) -> bool {
    !matches!(
        cell.style.vertical_align,
        VerticalAlign::Top | VerticalAlign::Middle | VerticalAlign::Bottom
    )
}

fn place_cells(
    b: &mut LayoutBox,
    grid: &TableGrid,
    tracks: &Tracks,
    rows: &Rows,
    positioned: Rect,
    ctx: &LayoutContext,
) {
    for (at, (natural, baseline)) in grid.cells.iter().zip(&rows.cells) {
        let rect = tracks.rect(at.column, at.columns, at.row, at.rows);
        // A positioned row or row group contains the positioned boxes in its cells.
        let row = grid.row(b, at.row);
        let section = grid.rows[at.row].section.map(|i| &b.children[i]);
        let positioned = [Some(row), section]
            .into_iter()
            .flatten()
            .find(|p| p.style.contains_positioned())
            .map_or(positioned, |p| p.border_box);
        let collapsed = row.style.visibility_collapse || rect.width == 0.0 && at.columns == 1;
        let cell = grid.cell_mut(b, at);
        forced_size(
            cell,
            rect,
            positioned,
            ctx,
            Some(rect.width),
            Some(rect.height),
        );
        // The content decides nothing about the size any more.
        cell.border_box.height = rect.height;
        let spare = (rect.height - natural).max(0.0);
        let offset = match cell.style.vertical_align {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Middle => spare / 2.0,
            VerticalAlign::Bottom => spare,
            _ => (rows.baselines[at.row] - baseline).max(0.0),
        };
        move_content(cell, offset);
        if collapsed {
            hide(cell);
        }
    }
}

fn hide(b: &mut LayoutBox) {
    b.style.visible = false;
    b.lines.clear();
    b.children.iter_mut().for_each(hide);
}

/// Move the content of a cell down inside its box.
fn move_content(cell: &mut LayoutBox, dy: f64) {
    if dy == 0.0 {
        return;
    }
    let contained = cell.style.contains_positioned();
    for child in &mut cell.children {
        let is_static = child.style.top == Length::Auto && child.style.bottom == Length::Auto;
        if child.is_out_of_flow() {
            child.static_position.y += dy;
            if !(contained && is_static) {
                continue;
            }
        }
        translate_tree(child, 0.0, dy);
    }
    for line in &mut cell.lines {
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
}

/// Give rows, row groups and columns their boxes, and the cells their backgrounds show in.
fn place_parts(b: &mut LayoutBox, grid: &TableGrid, tracks: &Tracks) {
    let (columns, rows) = (tracks.columns.len(), tracks.rows.len());
    if columns == 0 || rows == 0 {
        return;
    }
    let areas = |select: &dyn Fn(&GridCell) -> bool| -> Option<Box<TableBox>> {
        let areas = grid
            .cells
            .iter()
            .filter(|c| select(c))
            .map(|c| tracks.rect(c.column, c.columns, c.row, c.rows))
            .collect();
        Some(Box::new(TableBox {
            areas,
            ..Default::default()
        }))
    };
    for r in 0..rows {
        let row = grid.row_mut(b, r);
        row.border_box = tracks.rect(0, columns, r, 1);
        row.table = areas(&|c| c.row == r);
    }
    for (i, child) in b.children.iter_mut().enumerate() {
        let of_group = |c: usize| grid.columns[c].group == Some(i);
        match child.style.display {
            Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {
                let mut own = (0..rows).filter(|r| grid.rows[*r].section == Some(i));
                if let Some(first) = own.next() {
                    child.border_box = tracks.rect(0, columns, first, 1 + own.count());
                    child.table = areas(&|c| grid.rows[c.row].section == Some(i));
                }
            }
            Display::TableColumnGroup => {
                let mut own = (0..columns).filter(|c| of_group(*c));
                if let Some(first) = own.next() {
                    child.border_box = tracks.rect(first, 1 + own.count(), 0, rows);
                    child.table = areas(&|c| of_group(c.column));
                }
            }
            _ => {}
        }
    }
    for c in 0..columns {
        let Some((i, j)) = grid.columns[c].column else {
            continue;
        };
        // A `col` with a span has one box around all its columns.
        let same = |other: usize| {
            grid.columns
                .get(other)
                .is_some_and(|o| o.column == Some((i, j)))
        };
        if c > 0 && same(c - 1) {
            continue;
        }
        let count = (c..columns).take_while(|o| same(*o)).count();
        let column = match j {
            Some(j) => &mut b.children[i].children[j],
            None => &mut b.children[i],
        };
        column.border_box = tracks.rect(c, count, 0, rows);
        column.table = areas(&|cell| (c..c + count).contains(&cell.column));
    }
}
