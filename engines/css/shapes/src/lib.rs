//! CSS shape values as the CSSOM serializes them: `clip-path`, `offset-path` and `d`, with
//! every `<basic-shape>` (`inset()`, `xywh()`, `rect()`, `circle()`, `ellipse()`,
//! `polygon()`, `path()`, `shape()`), `ray()` and SVG path data.
//!
//! Ported from the vendored Stylo 0.22.0 (MPL-2.0): `values/specified/basic_shape.rs`,
//! `values/generics/basic_shape.rs`, `values/specified/svg_path.rs`,
//! `values/specified/motion.rs`, `values/generics/motion.rs` and `values/specified/svg.rs`,
//! following the Servo build's preferences plus those Wega enables (`shape()` on;
//! `ellipse()` corner radii and `url()` offset paths off). Each module names its sources.
//!
//! Each parser returns [`Specified`]: the serialized value, invalid, or
//! [`Specified::Unported`] when the value holds a part not ported here (math functions this
//! port leaves to Stylo, substitution functions, unknown units), so the caller falls back.
#![forbid(unsafe_code)]

mod gradient;
mod parse;
mod position;
mod properties;
mod shape_function;
mod shapes;
mod svg_path;
mod webkit_gradient;

pub use gradient::gradient;
pub use properties::{clip_path, d, offset_path};
pub use wega_css_specified::Specified;

#[cfg(test)]
mod tests;
