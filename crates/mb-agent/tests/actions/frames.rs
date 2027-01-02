// `<iframe>` documents (docs/iframe.md): loaded, painted, scrolled and read.
// Clicks and typing inside: `frame_input.rs`.

use super::*;
use mb_agent::{Scope, WaitCondition};
use mb_page::render::{DisplayCommand, walk_commands};
use mb_page::state::{FrameRefusal, FrameStatus};

/// `/frames/…` pages. The blog is Naver Blog's shape: a page that is one
/// full-size frame, the post inside it.
pub(super) fn route(path: &str, other_origin: &str) -> (&'static str, String, String) {
    let html = |body: &str| ("200 OK", String::new(), body.to_string());
    let with = |headers: &str| ("200 OK", headers.to_string(), "<p>framed words</p>".into());
    match path.trim_start_matches("/frames/") {
        "blog" => html(
            "<html><head><title>Blog</title><style>html,body{height:100%;margin:0}\
             #mainFrame{width:100%;height:100%;border:0}</style></head>\
             <body><iframe id=mainFrame name=mainFrame scrolling=auto src='/frames/post?no=1&u=http://x.test/'>\
             your browser has no frames</iframe></body></html>",
        ),
        "post" => {
            let paragraphs: String = (1..=60)
                .map(|n| format!("<p class=line>Paragraph {n} of the post</p>"))
                .collect();
            html(&format!(
                "<!doctype html><html><head><title>My post</title><base target=_top>\
                 <link rel=stylesheet href=/frames/post.css>\
                 <script src=/frames/never.js></script></head><body><h1>Hello from the frame</h1>\
                 <a href=/frames/other-post>Next post</a><button>Like</button>\
                 <img src=/frames/dot.png>{paragraphs}<p>The end</p>\
                 <script>document.body.innerHTML = 'SCRIPT RAN'; parent.document.title = 'OWNED';</script>\
                 </body></html>"
            ))
        }
        "post.css" => (
            "200 OK",
            "Content-Type: text/css\r\n".into(),
            "body{margin:0;background:#00ff00} .line{height:40px;margin:0}".into(),
        ),
        "many" => {
            let srcs = [
                "/frames/plain".to_string(),
                format!("{other_origin}/frames/plain?elsewhere"),
                "/frames/bounce".into(),
                "/frames/deny".into(),
                "/frames/csp-none".into(),
                "/frames/csp-self".into(),
                "/frames/missing".into(),
                "about:blank".into(),
                "javascript:document.write('js')".into(),
                "data:text/html,<p>data words</p>".into(),
            ];
            let frames: String = srcs
                .iter()
                .map(|src| format!("<iframe width=200 height=60 src=\"{src}\"></iframe><br>"))
                .collect();
            html(&format!(
                "<html><body><p>Page words</p>{frames}</body></html>"
            ))
        }
        "unpainted" => html(
            "<html><body><p>Page</p>\
             <iframe width=1 height=1 src=/frames/plain?pixel></iframe>\
             <iframe style='display:none' src=/frames/plain?none></iframe>\
             <iframe style='visibility:hidden' src=/frames/plain?hidden></iframe>\
             <iframe style='opacity:0' src=/frames/plain?clear></iframe>\
             <div style='width:1px;height:1px;overflow:hidden'>\
             <iframe width=300 height=100 src=/frames/plain?clipped></iframe></div>\
             <iframe style='transform:scale(0)' src=/frames/plain?scaled></iframe>\
             <iframe style='position:absolute;left:-9999px' src=/frames/plain?left></iframe>\
             </body></html>",
        ),
        "moved" => html(
            "<html><body style='margin:0;height:4000px'>\
             <iframe style='position:absolute;top:3000px;transform:translateY(-3000px)' \
             src=/frames/plain?up></iframe>\
             <iframe style='position:absolute;top:0;transform:translateY(3000px)' \
             src=/frames/plain?down></iframe></body></html>",
        ),
        "small" | "big" => {
            // Scaled about its centre, then put back at the top.
            let transform = if path.ends_with("small") {
                "translateY(-750px) scale(0.25)"
            } else {
                "translateY(1000px) scale(2)"
            };
            html(&format!(
                "<html><body style='margin:0'><iframe width=300 height=2000 \
                 style='border:0;transform:{transform}' src=/frames/post></iframe></body></html>"
            ))
        }
        // Made last to first; the middle one stands in a shadow tree.
        "reordered" => html(
            "<html><body><div id=host></div><script>\
             function add(n) { var f = document.createElement('iframe');\
             f.setAttribute('srcdoc', '<p>frame ' + n + '</p>'); return f; }\
             var third = add(3), second = add(2), first = add(1);\
             var host = document.getElementById('host');\
             host.attachShadow({ mode: 'open' }).appendChild(second);\
             document.body.appendChild(third); document.body.insertBefore(first, host);\
             </script></body></html>",
        ),
        "srcdoc" => html(
            "<html><body><iframe srcdoc=\"<p>first words</p><p>second words</p>\
             <a href='/frames/plain'>inner link</a>\" src=/frames/plain?not-this></iframe></body></html>",
        ),
        "russian-doll" => html(
            "<html><body><p>doll</p><iframe width=400 height=300 src=/frames/russian-doll></iframe></body></html>",
        ),
        "nested" => html(
            "<html><body><iframe width=500 height=400 src=/frames/nested-2></iframe></body></html>",
        ),
        "nested-2" => html(
            "<html><body><p>level one</p><iframe width=300 height=200 src=/frames/plain></iframe></body></html>",
        ),
        "dynamic" => html(
            "<html><body><p>host</p><script>\
             var f = document.createElement('iframe'); f.src = '/frames/plain'; f.id = 'f';\
             document.body.appendChild(f);\
             setTimeout(function () { f.src = '/frames/nested-2'; }, 2000);\
             setTimeout(function () { f.remove(); }, 4000);</script></body></html>",
        ),
        "push" => html(
            "<html><body><iframe src=plain></iframe><script>setTimeout(function () {\
             history.pushState({}, '', '/other/dir/x'); }, 2000);</script></body></html>",
        ),
        "tabs" => html(
            "<html><body><div id=tab><iframe src=/frames/plain></iframe></div><script>\
             setTimeout(function () { document.getElementById('tab').style.visibility = 'hidden'; },\
             2000);</script></body></html>",
        ),
        "srcdoc-self" => html(
            "<html><body><iframe width=400 height=300 srcdoc=\"<p>in</p>\
             <iframe src='/frames/srcdoc-self'></iframe>\"></iframe></body></html>",
        ),
        "pictures" => html(
            "<html><body style='margin:0'><p>page</p>\
             <iframe id=f style='border:0;width:300px;height:300px;display:none' src=/frames/picture-post>\
             </iframe></body></html>",
        ),
        // Whole URLs: a runtime that doesn't know its page yet can still
        // ask for those.
        "picture-post" => html(&format!(
            "<!doctype html><html><body style='margin:0'>\
             <img srcset='{other_origin}/frames/slow.svg?s 300w, {other_origin}/frames/slow.svg?b 1200w'>\
             <img src='{other_origin}/frames/slow.svg?one'><img src='{other_origin}/frames/gone.png'>\
             </body></html>"
        )),
        "slow.svg" => {
            std::thread::sleep(std::time::Duration::from_millis(800));
            (
                "200 OK",
                "Content-Type: image/svg+xml\r\n".into(),
                "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>\
                 <rect width='20' height='20' fill='red'/></svg>"
                    .into(),
            )
        }
        "fraction" => html(
            "<html><body style='margin:0;height:3000px'><iframe style='display:block;border:0;\
             width:300px;height:150.6px' srcdoc=\"<!doctype html><style>html,body{margin:0;\
             height:100%}</style>x\"></iframe></body></html>",
        ),
        "bom" => html("<html><body><iframe src=/frames/bom-post></iframe></body></html>"),
        "bom-post" => html(
            "\u{feff}<!doctype html><html><head><title>Marked</title>\
             <style>head ~ body p { margin-left: 77px }</style></head>\
             <body style='margin:0'><p>marked words</p></body></html>",
        ),
        "srcdoc-property" => html(
            "<html><body><script>var f = document.createElement('iframe');\
             document.title = JSON.stringify([f.srcdoc, 'srcdoc' in HTMLIFrameElement.prototype]);\
             f.srcdoc = '<p>set by a script</p>'; document.body.appendChild(f);\
             document.title += f.getAttribute('srcdoc') === f.srcdoc;</script></body></html>",
        ),
        "hang" => {
            std::thread::sleep(std::time::Duration::from_secs(6));
            with("")
        }
        "hold" => html("<html><body><iframe src=/frames/hang></iframe></body></html>"),
        "holds" => html(
            "<html><body><iframe src=/frames/hold?1></iframe><iframe src=/frames/hold?2></iframe>\
             <iframe id=f src=/frames/hang?0></iframe>\
             <div onmousedown=\"document.getElementById('f').src = '/frames/hang?1'\">press</div>\
             </body></html>",
        ),
        "plain" => with(""),
        "deny" => with("X-Frame-Options: DENY\r\n"),
        "csp-none" => with("Content-Security-Policy: frame-ancestors 'none'\r\n"),
        "csp-self" => with("Content-Security-Policy: frame-ancestors 'self'\r\n"),
        "bounce" => (
            "302 Found",
            format!("Location: {other_origin}/frames/plain?bounced\r\n"),
            String::new(),
        ),
        _ => ("404 Not Found", String::new(), "<p>no such page</p>".into()),
    }
}

