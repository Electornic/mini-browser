use super::*;

// -------- 4.8c storage / timers / event tests --------

fn rt_clock(html: &str) -> (JsRuntime, FixedClock) {
    let document = crate::html::parse(html).unwrap();
    let dom = Rc::new(RefCell::new(document));
    let clock = FixedClock::from_millis(0);
    let runtime = JsRuntime::new_with_fixed_clock(dom, clock.clone());
    (runtime, clock)
}

#[test]
fn next_timer_deadline_reports_the_earliest_live_timer() {
    let (mut rt, clock) = rt_clock("<div></div>");
    assert_eq!(rt.next_timer_deadline(), None);
    rt.execute("setTimeout(function(){}, 500); var t = setTimeout(function(){}, 50); setInterval(function(){}, 1000);").unwrap();
    assert_eq!(rt.next_timer_deadline(), Some(50));
    rt.execute("clearTimeout(t)").unwrap();
    assert_eq!(rt.next_timer_deadline(), Some(500));
    clock.advance(600);
    rt.drain_pending_jobs();
    // The 500ms timer fired; only the interval (re-armed at 600+1000) remains.
    assert_eq!(rt.next_timer_deadline(), Some(1000));
}

#[test]
fn seeded_math_random_is_reproducible() {
    let run = |seed| {
        let dom = Rc::new(RefCell::new(crate::html::parse("<div></div>").unwrap()));
        let mut rt = JsRuntime::with_options(
            dom,
            &JsOptions {
                fixed_clock: None,
                random_seed: Some(seed),
            },
        );
        rt.execute("[Math.random(), Math.random(), Math.random()].join(',')")
            .unwrap()
    };
    assert_eq!(run(7), run(7));
    assert_ne!(run(7), run(8));
}

#[test]
fn dialogs_return_safe_answers_and_are_recorded() {
    let (mut rt, _) = rt_clock("<div></div>");
    assert_eq!(rt.execute("confirm('Delete account?')").unwrap(), "false");
    assert_eq!(rt.execute("prompt('Name?', 'x')").unwrap(), "null");
    assert_eq!(
        rt.execute("window.open('https://x.test/')").unwrap(),
        "null"
    );
    rt.execute("alert('hi')").unwrap();
    let kinds: Vec<String> = rt
        .take_dialogs()
        .into_iter()
        .map(|d| format!("{}:{}", d.kind, d.message))
        .collect();
    assert_eq!(
        kinds,
        vec![
            "confirm:Delete account?",
            "prompt:Name?",
            "open:https://x.test/",
            "alert:hi"
        ]
    );
    assert!(rt.take_dialogs().is_empty());
}

#[test]
fn console_messages_are_buffered_for_the_agent() {
    let (mut rt, _) = rt_clock("<div></div>");
    rt.execute("console.warn('deprecated', 1); console.log('ok')")
        .unwrap();
    let messages = rt.take_console_messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].level, "warn");
    assert_eq!(messages[0].text, "deprecated 1");
    assert!(rt.take_console_messages().is_empty());
}

