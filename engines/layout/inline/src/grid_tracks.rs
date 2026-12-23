//! Track sizing.
//!
//! Reference (concepts, not code): CSS Grid 2 §12 and Taffy `compute/grid/track_sizing.rs`.
use crate::*;

/// The space the tracks are sized for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridSpace {
    Definite(f64),
    MinContent,
    MaxContent,
}

/// What an item asks of the tracks it spans, as margin box sizes.
#[derive(Debug, Clone, Copy)]
pub struct Contribution {
    pub span: GridSpan,
    /// The least size the item can have, which `auto` minimums respect.
    pub minimum: f64,
    pub min_content: f64,
    pub max_content: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sizing {
    Fixed(f64),
    Auto,
    MinContent,
    MaxContent,
    FitContent(f64),
    Fraction(f64),
}

impl Sizing {
    fn new(track: &GridTrack, basis: &TrackBasis) -> Self {
        match track {
            GridTrack::Length(l) => basis.length(*l).map_or(Self::Auto, Self::Fixed),
            GridTrack::MinContent => Self::MinContent,
            GridTrack::MaxContent => Self::MaxContent,
            GridTrack::FitContent(l) => basis.length(*l).map_or(Self::MaxContent, Self::FitContent),
            GridTrack::Fraction(f) => Self::Fraction(*f),
            _ => Self::Auto,
        }
    }
}

struct Track {
    min: Sizing,
    max: Sizing,
    base: f64,
    limit: f64,
    collapsed: bool,
}

impl Track {
    fn new(track: &GridTrack, collapsed: bool, basis: &TrackBasis) -> Self {
        let (min, max) = match track {
            GridTrack::MinMax(min, max) => (Sizing::new(min, basis), Sizing::new(max, basis)),
            other => {
                let max = Sizing::new(other, basis);
                let min = match max {
                    Sizing::Fraction(_) | Sizing::FitContent(_) => Sizing::Auto,
                    max => max,
                };
                (min, max)
            }
        };
        let (min, max) = if collapsed {
            (Sizing::Fixed(0.0), Sizing::Fixed(0.0))
        } else {
            (min, max)
        };
        let base = if let Sizing::Fixed(v) = min { v } else { 0.0 };
        let limit = if let Sizing::Fixed(v) = max {
            v.max(base)
        } else {
            f64::INFINITY
        };
        Self {
            min,
            max,
            base,
            limit,
            collapsed,
        }
    }
    fn flex(&self) -> Option<f64> {
        match self.max {
            Sizing::Fraction(f) => Some(f),
            _ => None,
        }
    }
    fn known_limit(&self) -> f64 {
        if self.limit.is_finite() {
            self.limit
        } else {
            self.base
        }
    }
}

/// All gutters between the tracks of `range`; those around collapsed tracks merge.
pub fn gutters(collapsed: &[bool], range: std::ops::Range<usize>, gap: f64) -> f64 {
    let shown = collapsed[range].iter().filter(|c| !**c).count();
    gap * shown.saturating_sub(1) as f64
}

/// Size the tracks of `axis` for its items (§12.3). `stretch` lets `auto` tracks take the free
/// space that is left.
pub fn size_tracks(
    axis: &GridAxis,
    items: &[Contribution],
    space: GridSpace,
    basis: &TrackBasis,
    stretch: bool,
) -> Vec<f64> {
    let tracks = axis.tracks.iter().zip(&axis.collapsed);
    let mut tracks: Vec<Track> = tracks.map(|(t, c)| Track::new(t, *c, basis)).collect();
    resolve_intrinsic(&mut tracks, items, axis, space, basis.gap);
    let total_gap = gutters(&axis.collapsed, 0..tracks.len(), basis.gap);
    let free = |tracks: &[Track]| match space {
        GridSpace::Definite(v) => v - total_gap - tracks.iter().map(|t| t.base).sum::<f64>(),
        GridSpace::MinContent => 0.0,
        GridSpace::MaxContent => f64::INFINITY,
    };
    // Maximize the tracks (§12.6).
    let room = free(&tracks);
    if room.is_infinite() {
        for t in tracks.iter_mut().filter(|t| t.flex().is_none()) {
            t.base = t.base.max(t.known_limit());
        }
    } else if room > 0.0 {
        let all: Vec<usize> = (0..tracks.len())
            .filter(|i| tracks[*i].flex().is_none())
            .collect();
        let growth = share(&tracks, &all, room, |t| t.limit - t.base);
        for (i, more) in all.into_iter().zip(growth) {
            tracks[i].base += more;
        }
    }
    expand_flexible(&mut tracks, items, axis, space, basis.gap);
    // Stretch `auto` tracks (§12.8).
    let room = free(&tracks);
    if stretch && room.is_finite() && room > 0.0 {
        let auto: Vec<usize> = (0..tracks.len())
            .filter(|i| tracks[*i].max == Sizing::Auto)
            .collect();
        for i in &auto {
            tracks[*i].base += room / auto.len() as f64;
        }
    }
    tracks.into_iter().map(|t| t.base).collect()
}

/// Share `space` equally between the tracks `at`, none getting more than its `room`.
fn share(tracks: &[Track], at: &[usize], space: f64, room: impl Fn(&Track) -> f64) -> Vec<f64> {
    let room: Vec<f64> = at.iter().map(|i| room(&tracks[*i]).max(0.0)).collect();
    let mut out = vec![0.0; at.len()];
    let mut left = space;
    loop {
        let open: Vec<usize> = (0..at.len()).filter(|i| out[*i] < room[*i]).collect();
        if open.is_empty() || left <= 1e-6 {
            return out;
        }
        let each = left / open.len() as f64;
        for i in open {
            let more = each.min(room[i] - out[i]);
            out[i] += more;
            left -= more;
        }
    }
}

/// Resolve intrinsic track sizes (§12.5).
fn resolve_intrinsic(
    tracks: &mut [Track],
    items: &[Contribution],
    axis: &GridAxis,
    space: GridSpace,
    gap: f64,
) {
    let mut items: Vec<&Contribution> = items.iter().collect();
    items.sort_by_key(|i| i.span.count);
    let is_flexible = |tracks: &[Track], i: &Contribution| {
        tracks[i.span.range()].iter().any(|t| t.flex().is_some())
    };
    let (flexible, plain): (Vec<&Contribution>, Vec<&Contribution>) =
        items.into_iter().partition(|i| is_flexible(tracks, i));
    let mut groups: Vec<Vec<&Contribution>> = Vec::new();
    for item in plain {
        match groups.last_mut() {
            Some(group) if group[0].span.count == item.span.count => group.push(item),
            _ => groups.push(vec![item]),
        }
    }
    // The automatic minimum only applies when the grid has a definite size to overflow.
    let minimum = |i: &Contribution| {
        if matches!(space, GridSpace::Definite(_)) {
            i.minimum
        } else {
            i.min_content
        }
    };
    let intrinsic = |s: Sizing| !matches!(s, Sizing::Fixed(_) | Sizing::Fraction(_));
    for group in &groups {
        let ctx = (axis, gap);
        raise_bases(tracks, group, ctx, |t| intrinsic(t.min), minimum);
        let content = |t: &Track| matches!(t.min, Sizing::MinContent | Sizing::MaxContent);
        raise_bases(tracks, group, ctx, content, |i| i.min_content);
        let max = |t: &Track| t.min == Sizing::MaxContent;
        raise_bases(tracks, group, ctx, max, |i| i.max_content);
        for t in tracks.iter_mut() {
            t.limit = t.limit.max(t.base);
        }
        raise_limits(tracks, group, ctx, |t| intrinsic(t.max), |i| i.min_content);
        let max = |t: &Track| intrinsic(t.max) && t.max != Sizing::MinContent;
        raise_limits(tracks, group, ctx, max, |i| i.max_content);
    }
    // Items across flexible tracks only raise those, by their flex factors.
    for item in flexible {
        let span = item.span.range();
        let sum: f64 = tracks[span.clone()].iter().map(|t| t.base).sum();
        let need = |t: &Track| match t.min {
            Sizing::MinContent => Some(item.min_content),
            Sizing::MaxContent => Some(item.max_content),
            Sizing::Auto => Some(minimum(item)),
            _ => None,
        };
        let grows = |t: &Track| t.flex().is_some() && need(t).is_some();
        let wanted = tracks[span.clone()].iter().filter(|t| grows(t));
        let wanted = wanted.filter_map(need).fold(0.0, f64::max);
        let extra = wanted - sum - gutters(&axis.collapsed, span.clone(), gap);
        if extra <= 0.0 {
            continue;
        }
        let growing = tracks[span].iter_mut().filter(|t| grows(t));
        let mut growing: Vec<&mut Track> = growing.collect();
        let factors: f64 = growing.iter().filter_map(|t| t.flex()).sum();
        let even = 1.0 / growing.len().max(1) as f64;
        for t in &mut growing {
            let part = if factors > 0.0 {
                t.flex().unwrap_or(0.0) / factors
            } else {
                even
            };
            t.base += extra * part;
        }
    }
    for t in tracks {
        if t.limit.is_infinite() && t.flex().is_none() {
            t.limit = t.base;
        }
        t.limit = t.limit.max(t.base);
    }
}

/// Grow the base sizes of the `affected` tracks to hold the items of `group`, which all span
/// as many tracks (§12.5.1).
fn raise_bases(
    tracks: &mut [Track],
    group: &[&Contribution],
    (axis, gap): (&GridAxis, f64),
    affected: impl Fn(&Track) -> bool,
    size: impl Fn(&Contribution) -> f64,
) {
    let mut planned = vec![0.0_f64; tracks.len()];
    for item in group {
        let span = item.span.range();
        let at: Vec<usize> = span.clone().filter(|i| affected(&tracks[*i])).collect();
        let sum: f64 = tracks[span.clone()].iter().map(|t| t.base).sum();
        let extra = size(item) - sum - gutters(&axis.collapsed, span, gap);
        if at.is_empty() || extra <= 0.0 {
            continue;
        }
        let mut growth = share(tracks, &at, extra, |t| t.limit - t.base);
        let left = extra - growth.iter().sum::<f64>();
        if left > 1e-6 {
            // Beyond the limits: tracks with an intrinsic maximum first.
            let open = |i: &usize| !matches!(tracks[*i].max, Sizing::Fixed(_));
            let any_open = at.iter().any(open);
            let count = at.iter().filter(|i| !any_open || open(i)).count() as f64;
            for (i, more) in at.iter().zip(&mut growth) {
                if !any_open || open(i) {
                    *more += left / count;
                }
            }
        }
        for (i, more) in at.iter().zip(growth) {
            planned[*i] = planned[*i].max(more);
        }
    }
    for (t, more) in tracks.iter_mut().zip(planned) {
        t.base += more;
    }
}

/// The same for growth limits.
fn raise_limits(
    tracks: &mut [Track],
    group: &[&Contribution],
    (axis, gap): (&GridAxis, f64),
    affected: impl Fn(&Track) -> bool,
    size: impl Fn(&Contribution) -> f64,
) {
    let mut planned: Vec<Option<f64>> = vec![None; tracks.len()];
    for item in group {
        let span = item.span.range();
        let at: Vec<usize> = span.clone().filter(|i| affected(&tracks[*i])).collect();
        let sum: f64 = tracks[span.clone()].iter().map(Track::known_limit).sum();
        let extra = (size(item) - sum - gutters(&axis.collapsed, span, gap)).max(0.0);
        let growth = share(tracks, &at, extra, |t| match t.max {
            Sizing::FitContent(most) => most - t.known_limit(),
            _ => f64::INFINITY,
        });
        for (i, more) in at.iter().zip(growth) {
            planned[*i] = Some(planned[*i].map_or(more, |p| p.max(more)));
        }
    }
    for (t, more) in tracks.iter_mut().zip(planned) {
        if let Some(more) = more {
            t.limit = t.known_limit() + more;
        }
    }
}

/// Expand flexible tracks (§12.7).
fn expand_flexible(
    tracks: &mut [Track],
    items: &[Contribution],
    axis: &GridAxis,
    space: GridSpace,
    gap: f64,
) {
    // The size of `1fr` that fills `room` with the tracks of `range` (§12.7.1).
    let fraction = |tracks: &[Track], range: std::ops::Range<usize>, room: f64| {
        let room = room - gutters(&axis.collapsed, range.clone(), gap);
        let tracks = &tracks[range];
        let mut rigid: Vec<bool> = tracks.iter().map(|t| t.flex().is_none()).collect();
        loop {
            let (mut used, mut factors) = (0.0, 0.0);
            for (t, rigid) in tracks.iter().zip(&rigid) {
                if *rigid {
                    used += t.base;
                } else {
                    factors += t.flex().unwrap_or(0.0);
                }
            }
            let unit = ((room - used) / f64::max(factors, 1.0)).max(0.0);
            let mut again = false;
            for (t, rigid) in tracks.iter().zip(&mut rigid) {
                if !*rigid && unit * t.flex().unwrap_or(0.0) < t.base {
                    *rigid = true;
                    again = true;
                }
            }
            if !again {
                return unit;
            }
        }
    };
    if tracks.iter().all(|t| t.flex().is_none()) {
        return;
    }
    let unit = match space {
        GridSpace::Definite(room) => fraction(tracks, 0..tracks.len(), room),
        GridSpace::MinContent => 0.0,
        GridSpace::MaxContent => {
            let own = tracks
                .iter()
                .filter_map(|t| Some(t.base / t.flex()?.max(1.0)));
            let across = items
                .iter()
                .filter(|i| tracks[i.span.range()].iter().any(|t| t.flex().is_some()))
                .map(|i| fraction(tracks, i.span.range(), i.max_content));
            own.chain(across).fold(0.0, f64::max)
        }
    };
    for t in tracks {
        if let Some(factor) = t.flex()
            && !t.collapsed
        {
            t.base = t.base.max(unit * factor);
        }
    }
}

/// Whether this overflow makes a scroll container.
pub fn clips(overflow: Overflow) -> bool {
    !matches!(overflow, Overflow::Visible | Overflow::Clip)
}

/// The minimum contribution of an item without a definite size to `tracks` (§6.6): its
/// `content`, or only the `least` its own minimum and frame need where the automatic minimum
/// size is zero.
pub fn automatic_minimum(
    tracks: &[GridTrack],
    basis: &TrackBasis,
    automatic: bool,
    least: f64,
    content: f64,
) -> f64 {
    let max = |t: &GridTrack| Track::new(t, false, basis).max;
    let flexible = |t: &GridTrack| matches!(max(t), Sizing::Fraction(_));
    if !automatic || (tracks.len() > 1 && tracks.iter().any(flexible)) {
        return least;
    }
    // Content does not push tracks past a fixed maximum.
    let fixed = tracks.iter().map(|t| match max(t) {
        Sizing::Fixed(v) => Some(v),
        _ => None,
    });
    let most = fixed.sum::<Option<f64>>().unwrap_or(f64::INFINITY);
    content.min(most).max(least)
}

/// What the items of `grid` ask of its columns.
pub fn column_contributions(
    grid: &LayoutBox,
    structure: &GridStructure,
    basis: &TrackBasis,
    depth: usize,
) -> Vec<Contribution> {
    let item = |item: &GridItem| {
        let c = &grid.children[item.child];
        let min_content = outer_intrinsic(c, true, depth);
        let s = &c.style;
        let tracks = &structure.columns.tracks[item.column.range()];
        let minimum = if definite(s.width, c).is_some() {
            min_content
        } else {
            let mut empty = LayoutBox::new(None, BoxType::Block, s.clone());
            empty.style.width = Length::Auto;
            empty.style.aspect_ratio = None;
            let least = outer_intrinsic(&empty, true, depth);
            let automatic = s.min_width == Length::Auto && !clips(s.overflow_x);
            automatic_minimum(tracks, basis, automatic, least, min_content)
        };
        Contribution {
            span: item.column,
            minimum,
            min_content,
            max_content: outer_intrinsic(c, false, depth).max(min_content),
        }
    };
    structure.items.iter().map(item).collect()
}

/// The min- or max-content width of a grid container's content box.
pub(crate) fn grid_intrinsic(grid: &LayoutBox, min: bool, depth: usize) -> f64 {
    let s = &grid.style;
    let basis = |gap| TrackBasis {
        size: None,
        gap,
        font_size: s.font_size,
        root_font_size: s.root_font_size,
    };
    let (row_gap, column_gap) = s.gaps(0.0, None);
    let columns = basis(column_gap);
    let structure = GridStructure::new(grid, &columns, &basis(row_gap));
    let items = column_contributions(grid, &structure, &columns, depth);
    let space = if min {
        GridSpace::MinContent
    } else {
        GridSpace::MaxContent
    };
    let sizes = size_tracks(&structure.columns, &items, space, &columns, false);
    sizes.iter().sum::<f64>() + gutters(&structure.columns.collapsed, 0..sizes.len(), columns.gap)
}
