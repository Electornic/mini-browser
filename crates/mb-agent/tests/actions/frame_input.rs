// Clicks, typing and navigation inside `<iframe>`s (docs/iframe.md, stage 2).

use super::*;
use mb_agent::id_text;
use mb_page::chrome::CHROME_HEIGHT;
use mb_page::input::WindowInput;
use mb_page::state::FrameStatus;

/// `/in-frame/…` pages. `path` keeps its query.
pub(super) fn route(
    method: &str,
    path: &str,
    body: &str,
    other_origin: &str,
) -> (&'static str, String, String) {
    let html = |body: &str| ("200 OK", String::new(), body.to_string());
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    match route.trim_start_matches("/in-frame/") {
        // Two frames; the second is taller than the window.
        "page" => html(
            "<!doctype html><html><head><title>Outer</title></head><body style='margin:0'>\
             <a href='/in-frame/said?by=page' target=menu>open in the menu</a><br>\
             <input id=first name=first>\
             <iframe name=menu width=400 height=100 src=/in-frame/menu></iframe>\
             <iframe name=body width=600 height=2000 src=/in-frame/form></iframe>\
             <input id=last name=last></body></html>",
        ),
        "menu" => html(
            "<!doctype html><html><body><a href='/in-frame/said?by=menu' target=body>for the body</a>\
             </body></html>",
        ),
        "form" => html(&format!(
            "<!doctype html><html><head><title>Form</title></head><body style='margin:0'>\
             <form action=/in-frame/said><input name=by aria-label=By><button>Send</button></form>\
             <form action=/in-frame/said method=post><button name=by value=post>Post it</button></form>\
             <label for=box>Agree</label><input id=box type=checkbox>\
             <p><a href='/in-frame/said?by=self'>self</a> <a target=_top href='/in-frame/said?by=top'>top</a>\
             <a href='{other_origin}/in-frame/said?by=elsewhere'>elsewhere</a>\
             <a href='/in-frame/away'>away</a> <a href='#low'>low</a></p>\
             <div style='height:1500px'></div><a id=low href='/in-frame/said?by=low'>far down</a>\
             </body></html>"
        )),
        "away" => (
            "302 Found",
            format!("Location: {other_origin}/in-frame/said?by=away\r\n"),
            String::new(),
        ),
        "said" => {
            let by = if method == "POST" { body } else { query };
            html(&format!(
                "<!doctype html><html><head><title>Said</title></head><body><p>said {by}</p></body></html>"
            ))
        }
        // The frame scrolls, inside a box that scrolls, under a cover.
        "deep" => html(
            "<!doctype html><html><body style='margin:0'><div style='height:900px'></div>\
             <div style='height:200px;overflow:auto'><div style='height:500px'></div>\
             <iframe width=300 height=120 src=/in-frame/long></iframe></div>\
             <div style='height:900px'></div>\
             <div style='position:relative;width:300px;height:120px'>\
             <iframe width=300 height=120 src=/in-frame/menu></iframe>\
             <button style='position:absolute;left:0;top:0;width:300px;height:120px'>cover</button>\
             </div></body></html>",
        ),
        "long" => html(
            "<!doctype html><html><body style='margin:0'><div style='height:800px'></div>\
             <iframe style='display:block;border:0' width=200 height=80 src=/in-frame/inner></iframe>\
             <div style='height:300px'></div></body></html>",
        ),
        "inner" => html(
            "<!doctype html><html><body style='margin:0'><div style='height:400px'></div>\
             <a href='/in-frame/said?by=inner'>innermost</a></body></html>",
        ),
        _ => ("404 Not Found", String::new(), String::new()),
    }
}

fn full(b: &mut AgentBrowser) -> Observation {
    b.observe(&ObserveOptions {
        scope: mb_agent::Scope::Full,
        ..ObserveOptions::default()
    })
}

/// The id of the element called `name`, wherever it is.
fn id(b: &mut AgentBrowser, name: &str) -> NodeId {
    let seen = full(b);
    let found = seen.all_elements().find(|e| e.name == name);
    found
        .unwrap_or_else(|| panic!("no {name:?} in {}", seen.to_text()))
        .id
}

/// Every frame's text, in order.
fn texts(seen: &Observation) -> Vec<String> {
    let said = |f: &mb_agent::FrameObservation| f.text.join(" ");
    seen.frames.iter().map(said).collect()
}

