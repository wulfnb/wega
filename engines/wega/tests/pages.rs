use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use wega_engine::{Engine, Limits, NetworkPolicy, Url};
fn page(limits: Limits) -> wega_engine::View {
    Engine::new(
        limits,
        NetworkPolicy {
            allow_loopback: true,
            ..Default::default()
        },
        Arc::new(|| {}),
    )
    .unwrap()
    .create_view(Url::parse("about:blank").unwrap())
    .unwrap()
}
#[test]
fn document_titles_collapse_html_whitespace_but_preserve_nonbreaking_spaces() {
    let mut view = page(Limits::default());
    view.set_html("<title>\n    Rust\t Programming\r\n Language&nbsp;!  </title>")
        .unwrap();
    assert_eq!(view.title(), "Rust Programming Language\u{a0}!");
    assert_eq!(
        view.evaluate_json("document.title").unwrap(),
        "\"Rust Programming Language\u{a0}!\""
    );
    view.evaluate("document.title='  Updated\\n title  '")
        .unwrap();
    assert_eq!(view.title(), "Updated title");
}
#[test]
fn frames_are_real_contexts_and_no_longer_report_a_compatibility_gap() {
    let mut view = page(Limits::default());
    view.set_html("<iframe id=f style='display:none'></iframe><iframe width=1 height=1></iframe>")
        .unwrap();
    view.poll();
    view.paint(300, 200, 1.0, 1.0, false).unwrap();
    assert!(view.compatibility.is_none());
    // A display:none frame still owns a browsing context (it can run script and receive
    // messages) but never paints; a visible frame composites its own document.
    assert_eq!(view.child_frames().len(), 2);
    view.evaluate("document.getElementById('f').style.display='block'")
        .unwrap();
    view.paint(300, 200, 1.0, 1.0, false).unwrap();
    assert!(view.compatibility.is_none());
}
#[test]
fn real_dom_javascript_and_cpu_pixels_share_one_document() {
    let mut view = page(Limits::default());
    view.set_html(r#"<!doctype html><title>Before</title><style>body{margin:0}button{border:0;background:#00ff00;width:180px;height:80px}</style><button id="counter">0</button><script>
      const button=document.getElementById('counter');
      if(button!==document.querySelector('#counter'))throw Error('Wrapper identity lost');
      button.addEventListener('click',()=>{button.textContent=String(Number(button.textContent)+1);document.title='Clicked';});
      document.addEventListener('DOMContentLoaded',()=>document.title='Ready');
    </script>"#).unwrap();
    view.poll();
    assert_eq!(view.title(), "Ready", "{:?}", view.notices);
    let frame = view.paint(200, 120, 1.0, 1.0, false).unwrap();
    let pixel = &frame.rgba[(20 * 200 + 20) * 4..(20 * 200 + 20) * 4 + 4];
    assert!(
        pixel[1] > 240 && pixel[0] < 10 && pixel[2] < 10,
        "Actual green button pixels: {pixel:?}"
    );
    view.click(30.0, 30.0);
    view.poll();
    assert_eq!(view.text("#counter").as_deref(), Some("1"));
    assert_eq!(view.title(), "Clicked");
    assert!(view.heap_bytes() > 0);
    assert!(view.needs_paint());
    view.freeze(true);
    assert!(!view.needs_paint());
    assert!(view.next_wakeup().is_none());
    view.freeze(false);
    assert!(view.needs_paint());
}
#[test]
fn runaway_script_is_interrupted_and_a_fresh_page_recovers() {
    let mut view = page(Limits {
        script_time: Duration::from_millis(30),
        ..Limits::default()
    });
    view.set_html("<title>Busy</title><script>while(true){}</script>")
        .unwrap();
    let start = Instant::now();
    view.poll();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!view.notices.is_empty());
    view.set_html("<title>Recovered</title><p>Fresh page</p>")
        .unwrap();
    view.poll();
    assert_eq!(view.title(), "Recovered");
    assert!(view.paint(100, 100, 1.0, 1.0, false).is_ok());
}
#[test]
fn native_dom_budget_and_cycles_are_rejected() {
    let mut view = page(Limits {
        dom_nodes: 24,
        ..Limits::default()
    });
    view.set_html("<body><div id=a><div id=b></div></div>")
        .unwrap();
    view.poll();
    view.evaluate("let rejected=false;try{document.getElementById('b').appendChild(document.getElementById('a'));}catch{rejected=true;}if(!rejected)throw Error('DOM cycle accepted');").unwrap();
    view.set_html(&"<div>x</div>".repeat(30)).unwrap();
    view.poll();
    assert_eq!(view.title(), "Page unavailable");
    assert!(
        view.notices
            .iter()
            .any(|n| n.contains("DOM node limit exceeded"))
    );
    assert!(view.paint(u32::MAX, u32::MAX, 1.0, 1.0, false).is_err());
}
/// Regression: a document with more nodes than `dom_nodes` used to panic inside html5ever
/// ("no current element") when the overflow happened inside one parser chunk. Overflow now
/// stops parsing, shows the limit page, and leaves the view usable.
#[test]
fn parser_node_budget_overflow_shows_the_limit_page_and_recovers() {
    let overflowing: Vec<(&str, String)> = vec![
        (
            "original 400 paragraphs",
            format!("<body>{}", "<p>x</p>".repeat(400)),
        ),
        ("huge", format!("<body>{}", "<p>x</p>".repeat(100_000))),
        ("nested", "<div>".repeat(10_000)),
        (
            "formatting",
            format!("<p>{}</p>tail<p>tail", "<b>".repeat(300)),
        ),
        (
            "table",
            format!("<table>{}</table>", "<tr><td>a<td>b".repeat(300)),
        ),
        (
            "template",
            format!("<template>{}</template>", "<div><i>x</i></div>".repeat(300)),
        ),
        ("comments", "<!--c-->".repeat(50_000)),
        (
            "scripts around the limit",
            format!(
                "<script>globalThis.a=1</script>{}<script>globalThis.b=1</script>",
                "<p>x".repeat(300)
            ),
        ),
        (
            "document.write chunk",
            "<script>document.write('<p>x</p>'.repeat(500))</script><p>after".into(),
        ),
    ];
    let mut view = page(Limits {
        dom_nodes: 100,
        ..Limits::default()
    });
    for (name, html) in overflowing {
        view.notices.clear();
        view.set_html(&html).unwrap();
        view.poll();
        assert_eq!(view.title(), "Page unavailable", "{name}");
        assert!(
            view.notices
                .iter()
                .any(|n| n.contains("DOM node limit exceeded")),
            "{name}: {:?}",
            view.notices
        );
        // The error page is a normal document: it paints and runs script.
        assert!(view.paint(100, 100, 1.0, 1.0, false).is_ok(), "{name}");
        view.evaluate("document.body.appendChild(document.createElement('i'))")
            .unwrap();
        // And the view recovers for a fresh, in-budget page.
        view.set_html("<title>Recovered</title><p>Fresh page</p>")
            .unwrap();
        view.poll();
        assert_eq!(view.title(), "Recovered", "{name}");
        assert_eq!(
            view.evaluate_json("document.querySelectorAll('p').length")
                .unwrap(),
            "1"
        );
    }
}

