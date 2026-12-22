//! Specified layout values as the CSSOM serializes them: `display` and other box values,
//! alignment, grid lines and templates, positions and transforms.
//!
//! Ported from Stylo `values/specified/*` and `values/generics/*` (MPL-2.0); each module
//! names its sources. Re-exported by `wega-css-specified`.
#![forbid(unsafe_code)]

mod align;
mod box_values;
mod grid;
mod grid_areas;
mod grid_template;
mod position;
mod transform;

pub use align::{Axis, Grammar, alignment};
pub use box_values::{
    aspect_ratio, corner_shape, display, flex_wrap, line_clamp, overflow_clip_margin,
};
pub use grid::{grid_auto_flow, grid_line};
pub use grid_areas::{AreaRows, grid_template_areas};
pub use grid_template::{
    GridFail, TrackList, TrackValue, grid_template, implicit_tracks, line_names, names_css,
    track_list, track_size,
};
pub use position::{NotPorted, position, position_xy, serialize_position};
pub use transform::{
    legacy_perspective, legacy_transform, rotate, scale, transform, transform_origin, translate,
};

use wega_css_calc::{CalcKind, length_percentage, math_function};
use wega_css_syntax::{
    MATH_FUNCTIONS, Specified, components, custom_ident, idents, idents_raw, single_token,
};
