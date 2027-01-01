// The person's tabs beside the agent's in the observation window (docs/tabs.md
// "에이전트와 안전"): the agent gets nothing of them, and waits while the
// person is in one.

use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mb_page::input::TabKey;
use mb_page::state::Shown;

use super::*;

mod alone;
mod handed;
mod messages;
mod none;
mod recorded;
mod told;

/// The window around a worker, a frame at a time as `window_mode` runs it.
struct Window {
    worker: Worker,
    opened: Instant,
    shown: Option<Shown>,
}

/// Enter on it as it comes sends it to `/sent`.
const FORM: &str = "<form action='/sent'><input id=q name=q value=x><button>Send</button>
    </form><script>document.getElementById('q').focus()</script>";

/// `pages`: what is at each path (`>/there`: sent on there); after a `|`, how
/// many ms it takes. Every request is noted with its cookies.
pub(crate) fn serve(pages: &'static [(&str, &str)]) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let path = first.split(' ').nth(1).unwrap_or("");
                // (A form without fields asks for `/next?`.)
                let path = path.trim_end_matches('?').to_string();
                let page = pages
                    .iter()
                    .find(|(at, _)| at.split('|').next() == Some(&path));
                let (at, body) = page.unwrap_or(&("", "<p>Nothing here</p>"));
                let body = match body.starts_with('<') {
                    true => format!("<html><body>{body}</body></html>"),
                    false => body.to_string(),
                };
                log.lock().unwrap().push(path);
                if let Some(ms) = at.split('|').nth(1) {
                    std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
                }
                let head = match body.strip_prefix('>') {
                    Some(there) => format!("302 Found\r\nLocation: {there}"),
                    None => "200 OK".to_string(),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {head}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    (base, seen)
}

impl Window {
    /// Ask mode, on `base`'s start page.
    fn on(base: &str) -> Self {
        Self::with_fonts(base, false)
    }

    fn with_fonts(base: &str, system_fonts: bool) -> Self {
        Self::with(base, |agent| agent.system_fonts = system_fonts)
    }

    fn with(base: &str, set: impl FnOnce(&mut mb_agent::AgentConfig)) -> Self {
        let (template, ..) = worker_on(&serve_page(), mb_agent::ApproveMode::Ask);
        let mut options = template.options().clone();
        options.agent.clock = mb_agent::ClockMode::System;
        options.agent.system_fonts = false;
        set(&mut options.agent);
        let mut window = Self {
            worker: Worker::in_window(options),
            opened: Instant::now(),
            shown: None,
        };
        window.frame();
        let url = format!("{base}/");
        let mut opened = window.call(Request::Navigate { url });
        assert!(window.reply(&mut opened).starts_with("ok"));
        window
    }

    fn input(&mut self, mut input: WindowInput) {
        let clock = self.opened.elapsed().as_millis() as u64;
        let handed = self.worker.person_has_step();
        self.worker.browser().set_person_has_step(handed);
        self.worker.browser().route(&mut input);
        self.worker.follow_tabs();
        let asks = self.worker.waiting().is_some();
        self.worker.browser().set_asks_person(asks);
        let frame = self.worker.browser().window_frame(&input, clock);
        self.shown = Some(frame.shown);
        if self.worker.browser().has_front() {
            self.worker.paint_card();
        }
        self.worker.after_frame();
        self.worker.tick();
        self.worker.browser().run_behind();
    }

    fn frame(&mut self) {
        self.input(WindowInput::default());
    }

    fn frames(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn key(&mut self, key: TabKey) {
        self.input(WindowInput {
            tab_key: Some(key),
            ..WindowInput::default()
        });
    }

    /// The person goes to `url` in the tab in front.
    fn enter(&mut self, url: &str) {
        self.input(WindowInput {
            focus_address_bar: true,
            ..WindowInput::default()
        });
        self.input(WindowInput {
            typed: url.into(),
            enter_pressed: true,
            ..WindowInput::default()
        });
        self.frames(200);
    }

    fn call(&mut self, request: Request) -> oneshot::Receiver<Reply> {
        submit(&mut self.worker, request)
    }

    /// The reply within a few frames, "" if there is none.
    fn reply(&mut self, rx: &mut oneshot::Receiver<Reply>) -> String {
        for _ in 0..5 {
            if let Ok(reply) = rx.try_recv() {
                return text(reply);
            }
            self.frame();
        }
        String::new()
    }

    fn id(&mut self, name: &str) -> String {
        let mut seen = self.call(observe());
        let page = self.reply(&mut seen);
        let line = page.lines().find(|l| l.contains(name));
        let line = line.unwrap_or_else(|| panic!("no {name:?} in {page}"));
        line[1..line.find(']').unwrap()].to_string()
    }

    fn click(&mut self, name: &str) -> oneshot::Receiver<Reply> {
        let id = self.id(name);
        self.call(Request::Click { id })
    }

    /// The person clicks what is called `name` on the agent's page.
    fn press(&mut self, name: &str, with_command: bool) {
        let boxes = self.worker.browser().element_boxes();
        let rect = boxes.iter().find(|e| e.name == name).unwrap().rect;
        let input = WindowInput {
            mouse_position: Some((
                rect.x + rect.width / 2.0,
                rect.y + rect.height / 2.0 + mb_page::chrome::CHROME_HEIGHT,
            )),
            command_held: with_command,
            ..WindowInput::default()
        };
        self.input(WindowInput {
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..input.clone()
        });
        self.input(input);
    }

    /// Record from here on, into a directory of its own.
    fn record(&mut self, name: &str) -> std::path::PathBuf {
        let name = format!("mb-tabs-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        self.worker.record_into(&dir);
        dir
    }

    fn recorded(&mut self, dir: &std::path::Path) -> String {
        let file = self.worker.recording().unwrap().file.unwrap();
        let log = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(dir).unwrap();
        log
    }

    fn tab_count(&mut self) -> usize {
        self.worker.browser().all_tabs()
    }

    fn agents_page(&mut self) -> String {
        let url = self.worker.browser().state().current_url.clone();
        url.map(|url| url.path).unwrap_or_default()
    }
}

fn text(reply: Reply) -> String {
    match reply {
        Reply::Observation { browser, page } => format!("ok\n{browser}\n{page}"),
        Reply::Error(e) => {
            let (browser, page) = e.observation.unwrap_or_default();
            format!("{}\n{}\n{browser}\n{page}", e.code, e.message)
        }
        other => panic!("{other:?}"),
    }
}

fn press(key: &str) -> Request {
    Request::Press { key: key.into() }
}

#[test]
fn a_call_waits_while_the_person_is_in_a_tab_of_theirs() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), ("/mail", "<p>Private</p>")]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mail"));
    for request in [observe(), Request::Screenshot, press("Tab")] {
        window.worker.park_reply_after = Duration::from_secs(45);
        let mut rx = window.call(request.clone());
        assert_eq!(window.reply(&mut rx), "", "{request:?}");
        // A second one while that waits is told right away.
        let mut other = window.call(Request::Back);
        assert!(window.reply(&mut other).starts_with("person_away"));
        window.worker.park_reply_after = Duration::ZERO;
        let said = window.reply(&mut rx);
        assert!(said.starts_with("person_away"), "{said}");
        assert!(
            !said.contains("Private") && !said.contains("mail"),
            "{said}"
        );
    }
    // Asked again, it runs once they are back, and nothing it says is of the
    // tab they were in.
    window.worker.park_reply_after = Duration::from_secs(45);
    let mut rx = window.call(press("Tab"));
    window.frames(50);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert!(said.contains("Work") && said.contains("the person was in another tab"));
    assert!(
        !said.contains("Private") && !said.contains("mail"),
        "{said}"
    );
    // A call that gave up is not run after all.
    window.key(TabKey::Nth(2));
    drop(window.call(press("Tab")));
    window.key(TabKey::Nth(1));
    window.frame();
    let last = window.worker.timeline().last().unwrap().clone();
    assert_eq!(last.error.as_deref(), Some("person_away"));
}

