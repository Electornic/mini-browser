use super::*;

#[test]
fn inline_script_runs_during_construction() {
    let mut browser = browser_with_html("<script>var phase2 = 42;</script>");
    assert_eq!(browser.js.execute("phase2").unwrap(), "42");
}

#[test]
fn inline_scripts_execute_in_document_order() {
    let mut browser =
        browser_with_html("<script>var n = 1;</script><div><script>n = n + 5;</script></div>");
    assert_eq!(browser.js.execute("n").unwrap(), "6");
}

#[test]
fn navigation_resets_js_runtime() {
    let mut browser = browser_with_html("<script>var leaked = 'first';</script>");
    assert_eq!(browser.js.execute("leaked").unwrap(), "\"first\"");
    // install_document funnels every navigation/back-forward; it must clear
    // page-defined globals so the next document starts clean.
    browser.install_document("<p>second</p>".into(), String::new(), HashMap::new());
    assert!(browser.js.execute("leaked").is_err());
}

fn console_errors(browser: &BrowserState) -> Vec<String> {
    browser
        .js
        .take_console_messages()
        .into_iter()
        .filter(|m| m.level == "error")
        .map(|m| m.text)
        .collect()
}

#[test]
fn uncaught_errors_are_attributed_to_the_running_or_registering_script() {
    // Round 6 P2 (docs/compat-round6.md D8): the probe's side list names
    // the script that was running — for a callback, the one that
    // registered it — not the top stack frame's (5차 daum: index.js died
    // inside a call into tiara). The console lines don't change.
    let browser = browser_with_html(
        "<div id=d></div><script>function tiara() { return null.x; }</script>\
         <script>tiara();</script>\
         <script>setTimeout(function () { tiara(); }, 0);</script>\
         <script>document.addEventListener('probe', function () { tiara(); });</script>\
         <script>document.dispatchEvent(new Event('probe'));\
           var s = document.createElement('script'); s.textContent = 'tiara()';\
           document.getElementById('d').appendChild(s);</script>",
    );
    let errors = console_errors(&browser);
    let notes: Vec<_> = mb_page::js::uncaught_survey()
        .into_iter()
        .filter(|n| errors.contains(&n.text))
        .collect();
    let by = |prefix: &str| -> Vec<String> {
        notes
            .iter()
            .filter(|n| n.text.starts_with(prefix))
            .map(|n| n.script.rsplit('#').next().unwrap_or_default().to_string())
            .collect()
    };
    // Top level: the second script, though the frame that threw is the
    // first one's (the line says `at …#inline-0`, as before).
    assert_eq!(
        by("Uncaught in script:"),
        ["inline-1", "dynamic-0"],
        "{notes:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.starts_with("Uncaught in script:") && e.contains("#inline-0:")),
        "{errors:?}"
    );
    // Callbacks: the script that registered them, not the dispatcher.
    assert_eq!(by("Uncaught in timer callback:"), ["inline-2"], "{notes:?}");
    assert_eq!(by("Uncaught in probe listener:"), ["inline-3"], "{notes:?}");
    assert_eq!(notes.len(), errors.len(), "{notes:?} {errors:?}");
}

#[test]
fn replaced_window_handler_runs_under_the_assigning_script() {
    // Round 6 P2 attribution for the window's `on*` slots: one listener
    // stands for the slot (its place among listeners is kept), but a
    // replacement handler runs under the script that assigned it.
    let browser = browser_with_html(
        "<script>window.onmessage = function () {};</script>\
         <script>window.onmessage = function () { return null.x; };</script>\
         <script>window.dispatchEvent(new Event('message'));</script>",
    );
    let errors = console_errors(&browser);
    let scripts: Vec<String> = mb_page::js::uncaught_survey()
        .into_iter()
        .filter(|n| errors.contains(&n.text) && n.text.starts_with("Uncaught in message listener:"))
        .map(|n| n.script.rsplit('#').next().unwrap_or_default().to_string())
        .collect();
    assert_eq!(scripts, ["inline-1"], "{errors:?}");
}

#[test]
fn install_document_reports_top_level_script_error_with_location() {
    // Top-level errors used to go to stderr only, as a bare `not a
    // function`; now the agent's console gets where and what.
    let browser = browser_with_html("<div><script>document.nope()</script></div>");
    let errors = console_errors(&browser);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let text = &errors[0];
    assert!(
        text.starts_with("Uncaught in script: not a function"),
        "{text}"
    );
    assert!(text.contains("near \"document.nope\""), "{text}");
    assert!(text.contains("#inline-0:1:"), "{text}");
}

