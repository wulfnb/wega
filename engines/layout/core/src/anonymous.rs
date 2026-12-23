//! Anonymous boxes: flex and grid items, blocks around inline runs, and missing table parts.
//!
//! Reference (concepts, not code): Servo `layout/table/construct.rs`.
use crate::*;

/// Collapsible white space, which on its own makes no box in a block, item or table context.
pub(crate) fn is_blank(b: &LayoutBox) -> bool {
    b.box_type == BoxType::Text
        && matches!(
            b.style.white_space,
            WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine
        )
        && b.text_content.as_ref().is_some_and(|t| {
            t.chars()
                .all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c'))
        })
}

fn is_detached(b: &LayoutBox) -> bool {
    b.is_out_of_flow() || b.is_floating()
}

/// The children of a box of type `box_type`, with the anonymous blocks it needs.
pub(crate) fn arrange_children(
    box_type: BoxType,
    style: &ComputedStyle,
    mut children: Vec<LayoutBox>,
) -> Vec<LayoutBox> {
    let has_block = children.iter().any(LayoutBox::is_block_level);
    // Without inline content, white space beside floats and positioned boxes makes no line.
    let only_detached = box_type != BoxType::Inline
        && children.iter().any(is_detached)
        && children.iter().all(|c| is_detached(c) || is_blank(c));
    let items = matches!(box_type, BoxType::Flex | BoxType::Grid);
    if has_block || only_detached || items {
        children.retain(|c| !is_blank(c));
    }
    if items {
        return flex_items(style, children);
    }
    let block = matches!(
        box_type,
        BoxType::Block | BoxType::TableCell | BoxType::InlineBlock
    );
    let has_inline = children
        .iter()
        .any(|c| !c.is_block_level() && !is_detached(c));
    if !block || !has_block || !has_inline {
        return children;
    }
    // Mixed inline and block siblings: each inline run gets an anonymous block.
    let mut out = Vec::new();
    let mut run = Vec::new();
    for child in children {
        // Floats and positioned boxes stay in the line they appear in.
        let joins = !is_detached(&child) || !run.is_empty();
        if !child.is_block_level() && joins {
            run.push(child);
        } else {
            flush_block(&mut run, &mut out, style);
            out.push(child);
        }
    }
    flush_block(&mut run, &mut out, style);
    out
}

fn flush_block(run: &mut Vec<LayoutBox>, out: &mut Vec<LayoutBox>, style: &ComputedStyle) {
    if !run.is_empty() {
        let mut block = LayoutBox::new(None, BoxType::AnonymousBlock, anonymous_style(style));
        block.children = std::mem::take(run);
        out.push(block);
    }
}

/// Each contiguous run of text becomes an anonymous item, and inline children and table parts
/// are blockified.
fn flex_items(style: &ComputedStyle, children: Vec<LayoutBox>) -> Vec<LayoutBox> {
    let mut items = Vec::with_capacity(children.len());
    let mut run: Vec<LayoutBox> = Vec::new();
    for mut child in children {
        if child.box_type == BoxType::Text {
            run.push(child);
            continue;
        }
        flush_block(&mut run, &mut items, style);
        if !child.is_out_of_flow() {
            if child.box_type == BoxType::Inline && child.text_content.is_none()
                || is_table_part(child.style.display)
            {
                child.box_type = BoxType::Block;
            }
            child.inline_level = false;
        }
        items.push(child);
    }
    flush_block(&mut run, &mut items, style);
    // Layout and painting both follow the order-modified order (CSS Flexbox 1 §5.4). Out-of-flow
    // children are not items.
    items.sort_by_key(|item| {
        let is_item = item.node.is_some() && !item.is_out_of_flow();
        if is_item { item.style.order } else { 0 }
    });
    items
}

