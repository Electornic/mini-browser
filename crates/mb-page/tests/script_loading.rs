//! Compat round 5 step 3 — the script loading model
//! (docs/compat-round5.md "3단계"): the order of a document's scripts
//! (3a), dynamically inserted `<script>` (3b) and `<link rel=stylesheet>`
//! (3c), ES modules (3d). Pages run through `BrowserState`, scripts and
//! all; each test reads back what the page's own scripts logged.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use mb_page::net;
use mb_page::state::{BrowserState, HistoryEntry};

fn page_with_scripts(html: &str, scripts: &[(&str, &str)]) -> BrowserState {
    let externals: HashMap<String, String> = scripts
        .iter()
        .map(|(src, body)| (src.to_string(), body.to_string()))
        .collect();
    BrowserState::new(
        "about:blank".into(),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        externals,
        None,
        "",
    )
}

fn run(browser: &mut BrowserState, source: &str) -> String {
    browser
        .js
        .execute(source)
        .unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn log_of(browser: &mut BrowserState) -> String {
    run(browser, "log.join(' ')")
}

// ---- 3a: order ------------------------------------------------------------

#[test]
fn defer_runs_after_parse_before_domcontentloaded() {
    // Deferred classics run after every parser-blocking script, in document
    // order, before DOMContentLoaded; an inline script's `defer` means
    // nothing (HTML) — it runs in place.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];\
         document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });</script>\
         <script src=\"d1.js\" defer></script>\
         <script defer>log.push('inline-defer');</script></head>\
         <body><script src=\"d2.js\" defer></script>\
         <script>log.push('blocking');</script></body></html>",
        &[
            ("d1.js", "log.push('d1:' + document.readyState);"),
            ("d2.js", "log.push('d2');"),
        ],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"inline-defer blocking d1:interactive d2 dcl\""
    );
}

#[test]
fn async_runs_after_blocking_scripts() {
    // `async` (we have every body already): end of parse, before the
    // deferred ones, document order. `async` wins over `defer`; an inline
    // script's `async` is ignored.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];\
         document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });</script>\
         <script src=\"d.js\" defer></script>\
         <script src=\"a1.js\" async></script>\
         <script src=\"both.js\" async defer></script>\
         <script async>log.push('inline-async');</script></head>\
         <body><script src=\"a2.js\" async></script>\
         <script>log.push('blocking');</script></body></html>",
        &[
            ("d.js", "log.push('defer');"),
            ("a1.js", "log.push('a1');"),
            ("both.js", "log.push('both');"),
            ("a2.js", "log.push('a2');"),
        ],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"inline-async blocking a1 both a2 defer dcl\""
    );
}

#[test]
fn ready_state_sequence_matches_html() {
    // loading while parser-blocking scripts run → interactive
    // (readystatechange) → async → defer → DOMContentLoaded → complete
    // (readystatechange) → load. `document.currentScript` is each running
    // script, and null in the lifecycle events.
    let mut browser = page_with_scripts(
        "<html><head><script id=\"first\">var log = [];\
         function cs() { return document.currentScript ? document.currentScript.id : 'null'; }\
         log.push('script:' + document.readyState + ':' + cs());\
         document.addEventListener('readystatechange', function () { log.push('rsc:' + document.readyState); });\
         document.addEventListener('DOMContentLoaded', function () { log.push('dcl:' + document.readyState + ':' + cs()); });\
         window.addEventListener('load', function () { log.push('load:' + document.readyState + ':' + cs()); });</script>\
         <script id=\"d\" src=\"d.js\" defer></script>\
         <script id=\"a\" src=\"a.js\" async></script></head><body></body></html>",
        &[
            (
                "d.js",
                "log.push('defer:' + document.readyState + ':' + cs());",
            ),
            (
                "a.js",
                "log.push('async:' + document.readyState + ':' + cs());",
            ),
        ],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"script:loading:first rsc:interactive async:interactive:a defer:interactive:d \
         dcl:interactive:null rsc:complete load:complete:null\""
    );
}

#[test]
fn document_data_url_scripts_run_in_place_with_their_own_labels() {
    // 10차 고침 묶음 (instagram/threads keep their boot code in
    // `<script src="data:…">`): a document `data:` script runs where it
    // stands, like any classic one — percent-encoded or base64, `defer`
    // honoured — and errors are located at `{page}#data-{n}`, never the
    // URL itself. One that doesn't decode is skipped; `blob:` never runs.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];</script>\
         <script src=\"data:text/javascript,log.push(%22one%22)\"></script>\
         <script>log.push('inline');</script>\
         <script defer src=\"data:text/javascript;base64,bG9nLnB1c2goJ2RlZmVyJyk=\"></script>\
         <script src=\"data:text/javascript;base64,%%%\"></script>\
         <script src=\"blob:https://example.test/x\"></script>\
         <script src=\"data:,window.nope()\"></script>\
         </head><body><script>log.push('body');</script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"one inline body defer\"");
    let errors = console_lines(&browser, "error");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("about:blank#data-2:"), "{errors:?}");
    assert!(!errors[0].contains("data:,"), "{errors:?}");
}

// ---- 3b: dynamic <script> -------------------------------------------------

/// A local server for subresources: `path → (status line, content type,
/// body)`; every other path is a 404. Returns the port and the paths
/// requested so far.
fn serve(routes: &[(&str, &str, &str, &str)]) -> (u16, Arc<Mutex<Vec<String>>>) {
    let routes: HashMap<String, (String, String, String)> = routes
        .iter()
        .map(|(path, status, ctype, body)| {
            (
                path.to_string(),
                (status.to_string(), ctype.to_string(), body.to_string()),
            )
        })
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_server = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..n]).to_string();
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
            seen_server.lock().unwrap().push(path.clone());
            let (status, ctype, body) = routes.get(&path).cloned().unwrap_or((
                "404 Not Found".into(),
                "text/plain".into(),
                "nope".into(),
            ));
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (port, seen)
}

const JS: &str = "text/javascript";

/// A page served from the test server's origin (its scripts' relative
/// URLs resolve there).
fn served_page(port: u16, html: &str) -> BrowserState {
    BrowserState::new(
        format!("http://127.0.0.1:{port}/page.html"),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(net::Url::parse(&format!("http://127.0.0.1:{port}/page.html")).unwrap()),
        "",
    )
}

fn console_lines(browser: &BrowserState, level: &str) -> Vec<String> {
    browser
        .js
        .take_console_messages()
        .into_iter()
        .filter(|m| m.level == level)
        .map(|m| m.text)
        .collect()
}

#[test]
fn appended_external_script_runs_and_fires_load() {
    // The fetch happens at insertion, the run is a later task (after the
    // inserting script ends), `currentScript` is the element while it runs,
    // then `load` — both the `onload` property and a listener.
    let (port, _) = serve(&[(
        "/w.js",
        "200 OK",
        JS,
        "log.push('ran:' + document.currentScript.id + ':' + (typeof widget));",
    )]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         var s = document.createElement('script'); s.id = 'w'; s.src = '/w.js';\
         s.onload = function (e) { log.push('onload:' + (e.target === s) + ':' + e.bubbles); };\
         s.addEventListener('load', function () { log.push('listener'); });\
         document.body.appendChild(s); var widget = 1; log.push('after-append');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "log.join(' ')"),
        "\"after-append ran:w:number onload:true:false listener\""
    );
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn appended_inline_script_runs_immediately() {
    // Inline: inside the insertion call, `currentScript` = it, and restored
    // to the parser's script afterwards.
    let mut browser = page_with_scripts(
        "<html><body><script id=outer>var log = [];\
         var s = document.createElement('script');\
         s.text = \"log.push('in:' + (document.currentScript === s))\";\
         document.body.appendChild(s);\
         log.push('after:' + document.currentScript.id);</script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"in:true after:outer\"");
}

#[test]
fn insert_before_script_runs() {
    // The analytics snippet shape: insertBefore the first script.
    let (port, _) = serve(&[("/ga.js", "200 OK", JS, "window.gaLoaded = true;")]);
    let mut browser = served_page(
        port,
        "<html><head><script>\
         (function () { var a = document.createElement('script'),\
           m = document.getElementsByTagName('script')[0];\
           a.async = 1; a.src = '/ga.js'; m.parentNode.insertBefore(a, m); })();\
         </script></head><body></body></html>",
    );
    assert_eq!(run(&mut browser, "window.gaLoaded === true"), "true");
}

#[test]
fn setting_src_on_connected_script_runs_it() {
    // A connected script that had neither `src` nor text starts when it
    // gets a `src` — the property or setAttribute.
    let (port, _) = serve(&[
        ("/a.js", "200 OK", JS, "log.push('a');"),
        ("/b.js", "200 OK", JS, "log.push('b');"),
    ]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         var a = document.createElement('script'); document.body.appendChild(a);\
         var b = document.createElement('script'); document.body.appendChild(b);\
         log.push('empty');\
         a.src = '/a.js'; b.setAttribute('src', '/b.js');\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"empty a b\"");
}

#[test]
fn setting_text_on_empty_connected_script_runs_it() {
    // Text put into a connected empty script starts it (`text`, an inserted
    // text node); once started, more text doesn't run again.
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         var a = document.createElement('script'); document.body.appendChild(a);\
         var b = document.createElement('script'); document.body.appendChild(b);\
         log.push('empty');\
         a.text = \"log.push('a')\";\
         b.appendChild(document.createTextNode(\"log.push('b')\"));\
         a.text = \"log.push('again')\";\
         </script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"empty a b\"");
}

#[test]
fn script_reinserted_does_not_run_twice() {
    let (port, seen) = serve(&[("/once.js", "200 OK", JS, "log.push('ext');")]);
    let mut browser = served_page(
        port,
        "<html><body><div id=box></div><script>var log = [];\
         var box = document.getElementById('box');\
         var i = document.createElement('script'); i.text = \"log.push('in')\";\
         box.appendChild(i); box.removeChild(i); document.body.appendChild(i);\
         var e = document.createElement('script'); e.src = '/once.js';\
         box.appendChild(e); e.remove(); box.appendChild(e);\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"in ext\"");
    let fetched = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|p| *p == "/once.js")
        .count();
    assert_eq!(fetched, 1);
}

#[test]
fn innerhtml_script_does_not_run() {
    // Scripts made by the HTML parser (`innerHTML`, `insertAdjacentHTML`)
    // are already started — moving them later doesn't start them either.
    let (port, seen) = serve(&[("/x.js", "200 OK", JS, "log.push('x');")]);
    let mut browser = served_page(
        port,
        "<html><body><div id=box></div><div id=dest></div><script>var log = [];\
         var box = document.getElementById('box');\
         box.innerHTML = \"<script>log.push('inner')</scr\" + \"ipt><script src=/x.js></scr\" + \"ipt>\";\
         box.insertAdjacentHTML('beforeend', \"<script>log.push('adjacent')</scr\" + \"ipt>\");\
         var moved = box.getElementsByTagName('script');\
         var dest = document.getElementById('dest');\
         while (moved.length) dest.appendChild(moved[0]);\
         log.push('moved:' + dest.childNodes.length);\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"moved:3\"");
    assert!(seen.lock().unwrap().iter().all(|p| p != "/x.js"));
}

#[test]
fn failed_script_fires_error() {
    // 404, a `data:` URL that doesn't decode and an empty `src` fire
    // `error`, not `load`; nothing reaches the console as Uncaught. A
    // `data:` script that decodes runs (10차 고침 묶음) and fires `load`.
    let (port, _) = serve(&[]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         function add(name, src) { var s = document.createElement('script'); s.src = src;\
           s.onload = function () { log.push(name + ':load'); };\
           s.onerror = function (e) { log.push(name + ':error:' + e.type); };\
           document.body.appendChild(s); }\
         add('missing', '/missing.js');\
         add('data', 'data:text/javascript,log.push(%22ran%22)');\
         add('bad', 'data:text/javascript;base64,%%%');\
         add('empty', '');\
         </script></body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"missing:error:error ran data:load bad:error:error empty:error:error\""
    );
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn nested_dynamic_script_restores_current_script() {
    // A dynamic inline script that inserts another: inside the inner one
    // `currentScript` is the inner, back in the outer it is the outer
    // again (it used to be cleared to null after each run).
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         var outer = document.createElement('script'); outer.id = 'outer';\
         outer.text = \"var inner = document.createElement('script'); inner.id = 'inner';\
           inner.text = 'log.push(document.currentScript.id)';\
           document.body.appendChild(inner);\
           log.push(document.currentScript.id);\";\
         document.body.appendChild(outer);\
         </script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"inner outer\"");
}

