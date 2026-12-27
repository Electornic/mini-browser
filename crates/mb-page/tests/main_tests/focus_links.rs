use super::*;

// ---- compat round 3 step 4b: state pseudo-classes in the frame ----

const RING: css::Value = css::Value::Color(css::Color {
    r: 0,
    g: 0,
    b: 1,
    a: 255,
});

#[test]
fn focus_visible_true_for_text_input_click() {
    let mut browser = browser_with_html_and_css(
        r#"<div><input id="i"></div>"#,
        "#i { display: block; margin: 0; width: 100px; height: 20px } #i:focus-visible { color: #000001 }",
    );
    click_at(&mut browser, 5.0, 5.0);
    frame(&mut browser);
    assert_eq!(frame_value(&browser, "i", "color"), Some(RING));
}

#[test]
fn focus_visible_false_for_button_click() {
    // GitHub-style `:focus:not(:focus-visible) { outline: none }`: a
    // clicked button is focused but shows no ring, as in Chrome.
    let mut browser = browser_with_html_and_css(
        r#"<div><button id="b">Go</button></div>"#,
        "#b { display: block; margin: 0; width: 100px; height: 20px }
             #b:focus { background-color: #000002 } #b:focus-visible { color: #000001 }",
    );
    click_at(&mut browser, 5.0, 5.0);
    frame(&mut browser);
    assert_eq!(
        frame_value(&browser, "b", "background-color"),
        Some(css::Value::Color(css::Color {
            r: 0,
            g: 0,
            b: 2,
            a: 255
        })),
        "focused"
    );
    assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
}

#[test]
fn focus_visible_true_after_tab() {
    let mut browser = browser_with_html_and_css(
        r#"<div><button id="a">A</button><button id="b">B</button></div>"#,
        "button { display: block; margin: 0; width: 100px; height: 20px }
             button:focus-visible { color: #000001 }",
    );
    frame(&mut browser);
    press_tab(&mut browser);
    assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
    // A click afterwards moves focus by pointer: no ring on `b`, and
    // `a` lost focus.
    click_at(&mut browser, 5.0, 25.0);
    frame(&mut browser);
    assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
    assert_ne!(frame_value(&browser, "a", "color"), Some(RING));
    // Tab again: keyboard again.
    press_tab(&mut browser);
    assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
}

/// The rings (`RoundedBorder`) the current frame paints whose rect
/// strictly contains the border box of the element with `id`.
fn rings_around(browser: &BrowserState, id: &str) -> Vec<render::RoundedBorderCommand> {
    fn find(b: &layout::LayoutBox, id: &str) -> Option<layout::Rect> {
        let own = match &b.box_type {
            layout::BoxType::BlockNode(n)
            | layout::BoxType::FlexNode(n)
            | layout::BoxType::GridNode(n)
            | layout::BoxType::TableNode(n) => match &n.node_type {
                mb_page::dom::NodeType::Element(e)
                    if e.attributes.get("id").is_some_and(|v| v == id) =>
                {
                    let d = &b.dimensions;
                    Some(layout::Rect {
                        x: d.content.x - d.padding.left - d.border.left,
                        y: d.content.y - d.padding.top - d.border.top,
                        width: d.content.width
                            + d.padding.left
                            + d.padding.right
                            + d.border.left
                            + d.border.right,
                        height: d.content.height
                            + d.padding.top
                            + d.padding.bottom
                            + d.border.top
                            + d.border.bottom,
                    })
                }
                _ => None,
            },
            layout::BoxType::AnonymousBlock => None,
        };
        own.or_else(|| b.children.iter().find_map(|c| find(c, id)))
    }
    let view = browser.current_view().expect("a view");
    let target = find(&view.layout_root, id).expect("a box");
    let mut rings = Vec::new();
    render::walk_commands(&view.commands, &mut |command| {
        if let render::DisplayCommand::RoundedBorder(ring) = command
            && ring.rect.x < target.x
            && ring.rect.y < target.y
            && ring.rect.x + ring.rect.width > target.x + target.width
            && ring.rect.y + ring.rect.height > target.y + target.height
        {
            rings.push(*ring);
        }
    });
    rings
}

#[test]
fn focus_visible_draws_ring() {
    // 4d: the UA rule `:focus-visible { outline: auto }` — a keyboard
    // focus paints a blue ring outside the element; a pointer focus on
    // a button doesn't (Chrome's heuristic, round 3 4b); a text field
    // always does; an author `outline: none` wins over the UA rule.
    let mut browser = browser_with_html_and_css(
        r#"<div><button id="a">A</button><button id="b">B</button><input id="i"><input id="j"></div>"#,
        "button, input { display: block; margin: 10px; width: 100px; height: 20px; border: 0; padding: 0 }
             #j:focus-visible { outline: none }",
    );
    frame(&mut browser);
    assert!(rings_around(&browser, "a").is_empty(), "nothing focused");
    press_tab(&mut browser);
    let rings = rings_around(&browser, "a");
    assert_eq!(rings.len(), 1, "a keyboard focus ring on #a: {rings:?}");
    let ring = rings[0];
    assert_eq!(ring.widths, [2.0; 4], "auto = a 2px ring");
    let c = ring.colors[0];
    assert!(c.b > c.r && c.b > c.g && c.a == 255, "blue: {c:?}");
    // Pointer focus on a button: no ring anywhere.
    click_at(&mut browser, 30.0, 45.0);
    frame(&mut browser);
    assert!(rings_around(&browser, "a").is_empty(), "#a lost focus");
    assert!(
        rings_around(&browser, "b").is_empty(),
        "clicked button: no ring"
    );
    // A clicked text field shows it.
    click_at(&mut browser, 30.0, 75.0);
    frame(&mut browser);
    assert_eq!(rings_around(&browser, "i").len(), 1, "text entry: ring");
    // The author turns it off.
    click_at(&mut browser, 30.0, 105.0);
    frame(&mut browser);
    assert!(
        rings_around(&browser, "j").is_empty(),
        "author outline: none"
    );
    assert!(rings_around(&browser, "i").is_empty());
}

#[test]
fn focus_visible_restyles_when_only_the_cause_changes() {
    // One focusable: click it (pointer, no ring), then Tab wraps onto
    // the same element — same focus path, so the view cache must key
    // on the cause too.
    let mut browser = browser_with_html_and_css(
        r#"<div><button id="b">B</button></div>"#,
        "#b { display: block; margin: 0; width: 100px; height: 20px }
             #b:focus-visible { color: #000001 }",
    );
    // The mouse stays over the button throughout, so nothing but the
    // focus cause differs between frames.
    let still = Some((5.0, CHROME_HEIGHT + 5.0));
    click_at(&mut browser, 5.0, 5.0);
    let rest = input::WindowInput {
        mouse_position: still,
        ..input::WindowInput::default()
    };
    let _ = browser.display_list(800, 600, &rest);
    assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: still,
            tab_pressed: true,
            ..input::WindowInput::default()
        },
    );
    let _ = browser.display_list(800, 600, &rest);
    assert_eq!(frame_value(&browser, "b", "color"), Some(RING));
}

