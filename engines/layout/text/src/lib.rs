//! Native typography. Parley provides font selection, Unicode shaping, bidi and
//! line breaking; neither Blitz styles nor Blitz layout are consulted here.
#![forbid(unsafe_code)]
mod floats;
mod fonts;
pub use fonts::{font_context, font_scale, normal_line_height};

pub use floats::*;
use parley::{FontContext, LayoutContext, PositionedLayoutItem, TextStyle};
use std::cell::{Cell, RefCell};
use wega_css_values::*;
use wega_dom::NodeKey;
pub use wega_layout_core::GlyphRun;
use wega_layout_core::*;
use wega_style::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TextBrush {
    node: Option<NodeKey>,
    color: Color,
    hit: bool,
}

type FontSource = Option<std::sync::Arc<Vec<Vec<u8>>>>;
thread_local! {
    static TEXT: RefCell<(FontContext, LayoutContext<TextBrush>)> = RefCell::new((
        FontContext {collection:parley::fontique::Collection::new(parley::fontique::CollectionOptions{shared:false,system_fonts:false}),source_cache:Default::default()},LayoutContext::new()));
    static SHAPING_NANOS: Cell<u128> = const {Cell::new(0)};
    static FONT_SOURCE: RefCell<Option<FontSource>> = const {RefCell::new(None)};
}
/// Brokered renderers use only the host-selected font bytes. Development views
/// may discover system fonts. No downloaded page fonts enter this shared cache.
pub fn configure_fonts(source: FontSource) {
    FONT_SOURCE.with(|active| {
        let same = active
            .borrow()
            .as_ref()
            .is_some_and(|current| match (current, &source) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            });
        if same {
            return;
        }
        let fonts = font_context(source.as_deref().map(Vec::as_slice));
        TEXT.with(|cx| *cx.borrow_mut() = (fonts, LayoutContext::new()));
        *active.borrow_mut() = Some(source);
    });
}

pub fn sync_font_context(doc_fonts: std::sync::Arc<std::sync::Mutex<FontContext>>) {
    if let Ok(guard) = doc_fonts.lock() {
        TEXT.with(|cx| {
            cx.borrow_mut().0 = guard.clone();
        });
    }
}

pub fn register_font_bytes(
    family_name: &str,
    bytes: &[u8],
    weight: Option<u16>,
    style: Option<parley::fontique::FontStyle>,
) {
    use parley::fontique::{Blob, FontInfoOverride, FontWeight};
    let font = Blob::new(std::sync::Arc::new(bytes.to_vec()) as _);
    let info = FontInfoOverride {
        family_name: Some(family_name),
        weight: weight.map(|w| FontWeight::new(w as f32)),
        style,
        ..Default::default()
    };
    TEXT.with(|cx| {
        let mut text = cx.borrow_mut();
        text.0.collection.register_fonts(font, Some(info));
    });
}

pub(crate) fn text_style(
    style: &ComputedStyle,
    node: Option<NodeKey>,
    alpha: f32,
) -> TextStyle<'static, 'static, TextBrush> {
    let (collapse, wrap) = match style.white_space {
        WhiteSpace::Normal => (
            parley::WhiteSpaceCollapse::Collapse,
            parley::TextWrapMode::Wrap,
        ),
        WhiteSpace::NoWrap => (
            parley::WhiteSpaceCollapse::Collapse,
            parley::TextWrapMode::NoWrap,
        ),
        WhiteSpace::Pre => (
            parley::WhiteSpaceCollapse::Preserve,
            parley::TextWrapMode::NoWrap,
        ),
        WhiteSpace::PreWrap => (
            parley::WhiteSpaceCollapse::Preserve,
            parley::TextWrapMode::Wrap,
        ),
        WhiteSpace::PreLine => (
            parley::WhiteSpaceCollapse::PreserveBreaks,
            parley::TextWrapMode::Wrap,
        ),
        WhiteSpace::BreakSpaces => (
            parley::WhiteSpaceCollapse::BreakSpaces,
            parley::TextWrapMode::Wrap,
        ),
    };
    let mut color = style.text_paint_color();
    color.a = if style.visible {
        (color.a as f32 * alpha).round() as u8
    } else {
        0
    };
    TextStyle {
        font_family: fonts::family_list(&style.font_family),
        font_size: (style.font_size * style.font_scale) as f32,
        font_weight: parley::FontWeight::new(style.font_weight),
        font_style: if style.font_italic {
            parley::FontStyle::Italic
        } else {
            parley::FontStyle::Normal
        },
        letter_spacing: style.letter_spacing as f32,
        word_spacing: style.word_spacing as f32,
        line_height: parley::LineHeight::Absolute(style.line_height as f32),
        white_space_collapse: collapse,
        text_wrap_mode: wrap,
        brush: TextBrush {
            node,
            color,
            hit: style.visible && style.pointer_events,
        },
        ..Default::default()
    }
}

