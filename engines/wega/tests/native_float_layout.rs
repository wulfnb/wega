//! Floats: line shortening, sharing between blocks, clearance and containment.
use std::{cell::RefCell, rc::Rc};
use wega_dom::layout::Rect;
use wega_dom::{DocumentView, NodeKey};
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::{layout::LayoutBox, *},
};

fn document(body: &str) -> NativeDocument<WegaDocument> {
    let html = format!(
        "<!doctype html><style>body{{margin:0;font-size:16px;line-height:20px}}p{{margin:0}}\
         .l{{float:left}}.r{{float:right}}.bfc{{overflow:hidden}}</style><body>{body}</body>"
    );
    let mut d = NativeDocument::new(Rc::new(RefCell::new(WegaDocument::from_html(
        &html,
        DocumentSetup::default(),
    ))));
    d.flush_layout();
    d
}
fn key(d: &NativeDocument<WegaDocument>, id: &str) -> NodeKey {
    d.doc.borrow().element_by_id(id).unwrap()
}
fn find<'a>(d: &'a NativeDocument<WegaDocument>, id: &str) -> &'a LayoutBox {
    d.find_box(key(d, id)).unwrap()
}
fn rect(d: &NativeDocument<WegaDocument>, id: &str) -> Rect {
    find(d, id).border_box
}
/// `(x, y)` of each line's first run, relative to the block.
fn starts(d: &NativeDocument<WegaDocument>, id: &str) -> Vec<(f64, f64)> {
    let lines = &find(d, id).lines;
    let runs = lines.iter().filter_map(|l| l.text_runs.first());
    runs.map(|r| (r.rect.x, r.rect.y)).collect()
}
const WORDS: &str = "one two three four five six seven eight nine ten eleven twelve";

#[test]
fn lines_beside_a_float_are_short_and_later_ones_are_full() {
    let d = document(&format!(
        "<div style='width:200px'><div class=l style='width:100px;height:30px'></div><p id=p>{WORDS}</p></div>"
    ));
    let starts = starts(&d, "p");
    assert!(starts.len() >= 4, "{starts:?}");
    assert_eq!(starts[0], (100.0, 0.0));
    assert_eq!(starts[1], (100.0, 20.0));
    assert!(starts[2..].iter().all(|s| s.0 == 0.0), "{starts:?}");
    let lines = &find(&d, "p").lines;
    assert!(lines[..2].iter().all(|l| l.rect.right() <= 200.5));
    assert!(lines[2].rect.width > 100.0);
}

#[test]
fn a_float_reaches_into_the_following_blocks() {
    let d = document(
        "<div><div id=outer><div class=l style='width:50px;height:70px'></div>a</div>
         <p id=p>b</p><div><p id=q>c</p></div><p id=r>d</p></div>",
    );
    assert_eq!(
        rect(&d, "outer").height,
        20.0,
        "a plain block does not contain floats"
    );
    assert_eq!(starts(&d, "p"), [(50.0, 0.0)]);
    assert_eq!(starts(&d, "q"), [(50.0, 0.0)]);
    assert_eq!(starts(&d, "r"), [(50.0, 0.0)]);
    assert_eq!(rect(&d, "p").x, 0.0);
}

#[test]
fn floats_inside_text_stay_in_their_paragraph() {
    let d = document(
        "<p id=p style='width:300px'>one <b id=f class=r style='width:40px;height:10px'></b>two</p>
         <p id=w style='width:100px;margin-top:20px'>word word<b id=g class=l style='width:90px;height:10px'></b> end</p>",
    );
    assert_eq!(rect(&d, "p").height, 20.0);
    assert_eq!((rect(&d, "f").x, rect(&d, "f").y), (260.0, 0.0));
    assert_eq!(starts(&d, "p")[0], (0.0, 0.0));
    // No room beside the text: the float goes below that line.
    assert_eq!((rect(&d, "g").x, rect(&d, "g").y), (0.0, 60.0));
}

