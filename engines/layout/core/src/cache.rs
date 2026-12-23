//! What a box remembers of its earlier measurements and layouts within one flush.
//!
//! Flex, grid and table containers lay their items out more than once: to measure them, and
//! again at their final size. Nested containers would repeat that at every level, so the cost
//! would grow exponentially with the depth. The box tree is built anew for each flush, so
//! nothing here outlives a style change.
//!
//! Reference (concepts, not code): Taffy `tree/cache.rs`, Servo `layout/layout_box_base.rs`.
use crate::*;
use std::cell::Cell;

/// Kept small: boxes move over the stack while trees are built, one frame per level.
#[derive(Debug, Clone, Default)]
pub struct LayoutCache {
    /// The max-content and min-content width of the contents.
    widths: Cell<[Option<f64>; 2]>,
    /// The size of the box when a flex container first measured it.
    pub measured: Option<Box<Measured>>,
    /// The layout the contents have now.
    pub layout: Option<Box<Measured>>,
    /// Percentage heights in the contents are hidden (see [`with_indefinite_contents`]).
    pub indefinite: bool,
}

/// Everything outside a box that its layout depends on, except its position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutInputs {
    pub containing: Size,
    pub viewport: Size,
    /// The border box size that the container decided.
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// `height`, `min-height` and `max-height`, which containers replace temporarily.
    pub heights: [Length; 3],
    pub indefinite: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Measured {
    pub inputs: LayoutInputs,
    /// The border box, relative to the containing block.
    pub border_box: Rect,
    pub padding: Insets,
    pub border: Insets,
    pub margin: Insets,
    /// The height the contents give the border box.
    pub natural_height: Option<f64>,
    /// How far the contents were moved down inside the box afterwards.
    pub shift: f64,
}

impl LayoutCache {
    /// The remembered content width, or that of `measure`.
    pub fn content_width(&self, min: bool, measure: impl FnOnce() -> f64) -> f64 {
        let slot = usize::from(min);
        if let Some(width) = self.widths.get()[slot] {
            return width;
        }
        let width = measure();
        let mut widths = self.widths.get();
        widths[slot] = Some(width);
        self.widths.set(widths);
        width
    }
}
