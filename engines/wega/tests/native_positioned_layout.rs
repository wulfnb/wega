//! Static positions, shrink-to-fit widths and containing blocks of out-of-flow boxes.
use std::{cell::RefCell, rc::Rc};
use wega_dom::DocumentView;
use wega_dom::layout::Rect;
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::*,
};

fn document(body: &str) -> NativeDocument<WegaDocument> {
    let html = format!(
        "<!doctype html><html id=html><style>body{{margin:0;font-size:16px;line-height:20px}}\
         .a{{position:absolute}}.r{{position:relative}}.s{{width:10px;height:10px}}</style>\
         <body>{body}</body>"
    );
    let mut d = NativeDocument::new(Rc::new(RefCell::new(WegaDocument::from_html(
        &html,
        DocumentSetup::default(),
    ))));
    d.flush_layout();
    d
}
fn rect(d: &NativeDocument<WegaDocument>, id: &str) -> Rect {
    let key = d.doc.borrow().element_by_id(id).unwrap();
    d.find_box(key).unwrap().border_box
}
fn at(d: &NativeDocument<WegaDocument>, id: &str) -> (f64, f64) {
    let r = rect(d, id);
    (r.x, r.y)
}

#[test]
fn without_insets_a_box_stays_where_the_flow_put_it() {
    let d = document(
        "<div style='height:30px'></div>
         <div style='margin-left:15px'><div style='height:5px'></div><div id=block class='a s'></div>
         <div id=next style='height:5px'></div></div>
         <p style='margin:0'>text<b id=inline class='a s'></b> more<i id=below class='a s' style='display:block'></i></p>
         <div class=r><div style='height:7px'></div><div id=mixed class='a s' style='left:3px'></div></div>",
    );
    assert_eq!(at(&d, "block"), (15.0, 35.0));
    assert_eq!(at(&d, "next"), (15.0, 35.0), "it takes up no space");
    let inline = rect(&d, "inline");
    assert_eq!(inline.y, 40.0);
    assert!(inline.x > 15.0 && inline.x < 60.0, "{inline:?}");
    assert_eq!(at(&d, "below"), (0.0, 60.0), "a block starts a new line");
    assert_eq!(at(&d, "mixed"), (3.0, 67.0), "each axis on its own");
}

#[test]
fn static_positions_follow_alignment() {
    let d = document(
        "<div style='display:flex;width:100px;height:50px;justify-content:center;align-items:flex-end'>
           <div id=flex class='a s'></div></div>
         <div style='width:100px;text-align:center'><span id=center class='a s'></span></div>
         <div style='width:100px;direction:rtl'><div id=rtl class='a s'></div></div>",
    );
    assert_eq!(at(&d, "flex"), (45.0, 40.0));
    assert_eq!(at(&d, "center"), (50.0, 50.0));
    assert_eq!(at(&d, "rtl"), (90.0, 50.0));
}

#[test]
fn the_containing_block_has_its_final_size() {
    let d = document(
        "<div class=r style='width:100px'><div><p style='margin:0;height:40px'></p>
           <div id=deep class='a s' style='bottom:0;right:0'></div></div><p style='height:20px;margin:0'></p></div>
         <div class=r style='display:flex;width:100px'><div style='width:30px;height:25px'></div>
           <div><div id=flex class=a style='top:0;bottom:0;left:0;width:5px'></div></div></div>
         <table class=r cellspacing=0 cellpadding=0><tr><td style='height:30px;width:50px'>
           <div id=cell class='a s' style='bottom:0;right:0'></div></td></tr></table>",
    );
    assert_eq!(at(&d, "deep"), (90.0, 50.0));
    let flex = rect(&d, "flex");
    assert_eq!((flex.x, flex.y, flex.height), (0.0, 60.0, 25.0));
    assert_eq!(at(&d, "cell"), (40.0, 105.0));
}

#[test]
fn moving_an_item_leaves_boxes_it_does_not_contain() {
    let d = document(
        "<div class=r style='width:200px;height:50px;display:flex;justify-content:flex-end;align-items:center'>
           <div style='width:40px;height:10px'><div id=out class='a s' style='left:0;top:0'></div></div></div>",
    );
    assert_eq!(at(&d, "out"), (0.0, 0.0));
}

#[test]
fn auto_margins_center_between_insets() {
    let d = document(
        "<div class=r style='width:100px;height:60px'>
           <div id=both class=a style='inset:0;margin:auto;width:20px;height:10px'></div>
           <div id=left class=a style='left:0;right:0;margin-left:auto;width:20px'>x</div></div>",
    );
    assert_eq!(at(&d, "both"), (40.0, 25.0));
    assert_eq!(at(&d, "left"), (80.0, 0.0));
}

#[test]
fn shrink_to_fit_containers_fit_what_is_left_of_the_containing_block() {
    let d = document(
        "<div class=r style='width:100px;height:60px'>
           <div id=flex class=a style='display:flex'><div style='width:30px;height:5px'></div><div style='width:20px'></div></div>
           <div id=table class=a style='display:table;left:0;right:0'><div style='width:30px;height:5px'></div></div>
           <div id=text class=a style='left:60px;padding:0 5px'>aa bb cc dd ee ff gg hh</div></div>",
    );
    assert_eq!(rect(&d, "flex").width, 50.0);
    assert_eq!(rect(&d, "table").width, 30.0);
    let text = rect(&d, "text");
    assert!(text.width <= 40.0 && text.height > 20.0, "{text:?}");
}

#[test]
fn deep_positioned_boxes_extend_the_scrollable_page() {
    let d = document("<div><div><div class='a s' style='top:3000px'></div></div></div>");
    let html = d.doc.borrow().element_by_id("html").unwrap();
    assert!(d.find_box(html).unwrap().scroll_height >= 3010.0);
}
