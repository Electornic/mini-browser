use super::*;

// ---- Step 5c (#7 in Notion): <button> + <form> submit ----

#[test]
fn enter_in_input_inside_form_dispatches_submit_event_on_the_form() {
    // Pressing Enter on a focused input that lives inside a form
    // is the classic "submit by keyboard" path. The submit handler
    // calls preventDefault so the browser doesn't try to navigate
    // (the action is relative + no current_url, which would land
    // on the error page and disturb subsequent assertions).
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var hits = 0;",
        "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
        "</script>",
        r#"<form id="f" action="/search"><input id="q" name="q" value="hi"/></form>"#,
    ));
    browser.address_bar_focused = false;
    // last root = form, child 0 = input
    browser.focused_node = browser.node_at_dom_path(&[0]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );
    // The submission leaves in the frame's activation drain (compat
    // round 5 1a).
    let _ = browser.display_list(800, 600, &input::WindowInput::default());

    assert_eq!(browser.js.execute("hits").unwrap(), "1");
}

#[test]
fn submit_event_target_is_the_form_not_the_input() {
    // The Event object's `target` must point at the <form>, not
    // at the input that triggered the submit. Real-world handlers
    // read e.target to read the form's attributes (action,
    // method) — this is the contract that lets them work.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var seen = '';",
        "document.getElementById('f').addEventListener('submit', function(e) { seen = e.target.tagName; e.preventDefault(); });",
        "</script>",
        r#"<form id="f"><input name="q"/></form>"#,
    ));
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );
    // The submission leaves in the frame's activation drain (compat
    // round 5 1a).
    let _ = browser.display_list(800, 600, &input::WindowInput::default());

    assert_eq!(browser.js.execute("seen").unwrap(), "\"FORM\"");
}

#[test]
fn enter_in_input_outside_form_does_not_attempt_navigation() {
    // No enclosing form → Enter is just keydown/keyup, no submit
    // is dispatched, no navigation attempted.
    let mut browser = browser_with_html(r#"<input id="q" value="hi"/>"#);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    // (A submission leaves in the frame's activation drain.)
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert!(!browser.status_text.ends_with("failed"));
}

#[test]
fn submit_prevent_default_blocks_form_navigation() {
    // The "JS suppresses a default browser action" path, applied
    // to form submit: the handler calls preventDefault and the
    // browser must not navigate. Without this, a relative action
    // + no current_url would fail and say so in the status.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "document.getElementById('f').addEventListener('submit', function(e) { e.preventDefault(); });",
        "</script>",
        r#"<form id="f" action="/search"><input id="q" name="q" value="hi"/></form>"#,
    ));
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    // (A submission leaves in the frame's activation drain.)
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert!(!browser.status_text.ends_with("failed"));
}

#[test]
fn keydown_prevent_default_on_enter_blocks_form_submit_dispatch() {
    // The earlier preventDefault gate (on `keydown`) must also
    // suppress the form submit — otherwise the same key press
    // would still trigger the form even though the script said
    // "don't act on this key".
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var trace = '';",
        "document.getElementById('q').addEventListener('keydown', function(e) { e.preventDefault(); });",
        "document.getElementById('f').addEventListener('submit',  function() { trace += 'submit;'; });",
        "</script>",
        r#"<form id="f"><input id="q" name="q"/></form>"#,
    ));
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    assert_eq!(browser.js.execute("trace").unwrap(), "\"\"");
}

#[test]
fn button_click_inside_form_dispatches_submit() {
    // A `<button>` with no explicit type defaults to type="submit"
    // per the HTML spec. Clicking it inside a form must fire the
    // submit event on that form. preventDefault keeps the test
    // off the navigation path.
    let mut browser = browser_with_html_and_css(
        concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
            "</script>",
            r#"<form id="f" action="/go"><button id="b">Submit</button></form>"#,
        ),
        r#"#b { display: block; width: 200px; height: 50px; }"#,
    );

    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );

    assert_eq!(browser.js.execute("hits").unwrap(), "1");
}

