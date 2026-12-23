//! Text spacing and wrapping, transforms, and percentage heights of stretched items, as in
//! Chrome.
use std::{cell::RefCell, rc::Rc};
use wega_dom::DocumentView;
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::*,
};

fn layout(body: &str) -> NativeDocument<WegaDocument> {
    let html = format!(
        "<!doctype html><style>body{{margin:0;font:16px/20px sans-serif}}</style><body>{body}"
    );
    let doc = WegaDocument::from_html(&html, DocumentSetup::default());
    let mut doc = NativeDocument::new(Rc::new(RefCell::new(doc)));
    doc.flush_layout();
    doc
}

/// `[x, y, width, height]` of the element with `id`, as `getBoundingClientRect` gives it.
fn rect(doc: &NativeDocument<WegaDocument>, id: &str) -> [f64; 4] {
    let key = doc.doc.borrow().element_by_id(id).unwrap();
    let r = doc.bounding_rect(key).unwrap();
    [r.x, r.y, r.width, r.height].map(|v| (v * 100.0).round() / 100.0)
}

#[test]
fn shorthands_keep_the_spaces_inside_functions() {
    let doc = layout(
        "<style>:root{--spacing:.25rem}</style>\
         <div id=a style='padding:calc(var(--spacing) * 8)'></div>\
         <div id=b style='margin:0 calc(10px + 5px);height:1px'></div>\
         <div style='display:flex;width:300px'>\
           <div id=c style='flex:1 1 calc(50% + 10px);max-width:160px'></div></div>",
    );
    assert_eq!(rect(&doc, "a")[3], 64.0);
    assert_eq!(rect(&doc, "b")[0], 15.0);
    assert_eq!(rect(&doc, "c")[2], 160.0);
}

#[test]
fn transforms_move_boxes_by_their_own_size() {
    let doc = layout(
        "<style>div{position:absolute;left:100px;top:100px;width:80px;height:40px}</style>\
         <div id=a style='transform:translate(-50%, calc(-50% + 1em))'></div>\
         <div id=b style='translate:-100%'></div>\
         <div id=c style='scale:2;translate:10px 5px'></div>\
         <div id=d style='rotate:90deg'></div>\
         <div id=e style='translate:none;transform:translateX(1px)'></div>",
    );
    assert_eq!(rect(&doc, "a"), [60.0, 96.0, 80.0, 40.0]);
    assert_eq!(rect(&doc, "b"), [20.0, 100.0, 80.0, 40.0]);
    assert_eq!(rect(&doc, "c"), [70.0, 85.0, 160.0, 80.0]);
    assert_eq!(rect(&doc, "d"), [120.0, 80.0, 40.0, 80.0]);
    assert_eq!(rect(&doc, "e")[0], 101.0);
}

#[test]
fn a_transformed_box_contains_positioned_ones() {
    let doc = layout(
        "<div style='margin:30px;width:200px;height:50px;translate:0'>\
         <div id=a style='position:absolute;right:0;width:10px;height:10px'></div></div>",
    );
    assert_eq!(rect(&doc, "a")[0], 220.0);
}

#[test]
fn letter_and_word_spacing_widen_text() {
    let doc = layout(
        "<span id=a>ab cd</span><br><span id=b style='letter-spacing:.25em'>ab cd</span><br>\
         <span id=c style='word-spacing:10px'>ab cd</span><br>\
         <div style='letter-spacing:4px'><span id=d>ab cd</span></div>",
    );
    let plain = rect(&doc, "a")[2];
    assert!((rect(&doc, "b")[2] - plain - 20.0).abs() < 0.1);
    assert!((rect(&doc, "c")[2] - plain - 10.0).abs() < 0.1);
    assert_eq!(rect(&doc, "b")[2], rect(&doc, "d")[2]);
}

#[test]
fn line_heights_from_math_and_line_height_units() {
    let doc = layout(
        "<div id=a style='line-height:calc(3 / 2)'>a</div>\
         <div id=b style='line-height:30px;height:2lh'></div>\
         <div id=c style='padding-top:calc(1lh - 5px)'></div>\
         <div id=d style='line-height:2lh'>a</div>",
    );
    assert_eq!(rect(&doc, "a")[3], 24.0);
    assert_eq!(rect(&doc, "b")[3], 60.0);
    assert_eq!(rect(&doc, "c")[3], 15.0);
    assert_eq!(rect(&doc, "d")[3], 40.0);
}

