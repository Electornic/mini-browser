// Clicks, typing and navigation inside `<iframe>`s (docs/iframe.md, stage 2).

use super::*;
use mb_agent::{WaitCondition, id_text};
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
        // Hidden as soon as it gets focus, mid-press.
        "vanishing" => html(
            "<!doctype html><html><body><button onclick=\"this.textContent='clicked'\">other</button>\
             <iframe id=f width=400 height=100 src=/in-frame/menu></iframe>\
             <div style='height:3000px'></div><script>var f = document.getElementById('f');\
             f.addEventListener('focus', function () { f.style.display = 'none'; });</script>\
             </body></html>",
        ),
        // A named frame inside a frame without a name, and one beside it.
        "tree" => html(
            "<!doctype html><html><head><title>Outer</title></head><body>\
             <a href='/in-frame/said?by=page' target=content>from the page</a>\
             <a href='/in-frame/said?by=keyword' target=_top>to the top</a>\
             <iframe width=500 height=200 srcdoc=\"<iframe name=content width=300 height=80 \
              src=/in-frame/menu></iframe>\"></iframe>\
             <iframe name=_top width=400 height=80 \
              srcdoc=\"<a href='/in-frame/said?by=sibling' target=content>from beside</a>\"></iframe>\
             </body></html>",
        ),
        // A link that breaks the frame, beside one that leaves the site.
        "breaking" => html(&format!(
            "<!doctype html><html><body><a href='/in-frame/nowhere' target=body>break it</a>\
             <iframe name=body width=600 height=300 src=/in-frame/form></iframe>\
             <iframe name=menu width=600 height=100 srcdoc=\"\
             <a href='{other_origin}/in-frame/said?by=beside'>leave</a>\"></iframe></body></html>"
        )),
        "contents" => html(
            "<!doctype html><html><body style='margin:0'>\
             <a href='/in-frame/form#low' target=body>jump</a><br>\
             <iframe name=body width=600 height=300 src=/in-frame/form></iframe></body></html>",
        ),
        // Floated frames in a box that holds nothing else, over a link whose
        // only content floats too.
        "floated" => html(
            "<!doctype html><html><body style='margin:0'><div>\
             <iframe style='float:left;border:0' width=100 height=100></iframe>\
             <iframe style='float:left;border:0' width=300 height=100 srcdoc=\"\
             <body style='margin:0'><a href='/in-frame/said?by=float'>\
             <span style='float:left;width:200px;height:40px'>floated</span></a>\"></iframe></div>\
             <p>beside</p></body></html>",
        ),
        "padded" => html(
            "<!doctype html><html><body style='margin:0'>\
             <iframe style='border:0;padding-top:60px' width=600 height=200 src=/in-frame/form></iframe>\
             </body></html>",
        ),
        "many" => {
            let frames = "<iframe width=100 height=60 src=/in-frame/menu></iframe>".repeat(24);
            html(&format!(
                "<!doctype html><html><body>{frames}</body></html>"
            ))
        }
        "two-forms" => html(
            "<!doctype html><html><body><iframe name=menu src=/in-frame/menu></iframe>\
             <form id=y action='/in-frame/said?y' method=post></form>\
             <form id=x action='/in-frame/said?x' target=menu method=post><button>only x</button></form>\
             <button onclick=\"document.getElementById('y').submit();\
             document.getElementById('x').submit()\">both</button></body></html>",
        ),
        "leaving" => html(
            "<!doctype html><html><body><iframe id=f width=400 height=100 src=/in-frame/form></iframe>\
             <script>setTimeout(function () { document.getElementById('f').remove(); }, 4000);</script>\
             </body></html>",
        ),
        "boxed" => html(
            "<!doctype html><html><body style='margin:0'><div style='height:300px;overflow:auto'>\
             <iframe style='display:block;border:0' width=500 height=2000 src=/in-frame/form></iframe>\
             </div><button style='display:block;width:700px;height:200px'>big</button>\
             <iframe scrolling=no width=400 height=100 src=/in-frame/inner></iframe></body></html>",
        ),
        "odd" => html(
            "<!doctype html><html><body><a href='/in-frame/said?by=page' target=blank>fill it</a>\
             <iframe name=blank width=400 height=100></iframe>\
             <iframe width=400 height=100 srcdoc=\"<a href='/in-frame/said?by=srcdoc'>leave</a>\"></iframe>\
             <iframe width=400 height=100 src=/in-frame/login></iframe></body></html>",
        ),
        // Links into 24 frames that hold nothing, pressed by the page.
        "flood" => {
            let frames: String = (0..24)
                .map(|n| {
                    format!(
                        "<a href='/in-frame/said?{n}' target=t{n}>{n}</a>\
                         <iframe name=t{n} width=100 height=60></iframe>"
                    )
                })
                .collect();
            html(&format!(
                "<!doctype html><html><body>{frames}<script>setTimeout(function () {{\
                 document.querySelectorAll('a').forEach(function (a) {{ a.click(); }});\
                 }}, 1000);</script></body></html>"
            ))
        }
        // A page that never stops sending its frame somewhere.
        "restless" => html(
            "<!doctype html><html><body><a href='/in-frame/said?go' target=t>go</a>\
             <iframe name=t width=400 height=100></iframe><script>setInterval(function () {\
             document.querySelector('a').click(); }, 20);</script></body></html>",
        ),
        "blinking" => html(
            "<!doctype html><html><body><p id=p>first</p>\
             <iframe id=f width=400 height=100 src=/in-frame/menu></iframe><script>\
             function show(how, word) { document.getElementById('f').style.display = how;\
             document.getElementById('p').textContent = word; }\
             setTimeout(function () { show('none', 'gone'); }, 5000);\
             setTimeout(function () { show('block', 'returned'); }, 8000);</script></body></html>",
        ),
        "login" => html(
            "<!doctype html><html><body><form action=/in-frame/said method=post>\
             <input type=password name=pw aria-label=Password><button>In</button></form></body></html>",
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
pub(super) fn id(b: &mut AgentBrowser, name: &str) -> NodeId {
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
fn a_floated_link_in_a_floated_frame_is_pressed_where_it_shows() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/floated");
    let link = id(&mut b, "floated");
    let after = b.click(link).unwrap();
    assert_eq!(
        after.url.as_deref(),
        Some(&*server.url("/in-frame/floated"))
    );
    assert_eq!(texts(&full(&mut b)), ["said by=float"]);

    b.navigate(&server.url("/in-frame/floated")).unwrap();
    person_clicks(&mut b, (200.0, 20.0));
    b.settle();
    assert_eq!(texts(&full(&mut b)), ["said by=float"]);
}

#[test]
fn a_target_finds_a_frame_inside_another() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/tree");
    for (link, by) in [
        ("from the page", "said by=page"),
        ("from beside", "said by=sibling"),
    ] {
        let link = id(&mut b, link);
        let after = b.click(link).unwrap();
        assert_eq!(after.url.as_deref(), Some(&*server.url("/in-frame/tree")));
        let seen = full(&mut b);
        assert!(texts(&seen).iter().any(|t| t.contains(by)), "{seen:?}");
    }
    // `_top` is the page, whatever a frame calls itself.
    let top = id(&mut b, "to the top");
    let after = b.click(top).unwrap();
    assert_eq!(
        after.url.as_deref(),
        Some(&*server.url("/in-frame/said?by=keyword"))
    );
}

