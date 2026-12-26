//! A page that panics the engine takes only its own tab down (docs/tabs.md
//! "2b단계"). Apart from `tabs.rs`: these need the machine's fonts, which
//! are one for the process.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use mb_page::input::{TabKey, WindowInput};
use mb_page::render::{DisplayCommand, FrameScene};
use mb_page::state::{BrowserState, Session, Shown, StartOptions, TabOwner, Tabs, start_state};

const WIDTH: usize = 900;
const HEIGHT: usize = 600;

fn new_page(session: &Session) -> BrowserState {
    start_state(
        None,
        StartOptions {
            progressive: true,
            system_fonts: true,
            session: session.clone(),
            owner: TabOwner::Person,
            ..StartOptions::default()
        },
    )
}

fn install(page: &mut BrowserState, html: &str) {
    page.install_document(html.into(), String::new(), HashMap::new());
}

struct Shell {
    tabs: Tabs,
}

/// Text that panics cosmic-text when it wraps: any page can hold it.
fn crashing_text() -> String {
    let turns = "\u{202b}\u{202a}".repeat(63);
    turns + &"aaaa bbbb cccc ".repeat(40)
}

impl Shell {
    /// Its first tab shows `html`.
    fn new(html: &str) -> Self {
        let mut shell = Self {
            tabs: Tabs::new(new_page(&Session::default()), new_page),
        };
        shell.show(html);
        shell
    }

    /// Put `html` into the tab in front.
    fn show(&mut self, html: &str) {
        install(self.tabs.front_mut(), html);
        assert!(!self.frame().crashed);
    }

    /// A frame as the window makes it.
    fn input(&mut self, mut input: WindowInput, draw: &mut dyn FnMut(&FrameScene)) -> Shown {
        self.tabs.route(&mut input, WIDTH);
        self.tabs.frame((WIDTH, HEIGHT), 0, &input, draw)
    }

    fn key(&mut self, key: TabKey) {
        let input = WindowInput {
            tab_key: Some(key),
            ..WindowInput::default()
        };
        assert!(!self.input(input, &mut |_| {}).crashed);
    }

    fn drawn(&mut self, draw: &mut dyn FnMut(&FrameScene)) -> Shown {
        self.input(WindowInput::default(), draw)
    }

    /// Type `url` into the address bar.
    fn enter(&mut self, url: &str) {
        let typed = |typed: &str| WindowInput {
            focus_address_bar: typed.is_empty(),
            typed: typed.into(),
            enter_pressed: !typed.is_empty(),
            ..WindowInput::default()
        };
        self.input(typed(""), &mut |_| {});
        self.input(typed(url), &mut |_| {});
    }

