//! Pages whose cost once doubled with every level or grew with the square of their size. Each
//! would need minutes (or run into the script deadline) if that came back; now all are short,
//! so no time is measured here.
mod support;

/// Lays out `html` and runs `script` in it, which must give `wanted`.
fn finishes(name: &str, html: String, script: &str, wanted: &str) {
    let html: &'static str = html.leak();
    let server = support::Server::new(move |_| support::Reply::html(html));
    let engine = support::engine();
    let mut view = support::open(&engine, &server.url("localhost", "/"));
    let got = view.evaluate_json(script);
    assert_eq!(got.as_deref(), Ok(wanted), "{name}");
}
fn nested(open: &str) -> String {
    format!("<!doctype html><div id=l>{}x</div>", open.repeat(40))
}

#[test]
fn deeply_nested_layouts() {
    for style in [
        "flex;flex-direction:column",
        "flex",
        "grid",
        "inline-block",
        "table",
    ] {
        finishes(
            style,
            nested(&format!("<div style='display:{style}'>")),
            "l.offsetHeight > 0",
            "true",
        );
    }
}
#[test]
fn custom_properties_that_double_forty_times() {
    let steps: String = (1..=40)
        .map(|i| format!("--a{i}:var(--a{0}) var(--a{0});", i - 1))
        .collect();
    finishes(
        "doubling",
        format!("<!doctype html><style>:root{{--a0:lol;{steps}}}</style><div id=l>x</div>"),
        "getComputedStyle(l).getPropertyValue('--a3') + getComputedStyle(l).getPropertyValue('--a40')",
        "\"lol lol lol lol lol lol lol lol\"",
    );
}
#[test]
fn many_children_moved_and_restyled() {
    let list = format!("<!doctype html><div id=l>{}</div>", "<p>r</p>".repeat(800));
    for (name, script, wanted) in [
        (
            "insert before the first",
            "{const p=[...l.children];for(const c of p)l.insertBefore(c,l.firstChild);l.firstChild===p.at(-1)}",
            "true",
        ),
        (
            "set every class",
            "for(const c of l.children)c.className='x';l.children.length",
            "800",
        ),
        (
            "delete a range",
            "{const r=document.createRange();r.selectNodeContents(l);const s=r.toString().length;r.deleteContents();s+l.childNodes.length}",
            "800",
        ),
    ] {
        finishes(name, list.clone(), script, wanted);
    }
    finishes(
        "options",
        format!(
            "<!doctype html><select id=l>{}</select>",
            "<option>a".repeat(800)
        ),
        "{let n=0;for(let i=0;i<l.options.length;i++)n+=l.options[i].index;n}",
        "319600",
    );
}
#[test]
fn positions_counted_from_the_end() {
    finishes(
        "nth-last-child",
        format!(
            "<!doctype html><style>p{{margin:0;height:1px}}p:nth-last-child(2n+1){{height:3px}}p:nth-of-type(1500n){{height:0}}</style><div id=l>{}</div>",
            "<p></p>".repeat(1500)
        ),
        "l.offsetHeight",
        "2997",
    );
}