#[test]
fn the_agents_tab_is_shown_before_what_waited_runs() {
    let (base, seen) = serve(&[("/", FORM)]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    let mut enter = window.call(press("Enter"));
    window.frames(50);
    // This frame is the first of the agent's tab again.
    window.key(TabKey::Nth(1));
    assert!(window.shown.is_some() && window.worker.browser().shows_agent());
    assert_eq!(*seen.lock().unwrap(), ["/"]);
    assert!(enter.try_recv().is_err());
    assert!(window.reply(&mut enter).starts_with("ok"));
    assert_eq!(*seen.lock().unwrap(), ["/", "/sent?q=x"]);
}

#[test]
fn a_call_does_not_run_on_a_page_that_moved_on_meanwhile() {
    const HOME: &str = "<button>Go</button><a href='/next'>Next</a><script>
        setTimeout(function () { document.querySelector('a').click(); }, 1500);</script>";
    let (base, _) = serve(&[("/", HOME), ("/next", "<button>Pay</button>")]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    let mut enter = window.call(press("Enter"));
    window.frames(3_000);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut enter);
    assert!(said.starts_with("page_changed"), "{said}");
    assert!(
        said.contains("Pay") && said.contains("settled: true"),
        "{said}"
    );
    // A look is what it wants now.
    window.key(TabKey::Nth(2));
    let mut look = window.call(observe());
    window.frame();
    window.key(TabKey::Nth(1));
    assert!(window.reply(&mut look).starts_with("ok"));
}

#[test]
fn a_key_does_not_go_to_a_page_the_agent_has_not_seen() {
    const HOME: &str = "<a href='/next'>Next</a><script>
        setTimeout(function () { document.querySelector('a').click(); }, 700);</script>";
    for away in [true, false] {
        let (base, seen) = serve(&[("/", HOME), ("/next|1200", FORM)]);
        let mut window = Window::on(&base);
        if away {
            window.key(TabKey::New);
        }
        let mut held = away.then(|| window.call(press("Enter")));
        while seen.lock().unwrap().len() < 2 {
            window.frames(20);
        }
        // It is on its way now.
        let mut enter = match held.take() {
            Some(held) => {
                window.key(TabKey::Nth(1));
                held
            }
            None => window.call(press("Enter")),
        };
        let said = window.reply(&mut enter);
        assert!(said.starts_with("page_changed"), "{said}");
        assert!(said.contains("Send"), "{said}");
        assert_eq!(*seen.lock().unwrap(), ["/", "/next"]);
        // Now it has seen it.
        let mut enter = window.call(press("Enter"));
        assert!(window.reply(&mut enter).starts_with("ok"));
        assert_eq!(window.agents_page(), "/sent?q=x");
    }
}

#[test]
fn a_key_does_not_go_to_a_page_that_came_before_the_call_did() {
    const HOME: &str = "<a href='/next'>Next</a><script>
        setTimeout(function () { document.querySelector('a').click(); }, 900);</script>";
    let (base, seen) = serve(&[("/", HOME), ("/next", FORM)]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    while seen.lock().unwrap().len() < 2 {
        window.frames(20);
    }
    window.frames(1_500);
    assert_eq!(window.agents_page(), "/next");
    let mut enter = window.call(press("Enter"));
    window.frames(100);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut enter);
    assert!(said.starts_with("page_changed"), "{said}");
    assert!(said.contains("Send"), "{said}");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn a_key_does_not_go_to_a_page_too_slow_to_wait_for() {
    let (base, seen) = serve(&[("/", "<a href='/next'>Next</a>"), ("/next|700", FORM)]);
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(200);
    });
    window.press("Next", false);
    while seen.lock().unwrap().len() < 2 {
        window.frames(10);
    }
    for _ in 0..2 {
        let mut enter = window.call(press("Enter"));
        let said = window.reply(&mut enter);
        assert!(said.starts_with("page_changed"), "{said}");
    }
    window.frames(900);
    assert_eq!(*seen.lock().unwrap(), ["/", "/next"]);
}

#[test]
fn a_page_nobody_told_the_agent_of_takes_no_key() {
    const HOME: &str = "<form method=post action='/next'><button>Go on</button></form>";
    let (base, seen) = serve(&[("/", HOME), ("/next", FORM)]);
    // Its result waits for the same call again, or goes to nobody.
    for gave_up in [false, true] {
        let mut window = Window::on(&base);
        let mut click = window.click("Go on");
        window.frames(1_100);
        if gave_up {
            drop(click);
        } else {
            window.worker.park_reply_after = Duration::ZERO;
            assert!(window.reply(&mut click).starts_with("still_waiting"));
        }
        window.worker.answer(Answer::Approve);
        window.frames(100);
        assert_eq!(window.agents_page(), "/next");
        let mut enter = window.call(press("Enter"));
        let said = window.reply(&mut enter);
        assert!(said.starts_with("page_changed"), "{said}");
        assert_eq!(*seen.lock().unwrap(), ["/", "/next"]);
        seen.lock().unwrap().clear();
    }
}

#[test]
fn a_page_nobody_told_the_agent_of_takes_no_click_either() {
    const HOME: &str = "<form method=post action='/next'><button>Go on</button></form>
        <p><button>Help</button></p>";
    const NEXT: &str = "<form action='/gone'><button>Keep</button></form>
        <p><button onclick=\"document.forms[0].submit()\">Delete</button></p>";
    let (base, seen) = serve(&[("/", HOME), ("/next", NEXT)]);
    let mut window = Window::on(&base);
    let help = Request::Click {
        id: window.id("Help"),
    };
    let mut click = window.click("Go on");
    window.frames(1_100);
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut click).starts_with("still_waiting"));
    window.worker.answer(Answer::Approve);
    window.frames(100);
    assert_eq!(window.agents_page(), "/next");
    // (A picture of it has no ids.)
    let mut picture = window.call(Request::Screenshot);
    assert!(matches!(picture.try_recv(), Ok(Reply::Screenshot { .. })));
    let mut rx = window.call(help.clone());
    let said = window.reply(&mut rx);
    assert!(said.starts_with("page_changed"), "{said}");
    assert_eq!(*seen.lock().unwrap(), ["/", "/next"]);
    // It has seen the page now.
    let mut rx = window.call(help);
    assert!(window.reply(&mut rx).starts_with("ok"));
}

