//! Partial restyles: a flush after any change gives the same page as styling it from scratch.
use std::{cell::RefCell, rc::Rc};
use wega_dom::{
    DocumentMutation, DocumentView, Mutator, NewAttribute, NodeKey, NodeKind, NodeView,
};
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::{layout::LayoutBox, *},
};

type Page = NativeDocument<WegaDocument>;

fn page(html: &str) -> Page {
    let doc = WegaDocument::from_html(html, DocumentSetup::default());
    let mut page = NativeDocument::new(Rc::new(RefCell::new(doc)));
    page.flush_layout();
    page
}
fn name(local: &str) -> html5ever::QualName {
    html5ever::QualName::new(None, html5ever::ns!(), local.into())
}
fn set(page: &Page, id: &str, attribute: &str, value: &str) {
    let mut doc = page.doc.borrow_mut();
    let key = doc.element_by_id(id).unwrap();
    let _ = doc.mutate().set_attribute(key, name(attribute), value);
}
/// Flush, compare with a page styled from scratch, and return how many elements were styled.
fn flush(page: &mut Page, what: &str) -> usize {
    page.flush_layout();
    let styled = page.styled_elements();
    let mut fresh = NativeDocument::new(page.doc.clone());
    fresh.flush_layout();
    let (a, b) = (page.layout_tree.as_ref(), fresh.layout_tree.as_ref());
    assert_eq!(a.is_some(), b.is_some(), "{what}");
    if let (Some(a), Some(b)) = (a, b) {
        same(a, b, what);
    }
    styled
}
fn same(a: &LayoutBox, b: &LayoutBox, what: &str) {
    assert_eq!((a.node, a.box_type), (b.node, b.box_type), "{what}");
    assert!(a.style == b.style, "{what}: another style for {:?}", a.node);
    assert_eq!(a.border_box, b.border_box, "{what}: {:?}", a.node);
    assert_eq!(lines(a), lines(b), "{what}: {:?}", a.node);
    assert_eq!(a.children.len(), b.children.len(), "{what}: {:?}", a.node);
    for (a, b) in a.children.iter().zip(&b.children) {
        same(a, b, what);
    }
}

/// All that is painted of the text of a box.
fn lines(b: &LayoutBox) -> String {
    let mut out = String::new();
    for line in &b.lines {
        out += &format!("{:?} {} {:?}", line.rect, line.baseline, line.inline_boxes);
        for r in &line.text_runs {
            let glyphs: Vec<_> = r.glyphs.iter().map(|g| (g.id, g.x, g.y)).collect();
            out += &format!("{:?} {:?} {:?} {:?}", r.node, r.rect, r.color, glyphs);
        }
    }
    out
}

const LIST: &str = "<!doctype html><style>
    .on{color:red} .on + li{font-weight:bold} .x .deep{width:30px} [data-a]{height:5px}
    li:first-child{margin-top:3px} .q::before{content:'a' attr(title)} p:empty{height:9px}
    </style><body><div id=side><p>a</p><p>b</p><p>c</p><p>d</p></div>
    <ul id=list><li id=a>1</li><li id=b>2</li><li id=c><b id=d class=deep>3</b></li></ul>";

#[test]
fn only_what_a_change_can_reach_is_styled() {
    let mut p = page(LIST);
    let all = p.styled_elements();
    assert!(all > 12);
    assert_eq!(flush(&mut p, "nothing"), 0);
    // No selector looks at these: the element and what is in it.
    set(&p, "c", "style", "color:blue");
    assert_eq!(flush(&mut p, "style attribute"), 2);
    set(&p, "a", "class", "unknown");
    assert_eq!(flush(&mut p, "unused class"), 1);
    // The siblings and their contents.
    set(&p, "a", "class", "on");
    assert_eq!(flush(&mut p, "used class"), 5);
    set(&p, "b", "data-a", "");
    assert_eq!(flush(&mut p, "used attribute"), 5);
    set(&p, "list", "class", "x");
    assert!(flush(&mut p, "class of an ancestor") < all);
    p.invalidate();
    assert_eq!(flush(&mut p, "invalidated"), all);
}

