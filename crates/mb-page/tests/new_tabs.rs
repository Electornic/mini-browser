//! Links and forms for a new tab, and `window.open` (docs/tabs.md "새 탭
//! 링크와 window.open").

#[path = "new_tabs/messages.rs"]
mod messages;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::input::{ImeEvent, TabKey, WindowInput};
use mb_page::net::Url;
use mb_page::render::DisplayCommand;
use mb_page::resource::LoadedImage;
use mb_page::state::{BrowserState, Session, StartOptions, TabOwner, Tabs, start_state};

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

/// Serves pages by path: `/a?x` as "a"; every page says its name in its
/// title. What was asked for, with the form body.
struct Site {
    base: String,
    asked: Arc<Mutex<Vec<String>>>,
}

fn site(pages: &[(&str, &str, &str)]) -> Site {
    let pages: Vec<(String, String, String)> = pages
        .iter()
        .map(|(path, headers, body)| (path.to_string(), headers.to_string(), body.to_string()))
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let request = read_request(&mut stream);
            let mut line = request.split(' ');
            let (method, path) = (line.next().unwrap_or(""), line.next().unwrap_or(""));
            let body = request.split("\r\n\r\n").nth(1).unwrap_or("");
            let entry = if method == "POST" {
                format!("POST {path} {body}")
            } else {
                path.to_string()
            };
            if path != "/favicon.ico" {
                log.lock().unwrap().push(entry);
            }
            let name = path.trim_start_matches('/').split('?').next().unwrap();
            let page = pages.iter().find(|(p, _, _)| p == name);
            let (headers, body) = page.map_or(("", ""), |(_, h, b)| (h.as_str(), b.as_str()));
            let page =
                format!("<html><head><title>{name}</title></head><body>{body}</body></html>");
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n{headers}\
                 Content-Length: {}\r\n\r\n{page}",
                page.len()
            );
        }
    });
    Site { base, asked }
}

/// The whole request, its body too.
fn read_request(stream: &mut impl Read) -> String {
    let (mut request, mut part) = (String::new(), [0; 8192]);
    loop {
        let read = stream.read(&mut part).unwrap_or(0);
        request.push_str(&String::from_utf8_lossy(&part[..read]));
        let body = request.split_once("\r\n\r\n");
        let length = request.to_ascii_lowercase();
        let length = length.split_once("content-length: ").map_or(0, |(_, l)| {
            l.split("\r\n").next().unwrap().parse::<usize>().unwrap()
        });
        if read == 0 || body.is_some_and(|(_, body)| body.len() >= length) {
            return request;
        }
    }
}

struct Shell {
    tabs: Tabs,
    clock_ms: u64,
    size: (usize, usize),
}

impl Shell {
    /// A tab at `/{page}` of `site`.
    fn at(site: &Site, page: &str) -> Self {
        let mut shell = Self {
            tabs: Tabs::new(new_page(&Session::default()), new_page),
            clock_ms: 0,
            size: (800, 600),
        };
        shell.go(&format!("{}/{page}", site.base));
        shell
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
        self.settle();
    }

    /// A frame as the window makes it, a second after the last.
    fn input(&mut self, mut input: WindowInput) {
        self.clock_ms += 1000;
        self.tabs.route(&mut input, self.size.0);
        let shown = self
            .tabs
            .frame(self.size, self.clock_ms, &input, &mut |_| {});
        assert!(!shown.crashed);
        self.tabs.run_behind(self.size);
    }

    fn frame(&mut self) {
        self.input(WindowInput::default());
    }

    fn key(&mut self, key: TabKey) {
        self.input(WindowInput {
            tab_key: Some(key),
            ..WindowInput::default()
        });
    }