/// The first baseline of a box, in document coordinates: that of its first line, or of its
/// first row for a table (CSS 2.1 §17.5.3).
pub fn first_baseline(b: &LayoutBox) -> Option<f64> {
    if let Some(line) = b.lines.first() {
        return Some(b.content_box().y + line.baseline);
    }
    let cells = b.box_type == BoxType::TableRow;
    let mut baselines = b
        .children
        .iter()
        .filter(|c| !c.is_out_of_flow() && !c.is_floating() && !c.is_caption())
        .filter_map(first_baseline);
    if cells {
        baselines.reduce(f64::max)
    } else {
        baselines.next()
    }
}

pub fn last_baseline(b: &LayoutBox) -> Option<f64> {
    if b.box_type == BoxType::Table {
        return first_baseline(b);
    }
    if let Some(line) = b.lines.last() {
        return Some(b.content_box().y + line.baseline);
    }
    b.children
        .iter()
        .rev()
        .filter(|c| !matches!(c.style.position, Position::Absolute | Position::Fixed))
        .find_map(last_baseline)
}

pub(crate) fn append_inline(
    builder: &mut parley::TreeBuilder<'_, TextBrush>,
    b: &LayoutBox,
    owner: Option<NodeKey>,
    alpha: f32,
) {
    if b.box_type != BoxType::Text
        && matches!(b.style.position, Position::Absolute | Position::Fixed)
    {
        // It takes up no space, but its static position is here.
        push_marker(builder, b, parley::InlineBoxKind::OutOfFlow);
        return;
    }
    if b.is_floating() {
        push_marker(builder, b, parley::InlineBoxKind::CustomOutOfFlow);
        return;
    }
    if b.is_atomic_inline() || b.form_state.is_some() || b.image.is_some() || b.svg.is_some() {
        let id = b.inline_id();
        let vertical_align = vertical_align(&b.style);
        builder.push_inline_box(parley::InlineBox {
            id,
            index: 0,
            width: (b.border_box.width + b.margin.left + b.margin.right) as f32,
            height: (b.border_box.height + b.margin.top + b.margin.bottom) as f32,
            kind: parley::InlineBoxKind::InFlow,
            baseline: if b.is_atomic_inline()
                && b.style.overflow_x == crate::Overflow::Visible
                && b.style.overflow_y == crate::Overflow::Visible
            {
                last_baseline(b).map(|y| (b.margin.top + y - b.border_box.y) as f32)
            } else {
                None
            },
            vertical_align,
        });
        return;
    }
    let owner = if b.box_type == BoxType::Text {
        owner.or(b.node)
    } else {
        b.node.or(owner)
    };
    let alpha = alpha
        * if b.box_type == BoxType::Text {
            1.0
        } else {
            b.style.opacity
        };
    let mut style = text_style(&b.style, owner, alpha);
    // A <br> is a forced break even under normal whitespace collapsing.
    if b.text_content.as_deref() == Some("\n") && b.box_type != BoxType::Text {
        style.white_space_collapse = parley::WhiteSpaceCollapse::Preserve;
    }
    if b.box_type == BoxType::Inline {
        style.vertical_align = vertical_align(&b.style);
    }
    builder.push_style_span(style);
    // Horizontal margin, border and padding of an inline element occupy line
    // space at its start and end; reserve it with empty spacer boxes.
    let edges = if b.box_type == BoxType::Inline {
        let (fs, rfs) = (b.style.font_size, b.style.root_font_size);
        let side = |m: &crate::Length, p: &crate::Length, border: f64| {
            (m.resolve(0.0, fs, rfs) + p.resolve(0.0, fs, rfs) + border) as f32
        };
        (
            side(
                &b.style.margin.left,
                &b.style.padding.left,
                b.style.borders.left.width,
            ),
            side(
                &b.style.margin.right,
                &b.style.padding.right,
                b.style.borders.right.width,
            ),
        )
    } else {
        (0.0, 0.0)
    };
    let spacer = |builder: &mut parley::TreeBuilder<'_, TextBrush>, width: f32| {
        if width.is_finite() && width.abs() > 0.01 {
            builder.push_inline_box(parley::InlineBox {
                id: INLINE_SPACER,
                index: 0,
                width: width.max(0.0),
                height: 0.0,
                kind: parley::InlineBoxKind::InFlow,
                baseline: None,
                vertical_align: parley::VerticalAlign::default(),
            });
        }
    };
    spacer(builder, edges.0);
    if let Some(text) = &b.text_content {
        builder.push_text(text);
    }
    if b.box_type == BoxType::Inline && b.text_content.is_some() && b.style.clear != (false, false)
    {
        push_marker(builder, b, parley::InlineBoxKind::CustomOutOfFlow);
    }
    for child in &b.children {
        append_inline(builder, child, owner, alpha);
    }
    spacer(builder, edges.1);
    builder.pop_style_span();
}
fn vertical_align(style: &ComputedStyle) -> parley::VerticalAlign {
    use crate::VerticalAlign as V;
    match style.vertical_align {
        V::Baseline => parley::VerticalAlign::BASELINE,
        V::Middle => parley::VerticalAlign::MIDDLE,
        V::Top => parley::VerticalAlign::TOP,
        V::Bottom => parley::VerticalAlign::BOTTOM,
        V::TextTop => parley::VerticalAlign::TEXT_TOP,
        V::TextBottom => parley::VerticalAlign::TEXT_BOTTOM,
        V::Sub => parley::VerticalAlign::SUB,
        V::Super => parley::VerticalAlign::SUPER,
        V::Length(l) => {
            let raised = l.resolve(style.line_height, style.font_size, style.root_font_size);
            parley::VerticalAlign::length(raised as f32)
        }
    }
}

