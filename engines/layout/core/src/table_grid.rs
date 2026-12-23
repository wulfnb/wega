//! The row and column structure of a table, and its collapsed borders.
//!
//! Reference (concepts, not code): CSS 2.1 §17.5–17.6 and Servo `layout/table`.
use crate::*;

/// Most columns a table may have.
pub const MAX_COLUMNS: usize = 1000;

/// What a table, row, row group or column paints besides its own box.
#[derive(Debug, Clone, Default)]
pub struct TableBox {
    /// A table with captions: the box around its rows, which carries background and borders.
    pub grid: Option<Rect>,
    /// A row, row group or column: the cells its background shows in.
    pub areas: Vec<Rect>,
    /// The borders of a table with `border-collapse: collapse`, resolved from its styles…
    pub collapsed: Option<CollapsedBorders>,
    /// …and placed by layout.
    pub edges: Vec<(Rect, Color)>,
}

/// The winning border on each grid line, `BorderSide::default()` where there is none.
#[derive(Debug, Clone, Default)]
pub struct CollapsedBorders {
    /// `(rows + 1) * columns`, by row line.
    pub horizontal: Vec<BorderSide>,
    /// `rows * (columns + 1)`, by row.
    pub vertical: Vec<BorderSide>,
}

/// Where a cell is, as `rows[row].path` and `child`, and which slots it takes.
#[derive(Debug, Clone, Copy)]
pub struct GridCell {
    pub row: usize,
    pub child: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct GridRow {
    /// The index of the row group in the table, if the row is in one.
    pub section: Option<usize>,
    /// The index of the row in its row group or table.
    pub child: usize,
}

/// A column's `col` and `colgroup`: `(child of the table, child of the group)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GridColumn {
    pub group: Option<usize>,
    pub column: Option<(usize, Option<usize>)>,
}

/// Rows in visual order (header first, footer last) and the slots their cells take.
#[derive(Debug, Clone, Default)]
pub struct TableGrid {
    pub rows: Vec<GridRow>,
    pub columns: Vec<GridColumn>,
    pub cells: Vec<GridCell>,
}

impl TableGrid {
    pub fn new(table: &LayoutBox) -> Self {
        let mut grid = Self::default();
        grid.collect_columns(table);
        let display = |i: usize| table.children[i].style.display;
        let in_flow: Vec<usize> = (0..table.children.len())
            .filter(|i| !table.children[*i].is_out_of_flow() && !table.children[*i].is_floating())
            .collect();
        let header = in_flow
            .iter()
            .copied()
            .find(|i| display(*i) == Display::TableHeaderGroup);
        let footer = in_flow
            .iter()
            .copied()
            .find(|i| display(*i) == Display::TableFooterGroup);
        let body = in_flow
            .iter()
            .copied()
            .filter(|i| Some(*i) != header && Some(*i) != footer);
        let mut loose = Vec::new();
        for i in header.into_iter().chain(body).chain(footer) {
            match display(i) {
                Display::TableRow => {
                    loose.push(GridRow {
                        section: None,
                        child: i,
                    });
                    continue;
                }
                Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {}
                _ => continue,
            }
            grid.add_rows(table, std::mem::take(&mut loose));
            let rows = table.children[i].children.iter().enumerate();
            let rows = rows
                .filter(|(_, r)| r.box_type == BoxType::TableRow)
                .map(|(child, _)| GridRow {
                    section: Some(i),
                    child,
                });
            grid.add_rows(table, rows.collect());
        }
        grid.add_rows(table, loose);
        grid
    }

