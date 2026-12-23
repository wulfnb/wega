//! Line breaking beside floats (CSS 2.1 §9.5): every line is as wide as the floats at its
//! height leave free, and floats inside the text are placed when their line reaches them.
use crate::*;
use parley::layout::{BreakLines, YieldData};
use std::collections::HashMap;

/// A box in the text that lines react to, by its key.
#[derive(Clone, Copy, Debug)]
pub struct InlineFloat {
    /// Margin box size and whether it floats left. `None` for a `<br>` that only clears.
    pub size: Option<(Size, bool)>,
    pub clear: (bool, bool),
}

/// The floats around and inside an inline formatting context.
pub struct FloatArea<'a> {
    pub floats: &'a Floats,
    /// The content box of the block; only its position and width matter.
    pub content: Rect,
    pub inside: HashMap<u64, InlineFloat>,
}

#[derive(Default)]
pub struct InlineLayout {
    /// Lines relative to the content box.
    pub lines: Vec<LineBox>,
    /// Where the last line, or the clearance after it, ends in the content box.
    pub height: f64,
    /// Margin box positions of the floats inside the text.
    pub placed: HashMap<u64, Point>,
    /// The places of the out-of-flow boxes in the text, by key.
    pub static_points: HashMap<u64, StaticPoint>,
}

/// Where an out-of-flow box appears in a line, relative to the content box.
#[derive(Clone, Copy, Debug)]
pub struct StaticPoint {
    pub x: f64,
    pub line_start: f64,
    pub top: f64,
    pub bottom: f64,
}

impl FloatArea<'_> {
    /// Whether lines can be broken as if there were no floats at all.
    pub(crate) fn is_clear(&self) -> bool {
        let below = self.floats.bottom().is_none_or(|b| b <= self.content.y);
        self.inside.is_empty() && below
    }

    pub(crate) fn place(&self, key: u64, top: f64, placed: &mut HashMap<u64, Point>) {
        if let Some(InlineFloat {
            size: Some((size, is_left)),
            clear,
        }) = self.inside.get(&key).copied()
        {
            let at = self.floats.place(self.content, top, size, is_left, clear);
            placed.insert(key, at);
        }
    }
}

/// Break all lines of `lines` beside the floats of `area`. `strut` is the least height of a
/// line. Returns the end of the content, relative to the content box.
pub(crate) fn break_beside_floats(
    mut lines: BreakLines<'_, TextBrush>,
    area: &FloatArea<'_>,
    strut: f64,
    placed: &mut HashMap<u64, Point>,
) -> f64 {
    let origin = area.content;
    lines.state_mut().set_layout_max_advance(f32::INFINITY);
    let mut top = origin.y;
    let mut end = top;
    while !lines.is_done() {
        let start = lines.state().clone();
        let floats_before = area.floats.len();
        let mut height = strut;
        // Each retry moves the line down past a float or makes it taller.
        let mut retries = 0;
        let (metrics, below) = loop {
            // Floats that do not fit beside the text go below this line.
            let mut below: Vec<u64> = Vec::new();
            let mut new: Vec<u64> = Vec::new();
            let metrics = loop {
                let (left, right) = area.floats.edges(origin, top, top + height.max(0.01));
                let state = lines.state_mut();
                state.set_line_x((left - origin.x) as f32);
                state.set_line_y(top - origin.y);
                // The slack is the one of `shape_inline_with_style`.
                state.set_line_max_advance(((right - left).max(0.0) + 0.5) as f32);
                match lines.break_next() {
                    Some(YieldData::LineBreak(line)) => break Some(line.metrics),
                    Some(YieldData::InlineBoxBreak(at)) => {
                        let key = at.inline_box_id;
                        lines.state_mut().append_inline_box_to_line(
                            at.advance,
                            f32::NEG_INFINITY,
                            f32::NEG_INFINITY,
                        );
                        // A break before the float yields it again on the next line.
                        if placed.contains_key(&key) || below.contains(&key) {
                            continue;
                        }
                        let Some(float) = area.inside.get(&key) else {
                            continue;
                        };
                        match float.size {
                            Some((size, _)) => {
                                let used = f64::from(at.advance) + size.width;
                                let clears = area.floats.clearance(float.clear) > top;
                                if at.advance > 0.0
                                    && (used > right - left || clears || !below.is_empty())
                                {
                                    below.push(key);
                                } else {
                                    area.place(key, top, placed);
                                    new.push(key);
                                }
                            }
                            None => top = top.max(area.floats.clearance(float.clear)),
                        }
                    }
                    _ => break None,
                }
            };
            let Some(metrics) = metrics else {
                return end.max(top) - origin.y;
            };
            let used = f64::from(metrics.advance - metrics.hanging_advance);
            let tall = f64::from(metrics.line_height);
            retries += 1;
            if used > 0.0 && retries < 64 {
                let free = area.floats.edges(origin, top, top + tall.max(0.01));
                let narrowed = free.0 > origin.x || free.1 < origin.right();
                let broken_for = area.floats.edges(origin, top, top + height.max(0.01));
                let down = if narrowed && used > free.1 - free.0 + 0.5 && free == broken_for {
                    area.floats.next_bottom(top)
                } else {
                    None
                };
                if down.is_some() || (tall > height && free != broken_for) {
                    top = down.unwrap_or(top);
                    height = if down.is_some() { strut } else { tall };
                    area.floats.truncate(floats_before);
                    for key in new {
                        placed.remove(&key);
                    }
                    lines.revert_to(start.clone());
                    continue;
                }
            }
            break (metrics, below);
        };
        top += f64::from(metrics.line_height);
        end = end.max(top);
        for key in below {
            area.place(key, top, placed);
        }
    }
    lines.finish();
    end - origin.y
}
