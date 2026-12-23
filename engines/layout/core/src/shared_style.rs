//! A computed style shared by the style cache and the boxes that use it.
//!
//! Reference (concepts, not code): Stylo `ComputedValues` behind an `Arc`.
use crate::ComputedStyle;
use std::{
    ops::{Deref, DerefMut},
    rc::Rc,
};

/// Reads like a [`ComputedStyle`]. The first write gives its holder a copy of its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedStyle(Rc<ComputedStyle>);

impl Deref for SharedStyle {
    type Target = ComputedStyle;
    fn deref(&self) -> &ComputedStyle {
        &self.0
    }
}
impl DerefMut for SharedStyle {
    fn deref_mut(&mut self) -> &mut ComputedStyle {
        Rc::make_mut(&mut self.0)
    }
}
impl From<ComputedStyle> for SharedStyle {
    fn from(style: ComputedStyle) -> Self {
        Self(Rc::new(style))
    }
}
