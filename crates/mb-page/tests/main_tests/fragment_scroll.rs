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
    act_key(
        &mut b,
        input::WindowInput {
            back_pressed: true,
            ..input::WindowInput::default()
        },
    );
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
