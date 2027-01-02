use super::*;

#[test]
fn refresh_click_while_pending_does_not_restart_loader() {
    // Reentrancy guard: a second refresh click while a worker is in
    // flight is a no-op. Without the guard the receiver field would
    // be replaced and the original worker's send would silently drop
    // its document; we'd also waste a network request.
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // The server sits on the connection until told to release, so
    // the test owns the timing window where `pending_navigation`
    // stays `Some` regardless of host load.
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        let _ = release_rx.recv();
        let body = "<div id=\"reloaded\">second</div>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
    let mut browser = BrowserState::new(
        url.to_string(),
        "<div id=\"first\">first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );

    let refresh_rect = refresh_button_rect();
    let refresh_input = input::WindowInput {
        mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
        left_mouse_pressed: true,
        ..input::WindowInput::default()
    };

    browser.apply_input(&refresh_input, 800, 600);
    assert!(browser.has_pending_navigation());
    assert_eq!(browser.status_text, "loading…");

    // Second click while the worker is still parked on the channel.
    // The status text is still "loading…" — the click is dropped
    // without touching state, so the assertion below is the same
    // value we observed after the first click.
    browser.apply_input(&refresh_input, 800, 600);
    assert!(browser.has_pending_navigation());
    assert_eq!(browser.status_text, "loading…");

    // Release the server so the worker can finish; drive frames
    // until the pending slot clears.
    release_tx.send(()).unwrap();
    let mut frames = 0;
    while browser.has_pending_navigation() && frames < 200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if browser.has_pending_navigation() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frames += 1;
    }

    assert!(!browser.has_pending_navigation());
    assert!(browser.document_html.contains("reloaded"));
    server.join().unwrap();
}