#[test]
fn a_call_cancelled_before_its_turn_is_not_run() {
    let (base, seen) = serve(&[("/", FORM)]);
    let mut window = Window::on(&base);
    let (reply, given_up) = tokio::sync::oneshot::channel();
    drop(given_up);
    let request = press("Enter");
    window.worker.submit(Job { request, reply });
    window.frames(100);
    assert_eq!(*seen.lock().unwrap(), ["/"]);
    let last = window.worker.timeline().last().unwrap();
    assert!(last.label.ends_with("(not run: cancelled)"));
}

#[test]
fn a_page_that_changes_its_own_address_is_still_the_same() {
    const HOME: &str = "<button>Go</button><script>
        setTimeout(function () { history.replaceState(null, '', '#two'); }, 200);</script>";
    let (base, _) = serve(&[("/", HOME)]);
    let mut window = Window::on(&base);
    let id = window.id("Go");
    window.key(TabKey::New);
    let mut click = window.call(Request::Click { id });
    window.frames(1_500);
    assert_eq!(window.agents_page(), "/#two");
    window.key(TabKey::Nth(1));
    assert!(window.reply(&mut click).starts_with("ok"));
    let mut key = window.call(press("PageDown"));
    assert!(window.reply(&mut key).starts_with("ok"));
}

#[test]
fn the_middle_button_goes_by_the_persons_mouse() {
    const HOME: &str = "<p><a href='/mine'>Mine</a></p><p><a href='/agents'>Agents</a></p>";
    let (base, seen) = serve(&[("/", HOME)]);
    let mut window = Window::on(&base);
    let boxes = window.worker.browser().element_boxes();
    let mine = boxes.iter().find(|e| e.name == "Mine").unwrap().rect;
    let resting = WindowInput {
        mouse_position: Some((mine.x + 3.0, mine.y + 3.0 + mb_page::chrome::CHROME_HEIGHT)),
        ..WindowInput::default()
    };
    window.input(resting.clone());
    let id = window.id("Agents");
    let mut hover = window.call(Request::Hover { id });
    assert!(hover.try_recv().is_ok());
    for away in [false, true] {
        for tab_key in [TabKey::New, TabKey::Nth(1)].into_iter().filter(|_| away) {
            window.input(WindowInput {
                tab_key: Some(tab_key),
                ..resting.clone()
            });
        }
        seen.lock().unwrap().clear();
        window.input(WindowInput {
            middle_clicked: true,
            ..resting.clone()
        });
        for _ in 0..40 {
            window.input(resting.clone());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*seen.lock().unwrap(), ["/mine"], "away: {away}");
    }
}

#[test]
fn the_log_says_the_person_moved_also_when_the_page_was_on_its_way() {
    const HOME: &str = "<a href='/next'>Next</a>";
    let (base, seen) = serve(&[("/", HOME), ("/next|400", "<p>There</p>")]);
    let mut window = Window::on(&base);
    let dir = window.record("moved");
    let mut look = window.call(observe());
    assert!(window.reply(&mut look).starts_with("ok"));
    window.press("Next", false);
    while seen.lock().unwrap().len() < 2 {
        window.frames(10);
    }
    let mut look = window.call(observe());
    let said = window.reply(&mut look);
    assert!(said.contains("There"), "{said}");
    let log = window.recorded(&dir);
    let last = log.lines().last().unwrap();
    assert!(last.contains("\"person_moved\":true"), "{log}");
}

#[test]
fn a_wait_is_over_when_the_person_leaves() {
    let (base, _) = serve(&[("/", "<p>Work</p>")]);
    let mut window = Window::on(&base);
    let mut wait = window.call(Request::WaitFor {
        text: Some("Never".into()),
        id: None,
        timeout_ms: 30_000,
    });
    assert_eq!(window.reply(&mut wait), "");
    window.key(TabKey::New);
    assert!(window.reply(&mut wait).starts_with("person_away"));
}

#[test]
fn a_question_stays_in_the_agents_tab() {
    let (base, _) = serve(&[("/", "<a href='http://localhost:1/x'>Elsewhere</a>")]);
    let mut window = Window::on(&base);
    let id = window.id("Elsewhere");
    let mut rx = window.call(Request::Click { id: id.clone() });
    window.frame();
    assert!(window.worker.waiting().is_some());
    // A press meant for what was there before it came up doesn't answer it.
    window.worker.answer(Answer::Approve);
    assert!(window.worker.waiting().is_some());

    window.key(TabKey::New);
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut rx).starts_with("person_away"));
    window.worker.park_reply_after = Duration::from_secs(45);
    // The site it is about is not allowed any more: said when they are back.
    let mut again = window.call(Request::Click { id });
    window.worker.set_allow_origins(vec![base.clone()]);
    assert_eq!(window.reply(&mut again), "");
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut again);
    assert!(said.starts_with("navigation_blocked"), "{said}");
}

#[test]
fn a_new_tab_from_the_agents_page_belongs_to_who_pressed() {
    const HOME: &str = "<a href='/terms' target=_blank>Terms</a> <a href='/help'>Help</a>
        <a href='/named' target=docs>Named</a>";
    let (base, _) = serve(&[("/", HOME)]);
    let tabs = |window: &mut Window| {
        // (Ctrl+Tab until the agent's is in front again.)
        let mut count = 1;
        window.key(TabKey::Next);
        while !window.worker.browser().has_front() {
            count += 1;
            window.key(TabKey::Next);
        }
        count
    };
    // The person's click: a tab of theirs, in front.
    let mut window = Window::on(&base);
    window.press("Terms", false);
    window.frame();
    assert!(!window.worker.browser().has_front());
    assert_eq!(window.agents_page(), "/");
    window.key(TabKey::Nth(1));
    assert_eq!(tabs(&mut window), 2);
    // With Cmd: behind, whatever the link says.
    window.press("Help", true);
    window.frame();
    assert!(window.worker.browser().has_front());
    assert_eq!((tabs(&mut window), window.agents_page()), (3, "/".into()));
    // One with a name is a tab of the agent's: the page can reach it there.
    window.press("Named", false);
    window.frames(200);
    assert!(window.worker.browser().has_front());
    assert_eq!(window.agents_page(), "/named");
    assert_eq!(window.worker.browser().tab_count(), 2);

    // So is where the agent's click leads.
    let mut window = Window::on(&base);
    let mut rx = window.click("Terms");
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_eq!(window.worker.browser().tab_count(), 2);
    assert_eq!(window.agents_page(), "/terms");
    assert!(window.worker.browser().has_front());
}

/// The agent is in t2, which its click on t1 opened.
fn in_a_second_tab(home: &'static str) -> (Window, String, Arc<Mutex<Vec<String>>>) {
    let pages = [("/", home), ("/two", "<button>Two</button><input id=i>")];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    let said = window.reply(&mut rx);
    assert!(said.contains("Two") || said.is_empty(), "{said}");
    (window, base, asked)
}

const OPENS: &str = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>";

