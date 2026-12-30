//! Layout boxes and their geometry.
use crate::*;
use wega_dom::NodeKey;

pub fn rect_contains(r: &Rect, p: Point) -> bool {
    p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxType {
    Block,
    Inline,
    InlineBlock,
    Flex,
    Grid,
    Table,
    TableRow,
    TableCell,
    /// A `table-column` or `table-column-group` box: it only sizes and paints cells.
    TableColumn,
    AnonymousBlock,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormControlKind {
    TextInput {
        is_password: bool,
        is_textarea: bool,
    },
    Checkbox,
    Radio,
    Button,
    Select,
}

#[derive(Debug, Clone, Default)]
pub struct FormState {
    pub kind: Option<FormControlKind>,
    pub checked: bool,
    pub disabled: bool,
    pub is_focused: bool,
    pub caret_rect: Option<Rect>,
    pub selection_rects: Vec<Rect>,
    /// The longest option labels of a `<select>`, which is as wide as the widest of them.
    pub option_labels: Vec<String>,
}

// ---------------------------------------------------------------------------
// BOX TREE REPRESENTATION
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LayoutBox {
    pub node: Option<NodeKey>,
    pub box_type: BoxType,
    pub style: SharedStyle,
    pub border_box: Rect,
    pub padding: Insets,
    pub border: Insets,
    pub margin: Insets,
    pub children: Vec<LayoutBox>,
    pub lines: Vec<LineBox>,
    pub text_content: Option<String>,
    pub fragments: Vec<Rect>,
    pub image: Option<peniko::ImageData>,
    pub svg: Option<SvgGraphic>,
    /// The size of a `canvas`, from its attributes.
    pub bitmap: Option<(f32, f32)>,
    pub background_image: Option<peniko::ImageData>,
    pub background_svg: Option<SvgGraphic>,
    /// On the document box: the `overflow` of the viewport.
    pub viewport_overflow: (Overflow, Overflow),
    pub is_root: bool,
    /// The `body` element child of the root element (overflow propagation).
    pub is_body: bool,
    pub flow_margin_top: f64,
    /// The bottom margin in normal flow, collapsed with those of its last children.
    pub flow_margin_bottom: f64,
    /// An empty block, whose top and bottom margins collapse with each other.
    pub collapses_through: bool,
    /// Of an out-of-flow box: where normal flow would have put it.
    pub static_position: StaticPosition,
    pub table_col_span: usize,
    pub table_row_span: usize,
    pub scroll_offset: Point,
    pub scroll_width: f64,
    pub scroll_height: f64,
    pub form_state: Option<FormState>,
    /// An inline-level flex, grid or table container (`inline-flex` etc.):
    /// laid out by its inner formatting context, placed as an atomic inline.
    pub inline_level: bool,
    /// What a table, row, row group or column paints besides its own box.
    pub table: Option<Box<TableBox>>,
    /// Earlier measurements and layouts in this flush.
    pub cache: LayoutCache,
}

/// A static position (CSS Positioned Layout 3 §4.1): the point `(x, y)`, measured from the
/// parent's content box, that the start (0), center (0.5) or end (1) of the margin box is at
/// on each axis.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StaticPosition {
    pub x: f64,
    pub y: f64,
    pub end: (f64, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PositionedInlineBox {
    pub id: u64,
    pub rect: Rect,
}

#[derive(Debug, Clone)]
pub struct LineBox {
    pub rect: Rect,
    /// Baseline measured from the owning content box's top.
    pub baseline: f64,
    pub text_runs: Vec<GlyphRun>,
    pub inline_boxes: Vec<PositionedInlineBox>,
}

impl LayoutBox {
    pub fn replaced_size(&self) -> Option<(f64, f64)> {
        self.image
            .as_ref()
            .map(|i| (i.width as f64, i.height as f64))
            .or_else(|| {
                self.svg
                    .as_ref()
                    .map(|t| (t.tree.size().width() as f64, t.tree.size().height() as f64))
            })
            .or_else(|| self.bitmap.map(|(w, h)| (f64::from(w), f64::from(h))))
    }
    pub fn new(node: Option<NodeKey>, box_type: BoxType, style: impl Into<SharedStyle>) -> Self {
        Self {
            node,
            box_type,
            style: style.into(),
            border_box: Rect::default(),
            padding: Insets::default(),
            border: Insets::default(),
            margin: Insets::default(),
            children: Vec::new(),
            lines: Vec::new(),
            text_content: None,
            fragments: Vec::new(),
            image: None,
            svg: None,
            bitmap: None,
            background_image: None,
            background_svg: None,
            viewport_overflow: Default::default(),
            is_root: false,
            is_body: false,
            flow_margin_top: 0.0,
            flow_margin_bottom: 0.0,
            collapses_through: false,
            static_position: StaticPosition::default(),
            table_col_span: 1,
            table_row_span: 1,
            table: None,
            scroll_offset: Point::default(),
            scroll_width: 0.0,
            scroll_height: 0.0,
            form_state: None,
            inline_level: false,
            cache: LayoutCache::default(),
        }
    }
    /// Used corner radius; percentages resolve against the border box.
    /// Used corner radii (top-left, top-right, bottom-right, bottom-left) in px.
    ///
    /// Percentages resolve against the shorter side (radii are circular). When adjacent
    /// radii exceed a side, all are scaled down by the same factor (CSS Backgrounds 3
    /// §5.5).
    pub fn radii(&self) -> [f64; 4] {
        let (w, h) = (
            self.border_box.width.max(0.0),
            self.border_box.height.max(0.0),
        );
        let short = w.min(h);
        let r = self
            .style
            .border_radii
            .map(|(px, pct)| (px + pct / 100.0 * short).max(0.0));
        let fit = |side: f64, a: f64, b: f64| if a + b > side { side / (a + b) } else { 1.0 };
        let f = fit(w, r[0], r[1])
            .min(fit(w, r[3], r[2]))
            .min(fit(h, r[0], r[3]))
            .min(fit(h, r[1], r[2]));
        r.map(|v| v * f)
    }
    /// A float taken out of normal flow (absolute positioning wins over float).
    pub fn is_floating(&self) -> bool {
        self.style.float != Float::None
            && !matches!(self.style.position, Position::Absolute | Position::Fixed)
            && !self.is_root
            && self.box_type != BoxType::Text
    }
    /// The id of this box in line boxes. An anonymous inline table has no node: it is named
    /// after the first node inside it, with both pseudo-element bits set.
    pub fn inline_id(&self) -> u64 {
        fn first(b: &LayoutBox) -> Option<NodeKey> {
            b.node.or_else(|| b.children.iter().find_map(first))
        }
        match self.node {
            Some(key) => key.as_u64(),
            None => first(self).map_or(0, |key| key.as_u64() | 3 << 62),
        }
    }
    /// The box the background and borders are painted on: a table's own box is around its
    /// captions too, but only the grid is decorated (CSS 2.1 §17.4).
    pub fn decoration_box(&self) -> Rect {
        self.table
            .as_ref()
            .and_then(|t| t.grid)
            .unwrap_or(self.border_box)
    }
    pub fn is_caption(&self) -> bool {
        self.style.display == Display::TableCaption && !self.is_out_of_flow() && !self.is_floating()
    }
    /// Atomic inline-level boxes participate in their parent's line boxes.
    pub fn is_atomic_inline(&self) -> bool {
        self.box_type == BoxType::InlineBlock || self.inline_level
    }
    /// Absolutely positioned and fixed boxes take no part in their siblings' flow.
    pub fn is_out_of_flow(&self) -> bool {
        self.box_type != BoxType::Text
            && matches!(self.style.position, Position::Absolute | Position::Fixed)
    }
    /// Whether the box's contents form their own block formatting context (CSS 2.1 §9.4.1).
    pub fn establishes_bfc(&self) -> bool {
        let clips = |o: Overflow| !matches!(o, Overflow::Visible | Overflow::Clip);
        !matches!(self.box_type, BoxType::Block | BoxType::AnonymousBlock)
            || self.is_root
            || self.is_floating()
            || self.is_out_of_flow()
            || clips(self.style.overflow_x)
            || clips(self.style.overflow_y)
            || matches!(
                self.style.display,
                Display::FlowRoot | Display::TableCaption
            )
            || self.form_state.is_some()
            || self.replaced_size().is_some()
    }
    /// An in-flow block-level box.
    pub fn is_block_level(&self) -> bool {
        !self.inline_level
            && !self.is_out_of_flow()
            && !self.is_floating()
            && matches!(
                self.box_type,
                BoxType::Block
                    | BoxType::Flex
                    | BoxType::Grid
                    | BoxType::Table
                    | BoxType::TableRow
                    | BoxType::AnonymousBlock
            )
    }

    pub fn content_box(&self) -> Rect {
        Rect {
            x: self.border_box.x + self.border.left + self.padding.left,
            y: self.border_box.y + self.border.top + self.padding.top,
            width: (self.border_box.width
                - self.border.left
                - self.border.right
                - self.padding.left
                - self.padding.right)
                .max(0.0),
            height: (self.border_box.height
                - self.border.top
                - self.border.bottom
                - self.padding.top
                - self.padding.bottom)
                .max(0.0),
        }
    }

    pub fn padding_box(&self) -> Rect {
        Rect {
            x: self.border_box.x + self.border.left,
            y: self.border_box.y + self.border.top,
            width: (self.border_box.width - self.border.left - self.border.right).max(0.0),
            height: (self.border_box.height - self.border.top - self.border.bottom).max(0.0),
        }
    }

    pub fn box_model(&self) -> BoxModel {
        BoxModel {
            border_box: self.border_box,
            border: self.border,
            padding: self.padding,
            margin: self.margin,
        }
    }

    pub fn client_box(&self) -> ClientBox {
        if self.style.display == Display::Inline {
            return ClientBox::default();
        }
        let p = self.padding_box();
        ClientBox {
            left: self.border.left,
            top: self.border.top,
            width: p.width,
            height: p.height,
        }
    }

    pub fn content_box_metrics(&self) -> ContentBox {
        let c = self.content_box();
        ContentBox {
            size: Size {
                width: c.width,
                height: c.height,
            },
            padding_left: self.padding.left,
            padding_top: self.padding.top,
        }
    }
}

// ---------------------------------------------------------------------------
// BOX TREE GENERATOR
// ---------------------------------------------------------------------------

/// Bounded native recursion on the 8 MiB engine thread. The larger legacy
/// layout limit is not safe for native debug frames (252-depth probe timed out).
pub const MAX_NATIVE_LAYOUT_DEPTH: usize = 128;

/// A shaped run of glyphs in one font, positioned in layout coordinates.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    pub node: Option<NodeKey>,
    /// As high as the line.
    pub rect: Rect,
    /// The top below that of `rect`, and the height, of the text's own font (its content area).
    pub content_area: (f64, f64),
    pub font: parley::FontData,
    pub font_size: f32,
    pub coords: Vec<i16>,
    pub glyphs: Vec<anyrender::Glyph>,
    pub color: Color,
    pub hit: bool,
    pub skew: Option<kurbo::Affine>,
    pub embolden: kurbo::Vec2,
}
