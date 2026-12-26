use super::*;

// ---- links to a place in the page (`#fragment`) ----

/// Links on top, then the places they name, 1000px apart.
const FRAG_CSS: &str = concat!(
    "body { margin: 0; } .far { height: 1000px; } .place { height: 40px; } ",
    "#box { height: 100px; overflow: auto; } #boxed { height: 30px; } ",
    "a[name], a#here { display: inline; }"
);

fn frag_page(html: &str) -> BrowserState {
    let b = act_page_css(html, FRAG_CSS);
    b.js.set_location_url(ACT_BASE);
    b
}

/// A person's click on `#id`, both frames of it and no more.
fn press_link(b: &mut BrowserState, id: &str) {
    let at = ptr_point(b, id);
    ptr_frame(b, Some(at), true, true, false);
    ptr_frame(b, Some(at), false, false, false);
}

/// Where the top of `#id` is in the page area.
fn top_of(b: &mut BrowserState, id: &str) -> f32 {
    act_js(
        b,
        &format!("document.getElementById('{id}').getBoundingClientRect().top"),
    )
    .parse()
    .unwrap()
}

#[test]
fn a_fragment_link_scrolls_to_its_place() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#two">Two</a><div class="far"></div>"##,
        r#"<div id="one" class="place">1</div><div class="far"></div>"#,
        r#"<div id="two" class="place">2</div><div class="far"></div>"#
    ));
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 20.0 + 1000.0 + 40.0 + 1000.0);
    assert_eq!(act_url(&b), format!("{ACT_BASE}#two"));
    frame(&mut b);
    assert_eq!(top_of(&mut b, "two"), 0.0);
}

#[test]
fn the_same_link_again_scrolls_back_to_its_place() {
    let mut b = frag_page(concat!(
        r##"<div class="far"></div><a id="go" href="#one">One</a>"##,
        r#"<div id="one" class="place">1</div><div class="far"></div>"#
    ));
    b.scroll_offset = 700.0;
    frame(&mut b);
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 1020.0);
    b.scroll_offset = 700.0;
    frame(&mut b);
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 1020.0);
}

#[test]
fn an_empty_fragment_and_top_go_to_the_top() {
    for href in ["#", "#top", "#TOP"] {
        let mut b = frag_page(&format!(
            r#"<div class="far"></div><a id="go" href="{href}">Top</a><div class="far"></div>"#
        ));
        b.scroll_offset = 700.0;
        frame(&mut b);
        press_link(&mut b, "go");
        assert_eq!(b.scroll_offset, 0.0, "{href}");
    }
    // An element called `top` is the place.
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#top">Top</a><div class="far"></div>"##,
        r#"<div id="top" class="place">t</div><div class="far"></div>"#
    ));
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 1020.0);
}

#[test]
fn a_place_that_is_not_there_leaves_the_page_where_it_is() {
    let mut b = frag_page(concat!(
        r##"<div class="far"></div><a id="go" href="#nowhere">?</a>"##,
        r##"<a id="hid" href="#hidden">?</a>"##,
        r#"<div id="hidden" style="display: none">h</div><div class="far"></div>"#
    ));
    b.scroll_offset = 700.0;
    frame(&mut b);
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 700.0);
    press_link(&mut b, "hid");
    assert_eq!(b.scroll_offset, 700.0);
    assert_eq!(act_url(&b), format!("{ACT_BASE}#hidden"));
}

/// The old way to name a place: an anchor with nothing in it, which has no
/// box of its own to be found by, or one with no height on its line.
#[test]
fn an_empty_anchor_is_a_place() {
    for anchor in [
        r#"<a name="here"></a><p id="after">text</p>"#,
        r#"<span id="here"></span><p id="after">text</p>"#,
        r#"<p id="after"><a name="here"></a>text</p>"#,
        r#"<div id="here"></div><p id="after">text</p>"#,
        r#"<div><a name="here"></a></div><p id="after">text</p>"#,
        r#"<div id="here" style="display: contents"><p id="after">text</p></div>"#,
        r#"<a name="here"></a><b style="position: absolute; top: 300px">x</b><p id="after">text</p>"#,
        r#"<p id="after">text<a id="here"></a></p>"#,
        r#"<p id="after">some <b>text</b> <a id="here"></a> and more</p>"#,
    ] {
        let mut b = frag_page(&format!(
            r##"<a id="go" href="#here">Go</a><div class="far"></div>{anchor}<div class="far"></div>"##
        ));
        press_link(&mut b, "go");
        assert_eq!(b.scroll_offset, 1020.0, "{anchor}");
    }
}

