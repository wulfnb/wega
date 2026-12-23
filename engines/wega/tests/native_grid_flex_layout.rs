//! Grid and flex containers: track sizing, placement, alignment, order and auto margins.
use std::{cell::RefCell, rc::Rc};
use wega_dom::DocumentView;
use wega_dom::layout::Rect;
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::{layout::LayoutBox, *},
};

fn document(body: &str) -> NativeDocument<WegaDocument> {
    let html = format!(
        "<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}\
         .g{{display:grid}}.f{{display:flex}}i{{display:inline-block;height:10px}}</style>\
         <body>{body}</body>"
    );
    let mut d = NativeDocument::new(Rc::new(RefCell::new(WegaDocument::from_html(
        &html,
        DocumentSetup::default(),
    ))));
    d.flush_layout();
    d
}
fn find<'a>(d: &'a NativeDocument<WegaDocument>, id: &str) -> &'a LayoutBox {
    let key = d.doc.borrow().element_by_id(id).unwrap();
    d.find_box(key).unwrap()
}
fn rect(d: &NativeDocument<WegaDocument>, id: &str) -> (f64, f64, f64, f64) {
    let Rect {
        x,
        y,
        width,
        height,
    } = find(d, id).border_box;
    (x, y, width, height)
}

#[test]
fn intrinsic_and_flexible_tracks_share_the_width() {
    let d = document(
        "<div class=g style='width:400px;grid-template-columns:min-content max-content 1fr 3fr;column-gap:10px'>
         <div id=a><i style='width:30px'></i> <i style='width:40px'></i></div>
         <div id=b style='font-size:0'><i style='width:30px'></i><i style='width:40px'></i></div>
         <div id=c></div><div id=d></div></div>",
    );
    assert_eq!(rect(&d, "a").2, 40.0);
    assert_eq!(rect(&d, "b").2, 70.0);
    assert_eq!(rect(&d, "c"), (130.0, 0.0, 65.0, rect(&d, "a").3));
    assert_eq!(rect(&d, "d").2, 195.0);
}

#[test]
fn a_spanning_item_grows_only_intrinsic_tracks() {
    let d = document(
        "<div class=g style='width:500px;justify-content:start;grid-template-columns:50px auto auto'>
         <div id=a style='grid-column:span 3'><i style='width:250px'></i></div>
         <div id=b></div><div id=c></div><div id=d></div></div>",
    );
    assert_eq!(rect(&d, "b").2, 50.0);
    assert_eq!(rect(&d, "c").2, 100.0);
    assert_eq!(rect(&d, "d").2, 100.0);
}

#[test]
fn a_tall_item_beside_small_ones_does_not_stretch_fixed_rows() {
    // The layout of a sidebar beside a heading and a body: the extra height goes to the body.
    let d = document(
        "<div class=g style='width:300px;grid-template:min-content 1fr / 1fr 100px'>
         <div id=a style='height:20px'></div>
         <div id=side style='grid-area:1/2/3/3;height:200px'></div>
         <div id=body style='grid-column:1'></div></div>",
    );
    assert_eq!(rect(&d, "body"), (0.0, 20.0, 200.0, 180.0));
}

#[test]
fn named_areas_and_lines_place_items() {
    let d = document(
        "<div class=g style=\"width:300px;grid-template:'h h' 10px 's m' 20px / 100px [mid] 1fr\">
         <div id=m style='grid-area:m'></div><div id=h style='grid-area:h'></div>
         <div id=s style='grid-area:s'></div><div id=x style='grid-column:mid / -1;height:5px'></div></div>",
    );
    assert_eq!(rect(&d, "h"), (0.0, 0.0, 300.0, 10.0));
    assert_eq!(rect(&d, "m"), (100.0, 10.0, 200.0, 20.0));
    assert_eq!(rect(&d, "s"), (0.0, 10.0, 100.0, 20.0));
    assert_eq!(rect(&d, "x"), (100.0, 30.0, 200.0, 5.0));
}

#[test]
fn dense_flow_fills_holes_and_order_sorts() {
    let items = "<div id=a style='grid-column:span 2'></div><div id=b style='grid-column:span 2'></div>\
                 <div id=c></div><div id=d style='order:-1'></div>";
    let style = "width:30px;grid-template-columns:repeat(3,10px);grid-auto-rows:10px";
    let d = document(&format!("<div class=g style='{style}'>{items}</div>"));
    assert_eq!(rect(&d, "d"), (0.0, 0.0, 10.0, 10.0));
    assert_eq!(rect(&d, "a"), (10.0, 0.0, 20.0, 10.0));
    let d = document(&format!(
        "<div class=g style='{style};grid-auto-flow:dense'>{}</div>",
        items.replace("order:-1", "")
    ));
    assert_eq!(rect(&d, "c"), (20.0, 0.0, 10.0, 10.0));
    assert_eq!(rect(&d, "d"), (20.0, 10.0, 10.0, 10.0));
}

