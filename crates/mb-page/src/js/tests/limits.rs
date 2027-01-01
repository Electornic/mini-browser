// A page's scripts end, or are ended (`limits.rs`).

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use super::*;

const SOON: Duration = Duration::from_millis(50);

fn errors(rt: &JsRuntime) -> Vec<String> {
    let said = rt.take_console_messages().into_iter();
    said.map(|message| message.text).collect()
}

#[test]
fn a_script_that_never_ends_is_stopped_and_the_page_goes_on() {
    let mut rt = rt_with_html("<button id=b>x</button>");
    rt.script_limit.allow(SOON);
    let url = "https://example.test/loop.js?key=1";
    let error = rt
        .execute_with_url(
            "var n = 0; try { for (;;) n++; } catch (e) { n = -1; }",
            url,
        )
        .unwrap_err();
    assert!(
        error.summary().contains("interrupted"),
        "{}",
        error.summary()
    );
    let said = errors(&rt).join("\n");
    assert!(said.contains("example.test/loop.js ran for"), "{said}");
    assert!(!said.contains("key=1"), "{said}");
    assert_eq!(rt.execute("n > 0").unwrap(), "true", "nothing caught it");
}

#[test]
fn what_was_to_run_after_a_stopped_callback_still_does() {
    // Each leaves something of the engine's own half done.
    let endless = [
        "setTimeout(spin, 0); setTimeout(function () { after++; }, 0);",
        "Promise.resolve().then(spin); Promise.resolve().then(function () { after++; });",
        "requestAnimationFrame(spin); requestAnimationFrame(function () { after++; });",
        "b.addEventListener('click', spin, { once: true }); setTimeout(function () { b.click(); }, 0); \
         setTimeout(function () { b.addEventListener('click', function () { after++; }); b.click(); }, 0);",
        "new MutationObserver(spin).observe(b, { attributes: true }); b.title = 'x'; \
         setTimeout(function () { after++; }, 0);",
        "class A extends HTMLElement { constructor() { super(); if (!after) { after = 1; spin(); } } } \
         setTimeout(function () { customElements.define('x-b', class extends HTMLElement {}); \
         document.createElement('x-b'); document.createElement('x-a'); after = 1; }, 0); \
         customElements.define('x-a', A); document.createElement('x-a');",
        "var e = new Event('x'); b.addEventListener('x', spin, { once: true }); \
         setTimeout(function () { b.dispatchEvent(e); }, 0); \
         setTimeout(function () { if (e.currentTarget === null && e.eventPhase === 0 && !e.composedPath().length) \
         b.addEventListener('x', function () { after++; }); b.dispatchEvent(e); }, 0);",
        "var turns = 0, w = document.createTreeWalker(document, 1, function () { if (!turns++) spin(); return 1; }); \
         setTimeout(function () { w.nextNode(); }, 0); setTimeout(function () { if (w.nextNode()) after++; }, 0);",
        "var c = new MessageChannel(); c.port1.onmessage = function (e) { if (e.data) after++; else spin(); }; \
         c.port2.postMessage(0); c.port2.postMessage(1);",
        "for (var i = 0; i < 9; i++) setTimeout(spin, 0); \
         setTimeout(function () { for (var k = 0; k < 1e5; k++) {} after++; }, 0);",
        "b.innerHTML = '<x-c></x-c>'; customElements.whenDefined('x-c').then(function () { after++; }); \
         customElements.define('x-c', class extends HTMLElement { connectedCallback() { spin(); } });",
        "b.innerHTML = '<x-d></x-d><x-d></x-d><x-d></x-d>'; var seen = 0; \
         customElements.define('x-d', class extends HTMLElement { \
         connectedCallback() { if (++seen < 3) spin(); after++; } });",
        "var seen = 0; customElements.define('x-e', class extends HTMLElement { \
         connectedCallback() { if (++seen < 3) spin(); after++; } }); \
         b.append(document.createElement('x-e'), document.createElement('x-e'), document.createElement('x-e'));",
        "if (window.__mb_stops) spin(); class T extends HTMLElement { constructor() { super(); spin(); } \
         static get then() { spin(); } } \
         customElements.whenDefined('x-f'); b.innerHTML = '<x-f></x-f>'; \
         setTimeout(function () { after++; }, 0); customElements.define('x-f', T);",
        "new MutationObserver(spin).observe(b, { attributes: true }); \
         new MutationObserver(function () { after++; }).observe(b, { attributes: true }); b.title = 'x';",
        "var s = document.createElement('script'); \
         s.src = 'data:text/javascript,for (var k = 0; k < 1e5; k++) {} after++;'; \
         b.appendChild(s); setTimeout(spin, 0);",
        "function busy() { for (var k = 0; k < 1e5; k++) {} after++; } \
         var h = b.attachShadow ? document.createElement('div') : b; b.after(h); \
         var r = h.attachShadow({ mode: 'open' }); r.innerHTML = '<slot name=p></slot><slot name=q></slot>'; \
         r.firstChild.addEventListener('slotchange', spin); r.lastChild.addEventListener('slotchange', busy); \
         h.innerHTML = '<i slot=p></i><i slot=q></i>';",
        "b.innerHTML = '<details id=m><details id=n>'; var m = document.getElementById('m'), n = document.getElementById('n'); \
         function busy() { for (var k = 0; k < 1e5; k++) {} after++; } \
         m.addEventListener('toggle', spin); n.addEventListener('toggle', busy); m.open = n.open = true;",
        "Object.defineProperty(Promise.prototype, 'constructor', { get: function () { throw 1; } }); \
         new MutationObserver(spin).observe(b, { attributes: true }); \
         new MutationObserver(function () { after++; }).observe(b, { attributes: true }); b.title = 'x';",
        "b.innerHTML = '<x-g a=1 b=2></x-g>'; var seen = 0; \
         customElements.define('x-g', class extends HTMLElement { static get observedAttributes() { return ['a', 'b', 'id']; } \
         attributeChangedCallback() { if (++seen < 3) spin(); } connectedCallback() { if (seen === 2) after++; } });",
        "new IntersectionObserver(spin).observe(b); setTimeout(function () { __mb_io_update(0); }, 0); \
         new IntersectionObserver(function () { after++; }).observe(b);",
        "new ResizeObserver(spin).observe(b); setTimeout(function () { __mb_ro_update(); }, 0); \
         new ResizeObserver(function () { after++; }).observe(b);",
        "/(a+)+$/.exec('a'.repeat(40) + 'b'); ",
    ];
    for source in endless {
        let mut rt = rt_with_html("<button id=b>x</button>");
        rt.script_limit.allow(SOON);
        let started = Instant::now();
        let source = format!(
            "var after = 0, b = document.getElementById('b'); function spin() {{ for (;;) {{}} }} \
             setTimeout(function () {{ last = 1; }}, 0); var last = 0;\n{source}"
        );
        let _ = rt.execute_with_url(&source, "https://example.test/a.js");
        for _ in 0..12 {
            rt.run_animation_frame_callbacks();
        }
        let said = errors(&rt).join("\n");
        assert!(said.contains("was stopped"), "{source}: {said}");
        assert_eq!(rt.execute("last").unwrap(), "1", "{source}: {said}");
        if !source.contains("exec(") {
            assert_eq!(rt.execute("after").unwrap(), "1", "{source}: {said}");
        }
        assert!(!rt.has_pending_work(), "{source}");
        assert!(started.elapsed() < Duration::from_secs(5), "{source}");
    }
}

