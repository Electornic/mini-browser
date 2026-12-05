use super::*;

// ---- Step 6 events: page-area click → JS dispatch_event ----

#[test]
fn page_click_dispatches_click_event_to_target_element() {
    // The script registers a listener at install time; the layout
    // root is the trailing div (build_document_view picks
    // roots().last()), so a press at (50, CHROME+10) lands on it
    // and bubbles into the click handler.
    let mut browser = browser_with_html_and_css(
        r#"<script>var clicks = 0; document.getElementById('kid').addEventListener('click', function() { clicks = clicks + 1; });</script><div id="kid">x</div>"#,
        r#"#kid { width: 200px; height: 100px; }"#,
    );
    assert_eq!(browser.js.execute("clicks").unwrap(), "0");
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((50.0, CHROME_HEIGHT + 10.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("clicks").unwrap(), "1");
}

#[test]
fn click_above_the_chrome_cutoff_does_not_fire_page_listeners() {
    // Clicks above CHROME_HEIGHT belong to the address bar / nav
    // buttons; the page-area dispatch must skip them so chrome
    // interactions don't double-fire as DOM clicks underneath.
    let mut browser = browser_with_html_and_css(
        r#"<script>var clicks = 0; document.getElementById('kid').addEventListener('click', function() { clicks = clicks + 1; });</script><div id="kid">x</div>"#,
        r#"#kid { width: 200px; height: 100px; }"#,
    );
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((50.0, CHROME_HEIGHT - 1.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("clicks").unwrap(), "0");
}

#[test]
fn page_click_bubbles_into_ancestor_listener_via_browser_pipeline() {
    // End-to-end: layout box for `inner` is the deepest hit, dispatch
    // promotes the bubble up to outer. Confirms compute_hovered_hit
    // and dispatch_event line up with each other when funnelled
    // through display_list.
    let mut browser = browser_with_html_and_css(
        r#"<script>var trace = ''; document.getElementById('outer').addEventListener('click', function() { trace += 'outer:'; }); document.getElementById('inner').addEventListener('click', function() { trace += 'inner:'; });</script><div id="outer"><div id="inner">x</div></div>"#,
        r#"#outer { width: 200px; height: 100px; } #inner { width: 100px; height: 50px; }"#,
    );
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("trace").unwrap(), "\"inner:outer:\"");
}

#[test]
fn click_handler_dom_mutation_is_visible_to_browser_state() {
    // Step 6 keeps the same Rc<RefCell<Document>> sharing contract
    // Step 5.x set up: a handler that calls appendChild during dispatch
    // mutates the same arena BrowserState reads back here.
    let mut browser = browser_with_html_and_css(
        r#"<script>document.getElementById('host').addEventListener('click', function() { var p = document.createElement('p'); p.textContent = 'inserted'; document.getElementById('host').appendChild(p); });</script><div id="host"></div>"#,
        r#"#host { width: 200px; height: 100px; }"#,
    );
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    let document = browser.parsed_document.borrow();
    // Two roots: the leading <script> and the trailing <div id=host>.
    // The host is the second one — the handler should have appended
    // a single <p> child.
    let host = *document.roots().last().unwrap();
    let host_kids = &document.get(host).unwrap().children;
    assert_eq!(host_kids.len(), 1);
    let p_kids = &document.get(host_kids[0]).unwrap().children;
    assert_eq!(p_kids.len(), 1);
    assert_eq!(document.text(p_kids[0]), Some("inserted"));
}

#[test]
fn click_on_link_with_prevent_default_skips_navigation() {
    // The first "JS suppresses a default browser action" path — a
    // handler on the click bubble calls e.preventDefault(), and
    // BrowserState's display_list must skip the link follow-through.
    // Without the suppress path, navigate_to_link tries to resolve
    // "/next" against the (None) current_url, fails, and shows an
    // error page; document_html would change. With preventDefault
    // honoured, the original document survives the click intact.
    let mut browser = browser_with_html_and_css(
        r#"<script>document.getElementById('outer').addEventListener('click', function(e) { e.preventDefault(); });</script><div id="outer"><a id="lnk" href="/next">go</a></div>"#,
        r#"#outer { width: 200px; height: 100px; }"#,
    );
    let original_html = browser.document_html.clone();
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.document_html, original_html);
}