fn open(approve: ApproveMode, page: &str) -> (Server, AgentBrowser) {
    let server = Server::start();
    let mut b = browser(approve);
    b.navigate(&server.url(page)).unwrap();
    (server, b)
}

#[test]
fn a_link_in_a_frame_opens_in_the_frame() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let link = id(&mut b, "self");
    assert!(id_text(link).starts_with('f'), "{}", id_text(link));
    assert_eq!(mb_agent::parse_id(&id_text(link)), Some(link));
    let after = b.click(link).unwrap();
    assert_eq!(after.url.as_deref(), Some(&*server.url("/in-frame/page")));
    assert!(!after.changed.as_ref().unwrap().new_document);
    let seen = full(&mut b);
    assert!(texts(&seen)[1].contains("said by=self"), "{seen:?}");
    assert_eq!(seen.frames[1].status, FrameStatus::Loaded);
    // Its document is another one now: the old ids are gone with it.
    let stale = b.click(link).unwrap_err();
    assert!(matches!(stale, AgentError::StaleElement { .. }), "{stale}");
}

#[test]
fn a_form_in_a_frame_is_filled_and_sent() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let field = id(&mut b, "By");
    let typed = b.type_text(field, "me", false, false).unwrap();
    let changed = typed.changed.unwrap();
    assert_eq!(changed.values_changed.len(), 1);
    assert_eq!(changed.values_changed[0].id, field);
    let sent = b.type_text(field, "you", true, true).unwrap();
    assert!(texts(&sent)[1].contains("said by=you"), "{sent:?}");
}

#[test]
fn a_label_and_a_checkbox_in_a_frame() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let agree = id(&mut b, "Agree");
    let after = b.click(agree).unwrap();
    assert_eq!(
        after.changed.unwrap().values_changed[0].checked_after,
        Some(true)
    );
}

#[test]
fn a_frames_post_goes_through_the_gate() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let post = id(&mut b, "Post it");
    let refused = b.click(post).unwrap_err();
    assert!(
        matches!(refused, AgentError::ApprovalDenied { .. }),
        "{refused}"
    );
    assert!(!server.paths().iter().any(|p| p.starts_with("POST")));

    let (server, mut b) = open(ApproveMode::Ask, "/in-frame/page");
    let post = id(&mut b, "Post it");
    let held = b.click(post).unwrap_err();
    assert!(matches!(held, AgentError::ApprovalPending { .. }), "{held}");
    assert!(!server.paths().iter().any(|p| p.starts_with("POST")));
    let sent = b.resolve_approval(true).unwrap();
    assert_eq!(sent.url.as_deref(), Some(&*server.url("/in-frame/page")));
    assert!(texts(&full(&mut b))[1].contains("said by=post"));
}

#[test]
fn a_target_names_the_document() {
    // A frame's link for the page.
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let top = id(&mut b, "top");
    let after = b.click(top).unwrap();
    assert_eq!(
        after.url.as_deref(),
        Some(&*server.url("/in-frame/said?by=top"))
    );
    b.back().unwrap();
    // The page's link for a frame, then that frame's sibling's.
    let menu = id(&mut b, "for the body");
    let after = b.click(menu).unwrap();
    assert!(texts(&after)[1].contains("said by=menu"), "{after:?}");
    let page = id(&mut b, "open in the menu");
    b.click(page).unwrap();
    let seen = full(&mut b);
    assert!(texts(&seen)[0].contains("said by=page"), "{seen:?}");
    assert!(texts(&seen)[1].contains("said by=menu"));
    assert_eq!(seen.title.as_deref(), Some("Outer"));
}

#[test]
fn another_site_never_loads_into_the_frame() {
    // Its link opens in the page, which asks first.
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let link = id(&mut b, "elsewhere");
    let refused = b.click(link).unwrap_err();
    assert!(
        matches!(refused, AgentError::ApprovalDenied { .. }),
        "{refused}"
    );
    assert!(!server.paths().iter().any(|p| p.contains("elsewhere")));
    // A redirect there stops before the request.
    let away = id(&mut b, "away");
    b.click(away).unwrap();
    assert!(!server.paths().iter().any(|p| p.contains("by=away")));
    assert!(matches!(
        full(&mut b).frames[1].status,
        FrameStatus::Refused(_)
    ));

    let (server, mut b) = open(ApproveMode::Auto, "/in-frame/page");
    let link = id(&mut b, "elsewhere");
    let after = b.click(link).unwrap();
    let other = server.base.replace("127.0.0.1", "localhost");
    let there = format!("{other}/in-frame/said?by=elsewhere");
    assert_eq!(after.url.as_deref(), Some(&*there));
}