#[test]
fn a_link_to_a_place_in_a_frame_loads_nothing() {
    for touched in [false, true] {
        let (server, mut b) = open(ApproveMode::Deny, "/in-frame/contents");
        let field = id(&mut b, "By");
        if touched {
            b.type_text(field, "kept", false, false).unwrap();
        }
        let jump = id(&mut b, "jump");
        let after = b.click(jump).unwrap();
        let url = server.url("/in-frame/form#low");
        assert_eq!(after.frames[0].url.as_deref(), Some(&*url));
        // The same document: its ids and what was typed stay.
        let seen = full(&mut b);
        let same = seen.all_elements().find(|e| e.id == field).expect("same");
        let kept = format!("{:?}", same.value).contains("kept");
        assert_eq!(kept, touched);
        let loads = server.paths();
        let loads = loads.iter().filter(|p| p.contains("/in-frame/form"));
        assert_eq!(loads.count(), 1);
    }
}

/// The frame's own document goes there, the page around it stays.
#[test]
fn a_link_in_a_frame_scrolls_the_frame_to_its_place() {
    for link in ["jump", "low"] {
        let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/contents");
        let link = id(&mut b, link);
        b.click(link).unwrap();
        let outer = b.state().scroll_offset;
        let frames: Vec<_> = b.state().frames().collect();
        let frame = frames[0].page.unwrap();
        // (As far down as it goes: the place is the last line.)
        assert!(frame.scroll_offset > 1000.0, "{}", frame.scroll_offset);
        assert_eq!(outer, 0.0);
    }
}

