//! The structure of a grid: explicit and implicit tracks, and the area of each item.
//!
//! Reference (concepts, not code): CSS Grid 2 §7–8.5 and Taffy `compute/grid`.
use crate::*;
use std::collections::{HashMap, HashSet};

/// Most lines an axis may have on either side of the explicit grid.
const MAX_LINES: i32 = 4096;
const MAX_SPAN: usize = 256;

/// The tracks an item takes in one axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSpan {
    pub start: usize,
    pub count: usize,
}

impl GridSpan {
    pub fn range(self) -> std::ops::Range<usize> {
        self.start..self.start + self.count
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GridItem {
    /// The index of the item in the children of the container.
    pub child: usize,
    pub column: GridSpan,
    pub row: GridSpan,
}

/// One axis: its tracks with the implicit ones, and which `auto-fit` tracks collapsed.
#[derive(Debug, Clone, Default)]
pub struct GridAxis {
    pub tracks: Vec<GridTrack>,
    pub collapsed: Vec<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct GridStructure {
    pub columns: GridAxis,
    pub rows: GridAxis,
    pub items: Vec<GridItem>,
}

/// The explicit tracks of an axis and the names of its lines.
#[derive(Default)]
struct Explicit {
    tracks: Vec<GridTrack>,
    lines: HashMap<String, Vec<i32>>,
    /// The tracks of `repeat(auto-fit, …)`.
    fit: std::ops::Range<usize>,
    count: i32,
}

/// Length units and percentages in track sizes.
#[derive(Debug, Clone, Copy)]
pub struct TrackBasis {
    /// The size of the container's content box in this axis, if it is definite.
    pub size: Option<f64>,
    pub gap: f64,
    pub font_size: f64,
    pub root_font_size: f64,
}

impl TrackBasis {
    /// The used value of a length; `None` for `auto` and percentages of an unknown size.
    pub fn length(&self, l: Length) -> Option<f64> {
        if l == Length::Auto || (self.size.is_none() && has_percent(l)) {
            return None;
        }
        let value = l.resolve(
            self.size.unwrap_or(0.0),
            self.font_size,
            self.root_font_size,
        );
        Some(value.max(0.0))
    }
}

/// How often `repeat(auto-fill, tracks)` fits beside the `other` tracks (§7.2.3.2).
fn repetitions(tracks: &[GridTrack], other: &[GridTrack], basis: &TrackBasis) -> usize {
    let Some(available) = basis.size else {
        return 1;
    };
    let size = |t: &GridTrack| {
        let fixed = |t: &GridTrack| match t {
            GridTrack::Length(l) => basis.length(*l),
            _ => None,
        };
        match t {
            GridTrack::MinMax(min, max) => match (fixed(min), fixed(max)) {
                (Some(min), Some(max)) => max.max(min),
                (min, max) => max.or(min).unwrap_or(0.0),
            },
            t => fixed(t).unwrap_or(0.0),
        }
    };
    let sum = |tracks: &[GridTrack]| -> f64 {
        let tracks = tracks.iter().filter(|t| t.is_track());
        tracks.map(|t| size(t) + basis.gap).sum()
    };
    let unit = sum(tracks);
    let room = available + basis.gap - sum(other);
    if unit <= 0.0 || room < unit {
        return 1;
    }
    ((room / unit + 1e-6) as usize).clamp(1, MAX_SPAN)
}

impl Explicit {
    fn new(template: &[GridTrack], areas: Vec<Vec<&str>>, basis: &TrackBasis) -> Self {
        let mut out = Self::default();
        let is_repeat = |t: &&GridTrack| matches!(t, GridTrack::AutoRepeat { .. });
        let other: Vec<GridTrack> = template.iter().filter(|t| !is_repeat(t)).cloned().collect();
        for track in template {
            if let GridTrack::AutoRepeat { tracks, fit } = track {
                let first = out.tracks.len();
                for _ in 0..repetitions(tracks, &other, basis) {
                    tracks.iter().for_each(|t| out.push(t));
                }
                if *fit {
                    out.fit = first..out.tracks.len();
                }
            } else {
                out.push(track);
            }
        }
        out.tracks.truncate(1000);
        // Named areas name the lines around them, and make the explicit grid at least as large.
        for (at, names) in areas.iter().enumerate() {
            for name in names.iter().filter(|n| !n.starts_with('.')) {
                let starts = at == 0 || !areas[at - 1].contains(name);
                let ends = areas.get(at + 1).is_none_or(|next| !next.contains(name));
                if starts {
                    out.name(format!("{name}-start"), at as i32);
                }
                if ends {
                    out.name(format!("{name}-end"), at as i32 + 1);
                }
            }
        }
        out.count = out.tracks.len().max(areas.len()) as i32;
        for lines in out.lines.values_mut() {
            lines.sort_unstable();
            lines.dedup();
        }
        out
    }

    fn push(&mut self, track: &GridTrack) {
        if let GridTrack::LineNames(names) = track {
            for name in names {
                self.name(name.clone(), self.tracks.len() as i32);
            }
        } else {
            self.tracks.push(track.clone());
        }
    }

    fn name(&mut self, name: String, line: i32) {
        self.lines.entry(name).or_default().push(line);
    }

    /// The line a placement names, from 0 at the start of the explicit grid.
    fn line(&self, line: &GridLine, end: bool) -> Option<i32> {
        let nth = |n: i32, lines: &[i32]| {
            let known = lines.len() as i32;
            if n > known {
                // Every implicit line has the name (§8.3).
                self.count + n - known
            } else if n > 0 {
                lines[n as usize - 1]
            } else if -n <= known {
                lines[(known + n) as usize]
            } else {
                known + n
            }
        };
        let at = match line {
            GridLine::Auto | GridLine::Span(_) => return None,
            GridLine::Number(n) if *n > 0 => n - 1,
            GridLine::Number(n) => self.count + 1 + n,
            GridLine::Name(name) => {
                let edge = format!("{name}-{}", if end { "end" } else { "start" });
                let lines = self.lines.get(&edge).or_else(|| self.lines.get(name));
                nth(1, lines.map_or(&[], Vec::as_slice))
            }
            GridLine::NthName(n, name) => nth(*n, self.lines.get(name).map_or(&[], Vec::as_slice)),
        };
        Some(at.clamp(-MAX_LINES, MAX_LINES))
    }

    /// The start line, if it is definite, and the span of a placement (§8.3.1).
    fn place(&self, (start, end): &(GridLine, GridLine)) -> (Option<i32>, i32) {
        let span = |line: &GridLine| match line {
            GridLine::Span(n) => Some((*n).clamp(1, MAX_SPAN) as i32),
            _ => None,
        };
        let limit = MAX_SPAN as i32;
        match (self.line(start, false), self.line(end, true)) {
            (Some(a), Some(b)) if a == b => (Some(a), 1),
            (Some(a), Some(b)) => (Some(a.min(b)), (a - b).abs().min(limit)),
            (Some(a), None) => (Some(a), span(end).unwrap_or(1)),
            (None, Some(b)) => {
                let span = span(start).unwrap_or(1);
                (Some(b - span), span)
            }
            (None, None) => (None, span(start).or(span(end)).unwrap_or(1)),
        }
    }

    /// The final tracks of the axis, which begins at line `first` and ends at `last`.
    fn finish(self, first: i32, last: i32, auto: &[GridTrack], used: &HashSet<i32>) -> GridAxis {
        let auto: Vec<&GridTrack> = auto.iter().filter(|t| t.is_track()).collect();
        let implicit = |i: i32| match auto.len() as i32 {
            0 => GridTrack::AUTO,
            // The pattern runs forwards after the explicit grid and backwards before it.
            n => auto[i.rem_euclid(n) as usize].clone(),
        };
        let mut axis = GridAxis::default();
        for i in first..last {
            let explicit = usize::try_from(i).ok();
            let track = explicit.and_then(|i| self.tracks.get(i)).cloned();
            axis.collapsed
                .push(explicit.is_some_and(|i| self.fit.contains(&i)) && !used.contains(&i));
            axis.tracks.push(track.unwrap_or_else(|| {
                // Tracks that only `grid-template-areas` makes are sized by `grid-auto-*` too.
                implicit(if i < 0 {
                    i
                } else {
                    i - self.tracks.len() as i32
                })
            }));
        }
        axis
    }
}

/// Placement in terms of the auto-placement direction: `major` is the row for `row` flow.
struct Placing {
    child: usize,
    major: (Option<i32>, i32),
    minor: (Option<i32>, i32),
}

impl GridStructure {
    pub fn new(grid: &LayoutBox, columns: &TrackBasis, rows: &TrackBasis) -> Self {
        let style = &grid.style;
        let areas = &style.grid_template_areas;
        let area_rows = areas.iter().map(|r| r.iter().map(String::as_str).collect());
        let width = areas.first().map_or(0, Vec::len);
        let area_columns = (0..width).map(|c| {
            let cells = areas.iter().filter_map(|r| r.get(c));
            cells.map(String::as_str).collect()
        });
        let x = Explicit::new(
            &style.grid_template_columns,
            area_columns.collect(),
            columns,
        );
        let y = Explicit::new(&style.grid_template_rows, area_rows.collect(), rows);
        let flow = style.grid_auto_flow;
        let mut items: Vec<Placing> = Vec::new();
        for (child, c) in grid.children.iter().enumerate() {
            if c.is_out_of_flow() {
                continue;
            }
            let (row, column) = (y.place(&c.style.grid_row), x.place(&c.style.grid_column));
            let (major, minor) = if flow.column {
                (column, row)
            } else {
                (row, column)
            };
            items.push(Placing {
                child,
                major,
                minor,
            });
        }
        let minor_count = if flow.column { y.count } else { x.count };
        let major_count = if flow.column { x.count } else { y.count };
        let (placed, minors) = auto_place(&items, minor_count, flow.dense);
        let first = placed.iter().map(|p| p.0).min().unwrap_or(0).min(0);
        let last = placed.iter().zip(&items).map(|(p, i)| p.0 + i.major.1);
        let majors = (first, last.max().unwrap_or(0).max(major_count));
        let mut used = (HashSet::new(), HashSet::new());
        let mut out = Self::default();
        for (at, item) in placed.iter().zip(&items) {
            used.0.extend(at.0..at.0 + item.major.1);
            used.1.extend(at.1..at.1 + item.minor.1);
            let major = GridSpan {
                start: (at.0 - majors.0) as usize,
                count: item.major.1 as usize,
            };
            let minor = GridSpan {
                start: (at.1 - minors.0) as usize,
                count: item.minor.1 as usize,
            };
            let (row, column) = if flow.column {
                (minor, major)
            } else {
                (major, minor)
            };
            out.items.push(GridItem {
                child: item.child,
                column,
                row,
            });
        }
        let ((column_lines, columns_used), (row_lines, rows_used)) = if flow.column {
            ((majors, &used.0), (minors, &used.1))
        } else {
            ((minors, &used.1), (majors, &used.0))
        };
        let auto = (&style.grid_auto_columns, &style.grid_auto_rows);
        out.columns = x.finish(column_lines.0, column_lines.1, auto.0, columns_used);
        out.rows = y.finish(row_lines.0, row_lines.1, auto.1, rows_used);
        out
    }
}

/// The auto-placement algorithm (§8.5). Returns the `(major, minor)` start lines of the items
/// and the first and last minor line.
fn auto_place(items: &[Placing], minor_count: i32, dense: bool) -> (Vec<(i32, i32)>, (i32, i32)) {
    let mut occupied: HashSet<(i32, i32)> = HashSet::new();
    let mut placed: Vec<Option<(i32, i32)>> = vec![None; items.len()];
    let free = |occupied: &HashSet<(i32, i32)>, at: (i32, i32), item: &Placing| {
        (at.0..at.0 + item.major.1)
            .all(|a| (at.1..at.1 + item.minor.1).all(|b| !occupied.contains(&(a, b))))
    };
    let occupy = |occupied: &mut HashSet<(i32, i32)>, at: (i32, i32), item: &Placing| {
        for a in at.0..at.0 + item.major.1 {
            occupied.extend((at.1..at.1 + item.minor.1).map(|b| (a, b)));
        }
    };
    // 1. Items with a definite place in both axes.
    for (slot, item) in placed.iter_mut().zip(items) {
        if let (Some(a), Some(b)) = (item.major.0, item.minor.0) {
            *slot = Some((a, b));
            occupy(&mut occupied, (a, b), item);
        }
    }
    let definite = || {
        items
            .iter()
            .filter_map(|i| i.minor.0.map(|b| (b, i.minor.1)))
    };
    let first = definite().map(|(b, _)| b).min().unwrap_or(0).min(0);
    // 2. Items locked to a row (for `row` flow).
    let mut cursors: HashMap<i32, i32> = HashMap::new();
    for (slot, item) in placed.iter_mut().zip(items) {
        let (Some(a), None) = (item.major.0, item.minor.0) else {
            continue;
        };
        let mut b = match cursors.get(&a) {
            Some(cursor) if !dense => *cursor,
            _ => first,
        };
        while b < MAX_LINES && !free(&occupied, (a, b), item) {
            b += 1;
        }
        cursors.insert(a, b + item.minor.1);
        *slot = Some((a, b));
        occupy(&mut occupied, (a, b), item);
    }
    // 3. The size of the implicit grid across.
    let ends = placed.iter().zip(items);
    let ends = ends.filter_map(|(at, i)| at.map(|at| at.1 + i.minor.1));
    let ends = ends.chain(definite().map(|(b, span)| b + span));
    let spans = items.iter().map(|i| first + i.minor.1);
    let last = ends.chain(spans).max().unwrap_or(0).max(minor_count);
    // 4. The others.
    let majors = items.iter().filter_map(|i| i.major.0);
    let top = majors.min().unwrap_or(0).min(0);
    let mut cursor = (top, first);
    for (slot, item) in placed.iter_mut().zip(items) {
        if slot.is_some() {
            continue;
        }
        if dense {
            cursor = (top, first);
        }
        if let Some(b) = item.minor.0 {
            if b < cursor.1 {
                cursor.0 += 1;
            }
            cursor.1 = b;
            while cursor.0 < MAX_LINES && !free(&occupied, cursor, item) {
                cursor.0 += 1;
            }
        } else {
            while cursor.0 < MAX_LINES {
                if cursor.1 + item.minor.1 > last {
                    cursor = (cursor.0 + 1, first);
                } else if free(&occupied, cursor, item) {
                    break;
                } else {
                    cursor.1 += 1;
                }
            }
        }
        *slot = Some(cursor);
        occupy(&mut occupied, cursor, item);
    }
    let placed = placed.into_iter().map(|at| at.unwrap_or((top, first)));
    (placed.collect(), (first, last))
}
