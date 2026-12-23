//! The computed style of one element.
use wega_css_values::*;

#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    pub display: Display,
    pub position: Position,
    pub box_sizing: BoxSizing,
    pub aspect_ratio: Option<AspectRatio>,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub width: Length,
    /// `width: min-content` and the like; `width` is `auto` then.
    pub width_of_content: Option<ContentSize>,
    pub height: Length,
    pub min_width: Length,
    pub max_width: Length,
    pub min_height: Length,
    pub max_height: Length,
    pub margin: RectLengths,
    pub padding: RectLengths,
    pub borders: Borders,
    pub border_styles: [BorderStyle; 4],
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
    pub z_index: Option<i32>,
    pub opacity: f32,
    pub visible: bool,
    pub pointer_events: bool,
    pub cursor: String,
    pub content: Content,
    /// Inherited.
    pub quotes: Quotes,
    pub color: Color,
    pub background_color: Color,
    /// The declared `background-color` when it depends on `currentcolor` (such as
    /// `color(from currentcolor ...)`). Its computed value keeps `currentcolor`, so an
    /// element inheriting it re-resolves it against its own `color`.
    pub background_color_current: Option<String>,
    pub background_image: Option<String>,
    pub background_position: (Length, Length),
    pub background_size: BackgroundSize,
    pub background_repeat: (bool, bool),
    pub clip_path: Option<ClipPath>,
    /// Substituted values. Elements that declare none share the map of their parent.
    pub custom_properties: std::sync::Arc<std::collections::BTreeMap<String, String>>,
    pub line_height_factor: Option<f64>,
    pub font_size_adjust: Option<FontSizeAdjust>,
    /// Glyph size over `font-size`; layout sets it from `font_size_adjust`.
    pub font_scale: f64,
    /// `text-wrap-style: balance`.
    pub text_balance: bool,
    /// Extra space after each character and each word, in px.
    pub letter_spacing: f64,
    pub word_spacing: f64,
    /// `line-height: normal`: layout sets `line_height` from the metrics of the font.
    pub line_height_normal: bool,
    pub font_size: f64,
    /// Computed root font metric for rem units; propagated with style context.
    pub root_font_size: f64,
    pub line_height: f64,
    pub text_align: TextAlign,
    pub font_family: String,
    pub font_weight: f32,
    pub font_italic: bool,
    pub white_space: WhiteSpace,
    pub flex_direction: FlexDirection,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub flex_grow: f64,
    pub flex_shrink: f64,
    pub flex_basis: Length,
    pub flex_wrap: bool,
    /// `flex-wrap: wrap-reverse`: lines stack from the cross-end edge.
    pub flex_wrap_reverse: bool,
    /// `flex-wrap: balance`: items are balanced across lines.
    pub flex_balance: bool,
    pub align_content: AlignContent,
    /// Inherited.
    pub writing_mode: WritingMode,
    /// `direction: rtl`. Inherited.
    pub direction_rtl: bool,
    pub row_gap: f64,
    pub column_gap: f64,
    /// Percentage parts of the gaps, as fractions of the content box (resolved at layout).
    pub row_gap_percent: f64,
    pub column_gap_percent: f64,
    pub grid_template_columns: Vec<GridTrack>,
    pub grid_template_rows: Vec<GridTrack>,
    /// `(start, end)`.
    pub grid_column: (GridLine, GridLine),
    pub grid_row: (GridLine, GridLine),
    /// Implicit tracks, repeated; empty is `auto`.
    pub grid_auto_columns: Vec<GridTrack>,
    pub grid_auto_rows: Vec<GridTrack>,
    pub grid_auto_flow: GridAutoFlow,
    /// `None` is `auto`: what the container's `align-items` says.
    pub align_self: Option<AlignItems>,
    pub justify_items: AlignItems,
    pub justify_self: Option<AlignItems>,
    /// The order of a flex or grid item.
    pub order: i32,
    pub grid_template_areas: Vec<Vec<String>>,
    /// `(horizontal, vertical)`.
    pub border_spacing: (f64, f64),
    pub border_collapse: bool,
    /// `caption-side: bottom`.
    pub caption_bottom: bool,
    /// `empty-cells: hide`.
    pub empty_cells_hide: bool,
    /// `table-layout: fixed`.
    pub table_fixed: bool,
    /// `visibility: collapse`, which also hides the box.
    pub visibility_collapse: bool,
    /// Corner radii (top-left, top-right, bottom-right, bottom-left) as `(px, percent)`;
    /// the percentage resolves against the border box. Elliptical radii use their
    /// horizontal value.
    pub border_radii: [(f64, f64); 4],
    pub transform: Option<Transform>,
    /// The individual transforms, applied before `transform` in this order.
    pub translate: Option<Transform>,
    pub rotate: Option<Transform>,
    pub scale: Option<Transform>,
    pub transform_origin: (Length, Length),
    /// The first layer is painted on top.
    pub box_shadow: Vec<BoxShadow>,
    pub filter: Vec<FilterFunction>,
    pub object_fit: ObjectFit,
    pub object_position: (Length, Length),
    pub vertical_align: VerticalAlign,
    pub float: Float,
    /// `mask-image` and its size/position/repeat. Masks are not composited
    /// yet; an image mask is painted as the background instead (icon fonts
    /// drawn with `mask-image` over `background-color` then keep their shape).
    pub mask_image: Option<String>,
    /// Topmost `linear-gradient()` background layer.
    pub background_gradient: Option<LinearGradient>,
    /// `background-clip: text`: the background shows only through the glyphs.
    pub background_clip_text: bool,
    /// `-webkit-text-fill-color`; `None` is `currentcolor`.
    pub text_fill_color: Option<Color>,
    pub mask_size: Option<BackgroundSize>,
    pub mask_position: Option<(Length, Length)>,
    pub mask_repeat: Option<(bool, bool)>,
    /// `clear`: (left, right).
    pub clear: (bool, bool),
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            position: Position::Static,
            box_sizing: BoxSizing::ContentBox,
            aspect_ratio: None,
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            width: Length::Auto,
            width_of_content: None,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            margin: RectLengths::default(),
            padding: RectLengths::default(),
            borders: Borders::default(),
            border_styles: [BorderStyle::None; 4],
            top: Length::Auto,
            right: Length::Auto,
            bottom: Length::Auto,
            left: Length::Auto,
            z_index: None,
            opacity: 1.0,
            visible: true,
            pointer_events: true,
            cursor: "auto".into(),
            content: Content::Normal,
            quotes: Quotes::Auto,
            color: Color::BLACK,
            background_color: Color::TRANSPARENT,
            background_color_current: None,
            background_image: None,
            background_position: (Length::Percent(0.0), Length::Percent(0.0)),
            background_size: BackgroundSize::Auto,
            background_repeat: (true, true),
            clip_path: None,
            custom_properties: Default::default(),
            line_height_factor: Some(1.25),
            font_size_adjust: None,
            font_scale: 1.0,
            text_balance: false,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            line_height_normal: true,
            font_size: 16.0,
            root_font_size: 16.0,
            line_height: 20.0,
            text_align: TextAlign::Left,
            font_family: "sans-serif".into(),
            font_weight: 400.0,
            font_italic: false,
            white_space: WhiteSpace::Normal,
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::Normal,
            align_items: AlignItems::Normal,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Length::Auto,
            flex_wrap: false,
            flex_wrap_reverse: false,
            flex_balance: false,
            align_content: AlignContent::Normal,
            writing_mode: WritingMode::HorizontalTb,
            direction_rtl: false,
            row_gap: 0.0,
            column_gap: 0.0,
            row_gap_percent: 0.0,
            column_gap_percent: 0.0,
            grid_template_columns: Vec::new(),
            grid_template_rows: Vec::new(),
            grid_column: Default::default(),
            grid_row: Default::default(),
            grid_auto_columns: Vec::new(),
            grid_auto_rows: Vec::new(),
            grid_auto_flow: GridAutoFlow::default(),
            align_self: None,
            justify_items: AlignItems::Normal,
            justify_self: None,
            order: 0,
            grid_template_areas: Vec::new(),
            border_spacing: (0.0, 0.0),
            border_collapse: false,
            caption_bottom: false,
            empty_cells_hide: false,
            table_fixed: false,
            visibility_collapse: false,
            border_radii: [(0.0, 0.0); 4],
            transform: None,
            translate: None,
            rotate: None,
            scale: None,
            transform_origin: (Length::Percent(50.0), Length::Percent(50.0)),
            box_shadow: Vec::new(),
            filter: Vec::new(),
            object_fit: ObjectFit::Fill,
            object_position: (Length::Percent(50.0), Length::Percent(50.0)),
            vertical_align: VerticalAlign::Baseline,
            float: Float::None,
            mask_image: None,
            background_gradient: None,
            background_clip_text: false,
            text_fill_color: None,
            mask_size: None,
            mask_position: None,
            mask_repeat: None,
            clear: (false, false),
        }
    }
}