/// The `id` attribute of the focused page element.
fn focused_id(browser: &BrowserState) -> Option<String> {
    let id = browser.focused_element()?;
    let document = browser.parsed_document.borrow();
    document.element_data(id)?.attributes.get("id").cloned()
}

#[test]
fn hidden_and_inert_controls_are_skipped_by_tab() {
    // Compat round 4 step 1a: Tab walks past `visibility: hidden` and
    // `inert` controls (Chrome doesn't focus them); a `visible` child
    // of a hidden box is still a stop.
    let mut browser = browser_with_html_and_css(
        r#"<div><button id="a">A</button><div class="menu"><a id="hid" href="/x">X</a><a id="on" href="/y">Y</a></div><div inert><button id="inert">I</button></div><button id="b">B</button></div>"#,
        ".menu { visibility: hidden } #on { visibility: visible }",
    );
    frame(&mut browser);
    let mut stops = Vec::new();
    for _ in 0..4 {
        press_tab(&mut browser);
        stops.push(focused_id(&browser).unwrap_or_default());
    }
    assert_eq!(stops, ["a", "on", "b", "a"]);
}

#[test]
fn hidden_link_does_not_navigate() {
    // A click over a `visibility: hidden` (or inert) link lands on what
    // is under it — nothing follows the link. Following it here would
    // resolve "/next" against no URL and say so.
    for (css, navigates) in [
        ("", true),
        ("#lnk { visibility: hidden }", false),
        (
            "#outer { visibility: hidden } #lnk { visibility: visible }",
            true,
        ),
    ] {
        let mut browser = browser_with_html_and_css(
            r#"<div id="outer"><a id="lnk" href="/next">go</a></div>"#,
            &format!("#outer {{ width: 200px; height: 100px; }} {css}"),
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(browser.status_text == "link failed", navigates, "{css:?}");
    }
    for display in ["inline", "flex", "grid"] {
        let mut browser = browser_with_html_and_css(
            r#"<div id="outer" inert><a id="lnk" href="/next">go</a></div>"#,
            &format!("#outer {{ width: 200px; height: 100px; }} #lnk {{ display: {display} }}"),
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_ne!(browser.status_text, "link failed", "inert, {display}");
    }
}

/// Click at page (`x`, `y`) on a page at `http://t/p` and return the
/// fragment of the same-document link that was followed (`a`, `b`,
/// `next`), or `None` when nothing navigated.
fn followed_link(html: &str, css: &str, x: f32, y: f32) -> Option<String> {
    let mut browser = browser_with_html_and_css(html, css);
    browser.current_url = Some(mb_page::net::Url::parse("http://t/p").unwrap());
    click_at(&mut browser, x, y);
    let url = browser.current_url.as_ref()?.to_string();
    url.split_once('#')
        .map(|(_, fragment)| fragment.to_string())
}

/// The Vector 2022 language dropdown (compat round 3 4b finding, round 4
/// step 1d): a checkbox hack whose closed list is `height: 0; overflow:
/// hidden auto; visibility: hidden`, opened by `:checked ~`.
const CLOSED_DROPDOWN_HTML: &str = r##"<div class="dd"><input type="checkbox" id="cb" class="dd-cb"><label for="cb" class="dd-label">145 languages</label><div class="dd-content"><a href="#afrikaans">Afrikaans</a></div></div>"##;

const CLOSED_DROPDOWN_CSS: &str = "body { margin: 0 } .dd { position: relative } \
        .dd-cb { position: absolute; left: 0; top: 0; width: 120px; height: 30px; margin: 0; opacity: 0 } \
        .dd-label { display: block; width: 120px; height: 30px } \
        .dd-content { position: absolute; top: 30px; left: 0; width: 200px; height: 0; overflow: hidden auto; visibility: hidden } \
        .dd-content a { display: block; height: 20px } \
        .dd-cb:checked ~ .dd-content { height: auto; visibility: visible }";

#[test]
fn closed_dropdown_link_does_not_navigate_until_the_label_opens_it() {
    // Round 3 saw a click on the closed list's link do nothing silently
    // (and the link was observed). Now it isn't hit at all; once the
    // toggle opens the list the same point follows the link.
    let mut browser = browser_with_html_and_css(CLOSED_DROPDOWN_HTML, CLOSED_DROPDOWN_CSS);
    browser.current_url = Some(mb_page::net::Url::parse("http://t/p").unwrap());
    click_at(&mut browser, 10.0, 40.0);
    assert_eq!(
        browser
            .current_url
            .as_ref()
            .map(|u| u.to_string())
            .as_deref(),
        Some("http://t/p"),
        "closed: the link under the toggle isn't followed"
    );
    click_at(&mut browser, 10.0, 10.0);
    click_at(&mut browser, 10.0, 40.0);
    assert_eq!(
        browser
            .current_url
            .as_ref()
            .map(|u| u.to_string())
            .as_deref(),
        Some("http://t/p#afrikaans"),
        "open: the same point follows the link"
    );
}

#[test]
fn pointer_events_none_link_does_not_navigate() {
    // Compat round 4 step 1b: the click goes through the link to the box
    // under it.
    let html = r##"<div id="outer"><a id="lnk" href="#next">go</a></div>"##;
    let css = "#outer { width: 200px; height: 100px; }";
    assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("next"));
    assert_eq!(
        followed_link(
            html,
            &format!("{css} #lnk {{ pointer-events: none }}"),
            5.0,
            5.0
        ),
        None
    );
}

#[test]
fn pointer_events_auto_child_of_none_receives_the_click() {
    let html = r##"<div id="outer"><a id="lnk" href="#next">go</a></div>"##;
    let css = "#outer { width: 200px; height: 100px; pointer-events: none } #lnk { pointer-events: auto }";
    assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("next"));
}

