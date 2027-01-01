use super::*;

// ---- compat round 5 step 1a: activation (docs/compat-round5.md 1a) ----

fn act_enter(b: &mut BrowserState) {
    act_key(
        b,
        input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
    );
}

fn act_space(b: &mut BrowserState) {
    act_key(
        b,
        input::WindowInput {
            typed: " ".into(),
            ..input::WindowInput::default()
        },
    );
}

/// A mouse press + release on the middle of `#id`.
fn act_click(b: &mut BrowserState, id: &str) {
    let at = act_js(
        b,
        &format!(
            "var r = document.getElementById('{id}').getBoundingClientRect(); \
                 (r.left + 4) + ',' + (r.top + r.height / 2)"
        ),
    );
    let (x, y) = at.trim_matches('"').split_once(',').unwrap();
    click_at(b, x.parse().unwrap(), y.parse().unwrap());
}

fn act_checked(b: &mut BrowserState, id: &str) -> bool {
    act_js(
        b,
        &format!("document.getElementById('{id}').getAttribute('checked') !== null"),
    ) == "true"
}

/// Counts `submit` on `#f` (prevented — no navigation) and `click` on
/// every element with an id, into `log`.
const ACT_LOG: &str = "<script>var log = []; var submits = 0; \
        var f = document.getElementById('f'); \
        if (f) f.addEventListener('submit', function (e) { submits++; e.preventDefault(); }); \
        document.querySelectorAll('[id]').forEach(function (el) { \
          if (el.id !== 'f') el.addEventListener('click', function (e) { \
            if (e.currentTarget === e.target) log.push(el.id); }); });</script>";

#[test]
fn enter_on_focused_link_navigates() {
    let mut b = act_page(r##"<a id="l" href="#next">Next</a>"##);
    act_focus(&mut b, "l");
    act_enter(&mut b);
    assert!(act_url(&b).ends_with("#next"), "{}", act_url(&b));
}

#[test]
fn enter_on_type_button_does_not_submit() {
    let mut b = act_page(&format!(
        r#"<form id="f"><button id="b" type="button">B</button></form>{ACT_LOG}"#
    ));
    act_focus(&mut b, "b");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "submits"), "0");
    assert_eq!(act_js(&mut b, "log.join()"), "\"b\"", "Enter clicks it");
}

#[test]
fn enter_in_text_field_uses_form_default_button() {
    let mut b = act_page(&format!(
        concat!(
            r#"<form id="f"><input id="q" name="q"><input id="t" name="t">"#,
            r#"<button id="x" type="button">X</button><button id="s">Go</button></form>{}"#
        ),
        ACT_LOG
    ));
    act_focus(&mut b, "q");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"s\"");
    assert_eq!(act_js(&mut b, "submits"), "1");
    assert_eq!(act_focused_id(&b).as_deref(), Some("q"));
}

#[test]
fn enter_on_checkbox_submits_implicitly() {
    let mut b = act_page(&format!(
        r#"<form id="f"><input id="c" type="checkbox"><button id="s">Go</button></form>{ACT_LOG}"#
    ));
    act_focus(&mut b, "c");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "submits"), "1");
    assert!(!act_checked(&mut b, "c"), "Enter doesn't tick it");
}

#[test]
fn mouse_click_on_input_submit_submits() {
    let mut b = act_page(&format!(
        r#"<form id="f"><input id="s" type="submit" value="Go"></form>{ACT_LOG}"#
    ));
    act_click(&mut b, "s");
    assert_eq!(act_js(&mut b, "submits"), "1");
}

#[test]
fn disabled_default_button_blocks_implicit_submission() {
    let mut b = act_page(&format!(
        concat!(
            r#"<form id="f"><input id="q"><button id="a" disabled>A</button>"#,
            r#"<button id="z">Z</button></form>{}"#
        ),
        ACT_LOG
    ));
    act_focus(&mut b, "q");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "submits"), "0");
    assert_eq!(act_js(&mut b, "log.join()"), "\"\"", "no next button");
}

