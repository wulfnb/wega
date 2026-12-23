//! Restyle costs on real pages: the site-corpus snapshots.
//!
//!     cargo test --release -p wega-engine --test native_restyle_bench -- --ignored --nocapture
//!
//! `WEGA_BENCH_SITE=<name>` measures one page only. For each page, the median time of each stage
//! of the first flush, of a full flush that finds its text shaped, and of the flushes after the
//! pointer moved and after one attribute changed deep in the page.
use std::{cell::RefCell, rc::Rc};
use wega_dom::{DocumentMutation, DocumentView, Mutator, NodeView};
use wega_engine::{
    document::{DocumentSetup, WegaDocument},
    native_engine::*,
};

fn flushes() -> usize {
    std::env::var("WEGA_BENCH_FLUSHES").map_or(9, |n| n.parse().unwrap())
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

#[test]
#[ignore = "benchmark; run with --release --ignored --nocapture"]
fn restyle_costs() {
    let corpus =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_corpus");
    let only = std::env::var("WEGA_BENCH_SITE").ok();
    for site in ["hackernews", "google", "wikipedia", "edudia"] {
        if only.as_ref().is_some_and(|only| only != site) {
            continue;
        }
        let html = std::fs::read_to_string(corpus.join(format!("{site}.html"))).unwrap();
        let doc = WegaDocument::from_html(&html, DocumentSetup::default());
        let doc = Rc::new(RefCell::new(doc));
        let mut native = NativeDocument::new(doc.clone());
        native.flush_layout();
        // An element in the middle of the document, without element children.
        let (elements, target) = {
            let doc = doc.borrow();
            let mut stack = vec![doc.root()];
            let mut leaves = Vec::new();
            let mut elements = 0;
            while let Some(key) = stack.pop() {
                let node = doc.node(key).unwrap();
                elements += usize::from(node.element_name().is_some());
                if node.element_name().is_some_and(|n| n.local == "a") {
                    leaves.push(key);
                }
                stack.extend(node.children().rev());
            }
            (elements, leaves[leaves.len() / 2])
        };
        let mut report = |label: &str, change: &mut dyn FnMut(usize, &mut NativeDocument<_>)| {
            let (mut style, mut layout) = (Vec::new(), Vec::new());
            for i in 0..flushes() {
                change(i, &mut native);
                native.flush_layout();
                style.push(native.timings.style_and_box_tree_ms);
                layout.push(native.timings.layout_ms);
            }
            println!(
                "BENCH {site} ({elements} elements) {label}: style {:.2} ms, layout {:.2} ms",
                median(style),
                median(layout)
            );
        };
        report("first", &mut |_, native| {
            *native = NativeDocument::new(doc.clone())
        });
        report("full", &mut |_, native| native.invalidate());
        // Onto a link and off it again.
        report("pointer", &mut |i, _| {
            let _ = doc.borrow_mut().set_hover((i % 2 == 0).then_some(target));
        });
        report("one attribute", &mut |i, _| {
            let mut doc = doc.borrow_mut();
            let name = html5ever::QualName::new(None, html5ever::ns!(), "data-bench".into());
            let _ = doc.mutate().set_attribute(target, name, &i.to_string());
        });
    }
}