    /// Go to `url` and wait until the page is `there`.
    fn go(&mut self, url: &str, there: impl Fn(&BrowserState) -> bool) {
        self.enter(url);
        for _ in 0..400 {
            if there(self.tabs.front()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.frame();
        }
        panic!("never at {url}");
    }

    fn frame(&mut self) -> Shown {
        self.drawn(&mut |_| {})
    }

    /// The labels in the strip of the next frame.
    fn labels(&mut self) -> Vec<String> {
        let mut shown = Vec::new();
        self.drawn(&mut |scene| shown = strip_texts(scene));
        shown
    }
}

/// What the tabs in the strip of `scene` say (not the status at its right).
fn strip_texts(scene: &FrameScene) -> Vec<String> {
    texts(&scene.overlay)
        .into_iter()
        .filter(|(at, text)| at.0 < 700.0 && at.1 < 40.0 && !["×", "+"].contains(&text.as_str()))
        .map(|(_, text)| text)
        .collect()
}

fn texts(commands: &[DisplayCommand]) -> Vec<((f32, f32), String)> {
    let of = |command: &DisplayCommand| match command {
        DisplayCommand::Text(text) => vec![((text.x, text.y), text.text.clone())],
        DisplayCommand::ClipGroup(_, inner) => texts(inner),
        _ => Vec::new(),
    };
    commands.iter().flat_map(of).collect()
}

/// Answers every request with `body`.
fn serve(body: String) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

fn says(page: &BrowserState, text: &str) -> bool {
    page.document_html.contains(text)
}

#[test]
fn a_page_that_panics_the_engine_takes_only_its_own_tab() {
    let other = "<html><head><title>fine</title></head><body>\
                 <p style='overflow:hidden;-webkit-line-clamp:2'>한글 and words</p>\
                 <script>window.count = 1</script></body></html>";
    let mut shell = Shell::new(other);
    let pixels = |shell: &mut Shell| {
        let mut out = Vec::new();
        shell.drawn(&mut |scene| {
            let page = scene.page.clone();
            out = mb_page::render::rasterize(&page, WIDTH, HEIGHT);
        });
        out
    };
    let before = pixels(&mut shell);
    shell.key(TabKey::New);
    let page = shell.tabs.front_mut();
    install(
        page,
        &format!("<html><body><p>{}</p></body></html>", crashing_text()),
    );
    let shown = shell.frame();
    assert!(shown.crashed);
    assert!(says(shell.tabs.front(), "this page crashed"));
    // What is left of the page is given up, to be freed.
    assert_eq!(shell.tabs.take_closed().len(), 1);
    assert_eq!(shell.tabs.count(), 2);
    // Once: the error page stays.
    assert!(!shell.frame().crashed);
    assert!(says(shell.tabs.front(), "this page crashed"));
    // The other tab goes on, its text painted as before.
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.tabs.front_mut().js.execute("count").unwrap(), "1");
    assert!(pixels(&mut shell) == before);
    // And this one can go elsewhere.
    shell.key(TabKey::Nth(2));
    install(shell.tabs.front_mut(), "<p>next</p>");
    assert!(!shell.frame().crashed);
}

#[test]
fn a_crashed_tab_keeps_its_address_and_the_way_back() {
    let body = format!("<html><body><p>{}</p></body></html>", crashing_text());
    let port = serve(body);
    let url = format!("http://127.0.0.1:{port}/");
    let mut shell = Shell::new("<p>first</p>");
    shell.enter(&url);
    let crashed = (0..400).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        shell.frame().crashed
    });
    assert!(crashed);
    assert_eq!(shell.tabs.front().address_input, url);
    assert_eq!(shell.tabs.front().site_left().unwrap().port, port);
    // Behind, it goes by the site it was on.
    shell.key(TabKey::New);
    assert_eq!(shell.labels(), ["127.0.0.1", "New tab"]);
    shell.key(TabKey::Nth(1));
    let back = WindowInput {
        back_pressed: true,
        ..WindowInput::default()
    };
    shell.input(back, &mut |_| {});
    assert!(says(shell.tabs.front(), "first"));
}

#[test]
fn an_error_page_is_named_by_what_failed_also_when_it_is_back() {
    let port = serve("<p>fine</p>".into());
    let mut shell = Shell::new("<p>first</p>");
    // Nothing listens there.
    let failed = "http://localhost:1/";
    shell.go(failed, |page| says(page, "load failed"));
    assert_eq!(shell.labels(), ["localhost"]);
    shell.go(&format!("http://127.0.0.1:{port}/"), |page| {
        says(page, "fine")
    });
    assert_eq!(shell.labels(), ["127.0.0.1"]);
    let back = WindowInput {
        back_pressed: true,
        ..WindowInput::default()
    };
    shell.input(back, &mut |_| {});
    assert_eq!(shell.labels(), ["localhost"]);
    assert_eq!(shell.tabs.front().address_input, failed);
}

#[test]
fn a_failed_load_is_named_by_what_was_asked_for_not_by_what_is_typed() {
    let nothing = WindowInput::default();
    let enter = WindowInput {
        enter_pressed: true,
        ..WindowInput::default()
    };
    let click = WindowInput {
        mouse_position: Some((300.0, 400.0)),
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..WindowInput::default()
    };
    // Whatever takes the keys out of the address bar.
    for then in [nothing, enter, click] {
        type_while_a_load_fails(then);
    }
}