    /// Frames until nothing has loaded for a while.
    fn settle(&mut self) {
        let mut quiet = Instant::now();
        while quiet.elapsed() < Duration::from_millis(60) {
            let before = self.shown();
            self.frame();
            if self.shown() != before || self.titles().iter().any(|t| t == "127.0.0.1") {
                quiet = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The tabs come to be `shown` (a page behind may take its time to).
    fn wait_for(&mut self, shown: &str) {
        for _ in 0..400 {
            if self.shown() == shown {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.frame();
        }
        assert_eq!(self.shown(), shown);
    }

    /// Click the first text that reads `text`.
    fn click(&mut self, text: &str) {
        self.click_with(text, WindowInput::default());
    }

    fn click_with(&mut self, text: &str, with: WindowInput) {
        let at = self.place(text);
        self.click_at(at, with);
    }

    fn click_at(&mut self, at: (f32, f32), with: WindowInput) {
        for (pressed, held) in [(true, true), (false, false)] {
            self.input(WindowInput {
                mouse_position: Some(at),
                left_mouse_pressed: pressed,
                left_mouse_held: held,
                ..with.clone()
            });
        }
        self.settle();
    }

    /// Where `text` is on the page, once it is there.
    fn place(&mut self, text: &str) -> (f32, f32) {
        for _ in 0..400 {
            if let Some(at) = self.find(text) {
                return at;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.frame();
        }
        panic!("no {text:?} on the page");
    }

    /// The first text in the page's only frame, once that has loaded.
    fn place_of_frame(&mut self) -> (f32, f32) {
        for _ in 0..400 {
            let mut frames = self.tabs.front().frames();
            if frames.next().is_some_and(|frame| frame.page.is_some()) {
                drop(frames);
                self.frame();
                break;
            }
            drop(frames);
            std::thread::sleep(Duration::from_millis(5));
            self.frame();
        }
        (30.0, CHROME_HEIGHT + 38.0)
    }

    fn find(&mut self, text: &str) -> Option<(f32, f32)> {
        let scene = self
            .tabs
            .front_mut()
            .display_list(800, 600, &WindowInput::default());
        scene.iter().find_map(|command| match command {
            DisplayCommand::Text(t) if t.y > CHROME_HEIGHT && t.text.contains(text) => {
                Some((t.x + 4.0, t.y + 6.0))
            }
            _ => None,
        })
    }

    fn titles(&mut self) -> Vec<String> {
        let scene = self
            .tabs
            .front_mut()
            .display_list(3000, 600, &WindowInput::default());
        let titles = scene.into_iter().filter_map(|command| match command {
            DisplayCommand::Text(text) if text.y < 44.0 && text.font_size == 13.0 => {
                Some(text.text)
            }
            _ => None,
        });
        titles.collect()
    }

    /// The tabs' titles, the front one in brackets.
    fn shown(&mut self) -> String {
        let front = self.tabs.front_index();
        let titles = self.titles().into_iter().enumerate();
        let titles = titles.map(|(i, t)| if i == front { format!("[{t}]") } else { t });
        titles.collect::<Vec<_>>().join(" ")
    }

    fn js(&mut self, script: &str) -> String {
        let value = self.tabs.front_mut().js.execute(script).unwrap();
        value.trim_matches('"').to_string()
    }
}

#[test]
fn a_link_for_a_new_tab_opens_one_in_front() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b target=_blank>blank</a></p><p><a href=/c>here</a></p>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("blank");
    assert_eq!(shell.shown(), "a [b]");
    // Nothing to go back to, and no way to the page it came from.
    assert!(shell.tabs.front_mut().back_stack.is_empty());
    assert_eq!(shell.js("'' + window.opener"), "null");
    // Closed, the page that opened it is there again.
    shell.key(TabKey::Close);
    assert_eq!(shell.shown(), "[a]");
    shell.click("here");
    assert_eq!(shell.shown(), "[c]");
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/b", "/c"]);
}

#[test]
fn a_link_with_cmd_or_the_middle_button_opens_behind() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b>plain</a></p><p><a href=/c id=c>routed</a></p><script>\
         window.seen = [];\
         document.getElementById('c').onclick = e => {\
           if (e.metaKey || e.ctrlKey) return; e.preventDefault(); seen.push('routed') };\
         document.addEventListener('auxclick', e => seen.push('aux' + e.button))</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    let command = WindowInput {
        command_held: true,
        ..WindowInput::default()
    };
    shell.click_with("plain", command.clone());
    assert_eq!(shell.shown(), "[a] b");
    shell.click_with("routed", command);
    assert_eq!(shell.shown(), "[a] b c");
    let at = shell.place("plain");
    shell.input(WindowInput {
        mouse_position: Some(at),
        middle_clicked: true,
        ..WindowInput::default()
    });
    shell.settle();
    assert_eq!(shell.shown(), "[a] b c b");
    assert_eq!(shell.js("seen.join()"), "aux1");
}

#[test]
fn a_named_target_is_used_again() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b target=help>one</a></p><p><a href=/c target=help>two</a></p>\
         <p><a href=/b target=help rel=noopener>three</a></p>\
         <p><a href=/d target=_new>four</a></p><p><a href=/e target=_new>five</a></p>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("one");
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    shell.click("two");
    assert_eq!(shell.shown(), "a [c]");
    // There is one to use, so `noopener` makes no other.
    shell.key(TabKey::Nth(1));
    shell.click("three");
    assert_eq!(shell.shown(), "a [b]");
    // `_new` is no keyword, only a name.
    for (link, shown) in [("four", "a b [d]"), ("five", "a b [e]")] {
        shell.key(TabKey::Nth(1));
        shell.click(link);
        assert_eq!(shell.shown(), shown);
    }
}

#[test]
fn a_script_opens_a_tab_only_with_a_press_and_one_with_each() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=b>open</button></p><script>\
         window.early = window.open('/b');\
         document.getElementById('b').onclick = () => {\
           window.got = [window.open('/c'), window.open('/d')] }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(shell.js("'' + early"), "null");
    shell.click("open");
    assert_eq!(shell.shown(), "a [c]");
    shell.key(TabKey::Nth(1));
    assert_eq!(
        shell.js("[typeof got[0], got[0].closed, got[1]].join()"),
        "object,false,"
    );
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/c"]);
    // Gone once its tab is.
    shell.key(TabKey::Nth(2));
    shell.key(TabKey::Close);
    assert_eq!(shell.js("got[0].closed"), "true");
}

#[test]
fn a_page_can_send_on_and_close_what_it_opened() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>open</button></p><p><button id=c>shut</button></p><script>\
         document.getElementById('o').onclick = () => {\
           window.w = window.open('', 'pop'); w.opener = null;\
           w.location = '/loading'; w.moveTo(0, 0); w.location.href = '/b' };\
         document.getElementById('c').onclick = () => {\
           for (let i = 0; i < 99; i++) w.focus(); w.close() }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    // Of two the later goes, though the first was on its way.
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    shell.click("shut");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(shell.js("w.closed"), "true");
}

#[test]
fn a_form_is_sent_into_the_window_its_page_opened_for_it() {
    // How card payments and identity checks do it.
    let form = "<form id=f action=/pay method=post target=pop><input name=n value=1>";
    for (case, page) in [
        (
            "submit()",
            format!(
                "{form}</form><p><button id=o>pay</button></p><script>\
                 document.getElementById('o').onclick = () => {{\
                   window.w = window.open('', 'pop', 'width=400');\
                   document.getElementById('f').submit() }}</script>"
            ),
        ),
        (
            "onsubmit",
            format!(
                "{form}<button>pay</button></form><script>\
                 document.getElementById('f').onsubmit = () => {{\
                   window.w = window.open('', 'pop', 'width=400') }}</script>"
            ),
        ),
    ] {
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        shell.click("pay");
        assert_eq!(shell.shown(), "a [pay]", "{case}");
        assert_eq!(*site.asked.lock().unwrap(), ["/a", "POST /pay n=1"]);
        shell.key(TabKey::Nth(1));
        assert_eq!(shell.js("w.closed"), "false", "{case}");
    }
}

