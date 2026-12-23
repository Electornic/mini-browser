//! What the tabs of one browser share and what they don't (docs/tabs.md
//! "구조"): `Session` and `Tabs`.

use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mb_page::input::WindowInput;
use mb_page::state::{BrowserState, Session, StartOptions, Tabs, start_state};

/// A tab of `session` on `url` (or the start page).
fn tab(session: &Session, url: Option<&str>) -> BrowserState {
    start_state(
        url.map(str::to_string),
        StartOptions {
            progressive: true,
            session: session.clone(),
            ..StartOptions::default()
        },
    )
}

fn frame(page: &mut BrowserState) {
    let _ = page.display_list(800, 600, &WindowInput::default());
}

fn install(page: &mut BrowserState, html: &str) {
    page.install_document(html.into(), String::new(), HashMap::new());
}

/// Answers every request with `body`, `/late` only after a message on the
/// sender it returns.
fn serve(body: &'static str) -> (u16, std::sync::mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            if request[..n].starts_with(b"GET /late ") {
                let _ = gate.recv();
            }
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (port, release)
}

#[test]
fn no_two_documents_of_a_session_have_the_same_number() {
    let (port, _) = serve("<p>a</p>");
    let url = format!("http://127.0.0.1:{port}/");
    let session = Session::default();
    let mut tabs = [tab(&session, Some(&url)), tab(&session, Some(&url))];
    let mut numbers: Vec<u64> = tabs.iter().map(|t| t.document_generation()).collect();
    for round in 0..3 {
        for page in &mut tabs {
            install(
                page,
                &format!("<html><body><iframe srcdoc='<p>{round}</p>'></iframe></body></html>"),
            );
            numbers.push(page.document_generation());
            // The frame's document has one too.
            for _ in 0..400 {
                frame(page);
                if page.frames().any(|f| f.page.is_some()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let inside: Vec<u64> = page
                .frames()
                .filter_map(|f| Some(f.page?.document_generation()))
                .collect();
            assert_eq!(inside.len(), 1);
            numbers.extend(inside);
        }
    }
    let different: BTreeSet<u64> = numbers.iter().copied().collect();
    assert_eq!(numbers.len(), 2 + 3 * 2 * 2);
    assert_eq!(different.len(), numbers.len(), "{numbers:?}");
}

#[test]
fn tabs_share_cookies_and_browsers_do_not() {
    let (port, _) = serve("<p>a</p>");
    let url = format!("http://127.0.0.1:{port}/");
    let session = Session::default();
    let mut first = tab(&session, Some(&url));
    let mut second = tab(&session, Some(&url));
    let mut other = tab(&Session::default(), Some(&url));
    first.js.execute("document.cookie = 'who=first'").unwrap();
    let read = |page: &mut BrowserState| page.js.execute("document.cookie").unwrap();
    assert_eq!(read(&mut second), "\"who=first\"");
    assert_eq!(read(&mut other), "\"\"");
}

#[test]
fn one_hook_wakes_the_window_for_every_tab() {
    let (port, release) = serve("<p>a</p><script>fetch('/late');</script>");
    let session = Session::default();
    let mut tabs = Tabs::new(tab(&session, None));
    let mut behind = tab(&session, Some(&format!("http://127.0.0.1:{port}/")));
    frame(&mut behind);
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    // As a window does on its first frame, with a page already waiting.
    tabs.session().set_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(tabs.front().navigation_wake().is_some());
    frame(tabs.front_mut());
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    release.send(()).unwrap();
    for _ in 0..1000 {
        if wakes.load(Ordering::SeqCst) > 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("nobody woke the window for the tab behind");
}