#[test]
fn a_place_in_a_scroll_box_scrolls_the_box_too() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#boxed">Go</a><div class="far"></div>"##,
        r#"<div id="box"><div style="height: 300px"></div><div id="boxed">b</div>"#,
        r#"<div style="height: 300px"></div></div><div class="far"></div>"#
    ));
    press_link(&mut b, "go");
    frame(&mut b);
    assert_eq!(
        act_js(&mut b, "document.getElementById('box').scrollTop"),
        "300"
    );
    assert_eq!(top_of(&mut b, "boxed"), 0.0);
}

#[test]
fn an_empty_anchor_at_the_end_is_where_its_text_ends() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#end">End</a><div class="far"></div>"##,
        r#"<div><div class="place">p</div><a name="end"></a></div><div class="far"></div>"#
    ));
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 1060.0);
}

/// The page's own handler has the last word: many step back under a header
/// that stays on top.
#[test]
fn a_hashchange_handler_sees_the_place_and_may_move_on() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#one">One</a><div class="far"></div>"##,
        r#"<div id="one" class="place">1</div><div class="far"></div>"#,
        "<script>var seen = []; window.addEventListener('hashchange', function () {",
        " seen.push(window.scrollY); window.scrollBy(0, -50); });",
        " document.addEventListener('scroll', function () { seen.push('scroll'); });</script>"
    ));
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 970.0);
    frame(&mut b);
    frame(&mut b);
    assert_eq!(act_js(&mut b, "seen.join()"), "\"1020,scroll\"");
}

/// What the click's own handler opened counts: the place is where it is
/// then, not where it was on screen before.
#[test]
fn the_place_is_measured_after_what_the_click_changed() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#one">One</a><div id="fold" style="display: none; height: 300px"></div>"##,
        r#"<div class="far"></div><div id="one" class="place">1</div><div class="far"></div>"#,
        "<script>document.getElementById('go').addEventListener('click', function () {",
        " document.getElementById('fold').style.display = 'block'; });</script>"
    ));
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 1320.0);
}

#[test]
fn a_canceled_click_scrolls_nothing() {
    let mut b = frag_page(concat!(
        r##"<div class="far"></div><a id="go" href="#">Menu</a><div class="far"></div>"##,
        "<script>document.getElementById('go').addEventListener('click', function (e) {",
        " e.preventDefault(); });</script>"
    ));
    b.scroll_offset = 700.0;
    frame(&mut b);
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 700.0);
}