#[test]
fn a_page_that_goes_elsewhere_still_opens_its_tab() {
    let site = site(&[(
        "a",
        "",
        "<form id=f action=/done></form><p><button id=o>order</button></p><script>\
         document.getElementById('o').onclick = () => {\
           document.getElementById('f').submit(); window.open('/receipt') }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("order");
    assert_eq!(shell.shown(), "done [receipt]");
}

#[test]
fn a_page_behind_opens_behind_and_brings_nothing_to_the_front() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>later</button></p><script>\
         document.getElementById('o').onclick = () => setTimeout(() => {\
           const w = window.open('/b'); w.focus() }, 400)</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    let at = shell.place("later");
    for held in [true, false] {
        shell.input(WindowInput {
            mouse_position: Some(at),
            left_mouse_pressed: held,
            left_mouse_held: held,
            ..WindowInput::default()
        });
    }
    shell.key(TabKey::New);
    std::thread::sleep(Duration::from_millis(420));
    shell.wait_for("a [New tab] b");
}

#[test]
fn open_with_a_keyword_or_a_frames_name_makes_no_tab() {
    let site = site(&[(
        "a",
        "",
        "<iframe name=f src=/f width=300 height=100></iframe><script>\
         window.got = [window.open('', '_self') === window,\
           typeof window.open('/g', 'f').postMessage];\
         </script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    assert_eq!(shell.js("got.join()"), "true,function");
    // (Its script ran before the frame was there: now it is.)
    shell.place_of_frame();
    shell.js("void window.open('/g', 'f')");
    shell.settle();
    assert_eq!(shell.shown(), "[a]");
    assert!(site.asked.lock().unwrap().contains(&"/g".to_string()));
    shell.js("void window.open('/b', '_top')");
    shell.settle();
    assert_eq!(shell.shown(), "[b]");
}

#[test]
fn a_key_opens_a_tab_as_a_click_does() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b target=_blank>link</a></p><script>\
         document.addEventListener('keydown', e => {\
           if (e.key === 'n' || e.key === 'Escape') window.open('/c') })</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.input(WindowInput {
        escape_pressed: true,
        ..WindowInput::default()
    });
    shell.settle();
    // Nor is the window switching the input method off a key.
    shell.input(WindowInput {
        ime: vec![ImeEvent::Disabled],
        ..WindowInput::default()
    });
    shell.js("void window.open('/d')");
    shell.settle();
    assert_eq!(shell.shown(), "[a]");
    shell.input(WindowInput {
        tab_pressed: true,
        ..WindowInput::default()
    });
    shell.input(WindowInput {
        typed: "n".into(),
        ..WindowInput::default()
    });
    shell.settle();
    assert_eq!(shell.shown(), "a [c]");
    shell.key(TabKey::Nth(1));
    shell.input(WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    });
    shell.settle();
    assert_eq!(shell.shown(), "a c [b]");
}

#[test]
fn there_is_an_end_to_new_tabs() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b target=_blank>link</a></p><p><button id=o>open</button></p>\
         <script>document.getElementById('o').onclick = () => {\
           window.got = window.open('/c') }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    for _ in 1..20 {
        shell.key(TabKey::New);
    }
    shell.key(TabKey::Nth(1));
    for button in ["link", "open"] {
        shell.click(button);
        assert_eq!(shell.tabs.count(), 20);
        assert_eq!(shell.tabs.front().status_text, "20 tabs are open");
        assert_eq!(shell.tabs.front_index(), 0);
    }
    assert_eq!(shell.js("'' + got"), "null");
    // One closed makes room for one.
    shell.key(TabKey::Nth(9));
    shell.key(TabKey::Close);
    shell.key(TabKey::Nth(1));
    shell.click("open");
    assert_eq!(shell.tabs.count(), 20);
    assert_eq!(shell.titles().last().unwrap(), "c");
}

#[test]
fn an_address_that_opens_nowhere_makes_no_tab() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>mail</button></p><p><a href='tel:123' target=_blank>call</a></p>\
         <script>document.getElementById('o').onclick = () => {\
           window.w = window.open('mailto:x@y.test') }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("mail");
    shell.click("call");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(shell.js("w.closed"), "true");
}

#[test]
fn a_page_that_wants_no_opener_parts_from_it() {
    let policy = "Cross-Origin-Opener-Policy: same-origin\r\n";
    let site = site(&[
        (
            "a",
            "",
            "<p><button id=o>open</button></p><script>\
             document.getElementById('o').onclick = () => {\
               window.w = window.open('/b', 'pop') }</script>",
        ),
        ("b", policy, ""),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("w.closed"), "true");
    shell.click("open");
    assert_eq!(shell.shown(), "a b [b]");
}

#[test]
fn a_popup_closed_and_opened_again_is_a_new_one() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>open</button></p>\
         <p><a href=/c target=pop onclick='w.close()'>link</a></p><script>\
         window.log = [];\
         document.getElementById('o').onclick = () => {\
           if (window.w && !w.closed) { w.close(); log.push(w.closed) }\
           window.w = window.open('/b', 'pop'); log.push(w.closed) }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    for (button, shown) in [("open", "a [b]"), ("open", "a [b]"), ("link", "a [c]")] {
        shell.key(TabKey::Nth(1));
        shell.click(button);
        assert_eq!(shell.shown(), shown);
    }
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/b", "/b", "/c"]);
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("log.join()"), "false,true,false");
}

