// The person closed all the agent's tabs (docs/tabs.md "사람이 다른 탭에 있을
// 때"): every call is told so, and `open` asks for a new one. (`Window`.)

use super::*;

const NEXT: (&str, &str) = ("/next", "<p>Next</p>");

/// The person has a tab of theirs, and closed the agent's.
fn closed(home: &'static str) -> (Window, String, Arc<Mutex<Vec<String>>>) {
    let pages = [("/", home), ("/mail", "<p>Private</p>"), NEXT];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mail"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(!window.worker.has_tab());
    assert_eq!(window.tab_count(), 1);
    (window, base, asked)
}

fn open(url: &str) -> Request {
    Request::Tabs(TabsAction::Open { url: url.into() })
}

#[test]
fn with_no_tab_every_call_says_so() {
    let (mut window, _, _) = closed("<p>Work</p>");
    let click = Request::Click { id: "e1".into() };
    for request in [observe(), Request::Screenshot, press("Enter"), click] {
        let mut rx = window.call(request);
        // (At once: nobody comes back to it.)
        let said = text(rx.try_recv().unwrap());
        assert!(said.starts_with("tab_closed"), "{said}");
        let nothing = !said.contains("Work") && !said.contains("Private");
        assert!(nothing && !said.contains("# browser"), "{said}");
    }
    let mut rx = window.call(Request::Tabs(TabsAction::List));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert!(said.contains("you have no tab"), "{said}");
    assert!(!said.contains("tabs: "), "{said}");
    assert!(
        !said.contains("Private") && !said.contains("mail"),
        "{said}"
    );
}

#[test]
fn a_new_tab_waits_for_the_person() {
    let (mut window, base, asked) = closed("<p>Work</p>");
    let before = asked.lock().unwrap().len();
    let mut rx = window.call(open(&format!("{base}/next")));
    assert_eq!(window.reply(&mut rx), "");
    assert_eq!(window.tab_count(), 2);
    assert!(window.worker.wants_person() && !window.worker.browser().has_front());
    window.frames(100);
    assert_eq!(asked.lock().unwrap().len(), before, "nothing was asked yet");
    // As any call while they are away.
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut rx).starts_with("person_away"));
    window.worker.park_reply_after = Duration::from_secs(45);
    let mut rx = window.call(open(&format!("{base}/next")));
    window.key(TabKey::Nth(2));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Next"), "{said}");
    // It went there, and into no other one.
    assert_eq!(window.tab_count(), 2);
    assert!(!window.worker.wants_person());
}

#[test]
fn a_closed_tab_is_no_way_around_the_gate() {
    let (mut window, base, _) = closed("<p>Work</p>");
    let other = base.replace("127.0.0.1", "localhost");
    let mut rx = window.call(open(&format!("{other}/next")));
    window.key(TabKey::Nth(2));
    assert_eq!(window.reply(&mut rx), "");
    assert!(matches!(
        window.worker.waiting(),
        Some(Waiting::Approval { .. })
    ));
}

#[test]
fn a_call_that_waited_hears_that_its_tab_is_closed() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), NEXT]);
    for what in [press("Enter"), wait_for("Never")] {
        let mut window = Window::on(&base);
        let waits = matches!(what, Request::WaitFor { .. });
        let mut rx = None;
        if waits {
            rx = Some(window.call(what.clone()));
            window.frame();
        }
        window.key(TabKey::New);
        // (The wait is over as they leave.)
        if waits {
            assert!(
                window
                    .reply(rx.as_mut().unwrap())
                    .starts_with("person_away")
            );
        }
        let mut rx = window.call(what);
        assert_eq!(window.reply(&mut rx), "");
        window.input(WindowInput {
            tab_key: Some(TabKey::Nth(1)),
            ..WindowInput::default()
        });
        window.key(TabKey::Close);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("tab_closed"), "{said}");
    }
}

#[test]
fn a_card_and_a_step_go_with_the_last_tab() {
    const HOME: &str = "<form method=post action='/order'><button>Buy</button></form>
        <input type=password aria-label=Password>";
    for step in [false, true] {
        let (base, asked) = serve(&[("/", HOME)]);
        let mut window = Window::on(&base);
        window.key(TabKey::New);
        window.key(TabKey::Nth(1));
        window.frame();
        let mut rx = if step {
            let id = window.id("Password");
            window.call(Request::Type {
                id,
                text: "x".into(),
                clear: false,
                submit: false,
            })
        } else {
            window.click("Buy")
        };
        window.frame();
        assert!(window.worker.waiting().is_some());
        window.key(TabKey::Close);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("tab_closed"), "{said}");
        assert!(!said.contains("# browser"), "{said}");
        assert!(window.worker.waiting().is_none());
        assert!(!asked.lock().unwrap().contains(&"/order".to_string()));
    }
}