#[test]
fn error_near_survives_non_ascii_text_before_the_call() {
    // quickjs-ng reports columns as UTF-8 byte offsets; with Hangul
    // before the failing call the excerpt used to land on a later
    // token (daum: `this.ws.removeEventListener` for `getContext`).
    let browser = browser_with_html(
        "<div><script>var t = \"가나다라마바사아자차카타파하\"; var c = {}; c.getContext('2d'); this.ws.removeEventListener('x')</script></div>",
    );
    let errors = console_errors(&browser);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("near \"c.getContext\""), "{}", errors[0]);
}

#[test]
fn cannot_read_property_error_names_the_undefined_member() {
    // Round 5 P4: `near` on quickjs-ng's `cannot read property` — the
    // excerpt `a.X.b` names `X`, the member that was undefined. Top
    // level, inside a function, a property read with no call, and one
    // inside a call's arguments.
    let browser = browser_with_html(
        "<div><script>var o = {}; var p = o.platform.replace(/x/, '');</script>\
             <script>function f(a) { return a.pathname.charAt(0); } f({});</script>\
             <script>var g = function () {}; var n = g.args.length;</script>\
             <script>var q = {}; var u = 'os/'.concat(q.platform.replace(/ /g, '_'));</script></div>",
    );
    let errors = console_errors(&browser);
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(
        errors[0].contains("cannot read property 'replace' of undefined"),
        "{}",
        errors[0]
    );
    assert!(
        errors[0].contains("near \"o.platform.replace\""),
        "{}",
        errors[0]
    );
    assert!(
        errors[1].contains("near \"a.pathname.charAt\""),
        "{}",
        errors[1]
    );
    assert!(
        errors[2].contains("near \"g.args.length\""),
        "{}",
        errors[2]
    );
    // The column is the read's start, past `concat(`: not `concat`.
    assert!(
        errors[3].contains("near \"q.platform.replace\""),
        "{}",
        errors[3]
    );
}

#[test]
fn script_survey_stats_count_classic_scripts_run_and_completed() {
    // Probe-only, process-wide (compat round 4 P4): other tests run
    // scripts in parallel, so only lower bounds hold.
    let before = mb_page::js::script_survey_stats();
    let _browser = browser_with_html(
        "<div><script>var ok = 1;</script><script>document.nope()</script><script type=\"application/json\">{}</script></div>",
    );
    let after = mb_page::js::script_survey_stats();
    assert!(after.run >= before.run + 2, "{before:?} → {after:?}");
    assert!(after.completed > before.completed, "{before:?} → {after:?}");
    assert!(
        after.run - before.run > after.completed - before.completed,
        "the throwing script did not complete: {before:?} → {after:?}"
    );
}

#[test]
fn script_survey_counts_dynamic_scripts_per_insertion_method() {
    // Round 5 P1 (probe only, per thread): a script made by
    // createElement counts once when an insertion method connects it —
    // appendChild, insertBefore (the GA snippet), append, before. Not
    // innerHTML's, not JSON-LD, not an empty one, not a move.
    let before = mb_page::js::script_survey_stats();
    let _browser = browser_with_html(
        "<div id=host><p id=first>x</p><script>\
             var host = document.getElementById('host');\
             function make(src) { var s = document.createElement('script'); s.src = src; return s; }\
             var a = make('/a.js'); host.appendChild(a);\
             host.insertBefore(make('/b.js'), document.getElementById('first'));\
             host.append(make('/c.js'));\
             document.getElementById('first').before(make('/d.js'));\
             host.appendChild(a);\
             var json = document.createElement('script'); json.type = 'application/ld+json'; json.textContent = '{}';\
             host.appendChild(json);\
             host.appendChild(document.createElement('script'));\
             var detached = document.createElement('div'); detached.appendChild(make('/e.js'));\
             host.insertAdjacentHTML('beforeend', '<script src=/f.js></scr' + 'ipt>');\
             host.innerHTML += '<script>var z = 1;</scr' + 'ipt>';\
             </script></div>",
    );
    let after = mb_page::js::script_survey_stats();
    assert_eq!(after.dynamic - before.dynamic, 4, "{before:?} → {after:?}");
    assert_eq!(
        after.dynamic_completed, before.dynamic_completed,
        "none runs yet"
    );
    // The parser's own script is classic, not dynamic.
    assert_eq!(after.run - before.run, 1);
}