#[test]
fn form_attribute_control_is_default_button() {
    let mut b = act_page(&format!(
        concat!(
            r#"<button id="s" form="f">Go</button>"#,
            r#"<form id="f"><input id="q"><input id="r"><button id="late">Late</button></form>{}"#
        ),
        ACT_LOG
    ));
    act_focus(&mut b, "q");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"s\"");
    assert_eq!(act_js(&mut b, "submits"), "1");
}

#[test]
fn space_toggles_focused_checkbox_without_editing_value() {
    let mut b = act_page(concat!(
        r#"<input id="c" type="checkbox" value="yes">"#,
        "<script>var changes = 0; document.getElementById('c')",
        ".addEventListener('change', function () { changes++; });</script>"
    ));
    act_focus(&mut b, "c");
    act_space(&mut b);
    assert!(act_checked(&mut b, "c"));
    assert_eq!(
        act_js(&mut b, "document.getElementById('c').value"),
        "\"yes\""
    );
    assert_eq!(act_js(&mut b, "changes"), "1");
}

#[test]
fn typed_text_does_not_edit_checkbox_value() {
    let mut b = act_page(
        r#"<input id="c" type="checkbox" value="yes"><input id="s" type="submit" value="Go">"#,
    );
    for id in ["c", "s"] {
        act_focus(&mut b, id);
        act_key(
            &mut b,
            input::WindowInput {
                typed: "ab".into(),
                ..input::WindowInput::default()
            },
        );
    }
    assert_eq!(
        act_js(&mut b, "document.getElementById('c').value"),
        "\"yes\""
    );
    assert_eq!(
        act_js(&mut b, "document.getElementById('s').value"),
        "\"Go\""
    );
}

#[test]
fn keyup_prevent_default_blocks_space_activation() {
    let mut b = act_page(concat!(
        r#"<input id="c" type="checkbox">"#,
        "<script>document.getElementById('c').addEventListener('keyup', ",
        "function (e) { e.preventDefault(); });</script>"
    ));
    act_focus(&mut b, "c");
    act_space(&mut b);
    assert!(!act_checked(&mut b, "c"));
}

#[test]
fn keypress_prevent_default_blocks_enter_activation() {
    let mut b = act_page(concat!(
        r##"<a id="l" href="#next">Next</a>"##,
        "<script>var presses = 0; document.getElementById('l').addEventListener('keypress', ",
        "function (e) { presses++; if (e.key === 'Enter') e.preventDefault(); });</script>"
    ));
    act_focus(&mut b, "l");
    act_enter(&mut b);
    assert_eq!(act_js(&mut b, "presses"), "1", "keypress fires for Enter");
    assert!(!act_url(&b).contains('#'), "{}", act_url(&b));
}

#[test]
fn keyboard_activation_does_not_move_focus() {
    let mut b = act_page(concat!(
        r#"<label id="lab" for="c">Agree</label><input id="c" type="checkbox">"#,
        r#"<button id="b">B</button>"#,
        "<script>var seen = ''; document.getElementById('b').addEventListener('click', ",
        "function (e) { seen = e.detail + ',' + e.clientX + ',' + e.clientY; });</script>"
    ));
    act_focus(&mut b, "b");
    act_space(&mut b);
    assert_eq!(act_focused_id(&b).as_deref(), Some("b"));
    assert_eq!(act_js(&mut b, "seen"), "\"0,0,0\"");
}

#[test]
fn checkbox_click_handler_sees_new_checked_and_cancel_reverts() {
    let mut b = act_page(concat!(
        r#"<input id="c" type="checkbox">"#,
        "<script>var seen = null; var changes = 0; var c = document.getElementById('c');",
        "c.addEventListener('click', function (e) { seen = this.checked; e.preventDefault(); });",
        "c.addEventListener('change', function () { changes++; });</script>"
    ));
    act_click(&mut b, "c");
    assert_eq!(act_js(&mut b, "seen"), "true", "toggled before the click");
    assert!(!act_checked(&mut b, "c"), "the cancel reverted it");
    assert_eq!(act_js(&mut b, "changes"), "0");
}

