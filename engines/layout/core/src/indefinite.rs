//! Percentage heights while the height they refer to is not known yet.
//!
//! A flex or grid item without a height of its own gets one when it is stretched or flexed, and
//! its contents can then resolve percentages (CSS Flexbox 1 §9.8, CSS Grid 2 §6.2). Before
//! that, while the item is measured, those percentages behave as `auto`.
use crate::*;

type Heights = [Length; 3];

/// Lay out `c` as if percentage heights of its contents were `auto`, as far as they depend on
/// its own automatic height.
pub fn with_indefinite_contents(c: &mut LayoutBox, layout: impl FnOnce(&mut LayoutBox)) {
    let mut hidden = Vec::new();
    hide_contents(c, &mut hidden);
    layout(c);
    restore_contents(c, &mut hidden.into_iter());
}

/// Like [`with_indefinite_contents`], including the percentage heights of `c` itself.
pub fn with_indefinite_heights(c: &mut LayoutBox, layout: impl FnOnce(&mut LayoutBox)) {
    let own = hide(c);
    with_indefinite_contents(c, layout);
    restore(c, own);
}

fn heights(c: &mut LayoutBox) -> [&mut Length; 3] {
    let s = &mut c.style;
    [&mut s.height, &mut s.min_height, &mut s.max_height]
}

fn hide(c: &mut LayoutBox) -> Heights {
    let instead = [Length::Auto, Length::Px(0.0), Length::Auto];
    let mut index = 0;
    heights(c).map(|l| {
        let old = *l;
        if has_percent(old) {
            *l = instead[index];
        }
        index += 1;
        old
    })
}

fn restore(c: &mut LayoutBox, old: Heights) {
    for (l, old) in heights(c).into_iter().zip(old) {
        *l = old;
    }
}

fn hide_contents(c: &mut LayoutBox, hidden: &mut Vec<Heights>) {
    if c.style.height != Length::Auto {
        return;
    }
    for child in c.children.iter_mut().filter(|c| !c.is_out_of_flow()) {
        hidden.push(hide(child));
        hide_contents(child, hidden);
    }
}

/// Visits the same boxes as [`hide_contents`]: the heights it replaced are still `auto`.
fn restore_contents(c: &mut LayoutBox, hidden: &mut impl Iterator<Item = Heights>) {
    if c.style.height != Length::Auto {
        return;
    }
    for child in c.children.iter_mut().filter(|c| !c.is_out_of_flow()) {
        let old = hidden.next();
        restore_contents(child, hidden);
        if let Some(old) = old {
            restore(child, old);
        }
    }
}
