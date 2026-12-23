//! `::before` and `::after`: generated boxes, their styles and their layout.
use std::{cell::RefCell, rc::Rc};
use wega_dom::layout::{Point, Rect};
use wega_dom::{DocumentView, NodeKey};
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::{layout::LayoutBox, *},
};

fn document(css: &str, body: &str) -> NativeDocument<WegaDocument> {
    let html = format!("<!doctype html><style>body{{margin:0}}{css}</style><body>{body}</body>");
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
fn rect(d: &NativeDocument<WegaDocument>, id: &str) -> Rect {
    d.bounding_rect(key(d, id)).unwrap()
}
fn text(b: &LayoutBox) -> String {
    let own = b.text_content.clone().unwrap_or_default();
    b.children.iter().fold(own, |s, c| s + &text(c))
}
fn shown(d: &NativeDocument<WegaDocument>, id: &str) -> String {
    text(d.find_box(key(d, id)).unwrap())
}
fn style(d: &NativeDocument<WegaDocument>, key: NodeKey, property: &str) -> String {
    let mut out = String::new();
    d.resolved_value(key, property, &mut out).unwrap();
    out
}

#[test]
fn text_attributes_escapes_and_cascade() {
    let d = document(
        r#"#a::before{content:"[" attr(data-x) "]"} #a:after{content:"\2192"}
           p::before{content:"p"} #b.on::before{content:"on"}
           #c::before{content:"kept";content:nonsense} #d::before{content:none}
           #e::before{color:red} #f::before{content:"x";display:none}
           #g{--t:"var"} #g::before{content:var(--t)}
           #h::before{content:"currentcolor"} img::before{content:"x"}"#,
        r#"<div id=a data-x="q&quot;">m</div><p id=b class=on>m</p><div id=c>m</div><div id=d>m</div>
           <div id=e>m</div><div id=f>m</div><div id=g>m</div><div id=h>m</div><div id=i><img></div>"#,
    );
    for (id, expected) in [
        ("a", "[q\"]m\u{2192}"),
        ("b", "onm"),
        ("c", "keptm"),
        ("d", "m"),
        ("e", "m"),
        ("f", "m"),
        ("g", "varm"),
        ("h", "currentcolorm"),
        ("i", ""),
    ] {
        assert_eq!(shown(&d, id), expected, "#{id}");
    }
}

#[test]
fn quotes_nest_in_document_order() {
    let d = document(
        ".x{quotes:'<' '>' '[' ']'} .none{quotes:none}",
        "<p id=a><q>a<q>b</q></q><q>c</q></p><p id=b class=x><q>a<q>b</q></q></p><p id=c class=none><q>a</q></p>",
    );
    assert_eq!(
        shown(&d, "a"),
        "\u{201c}a\u{2018}b\u{2019}\u{201d}\u{201c}c\u{201d}"
    );
    assert_eq!(shown(&d, "b"), "<a[b]>");
    assert_eq!(shown(&d, "c"), "a");
}

#[test]
fn boxes_take_part_in_layout() {
    let d = document(
        "#clear::after{content:'';display:table;clear:both}
         #flex{display:flex} #flex::before{content:'';width:30px;height:10px}
         #block::before{content:'';display:block;height:25px}
         #ib::before,#ib::after{content:'';display:inline-block;width:20px;height:10px}
         #ib::after{width:40px}",
        "<div id=clear><div style='float:left;width:10px;height:40px'></div></div>
         <div id=flex><div id=item style='width:5px;height:5px'></div></div>
         <div id=block><div id=under style='height:5px'></div></div>
         <div><span id=ib><b id=mid style='display:inline-block;width:5px;height:10px'></b></span></div>",
    );
    assert_eq!(rect(&d, "clear").height, 40.0);
    assert_eq!(rect(&d, "item").x, 30.0);
    assert_eq!(rect(&d, "under").y - rect(&d, "block").y, 25.0);
    assert_eq!(rect(&d, "mid").x, 20.0);
    let find = |k| d.find_box(k).unwrap().border_box;
    let ib = key(&d, "ib");
    assert_eq!((find(ib.before()).x, find(ib.before()).width), (0.0, 20.0));
    assert_eq!((find(ib.after()).x, find(ib.after()).width), (25.0, 40.0));
}

#[test]
fn positioned_boxes_do_not_disturb_the_flow_and_are_hit_as_their_element() {
    let d = document(
        ".r{position:relative} .o::after{content:'';position:absolute;display:block;left:0;bottom:-4px;width:100%;height:4px}
         #card::before{content:'';position:absolute;inset:0}",
        "<div id=plain>one two</div><div id=line><span id=link class='r o'>one two</span></div>
         <div id=card class=r style='margin-top:20px;width:50px;height:30px'></div>",
    );
    assert_eq!(rect(&d, "line").height, rect(&d, "plain").height);
    let link = rect(&d, "link");
    let bar = d.find_box(key(&d, "link").after()).unwrap().border_box;
    assert_eq!((bar.x, bar.width, bar.height), (link.x, link.width, 4.0));
    assert_eq!(bar.y, link.bottom());
    // The element's own rectangle does not include the generated box.
    assert!(link.width < 200.0);
    let hit = d.element_at(Point {
        x: bar.x + 1.0,
        y: bar.y + 2.0,
    });
    assert_eq!(hit, Some(key(&d, "link")));
    let cover = d.find_box(key(&d, "card").before()).unwrap().border_box;
    assert_eq!((cover.width, cover.height), (50.0, 30.0));
}

#[test]
fn computed_style_of_pseudo_elements() {
    let d = document(
        "#a{color:rgb(1,2,3);width:200px} #a::before{content:'x' open-quote;display:block;width:50%} #a::after{color:red}",
        "<div id=a>m</div>",
    );
    let a = key(&d, "a");
    assert_eq!(style(&d, a, "content"), "normal");
    assert_eq!(style(&d, a.before(), "content"), "\"x\" open-quote");
    assert_eq!(style(&d, a.before(), "color"), "rgb(1, 2, 3)");
    assert_eq!(style(&d, a.before(), "width"), "100px");
    assert_eq!(style(&d, a.after(), "content"), "none");
    assert_eq!(style(&d, a.after(), "color"), "rgb(255, 0, 0)");
}

#[test]
fn unsupported_content_is_reported() {
    let sheet = StyleSheet::parse("a::before{content:counter(n)} b::before{content:'x'}");
    assert_eq!(sheet.unsupported, ["invalid value:content: counter(n)"]);
}