// ---------------------------------------------------------------------------
// SELECTORS & SPECIFICITY
// ---------------------------------------------------------------------------

impl ComputedStyle {
    /// `(row-gap, column-gap)` in px for a content box `width` wide and, when definite,
    /// `height` tall. Percentages of an indefinite height resolve to zero.
    pub fn gaps(&self, width: f64, height: Option<f64>) -> (f64, f64) {
        (
            (self.row_gap + self.row_gap_percent * height.unwrap_or(0.0)).max(0.0),
            (self.column_gap + self.column_gap_percent * width).max(0.0),
        )
    }
}

impl ComputedStyle {
    pub fn has_transform(&self) -> bool {
        self.transforms().next().is_some()
    }

    fn transforms(&self) -> impl Iterator<Item = &Transform> {
        [&self.translate, &self.rotate, &self.scale, &self.transform]
            .into_iter()
            .flatten()
    }

    /// The transform of a border box of `width` by `height`, about its origin.
    pub fn transform_matrix(&self, width: f64, height: f64) -> Option<kurbo::Affine> {
        let font = self.font_size;
        let (x, y) = &self.transform_origin;
        let origin = kurbo::Vec2::new(x.resolve(width, font, 16.0), y.resolve(height, font, 16.0));
        self.has_transform().then(|| {
            kurbo::Affine::translate(origin)
                * self
                    .transforms()
                    .map(|t| t.resolve(width, height, font))
                    .fold(kurbo::Affine::IDENTITY, |all, t| all * t)
                * kurbo::Affine::translate(-origin)
        })
    }

    /// Whether the box contains its absolutely positioned descendants.
    pub fn contains_positioned(&self) -> bool {
        self.position != Position::Static || self.has_transform() || !self.filter.is_empty()
    }

    /// The color glyphs are painted with.
    pub fn text_paint_color(&self) -> Color {
        self.text_fill_color.unwrap_or(self.color)
    }
}