#[test]
fn dynamic_inline_error_reports_dynamic_label() {
    // An inline dynamic script's exception: the console's "Uncaught in
    // script" line with the `#dynamic-n` label and `near`; the inserting
    // script carries on.
    let (port, _) = serve(&[]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         var ok = document.createElement('script'); ok.text = 'var fine = 1;';\
         document.body.appendChild(ok);\
         var bad = document.createElement('script'); bad.text = 'var x = 1;\\nwindow.nope();';\
         document.body.appendChild(bad);\
         log.push('after');</script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"after\"");
    assert_eq!(
        console_lines(&browser, "error"),
        vec![format!(
            "Uncaught in script: TypeError: not a function (near \"window.nope\") at http://127.0.0.1:{port}/page.html#dynamic-1:2:8"
        )]
    );
}

#[test]
fn dynamic_script_chain_is_capped() {
    // A document runs at most 2,000 dynamic scripts; the rest are skipped
    // with one console line.
    let mut browser = page_with_scripts(
        "<html><body><script>var n = 0;\
         for (var i = 0; i < 2100; i++) {\
           var s = document.createElement('script'); s.text = 'n++';\
           document.body.appendChild(s); }\
         </script></body></html>",
        &[],
    );
    assert_eq!(run(&mut browser, "n"), "2000");
    let warnings = console_lines(&browser, "warn");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("2000"), "{warnings:?}");
}

#[test]
fn async_false_scripts_run_in_insertion_order() {
    // `async = false` scripts run in insertion order; a dynamic script is
    // async by default (HTML "force async").
    let (port, _) = serve(&[
        ("/1.js", "200 OK", JS, "log.push(1);"),
        ("/2.js", "200 OK", JS, "log.push(2);"),
        ("/3.js", "200 OK", JS, "log.push(3);"),
    ]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         ['/1.js', '/2.js', '/3.js'].forEach(function (src) {\
           var s = document.createElement('script');\
           if (src === '/1.js') log.push('default:' + s.async);\
           s.async = false; s.src = src; document.head.appendChild(s); });\
         log.push('queued');</script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"default:true queued 1 2 3\"");
}

#[test]
fn window_and_document_handler_properties_fire() {
    // `window.onload` / `document.onreadystatechange` are listeners like
    // the element `on*` properties: reassigning replaces, null clears;
    // `onerror` exists on every element.
    let mut browser = page_with_scripts(
        "<html><body><img id=i><script>var log = [];\
         window.onload = function () { log.push('replaced'); };\
         window.onload = function (e) { log.push('load:' + e.type); };\
         document.onreadystatechange = function () { log.push('rsc:' + document.readyState); };\
         window.onresize = function () {}; window.onresize = null;\
         log.push(String(window.onresize), typeof window.onbeforeunload,\
                  String(document.getElementById('i').onerror));\
         </script></body></html>",
        &[],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"null object null rsc:interactive rsc:complete load:load\""
    );
}

#[test]
fn body_onload_attribute_is_the_windows_handler() {
    // HTML forwards `<body onload>` to the window: it fires with the
    // window's `load` (`this` = window, readiness `complete`), and
    // `window.onload` / `document.body.onload` read it back.
    let mut browser = page_with_scripts(
        "<!DOCTYPE html><html><head><script>var log = [];</script></head>\
         <body onload=\"log.push('attr:' + event.type + ':' + (this === window) + ':' + document.readyState)\">\
         <script>log.push(typeof window.onload, String(document.body.onload === window.onload));</script>\
         </body></html>",
        &[],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"function true attr:load:true:complete\""
    );
}

#[test]
fn body_onload_attribute_shares_the_window_slot() {
    // One slot: a script's `document.body.onload = f` (same as
    // `window.onload = f`) replaces the attribute's handler but keeps its
    // place ahead of a listener added in between; other `on*` attributes
    // on `<body>` (`onclick`) and `onload` on other elements stay theirs.
    let mut browser = page_with_scripts(
        "<!DOCTYPE html><html><body onload=\"log.push('attr')\" onclick=\"log.push('click')\">\
         <div onload=\"log.push('div')\"></div>\
         <script>var log = [];\
         window.addEventListener('load', function () { log.push('listener'); });\
         document.body.onload = function () { log.push('idl:' + (this === window)); };\
         document.body.dispatchEvent(new Event('click'));\
         </script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"click idl:true listener\"");
}

#[test]
fn body_window_event_handlers_forward_only_from_the_page_document() {
    // Every forwarded handler (`onhashchange` too, not only `onload`) reads
    // and writes the window slot through `document.body`; on other
    // elements a `WindowEventHandlers` name is a plain property. A body in
    // a `createHTMLDocument()` / `DOMParser` document has no window: its
    // `onload` neither clears nor replaces the page's.
    let mut browser = page_with_scripts(
        "<!DOCTYPE html><html><body onload=\"log.push('page')\" onhashchange=\"log.push('hash')\">\
         <script>var log = [];\
         log.push(typeof document.body.onhashchange);\
         document.body.onhashchange = null;\
         log.push(String(window.onhashchange));\
         window.dispatchEvent(new Event('hashchange'));\
         var d = document.createElement('div');\
         log.push(String(d.onhashchange)); d.onhashchange = 5; log.push(String(d.onhashchange));\
         var dd = document.implementation.createHTMLDocument('');\
         dd.body.onload = null;\
         dd.body.onload = function () { log.push('detached'); };\
         var pd = new DOMParser().parseFromString('<body></body>', 'text/html');\
         pd.body.onload = function () { log.push('parsed'); };\
         log.push(String(window.onload === dd.body.onload));\
         </script></body></html>",
        &[],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"function null undefined 5 false page\""
    );
}

#[test]
fn window_handler_slot_clears_and_cancels() {
    // Clearing the slot (`window.onload = null`) removes the attribute's
    // handler; a later assignment fires after listeners added meanwhile.
    // A handler returning `false` cancels the event.
    let mut browser = page_with_scripts(
        "<!DOCTYPE html><html><body onload=\"log.push('attr')\">\
         <script>var log = [];\
         window.onload = null;\
         window.addEventListener('load', function () { log.push('listener'); });\
         window.onload = function () { log.push('late'); };\
         window.onmessage = function () { return false; };\
         var e = new Event('message', { cancelable: true }); window.dispatchEvent(e);\
         log.push('prevented:' + e.defaultPrevented);\
         </script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"prevented:true listener late\"");
}

#[test]
fn window_load_waits_for_dynamic_script() {
    // 3a order: a script inserted before `load` (here from
    // `DOMContentLoaded`) runs — and fires its own `load` — before
    // readiness `complete` and the window's `load`.
    let (port, _) = serve(&[(
        "/late.js",
        "200 OK",
        JS,
        "log.push('late:' + document.readyState);",
    )]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         document.addEventListener('DOMContentLoaded', function () {\
           var s = document.createElement('script'); s.src = '/late.js';\
           s.onload = function () { log.push('late-load'); };\
           document.body.appendChild(s); log.push('dcl');\
         });\
         window.addEventListener('load', function () { log.push('window-load:' + document.readyState); });\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "log.join(' ')"),
        "\"dcl late:interactive late-load window-load:complete\""
    );
}

// ---- 3c: dynamic `<link rel=stylesheet>` ------------------------------------

const CSS: &str = "text/css";
const HTML: &str = "text/html";

/// Navigate a fresh browser to `path` on the test server the way the
/// shell does (load + commit — the document's links pre-fetched).
fn navigated(port: u16, path: &str) -> BrowserState {
    let mut browser = page_with_scripts("<html><body></body></html>", &[]);
    navigate_to(&mut browser, port, path);
    browser
}

fn navigate_to(browser: &mut BrowserState, port: u16, path: &str) {
    let url = format!("http://127.0.0.1:{port}{path}");
    let loaded = mb_page::navigation::load_remote_document(&url).expect("test page loads");
    browser.commit_navigation(HistoryEntry {
        address_input: url,
        document_html: loaded.document_html,
        stylesheet: loaded.stylesheet,
        link_sheets: loaded.link_sheets,
        images: loaded.images,
        font_data: loaded.font_data,
        font_files: loaded.font_files,
        external_scripts: loaded.external_scripts,
        current_url: Some(loaded.final_url),
        status_text: "loaded".into(),
        status_color: mb_page::palette::Tone::Muted,
        content_language: loaded.content_language,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });
}

fn fetches(seen: &Arc<Mutex<Vec<String>>>, path: &str) -> usize {
    seen.lock().unwrap().iter().filter(|p| *p == path).count()
}

fn frame(browser: &mut BrowserState) {
    let _ = browser.display_list(800, 600, &mb_page::input::WindowInput::default());
}