#[test]
fn a_target_counts_as_it_was_when_a_script_sent_it() {
    // Put back right after `submit()`, as payment and print forms do.
    for (open, target, shown) in [
        ("window.open('', 'pop');", "pop", "a [pay]"),
        ("", "_blank", "a [pay]"),
    ] {
        let page = format!(
            "<form id=f action=/pay method=post><input name=n value=1></form>\
             <p><button id=o>send</button></p><script>\
             document.getElementById('o').onclick = () => {{\
               const f = document.getElementById('f'); {open}\
               f.target = '{target}'; f.submit(); f.target = '_self' }}</script>"
        );
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        shell.click("send");
        assert_eq!(shell.shown(), shown);
        assert_eq!(*site.asked.lock().unwrap(), ["/a", "POST /pay n=1"]);
    }
    // And no way around the press.
    let site = site(&[(
        "a",
        "",
        "<a id=l href=/ad></a><script>const l = document.getElementById('l');\
         l.target = '_self'; for (let i = 0; i < 3; i++) l.click(); l.target = '_blank'\
         </script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.settle();
    assert_eq!(shell.shown(), "[ad]");
}

#[test]
fn a_page_sends_a_tab_on_without_bringing_it_to_the_front() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>one</button></p><p><button id=n>two</button></p>\
         <p><button id=t>three</button></p><script>\
         const on = (id, f) => document.getElementById(id).onclick = f;\
         on('o', () => { window.w = window.open('/b', 'pop') });\
         on('n', () => { w.location = '/c' });\
         on('t', () => { w.focus(); window.open('/d') })</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    // (What a script opens last is in front, whatever it did before.)
    for (button, shown) in [("one", "a [b]"), ("two", "[a] c"), ("three", "a c [d]")] {
        shell.key(TabKey::Nth(1));
        shell.click(button);
        shell.wait_for(shown);
    }
}

#[test]
fn a_blank_popup_says_so() {
    // How a page doesn't load its help window again when it is there.
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>help</button></p><script>window.log = [];\
         document.getElementById('o').onclick = () => {\
           const w = window.open('', 'help');\
           try { log.push('' + w.location);\
             if (w.location.href === 'about:blank') w.location.href = '/b'; }\
           catch (e) { log.push(e.name) } w.focus() }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    for _ in 0..2 {
        shell.key(TabKey::Nth(1));
        shell.click("help");
        assert_eq!(shell.shown(), "a [b]");
    }
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/b"]);
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("log.join()"), "about:blank,SecurityError");
}

#[test]
fn the_page_a_window_starts_with_is_one_of_its_windows() {
    let policy = "Cross-Origin-Opener-Policy: same-origin\r\n";
    let page = "<p><button id=o>open</button></p><p><a href=/n>next</a></p><script>\
                document.getElementById('o').onclick = () => {\
                  window.w = window.open('/b', 'pop') }</script>";
    let site = site(&[
        ("a", policy, page),
        ("b", policy, ""),
        ("s", "", "<script>window.open('/b', '_self')</script>"),
    ]);
    let start = |page: &str| {
        let options = StartOptions {
            progressive: true,
            owner: TabOwner::Person,
            ..StartOptions::default()
        };
        let first = start_state(Some(format!("{}/{page}", site.base)), options);
        let mut shell = Shell {
            tabs: Tabs::new(first, new_page),
            clock_ms: 0,
            size: (800, 600),
        };
        shell.settle();
        shell
    };
    let mut shell = start("a");
    let open = |shell: &mut Shell| {
        shell.click("open");
        assert_eq!(shell.shown(), "a [b]");
        shell.key(TabKey::Nth(1));
        assert_eq!(shell.js("w.closed"), "false");
    };
    open(&mut shell);
    shell.js("w.close()");
    // Back in it, it has its policy again.
    shell.click("next");
    assert_eq!(shell.shown(), "[n]");
    shell.tabs.front_mut().go_back();
    shell.settle();
    open(&mut shell);
    assert_eq!(start("s").shown(), "[b]");
}

#[test]
fn a_frames_links_open_tabs_as_the_pages_do() {
    let site = site(&[
        (
            "a",
            "",
            "<iframe src=/f width=300 height=100></iframe>\
             <iframe name=main src=/m width=300 height=100></iframe><p><a href=/x>plain</a></p>",
        ),
        (
            "f",
            "",
            "<body style='margin:0'><p style='margin:0'><a href=/g target=main>inside</a></p>\
             <p style='margin:0'><a href=/b target=_blank>blank</a></p></body>",
        ),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.place_of_frame();
    let at = (24.0, CHROME_HEIGHT + 20.0);
    let command = WindowInput {
        command_held: true,
        ..WindowInput::default()
    };
    shell.click_at(at, command.clone());
    assert_eq!(shell.shown(), "[a] g");
    shell.input(WindowInput {
        mouse_position: Some(at),
        middle_clicked: true,
        ..WindowInput::default()
    });
    shell.settle();
    assert_eq!(shell.shown(), "[a] g g");
    // The next click there is a plain one, whatever the last one was.
    shell.click_with("plain", command);
    shell.click_at(at, WindowInput::default());
    assert_eq!(shell.shown(), "[a] g g x");
    let asked = |path: &str| {
        let asked = site.asked.lock().unwrap();
        asked.iter().filter(|one| *one == path).count()
    };
    assert_eq!(asked("/g"), 3);
    shell.click_at((at.0, at.1 + 20.0), WindowInput::default());
    assert_eq!(shell.shown(), "a g g x [b]");
}

#[test]
fn what_was_composed_in_a_popup_goes_with_it() {
    let site = site(&[
        (
            "a",
            "",
            "<p><input id=i></p><script>\
             document.getElementById('i').addEventListener('keydown', e => {\
               if (e.key === 'o') { e.preventDefault(); window.w = window.open('/b') } });\
             setInterval(() => { if (window.left && !--left) w.close() }, 1)</script>",
        ),
        ("b", "", "<p><input id=i></p>"),
    ]);
    let mut shell = Shell::at(&site, "a");
    let tab = WindowInput {
        tab_pressed: true,
        ..WindowInput::default()
    };
    let composed = |text: &str| WindowInput {
        ime: vec![ImeEvent::Preedit(text.into(), None)],
        ..WindowInput::default()
    };
    shell.input(tab.clone());
    shell.input(WindowInput {
        typed: "o".into(),
        ..WindowInput::default()
    });
    shell.settle();
    assert_eq!(shell.shown(), "a [b]");
    shell.input(tab);
    shell.input(composed("ㅎ"));
    let opener = shell.tabs.front_index() - 1;
    assert_eq!(opener, 0);
    shell.key(TabKey::Nth(1));
    shell.js("void (window.left = 4)");
    shell.key(TabKey::Nth(2));
    shell.input(composed("ㅎ"));
    assert_eq!(shell.tabs.count(), 2);
    // The page behind closes it after a frame is shown.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(5));
        if shell.tabs.count() == 1 {
            break;
        }
        shell.clock_ms += 1000;
        shell.tabs.frame(
            (800, 600),
            shell.clock_ms,
            &WindowInput::default(),
            &mut |_| {},
        );
        shell.tabs.run_behind((800, 600));
    }
    assert_eq!(shell.tabs.count(), 1);
    let mut input = composed("하");
    let routed = shell.tabs.route(&mut input, 800);
    assert!(routed.switched && input.ime.is_empty());
    shell.frame();
    assert_eq!(shell.js("document.getElementById('i').value"), "");
    let routed = shell.tabs.route(&mut WindowInput::default(), 800);
    assert!(!routed.switched);
}

#[test]
fn what_was_for_a_frame_or_window_that_went_opens_nothing() {
    let page = |script: &str| format!("<p><button id=o>go</button></p><script>{script}</script>");
    for (script, shown) in [
        // No press at all.
        (
            "for (let i = 0; i < 3; i++) {\
               const f = document.createElement('iframe'); f.name = 'f' + i;\
               const l = document.createElement('a'); l.href = '/ad'; l.target = f.name;\
               document.body.append(f, l); l.click(); f.remove() }",
            "[a]",
        ),
        // One press, one window, closed again.
        (
            "document.getElementById('o').onclick = () => {\
               const w = window.open('/b', 'x');\
               for (let i = 0; i < 3; i++) {\
                 const l = document.createElement('a'); l.href = '/ad'; l.target = 'x';\
                 l.rel = 'noopener'; document.body.append(l); l.click() }\
               w.close() }",
            "[a]",
        ),
        // What trackers do.
        (
            "document.getElementById('o').onclick = () => {\
               const f = document.createElement('iframe'); f.name = 'h'; f.hidden = true;\
               const form = document.createElement('form'); form.action = '/track';\
               form.target = 'h'; document.body.append(f, form); form.submit(); f.remove() }",
            "[a]",
        ),
        // The engine's own functions are no way in.
        (
            "const l = document.createElement('a'); l.href = '/ad'; l.target = '_blank';\
             document.body.append(l);\
             __mb_activate(l._nodeId, false, 0, 0, '');\
             __mb_activate(l._nodeId, false, 0, 0, '', true);\
             __mb_activate(l._nodeId, false, 0, 0, '', 1);\
             __mb_middle_click(l._nodeId, 0, 0, 1)",
            "[a]",
        ),
    ] {
        let site = site(&[("a", "", &page(script))]);
        let mut shell = Shell::at(&site, "a");
        shell.click("go");
        assert_eq!(shell.shown(), shown, "{script}");
        assert!(!site.asked.lock().unwrap().contains(&"/ad".to_string()));
    }
}

#[test]
fn a_form_comes_after_what_its_handler_does_to_its_window() {
    for handler in [
        "window.open('/loading', 'pop')",
        "window.open('', 'pop').location = '/loading'",
        "window.open('about:blank', 'pop')",
    ] {
        let page = format!(
            "<form id=f action=/pay method=post target=pop><button>pay</button></form><script>\
             document.getElementById('f').onsubmit = () => {{ {handler} }}</script>"
        );
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        // The second time its window is still there.
        for _ in 0..2 {
            shell.key(TabKey::Nth(1));
            shell.click("pay");
            assert_eq!(shell.shown(), "a [pay]", "{handler}");
        }
        shell.key(TabKey::Nth(1));
        assert_eq!(shell.tabs.front().status_text, "loaded", "{handler}");
    }
}

#[test]
fn a_page_can_empty_a_window_again() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>open</button></p><p><button id=e>empty</button></p>\
         <p><button id=t>both</button></p><script>\
         const on = (id, f) => document.getElementById(id).onclick = f;\
         on('o', () => { window.w = window.open('/b', 'pop') });\
         on('e', () => { window.open('about:blank', 'pop') });\
         on('t', () => { window.open('/c', 'pop').location = 'about:blank' })</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.tabs.front_mut().favicon = Some(LoadedImage {
        url: Url::parse(&site.base).unwrap(),
        width: 1,
        height: 1,
        natural: None,
        pixels: mb_page::resource::Pixels::opaque(1, &[0]).unwrap(),
        access: Default::default(),
    });
    shell.key(TabKey::Nth(1));
    shell.click("empty");
    assert_eq!(shell.shown(), "a [New tab]");
    assert!(shell.tabs.front().favicon.is_none());
    // On its way somewhere, it is empty all the same.
    shell.key(TabKey::Nth(1));
    shell.click("both");
    assert_eq!(shell.shown(), "a [New tab]");
    assert_eq!(shell.tabs.front().address_input, "");
    let page = shell.tabs.front_mut();
    page.go_back();
    shell.settle();
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("[w.closed, (() => { try { return w.location.href } catch (e) { return e.name } })()].join()"), "false,SecurityError");
}