/// The frame is painted before the page hears what its link asked for.
#[test]
fn a_frame_sent_to_a_place_is_painted_again() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/contents");
    let at = |pressed: bool, held: bool| WindowInput {
        mouse_position: Some((10.0, CHROME_HEIGHT + 8.0)),
        left_mouse_pressed: pressed,
        left_mouse_held: held,
        ..WindowInput::default()
    };
    b.human_frame(&at(false, false));
    b.human_frame(&at(true, true));
    b.human_frame(&at(false, false));
    let url = b.state_mut().frames().next().unwrap().page.unwrap();
    let url = url.current_url.as_ref().unwrap().to_string();
    assert!(url.ends_with("#low"), "{url}");
    assert_eq!(
        b.state_mut().next_frame_delay(0),
        Some(std::time::Duration::ZERO)
    );
    b.human_frame(&at(false, false));
    assert_ne!(
        b.state_mut().next_frame_delay(0),
        Some(std::time::Duration::ZERO)
    );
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
fn an_error_in_a_frame_or_before_the_page_opens_no_other_site() {
    // The frame shows an error: the page around it is still on its site.
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/breaking");
    let link = id(&mut b, "break it");
    b.click(link).unwrap();
    assert!(matches!(
        full(&mut b).frames[0].status,
        FrameStatus::Failed | FrameStatus::Refused(_)
    ));
    let link = id(&mut b, "leave");
    assert_eq!(b.click(link).unwrap_err().code(), "approval_denied");
    // The page shows one: back on it, a frame's link still leaves the site.
    b.navigate(&server.url("/in-frame/nowhere")).unwrap();
    let other = server.base.replace("127.0.0.1", "localhost");
    let away = b.navigate(&format!("{other}/in-frame/said?by=url"));
    assert_eq!(away.unwrap_err().code(), "approval_denied");
    b.back().unwrap();
    let link = id(&mut b, "leave");
    assert_eq!(b.click(link).unwrap_err().code(), "approval_denied");
    let out = |p: &String| p.contains("by=beside") || p.contains("by=url");
    assert!(!server.paths().iter().any(out));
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

/// A person's mouse and keys at `point` (page area).
fn person(b: &mut AgentBrowser, point: (f32, f32), input: WindowInput) {
    b.human_frame(&WindowInput {
        mouse_position: Some((point.0, point.1 + CHROME_HEIGHT)),
        ..input
    });
}

fn person_clicks(b: &mut AgentBrowser, point: (f32, f32)) {
    person(b, point, WindowInput::default());
    let press = WindowInput {
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..Default::default()
    };
    person(b, point, press);
    person(b, point, WindowInput::default());
}

#[test]
fn a_frame_that_hides_lets_go_of_the_pointer_and_the_keys() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/vanishing");
    let inner = id(&mut b, "for the body");
    let _ = b.click(inner);
    assert!(full(&mut b).frames.is_empty());
    let other = id(&mut b, "other");
    b.click(other).unwrap();
    id(&mut b, "clicked");
    let down = b.press("PageDown").unwrap();
    assert!(down.scroll_y > 0.0);
}

#[test]
fn a_frame_has_no_address_bar_to_reach() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/padded");
    let other = server.base.replace("127.0.0.1", "localhost");
    // Where the frame's own window would have its buttons and address bar.
    for x in [20.0, 60.0, 110.0, 250.0] {
        person_clicks(&mut b, (x, 34.0));
        let typed = WindowInput {
            typed: format!("{other}/in-frame/said?by=bar"),
            enter_pressed: true,
            ..Default::default()
        };
        person(&mut b, (x, 34.0), typed);
        b.settle();
    }
    assert_eq!(server.paths().len(), 2, "{:?}", server.paths());
    assert!(id_text(id(&mut b, "self")).starts_with("f1e"));
}

#[test]
fn a_page_past_the_limit_keeps_its_frames_working() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/many");
    for _ in 0..700 {
        person(&mut b, (790.0, 590.0), WindowInput::default());
    }
    let link = id(&mut b, "for the body");
    let after = b.click(link).unwrap();
    // (No frame is called "body" here: the page.)
    assert!(after.url.unwrap().ends_with("said?by=menu"));
}

/// Codex (#70): a link into a frame counts like the frame's own `src`.
#[test]
fn links_into_frames_keep_to_the_limits() {
    let never = || WaitCondition::Text("never".into());
    let second = std::time::Duration::from_secs(1);
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/flood");
    let _ = b.wait_for(never(), second * 3);
    let loads = server.paths().len() - 1;
    assert_eq!(loads, 20, "20 frames at once");

    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/restless");
    let _ = b.wait_for(never(), second * 6);
    assert_eq!(server.paths().len() - 1, 64);
    // Its document stays, and whoever presses the link gets it loaded.
    assert_eq!(texts(&full(&mut b)), ["said go"]);
    let go = id(&mut b, "go");
    b.click(go).unwrap();
    assert!(server.paths().len() - 1 > 64);
}

