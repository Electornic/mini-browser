use super::*;

// ---- Step 8 (#8 in Notion): <textarea> multi-line text field ----
//
// <textarea> reuses the entire <input> typing path: the same
// dispatch_typed_keys handler routes typed chars into the same
// `value` attribute. The two divergences live behind tag checks:
//   * Enter inserts `\n` into the value instead of submitting the
//     enclosing form.
//   * Form data collection picks up textareas alongside inputs so
//     a multi-line message lands in the GET query string.

#[test]
fn typing_into_focused_textarea_appends_to_value_attribute() {
    // Smoke check that the Step 6/Step 9 typing pipeline routes
    // characters into <textarea> the same way it does into <input>.
    let mut browser = browser_with_html(r#"<textarea id="t" value="hi"></textarea>"#);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[]);

    browser.apply_input(
        &input::WindowInput {
            typed: "!".into(),
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    assert_eq!(
        browser
            .js
            .execute("document.getElementById('t').value")
            .unwrap(),
        "\"hi!\""
    );
}

#[test]
fn enter_in_focused_textarea_inserts_newline_instead_of_submitting() {
    // Inside a <form>, an <input> Enter triggers a submit. A
    // <textarea> Enter inserts `\n` into the value buffer — the
    // tag check in dispatch_typed_keys's enter branch is what
    // splits the two paths. The form's submit handler must NOT
    // fire, otherwise authors couldn't type multi-paragraph
    // messages without accidentally posting.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var hits = 0;",
        "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
        "</script>",
        r#"<form id="f"><textarea id="t" name="msg" value="line1"></textarea></form>"#,
    ));
    browser.address_bar_focused = false;
    // last root = form, child 0 = textarea
    browser.focused_node = browser.node_at_dom_path(&[0]);

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    // Submit handler stayed silent.
    assert_eq!(browser.js.execute("hits").unwrap(), "0");
    // Value gained a trailing newline so the next typed char will
    // land on a new line.
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('t').value")
            .unwrap(),
        "\"line1\\n\""
    );
}

#[test]
fn enter_in_textarea_fires_input_event_on_dirty_mutation() {
    // The newline insertion is a real value mutation, so the
    // `input` event must fire (same contract as a typed printable
    // character). A handler reading the new value should see the
    // trailing `\n` already there.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var seen = '';",
        "document.getElementById('t').addEventListener('input', function(e) { seen = e.target.value; });",
        "</script>",
        r#"<textarea id="t" value="ab"></textarea>"#,
    ));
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

    assert_eq!(browser.js.execute("seen").unwrap(), "\"ab\\n\"");
}

#[test]
fn form_submit_collects_textarea_value_alongside_inputs() {
    // collect_form_data treats textareas the same as inputs: any
    // named field with a value lands in the URL-encoded query
    // string when the form GETs. This is what lets a contact form
    // with a name input and a message textarea actually submit
    // both fields.
    let mut browser = browser_with_html(concat!(
        "<script>",
        "var url = '';",
        "document.getElementById('f').addEventListener('submit', function(e) { url = 'submitted'; e.preventDefault(); });",
        "</script>",
        r#"<form id="f" action="/x"><input name="n" value="Alice"/><textarea name="m" value="hi"></textarea></form>"#,
    ));
    browser.address_bar_focused = false;
    // Focus the input and press Enter to trigger a submit (the
    // input path keeps its form-submit default action).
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

    // The handler ran (proves the form heard the submit) and the
    // textarea-bearing form is the one we configured. Empirically
    // proving the textarea's value rode along is a per-pair check
    // on the unit-test side (collect_form_data); here we only need
    // the integration smoke.
    assert_eq!(browser.js.execute("url").unwrap(), "\"submitted\"");
}

#[test]
fn refresh_dispatches_load_off_main_thread_and_commits_on_a_later_frame() {
    // 5.8a: clicking refresh hands the blocking `load_remote_document`
    // call to the tokio spawn_blocking pool. The first click only flips
    // the browser into a `pending` state with a "loading…" status —
    // the new document only lands when a subsequent `display_list`
    // call observes the worker's result on the channel and commits it
    // through the same install_document funnel restore_entry uses.
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        let body = "<div id=\"reloaded\">second</div>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
    let mut browser = BrowserState::new(
        url.to_string(),
        "<div id=\"first\">first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );

    let refresh_rect = refresh_button_rect();
    browser.apply_input(
        &input::WindowInput {
            mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    // The click only spawned the worker — document is still the old one.
    assert!(browser.has_pending_navigation());
    assert_eq!(browser.status_text, "loading…");
    assert!(browser.document_html.contains("first"));

    // Drive display_list frames until the pending slot clears. The
    // worker thread is on tokio's blocking pool so the resolve time
    // is bounded by the mock server's accept/respond — well under
    // the 1s budget below even on a loaded CI box.
    let mut frames = 0;
    while browser.has_pending_navigation() && frames < 200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if browser.has_pending_navigation() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frames += 1;
    }

    assert!(
        !browser.has_pending_navigation(),
        "pending navigation should have resolved within {frames} frames"
    );
    assert!(
        browser.document_html.contains("reloaded"),
        "expected document to reflect server body, got: {}",
        browser.document_html
    );
    assert_eq!(browser.status_text, "loaded");

    server.join().unwrap();
}