#[test]
fn appended_stylesheet_applies_and_fires_load() {
    // Fetched at connect, active (and `load`) in a task after the
    // inserting script; the view's cascade has it on the next frame.
    let (port, seen) = serve(&[(
        "/s.css",
        "200 OK",
        CSS,
        "#box { display: none; color: rgb(1, 2, 3) }",
    )]);
    let mut browser = served_page(
        port,
        "<html><body><div id=box>x</div><script>var log = [];\
         var box = document.getElementById('box');\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = '/s.css';\
         l.onload = function (e) {\
           log.push('load:' + (e.target === l) + ':' + getComputedStyle(box).display);\
         };\
         document.head.appendChild(l);\
         log.push('after:' + getComputedStyle(box).display);\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"after:block load:true:none\"");
    frame(&mut browser);
    assert!(
        browser.stylesheet.contains("rgb(1, 2, 3)"),
        "{}",
        browser.stylesheet
    );
    assert_eq!(fetches(&seen, "/s.css"), 1);
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn link_media_print_to_all_applies_sheet_without_refetch() {
    // google's shape: a document link with `media=print` whose `onload`
    // (and a sync `sheet` check) flips it to `all`.
    let (port, seen) = serve(&[
        ("/print.css", "200 OK", CSS, "#box { color: rgb(1, 2, 3) }"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><link id=ogb rel=stylesheet href=/print.css media=print></head>\
             <body><div id=box>x</div><script>var log = [];\
             var l = document.getElementById('ogb'), box = document.getElementById('box');\
             log.push('print:' + getComputedStyle(box).color);\
             l.onload = function () { l.media = 'all'; log.push('load'); };\
             if (l.sheet) log.push('sheet-ready');\
             window.addEventListener('load', function () {\
               log.push('all:' + getComputedStyle(box).color);\
             });\
             </script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        log_of(&mut browser),
        "\"print:rgb(0, 0, 0) sheet-ready load all:rgb(1, 2, 3)\""
    );
    frame(&mut browser);
    assert!(browser.stylesheet.contains("rgb(1, 2, 3)"));
    assert!(
        !browser.stylesheet.contains("@media print"),
        "{}",
        browser.stylesheet
    );
    assert_eq!(fetches(&seen, "/print.css"), 1);
}

#[test]
fn link_sheet_is_null_until_loaded() {
    let (port, _) = serve(&[("/s.css", "200 OK", CSS, "p { color: red }")]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = 's.css';\
         log.push(String(l.sheet));\
         document.head.appendChild(l);\
         log.push(String(l.sheet));\
         l.onload = function () {\
           var s = l.sheet;\
           log.push(s.href.slice(-6) + ':' + (s.ownerNode === l) + ':' + (l.sheet === s));\
         };\
         var bad = document.createElement('link'); bad.rel = 'stylesheet'; bad.href = '/nope.css';\
         bad.onerror = function (e) { log.push('error:' + String(bad.sheet) + ':' + e.type); };\
         document.head.appendChild(bad);\
         </script></body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"null null /s.css:true:true error:null:error\""
    );
}

#[test]
fn css_style_sheet_is_a_global_without_constructable_parts() {
    // Stage 3 off-table 2/6 (docs/compat-round5.md "3e 결정 2 뒤"): the
    // `link.sheet` class is the global `CSSStyleSheet`, so Lit's
    // `x instanceof CSSStyleSheet` (its `<style>` fallback) stops throwing
    // ReferenceError. No `replace` / `replaceSync` / `adoptedStyleSheets`,
    // so Lit's feature check keeps choosing the fallback. Since round 7
    // 4h `new CSSStyleSheet()` makes a detached sheet (github's selector
    // check — `js_api.rs` `a_constructed_style_sheet_…`).
    let (port, _) = serve(&[("/s.css", "200 OK", CSS, "p { color: red }")]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         log.push(typeof CSSStyleSheet);\
         log.push(Object.getOwnPropertyDescriptor(globalThis, 'CSSStyleSheet').enumerable);\
         log.push(({}) instanceof CSSStyleSheet);\
         log.push('replace' in CSSStyleSheet.prototype);\
         log.push('replaceSync' in CSSStyleSheet.prototype);\
         log.push('adoptedStyleSheets' in document);\
         try { new CSSStyleSheet(); log.push('constructed'); } catch (e) { log.push(e.name); }\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = 's.css';\
         l.onload = function () { log.push(l.sheet instanceof CSSStyleSheet); };\
         document.head.appendChild(l);\
         </script></body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"function false false false false false constructed true\""
    );
}

#[test]
fn cross_origin_css_rules_throws() {
    // CSSOM: a cross-origin sheet's rules throw SecurityError (no CORS
    // mode here — D2); a same-origin sheet answers an empty list.
    let (other, _) = serve(&[("/x.css", "200 OK", CSS, "p { color: red }")]);
    let (port, _) = serve(&[("/own.css", "200 OK", CSS, "p { color: blue }")]);
    let mut browser = served_page(
        port,
        &format!(
            "<html><body><script>var log = [];\
             function add(href) {{\
               var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = href;\
               l.onload = function () {{\
                 try {{ log.push('rules:' + l.sheet.cssRules.length); }}\
                 catch (e) {{ log.push(e.name); }}\
               }};\
               document.head.appendChild(l);\
             }}\
             add('/own.css'); add('http://127.0.0.1:{other}/x.css');\
             </script></body></html>"
        ),
    );
    assert_eq!(log_of(&mut browser), "\"rules:0 SecurityError\"");
}

#[test]
fn document_style_sheets_lists_style_and_link_sheets_in_tree_order() {
    // Compat round 7 2f: a live StyleSheetList of the document tree's
    // `<style>` and stylesheet `<link>` sheets, the same objects as
    // `link.sheet` / `style.sheet`, and one added by script shows at once.
    let (port, _) = serve(&[
        ("/a.css", "200 OK", CSS, "p { color: red }"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><link id=l rel=stylesheet href=/a.css media=screen>\
             <style id=s title=main>p { color: blue }</style><style id=e></style></head>\
             <body><script>var log = [];\
             var ss = document.styleSheets, l = document.getElementById('l'),\
                 s = document.getElementById('s');\
             log.push(ss.length + ':' + (ss instanceof StyleSheetList) + ':' + (document.styleSheets === ss));\
             log.push(ss[0].href.slice(-6) + ':' + (ss[0].ownerNode === l) + ':' + (ss[0] === l.sheet)\
               + ':' + ss[0].media.mediaText);\
             log.push(String(ss[1].href) + ':' + (ss.item(1).ownerNode === s) + ':' + (s.sheet === ss[1])\
               + ':' + ss[1].title + ':' + ss[1].type + ':' + (ss[1] instanceof CSSStyleSheet));\
             log.push(ss.item(9) + ':' + ss[9] + ':' + (1 in ss) + ':' + (9 in ss));\
             var n = 0; for (var x of ss) n++; log.push('iter:' + n);\
             log.push('rules:' + ss[1].cssRules.length + ':' + ss[1].cssRules[0].cssText\
               + ':' + ss[1].cssRules[0].selectorText + ':' + (ss[1].cssRules[0] instanceof CSSStyleRule)\
               + ':' + (ss[1].cssRules instanceof CSSRuleList));\
             var d = document.createElement('style'); log.push('detached:' + d.sheet);\
             document.head.appendChild(d); d.appendChild(document.createTextNode('b { color: red }'));\
             log.push('added:' + ss.length + ':' + (ss[ss.length - 1].ownerNode === d));\
             s.remove(); log.push('removed:' + ss.length + ':' + s.sheet);\
             </script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        log_of(&mut browser),
        "\"3:true:true /a.css:true:true:screen null:true:true:main:text/css:true \
         null:undefined:true:false iter:3 rules:1:p { color: blue }:p:true:true detached:null added:4:true \
         removed:3:null\""
    );
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn styled_components_rehydration_keeps_its_rules_through_insert_rule() {
    // styled-components' client start (bbc — compat round 7 2f): read the
    // server-rendered `<style data-styled>`, insert every rule into its own
    // empty `<style>` through `sheet.insertRule` (finding the sheet via
    // `document.styleSheets` / `ownerNode`), then remove the server tag.
    // The styles must not change; the edited rule list is the sheet.
    let (port, _) = serve(&[(
        "/page.html",
        "200 OK",
        HTML,
        "<html><head><style data-styled=\"\" data-styled-version=\"6\">\
         .scA1{color:rgb(1, 2, 3)}/*!sc*/\n\
         @media (min-width:1px){.scB2{color:rgb(4, 5, 6)}}/*!sc*/\n</style></head>\
         <body><div id=a class=scA1>x</div><div id=b class=scB2>y</div><script>var log = [];\
         var a = document.getElementById('a'), b = document.getElementById('b');\
         function colors() { return getComputedStyle(a).color + '|' + getComputedStyle(b).color; }\
         var before = colors();\
         var ssr = document.querySelector('style[data-styled]');\
         var tag = document.createElement('style'); tag.setAttribute('data-styled', 'active');\
         document.head.appendChild(tag); tag.appendChild(document.createTextNode(''));\
         var sheet = (function (e) {\
           for (var t = document.styleSheets, i = 0; i < t.length; i++)\
             if (t[i].ownerNode === e) return t[i];\
         })(tag);\
         var n = 0;\
         ssr.textContent.split('/*!sc*/\\n').forEach(function (r) {\
           if (r) log.push('at:' + sheet.insertRule(r, n++));\
         });\
         ssr.parentNode.removeChild(ssr);\
         log.push('same:' + (colors() === before) + ':' + before);\
         log.push(sheet.cssRules.length + ':' + sheet.cssRules[1].cssText + ':' + sheet.cssRules[1].type);\
         function fails(f) { try { f(); return 'ok'; } catch (e) { return e.name; } }\
         log.push(fails(function () { sheet.insertRule('.x{}', 9); })\
           + ':' + fails(function () { sheet.insertRule('.x{} .y{}', 0); })\
           + ':' + fails(function () { sheet.deleteRule(9); }));\
         sheet.deleteRule(0); log.push('deleted:' + colors());\
         </script></body></html>",
    )]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        log_of(&mut browser),
        "\"at:0 at:1 same:true:rgb(1, 2, 3)|rgb(4, 5, 6) \
         2:@media (min-width:1px){.scB2{color:rgb(4, 5, 6)}}:4 \
         IndexSizeError:SyntaxError:IndexSizeError deleted:rgb(0, 0, 0)|rgb(4, 5, 6)\""
    );
    // The view's own style pass sees the edited list too: the server tag
    // is gone, `.scB2` is still a rule, `.scA1` was deleted.
    frame(&mut browser);
    let sheets = format!("{:?}", browser.parsed_stylesheets);
    assert!(sheets.contains("scB2"), "{sheets}");
    assert!(!sheets.contains("scA1"), "{sheets}");
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn style_text_change_replaces_cssom_edits() {
    // Setting a `<style>`'s text makes a new sheet from it: earlier
    // `insertRule` edits are gone (Chrome's behavior).
    let (port, _) = serve(&[(
        "/page.html",
        "200 OK",
        HTML,
        "<html><head><style id=s>.p{color:rgb(1, 1, 1)}</style></head>\
         <body><div id=a class=q>x</div><script>var log = [];\
         var s = document.getElementById('s'), a = document.getElementById('a');\
         s.sheet.insertRule('.q{color:rgb(2, 2, 2)}', 1);\
         log.push(s.sheet.cssRules.length + ':' + getComputedStyle(a).color);\
         s.textContent = '.p{color:rgb(3, 3, 3)}';\
         log.push(s.sheet.cssRules.length + ':' + getComputedStyle(a).color);\
         </script></body></html>",
    )]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(log_of(&mut browser), "\"2:rgb(2, 2, 2) 1:rgb(0, 0, 0)\"");
}

#[test]
fn google_install_css_shape_sees_its_style_sheet() {
    // google's xjs base script (`_F_installCss`): count the sheets, add a
    // `<style>` to the head, check the count grew, then find the sheet by
    // `ownerNode` (an Array `find` over the list) and read its rules. It
    // threw on `document.styleSheets.length` before 2f. The last rule is
    // its `sentinel` style rule (`Wsa`).
    let (port, _) = serve(&[(
        "/page.html",
        "200 OK",
        HTML,
        "<html><head></head><body><script>var log = [];\
         var b = document.styleSheets.length, head = document.getElementsByTagName('HEAD')[0],\
             d = document.createElement('STYLE');\
         d.setAttribute('data-late-css', ''); head.appendChild(d);\
         d.appendChild(document.createTextNode('.x { color: red } sentinel{}'));\
         log.push(document.styleSheets.length <= b ? 'Cc' : 'grew');\
         var found = Array.prototype.find.call(document.styleSheets, function (c) {\
           return c.ownerNode === d; });\
         var r = found.cssRules, last = r[r.length - 1];\
         log.push((found === d.sheet) + ':' + r.length + ':'\
           + (last instanceof CSSStyleRule && last.selectorText === 'sentinel'));\
         </script></body></html>",
    )]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(log_of(&mut browser), "\"grew true:2:true\"");
    assert!(console_lines(&browser, "error").is_empty());
}

#[test]
fn initial_link_fires_load() {
    // The document's own links fire `load` (fetched) / `error` (not) as
    // parsing ends — after the parser-blocking scripts, before
    // `DOMContentLoaded`; the `onload` content attribute works too.
    let (port, _) = serve(&[
        ("/ok.css", "200 OK", CSS, "p { color: red }"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><script>var log = [];</script>\
             <link rel=stylesheet href=/ok.css onload=\"log.push('ok:' + event.type)\">\
             <link id=bad rel=stylesheet href=/missing.css></head><body><script>\
             document.getElementById('bad').addEventListener('error', function (e) {\
               log.push('bad:' + e.type + ':' + e.bubbles);\
             });\
             document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });\
             </script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(log_of(&mut browser), "\"ok:load bad:error:false dcl\"");
}

#[test]
fn computed_style_sees_dynamic_sheet() {
    // `getComputedStyle` composes the same per-link sheets as the view:
    // the dynamic sheet once loaded, then its `media` changing (no
    // refetch) and `disabled`.
    let (port, seen) = serve(&[("/c.css", "200 OK", CSS, "#box { color: rgb(9, 8, 7) }")]);
    let mut browser = served_page(
        port,
        "<html><body><div id=box>x</div><script>var log = [];\
         var box = document.getElementById('box');\
         function c() { return getComputedStyle(box).color; }\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = '/c.css';\
         l.onload = function () {\
           log.push(c()); l.media = 'print'; log.push(c()); l.media = '';\
           l.disabled = true; log.push(c()); l.disabled = false; log.push(c());\
         };\
         document.head.appendChild(l); log.push(c());\
         </script></body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"rgb(0, 0, 0) rgb(9, 8, 7) rgb(0, 0, 0) rgb(0, 0, 0) rgb(9, 8, 7)\""
    );
    assert_eq!(fetches(&seen, "/c.css"), 1);
}

#[test]
fn back_forward_restores_link_sheets() {
    // The per-link sheets ride in the history entry like scripts do.
    let (port, _) = serve(&[
        ("/a.css", "200 OK", CSS, "#a { color: rgb(4, 5, 6) }"),
        (
            "/a.html",
            "200 OK",
            HTML,
            "<html><head><link rel=stylesheet href=/a.css></head><body><p id=a>a</p></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/a.html");
    frame(&mut browser);
    assert!(browser.stylesheet.contains("rgb(4, 5, 6)"));
    let entry = browser.snapshot();
    browser.install_document(
        "<html><body><p>b</p></body></html>".into(),
        String::new(),
        HashMap::new(),
    );
    frame(&mut browser);
    assert!(!browser.stylesheet.contains("rgb(4, 5, 6)"));
    browser.commit_navigation(entry);
    frame(&mut browser);
    assert!(browser.stylesheet.contains("rgb(4, 5, 6)"));
    assert_eq!(
        run(
            &mut browser,
            "getComputedStyle(document.getElementById('a')).color"
        ),
        "\"rgb(4, 5, 6)\""
    );
}

// ---- 3c2: `<link>` and `<style>` sheets cascade in document order ----------

/// The view paints a solid rect of this colour (its cascade — not
/// `getComputedStyle`'s).
fn view_paints(browser: &mut BrowserState, (r, g, b): (u8, u8, u8)) -> bool {
    browser
        .display_list(800, 600, &mb_page::input::WindowInput::default())
        .iter()
        .any(|command| {
            matches!(
                command,
                mb_page::render::DisplayCommand::SolidRect(color, _)
                    if color.r == r && color.g == g && color.b == b
            )
        })
}

#[test]
fn later_link_beats_earlier_style() {
    // google's shape: the head `<style>` hides `.gb_R`, a link late in
    // the body shows it — same specificity, so document order decides.
    let (port, _) = serve(&[
        (
            "/s.css",
            "200 OK",
            CSS,
            "#box { color: rgb(2, 2, 2); background-color: rgb(2, 2, 2) }",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><style>#box { color: rgb(1, 1, 1); background-color: rgb(1, 1, 1) }</style></head>\
             <body><div id=box>x</div><link rel=stylesheet href=/s.css></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert!(view_paints(&mut browser, (2, 2, 2)));
    assert!(!view_paints(&mut browser, (1, 1, 1)));
    assert_eq!(
        run(
            &mut browser,
            "getComputedStyle(document.getElementById('box')).color"
        ),
        "\"rgb(2, 2, 2)\""
    );
}

#[test]
fn later_style_beats_earlier_link() {
    let (port, _) = serve(&[
        (
            "/s.css",
            "200 OK",
            CSS,
            "#box { color: rgb(2, 2, 2); background-color: rgb(2, 2, 2) }",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><link rel=stylesheet href=/s.css></head>\
             <body><div id=box>x</div><style>#box { color: rgb(1, 1, 1); background-color: rgb(1, 1, 1) }</style></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert!(view_paints(&mut browser, (1, 1, 1)));
    assert!(!view_paints(&mut browser, (2, 2, 2)));
    assert_eq!(
        run(
            &mut browser,
            "getComputedStyle(document.getElementById('box')).color"
        ),
        "\"rgb(1, 1, 1)\""
    );
}

#[test]
fn appended_link_after_style_beats_it() {
    let (port, _) = serve(&[(
        "/s.css",
        "200 OK",
        CSS,
        "#box { color: rgb(2, 2, 2); background-color: rgb(2, 2, 2) }",
    )]);
    let mut browser = served_page(
        port,
        "<html><head><style>#box { color: rgb(1, 1, 1); background-color: rgb(1, 1, 1) }</style></head>\
         <body><div id=box>x</div><script>var log = [];\
         var box = document.getElementById('box');\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = '/s.css';\
         l.onload = function () { log.push('load:' + getComputedStyle(box).color); };\
         document.body.appendChild(l);\
         log.push('before:' + getComputedStyle(box).color);\
         </script></body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"before:rgb(1, 1, 1) load:rgb(2, 2, 2)\""
    );
    assert!(view_paints(&mut browser, (2, 2, 2)));
    assert!(!view_paints(&mut browser, (1, 1, 1)));
}

#[test]
fn link_inserted_before_style_loses_to_it() {
    let (port, _) = serve(&[(
        "/s.css",
        "200 OK",
        CSS,
        "#box { color: rgb(2, 2, 2); background-color: rgb(2, 2, 2) }",
    )]);
    let mut browser = served_page(
        port,
        "<html><head><style id=st>#box { color: rgb(1, 1, 1); background-color: rgb(1, 1, 1) }</style></head>\
         <body><div id=box>x</div><script>var log = [];\
         var box = document.getElementById('box');\
         var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = '/s.css';\
         l.onload = function () { log.push('load:' + getComputedStyle(box).color); };\
         document.head.insertBefore(l, document.getElementById('st'));\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"load:rgb(1, 1, 1)\"");
    assert!(view_paints(&mut browser, (1, 1, 1)));
    assert!(!view_paints(&mut browser, (2, 2, 2)));
}

#[test]
fn computed_style_follows_document_sheet_order() {
    // style, link, style: each sheet wins over the ones before it.
    let (port, _) = serve(&[
        (
            "/s.css",
            "200 OK",
            CSS,
            "#a { color: rgb(2, 2, 2) } #b { color: rgb(2, 2, 2) }",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><style>#a { color: rgb(1, 1, 1) } #b { color: rgb(1, 1, 1) }</style>\
             <link rel=stylesheet href=/s.css>\
             <style>#b { color: rgb(3, 3, 3) }</style></head>\
             <body><p id=a>a</p><p id=b>b</p></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        run(
            &mut browser,
            "getComputedStyle(document.getElementById('a')).color + ' ' +\
             getComputedStyle(document.getElementById('b')).color"
        ),
        "\"rgb(2, 2, 2) rgb(3, 3, 3)\""
    );
}

#[test]
fn removed_style_leaves_the_sheet_list() {
    // A later `<style>` wins; removed, the link applies; put back before
    // the link, it loses to it.
    let (port, _) = serve(&[
        (
            "/s.css",
            "200 OK",
            CSS,
            "#box { color: rgb(2, 2, 2); background-color: rgb(2, 2, 2) }",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><head><link id=l rel=stylesheet href=/s.css></head>\
             <body><div id=box>x</div>\
             <style id=st>#box { color: rgb(1, 1, 1); background-color: rgb(1, 1, 1) }</style></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    let color = "getComputedStyle(document.getElementById('box')).color";
    assert_eq!(run(&mut browser, color), "\"rgb(1, 1, 1)\"");
    run(
        &mut browser,
        "window.st = document.getElementById('st'); st.remove()",
    );
    assert_eq!(run(&mut browser, color), "\"rgb(2, 2, 2)\"");
    assert!(view_paints(&mut browser, (2, 2, 2)));
    run(
        &mut browser,
        "document.head.insertBefore(st, document.getElementById('l'))",
    );
    assert_eq!(run(&mut browser, color), "\"rgb(2, 2, 2)\"");
    assert!(view_paints(&mut browser, (2, 2, 2)));
    assert!(!view_paints(&mut browser, (1, 1, 1)));
}

// ---- 3d: ES modules ----------------------------------------------------------

#[test]
fn module_static_import_runs_in_defer_order() {
    // A module runs with the deferred scripts, in document order, after
    // its static imports; all before `DOMContentLoaded`.
    let (port, _) = serve(&[
        (
            "/m.js",
            "200 OK",
            JS,
            "import { x } from './dep.js'; log.push('m:' + x);",
        ),
        (
            "/dep.js",
            "200 OK",
            JS,
            "export const x = 'dep'; log.push('dep');",
        ),
        ("/d.js", "200 OK", JS, "log.push('d');"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script>var log = ['c1'];\
             document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });</script>\
             <script type=module src=/m.js></script><script defer src=/d.js></script>\
             <script>log.push('c2');</script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(log_of(&mut browser), "\"c1 c2 dep m:dep d dcl\"");
}

#[test]
fn dynamic_import_resolves() {
    let (port, _) = serve(&[("/m.js", "200 OK", JS, "export const v = 'loaded';")]);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         import('/m.js').then(function (ns) { log.push(ns.v); }, function (e) { log.push('rejected:' + e); });\
         log.push('sync');</script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"sync loaded\"");
}

#[test]
fn dynamic_import_in_external_classic_script_resolves_against_its_url() {
    let (port, _) = serve(&[
        (
            "/js/a.js",
            "200 OK",
            JS,
            "import('./b.js').then(function (ns) { log.push(ns.v); }, function (e) { log.push('rejected'); });",
        ),
        ("/js/b.js", "200 OK", JS, "export const v = 'js/b';"),
        ("/b.js", "200 OK", JS, "export const v = 'root b';"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script>var log = [];</script><script src=js/a.js></script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(log_of(&mut browser), "\"js/b\"");
}

#[test]
fn import_meta_url_is_module_url() {
    let (port, _) = serve(&[
        ("/js/m.js", "200 OK", JS, "log.push(import.meta.url);"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script>var log = [];</script>\
             <script type=module src=/js/m.js></script>\
             <script type=module>log.push(import.meta.url);</script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        log_of(&mut browser),
        format!("\"http://127.0.0.1:{port}/js/m.js http://127.0.0.1:{port}/page.html\"")
    );
}

#[test]
fn import_maps_merge_first_wins() {
    // Two document maps and one a script inserts: merged, the first rule
    // for a specifier wins; an unmapped bare specifier is a TypeError.
    let (port, _) = serve(&[
        ("/a1.js", "200 OK", JS, "export default 'a1';"),
        ("/a2.js", "200 OK", JS, "export default 'a2';"),
        ("/b.js", "200 OK", JS, "export default 'b';"),
        ("/c.js", "200 OK", JS, "export default 'c';"),
        ("/lib/x.js", "200 OK", JS, "export default 'lib/x';"),
    ]);
    let mut browser = served_page(
        port,
        "<html><head>\
         <script type=importmap>{\"imports\": {\"a\": \"/a1.js\", \"lib/\": \"/lib/\"}}</script>\
         <script type=importmap>{\"imports\": {\"a\": \"/a2.js\", \"b\": \"/b.js\"}}</script>\
         </head><body><script>var log = [];\
         var m = document.createElement('script'); m.type = 'importmap';\
         m.textContent = '{\"imports\": {\"c\": \"/c.js\", \"b\": \"/a2.js\"}}';\
         document.head.appendChild(m);\
         function load(s) { return import(s).then(function (ns) { return ns.default; }, function (e) { return e.name; }); }\
         Promise.all([load('a'), load('b'), load('c'), load('lib/x.js'), load('zzz')])\
           .then(function (all) { log.push(all.join(',')); });\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"a1,b,c,lib/x,TypeError\"");
}

#[test]
fn nomodule_is_skipped_when_modules_run() {
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];</script>\
         <script nomodule>log.push('legacy');</script>\
         <script type=module>log.push('module');\
         var s = document.createElement('script'); s.noModule = true; s.setAttribute('nomodule', '');\
         s.textContent = \"log.push('dynamic legacy')\"; document.body.appendChild(s);\
         log.push('after');</script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"module after\"");
}

#[test]
fn module_is_strict_and_current_script_null() {
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];</script><script type=module>\
         log.push(String(document.currentScript));\
         try { undeclaredGlobal = 1; log.push('sloppy'); } catch (e) { log.push(e.name); }\
         log.push(typeof this);\
         </script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"null ReferenceError undefined\"");
}

#[test]
fn module_evaluation_error_reports_module_url() {
    let (port, _) = serve(&[
        ("/js/m.js", "200 OK", JS, "var a = 1;\nnull.boom;\n"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script type=module src=/js/m.js></script></body></html>",
        ),
    ]);
    let browser = navigated(port, "/page.html");
    let errors = console_lines(&browser, "error");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("Uncaught in script: "), "{errors:?}");
    assert!(
        errors[0].contains(&format!("http://127.0.0.1:{port}/js/m.js:2:")),
        "{errors:?}"
    );
}

#[test]
fn non_js_mime_module_fires_error() {
    // Chrome refuses a module served as something other than JavaScript
    // (a cached HTML soft-404 must be an `error`, not a syntax error).
    let (port, _) = serve(&[
        ("/html.js", "200 OK", HTML, "log.push('ran-html');"),
        ("/plain.js", "200 OK", "text/plain", "export default 1;"),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script>var log = [];</script>\
             <script type=module src=/html.js onload=\"log.push('load')\" onerror=\"log.push('error')\"></script>\
             <script>\
             var s = document.createElement('script'); s.type = 'module'; s.src = '/plain.js';\
             s.onerror = function () { log.push('dynamic-error'); };\
             document.body.appendChild(s);\
             import('/plain.js').then(function () { log.push('resolved'); }, function (e) { log.push(e.name); });\
             </script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    let log = log_of(&mut browser);
    for part in ["error", "dynamic-error", "TypeError"] {
        assert!(
            log.split(['"', ' ']).any(|p| p == part),
            "{part} missing: {log}"
        );
    }
    assert!(!log.contains("ran-html"), "{log}");
    assert!(!log.contains("resolved"), "{log}");
    assert!(!log.contains("load"), "{log}");
}

#[test]
fn module_graph_is_capped() {
    // A static import chain deeper than the cap (64) fails instead of
    // running on; one warning line.
    let bodies: Vec<String> = (0..80)
        .map(|n| format!("import './c{}.js'; log.push({n});", n + 1))
        .collect();
    let paths: Vec<String> = (0..80).map(|n| format!("/c{n}.js")).collect();
    let routes: Vec<(&str, &str, &str, &str)> = paths
        .iter()
        .zip(&bodies)
        .map(|(p, b)| (p.as_str(), "200 OK", JS, b.as_str()))
        .collect();
    let (port, _) = serve(&routes);
    let mut browser = served_page(
        port,
        "<html><body><script>var log = [];\
         import('/c0.js').then(function () { log.push('resolved'); }, function (e) { log.push('rejected'); });\
         </script></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"rejected\"");
    let warnings = console_lines(&browser, "warn");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("64"), "{warnings:?}");
}

#[test]
fn data_url_module_is_refused() {
    // Nothing executes from `data:` / `blob:` (compat round 5 보안).
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];</script>\
         <script type=module src=\"data:text/javascript,log.push('data-entry')\" onerror=\"log.push('error')\"></script>\
         <script>import('data:text/javascript,log.push(\"data-import\")')\
           .then(function () { log.push('resolved'); }, function (e) { log.push(e.name); });</script>\
         </body></html>",
        &[],
    );
    let log = log_of(&mut browser);
    assert!(!log.contains("data-"), "{log}");
    assert!(log.contains("error") && log.contains("TypeError"), "{log}");
}

// ---- compat round 7 0a: the shell's start URL installs like navigation ----

#[test]
fn start_url_page_has_its_link_sheets() {
    // mb-shell's start URL (`initial_state`) used to build the page from
    // the joined `stylesheet` alone — empty for an HTML document since
    // round 5 3c — so the first page had no `<link>` CSS at all. It now
    // lands through the navigation's install.
    let (port, _) = serve(&[
        (
            "/s.css",
            "200 OK",
            CSS,
            "#a { color: rgb(7, 8, 9); background-color: rgb(7, 8, 9); margin-top: 31px }",
        ),
        (
            "/a.html",
            "200 OK",
            HTML,
            "<html><head><link rel=stylesheet href=/s.css></head><body><p id=a>a</p></body></html>",
        ),
    ]);
    let url = format!("http://127.0.0.1:{port}/a.html");
    let mut browser = mb_page::state::initial_state(Some(url.clone()));
    assert_eq!(browser.address_input, url);
    assert_eq!(
        run(
            &mut browser,
            "var s = getComputedStyle(document.getElementById('a')); s.color + ' ' + s.marginTop"
        ),
        "\"rgb(7, 8, 9) 31px\""
    );
    assert!(view_paints(&mut browser, (7, 8, 9)));
    // The first page has nothing before it.
    let snapshot = browser.snapshot();
    browser.go_back();
    assert_eq!(browser.address_input, snapshot.address_input);
}

/// mb-shell's window records every page it lands on (compat round 7 stage
/// 5) and its start page lists them; a failed load is not a visit.
#[test]
fn a_window_records_visits_for_its_start_page() {
    let (port, _) = serve(&[(
        "/a.html",
        "200 OK",
        HTML,
        "<html><head><title> Page\nA </title></head><body>a</body></html>",
    )]);
    let dir = std::env::temp_dir().join(format!("mb-start-visits-{}", std::process::id()));
    let store = || mb_page::recent::RecentStore::at(dir.join("recent.tsv"));
    let options = || mb_page::state::StartOptions {
        recent: Some(store()),
        ..Default::default()
    };
    let url = format!("http://127.0.0.1:{port}/a.html");
    mb_page::state::start_state(Some(url.clone()), options());
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    mb_page::state::start_state(Some(format!("http://127.0.0.1:{closed}/x")), options());
    let entries = store().load();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].url.as_str(), entries[0].title.as_str()),
        (url.as_str(), "Page A")
    );
    let start = mb_page::state::start_state(None, options());
    assert!(start.document_html.contains(">Page A</span>"));
    assert!(
        start
            .document_html
            .contains(&format!("127.0.0.1:{port}/a.html"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// A box's page rect as "left top right bottom" (one frame after layout).
fn rect_of(browser: &mut BrowserState, width: usize, selector: &str) -> [f64; 4] {
    for _ in 0..2 {
        let _ = browser.display_list(width, 600, &mb_page::input::WindowInput::default());
    }
    let text = run(
        browser,
        &format!(
            "var r = document.querySelector('{selector}').getBoundingClientRect();\
             [r.left, r.top, r.right, r.bottom].join(' ')"
        ),
    );
    let v: Vec<f64> = text
        .trim_matches('"')
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    [v[0], v[1], v[2], v[3]]
}

/// Start page smoke B–D headless (compat round 7 stage 5): a visit shows
/// on the next start page, clicking its row opens it, and a narrow window
/// puts the agent card under the list instead of over it.
#[test]
fn the_start_page_opens_a_recent_visit_and_wraps_when_narrow() {
    let (port, _) = serve(&[(
        "/a.html",
        "200 OK",
        HTML,
        "<html><head><title>Page A</title></head><body>a</body></html>",
    )]);
    let dir = std::env::temp_dir().join(format!("mb-start-click-{}", std::process::id()));
    let store = || mb_page::recent::RecentStore::at(dir.join("recent.tsv"));
    let options = || mb_page::state::StartOptions {
        recent: Some(store()),
        ..Default::default()
    };
    let url = format!("http://127.0.0.1:{port}/a.html");
    mb_page::state::start_state(Some(url.clone()), options());

    // B — the next start page lists it.
    let mut start = mb_page::state::start_state(None, options());
    assert_eq!(
        run(&mut start, "document.querySelectorAll('.row').length"),
        "1"
    );

    // D — wide: card beside the list; 800px: card below it, same column.
    let list = rect_of(&mut start, 1280, ".list");
    let card = rect_of(&mut start, 1280, ".card");
    assert!(
        card[0] >= list[2],
        "wide: card right of the list {list:?} {card:?}"
    );
    let list = rect_of(&mut start, 800, ".list");
    let card = rect_of(&mut start, 800, ".card");
    assert!(
        card[1] >= list[3],
        "narrow: card under the list {list:?} {card:?}"
    );
    assert!(
        list[2] <= 800.0 && card[2] <= 800.0,
        "nothing wider than the window"
    );

    // C — a click on the row (800 wide) opens the page.
    let row = rect_of(&mut start, 800, ".row");
    let point = (
        ((row[0] + row[2]) / 2.0) as f32,
        ((row[1] + row[3]) / 2.0) as f32 + mb_page::chrome::CHROME_HEIGHT,
    );
    let _ = start.display_list(
        800,
        600,
        &mb_page::input::WindowInput {
            mouse_position: Some(point),
            left_mouse_pressed: true,
            ..mb_page::input::WindowInput::default()
        },
    );
    let mut frames = 0;
    while start.has_pending_navigation() && frames < 400 {
        let _ = start.display_list(800, 600, &mb_page::input::WindowInput::default());
        std::thread::sleep(std::time::Duration::from_millis(5));
        frames += 1;
    }
    assert_eq!(start.address_input, url);
    assert!(start.document_html.contains("<title>Page A</title>"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn start_url_failure_shows_the_error_page() {
    // A port nothing listens on (bound, then released).
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = format!("http://127.0.0.1:{port}/a.html");
    let browser = mb_page::state::initial_state(Some(url));
    assert_eq!(browser.status_text, "load failed");
    assert!(browser.current_url.is_none());
}

// ---- compat round 7 stage 2: naver's module graph -----------------------------

#[test]
fn body_modules_with_a_logger_dependency_render() {
    // naver's shape (docs/live-qa-2026-12-06.md §1): two root modules
    // statically import a logger that touches FormData / Blob /
    // sendBeacon / Headers while it is evaluated. One missing global threw
    // at evaluation and failed the whole graph — neither root ran and the
    // body stayed empty.
    let (port, seen) = serve(&[
        (
            "/nlog.js",
            "200 OK",
            JS,
            "const queue = new FormData();\
             queue.append('ev', 'pageview');\
             queue.append('blob', new Blob([JSON.stringify({ t: 1 })], { type: 'application/json' }));\
             const headers = new Headers({ 'X-Log': '1' });\
             export function send(path, data) {\
               return navigator.sendBeacon(path, data);\
             }\
             export const ready = send('/beacon', queue) && headers.has('x-log');",
        ),
        (
            "/cookie.js",
            "200 OK",
            JS,
            "export const cookies = { get: function () { return ''; } };",
        ),
        (
            "/main.js",
            "200 OK",
            JS,
            "import { cookies } from './cookie.js';\
             import { ready, send } from './nlog.js';\
             const form = new FormData(document.getElementById('search'));\
             document.getElementById('root').innerHTML =\
               '<section id=\"news\">뉴스판 ' + form.get('query') + '</section>';\
             log.push('main:' + ready + ':' + typeof cookies.get);\
             send('/beacon', 'main');",
        ),
        (
            "/search.js",
            "200 OK",
            JS,
            "import { ready } from './nlog.js'; log.push('search:' + ready);",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><script>var log = [];</script>\
             <form id=search><input name=query value=hi></form><div id=root></div>\
             <script type=module src=/main.js></script>\
             <script type=module src=/search.js></script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    browser.js.drain_pending_jobs();
    assert_eq!(log_of(&mut browser), "\"main:true:function search:true\"");
    assert!(console_lines(&browser, "error").is_empty());
    let painted = browser
        .display_list(800, 600, &mb_page::input::WindowInput::default())
        .iter()
        .any(|command| {
            matches!(command, mb_page::render::DisplayCommand::Text(t) if t.text.contains("뉴스판"))
        });
    assert!(painted, "the body module's content is painted");
    // Both beacons left after the module code that queued them.
    assert_eq!(fetches(&seen, "/beacon"), 2);
}

// ---- compat round 7 4b: a window paints before subresources ------------------

/// Like [`serve`], one thread per connection, but `gated` answers only
/// after the returned sender says so (or is dropped).
fn serve_gated(
    routes: &[(&str, &str, &str)],
    gated: &str,
) -> (u16, Arc<Mutex<Vec<String>>>, std::sync::mpsc::Sender<()>) {
    let routes: Arc<HashMap<String, (String, String)>> = Arc::new(
        routes
            .iter()
            .map(|(path, ctype, body)| (path.to_string(), (ctype.to_string(), body.to_string())))
            .collect(),
    );
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(Some(gate)));
    let gated = gated.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_server = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (routes, seen, gate, gated) = (
                routes.clone(),
                seen_server.clone(),
                gate.clone(),
                gated.clone(),
            );
            std::thread::spawn(move || {
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let head = String::from_utf8_lossy(&request[..n]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                seen.lock().unwrap().push(path.clone());
                if path == gated
                    && let Some(gate) = gate.lock().unwrap().take()
                {
                    let _ = gate.recv();
                }
                let (status, (ctype, body)) = match routes.get(&path) {
                    Some(found) => ("200 OK", found.clone()),
                    None => ("404 Not Found", ("text/plain".into(), "nope".into())),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    (port, seen, release)
}

/// A window's browser (progressive load on) navigated to `path`.
fn window_navigated(port: u16, path: &str) -> BrowserState {
    let mut browser = page_with_scripts("<html><body></body></html>", &[]);
    navigate_window(&mut browser, port, path);
    browser
}

fn navigate_window(browser: &mut BrowserState, port: u16, path: &str) {
    browser.set_progressive_load(true);
    navigate_to(browser, port, path);
}

/// Frames until `done` (at most ~5 s).
fn frames_until(browser: &mut BrowserState, mut done: impl FnMut(&mut BrowserState) -> bool) {
    for _ in 0..1000 {
        frame(browser);
        if done(browser) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never happened");
}

#[test]
fn a_window_paints_while_inserted_scripts_download_and_load_waits_for_them() {
    // The shell's frames don't stall on a page-inserted script: the page
    // paints, then the scripts run in insertion order once their bodies
    // are in, and the window's `load` comes after them (HTML) — both
    // downloads had started before either answered.
    let (port, seen, release) = serve_gated(
        &[
            ("/slow.js", JS, "log.push('slow:' + document.readyState);"),
            ("/fast.js", JS, "log.push('fast');"),
            (
                "/page.html",
                HTML,
                "<html><body><p>hello</p><script>var log = [];\
                 document.addEventListener('DOMContentLoaded', function () {\
                   ['/slow.js', '/fast.js'].forEach(function (src) {\
                     var s = document.createElement('script'); s.src = src; s.async = false;\
                     document.body.appendChild(s);\
                   });\
                   log.push('dcl');\
                 });\
                 window.addEventListener('load', function () { log.push('load:' + document.readyState); });\
                 </script></body></html>",
            ),
        ],
        "/slow.js",
    );
    let mut browser = window_navigated(port, "/page.html");
    frame(&mut browser);
    assert_eq!(log_of(&mut browser), "\"dcl\"");
    assert_eq!(run(&mut browser, "document.readyState"), "\"interactive\"");
    // Both requests reach the server while `slow` is held: the two
    // downloads were out together.
    frames_until(&mut browser, |_| {
        fetches(&seen, "/fast.js") == 1 && fetches(&seen, "/slow.js") == 1
    });
    frame(&mut browser);
    // `fast` is in but waits its turn behind `slow`.
    assert_eq!(log_of(&mut browser), "\"dcl\"");
    release.send(()).unwrap();
    frames_until(&mut browser, |b| log_of(b).contains("load"));
    assert_eq!(
        log_of(&mut browser),
        "\"dcl slow:interactive fast load:complete\""
    );
}

#[test]
fn without_progressive_load_the_load_runs_every_inserted_script() {
    // The agent, the probe and tests: the navigation waits for the
    // inserted scripts, as before 4b — `load` has fired by the time it
    // returns, without a frame.
    let (port, _, release) = serve_gated(
        &[
            ("/slow.js", JS, "log.push('slow');"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 var s = document.createElement('script'); s.src = '/slow.js';\
                 document.body.appendChild(s);\
                 window.addEventListener('load', function () { log.push('load'); });\
                 </script></body></html>",
            ),
        ],
        "/slow.js",
    );
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        release.send(()).unwrap();
    });
    let mut browser = navigated(port, "/page.html");
    releaser.join().unwrap();
    assert_eq!(log_of(&mut browser), "\"slow load\"");
}

#[test]
fn a_module_graph_downloads_its_static_imports_ahead() {
    // QuickJS asks for one module at a time; the host reads each body's
    // static imports and starts them at once — `c.js` (imported by `b.js`)
    // is requested while `b.js` is still held, and the graph still runs
    // in order.
    let (port, seen, release) = serve_gated(
        &[
            (
                "/a.js",
                JS,
                "import { b } from './b.js'; import './c.js'; log.push('a:' + b);",
            ),
            ("/b.js", JS, "export const b = 'b'; log.push('b');"),
            ("/c.js", JS, "log.push('c');"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];</script>\
                 <script type=module src=/a.js></script></body></html>",
            ),
        ],
        "/b.js",
    );
    let watcher = {
        let seen = seen.clone();
        std::thread::spawn(move || {
            for _ in 0..1000 {
                if fetches(&seen, "/c.js") == 1 {
                    let _ = release.send(());
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = release.send(());
            false
        })
    };
    let mut browser = navigated(port, "/page.html");
    browser.js.drain_pending_jobs();
    assert!(
        watcher.join().unwrap(),
        "c.js was requested only after b.js answered"
    );
    assert_eq!(log_of(&mut browser), "\"b c a:b\"");
}

#[test]
fn a_window_does_not_stand_still_for_what_a_module_imports() {
    // (It did, for each module that a slow server had, up to 30 s.)
    let (port, _, release) = serve_gated(
        &[
            ("/a.js", JS, "import './b.js'; log.push('a');"),
            ("/b.js", JS, "import './slow.js'; log.push('b');"),
            ("/slow.js", JS, "log.push('slow');"),
            ("/quick.js", JS, "log.push('quick');"),
            ("/after.js", JS, "log.push('after');"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });\
                 window.addEventListener('load', function () { log.push('load'); });</script>\
                 <script type=module src=/a.js></script>\
                 <script type=module async src=/quick.js></script>\
                 <script defer src=/after.js></script></body></html>",
            ),
        ],
        "/slow.js",
    );
    let mut browser = window_navigated(port, "/page.html");
    for _ in 0..20 {
        frame(&mut browser);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(log_of(&mut browser), "\"quick\"");
    assert!(browser.is_loading());
    release.send(()).unwrap();
    frames_until(&mut browser, |b| log_of(b).contains("load"));
    assert_eq!(log_of(&mut browser), "\"quick slow b a after dcl load\"");
    assert!(!browser.is_loading());
}

#[test]
fn modules_that_import_each_other_come_once() {
    let (port, seen, _release) = serve_gated(
        &[
            ("/a.js", JS, "import './b.js'; log.push('a');"),
            (
                "/b.js",
                JS,
                "import './a.js'; import './c.js'; log.push('b');",
            ),
            (
                "/c.js",
                JS,
                "import './c.js'; import './b.js'; log.push('c');",
            ),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 document.addEventListener('DOMContentLoaded', function () {\
                   var s = document.createElement('script'); s.type = 'module'; s.src = '/c.js?2';\
                   s.onload = function () { log.push('onload'); };\
                   document.body.appendChild(s); });</script>\
                 <script type=module src=/a.js></script></body></html>",
            ),
            (
                "/c.js?2",
                JS,
                "import '/c.js?2'; import './a.js'; log.push('c2');",
            ),
        ],
        "/none",
    );
    let mut browser = window_navigated(port, "/page.html");
    frames_until(&mut browser, |b| log_of(b).contains("onload"));
    assert_eq!(log_of(&mut browser), "\"c b a c2 onload\"");
    let count = ["/a.js", "/b.js", "/c.js", "/c.js?2"].map(|path| fetches(&seen, path));
    assert_eq!(count, [1, 1, 1, 1]);
}

#[test]
fn a_module_does_not_wait_for_what_is_too_deep() {
    let name = |n: usize| format!("/m{n}.js");
    let bodies: Vec<(String, String)> = (0..80)
        .map(|n| (name(n), format!("import '.{}';", name(n + 1))))
        .collect();
    let mut routes: Vec<(&str, &str, &str)> = bodies
        .iter()
        .map(|(path, body)| (path.as_str(), JS, body.as_str()))
        .collect();
    routes.push((
        "/page.html",
        HTML,
        "<html><body><script>var log = [];\
         document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });\
         </script><script type=module src=/m0.js onerror=\"log.push('error')\"></script></body></html>",
    ));
    let (port, seen, _release) = serve_gated(&routes, "/m70.js");
    let mut browser = window_navigated(port, "/page.html");
    frames_until(&mut browser, |b| log_of(b).contains("dcl"));
    assert_eq!(log_of(&mut browser), "\"error dcl\"");
    assert_eq!(fetches(&seen, "/m64.js"), 1);
    assert_eq!(fetches(&seen, "/m65.js"), 0);
}

#[test]
fn a_page_far_back_has_its_pictures_when_its_scripts_run() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='30' height='20'/>";
    let (port, _) = serve(&[
        ("/a.svg", "200 OK", "image/svg+xml", svg),
        (
            "/other.html",
            "200 OK",
            HTML,
            "<html><body>other</body></html>",
        ),
        (
            "/page.html",
            "200 OK",
            HTML,
            "<html><body><img id=i src=/a.svg><script>var log = [];\
             window.addEventListener('load', function () {\
               log.push(document.getElementById('i').naturalWidth); });</script></body></html>",
        ),
    ]);
    let mut browser = navigated(port, "/page.html");
    frame(&mut browser);
    assert_eq!(log_of(&mut browser), "\"30\"");
    for _ in 0..7 {
        navigate_to(&mut browser, port, "/other.html");
    }
    for _ in 0..7 {
        browser.go_back();
    }
    assert_eq!(log_of(&mut browser), "\"30\"");
}

#[test]
fn a_module_does_not_wait_for_an_import_in_a_comment() {
    let (port, seen, _release) = serve_gated(
        &[
            ("/b.js", JS, "log.push('b');"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });\
                 </script><script type=module>import './b.js'; // import './slow.js'\n\
                 log.push(\"import './slow.js'\".length);</script></body></html>",
            ),
        ],
        "/slow.js",
    );
    let mut browser = window_navigated(port, "/page.html");
    frames_until(&mut browser, |b| log_of(b).contains("dcl"));
    assert_eq!(log_of(&mut browser), "\"b 18 dcl\"");
    assert_eq!(fetches(&seen, "/b.js"), 1);
}

#[test]
fn a_window_does_not_stand_still_for_an_inserted_module() {
    let (port, seen, release) = serve_gated(
        &[
            ("/a.js", JS, "import './slow.js'; log.push('a');"),
            ("/slow.js", JS, "log.push('slow');"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 var s = document.createElement('script'); s.type = 'module'; s.src = '/a.js';\
                 s.onload = function () { log.push('onload'); };\
                 document.body.appendChild(s);</script></body></html>",
            ),
        ],
        "/slow.js",
    );
    let mut browser = window_navigated(port, "/page.html");
    frames_until(&mut browser, |_| fetches(&seen, "/slow.js") == 1);
    frame(&mut browser);
    assert_eq!(log_of(&mut browser), "\"\"");
    release.send(()).unwrap();
    frames_until(&mut browser, |b| log_of(b).contains("onload"));
    assert_eq!(log_of(&mut browser), "\"slow a onload\"");
}

#[test]
fn a_window_does_not_stand_still_for_an_inserted_sheet() {
    let (port, seen, release) = serve_gated(
        &[
            ("/slow.css", CSS, "p { width: 10px }"),
            ("/new.css", CSS, "p { width: 20px }"),
            (
                "/page.html",
                HTML,
                "<html><body><p>x</p><script>var log = [];\
                 window.addEventListener('load', function () { log.push('load'); });\
                 var l = document.createElement('link'); l.rel = 'stylesheet';\
                 l.onload = function () { log.push('sheet:' + l.sheet.href.slice(-8)); };\
                 l.href = '/slow.css'; document.head.appendChild(l);</script></body></html>",
            ),
        ],
        "/slow.css",
    );
    let mut browser = window_navigated(port, "/page.html");
    frames_until(&mut browser, |_| fetches(&seen, "/slow.css") == 1);
    frame(&mut browser);
    assert_eq!(log_of(&mut browser), "\"\"");
    // Another sheet for it, which comes first, is the one it has.
    run(&mut browser, "l.href = '/new.css'; ''");
    frames_until(&mut browser, |b| log_of(b).contains("load"));
    release.send(()).unwrap();
    for _ in 0..20 {
        frame(&mut browser);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(log_of(&mut browser), "\"sheet:/new.css load\"");
    let width = "document.querySelector('p').offsetWidth";
    assert_eq!(run(&mut browser, width), "20");
}

#[test]
fn a_link_that_goes_back_to_its_sheet_keeps_it() {
    // (The one it asked for in between came later and took its place.)
    for back in ["l.href = '/a.css'; ''", "l.removeAttribute('href'); ''"] {
        let (port, seen, release) = serve_gated(
            &[
                ("/a.css", CSS, "p { width: 10px }"),
                ("/slow.css", CSS, "p { width: 20px }"),
                (
                    "/page.html",
                    HTML,
                    "<html><head><link id=l rel=stylesheet href=/a.css></head>\
                     <body><p>x</p><script>var l = document.getElementById('l');</script>\
                     </body></html>",
                ),
            ],
            "/slow.css",
        );
        let mut browser = window_navigated(port, "/page.html");
        run(&mut browser, "l.href = '/slow.css'; ''");
        frames_until(&mut browser, |_| fetches(&seen, "/slow.css") == 1);
        run(&mut browser, back);
        release.send(()).unwrap();
        for _ in 0..20 {
            frame(&mut browser);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let width = "document.querySelector('p').offsetWidth";
        assert_ne!(run(&mut browser, width), "20", "{back}");
    }
}

#[test]
fn a_window_lands_before_its_images_and_folds_them_in_later() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='red'/></svg>";
    let (port, _, release) = serve_gated(
        &[
            ("/i.svg", "image/svg+xml", svg),
            (
                "/page.html",
                HTML,
                "<html><body><img src=/i.svg></body></html>",
            ),
        ],
        "/i.svg",
    );
    let url = format!("http://127.0.0.1:{port}/page.html");
    let mut browser = mb_page::state::initial_state_with(Some(url.clone()), true);
    assert!(browser.has_deferred_loads());
    assert!(browser.images.is_empty());
    frame(&mut browser);
    assert!(browser.images.is_empty());
    release.send(()).unwrap();
    frames_until(&mut browser, |b| !b.has_deferred_loads());
    assert!(
        browser
            .images
            .contains_key(&format!("http://127.0.0.1:{port}/i.svg"))
    );
    // Without progressive load the first frame already has it.
    let (port, _, release) = serve_gated(
        &[
            ("/i.svg", "image/svg+xml", svg),
            (
                "/page.html",
                HTML,
                "<html><body><img src=/i.svg></body></html>",
            ),
        ],
        "/none",
    );
    drop(release);
    let browser = mb_page::state::initial_state(Some(format!("http://127.0.0.1:{port}/page.html")));
    assert!(!browser.has_deferred_loads());
    assert!(
        browser
            .images
            .contains_key(&format!("http://127.0.0.1:{port}/i.svg"))
    );
}

/// A page that is left before its pictures came asks for them when it is back.
/// It has its icon and its own status line again, too.
#[test]
fn a_page_that_was_left_early_is_whole_when_it_is_back() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='red'/></svg>";
    let link = "<a href=/b.html style='position:fixed;left:0;top:0;width:200px;height:200px'>b</a>";
    let page = format!(
        "<html><head><link rel=icon href=/icon.svg>\
         <link rel=stylesheet href=/a.css></head><body>{link}</body></html>"
    );
    let (port, seen, release) = serve_gated(
        &[
            ("/icon.svg", "image/svg+xml", svg),
            ("/bg.svg", "image/svg+xml", svg),
            ("/a.css", CSS, "body { background-image: url(/bg.svg) }"),
            ("/a.html", HTML, &page),
            ("/b.html", HTML, "<html><body>b</body></html>"),
        ],
        "/bg.svg",
    );
    let start = format!("http://127.0.0.1:{port}/a.html");
    let mut browser = mb_page::state::initial_state_with(Some(start), true);
    frames_until(&mut browser, |b| b.favicon.is_some());
    let status = browser.status_text.clone();
    let at = Some((100.0, mb_page::chrome::CHROME_HEIGHT + 100.0));
    for (pressed, held) in [(true, true), (false, false)] {
        let input = mb_page::input::WindowInput {
            mouse_position: at,
            left_mouse_pressed: pressed,
            left_mouse_held: held,
            ..Default::default()
        };
        browser.display_list(800, 600, &input);
    }
    frames_until(&mut browser, |b| {
        b.address_input.ends_with("/b.html") && !b.is_loading()
    });
    assert!(browser.favicon.is_none());
    let back = mb_page::input::WindowInput {
        back_pressed: true,
        ..Default::default()
    };
    browser.display_list(800, 600, &back);
    assert!(browser.address_input.ends_with("/a.html"));
    assert_eq!(browser.status_text, status);
    assert!(browser.favicon.is_some());
    release.send(()).unwrap();
    frames_until(&mut browser, |b| !b.has_deferred_loads());
    let picture = format!("http://127.0.0.1:{port}/bg.svg");
    assert!(browser.images.contains_key(&picture));
    assert_eq!(fetches(&seen, "/bg.svg"), 2);
}

// ---- compat round 7 4c: fetch / XHR off the main thread ------------------------

#[test]
fn fetch_and_async_xhr_answer_from_the_event_loop() {
    // The call returns before the answer; the load (no progressive load)
    // still has every answer by the time it returns. An `onload` set
    // after `send()` fires (it came from the event loop); a synchronous
    // XHR answers inside `send()`; `abort()` drops an answer.
    let (port, _, release) = serve_gated(
        &[
            ("/a.json", "application/json", "{\"v\":1}"),
            ("/x.txt", "text/plain", "x-body"),
            ("/s.txt", "text/plain", "s-body"),
            ("/gone.txt", "text/plain", "never seen"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 fetch('/a.json').then(function (r) { return r.json(); })\
                   .then(function (j) { log.push('fetch:' + j.v); });\
                 var x = new XMLHttpRequest(); x.open('GET', '/x.txt'); x.send();\
                 log.push('after-send:' + x.readyState);\
                 x.onload = function () { log.push('xhr:' + x.responseText + ':' + x.readyState); };\
                 var s = new XMLHttpRequest(); s.open('GET', '/s.txt', false); s.send();\
                 log.push('sync:' + s.responseText);\
                 var g = new XMLHttpRequest(); g.open('GET', '/gone.txt');\
                 g.onload = function () { log.push('gone-loaded'); };\
                 g.onabort = function () { log.push('abort:' + g.readyState); };\
                 g.send(); g.abort(); log.push('after-abort:' + g.readyState);\
                 </script></body></html>",
            ),
        ],
        "/none",
    );
    drop(release);
    let mut browser = navigated(port, "/page.html");
    assert_eq!(
        log_of(&mut browser),
        "\"after-send:1 sync:s-body abort:4 after-abort:0 fetch:1 xhr:x-body:4\""
    );
}

#[test]
fn a_window_frame_does_not_wait_for_a_fetch() {
    // The shell: frames paint while a request is held at the server, and
    // an `AbortSignal` aborted meanwhile rejects it; the other request's
    // answer comes on whichever frame finds it in.
    let (port, _, release) = serve_gated(
        &[
            ("/slow.json", "application/json", "{\"v\":2}"),
            ("/held.json", "application/json", "{}"),
            (
                "/page.html",
                HTML,
                "<html><body><script>var log = [];\
                 fetch('/slow.json').then(function (r) { return r.json(); })\
                   .then(function (j) { log.push('slow:' + j.v); });\
                 var ctl = new AbortController();\
                 fetch('/held.json', { signal: ctl.signal }).then(function () { log.push('held'); },\
                   function (e) { log.push('aborted:' + e.name); });\
                 </script></body></html>",
            ),
        ],
        "/held.json",
    );
    // `/held.json` is held at the server: these frames paint with it out.
    let mut browser = window_navigated(port, "/page.html");
    frame(&mut browser);
    run(&mut browser, "ctl.abort()");
    frames_until(&mut browser, |b| log_of(b).contains("slow"));
    release.send(()).unwrap();
    frame(&mut browser);
    let log = log_of(&mut browser);
    assert!(
        log.contains("aborted:AbortError") && log.contains("slow:2") && !log.contains("held"),
        "{log}"
    );
}

#[test]
fn script_load_events_do_not_reach_a_window_capture_listener() {
    // twitch's web-vitals helper (s10-5a): a window capture `load`
    // listener re-adds itself whenever it fires. Inserted scripts' `load`
    // stops at document, so only the window's own `load` reaches it — once.
    let mut browser = page_with_scripts(
        "<html><body><script>var fired = 0;\
         function watch() { window.addEventListener('load', function () { fired++; watch(); }, true); }\
         watch();\
         for (var i = 0; i < 5; i++) { var s = document.createElement('script');\
           s.src = 'data:text/javascript,void 0'; document.body.appendChild(s); }\
         </script></body></html>",
        &[],
    );
    assert_eq!(run(&mut browser, "fired"), "1");
}

// ---- 10th survey A6: document.write ----------------------------------------

#[test]
fn document_write_puts_a_script_right_after_the_writer_and_runs_it_next() {
    // A loader writes a `<script src>` (ad tags, map SDKs): it lands right
    // after the writing script and runs before the document's next one,
    // which can use what it defined. Writes in one script join, so a tag
    // split across two calls still parses as one element.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];\
         document.write('<script src=\"sdk.js\"></scr' + 'ipt>');\
         document.write('<p id=\"w\">wr', 'itten');\
         document.writeln('</p>');\
         log.push('writer');</script>\
         <script>log.push('next:' + typeof sdk);</script></head><body></body></html>",
        &[(
            "sdk.js",
            "var sdk = {}; log.push('sdk:' + document.currentScript.getAttribute('src'));",
        )],
    );
    assert_eq!(log_of(&mut browser), "\"writer sdk:sdk.js next:object\"");
    assert_eq!(
        run(
            &mut browser,
            "var w = document.getElementById('w');\
             w.textContent + ' ' + w.previousElementSibling.getAttribute('src') + ' '\
             + w.previousElementSibling.previousElementSibling.textContent.slice(0, 12)"
        ),
        "\"written sdk.js var log = []\""
    );
}

#[test]
fn a_written_script_can_write_too() {
    // An inline written script runs where it was written, as
    // `currentScript`, and its own writes go after it.
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         document.write('<script>log.push(document.currentScript.id || \"inner\");\
         document.write(\"<b id=deep>d</b>\");</scr' + 'ipt>');</script>\
         <script>log.push('deep:' + !!document.getElementById('deep'));</script>\
         </body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"inner deep:true\"");
}

#[test]
fn a_document_written_external_script_is_fetched_when_written() {
    // Not one of the document's own `src`s, so not fetched with them: the
    // host fetches it once it is written, before the next script runs.
    let (port, seen) = serve(&[("/late.js", "200 OK", JS, "var late = 'here';")]);
    let mut browser = served_page(
        port,
        "<html><head><script>var log = [];\
         document.write('<script src=\"/late.js\"></scr' + 'ipt>');</script>\
         <script>log.push(typeof late === 'string' ? late : 'missing');</script>\
         </head><body></body></html>",
    );
    assert_eq!(log_of(&mut browser), "\"here\"");
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|p| *p == "/late.js")
            .count(),
        1
    );
}

#[test]
fn document_write_outside_the_parse_is_ignored_with_one_warning() {
    // After parsing (a listener, a timer, an async script) there is no
    // insertion point; Chrome ignores async scripts' writes and would wipe
    // the page after load — the engine keeps the page and warns once.
    let mut browser = page_with_scripts(
        "<html><body><p id=\"keep\">kept</p>\
         <script src=\"a.js\" async></script>\
         <script>window.addEventListener('load', function () { document.write('<p>gone</p>'); });\
         document.close();\
         var opened = document.open() === document;</script></body></html>",
        &[("a.js", "document.write('<p>async</p>');")],
    );
    assert_eq!(
        run(
            &mut browser,
            "document.querySelectorAll('p').length + ' '\
             + document.getElementById('keep').textContent + ' ' + opened"
        ),
        "\"1 kept true\""
    );
    let warnings: Vec<String> = console_lines(&browser, "warn")
        .into_iter()
        .filter(|line| line.starts_with("document.write()"))
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

#[test]
fn written_markup_parses_in_place_with_handlers_custom_elements_and_defer_order() {
    // What the parser does for each element it makes (Codex #64): a row
    // written inside a `<tbody>` stays a row, `onclick` becomes a listener,
    // a defined custom element upgrades and connects, and a written
    // `defer` script runs before the document's later one.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];\
         customElements.define('x-w', class extends HTMLElement {\
           connectedCallback() { log.push('x-w connected'); } });\
         document.write('<script src=\"d1.js\" defer></scr' + 'ipt>');</script>\
         <script src=\"d2.js\" defer></script></head>\
         <body><table><tbody><script>document.write('<tr id=\"r\"><td>c</td></tr>');</script>\
         </tbody></table>\
         <script>document.write('<button id=\"b\" onclick=\"log.push(&quot;clicked&quot;)\">b</button><x-w></x-w>');</script>\
         <script>document.getElementById('b').click();\
         log.push(document.getElementById('r').parentNode.tagName + ' ' + document.getElementById('r').children.length);</script>\
         </body></html>",
        &[("d1.js", "log.push('d1');"), ("d2.js", "log.push('d2');")],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"x-w connected clicked TBODY 1 d1 d2\""
    );
}

#[test]
fn written_external_scripts_fire_load_and_error() {
    // Loaders that start from `onload` or recover in `onerror` (Codex #64):
    // a written external script gets `load` after it ran, one whose body
    // didn't come gets `error` where it would have run.
    let mut browser = page_with_scripts(
        "<html><head><script>var log = [];\
         document.write('<script src=\"ok.js\" onload=\"log.push(&quot;load&quot;)\"></scr' + 'ipt>'\
           + '<script src=\"gone.js\" onerror=\"log.push(&quot;error&quot;)\"></scr' + 'ipt>');</script>\
         <script>log.push('next');</script></head><body></body></html>",
        &[("ok.js", "log.push('ok');")],
    );
    assert_eq!(log_of(&mut browser), "\"ok load error next\"");
}

#[test]
fn written_nodes_reach_observers_and_callback_scripts_run_once() {
    // Codex #64: a `MutationObserver` hears of the written nodes (one
    // childList record after the writing script), and a script that a
    // written custom element's `connectedCallback` inserts runs once.
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         new MutationObserver(function (records) {\
           records.forEach(function (r) {\
             if (r.target === document.body) log.push('mo:' + r.addedNodes[0].id + ':' + r.previousSibling.tagName);\
           });\
         }).observe(document.body, { childList: true, subtree: true });\
         customElements.define('x-init', class extends HTMLElement {\
           connectedCallback() {\
             var s = document.createElement('script');\
             s.textContent = 'log.push(\"init\")';\
             this.appendChild(s);\
           } });\
         document.write('<div id=\"w\"></div><x-init></x-init>');</script>\
         <script>log.push('next');</script></body></html>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"init mo:w:SCRIPT next\"");
}

#[test]
fn a_written_scripts_load_sees_what_it_wrote() {
    // Codex #64: an SDK written by a loader writes its own markup; its
    // `onload` initializer finds that markup, and runs before the scripts
    // the SDK wrote.
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         document.write('<script src=\"sdk.js\" onload=\"log.push(&quot;load:&quot; + !!document.getElementById(&quot;widget&quot;))\"></scr' + 'ipt>');</script>\
         <script>log.push('next');</script></body></html>",
        &[(
            "sdk.js",
            "document.write('<div id=\"widget\"></div><script>log.push(\"inner\")</scr' + 'ipt>');",
        )],
    );
    assert_eq!(log_of(&mut browser), "\"load:true inner next\"");
}

#[test]
fn a_top_level_script_of_a_snippet_document_writes_too() {
    // Codex #64: without `<html>` the scripts are top-level nodes; what
    // one writes goes right after it, at the top level.
    let mut browser = page_with_scripts(
        "<script>var log = []; document.write('<b id=\"w\">ok</b>');</script>\
         <script>log.push(document.getElementById('w').textContent + ' '\
           + Array.from(document.querySelectorAll('script, b')).map(function (e) { return e.tagName; }).join());</script>",
        &[],
    );
    assert_eq!(log_of(&mut browser), "\"ok SCRIPT,B,SCRIPT\"");
}

// ---- 10th survey: URL reflection, classList iteration ----------------------

#[test]
fn src_href_and_action_reflect_resolved_urls() {
    // ruliweb's loader does `new URL(script.src)`: HTML reflects these
    // attributes as URLs resolved against the document, for parsed and
    // made elements alike; a missing `src` is "", a form with no
    // `action` submits to the document.
    let (port, _) = serve(&[]);
    let mut browser = served_page(
        port,
        "<html><head><script id=\"ps\" src=\"/s.js\"></script></head><body>\
         <img id=\"i\" src=\"img/a.png\"><form id=\"f\"></form><form id=\"g\" action=\"go?x=1\"></form>\
         <script>var log = [new URL(document.getElementById('ps').src).pathname];\
         var s = document.createElement('script'); s.src = 'lib.js';\
         var fr = document.createElement('iframe'); fr.setAttribute('src', '/frame.html');\
         var b = document.createElement('base'); b.href = '/root/';\
         var p = location.origin;\
         log.push(s.src === p + '/lib.js', document.getElementById('i').src === p + '/img/a.png',\
           fr.src === p + '/frame.html', b.href === p + '/root/',\
           document.getElementById('f').action === p + '/page.html',\
           document.getElementById('g').action === p + '/go?x=1',\
           document.createElement('script').src === '', s.getAttribute('src'));</script>\
         </body></html>",
    );
    assert_eq!(
        log_of(&mut browser),
        "\"/s.js true true true true true true true lib.js\""
    );
}

#[test]
fn class_list_iterates_like_a_dom_token_list() {
    // youtube does `for (let e of T.classList)`: DOMTokenList is iterable
    // and has `length`, `item`, `value`, `forEach`, `entries`.
    let mut browser = page_with_scripts(
        "<html><body><div id=\"d\" class=\" a  b a\tc \"></div><script>\
         var cl = document.getElementById('d').classList, seen = [];\
         for (var c of cl) seen.push(c);\
         var each = []; cl.forEach(function (t, i) { each.push(i + t); });\
         var log = [seen.join(), [...cl].length, cl.length, cl.item(1), cl.item(9),\
           Array.from(cl.entries()).join('|'), each.join(), String(cl).trim()];\
         cl.value = 'x y'; log.push(document.getElementById('d').className);\
         </script></body></html>",
        &[],
    );
    assert_eq!(
        log_of(&mut browser),
        "\"a,b,c 3 3 b  0,a|1,b|2,c 0a,1b,2c a  b a\\tc x y\""
    );
}

#[test]
fn an_observed_custom_elements_class_list_keeps_its_iterator_and_live_value() {
    // Codex #71: a custom element observing `class` gets a wrapped
    // classList — it still iterates, `length` is live, and writing `value`
    // changes the attribute and reaches `attributeChangedCallback`.
    let mut browser = page_with_scripts(
        "<html><body><script>var log = [];\
         customElements.define('x-c', class extends HTMLElement {\
           static get observedAttributes() { return ['class']; }\
           attributeChangedCallback(n, o, v) { log.push('acc:' + v); } });\
         var el = document.createElement('x-c'); document.body.appendChild(el);\
         el.className = 'a b'; log.length = 0;\
         var cl = el.classList;\
         log.push([...cl].join(), cl.length);\
         cl.add('c'); log.push(cl.length);\
         cl.value = 'z'; log.push(el.className);\
         cl.forEach(function (t) { if (t === 'z') cl.add('y'); }); log.push(el.className);\
         el.classList.forEach(function (t, i, list) { if (i === 0) list.add('x'); }); log.push(el.className);</script></body></html>",
        &[],
    );
    // One callback per change: the `add` inside `forEach` reports
    // itself, `forEach` (a read) adds no second one, and the list it hands
    // its callback reports too (Codex #71).
    assert_eq!(
        log_of(&mut browser),
        "\"a,b 2 acc:a b c 3 acc:z z acc:z y z y acc:z y x z y x\""
    );
}

/// A window's page whose script asked for `/late` (type, body), driven like
/// the window drives it: with no input, a frame comes only when
/// `next_frame_delay` or the wake hook asks for one. `hook_late`: the window
/// sets its hook after the request went out (the start page).
fn a_late_answer_wakes_the_window(script: &str, late: (&str, &str), hook_late: bool) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let page = format!(
        "<html><body><script>var log = []; function done(t) {{ log.push('got:' + t); }}\
         {script}</script></body></html>"
    );
    let (port, seen, release) = serve_gated(
        &[("/late", late.0, late.1), ("/page.html", HTML, &page)],
        "/late",
    );
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let hook = Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let mut browser = page_with_scripts("<html><body></body></html>", &[]);
    if !hook_late {
        browser.set_navigation_wake(hook.clone());
    }
    navigate_window(&mut browser, port, "/page.html");
    frames_until(&mut browser, |_| fetches(&seen, "/late") == 1);
    if hook_late {
        // Without a hook the window looks again soon.
        browser.address_bar_focused = false;
        assert!(browser.next_frame_delay(0).is_some(), "{script}");
        browser.set_navigation_wake(hook);
    }
    // The caret in the address bar would wake the window by itself.
    browser.address_bar_focused = false;
    for _ in 0..5 {
        frame(&mut browser);
    }
    assert_eq!(browser.next_frame_delay(0), None, "asleep: {script}");
    assert_eq!(wakes.load(Ordering::SeqCst), 0, "{script}");
    release.send(()).unwrap();
    for _ in 0..1000 {
        if wakes.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 1, "{script}");
    frame(&mut browser);
    assert_eq!(log_of(&mut browser), "\"got:late\"", "{script}");
}

#[test]
fn what_a_script_asked_for_wakes_the_window_when_it_comes() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'></svg>";
    for hook_late in [false, true] {
        for (script, late) in [
            (
                "fetch('/late').then(function (r) { return r.text(); }).then(done);",
                ("text/plain", "late"),
            ),
            (
                "var x = new XMLHttpRequest(); x.onload = function () { done(x.responseText); };\
                 x.open('GET', '/late'); x.send();",
                ("text/plain", "late"),
            ),
            (
                "var s = document.createElement('script'); s.src = '/late';\
                 document.body.appendChild(s);",
                (JS, "done('late');"),
            ),
            (
                "var i = new Image(); i.onload = function () { done('late'); }; i.src = '/late';",
                ("image/svg+xml", svg),
            ),
        ] {
            a_late_answer_wakes_the_window(script, late, hook_late);
        }
    }
}

/// Drive frames until `/late` was asked for, then set the hook as `mb-shell
/// URL` does (after its start page loaded) and let the answer come: the
/// sleeping window has to be woken. `widths`: the window's before and after
/// the hook is set.
fn a_start_page_is_woken(what: &str, routes: &[(&str, &str, &str)], widths: [usize; 2]) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (port, seen, release) = serve_gated(routes, "/late");
    let url = format!("http://127.0.0.1:{port}/page.html");
    let mut browser = mb_page::state::initial_state_with(Some(url), true);
    browser.address_bar_focused = false;
    let input = mb_page::input::WindowInput::default();
    let paint = |browser: &mut BrowserState, width: usize| {
        for _ in 0..20 {
            let _ = browser.display_list(width, 600, &input);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    paint(&mut browser, widths[0]);
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    browser.set_navigation_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    for _ in 0..50 {
        paint(&mut browser, widths[1]);
        if fetches(&seen, "/late") == 1 {
            break;
        }
    }
    paint(&mut browser, widths[1]);
    assert_eq!(fetches(&seen, "/late"), 1, "{what}");
    assert_eq!(browser.next_frame_delay(0), None, "asleep: {what}");
    let before = wakes.load(Ordering::SeqCst);
    release.send(()).unwrap();
    for _ in 0..1000 {
        if wakes.load(Ordering::SeqCst) > before {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the window sleeps on: {what}");
}

#[test]
fn what_the_start_page_asked_for_wakes_a_window_that_came_later() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'></svg>";
    let picture = ("/late", "image/svg+xml", svg);
    let html = |body| ("/page.html", HTML, body);
    a_start_page_is_woken(
        "a document's picture",
        &[picture, html("<html><body><img src='/late'></body></html>")],
        [500, 500],
    );
    a_start_page_is_woken(
        "a script's navigation",
        &[
            ("/late", HTML, "<html><body>next</body></html>"),
            html(
                "<html><body><a id=a href='/late'>go</a>\
                 <script>document.getElementById('a').click();</script></body></html>",
            ),
        ],
        [500, 500],
    );
    // Its frame was there before the hook; a wider window wants another
    // picture in it.
    a_start_page_is_woken(
        "a frame's picture",
        &[
            picture,
            ("/small", "image/svg+xml", svg),
            html("<html><body><iframe src='/in.html' style='width:50%'></iframe></body></html>"),
            (
                "/in.html",
                HTML,
                "<html><body><img srcset='/small 300w, /late 900w' sizes='100vw'></body></html>",
            ),
        ],
        [500, 1600],
    );
    a_start_page_is_woken(
        "a frame's document",
        &[
            ("/late", HTML, "<html><body>in</body></html>"),
            html("<html><body><iframe src='/late'></iframe></body></html>"),
        ],
        [500, 500],
    );
}