#[test]
fn link_click_dispatches_load_off_main_thread_and_commits_on_a_later_frame() {
    // 5.8b: link click should behave like 5.8a's refresh — flip the
    // browser into pending+loading… on the click frame, then commit
    // the new document on a later frame once the worker finishes.
    // Successful loads push to the back/forward stack, matching the
    // pre-async funnel.
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        let body = "<div id=\"target\">linked</div>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
    // The current page hosts a single link to the same origin.
    let mut browser = BrowserState::new(
        url.to_string(),
        r#"<a id="lnk" href="/next">go</a>"#.into(),
        r#"#lnk { display: block; width: 200px; height: 50px; }"#.into(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );

    // Build the layout once so the link rect is known to hit testing.
    let _ = browser.display_list(800, 600, &input::WindowInput::default());

    // Click somewhere inside the link's rect — the link sits at the
    // top of the page (CHROME_HEIGHT below it), 200×50 with the test CSS.
    // Click dispatch lives inside `display_list` (it needs the layout
    // to do hit testing), so the click input has to be passed there
    // rather than to `apply_input`.
    let click_y = CHROME_HEIGHT + 10.0;
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((20.0, click_y)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert!(
        browser.has_pending_navigation(),
        "click on /next should have spawned a worker"
    );
    assert_eq!(browser.status_text, "loading…");

    // Drive frames until the worker resolves.
    let mut frames = 0;
    while browser.has_pending_navigation() && frames < 200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if browser.has_pending_navigation() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frames += 1;
    }

    assert!(!browser.has_pending_navigation());
    assert!(
        browser.document_html.contains("linked"),
        "expected linked document after async commit, got: {}",
        browser.document_html
    );
    assert_eq!(browser.status_text, "loaded");
    // History gained the previous page.
    assert_eq!(browser.back_stack.len(), 1);
    server.join().unwrap();
}

#[test]
fn url_bar_enter_dispatches_load_off_main_thread() {
    // The URL-bar path mirrors the link-click path: typing + Enter
    // spawns a worker, status flips to "loading…", document only
    // updates after `poll_pending_navigation` drains the result.
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        let body = "<div id=\"typed\">typed</div>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let mut browser = BrowserState::new(
        String::new(),
        "<div>blank</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    // Simulate a typed URL and Enter on the address bar.
    browser.address_input = format!("http://127.0.0.1:{port}/");
    browser.address_bar_focused = true;
    browser.address_bar_selected = false;

    browser.apply_input(
        &input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    assert!(browser.has_pending_navigation());
    assert_eq!(browser.status_text, "loading…");
    assert_eq!(
        browser.document_html, "<div>blank</div>",
        "document must not change before the worker reports back"
    );

    let mut frames = 0;
    while browser.has_pending_navigation() && frames < 200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if browser.has_pending_navigation() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frames += 1;
    }

    assert!(!browser.has_pending_navigation());
    assert!(browser.document_html.contains("typed"));
    assert_eq!(browser.status_text, "loaded");
    server.join().unwrap();
}

#[test]
fn https_url_paints_padlock_in_address_bar_and_indents_text() {
    // 5.9a: when the active page is https:// the chrome paints a
    // padlock at the left edge of the address pill and shifts the
    // address text right so the glyphs do not overlap the icon.
    let url = net::Url::parse("https://example.com/").unwrap();
    let mut browser = BrowserState::new(
        url.to_string(),
        "<div>secure</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );

    let commands = browser.display_list(800, 600, &input::WindowInput::default());
    let lock_color = mb_page::palette::muted();
    let lock_paints = commands
        .iter()
        .filter(|cmd| match cmd {
            // Icon-sized only: the focused field's border shares the color.
            render::DisplayCommand::SolidRect(color, r) => *color == lock_color && r.width <= 12.0,
            render::DisplayCommand::RoundedRect(color, r, _) => {
                *color == lock_color && r.width <= 12.0
            }
            _ => false,
        })
        .count();
    // body (RoundedRect) + 3 shackle bars (SolidRect) — see lock_icon_commands.
    assert_eq!(
        lock_paints, 4,
        "expected the padlock's 4 paints, got {lock_paints}"
    );

    let mut address_text = None;
    render::walk_commands(&commands, &mut |cmd| match cmd {
        render::DisplayCommand::Text(t) if t.text == "https://example.com/" => {
            address_text = Some(t)
        }
        _ => {}
    });
    let address_text = address_text.expect("address-bar text command");
    assert_eq!(
        address_text.x,
        mb_page::chrome::HTTPS_ADDRESS_TEXT_X,
        "https URL must use the indented text origin"
    );
}

#[test]
fn http_url_omits_padlock_and_keeps_default_text_origin() {
    // Insecure pages (and about:blank / file://) leave the padlock
    // off and fall back to the unindented text origin so we do not
    // pay a half-icon worth of left pad on every non-secure page.
    let url = net::Url::parse("http://example.com/").unwrap();
    let mut browser = BrowserState::new(
        url.to_string(),
        "<div>plain</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );

    let commands = browser.display_list(800, 600, &input::WindowInput::default());
    let lock_color = mb_page::palette::muted();
    let lock_paints = commands
        .iter()
        .filter(|cmd| match cmd {
            // Icon-sized only: the focused field's border shares the color.
            render::DisplayCommand::SolidRect(color, r) => *color == lock_color && r.width <= 12.0,
            render::DisplayCommand::RoundedRect(color, r, _) => {
                *color == lock_color && r.width <= 12.0
            }
            _ => false,
        })
        .count();
    assert_eq!(lock_paints, 0, "http URL must not paint the lock");

    let mut address_text = None;
    render::walk_commands(&commands, &mut |cmd| match cmd {
        render::DisplayCommand::Text(t) if t.text == "http://example.com/" => {
            address_text = Some(t)
        }
        _ => {}
    });
    let address_text = address_text.expect("address-bar text command");
    assert_eq!(
        address_text.x,
        mb_page::chrome::ADDRESS_TEXT_X,
        "http URL must use the default text origin"
    );
}

#[test]
fn wants_continuous_redraw_is_true_for_focused_address_bar() {
    // Caret blink animates only while the address bar owns focus
    // and isn't in select-all mode — a freshly built BrowserState
    // matches that, so it must drive the shell to keep redrawing.
    let browser = BrowserState::new(
        "about:blank".into(),
        "<div></div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    // BrowserState::new defaults to focused & not selected.
    assert!(browser.address_bar_focused);
    assert!(!browser.address_bar_selected);
    assert!(browser.wants_continuous_redraw());
}

#[test]
fn wants_continuous_redraw_is_false_for_idle_unfocused_state() {
    // No caret animation, no pending navigation → the shell
    // should drop into `ControlFlow::Wait` and burn no idle CPU.
    let mut browser = BrowserState::new(
        "http://example.com".into(),
        "<div>idle</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );
    browser.address_bar_focused = false;
    browser.address_bar_selected = false;
    assert!(!browser.has_pending_navigation());
    assert!(!browser.wants_continuous_redraw());
}

#[test]
fn wants_continuous_redraw_is_false_when_address_bar_is_selected() {
    // `address_bar_selected` is the select-all-on-focus mode that
    // suppresses the blinking caret in favour of a static highlight,
    // so even with focus the shell should not animate.
    let mut browser = BrowserState::new(
        "about:blank".into(),
        "<div></div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    browser.address_bar_focused = true;
    browser.address_bar_selected = true;
    assert!(!browser.wants_continuous_redraw());
}

#[test]
fn pending_navigation_wakes_via_hook_not_continuous_redraw() {
    // The async navigation worker no longer rides
    // `wants_continuous_redraw` — that used to force a 60 fps poll
    // for the full duration of a network load. Instead the shell
    // installs a wake hook (an `EventLoopProxy::send_event`
    // closure) that the worker invokes after the `mpsc::Sender`
    // lands, so the next frame fires exactly once. This test
    // exercises both halves of that contract.
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // Hold the connection until the test releases it, so the
    // pending state is observable for the full assertion below.
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        let _ = release_rx.recv();
        let body = "<div>x</div>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
    let mut browser = BrowserState::new(
        url.to_string(),
        "<div>old</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url),
        "loaded",
    );
    // Move address focus off so no caret-blink hides the
    // wants_continuous_redraw signal we're inspecting.
    browser.address_bar_focused = false;

    // Install a recorder so we can verify the worker fires the
    // hook on completion.
    let wake_calls = Arc::new(AtomicUsize::new(0));
    let counter = wake_calls.clone();
    browser.set_navigation_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));

    let refresh_rect = refresh_button_rect();
    browser.apply_input(
        &input::WindowInput {
            mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );
    assert!(browser.has_pending_navigation());
    // Critical: pending nav must NOT trigger continuous redraw —
    // that's what makes the shell drop to 0% CPU during a load.
    assert!(!browser.wants_continuous_redraw());
    // The worker hasn't completed yet (server is blocked on
    // `release_rx`), so no wake should have fired.
    assert_eq!(wake_calls.load(Ordering::SeqCst), 0);

    // Release the server. Spin the polling loop ourselves — the
    // shell would normally wake on `user_event` instead, but this
    // test has no winit loop to bind to.
    release_tx.send(()).unwrap();
    let mut frames = 0;
    while browser.has_pending_navigation() && frames < 200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if browser.has_pending_navigation() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frames += 1;
    }
    // Document committed, idle resumes.
    assert!(!browser.wants_continuous_redraw());
    // And the worker must have pinged the hook at least once on
    // its way out — that's the signal a real winit shell would
    // observe through `user_event`.
    assert!(
        wake_calls.load(Ordering::SeqCst) >= 1,
        "navigation worker should have invoked the wake hook"
    );
    server.join().unwrap();
}

#[test]
fn favicon_paints_in_tab_strip_and_indents_title() {
    // 5.9c: when `BrowserState.favicon` is set, the chrome emits
    // an `Image` command at the favicon's tab-strip rect and the
    // tab title shifts right to leave room.
    let mut browser = BrowserState::new(
        "http://example.com".into(),
        "<div></div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );
    // Inject a 1x1 sentinel favicon. The actual pixels do not matter
    // for the test — we only assert that the chrome built an Image
    // command of the right shape.
    browser.favicon = Some(resource::LoadedImage {
        natural: None,
        url: net::Url::parse("http://example.com/icon.png").unwrap(),
        width: 1,
        height: 1,
        pixels: resource::Pixels::opaque(1, &[0xC0FFEE]).unwrap(),
        access: Default::default(),
    });
    let commands = browser.display_list(800, 600, &input::WindowInput::default());

    let favicon_cmd = commands
        .iter()
        .find_map(|cmd| match cmd {
            render::DisplayCommand::Image(image)
                if image.width == mb_page::chrome::TAB_FAVICON_SIZE
                    && image.height == mb_page::chrome::TAB_FAVICON_SIZE
                    && image.x == mb_page::chrome::TAB_FAVICON_X
                    && image.y == mb_page::chrome::TAB_FAVICON_Y =>
            {
                Some(image)
            }
            _ => None,
        })
        .expect("tab favicon Image command");
    let shown = resource::Pixels::opaque(1, &[0xC0FFEE]).unwrap();
    assert_eq!(favicon_cmd.pixels, shown);

    // Tab title shifts right when a favicon is present.
    let tab_title_x = commands
        .iter()
        .find_map(|cmd| match cmd {
            render::DisplayCommand::Text(text)
                if text.font_size == mb_page::chrome::TAB_TITLE_FONT_SIZE =>
            {
                Some(text.x)
            }
            _ => None,
        })
        .expect("tab title text command");
    assert_eq!(tab_title_x, mb_page::chrome::TAB_TITLE_X_WITH_FAVICON);
}

#[test]
fn no_favicon_keeps_default_tab_title_origin() {
    // With no favicon the chrome leaves the favicon area empty and
    // the title sits at the unshifted `TAB_TITLE_X` origin — no
    // gap of nothing on plain pages.
    let mut browser = BrowserState::new(
        "http://example.com".into(),
        "<div></div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );
    assert!(browser.favicon.is_none());
    let commands = browser.display_list(800, 600, &input::WindowInput::default());

    // No Image command in the tab favicon rect.
    let favicon_paints = commands
        .iter()
        .filter(|cmd| match cmd {
            render::DisplayCommand::Image(image) => {
                image.x == mb_page::chrome::TAB_FAVICON_X
                    && image.y == mb_page::chrome::TAB_FAVICON_Y
            }
            _ => false,
        })
        .count();
    assert_eq!(favicon_paints, 0);

    let tab_title_x = commands
        .iter()
        .find_map(|cmd| match cmd {
            render::DisplayCommand::Text(text)
                if text.font_size == mb_page::chrome::TAB_TITLE_FONT_SIZE =>
            {
                Some(text.x)
            }
            _ => None,
        })
        .expect("tab title text command");
    assert_eq!(tab_title_x, mb_page::chrome::TAB_TITLE_X);
}

#[test]
fn raf_callback_dom_mutation_lands_in_browser_state_arena() {
    // rAF runs *before* the frame's layout pass, so any DOM mutation
    // it performs is visible to BrowserState's parsed_document arena
    // and therefore to whatever the layout/render pipeline reads next.
    let mut browser = browser_with_html_and_css(
        r#"<div id="host"></div><script>requestAnimationFrame(function () { var p = document.createElement('p'); p.textContent = 'rafted'; document.getElementById('host').appendChild(p); });</script>"#,
        "",
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    let document = browser.parsed_document.borrow();
    let host = document.roots()[0];
    let host_kids = &document.get(host).unwrap().children;
    assert_eq!(host_kids.len(), 1);
    let p_kids = &document.get(host_kids[0]).unwrap().children;
    assert_eq!(p_kids.len(), 1);
    assert_eq!(document.text(p_kids[0]), Some("rafted"));
}