/// Codex (#68): words on a control in a frame count, as on the page's.
#[test]
fn waiting_for_text_sees_a_frames_controls() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/page");
    let mut there = |words: &str| {
        let wait = std::time::Duration::from_secs(1);
        b.wait_for(WaitCondition::Text(words.into()), wait).is_ok()
    };
    assert!(there("Post it") && there("far down"));
    assert!(!there("typed so far"));
    let by = id(&mut b, "By");
    b.type_text(by, "typed so far", true, false).unwrap();
    let wait = std::time::Duration::from_secs(1);
    b.wait_for(WaitCondition::Text("typed so far".into()), wait)
        .unwrap();
}

/// Codex (#70): a hidden frame keeps its document; nothing in it shows.
#[test]
fn waiting_for_an_element_waits_for_its_frame_to_show() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/blinking");
    let link = id(&mut b, "for the body");
    let wait = std::time::Duration::from_secs(10);
    b.wait_for(WaitCondition::Text("gone".into()), wait)
        .unwrap();
    let seen = b.wait_for(WaitCondition::Element(link), wait).unwrap();
    assert!(
        seen.text.iter().any(|t| t == "returned"),
        "{}",
        seen.to_text()
    );
}

#[test]
fn an_approval_is_for_the_document_it_was_asked_for() {
    // A refusal right after doesn't redirect what is held.
    let (server, mut b) = open(ApproveMode::Ask, "/in-frame/two-forms");
    let only = id(&mut b, "only x");
    b.click(only).unwrap_err();
    let _ = b.resolve_approval(false);
    let both = id(&mut b, "both");
    b.click(both).unwrap_err();
    let after = b.resolve_approval(true).unwrap();
    assert_eq!(after.url.as_deref(), Some(&*server.url("/in-frame/said?y")));
    // Its frame went away meanwhile: not sent, and not reported as done.
    let (server, mut b) = open(ApproveMode::Ask, "/in-frame/leaving");
    let post = id(&mut b, "Post it");
    b.click(post).unwrap_err();
    for _ in 0..200 {
        b.settle();
    }
    let gone = b.resolve_approval(true).unwrap_err();
    assert!(matches!(gone, AgentError::ApprovalDenied { .. }), "{gone}");
    assert!(!server.paths().iter().any(|p| p.starts_with("POST")));
}

#[test]
fn a_scroll_box_around_a_tall_frame_scrolls_to_the_element() {
    let (_server, mut b) = open(ApproveMode::Deny, "/in-frame/boxed");
    // Below the fold of a frame that can't scroll: nobody can reach it.
    let hidden = id(&mut b, "innermost");
    let refused = b.click(hidden).unwrap_err();
    let AgentError::NotInteractable { reason, .. } = &refused else {
        panic!("{refused}");
    };
    assert!(
        matches!(reason, mb_agent::NotInteractableReason::Clipped(_)),
        "{refused}"
    );
    let low = id(&mut b, "far down");
    b.click(low).unwrap();
    assert!(texts(&full(&mut b))[0].contains("said by=low"));
}

#[test]
fn empty_srcdoc_and_login_frames() {
    let (server, mut b) = open(ApproveMode::Deny, "/in-frame/odd");
    assert_eq!(full(&mut b).frames.len(), 2, "an empty frame isn't listed");
    let fill = id(&mut b, "fill it");
    b.click(fill).unwrap();
    let leave = id(&mut b, "leave");
    b.click(leave).unwrap();
    let seen = full(&mut b);
    assert_eq!(texts(&seen)[..2], ["said by=page", "said by=srcdoc"]);
    let trusted = seen.to_blocks().0;
    assert!(
        trusted.contains(&server.url("/in-frame/said?by=srcdoc")),
        "{trusted}"
    );
    assert!(!trusted.contains("about:srcdoc"));
    // A person signs in inside the last one.
    let password = id(&mut b, "Password");
    let boxes = b.element_boxes();
    let at = boxes.iter().find(|e| e.id == password).unwrap().rect;
    let point = (at.x + 5.0, at.y + 5.0);
    b.begin_handoff(password);
    person_clicks(&mut b, point);
    let typed = WindowInput {
        typed: "secret".into(),
        enter_pressed: true,
        ..Default::default()
    };
    person(&mut b, point, typed);
    let done = b.finish_handoff();
    assert!(
        done.notes.iter().any(|n| n.contains("submitted the form")),
        "{:?}",
        done.notes
    );
}