    fn collect_columns(&mut self, table: &LayoutBox) {
        for (i, child) in table.children.iter().enumerate() {
            match child.style.display {
                Display::TableColumn => {
                    let column = GridColumn {
                        group: None,
                        column: Some((i, None)),
                    };
                    self.columns
                        .extend(std::iter::repeat_n(column, child.table_col_span));
                }
                // A group's own `span` only counts without columns inside it.
                Display::TableColumnGroup if child.children.is_empty() => {
                    let column = GridColumn {
                        group: Some(i),
                        column: None,
                    };
                    self.columns
                        .extend(std::iter::repeat_n(column, child.table_col_span));
                }
                Display::TableColumnGroup => {
                    for (j, c) in child.children.iter().enumerate() {
                        let column = GridColumn {
                            group: Some(i),
                            column: Some((i, Some(j))),
                        };
                        self.columns
                            .extend(std::iter::repeat_n(column, c.table_col_span));
                    }
                }
                _ => {}
            }
        }
        self.columns.truncate(MAX_COLUMNS);
    }

    /// Place the cells of consecutive rows; cells do not span out of their row group.
    fn add_rows(&mut self, table: &LayoutBox, rows: Vec<GridRow>) {
        let first = self.rows.len();
        let end = first + rows.len();
        // For each column, the first row that no earlier cell reaches.
        let mut free = vec![first; self.columns.len()];
        for (row, at) in (first..).zip(rows) {
            self.rows.push(at);
            let mut column = 0;
            for (child, cell) in self.row(table, row).children.iter().enumerate() {
                if cell.box_type != BoxType::TableCell {
                    continue;
                }
                while free.get(column).is_some_and(|r| *r > row) {
                    column += 1;
                }
                if column >= MAX_COLUMNS {
                    break;
                }
                let columns = cell.table_col_span.min(MAX_COLUMNS - column);
                let rows = match cell.table_row_span {
                    0 => end - row,
                    n => n.min(end - row),
                };
                if free.len() < column + columns {
                    free.resize(column + columns, first);
                }
                for slot in &mut free[column..column + columns] {
                    *slot = (*slot).max(row + rows);
                }
                self.cells.push(GridCell {
                    row,
                    child,
                    column,
                    rows,
                    columns,
                });
                column += columns;
            }
        }
        if self.columns.len() < free.len() {
            self.columns.resize(free.len(), GridColumn::default());
        }
    }

    pub fn row<'a>(&self, table: &'a LayoutBox, row: usize) -> &'a LayoutBox {
        let at = self.rows[row];
        match at.section {
            Some(section) => &table.children[section].children[at.child],
            None => &table.children[at.child],
        }
    }
    pub fn row_mut<'a>(&self, table: &'a mut LayoutBox, row: usize) -> &'a mut LayoutBox {
        let at = self.rows[row];
        match at.section {
            Some(section) => &mut table.children[section].children[at.child],
            None => &mut table.children[at.child],
        }
    }
    pub fn cell<'a>(&self, table: &'a LayoutBox, cell: &GridCell) -> &'a LayoutBox {
        &self.row(table, cell.row).children[cell.child]
    }
    pub fn cell_mut<'a>(&self, table: &'a mut LayoutBox, cell: &GridCell) -> &'a mut LayoutBox {
        &mut self.row_mut(table, cell.row).children[cell.child]
    }
    /// The `col` box of a column.
    pub fn column<'a>(&self, table: &'a LayoutBox, column: usize) -> Option<&'a LayoutBox> {
        let (i, j) = self.columns[column].column?;
        let child = &table.children[i];
        Some(j.map_or(child, |j| &child.children[j]))
    }
}

