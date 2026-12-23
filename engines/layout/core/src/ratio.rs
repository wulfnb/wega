//! Preferred aspect ratios (CSS Sizing 4 §5): turning a size on one axis into one on the other.
//!
//! Reference (concepts, not code): Chromium `layout/length_utils.cc` and Taffy
//! `Size::maybe_apply_aspect_ratio`. A table keeps no ratio yet: it is as high as its rows.
use crate::*;

/// The aspect ratio a box keeps, in terms of its content box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreferredRatio {
    /// Width per height.
    ratio: f64,
    /// The padding and borders inside the box the ratio applies to.
    frame: Size,
}

impl PreferredRatio {
    pub fn width(&self, height: f64) -> f64 {
        ((height + self.frame.height) * self.ratio - self.frame.width).max(0.0)
    }
    pub fn height(&self, width: f64) -> f64 {
        ((width + self.frame.width) / self.ratio - self.frame.height).max(0.0)
    }
}

impl LayoutBox {
    /// What the padding and borders take up, in a containing block of this `width`.
    pub fn frame_size(&self, width: f64) -> Size {
        let s = &self.style;
        let padding = resolve_insets(&s.padding, width, s.font_size, s.root_font_size);
        Size {
            width: padding.left + padding.right + s.borders.left.width + s.borders.right.width,
            height: padding.top + padding.bottom + s.borders.top.width + s.borders.bottom.width,
        }
    }

    /// The preferred aspect ratio of this box, whose padding and borders take up `frame`.
    pub fn preferred_ratio(&self, frame: Size) -> Option<PreferredRatio> {
        if !matches!(
            self.box_type,
            BoxType::Block | BoxType::InlineBlock | BoxType::Flex | BoxType::Grid
        ) && self.replaced_size().is_none()
        {
            return None;
        }
        let own = self.style.aspect_ratio;
        let natural = || {
            let (width, height) = self.replaced_size()?;
            (width > 0.0 && height > 0.0).then_some(width / height)
        };
        let of_content = |ratio| PreferredRatio {
            ratio,
            frame: Size::default(),
        };
        match own.and_then(|r| Some((r.quotient()?, r.auto))) {
            Some((ratio, true)) => Some(of_content(natural().unwrap_or(ratio))),
            Some((ratio, false)) if self.style.box_sizing == BoxSizing::BorderBox => {
                Some(PreferredRatio { ratio, frame })
            }
            Some((ratio, false)) => Some(of_content(ratio)),
            None => natural().map(of_content),
        }
    }

    pub fn has_preferred_ratio(&self) -> bool {
        (self.style.aspect_ratio.is_some() || self.replaced_size().is_some())
            && self.preferred_ratio(Size::default()).is_some()
    }

    /// Whether contents that do not fit make this box larger than its ratio does, on the axis
    /// with this `min` size and `overflow` (§5.1.1).
    pub fn grows_with_contents(&self, min: Length, overflow: Overflow) -> bool {
        min == Length::Auto
            && matches!(overflow, Overflow::Visible | Overflow::Clip)
            && self.replaced_size().is_none()
    }

    /// Whether the automatic height is the distance between `top` and `bottom`: neither for
    /// replaced boxes nor when the ratio gives a height for a width that is already known.
    pub fn height_from_insets(&self) -> bool {
        let s = &self.style;
        let auto = |l: Length| l == Length::Auto;
        self.is_out_of_flow()
            && auto(s.height)
            && !auto(s.top)
            && !auto(s.bottom)
            && self.replaced_size().is_none()
            && !(self.has_preferred_ratio()
                && (!auto(s.width) || (!auto(s.left) && !auto(s.right))))
    }
}
