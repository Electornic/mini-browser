use super::*;

// ---- compat round 5 step 1b: pointer events, release-frame click ----

/// Three stacked 40px boxes: `#o` holds `#a` and `#b`; `#c` sits below
/// it. Every pointer / mouse / click event at its own target is logged
/// as `type:id`.
const PTR_PAGE: &str = concat!(
    r#"<div id="o"><div id="a">A</div><div id="b">B</div></div><div id="c">C</div>"#,
    "<script>var log = []; var types = ['pointerover','pointerenter','pointermove',",
    "'pointerdown','pointerup','pointerout','pointerleave','mouseover','mouseenter',",
    "'mousemove','mousedown','mouseup','mouseout','mouseleave','click'];",
    "['o','a','b','c'].forEach(function (id) { var el = document.getElementById(id);",
    "types.forEach(function (t) { el.addEventListener(t, function (e) {",
    "if (e.target === e.currentTarget) log.push(t + ':' + id); }); }); });",
    "function take() { var out = log.join(' '); log = []; return out; }</script>"
);

const PTR_CSS: &str = "#a, #b, #c { height: 40px; margin: 0; }";

fn ptr_page(extra: &str) -> BrowserState {
    act_page_css(&format!("{PTR_PAGE}{extra}"), PTR_CSS)
}

#[test]
fn pointer_and_mouse_events_fire_in_spec_order() {
    let mut b = ptr_page("");
    let (a, bb) = (ptr_point(&mut b, "a"), ptr_point(&mut b, "b"));
    ptr_frame(&mut b, Some(a), false, false, false);
    assert_eq!(
        take_log(&mut b),
        "pointerover:a mouseover:a pointerenter:o mouseenter:o pointerenter:a mouseenter:a \
             pointermove:a mousemove:a"
    );
    ptr_frame(&mut b, Some(bb), false, false, false);
    assert_eq!(
        take_log(&mut b),
        "pointerout:a mouseout:a pointerleave:a mouseleave:a pointerover:b mouseover:b \
             pointerenter:b mouseenter:b pointermove:b mousemove:b"
    );
    ptr_frame(&mut b, Some(bb), true, true, false);
    assert_eq!(take_log(&mut b), "pointerdown:b mousedown:b");
    ptr_frame(&mut b, Some(bb), false, false, false);
    assert_eq!(take_log(&mut b), "pointerup:b mouseup:b click:b");
    // No move, nothing new: no events.
    ptr_frame(&mut b, Some(bb), false, false, false);
    assert_eq!(take_log(&mut b), "");
    // Off the page (over the chrome): out / leave all the way up.
    ptr_frame(&mut b, Some((10.0, -20.0)), false, false, false);
    assert_eq!(
        take_log(&mut b),
        "pointerout:b mouseout:b pointerleave:b mouseleave:b pointerleave:o mouseleave:o"
    );
}

#[test]
fn mouseleave_does_not_bubble() {
    let mut b = ptr_page(concat!(
        "<script>var leaves = 0; document.getElementById('o')",
        ".addEventListener('mouseleave', function () { leaves++; });</script>"
    ));
    let (a, bb, c) = (
        ptr_point(&mut b, "a"),
        ptr_point(&mut b, "b"),
        ptr_point(&mut b, "c"),
    );
    ptr_frame(&mut b, Some(a), false, false, false);
    ptr_frame(&mut b, Some(bb), false, false, false);
    assert_eq!(act_js(&mut b, "leaves"), "0", "a's leave stays on a");
    ptr_frame(&mut b, Some(c), false, false, false);
    assert_eq!(act_js(&mut b, "leaves"), "1", "leaving o itself");
}

#[test]
fn pointerdown_prevent_default_suppresses_mouse_events_not_click() {
    let mut b = ptr_page(concat!(
        r#"<button id="btn">Go</button>"#,
        "<script>var btn = document.getElementById('btn');",
        "['pointerdown','mousedown','mouseup','click'].forEach(function (t) {",
        "btn.addEventListener(t, function (e) { log.push(t + ':btn');",
        "if (t === 'pointerdown') e.preventDefault(); }); });</script>"
    ));
    let at = ptr_point(&mut b, "btn");
    ptr_frame(&mut b, Some(at), false, false, false);
    take_log(&mut b);
    ptr_frame(&mut b, Some(at), true, true, false);
    ptr_frame(&mut b, Some(at), false, false, false);
    assert_eq!(take_log(&mut b), "pointerdown:btn click:btn");
    // Focus still moves (to the hit — the button's text, as a click
    // always focused the hit path).
    let focused = b.focused_element().expect("focus moved");
    let document = b.parsed_document.borrow();
    let element = match document.element_data(focused) {
        Some(_) => focused,
        None => document.get(focused).and_then(|n| n.parent).unwrap(),
    };
    assert_eq!(
        document
            .element_data(element)
            .and_then(|e| e.attributes.get("id"))
            .map(String::as_str),
        Some("btn")
    );
}

