//! Containers reuse the layouts and measurements of their items: results stay the same, and
//! the cost does not multiply with each nesting level.
use std::{cell::RefCell, rc::Rc};
use wega_dom::DocumentView;
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::*,
};

fn load(body: &str) -> NativeDocument<WegaDocument> {
    let html = format!("<!doctype html><style>body{{margin:0}}</style><body>{body}");
    let doc = WegaDocument::from_html(&html, DocumentSetup::default());
    let mut native = NativeDocument::new(Rc::new(RefCell::new(doc)));
    native.flush_layout();
    native
}

fn rect(d: &NativeDocument<WegaDocument>, id: &str) -> [f64; 4] {
    let key = d.doc.borrow().element_by_id(id).unwrap();
    let r = d.find_box(key).unwrap().border_box;
    [r.x, r.y, r.width, r.height]
}

/// Laying out 30 levels two or three times each would never finish.
#[test]
fn deep_nesting_does_not_multiply_the_work() {
    let levels = 30;
    for (open, close) in [
        ("<div style='display:flex'><div>", "</div><b>x</b></div>"),
        ("<div style='display:grid'><div>", "</div></div>"),
        ("<table cellpadding=0 cellspacing=0><tr><td>", "</table>"),
        (
            "<div style='display:flex;flex-direction:column'><div>",
            "</div></div>",
        ),
    ] {
        let leaf = "<div id=leaf style='width:40px;height:20px'></div>";
        let d = load(&format!(
            "{}{leaf}{}",
            open.repeat(levels),
            close.repeat(levels)
        ));
        let [x, y, w, h] = rect(&d, "leaf");
        assert_eq!([x, w, h], [0.0, 40.0, 20.0], "{open}");
        assert!(y.abs() < 1e-6, "{open}: {y}");
    }
}

/// A stretched item that keeps its first layout gets the new height, and percentages in it
/// are laid out again.
#[test]
fn stretched_items_take_the_height_of_the_line() {
    let d = load(
        "<div style='display:flex;width:300px'>
           <div id=tall style='width:100px;height:80px'></div>
           <div id=plain style='flex:1'><p id=text style='margin:5px 0;height:10px'></p></div>
           <div id=percent style='flex:1'><div id=half style='height:50%'></div></div>
         </div>",
    );
    assert_eq!(rect(&d, "plain"), [100.0, 0.0, 100.0, 80.0]);
    assert_eq!(rect(&d, "text"), [100.0, 5.0, 100.0, 10.0]);
    assert_eq!(rect(&d, "percent"), [200.0, 0.0, 100.0, 80.0]);
    assert_eq!(rect(&d, "half"), [200.0, 0.0, 100.0, 40.0]);
}

/// Boxes positioned against the bottom of an item follow its final height.
#[test]
fn positioned_boxes_see_the_final_height() {
    let d = load(
        "<div style='display:flex;width:200px'>
           <div style='width:100px;height:90px'></div>
           <div style='width:100px;position:relative'>
             <div id=low style='position:absolute;bottom:0;left:0;width:10px;height:10px'></div>
           </div>
         </div>",
    );
    assert_eq!(rect(&d, "low"), [100.0, 80.0, 10.0, 10.0]);
}

/// The outer layout runs more than once: moving the content of a cell must not add up.
#[test]
fn aligned_cell_content_moves_once() {
    let d = load(
        "<div style='display:flex;width:300px'><div style='flex:1'>
           <table cellspacing=0 cellpadding=0 style='width:100%'><tr>
             <td style='height:100px;width:50px'></td>
             <td style='vertical-align:middle'>
               <table cellspacing=0 cellpadding=0><tr>
                 <td style='height:60px;width:10px'></td>
                 <td style='vertical-align:bottom'>
                   <div id=inner style='width:20px;height:20px'></div></td>
               </table></td>
           </table>
         </div></div>",
    );
    assert_eq!(rect(&d, "inner"), [60.0, 60.0, 20.0, 20.0]);
}

/// Frameworks reset registered properties on every element; children still get what applies.
#[test]
fn custom_properties_are_shared_and_reset() {
    let d = load(
        "<style>
           @property --w { syntax: '*'; inherits: false; initial-value: 10px; }
           :root { --base: 30px; --twice: calc(var(--base) * 2); }
           .set { --w: var(--twice); --base: 50px; }
           .loop { --a: var(--b); --b: var(--a); }
           div { width: var(--w); height: var(--base); }
         </style>
         <div id=plain></div>
         <div id=set class=set><div id=child></div></div>
         <div class=loop><div id=loop style='width:var(--a, 7px)'></div></div>",
    );
    assert_eq!(rect(&d, "plain")[2..], [10.0, 30.0]);
    assert_eq!(rect(&d, "set")[2..], [60.0, 50.0]);
    assert_eq!(rect(&d, "child")[2..], [10.0, 50.0]);
    assert_eq!(rect(&d, "loop")[2], 7.0);
}