#[test]
fn element_click_runs_sync_part_in_js_and_navigates_after_return() {
    let mut b = act_page(r##"<a id="l" href="#next">Next</a>"##);
    let log = act_js(
        &mut b,
        "var log = []; var a = document.getElementById('l'); \
             a.addEventListener('click', function () { log.push('click:' + location.hash); }); \
             a.click(); log.push('after:' + location.hash); log.join()",
    );
    assert_eq!(log, "\"click:,after:\"", "the click ran inside the call");
    assert!(!act_url(&b).contains('#'), "nothing moved yet");
    frame(&mut b);
    assert!(act_url(&b).ends_with("#next"), "{}", act_url(&b));
}

#[test]
fn element_click_inside_script_does_not_reenter_runtime() {
    let mut b = act_page(concat!(
        r#"<input id="c" type="checkbox"><label id="lab" for="c">Agree</label>"#,
        "<script>var clicks = 0; var changes = 0; var c = document.getElementById('c');",
        // A handler that clicks its own element again (ignored — the
        // click is in progress) and one that clicks a label.
        "c.addEventListener('click', function () { clicks++; c.click(); });",
        "c.addEventListener('change', function () { changes++; });</script>"
    ));
    act_js(&mut b, "document.getElementById('lab').click()");
    assert_eq!(act_js(&mut b, "clicks"), "1");
    assert_eq!(act_js(&mut b, "changes"), "1");
    assert!(act_checked(&mut b, "c"));
    frame(&mut b);
}

#[test]
fn script_click_navigation_outside_allowlist_is_blocked_in_person_frame() {
    let mut b = act_page(r#"<a id="away" href="http://elsewhere.test/">Away</a>"#);
    b.session().agent_policy().allow_origins = vec!["http://127.0.0.1:9".into()];
    act_js(
        &mut b,
        "requestAnimationFrame(function () { document.getElementById('away').click(); })",
    );
    b.take_policy_events();
    let address = b.address_input.clone();
    // A person's frame (from_agent false): the page's rAF clicks the link.
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((400.0, CHROME_HEIGHT + 300.0)),
            ..input::WindowInput::default()
        },
    );
    let events = b.take_policy_events();
    assert!(
        events
            .iter()
            .any(|e| e.action.target.host == "elsewhere.test"
                && e.decision == mb_page::state::policy::PolicyDecision::Blocked),
        "{events:?}"
    );
    assert_eq!(b.address_input, address, "no load started");
}

/// The gate is asked about the address that would open, not the letters.
#[test]
fn an_address_typed_without_its_scheme_goes_through_the_gate() {
    let mut b = act_page("<p>here</p>");
    b.session().agent_policy().allow_origins = vec!["http://127.0.0.1:9".into()];
    act_key(
        &mut b,
        input::WindowInput {
            focus_address_bar: true,
            ..input::WindowInput::default()
        },
    );
    act_key(
        &mut b,
        input::WindowInput {
            typed: "elsewhere.example/a".into(),
            enter_pressed: true,
            from_agent: true,
            ..input::WindowInput::default()
        },
    );
    let events = b.take_policy_events();
    assert_eq!(events.len(), 1, "{events:?}");
    let target = events[0].action.target.to_string();
    assert_eq!(target, "https://elsewhere.example/a");
    let blocked = mb_page::state::policy::PolicyDecision::Blocked;
    assert_eq!(events[0].decision, blocked);
    assert!(!b.has_pending_navigation());
    assert_eq!(b.address_input, "elsewhere.example/a", "no load started");
}

#[test]
fn radio_click_cancel_restores_previous() {
    let mut b = act_page(concat!(
        r#"<input id="a" type="radio" name="p" checked><input id="r" type="radio" name="p">"#,
        "<script>var seen = null; document.getElementById('r').addEventListener('click', ",
        "function (e) { seen = this.checked + ',' + document.getElementById('a').checked; ",
        "e.preventDefault(); });</script>"
    ));
    act_click(&mut b, "r");
    assert_eq!(act_js(&mut b, "seen"), "\"true,false\"");
    assert!(act_checked(&mut b, "a"), "restored");
    assert!(!act_checked(&mut b, "r"));
}

