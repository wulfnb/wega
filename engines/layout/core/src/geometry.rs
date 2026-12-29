//! Box tree geometry shared by all formatting contexts: moving subtrees, overflow, and the
//! style of anonymous boxes.
use crate::*;

/// Move `b` and its contents. Out-of-flow descendants that `b` does not contain are laid out
/// later, when their containing block is done, so moving them here does no harm.
pub fn translate_tree(b: &mut LayoutBox, dx: f64, dy: f64) {
    b.border_box.x += dx;
    b.border_box.y += dy;
    for r in &mut b.fragments {
        r.x += dx;
        r.y += dy;
    }
    if let Some(table) = &mut b.table {
        let edges = table.edges.iter_mut().map(|(r, _)| r);
        for r in table.grid.iter_mut().chain(&mut table.areas).chain(edges) {
            r.x += dx;
            r.y += dy;
        }
    }
    if let Some(ref mut form) = b.form_state {
        if let Some(ref mut caret) = form.caret_rect {
            caret.x += dx;
            caret.y += dy;
        }
        for sel in &mut form.selection_rects {
            sel.x += dx;
            sel.y += dy;
        }
    }
    for c in &mut b.children {
        if c.style.position != Position::Fixed {
            translate_tree(c, dx, dy);
        }
    }
}

pub fn update_overflow(b: &mut LayoutBox) {
    let content = b.content_box();
    let mut width = content.width;
    let mut height = content.height;
    for c in &b.children {
        if c.style.position == Position::Fixed {
            continue;
        }
        // Text and inline boxes that no line holds, such as collapsed white space, were never
        // placed: their position means nothing. The lines below cover the others.
        let unplaced = c.border_box.width == 0.0 && c.border_box.height == 0.0;
        if unplaced && matches!(c.box_type, BoxType::Text | BoxType::Inline) {
            continue;
        }
        width = width.max(c.border_box.right() - content.x + c.margin.right);
        height = height.max(c.border_box.bottom() - content.y + c.margin.bottom);
        if c.style.overflow_x == Overflow::Visible {
            width = width.max(c.border_box.x - content.x + c.scroll_width);
        }
        if c.style.overflow_y == Overflow::Visible {
            height = height.max(c.border_box.y - content.y + c.scroll_height);
        }
    }
    for line in &b.lines {
        width = width.max(line.rect.x + line.rect.width);
        height = height.max(line.rect.y + line.rect.height);
    }
    // Only a box that scrolls keeps its end padding after contents that overflow it.
    let extent = |reach: f64, content: f64, start: f64, end: f64, overflow: Overflow| {
        if overflow == Overflow::Visible {
            (start + reach).max(start + content + end)
        } else {
            start + reach + end
        }
    };
    let (padding, style) = (b.padding, &b.style);
    b.scroll_width = extent(
        width,
        content.width,
        padding.left,
        padding.right,
        style.overflow_x,
    );
    b.scroll_height = extent(
        height,
        content.height,
        padding.top,
        padding.bottom,
        style.overflow_y,
    );
}

pub fn anonymous_style(parent: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        color: parent.color,
        text_fill_color: parent.text_fill_color,
        border_spacing: parent.border_spacing,
        border_collapse: parent.border_collapse,
        caption_bottom: parent.caption_bottom,
        empty_cells_hide: parent.empty_cells_hide,
        writing_mode: parent.writing_mode,
        direction_rtl: parent.direction_rtl,
        visible: parent.visible,
        pointer_events: parent.pointer_events,
        font_size: parent.font_size,
        line_height: parent.line_height,
        line_height_factor: parent.line_height_factor,
        letter_spacing: parent.letter_spacing,
        font_size_adjust: parent.font_size_adjust.clone(),
        font_scale: parent.font_scale,
        text_balance: parent.text_balance,
        word_spacing: parent.word_spacing,
        line_height_normal: parent.line_height_normal,
        font_family: parent.font_family.clone(),
        font_weight: parent.font_weight,
        font_italic: parent.font_italic,
        white_space: parent.white_space,
        text_align: parent.text_align,
        custom_properties: parent.custom_properties.clone(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(box_type: BoxType, x: f64, side: f64) -> LayoutBox {
        let mut b = LayoutBox::new(None, box_type, ComputedStyle::default());
        b.border_box = Rect {
            x,
            y: 0.0,
            width: side,
            height: side,
        };
        b
    }

    /// Collapsed white space keeps an empty box that moves along with its parents.
    #[test]
    fn boxes_that_no_line_holds_do_not_overflow() {
        let mut parent = placed(BoxType::Block, 0.0, 100.0);
        parent.children = vec![
            placed(BoxType::Text, 900.0, 0.0),
            placed(BoxType::Inline, 900.0, 0.0),
        ];
        update_overflow(&mut parent);
        assert_eq!((parent.scroll_width, parent.scroll_height), (100.0, 100.0));
        parent.children.push(placed(BoxType::Block, 150.0, 30.0));
        update_overflow(&mut parent);
        assert_eq!(parent.scroll_width, 180.0);
    }
}