fn type_while_a_load_fails(then: WindowInput) {
    // Answers nothing, and hangs up when told to.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let mut shell = Shell::new("<p>first</p>");
    shell.enter(&url);
    let typing = |typed: &str| WindowInput {
        focus_address_bar: typed.is_empty(),
        typed: typed.into(),
        ..WindowInput::default()
    };
    shell.input(typing(""), &mut |_| {});
    shell.input(typing("http://other.test/"), &mut |_| {});
    shell.input(then, &mut |_| {});
    drop(listener);
    let failed = (0..400).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        shell.frame();
        says(shell.tabs.front(), "load failed")
    });
    assert!(failed);
    assert_eq!(shell.labels(), ["127.0.0.1"]);
    assert!(says(shell.tabs.front(), &url));
    // It is still there to go on with.
    assert_eq!(shell.tabs.front().address_input, "http://other.test/");
}

#[test]
fn a_link_that_goes_nowhere_is_not_named_by_what_is_typed() {
    let link = r#"<a href="intent://x/y" style="display:block;height:300px">go</a>"#;
    let port = serve(link.into());
    let url = format!("http://127.0.0.1:{port}/");
    let mut shell = Shell::new("<p>first</p>");
    shell.go(&url, |page| says(page, "intent"));
    let focus = WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    };
    shell.input(focus, &mut |_| {});
    let typed = WindowInput {
        typed: "http://other.test/".into(),
        ..WindowInput::default()
    };
    shell.input(typed, &mut |_| {});
    for held in [true, false] {
        let button = WindowInput {
            mouse_position: Some((300.0, 200.0)),
            left_mouse_pressed: held,
            left_mouse_held: held,
            ..WindowInput::default()
        };
        shell.input(button, &mut |_| {});
    }
    // (The page stays, as in a browser, and says so.)
    assert_eq!(shell.tabs.front().status_text, "link failed");
    assert!(says(shell.tabs.front(), "intent"));
    assert_eq!(shell.labels(), ["127.0.0.1"]);
    assert_eq!(shell.tabs.front().address_input, "http://other.test/");
}

#[test]
fn a_page_that_cannot_be_drawn_gives_way_to_an_error_page() {
    let mut shell = Shell::new("<p>fine</p>");
    let mut frames = 0;
    let mut draw = |scene: &FrameScene| {
        frames += 1;
        assert!(!texts(&scene.page).iter().any(|(_, t)| t.contains("BOOM")));
    };
    assert!(!shell.drawn(&mut draw).crashed);
    install(shell.tabs.front_mut(), "<p>BOOM</p>");
    let held = WindowInput {
        left_mouse_held: true,
        ..WindowInput::default()
    };
    assert!(shell.input(held.clone(), &mut draw).crashed);
    // The button went down on the page that is gone.
    let mut still = held;
    shell.tabs.route(&mut still, WIDTH);
    assert!(!still.left_mouse_held);
    assert!(!shell.drawn(&mut draw).crashed);
    assert_eq!(frames, 4);
    // Nor does it go round for ever when nothing can be drawn, also with a
    // tab behind that has a title and a host. No title is blamed for it.
    for tabs in 1..=2 {
        let mut draws = 0;
        let shown = shell.drawn(&mut |_| {
            draws += 1;
            assert!(draws > 100, "no drawing at all");
        });
        assert!(shown.crashed && shown.next.is_none(), "{tabs} tabs");
        if tabs == 1 {
            shell.show("<html><head><title>one</title></head></html>");
            shell.tabs.front_mut().current_url = mb_page::net::Url::parse("http://a.test/").ok();
            shell.key(TabKey::New);
        }
    }
    assert_eq!(shell.labels(), ["one", "New tab"]);
}

#[test]
fn an_address_that_cannot_be_drawn_is_not_kept() {
    let mut shell = Shell::new("<p>x</p>");
    shell.tabs.front_mut().current_url = mb_page::net::Url::parse("http://boom.test/").ok();
    let mut draw = |scene: &FrameScene| {
        let all = texts(&scene.clone().into_commands());
        assert!(!all.iter().any(|(_, t)| t.contains("boom") || t == "x"));
    };
    assert!(shell.drawn(&mut draw).crashed);
    assert_eq!(shell.tabs.front().address_input, "");
    assert!(!shell.drawn(&mut draw).crashed);
}