#[test]
fn a_window_can_empty_itself() {
    let site = site(&[
        (
            "a",
            "",
            "<p><button id=o>open</button></p><script>window.parseInt = () => 0;\
             document.getElementById('o').onclick = () => {\
               window.w = window.open('/b', 'pop', 'width=1,noopener=1') }</script>",
        ),
        (
            "b",
            "",
            "<p>b</p><script>setTimeout(() => window.open('about:blank', '_self'), 1)</script>",
        ),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.settle();
    assert_eq!(shell.shown(), "a [New tab]");
    assert_eq!(shell.tabs.front().address_input, "");
    // (What a page makes of `parseInt` doesn't decide what it asked for.)
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("'' + w"), "null");
}

#[test]
fn the_middle_button_counts_right_after_the_wheel() {
    let site = site(&[("a", "", "<p><a href=/b>link</a></p>")]);
    let mut shell = Shell::at(&site, "a");
    let at = shell.place("link");
    let mut input = WindowInput {
        mouse_position: Some(at),
        ..WindowInput::default()
    };
    shell.input(input.clone());
    input.scroll_y = 1.0;
    shell.input(input.clone());
    input.scroll_y = 0.0;
    input.middle_clicked = true;
    shell.tabs.route(&mut input, 800);
    shell
        .tabs
        .frame((800, 600), shell.clock_ms + 60, &input, &mut |_| {});
    shell.settle();
    assert_eq!(shell.shown(), "[a] b");
}

#[test]
fn open_finds_a_frame_inside_a_frame() {
    let site = site(&[
        (
            "a",
            "",
            "<iframe src=/f width=400 height=200></iframe><p><button id=o>open</button></p>\
             <script>document.getElementById('o').onclick = () => {\
               window.got = typeof window.open('/g', 'inner') }</script>",
        ),
        (
            "f",
            "",
            "<iframe name=inner src=/i width=200 height=100></iframe>",
        ),
    ]);
    let mut shell = Shell::at(&site, "a");
    for _ in 0..400 {
        if site.asked.lock().unwrap().contains(&"/i".to_string()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        shell.frame();
    }
    shell.settle();
    shell.click("open");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(shell.js("got"), "object");
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/f", "/i", "/g"]);
}

#[test]
fn an_agents_page_has_no_tabs() {
    let site = site(&[(
        "a",
        "",
        "<p><a href=/b target=_blank>blank</a></p><p><button id=o>open</button></p><script>\
         document.getElementById('o').onclick = () => { window.got = window.open('/c') }</script>",
    )]);
    let mut browser = start_state(Some(format!("{}/a", site.base)), StartOptions::default());
    let click = |browser: &mut BrowserState, y: f32| {
        for held in [true, false] {
            let input = WindowInput {
                mouse_position: Some((20.0, CHROME_HEIGHT + y)),
                left_mouse_pressed: held,
                left_mouse_held: held,
                ..WindowInput::default()
            };
            browser.display_list(800, 600, &input);
        }
    };
    browser.install_document(
        "<body style='margin:0'><div style='height:40px'><a href=/b target=_blank>blank</a></div>\
         <button id=o style='height:40px'>open</button><script>\
         document.getElementById('o').onclick = () => { window.got = window.open('/c') }\
         </script></body>"
            .into(),
        String::new(),
        HashMap::new(),
    );
    click(&mut browser, 60.0);
    assert_eq!(browser.js.execute("'' + got").unwrap(), "\"null\"");
    click(&mut browser, 10.0);
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(5));
        browser.display_list(800, 600, &WindowInput::default());
        if !browser.has_pending_navigation() {
            break;
        }
    }
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/b"]);
}

