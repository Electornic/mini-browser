use super::*;

// ---- compat round 5 step 1c: element scrolling ----

fn scr_node(b: &BrowserState, id: &str) -> mb_page::dom::NodeId {
    let document = b.parsed_document.borrow();
    let mut stack = document.roots().to_vec();
    while let Some(n) = stack.pop() {
        if document
            .element_data(n)
            .is_some_and(|e| e.attributes.get("id").is_some_and(|v| v == id))
        {
            return n;
        }
        if let Some(node) = document.get(n) {
            stack.extend(node.children.iter().copied());
        }
    }
    panic!("no #{id}")
}

fn scr_top(b: &mut BrowserState, id: &str) -> f32 {
    act_js(b, &format!("document.getElementById('{id}').scrollTop"))
        .parse()
        .unwrap()
}

fn wheel_at(b: &mut BrowserState, at: (f32, f32), ticks: f32) {
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((at.0, at.1 + CHROME_HEIGHT)),
            scroll_y: -ticks,
            ..input::WindowInput::default()
        },
    );
}

#[test]
fn wheel_scrolls_innermost_container_and_latches() {
    let mut b = scr_page("");
    let at = ptr_point(&mut b, "inner");
    wheel_at(&mut b, at, 1.0);
    assert_eq!(scr_top(&mut b, "inner"), 24.0);
    assert_eq!(scr_top(&mut b, "outer"), 0.0);
    assert_eq!(b.scroll_offset, 0.0);
    // inner's range is 200 - 60 = 140: it ends, and only then the next
    // wheel goes outward — one box per frame.
    for _ in 0..5 {
        wheel_at(&mut b, at, 1.0);
    }
    assert_eq!(scr_top(&mut b, "inner"), 140.0);
    assert_eq!(scr_top(&mut b, "outer"), 0.0);
    wheel_at(&mut b, at, 1.0);
    assert_eq!(scr_top(&mut b, "inner"), 140.0);
    assert_eq!(scr_top(&mut b, "outer"), 24.0);
    assert_eq!(b.scroll_offset, 0.0);
}

#[test]
fn wheel_does_not_scroll_overflow_hidden() {
    let mut b = scr_page("");
    let at = ptr_point(&mut b, "hid");
    wheel_at(&mut b, at, 1.0);
    assert_eq!(scr_top(&mut b, "hid"), 0.0);
    assert_eq!(b.scroll_offset, 24.0, "the page took it");
    // A script still scrolls it (CSSOM View: hidden is a scroll box).
    act_js(&mut b, "document.getElementById('hid').scrollTop = 30");
    assert_eq!(scr_top(&mut b, "hid"), 30.0);
}

#[test]
fn scroll_does_not_rebuild_style_or_layout() {
    let mut b = scr_page("");
    frame(&mut b);
    let before = b.current_view().unwrap();
    // A script's scroll, then an agent scroll move: no pointer, so
    // nothing else (`:hover`) can ask for a rebuild.
    act_js(&mut b, "document.getElementById('outer').scrollTop = 80");
    frame(&mut b);
    let outer = scr_node(&b, "outer");
    let generation = b.document_generation();
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            scroll_moves: vec![input::ScrollMove {
                frame: 0,
                target: input::ScrollMoveTarget::Box(outer),
                y: 150.0,
            }],
            scroll_moves_generation: generation,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(b.element_scroll().offset(outer), (0.0, 150.0));
    let after = b.current_view().unwrap();
    assert!(
        std::rc::Rc::ptr_eq(&before, &after),
        "the cached view (style + layout + paint) was reused"
    );
}

#[test]
fn scroll_top_is_clamped_and_fires_scroll_before_raf() {
    let mut b = scr_page(concat!(
        "<script>var log = []; var o = document.getElementById('outer');",
        "o.addEventListener('scroll', function (e) { log.push('scroll:' + e.bubbles); });",
        "document.addEventListener('scroll', function () { log.push('doc'); });</script>"
    ));
    let read = act_js(
        &mut b,
        "o.scrollTop = 9999; requestAnimationFrame(function () { log.push('raf'); }); \
             o.scrollTop",
    );
    assert_eq!(read, "180", "clamped to 280 - 100 at once");
    assert_eq!(act_js(&mut b, "log.join()"), "\"\"", "the event is async");
    frame(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"scroll:false,raf\"");
    frame(&mut b);
    assert_eq!(act_js(&mut b, "log.join()"), "\"scroll:false,raf\"", "once");
}