#[test]
fn script_survey_counts_detached_subtree_scripts_when_connected() {
    let before = mb_page::js::script_survey_stats();
    let _browser = browser_with_html(
        "<div id=host><script>\
             var box = document.createElement('div');\
             var s = document.createElement('script'); s.textContent = 'var y = 2;';\
             box.appendChild(s);\
             var t = document.createElement('script'); t.type = 'module'; t.src = '/m.js';\
             box.appendChild(t);\
             document.getElementById('host').appendChild(box);\
             </script></div>",
    );
    let after = mb_page::js::script_survey_stats();
    assert_eq!(after.dynamic - before.dynamic, 2, "classic + module");
}

#[test]
fn script_survey_counts_modules_and_nomodule_apart() {
    // The document's module scripts (counted; neither completes here —
    // `/app.js` and `/x.js` aren't served), nomodule classics (skipped
    // since modules run — round 5 3d), JSON-LD in neither.
    let before = mb_page::js::script_survey_stats();
    let _browser = browser_with_html(
        "<div><script type=module src=/app.js></script><script type=module>import x from '/x.js';</script>\
             <script type=module></script><script nomodule>var legacy = 1;</script>\
             <script nomodule>document.nope()</script><script type=application/ld+json>{}</script>\
             <script>var plain = 1;</script></div>",
    );
    let after = mb_page::js::script_survey_stats();
    assert_eq!(
        after.modules - before.modules,
        2,
        "external + inline with text"
    );
    assert_eq!(after.modules_completed, before.modules_completed);
    assert_eq!(after.nomodule_run, before.nomodule_run);
    assert_eq!(after.nomodule_completed, before.nomodule_completed);
    assert_eq!(after.run - before.run, 1);
    assert_eq!(after.completed - before.completed, 1);
}

#[test]
fn listener_error_has_location() {
    // The listener is defined by the top-level run and throws later —
    // same locator, source found again by the script label.
    let mut browser = browser_with_html_and_css(
        "<script>var a = 1;</script><script>document.getElementById('host').addEventListener('click', function () {\n  window.nope();\n});</script><div id=\"host\"></div>",
        "#host { width: 200px; height: 100px; }",
    );
    assert!(console_errors(&browser).is_empty());
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    let errors = console_errors(&browser);
    assert_eq!(
        errors,
        vec![
            "Uncaught in click listener: TypeError: not a function (near \"window.nope\") at about:blank#inline-1:2:10"
                .to_string()
        ]
    );
}