#[test]
fn a_window_said_to_be_closed_closes_though_its_page_is_gone() {
    let page = "<p><button id=o>open</button></p><p><a href=/c>on</a></p><script>\
         document.getElementById('o').onclick = () => { window.w = window.open('/b', 'pop') };\
         document.addEventListener('visibilitychange', () => {\
           if (document.hidden && window.armed) w.close() })</script>";
    let site = site(&[("a", "", page)]);
    // As its tab is closed: with another tab there, and as the last one.
    for others in [true, false] {
        let mut shell = Shell::at(&site, "a");
        shell.click("open");
        if others {
            shell.key(TabKey::New);
        }
        shell.key(TabKey::Nth(1));
        shell.js("armed = true");
        let mut input = WindowInput {
            tab_key: Some(TabKey::Close),
            ..WindowInput::default()
        };
        assert_eq!(shell.tabs.route(&mut input, 800).close_window, !others);
        if others {
            assert_eq!(shell.shown(), "[New tab]");
        }
    }
    // As the next page takes its place.
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.key(TabKey::Nth(1));
    shell.js("armed = true");
    let mut link = WindowInput {
        mouse_position: Some(shell.place("on")),
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..WindowInput::default()
    };
    shell.input(link.clone());
    link.left_mouse_pressed = false;
    link.left_mouse_held = false;
    shell.input(link);
    shell.key(TabKey::New);
    shell.settle();
    assert_eq!(shell.shown(), "c [New tab]");
}