#[test]
fn a_step_whose_tab_a_script_closed_goes_with_the_last_one_too() {
    const HOME: &str = "<button onclick=\"const w = window.open('/login');
        setTimeout(() => w.close(), 2500)\">Go</button>";
    const LOGIN: &str = "<input type=password aria-label=Password>
        <form method=post action='/order'><button>Buy</button></form>";
    for taken in [false, true] {
        let (base, _) = serve(&[("/", HOME), ("/login", LOGIN)]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        let mut rx = if taken {
            window.click("Buy")
        } else {
            let id = window.id("Password");
            window.call(Request::Type {
                id,
                text: "x".into(),
                clear: false,
                submit: false,
            })
        };
        window.frames(1_100);
        if taken {
            window.worker.answer(Answer::TakeOver);
        }
        while window.tab_count() > 1 {
            window.frame();
        }
        assert!(window.worker.waiting().is_some());
        window.key(TabKey::New);
        window.key(TabKey::Nth(1));
        window.key(TabKey::Close);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("tab_closed"), "{said}");
        assert!(window.worker.waiting().is_none());
    }
}

#[test]
fn the_person_gives_an_address_to_an_agent_without_a_tab() {
    let (mut window, _, _) = closed("<p>Work</p>");
    let done = window
        .worker
        .browser()
        .hand_over(&mut WindowInput::default());
    assert!(done);
    window.frames(300);
    assert_eq!(window.tab_count(), 2);
    assert!(window.worker.browser().shows_agent());
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("Private"));
}

#[test]
fn a_recording_that_begins_without_a_tab_has_no_start_page() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), NEXT]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    let dir = window.record("none");
    // (Which looks for the element to name it in the log.)
    let mut rx = window.call(Request::Click { id: "e1".into() });
    assert!(window.reply(&mut rx).starts_with("tab_closed"));
    let log = window.recorded(&dir);
    let mut lines = log.lines();
    assert!(
        lines.next().unwrap().contains(r#""start_url":null"#),
        "{log}"
    );
    let step = lines.next().unwrap();
    assert!(step.contains("tab_closed"), "{log}");
    assert!(step.contains(r#""person_moved":true"#), "{log}");
}

#[test]
fn the_agent_does_not_close_its_last_tab() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), NEXT]);
    let mut window = Window::on(&base);
    let mut rx = window.call(open(&format!("{base}/next")));
    assert!(window.reply(&mut rx).starts_with("ok"));
    // The person closes the one it began in.
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_stays_open"), "{said}");
    assert!(window.worker.has_tab());
}

#[test]
fn a_call_for_a_tab_waits_on_after_a_pause() {
    let (mut window, base, _) = closed("<p>Work</p>");
    window.worker.pause();
    let mut rx = window.call(open(&format!("{base}/next")));
    assert_eq!(window.reply(&mut rx), "");
    window.worker.resume();
    assert_eq!(window.reply(&mut rx), "");
    assert!(window.worker.wants_person());
    assert_eq!(window.tab_count(), 2);
    window.key(TabKey::Nth(2));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Next"), "{said}");
}

#[test]
fn an_empty_tab_can_be_the_agents_last() {
    let home = "<button onclick=\"const w = window.open('');
        setTimeout(() => w.location = '/next', 60000)\">Go</button>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), NEXT])));
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.key(TabKey::Close);
    window.frames(50);
    assert_eq!(window.tab_count(), 2);
    let said = window.run(observe());
    assert!(said.contains("closed your tab t1"), "{said}");
    // It goes on there.
    let said = window.run(Request::Navigate {
        url: format!("{base}/next"),
    });
    assert!(said.contains("Next"), "{said}");
}