/// Back goes to where the page was, not only to its address.
#[test]
fn back_and_forward_return_to_where_the_page_was() {
    let mut b = frag_page(concat!(
        r##"<div style="height: 300px"></div><a id="go" href="#boxed">Go</a><div class="far"></div>"##,
        r#"<div id="box"><div style="height: 300px"></div><div id="boxed">b</div>"#,
        r#"<div style="height: 300px"></div></div><div class="far"></div>"#
    ));
    let boxed = |b: &mut BrowserState| act_js(b, "document.getElementById('box').scrollTop");
    b.scroll_offset = 100.0;
    frame(&mut b);
    press_link(&mut b, "go");
    frame(&mut b);
    let there = b.scroll_offset;
    assert_eq!(there, 1320.0);
    go_back(&mut b);
    assert_eq!((b.scroll_offset, boxed(&mut b).as_str()), (100.0, "0"));
    act_key(
        &mut b,
        input::WindowInput {
            forward_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert_eq!((b.scroll_offset, boxed(&mut b).as_str()), (there, "300"));
    // A page that keeps its own place says so.
    act_js(
        &mut b,
        "history.scrollRestoration = 'manual'; history.back()",
    );
    frame(&mut b);
    assert_eq!(act_url(&b), ACT_BASE);
    assert_eq!(b.scroll_offset, there);
}

/// 1000px, the link, 1000px, `place` (its top at 2020), 2000px: scrolled to
/// 900, then the link pressed.
fn pressed_for(place: &str) -> BrowserState {
    let far = r#"<div class="far"></div>"#;
    let mut b = frag_page(&format!(
        r##"{far}<a id="go" href="#here">Go</a>{far}{place}{far}{far}"##
    ));
    b.scroll_offset = 900.0;
    frame(&mut b);
    press_link(&mut b, "go");
    b
}

/// `:target` opens many a menu and dialog. The page's scroll doesn't move
/// what is fixed to the window.
#[test]
fn a_place_fixed_to_the_window_leaves_the_page() {
    for inside in [
        r#"<div id="here" style="position: fixed; top: 200px; height: 90px">m</div>"#,
        r#"<div style="position: fixed; top: 200px"><p id="here">m</p></div>"#,
    ] {
        assert_eq!(pressed_for(inside).scroll_offset, 900.0, "{inside}");
    }
    // A box in it still scrolls.
    let mut b = pressed_for(concat!(
        r#"<div style="position: fixed; top: 200px"><div id="box"><div style="height: 300px"></div>"#,
        r#"<div id="here" style="height: 300px">m</div></div></div>"#
    ));
    assert_eq!(b.scroll_offset, 900.0);
    let boxed = act_js(&mut b, "document.getElementById('box').scrollTop");
    assert_eq!(boxed, "300");
}

#[test]
fn a_place_that_a_clip_hides_is_still_a_place() {
    for place in [
        concat!(
            r#"<h2 id="here" style="position: absolute; width: 1px; height: 1px; margin: 0; "#,
            r#"overflow: hidden; clip: rect(0 0 0 0)">For screen readers</h2>"#
        ),
        r#"<div style="max-height: 0; overflow: hidden"><h3 id="here">folded</h3></div>"#,
        concat!(
            r#"<div style="display: flex; overflow-x: auto; width: 300px">"#,
            r#"<div style="flex: 0 0 300px; height: 180px">1</div>"#,
            r#"<div id="here" style="flex: 0 0 300px; height: 180px">2</div></div>"#
        ),
    ] {
        assert_eq!(pressed_for(place).scroll_offset, 2020.0, "{place}");
    }
}

/// Anchors are put above their heading to stop short of a header that stays
/// on top.
#[test]
fn an_empty_anchor_moved_up_is_where_it_was_moved_to() {
    for place in [
        concat!(
            r#"<div style="position: relative"><span id="here" "#,
            r#"style="position: absolute; top: -80px"></span><p>T</p></div>"#
        ),
        r#"<p><a id="here" style="position: relative; top: -80px"></a>T</p>"#,
        r#"<p>T<a id="here" style="position: relative; top: -80px"></a></p>"#,
    ] {
        assert_eq!(pressed_for(place).scroll_offset, 1940.0, "{place}");
    }
}

#[test]
fn an_empty_anchor_in_a_long_text_is_on_its_line() {
    // Ten lines of 20px.
    let line = |n: usize| format!("line {n}<br>");
    let text: String = (0..9).map(line).collect();
    let style = "height: auto; line-height: 20px";
    for (rest, y) in [
        ("last[here]", 180.0),
        ("<b>last</b>[here] words", 180.0),
        ("last[here]<br>more", 180.0),
        ("[here]last", 180.0),
        ("[here]<b>last</b>", 180.0),
        (r#"<img width="300" height="700"><br>[here]Figure"#, 880.0),
    ] {
        // (The page's sheet gives links a height.)
        let rest = rest.replace("[here]", r#"<a id="here" style="height: auto"></a>"#);
        let b = pressed_for(&format!(r#"<p style="{style}">{text}{rest}</p>"#));
        assert_eq!(b.scroll_offset, 2020.0 + y, "{rest}");
    }
    // At the end of a picture's line, it names what comes next.
    let mut b = pressed_for(concat!(
        r#"<img width="300" height="700"><a id="here" style="height: auto"></a>"#,
        r#"<div id="next">Figure</div>"#
    ));
    assert_eq!(top_of(&mut b, "next"), 0.0);
}

#[test]
fn a_box_without_a_box_of_its_own_is_what_shows_of_it() {
    let b = pressed_for(concat!(
        r#"<div id="here" style="display: contents"><p style="display: none">hidden</p>"#,
        "<p>shown</p></div>"
    ));
    assert_eq!(b.scroll_offset, 2020.0);
}

fn go_back(b: &mut BrowserState) {
    act_key(
        b,
        input::WindowInput {
            back_pressed: true,
            ..input::WindowInput::default()
        },
    );
}

#[test]
fn the_same_link_twice_is_one_step_back() {
    let mut b = pressed_for(r#"<p id="here">T</p>"#);
    assert_eq!(b.scroll_offset, 2020.0);
    act_js(
        &mut b,
        "var hashes = 0; window.onhashchange = function () { hashes++; }",
    );
    b.scroll_offset = 950.0;
    frame(&mut b);
    press_link(&mut b, "go");
    assert_eq!(b.scroll_offset, 2020.0);
    assert_eq!(act_js(&mut b, "hashes + ' ' + history.length"), "\"0 2\"");
    go_back(&mut b);
    assert_eq!(act_url(&b), ACT_BASE);
    assert_eq!(b.scroll_offset, 900.0);
}

/// An entry of the same address a script made (a dialog's, say).
#[test]
fn back_from_an_entry_of_the_same_address_returns_too() {
    let mut b = pressed_for(r#"<p id="here">T</p>"#);
    act_js(
        &mut b,
        "history.pushState({ open: 1 }, ''); window.scrollTo(0, 100)",
    );
    frame(&mut b);
    assert_eq!(b.scroll_offset, 100.0);
    go_back(&mut b);
    assert_eq!(b.scroll_offset, 2020.0);
}

/// An app draws the view of each address on `popstate`: the place is on
/// what it drew, not on the short view that was left.
#[test]
fn back_returns_on_a_page_that_popstate_drew_again() {
    let mut b = frag_page(concat!(
        r#"<div id="app"></div><script>function draw() {"#,
        " document.getElementById('app').innerHTML = location.hash === '#x' ? 'detail' :",
        r##" '<div style="height: 3000px"></div><a id="go" href="#x">Go</a>' +"##,
        r#" '<div style="height: 3000px"></div>'; }"#,
        " window.addEventListener('popstate', draw); draw();</script>"
    ));
    b.scroll_offset = 2900.0;
    frame(&mut b);
    press_link(&mut b, "go");
    frame(&mut b);
    assert_eq!(b.scroll_offset, 0.0);
    go_back(&mut b);
    assert_eq!(b.scroll_offset, 2900.0);
}

#[test]
fn a_place_near_the_end_is_measured_in_the_window_as_it_is() {
    let mut b = frag_page(concat!(
        r##"<a id="go" href="#one">One</a><div class="far"></div><div class="far"></div>"##,
        r#"<div id="one" class="place">1</div><div style="height: 350px"></div>"#
    ));
    // (A window's fast path: a resize alone keeps the view.)
    b.set_progressive_load(true);
    let point = Some((10.0, CHROME_HEIGHT + 10.0));
    let click = |b: &mut BrowserState, height: usize| {
        for (pressed, held) in [(false, false), (true, true), (false, false)] {
            let _ = b.display_list(
                800,
                height,
                &input::WindowInput {
                    mouse_position: point,
                    left_mouse_pressed: pressed,
                    left_mouse_held: held,
                    ..input::WindowInput::default()
                },
            );
        }
    };
    click(&mut b, 1000);
    b.scroll_offset = 0.0;
    click(&mut b, 300 + CHROME_HEIGHT as usize);
    assert_eq!(b.scroll_offset, 2020.0);
}

/// Many links pressed in one frame lay the page out once more, not once
/// each; the last one is where it goes.
#[test]
fn many_links_in_one_frame_are_measured_once() {
    let mut b = frag_page(concat!(
        r##"<a id="a" href="#one">1</a><a id="b" href="#two">2</a><div class="far"></div>"##,
        r#"<div id="one" class="place">1</div><div class="far"></div>"#,
        r#"<div id="two" class="place">2</div><div class="far"></div>"#
    ));
    act_js(
        &mut b,
        "['a', 'b', 'a', 'b'].forEach(function (id) { document.getElementById(id).click(); })",
    );
    frame(&mut b);
    assert_eq!(b.scroll_offset, 1040.0, "the first");
    assert_eq!(b.next_frame_delay(0), Some(std::time::Duration::ZERO));
    frame(&mut b);
    assert_eq!(b.scroll_offset, 2080.0, "the last");
    frame(&mut b);
    assert_eq!(b.next_frame_delay(0), None);
}

/// A page that goes on to the next place in each `hashchange` doesn't keep
/// the window drawing for ever.
#[test]
fn a_page_that_never_stops_going_places_gets_no_frames_of_its_own() {
    let mut b = frag_page(concat!(
        r##"<a id="a" href="#one">1</a><a id="b" href="#two">2</a><div class="far"></div>"##,
        r#"<div id="one" class="place">1</div><div id="two" class="place">2</div>"#,
        r#"<div class="far"></div><script>window.addEventListener('hashchange', function () {"#,
        " document.getElementById(location.hash === '#one' ? 'b' : 'a').click(); });</script>"
    ));
    act_js(&mut b, "document.getElementById('a').click()");
    let mut frames = 0;
    frame(&mut b);
    while b.next_frame_delay(0) == Some(std::time::Duration::ZERO) {
        frame(&mut b);
        frames += 1;
        assert!(frames < 20, "still going");
    }
}

/// An app that draws the view of each address on `hashchange`, gone to a
/// short one from 2900px down a long one, and back.
fn drawn_page(on_hashchange: &str) -> BrowserState {
    drawn_page_left_after("", on_hashchange)
}

/// The same, left after `first`.
fn drawn_page_left_after(first: &str, on_hashchange: &str) -> BrowserState {
    let mut b = frag_page(&format!(
        concat!(
            r#"<div id="box"><p id="item">1</p><div style="height: 300px"></div></div>"#,
            r#"<div id="app"></div><script>var app = document.getElementById('app');"#,
            " var box = document.getElementById('box'); function draw() {{",
            " app.innerHTML = location.hash === '#x' ? 'detail' :",
            r##" '<div style="height: 3000px"></div><a id="go" href="#x">Go</a>' +"##,
            r#" '<div style="height: 3000px"></div>'; }}"#,
            " window.addEventListener('hashchange', function () {{ draw(); {} }}); draw();</script>"
        ),
        on_hashchange
    ));
    act_js(&mut b, first);
    b.scroll_offset = 2900.0;
    frame(&mut b);
    press_link(&mut b, "go");
    frame(&mut b);
    go_back(&mut b);
    b
}

/// Scrolling a side list back to its top says nothing of the page.
#[test]
fn a_script_that_scrolls_another_box_leaves_the_pages_place() {
    for (script, at) in [
        ("", "0"),
        ("box.scrollTop = 0;", "0"),
        ("box.scrollTop = 30;", "30"),
        ("app.scrollTop = 0;", "0"),
        (
            "document.getElementById('item').scrollIntoView({ block: 'nearest' });",
            "0",
        ),
    ] {
        let mut b = drawn_page(script);
        assert_eq!(b.scroll_offset, 2900.0, "{script}");
        let boxed = act_js(&mut b, "document.getElementById('box').scrollTop");
        assert_eq!(boxed, at, "{script}");
    }
    // One that scrolls the page has the last word.
    assert_eq!(drawn_page("window.scrollTo(0, 0);").scroll_offset, 0.0);
}

/// It got there on a later layout than the handler saw: `scroll` is due.
#[test]
fn a_page_that_went_back_on_the_next_layout_hears_of_it() {
    let mut b = drawn_page("");
    act_js(
        &mut b,
        "var heard = 0; document.addEventListener('scroll', function () { heard++; })",
    );
    assert_eq!(b.next_frame_delay(0), Some(std::time::Duration::ZERO));
    frame(&mut b);
    assert_eq!(act_js(&mut b, "heard"), "1");
    assert_eq!(b.next_frame_delay(0), None);
}

#[test]
fn back_returns_when_popstate_replaces_the_entry() {
    let mut b = pressed_for(concat!(
        r#"<p id="here">T</p><script>window.addEventListener('popstate', function () {"#,
        " history.replaceState(history.state, '', location.href); });</script>"
    ));
    assert_eq!(b.scroll_offset, 2020.0);
    go_back(&mut b);
    assert_eq!(b.scroll_offset, 900.0);
}

/// `popstate`, the scroll, `hashchange`: a router that goes to the top of
/// each view, or draws it, in `popstate` still ends at the place.
#[test]
fn popstate_comes_before_the_scroll() {
    for (script, y) in [
        ("window.scrollTo(0, 0);", 2020.0),
        (
            r#"document.getElementById('app').innerHTML = '<div class="far"></div><p id="here">T</p>';"#,
            3020.0,
        ),
    ] {
        let b = pressed_for(&format!(
            concat!(
                r#"<div id="app"><p id="here">T</p></div><script>"#,
                "window.addEventListener('popstate', function () {{ {} }});</script>"
            ),
            script
        ));
        assert_eq!(b.scroll_offset, y, "{script}");
    }
}

/// Back to a list that `route` draws, 2900 down it, from a view so short
/// that the place has to wait for the next layout, or a long one.
fn back_to_the_list(short: bool, route: &str) -> BrowserState {
    let mut b = frag_page(&format!(
        concat!(
            r#"<div id="app"></div><script>var app = document.getElementById('app');"#,
            " function draw() {{ app.innerHTML = location.hash === '#x' ? '<div style=\"height: {}px\">detail</div>' :",
            r##" '<div style="height: 3000px"></div><a id="go" href="#x">Go</a>' +"##,
            r#" '<div style="height: 3000px"></div>'; }}"#,
            " function up() {{ window.scrollTo(0, 0); }}",
            " document.addEventListener('click', function (e) {{ if (e.target.id !== 'go') return;",
            " e.preventDefault(); history.pushState(null, '', '#x'); draw(); up(); }});",
            " window.addEventListener('popstate', function () {{ {} }}); draw();</script>"
        ),
        if short { 100 } else { 5000 },
        route
    ));
    b.scroll_offset = 2900.0;
    frame(&mut b);
    press_link(&mut b, "go");
    frame(&mut b);
    frame(&mut b);
    assert_eq!(b.scroll_offset, 0.0);
    go_back(&mut b);
    for _ in 0..4 {
        frame(&mut b);
    }
    b
}

/// What a `popstate` handler's promises do is still before the scroll
/// (React draws there); its timers and frames come after it.
#[test]
fn back_returns_after_the_promises_of_popstate() {
    for short in [true, false] {
        for (route, y) in [
            ("draw(); up();", 2900.0),
            ("Promise.resolve().then(draw);", 2900.0),
            (
                "Promise.resolve().then(function () {}).then(function () { draw(); up(); });",
                2900.0,
            ),
            // (Also where the page is at the top already.)
            ("draw(); requestAnimationFrame(up);", 0.0),
            ("draw(); setTimeout(up, 0);", 0.0),
        ] {
            let b = back_to_the_list(short, route);
            assert_eq!(b.scroll_offset, y, "{short} {route}");
        }
    }
}

/// A script's `history.back()` too, and `hashchange` still follows.
#[test]
fn a_scripts_back_returns_after_the_promises_of_popstate() {
    let mut b = frag_page(concat!(
        r##"<div class="far"></div><a id="go" href="#here">Go</a><div class="far"></div>"##,
        r#"<p id="here">T</p><div class="far"></div><script>var log = [];"#,
        " window.addEventListener('popstate', async function () { log.push('pop'); await null; await null;",
        " await null; log.push('then'); window.scrollTo(0, 0); });",
        " window.addEventListener('hashchange', function () { log.push('hash'); });</script>"
    ));
    b.scroll_offset = 900.0;
    frame(&mut b);
    press_link(&mut b, "go");
    act_js(
        &mut b,
        "log = []; setTimeout(function () { log.push('timer'); }, 0); history.back();",
    );
    frame(&mut b);
    assert_eq!(b.scroll_offset, 900.0);
    assert_eq!(act_js(&mut b, "log.join()"), "\"pop,then,hash,timer\"");
}

/// `:target` has moved when `hashchange` tells of it, also on the way back.
#[test]
fn back_moves_the_target_before_hashchange() {
    let mut b = pressed_for(concat!(
        r#"<p id="here">T</p><script>var was; window.addEventListener('hashchange', function () {"#,
        " was = String(document.querySelector(':target')); });</script>"
    ));
    go_back(&mut b);
    assert_eq!(act_js(&mut b, "was"), "\"null\"");
}

/// `scrollIntoView` puts the boxes it scrolls in too, not only the page.
#[test]
fn an_element_a_handler_scrolls_to_keeps_its_box() {
    for (script, at) in [
        ("", "150"),
        ("document.getElementById('item').scrollIntoView();", "0"),
    ] {
        let mut b = drawn_page_left_after("box.scrollTop = 150;", script);
        let boxed = act_js(&mut b, "box.scrollTop");
        assert_eq!(boxed, at, "{script}");
    }
}

/// Naming only the other axis leaves the page's place.
#[test]
fn a_script_that_scrolls_sideways_leaves_the_pages_place() {
    let b = drawn_page("window.scrollTo({ left: 0 });");
    assert_eq!(b.scroll_offset, 2900.0);
}