#[test]
fn paragraph_margins_follow_the_font_size() {
    let doc = layout("<p style='font-size:10px'>a</p><p id=a style='font-size:10px'>b</p>");
    assert_eq!(rect(&doc, "a")[1], 40.0);
}

#[test]
fn balanced_lines_have_similar_widths() {
    let text = "one two three four five six seven <span id=ID>eight</span>";
    let doc = layout(&format!(
        "<div style='width:230px;text-align:center'>{}</div>\
         <h1 style='all:unset;display:block;width:230px;text-align:center;text-wrap:balance'>{}</h1>\
         <div style='width:100px;text-wrap:nowrap'>{}</div>",
        text.replace("ID", "a"),
        text.replace("ID", "b"),
        text.replace("ID", "c"),
    ));
    let (a, b, c) = (rect(&doc, "a"), rect(&doc, "b"), rect(&doc, "c"));
    // Alone on its line without balancing; both paragraphs have two lines.
    assert!((a[0] + a[2] / 2.0 - 115.0).abs() < 1.0, "{a:?}");
    assert!(b[0] + b[2] / 2.0 > 125.0, "{b:?}");
    assert!(b[0] + b[2] < 230.0, "{b:?}");
    assert!(c[0] > 100.0, "{c:?}");
}

#[test]
fn inline_boxes_include_their_padding_and_border() {
    let doc = layout(
        "a<span id=a>text</span><br>\
         a<span id=b style='padding:3px 5px;border:1px solid;margin:0 7px'>text</span>",
    );
    let ([x, y, width, height], b) = (rect(&doc, "a"), rect(&doc, "b"));
    assert_eq!(b, [x + 7.0, y + 20.0 - 4.0, width + 12.0, height + 8.0]);
}

#[test]
fn font_size_adjust_scales_glyphs_only() {
    let doc = layout(
        "<span id=a>text</span><br>\
         <div id=box style='font-size-adjust:from-font'><span id=b>text</span></div>\
         <span id=c style='font-size-adjust:1;padding-left:1em'>text</span>",
    );
    let plain = rect(&doc, "a")[2];
    assert_eq!(rect(&doc, "b")[2], plain);
    // The x-height of common fonts is about half their size.
    let adjusted = rect(&doc, "c")[2] - 16.0;
    assert!(
        adjusted > plain * 1.6 && adjusted < plain * 2.4,
        "{adjusted}"
    );
}

#[test]
fn contents_of_stretched_items_resolve_percentage_heights() {
    let doc = layout(
        "<div style='display:flex'><div style='width:10px;height:120px'></div>\
           <div><div id=a style='height:100%'>a</div></div></div>\
         <div style='display:grid;grid-template-columns:10px 100px'>\
           <div style='height:80px'></div>\
           <div><div style='height:100%;display:flex;flex-direction:column'>\
             <div id=b style='flex-grow:1'></div></div></div></div>\
         <div style='display:flex;align-items:flex-start'>\
           <div style='width:10px;height:120px'></div>\
           <div><div id=c style='height:100%'>a</div></div></div>",
    );
    assert_eq!(rect(&doc, "a")[3], 120.0);
    assert_eq!(rect(&doc, "b")[3], 80.0);
    assert_eq!(rect(&doc, "c")[3], 20.0);
}

#[test]
fn percentages_use_the_height_after_its_limits() {
    let doc = layout(
        "<div style='display:flex;flex-direction:column;height:0;min-height:150px'>\
           <div id=a style='height:100%'></div></div>\
         <div style='height:50px'><img id=b style='max-height:100%;height:80px;width:10px'></div>",
    );
    assert_eq!(rect(&doc, "a")[3], 150.0);
    assert_eq!(rect(&doc, "b")[3], 50.0);
}

#[test]
fn hidden_viewport_overflow_stops_the_user_but_not_scripts() {
    let page = |style: &str| {
        layout(&format!(
            "<style>{style}</style><div style='height:5000px'></div>"
        ))
    };
    for style in ["html{overflow:hidden}", "body{overflow:hidden}"] {
        let mut doc = page(style);
        doc.scroll_viewport_by(0.0, 100.0);
        assert_eq!(doc.scroll.y, 0.0, "{style}");
        doc.scroll_viewport_to(wega_dom::layout::Point { x: 0.0, y: 70.0 });
        assert_eq!(doc.scroll.y, 70.0, "{style}");
    }
    let mut doc = page("html{overflow:auto}body{overflow:hidden}");
    doc.scroll_viewport_by(0.0, 100.0);
    assert_eq!(doc.scroll.y, 100.0);
}