#[test]
fn a_title_that_cannot_be_drawn_gives_way_to_the_host() {
    let titled = |title| format!("<html><head><title>{title}</title></head><p>x</p></html>");
    let mut shell = Shell::new(&titled("BOOM"));
    shell.tabs.front_mut().current_url = mb_page::net::Url::parse("http://a.test/").ok();
    shell.key(TabKey::New);
    shell.show(&titled("fine"));
    let mut labels = Vec::new();
    let mut draw = |scene: &FrameScene| {
        labels = strip_texts(scene);
        assert!(!labels.iter().any(|title| title.contains("BOOM")));
    };
    // The page in front is not the one to blame.
    assert!(!shell.drawn(&mut draw).crashed);
    assert!(!shell.drawn(&mut draw).crashed);
    assert_eq!(labels, ["a.test", "fine"]);
}

#[test]
fn a_bad_title_behind_lets_go_of_no_button_in_front() {
    let mut shell = Shell::new("<html><head><title>BOOM</title></head><p>x</p></html>");
    shell.key(TabKey::New);
    shell.show("<script>n = 0; document.addEventListener('click', () => n++)</script><p style='height:300px'>x</p>");
    let press = WindowInput {
        mouse_position: Some((300.0, 200.0)),
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..WindowInput::default()
    };
    let mut draw = |scene: &FrameScene| {
        assert!(!strip_texts(scene).iter().any(|title| title == "BOOM"));
    };
    let shown = shell.input(press, &mut draw);
    assert!(!shown.crashed);
    let clicks = |shell: &mut Shell| shell.tabs.front_mut().js.execute("n").unwrap();
    assert_eq!(clicks(&mut shell), "0");
    let release = WindowInput {
        mouse_position: Some((300.0, 200.0)),
        ..WindowInput::default()
    };
    shell.input(release, &mut draw);
    assert_eq!(clicks(&mut shell), "1");
}

#[test]
fn a_title_known_to_be_bad_is_not_drawn_in_front_either() {
    let mut shell = Shell::new("<html><head><title>BOOM</title></head><p>x</p></html>");
    shell.key(TabKey::New);
    let mut draw = |scene: &FrameScene| {
        assert!(
            !strip_texts(scene)
                .iter()
                .any(|title| title.contains("BOOM"))
        );
    };
    assert!(!shell.drawn(&mut draw).crashed);
    let first = WindowInput {
        tab_key: Some(TabKey::Nth(1)),
        ..WindowInput::default()
    };
    assert!(!shell.input(first, &mut draw).crashed);
    assert!(says(shell.tabs.front(), "<p>x</p>"));
}

#[test]
fn a_new_tab_that_panics_does_not_open() {
    let mut shell = Shell {
        tabs: Tabs::new(new_page(&Session::default()), |_| panic!("no start page")),
    };
    shell.key(TabKey::New);
    assert_eq!(shell.tabs.count(), 1);
    // Nor does a crash without one end the window.
    install(
        shell.tabs.front_mut(),
        &format!("<p>{}</p>", crashing_text()),
    );
    assert!(shell.frame().crashed);
    assert!(says(shell.tabs.front(), "this page crashed"));
}

#[test]
fn a_page_that_panics_behind_takes_no_other_with_it() {
    let mut shell = Shell::new(&format!(
        "<html><head><title>doomed</title></head><body><p id=p>x</p><script>\
         setTimeout(() => document.getElementById('p').textContent = '{}', 20)\
         </script></body></html>",
        crashing_text()
    ));
    shell.key(TabKey::New);
    shell.show("<html><head><title>fine</title></head><p>front</p></html>");
    std::thread::sleep(Duration::from_millis(25));
    assert_eq!(shell.labels(), ["doomed", "fine"]);
    shell
        .tabs
        .frame((WIDTH, HEIGHT), 1000, &WindowInput::default(), &mut |_| {});
    shell.tabs.run_behind((WIDTH, HEIGHT));
    assert_eq!(shell.labels(), ["New tab", "fine"]);
    assert!(says(shell.tabs.front(), "front"));
    assert_eq!(shell.tabs.take_closed().len(), 1);
    shell.key(TabKey::Nth(1));
    assert!(says(shell.tabs.front(), "this page crashed"));
}
