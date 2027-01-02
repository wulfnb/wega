//! The members of elements, controls, events and `window` that pages rely on, as the HTML
//! standard describes them. Each page script returns a list of `[what, got, wanted]`.
mod support;
use serde_json::Value;

/// Opens `html` and compares every pair that `checks` lists.
fn compare(html: &'static str, checks: &str) {
    let server = support::Server::new(move |_| support::Reply::html(html));
    let engine = support::engine();
    let mut view = support::open(&engine, &server.url("localhost", "/dir/page?q"));
    let script = format!(
        r##"(() => {{
            const $ = (selector) => document.querySelector(selector);
            const make = (html) => {{
                const box = document.createElement("div");
                box.innerHTML = html;
                document.body.append(box);
                return box.firstElementChild;
            }};
            const error = (run) => {{ try {{ run(); return "none"; }} catch (e) {{ return e.name; }} }};
            const wrong = [], is = (what, got, wanted) => {{
                if (JSON.stringify(got) !== JSON.stringify(wanted)) wrong.push([what, got ?? String(got), wanted]);
            }};
            {checks}
            return wrong;
        }})()"##
    );
    let wrong: Value = serde_json::from_str(&view.evaluate_json(&script).unwrap()).unwrap();
    assert_eq!(wrong, serde_json::json!([]), "[what, got, wanted]");
}

#[test]
fn a_list_always_shows_and_submits_one_option() {
    compare(
        "<form id=f><select name=s id=s><option disabled>-<option value=a>A<option>  B  b </select></form>",
        r##"
        const s = $("#s"), sent = () => [...new FormData($("#f"))];
        is("the first enabled option", [s.value, s.selectedIndex, sent()], ["a", 1, [["s", "a"]]]);
        s.selectedIndex = 2;
        is("chosen", [s.value, s.options.selectedIndex, sent()], ["B b", 2, [["s", "B b"]]]);
        s.value = "no such option";
        is("nothing", [s.value, s.selectedIndex, sent()], ["", -1, []]);
        s.add(new Option("C", "c", false, true), 0);
        is("added", [s.value, s.length, s.options[0].text], ["c", 4, "C"]);
        s.remove(0);
        is("the chosen option is removed", s.value, "a");
        s.options.length = 2;
        is("shortened", [s.length, s.type, s[1].value], [2, "select-one", "a"]);
        $("#f").reset();
        is("reset", s.value, "a");
        const many = make("<select multiple><option selected>1<option>2<option selected>3</select>");
        is("multiple", [...many.selectedOptions].map((o) => o.value), ["1", "3"]);
        is("list box", make("<select size=3><option>1</select>").selectedIndex, -1);
        "##,
    );
}

#[test]
fn what_is_typed_is_not_the_attribute() {
    compare(
        "<form id=f><input id=i value=first><textarea id=t>text</textarea><input type=radio name=r id=r1 checked><input type=radio name=r id=r2></form>",
        r##"
        const i = $("#i"), t = $("#t");
        i.value = "second"; t.value = "changed";
        is("changed", [i.value, i.getAttribute("value"), i.defaultValue], ["second", "first", "first"]);
        is("textarea", [t.value, t.defaultValue, t.textLength], ["changed", "text", 7]);
        $("#r2").checked = true;
        is("one radio button of a group", [$("#r1").checked, $("#r2").checked], [false, true]);
        i.setAttribute("value", "third");
        is("the attribute no longer matters", i.value, "second");
        $("#f").reset();
        is("reset", [i.value, t.value, $("#r1").checked, $("#r2").checked], ["third", "text", true, false]);
        is("where libraries look", typeof Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set, "function");
        is("other elements", ["value" in document.body, "checked" in document.body, "placeholder" in document.body], [false, false, false]);
        "##,
    );
}

