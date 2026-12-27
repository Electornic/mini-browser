//! What the tabs of one browser share and what they don't, and a window's
//! tabs: opening, closing, changing them, and whose they are (docs/tabs.md
//! "구조"·"열기·닫기·바꾸기"·"누구의 이동인가").

use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mb_page::chrome::ChromeExtras;
use mb_page::chrome::{CHROME_HEIGHT, address_bar_rect};
use mb_page::input::{ImeEvent, TabKey, WindowInput};
use mb_page::layout::Rect;
use mb_page::palette;
use mb_page::render::DisplayCommand;
use mb_page::state::{
    BrowserState, MAX_TABS, Routed, Session, StartOptions, TabOwner, Tabs, agent_tab, start_state,
};
use mb_page::tab_strip::{close_rect, folded_rects, new_tab_rect, tab_rect};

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
fn a_load_can_land_ahead_of_the_frame() {
    let (port, release) = serve("<p>a</p>");
    let session = Session::default();
    let url = format!("http://127.0.0.1:{port}/late");
    let mut front = tab(&session, None);
    let bar = WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    };
    let go = WindowInput {
        typed: url,
        enter_pressed: true,
        ..WindowInput::default()
    };
    for input in [bar, go] {
        let _ = front.display_list(800, 600, &input);
    }
    let mut tabs = Tabs::new(front, move |session| tab(session, None));
    assert!(tabs.front().has_pending_navigation());
    let first = tabs.front().document_generation();
    release.send(()).unwrap();
    for _ in 0..500 {
        tabs.land_front();
        if tabs.front().document_generation() != first {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing landed");
}

#[test]
fn a_frames_load_can_land_ahead_of_the_frame_too() {
    // (In the frame it would hold itself: that one is refused.)
    let (port, release) = serve(
        "<body style='margin:0'><input style='display:block;box-sizing:border-box;height:50px'>\
         <iframe style='display:block;border:0' src='/late'></iframe></body>",
    );
    let session = Session::default();
    let front = tab(&session, Some(&format!("http://127.0.0.1:{port}/")));
    let mut tabs = Tabs::new(front, move |session| tab(session, None));
    frame(tabs.front_mut());
    assert!(tabs.front().frame_serials().is_empty());
    release.send(()).unwrap();
    // Not under a press, which was for what showed.
    let at = |y| (20.0, CHROME_HEIGHT + y);
    let (inside, below) = (at(70.0), at(400.0));
    let press = WindowInput {
        mouse_position: Some(inside),
        left_mouse_pressed: true,
        ..WindowInput::default()
    };
    for _ in 0..30 {
        let _ = tabs.front_mut().display_list(800, 600, &press);
        assert!(tabs.front().frame_serials().is_empty());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(tabs.front().focus_at().0, 0);
    for _ in 0..500 {
        tabs.land_front();
        if !tabs.front().frame_serials().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let page = tabs.front_mut();
    let serials: Vec<u32> = page.frame_serials().into_iter().collect();
    assert_eq!(serials.len(), 1);
    assert_eq!(page.frame_serials_at(inside), serials);
    assert!(page.frame_serials_at(below).is_empty());
    // Once a press goes in, the keys do.
    frame(page);
    let _ = page.display_list(800, 600, &press);
    let (serial, field) = page.focus_at();
    assert!(serial == serials[0] && field.is_some());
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
    let mut tabs = Tabs::new(tab(&session, None), |session| tab(session, None));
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

/// A window of tabs, driven the way `mb-shell`'s `main` does.
struct Shell {
    tabs: Tabs,
    pointer: Option<(f32, f32)>,
}

const WIDTH: usize = 900;
const HEIGHT: usize = 600;

impl Shell {
    /// Its first tab shows `html`.
    fn new(html: &str) -> Self {
        Self::owned_by(TabOwner::Person, html)
    }

    fn owned_by(owner: TabOwner, html: &str) -> Self {
        let page = move |session: &Session| {
            start_state(
                None,
                StartOptions {
                    progressive: true,
                    session: session.clone(),
                    owner,
                    ..StartOptions::default()
                },
            )
        };
        let mut shell = Self {
            tabs: Tabs::new(page(&Session::default()), page),
            pointer: None,
        };
        shell.show(html);
        shell
    }

    /// Put `html` into the tab in front.
    fn show(&mut self, html: &str) {
        install(self.tabs.front_mut(), html);
        self.input(WindowInput::default());
    }

    fn input(&mut self, mut input: WindowInput) -> (Routed, Vec<DisplayCommand>) {
        input.mouse_position = self.pointer;
        let routed = self.tabs.route(&mut input, WIDTH);
        (
            routed,
            self.tabs.front_mut().display_list(WIDTH, HEIGHT, &input),
        )
    }

    fn key(&mut self, key: TabKey) -> Routed {
        let tab_key = Some(key);
        self.input(WindowInput {
            tab_key,
            ..WindowInput::default()
        })
        .0
    }

    fn typed(&mut self, text: &str) {
        self.input(WindowInput {
            typed: text.into(),
            ..WindowInput::default()
        });
    }

    fn press(&mut self, at: (f32, f32)) -> Routed {
        self.pointer = Some(at);
        self.input(WindowInput {
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..WindowInput::default()
        })
        .0
    }

    fn hold(&mut self, at: (f32, f32)) -> Routed {
        self.pointer = Some(at);
        self.input(WindowInput {
            left_mouse_held: true,
            ..WindowInput::default()
        })
        .0
    }

    fn release(&mut self, at: (f32, f32)) -> Routed {
        self.pointer = Some(at);
        self.input(WindowInput::default()).0
    }

    fn click(&mut self, at: (f32, f32)) -> Routed {
        let pressed = self.press(at);
        let released = self.release(at);
        Routed {
            close_window: pressed.close_window || released.close_window,
            switched: pressed.switched || released.switched,
            by_person: pressed.by_person || released.by_person,
        }
    }

    fn run(&mut self, script: &str) -> String {
        self.tabs.front_mut().js.execute(script).unwrap()
    }

    fn at_tab(&self, index: usize) -> (f32, f32) {
        let tab = tab_rect(WIDTH as f32, self.tabs.count(), index);
        (tab.x + 20.0, tab.y + 10.0)
    }

    fn at_close(&self, index: usize) -> (f32, f32) {
        let front = self.tabs.front_index();
        middle(close_rect(WIDTH as f32, self.tabs.count(), front, index).unwrap())
    }

    fn at_new(&self) -> (f32, f32) {
        middle(new_tab_rect(WIDTH as f32, self.tabs.count()))
    }

    /// The titles in the strip, as drawn.
    fn titles(&mut self) -> Vec<String> {
        let (_, commands) = self.input(WindowInput::default());
        let mut titles = Vec::new();
        for command in commands {
            if let DisplayCommand::Text(text) = command
                && text.font_size == 13.0
                && text.y < 44.0
            {
                titles.push(text.text);
            }
        }
        titles
    }
}

fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

/// A page that writes down in `document.title` what it hears.
fn listening(name: &str) -> String {
    format!(
        "<html><head><title>{name}</title></head><body style='margin:0'>\
         <input id=i style='display:block;width:300px;height:40px'>\
         <div id=d style='height:300px'>text</div><script>\
         const i = document.getElementById('i'), d = document.getElementById('d');\
         window.heard = [];\
         for (const e of ['pointerdown', 'pointerup', 'pointerleave', 'click', 'keydown',\
                          'compositionend', 'blur'])\
           for (const t of [i, d]) t.addEventListener(e, () => heard.push(t.id + ':' + e));\
         </script></body></html>"
    )
}

const FIELD: (f32, f32) = (100.0, CHROME_HEIGHT + 20.0);
const BODY: (f32, f32) = (100.0, CHROME_HEIGHT + 150.0);

#[test]
fn a_new_tab_is_a_start_page_with_the_keys_in_its_address_bar() {
    let mut shell = Shell::new(&listening("one"));
    shell.click(FIELD);
    shell.typed("a");
    // The shortcut and what was typed right after it in one frame.
    let (routed, _) = shell.input(WindowInput {
        tab_key: Some(TabKey::New),
        typed: "b.test".into(),
        ..WindowInput::default()
    });
    assert_eq!(
        routed,
        Routed {
            switched: true,
            by_person: true,
            close_window: false
        }
    );
    assert_eq!((shell.tabs.count(), shell.tabs.front_index()), (2, 1));
    assert!(shell.tabs.front().address_bar_focused);
    assert_eq!(shell.tabs.front().address_input, "b.test");
    assert_eq!(shell.titles(), ["one", "New tab"]);
    // The first is as it was left, its field still with the keys.
    shell.key(TabKey::Nth(1));
    shell.typed("c");
    assert_eq!(shell.run("document.getElementById('i').value"), "\"ac\"");
    assert_eq!(shell.titles(), ["one", "New tab"]);
}

/// What is typed goes without `http://`, the way people type it.
#[test]
fn an_address_typed_without_its_scheme_opens() {
    let (port, _release) = serve("<!doctype html><title>Served</title>");
    let mut shell = Shell::new(&listening("one"));
    shell.input(WindowInput {
        tab_key: Some(TabKey::New),
        typed: format!("127.0.0.1:{port}/a"),
        ..WindowInput::default()
    });
    shell.input(WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    });
    let whole = format!("http://127.0.0.1:{port}/a");
    // The bar shows where it goes while it loads.
    assert_eq!(shell.tabs.front().address_input, whole);
    let started = std::time::Instant::now();
    while shell.tabs.front().has_pending_navigation() {
        assert!(started.elapsed().as_secs() < 10, "it never came");
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.input(WindowInput::default());
    }
    let url = shell.tabs.front().current_url.as_ref().unwrap().to_string();
    assert_eq!(url, whole);
    assert_eq!(shell.titles(), ["one", "Served"]);
}

#[test]
fn the_shortcuts_walk_the_tabs() {
    let mut shell = Shell::new("<p>1</p>");
    for _ in 0..3 {
        shell.key(TabKey::New);
    }
    let mut at = |key| {
        shell.key(key);
        shell.tabs.front_index()
    };
    assert_eq!(at(TabKey::Next), 0);
    assert_eq!(at(TabKey::Previous), 3);
    assert_eq!(at(TabKey::Nth(2)), 1);
    assert_eq!(at(TabKey::Next), 2);
    // No eighth tab, and no zeroth.
    assert_eq!(at(TabKey::Nth(8)), 2);
    assert_eq!(at(TabKey::Nth(0)), 2);
    assert_eq!(at(TabKey::Last), 3);
}

#[test]
fn closing_shows_the_tab_it_was_opened_from_else_the_one_beside_it() {
    let mut shell = Shell::new("<title>a</title>");
    shell.show("<html><head><title>a</title></head><body></body></html>");
    for name in ["b", "c", "d"] {
        // Each from the first.
        shell.key(TabKey::Nth(1));
        shell.key(TabKey::New);
        let html = format!("<html><head><title>{name}</title></head><body></body></html>");
        shell.show(&html);
    }
    assert_eq!(shell.titles(), ["a", "b", "c", "d"]);
    shell.key(TabKey::Close);
    assert_eq!(shell.titles(), ["a", "b", "c"]);
    assert_eq!(shell.tabs.front_index(), 0);
    // (A tab behind: the front one stays.)
    shell.key(TabKey::Nth(2));
    let first = shell.at_close(0);
    assert!(!shell.click(first).switched);
    assert_eq!(shell.titles(), ["b", "c"]);
    assert_eq!(shell.tabs.front_index(), 0);
    // `a` is gone: right, then left.
    shell.key(TabKey::New);
    shell.key(TabKey::Nth(1));
    shell.key(TabKey::Close);
    assert_eq!(shell.titles(), ["c", "New tab"]);
    assert_eq!(shell.tabs.front_index(), 0);
    shell.key(TabKey::Last);
    shell.key(TabKey::Close);
    assert_eq!(shell.titles(), ["c"]);
    assert_eq!(shell.tabs.take_closed().len(), 4);
    // The last tab is the window's.
    assert!(shell.key(TabKey::Close).close_window);
    assert_eq!(shell.tabs.count(), 1);
}

#[test]
fn the_strip_is_clicked_and_the_page_hears_nothing() {
    let mut shell = Shell::new(&listening("one"));
    let new = shell.at_new();
    assert!(!shell.press(new).switched);
    assert!(shell.release(new).switched);
    shell.show(&listening("two"));
    // Both with the keys in their field.
    shell.click(FIELD);
    // A tab comes on the press.
    assert!(shell.press(shell.at_tab(0)).switched);
    assert_eq!(shell.tabs.front_index(), 0);
    // The button is still down as the pointer goes over the page, and up
    // again there: no press began in it.
    shell.hold(BODY);
    shell.release(BODY);
    assert_eq!(shell.run("heard.join()"), "\"\"");
    // And the focus of the tab that came is as it was.
    shell.press(shell.at_tab(1));
    shell.release(BODY);
    shell.typed("x");
    assert_eq!(shell.run("document.getElementById('i').value"), "\"x\"");
    shell.click(shell.at_tab(0));
    // The next press is the page's.
    shell.click(BODY);
    let heard = "\"d:pointerdown,d:pointerup,d:click\"";
    let presses = "heard.filter((e) => /down|up|click/.test(e)).join()";
    assert_eq!(shell.run(presses), heard);
    // `×` acts on the release, and only there.
    let close = shell.at_close(1);
    shell.press(close);
    shell.release(BODY);
    assert_eq!(shell.tabs.count(), 2);
    shell.click(close);
    assert_eq!(shell.titles(), ["one"]);
    assert_eq!(shell.run(presses), heard);
    let close = shell.at_close(0);
    assert!(!shell.press(close).close_window);
    assert!(shell.release(close).close_window);
}

#[test]
fn a_press_on_the_front_tab_is_one_on_the_chrome() {
    let mut shell = Shell::new(&listening("one"));
    shell.click(middle(address_bar_rect(WIDTH as f32)));
    assert!(shell.tabs.front().address_bar_focused);
    assert!(!shell.click(shell.at_tab(0)).switched);
    assert!(!shell.tabs.front().address_bar_focused);
}

#[test]
fn a_tab_that_goes_behind_lets_go_of_the_pointer() {
    let mut shell = Shell::new(&listening("one"));
    shell.key(TabKey::New);
    shell.show(&listening("two"));
    shell.key(TabKey::Nth(1));
    // Down on the page, and the tab changes under the button.
    shell.press(BODY);
    shell.key(TabKey::Nth(2));
    shell.pointer = Some(BODY);
    shell.input(WindowInput {
        left_mouse_held: true,
        ..WindowInput::default()
    });
    shell.release(BODY);
    assert_eq!(shell.run("heard.join()"), "\"\"");
    shell.pointer = None;
    shell.key(TabKey::Nth(1));
    // It left; it wasn't clicked.
    let heard = "\"d:pointerdown,d:pointerleave\"";
    assert_eq!(shell.run("heard.join()"), heard);
}

#[test]
fn a_composition_ends_in_the_tab_it_was_typed_in() {
    let mut shell = Shell::new(&listening("one"));
    shell.key(TabKey::New);
    shell.show(&listening("two"));
    shell.click(FIELD);
    shell.key(TabKey::Nth(1));
    shell.click(FIELD);
    let ime = |events: &[ImeEvent]| WindowInput {
        ime: events.to_vec(),
        ..WindowInput::default()
    };
    shell.input(ime(&[ImeEvent::Preedit("한".into(), None)]));
    // The input method finishes the syllable as the tab changes — an empty
    // preedit comes before a commit, as winit sends them.
    let done = |text: &str| {
        [
            ImeEvent::Preedit(String::new(), None),
            ImeEvent::Commit(text.into()),
        ]
    };
    let mut late = ime(&done("한"));
    late.tab_key = Some(TabKey::Nth(2));
    shell.input(late);
    assert_eq!(shell.run("document.getElementById('i').value"), "\"\"");
    // What is composed there is its own.
    shell.input(ime(&[
        ImeEvent::Preedit("글".into(), None),
        ImeEvent::Commit("글".into()),
    ]));
    assert_eq!(shell.run("document.getElementById('i').value"), "\"글\"");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.run("document.getElementById('i').value"), "\"한\"");
    assert!(shell.run("heard.join()").contains("i:compositionend"));
    // In the address bar too.
    shell.key(TabKey::New);
    shell.input(ime(&[ImeEvent::Preedit("주".into(), None)]));
    let mut late = ime(&done("주"));
    late.ime.push(ImeEvent::Preedit("ㄱ".into(), None));
    late.tab_key = Some(TabKey::New);
    shell.input(late);
    // Only what was composed after the change.
    assert_eq!(shell.tabs.front().address_input, "ㄱ");
    shell.key(TabKey::Previous);
    shell.input(ime(&[ImeEvent::Commit("소".into())]));
    assert_eq!(shell.tabs.front().address_input, "주소");
}

#[test]
fn a_composition_in_a_frame_ends_too() {
    let mut shell = Shell::new("<p>start</p>");
    // (A frame needs a page with an address around it.)
    let at = mb_page::net::Url::parse("http://a.test/").unwrap();
    shell.tabs.front_mut().current_url = Some(at);
    let page = "<html><body style='margin:0'><iframe style='border:0;width:400px;height:200px' \
                srcdoc=\"<body style='margin:0'><input style='display:block;width:300px;\
                height:40px'>\"></iframe></body></html>";
    shell.show(page);
    for _ in 0..400 {
        if shell.tabs.front().frames().any(|f| f.page.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        shell.input(WindowInput::default());
    }
    shell.input(WindowInput::default());
    shell.click(FIELD);
    let preedit = |text: &str| WindowInput {
        ime: vec![ImeEvent::Preedit(text.into(), None)],
        ..WindowInput::default()
    };
    shell.input(preedit("한"));
    shell.input(WindowInput {
        ime: vec![
            ImeEvent::Preedit(String::new(), None),
            ImeEvent::Commit("한".into()),
        ],
        tab_key: Some(TabKey::New),
        ..WindowInput::default()
    });
    assert_eq!(shell.tabs.front().address_input, "");
    shell.key(TabKey::Previous);
    // Ended: the next one comes after it, not in its place.
    shell.input(preedit("글"));
    let page = shell.tabs.front();
    let frame = page.frames().find_map(|f| f.page).unwrap();
    let field = frame.focused_element().unwrap();
    let document = frame.parsed_document.borrow();
    let value = document
        .element_data(field)
        .unwrap()
        .attributes
        .get("value");
    assert_eq!(value.map(String::as_str), Some("한글"));
}

#[test]
fn there_is_a_most_tabs() {
    let mut shell = Shell::new("<p>1</p>");
    for _ in 1..MAX_TABS {
        assert!(shell.key(TabKey::New).switched);
    }
    assert!(!shell.key(TabKey::New).switched);
    assert_eq!(shell.tabs.count(), MAX_TABS);
    assert_eq!(shell.tabs.front().status_text, "20 tabs are open");
    shell.key(TabKey::Close);
    assert!(shell.key(TabKey::New).switched);
}

#[test]
fn a_tab_is_named_by_its_title_now_else_its_host() {
    let (port, _) = serve("<p>no title</p>");
    let mut shell = Shell::new(&listening("one"));
    shell.run("document.title = ' two\\n  words '");
    shell.key(TabKey::New);
    shell.typed(&format!("http://127.0.0.1:{port}/"));
    shell.input(WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    });
    for _ in 0..1000 {
        if !shell.tabs.front().has_pending_navigation() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        shell.input(WindowInput::default());
    }
    assert_eq!(shell.titles(), ["two words", "127.0.0.1"]);
}

#[test]
fn a_tab_laid_out_for_another_window_size_is_laid_out_again() {
    let page = "<html><body style='margin:0'><div id=d>x</div></body></html>";
    let mut shell = Shell::new(page);
    shell.key(TabKey::New);
    let mut input = WindowInput {
        tab_key: Some(TabKey::Nth(1)),
        ..WindowInput::default()
    };
    shell.tabs.route(&mut input, 500);
    let front = shell.tabs.front_mut();
    front.display_list(500, HEIGHT, &input);
    assert_eq!(
        front
            .js
            .execute("document.getElementById('d').clientWidth")
            .unwrap(),
        "500"
    );
}

#[test]
fn a_slow_request_in_a_new_tab_holds_up_no_frame() {
    // (`release` is never sent: whoever waits for `/late` waits long.)
    let (port, _release) =
        serve("<!DOCTYPE html><title>slow</title><script>fetch('/late');</script>");
    let mut shell = Shell::new("<p>1</p>");
    shell.key(TabKey::New);
    let started = std::time::Instant::now();
    shell.typed(&format!("http://127.0.0.1:{port}/"));
    shell.input(WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    });
    while shell.titles()[1] != "slow" && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    shell.key(TabKey::Previous);
    shell.key(TabKey::Next);
    assert_eq!(shell.titles()[1], "slow");
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Script moves of a tab to another site, `navigations` of them behind it.
fn leaves_by_script(owner: TabOwner, page: impl Fn(u16) -> String) -> bool {
    let (away, _) = serve("<title>away</title><p>away</p>");
    let (home, _) = serve("<p>home</p>");
    let mut shell = Shell::owned_by(owner, "<p>start</p>");
    shell.typed(&format!("http://127.0.0.1:{home}/"));
    shell.input(WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    });
    let at = |shell: &Shell, port: u16| {
        let url = shell.tabs.front().current_url.as_ref();
        url.is_some_and(|url| url.port == port)
    };
    let wait = |shell: &mut Shell, port: u16| {
        for _ in 0..200 {
            if at(shell, port) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
            shell.input(WindowInput::default());
        }
        false
    };
    assert!(wait(&mut shell, home));
    shell.show(&page(away));
    wait(&mut shell, away)
}

#[test]
fn a_script_may_leave_the_site_in_a_persons_tab_only() {
    let timer = |port: u16| {
        format!(
            "<html><body><a id=a href='http://127.0.0.1:{port}/'>go</a>\
             <script>setTimeout(() => document.getElementById('a').click(), 1)</script></body></html>"
        )
    };
    let form = |port: u16| {
        format!(
            "<html><body><form id=f method=post action='http://127.0.0.1:{port}/'></form>\
             <script>document.getElementById('f').submit()</script></body></html>"
        )
    };
    assert!(leaves_by_script(TabOwner::Person, timer));
    assert!(leaves_by_script(TabOwner::Person, form));
    assert!(!leaves_by_script(TabOwner::Agent, timer));
    assert!(!leaves_by_script(TabOwner::Agent, form));
}

#[test]
fn changing_tabs_is_no_act_on_the_page_left() {
    // An agent's page can't have the person's change of tabs send its form.
    let (away, _) = serve("<p>away</p>");
    let page = format!(
        "<html><body style='margin:0'><form id=f method=post action='http://127.0.0.1:{away}/'>\
         </form><div id=d style='height:300px'>x</div>\
         <script>const [f, d] = ['f', 'd'].map((i) => document.getElementById(i));\
         d.addEventListener('pointerleave', () => f.submit())</script></body></html>"
    );
    let mut shell = Shell::owned_by(TabOwner::Agent, "<p>start</p>");
    shell.show(&page);
    shell.press(BODY);
    shell.key(TabKey::New);
    shell.key(TabKey::Nth(1));
    let events = shell.tabs.front_mut().take_policy_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert!(!shell.tabs.front().has_pending_navigation());
}

/// Back and forward show the address of the page they show, not the one it
/// was left for.
#[test]
fn back_and_forward_show_the_pages_own_address() {
    fn settle(page: &mut BrowserState) {
        frame(page);
        let started = std::time::Instant::now();
        while page.has_pending_navigation() {
            assert!(started.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(5));
            frame(page);
        }
        frame(page);
    }
    fn act(page: &mut BrowserState, input: WindowInput) -> String {
        let _ = page.display_list(800, 600, &input);
        settle(page);
        page.address_input.clone()
    }
    let (port, _release) =
        serve("<body style='margin: 0'><a href='/b' style='display: block; height: 200px'>go</a>");
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let typed = |path: &str| WindowInput {
        focus_address_bar: true,
        typed: at(path),
        enter_pressed: true,
        ..WindowInput::default()
    };
    let link = || WindowInput {
        mouse_position: Some((50.0, CHROME_HEIGHT + 50.0)),
        left_mouse_pressed: true,
        ..WindowInput::default()
    };
    let back = || WindowInput {
        back_pressed: true,
        ..WindowInput::default()
    };
    let forward = || WindowInput {
        forward_pressed: true,
        ..WindowInput::default()
    };
    let mut page = tab(&Session::default(), None);
    assert_eq!(act(&mut page, typed("/a")), at("/a"));
    assert_eq!(act(&mut page, link()), at("/b"));
    assert_eq!(act(&mut page, typed("/c")), at("/c"));
    assert_eq!(act(&mut page, back()), at("/b"));
    assert_eq!(act(&mut page, back()), at("/a"));
    // The start page has no address.
    assert_eq!(act(&mut page, back()), "");
    for path in ["/a", "/b", "/c"] {
        assert_eq!(act(&mut page, forward()), at(path));
    }
    // Within a document too, also with the keys in the address bar.
    page.js
        .execute("history.pushState(null, '', '/c/2')")
        .unwrap();
    let typed = |text: &str| WindowInput {
        typed: text.into(),
        ..WindowInput::default()
    };
    let ime = |event| WindowInput {
        ime: vec![event],
        ..WindowInput::default()
    };
    let to_bar = WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    };
    act(&mut page, to_bar);
    assert_eq!(act(&mut page, typed("x")), "x");
    act(&mut page, ime(ImeEvent::Preedit("한".into(), None)));
    assert_eq!(act(&mut page, back()), at("/c"));
    // (The input method still commits it.)
    assert_eq!(act(&mut page, ime(ImeEvent::Commit("한".into()))), at("/c"));
    // What is typed on replaces it, to another document as well.
    assert_eq!(act(&mut page, ime(ImeEvent::Commit("한".into()))), "한");
    assert_eq!(act(&mut page, back()), at("/b"));
    assert_eq!(act(&mut page, typed("y")), "y");
}