fn full() -> ObserveOptions {
    ObserveOptions {
        scope: Scope::Full,
        max_text_chars: 100_000,
        ..ObserveOptions::default()
    }
}

/// A frame's elements: name, and where a link goes.
fn names(frame: &mb_agent::FrameObservation) -> Vec<String> {
    let line = |e: &mb_agent::ElementObservation| match &e.href {
        Some(href) => format!("{} → {href}", e.name),
        None => e.name.clone(),
    };
    frame.elements.iter().map(line).collect()
}

/// The texts painted at window size 800×600, with where.
fn painted(b: &mut AgentBrowser) -> Vec<(String, f32, f32)> {
    let commands = b.state_mut().display_list(
        800,
        600 + mb_page::chrome::CHROME_HEIGHT as usize,
        &mb_page::input::WindowInput::default(),
    );
    let mut out = Vec::new();
    walk_commands(&commands, &mut |c| {
        if let DisplayCommand::Text(t) = c {
            out.push((t.text.clone(), t.x, t.y));
        }
    });
    out
}

#[test]
fn a_blog_whose_body_is_a_frame_can_be_read_and_scrolled() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Deny);
    let page = b.navigate(&server.url("/frames/blog")).unwrap();
    assert_eq!(page.settled, Some(true));
    assert_eq!(
        page.title.as_deref(),
        Some("Blog"),
        "the frame's scripts don't run"
    );
    assert_eq!(page.frames.len(), 1);
    let frame = &page.frames[0];
    assert_eq!(frame.title.as_deref(), Some("My post"));
    assert_eq!(frame.viewport, (800.0, 600.0));
    assert!(frame.document_height > 2400.0, "{}", frame.document_height);
    assert!(frame.text.iter().any(|t| t == "Hello from the frame"));
    // On screen (± the usual slack), not the whole post.
    assert!(frame.text.iter().any(|t| t == "Paragraph 5 of the post"));
    assert!(!frame.text.iter().any(|t| t == "Paragraph 50 of the post"));
    assert_eq!(names(frame), ["Next post → /frames/other-post", "Like"]);

    // Its own trusted line and its own untrusted block.
    let id = frame.id;
    let (trusted, untrusted) = page.to_blocks();
    let line = format!(
        "frame e{}: {}/frames/post?no=1&u=http://x.test/   scroll_y: 0",
        id.raw(),
        server.base
    );
    assert!(trusted.contains(&line), "{trusted}");
    assert!(!trusted.contains("Hello"), "{trusted}");
    let header = format!(
        "# frame e{} content (untrusted, origin={})",
        id.raw(),
        server.base
    );
    let (before, after) = untrusted.split_once(&header).expect(&untrusted);
    assert!(!before.contains("Hello from the frame"));
    assert!(after.contains("\"Hello from the frame\""));
    assert!(!untrusted.contains("SCRIPT RAN"));
    assert!(!untrusted.contains("your browser has no frames"));

    // What it named was fetched, its scripts weren't.
    let paths = server.paths();
    assert!(
        paths.iter().any(|p| p == "GET /frames/post.css"),
        "{paths:?}"
    );
    assert!(
        paths.iter().any(|p| p == "GET /frames/dot.png"),
        "{paths:?}"
    );
    assert!(!paths.iter().any(|p| p.contains("never.js")), "{paths:?}");

    // Painted where the box is, with its own sheet.
    let shot = b.screenshot();
    assert_eq!(shot.pixels[300 * shot.width + 790], 0x0000_ff00);
    let hello = |b: &mut AgentBrowser| {
        painted(b)
            .into_iter()
            .find(|(t, ..)| t == "Hello from the frame")
    };
    let (_, _, y) = hello(&mut b).expect("painted");

    // `scroll` with the frame's id scrolls its document, not the page.
    let after = b.scroll_in(1000.0, Some(id)).unwrap();
    assert_eq!(after.scroll_y, 0.0);
    assert_eq!(after.frames[0].scroll_y, 1000.0);
    assert!(
        after.frames[0]
            .text
            .iter()
            .any(|t| t == "Paragraph 30 of the post")
    );
    assert!(
        !after.frames[0]
            .text
            .iter()
            .any(|t| t == "Hello from the frame")
    );
    assert_eq!(hello(&mut b).map(|(_, _, y)| y), Some(y - 1000.0));
    // Clamped at its end.
    let end = b.scroll_in(1.0e9, Some(id)).unwrap();
    assert_eq!(
        end.frames[0].scroll_y,
        end.frames[0].document_height - 600.0
    );
    assert!(end.frames[0].text.iter().any(|t| t == "The end"));

    // The whole page: the whole post.
    let whole = b.observe(&full());
    assert!(
        whole.frames[0]
            .text
            .iter()
            .any(|t| t == "Paragraph 50 of the post")
    );
}

