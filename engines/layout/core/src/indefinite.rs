//! Percentage heights while the height they refer to is not known yet.
//!
//! A flex or grid item without a height of its own gets one when it is stretched or flexed, and
//! its contents can then resolve percentages (CSS Flexbox 1 §9.8, CSS Grid 2 §6.2). Before
//! that, while the item is measured, those percentages behave as `auto`.
use crate::*;

type Heights = [Length; 3];
/// The heights of a box, and whether its contents were hidden already.
type Hidden = (Heights, bool);

/// Lay out `c` as if percentage heights of its contents were `auto`, as far as they depend on
/// its own automatic height.
pub fn with_indefinite_contents(c: &mut LayoutBox, layout: impl FnOnce(&mut LayoutBox)) {
    let mut hidden = Vec::new();
    let before = c.cache.indefinite;
    hide_contents(c, &mut hidden);
    layout(c);
    restore_contents(c, &mut hidden.into_iter());
    c.cache.indefinite = before;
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

/// Whether percentages of the height of `c` do not depend on its contents or container.
fn knows_height(c: &LayoutBox) -> bool {
    c.style.height != Length::Auto || c.has_preferred_ratio()
}

/// Marks the boxes with hidden percentages below them, and returns whether `c` is one.
fn hide_contents(c: &mut LayoutBox, hidden: &mut Vec<Hidden>) -> bool {
    if knows_height(c) {
        return false;
    }
    let mut any = false;
    for child in c.children.iter_mut().filter(|c| !c.is_out_of_flow()) {
        let old = hide(child);
        hidden.push((old, child.cache.indefinite));
        any |= old.into_iter().any(has_percent);
        any |= hide_contents(child, hidden);
    }
    c.cache.indefinite |= any;
    any
}

/// Visits the same boxes as [`hide_contents`]: the heights it replaced are still `auto`.
fn restore_contents(c: &mut LayoutBox, hidden: &mut impl Iterator<Item = Hidden>) {
    if knows_height(c) {
        return;
    }
    for child in c.children.iter_mut().filter(|c| !c.is_out_of_flow()) {
        let old = hidden.next();
        restore_contents(child, hidden);
        if let Some((old, indefinite)) = old {
            restore(child, old);
            child.cache.indefinite = indefinite;
        }
    }
}