#[test]
fn hit_test_and_link_follow_container_scroll() {
    let mut b = scr_page("");
    // #mid sits at 240px inside a 100px box: out of view until scrolled.
    act_js(&mut b, "document.getElementById('outer').scrollTop = 180");
    frame(&mut b);
    let at = ptr_point(&mut b, "mid");
    let outer_top = act_js(
        &mut b,
        "document.getElementById('outer').getBoundingClientRect().top",
    )
    .parse::<f32>()
    .unwrap();
    assert!(at.1 > outer_top && at.1 < outer_top + 100.0, "{at:?}");
    ptr_frame(&mut b, Some(at), true, true, false);
    ptr_frame(&mut b, Some(at), false, false, false);
    assert!(act_url(&b).ends_with("#mid"), "{}", act_url(&b));
}

#[test]
fn bounding_client_rect_follows_container_scroll() {
    let mut b = scr_page("");
    let top = |b: &mut BrowserState, id: &str| -> f32 {
        act_js(
            b,
            &format!("document.getElementById('{id}').getBoundingClientRect().top"),
        )
        .parse()
        .unwrap()
    };
    let (deep, mid) = (top(&mut b, "deep"), top(&mut b, "mid"));
    act_js(&mut b, "document.getElementById('outer').scrollTop = 30");
    act_js(&mut b, "document.getElementById('inner').scrollTop = 40");
    assert_eq!(top(&mut b, "mid"), mid - 30.0, "read right after the write");
    assert_eq!(top(&mut b, "deep"), deep - 70.0, "both containers");
    frame(&mut b);
    assert_eq!(top(&mut b, "deep"), deep - 70.0);
}

#[test]
fn window_scroll_to_moves_page() {
    let mut b = scr_page(concat!(
        "<script>var pageScrolls = 0; window.addEventListener('scroll', ",
        "function () { pageScrolls++; });</script>"
    ));
    act_js(&mut b, "window.scrollTo(0, 300)");
    assert_eq!(act_js(&mut b, "window.scrollY"), "300");
    frame(&mut b);
    assert_eq!(b.scroll_offset, 300.0);
    assert_eq!(act_js(&mut b, "pageScrolls"), "1");
    act_js(&mut b, "window.scrollBy(0, -100)");
    frame(&mut b);
    assert_eq!(b.scroll_offset, 200.0);
    assert_eq!(act_js(&mut b, "window.pageYOffset"), "200");
    // (`documentElement.scrollTop` is the page too — this fragment
    // page has no `<html>`; the agent test page checks it.)
}

#[test]
fn scroll_plan_is_applied_in_one_frame() {
    let mut b = scr_page(
        "<script>var frames = 0; function tick() { frames++; requestAnimationFrame(tick); } requestAnimationFrame(tick);</script>",
    );
    let (outer, inner) = (scr_node(&b, "outer"), scr_node(&b, "inner"));
    let moves = vec![
        input::ScrollMove {
            frame: 0,
            target: input::ScrollMoveTarget::Box(inner),
            y: 100.0,
        },
        input::ScrollMove {
            frame: 0,
            target: input::ScrollMoveTarget::Box(outer),
            y: 50.0,
        },
        input::ScrollMove {
            frame: 0,
            target: input::ScrollMoveTarget::Viewport,
            y: 40.0,
        },
    ];
    // A plan for another document is dropped.
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            scroll_moves: moves.clone(),
            scroll_moves_generation: b.document_generation() + 1,
            ..input::WindowInput::default()
        },
    );
    assert_eq!(b.element_scroll().offset(inner), (0.0, 0.0));
    let frames = act_js(&mut b, "frames");
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            scroll_moves: moves,
            scroll_moves_generation: b.document_generation(),
            ..input::WindowInput::default()
        },
    );
    assert_eq!(b.element_scroll().offset(inner), (0.0, 100.0));
    assert_eq!(b.element_scroll().offset(outer), (0.0, 50.0));
    assert_eq!(b.scroll_offset, 40.0);
    let one = frames.parse::<u32>().unwrap() + 1;
    assert_eq!(act_js(&mut b, "frames"), one.to_string(), "one frame");
}

