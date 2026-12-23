//! Shadows, filters and the text mask of `background-clip: text`.
//!
//! Reference (concepts, not code): `blitz-paint` (`render/box_shadow.rs`, `filters.rs`).
use crate::*;
use anyrender::filters::{Filter, FilterEffect};
use std::{collections::HashSet, sync::Arc};

/// A layer clip that leaves the size of the layer to the canvas.
pub(crate) const UNBOUNDED: kurbo::Rect = kurbo::Rect::new(-1e9, -1e9, 1e9, 1e9);

/// The corners of the padding box: each outer radius less its adjacent borders.
pub(crate) fn padding_radii(b: &LayoutBox, s: f64) -> kurbo::RoundedRectRadii {
    let [tl, tr, br, bl] = b.radii();
    let (t, r, bo, l) = (b.border.top, b.border.right, b.border.bottom, b.border.left);
    kurbo::RoundedRectRadii::new(
        (tl - l.max(t)).max(0.0) * s,
        (tr - r.max(t)).max(0.0) * s,
        (br - r.max(bo)).max(0.0) * s,
        (bl - l.max(bo)).max(0.0) * s,
    )
}

/// `rect` grown by `by` on every side; a negative `by` shrinks it, at most to nothing.
fn grown(rect: Rect, by: f64) -> Rect {
    let (dx, dy) = (by.max(-rect.width / 2.0), by.max(-rect.height / 2.0));
    Rect {
        x: rect.x - dx,
        y: rect.y - dy,
        width: rect.width + 2.0 * dx,
        height: rect.height + 2.0 * dy,
    }
}

/// CSS Backgrounds 3 §6.1.1: a shadow's corners follow its spread, and a sharp corner stays
/// sharp; radii smaller than the spread grow by less, so that there is no jump at 0.
fn spread_radii(r: kurbo::RoundedRectRadii, spread: f64) -> kurbo::RoundedRectRadii {
    if spread <= 0.0 {
        return shrink(r, -spread);
    }
    let f = |r: f64| {
        let ratio = (r / spread).min(1.0);
        r + spread * (1.0 + (ratio - 1.0).powi(3))
    };
    kurbo::RoundedRectRadii::new(
        f(r.top_left),
        f(r.top_right),
        f(r.bottom_right),
        f(r.bottom_left),
    )
}

/// Shadows outside the border box `rect`. The first layer is on top, so it is painted last.
pub(crate) fn outer_shadows(b: &LayoutBox, rect: Rect, list: &mut DisplayList, s: f64) {
    let radius = radii(b, s);
    for shadow in b.style.box_shadow.iter().rev().filter(|l| !l.inset) {
        let spread = shadow.spread * s;
        let shape = grown(rect, spread);
        if shape.width <= 0.0 || shape.height <= 0.0 {
            continue;
        }
        list.items.push(DisplayItem::BoxShadow {
            rect: shape,
            offset_x: shadow.offset_x * s,
            offset_y: shadow.offset_y * s,
            blur_radius: shadow.blur_radius * s,
            color: shadow.color.unwrap_or(b.style.color),
            border_radius: spread_radii(radius, spread),
            clip_out: rect,
            clip_out_radius: radius,
        });
    }
}

/// Shadows inside the padding box of the border box `rect`, over the background.
pub(crate) fn inset_shadows(b: &LayoutBox, rect: Rect, list: &mut DisplayList, s: f64) {
    if !b.style.box_shadow.iter().any(|l| l.inset) {
        return;
    }
    let padding = Rect {
        x: rect.x + b.border.left * s,
        y: rect.y + b.border.top * s,
        width: (rect.width - (b.border.left + b.border.right) * s).max(0.0),
        height: (rect.height - (b.border.top + b.border.bottom) * s).max(0.0),
    };
    let radius = padding_radii(b, s);
    for shadow in b.style.box_shadow.iter().rev().filter(|l| l.inset) {
        let spread = shadow.spread * s;
        let mut hole = grown(padding, -spread);
        hole.x += shadow.offset_x * s;
        hole.y += shadow.offset_y * s;
        list.items.push(DisplayItem::InsetShadow {
            rect: padding,
            border_radius: radius,
            hole,
            hole_radius: spread_radii(radius, -spread),
            blur_radius: shadow.blur_radius * s,
            color: shadow.color.unwrap_or(b.style.color),
        });
    }
}

type Rounded = (kurbo::Rect, kurbo::RoundedRectRadii);

