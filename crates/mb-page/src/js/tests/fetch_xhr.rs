use super::*;

// -------- 4.8d fetch / xhr surface tests (network-free) --------

#[test]
fn fetch_is_a_function_returning_a_promise() {
    let mut rt = fresh();
    assert_eq!(rt.execute("typeof fetch").unwrap(), "\"function\"");
    // Use an unsupported scheme so net::Url::parse rejects without
    // hitting the network — the rejection still proves `fetch`
    // returns a Promise (then/catch are present on the rejected
    // promise the surface returns).
    rt.execute(
        r#"var caught = null;
               fetch('foo://bad').catch(function(err){ caught = String(err); });"#,
    )
    .unwrap();
    let observed = rt
        .execute("typeof caught === 'string' && caught.length > 0")
        .unwrap();
    assert_eq!(observed, "true");
}

#[test]
fn fetch_rejects_when_init_is_not_an_object() {
    let mut rt = fresh();
    rt.execute(
        r#"var rejected = false;
               fetch('foo://bad', 42).catch(function(){ rejected = true; });"#,
    )
    .unwrap();
    assert_eq!(rt.execute("rejected").unwrap(), "true");
}

#[test]
fn xmlhttprequest_constructor_starts_in_unsent_state() {
    let mut rt = fresh();
    rt.execute("var xhr = new XMLHttpRequest()").unwrap();
    assert_eq!(rt.execute("xhr.readyState").unwrap(), "0");
    assert_eq!(rt.execute("xhr.UNSENT").unwrap(), "0");
    assert_eq!(rt.execute("xhr.DONE").unwrap(), "4");
    // Class-side constants.
    assert_eq!(rt.execute("XMLHttpRequest.OPENED").unwrap(), "1");
}

#[test]
fn xhr_open_transitions_to_opened_state() {
    let mut rt = fresh();
    rt.execute("var xhr = new XMLHttpRequest(); xhr.open('GET', 'foo://bad')")
        .unwrap();
    assert_eq!(rt.execute("xhr.readyState").unwrap(), "1");
}

#[test]
fn xhr_set_request_header_requires_opened_state() {
    let mut rt = fresh();
    let err = rt
        .execute("var xhr = new XMLHttpRequest(); xhr.setRequestHeader('X', 'y')")
        .unwrap_err();
    assert!(err.to_lowercase().contains("opened"), "got: {err}");
}

#[test]
fn xhr_send_throws_when_open_was_not_called() {
    let mut rt = fresh();
    let err = rt
        .execute("var xhr = new XMLHttpRequest(); xhr.send()")
        .unwrap_err();
    assert!(err.to_lowercase().contains("opened"), "got: {err}");
}

#[test]
fn xhr_open_with_invalid_url_throws_synchronously() {
    let mut rt = fresh();
    let err = rt
        .execute("var xhr = new XMLHttpRequest(); xhr.open('GET', 'foo://bad'); xhr.send()")
        .unwrap_err();
    assert!(err.to_lowercase().contains("invalid url"), "got: {err}");
}

#[test]
fn inner_html_setter_detaches_old_children_with_their_listeners() {
    // Compat round 6 D11: `innerHTML =` detaches the old children (like
    // `removeChild`) instead of tombstoning them — a script's reference
    // stays a live node, and its listeners stay with it.
    let mut rt = rt_with_html(r#"<div id="root"><span id="kid"></span></div>"#);
    rt.execute(
        r#"var fired = 0, kid = document.getElementById('kid');
               kid.addEventListener('click', function(){ fired++; });"#,
    )
    .unwrap();
    let kid = id_to_node(&rt, "kid");
    let assign = "var raw='<b>new</b>'; document.getElementById('root').innerHTML=raw;";
    rt.execute(assign).unwrap();
    assert_eq!(
        rt.execute("[kid.parentNode, kid.id, document.getElementById('kid')].join(',')")
            .unwrap(),
        "\",kid,\""
    );
    rt.dispatch_event(kid, "click");
    assert_eq!(rt.execute("fired").unwrap(), "1");
    // Put back, it is the same node.
    rt.execute("document.getElementById('root').appendChild(kid)")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('kid') === kid")
            .unwrap(),
        "true"
    );
}