#[test]
fn mousedown_prevent_default_keeps_focus() {
    let mut b = ptr_page(concat!(
        r#"<input id="t"><button id="btn">Go</button>"#,
        "<script>var clicks = 0; var btn = document.getElementById('btn');",
        "btn.addEventListener('mousedown', function (e) { e.preventDefault(); });",
        "btn.addEventListener('click', function () { clicks++; });</script>"
    ));
    act_focus(&mut b, "t");
    let at = ptr_point(&mut b, "btn");
    ptr_frame(&mut b, Some(at), true, true, false);
    ptr_frame(&mut b, Some(at), false, false, false);
    assert_eq!(act_focused_id(&b).as_deref(), Some("t"));
    assert_eq!(act_js(&mut b, "clicks"), "1");
}

#[test]
fn click_goes_to_common_ancestor_when_mousedown_moves_dom() {
    let mut b = ptr_page(concat!(
        "<script>document.getElementById('a').addEventListener('mousedown', ",
        "function () { this.style.display = 'none'; });</script>"
    ));
    let a = ptr_point(&mut b, "a");
    ptr_frame(&mut b, Some(a), false, false, false);
    ptr_frame(&mut b, Some(a), true, true, false);
    take_log(&mut b);
    // #b moved up under the pointer: mouseup there, click on #o.
    ptr_frame(&mut b, Some(a), false, false, false);
    let log = take_log(&mut b);
    assert!(log.ends_with("pointerup:b mouseup:b click:o"), "{log}");
}

#[test]
fn click_fires_on_release_frame() {
    let mut b = ptr_page("");
    let a = ptr_point(&mut b, "a");
    ptr_frame(&mut b, Some(a), false, false, false);
    take_log(&mut b);
    ptr_frame(&mut b, Some(a), true, true, false);
    assert!(!take_log(&mut b).contains("click"), "not on the press");
    ptr_frame(&mut b, Some(a), false, true, false);
    assert!(!take_log(&mut b).contains("click"), "not while held");
    ptr_frame(&mut b, Some(a), false, false, false);
    assert_eq!(take_log(&mut b), "pointerup:a mouseup:a click:a");
}

#[test]
fn drag_release_on_other_element_clicks_common_ancestor() {
    let mut b = ptr_page("");
    let (a, bb) = (ptr_point(&mut b, "a"), ptr_point(&mut b, "b"));
    ptr_frame(&mut b, Some(a), true, true, false);
    ptr_frame(&mut b, Some(bb), false, true, false);
    take_log(&mut b);
    ptr_frame(&mut b, Some(bb), false, false, false);
    assert_eq!(take_log(&mut b), "pointerup:b mouseup:b click:o");
}

#[test]
fn cross_provenance_release_does_not_click() {
    let mut b = ptr_page("");
    let a = ptr_point(&mut b, "a");
    ptr_frame(&mut b, Some(a), true, true, false);
    take_log(&mut b);
    // An agent frame while the person holds the button: the press is
    // dropped — mouseup on its target, no click.
    ptr_frame(&mut b, Some(a), false, false, true);
    let log = take_log(&mut b);
    assert!(!log.contains("click"), "{log}");
    assert!(log.contains("mouseup:a"), "{log}");
    // The person's own release afterwards doesn't click either.
    ptr_frame(&mut b, Some(a), false, false, false);
    assert!(!take_log(&mut b).contains("click"));
}

#[test]
fn release_outside_page_does_not_click() {
    let mut b = ptr_page("");
    let a = ptr_point(&mut b, "a");
    for release in [Some((10.0, -20.0)), None] {
        ptr_frame(&mut b, Some(a), true, true, false);
        ptr_frame(&mut b, release, false, false, false);
        let log = take_log(&mut b);
        assert!(!log.contains("click"), "{release:?}: {log}");
    }
}

#[test]
fn chrome_buttons_still_act_on_press() {
    let mut b = ptr_page("");
    let menu = menu_button_rect(800.0);
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((menu.x + 4.0, menu.y + 4.0)),
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(b.status_text, "menu (todo)", "acted on the press frame");
}

// ---- round 5.5 Q3: a person's wheel holds the hover still ----

/// A shell frame: window clock `clock` ms, pointer at page point `at`,
/// `ticks` wheel ticks (negative = down, 24 px a tick).
fn wheel_frame(b: &mut BrowserState, at: (f32, f32), clock: u64, ticks: f32, from_agent: bool) {
    b.set_caret_clock(clock);
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((at.0, at.1 + CHROME_HEIGHT)),
            scroll_y: ticks,
            from_agent,
            ..input::WindowInput::default()
        },
    );
}