/// Whether `display` only makes sense inside a table.
pub(crate) fn is_table_part(display: Display) -> bool {
    matches!(
        display,
        Display::TableCell
            | Display::TableRow
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableCaption
            | Display::TableColumn
            | Display::TableColumnGroup
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Cell,
    Row,
    Section,
    Column,
    ColumnGroup,
    Caption,
    Other,
}

fn part(b: &LayoutBox) -> Part {
    if is_detached(b) || b.box_type == BoxType::Text {
        return Part::Other;
    }
    display_part(b.style.display)
}

fn display_part(display: Display) -> Part {
    match display {
        Display::TableCell => Part::Cell,
        Display::TableRow => Part::Row,
        Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {
            Part::Section
        }
        Display::TableColumn => Part::Column,
        Display::TableColumnGroup => Part::ColumnGroup,
        Display::TableCaption => Part::Caption,
        _ => Part::Other,
    }
}

/// CSS 2.1 §17.2.1: drop what a table cannot hold and add the table parts that are missing
/// around the children of a box of type `box_type`.
pub(crate) fn fix_table_children(
    box_type: BoxType,
    style: &ComputedStyle,
    mut children: Vec<LayoutBox>,
) -> Vec<LayoutBox> {
    // A blockified table part is an ordinary block; so are the items of a flex container.
    let parent = match box_type {
        BoxType::Flex | BoxType::Grid => return children,
        BoxType::Block if style.float != Float::None => Part::Other,
        BoxType::Block if matches!(style.position, Position::Absolute | Position::Fixed) => {
            Part::Other
        }
        _ => display_part(style.display),
    };
    let table = box_type == BoxType::Table;
    match parent {
        Part::Column => return Vec::new(),
        Part::ColumnGroup => {
            children.retain(|c| part(c) == Part::Column);
            return children;
        }
        _ => {}
    }
    let inside = table || matches!(parent, Part::Row | Part::Section);
    if !inside && children.iter().all(|c| part(c) == Part::Other) {
        return children;
    }
    drop_blanks(&mut children, inside);
    let accepted = |c: &LayoutBox| match part(c) {
        Part::Cell => parent == Part::Row,
        Part::Row => table || parent == Part::Section,
        Part::Other => !inside,
        _ => table,
    };
    let (wrapper, display) = if table || parent == Part::Section {
        (BoxType::TableRow, Display::TableRow)
    } else if parent == Part::Row {
        (BoxType::TableCell, Display::TableCell)
    } else if box_type == BoxType::Inline {
        (BoxType::Table, Display::InlineTable)
    } else {
        (BoxType::Table, Display::Table)
    };
    let mut out = Vec::with_capacity(children.len());
    let mut run = Vec::new();
    for child in children {
        if accepted(&child) {
            flush_part(&mut run, &mut out, style, wrapper, display);
            out.push(child);
        } else {
            run.push(child);
        }
    }
    flush_part(&mut run, &mut out, style, wrapper, display);
    out
}

/// Remove white space beside table parts: between two of them, and at the ends of `inside`,
/// a table, row group or row.
fn drop_blanks(children: &mut Vec<LayoutBox>, inside: bool) {
    let edge = |c: Option<&LayoutBox>| c.map_or(inside, |c| part(c) != Part::Other);
    let keep: Vec<bool> = (0..children.len())
        .map(|i| {
            let before = children[..i].iter().rev().find(|c| !is_blank(c));
            let after = children[i + 1..].iter().find(|c| !is_blank(c));
            !(is_blank(&children[i]) && edge(before) && edge(after))
        })
        .collect();
    let mut keep = keep.into_iter();
    children.retain(|_| keep.next().unwrap_or(true));
}

fn flush_part(
    run: &mut Vec<LayoutBox>,
    out: &mut Vec<LayoutBox>,
    parent: &ComputedStyle,
    box_type: BoxType,
    display: Display,
) {
    if run.is_empty() {
        return;
    }
    let style = ComputedStyle {
        display,
        ..anonymous_style(parent)
    };
    let children = fix_table_children(box_type, &style, std::mem::take(run));
    let children = arrange_children(box_type, &style, children);
    let mut wrapper = LayoutBox::new(None, box_type, style);
    wrapper.inline_level = display == Display::InlineTable;
    wrapper.children = children;
    if box_type == BoxType::Table {
        resolve_table_borders(&mut wrapper);
    }
    out.push(wrapper);
}