#[test]
fn text_is_shaped_again_only_where_it_changed() {
    let mut p = page(
        "<!doctype html><body><p id=a>one</p><p id=b>two <b>three</b></p>\
         <div style='display:flex'><p>four</p></div>",
    );
    assert_eq!(p.shaped_paragraphs(), 3);
    p.invalidate();
    flush(&mut p, "nothing");
    assert_eq!(p.shaped_paragraphs(), 0);
    set(&p, "a", "style", "color:red");
    flush(&mut p, "color");
    assert_eq!(p.shaped_paragraphs(), 1);
    p.viewport.width_px = 300;
    p.flush_layout();
    assert_eq!(p.shaped_paragraphs(), 0);
    p.viewport.width_px = 1280;
    // Any new font may be one the text asks for.
    p.register_font_bytes("other", &[], None, None);
    p.invalidate();
    flush(&mut p, "font");
    assert_eq!(p.shaped_paragraphs(), 3);
}

#[test]
fn generated_boxes_and_hidden_contents_follow() {
    let mut p = page(LIST);
    set(&p, "d", "class", "q");
    flush(&mut p, "generated box");
    set(&p, "a", "style", "color:green");
    flush(&mut p, "kept generated box");
    set(&p, "d", "title", "t");
    flush(&mut p, "attr() in a generated box");
    set(&p, "list", "style", "display:none");
    flush(&mut p, "hidden");
    set(&p, "a", "class", "on");
    flush(&mut p, "changed while hidden");
    set(&p, "list", "style", "color:red");
    flush(&mut p, "shown again");
}

#[test]
fn moved_nodes_inherit_from_their_new_parent() {
    let mut p = page(
        "<!doctype html><body><div id=a style='color:red'></div>\
         <div id=b style='color:blue'><p id=p>x<i id=i>y</i></p></div>",
    );
    {
        let mut doc = p.doc.borrow_mut();
        let (a, moved) = (doc.element_by_id("a").unwrap(), doc.element_by_id("p"));
        doc.mutate().append_children(a, &[moved.unwrap()]).unwrap();
    }
    assert_eq!(flush(&mut p, "moved"), 2);
}

#[test]
fn the_pointer_restyles_only_what_reacts_to_it() {
    let mut p = page(
        "<!doctype html><style>a:hover{color:red} .menu:hover ul{display:block} ul{display:none}
         </style><body><div class=menu id=m><p id=t>x</p><ul><li>y</li></ul></div>
         <div><p><a id=a>1</a> <a id=b>2</a> <i id=i>3</i></p></div>",
    );
    let mut hover = |id: &str| {
        let key = p.doc.borrow().element_by_id(id);
        p.doc.borrow_mut().set_hover(key);
        flush(&mut p, id)
    };
    assert_eq!(hover("i"), 0);
    assert_eq!(hover("a"), 1);
    assert_eq!(hover("b"), 2);
    // The link, and the menu with its contents.
    assert_eq!(hover("t"), 5);
    assert_eq!(hover("m"), 0);
}

#[test]
fn style_sheets_states_and_the_window_restyle_everything_that_needs_it() {
    let mut p = page(
        "<!doctype html><style id=s>p{color:red} p:hover{color:blue} \
         @media (min-width:900px){p{width:50vw}}</style><body><p id=p>x</p><i id=i>y</i>",
    );
    let key = p.doc.borrow().element_by_id("p");
    p.doc.borrow_mut().set_hover(key);
    flush(&mut p, "hover");
    p.viewport.width_px = 700;
    p.flush_layout();
    let width = p.find_box(key.unwrap()).unwrap().border_box.width;
    assert_eq!(width, 684.0);
    p.viewport.width_px = 1280;
    let text = {
        let doc = p.doc.borrow();
        let sheet = doc.element_by_id("s").unwrap();
        doc.node(sheet).unwrap().children().next().unwrap()
    };
    let _ = p.doc.borrow_mut().mutate().set_text(text, "p{color:lime}");
    flush(&mut p, "style sheet");
}

/// A small generator, so that failures repeat.
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn nodes(page: &Page) -> (Vec<NodeKey>, Vec<NodeKey>) {
    let doc = page.doc.borrow();
    let (mut elements, mut texts) = (Vec::new(), Vec::new());
    let body = wega_dom::preorder(&*doc, doc.root()).find(|k| {
        doc.node(*k)
            .unwrap()
            .element_name()
            .is_some_and(|n| n.local == "body")
    });
    for key in wega_dom::preorder(&*doc, body.unwrap()) {
        match doc.node(key).unwrap().kind() {
            NodeKind::Element => elements.push(key),
            NodeKind::Text => texts.push(key),
            _ => {}
        }
    }
    (elements, texts)
}