#[test]
fn a_person_wheels_over_a_frame() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Deny);
    b.navigate(&server.url("/frames/blog")).unwrap();
    let wheel = |b: &mut AgentBrowser, y: f32| {
        b.human_frame(&mb_page::input::WindowInput {
            mouse_position: Some((400.0, 400.0)),
            scroll_y: y,
            ..Default::default()
        });
        b.observe(&ObserveOptions::default()).frames[0].scroll_y
    };
    assert_eq!(wheel(&mut b, -10.0), 240.0);
    assert_eq!(wheel(&mut b, 4.0), 144.0);
    assert_eq!(wheel(&mut b, 400.0), 0.0);
}

#[test]
fn only_the_pages_own_origin_loads_and_only_where_the_site_allows() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/many")).unwrap();
    let page = {
        assert_eq!(page.settled, Some(true));
        b.observe(&full())
    };
    let other = server.base.replace("127.0.0.1", "localhost");
    let statuses: Vec<&FrameStatus> = page.frames.iter().map(|f| &f.status).collect();
    let refused = |why| FrameStatus::Refused(why);
    assert_eq!(
        statuses,
        vec![
            &FrameStatus::Loaded,
            &refused(FrameRefusal::OtherOrigin(other.clone())),
            &refused(FrameRefusal::OtherOrigin(other.clone())),
            &refused(FrameRefusal::ForbiddenBySite),
            &refused(FrameRefusal::ForbiddenBySite),
            &FrameStatus::Loaded,
            &FrameStatus::Failed,
            // about:blank, javascript: and data: have no document here.
        ]
    );
    // Refused before the request, also on the redirect hop.
    let paths = server.paths();
    for never in ["elsewhere", "bounced"] {
        assert!(!paths.iter().any(|p| p.contains(never)), "{paths:?}");
    }
    let (trusted, untrusted) = page.to_blocks();
    assert!(
        trusted.contains(&format!("not shown (from another site, {other})")),
        "{trusted}"
    );
    assert!(trusted.contains("not shown (its site doesn't allow embedding)"));
    assert_eq!(
        untrusted.matches("\"framed words\"").count(),
        2,
        "{untrusted}"
    );
    assert!(!untrusted.contains("data words"));
    assert!(
        !untrusted.contains("no such page"),
        "an error body isn't shown"
    );
}

