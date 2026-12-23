//! Column widths of a table: what its cells ask for, and how a width is shared out.
//!
//! Reference (concepts, not code): CSS 2.1 §17.5.2 and CSS Tables 3 §3.8–3.9.
use crate::*;

/// The width constraints of one column, as border-box widths of its cells.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColumnWidth {
    pub min: f64,
    pub max: f64,
    /// A fraction of the table's width.
    pub percent: Option<f64>,
    /// In fixed layout, the padding and borders a percentage does not include.
    pub percent_frame: f64,
    /// An authored length: the column takes no spare width while others can.
    pub fixed: Option<f64>,
    /// `visibility: collapse`.
    pub hidden: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TableColumns {
    pub columns: Vec<ColumnWidth>,
    /// All horizontal `border-spacing`.
    pub spacing: f64,
    /// The widest minimum of the captions, which the table is never narrower than.
    pub caption: f64,
    fixed_layout: bool,
}

fn percentage(length: Length) -> Option<f64> {
    match length {
        Length::Percent(p) if p > 0.0 => Some(p / 100.0),
        _ => None,
    }
}

/// Horizontal padding and border; percentages resolve against `base`.
fn frame(b: &LayoutBox, base: f64) -> f64 {
    let s = &b.style;
    let padding = resolve_insets(&s.padding, base, s.font_size, s.root_font_size);
    padding.left + padding.right + s.borders.left.width + s.borders.right.width
}

/// A cell's authored `width` as a border-box width.
fn authored(cell: &LayoutBox, base: f64) -> Option<f64> {
    let width = definite(cell.style.width, cell)?;
    let frame = frame(cell, base);
    Some(if cell.style.box_sizing == BoxSizing::BorderBox {
        width.max(frame)
    } else {
        width + frame
    })
}

/// Add what `need` exceeds the sum of `values` by, in proportion to `weights` (evenly if they
/// are all zero).
fn raise(values: &mut [f64], weights: &[f64], need: f64) {
    let missing = need - values.iter().sum::<f64>();
    if missing <= 0.0 || values.is_empty() {
        return;
    }
    let total: f64 = weights.iter().sum();
    let even = 1.0 / values.len() as f64;
    for (value, weight) in values.iter_mut().zip(weights) {
        *value += missing * if total > 0.0 { weight / total } else { even };
    }
}

impl TableColumns {
    /// Collect the constraints of every column; `base` is the table's width for percentages
    /// in cell padding, 0 while it is not known.
    pub fn measure(table: &LayoutBox, grid: &TableGrid, base: f64, depth: usize) -> Self {
        let count = grid.columns.len();
        let fixed_layout = table.style.table_fixed && table.style.width != Length::Auto;
        let caption = table
            .children
            .iter()
            .filter(|c| c.is_caption())
            .map(|c| outer_intrinsic(c, true, depth))
            .fold(0.0, f64::max);
        let mut out = Self {
            columns: vec![ColumnWidth::default(); count],
            spacing: if count == 0 {
                0.0
            } else {
                table.style.border_spacing.0 * (count + 1) as f64
            },
            caption,
            fixed_layout,
        };
        for (i, column) in out.columns.iter_mut().enumerate() {
            let group = grid.columns[i].group.map(|g| &table.children[g]);
            let source = grid.column(table, i);
            column.hidden = [source, group]
                .into_iter()
                .flatten()
                .any(|b| b.style.visibility_collapse);
            let width = source
                .into_iter()
                .chain(group)
                .find(|b| b.style.width != Length::Auto);
            if let Some(b) = width {
                column.percent = percentage(b.style.width);
                column.fixed = definite(b.style.width, b);
            }
        }
        if fixed_layout {
            out.first_row(table, grid, base);
        } else {
            out.cells(table, grid, base, depth);
        }
        out
    }

    /// Fixed layout (CSS 2.1 §17.5.2.1): `col` widths, then those of the first row.
    fn first_row(&mut self, table: &LayoutBox, grid: &TableGrid, base: f64) {
        for at in grid.cells.iter().take_while(|c| c.row == 0) {
            let cell = grid.cell(table, at);
            let columns = &mut self.columns[at.column..at.column + at.columns];
            let share = at.columns as f64;
            let between = table.style.border_spacing.0 * (share - 1.0);
            let width = authored(cell, base).map(|w| (w - between).max(0.0) / share);
            let percent = percentage(cell.style.width).map(|p| p / share);
            let percent_frame = if cell.style.box_sizing == BoxSizing::BorderBox {
                0.0
            } else {
                frame(cell, base) / share
            };
            for column in columns {
                if column.fixed.is_none() && column.percent.is_none() {
                    (column.fixed, column.percent) = (width, percent);
                    column.percent_frame = percent_frame;
                }
            }
        }
        for column in &mut self.columns {
            column.min = column.fixed.unwrap_or(0.0);
            column.max = column.min;
        }
    }