/// Random changes to a page, each compared with a page styled from scratch.
fn shake(html: &str, seed: u64, rounds: usize) {
    let mut p = page(html);
    let mut random = Random(seed);
    let classes: Vec<String> = {
        let (elements, _) = nodes(&p);
        let doc = p.doc.borrow();
        let class = |k: &NodeKey| doc.node(*k)?.attr("class").map(str::to_owned);
        elements.iter().filter_map(class).collect()
    };
    for round in 0..rounds {
        let mut what = format!("seed {seed}, round {round}:");
        for _ in 0..=random.below(3) {
            let (elements, texts) = nodes(&p);
            let any = |random: &mut Random| elements[random.below(elements.len())];
            let key = any(&mut random);
            let mut doc = p.doc.borrow_mut();
            if random.below(4) == 0 {
                match random.below(3) {
                    0 => drop(doc.set_hover(Some(key))),
                    1 => doc.set_active(Some(key)),
                    _ => drop(doc.set_focus(key)),
                }
                what += " state";
                continue;
            }
            let mut m = doc.mutate();
            let kind = random.below(8);
            what += &format!(" {kind}");
            let _ = match kind {
                0 | 1 if !classes.is_empty() => {
                    let class = &classes[random.below(classes.len())];
                    m.set_attribute(key, name("class"), class)
                }
                2 => m.clear_attribute(key, name("class")),
                3 => m.set_attribute(key, name("style"), "color:red;padding:1px"),
                4 if !texts.is_empty() => {
                    let text = ["", "changed"][random.below(2)];
                    m.set_text(texts[random.below(texts.len())], text)
                }
                5 if key != elements[0] => m.remove(key),
                6 => m.append_children(any(&mut random), &[key]),
                _ => {
                    let new = m.create_element(
                        name("div"),
                        [NewAttribute {
                            name: name("class"),
                            value: classes.first().cloned().unwrap_or_default(),
                        }],
                    );
                    m.append_children(key, &[new])
                }
            };
        }
        flush(&mut p, &what);
    }
}

/// One style sheet for each kind of selector: together, one would hide what another misses.
#[test]
fn random_changes_give_the_same_page_as_a_full_restyle() {
    let body = "<body><div class=a><p class=b>1</p><p class=c></p><p class='a b'>2<b class=c>3</b>
        </p></div><div class='b c'><div class=a><i class=b></i><i class=a>4</i></div>
        <p class=c>5</p></div>";
    let sheets = [
        ".a{color:red} .b .a{color:blue} .b > .c{display:flex} .c::after{content:'x'}",
        ".a + .b{margin:2px}",
        ".a ~ .c{padding:1px}",
        ".c:empty{height:4px}",
        ".b:first-child{width:50%}",
        ".b:last-child .a{display:none}",
        ".c:nth-child(2n){float:left}",
        ".c:nth-child(2 of .a){float:left}",
        "i:nth-of-type(2){color:red}",
        ".a:not(.b) > .c{color:red}",
        ".b:has(.a){margin:3px}",
        ".b:has(+ .a) .c{margin:3px}",
        "body:has(.c:empty) .a{color:red}",
        ".a:hover{color:red} p:hover > .c{margin:1px}",
        ".a:hover ~ .c{color:red}",
        ".b:not(:hover){color:red}",
        "i:not(.a:hover){color:red} p:not(:hover .b){margin:1px}",
        ".b:is(:where(.a):hover *){color:red} .c:where(.b, .b *):hover{margin:1px}",
        "p:is(.a:hover .b, .c:active){color:red}",
        ".c:nth-child(1 of :hover){color:red}",
        "body:has(.a:hover) .c{color:red}",
        ":focus{color:red} .b:focus-within .c{margin:1px}",
    ];
    for (seed, sheet) in sheets.iter().enumerate() {
        let html = format!("<!doctype html><style>{sheet}</style>{body}");
        shake(&html, seed as u64 + 1, 60);
    }
}

#[test]
fn random_changes_to_real_pages_give_the_same_page_as_a_full_restyle() {
    let corpus =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_corpus");
    for (site, seed) in [("hackernews", 7), ("google", 8), ("edudia", 9)] {
        let html = std::fs::read_to_string(corpus.join(format!("{site}.html"))).unwrap();
        shake(&html, seed, 12);
    }
}