#[test]
fn label_click_fires_second_click_on_control() {
    let mut b = act_page(&format!(
        r#"<label id="lab" for="c">Agree</label><input id="c" type="checkbox">{ACT_LOG}"#
    ));
    act_click(&mut b, "lab");
    assert_eq!(act_js(&mut b, "log.join()"), "\"lab,c\"");
    assert!(act_checked(&mut b, "c"));
}

fn act_has_box(b: &BrowserState, id: &str) -> bool {
    frame_value(b, id, "display").is_some() || {
        fn walk(bx: &layout::LayoutBox, id: &str) -> bool {
            let own = match &bx.box_type {
                layout::BoxType::BlockNode(n)
                | layout::BoxType::FlexNode(n)
                | layout::BoxType::GridNode(n)
                | layout::BoxType::TableNode(n) => matches!(
                    &n.node_type,
                    mb_page::dom::NodeType::Element(e)
                        if e.attributes.get("id").is_some_and(|v| v == id)
                ),
                layout::BoxType::AnonymousBlock => false,
            };
            own || bx.children.iter().any(|c| walk(c, id))
        }
        b.current_view().is_some_and(|v| walk(&v.layout_root, id))
    }
}

#[test]
fn details_hides_content_until_summary_activates() {
    let mut b = act_page(
        r##"<details id="d"><summary id="s">More</summary>Loose text<a id="adv" href="#adv">Advanced</a></details>"##,
    );
    assert!(act_has_box(&b, "s"));
    assert!(!act_has_box(&b, "adv"), "closed: only the summary");
    act_click(&mut b, "s");
    assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "true");
    frame(&mut b);
    assert!(act_has_box(&b, "adv"));
    // The summary is focusable; Enter on it closes the details again.
    act_focus(&mut b, "s");
    act_enter(&mut b);
    frame(&mut b);
    assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "false");
    assert!(!act_has_box(&b, "adv"));
}

#[test]
fn details_content_stays_hidden_against_author_display() {
    let b = act_page_css(
        r##"<details id="d"><summary id="s">More</summary><a id="adv" href="#adv">Advanced</a></details>"##,
        "#adv { display: block !important; } details > * { display: block !important; }",
    );
    assert!(act_has_box(&b, "s"));
    assert!(!act_has_box(&b, "adv"));
}

#[test]
fn toggle_event_coalesces_and_fires_on_attribute_change() {
    let mut b = act_page(concat!(
        r#"<details id="d"><summary>More</summary><p>Body</p></details>"#,
        "<script>var log = []; document.getElementById('d').addEventListener('toggle', ",
        "function (e) { log.push(e.oldState + '>' + e.newState); });</script>"
    ));
    let during = act_js(
        &mut b,
        "var d = document.getElementById('d'); d.open = true; d.removeAttribute('open'); \
             d.setAttribute('open', ''); log.length",
    );
    assert_eq!(during, "0", "a later task");
    frame(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"closed>open\"");
    act_js(&mut b, "document.getElementById('d').open = false");
    frame(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"closed>open,open>closed\"");
}

#[test]
fn link_inside_summary_does_not_toggle() {
    let mut b = act_page(
        r##"<details id="d"><summary id="s"><a id="in" href="#in">Inner</a></summary><p>Body</p></details>"##,
    );
    act_click(&mut b, "in");
    assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "false");
    assert!(act_url(&b).ends_with("#in"), "{}", act_url(&b));
}

// ---- compat round 6 2d: `focus()` / `blur()` from a script ----