    /// Automatic layout (CSS 2.1 §17.5.2.2).
    fn cells(&mut self, table: &LayoutBox, grid: &TableGrid, base: f64, depth: usize) {
        let measured = |at: &GridCell| {
            let cell = grid.cell(table, at);
            let frame = frame(cell, base);
            let min = intrinsic_content(cell, true, depth + 1) + frame;
            let floor = definite(cell.style.min_width, cell).unwrap_or(0.0);
            let min = min.max(floor);
            let max = (intrinsic_content(cell, false, depth + 1) + frame).max(min);
            let fixed = authored(cell, base).map(|w| w.max(min));
            (min, max, fixed, percentage(cell.style.width))
        };
        for at in grid.cells.iter().filter(|c| c.columns == 1) {
            let (min, max, fixed, percent) = measured(at);
            let column = &mut self.columns[at.column];
            column.min = column.min.max(min);
            column.max = column.max.max(max);
            column.percent = percent.map_or(column.percent, |p| {
                Some(p.max(column.percent.unwrap_or(0.0)))
            });
            column.fixed = fixed.map_or(column.fixed, |w| Some(w.max(column.fixed.unwrap_or(0.0))));
        }
        for column in &mut self.columns {
            // An authored length replaces the widths the cells would like to have.
            column.max = column.fixed.unwrap_or(column.max).max(column.min);
        }
        let mut spanning: Vec<&GridCell> = grid.cells.iter().filter(|c| c.columns > 1).collect();
        spanning.sort_by_key(|c| c.columns);
        for at in spanning {
            let (min, max, fixed, percent) = measured(at);
            let between = table.style.border_spacing.0 * (at.columns - 1) as f64;
            self.span(
                at.column..at.column + at.columns,
                (min - between).max(0.0),
                (fixed.unwrap_or(max) - between).max(0.0),
                percent,
            );
        }
    }

    /// Raise the columns a cell spans until they hold it: those without an authored width
    /// first, wider ones by more.
    fn span(&mut self, range: std::ops::Range<usize>, min: f64, max: f64, percent: Option<f64>) {
        let columns = &mut self.columns[range];
        if let Some(percent) = percent {
            let known: f64 = columns.iter().filter_map(|c| c.percent).sum();
            let open: Vec<usize> = (0..columns.len())
                .filter(|i| columns[*i].percent.is_none())
                .collect();
            let total: f64 = open.iter().map(|i| columns[*i].max).sum();
            for i in &open {
                let share = if total > 0.0 {
                    columns[*i].max / total
                } else {
                    1.0 / open.len() as f64
                };
                if percent > known {
                    columns[*i].percent = Some((percent - known) * share);
                }
            }
        }
        let open = |c: &ColumnWidth| c.fixed.is_none() && c.percent.is_none();
        let any_open = columns.iter().any(open);
        let weights: Vec<f64> = columns
            .iter()
            .map(|c| if any_open && !open(c) { 0.0 } else { c.max })
            .collect();
        // Weights of zero for open columns without content still exclude the others.
        let weights = if any_open && weights.iter().sum::<f64>() == 0.0 {
            columns
                .iter()
                .map(|c| f64::from(u8::from(open(c))))
                .collect()
        } else {
            weights
        };
        let mut mins: Vec<f64> = columns.iter().map(|c| c.min).collect();
        let mut maxs: Vec<f64> = columns.iter().map(|c| c.max).collect();
        raise(&mut mins, &weights, min);
        raise(&mut maxs, &weights, max.max(min));
        for (column, (min, max)) in columns.iter_mut().zip(mins.into_iter().zip(maxs)) {
            column.min = min;
            column.max = max.max(min);
        }
    }

    /// The narrowest the grid can be, with its spacing.
    pub fn min_width(&self) -> f64 {
        self.columns.iter().map(|c| c.min).sum::<f64>() + self.spacing
    }

    /// The width at which every column has what it asks for, with the spacing.
    pub fn max_width(&self) -> f64 {
        let plain: f64 = self
            .columns
            .iter()
            .filter(|c| c.percent.is_none())
            .map(|c| c.max)
            .sum();
        let all: f64 = self.columns.iter().map(|c| c.max).sum();
        // A percentage column is as wide as it wants when the whole is that much wider.
        let mut width = all;
        let mut percent = 0.0;
        for column in &self.columns {
            if let Some(p) = column.percent {
                let p = p.min(1.0 - percent);
                percent += p;
                if p > 0.0 {
                    width = width.max(column.max / p);
                }
            }
        }
        if plain > 0.0 && percent > 0.0 {
            width = width.max(plain / (1.0 - percent).max(1e-3));
        }
        // An unbounded wish (`width: 100%` beside other columns) means "all there is".
        width.min(1e6) + self.spacing
    }

    /// Share out `width`, the content width of the table, between the columns.
    pub fn distribute(&self, width: f64) -> Vec<f64> {
        let room = (width - self.spacing).max(0.0);
        let mut widths = if self.fixed_layout {
            self.fixed_widths(room)
        } else {
            self.auto_widths(room)
        };
        for (width, column) in widths.iter_mut().zip(&self.columns) {
            if column.hidden {
                *width = 0.0;
            }
        }
        widths
    }