#[test]
fn click_focus_lands_on_the_right_element_when_head_and_scripts_precede_it() {
    // Layout drops <head> and <script>; the focus path used to be built
    // from layout child indices and resolved against the DOM, which put
    // focus on a sibling. Typing then went nowhere.
    let mut browser = browser_with_html_and_css(
        concat!(
            "<html><head><title>t</title><style>p{}</style></head><body>",
            "<script>var x = 1;</script><p>intro</p>",
            r#"<input id="name" style="display:block">"#,
            "</body></html>",
        ),
        "",
    );
    // Find the input's box via JS geometry, then click its middle.
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    let y: f32 = browser
        .js
        .execute(
            "var r = document.getElementById('name').getBoundingClientRect(); r.top + r.height / 2",
        )
        .unwrap()
        .parse()
        .unwrap();
    click_at(&mut browser, 20.0, y);
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            typed: "hi".into(),
            ..input::WindowInput::default()
        },
    );
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('name').getAttribute('value')")
            .unwrap(),
        "\"hi\""
    );
}

#[test]
fn inline_onclick_attribute_runs_with_this_and_can_return_false() {
    let mut browser = browser_with_html_and_css(
        concat!(
            r#"<div><a id="l" href="/elsewhere" style="display:block" "#,
            r#"onclick="window.who = this.id + ':' + event.type; return false">go</a></div>"#,
        ),
        "",
    );
    click_at(&mut browser, 5.0, 5.0);
    assert_eq!(browser.js.execute("window.who").unwrap(), "\"l:click\"");
    // `return false` prevented the link navigation.
    assert!(!browser.has_pending_navigation());
}

#[test]
fn clicking_a_checkbox_toggles_checked_and_fires_change() {
    let mut browser = browser_with_html_and_css(
        concat!(
            r#"<div><input id="c" type="checkbox">"#,
            "<script>var changes = 0;",
            "document.getElementById('c').addEventListener('change', function() { changes = changes + 1; });",
            "</script></div>",
        ),
        "#c { display: block; margin: 0; }",
    );
    click_at(&mut browser, 5.0, 5.0);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('c').getAttribute('checked') !== null")
            .unwrap(),
        "true"
    );
    click_at(&mut browser, 5.0, 5.0);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('c').getAttribute('checked') !== null")
            .unwrap(),
        "false"
    );
    assert_eq!(browser.js.execute("changes").unwrap(), "2");
}

#[test]
fn clicking_a_label_toggles_its_checkbox() {
    let mut browser = browser_with_html_and_css(
        r#"<div><label id="l" for="c">Agree</label><input id="c" type="checkbox"></div>"#,
        "#l { display: block; width: 200px; height: 30px; }",
    );
    click_at(&mut browser, 20.0, 10.0);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('c').getAttribute('checked') !== null")
            .unwrap(),
        "true"
    );
}

#[test]
fn selecting_a_radio_clears_the_rest_of_its_group() {
    let mut browser = browser_with_html_and_css(
        concat!(
            r#"<div><form><input id="a" type="radio" name="p" checked>"#,
            r#"<input id="b" type="radio" name="p"></form>"#,
            r#"<input id="other" type="radio" name="p" checked></div>"#,
        ),
        "input { display: block; margin: 0; }",
    );
    // #b is the second 13px box.
    click_at(&mut browser, 5.0, 18.0);
    let mut checked = |id: &str| {
        browser
            .js
            .execute(&format!(
                "document.getElementById('{id}').getAttribute('checked') !== null"
            ))
            .unwrap()
    };
    assert_eq!(checked("a"), "false");
    assert_eq!(checked("b"), "true");
    // Same name but outside the form: a different group.
    assert_eq!(checked("other"), "true");
}

// ---- compat round 7 1a: the form script API (docs/compat-round7.md) ----

/// Type into the focused field, then press Enter (one frame each, and a
/// settle frame for the activation drain).
fn type_and_enter(b: &mut BrowserState, text: &str) {
    act_key(
        b,
        input::WindowInput {
            typed: text.into(),
            ..input::WindowInput::default()
        },
    );
    act_key(
        b,
        input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
    );
    frame(b);
}