/// Regression: when even the limit page exceeds the budget the view used to recurse into
/// another limit page until the stack overflowed.
#[test]
fn a_budget_smaller_than_the_limit_page_does_not_recurse() {
    for nodes in [1, 3, 8] {
        let mut view = page(Limits {
            dom_nodes: nodes,
            ..Limits::default()
        });
        view.set_html(&"<p>x</p>".repeat(50)).unwrap();
        view.poll();
        view.set_html("<p>x").unwrap();
        view.poll();
    }
}

#[test]
fn a_document_at_the_node_budget_loads_and_one_node_less_does_not() {
    // Find the exact budget by search on a real view so the test does not hard-code the
    // parser's accounting.
    let loads = |count: usize, limit: usize| {
        let mut view = page(Limits {
            dom_nodes: limit,
            ..Limits::default()
        });
        view.set_html(&format!(
            "<!doctype html><title>t</title><body>{}",
            "<p>x</p>".repeat(count)
        ))
        .unwrap();
        view.poll();
        view.title() != "Page unavailable"
    };
    let limit = (10..200)
        .find(|limit| loads(20, *limit))
        .expect("a budget that fits");
    assert!(!loads(20, limit - 1), "one node below the budget overflows");
    assert!(!loads(400, limit), "a much larger document overflows");
}