#[test]
fn a_frame_nobody_sees_is_not_requested() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/unpainted")).unwrap();
    assert!(page.frames.is_empty());
    let paths = server.paths();
    assert!(!paths.iter().any(|p| p.contains("plain")), "{paths:?}");
}

/// Codex (#68): what is on screen is decided where the frame paints, and
/// how much of it in its own pixels.
#[test]
fn a_transformed_frame_is_read_where_it_paints() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/moved")).unwrap();
    let urls: Vec<_> = page.frames.iter().filter_map(|f| f.url.clone()).collect();
    assert_eq!(urls, [server.url("/frames/plain?up")]);

    // 600 px of page show 2000 rows of the first and 300 (and the usual
    // 200 more) of the second; a line is 40 px, after the heading.
    let mut lines = |path: &str| {
        let page = b.navigate(&server.url(path)).unwrap();
        let text = &page.frames[0].text;
        text.iter().filter(|t| t.starts_with("Paragraph")).count()
    };
    let small = lines("/frames/small");
    assert!((45..=54).contains(&small), "{small}");
    let big = lines("/frames/big");
    assert!((6..=13).contains(&big), "{big}");
}

/// Codex (#68): in the page's order, not the order they were made in.
#[test]
fn frames_are_read_in_document_order() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/reordered")).unwrap();
    let said: Vec<_> = page.frames.iter().map(|f| f.text.join(" ")).collect();
    assert_eq!(said, ["frame 1", "frame 2", "frame 3"]);
}