#[test]
fn scroll_state_resets_on_new_document() {
    let mut b = scr_page("");
    act_js(&mut b, "document.getElementById('outer').scrollTop = 50");
    frame(&mut b);
    assert!(!b.element_scroll().is_empty());
    let html = b.document_html.clone();
    b.install_document(html, SCR_CSS.into(), HashMap::new());
    assert!(b.element_scroll().is_empty());
    frame(&mut b);
    assert_eq!(scr_top(&mut b, "outer"), 0.0);
}

#[test]
fn scroll_offset_is_clamped_after_relayout() {
    let mut b = scr_page("");
    act_js(&mut b, "document.getElementById('outer').scrollTop = 180");
    frame(&mut b);
    assert_eq!(scr_top(&mut b, "outer"), 180.0);
    // The content shrinks to 150px: the range is 50 now.
    act_js(
        &mut b,
        "document.getElementById('mid').style.display = 'none'; \
             document.getElementById('inner').style.height = '60px'; \
             document.getElementById('pad').style.height = '90px'",
    );
    frame(&mut b);
    frame(&mut b);
    assert_eq!(scr_top(&mut b, "outer"), 50.0);
    let outer = scr_node(&b, "outer");
    assert_eq!(b.element_scroll().offset(outer), (0.0, 50.0));
    // A box that stops being a scroll container loses its offset.
    act_js(
        &mut b,
        "document.getElementById('outer').style.overflow = 'visible'",
    );
    frame(&mut b);
    frame(&mut b);
    assert_eq!(b.element_scroll().offset(outer), (0.0, 0.0));
}

#[test]
fn non_finite_scroll_top_is_ignored() {
    let mut b = scr_page("");
    act_js(
        &mut b,
        "var o = document.getElementById('outer'); o.scrollTop = 50",
    );
    for bad in ["NaN", "Infinity", "-Infinity", "'x'"] {
        act_js(&mut b, &format!("o.scrollTop = {bad}"));
        assert_eq!(scr_top(&mut b, "outer"), 50.0, "{bad}");
    }
    act_js(&mut b, "o.scrollTo({ top: NaN }); window.scrollTo(0, NaN)");
    frame(&mut b);
    assert_eq!(scr_top(&mut b, "outer"), 50.0);
    assert_eq!(b.scroll_offset, 0.0);
}

// ---- compat round 5 step 4b: `position: fixed` / `sticky` (D6) ----

/// The painted rects (window coordinates) of `color`'s solid fills in
/// a frame's display list, groups included.
fn painted_rects(commands: &[render::DisplayCommand], rgb: (u8, u8, u8)) -> Vec<layout::Rect> {
    let mut out = Vec::new();
    render::walk_commands(commands, &mut |c| {
        if let render::DisplayCommand::SolidRect(color, rect) = c
            && (color.r, color.g, color.b) == rgb
        {
            out.push(*rect);
        }
    });
    out
}

fn frame_list(b: &mut BrowserState) -> Vec<render::DisplayCommand> {
    b.display_list(800, 600, &input::WindowInput::default())
}

/// A click (press + release frames) at page point `at`, then what the
/// document's click listener logged.
fn click_log(b: &mut BrowserState, at: (f32, f32)) -> String {
    ptr_frame(b, Some(at), true, true, false);
    ptr_frame(b, Some(at), false, false, false);
    take_log(b)
}

const LOG_SCRIPT: &str = concat!(
    "<script>var log = []; function take() { var s = log.join(); log = []; return s; }",
    "document.addEventListener('click', function (e) { log.push(e.target.id); ",
    "e.preventDefault(); });</script>"
);

#[test]
fn fixed_header_stays_on_screen_after_scroll() {
    let mut b = act_page_css(
        r#"<div id="hdr"></div><div id="tail"></div>"#,
        "#hdr { position: fixed; top: 0; left: 0; width: 800px; height: 40px; \
             background: #ff0000; } #tail { height: 3000px; }",
    );
    act_js(&mut b, "window.scrollTo(0, 500)");
    frame(&mut b);
    assert_eq!(b.scroll_offset, 500.0);
    let rects = painted_rects(&frame_list(&mut b), (255, 0, 0));
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!(rects[0].y, CHROME_HEIGHT, "pinned to the page area's top");
    assert_eq!(rects[0].height, 40.0);
    // And `getBoundingClientRect` agrees (the viewport, not the page).
    let top = act_js(
        &mut b,
        "document.getElementById('hdr').getBoundingClientRect().top",
    );
    assert_eq!(top, "0");
}