#[test]
fn script_focus_moves_page_focus_after_the_script_and_fires_the_events() {
    let mut b =
        act_page(r#"<input id="a"><input id="b"><input id="h" type="hidden"><p id="plain">x</p>"#);
    act_js(
        &mut b,
        "window.log = []; var b = document.getElementById('b');\
         b.addEventListener('focus', function () { log.push('focus b'); });\
         b.addEventListener('blur', function () { log.push('blur b'); });\
         b.focus(); log.push('after call');",
    );
    // Queued: the events fire when the host applies it, after the call.
    assert_eq!(act_focused_id(&b), None);
    frame(&mut b);
    assert_eq!(act_focused_id(&b).as_deref(), Some("b"));
    assert_eq!(act_js(&mut b, "log.join(',')"), "\"after call,focus b\"");
    // An element Tab can't reach doesn't take focus — and focus stays put.
    act_js(
        &mut b,
        "document.getElementById('h').focus(); document.getElementById('plain').focus();\
         document.getElementById('a').blur();",
    );
    frame(&mut b);
    assert_eq!(act_focused_id(&b).as_deref(), Some("b"));
    // `blur()` on the focused element drops focus.
    act_js(&mut b, "document.getElementById('b').blur();");
    frame(&mut b);
    assert_eq!(act_focused_id(&b), None);
    assert_eq!(
        act_js(&mut b, "log.join(',')"),
        "\"after call,focus b,blur b\""
    );
}

// ---- compat round 7 2e: `document.activeElement` ----

#[test]
fn active_element_follows_page_focus() {
    let mut b = act_page(r#"<input id="a"><input id="b"><span id="host"></span>"#);
    // Nothing focused: the body.
    assert_eq!(
        act_js(&mut b, "document.activeElement === document.body"),
        "true"
    );
    act_focus(&mut b, "a");
    assert_eq!(act_js(&mut b, "document.activeElement.id"), "\"a\"");
    // While `blur` runs it is the body, while `focus` runs the new element.
    act_js(
        &mut b,
        "window.seen = [];\
         document.getElementById('a').addEventListener('blur', function () {\
           seen.push('blur:' + (document.activeElement === document.body)); });\
         document.getElementById('b').addEventListener('focus', function () {\
           seen.push('focus:' + document.activeElement.id); });\
         document.getElementById('b').focus();",
    );
    frame(&mut b);
    assert_eq!(
        act_js(&mut b, "seen.join() + '/' + document.activeElement.id"),
        "\"blur:true,focus:b/b\""
    );
    // A focused element removed from the document: the body again.
    act_js(&mut b, "document.getElementById('b').remove();");
    frame(&mut b);
    assert_eq!(
        act_js(&mut b, "document.activeElement === document.body"),
        "true"
    );
}

#[test]
fn active_element_retargets_out_of_a_shadow_tree() {
    let mut b = act_page(r#"<input id="a"><div id="host"></div>"#);
    act_js(
        &mut b,
        "var host = document.getElementById('host');\
         window.sr = host.attachShadow({ mode: 'open' });\
         sr.innerHTML = '<input id=\"inner\">';\
         window.inner = sr.firstChild;",
    );
    frame(&mut b);
    assert_eq!(act_js(&mut b, "sr.activeElement"), "null");
    act_js(&mut b, "inner.focus();");
    frame(&mut b);
    assert_eq!(
        act_js(
            &mut b,
            "[document.activeElement.id, sr.activeElement === inner].join()"
        ),
        "\"host,true\""
    );
    act_focus(&mut b, "a");
    assert_eq!(
        act_js(
            &mut b,
            "[document.activeElement.id, sr.activeElement].join()"
        ),
        "\"a,\""
    );
}

// ---- Code audit 2027-01 ----

#[test]
fn an_on_handler_can_cancel_and_keeps_its_place() {
    let mut b = act_page(
        r##"<a id="l" href="#next">Next</a><a id="m" href="#more" onclick="log.push('markup'); return false">More</a>
        <form id="f" action="#sent"><button id="s">Send</button></form>
        <script>function id(id) { return document.getElementById(id); }
        var l = id('l'), m = id('m'), f = id('f'), s = id('s'), log = []; function both() { log.push('both'); }
        l.onclick = function () { log.push('first'); };
        l.addEventListener('click', function () { log.push('listener'); });
        l.onclick = function () { log.push('on'); return false; };
        m.addEventListener('click', both); m.addEventListener('mousedown', both);
        f.onsubmit = function () { log.push('submit'); return false; };
        s.addEventListener('click', both); s.onclick = both;</script>"##,
    );
    for id in ["l", "m", "s"] {
        act_click(&mut b, id);
    }
    assert!(!act_url(&b).contains('#'), "{}", act_url(&b));
    // (`both` is a listener of its own beside the handler.)
    assert_eq!(
        act_js(&mut b, "log.join()"),
        "\"on,listener,both,markup,both,both,both,submit\""
    );
    act_js(
        &mut b,
        "log = []; m.onclick = function () { log.push('new'); return false; }",
    );
    act_click(&mut b, "m");
    assert_eq!(act_js(&mut b, "log.join()"), "\"both,new,both\"");
    assert_eq!(
        act_js(&mut b, "m.onclick = null; typeof m.onclick"),
        "\"object\""
    );
}

#[test]
fn an_event_has_the_time_it_was_made_at() {
    // Vue 2.6 leaves a click on what is inside a button alone unless
    // `event.timeStamp` is at or after the time it added the listener.
    let mut b = act_page(
        "<button id=b><span id=s>x</span></button><script>var b = document.getElementById('b'), at = performance.now(), times = []; \
         b.addEventListener('click', function (e) { times.push(e.timeStamp); });</script>",
    );
    act_click(&mut b, "s");
    assert_eq!(
        act_js(
            &mut b,
            "b.dispatchEvent(new Event('click')); times.length === 2 && \
             times.every(function (t) { return t >= at && t <= performance.now(); })"
        ),
        "true"
    );
}

#[test]
fn a_button_in_a_label_is_not_the_labels() {
    let mut b = act_page(
        "<label><input id=c type=checkbox> <button id=b type=button>What is this?</button> \
         <span id=s>I agree</span></label>",
    );
    act_click(&mut b, "b");
    assert!(!act_checked(&mut b, "c"));
    act_click(&mut b, "s");
    assert!(act_checked(&mut b, "c"));
}

#[test]
fn a_disabled_fieldset_disables_what_is_in_it() {
    let mut b = act_page(&format!(
        r#"<form id="f"><fieldset disabled><legend><input id="l" type="checkbox" name="l"></legend>
        <legend><input id="m" type="checkbox"></legend><input id="c" type="checkbox" checked name="c">
        <button id="b">Send</button></fieldset><button id="o">Or</button></form>{ACT_LOG}"#
    ));
    for id in ["l", "m", "b", "c"] {
        act_click(&mut b, id);
    }
    assert_eq!(act_js(&mut b, "log.join() + submits"), "\"l0\"");
    assert!(act_checked(&mut b, "l") && act_checked(&mut b, "c"));
    for (id, focused) in [("b", false), ("l", true)] {
        act_js(&mut b, &format!("document.getElementById('{id}').focus()"));
        let _ = b.display_list(800, 600, &input::WindowInput::default());
        assert_eq!(b.focused_element().is_some(), focused, "{id}");
    }
    assert_eq!(
        act_js(&mut b, "document.querySelectorAll(':disabled').length"),
        "4"
    );
    act_js(
        &mut b,
        "f.action = '#sent'; f.method = 'get'; f.addEventListener('submit', function (e) { \
         log.push(new URLSearchParams(new FormData(f)).toString()); }); log = []; 0",
    );
    act_click(&mut b, "o");
    assert_eq!(act_js(&mut b, "log.join()"), "\"o,l=on\"");
}

#[test]
fn what_is_scaled_to_nothing_takes_no_click() {
    for transform in ["scale(0)", "scaleX(0)", "scale(1, 0)"] {
        let mut b = act_page(&format!(
            "<style>#m {{ position: fixed; left: 0; top: 0; width: 800px; height: 600px; \
             transform: {transform}; }}</style><label><input id=c type=checkbox> ok</label>\
             <div id=m><p>A closed dialog</p></div>"
        ));
        act_click(&mut b, "c");
        assert!(act_checked(&mut b, "c"), "{transform}");
    }
}