#[test]
fn page_click_fires_focus_on_target_and_blur_on_previously_focused_element() {
    // First click: a fresh focus lands on `a`. Second click on `b`:
    // blur fires on `a` first (the previously-focused path), then
    // focus on `b`. Tracing the order pins the contract end-to-end:
    // focused_dom_path tracking + non-bubbling dispatch + ordering.
    let mut browser = browser_with_html_and_css(
        concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('a').addEventListener('focus', function() { trace += 'a-focus;'; });",
            "document.getElementById('a').addEventListener('blur',  function() { trace += 'a-blur;'; });",
            "document.getElementById('b').addEventListener('focus', function() { trace += 'b-focus;'; });",
            "document.getElementById('b').addEventListener('blur',  function() { trace += 'b-blur;'; });",
            "</script>",
            r#"<div><div id="a">a</div><div id="b">b</div></div>"#,
        ),
        r#"#a { width: 200px; height: 50px; } #b { width: 200px; height: 50px; }"#,
    );
    // First press over the `a` box: a single focus, no blur (nothing was focused yet).
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("trace").unwrap(), "\"a-focus;\"");
    // Second press over the `b` box: blur on `a` then focus on `b`.
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 60.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(
        browser.js.execute("trace").unwrap(),
        "\"a-focus;a-blur;b-focus;\""
    );
}

#[test]
fn click_above_chrome_clears_focus_and_fires_blur_on_previously_focused() {
    // Mouse press over the chrome (y < CHROME_HEIGHT) sets the new
    // focus to None; the previously-focused element should still
    // see a blur, but no focus event fires (no new target).
    let mut browser = browser_with_html_and_css(
        concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('x').addEventListener('focus', function() { trace += 'focus;'; });",
            "document.getElementById('x').addEventListener('blur',  function() { trace += 'blur;'; });",
            "</script>",
            r#"<div id="x">x</div>"#,
        ),
        r#"#x { width: 200px; height: 100px; }"#,
    );
    // Step 1: focus the page element.
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("trace").unwrap(), "\"focus;\"");
    // Step 2: click in the chrome band — focus clears, only blur fires.
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(browser.js.execute("trace").unwrap(), "\"focus;blur;\"");
}

// ---- Step 7 async: timers + rAF pumped per frame by display_list ----

#[test]
fn set_timeout_zero_fires_during_next_display_list_frame() {
    // setTimeout(fn, 0) lands with a now-aligned deadline (StdClock).
    // The first display_list call after install_document drains the
    // job queue at the top of the frame, firing the handler before
    // any layout happens.
    let mut browser = browser_with_html_and_css(
        r#"<script>var hits = 0; setTimeout(function () { hits = hits + 1; }, 0);</script>"#,
        "",
    );
    // The script's own microtask drain inside execute already fires
    // the timer (deadline == now), so the page already saw the tick.
    // Confirm here, then verify the next frame doesn't double-fire.
    assert_eq!(browser.js.execute("hits").unwrap(), "1");
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(browser.js.execute("hits").unwrap(), "1");
}

#[test]
fn request_animation_frame_callback_runs_during_next_display_list_frame() {
    // requestAnimationFrame doesn't fire inside `execute` — the
    // callback queues for the per-frame `run_animation_frame_callbacks`
    // call. The first display_list after install drains it.
    let mut browser = browser_with_html_and_css(
        r#"<script>var hits = 0; requestAnimationFrame(function () { hits = hits + 1; });</script>"#,
        "",
    );
    assert_eq!(browser.js.execute("hits").unwrap(), "0");
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(browser.js.execute("hits").unwrap(), "1");
    // Snapshot-then-fire: re-rAF inside the handler would queue for
    // next frame, but this handler doesn't, so a second frame is a
    // no-op.
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(browser.js.execute("hits").unwrap(), "1");
}