#[test]
fn inputs_clean_their_value_and_count_in_steps() {
    compare(
        "<body>",
        r##"
        const input = (type, value, rest = "") => make(`<input type=${type} value="${value}" ${rest}>`);
        const value = (...args) => input(...args).value;
        is("line breaks", value("text", "a\nb"), "ab");
        is("email", value("email", " a@b.c "), "a@b.c");
        is("number", [value("number", "abc"), value("number", "-1.5e3")], ["", "-1.5e3"]);
        is("range", [value("range", ""), value("range", "500"), value("range", "33", "min=0 step=10")], ["50", "100", "30"]);
        is("color", [value("color", "red"), value("color", "#ABCDEF")], ["#000000", "#abcdef"]);
        is("date", [value("date", "2026-02-29"), value("date", "2028-02-29")], ["", "2028-02-29"]);
        is("week", [value("week", "2026-W53"), value("week", "2027-W53")], ["2026-W53", ""]);
        is("checkbox", make("<input type=checkbox>").value, "on");
        is("unknown type", input("nonsense", "").type, "text");
        const up = (e, n) => { e.stepUp(n); return e.value; }, down = (e) => { e.stepDown(); return e.value; };
        is("step", [up(input("number", "5", "min=1 step=2")), up(input("number", "9", "max=10"), 5), down(input("number", "0", "min=0"))], ["7", "10", "0"]);
        is("between steps", up(input("number", "4", "min=1 step=2")), "5");
        is("fractions", up(input("number", "0.2", "step=0.1")), "0.3");
        is("next day", up(input("date", "2027-02-28")), "2027-03-01");
        is("next minute", up(input("time", "23:58")), "23:59");
        is("next month", up(input("month", "2026-12")), "2027-01");
        is("next week", up(input("week", "2026-W53")), "2027-W01");
        is("as a number", [input("date", "1970-01-02").valueAsNumber, input("time", "00:01").valueAsNumber], [86400000, 60000]);
        is("as a date", input("month", "2026-05").valueAsDate.toISOString(), "2026-05-01T00:00:00.000Z");
        const field = input("text", "abcdef");
        field.setRangeText("X", 1, 3);
        is("replaced text", field.value, "aXdef");
        field.setSelectionRange(1, 2, "backward");
        is("selection", [field.selectionStart, field.selectionEnd, field.selectionDirection], [1, 2, "backward"]);
        is("no text", [input("number", "1").selectionStart, error(() => input("number", "1").setSelectionRange(0, 1))], [null, "InvalidStateError"]);
        is("sizes", [field.maxLength, field.size, make("<textarea>").rows], [-1, 20, 2]);
        is("bad sizes", [error(() => { field.maxLength = -2; }), error(() => { field.size = 0; })], ["IndexSizeError", "IndexSizeError"]);
        "##,
    );
}

#[test]
fn forms_find_their_controls_and_labels() {
    compare(
        "<form id=f name=login><label id=l>Name <input name=user></label><input type=radio name=c value=1><input type=radio name=c value=2 checked></form><input form=f name=outside>",
        r##"
        const f = $("#f");
        is("by name", [f.user.name, f.outside.name, f[0].name, f.c.value, f.nothing], ["user", "outside", "user", "2", undefined]);
        is("elements", [f.length, [...f].length, f.elements.user === f.user], [4, 4, true]);
        is("still an element", [f instanceof HTMLElement, f instanceof HTMLFormElement, typeof f.submit, f.method], [true, true, "function", "get"]);
        is("label", [$("#l").control === f.user, f.user.labels.length, f.user.labels[0] === $("#l")], [true, 1, true]);
        is("form flags", [f.noValidate, f.autocomplete, f.enctype], [false, "on", "application/x-www-form-urlencoded"]);
        "##,
    );
}

#[test]
fn elements_mirror_their_attributes() {
    compare(
        "<body>",
        r##"
        const odd = make("<p @click=a :b=c [z]=2 data-é=3></p>");
        is("any attribute name", [...odd.attributes].map((a) => a.name), ["@click", ":b", "[z]", "data-é"]);
        is("value of such a name", odd.attributes[0].value, "a");
        is("tab order", [odd.tabIndex, make("<a href=x>").tabIndex, make("<p tabindex=3>").tabIndex], [-1, 0, 3]);
        is("flags", [odd.hidden, make("<p hidden>").hidden, odd.draggable, make("<img>").draggable], [false, true, false, true]);
        is("inherited", [make("<div translate=no spellcheck=false><p></div>").firstChild.translate, odd.spellcheck], [false, true]);
        odd.ariaLabel = "x"; is("aria", [odd.getAttribute("aria-label"), odd.ariaHidden, odd.role], ["x", null, null]);
        odd.ariaLabel = null; is("aria removed", odd.hasAttribute("aria-label"), false);
        const base = location.origin + "/dir/";
        const link = make("<a href=x download=f>t</a>");
        is("link", [String(link), link.download, link.text, link.pathname], [base + "x", "f", "t", "/dir/x"]);
        is("addresses", [make("<img src=a.png>").src, make("<video src=b.mp4>").src, make("<img>").src], [base + "a.png", base + "b.mp4", ""]);
        const image = make("<img alt=q width=5 height=6>");
        is("image", [image.alt, image.width, image.height, image.loading, image.crossOrigin], ["q", 5, 6, "eager", null]);
        is("list numbers", [make("<ol start=3>").start, make("<ol><li value=4></ol>").firstChild.value], [3, 4]);
        is("progress", [make("<progress value=1 max=4>").position, make("<progress>").position, make("<meter value=7 max=5>").value], [0.25, -1, 5]);
        is("media", [make("<video>").paused, make("<video>").volume, make("<video>").readyState, make("<video>").buffered.length], [true, 1, 0, 0]);
        is("visible", [odd.checkVisibility(), make("<p style=display:none>").checkVisibility()], [true, false]);
        const svg = make("<svg class=a viewBox='0 0 1 2'><path/></svg>");
        is("svg", [svg.className.baseVal, svg.viewBox.baseVal.height, svg instanceof SVGSVGElement, svg.firstChild.ownerSVGElement === svg], ["a", 2, true, true]);
        "##,
    );
}