fn browser_with_externals(html: &str, externals: HashMap<String, String>) -> BrowserState {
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

#[test]
fn external_script_body_runs_when_present_in_externals_map() {
    let externals = HashMap::from([("lib.js".to_string(), "var lib = 7;".to_string())]);
    let mut browser = browser_with_externals(r#"<script src="lib.js"></script>"#, externals);
    assert_eq!(browser.js.execute("lib").unwrap(), "7");
}

#[test]
fn external_script_with_missing_body_is_silently_skipped() {
    // Empty externals map simulates a fetch failure — `missing.js` simply has
    // no entry. The browser must not error; later inline scripts must still run.
    let mut browser = browser_with_externals(
        r#"<script src="missing.js"></script><script>var still_ran = 1;</script>"#,
        HashMap::new(),
    );
    assert_eq!(browser.js.execute("still_ran").unwrap(), "1");
}

#[test]
fn inline_script_can_read_dom_via_document_get_element_by_id() {
    // Run a <script> that depends on `document.getElementById` resolving
    // against the page's parsed DOM. Confirms the browser-level wiring
    // (BrowserState::run_scripts → js.bind_document → js.execute) hands
    // the engine the document it just installed, not an empty tree.
    let mut browser = browser_with_html(
        r#"<div id="hero">welcome</div><script>var greeting = document.getElementById('hero').textContent;</script>"#,
    );
    assert_eq!(browser.js.execute("greeting").unwrap(), "\"welcome\"");
}

#[test]
fn navigation_rebinds_dom_for_next_document() {
    // After install_document a new page, the same JS APIs must resolve
    // against the new DOM. Catches a regression where bind_document is
    // forgotten on the second-and-later install path.
    let mut browser = browser_with_html(r#"<p id="x">first</p>"#);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('x').textContent")
            .unwrap(),
        "\"first\""
    );
    browser.install_document(
        r#"<p id="y">second</p>"#.into(),
        String::new(),
        HashMap::new(),
    );
    assert_eq!(
        browser.js.execute("document.getElementById('x')").unwrap(),
        "null"
    );
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('y').textContent")
            .unwrap(),
        "\"second\""
    );
}

#[test]
fn inline_and_external_scripts_execute_in_document_order() {
    // The order must be: inline 'a' → external 'b' → inline 'c'. If externals
    // were appended after all inlines (or vice versa), `seq` would not be "abc".
    let externals = HashMap::from([("b.js".to_string(), r#"seq += "b";"#.to_string())]);
    let mut browser = browser_with_externals(
        r#"<script>var seq = "a";</script><script src="b.js"></script><script>seq += "c";</script>"#,
        externals,
    );
    assert_eq!(browser.js.execute("seq").unwrap(), "\"abc\"");
}

#[test]
fn inline_script_text_content_mutation_persists_in_browser_dom() {
    // Step 5.1 contract: BrowserState's `parsed_document` Rc and the
    // JsRuntime's Rc point at the same arena. A script that mutates the
    // DOM at install time must therefore be observable by BrowserState
    // post-construction — that's what feeds the next frame's layout.
    let browser = browser_with_html(
        r#"<div id="host"><div id="x"></div><script>document.getElementById('x').textContent='hi';</script></div>"#,
    );
    let document = browser.parsed_document.borrow();
    let host = document.roots()[0];
    let host_kids = &document.get(host).unwrap().children;
    // host has [div#x, script]; div#x is the first child after parsing.
    let target = host_kids[0];
    let target_kids = &document.get(target).unwrap().children;
    assert_eq!(target_kids.len(), 1);
    assert_eq!(document.text(target_kids[0]), Some("hi"));
}

#[test]
fn inline_script_insert_before_persists_in_browser_dom() {
    // Step 5.2: insertBefore must reach the same arena as appendChild
    // does. Builds a list with two preexisting <li>s and threads a third
    // one between them at install time.
    let browser = browser_with_html(
        r#"<ul id="list"><li id="a">a</li><li id="c">c</li></ul><script>
                 var list = document.getElementById('list');
                 var c = document.getElementById('c');
                 var b = document.createElement('li');
                 b.textContent = 'b';
                 list.insertBefore(b, c);
               </script>"#,
    );
    let document = browser.parsed_document.borrow();
    let ul = document.roots()[0];
    let kids = &document.get(ul).unwrap().children;
    assert_eq!(kids.len(), 3);
    // Final order is a, b, c — so kids[1] is the freshly inserted <li>.
    let li_b = kids[1];
    let li_b_kids = &document.get(li_b).unwrap().children;
    assert_eq!(li_b_kids.len(), 1);
    assert_eq!(document.text(li_b_kids[0]), Some("b"));
}

#[test]
fn inline_script_create_text_node_appended_persists_in_browser_dom() {
    // The other half of the Step 5.2 surface: createTextNode produces a
    // Text node whose NodeId is appendable into the same arena. Without
    // this, scripts wanting to insert plain text would have to resort to
    // textContent= replacement, which clobbers any pre-existing children.
    let browser = browser_with_html(
        r#"<p id="host">existing </p><script>
                 var host = document.getElementById('host');
                 host.appendChild(document.createTextNode('appended'));
               </script>"#,
    );
    let document = browser.parsed_document.borrow();
    let host = document.roots()[0];
    let kids = &document.get(host).unwrap().children;
    // Two text-node siblings: the parser-produced "existing " and the
    // script-appended "appended". The element survives intact.
    assert_eq!(kids.len(), 2);
    assert_eq!(document.text(kids[0]), Some("existing "));
    assert_eq!(document.text(kids[1]), Some("appended"));
}

#[test]
fn inline_script_append_child_persists_in_browser_dom() {
    // Same arena-sharing contract, exercised through createElement +
    // appendChild + textContent setter chained together — a regression
    // here means the mutation API isn't really mutating BrowserState's
    // arena, even if it round-trips through the JS bridge alone.
    let browser = browser_with_html(
        r#"<ul id="list"></ul><script>
                 var list = document.getElementById('list');
                 var li = document.createElement('li');
                 li.textContent = 'one';
                 list.appendChild(li);
               </script>"#,
    );
    let document = browser.parsed_document.borrow();
    // <ul> is the first root; after the script, it should have exactly
    // one <li> child with text "one".
    let ul = document.roots()[0];
    let kids = &document.get(ul).unwrap().children;
    assert_eq!(kids.len(), 1);
    let li_kids = &document.get(kids[0]).unwrap().children;
    assert_eq!(li_kids.len(), 1);
    assert_eq!(document.text(li_kids[0]), Some("one"));
}