#[test]
fn srcdoc_is_the_pages_own_words() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/srcdoc")).unwrap();
    let frame = &page.frames[0];
    assert_eq!(frame.text[..2], ["first words", "second words"]);
    assert_eq!(names(frame), ["inner link → /frames/plain"]);
    assert_eq!(frame.origin.as_deref(), Some(server.base.as_str()));
    // No size given: 300×150.
    assert_eq!(frame.viewport, (300.0, 150.0));
    assert!(page.to_text().contains(": about:srcdoc   scroll_y"));
    assert!(!server.paths().iter().any(|p| p.contains("not-this")));
}

#[test]
fn a_page_inside_itself_stops() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/russian-doll")).unwrap();
    let shown = page
        .frames
        .iter()
        .filter(|f| f.status == FrameStatus::Loaded)
        .count();
    assert_eq!(shown, 1, "once is allowed, as in Chrome");
    assert_eq!(server.paths().len(), 2);
}

#[test]
fn a_frame_in_a_frame_is_read_after_it() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/nested")).unwrap();
    assert_eq!(page.frames.len(), 2);
    assert_eq!(page.frames[0].text, ["level one"]);
    assert_eq!(page.frames[1].text, ["framed words"]);
    let id = mb_agent::id_text(page.frames[1].id);
    assert!(id.starts_with("f1e"), "an element of the first frame: {id}");
    let texts: Vec<String> = painted(&mut b).into_iter().map(|(t, ..)| t).collect();
    assert!(texts.iter().any(|t| t == "framed words"), "{texts:?}");
}

#[test]
fn frames_follow_the_page_as_scripts_change_it() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/dynamic")).unwrap();
    assert_eq!(page.frames[0].text, ["framed words"]);
    let page = b
        .wait_for(
            WaitCondition::Text("level one".into()),
            std::time::Duration::from_secs(3),
        )
        .unwrap();
    assert_eq!(page.frames[0].text, ["level one"]);
    for _ in 0..200 {
        b.settle();
    }
    assert!(b.observe(&full()).frames.is_empty());
}

#[test]
fn leaving_the_page_leaves_its_frames() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/blog")).unwrap();
    let page = b.navigate(&server.url("/welcome")).unwrap();
    assert!(page.frames.is_empty());
    let page = b.back().unwrap();
    assert_eq!(page.frames[0].title.as_deref(), Some("My post"));
}

#[test]
fn a_frames_url_is_resolved_once() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/push")).unwrap();
    let _ = b.wait_for(
        WaitCondition::Text("never".into()),
        std::time::Duration::from_secs(4),
    );
    let page = b.observe(&full());
    assert_eq!(page.url.as_deref(), Some(&*server.url("/other/dir/x")));
    assert_eq!(page.frames[0].text, ["framed words"]);
    assert_eq!(server.paths(), ["GET /frames/push", "GET /frames/plain"]);
}

#[test]
fn a_frame_hidden_after_it_loaded_is_not_read() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/tabs")).unwrap();
    assert_eq!(page.frames[0].text, ["framed words"]);
    let _ = b.wait_for(
        WaitCondition::Text("never".into()),
        std::time::Duration::from_secs(4),
    );
    assert!(b.observe(&full()).frames.is_empty());
}