#[test]
fn a_call_runs_in_the_tab_the_agent_saw_last_or_not_at_all() {
    let (mut window, base, _) = in_a_second_tab(OPENS);
    // The person goes to its other tab.
    window.key(TabKey::Nth(1));
    let wait = Request::WaitFor {
        text: Some("One".into()),
        id: None,
        timeout_ms: 10,
    };
    let url = format!("{base}/two");
    for request in [press("Enter"), wait, Request::Navigate { url }] {
        let mut rx = window.call(request.clone());
        let said = window.reply(&mut rx);
        assert!(said.starts_with("tab_switched"), "{request:?}: {said}");
        assert!(said.contains("One") && said.contains("tabs: t1 (this one)"));
        // It has seen where it is now.
        let mut rx = window.call(press("Tab"));
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.key(TabKey::Nth(2));
        let mut rx = window.call(observe());
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.key(TabKey::Nth(1));
    }
    // By way of a tab of their own.
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    window.key(TabKey::New);
    let mut rx = window.call(press("Enter"));
    window.key(TabKey::Nth(2));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_switched"), "{said}");
}

#[test]
fn a_tab_of_the_agents_the_person_closes_is_told() {
    let (mut window, ..) = in_a_second_tab(OPENS);
    window.key(TabKey::Close);
    let mut rx = window.call(press("Enter"));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(
        said.contains("your tab t2") && said.contains("One"),
        "{said}"
    );
    let mut rx = window.call(press("Tab"));
    assert!(window.reply(&mut rx).starts_with("ok"));
    // Under a wait, too.
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).contains("t3 (this one)"));
    let mut wait = window.call(Request::WaitFor {
        text: Some("Never".into()),
        id: None,
        timeout_ms: 30_000,
    });
    assert_eq!(window.reply(&mut wait), "");
    window.key(TabKey::Close);
    let said = window.reply(&mut wait);
    assert!(said.starts_with("tab_closed"), "{said}");
    // The first one stays.
    window.key(TabKey::Close);
    let mut rx = window.call(press("Tab"));
    assert!(window.reply(&mut rx).starts_with("ok"));
}

const ORDERS: &str = "<p>One</p><form id=f method=post action='/order'></form>
    <button onclick=\"window.open('/two');
        setTimeout(() => document.getElementById('f').submit(), 50)\">Go</button>";

#[test]
fn a_question_is_answered_over_its_own_tab() {
    let (mut window, _, asked) = in_a_second_tab(ORDERS);
    // (The call waits for the answer.)
    assert!(window.worker.waiting().is_some());
    assert!(window.worker.asks_elsewhere());
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    assert!(window.worker.waiting().is_some(), "no card is up here");
    // What the button in the panel does.
    window.input(WindowInput::default());
    window
        .worker
        .browser()
        .show_agent_tab(&mut WindowInput::default());
    window.frame();
    assert_eq!(window.agents_page(), "/");
    assert!(!window.worker.asks_elsewhere());
    window.worker.answer(Answer::Approve);
    assert!(window.worker.waiting().is_some(), "it has just come up");
    let target = window.worker.browser().last_target();
    assert!(target.is_some(), "the button it is about is outlined again");
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    assert!(window.worker.waiting().is_none());
    window.frames(100);
    assert!(asked.lock().unwrap().contains(&"/order".to_string()));
}

/// `/two` asks, and its opener closes it `ms` later.
fn asks_in_a_popup(ms: u32) -> (Window, oneshot::Receiver<Reply>, Arc<Mutex<Vec<String>>>) {
    let home = format!(
        "<p>One</p><button onclick=\"const w = window.open('/two');
            setTimeout(() => w.close(), {ms})\">Go</button>"
    );
    let two = "<form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = [("/", &*home.leak()), ("/two", two)];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let rx = window.click("Go");
    window.frame();
    assert!(window.worker.waiting().is_some());
    (window, rx, asked)
}

#[test]
fn a_question_goes_with_its_tab() {
    // The person closes it.
    let (mut window, mut rx, asked) = asks_in_a_popup(60_000);
    window.key(TabKey::Close);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(window.worker.waiting().is_none() && window.worker.refusal().is_none());
    // Nothing is remembered: it is asked again.
    let mut again = window.click("Go");
    assert_eq!(window.reply(&mut again), "");
    assert!(window.worker.waiting().is_some());

    // A script does, and that is no failure.
    let (mut window, mut rx, asked_too) = asks_in_a_popup(1_500);
    window.frames(2_600);
    let said = window.reply(&mut rx);
    assert!(
        said.starts_with("ok") && said.contains("closed itself"),
        "{said}"
    );
    assert!(said.contains("One"), "{said}");
    for asked in [asked, asked_too] {
        assert!(!asked.lock().unwrap().contains(&"/order".to_string()));
    }
}

#[test]
fn a_step_of_the_persons_outlives_the_tab_it_was_in() {
    const HOME: &str = "<p>One</p><button onclick=\"const w = window.open('/two');
        setTimeout(() => w.close(), 1500)\">Go</button>";
    let pages: &'static [_] = &[
        ("/", HOME),
        ("/two", "<input type=password aria-label=Password>"),
    ];
    let (base, _) = serve(pages);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let id = window.id("Password");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frames(3_200);
    assert!(matches!(
        window.worker.waiting(),
        Some(Waiting::Handoff { .. })
    ));
    assert_eq!(window.agents_page(), "/");
    window.worker.answer(Answer::HandoffDone);
    let said = window.reply(&mut rx);
    let told = said.contains("check here whether it worked");
    assert!(said.starts_with("ok") && told, "{said}");
    assert!(!said.contains("submitted the form"), "{said}");
}

#[test]
fn the_persons_tabs_are_not_in_the_agents_list() {
    let (mut window, base, _) = in_a_second_tab(OPENS);
    window.key(TabKey::New);
    window.enter(&format!("{base}/private"));
    window.key(TabKey::Nth(2));
    let mut rx = window.call(Request::Tabs(TabsAction::List));
    let said = window.reply(&mut rx);
    assert!(said.contains("tabs: t1 ") && said.contains(" · t2 (this one)"));
    assert!(!said.contains("private") && !said.contains("t3"), "{said}");
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 3 }));
    assert!(window.reply(&mut rx).starts_with("unknown_tab"));
    // The next one of the agent's is its third.
    let url = format!("{base}/two");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    assert!(window.reply(&mut rx).contains("t3 (this one)"));
}

#[test]
fn a_recording_tells_the_tabs() {
    let (mut window, ..) = in_a_second_tab(OPENS);
    let dir = window.record("several");
    let mut rx = window.call(press("Tab"));
    window.reply(&mut rx);
    window.key(TabKey::Nth(1));
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    let log = window.recorded(&dir);
    let lines: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["tabs"].as_array().unwrap().len(), 2);
    assert_eq!(lines[0]["tab"], 2);
    assert_eq!(
        (&lines[1]["tab"], &lines[1]["person_moved"]),
        (&2.into(), &serde_json::Value::Null)
    );
    assert_eq!(
        (&lines[2]["tab"], &lines[2]["person_moved"]),
        (&1.into(), &true.into())
    );
}

#[test]
fn a_page_that_panics_behind_the_agent_does_not_take_its_tab() {
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    let (base, _) = serve(Box::leak(Box::new([("/", OPENS), ("/two", bad)])));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    let said = window.reply(&mut rx);
    assert!(said.starts_with("engine_crashed"), "{said}");
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("One"), "{said}");
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    assert!(window.reply(&mut rx).starts_with("ok"));
}