/// daum's shape: an `<input>` whose own keydown handler cancels Enter and
/// calls `form.submit()` on the form it reaches through `this.form`.
/// `submit()` fires no `submit` event (HTML) — the listener below never
/// runs — and the GET query carries the typed value.
#[test]
fn input_keydown_handler_submits_through_this_form() {
    let mut b = act_page(concat!(
        r#"<form id="f" name="sf" action="/search/top" method="get">"#,
        r#"<input type="hidden" name="w" value="tot"><input id="q" name="q">"#,
        r#"<button id="go" name="btn" value="1">Go</button></form>"#,
        "<script>document.forms.sf.addEventListener('submit', function () { this.elements.w.value = 'an event'; });",
        "document.getElementById('q').addEventListener('keydown', function (e) {",
        "  if (e.keyCode === 13) { e.preventDefault(); var n = this.form; n.submit(); } });</script>",
    ));
    act_focus(&mut b, "q");
    type_and_enter(&mut b, "안녕 a");
    // (`submit()` fires no event. Asking the page is too late where the
    // answer to the form is quick.)
    assert!(
        b.address_input
            .ends_with("/search/top?w=tot&q=%EC%95%88%EB%85%95+a"),
        "{}",
        b.address_input
    );
}

#[test]
fn form_surface_matches_html() {
    let mut b = act_page(concat!(
        r#"<form id="f" name="main"><input id="a" name="a"><fieldset id="fs"><select id="s" name="s"></select></fieldset>"#,
        r#"<input id="img" type="image"><div id="d"></div></form>"#,
        r#"<textarea id="t" form="f"></textarea><form id="g"></form><input id="loose">"#,
    ));
    assert_eq!(
        act_js(
            &mut b,
            "var f = document.getElementById('f'); \
             [document.forms.length, document.forms[1].id, document.forms.main === f, \
              f.elements.length, Array.from(f.elements).map(function (e) { return e.id; }).join('+'), \
              f.elements.a.id, f.length, document.getElementById('t').form === f, \
              document.getElementById('loose').form, document.getElementById('d').form, \
              f instanceof HTMLFormElement, document.getElementById('a') instanceof HTMLInputElement].join()"
        ),
        "\"2,g,true,4,a+fs+s+t,a,4,true,,,true,true\""
    );
    // Live: a control added later is there on the next read.
    assert_eq!(
        act_js(
            &mut b,
            "var els = document.getElementById('f').elements; var n = els.length; \
             var i = document.createElement('input'); document.getElementById('d').appendChild(i); \
             n + '->' + els.length"
        ),
        "\"4->5\""
    );
}

/// `requestSubmit(submitter)` validates, fires a `submit` event that
/// names the submitter, and the submitter's name / value and
/// `formaction` ride along.
#[test]
fn request_submit_validates_then_fires_submit_with_the_submitter() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/a"><input id="q" name="q" required>"#,
        r#"<button id="b" name="go" value="yes" formaction="/b">B</button><button id="c" type="button">C</button></form>"#,
        "<form id=\"other\"><button id=\"x\">X</button></form>",
        "<script>var log = []; var f = document.getElementById('f');",
        "f.addEventListener('submit', function (e) { log.push('submit:' + (e.submitter && e.submitter.id)); });",
        "document.getElementById('q').addEventListener('invalid', function () { log.push('invalid'); });</script>",
    ));
    assert_eq!(
        act_js(
            &mut b,
            "f.requestSubmit(); [f.checkValidity(), log.join()].join('|')"
        ),
        "\"false|invalid,invalid\"",
        "an empty required field stops it"
    );
    frame(&mut b);
    assert!(!b.address_input.contains("/a"), "{}", b.address_input);
    assert_eq!(
        act_js(
            &mut b,
            "var errs = []; \
             try { f.requestSubmit(document.getElementById('c')); } catch (e) { errs.push(e.name); } \
             try { f.requestSubmit(document.getElementById('x')); } catch (e) { errs.push(e.name); } \
             errs.join()"
        ),
        "\"TypeError,NotFoundError\""
    );
    act_js(
        &mut b,
        "log = []; document.getElementById('q').value = 'hi'; \
         f.requestSubmit(document.getElementById('b'));",
    );
    assert_eq!(act_js(&mut b, "log.join()"), "\"submit:b\"");
    frame(&mut b);
    assert!(
        b.address_input.ends_with("/b?q=hi&go=yes"),
        "{}",
        b.address_input
    );
}