/// What the input method had open where the text goes no more doesn't come
/// to what takes it now, and the window is told to start it over, once.
#[test]
fn a_composition_does_not_follow_the_text_elsewhere() {
    fn step(page: &mut BrowserState, input: WindowInput) -> bool {
        let _ = page.display_list(800, 600, &input);
        page.take_ime_request().restart
    }
    let ime = |events: &[ImeEvent]| WindowInput {
        ime: events.to_vec(),
        ..WindowInput::default()
    };
    let preedit = |text: &str| ime(&[ImeEvent::Preedit(text.into(), None)]);
    // As winit sends it.
    let commit = |text: &str| {
        ime(&[
            ImeEvent::Preedit(String::new(), None),
            ImeEvent::Commit(text.into()),
        ])
    };
    let back = || WindowInput {
        back_pressed: true,
        ..WindowInput::default()
    };
    let forward = || WindowInput {
        forward_pressed: true,
        ..WindowInput::default()
    };
    let to_bar = || WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    };
    let new_page = || {
        let mut page = tab(&Session::default(), None);
        page.current_url = Some(mb_page::net::Url::parse("http://a.test/").unwrap());
        page.js.set_location_url("http://a.test/");
        page.js
            .execute(
                "document.body.innerHTML = '<input id=i><input id=j>'; \
                 var i = document.getElementById('i'), j = document.getElementById('j'); \
                 history.pushState(null, '', '/2'); history.pushState(null, '', '/3');",
            )
            .unwrap();
        frame(&mut page);
        page
    };
    let run = |page: &mut BrowserState, script: &str| page.js.execute(script).unwrap();

    // Back and forward, with the keys in the address bar.
    let mut page = new_page();
    step(&mut page, to_bar());
    for (go, address) in [(back(), "/2"), (forward(), "/3")] {
        let address = format!("http://a.test{address}");
        assert!(!step(&mut page, preedit("한")));
        assert!(step(&mut page, go));
        assert!(!step(&mut page, commit("한")));
        assert_eq!(page.address_input, address);
        // The next composition is its own, that text too.
        assert!(!step(&mut page, preedit("한")));
        assert!(!step(&mut page, commit("한")));
        assert_eq!(page.address_input, "한");
        step(&mut page, to_bar());
    }
    // Composed and left in one frame; an end that comes in two.
    let mut left = back();
    left.ime = vec![ImeEvent::Preedit("글".into(), None)];
    assert!(step(&mut page, left));
    assert!(!step(&mut page, preedit("")));
    assert!(!step(&mut page, ime(&[ImeEvent::Commit("글".into())])));
    assert_eq!(page.address_input, "http://a.test/2");
    // Committed first, or with it: nothing is left open.
    assert!(!step(&mut page, preedit("한")));
    let mut done = back();
    done.ime = commit("한").ime;
    assert!(!step(&mut page, done));
    assert_eq!(page.address_input, "http://a.test/");
    // Nowhere to go: it goes on.
    assert!(!step(&mut page, preedit("하")));
    assert!(!step(&mut page, back()));
    assert!(!step(&mut page, commit("한")));
    assert_eq!(page.address_input, "한");

    // From a field to another, by a script and to the address bar.
    let mut page = new_page();
    page.js.execute("i.focus()").unwrap();
    frame(&mut page);
    page.address_bar_focused = false;
    assert!(!step(&mut page, preedit("한")));
    // Back within the document leaves it where it is.
    assert!(!step(&mut page, back()));
    page.js.execute("setTimeout(() => j.focus(), 0)").unwrap();
    std::thread::sleep(Duration::from_millis(5));
    assert!(step(&mut page, WindowInput::default()));
    assert!(!step(&mut page, commit("한")));
    assert_eq!(run(&mut page, "i.value + '|' + j.value"), "\"한|\"");
    assert!(!step(&mut page, preedit("글")));
    assert!(step(&mut page, to_bar()));
    let address = page.address_input.clone();
    assert!(!step(&mut page, commit("글")));
    assert_eq!(page.address_input, address);
    assert_eq!(run(&mut page, "i.value + '|' + j.value"), "\"한|글\"");

    // To the bar in the very frame that commits it: from a field, and in the
    // bar, all of which is selected now.
    let mut page = new_page();
    page.js.execute("i.focus()").unwrap();
    frame(&mut page);
    page.address_bar_focused = false;
    let mut to_bar_late = to_bar();
    to_bar_late.ime = commit("한").ime;
    for typed in ["", "한"] {
        assert!(!step(&mut page, preedit("한")));
        let before = page.address_input.clone();
        assert!(!step(&mut page, to_bar_late.clone()));
        assert_eq!(page.address_input, before);
        assert!(page.address_bar_selected);
        assert_eq!(before.ends_with('한'), !typed.is_empty());
    }

    // The input method goes on until it is started over: `frame` here is the
    // agent's, before the window has said so.
    let mut page = new_page();
    page.js.execute("i.focus()").unwrap();
    frame(&mut page);
    page.address_bar_focused = false;
    for (go_on, then) in [(false, "ㄱ"), (true, "ㄴ")] {
        page.js
            .execute("i.focus(), i.value = j.value = ''")
            .unwrap();
        frame(&mut page);
        assert!(!step(&mut page, preedit("하")));
        page.js.execute("j.focus()").unwrap();
        frame(&mut page);
        if go_on {
            assert!(step(&mut page, preedit("한")));
            assert_eq!(run(&mut page, "j.value"), "\"\"");
            // Started over: this is another.
            assert!(!step(&mut page, preedit(then)));
        } else {
            let mut events = ime(&[ImeEvent::Preedit("한".into(), None)]);
            events.ime.extend(commit("한").ime);
            events.ime.extend(preedit(then).ime);
            assert!(!step(&mut page, events));
        }
        assert_eq!(
            run(&mut page, "i.value + '|' + j.value"),
            format!("\"하|{then}\"")
        );
        assert!(!step(&mut page, commit(then)));
    }

    // It ended where it was: coming back, what is typed goes after it.
    let mut page = new_page();
    page.js
        .execute(
            "var heard = []; for (const t of ['compositionstart', 'compositionend']) \
             i.addEventListener(t, e => heard.push(t.slice(11) + e.data)); i.focus()",
        )
        .unwrap();
    frame(&mut page);
    page.address_bar_focused = false;
    let mut want = String::new();
    for leave in ["i.blur()", "j.focus()", ""] {
        assert!(!step(&mut page, preedit("한")));
        let left = if leave.is_empty() {
            step(&mut page, to_bar())
        } else {
            page.js.execute(leave).unwrap();
            step(&mut page, WindowInput::default())
        };
        assert!(left, "{leave}");
        assert!(!step(&mut page, ime(&[ImeEvent::Disabled])));
        page.js.execute("i.focus()").unwrap();
        page.address_bar_focused = false;
        frame(&mut page);
        assert!(!step(&mut page, preedit("가")));
        assert!(!step(&mut page, commit("가")));
        want.push_str("한가");
        assert_eq!(run(&mut page, "i.value"), format!("\"{want}\""), "{leave}");
    }
    // (The empty preedit before the commit ends one of its own.)
    let heard = "start,end한,start,end,start,end가".to_string();
    let heard = [heard.as_str(); 3].join(",");
    assert_eq!(run(&mut page, "heard.join()"), format!("\"{heard}\""));

    // Nor to the tab the person goes to, when the agent took the text
    // elsewhere and the window has yet to hear of it.
    for go_on in [false, true] {
        let mut tabs = Tabs::beside_agent(agent_tab(&Session::default()), true, agent_tab);
        let turn = |tabs: &mut Tabs, mut input: WindowInput| {
            tabs.route(&mut input, WIDTH);
            tabs.frame((WIDTH, 600), 0, &input, &mut |_| {})
        };
        install(tabs.front_mut(), "<input id=i><input id=j>");
        run(
            tabs.front_mut(),
            "var i = document.getElementById('i'), j = document.getElementById('j'); i.focus()",
        );
        turn(&mut tabs, WindowInput::default());
        tabs.front_mut().address_bar_focused = false;
        turn(&mut tabs, preedit("한"));
        assert_eq!(run(tabs.front_mut(), "i.value"), "\"한\"");
        run(tabs.front_mut(), "j.focus()");
        frame(tabs.front_mut());
        let mut new_tab = if go_on {
            preedit("한글")
        } else {
            commit("한")
        };
        new_tab.tab_key = Some(TabKey::New);
        turn(&mut tabs, new_tab);
        assert!(!tabs.agent_in_front());
        assert_eq!(tabs.front().address_input, "", "{go_on}");
    }
}

