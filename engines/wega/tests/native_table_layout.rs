//! Tables: column widths, row heights, spans, captions, collapsed borders, missing parts.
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
         table{{border-spacing:0}}td{{padding:0}}i{{display:inline-block;height:10px}}</style>\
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
fn fixed_layout_uses_the_first_row_only() {
    let d = document(
        "<table style='table-layout:fixed;width:200px'>
         <tr><td id=a style='width:50px'></td><td id=b style='width:25%;padding:0 5px'></td><td id=c></td></tr>
         <tr><td style='width:150px'><i style='width:90px'></i></td></tr></table>",
    );
    assert_eq!(rect(&d, "a").2, 50.0);
    assert_eq!(
        rect(&d, "b").2,
        60.0,
        "a percentage does not include padding"
    );
    assert_eq!(rect(&d, "c").2, 90.0);
}

#[test]
fn rows_grow_for_spanning_cells_and_keep_baselines() {
    let d = document(
        "<table><tr><td rowspan=2 id=tall style='height:70px;width:10px'></td>
         <td id=first style='height:30px'></td></tr><tr id=second><td></td></tr></table>
         <table><tr style='vertical-align:baseline'><td style='padding-top:15px'>a</td><td id=cell>b</td></tr></table>",
    );
    assert_eq!(rect(&d, "tall").3, 70.0);
    assert_eq!(
        rect(&d, "first").3 + rect(&d, "second").3,
        70.0,
        "the rows hold the spanning cell"
    );
    let cell = find(&d, "cell");
    assert_eq!(cell.border_box.height, 35.0);
    assert_eq!(cell.lines[0].rect.y, 15.0, "aligned with the first cell");
}

#[test]
fn collapsed_borders_take_the_widest_and_share_their_width() {
    let d = document(
        "<table id=t style='border-collapse:collapse;border:2px solid red'>
         <tr><td id=a style='border:10px solid blue;width:20px;height:20px'></td>
         <td id=b style='border:4px solid lime;width:20px;height:20px'></td></tr></table>",
    );
    let (a, b) = (rect(&d, "a"), rect(&d, "b"));
    // Half of the winning border is inside each cell: 5 + 20 + 5, then 5 + 20 + 2.
    assert_eq!((a.2, b.2), (30.0, 27.0));
    let edges = &find(&d, "t").table.as_ref().unwrap().edges;
    let between = edges.iter().filter(|(r, _)| r.x == a.0 + a.2 - 5.0);
    assert!(between.clone().any(|(r, c)| r.width == 10.0 && c.b == 255));
    let d = document(
        "<table id=t style='border-collapse:collapse'><tr><td style='border:3px solid red'></td>
         <td style='border:1px solid lime;border-left-style:hidden'></td></tr></table>",
    );
    let table = find(&d, "t").table.as_ref().unwrap();
    assert_eq!(
        table.collapsed.as_ref().unwrap().vertical[1].width,
        0.0,
        "hidden wins over any width"
    );
}

#[test]
fn captions_are_outside_the_grid() {
    let d = document(
        "<table id=t style='background:red'><caption id=top style='height:12px'></caption>
         <caption id=bottom style='caption-side:bottom;height:8px'></caption>
         <tr><td id=cell style='width:40px;height:30px'></td></tr></table>",
    );
    assert_eq!(rect(&d, "t"), (0.0, 0.0, 40.0, 50.0));
    assert_eq!(rect(&d, "cell").1, 12.0);
    assert_eq!(rect(&d, "bottom").1, 42.0);
    let decorated = find(&d, "t").decoration_box();
    assert_eq!((decorated.y, decorated.height), (12.0, 30.0));
}

#[test]
fn what_a_table_paints_moves_with_it() {
    let d = document(
        "<div style='width:300px'><table id=t style='float:right;border-collapse:collapse'>
         <caption style='height:10px'></caption><tr id=row>
         <td style='width:40px;height:20px;border:2px solid red'></td></tr></table></div>",
    );
    let t = find(&d, "t");
    assert_eq!(t.border_box.right(), 300.0);
    assert_eq!(t.decoration_box().right(), 300.0);
    let row = &find(&d, "row").table.as_ref().unwrap().areas;
    assert!(row[0].x > 250.0, "{row:?}");
    let edges = &t.table.as_ref().unwrap().edges;
    assert!(edges.iter().all(|(r, _)| r.x > 250.0), "{edges:?}");
}

#[test]
fn missing_parts_are_added_and_text_after_an_inline_table_stays_on_its_line() {
    let d = document(
        "<div id=fit style='position:absolute'><span>a <span style='display:table-cell'>b</span> \
         <span style='display:table-cell'>c</span> d</span></div>",
    );
    assert_eq!(
        rect(&d, "fit").3,
        20.0,
        "one line in its own max-content width"
    );
}

#[test]
fn collapsed_rows_and_columns_take_no_space() {
    let d = document(
        "<table id=t><colgroup><col><col style='visibility:collapse'></colgroup>
         <tr><td style='width:30px;height:10px'></td><td style='width:50px'></td></tr>
         <tr style='visibility:collapse'><td style='height:40px'></td></tr>
         <tr><td id=last style='height:10px'></td></tr></table>",
    );
    assert_eq!(rect(&d, "last").1, 10.0);
    assert_eq!(rect(&d, "t").3, 20.0);
    assert_eq!(rect(&d, "t").2, 30.0);
}