/// Mark the place of a float, an out-of-flow box, or a `<br>` with `clear`, without taking up
/// space.
fn push_marker(
    builder: &mut parley::TreeBuilder<'_, TextBrush>,
    b: &LayoutBox,
    kind: parley::InlineBoxKind,
) {
    builder.push_inline_box(parley::InlineBox {
        id: b.node.map(|k| k.as_u64()).unwrap_or(0),
        index: 0,
        width: 0.0,
        height: 0.0,
        kind,
        baseline: None,
        vertical_align: parley::VerticalAlign::default(),
    });
}
/// Inline-box id reserved for inline edge spacers; never a node key.
pub const INLINE_SPACER: u64 = u64::MAX;

fn float_keys(children: &[LayoutBox], out: &mut Vec<u64>) {
    for b in children {
        if b.is_floating() {
            out.extend(b.node.map(|k| k.as_u64()));
        } else if b.box_type == BoxType::Inline {
            float_keys(&b.children, out);
        }
    }
}

pub fn shaping_nanos() -> u128 {
    SHAPING_NANOS.with(Cell::get)
}
pub fn shape_inline(children: &[LayoutBox], width: f64, align: TextAlign) -> Vec<LineBox> {
    shape_inline_with_style(children, width, align, None)
}
pub fn shape_inline_with_style(
    children: &[LayoutBox],
    width: f64,
    align: TextAlign,
    style: Option<&ComputedStyle>,
) -> Vec<LineBox> {
    shape_inline_beside_floats(children, width, align, style, None).lines
}
/// Longer paragraphs are not balanced: the effect is lost and the search costs time.
const MAX_BALANCED_LINES: usize = 10;

