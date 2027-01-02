//! What ranges, live collections and tree changes give back, in the words of the DOM standard.
mod support;
use serde_json::Value;

/// Runs `checks`, a list of `[what, got, wanted]`, in a page with `<body>` set to `html`.
fn compare(html: &'static str, checks: &str) {
    let server = support::Server::new(move |_| support::Reply::html(html));
    let engine = support::engine();
    let mut view = support::open(&engine, &server.url("localhost", "/"));
    let script = format!(
        r##"(() => {{
            const $ = (selector) => document.querySelector(selector);
            const html = (node) => {{ const box = document.createElement("div"); box.append(node); return box.innerHTML; }};
            const range = (a, b, c, d) => {{ const r = document.createRange(); r.setStart(a, b); r.setEnd(c, d); return r; }};
            const error = (run) => {{ try {{ run(); return "none"; }} catch (e) {{ return e.name; }} }};
            return [{checks}].filter(([, got, wanted]) => JSON.stringify(got) !== JSON.stringify(wanted));
        }})()"##
    );
    let wrong: Value = serde_json::from_str(&view.evaluate_json(&script).unwrap()).unwrap();
    assert_eq!(wrong, serde_json::json!([]), "[what, got, wanted]");
}

#[test]
fn copying_a_range_keeps_the_elements_around_the_text() {
    compare(
        "<div id=a><p>one <b id=b>two</b></p><hr><p id=p>three <i>four</i> five</p></div>",
        r##"
        ["whole children", html(range($("#a"), 1, $("#a"), 2).cloneContents()), "<hr>"],
        ["inside text", html(range($("#b").firstChild, 1, $("#b").firstChild, 2).cloneContents()), "w"],
        ["across elements", html(range($("#b").firstChild, 1, $("#p").firstChild, 5).cloneContents()),
            '<p><b id="b">wo</b></p><hr><p id="p">three</p>'],
        ["the text", range($("#b").firstChild, 1, $("#p"), 2).toString(), "wothree four"],
        ["the text of elements", range($("#a"), 0, $("#a"), 2).toString(), "one two"],
        ["the page is unchanged", $("#a").textContent, "one twothree four five"],
        "##,
    );
}

#[test]
fn cutting_a_range_leaves_the_rest_of_its_elements() {
    compare(
        "<div id=a><p>one <b id=b>two</b></p><hr id=h><p id=p>three <i>four</i> five</p></div>",
        r##"
        ...(() => {
            const rule = $("#h"), r = range($("#b").firstChild, 1, $("#p").firstChild, 5), cut = r.extractContents();
            return [
                ["the nodes move", cut.querySelector("hr") === rule, true],
                ["cut", html(cut), '<p><b id="b">wo</b></p><hr id="h"><p id="p">three</p>'],
                ["left", $("#a").innerHTML, '<p>one <b id="b">t</b></p><p id="p"> <i>four</i> five</p>'],
                ["the range", [r.collapsed, r.startContainer === $("#a"), r.startOffset], [true, true, 1]],
            ];
        })(),
        ...(() => {
            const r = range($("#p"), 0, $("#p").lastChild, 3);
            r.deleteContents();
            return [["deleted", $("#p").innerHTML, "ve"], ["at the start", [r.startContainer === $("#p"), r.startOffset], [true, 0]]];
        })(),
        ...(() => {
            const mark = document.createElement("mark"), text = $("#p").firstChild;
            range(text, 0, text, 1).surroundContents(mark);
            return [["surrounded", $("#p").innerHTML, "<mark>v</mark>e"],
                ["part of an element", error(() => range(mark.firstChild, 0, $("#p").lastChild, 1).surroundContents(mark)), "InvalidStateError"]];
        })(),
        "##,
    );
}

#[test]
fn collections_follow_the_tree_through_any_change() {
    compare(
        "<ul id=l><li>1<li>2</ul><select id=s><option>a<optgroup><option id=o>b</optgroup></select>",
        r##"
        ...(() => {
            const list = $("#l"), children = list.children, items = document.getElementsByTagName("li");
            const sizes = () => [children.length, items.length, list.childElementCount];
            const out = [["start", sizes(), [2, 2, 2]]];
            const step = (what, run, wanted) => { run(); out.push([what, sizes(), wanted]); };
            step("attribute", () => { list.className = "x"; children[0].id = "y"; }, [2, 2, 2]);
            step("insert", () => list.insertBefore(document.createElement("li"), list.firstChild), [3, 3, 3]);
            step("remove", () => children[1].remove(), [2, 2, 2]);
            step("innerHTML", () => { list.innerHTML = "x<li>1</li><!--c--><li>2</li><li>3</li>y"; }, [3, 3, 3]);
            out.push(["first and last", [list.firstElementChild.textContent, list.lastElementChild.textContent], ["1", "3"]]);
            step("textContent", () => { list.textContent = "x"; }, [0, 0, 0]);
            out.push(["nothing", [list.firstElementChild, list.lastElementChild], [null, null]]);
            return out;
        })(),
        ["option index", [$("#o").index, $("#s").options[0].index, new Option("x").index], [1, 0, 0]],
        "##,
    );
}

#[test]
fn a_node_cannot_be_put_into_itself() {
    compare(
        "<div id=a><p id=p></p></div><div id=h></div><template id=t></template>",
        r##"
        ["itself", error(() => $("#p").append($("#p"))), "HierarchyRequestError"],
        ["its child", error(() => $("#p").append($("#a"))), "HierarchyRequestError"],
        ["its shadow tree", error(() => $("#h").attachShadow({ mode: "closed" }).append($("#h"))), "HierarchyRequestError"],
        ["its template content", error(() => $("#t").content.append($("#t"))) !== "none", true],
        ["unchanged", $("#a").innerHTML, '<p id="p"></p>'],
        "##,
    );
}

#[test]
fn a_range_has_the_rectangles_of_its_text() {
    compare(
        "<body style='margin:0;font:20px monospace'><div id=a style='width:600px'>abcd<b id=b>efgh</b></div><div id=e style='width:50px;height:30px'></div>",
        r##"
        ...(() => {
            const text = $("#a").firstChild, bold = $("#b").getBoundingClientRect(), inside = $("#b").firstChild;
            const box = (r) => [r.left, r.right].map(Math.round), width = Math.round(bold.left);
            const all = range(text, 0, text, 4).getBoundingClientRect(), caret = range(text, 2, text, 2).getClientRects();
            return [
                ["seen", width > 20, true],
                ["an inline element", $("#b").getClientRects().length, 1],
                ["a whole text", [box(all), all.height > 0], [[0, width], true]],
                ["half of it", box(range(text, 2, text, 4).getBoundingClientRect()), [Math.round(width / 2), width]],
                ["text in an element", box(range(inside, 0, inside, 4).getBoundingClientRect()), box(bold)],
                ["a caret", [caret.length, box(caret[0])], [1, [Math.round(width / 2), Math.round(width / 2)]]],
                ["text and an element", box(range(text, 0, $("#a"), 2).getBoundingClientRect()), [0, Math.round(bold.right)]],
                ["an empty element", box(range(document.body, 1, document.body, 2).getBoundingClientRect()), [0, 50]],
                ["inside an empty element", box(range($("#e"), 0, $("#e"), 0).getBoundingClientRect()), [0, 50]],
            ];
        })(),
        "##,
    );
}