#[test]
fn a_crashed_tab_the_person_closed_does_not_stop_the_next_one() {
    for how in ["open", "same frame", "paused", "handed"] {
        let bad = format!(
            "<p id=p>One</p><script>setTimeout(() =>
                document.getElementById('p').textContent = '{}', 1500)</script>",
            crashing_text()
        );
        let (base, asked) = serve(Box::leak(Box::new([
            ("/", &*bad.leak()),
            ("/n", "<p>New</p>"),
        ])));
        let mut window = Window::with_fonts(&base, true);
        window.frames(2_000);
        assert!(window.worker.browser().state().failure().is_some());
        window.key(TabKey::New);
        if how == "paused" {
            window.worker.pause();
        }
        window.key(TabKey::Nth(1));
        if how == "same frame" {
            // (As the window does it: the call comes before the frame is drawn.)
            let mut input = WindowInput {
                tab_key: Some(TabKey::Close),
                ..WindowInput::default()
            };
            window.worker.browser().route(&mut input);
            window.worker.follow_tabs();
        } else {
            window.key(TabKey::Close);
            window.frames(50);
        }
        let url = format!("{base}/n");
        let mut rx = if how == "handed" {
            window.enter(&url);
            assert!(window.hand_over());
            window.frames(300);
            window.call(observe())
        } else {
            window.call(Request::Tabs(TabsAction::Open { url }))
        };
        window.frames(50);
        window.worker.resume();
        window.frames(50);
        window.key(TabKey::Nth(2));
        let said = window.reply(&mut rx);
        assert!(
            said.starts_with("ok") && said.contains("New"),
            "{how}: {said}"
        );
        assert!(asked.lock().unwrap().iter().any(|line| line.contains("/n")));
    }
}

#[test]
fn a_card_ends_with_the_last_tab_though_an_open_comes_at_once() {
    let page = "<form method=post action='/order'><button>Buy</button></form>";
    let (base, asked) = serve(Box::leak(Box::new([("/", page), ("/n", "<p>New</p>")])));
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    let mut buy = window.click("Buy");
    window.frame();
    assert!(window.worker.waiting().is_some());
    // (As the window does it: the call comes before the frame is drawn.)
    let mut input = WindowInput {
        tab_key: Some(TabKey::Close),
        ..WindowInput::default()
    };
    window.worker.browser().route(&mut input);
    window.worker.follow_tabs();
    let url = format!("{base}/n");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    assert!(window.worker.waiting().is_none());
    assert!(window.reply(&mut buy).starts_with("tab_closed"));
    window.key(TabKey::Nth(2));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("New"), "{said}");
    assert!(!asked.lock().unwrap().iter().any(|line| line == "/order"));
}

/// They close the tab in front, and what comes next comes before that is drawn,
/// as the window does it.
fn close_in_the_frame(window: &mut Window) {
    let mut input = WindowInput {
        tab_key: Some(TabKey::Close),
        ..WindowInput::default()
    };
    window.worker.browser().route(&mut input);
    window.worker.follow_tabs();
}

#[test]
fn a_call_that_waited_ends_with_the_last_tab_though_an_open_comes_at_once() {
    let sends = "<p>One</p><form id=f method=post action='/order'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    for card in [false, true] {
        let (base, _) = serve(Box::leak(Box::new([
            ("/", if card { sends } else { "<p>One</p>" }),
            ("/n", "<p>New</p>"),
        ])));
        let mut window = Window::on(&base);
        window.key(TabKey::New);
        if card {
            window.key(TabKey::Nth(1));
            while !window.worker.asks_alone() {
                window.frame();
            }
        }
        let mut waits = window.call(press("Tab"));
        window.frame();
        if !card {
            // (There and gone at once.)
            let mut input = WindowInput {
                tab_key: Some(TabKey::Nth(1)),
                ..WindowInput::default()
            };
            window.worker.browser().route(&mut input);
        }
        close_in_the_frame(&mut window);
        let url = format!("{base}/n");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        let said = window.reply(&mut waits);
        assert!(said.starts_with("tab_closed"), "{card}: {said}");
        window.key(TabKey::Nth(2));
        let said = window.reply(&mut rx);
        assert!(said.starts_with("ok") && said.contains("New"), "{said}");
    }
}

#[test]
fn a_step_under_a_card_ends_with_the_last_tab_though_an_open_comes_at_once() {
    let page = "<input type=password aria-label=Password><form id=f method=post action='/order'>\
        </form><script>setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    let (base, _) = serve(Box::leak(Box::new([("/", page), ("/n", "<p>New</p>")])));
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    let id = window.id("Password");
    let mut step = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    while !window.worker.asks_alone() {
        window.frame();
    }
    close_in_the_frame(&mut window);
    let url = format!("{base}/n");
    let _rx = window.call(Request::Tabs(TabsAction::Open { url }));
    assert!(window.reply(&mut step).starts_with("tab_closed"));
    assert!(window.worker.waiting().is_none());
}

