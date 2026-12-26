//! What goes on in a tab behind another (docs/tabs.md "뒤에 있는 탭"): the
//! window's clock is the test's, the pages' timers run by the real one.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mb_page::input::{TabKey, WindowInput};
use mb_page::render::DisplayCommand;
use mb_page::state::{BrowserState, Session, Shown, StartOptions, TabOwner, Tabs, start_state};

fn new_page(session: &Session) -> BrowserState {
    start_state(
        None,
        StartOptions {
            progressive: true,
            session: session.clone(),
            owner: TabOwner::Person,
            ..StartOptions::default()
        },
    )
}

struct Shell {
    tabs: Tabs,
    clock_ms: u64,
    size: (usize, usize),
    wakes: Arc<AtomicUsize>,
}

impl Shell {
    /// Two tabs: `html` in the first, which is behind.
    fn behind(html: &str) -> Self {
        let mut shell = Self::new(html);
        shell.key(TabKey::New);
        shell
    }

    /// One tab with `html`.
    fn new(html: &str) -> Self {
        let mut shell = Self {
            tabs: Tabs::new(new_page(&Session::default()), new_page),
            clock_ms: 0,
            size: (800, 600),
            wakes: Arc::default(),
        };
        let wakes = shell.wakes.clone();
        shell.tabs.session().set_wake(Arc::new(move || {
            wakes.fetch_add(1, Ordering::SeqCst);
        }));
        shell
            .tabs
            .front_mut()
            .install_document(html.into(), String::new(), HashMap::new());
        shell.frame();
        shell
    }

    /// A frame as the window makes it.
    fn input(&mut self, mut input: WindowInput) -> Shown {
        self.tabs.route(&mut input, self.size.0);
        let shown = self
            .tabs
            .frame(self.size, self.clock_ms, &input, &mut |_| {});
        assert!(!shown.crashed);
        self.tabs.run_behind(self.size);
        shown
    }

    fn frame(&mut self) {
        self.input(WindowInput::default());
    }