#[test]
fn fixed_cover_intercepts_click_after_scroll() {
    let mut b = act_page_css(
        &format!(
            r##"<div id="pad"></div><a id="t" href="#t">Target</a><div id="tail"></div>
                   <div id="cover"></div>{LOG_SCRIPT}"##
        ),
        "#pad { height: 1000px; } #tail { height: 3000px; } \
             #cover { position: fixed; top: 300px; left: 0; width: 800px; height: 300px; }",
    );
    // #t is at page y 1000. Scrolled to 500 it sits at viewport y 500 —
    // under the cover (viewport 300–600), wherever the page is.
    act_js(&mut b, "window.scrollTo(0, 500)");
    frame(&mut b);
    assert_eq!(click_log(&mut b, (20.0, 510.0)), "cover");
    // Scrolled to 800 it is at viewport 200, above the cover.
    act_js(&mut b, "window.scrollTo(0, 800)");
    frame(&mut b);
    assert_eq!(click_log(&mut b, (20.0, 210.0)), "t");
}

#[test]
fn fixed_under_transform_scrolls_with_ancestor() {
    let mut b = act_page_css(
        r#"<div id="wrap"><div id="f"></div></div><div id="tail"></div>"#,
        "#wrap { margin-top: 100px; height: 50px; transform: translateX(0px); } \
             #f { position: fixed; top: 10px; left: 0; width: 100px; height: 20px; \
             background: #00ff00; } #tail { height: 3000px; }",
    );
    // The transformed #wrap is #f's containing block (CSS Transforms):
    // #f sits 10px into it (page y 110) and scrolls with the page.
    let rects = painted_rects(&frame_list(&mut b), (0, 255, 0));
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!(rects[0].y, CHROME_HEIGHT + 110.0);
    act_js(&mut b, "window.scrollTo(0, 50)");
    frame(&mut b);
    let rects = painted_rects(&frame_list(&mut b), (0, 255, 0));
    assert_eq!(rects[0].y, CHROME_HEIGHT + 60.0, "moved with the page");
}

#[test]
fn fixed_escapes_ancestor_overflow_clip() {
    let mut b = act_page_css(
        r#"<div id="clip"><div id="f"></div></div>
               <div id="tclip"><div id="g"></div></div><div id="tail"></div>"#,
        "#clip { overflow: hidden; width: 50px; height: 50px; position: relative; } \
             #f { position: fixed; top: 300px; left: 200px; width: 100px; height: 20px; \
             background: #0000ff; } \
             #tclip { overflow: hidden; width: 50px; height: 50px; transform: scale(1); } \
             #g { position: fixed; top: 300px; left: 400px; width: 100px; height: 20px; \
             background: #ff00ff; } #tail { height: 3000px; }",
    );
    act_js(&mut b, "window.scrollTo(0, 700)");
    frame(&mut b);
    let commands = frame_list(&mut b);
    // Viewport-fixed: out of #clip's overflow clip, at viewport y 300.
    let f = painted_rects(&commands, (0, 0, 255));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!((f[0].x, f[0].y), (200.0, CHROME_HEIGHT + 300.0));
    // Under a transformed overflow box: that box is its containing
    // block, so its clip applies — #g lies outside it and doesn't show.
    let mut visible = Vec::new();
    render::walk_commands(&commands, &mut |c| {
        if let render::DisplayCommand::ClipGroup(clip, inner) = c {
            for r in painted_rects(inner, (255, 0, 255)) {
                if layout::clip::intersect(r, *clip).is_some() {
                    visible.push(r);
                }
            }
        }
    });
    assert!(visible.is_empty(), "#g is clipped: {visible:?}");
}

