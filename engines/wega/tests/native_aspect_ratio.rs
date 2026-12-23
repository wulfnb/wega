//! `aspect-ratio`, natural ratios of images, and the attributes that reserve room for them.
use std::{cell::RefCell, rc::Rc};
use wega_dom::DocumentView;
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::*,
};

/// The size of the border box of `#a` in a page with this `body`, 400 pixels wide.
fn size(body: &str) -> (f64, f64) {
    let html = format!(
        "<!doctype html><style>body{{margin:0;width:400px;line-height:20px}}\
         .b{{box-sizing:border-box;padding:10px}}</style><body>{body}"
    );
    let doc = WegaDocument::from_html(&html, DocumentSetup::default());
    let mut d = NativeDocument::new(Rc::new(RefCell::new(doc)));
    d.flush_layout();
    let key = d.doc.borrow().element_by_id("a").unwrap();
    let b = d.find_box(key).unwrap().border_box;
    (b.width, b.height)
}

/// Checks `#a` for each pair of a body and a size.
fn check(cases: &[(&str, (f64, f64))]) {
    for (body, expected) in cases {
        assert_eq!(size(body), *expected, "{body}");
    }
}

#[test]
fn blocks_derive_one_size_from_the_other() {
    check(&[
        ("<div id=a style='aspect-ratio:2/1'></div>", (400.0, 200.0)),
        (
            "<div id=a style='aspect-ratio:2/1;height:50px'></div>",
            (100.0, 50.0),
        ),
        (
            "<div id=a style='aspect-ratio:2/1;height:50px;width:30px'></div>",
            (30.0, 50.0),
        ),
        (
            "<div id=a style='aspect-ratio:2/1;max-height:50px'></div>",
            (100.0, 50.0),
        ),
        (
            "<div id=a style='float:left;aspect-ratio:2/1;min-height:50px'></div>",
            (100.0, 50.0),
        ),
        // A degenerate ratio counts as none.
        ("<div id=a style='aspect-ratio:0/1'></div>", (400.0, 0.0)),
    ]);
}

#[test]
fn the_ratio_applies_to_the_sizing_box_or_with_auto_to_the_content_box() {
    check(&[
        (
            "<div id=a class=b style='width:120px;aspect-ratio:1'></div>",
            (120.0, 120.0),
        ),
        (
            "<div id=a class=b style='width:120px;aspect-ratio:auto 2/1'></div>",
            (120.0, 70.0),
        ),
        (
            "<div id=a style='padding:10px;width:100px;aspect-ratio:2/1'></div>",
            (120.0, 70.0),
        ),
    ]);
}

#[test]
fn contents_make_a_box_higher_unless_it_clips_them() {
    let tall = |style: &str| {
        let inner = "<div style='height:80px'></div>";
        size(&format!(
            "<div id=a style='width:100px;aspect-ratio:2/1;{style}'>{inner}</div>"
        ))
    };
    assert_eq!(tall(""), (100.0, 80.0));
    assert_eq!(tall("overflow:hidden"), (100.0, 50.0));
    assert_eq!(tall("min-height:0"), (100.0, 50.0));
    check(&[(
        "<div style='width:100px;aspect-ratio:1'><div id=a style='height:50%'></div></div>",
        (100.0, 50.0),
    )]);
}

#[test]
fn positioned_boxes_follow_their_insets() {
    let at = |style: &str| {
        size(&format!(
            "<div style='position:relative;width:200px;height:100px'>\
             <div id=a style='position:absolute;aspect-ratio:1;{style}'></div></div>"
        ))
    };
    assert_eq!(at("inset:0"), (200.0, 200.0));
    assert_eq!(at("top:0;bottom:0"), (100.0, 100.0));
    assert_eq!(at("inset:0;width:50px"), (50.0, 50.0));
}

#[test]
fn flex_items_transfer_known_heights() {
    check(&[
        (
            "<div style='display:flex;height:60px'><div id=a style='aspect-ratio:2/1'></div></div>",
            (120.0, 60.0),
        ),
        (
            "<div style='display:flex;width:0'><div id=a style='height:60px;aspect-ratio:2/1'></div></div>",
            (120.0, 60.0),
        ),
        (
            "<div style='display:flex;flex-direction:column'><div id=a style='aspect-ratio:4/1'></div></div>",
            (400.0, 100.0),
        ),
        (
            "<div style='display:flex'><div id=a style='flex:1;aspect-ratio:2/1'></div><div style='flex:1'></div></div>",
            (200.0, 100.0),
        ),
        (
            "<div id=a style='display:flex;width:100px;aspect-ratio:1'><div>x</div></div>",
            (100.0, 100.0),
        ),
    ]);
}

#[test]
fn grid_items_stretch_only_when_asked() {
    let item = |container: &str, style: &str| {
        size(&format!(
            "<div style='display:grid;grid-template:100px/200px;{container}'>\
             <div id=a style='aspect-ratio:1;{style}'></div></div>"
        ))
    };
    assert_eq!(item("", ""), (200.0, 200.0));
    assert_eq!(item("", "height:50px"), (50.0, 50.0));
    assert_eq!(item("", "height:50px;justify-self:stretch"), (200.0, 50.0));
    assert_eq!(item("justify-items:stretch", "height:50px"), (200.0, 50.0));
    assert_eq!(item("", "align-self:stretch"), (100.0, 100.0));
}

#[test]
fn images_keep_their_proportions() {
    // The attributes are hints that any rule overrides, `auto` included.
    let picture = |style: &str| {
        size(&format!(
            "<div style='width:100px'><svg id=a width=200 height=100 style='{style}'></svg></div>"
        ))
    };
    assert_eq!(picture(""), (200.0, 100.0));
    assert_eq!(picture("max-width:100%;height:auto"), (100.0, 50.0));
    assert_eq!(picture("width:auto;height:50px"), (100.0, 50.0));
    assert_eq!(
        picture("width:auto;height:auto;max-height:50px"),
        (100.0, 50.0)
    );
    check(&[
        ("<svg id=a width=2em height=1em></svg>", (32.0, 16.0)),
        (
            "<canvas id=a width=200 height=100 style='width:100px'></canvas>",
            (100.0, 50.0),
        ),
        ("<canvas id=a></canvas>", (300.0, 150.0)),
        // Not loaded yet: the attributes keep the room free.
        (
            "<img id=a width=200 height=100 style='width:100%;height:auto'>",
            (400.0, 200.0),
        ),
    ]);
}