/// The pointer on `#b`, then two wheel ticks down put `#c` under it.
fn wheel_page() -> (BrowserState, (f32, f32)) {
    let mut b = ptr_page(r#"<div style="height: 2000px"></div>"#);
    let at = ptr_point(&mut b, "b");
    wheel_frame(&mut b, at, 1000, 0.0, false);
    assert_eq!(
        take_log(&mut b),
        "pointerover:b mouseover:b pointerenter:o mouseenter:o pointerenter:b mouseenter:b \
             pointermove:b mousemove:b"
    );
    (b, at)
}

#[test]
fn a_wheel_holds_the_hover_until_it_rests_then_fires_boundary_events_only() {
    let (mut b, at) = wheel_page();
    wheel_frame(&mut b, at, 1010, -2.0, false);
    assert_eq!(take_log(&mut b), "", "held while the wheel turns");
    // The hold ends 100 ms after the last step: the shell is woken then.
    assert_eq!(
        b.next_frame_delay(1010),
        Some(std::time::Duration::from_millis(101))
    );
    wheel_frame(&mut b, at, 1060, 0.0, false);
    assert_eq!(take_log(&mut b), "", "still within 100 ms");
    wheel_frame(&mut b, at, 1111, 0.0, false);
    // Where the pointer is now: boundary events, no move (it stood still).
    assert_eq!(
        take_log(&mut b),
        "pointerout:b mouseout:b pointerleave:b mouseleave:b pointerleave:o mouseleave:o \
             pointerover:c mouseover:c pointerenter:c mouseenter:c"
    );
    // The new `:hover` is styled on the next frame — asked for at once.
    assert_eq!(b.next_frame_delay(1111), Some(std::time::Duration::ZERO));
    wheel_frame(&mut b, at, 1112, 0.0, false);
    assert_eq!(b.next_frame_delay(1112), None, "nothing left to do");
}

#[test]
fn a_slow_wheel_frame_holds_the_hover_from_when_it_was_built() {
    // Round 7 4a: the wheel frame started at 1010 but took until 1250 to
    // build (a page script restyled everything). A timer frame right after
    // it must not re-hit-test — the hold counts from 1250.
    let (mut b, at) = wheel_page();
    wheel_frame(&mut b, at, 1010, -2.0, false);
    b.set_frame_built_clock(1250);
    assert_eq!(take_log(&mut b), "");
    assert_eq!(
        b.next_frame_delay(1260),
        Some(std::time::Duration::from_millis(91))
    );
    wheel_frame(&mut b, at, 1266, 0.0, false);
    b.set_frame_built_clock(1268);
    assert_eq!(
        take_log(&mut b),
        "",
        "held: 16 ms after the wheel frame ended"
    );
    // A frame that isn't a wheel step doesn't move the hold.
    wheel_frame(&mut b, at, 1351, 0.0, false);
    assert!(
        take_log(&mut b).contains("pointerover:c"),
        "settled once quiet"
    );
}

#[test]
fn a_moving_pointer_an_agent_or_no_clock_hit_tests_at_once() {
    // The pointer moves during the hold: hit-tested on that frame.
    let (mut b, at) = wheel_page();
    wheel_frame(&mut b, at, 1010, -2.0, false);
    take_log(&mut b);
    let moved = (at.0 + 5.0, at.1);
    wheel_frame(&mut b, moved, 1020, 0.0, false);
    assert!(take_log(&mut b).contains("pointerover:c"));
    // An agent's wheel never holds.
    let (mut b, at) = wheel_page();
    wheel_frame(&mut b, at, 1010, -2.0, true);
    assert!(take_log(&mut b).contains("pointerover:c"));
    // No clock (tests, MCP frames): as before.
    let (mut b, at) = wheel_page();
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((at.0, at.1 + CHROME_HEIGHT)),
            scroll_y: -2.0,
            ..input::WindowInput::default()
        },
    );
    assert!(take_log(&mut b).contains("pointerover:c"));
}

#[test]
fn a_press_during_the_hold_hits_what_is_under_the_pointer() {
    let (mut b, at) = wheel_page();
    wheel_frame(&mut b, at, 1010, -2.0, false);
    take_log(&mut b);
    b.set_caret_clock(1020);
    ptr_frame(&mut b, Some(at), true, true, false);
    ptr_frame(&mut b, Some(at), false, false, false);
    let log = take_log(&mut b);
    assert!(
        log.contains("pointerdown:c") && log.ends_with("click:c"),
        "{log}"
    );
}