#[test]
fn fixed_keeps_z_order_with_siblings() {
    let mut b = act_page_css(
        &format!(
            r#"<div id="hdr"></div><div id="low"></div><div id="high"></div>
                   <div id="tail"></div>{LOG_SCRIPT}"#
        ),
        "#hdr { position: fixed; top: 0; left: 0; width: 800px; height: 40px; z-index: 1; } \
             #low { position: relative; margin-top: 200px; width: 300px; height: 60px; } \
             #high { position: relative; z-index: 2; margin-top: -60px; margin-left: 400px; \
             width: 300px; height: 60px; } #tail { height: 3000px; }",
    );
    // Scrolled to 200, #low and #high (page 200–260) sit under the
    // header's band (viewport 0–40): the header covers #low (z auto)
    // and #high (z 2) covers the header — the painter's order, kept in
    // place (no separate top layer).
    act_js(&mut b, "window.scrollTo(0, 200)");
    frame(&mut b);
    assert_eq!(click_log(&mut b, (100.0, 20.0)), "hdr");
    assert_eq!(click_log(&mut b, (500.0, 20.0)), "high");
    assert_eq!(click_log(&mut b, (100.0, 50.0)), "low", "below the header");
}

const STICKY_CSS: &str = "#sc { height: 100px; overflow: auto; } \
        #pre { height: 30px; } #st { position: sticky; top: 0; height: 20px; \
        background: #123456; } #post { height: 300px; } \
        #sec { height: 80px; } #st2 { position: sticky; top: 0; height: 20px; \
        background: #654321; } #after { height: 400px; } #tail { height: 2000px; }";

fn sticky_page(inner: &str) -> BrowserState {
    act_page_css(
        &format!(r#"<div id="sc">{inner}</div><div id="tail"></div>{LOG_SCRIPT}"#),
        STICKY_CSS,
    )
}

fn sc_top(b: &mut BrowserState) -> f32 {
    act_js(
        b,
        "document.getElementById('sc').getBoundingClientRect().top",
    )
    .parse()
    .unwrap()
}

#[test]
fn sticky_sticks_within_scroll_container() {
    let mut b = sticky_page(r#"<div id="pre"></div><div id="st"></div><div id="post"></div>"#);
    let top = sc_top(&mut b);
    // At rest: in flow, 30px into the box.
    let rects = painted_rects(&frame_list(&mut b), (0x12, 0x34, 0x56));
    assert_eq!(rects[0].y, CHROME_HEIGHT + top + 30.0);
    act_js(&mut b, "document.getElementById('sc').scrollTop = 100");
    frame(&mut b);
    let rects = painted_rects(&frame_list(&mut b), (0x12, 0x34, 0x56));
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!(rects[0].y, CHROME_HEIGHT + top, "stuck to the box's top");
    assert_eq!(click_log(&mut b, (20.0, top + 10.0)), "st");
    let st_top = act_js(
        &mut b,
        "document.getElementById('st').getBoundingClientRect().top",
    );
    assert_eq!(st_top.parse::<f32>().unwrap(), top);
}

#[test]
fn sticky_is_clamped_to_containing_block() {
    let mut b = sticky_page(r#"<div id="sec"><div id="st2"></div></div><div id="after"></div>"#);
    let top = sc_top(&mut b);
    // Scrolled 40: the section (content 0–80) still holds the sticky.
    act_js(&mut b, "document.getElementById('sc').scrollTop = 40");
    frame(&mut b);
    let rects = painted_rects(&frame_list(&mut b), (0x65, 0x43, 0x21));
    assert_eq!(rects[0].y, CHROME_HEIGHT + top, "stuck");
    // Scrolled 150: it stops at the section's bottom (content 60–80),
    // i.e. 90px above the box's top — out of view, not a false cover.
    act_js(&mut b, "document.getElementById('sc').scrollTop = 150");
    frame(&mut b);
    let rects = painted_rects(&frame_list(&mut b), (0x65, 0x43, 0x21));
    assert_eq!(rects[0].y, CHROME_HEIGHT + top - 90.0, "clamped");
    assert_eq!(click_log(&mut b, (20.0, top + 10.0)), "after");
}

#[test]
fn page_scroll_with_fixed_does_not_rebuild_layout() {
    let mut b = act_page_css(
        r#"<div id="hdr"></div><div id="tail"></div>"#,
        "#hdr { position: fixed; top: 0; height: 40px; width: 800px; } \
             #side { position: sticky; top: 0; } #tail { height: 3000px; }",
    );
    frame(&mut b);
    let before = b.current_view().unwrap();
    act_js(&mut b, "window.scrollTo(0, 300)");
    frame(&mut b);
    let _ = frame_list(&mut b);
    assert_eq!(b.scroll_offset, 300.0);
    let after = b.current_view().unwrap();
    assert!(
        std::rc::Rc::ptr_eq(&before, &after),
        "the cached view (style + layout + paint) was reused"
    );
}