#[test]
fn a_form_the_person_sends_from_the_agents_page_goes_once() {
    const HOME: &str = "<form action='/pay' method=post target=_blank>
        <button onclick='this.form.submit()'>Pay</button></form>";
    let (base, asked) = serve(&[("/", HOME)]);
    let mut window = Window::on(&base);
    window.press("Pay", false);
    window.frames(200);
    assert_eq!(*asked.lock().unwrap(), ["/", "/pay"]);
}

#[test]
fn a_step_the_person_does_for_the_agent_stays_in_its_tab() {
    const HOME: &str = "<input type=password aria-label=Password>
        <a href='/terms' target=_blank>Terms</a>";
    let (base, _) = serve(&[("/", HOME)]);
    let mut window = Window::on(&base);
    let id = window.id("Password");
    let _rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    assert!(matches!(
        window.worker.waiting(),
        Some(Waiting::Handoff { .. })
    ));
    window.press("Terms", false);
    window.frames(200);
    assert!(window.worker.browser().has_front());
    assert_eq!(window.agents_page(), "/terms");
}

#[test]
fn cookies_are_not_shared_with_the_agent() {
    const HOME: &str = "<p id=p></p><script>
        document.getElementById('p').textContent = 'has ' + document.cookie;
        document.cookie = 'who=agent';</script>";
    const MINE: &str = "<script>document.cookie = 'who=person';</script>";
    let (base, _) = serve(&[("/", HOME), ("/mine", MINE)]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.key(TabKey::Nth(1));
    let url = format!("{base}/");
    let mut rx = window.call(Request::Navigate { url });
    let said = window.reply(&mut rx);
    assert!(said.contains("has who=agent"), "{said}");
}

#[test]
fn the_last_tab_in_the_window_stays() {
    let (base, _) = serve(&[("/", "<p>Work</p>")]);
    let mut window = Window::on(&base);
    window.key(TabKey::Close);
    window.frame();
    assert!(window.worker.browser().has_front());
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("Work"));
}

#[test]
fn nothing_the_agents_page_waits_for_holds_up_the_window() {
    const HOME: &str = "<p id=p>Loading</p><script>
        setTimeout(function () {
            fetch('/slow').then(function (r) { return r.text(); }).then(function (t) {
                document.getElementById('p').textContent = t; });
        }, 300);</script>";
    let (base, seen) = serve(&[("/", HOME), ("/slow|3000", "The list")]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    let asked = |seen: &Arc<Mutex<Vec<String>>>| seen.lock().unwrap().iter().any(|p| p == "/slow");
    let started = Instant::now();
    let mut longest = Duration::ZERO;
    while started.elapsed() < Duration::from_millis(1_800) {
        let before = Instant::now();
        window.frame();
        longest = longest.max(before.elapsed());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(asked(&seen));
    assert!(longest < Duration::from_millis(1_500), "{longest:?}");
    // It is still on its way: the agent gets the page with it, not before.
    window.key(TabKey::Nth(1));
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(
        said.contains("The list") && said.contains("settled: true"),
        "{said}"
    );
}

/// A page that asks for `/slow` a while after it loaded, and then does `then`.
fn slow_page(before: &str, then: &str) -> &'static str {
    let page = format!(
        "<div id=top></div><div><button id=k>Keep</button></div><p id=out>nothing</p><script>
        document.getElementById('k').onclick = function () {{ out('kept'); }};
        function out(t) {{ document.getElementById('out').textContent = t; }}
        setTimeout(function () {{ {before}
            fetch('/slow').then(function (r) {{ return r.text(); }}).then(function () {{
                {then} }}); }}, 1200);</script>"
    );
    Box::leak(page.into_boxed_str())
}

impl Window {
    /// Frames until `seen` has a request for `/slow`.
    fn until_slow(&mut self, seen: &Mutex<Vec<String>>) {
        let end = Instant::now() + Duration::from_secs(10);
        while !seen.lock().unwrap().iter().any(|path| path == "/slow") {
            assert!(Instant::now() < end);
            self.frames(10);
        }
    }
}

#[test]
fn what_is_on_its_way_comes_in_before_the_agent_acts() {
    let home = slow_page(
        "",
        "var b = document.createElement('button'); b.textContent = 'Delete';
         b.onclick = function () { out('deleted'); };
         document.getElementById('top').appendChild(b);",
    );
    let pages: &'static [_] = Box::leak(Box::new([("/", home), ("/slow|1000", "x")]));
    let (base, seen) = serve(pages);
    let mut window = Window::on(&base);
    let id = window.id("Keep");
    window.until_slow(&seen);
    let mut rx = window.call(Request::Click { id });
    let said = window.reply(&mut rx);
    assert!(said.contains("\"kept\""), "{said}");
    // What came in was not the click's doing.
    assert!(said.contains("+0 / -0 elements"), "{said}");
}

#[test]
fn a_result_after_a_wait_or_a_card_has_what_was_on_its_way() {
    let home = slow_page("out('Results');", "out('Results: ten things');");
    let home = format!("<a href='http://localhost:1/x'>Elsewhere</a>{home}");
    let home: &'static str = Box::leak(home.into_boxed_str());
    let pages: &'static [_] = Box::leak(Box::new([("/", home), ("/slow|1000", "x")]));
    let (base, _) = serve(pages);
    let mut window = Window::on(&base);
    let mut wait = window.call(Request::WaitFor {
        text: Some("Results".into()),
        id: None,
        timeout_ms: 30_000,
    });
    let said = loop {
        let said = window.reply(&mut wait);
        if !said.is_empty() {
            break said;
        }
    };
    assert!(said.contains("ten things"), "{said}");

    let (base, seen) = serve(pages);
    let mut window = Window::on(&base);
    let mut rx = window.click("Elsewhere");
    window.key(TabKey::New);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.until_slow(&seen);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("navigation_blocked"), "{said}");
    assert!(said.contains("ten things"), "{said}");
}

#[test]
fn a_press_never_answers_a_card_nobody_saw() {
    let (base, _) = serve(&[("/", "<a href='http://localhost:1/x'>Elsewhere</a>")]);
    let mut window = Window::on(&base);
    drop(window.click("Elsewhere"));
    window.frame();
    window.key(TabKey::New);
    // The first question goes with its site; the call that waited asks another.
    let other = "http://localhost:2".to_string();
    window
        .worker
        .set_allow_origins(vec![base.clone(), other.clone()]);
    let url = format!("{other}/unseen");
    let _rx = window.call(Request::Navigate { url });
    let clock = window.opened.elapsed().as_millis() as u64;
    let mut input = WindowInput {
        tab_key: Some(TabKey::Nth(1)),
        ..WindowInput::default()
    };
    window.worker.browser().route(&mut input);
    window.worker.follow_tabs();
    window.worker.browser().window_frame(&input, clock);
    window.worker.paint_card();
    // (The next frame has them back.)
    assert!(window.worker.after_frame());
    window.worker.follow_tabs();
    assert!(!window.worker.after_frame());
    let asks = |window: &Window| match window.worker.waiting() {
        Some(Waiting::Approval { action, .. }) => action.clone(),
        other => panic!("{other:?}"),
    };
    assert!(asks(&window).contains("unseen"));
    // On the buttons the last frame painted.
    window.worker.answer(Answer::Approve);
    assert!(asks(&window).contains("unseen"));
}