#[test]
fn what_they_sent_under_a_wait_is_told_with_the_last_tab_gone() {
    let page = "<form id=f method=post action='/order'><button>Buy</button></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1200);</script>";
    for sends in [true, false] {
        let (base, _) = serve(Box::leak(Box::new([
            ("/", page),
            ("/order|1500", "<p>Ordered</p>"),
        ])));
        let mut window = Window::on(&base);
        window.key(TabKey::New);
        window.key(TabKey::Nth(1));
        let mut rx = window.call(Request::WaitFor {
            text: Some("Never".into()),
            id: None,
            timeout_ms: 20_000,
        });
        while window.worker.waiting().is_none() {
            window.frame();
        }
        window.frames(1_100);
        if sends {
            window.press("Buy", false);
            window.frames(200);
        }
        window.key(TabKey::Close);
        window.frame();
        let Ok(Reply::Error(report)) = rx.try_recv() else {
            panic!("no error");
        };
        let word = match sends {
            true => "they sent that themselves",
            false => "that was not sent",
        };
        assert_eq!(report.code, "tab_closed");
        assert!(report.hint.contains(word), "{}", report.hint);
    }
}

/// The person has a password step, and the call that led there got an answer.
fn step_that_waits(window: &mut Window) -> Request {
    let id = window.id("Password");
    let request = Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    };
    let mut step = window.call(request.clone());
    window.frame();
    window.worker.park_reply_after = Duration::ZERO;
    window.reply(&mut step);
    window.worker.park_reply_after = Duration::from_secs(45);
    request
}

#[test]
fn a_call_that_comes_back_hears_of_the_tab_it_got_since() {
    let page = "<input type=password aria-label=Password>";
    let (base, _) = serve(Box::leak(Box::new([("/", page), ("/n", "<p>New</p>")])));
    let mut window = Window::on(&base);
    let again = step_that_waits(&mut window);
    window.key(TabKey::New);
    window.enter(&format!("{base}/n"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(!window.worker.has_tab() && window.hand_over());
    window.frames(100);
    let mut rx = window.call(again);
    window.frame();
    let Ok(Reply::Error(report)) = rx.try_recv() else {
        panic!("no error");
    };
    assert_eq!(report.code, "tab_closed");
    assert!(!report.message.contains("none"), "{}", report.message);
    assert!(
        report.hint.starts_with("Your call did run"),
        "{}",
        report.hint
    );
    assert!(report.hint.contains("`observe`"), "{}", report.hint);
}

#[test]
fn what_ended_as_another_call_came_is_not_kept_for_later() {
    let sends = "<input type=password aria-label=Password><form id=f method=post
        action='/order'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    let page = "<input type=password aria-label=Password>";
    let (base, _) = serve(Box::leak(Box::new([("/", sends), ("/n", page)])));
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    let again = step_that_waits(&mut window);
    while !window.worker.asks_alone() {
        window.frame();
    }
    close_in_the_frame(&mut window);
    let url = format!("{base}/n");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    window.key(TabKey::Nth(2));
    assert!(window.reply(&mut rx).starts_with("ok"));
    // The same box there: that is a new step.
    let _rx = window.call(again);
    window.frame();
    assert!(window.worker.waiting().is_some());
}

#[test]
fn what_was_approved_is_still_told_when_it_got_another_tab() {
    let order = "<form method=post action='/order'><button>Order</button></form>";
    let more = "<p>Ordered</p><form id=f method=post action='/extra'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = [("/", order), ("/order", more), ("/n", "<p>New</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let id = window.id("Order");
    let again = Request::Click { id };
    let mut rx = window.call(again.clone());
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    window.frames(200);
    window.worker.park_reply_after = Duration::ZERO;
    window.reply(&mut rx);
    window.worker.park_reply_after = Duration::from_secs(45);
    window.key(TabKey::New);
    window.enter(&format!("{base}/n"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(!window.worker.has_tab() && window.hand_over());
    let mut rx = window.call(again);
    let said = window.reply(&mut rx);
    assert!(said.contains("you had then"), "{said}");
    assert!(said.contains("and it ran"), "{said}");
}