#[test]
fn request_submit_canceled_does_not_submit() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/a"><input name="q" value="v"></form>"#,
        "<script>var f = document.getElementById('f');",
        "f.addEventListener('submit', function (e) { e.preventDefault(); });</script>",
    ));
    act_js(&mut b, "f.requestSubmit()");
    frame(&mut b);
    assert!(!b.address_input.contains("/a?"), "{}", b.address_input);
    act_js(&mut b, "f.submit()");
    frame(&mut b);
    assert!(b.address_input.ends_with("/a?q=v"), "{}", b.address_input);
}

/// A clicked submit button is the submitter: its name / value join the
/// query (HTML; Chrome sends `btnK=…` for google's button).
#[test]
fn clicked_submit_button_value_joins_the_query() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/s"><input id="q" name="q" value="x">"#,
        r#"<input id="k" type="submit" name="btnK" value="Search it"></form>"#,
    ));
    act_focus(&mut b, "q");
    act_key(
        &mut b,
        input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
    );
    frame(&mut b);
    assert!(
        b.address_input.ends_with("/s?q=x&btnK=Search+it"),
        "{}",
        b.address_input
    );
}

// ---- compat round 7 4h: `form.q` (daum's search URL carried `q` twice) ----

/// daum's shape: the submit handler finds each field it sets with
/// `form[name]` and adds a hidden `<input>` only when there is none. With
/// `form.q` missing it added a second `q`; Chrome sends one.
#[test]
fn a_submit_handler_reaches_controls_by_name_on_the_form() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/search" method="get"><fieldset>"#,
        r#"<input type="hidden" name="w" value="tot"><input type="hidden" name="sug" id="sug">"#,
        r#"<input id="q" name="q"></fieldset></form>"#,
        "<script>var f = document.getElementById('f');",
        "function setField(t, e) { if (f[t]) f[t].value = e; else f.querySelector('fieldset')",
        "  .insertAdjacentHTML('beforeend', '<input type=\"hidden\" value=\"' + e + '\" name=\"' + t + '\" >'); }",
        "f.addEventListener('submit', function () { setField('q', f.q.value); setField('DA', 'YZR');",
        "  f.querySelectorAll('input[type=hidden]').forEach(function (i) { if (i.value.trim() === '') i.remove(); }); });",
        "</script>",
    ));
    act_focus(&mut b, "q");
    type_and_enter(&mut b, "abc");
    assert!(
        b.address_input.ends_with("/search?w=tot&q=abc&DA=YZR"),
        "{}",
        b.address_input
    );
}

#[test]
fn form_named_and_indexed_access() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/a"><input id="i1" name="q"><input id="only-id">"#,
        r#"<input name="submit" id="s"><input name="action" id="act"></form>"#,
    ));
    assert_eq!(
        act_js(
            &mut b,
            "var f = document.getElementById('f'); \
             [f.q.id, f['only-id'].id, f[0].id, f[1].id, f[4], 'q' in f, 'nope' in f, f.nope, \
              typeof f.submit, typeof f.action, \
              f === document.forms[0], f instanceof HTMLFormElement, f.elements.q === f.q].join()"
        ),
        "\"i1,only-id,i1,only-id,,true,false,,function,string,true,true,true\""
    );
    // Expandos stay expandos; a control added later is found.
    assert_eq!(
        act_js(
            &mut b,
            "f.mine = 1; var i = document.createElement('input'); i.name = 'late'; f.appendChild(i); \
             [f.mine, f.late === i, f.length].join()"
        ),
        "\"1,true,5\""
    );
}