fn other_site(path: &'static str) -> String {
    let (other, _) = serve(Box::leak(Box::new([(path, "<p>There</p>")])));
    other.replace("127.0.0.1", "localhost")
}

/// Text that panics cosmic-text when it wraps: any page can hold it.
fn crashing_text() -> String {
    let turns = "\u{202b}\u{202a}".repeat(63);
    turns + &"aaaa bbbb cccc ".repeat(40)
}

#[test]
fn a_page_that_panics_the_engine_takes_only_its_tab_down() {
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    let pages: &'static [_] = Box::leak(Box::new([("/", "<p>Work</p>"), ("/bad", bad)]));
    let (base, _) = serve(pages);
    let mut window = Window::with_fonts(&base, true);
    // The person's: the agent hears nothing of it.
    window.key(TabKey::New);
    window.enter(&format!("{base}/bad"));
    window.frames(100);
    let shown = window.shown.as_ref().unwrap();
    assert!(!shown.ime.allowed, "an error page, not a dead window");
    window.key(TabKey::Nth(1));
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("Work"));
    // The agent's, in the person's hands: its next call does, once.
    window.enter(&format!("{base}/bad"));
    window.frames(100);
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).starts_with("engine_crashed"));
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("this page crashed"));
    window.key(TabKey::Next);
    assert!(
        !window.worker.browser().has_front(),
        "the person's is still there"
    );
}

#[test]
fn a_step_taken_over_is_not_refused_when_the_page_crashes() {
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    const HOME: &str = "<a href='http://localhost:1/x'>Elsewhere</a>";
    let pages: &'static [_] = Box::leak(Box::new([("/", HOME), ("/bad", bad)]));
    let (base, _) = serve(pages);
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Elsewhere");
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    assert!(matches!(
        window.worker.waiting(),
        Some(Waiting::TakenOver { .. })
    ));
    window.enter(&format!("{base}/bad"));
    window.frames(100);
    assert!(window.reply(&mut rx).starts_with("engine_crashed"));
    let mut rx = window.call(Request::Back);
    assert!(window.reply(&mut rx).starts_with("ok"));
    let mut rx = window.click("Elsewhere");
    assert_eq!(window.reply(&mut rx), "");
    assert!(window.worker.waiting().is_some(), "asked again");
}

#[test]
fn the_call_that_waited_hears_of_the_crash() {
    let text = crashing_text();
    let bad = format!("<p>{text}</p>");
    let narrow = format!(
        "<style>p {{ display: none }} @media (max-width: 700px) {{ p {{ display: block }} }}\
         </style><p>{text}</p>"
    );
    const HOME: &str = "<a href='/bad'>Bad</a><script>
        setTimeout(function () { document.querySelector('a').click(); }, 1000);</script>";
    let pages: &'static [_] = Box::leak(Box::new([
        ("/", "<p>Work</p>"),
        ("/home", HOME),
        ("/bad", &*Box::leak(bad.into_boxed_str())),
        ("/narrow", &*Box::leak(narrow.into_boxed_str())),
    ]));
    let (base, _) = serve(pages);
    // Behind, and in the very frame the person is back in.
    for (page, request) in [("/home", press("Tab")), ("/narrow", observe())] {
        let mut window = Window::with_fonts(&base, true);
        let url = format!("{base}{page}");
        let mut opened = window.call(Request::Navigate { url });
        assert!(window.reply(&mut opened).starts_with("ok"));
        window.key(TabKey::New);
        let mut held = window.call(request);
        if page == "/home" {
            window.frames(2_500);
        } else {
            window.worker.browser().set_viewport(600, 600);
        }
        assert_eq!(window.reply(&mut held), "");
        window.key(TabKey::Nth(1));
        let said = window.reply(&mut held);
        assert!(said.starts_with("engine_crashed"), "{said}");
        let mut next = window.call(press("Tab"));
        let said = window.reply(&mut next);
        assert!(said.starts_with("ok"), "{page}: {said}");
    }
}

#[test]
fn the_next_call_hears_of_a_crash_under_a_card_whose_call_is_gone() {
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    const HOME: &str = "<a href='http://localhost:1/x'>Elsewhere</a>";
    let pages: &'static [_] = Box::leak(Box::new([("/", HOME), ("/bad", bad), ("/form", FORM)]));
    let (base, seen) = serve(pages);
    let mut window = Window::with_fonts(&base, true);
    let dir = window.record("crash");
    let mut click = window.click("Elsewhere");
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut click).starts_with("still_waiting"));
    window.enter(&format!("{base}/bad"));
    window.frames(100);
    let mut next = window.call(press("Tab"));
    assert!(window.reply(&mut next).starts_with("engine_crashed"));
    // Once, and a replay stops where it was told.
    let mut next = window.call(observe());
    assert!(window.reply(&mut next).starts_with("ok"));
    let log = window.recorded(&dir);
    let told = log
        .lines()
        .rfind(|line| line.contains("\"press\""))
        .unwrap();
    assert!(told.contains("engine_crashed") && told.contains("\"person_moved\":true"));
    // What the person opens there is not the agent's to type into yet.
    window.enter(&format!("{base}/form"));
    let mut enter = window.call(press("Enter"));
    assert!(window.reply(&mut enter).starts_with("page_changed"));
    assert_eq!(*seen.lock().unwrap(), ["/", "/bad", "/form"]);
}

#[test]
fn a_crashed_page_is_not_kept_without_a_window() {
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    let pages: &'static [_] = Box::leak(Box::new([("/bad", bad)]));
    let (base, _) = serve(pages);
    let (template, ..) = worker_on(&serve_page(), mb_agent::ApproveMode::Deny);
    let mut options = template.options().clone();
    options.agent.system_fonts = true;
    let mut worker = Worker::new(options);
    let url = format!("{base}/bad");
    let said = text(worker.process(&Request::Navigate { url }));
    assert!(said.starts_with("engine_crashed"), "{said}");
    assert!(worker.browser().take_closed().0.is_empty());
}

/// What the test below says of a person's tab, in a process of its own.
const LOUD: &str = "MB_TEST_LOUD_TAB";

