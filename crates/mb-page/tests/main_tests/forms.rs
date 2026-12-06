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
    // is dispatched, no navigation attempted. The document HTML
    // stays exactly as parsed at construction time.
    let mut browser = browser_with_html(r#"<input id="q" value="hi"/>"#);
    let original_html = browser.document_html.clone();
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

    // No form means no navigation: the document stayed the same.
    assert_eq!(browser.document_html, original_html);
}

#[test]
fn submit_prevent_default_blocks_form_navigation() {
    // The "JS suppresses a default browser action" path, applied
    // to form submit: the handler calls preventDefault and the
    // browser must not navigate. Without this, a relative action
    // + no current_url would replace the document with an error
    // page, mutating `document_html`.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "document.getElementById('f').addEventListener('submit', function(e) { e.preventDefault(); });",
        "</script>",
        r#"<form id="f" action="/search"><input id="q" name="q" value="hi"/></form>"#,
    ));
    let original_html = browser.document_html.clone();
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

    assert_eq!(browser.document_html, original_html);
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