/// Settle which borders the parts of a table have, from their styles alone: rows, row groups
/// and columns have none of their own; collapsed borders are resolved, and each cell keeps
/// half of the borders around it, transparent, so that its content is placed inside them.
pub(crate) fn resolve_table_borders(table: &mut LayoutBox) {
    let grid = TableGrid::new(table);
    let collapse = table.style.border_collapse;
    let collapsed = collapse.then(|| collapsed_borders(table, &grid));
    for child in &mut table.children {
        if child.is_caption() || child.is_out_of_flow() || child.is_floating() {
            continue;
        }
        strip(child);
        for inner in &mut child.children {
            if matches!(inner.box_type, BoxType::TableRow | BoxType::TableColumn) {
                strip(inner);
            }
        }
    }
    let Some(borders) = collapsed else {
        for cell in &grid.cells {
            let cell = grid.cell_mut(table, cell);
            let empty = cell
                .children
                .iter()
                .all(|c| is_blank(c) || c.is_out_of_flow() || c.is_floating());
            if cell.style.empty_cells_hide && empty && cell.replaced_size().is_none() {
                hide_decoration(&mut cell.style);
            }
        }
        return;
    };
    let (rows, columns) = (grid.rows.len(), grid.columns.len());
    let half = |sides: &mut dyn Iterator<Item = BorderSide>| BorderSide {
        width: sides.map(|s| s.width).fold(0.0, f64::max) / 2.0,
        color: Color::TRANSPARENT,
    };
    let row_line = |r: usize, from: usize, count: usize| {
        let start = r * columns + from;
        borders.horizontal[start..start + count].iter().copied()
    };
    let column_line = |c: usize, from: usize, count: usize| {
        (from..from + count).map({
            let vertical = &borders.vertical;
            move |r| vertical[r * (columns + 1) + c]
        })
    };
    for at in &grid.cells {
        let cell = grid.cell_mut(table, at);
        let (mut left, mut right) = (
            half(&mut column_line(at.column, at.row, at.rows)),
            half(&mut column_line(at.column + at.columns, at.row, at.rows)),
        );
        if table_is_rtl(cell) {
            std::mem::swap(&mut left, &mut right);
        }
        cell.style.borders = Borders {
            top: half(&mut row_line(at.row, at.column, at.columns)),
            bottom: half(&mut row_line(at.row + at.rows, at.column, at.columns)),
            left,
            right,
        };
        cell.style.border_radii = Default::default();
    }
    let (mut left, mut right) = (
        half(&mut column_line(0, 0, rows)),
        half(&mut column_line(columns, 0, rows)),
    );
    if table_is_rtl(table) {
        std::mem::swap(&mut left, &mut right);
    }
    table.style.borders = Borders {
        top: half(&mut row_line(0, 0, columns)),
        bottom: half(&mut row_line(rows, 0, columns)),
        left,
        right,
    };
    table.style.padding = Default::default();
    table.style.border_spacing = (0.0, 0.0);
    table.style.border_radii = Default::default();
    table.table.get_or_insert_default().collapsed = Some(borders);
}

fn table_is_rtl(b: &LayoutBox) -> bool {
    b.style.direction_rtl
}

fn strip(b: &mut LayoutBox) {
    b.style.borders = Borders::default();
    b.style.padding = Default::default();
    b.style.margin = Default::default();
}

fn hide_decoration(style: &mut ComputedStyle) {
    style.background_color = Color::TRANSPARENT;
    style.background_image = None;
    style.background_gradient = None;
    style.box_shadow = Vec::new();
    for side in [
        &mut style.borders.top,
        &mut style.borders.right,
        &mut style.borders.bottom,
        &mut style.borders.left,
    ] {
        side.color = Color::TRANSPARENT;
    }
}

/// One side of a box as a candidate for a collapsed border.
type Candidate = (BorderSide, BorderStyle);

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Right,
    Bottom,
    Left,
}

fn side(b: &LayoutBox, edge: Edge) -> Candidate {
    // `borders` names physical sides; in a right-to-left table the first column is on the right.
    let edge = match edge {
        Edge::Left if table_is_rtl(b) => Edge::Right,
        Edge::Right if table_is_rtl(b) => Edge::Left,
        edge => edge,
    };
    let (sides, styles) = (&b.style.borders, &b.style.border_styles);
    match edge {
        Edge::Top => (sides.top, styles[0]),
        Edge::Right => (sides.right, styles[1]),
        Edge::Bottom => (sides.bottom, styles[2]),
        Edge::Left => (sides.left, styles[3]),
    }
}

/// CSS 2.1 §17.6.2.1: `hidden` wins, then the wider border, then the style; between equals
/// the first candidate, which are ordered from the cell outwards.
fn winner(candidates: impl Iterator<Item = Candidate>) -> BorderSide {
    let mut best: Candidate = Default::default();
    for (side, style) in candidates {
        if style == BorderStyle::Hidden {
            return BorderSide::default();
        }
        if !style.is_none() && (side.width, style) > (best.0.width, best.1) {
            best = (side, style);
        }
    }
    best.0
}

