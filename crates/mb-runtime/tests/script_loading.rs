//! Compat round 5 step 3 — the script loading model
//! (docs/compat-round5.md "3단계"): the order of a document's scripts
//! (3a), dynamically inserted `<script>` (3b) and `<link rel=stylesheet>`
//! (3c), ES modules (3d). Pages run through `BrowserState`, scripts and
//! all; each test reads back what the page's own scripts logged.

use std::collections::HashMap;

use mb_runtime::state::BrowserState;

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