/// Paint everything around `hole`, blurred, clipped to `padding`.
pub(crate) fn inset_shadow(
    scene: &mut anyrender::Scene,
    transform: Affine,
    padding: Rounded,
    hole: Rounded,
    blur_radius: f64,
    color: peniko::Color,
) {
    // The frame reaches far enough that its outer edge does not blur into the padding box.
    let frame = padding
        .0
        .union(hole.0)
        .inflate(blur_radius * 2.0 + 1.0, blur_radius * 2.0 + 1.0);
    let mut path = frame.to_path(0.1);
    if hole.0.width() > 0.0 && hole.0.height() > 0.0 {
        path.extend(kurbo::RoundedRect::from_rect(hole.0, hole.1).to_path(0.1));
    }
    scene.push_clip_layer(
        peniko::Fill::NonZero,
        transform,
        &kurbo::RoundedRect::from_rect(padding.0, padding.1),
    );
    if blur_radius > 0.0 {
        // CSS blur radius is twice the Gaussian standard deviation.
        let blur = FilterEffect::blur((blur_radius / 2.0) as f32);
        scene.push_layer(
            peniko::Fill::NonZero,
            peniko::Mix::Normal,
            1.0,
            transform,
            &UNBOUNDED,
            Some(Arc::new(Filter::single(blur))),
            None,
        );
    }
    scene.fill(peniko::Fill::EvenOdd, transform, color, None, &path);
    if blur_radius > 0.0 {
        scene.pop_layer();
    }
    scene.pop_layer();
}

/// The `filter` of `b` as one layer effect.
pub(crate) fn layer_filter(b: &LayoutBox, s: f64) -> Option<Arc<Filter>> {
    if b.style.filter.is_empty() {
        return None;
    }
    let effects = b.style.filter.iter().map(|f| match *f {
        FilterFunction::Blur(v) => FilterEffect::blur((v * s) as f32),
        FilterFunction::Brightness(v) => FilterEffect::brightness(v),
        FilterFunction::Contrast(v) => FilterEffect::contrast(v),
        FilterFunction::Grayscale(v) => FilterEffect::grayscale(v),
        FilterFunction::HueRotate(v) => FilterEffect::hue_rotate(v),
        FilterFunction::Invert(v) => FilterEffect::invert(v),
        FilterFunction::Opacity(v) => FilterEffect::opacity(v),
        FilterFunction::Saturate(v) => FilterEffect::saturate(v),
        FilterFunction::Sepia(v) => FilterEffect::sepia(v),
        FilterFunction::DropShadow {
            offset_x,
            offset_y,
            blur,
            color: shadow,
        } => FilterEffect::drop_shadow(
            (offset_x * s) as f32,
            (offset_y * s) as f32,
            (blur * s) as f32,
            color(shadow.unwrap_or(b.style.color)),
        ),
    });
    Some(Arc::new(Filter::linear_list(effects)))
}

/// Keep the background of `b` painted so far only where the text of `b` and its descendants
/// is. The text's own color does not matter, but hidden text does not count.
pub(crate) fn text_mask(
    b: &LayoutBox,
    owner: Option<&LayoutBox>,
    rect: Rect,
    list: &mut DisplayList,
    s: f64,
) {
    list.items.push(DisplayItem::PushMask { rect });
    if b.box_type == BoxType::Inline
        && let Some(owner) = owner
    {
        let mut nodes = HashSet::new();
        inline_text(b, &mut nodes);
        glyphs(owner, &nodes, list, s);
    }
    block_text(b, list, s);
    list.items.push(DisplayItem::PopLayer);
}

/// The nodes that own the visible text in the lines that hold `b` itself: a run belongs to its
/// innermost inline element, or to the text node if there is none.
fn inline_text(b: &LayoutBox, nodes: &mut HashSet<NodeKey>) {
    if b.style.visible {
        nodes.extend(b.node);
    }
    for child in &b.children {
        if matches!(child.box_type, BoxType::Inline | BoxType::Text) {
            inline_text(child, nodes);
        }
    }
}

/// The text in the lines of `b` and of the blocks inside it.
fn block_text(b: &LayoutBox, list: &mut DisplayList, s: f64) {
    if !b.lines.is_empty() {
        let mut nodes = HashSet::new();
        inline_text(b, &mut nodes);
        glyphs(b, &nodes, list, s);
    }
    for child in &b.children {
        block_text(child, list, s);
    }
}

fn glyphs(owner: &LayoutBox, nodes: &HashSet<NodeKey>, list: &mut DisplayList, s: f64) {
    let c = owner.content_box();
    let runs = owner.lines.iter().flat_map(|l| &l.text_runs);
    for run in runs.filter(|r| r.node.is_some_and(|n| nodes.contains(&n))) {
        let mut run = run.clone();
        run.color = Color::BLACK;
        list.items.push(DisplayItem::Text {
            run,
            transform: Affine::translate((c.x * s, c.y * s)) * Affine::scale(s),
        });
    }
}
