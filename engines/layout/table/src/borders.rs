//! Collapsed borders: from the winner on each grid line to rectangles.
//!
//! Reference (concepts, not code): CSS 2.1 §17.6.2.
use crate::{table::Tracks, *};

/// Place the collapsed borders of `b` centered on the lines between its tracks.
pub(crate) fn place_borders(b: &mut LayoutBox, grid: &TableGrid, tracks: &Tracks) {
    let Some(table) = b.table.as_mut() else {
        return;
    };
    table.edges.clear();
    let Some(borders) = &table.collapsed else {
        return;
    };
    let (rows, columns) = (grid.rows.len(), grid.columns.len());
    if rows == 0 || columns == 0 {
        return;
    }
    let horizontal = |line: usize, c: usize| borders.horizontal[line * columns + c].width;
    let vertical = |r: usize, line: usize| borders.vertical[r * (columns + 1) + line].width;
    // The widest border across the end of an edge; an edge at least as wide goes through the
    // joint, a narrower one stops at it.
    let across_row_line = |line: usize, joint: usize| {
        let above = line.checked_sub(1).map_or(0.0, |r| vertical(r, joint));
        let below = if line < rows {
            vertical(line, joint)
        } else {
            0.0
        };
        above.max(below)
    };
    let across_column_line = |joint: usize, line: usize| {
        let before = line.checked_sub(1).map_or(0.0, |c| horizontal(joint, c));
        let after = if line < columns {
            horizontal(joint, line)
        } else {
            0.0
        };
        before.max(after)
    };
    let end = |own: f64, across: f64| {
        if own >= across {
            across / 2.0
        } else {
            -across / 2.0
        }
    };
    let mut edges: Vec<(f64, Rect, Color)> = Vec::new();
    for line in 0..=rows {
        let y = if line < rows {
            tracks.rows[line].0
        } else {
            let last = tracks.rows[rows - 1];
            last.0 + last.1
        };
        for (c, (x, width)) in tracks.columns.iter().enumerate() {
            let side = borders.horizontal[line * columns + c];
            if side.width <= 0.0 {
                continue;
            }
            let before = end(side.width, across_row_line(line, c));
            let after = end(side.width, across_row_line(line, c + 1));
            // The columns of a right-to-left table start on the right.
            let (left, right) = if b.style.direction_rtl {
                (after, before)
            } else {
                (before, after)
            };
            let rect = Rect {
                x: x - left,
                y: y - side.width / 2.0,
                width: (width + left + right).max(0.0),
                height: side.width,
            };
            edges.push((side.width, rect, side.color));
        }
    }
    for (r, (y, height)) in tracks.rows.iter().enumerate() {
        for line in 0..=columns {
            let side = borders.vertical[r * (columns + 1) + line];
            if side.width <= 0.0 {
                continue;
            }
            let x = match (line < columns, b.style.direction_rtl) {
                (true, false) => tracks.columns[line].0,
                (true, true) => tracks.columns[line].0 + tracks.columns[line].1,
                (false, false) => tracks.columns[columns - 1].0 + tracks.columns[columns - 1].1,
                (false, true) => tracks.columns[columns - 1].0,
            };
            let top = end(side.width, across_column_line(r, line));
            let bottom = end(side.width, across_column_line(r + 1, line));
            let rect = Rect {
                x: x - side.width / 2.0,
                y: y - top,
                width: side.width,
                height: (height + top + bottom).max(0.0),
            };
            edges.push((side.width, rect, side.color));
        }
    }
    // Wider borders win the joints.
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    table.edges = edges.into_iter().map(|(_, rect, c)| (rect, c)).collect();
}