fn collapsed_borders(table: &LayoutBox, grid: &TableGrid) -> CollapsedBorders {
    let (rows, columns) = (grid.rows.len(), grid.columns.len());
    let mut slots: Vec<Option<usize>> = vec![None; rows * columns];
    for (i, cell) in grid.cells.iter().enumerate() {
        for r in cell.row..cell.row + cell.rows {
            for c in cell.column..cell.column + cell.columns {
                slots[r * columns + c] = Some(i);
            }
        }
    }
    let section = |r: usize| grid.rows[r].section;
    let group = |c: usize| grid.columns[c].group;
    let mut out = CollapsedBorders::default();
    for line in 0..=rows {
        for c in 0..columns {
            let above = line.checked_sub(1);
            let below = (line < rows).then_some(line);
            let slot = |r: Option<usize>| r.and_then(|r| slots[r * columns + c]);
            let cells = (slot(above), slot(below));
            if cells.0.is_some() && cells.0 == cells.1 {
                out.horizontal.push(BorderSide::default());
                continue;
            }
            let mut sides: Vec<Candidate> = Vec::new();
            sides.extend(
                cells
                    .0
                    .map(|i| side(grid.cell(table, &grid.cells[i]), Edge::Bottom)),
            );
            sides.extend(
                cells
                    .1
                    .map(|i| side(grid.cell(table, &grid.cells[i]), Edge::Top)),
            );
            sides.extend(above.map(|r| side(grid.row(table, r), Edge::Bottom)));
            sides.extend(below.map(|r| side(grid.row(table, r), Edge::Top)));
            let (before, after) = (above.and_then(section), below.and_then(section));
            if before != after || line == 0 || line == rows {
                sides.extend(before.map(|i| side(&table.children[i], Edge::Bottom)));
                sides.extend(after.map(|i| side(&table.children[i], Edge::Top)));
            }
            if line == 0 || line == rows {
                let edge = if line == 0 { Edge::Top } else { Edge::Bottom };
                sides.extend(grid.column(table, c).map(|b| side(b, edge)));
                sides.extend(group(c).map(|i| side(&table.children[i], edge)));
                sides.push(side(table, edge));
            }
            out.horizontal.push(winner(sides.into_iter()));
        }
    }
    for r in 0..rows {
        for line in 0..=columns {
            let before = line.checked_sub(1);
            let after = (line < columns).then_some(line);
            let slot = |c: Option<usize>| c.and_then(|c| slots[r * columns + c]);
            let cells = (slot(before), slot(after));
            if cells.0.is_some() && cells.0 == cells.1 {
                out.vertical.push(BorderSide::default());
                continue;
            }
            let mut sides: Vec<Candidate> = Vec::new();
            sides.extend(
                cells
                    .0
                    .map(|i| side(grid.cell(table, &grid.cells[i]), Edge::Right)),
            );
            sides.extend(
                cells
                    .1
                    .map(|i| side(grid.cell(table, &grid.cells[i]), Edge::Left)),
            );
            let outer = line == 0 || line == columns;
            let edge = if line == 0 { Edge::Left } else { Edge::Right };
            if outer {
                sides.push(side(grid.row(table, r), edge));
                sides.extend(section(r).map(|i| side(&table.children[i], edge)));
            }
            let column = |c: Option<usize>| c.and_then(|c| grid.column(table, c));
            sides.extend(column(before).map(|b| side(b, Edge::Right)));
            sides.extend(column(after).map(|b| side(b, Edge::Left)));
            let groups = (before.and_then(group), after.and_then(group));
            if groups.0 != groups.1 || outer {
                sides.extend(groups.0.map(|i| side(&table.children[i], Edge::Right)));
                sides.extend(groups.1.map(|i| side(&table.children[i], Edge::Left)));
            }
            if outer {
                sides.push(side(table, edge));
            }
            out.vertical.push(winner(sides.into_iter()));
        }
    }
    out
}