#[test]
fn policy_blocks_host_boundaries_and_offline_requests() {
    let p = NetworkPolicy {
        blocked_hosts: "example.test".into(),
        ..Default::default()
    };
    assert!(!p.permits(&Url::parse("https://child.example.test/").unwrap()));
    assert!(p.permits(&Url::parse("https://notexample.test/").unwrap()));
    assert!(!p.permits(&Url::parse("file:///tmp/private").unwrap()));
    assert!(
        !NetworkPolicy {
            offline: true,
            ..Default::default()
        }
        .permits(&Url::parse("https://safe.test/").unwrap())
    );
}
#[test]
fn heap_exhaustion_is_local_and_timers_pause_in_background() {
    let mut view = page(Limits {
        js_heap_bytes: 512 * 1024,
        ..Limits::default()
    });
    view.set_html(
        "<title>Heap cap</title><script>globalThis.leak=new Array(5000000).fill(7)</script>",
    )
    .unwrap();
    view.poll();
    assert!(!view.notices.is_empty());
    assert!(view.take_script_failure().is_some());
    assert!(view.evaluate("1 + 1").is_err());
    // Recovery is explicit and must not carry the deliberately tiny exhausted
    // quota into an unrelated timer test. Platforms have different VM overhead.
    drop(view);
    let mut view = page(Limits::default());
    view.set_html(
        "<title>Waiting</title><script>setTimeout(()=>document.title='Timer fired',50)</script>",
    )
    .unwrap();
    view.poll();
    view.freeze(true);
    // Leave enough margin for loaded CI hosts to finish the initial task,
    // then wait beyond the timer deadline while the view is frozen.
    std::thread::sleep(Duration::from_millis(70));
    view.poll();
    assert_eq!(view.title(), "Waiting");
    view.freeze(false);
    let until = Instant::now() + Duration::from_secs(2);
    while view.title() != "Timer fired" && Instant::now() < until {
        view.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(view.title(), "Timer fired", "{:?}", view.notices);
}
#[test]
fn failed_navigation_replaces_old_content_and_policy_updates_take_effect() {
    let engine = Engine::new(
        Limits::default(),
        NetworkPolicy {
            allow_loopback: true,
            ..Default::default()
        },
        Arc::new(|| {}),
    )
    .unwrap();
    let mut view = engine
        .create_view(Url::parse("about:blank").unwrap())
        .unwrap();
    view.set_html("<title>Old content</title><p>Private old page</p>")
        .unwrap();
    engine.set_policy(NetworkPolicy {
        offline: true,
        ..Default::default()
    });
    view.load(Url::parse("https://blocked.test/").unwrap())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while view.loading && Instant::now() < deadline {
        view.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(view.title(), "Page unavailable");
    assert!(!view.text("body").unwrap().contains("Private old page"));
    assert!(
        view.notices
            .iter()
            .any(|message| message.contains("policy"))
    );
}

#[test]
fn startup_snapshot_is_private_per_document_and_freezing_preserves_live_state() {
    let mut first = page(Limits::default());
    first
        .set_html("<input id=draft value=initial><script>globalThis.privateValue=42</script>")
        .unwrap();
    first.poll();
    first
        .evaluate("document.getElementById('draft').value='unsaved 文'")
        .unwrap();
    first.freeze(true);
    first.poll();
    first.freeze(false);
    first.poll();
    assert_eq!(
        first
            .evaluate_json("[privateValue,document.getElementById('draft').value]")
            .unwrap(),
        "[42,\"unsaved 文\"]"
    );
    // Production views own independent DOM threads/processes. Rusty V8 enters
    // isolates at creation and requires nested isolates to be dropped in reverse
    // creation order on a thread; do not reset an outer isolate while one is live.
    let isolated = std::thread::spawn(|| {
        let mut second = page(Limits::default());second.poll();
        second.evaluate_json("[typeof privateValue,Object.getOwnPropertyNames(globalThis).filter(key=>key.startsWith('__wega_bootstrap_')).length]").unwrap()
    }).join().unwrap();
    assert_eq!(isolated, "[\"undefined\",0]");
    first.set_html("<title>New document</title>").unwrap();
    first.poll();
    assert_eq!(
        first.evaluate_json("typeof privateValue").unwrap(),
        "\"undefined\""
    );
}

#[test]
fn parallel_style_threshold_preserves_updates_on_large_documents() {
    let mut view = page(Limits::default());
    view.set_html(&format!(
        "<style>body{{margin:0}}#first{{height:16px;background:red}}</style><div id=first></div>{}",
        "<div><span>large tree</span></div>".repeat(600)
    ))
    .unwrap();
    view.poll();
    assert!(view.node_count() > 512);
    view.paint(64, 64, 1.0, 1.0, false).unwrap();
    {
        let pool = style::global_style_data::STYLE_THREAD_POOL.pool();
        assert!(
            pool.as_ref()
                .map(|pool| pool.current_num_threads())
                .unwrap_or(0)
                >= 2,
            "expected parallel style thread pool to have at least 2 threads"
        );
    }
    view.evaluate("document.getElementById('first').style.backgroundColor='lime'")
        .unwrap();
    let frame = view.paint(64, 64, 1.0, 1.0, false).unwrap();
    assert_eq!(
        &frame.rgba[(8 * 64 + 8) * 4..(8 * 64 + 8) * 4 + 4],
        &[0, 255, 0, 255]
    );
}

#[test]
fn replacing_content_returns_its_node_and_text_budget() {
    // 50 x 100 KB of text would exceed a 1 MiB budget if replaced text were never credited.
    let mut view = page(Limits {
        dom_text_bytes: 1024 * 1024,
        dom_nodes: 200,
        ..Limits::default()
    });
    view.set_html("<div id=box></div>").unwrap();
    view.poll();
    // Text node data, element textContent and innerHTML replacement; script holds
    // no wrappers for the replaced nodes (held nodes stay charged until collected).
    view.evaluate("const box=document.getElementById('box');const text='x'.repeat(100000);const node=document.createTextNode('');box.append(node);for(let i=0;i<50;i++)node.data=text+i;for(let i=0;i<50;i++)box.textContent=text+i;for(let i=0;i<500;i++)box.textContent='n'+i;for(let i=0;i<50;i++)box.innerHTML='<p>'+text+'</p>';globalThis.done=true").unwrap();
    assert_eq!(
        view.evaluate_json("done").unwrap(),
        "true",
        "{:?}",
        view.notices
    );
    let (nodes, bytes) = view.dom_budget().unwrap();
    assert!(nodes < 200, "replaced nodes stay counted: {nodes}");
    assert!(bytes < 512 * 1024, "replaced text stays charged: {bytes}");
}

#[test]
fn favicon_detection_from_link_rel_and_default_fallback() {
    let mut view = page(Limits::default());
    view.url = Url::parse("http://example.test/app/").unwrap();
    view.set_html(r#"<!doctype html><html><head><link rel="icon" href="/custom-icon.png"></head><body></body></html>"#)
        .unwrap();
    assert_eq!(
        view.favicon_url().map(|u| u.to_string()),
        Some("http://example.test/custom-icon.png".into())
    );

    view.set_html(r#"<!doctype html><html><head></head><body></body></html>"#)
        .unwrap();
    assert_eq!(
        view.favicon_url().map(|u| u.to_string()),
        Some("http://example.test/favicon.ico".into())
    );
}

#[test]
fn user_script_runs_on_document_creation() {
    let mut view = page(Limits::default());
    view.set_user_script("globalThis.__user_script_ran = 42;".into());
    view.set_html(r#"<!doctype html><title>User Script Test</title><body></body>"#)
        .unwrap();
    assert_eq!(
        view.evaluate_json("globalThis.__user_script_ran").unwrap(),
        "42"
    );
}
#[test]
fn scripts_see_the_window_size_before_the_first_frame_and_after_navigating() {
    let mut view = page(Limits::default());
    view.set_viewport(wega_engine::ViewportConfig {
        width_px: 1000,
        height_px: 600,
        scale: 2.0,
        zoom: 1.0,
        dark: false,
    });
    for _ in 0..2 {
        view.set_html(
            "<body style='margin:0'><script>\
             var early=[innerWidth,innerHeight,document.body.offsetWidth,'flex' in document.body.style,'nope' in document.body.style]\
             </script>",
        )
        .unwrap();
        assert_eq!(
            view.evaluate_json("early").unwrap(),
            "[500,300,500,true,false]"
        );
    }
}
