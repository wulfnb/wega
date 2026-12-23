//! Normal flow: margin collapsing, `line-height: normal`, content widths, raised text.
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
         i{{display:inline-block;height:10px}}</style>\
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
fn margins_collapse_with_the_last_child_and_through_empty_blocks() {
    let d = document(
        "<div style='margin-bottom:5px'><p style='margin:10px 0;height:20px'></p></div>
         <p id=a style='margin:16px 0;height:20px'></p>
         <p style='margin:24px 0'></p><p id=b style='margin:0;height:1px'></p>
         <div id=c style='display:flow-root'><p style='margin:24px 0'></p></div>
         <div id=p style='padding-bottom:1px'><p style='margin:0 0 7px;height:2px'></p></div>",
    );
    assert_eq!(rect(&d, "a").1, 46.0, "10 + 20 + max(10, 5, 16)");
    assert_eq!(rect(&d, "b").1, 90.0, "one margin of 24 after the box");
    assert_eq!(rect(&d, "c").3, 24.0);
    assert_eq!(rect(&d, "p").3, 10.0, "padding keeps the margin inside");
}

#[test]
fn normal_line_height_depends_on_the_font() {
    let d = document(
        "<div id=a style='line-height:normal;font-size:40px'>x</div>
         <div id=b style='line-height:1.25;font-size:40px'>x</div>
         <div id=c style='line-height:normal;font-size:80px'>x</div>",
    );
    let (a, c) = (rect(&d, "a").3, rect(&d, "c").3);
    assert_eq!(rect(&d, "b").3, 50.0);
    assert_eq!(a, a.round(), "font metrics are rounded");
    assert!(a > 40.0 && (c - 2.0 * a).abs() <= 3.0, "{a} {c}");
}

#[test]
fn inline_boxes_are_as_high_as_their_font() {
    let d = document("<div style='line-height:100px'><span id=a>x</span></div>");
    let (_, y, _, height) = rect(&d, "a");
    assert!(height < 30.0, "{height}");
    assert!((y + height / 2.0 - 50.0).abs() < 2.0, "{y}");
}

#[test]
fn width_keywords_measure_the_content() {
    let d = document(
        "<div style='width:60px;font-size:0'>
         <div id=a style='width:max-content'><i style='width:50px'></i><i style='width:50px'></i></div>
         <div id=b style='width:min-content'><i style='width:50px'></i><i style='width:40px'></i></div>
         <div id=c style='width:fit-content'><i style='width:50px'></i></div>
         <div id=d style='max-width:10px;max-width:none;width:20px'></div></div>",
    );
    let widths = ["a", "b", "c", "d"].map(|id| rect(&d, id).2);
    assert_eq!(widths, [100.0, 50.0, 50.0, 20.0]);
}

#[test]
fn vertical_align_raises_text() {
    let d = document(
        "<div>x<span id=a style='vertical-align:super'>x</span>\
         <span id=b>x</span><span id=c style='vertical-align:10px'>x</span></div>",
    );
    let [a, b, c] = ["a", "b", "c"].map(|id| rect(&d, id).1);
    assert!(a < b, "{a} {b}");
    assert!((b - c - 10.0).abs() < 0.01, "{b} {c}");
}

#[test]
fn margins_after_clearance_stay_inside_the_parent() {
    let d = document(
        "<div id=a><div style='float:left;width:9px;height:1px'></div><div style='clear:left'></div>
         <div style='margin-top:99px'></div></div>",
    );
    assert_eq!(rect(&d, "a").3, 100.0);
}

#[test]
fn svg_shapes_have_client_rectangles() {
    let d = document(
        "<svg width=100 height=100 viewBox='0 0 10 10' style='display:block'>
         <g id=g transform='translate(1 1)'><rect id=r width=2 height=3 /><path id=p d='M4 4h2v2z'/></g></svg>",
    );
    let at = |id: &str| {
        let key = d.doc.borrow().element_by_id(id).unwrap();
        let r = d.bounding_rect(key).unwrap();
        [r.x, r.y, r.width, r.height].map(f64::round)
    };
    assert_eq!(at("r"), [10.0, 10.0, 20.0, 30.0]);
    assert_eq!(at("p"), [50.0, 50.0, 20.0, 20.0]);
    assert_eq!(at("g"), [10.0, 10.0, 60.0, 60.0]);
}