#[test]
fn overlay_blocks_link_navigation_for_people_and_agents() {
    // Step 1b-link: a covered link doesn't navigate — the click lands
    // on the cover, as in Chrome (it used to follow the link's
    // geometry under any cover).
    let html = r##"<div><a id="lnk" href="#next">go</a><div id="cover"></div></div>"##;
    let css = "#cover { position: absolute; left: 0; top: 0; width: 400px; height: 300px; }";
    assert_eq!(followed_link(html, css, 5.0, 5.0), None);
    // A `pointer-events: none` cover lets it through.
    assert_eq!(
        followed_link(
            html,
            &format!("{css} #cover {{ pointer-events: none }}"),
            5.0,
            5.0
        )
        .as_deref(),
        Some("next")
    );
}

#[test]
fn link_navigation_follows_the_hit_node_ancestor_href() {
    // The link a click follows is the hit node's nearest `<a href>`
    // ancestor: here a later absolute link sits over the first one, and
    // a `z-index` puts the first back on top (paint order, 1b-z).
    let html = r##"<div><a id="first" href="#a"><span>one</span></a><a id="second" href="#b">two</a></div>"##;
    let css = "a { display: block; width: 100px; height: 30px; } \
                   #second { position: absolute; left: 0; top: 0; }";
    assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("b"));
    let raised = format!("{css} #first {{ position: relative; z-index: 2 }}");
    assert_eq!(followed_link(html, &raised, 5.0, 5.0).as_deref(), Some("a"));
}