#[test]
fn a_persons_tab_writes_nothing_to_stderr() {
    if std::env::var_os(LOUD).is_none() {
        let own = std::env::current_exe().unwrap();
        let name = "worker::tests::tabs::a_persons_tab_writes_nothing_to_stderr";
        let mut run = std::process::Command::new(own);
        run.args(["--exact", name, "--nocapture"]).env(LOUD, "1");
        run.env("MB_PROFILE", "1").env("MB_VIEW_MISS", "1");
        let output = run.output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{said}");
        assert!(said.contains("agent-says"), "{said}");
        assert!(said.contains("js::dispatch_event"), "{said}");
        for word in ["person-says", "/loud", "/gone", "panicked", "aaaa", "bbb"] {
            assert!(!said.contains(word), "{word}: {said}");
        }
        return;
    }
    const HOME: &str = "<script>console.log('agent-says');</script>";
    let loud = format!(
        "<script>console.log('person-says'); alert('person-says');
            setTimeout(function () {{ throw new Error('person-says'); }}, 0);
            window.open('/person-says'); fetch('/gone');
            setInterval(function () {{ document.getElementById('person-says').textContent += 'b'; }}, 10);
            </script><p id=person-says class=person-says>b</p>
         <script src='/gone.js'></script><script src='/person-says.js'></script><p>{}</p>",
        crashing_text()
    );
    let pages: &'static [_] = Box::leak(Box::new([
        ("/", HOME),
        ("/loud", &*Box::leak(loud.into_boxed_str())),
        ("/person-says.js", "var a = 1;"),
    ]));
    mb_page::page_log::hush_panics();
    let (base, seen) = serve(pages);
    let mut window = Window::with_fonts(&base, true);
    window.key(TabKey::New);
    window.enter(&format!("{base}/loud"));
    window.frames(300);
    assert!(seen.lock().unwrap().iter().any(|path| path == "/loud"));
}

/// Both the page of the press and the one it opened ask: the card is over the
/// first.
fn both_ask() -> (Window, oneshot::Receiver<Reply>, Arc<Mutex<Vec<String>>>) {
    let (base, asked) = serve(&[
        (
            "/",
            "<p>One</p><form id=f method=post action='/order'></form>
             <button onclick=\"window.open('/receipt');
                setTimeout(() => document.getElementById('f').submit(), 60)\">Go</button>",
        ),
        (
            "/receipt",
            "<form id=f method=post action='/seen'></form>
             <script>document.getElementById('f').submit()</script>",
        ),
    ]);
    let mut window = Window::on(&base);
    let rx = window.click("Go");
    window.frame();
    assert!(window.worker.waiting().is_some());
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    (window, rx, asked)
}

#[test]
fn a_question_that_is_over_leaves_none_for_the_next_call() {
    for take_over in [true, false] {
        let (mut window, mut rx, asked) = both_ask();
        let said = if take_over {
            window.worker.answer(Answer::TakeOver);
            window.frames(1_100);
            window.worker.answer(Answer::HandBack);
            "taken_over"
        } else {
            let elsewhere = vec!["http://other.test".into()];
            window.worker.set_allow_origins(elsewhere);
            "navigation_blocked"
        };
        assert!(window.reply(&mut rx).starts_with(said));
        let mut next = window.call(press("Tab"));
        let said = window.reply(&mut next);
        assert!(said.starts_with("ok"), "{said}");
        assert!(window.worker.waiting().is_none());
        assert!(!asked.lock().unwrap().contains(&"/seen".to_string()));
    }
}

#[test]
fn a_crash_in_another_tab_leaves_the_question_where_it_is() {
    let home = format!(
        "<p id=p>One</p><button onclick=\"window.open('/two')\">Go</button>
         <button onclick=\"document.getElementById('p').textContent = '{}'\">Boom</button>",
        crashing_text()
    );
    let two = "<p>Two</p><form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = [("/", &*home.leak()), ("/two", two)];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    window.frame();
    window.key(TabKey::Nth(1));
    window.press("Boom", false);
    window.frames(100);
    assert_eq!(window.reply(&mut rx), "");
    window.key(TabKey::Nth(2));
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert!(asked.lock().unwrap().contains(&"/order".to_string()));
    // The next call hears of the other tab.
    let mut next = window.call(press("Tab"));
    assert!(window.reply(&mut next).starts_with("engine_crashed"));
}

#[test]
fn a_page_that_panics_in_a_call_takes_no_other_tab() {
    // The page of the press does, once the tab it opened is in front.
    let home = format!(
        "<p id=p>One</p><button onclick=\"window.open('/two'); setTimeout(() =>
            document.getElementById('p').textContent = '{}', 30)\">Go</button>",
        crashing_text()
    );
    let two = "<p>Two</p><input id=i><script>document.getElementById('i').value = 'typed'</script>";
    let pages = [("/", &*home.leak()), ("/two", two)];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    let said = window.reply(&mut rx);
    assert!(said.starts_with("engine_crashed"), "{said}");
    assert!(said.contains("tab t1"), "{said}");
    let mut now = window.call(observe());
    let said = window.reply(&mut now);
    assert!(said.contains("Two") && said.contains("typed"), "{said}");
    let asked = asked.lock().unwrap();
    let loads = asked.iter().filter(|p| *p == "/two").count();
    assert_eq!(loads, 1, "it was not loaded anew");
}

#[test]
fn a_press_on_the_strip_is_for_the_tabs_it_showed() {
    use mb_page::tab_strip::{StripPart, part_at};
    let (base, _) = serve(&[("/", OPENS), ("/two", "<button>Two</button>")]);
    let mut window = Window::with(&base, |agent| agent.viewport_width = 1_400);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    for _ in 0..3 {
        window.key(TabKey::New);
    }
    window.key(TabKey::Nth(2));
    window.frame();
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    // On the close button of the third of five, as a call closes the second.
    let closes = |at: &(f32, f32)| part_at(1_400.0, 5, 1, *at) == Some(StripPart::Close(2));
    let mut spots = (0..1_400).map(|x| (x as f32, 20.0));
    let (x, y) = spots.find(closes).unwrap();
    let press = |came: Instant, pressed: bool| WindowInput {
        mouse_position: Some((x + 4.0, y)),
        left_mouse_pressed: pressed,
        left_mouse_held: pressed,
        came: Some(came),
        ..WindowInput::default()
    };
    let close = |came: Instant| WindowInput {
        tab_key: Some(TabKey::Close),
        came: Some(came),
        ..WindowInput::default()
    };
    let came = Instant::now();
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    assert!(text(rx.try_recv().unwrap()).starts_with("ok"));
    window.key(TabKey::Nth(3));
    for _ in 0..2 {
        window.input(press(came, true));
        window.input(press(came, false));
    }
    // Nor does a shortcut close what is in front by now.
    window.input(close(came));
    assert_eq!(window.tab_count(), 4);
    // As the window shows them now, it counts.
    window.key(TabKey::Nth(2));
    window.input(close(Instant::now()));
    assert_eq!(window.tab_count(), 3);
}

#[test]
fn a_call_does_not_run_in_a_tab_that_just_came_up() {
    const HOME: &str = "<p>One</p><button onclick=\"setTimeout(() => fetch('/slow')
        .then((r) => r.text()).then(() => window.open('/two')), 900)\">Go</button>";
    let (base, seen) = serve(&[
        ("/", HOME),
        ("/two", "<p>Two</p>"),
        ("/slow|1500", "x"),
        ("/new", "<p>New</p>"),
    ]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    while !seen.lock().unwrap().contains(&"/slow".to_string()) {
        window.frames(20);
    }
    let url = format!("{base}/new");
    let mut rx = window.call(Request::Navigate { url });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_switched"), "{said}");
    assert!(said.contains("Two"), "{said}");
}

fn wait_for(what: &str) -> Request {
    Request::WaitFor {
        text: Some(what.into()),
        id: None,
        timeout_ms: 20_000,
    }
}