    fn fixed_widths(&self, room: f64) -> Vec<f64> {
        let mut widths: Vec<f64> = self
            .columns
            .iter()
            .map(|c| {
                c.fixed
                    .or(c.percent.map(|p| p * room + c.percent_frame))
                    .unwrap_or(0.0)
            })
            .collect();
        let open = |c: &ColumnWidth| c.fixed.is_none() && c.percent.is_none();
        let weights: Vec<f64> = if self.columns.iter().any(open) {
            let weight = |c| f64::from(u8::from(open(c)));
            self.columns.iter().map(weight).collect()
        } else {
            widths.clone()
        };
        raise(&mut widths, &weights, room);
        widths
    }

    fn auto_widths(&self, room: f64) -> Vec<f64> {
        // Four guesses, each wider: minimums; percentages; authored lengths; everything asked
        // for. The result lies between the two that enclose `room`.
        let guess = |level: usize| -> Vec<f64> {
            self.columns
                .iter()
                .map(|c| match (c.percent, c.fixed) {
                    (Some(p), _) if level >= 1 => c.min.max(p * room),
                    (None, Some(_)) if level >= 2 => c.max,
                    (None, None) if level >= 3 => c.max,
                    _ => c.min,
                })
                .collect()
        };
        let mut lower = guess(0);
        let mut lower_sum: f64 = lower.iter().sum();
        if room <= lower_sum {
            return lower;
        }
        for level in 1..=3 {
            let upper = guess(level);
            let sum: f64 = upper.iter().sum();
            if room <= sum {
                let t = (room - lower_sum) / (sum - lower_sum).max(f64::MIN_POSITIVE);
                return lower
                    .iter()
                    .zip(&upper)
                    .map(|(a, b)| a + (b - a) * t)
                    .collect();
            }
            (lower, lower_sum) = (upper, sum);
        }
        // Spare width goes to automatic columns, else authored ones, else percentages.
        let weights = |select: &dyn Fn(&ColumnWidth) -> f64| -> Option<Vec<f64>> {
            let weights: Vec<f64> = self.columns.iter().map(select).collect();
            (weights.iter().sum::<f64>() > 0.0).then_some(weights)
        };
        let auto = |c: &ColumnWidth| c.percent.is_none() && c.fixed.is_none();
        let chosen = weights(&|c| if auto(c) { c.max } else { 0.0 })
            .or_else(|| weights(&|c| f64::from(u8::from(auto(c)))))
            .or_else(|| {
                weights(&|c| {
                    if c.percent.is_none() { c.max } else { 0.0 }
                })
            })
            .or_else(|| weights(&|c| c.percent.unwrap_or(0.0)))
            .unwrap_or_else(|| vec![0.0; self.columns.len()]);
        raise(&mut lower, &chosen, room);
        lower
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(columns: &[ColumnWidth], fixed_layout: bool) -> TableColumns {
        TableColumns {
            columns: columns.to_vec(),
            fixed_layout,
            ..Default::default()
        }
    }
    fn auto(min: f64, max: f64) -> ColumnWidth {
        ColumnWidth {
            min,
            max,
            ..Default::default()
        }
    }

    #[test]
    fn widths_grow_from_minimum_to_maximum_and_then_in_proportion() {
        let t = table(&[auto(10.0, 30.0), auto(10.0, 90.0)], false);
        assert_eq!(t.distribute(5.0), [10.0, 10.0]);
        assert_eq!(t.distribute(70.0), [20.0, 50.0]);
        assert_eq!(t.distribute(240.0), [60.0, 180.0]);
    }

    #[test]
    fn spare_width_avoids_authored_columns_and_percentages_come_first() {
        let fixed = ColumnWidth {
            fixed: Some(50.0),
            ..auto(10.0, 50.0)
        };
        assert_eq!(
            table(&[fixed, auto(5.0, 20.0)], false).distribute(100.0),
            [50.0, 50.0]
        );
        let half = ColumnWidth {
            percent: Some(0.5),
            ..auto(10.0, 20.0)
        };
        assert_eq!(
            table(&[half, auto(5.0, 90.0)], false).distribute(100.0),
            [50.0, 50.0]
        );
    }

    #[test]
    fn fixed_layout_splits_what_is_left_evenly() {
        let fixed = ColumnWidth {
            fixed: Some(40.0),
            ..Default::default()
        };
        let open = ColumnWidth::default();
        assert_eq!(
            table(&[fixed, open, open], true).distribute(100.0),
            [40.0, 30.0, 30.0]
        );
    }

    #[test]
    fn a_spanning_cell_widens_columns_without_an_authored_width() {
        let fixed = ColumnWidth {
            fixed: Some(20.0),
            ..auto(20.0, 20.0)
        };
        let mut t = table(&[fixed, auto(10.0, 10.0)], false);
        t.span(0..2, 60.0, 80.0, None);
        assert_eq!((t.columns[0].min, t.columns[1].min), (20.0, 40.0));
        assert_eq!((t.columns[0].max, t.columns[1].max), (20.0, 60.0));
    }
}