#[test]
fn label_ancestor_of_the_hit_activates_its_checkbox() {
    // The checkbox hack under z-index: the label paints above a later
    // box (1b-z), so a click there toggles the checkbox through it.
    let mut browser = browser_with_html_and_css(
        r#"<div><input id="c" type="checkbox"><label id="lab" for="c"><span>Menu</span></label><div id="later"></div></div>"#,
        "#c { position: absolute; left: 300px; top: 0; } \
             #lab { position: absolute; left: 0; top: 0; width: 100px; height: 30px; z-index: 3; } \
             #later { position: relative; width: 100px; height: 30px; }",
    );
    click_at(&mut browser, 5.0, 5.0);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('c').getAttribute('checked') !== null")
            .unwrap(),
        "true"
    );
}

#[test]
fn radio_click_unchecks_group() {
    // `selecting_a_radio_clears_the_rest_of_its_group` pins the
    // attributes; this pins the restyle that follows.
    let mut browser = browser_with_html_and_css(
        r#"<div><input id="a" type="radio" name="p" checked><input id="b" type="radio" name="p"></div>"#,
        "input { display: block; margin: 0; } input:checked { color: #000001 }",
    );
    frame(&mut browser);
    assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
    click_at(&mut browser, 5.0, 18.0);
    frame(&mut browser);
    assert_eq!(frame_value(&browser, "b", "color"), Some(RING));
    assert_ne!(frame_value(&browser, "a", "color"), Some(RING));
}

#[test]
fn label_click_toggles_checked_style() {
    // The wiki dropdown in miniature (docs/compat-round3.md step 4):
    // the agent clicks the label; the label activates the hidden
    // checkbox; the attribute changes; the next frame restyles
    // `:checked ~ .m` and the menu shows.
    let mut browser = browser_with_html_and_css(
        r#"<div><input type="checkbox" id="t"><label id="l" for="t">Menu</label><div class="m" id="m">Docs</div></div>"#,
        "#t { position: absolute; left: -9999px } #l { display: block; width: 200px; height: 30px; margin: 0 }
             .m { display: none } #t:checked ~ .m { display: block }",
    );
    let none = css::Value::Keyword("none".into());
    frame(&mut browser);
    assert_eq!(
        frame_value(&browser, "m", "display"),
        Some(none.clone()),
        "collapsed"
    );
    click_at(&mut browser, 20.0, 10.0);
    frame(&mut browser);
    assert_eq!(
        frame_value(&browser, "m", "display"),
        Some(css::Value::Keyword("block".into())),
        "expanded"
    );
    click_at(&mut browser, 20.0, 10.0);
    frame(&mut browser);
    assert_eq!(
        frame_value(&browser, "m", "display"),
        Some(none),
        "collapsed again"
    );
}

#[test]
fn prevent_default_on_click_keeps_checkbox_unchanged() {
    let mut browser = browser_with_html_and_css(
        concat!(
            r#"<div><input id="c" type="checkbox">"#,
            "<script>document.getElementById('c').addEventListener('click', function(e) { e.preventDefault(); });</script></div>",
        ),
        "#c { display: block; margin: 0; }",
    );
    click_at(&mut browser, 5.0, 5.0);
    assert_eq!(
        browser
            .js
            .execute("document.getElementById('c').getAttribute('checked') !== null")
            .unwrap(),
        "false"
    );
}

#[test]
fn button_with_explicit_type_button_does_not_submit() {
    // type="button" opts out of the default-submit behaviour.
    // Clicking it must NOT fire the submit event on the form,
    // matching real browsers — `<button type="button">` is the
    // standard "non-submitting button" used for plain JS hooks.
    let mut browser = browser_with_html_and_css(
        concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('f').addEventListener('submit', function() { hits = hits + 1; });",
            "</script>",
            r#"<form id="f"><button id="b" type="button">Click</button></form>"#,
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

    assert_eq!(browser.js.execute("hits").unwrap(), "0");
}

#[test]
fn button_outside_any_form_does_not_dispatch_submit() {
    // A bare `<button>` with no enclosing form has nothing to
    // submit; the click runs through dispatch_event for the click
    // event itself (handled elsewhere) but the form-submit lookup
    // returns None and does nothing.
    let mut browser = browser_with_html_and_css(
        concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('b').addEventListener('click',  function() { trace += 'click;'; });",
            "document.getElementById('b').addEventListener('submit', function() { trace += 'submit;'; });",
            "</script>",
            r#"<button id="b">Lonely</button>"#,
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

    // Click fired (proves the button was hit), submit didn't.
    assert_eq!(browser.js.execute("trace").unwrap(), "\"click;\"");
}