#[test]
fn a_srcdoc_document_is_not_the_page_again() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/srcdoc-self")).unwrap();
    // The page, its srcdoc, the page once more, its srcdoc.
    assert_eq!(server.paths().len(), 2);
    let loaded = page
        .frames
        .iter()
        .filter(|f| f.status == FrameStatus::Loaded);
    assert_eq!(loaded.count(), 3);
}

#[test]
fn slow_frames_hold_the_agent_up_once_and_a_person_never() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.state_mut().frame_patience = std::time::Duration::from_secs(1);
    let started = std::time::Instant::now();
    let page = b.navigate(&server.url("/frames/holds")).unwrap();
    let took = started.elapsed();
    // One second for all of them, not one each (nor again when a frame's
    // `src` moves on).
    assert!(took < std::time::Duration::from_secs(3), "{took:?}");
    assert!(page.to_text().contains("not shown (still loading)"));
    let press = page.text.iter().position(|t| t == "press");
    assert!(press.is_some(), "the page itself is there: {:?}", page.text);
    let started = std::time::Instant::now();
    b.state_mut()
        .js
        .execute("document.getElementById('f').src = '/frames/hang?2'")
        .unwrap();
    b.human_frame(&mb_page::input::WindowInput::default());
    b.observe(&full());
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

/// How many of `slow.svg` are painted (not the box of a missing picture).
fn pictures(commands: &[DisplayCommand]) -> usize {
    let mut count = 0;
    walk_commands(commands, &mut |c| {
        if let DisplayCommand::Image(image) = c {
            let middle = image
                .pixels
                .pixel(image.pixels.width() / 2, image.pixels.height() / 2);
            count += usize::from(middle.is_some_and(|p| (p.red(), p.green()) == (255, 0)));
        }
    });
    count
}

fn requests(server: &Server, path: &str) -> usize {
    let path = format!("GET /frames/{path}");
    server.paths().iter().filter(|p| **p == path).count()
}

const PICTURES: [&str; 4] = ["slow.svg?s", "slow.svg?b", "slow.svg?one", "gone.png"];

#[test]
fn a_frames_pictures_are_asked_for_once_and_never_hold_a_person_up() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/pictures")).unwrap();
    let mut frames_until = |script: &str, wanted: usize| {
        b.state_mut().js.execute(script).unwrap();
        let started = std::time::Instant::now();
        loop {
            let frame = std::time::Instant::now();
            let commands = b.human_frame(&mb_page::input::WindowInput::default());
            let took = frame.elapsed();
            assert!(took.as_millis() < 500, "a person waited {took:?}");
            // (Pictures land one by one: until none is on its way.)
            if pictures(&commands) == wanted && started.elapsed().as_secs() >= 2 {
                break;
            }
            assert!(started.elapsed().as_secs() < 20, "{}", pictures(&commands));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    frames_until("document.getElementById('f').style.display = 'block'", 2);
    assert_eq!(PICTURES.map(|p| requests(&server, p)), [1, 0, 1, 1]);
    // Another width, another `srcset` pick: only that one is new.
    frames_until("document.getElementById('f').style.width = '780px'", 2);
    assert_eq!(PICTURES.map(|p| requests(&server, p)), [1, 1, 1, 1]);
}

#[test]
fn the_agent_waits_for_a_resized_frames_pictures_within_its_patience() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/pictures")).unwrap();
    let frame_after = |b: &mut AgentBrowser, script: &str| {
        b.state_mut().js.execute(script).unwrap();
        let height = 600 + mb_page::chrome::CHROME_HEIGHT as usize;
        let input = mb_page::input::WindowInput {
            from_agent: true,
            ..Default::default()
        };
        let started = std::time::Instant::now();
        let commands = b.state_mut().display_list(800, height, &input);
        (pictures(&commands), started.elapsed())
    };
    let show = "document.getElementById('f').style.display = 'block'";
    let widen = "document.getElementById('f').style.width = '780px'";
    assert_eq!(frame_after(&mut b, show).0, 2);
    assert_eq!(frame_after(&mut b, widen).0, 2, "the wide pick is there");
    assert_eq!(PICTURES.map(|p| requests(&server, p)), [1, 1, 1, 1]);

    // Nothing left of the patience: on without it.
    b.navigate(&server.url("/frames/pictures")).unwrap();
    assert_eq!(frame_after(&mut b, show).0, 2);
    b.state_mut().frame_patience = std::time::Duration::ZERO;
    let (_, took) = frame_after(&mut b, widen);
    assert!(took.as_millis() < 500, "{took:?}");
}