#[test]
fn nodes_with_listener_finds_add_event_listener_and_on_props() {
    let (mut rt, _) =
        rt_clock(r#"<div><span id="a"></span><span id="b"></span><span id="c"></span></div>"#);
    rt.execute("document.getElementById('a').addEventListener('click', function(){}); document.getElementById('c').onclick = function(){}; document.addEventListener('click', function(){});").unwrap();
    let a = id_to_node(&rt, "a");
    let c = id_to_node(&rt, "c");
    assert_eq!(rt.nodes_with_listener("click"), vec![a, c]);
    assert!(rt.nodes_with_listener("keydown").is_empty());
}

#[test]
fn local_storage_round_trips_keys_and_values() {
    let mut rt = fresh();
    rt.execute("localStorage.setItem('k', 'v'); localStorage.setItem('a', 1)")
        .unwrap();
    assert_eq!(rt.execute("localStorage.getItem('k')").unwrap(), "\"v\"");
    // setItem coerces non-strings via String() — `1` becomes `"1"`.
    assert_eq!(rt.execute("localStorage.getItem('a')").unwrap(), "\"1\"");
    assert_eq!(rt.execute("localStorage.length").unwrap(), "2");
    assert_eq!(rt.execute("localStorage.key(0)").unwrap(), "\"k\"");
    rt.execute("localStorage.removeItem('k')").unwrap();
    assert_eq!(rt.execute("localStorage.length").unwrap(), "1");
    rt.execute("localStorage.clear()").unwrap();
    assert_eq!(rt.execute("localStorage.length").unwrap(), "0");
}

#[test]
fn session_storage_is_independent_of_local_storage() {
    let mut rt = fresh();
    rt.execute("localStorage.setItem('k','L'); sessionStorage.setItem('k','S')")
        .unwrap();
    assert_eq!(rt.execute("localStorage.getItem('k')").unwrap(), "\"L\"");
    assert_eq!(rt.execute("sessionStorage.getItem('k')").unwrap(), "\"S\"");
}

#[test]
fn date_now_tracks_fixed_clock() {
    let (mut rt, clock) = rt_clock("");
    assert_eq!(rt.execute("Date.now()").unwrap(), "0");
    clock.advance(1000);
    assert_eq!(rt.execute("Date.now()").unwrap(), "1000");
}

#[test]
fn set_timeout_fires_after_clock_advance_and_drain() {
    let (mut rt, clock) = rt_clock("");
    rt.execute("var fired = false; setTimeout(function(){ fired = true; }, 50)")
        .unwrap();
    // Not yet — clock at 0, deadline at 50.
    assert_eq!(rt.execute("fired").unwrap(), "false");
    clock.advance(50);
    rt.drain_pending_jobs();
    assert_eq!(rt.execute("fired").unwrap(), "true");
}

#[test]
fn clear_timeout_cancels_pending_handler() {
    let (mut rt, clock) = rt_clock("");
    rt.execute(
        "var fired = false; var id = setTimeout(function(){ fired = true; }, 50); clearTimeout(id)",
    )
    .unwrap();
    clock.advance(100);
    rt.drain_pending_jobs();
    assert_eq!(rt.execute("fired").unwrap(), "false");
}

#[test]
fn set_interval_repeats_until_cleared() {
    let (mut rt, clock) = rt_clock("");
    rt.execute(
        "var n = 0; var id = setInterval(function(){ n++; if (n >= 3) clearInterval(id); }, 10)",
    )
    .unwrap();
    // Drift-based re-arm: each handler re-schedules at `now + delay`,
    // so advancing the clock by 50 in one shot only fires the handler
    // once. Step the clock by `delay` between drains to observe the
    // expected three-tick / clear-on-third progression.
    for _ in 0..5 {
        clock.advance(10);
        rt.drain_pending_jobs();
    }
    assert_eq!(rt.execute("n").unwrap(), "3");
}

#[test]
fn request_animation_frame_fires_on_run_animation_frame_callbacks() {
    let mut rt = rt_with_html("");
    rt.execute("var ts = -1; requestAnimationFrame(function(t){ ts = t; })")
        .unwrap();
    rt.run_animation_frame_callbacks();
    // Default ClockSource::System, so the timestamp is real wall-clock.
    // Just confirm the handler ran (ts !== -1) and got a positive number.
    let observed = rt.execute("ts > 0").unwrap();
    assert_eq!(observed, "true");
}

#[test]
fn raf_handler_self_reschedules_to_next_frame_only() {
    let mut rt = rt_with_html("");
    rt.execute(
        "var firedCount = 0;
             var inner = function(){ firedCount++; };
             requestAnimationFrame(function(){ requestAnimationFrame(inner); });",
    )
    .unwrap();
    rt.run_animation_frame_callbacks();
    // Outer fired (queued inner); inner waits for next frame.
    assert_eq!(rt.execute("firedCount").unwrap(), "0");
    rt.run_animation_frame_callbacks();
    assert_eq!(rt.execute("firedCount").unwrap(), "1");
}

#[test]
fn add_event_listener_fires_on_dispatch_event() {
    let mut rt = rt_with_html(r#"<button id="b">x</button>"#);
    rt.execute(
        r#"var clicked = 0;
               document.getElementById('b').addEventListener('click', function(){ clicked++; });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "b");
    let prevented = rt.dispatch_event(nid, "click");
    assert!(!prevented);
    assert_eq!(rt.execute("clicked").unwrap(), "1");
}

#[test]
fn dispatch_event_bubbles_to_ancestors() {
    let mut rt =
        rt_with_html(r#"<div id="outer"><div id="mid"><span id="inner"></span></div></div>"#);
    rt.execute(
        r#"var trail = [];
               document.getElementById('outer').addEventListener('x', function(){ trail.push('outer'); });
               document.getElementById('mid').addEventListener('x', function(){ trail.push('mid'); });
               document.getElementById('inner').addEventListener('x', function(){ trail.push('inner'); });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "inner");
    rt.dispatch_event(nid, "x");
    assert_eq!(
        rt.execute("trail.join(',')").unwrap(),
        "\"inner,mid,outer\""
    );
}

#[test]
fn dispatch_event_at_does_not_bubble() {
    let mut rt = rt_with_html(r#"<div id="outer"><span id="inner"></span></div>"#);
    rt.execute(
        r#"var fired = [];
               document.getElementById('outer').addEventListener('focus', function(){ fired.push('outer'); });
               document.getElementById('inner').addEventListener('focus', function(){ fired.push('inner'); });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "inner");
    rt.dispatch_event_at(nid, "focus");
    assert_eq!(rt.execute("fired.join(',')").unwrap(), "\"inner\"");
}

#[test]
fn prevent_default_returned_to_dispatcher() {
    let mut rt = rt_with_html(r#"<a id="a">x</a>"#);
    rt.execute(
        r#"document.getElementById('a').addEventListener('click', function(e){ e.preventDefault(); });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "a");
    let prevented = rt.dispatch_event(nid, "click");
    assert!(prevented);
}

#[test]
fn stop_propagation_halts_bubble_after_current_target() {
    let mut rt = rt_with_html(r#"<div id="outer"><span id="inner"></span></div>"#);
    rt.execute(
        r#"var trail = [];
               document.getElementById('outer').addEventListener('click', function(){ trail.push('outer'); });
               document.getElementById('inner').addEventListener('click', function(e){ trail.push('inner'); e.stopPropagation(); });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "inner");
    rt.dispatch_event(nid, "click");
    // Outer never sees the event because the bubble stops after the
    // inner ancestor finishes its own listener list.
    assert_eq!(rt.execute("trail.join(',')").unwrap(), "\"inner\"");
}

#[test]
fn dispatch_keyboard_event_exposes_key_field() {
    let mut rt = rt_with_html(r#"<input id="i">"#);
    rt.execute(
        r#"var captured = '';
               document.getElementById('i').addEventListener('keydown', function(e){ captured = e.key; });"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "i");
    rt.dispatch_keyboard_event(nid, "keydown", "Enter");
    assert_eq!(rt.execute("captured").unwrap(), "\"Enter\"");
}

#[test]
fn remove_event_listener_drops_handler() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    rt.execute(
        r#"var fired = 0;
               var handler = function(){ fired++; };
               var elem = document.getElementById('d');
               elem.addEventListener('click', handler);
               elem.removeEventListener('click', handler);"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "d");
    rt.dispatch_event(nid, "click");
    assert_eq!(rt.execute("fired").unwrap(), "0");
}

#[test]
fn duplicate_listener_registration_dedups_per_spec() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    rt.execute(
        r#"var fired = 0;
               var handler = function(){ fired++; };
               var elem = document.getElementById('d');
               elem.addEventListener('click', handler);
               elem.addEventListener('click', handler);"#,
    )
    .unwrap();
    let nid = id_to_node(&rt, "d");
    rt.dispatch_event(nid, "click");
    assert_eq!(rt.execute("fired").unwrap(), "1");
}

#[test]
fn late_timers_run_by_when_they_were_due() {
    let (mut js, clock) = rt_clock("<p>");
    js.execute(
        "var out = [], late = (...a) => out.push(a.join());
         setTimeout(late, 30, 'c'); setTimeout(late, 10, 'a', 1); setTimeout(late, 30, 'd');
         // (In whole milliseconds.)
         setTimeout(late, 20.9, 'b'); setTimeout(late, 20.1, 'b2');
         setTimeout(function () { out.push(this === window); }, 40);
         var n = setInterval(function (x) { out.push(this === window, x); clearInterval(n); }, 50, 'i');
         requestAnimationFrame(function () { out.push(this === window); });",
    )
    .unwrap();
    clock.advance(100);
    js.drain_pending_jobs();
    js.run_animation_frame_callbacks();
    let out = js.execute("out.join('|')").unwrap();
    assert_eq!(out, "\"a,1|b|b2|c|d|true|true|i|true\"");
}