#[test]
fn many_short_runs_are_not_one_long_one() {
    let mut rt = fresh();
    rt.script_limit.allow(SOON);
    rt.execute(
        "var n = 0, t = Date.now(); function some() { for (var i = 0; i < 3e5; i++) {} \
         n++; if (Date.now() - t < 150) setTimeout(some, 0); } some();",
    )
    .unwrap();
    assert!(errors(&rt).is_empty());
    assert_eq!(rt.execute("n > 3").unwrap(), "true");
}

#[test]
fn a_page_has_only_so_much_memory() {
    let mut rt = fresh();
    rt.runtime.set_memory_limit(64 << 20);
    let source = "var kept = [], said = ''; \
        try { for (;;) kept.push(new Array(1e5).fill(1)); } catch (e) { said = String(e); } \
        kept = null; said";
    let said = rt.execute(source).unwrap();
    assert!(said.contains("out of memory"), "{said}");
    assert_eq!(rt.execute("[1, 2].length").unwrap(), "2");
    // And one that keeps it all.
    let _ = rt.execute("var all = []; for (;;) all.push(new Array(100).fill('x'));");
    let _ = rt.execute("setTimeout(function () { document.title; }, 0)");
    rt.run_animation_frame_callbacks();
}

#[test]
fn a_page_that_asks_again_at_each_answer_gives_the_call_back() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut asked = [0; 4096];
                let n = stream.read(&mut asked).unwrap_or(0);
                if asked[..n].starts_with(b"GET /held") {
                    std::thread::sleep(Duration::from_secs(60));
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 1\r\nConnection: close\r\n\r\n1",
                );
            });
        }
    });
    for path in ["/poll", "/held"] {
        let mut rt = fresh();
        rt.set_location_url(format!("{base}/"));
        let started = Instant::now();
        rt.execute(&format!(
            "var n = 0; function ask() {{ n++; fetch('{base}{path}').then(ask); }} ask();"
        ))
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(9), "{path}");
        let asked: u32 = rt.execute("n").unwrap().parse().unwrap();
        assert!(
            asked > if path == "/poll" { 50 } else { 0 },
            "{path}: {asked}"
        );
        assert!(rt.has_pending_work(), "{path}: what is out is kept");
    }
}

#[test]
fn what_a_timer_held_is_not_kept_once_it_ran() {
    let mut rt = fresh();
    rt.execute(
        "var held; (function () { var big = { all: 1 }; held = new WeakRef(big); \
         setTimeout(function () { big.all++; }, 0); \
         requestAnimationFrame(function () { big.all++; }); })();",
    )
    .unwrap();
    rt.run_animation_frame_callbacks();
    rt.runtime.run_gc();
    assert_eq!(rt.execute("held.deref() === undefined").unwrap(), "true");
}