#[test]
fn clearance_and_containment() {
    let d = document(
        "<div id=root class=bfc><div id=plain><div class=l style='width:10px;height:50px'></div></div>
         <p id=clear style='clear:left;margin-top:30px'>x</p><div class=r style='width:10px;height:90px'></div></div>
         <div id=br class=bfc><div class=l style='width:10px;height:35px'></div>a<br style='clear:both'>b</div>",
    );
    assert_eq!(rect(&d, "plain").height, 0.0);
    // The margin is part of the distance, not added to it.
    assert_eq!(rect(&d, "clear").y, 50.0);
    assert_eq!(rect(&d, "root").height, 160.0);
    assert_eq!(starts(&d, "br"), [(10.0, 0.0), (0.0, 35.0)]);
}

#[test]
fn formatting_contexts_sit_beside_floats_or_below_them() {
    let d = document(
        "<div style='width:300px'><div class=l style='width:100px;height:40px'></div>
         <div id=beside class=bfc>text</div>
         <div id=flex style='display:flex'><div id=item>x</div></div>
         <div id=wide class=bfc style='width:250px;height:10px'></div></div>",
    );
    assert_eq!(
        (rect(&d, "beside").x, rect(&d, "beside").width),
        (100.0, 200.0)
    );
    assert_eq!((rect(&d, "flex").x, rect(&d, "flex").y), (100.0, 20.0));
    assert_eq!(rect(&d, "item").x, 100.0);
    assert_eq!((rect(&d, "wide").x, rect(&d, "wide").y), (0.0, 40.0));
}

#[test]
fn a_word_that_does_not_fit_moves_below_the_float() {
    let d = document(
        "<div style='width:120px'><div class=l style='width:110px;height:25px'></div><p id=p>unbreakable</p></div>",
    );
    assert_eq!(starts(&d, "p"), [(0.0, 25.0)]);
    assert_eq!(rect(&d, "p").height, 45.0);
}

#[test]
fn shrink_to_fit_counts_floats_beside_text() {
    let d = document(
        "<div id=fit style='position:absolute'><div class=l style='width:30px;height:10px'></div>\
         <div class=l style='width:40px;height:10px'></div></div>\
         <div id=text style='position:absolute'><b class=l style='width:30px;height:5px'></b>ab</div>\
         <div id=bare style='position:absolute'>ab</div>",
    );
    assert_eq!(rect(&d, "fit").width, 70.0);
    let difference = rect(&d, "text").width - rect(&d, "bare").width;
    assert!((difference - 30.0).abs() < 0.01, "{difference}");
    assert_eq!(find(&d, "text").lines.len(), 1);
}

#[test]
fn relative_offsets_apply_after_placement() {
    let d = document(
        "<div class=l id=f style='position:relative;left:5px;top:7px;width:10px;height:10px'></div>
         <div class=l id=g style='width:10px;height:10px'></div>",
    );
    assert_eq!((rect(&d, "f").x, rect(&d, "f").y), (5.0, 7.0));
    assert_eq!((rect(&d, "g").x, rect(&d, "g").y), (10.0, 0.0));
}

#[test]
fn margins_and_floats_at_context_boundaries() {
    let d = document(
        "<div id=br><b class=l style='width:10px;height:10px'></b><br></div>
         <div style='display:flex'><div id=item><p id=first style='margin-top:15px;height:5px'></p></div></div>
         <div style='width:100px;height:0'><div class=l style='width:50px;height:10px'></div>
         <div id=tight class=bfc style='width:50px;margin-right:9px;height:5px'></div></div>
         <span style='position:relative'><i id=abs style='position:absolute;display:block;width:9px;height:9px'></i></span>",
    );
    assert_eq!(rect(&d, "br").height, 20.0);
    assert_eq!(rect(&d, "item").height, 20.0);
    assert_eq!(rect(&d, "first").y - rect(&d, "item").y, 15.0);
    // A margin may overlap the edge of its block; only the border box needs room.
    assert_eq!((rect(&d, "tight").x, rect(&d, "tight").y), (50.0, 40.0));
    assert_eq!((rect(&d, "abs").width, rect(&d, "abs").height), (9.0, 9.0));
}