#[test]
fn window_document_and_events_are_complete() {
    compare(
        "<!doctype html><body>",
        r##"
        is("document", [document.referrer, document.scrollingElement === document.documentElement, document.dir], ["", true, ""]);
        is("window", [origin === location.origin, closed, opener, outerWidth === innerWidth, typeof visualViewport.scale], [true, false, null, true, "number"]);
        is("history", history.scrollRestoration, "auto");
        is("navigator", [navigator.plugins.length, navigator.pdfViewerEnabled, navigator instanceof Navigator], [0, false, true]);
        const key = new KeyboardEvent("keydown", { key: "a", keyCode: 65, shiftKey: true });
        is("key", [key.keyCode, key.which, key.getModifierState("Shift"), key instanceof UIEvent], [65, 65, true, true]);
        is("pointer", [new PointerEvent("x").pointerType, new MouseEvent("x").which], ["", 1]);
        const old = document.createEvent("MouseEvents");
        old.initMouseEvent("click", true, true, window, 1, 0, 0, 7, 8);
        is("old events", [old.type, old.bubbles, old.clientX, old instanceof MouseEvent], ["click", true, 7, true]);
        is("escape", [CSS.escape("1a"), CSS.escape("-1"), CSS.escape("-"), CSS.escape("a.b é")], ["\\31 a", "-\\31 ", "\\-", "a\\.b\\ é"]);
        is("no pointer is down", error(() => document.body.setPointerCapture(1)), "NotFoundError");
        window.status = "mine"; is("own variable", window.status, "mine");
        "##,
    );
}

#[test]
fn a_tree_walker_skips_what_its_filter_rejects() {
    compare(
        "<div id=r><p><b></b></p><i><u></u></i><s></s></div>",
        r##"
        const walk = (answer, step, start) => {
            const walker = document.createTreeWalker($("#r"), NodeFilter.SHOW_ELEMENT, (n) => answer[n.localName] ?? NodeFilter.FILTER_ACCEPT);
            if (start) walker.currentNode = $(start);
            const seen = [];
            while (walker[step]()) seen.push(walker.currentNode.localName);
            return seen.join();
        };
        const { FILTER_REJECT: no, FILTER_SKIP: skip } = NodeFilter;
        is("all", walk({}, "nextNode"), "p,b,i,u,s");
        is("rejected with its content", walk({ p: no }, "nextNode"), "i,u,s");
        is("skipped without its content", walk({ p: skip }, "nextNode"), "b,i,u,s");
        is("backwards", walk({ i: no }, "previousNode", "s"), "b,p,div");
        is("siblings", walk({ i: skip }, "nextSibling", "p"), "u,s");
        is("first child", walk({ p: skip }, "firstChild"), "b");
        "##,
    );
}

#[test]
fn a_placeholder_shows_while_nothing_is_typed() {
    compare(
        "<style>input:placeholder-shown{width:50px}input{width:90px;padding:0;border:0}</style><input id=i placeholder=Name><textarea id=t placeholder=x></textarea>",
        r##"
        const i = $("#i"), t = $("#t"), state = () => [i.matches(":placeholder-shown"), i.offsetWidth];
        is("empty", state(), [true, 50]);
        i.value = "Ann";
        is("filled by script", [state(), i.hasAttribute("value")], [[false, 90], false]);
        i.value = "";
        is("emptied", state(), [true, 50]);
        t.value = "x";
        is("textarea", t.matches(":placeholder-shown"), false);
        "##,
    );
}