#[test]
fn a_window_a_form_was_sent_to_is_found_at_once() {
    for send in [
        "const f = document.getElementById('f'); f.target = 'pop'; f.submit()",
        "document.getElementById('l').click()",
    ] {
        let page = format!(
            "<form id=f action=/pay method=post><input name=n value=1></form>\
             <a id=l href=/pay target=pop>x</a><p><button id=o>send</button></p><script>\
             document.getElementById('o').onclick = () => {{ {send};\
               window.w = window.open('', 'pop'); w.focus() }}</script>"
        );
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        shell.click("send");
        assert_eq!(shell.shown(), "a [pay]");
        shell.key(TabKey::Nth(1));
        assert_eq!(shell.js("w.closed"), "false");
        assert_eq!(shell.js("w.close(); w.closed"), "true");
        shell.settle();
        assert_eq!(shell.shown(), "[a]");
    }
}

#[test]
fn a_page_that_empties_its_window_can_still_go_on() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>go</button></p><script>\
         document.getElementById('o').onclick = () => {\
           window.open('about:blank', '_self'); window.open('/b', '_self') }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("go");
    shell.settle();
    assert_eq!(shell.shown(), "[b]");
}

#[test]
fn a_form_is_sent_once() {
    // The button of a form sends it as well as its handler does.
    let twice = "this.form.submit()";
    let popup = "window.open('', 'pop', 'width=400'); this.form.target = 'pop'; this.form.submit()";
    let own = "this.form.target = 'pop'; this.form.submit(); this.form.target = '_self'";
    for (target, click, submit, shown) in [
        ("pop", twice, "", "a [pay]"),
        ("_blank", twice, "", "a [pay]"),
        ("_blank", "this.form.requestSubmit()", "", "a [pay]"),
        ("", popup, "", "a [pay]"),
        (
            "",
            "",
            "window.open('', 'pop'); this.target = 'pop'; this.submit()",
            "a [pay]",
        ),
        // (To the page in the end: the window it opened is left empty.)
        ("", own, "", "pay [New tab]"),
    ] {
        let page = format!(
            "<form action=/pay method=post target='{target}' onsubmit=\"{submit}\">\
             <input name=n value=1><button onclick=\"{click}\">send</button></form>"
        );
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        shell.click("send");
        shell.wait_for(shown);
        shell.settle();
        assert_eq!(shell.shown(), shown, "{target} {click} {submit}");
        assert_eq!(
            *site.asked.lock().unwrap(),
            ["/a", "POST /pay n=1"],
            "{target} {click} {submit}"
        );
    }
    // Of the addresses a script gives a window at once, only the last is
    // asked for.
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>open</button></p><script>\
         document.getElementById('o').onclick = () => {\
           const w = window.open('/b'); w.location = '/c'; w.location = '/d' }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.wait_for("a [d]");
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/d"]);
}

#[test]
fn what_is_sent_to_a_window_before_it_is_opened_gets_there() {
    let later = "Promise.resolve().then(() => { window.w = window.open('', 'pop') })";
    for (page, asked) in [
        (
            format!("<a href=/c target=pop onclick=\"{later}\">go</a>"),
            "/c",
        ),
        (
            format!(
                "<form action=/c method=post target=pop><button onclick=\"{later}\">go</button>\
                 </form>"
            ),
            "POST /c ",
        ),
        (
            "<form action=/c method=post target=pop><button id=b></button></form>\
             <p><button onclick=\"document.getElementById('b').click();\
               window.w = window.open('', 'pop')\">go</button></p>"
                .into(),
            "POST /c ",
        ),
    ] {
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        shell.click("go");
        shell.wait_for("a [c]");
        assert_eq!(*site.asked.lock().unwrap(), ["/a", asked]);
    }
}

