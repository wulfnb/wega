//! Specified values as the CSSOM serializes them: validation plus Stylo's specified-value
//! serialization (`stylo/values/specified/*`, MPL-2.0), one module per property family.
//! Lengths, numbers and math functions live in `wega-css-calc`, colors in `wega-css-color`
//! and layout values in `wega-css-layout-values`; all are re-exported here.
//!
//! Each parser returns [`Specified`]: a serialized value, invalid, or not ported yet (so a
//! caller can fall back to another engine for the grammar parts not covered here).
#![forbid(unsafe_code)]

mod anchor;
mod background;
mod border_image;
mod content;
mod easing;
mod effects;
mod flags;
mod font;
mod names;
mod svg;
mod text;
mod timeline;
mod ui;

pub use anchor::{position_area, position_try_fallbacks};
pub use background::{
    background_clip, background_repeat, background_size, image, image_set, position_component,
};
pub use border_image::{
    border_image_outset, border_image_repeat, border_image_slice, border_image_width,
};
pub use content::{content, counters, list_style_type, quotes};
pub use easing::timing_function;
pub use effects::{clip, filters, shadows};
pub use flags::{
    CONTAIN, CONTAINER_TYPE, FONT_VARIANT_EAST_ASIAN, FONT_VARIANT_LIGATURES, FONT_VARIANT_NUMERIC,
    Flags, TEXT_DECORATION_LINE, TEXT_TRANSFORM, TEXT_UNDERLINE_POSITION, TOUCH_ACTION, flags,
};
pub use font::{
    font_family, font_language_override, font_settings, font_size, font_size_adjust, font_style,
    font_variant_alternates, font_weight, font_width, line_height, math_depth,
};
pub use names::{
    animation_name, container_name, view_transition_class, view_transition_name, will_change,
};
pub use svg::{dash_array, svg_length, svg_paint};
pub use text::{text_align, text_decoration_inset, text_overflow};
pub use timeline::{animation_range, animation_timeline};
pub use ui::cursor;
pub use wega_css_calc::{
    Anchors, CalcKind, anchor_function, anchor_size_function, animation_iteration_count,
    border_spacing, column_count, corner_radius, length_or_number, length_percentage,
    length_percentage_with_anchors, math_function, number, opacity, svg_opacity, time,
};
pub use wega_css_color::{caret_color, color, color_scheme, interpolation_method, scrollbar_color};
pub use wega_css_layout_values::{
    Axis, Grammar, NotPorted, alignment, aspect_ratio, corner_shape, display, flex_wrap,
    grid_auto_flow, grid_line, grid_template, grid_template_areas, implicit_tracks,
    legacy_perspective, legacy_transform, line_clamp, overflow_clip_margin, position, position_xy,
    rotate, scale, serialize_position, transform, transform_origin, translate,
};
pub use wega_css_syntax::{
    MATH_FUNCTIONS, Specified, components, custom_ident, list, pair, single_token, trim,
};
pub(crate) use wega_css_syntax::{idents, idents_raw};