    /// A frame `ms` later by the window's clock, and enough by the pages' for
    /// the timers here to be due once.
    fn later(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(25));
        self.clock_ms += ms;
        self.frame();
    }

    fn key(&mut self, key: TabKey) {
        self.input(WindowInput {
            tab_key: Some(key),
            ..WindowInput::default()
        });
    }

    fn go(&mut self, url: &str) {
        self.input(WindowInput {
            focus_address_bar: true,
            ..WindowInput::default()
        });
        self.input(WindowInput {
            typed: url.into(),
            enter_pressed: true,
            ..WindowInput::default()
        });
    }

    fn wakes(&self) -> usize {
        self.wakes.load(Ordering::SeqCst)
    }

    /// Frames in the same second until the hook has rung since `before`.
    fn woken(&mut self, before: usize) {
        for _ in 0..1000 {
            if self.wakes() > before {
                return self.frame();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nobody woke the window");
    }

    /// What `script` is in the first tab, shown again for it.
    fn first(&mut self, script: &str) -> String {
        self.key(TabKey::Nth(1));
        self.tabs.front_mut().js.execute(script).unwrap()
    }

    /// What the first tab is named by now, whether a frame has drawn it yet
    /// or not.
    fn name(&mut self) -> String {
        let scene = self
            .tabs
            .front_mut()
            .display_list(800, 600, &WindowInput::default());
        let titles = scene.into_iter().filter_map(|command| match command {
            DisplayCommand::Text(text) if text.y < 44.0 && text.font_size == 13.0 => {
                Some(text.text)
            }
            _ => None,
        });
        titles.into_iter().next().unwrap()
    }
}

/// Answers each request with `body`, once told to.
fn serve(body: &'static str) -> (String, Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release, gate): (_, Receiver<()>) = channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = gate.recv();
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let _ = write!(
                stream,
                "{head}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (format!("http://127.0.0.1:{port}/"), release)
}

/// Counts in the title.
const TICKING: &str = "<html><head><title>0</title></head><body><script>\
    let n = 0, frames = 0;\
    setInterval(() => document.title = ++n, 20);\
    const next = () => { frames++; requestAnimationFrame(next) }; next();\
    </script></body></html>";

#[test]
fn a_timer_behind_runs_once_a_second_and_animation_frames_wait() {
    let mut shell = Shell::new(TICKING);
    shell.later(0);
    let count = |shell: &mut Shell| shell.name().parse::<u32>().unwrap();
    let frames = shell.tabs.front_mut().js.execute("frames").unwrap();
    shell.key(TabKey::New);
    let before = count(&mut shell);
    for _ in 0..5 {
        shell.later(199);
    }
    assert_eq!(count(&mut shell), before);
    for more in 1..=3 {
        shell.later(5);
        assert_eq!(count(&mut shell), before + more);
        shell.later(400);
        shell.later(400);
        assert_eq!(count(&mut shell), before + more);
        shell.clock_ms += 195;
    }
    shell.key(TabKey::Nth(1));
    // The frame it is shown in has one.
    let shown: u32 = shell
        .tabs
        .front_mut()
        .js
        .execute("frames")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(shown, frames.parse::<u32>().unwrap() + 1);
}

#[test]
fn the_window_wakes_for_a_tab_behind_only_when_it_has_something_to_do() {
    let mut shell = Shell::behind("<p>still</p>");
    shell.later(1000);
    assert_eq!(shell.tabs.next_behind(), None);
    let mut shell = Shell::behind("<script>setTimeout(() => 0, 60000)</script>");
    shell.later(1000);
    let next = shell.tabs.next_behind().unwrap();
    assert!(next > Duration::from_secs(50), "{next:?}");
    let mut shell = Shell::behind("<script>setInterval(() => 0, 10)</script>");
    shell.later(1300);
    assert_eq!(shell.tabs.next_behind(), Some(Duration::from_millis(700)));
    // Its new name is to be drawn.
    let mut shell = Shell::behind(TICKING);
    let before = shell.wakes();
    shell.later(1000);
    assert_eq!(shell.wakes(), before + 1);
}

#[test]
fn a_page_hears_that_it_is_hidden_and_shown() {
    let mut shell = Shell::behind(
        "<html><body><script>window.heard = [];\
         const hear = (who) => heard.push(`${who} ${document.hidden} ${document.visibilityState}`);\
         document.addEventListener('visibilitychange', () => hear('document'));\
         window.addEventListener('visibilitychange', () => hear('window'));\
         document.onvisibilitychange = () => hear('handler');\
         hear('start');</script></body></html>",
    );
    assert_eq!(
        shell.first("heard.join()"),
        "\"start false visible,document true hidden,handler true hidden,window true hidden,\
         document false visible,handler false visible,window false visible\""
    );
}

#[test]
fn a_load_lands_behind_at_once_in_the_windows_size() {
    let (url, release) = serve(
        "<html><head><title>landed</title></head><body style='margin:0'><div id=d>x</div>\
         <script>const d = document.getElementById('d');\
         window.at = [document.hidden, innerWidth];\
         setTimeout(() => at.push(d.clientWidth), 100)</script></body></html>",
    );
    let mut shell = Shell::new("<p>first</p>");
    shell.go(&url);
    shell.key(TabKey::New);
    shell.size = (500, 600);
    let before = shell.wakes();
    release.send(()).unwrap();
    // (Its new name rings too: that frame draws it.)
    shell.woken(before);
    shell.frame();
    assert_eq!(shell.name(), "landed");
    std::thread::sleep(Duration::from_millis(100));
    shell.later(1000);
    assert_eq!(shell.first("at.join()"), "\"true,500,500\"");
}

#[test]
fn an_answer_to_a_page_behind_comes_with_its_next_second() {
    let (url, release) = serve("answer");
    let mut shell = Shell::behind(&format!(
        "<html><head><title>asking</title></head><body><script>\
         fetch('{url}', {{mode: 'no-cors'}}).then(() => document.title = 'answered')\
         .catch(() => document.title = 'failed')</script></body></html>"
    ));
    shell.later(1000);
    assert_eq!(shell.tabs.next_behind(), None);
    let before = shell.wakes();
    release.send(()).unwrap();
    shell.woken(before);
    assert_eq!(shell.name(), "asking");
    let next = shell.tabs.next_behind().unwrap();
    assert_eq!(next, Duration::from_secs(1));
    shell.later(1000);
    assert_ne!(shell.name(), "asking");
}

#[test]
fn a_page_is_laid_out_for_the_window_before_it_hears_that_it_is_shown() {
    let mut shell = Shell::behind(
        "<html><body style='margin:0'><div id=d>x</div><script>window.widths = [];\
         const d = document.getElementById('d');\
         document.addEventListener('visibilitychange', () => widths.push(d.clientWidth));\
         </script></body></html>",
    );
    shell.size = (500, 600);
    shell.later(1000);
    assert_eq!(shell.first("widths.join()"), "\"800,500\"");
}

#[test]
fn a_page_behind_reads_the_sizes_of_what_it_changed() {
    let mut shell = Shell::behind(
        "<html><body style='margin:0'><div id=d>x</div><script>window.widths = [];\
         const d = document.getElementById('d');\
         setInterval(() => { if (document.hidden) { widths.push(d.clientWidth);\
           d.style.width = (100 + widths.length) + 'px' } }, 20);</script></body></html>",
    );
    for _ in 0..3 {
        shell.later(1000);
    }
    // (How often it ran as the tabs changed, before a layout, is not the
    // point.)
    assert_eq!(
        shell.first("widths.slice(-2).map(w => w - 100 - widths.length).join()"),
        "\"-2,-1\""
    );
}

#[test]
fn a_page_that_lands_behind_under_the_same_name_has_its_timers_counted() {
    let page = "<html><head><title>same</title></head><script>\
        setTimeout(() => 0, 60000)</script></html>";
    let (url, release) = serve(page);
    let mut shell = Shell::new("<html><head><title>same</title></head></html>");
    shell.go(&url);
    shell.key(TabKey::New);
    shell.later(1000);
    assert_eq!(shell.tabs.next_behind(), None);
    let before = shell.wakes();
    release.send(()).unwrap();
    // The window asked before the page was in, and sleeps.
    shell.woken(before);
    assert!(shell.tabs.next_behind().is_some());
    assert_eq!(shell.wakes(), before + 2);
}

#[test]
fn a_tab_behind_a_slow_one_has_its_turn() {
    let mut shell = Shell::new(
        "<script>setInterval(() => { const t = Date.now();\
         while (Date.now() - t < 12); }, 20)</script>",
    );
    shell.key(TabKey::New);
    shell.tabs.front_mut().install_document(
        "<script>let n = 0; setInterval(() => n++, 20)</script>".into(),
        String::new(),
        HashMap::new(),
    );
    shell.key(TabKey::New);
    // Every frame comes when the slow one is due again.
    for _ in 0..6 {
        shell.later(1000);
    }
    shell.key(TabKey::Nth(2));
    let n = shell.tabs.front_mut().js.execute("n").unwrap();
    assert!(n.parse::<u32>().unwrap() >= 3, "{n}");
}

#[test]
fn a_page_left_after_a_long_rest_waits_for_the_next_second_too() {
    let mut shell = Shell::new(
        "<html><head><title>shown</title></head><script>\
         document.onvisibilitychange = () => queueMicrotask(() =>\
           setTimeout(() => document.title = 'left', 1))</script></html>",
    );
    // The window slept since its last frame.
    shell.clock_ms = 5300;
    shell.key(TabKey::New);
    std::thread::sleep(Duration::from_millis(5));
    shell.frame();
    assert_eq!(shell.name(), "shown");
    assert_eq!(shell.tabs.next_behind(), Some(Duration::from_millis(700)));
    shell.later(700);
    assert_eq!(shell.name(), "left");
}

#[test]
fn nothing_is_hovered_in_a_page_behind() {
    let page = "<html><head><title>page</title><style>body, p { margin: 0 }\
        p { width: 100px; height: 50px } p:hover { width: 300px }</style></head>\
        <body><p id=p>x</p><script>window.widths = [];\
        setInterval(() => { if (document.hidden)\
          widths.push(document.getElementById('p').clientWidth) }, 20)</script></body></html>";
    let (url, release) = serve(page);
    let mut shell = Shell::new(page);
    let hover = |tab_key| WindowInput {
        mouse_position: Some((20.0, 92.0 + 20.0)),
        tab_key,
        ..WindowInput::default()
    };
    shell.input(hover(None));
    shell.input(hover(None));
    let width = "document.getElementById('p').clientWidth";
    assert_eq!(shell.tabs.front_mut().js.execute(width).unwrap(), "300");
    shell.input(hover(Some(TabKey::New)));
    // The first of these is what lays it out behind.
    for _ in 0..3 {
        shell.later(1000);
    }
    assert_eq!(shell.first("widths.slice(1).join()"), "\"100,100\"");
    // Another document, asked for while the pointer is there.
    shell.go(&url);
    shell.input(hover(None));
    shell.input(hover(Some(TabKey::Nth(2))));
    let before = shell.wakes();
    release.send(()).unwrap();
    shell.woken(before);
    for _ in 0..3 {
        shell.later(1000);
    }
    let widths = shell.first("widths.join()");
    assert!(
        widths.contains("100,100") && !widths.contains("300"),
        "{widths}"
    );
}

/// A server of `/p` (`page`) and anything else, and what was asked for.
fn site(page: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or("").to_string();
            let body = if path == "/p" {
                page
            } else {
                "<title>other</title>"
            };
            log.lock().unwrap().push(path);
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let _ = write!(
                stream,
                "{head}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (format!("http://127.0.0.1:{port}/p"), asked)
}

#[test]
fn a_page_that_landed_behind_sends_its_forms_to_its_frame() {
    let (url, asked) = site(
        "<html><head><title>page</title></head><body>\
         <iframe name=f src=/f width=300 height=200></iframe>\
         <form action=/s target=f><input name=n></form><script>\
         let n = 0; setInterval(() => { if (n < 3) {\
           document.querySelector('input').value = ++n;\
           document.querySelector('form').submit() } }, 60)</script></body></html>",
    );
    let mut shell = Shell::new("<p>first</p>");
    shell.go(&url);
    shell.key(TabKey::New);
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(50));
        shell.later(1000);
    }
    assert_eq!(
        *asked.lock().unwrap(),
        ["/p", "/f", "/s?n=1", "/s?n=2", "/s?n=3"]
    );
    assert_eq!(shell.name(), "page");
}

#[test]
fn a_page_that_is_back_shows_what_is_under_the_pointer() {
    let mut shell = Shell::new(
        "<html><head><style>body, p { margin: 0 } p { height: 50px }\
         p:hover { background: #f00 }</style></head><body><p>x</p></body></html>",
    );
    let hover = |tab_key| WindowInput {
        mouse_position: Some((20.0, 92.0 + 20.0)),
        tab_key,
        ..WindowInput::default()
    };
    shell.input(hover(None));
    assert_ne!(shell.input(hover(None)).next, Some(Duration::ZERO));
    shell.input(hover(Some(TabKey::New)));
    // Its first frame finds the element, the next one paints it.
    let back = shell.input(hover(Some(TabKey::Nth(1))));
    assert_eq!(back.next, Some(Duration::ZERO));
    assert_ne!(shell.input(hover(None)).next, Some(Duration::ZERO));
}