#[test]
fn a_window_closed_as_it_is_opened_never_shows() {
    let site = site(&[(
        "a",
        "",
        "<p><button id=o>open</button></p><script>window.log = [];\
         document.addEventListener('visibilitychange', () => log.push('gone'));\
         document.getElementById('o').onclick = () => { window.open('/b').close() }</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(shell.js("log.length"), "0");
    assert_eq!(*site.asked.lock().unwrap(), ["/a"]);
}

/// A page with a form `f` and a button that runs `script`; what is asked for
/// once that is clicked, and the tabs then.
fn click_with_a_form(form: &str, script: &str, shown: &str, asked: &[&str]) {
    let page = format!(
        "<form id=f {form}><input name=n value=1><input type=hidden name=h></form>\
         <p><button id=o>go</button></p><script>\
         const f = document.getElementById('f');\
         document.getElementById('o').onclick = () => {{ {script} }}</script>"
    );
    let site = site(&[("a", "", &page)]);
    let mut shell = Shell::at(&site, "a");
    shell.click("go");
    shell.wait_for(shown);
    shell.settle();
    assert_eq!(shell.shown(), shown, "{form} {script}");
    let got = site.asked.lock().unwrap();
    assert_eq!(got[1..], *asked, "{form} {script}");
}

#[test]
fn a_form_that_finds_no_window_leaves_what_it_sent_before() {
    let post = "method=post action=/x";
    let to = |first: &str, second: &str| {
        format!(
            "f.target = '{first}'; f.action = '/one'; f.submit();\
             f.target = '{second}'; f.action = '/two'; f.submit()"
        )
    };
    // One press, one window: the second is a pop-up nobody asked for.
    // (The address of a form is read once the script is done.)
    for (first, second) in [("w1", "w2"), ("_blank", "w"), ("w", "_blank")] {
        let shown = "a [two]";
        click_with_a_form(post, &to(first, second), shown, &["POST /two n=1&h="]);
    }
    let opened = format!("window.open('', 'w1'); {}", to("w1", "w2"));
    click_with_a_form(post, &opened, "a [two]", &["POST /two n=1&h="]);
    let apart = format!("{post} rel=noopener target=w");
    click_with_a_form(
        &apart,
        "f.submit(); f.submit()",
        "a [x]",
        &["POST /x n=1&h="],
    );
}

#[test]
fn a_form_for_the_page_or_a_frame_goes_to_the_tab_it_is_sent_to_next() {
    let form = "<form action=/pay method=post>\
                <input name=n value=1><button formtarget=_blank";
    let command = WindowInput {
        command_held: true,
        ..WindowInput::default()
    };
    let plain = WindowInput::default();
    let own = "this.form.submit()";
    let framed = "this.form.target = 'i'; this.form.submit()";
    for (page, with, shown) in [
        (
            format!("{form} onclick=\"{own}\">go</button></form>"),
            &plain,
            "a [pay]",
        ),
        (
            format!(
                "{form} onclick=\"{framed}\">go</button></form><iframe name=i src=/i></iframe>"
            ),
            &plain,
            "a [pay]",
        ),
        (
            format!("{form} onclick=\"{own}\">go</button></form>").replace("formtarget=_blank", ""),
            &command,
            "[a] pay",
        ),
        // (Nothing takes its place: it goes where it was to go.)
        (
            format!(
                "{form} onclick=\"{own}; event.preventDefault(); window.open('/c', '_self')\">\
                 go</button></form>"
            ),
            &plain,
            "[pay]",
        ),
    ] {
        let site = site(&[("a", "", &page)]);
        let mut shell = Shell::at(&site, "a");
        if page.contains("iframe") {
            shell.place_of_frame();
        }
        shell.click_with("go", with.clone());
        shell.wait_for(shown);
        shell.settle();
        assert_eq!(shell.shown(), shown, "{page}");
        let asked = site.asked.lock().unwrap();
        let sent = asked.iter().filter(|one| *one != "/a" && *one != "/i");
        assert_eq!(sent.collect::<Vec<_>>(), ["POST /pay n=1"], "{page}");
    }
}

#[test]
fn a_form_counts_before_an_address_for_its_window() {
    let post = "method=post action=/pay target=pop";
    let sent = &["POST /pay n=1&h="];
    for script in [
        "f.submit(); window.open('/wait', 'pop')",
        "window.w = window.open('', 'pop'); f.submit(); w.location = '/wait'",
        "window.open('/wait', 'pop'); f.submit()",
    ] {
        click_with_a_form(post, script, "a [pay]", sent);
    }
    // The click's own, after what its handler did later.
    let site = site(&[(
        "a",
        "",
        "<form action=/pay method=post target=pop><button \
         onclick=\"Promise.resolve().then(() => window.open('/wait', 'pop'))\">go</button></form>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("go");
    shell.wait_for("a [pay]");
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "POST /pay "]);
}

#[test]
fn what_is_typed_is_not_told_when_a_form_opens_nothing() {
    let site = site(&[(
        "a",
        "",
        "<form id=f action=/login target=_blank><input type=password name=p value=hunter2></form>\
         <p><button onclick=\"window.open('/b'); document.getElementById('f').submit()\">go\
         </button></p>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.click("go");
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    let told = shell.tabs.front_mut().js.take_dialogs();
    let told: Vec<_> = told.iter().map(|dialog| dialog.message.clone()).collect();
    assert_eq!(told, [format!("{}/login", site.base)]);
}

#[test]
fn a_named_tab_goes_to_a_place_in_the_page_it_shows() {
    let site = site(&[
        (
            "a",
            "",
            "<p><a href=/b target=help>one</a></p><p><a href=/b#x target=help>two</a></p>\
             <p><button onclick=\"w = window.open('/b#x', 'help');\
             setTimeout(() => { w.location = '/b#y' }, 30)\">three</button></p>\
             <p><button onclick=\"w.location = '/b#x'\">four</button></p>\
             <p><button onclick=\"w.location = '/b#y'\">five</button></p>",
        ),
        (
            "b",
            "",
            "<div style=height:2000px>top</div><p id=x>x</p>\
             <div style=height:2000px></div><p id=y>y</p><div style=height:2000px></div>\
             <script>window.addEventListener('hashchange', () => scrollBy(0, -60))</script>",
        ),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.click("one");
    let scrolled = |shell: &mut Shell, link| {
        shell.key(TabKey::Nth(1));
        shell.click(link);
        std::thread::sleep(Duration::from_millis(40));
        shell.key(TabKey::Nth(1));
        shell.settle();
        shell.key(TabKey::Nth(2));
        shell.frame();
        shell.js("['x', 'y'].find(id => \
             Math.round(document.getElementById(id).getBoundingClientRect().top) == 60)")
    };
    assert_eq!(scrolled(&mut shell, "two"), "x");
    // Sent there while it is behind.
    assert_eq!(scrolled(&mut shell, "three"), "y");
    // Twice before it is seen again.
    shell.key(TabKey::Nth(1));
    shell.click("four");
    assert_eq!(scrolled(&mut shell, "five"), "y");
    assert_eq!(*site.asked.lock().unwrap(), ["/a", "/b"]);
}

#[test]
fn a_tab_sent_to_a_place_is_laid_out_for_the_window_as_it_is_now() {
    let site = site(&[
        (
            "a",
            "",
            "<p><a href=/b target=help>one</a></p><p><a href=/b#x target=help>two</a></p>",
        ),
        (
            "b",
            "",
            "<style>#t { height: 2000px } @media (max-width: 600px) { #t { height: 4000px } }\
             </style><div id=t>t</div><p id=x>x</p><div style=height:3000px></div>",
        ),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.click("one");
    shell.key(TabKey::Nth(1));
    let at = shell.place("two");
    // (Not with `click`: that looks at the page in a wider window too.)
    shell.size.0 = 500;
    for down in [true, false, false] {
        shell.input(WindowInput {
            mouse_position: Some(at),
            left_mouse_pressed: down,
            left_mouse_held: down,
            ..WindowInput::default()
        });
    }
    let top = "'' + document.getElementById('x').getBoundingClientRect().top";
    assert_eq!(shell.js(top), "0");
}
