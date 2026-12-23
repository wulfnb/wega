//! Line breaking at one width, with `text-wrap: balance` (CSS Text 4 §6.4).
use crate::*;

/// Longer paragraphs are not balanced: the effect is lost and the search costs time.
const MAX_BALANCED_LINES: usize = 10;

/// Break all lines at `width` or, balanced, at the least width that needs no more lines.
pub(crate) fn break_lines(
    shaped: &mut parley::Layout<TextBrush>,
    width: f32,
    align: TextAlign,
    balance: bool,
) {
    shaped.break_all_lines(Some(width));
    let count = shaped.len();
    if !balance || !(2..=MAX_BALANCED_LINES).contains(&count) {
        return;
    }
    let (mut low, mut high) = (0.0, width);
    while high - low > 1.0 {
        let middle = (low + high) / 2.0;
        shaped.break_all_lines(Some(middle));
        // A word wider than the line overflows it without adding a line.
        if shaped.len() > count || shaped.width() > middle {
            low = middle;
        } else {
            high = middle;
        }
    }
    let inset = match align {
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::Center => (width - high) / 2.0,
        TextAlign::Right => width - high,
    };
    let mut lines = shaped.break_lines();
    lines.state_mut().set_layout_max_advance(width);
    loop {
        lines.state_mut().set_line_x(inset);
        lines.state_mut().set_line_max_advance(high);
        match lines.break_next() {
            Some(parley::YieldData::InlineBoxBreak(at)) => {
                // A float that was placed elsewhere.
                let state = lines.state_mut();
                state.append_inline_box_to_line(at.advance, 0.0, 0.0);
            }
            Some(_) => {}
            None => break,
        }
    }
    lines.finish();
}