/// Break all lines at `width` or, balanced, at the least width that needs no more lines.
fn break_lines(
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

/// Shape and break `children` into lines, beside the floats of `area`.
pub fn shape_inline_beside_floats(
    children: &[LayoutBox],
    width: f64,
    align: TextAlign,
    style: Option<&ComputedStyle>,
    area: Option<&FloatArea<'_>>,
) -> InlineLayout {
    let area = area.filter(|a| !a.is_clear());
    let start = std::time::Instant::now();
    if FONT_SOURCE.with(|s| s.borrow().is_none()) {
        configure_fonts(None);
    }
    let result = TEXT.with(|cx| {
        let (fonts, layouts) = &mut *cx.borrow_mut();
        // The line strut uses the owning block's font/line-height, including
        // image-only lines. A library default gives different descent metrics.
        let mut root = TextStyle::<TextBrush>::default();
        if let Some(s) = style {
            root.font_family = fonts::family_list(&s.font_family);
            root.font_size = (s.font_size * s.font_scale) as f32;
            root.font_weight = parley::FontWeight::new(s.font_weight);
            root.font_style = if s.font_italic {
                parley::FontStyle::Italic
            } else {
                parley::FontStyle::Normal
            };
            root.line_height = parley::LineHeight::Absolute(s.line_height as f32);
        }
        let root_line_height = style.map_or(0.0, |s| s.line_height as f32);
        let mut builder = layouts.tree_builder(fonts, 1.0, true, &root);
        for child in children {
            append_inline(&mut builder, child, None, 1.0);
        }
        let (mut shaped, text) = builder.build();
        fn has_atomic(b: &LayoutBox) -> bool {
            !b.is_floating()
                && !b.is_out_of_flow()
                && (b.is_atomic_inline()
                    || b.form_state.is_some()
                    || b.image.is_some()
                    || b.svg.is_some()
                    || b.children.iter().any(has_atomic))
        }
        if text.is_empty() && !children.iter().any(has_atomic) {
            let mut empty = InlineLayout::default();
            if let Some(area) = area {
                let mut keys = Vec::new();
                float_keys(children, &mut keys);
                for key in keys {
                    area.place(key, area.content.y, &mut empty.placed);
                }
            }
            return empty;
        }
        // Half a pixel of slack: content measured at its max-content width must
        // not wrap from float rounding when laid out at exactly that width.
        let mut placed = Default::default();
        let mut height = 0.0;
        match area {
            Some(area) => {
                let strut = f64::from(root_line_height);
                height = break_beside_floats(shaped.break_lines(), area, strut, &mut placed);
            }
            None => break_lines(
                &mut shaped,
                (width.max(0.0) + 0.5) as f32,
                align,
                style.is_some_and(|s| s.text_balance),
            ),
        }
        shaped.align(
            match align {
                TextAlign::Left => parley::Alignment::Left,
                TextAlign::Right => parley::Alignment::Right,
                TextAlign::Center => parley::Alignment::Center,
                TextAlign::Justify => parley::Alignment::Justify,
            },
            parley::AlignmentOptions::default(),
        );
        let mut static_points = std::collections::HashMap::new();
        let mut lines: Vec<LineBox> = shaped
            .lines()
            .map(|line| {
                let m = line.metrics();
                let mut runs = Vec::new();
                let mut inline_boxes = Vec::new();
                for item in line.items() {
                    match item {
                        PositionedLayoutItem::GlyphRun(glyph_run) => {
                            let run = glyph_run.run();
                            let brush = &glyph_run.style().brush;
                            let synthesis = run.synthesis();
                            let metrics = run.font_metrics();
                            // Rounded as in Chrome.
                            let ascent = metrics.ascent.round();
                            let top = glyph_run.baseline() - ascent - m.block_min_coord;
                            let content_height = ascent + metrics.descent.round();
                            runs.push(GlyphRun {
                                node: brush.node,
                                rect: Rect {
                                    x: glyph_run.offset() as f64,
                                    y: m.block_min_coord as f64,
                                    width: glyph_run.advance() as f64,
                                    height: m.line_height as f64,
                                },
                                content_area: (top as f64, content_height as f64),
                                font: run.font().clone(),
                                font_size: run.font_size(),
                                coords: run
                                    .normalized_coords()
                                    .iter()
                                    .map(|c| c.to_bits())
                                    .collect(),
                                glyphs: glyph_run
                                    .positioned_glyphs()
                                    .map(|g| anyrender::Glyph {
                                        id: g.id,
                                        x: g.x,
                                        y: g.y,
                                    })
                                    .collect(),
                                color: brush.color,
                                hit: brush.hit,
                                skew: synthesis
                                    .skew()
                                    .map(|a| kurbo::Affine::skew(a.to_radians().tan() as f64, 0.0)),
                                embolden: if synthesis.embolden() {
                                    kurbo::Vec2::new(0.02 * run.font_size() as f64, 0.0)
                                } else {
                                    kurbo::Vec2::ZERO
                                },
                            });
                        }
                        PositionedLayoutItem::InlineBox(ibox)
                            if ibox.kind == parley::InlineBoxKind::CustomOutOfFlow => {}
                        PositionedLayoutItem::InlineBox(ibox)
                            if ibox.kind == parley::InlineBoxKind::OutOfFlow =>
                        {
                            static_points.insert(
                                ibox.id,
                                StaticPoint {
                                    x: ibox.x as f64,
                                    line_start: (m.inline_min_coord + m.offset) as f64,
                                    top: m.block_min_coord as f64,
                                    bottom: (m.block_min_coord + m.line_height) as f64,
                                },
                            );
                        }
                        PositionedLayoutItem::InlineBox(ibox) => {
                            inline_boxes.push(PositionedInlineBox {
                                id: ibox.id,
                                rect: Rect {
                                    x: ibox.x as f64,
                                    y: ibox.y as f64,
                                    width: ibox.width as f64,
                                    height: ibox.height as f64,
                                },
                            });
                        }
                    }
                }
                LineBox {
                    baseline: m.baseline as f64,
                    rect: Rect {
                        x: (m.inline_min_coord + m.offset) as f64,
                        y: m.block_min_coord as f64,
                        width: (m.advance - m.hanging_advance) as f64,
                        height: m.line_height as f64,
                    },
                    text_runs: runs,
                    inline_boxes,
                }
            })
            .collect();
        // A final forced break (`<br>` or a preserved newline) ends the last
        // line; it does not open an empty line box after it.
        if text.ends_with('\n')
            && lines.len() > 1
            && lines
                .last()
                .is_some_and(|l| l.text_runs.is_empty() && l.inline_boxes.is_empty())
        {
            // Clearance after the break still counts, the empty line does not.
            let empty = lines.pop();
            height = empty.map_or(height, |l| height.min(l.rect.y));
        }
        if area.is_none() {
            height = lines.iter().map(|l| l.rect.height).sum();
        }
        InlineLayout {
            lines,
            height,
            placed,
            static_points,
        }
    });
    SHAPING_NANOS.with(|n| n.set(n.get() + start.elapsed().as_nanos()));
    result
}