/// A load that fails leaves what is being composed in the address bar.
#[test]
fn a_failed_load_does_not_end_a_composition() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (hang_up, when) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let connection = listener.accept();
        let _ = when.recv();
        drop((connection, listener));
    });
    let mut page = tab(&Session::default(), None);
    let mut step = |input: WindowInput| {
        let _ = page.display_list(800, 600, &input);
        (
            page.has_pending_navigation(),
            page.take_ime_request().restart,
            page.address_input.clone(),
        )
    };
    let preedit = |text: &str| WindowInput {
        ime: vec![ImeEvent::Preedit(text.into(), None)],
        ..WindowInput::default()
    };
    step(WindowInput {
        focus_address_bar: true,
        typed: format!("http://127.0.0.1:{port}/"),
        enter_pressed: true,
        ..WindowInput::default()
    });
    step(WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    });
    assert_eq!(step(preedit("하")), (true, false, "하".into()));
    hang_up.send(()).unwrap();
    let started = std::time::Instant::now();
    loop {
        let (loading, restart, address) = step(WindowInput::default());
        assert!(!restart);
        assert_eq!(address, "하");
        if !loading {
            break;
        }
        assert!(started.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(step(preedit("한")), (false, false, "한".into()));
}

#[test]
fn the_agents_tab_has_no_close_button_and_is_not_counted_with_the_persons() {
    let mut shell = Shell {
        tabs: Tabs::beside_agent(agent_tab(&Session::default()), false, agent_tab),
        pointer: None,
    };
    shell.show("<p>Work</p>");
    // Where its `×` would be is the tab itself.
    let close = middle(close_rect(WIDTH as f32, 1, 0, 0).unwrap());
    assert!(!shell.click(close).close_window);
    for _ in 0..MAX_TABS + 2 {
        shell.key(TabKey::New);
    }
    assert_eq!(shell.tabs.count(), MAX_TABS + 1);
    // The person's close; the last one left is the agent's.
    for _ in 0..MAX_TABS + 2 {
        shell.key(TabKey::Last);
        assert!(!shell.key(TabKey::Close).close_window);
    }
    assert_eq!((shell.tabs.count(), shell.tabs.agent_in_front()), (1, true));
}

#[test]
fn the_agents_tab_has_its_dot_in_front_and_behind() {
    let mut tabs = Tabs::beside_agent(agent_tab(&Session::default()), false, agent_tab);
    let dots = |tabs: &mut Tabs, tab_key| {
        let mut input = WindowInput {
            tab_key,
            ..WindowInput::default()
        };
        tabs.route(&mut input, WIDTH);
        let mut dots = 0;
        tabs.frame((WIDTH, 600), 0, &input, &mut |scene| {
            let commands = scene.clone().into_commands();
            let dot = |c: &&DisplayCommand| {
                matches!(c, DisplayCommand::RoundedRect(color, r, _)
                if *color == palette::agent() && r.y < 44.0 && r.width == r.height)
            };
            dots = commands.iter().filter(dot).count();
        });
        dots
    };
    assert_eq!(dots(&mut tabs, None), 1);
    assert_eq!(dots(&mut tabs, Some(TabKey::New)), 1);
    assert_eq!(dots(&mut tabs, Some(TabKey::Nth(1))), 1);
}

#[test]
fn the_number_of_a_folded_strip_leads_to_the_tab_that_asks() {
    let mut shell = Shell {
        tabs: Tabs::beside_agent(agent_tab(&Session::default()), false, agent_tab),
        pointer: None,
    };
    let reserved = 420.0;
    shell.tabs.set_extras(ChromeExtras {
        strip_reserved: reserved,
        ..ChromeExtras::default()
    });
    let number = middle(folded_rects(WIDTH as f32, reserved).1);
    // With one tab it is the `+`.
    shell.click(number);
    shell.key(TabKey::New);
    assert_eq!((shell.tabs.count(), shell.tabs.front_index()), (3, 2));
    shell.key(TabKey::Nth(2));
    shell.click(number);
    assert_eq!(shell.tabs.front_index(), 2, "the next one");
    shell.key(TabKey::Nth(2));
    shell.tabs.set_agent_asks(shell.tabs.used_tab());
    shell.click(number);
    assert!(shell.tabs.agent_in_front());
    shell.click(number);
    assert_eq!(shell.tabs.front_index(), 1, "it is there already");
}