#[test]
fn a_frame_with_nothing_to_scroll_leaves_the_wheel_to_the_page() {
    // 150.6px: laid out (and `height: 100%` of it) as 151.
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/fraction")).unwrap();
    let id = page.frames[0].id;
    assert_eq!(b.state_mut().frame_scroll_range(id), Some(0.0));
    b.human_frame(&mb_page::input::WindowInput {
        mouse_position: Some((100.0, 100.0)),
        scroll_y: -10.0,
        ..Default::default()
    });
    assert!(b.state_mut().scroll_offset > 0.0);
}

#[test]
fn a_byte_order_mark_is_no_part_of_a_frames_document() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/bom")).unwrap();
    assert_eq!(page.frames[0].title.as_deref(), Some("Marked"));
    let texts = painted(&mut b);
    let x = |text: &str| texts.iter().find(|(t, ..)| t == text).map(|(_, x, _)| *x);
    assert!(x("marked words").unwrap() >= 77.0, "{texts:?}");
    let marks = texts.iter().filter(|(t, ..)| t.contains('\u{feff}'));
    assert_eq!(marks.count(), 0, "{texts:?}");
}

#[test]
fn a_script_fills_a_frame_through_its_srcdoc_property() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let page = b.navigate(&server.url("/frames/srcdoc-property")).unwrap();
    assert_eq!(page.title.as_deref(), Some("[\"\",true]true"));
    assert_eq!(page.frames[0].text, ["set by a script"]);
}

/// The first input inside a frame gives its document a new runtime.
#[test]
fn a_touched_frame_keeps_its_pictures() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/pictures")).unwrap();
    let mut run = |script: &str, wait: u64| {
        b.state_mut().js.execute(script).unwrap();
        let started = std::time::Instant::now();
        let mut painted = 0;
        while started.elapsed().as_millis() < u128::from(wait) {
            let frame = std::time::Instant::now();
            // (The page's `<p>` is above the frame.)
            painted = pictures(&b.human_frame(&mb_page::input::WindowInput {
                mouse_position: Some((150.0, 300.0)),
                ..Default::default()
            }));
            let took = frame.elapsed();
            assert!(took.as_millis() < 500, "a person waited {took:?}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        painted
    };
    // Loaded and touched; then a new width while the pointer is in it.
    assert_eq!(
        run("document.getElementById('f').style.display = 'block'", 2500),
        2
    );
    assert_eq!(PICTURES.map(|p| requests(&server, p)), [1, 0, 1, 1]);
    assert_eq!(
        run("document.getElementById('f').style.width = '780px'", 1500),
        2
    );
    assert_eq!(PICTURES.map(|p| requests(&server, p)), [1, 1, 1, 1]);
}

/// The same rule for a page of its own, in a window that isn't the default
/// size: its runtime used to look for pictures before it knew the ones the
/// load brought.
#[test]
fn a_pages_pictures_are_asked_for_once() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    b.navigate(&server.url("/frames/picture-post")).unwrap();
    assert_eq!(
        PICTURES[..3].iter().map(|p| requests(&server, p)).max(),
        Some(1)
    );
}

/// Each document has its own NodeIds: the page's drawing must not land on a
/// frame's `<canvas>` that happens to have the same one.
#[test]
fn a_pages_canvas_doesnt_show_in_its_frames() {
    let mut b = browser(ApproveMode::Auto);
    let shell = "<!doctype html><html><head></head><body><canvas width=20 height=20></canvas>";
    let page = format!(
        "{shell}<iframe srcdoc='{shell}</body></html>'></iframe><script>\
         document.querySelector('canvas').getContext('2d').fillRect(0, 0, 9, 9);</script></body></html>"
    );
    b.state_mut().current_url = mb_page::net::Url::parse("http://a.test/").ok();
    b.state_mut()
        .install_document(page, String::new(), Default::default());
    b.observe(&full());
    let commands = b.human_frame(&mb_page::input::WindowInput::default());
    let mut drawn = Vec::new();
    walk_commands(&commands, &mut |c| {
        if let DisplayCommand::Canvas(canvas) = c {
            drawn.push(canvas.bitmap.is_some());
        }
    });
    assert_eq!(drawn, [true, false]);
}