#[test]
fn a_call_behind_a_wait_is_for_the_page_the_agent_had_then() {
    const HOME: &str = "<p>One</p><button onclick=\"window.open('/two');
            document.getElementById('q').focus()\">Go</button>
        <form action='/sent'><input id=q name=q value=x></form>";
    let (base, asked) = serve(&[("/", HOME), ("/two", "<p>Two</p>")]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut wait = window.call(wait_for("Never"));
    let mut enter = window.call(press("Enter"));
    window.frames(50);
    window.key(TabKey::Close);
    let said = window.reply(&mut wait);
    assert!(said.starts_with("tab_closed"), "{said}");
    let said = window.reply(&mut enter);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(!asked.lock().unwrap().iter().any(|p| p.contains("sent")));
}

#[test]
fn a_wait_whose_question_closed_was_not_met() {
    const HOME: &str = "<p>One</p><button onclick=\"const w = window.open('/two');
        setTimeout(() => w.close(), 1500)\">Go</button>";
    const TWO: &str = "<p>Two</p><form id=f method=post action='/order'></form>
        <script>setTimeout(() => document.getElementById('f').submit(), 700)</script>";
    let (base, _) = serve(&[("/", HOME), ("/two", TWO)]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut rx = window.call(wait_for("Order done"));
    window.frames(2_800);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("wait_interrupted"), "{said}");
    assert!(said.contains("closed itself before the person answered"));
}

#[test]
fn what_else_a_call_did_is_told_when_its_question_closes() {
    // Another navigation of it was refused before.
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"document.getElementById('f').submit()\">Order</button>
        <button onclick=\"const w = window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 60);
            setTimeout(() => w.close(), 2500)\">Go</button>";
    const TWO: &str = "<form id=f method=post action='/news'></form>
        <script>document.getElementById('f').submit()</script>";
    const ASKS_ON: &str = "<form id=f method=post action='/more'></form>
        <script>document.getElementById('f').submit()</script>";
    let (base, _) = serve(&[("/", HOME), ("/two", TWO), ("/news", ASKS_ON)]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Order");
    window.frames(1_100);
    window.worker.answer(Answer::Deny);
    window.reply(&mut rx);
    let mut rx = window.click("Go");
    window.frames(3_500);
    let said = window.reply(&mut rx);
    assert!(
        said.contains("another navigation of this action was refused"),
        "{said}"
    );
    // And what was approved before did go out.
    let mut rx = window.click("Go");
    window.frames(1_050);
    window.worker.answer(Answer::Approve);
    window.frames(3_500);
    let said = window.reply(&mut rx);
    assert!(
        said.contains("closed itself before the person answered"),
        "{said}"
    );
    let earlier = "the person approved an earlier action of this call, and it ran";
    assert!(said.contains(earlier), "{said}");
}

#[test]
fn a_call_that_ran_up_to_its_question_is_not_called_unrun() {
    let (mut window, mut rx, _) = asks_in_a_popup(60_000);
    window.key(TabKey::Close);
    window.frames(50);
    let Ok(Reply::Error(report)) = rx.try_recv() else {
        panic!("no error");
    };
    assert_eq!(report.code, "tab_closed");
    assert!(
        report.hint.starts_with("Your call did run"),
        "{}",
        report.hint
    );
}

#[test]
fn a_step_taken_over_in_a_new_tab_tells_where_the_first_is() {
    let (mut window, mut rx, _) = asks_in_a_popup(60_000);
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.frames(1_100);
    window.worker.answer(Answer::HandBack);
    let said = window.reply(&mut rx);
    assert!(said.contains("another tab: element ids"), "{said}");
    assert!(said.contains("this opened a new tab (t2)"), "{said}");
}

#[test]
fn a_call_that_waited_hears_nothing_of_a_card_that_is_gone() {
    let (mut window, mut rx, _) = asks_in_a_popup(1_500);
    window.key(TabKey::New);
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut rx).starts_with("person_away"));
    window.worker.park_reply_after = Duration::from_secs(45);
    let mut look = window.call(observe());
    window.frames(2_600);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut look);
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn a_refusal_outlives_a_crash_and_so_does_its_receipt() {
    const HOME: &str = "<form method=post action='/order'><button>Order</button></form>";
    let bad = format!("<p>{}</p>", crashing_text());
    let pages = [("/", HOME), ("/bad", &*bad.leak())];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Order");
    window.frames(1_100);
    window.worker.answer(Answer::Deny);
    window.reply(&mut rx);
    for (at, says) in [("/bad", "engine_crashed"), ("/", "ok")] {
        let url = format!("{base}{at}");
        let mut rx = window.call(Request::Navigate { url });
        assert!(window.reply(&mut rx).starts_with(says));
    }
    assert!(window.worker.refusal().is_some());
    window.worker.forget_refusal();
    let _rx = window.click("Order");
    assert!(window.worker.waiting().is_some());
}

#[test]
fn how_many_tabs_the_person_has_is_not_told() {
    const HOME: &str = "<a href='/two' target=_blank>Two</a>";
    let (base, _) = serve(&[("/", HOME)]);
    let mut window = Window::on(&base);
    for _ in 0..20 {
        window.key(TabKey::New);
    }
    assert_eq!(window.tab_count(), 21);
    window.key(TabKey::Nth(1));
    window.press("Two", false);
    window.frame();
    let mut look = window.call(observe());
    let said = window.reply(&mut look);
    let told = said.contains("dialog") || said.contains("tabs are open");
    assert!(said.starts_with("ok") && !told, "{said}");
}

#[test]
fn a_page_the_person_loads_anew_is_their_doing() {
    let (mut window, _, _) = in_a_second_tab(OPENS);
    let mut seen = window.call(observe());
    window.reply(&mut seen);
    let button = mb_page::chrome::refresh_button_rect();
    let at = Some((button.x + 5.0, button.y + 5.0));
    for pressed in [true, false] {
        window.input(WindowInput {
            mouse_position: at,
            left_mouse_pressed: pressed,
            left_mouse_held: pressed,
            ..WindowInput::default()
        });
    }
    window.frames(200);
    let mut now = window.call(observe());
    let said = window.reply(&mut now);
    assert!(said.contains("the person"), "{said}");
    assert!(!said.contains("a script loaded"), "{said}");
}

#[test]
fn a_recording_tells_what_the_person_did_to_the_tabs() {
    // Before the first call of it.
    let (mut window, _, _) = in_a_second_tab(OPENS);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    let dir = window.record("closed-first");
    window.key(TabKey::Nth(2));
    window.key(TabKey::Close);
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    assert!(window.recorded(&dir).contains(r#""person_moved":true"#));
    // And while the agent waited.
    let (mut window, _, _) = in_a_second_tab(OPENS);
    let mut seen = window.call(observe());
    window.reply(&mut seen);
    let dir = window.record("switched");
    let mut rx = window.call(wait_for("Never"));
    window.frames(50);
    window.key(TabKey::Nth(1));
    assert!(window.reply(&mut rx).starts_with("tab_switched"));
    assert!(window.recorded(&dir).contains(r#""person_moved":true"#));
}
