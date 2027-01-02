//! Document-realm Web APIs (`src/dom/platform.js`, Deno's extensions) and honest feature
//! detection: what does not work must not be reported as available.
mod support;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use wega_engine::{Engine, View};

fn open(body: &'static str) -> (support::Server, Engine, View) {
    let server = support::Server::new(move |_| support::Reply::html(body));
    let engine = support::engine();
    let view = support::open(&engine, &server.url("localhost", "/"));
    (server, engine, view)
}
fn js(view: &mut View, body: &str) -> Value {
    let raw = view
        .evaluate_json(&format!("(() => {{ {body} }})()"))
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}
/// Run an async body and wait for its result.
fn run(view: &mut View, body: &str) -> Value {
    js(
        view,
        &format!(
            "globalThis.__out = null; (async () => {{ {body} }})().then(v => __out = [v], e => __out = [String(e)]);"
        ),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        view.poll();
        let value = js(view, "return globalThis.__out");
        if let Some(result) = value.as_array() {
            return result[0].clone();
        }
        assert!(Instant::now() < deadline, "timeout: {:?}", view.notices);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn inner_text_follows_rendering() {
    let (_server, _engine, mut view) = open(
        "<div id=a>  one <b>two</b>\n three<br>four<p>para</p><span style='display:none'>no</span><script>1</script>\
         <div>five</div><span style='visibility:hidden'>hid</span></div><pre id=b>x\n  y</pre>\
         <table id=t><tbody><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></tbody></table>\
         <div id=h style='display:none'>raw <i>text</i></div>",
    );
    assert_eq!(
        js(
            &mut view,
            "return ['a','b','t','h'].map(id => document.getElementById(id).innerText)"
        ),
        json!([
            "one two three\nfour\n\npara\n\nfive",
            "x\n  y",
            "1\t2\n3\t4",
            "raw text"
        ])
    );
    assert_eq!(
        js(&mut view, "a.innerText = 'x <y>\\nz'; return a.innerHTML"),
        json!("x &lt;y&gt;<br>z")
    );
}

#[test]
fn dom_parser_and_xml_serializer() {
    let (_server, _engine, mut view) = open("<p>page</p>");
    assert_eq!(
        js(&mut view, "const d = new DOMParser().parseFromString('<!doctype html><html lang=de><head><title>T</title></head><body class=c><p>hi<script>globalThis.ran=1</script></body></html>', 'text/html');
            return [d.title, d.documentElement.lang || d.documentElement.getAttribute('lang'), d.body.className, d.querySelector('p').textContent.slice(0,2), d !== document, typeof ran, d.contentType]"),
        json!(["T", "de", "c", "hi", true, "undefined", "text/html"])
    );
    assert_eq!(
        js(
            &mut view,
            r#"const x = new DOMParser().parseFromString('<?xml version="1.0"?><r xmlns="urn:a" xmlns:b="urn:b"><b:Item n="1 &amp; 2">t&#65;</b:Item><!--c--><e/></r>', 'application/xml');
            const i = x.documentElement.firstChild;
            return [x.documentElement.namespaceURI, i.namespaceURI, i.localName, i.getAttribute('n'), i.textContent, x.documentElement.childNodes.length, new XMLSerializer().serializeToString(x)]"#
        ),
        json!([
            "urn:a",
            "urn:b",
            "Item",
            "1 & 2",
            "tA",
            3,
            "<r xmlns=\"urn:a\" xmlns:b=\"urn:b\"><b:Item n=\"1 &amp; 2\">tA</b:Item><!--c--><e/></r>"
        ])
    );
    for bad in [
        "<a><b></a>",
        "<a x=1/>",
        "<a>&nope;</a>",
        "",
        "<a/><b/>",
        "<p:a/>",
    ] {
        assert_eq!(
            js(
                &mut view,
                &format!(
                    "return new DOMParser().parseFromString({}, 'text/xml').getElementsByTagName('parsererror').length",
                    json!(bad)
                )
            ),
            json!(1),
            "{bad}"
        );
    }
    assert_eq!(
        js(
            &mut view,
            "const d = document.createElement('div'); d.innerHTML = 'a<br>&amp;'; return new XMLSerializer().serializeToString(d)"
        ),
        json!("<div xmlns=\"http://www.w3.org/1999/xhtml\">a<br />&amp;</div>")
    );
}

#[test]
fn tables_options_and_dialogs() {
    let (_server, _engine, mut view) = open(
        "<table id=t><tfoot><tr><td>f</td></tr></tfoot><tbody><tr><td>1</td><td colspan=3>2</td></tr></tbody></table>\
         <dialog id=d><button id=ok>ok</button></dialog><details id=e><summary>s</summary></details>",
    );
    assert_eq!(
        js(&mut view, "const r = t.insertRow(1); r.insertCell().textContent = 'n'; const head = t.createTHead();
            return [t.rows.length, t.rows === t.rows, t.rows[0].cells.length, t.rows[0].cells[1].colSpan, r.rowIndex, t.tBodies.length, head === t.tHead, t.rows[2].textContent]"),
        json!([3, true, 2, 3, 1, 1, true, "f"])
    );
    assert_eq!(
        js(
            &mut view,
            "const o = new Option('text', 'v', true, true); return [o instanceof HTMLOptionElement, o.text, o.value, o.selected]"
        ),
        json!([true, "text", "v", true])
    );
    assert_eq!(
        js(&mut view, "e.open = true; d.showModal(); const shown = [d.open, d.offsetHeight > 0, document.activeElement === ok, e.hasAttribute('open')];
            let again = ''; try { d.show() } catch (x) { again = x.name } d.close('r'); return [...shown, again, d.open, d.returnValue, d.outerHTML.includes('wega')]"),
        json!([true, true, true, true, "InvalidStateError", false, "r", false])
    );
}

#[test]
fn files_idle_callbacks_and_compression() {
    let (_server, _engine, mut view) = open("<p>page</p>");
    assert_eq!(
        run(
            &mut view,
            "return await new Promise(r => { const f = new FileReader(); f.onload = () => r(f.result); f.readAsDataURL(new Blob(['hi'], {type:'text/plain'})); })"
        ),
        json!("data:text/plain;base64,aGk=")
    );
    assert_eq!(
        run(
            &mut view,
            "return await new Promise(r => requestIdleCallback(d => r([d.didTimeout, d.timeRemaining() > 0])))"
        ),
        json!([false, true])
    );
    assert_eq!(
        run(
            &mut view,
            "const s = new Blob(['squash']).stream().pipeThrough(new CompressionStream('gzip')).pipeThrough(new DecompressionStream('gzip')); return await new Response(s).text()"
        ),
        json!("squash")
    );
    assert_eq!(
        js(&mut view, "return new DOMMatrix().translate(3, 4).e"),
        json!(3)
    );
}

#[test]
fn performance_entries_and_observer() {
    let (_server, _engine, mut view) = open("<p>page</p>");
    assert_eq!(
        js(
            &mut view,
            "const n = performance.getEntriesByType('navigation')[0]; return [n.responseStart, n.type, performance.timing.navigationStart > 0, performance.getEntriesByType('mark').length]"
        ),
        json!([0, "navigate", true, 0])
    );
    assert_eq!(
        run(
            &mut view,
            "return await new Promise(r => { new PerformanceObserver(l => r(l.getEntries().map(e => e.name))).observe({entryTypes:['mark']}); performance.mark('m'); })"
        ),
        json!(["m"])
    );
}

#[test]
fn missing_features_are_reported_as_missing() {
    let (_server, _engine, mut view) = open("<canvas id=c></canvas><video id=v></video>");
    assert_eq!(
        js(
            &mut view,
            "return ['video/mp4','video/webm','audio/wav'].map(t => v.canPlayType(t))"
        ),
        json!(["", "", ""])
    );
    assert_eq!(
        js(
            &mut view,
            "v.src = 'file:///etc/hostname'; return [v.error?.code, c.getContext('webgl'), c.getContext('webgl2'), new OffscreenCanvas(1,1).getContext('webgl'), !!c.getContext('2d')]"
        ),
        json!([4, null, null, null, true])
    );
    assert_eq!(
        js(
            &mut view,
            "return [['transition','all 1s'],['animation-name','x'],['container-type','size'],['column-count','2'],['-webkit-transition','all 1s'],['display','grid'],['color','red'],['--x','1']].map(([p,v]) => CSS.supports(p, v))"
        ),
        json!([false, false, false, false, false, true, true, true])
    );
    assert_eq!(
        js(
            &mut view,
            "return [CSS.supports('(transition: all 1s)'), CSS.supports('not (container-type: size)'), 'transition' in document.body.style]"
        ),
        json!([false, true, false])
    );
    // The declaration itself still round-trips.
    assert_eq!(
        js(
            &mut view,
            "document.body.style.columnCount = '2'; return document.body.style.columnCount"
        ),
        json!("2")
    );
    // Responses arrive whole, so a live event stream would stay silent.
    assert_eq!(
        js(&mut view, "return 'EventSource' in window"),
        json!(false)
    );
    assert_eq!(
        run(
            &mut view,
            "return await navigator.mediaDevices.getUserMedia({video:true}).catch(e => e.name)"
        ),
        json!("NotFoundError")
    );
}

/// Both once took exponential or quadratic time; the script limit turns that into a failure.
#[test]
fn large_documents_are_parsed_and_read_in_reasonable_time() {
    let (_server, _engine, mut view) = open("<div id=big></div>");
    assert_eq!(
        js(
            &mut view,
            "const html = '<!--a-->'.repeat(200);
            const plain = new DOMParser().parseFromString(html + '<p>x', 'text/html');
            const tagged = new DOMParser().parseFromString('<!doctype html>\\n' + html + '<html lang=de><p>y', 'text/html');
            return [plain.querySelector('p').textContent, tagged.documentElement.getAttribute('lang')]"
        ),
        json!(["x", "de"])
    );
    assert_eq!(
        js(
            &mut view,
            "big.innerHTML = '<i>word </i> '.repeat(1000); const text = big.innerText; return [text.length, text.slice(0, 11), text.endsWith('word')]"
        ),
        json!([4999, "word word w", true])
    );
}

const FONT: &[u8] = include_bytes!("../../vendor/blitz/blitz-dom/assets/moz-bullet-font.otf");

/// A server with a font file, and a page whose style sheet is `css`.
fn open_with_fonts(css: &'static str) -> (support::Server, Engine, View) {
    let server = support::Server::new(move |request| match request.path.as_str() {
        "/" => support::Reply::html(&format!(
            "<style>{css}</style><span id=web style='font:40px Web'>\u{2022}</span>\
             <span id=two style='font:40px Two'>\u{2022}</span><span id=none style='font:40px None'>\u{2022}</span>"
        )),
        "/slow.otf" => {
            std::thread::sleep(Duration::from_millis(200));
            support::Reply::ok("font/otf", FONT)
        }
        "/font.otf" => support::Reply::ok("font/otf", FONT),
        // Later than the other fonts, so that its second source is a request of its own.
        "/missing.woff2" => support::Reply::ok("text/html", "missing")
            .status("404 Not Found")
            .delay(Duration::from_millis(150)),
        _ => support::Reply::ok("text/html", "missing").status("404 Not Found"),
    });
    let engine = support::engine();
    let view = support::open(&engine, &server.url("localhost", "/"));
    (server, engine, view)
}
const WIDTHS: &str = "const w = id => document.getElementById(id).getBoundingClientRect().width;";

#[test]
fn fonts_ready_waits_for_the_font_files() {
    let (_server, _engine, mut view) =
        open_with_fonts("@font-face{font-family:Web;src:url(/slow.otf);font-weight:400}");
    assert_eq!(
        run(
            &mut view,
            &format!(
                "{WIDTHS} const events = []; const before = [document.fonts.status, document.fonts.check('40px Web'), w('web') === w('none')];
                 document.fonts.onloadingdone = e => events.push(e.type, e.fontfaces.length);
                 const set = await document.fonts.ready; await new Promise(r => setTimeout(r, 20));
                 const [face] = set;
                 return [before, set === document.fonts, set.status, set.check('40px Web'), set.size, face.family, face.weight,
                         face.status, (await face.loaded) === face, w('web') === w('none'), events]"
            )
        ),
        json!([["loading", false, true], true, "loaded", true, 1, "Web", "400", "loaded", true, false, ["loadingdone", 1]])
    );
}

#[test]
fn web_fonts_try_every_source_and_share_files() {
    let (server, _engine, mut view) = open_with_fonts(
        "@font-face{font-family:Web;src:url(/missing.woff2) format('woff2'),url(/font.otf)}\
         @font-face{font-family:Two;src:url(/font.otf)}@font-face{font-family:Bad;src:url(/missing.otf)}",
    );
    assert_eq!(
        run(
            &mut view,
            &format!(
                "{WIDTHS} await document.fonts.ready;
                 const error = await document.fonts.load('12px Bad').catch(e => e.name);
                 return [[...document.fonts].map(f => f.status), w('web') === w('none'), w('two') === w('web'), error]"
            )
        ),
        json!([["loaded", "loaded", "error"], false, true, "NetworkError"])
    );
    assert_eq!(server.requests("/missing.woff2").len(), 1);
}

#[test]
fn script_loads_fonts_from_urls_and_buffers() {
    let (_server, _engine, mut view) = open_with_fonts("");
    assert_eq!(
        run(
            &mut view,
            &format!(
                "{WIDTHS} await document.fonts.ready; const none = w('none'), out = [document.fonts.size, w('web') === none];
                 const web = new FontFace('Web', 'url(/slow.otf)', {{ weight: '400' }}); out.push(web.status);
                 const loading = web.load(); out.push(web.status, (await loading) === web, web.status);
                 document.fonts.add(web); out.push(document.fonts.has(web), w('web') === none);
                 const bytes = await (await fetch('/font.otf')).arrayBuffer();
                 const two = await new FontFace('Two', bytes).loaded; out.push(two.status, w('two') === w('web'));
                 const name = e => e.name;
                 out.push(await new FontFace('A', 'url(/missing.otf)').load().catch(name),
                          await new FontFace('B', 'nonsense').load().catch(name),
                          await new FontFace('C', new ArrayBuffer(8)).loaded.catch(name),
                          await document.fonts.load('nonsense').catch(name));
                 document.fonts.delete(web); out.push(document.fonts.size);
                 return out"
            )
        ),
        json!([0, true, "unloaded", "loading", true, "loaded", true, false, "loaded", true,
            "NetworkError", "SyntaxError", "NetworkError", "SyntaxError", 0])
    );
}
