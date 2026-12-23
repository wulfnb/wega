//! The floats of one block formatting context (CSS 2.1 §9.5).
//!
//! Every block in the context shares one [`Floats`]. Rectangles are margin boxes in the
//! coordinates of the layout pass, before relative positioning, so a float in one block
//! shortens the lines of the blocks after it.
use crate::*;
use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct Floats(RefCell<Vec<(Rect, bool)>>);

impl Floats {
    pub fn len(&self) -> usize {
        self.0.borrow().len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
    /// Forget the floats placed after the first `len`.
    pub fn truncate(&self, len: usize) {
        self.0.borrow_mut().truncate(len);
    }
    /// The left and right edges left free by the floats between `top` and `bottom`, within
    /// the horizontal extent of `area`.
    pub fn edges(&self, area: Rect, top: f64, bottom: f64) -> (f64, f64) {
        let (mut left, mut right) = (area.x, area.right());
        for (float, is_left) in self.0.borrow().iter() {
            if float.y < bottom && float.bottom() > top {
                if *is_left {
                    left = left.max(float.right());
                } else {
                    right = right.min(float.x);
                }
            }
        }
        (left, right)
    }
    /// The nearest bottom edge of a float below `top`, where more space may open up.
    pub fn next_bottom(&self, top: f64) -> Option<f64> {
        let floats = self.0.borrow();
        let below = floats.iter().map(|(f, _)| f.bottom()).filter(|b| *b > top);
        below.min_by(f64::total_cmp)
    }
    /// The bottom of the floats on the sides `clear` names: (left, right).
    pub fn clearance(&self, clear: (bool, bool)) -> f64 {
        self.0
            .borrow()
            .iter()
            .filter(|(_, is_left)| if *is_left { clear.0 } else { clear.1 })
            .map(|(f, _)| f.bottom())
            .fold(f64::NEG_INFINITY, f64::max)
    }
    /// The lowest bottom edge of all floats.
    pub fn bottom(&self) -> Option<f64> {
        (!self.is_empty()).then(|| self.clearance((true, true)))
    }
    /// Place a float with the margin box size `size` as high as possible, but not above `top`,
    /// an earlier float or its clearance, and as far to its side as possible (§9.5.1).
    pub fn place(
        &self,
        area: Rect,
        top: f64,
        size: Size,
        is_left: bool,
        clear: (bool, bool),
    ) -> Point {
        let earlier = self.0.borrow().iter().map(|(f, _)| f.y).fold(top, f64::max);
        let mut y = earlier.max(self.clearance(clear));
        let x = loop {
            let (left, right) = self.edges(area, y, y + size.height.max(0.01));
            let free = left <= area.x && right >= area.right();
            let next = self.next_bottom(y);
            if right - left + 0.01 >= size.width || free || next.is_none() {
                break if is_left { left } else { right - size.width };
            }
            y = next.unwrap_or(y);
        };
        self.0.borrow_mut().push((
            Rect {
                x,
                y,
                width: size.width,
                height: size.height,
            },
            is_left,
        ));
        Point { x, y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 10.0,
        y: 0.0,
        width: 100.0,
        height: 0.0,
    };
    fn place(floats: &Floats, top: f64, width: f64, height: f64, left: bool) -> (f64, f64) {
        let p = floats.place(AREA, top, Size { width, height }, left, (false, false));
        (p.x, p.y)
    }

    #[test]
    fn floats_stack_beside_each_other_and_drop_when_full() {
        let floats = Floats::default();
        assert_eq!(place(&floats, 0.0, 40.0, 30.0, true), (10.0, 0.0));
        assert_eq!(place(&floats, 0.0, 40.0, 10.0, true), (50.0, 0.0));
        assert_eq!(place(&floats, 0.0, 30.0, 5.0, false), (80.0, 10.0));
        // Not above the previous float, although there is room.
        assert_eq!(place(&floats, 0.0, 5.0, 5.0, true), (50.0, 10.0));
        assert_eq!(floats.edges(AREA, 20.0, 25.0), (50.0, 110.0));
        assert_eq!(floats.next_bottom(10.0), Some(15.0));
        assert_eq!(floats.clearance((false, true)), 15.0);
        assert_eq!(floats.bottom(), Some(30.0));
    }

    #[test]
    fn a_float_wider_than_its_block_overflows_below_the_others() {
        let floats = Floats::default();
        place(&floats, 0.0, 40.0, 30.0, true);
        assert_eq!(place(&floats, 0.0, 150.0, 5.0, true), (10.0, 30.0));
    }
}