#[test]
fn auto_fit_collapses_empty_tracks() {
    let d = document(
        "<div class=g style='width:340px;grid-template-columns:repeat(auto-fit,minmax(100px,1fr));gap:20px'>
         <div id=a></div><div id=b></div></div>
         <div class=g style='width:340px;grid-template-columns:repeat(auto-fill,minmax(100px,1fr));gap:20px'>
         <div id=c></div><div></div></div>",
    );
    assert_eq!(rect(&d, "a").2, 160.0);
    assert_eq!(rect(&d, "b").0, 180.0);
    assert_eq!(rect(&d, "c").2, 100.0);
}

#[test]
fn grid_items_align_and_auto_margins_absorb_space() {
    let d = document(
        "<div class=g style='width:100px;height:100px;align-items:end;justify-items:center'>
         <div id=a style='width:20px;height:20px'></div></div>
         <div class=g style='width:100px;height:100px'>
         <div id=b style='width:20px;height:20px;margin:auto 0 auto auto'></div></div>
         <div class=g style='width:100px;height:100px;place-content:center;grid-template:20px/20px'>
         <div id=c></div></div>
         <div class=g style='width:100px'><div id=d style='justify-self:start'><i style='width:30px'></i></div></div>",
    );
    assert_eq!(rect(&d, "a"), (40.0, 80.0, 20.0, 20.0));
    assert_eq!(rect(&d, "b"), (80.0, 140.0, 20.0, 20.0));
    assert_eq!(rect(&d, "c"), (40.0, 240.0, 20.0, 20.0));
    assert_eq!(rect(&d, "d").2, 30.0);
}

#[test]
fn percentage_height_items_fill_their_row() {
    let d = document(
        "<div class=g style='width:100px;grid-template-columns:1fr 1fr'>
         <div style='height:60px'></div><div id=a style='height:50%'></div></div>",
    );
    assert_eq!(rect(&d, "a").3, 30.0);
}

#[test]
fn flex_auto_margins_push_items_apart() {
    let d = document(
        "<div class=f style='width:200px;height:50px;justify-content:center'>
         <div id=a style='width:20px'></div><div id=b style='width:20px;margin-left:auto'></div>
         <div id=c style='width:20px;height:10px;margin:auto 0'></div></div>",
    );
    assert_eq!(rect(&d, "a").0, 0.0);
    assert_eq!(rect(&d, "b"), (160.0, 0.0, 20.0, 50.0));
    assert_eq!(rect(&d, "c"), (180.0, 20.0, 20.0, 10.0));
}

#[test]
fn flex_items_align_themselves_and_follow_order() {
    let d = document(
        "<div class=f style='width:200px;height:50px'>
         <div id=a style='width:20px;order:2;align-self:flex-end;height:10px'></div>
         <div id=b style='width:20px;align-self:center;height:10px;position:relative;left:3px'></div></div>",
    );
    assert_eq!(rect(&d, "a"), (20.0, 40.0, 20.0, 10.0));
    assert_eq!(rect(&d, "b"), (3.0, 20.0, 20.0, 10.0));
}

#[test]
fn flex_containers_respect_min_height() {
    let d = document(
        "<div id=f class=f style='flex-direction:column;min-height:100px'>
         <div style='height:20px'></div><div id=a style='flex:1'></div></div>
         <div class=f style='min-height:100px;align-items:center'><div id=b style='height:20px;width:9px'></div></div>",
    );
    assert_eq!(rect(&d, "f").3, 100.0);
    assert_eq!(rect(&d, "a").3, 80.0);
    assert_eq!(rect(&d, "b").1, 140.0);
}

#[test]
fn flex_baselines_line_up() {
    let d = document(
        "<div class=f style='align-items:baseline'><div id=a style='padding-top:15px'>x</div>\
         <div id=b>x</div></div>",
    );
    assert_eq!(rect(&d, "b").1, 15.0);
}

#[test]
fn unstretched_column_items_fit_their_content() {
    let d = document(
        "<div class=f style='flex-direction:column;align-items:center;width:100px'>
         <div id=a><i style='width:30px'></i></div>
         <div id=b style='align-self:stretch'></div>
         <div id=c style='align-self:start;margin-left:auto'><i style='width:10px'></i></div></div>",
    );
    assert_eq!((rect(&d, "a").0, rect(&d, "a").2), (35.0, 30.0));
    assert_eq!(rect(&d, "b").2, 100.0);
    assert_eq!((rect(&d, "c").0, rect(&d, "c").2), (90.0, 10.0));
}

#[test]
fn start_and_right_ignore_the_flex_direction() {
    let place = |style: &str| {
        let d = document(&format!(
            "<div class=f style='width:100px;height:50px;{style}'>
             <div id=a style='width:20px;height:10px'></div></div>"
        ));
        (rect(&d, "a").0, rect(&d, "a").1)
    };
    assert_eq!(
        place("flex-direction:row-reverse;justify-content:start"),
        (0.0, 0.0)
    );
    assert_eq!(
        place("flex-direction:row-reverse;justify-content:flex-start"),
        (80.0, 0.0)
    );
    assert_eq!(place("justify-content:right"), (80.0, 0.0));
    assert_eq!(
        place("flex-direction:column;justify-content:right"),
        (0.0, 0.0)
    );
}