#[test]
fn a_click_scrolls_everything_around_it() {
    // Far down a frame taller than the window: the page scrolls.
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let low = id(&mut b, "far down");
    b.click(low).unwrap();
    assert!(b.state().scroll_offset > 0.0);
    assert!(texts(&full(&mut b))[1].contains("said by=low"));
    // A frame in a frame in a scroll box: all three scroll.
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/deep");
    let inner = id(&mut b, "innermost");
    b.hover(inner).unwrap();
    let seen = full(&mut b);
    assert!(seen.scroll_y > 0.0);
    assert!(seen.frames[0].scroll_y > 0.0 && seen.frames[1].scroll_y > 0.0);
    b.click(inner).unwrap();
    assert!(texts(&full(&mut b))[1].contains("said by=inner"));
}

#[test]
fn a_cover_over_a_frame_takes_the_click() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/deep");
    let link = id(&mut b, "for the body");
    let refused = b.click(link).unwrap_err();
    assert!(
        refused.to_string().contains("covered") || refused.to_string().contains("on top"),
        "{refused}"
    );
    let AgentError::NotInteractable { reason, .. } = &refused else {
        panic!("{refused}");
    };
    let cover = id(&mut b, "cover");
    let mb_agent::NotInteractableReason::Intercepted(by) = reason else {
        panic!("{reason:?}");
    };
    assert_eq!(by.id, Some(cover));
}

#[test]
fn tab_walks_through_the_frames() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let mut order = Vec::new();
    for _ in 0..14 {
        b.press("Tab").unwrap();
        let mut scope = b.state();
        let mut at = scope.focused_element();
        while let Some(page) = at.and_then(|node| scope.frame_page(node)) {
            scope = page;
            at = scope.focused_element();
        }
        let document = scope.parsed_document.borrow();
        let element = document.element_data(at.expect("focus")).unwrap();
        let of = |name: &str| element.attributes.get(name).cloned();
        order.push(
            of("name")
                .or(of("href"))
                .or(of("id"))
                .unwrap_or(element.tag_name.clone()),
        );
    }
    let short: Vec<&str> = order
        .iter()
        .map(|s| s.rsplit("said?by=").next().unwrap())
        .collect();
    let last = short.iter().position(|s| *s == "last").expect("out again");
    assert_eq!(&short[..6], ["page", "first", "menu", "by", "button", "by"]);
    assert_eq!(&short[last - 1..=last], ["low", "last"]);
}

#[test]
fn a_person_clicks_and_types_in_a_frame() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let field = id(&mut b, "By");
    let at = b
        .element_boxes()
        .into_iter()
        .find(|e| e.id == field)
        .unwrap();
    let point = Some((at.rect.x + 5.0, at.rect.y + 5.0 + CHROME_HEIGHT));
    let frame = |b: &mut AgentBrowser, input: WindowInput| {
        b.human_frame(&WindowInput {
            mouse_position: point,
            ..input
        });
    };
    frame(&mut b, WindowInput::default());
    frame(
        &mut b,
        WindowInput {
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..Default::default()
        },
    );
    frame(&mut b, WindowInput::default());
    frame(
        &mut b,
        WindowInput {
            typed: "hi".into(),
            ..Default::default()
        },
    );
    let seen = full(&mut b);
    let value = seen.all_elements().find(|e| e.id == field).unwrap();
    assert_eq!(value.value, Some(mb_agent::ElementValue::Text("hi".into())));
    // The input method's window goes next to it.
    let ime = b.state().ime_request();
    let cursor = ime.cursor.expect("a caret");
    assert!(ime.allowed);
    assert!(cursor.x > at.rect.x && cursor.x < at.rect.x + at.rect.width);
    assert!(cursor.y >= at.rect.y + CHROME_HEIGHT - 1.0);
}
