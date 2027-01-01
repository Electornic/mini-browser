// What the agent is told of its tabs, and which of what the person does there
// counts, in the odd cases. (`Window`.)

use super::*;

/// The error's hint and the rest of it.
fn error(window: &mut Window, rx: &mut oneshot::Receiver<Reply>) -> (String, String) {
    for _ in 0..8 {
        if let Ok(Reply::Error(report)) = rx.try_recv() {
            let hint = report.hint.clone();
            return (hint, text(Reply::Error(report)));
        }
        window.frame();
    }
    panic!("no error");
}

fn booms() -> String {
    format!(
        "<p id=p>One</p><button onclick=\"window.open('/two')\">Go</button>
         <button onclick=\"document.getElementById('p').textContent = '{}'\">Boom</button>",
        crashing_text()
    )
}

#[test]
fn a_crash_in_a_tab_the_agent_has_left_is_of_that_tab() {
    let home = booms();
    let pages = [("/", &*home.leak()), ("/two", "<p>Two</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.key(TabKey::Nth(1));
    window.press("Boom", false);
    window.frames(100);
    window.key(TabKey::Nth(2));
    window.frame();
    let mut rx = window.call(observe());
    let (hint, said) = error(&mut window, &mut rx);
    assert!(said.starts_with("engine_crashed"), "{said}");
    assert!(said.contains("tab t1"), "{said}");
    assert!(!hint.contains("No page is open"), "{hint}");
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("Two"));
}

#[test]
fn a_call_under_a_question_hears_of_that_first() {
    let home = booms();
    let two = "<p>Two</p><form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = [("/", &*home.leak()), ("/two", two)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let _asks = window.click("Go");
    window.frame();
    window.key(TabKey::Nth(1));
    window.press("Boom", false);
    window.frames(100);
    let mut rx = window.call(press("Tab"));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("approval_pending"), "{said}");
}

#[test]
fn a_page_that_panics_in_a_new_tab_leaves_the_agent_there() {
    let bad = format!("<p>{}</p>", crashing_text());
    let pages = [("/", OPENS), ("/two", &*bad.leak()), ("/ok", "<p>Fine</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let (template, ..) = worker_on(&serve_page(), mb_agent::ApproveMode::Deny);
    let mut options = template.options().clone();
    options.agent.system_fonts = true;
    let mut worker = Worker::new(options);
    let go = |path: &str| Request::Navigate {
        url: format!("{base}{path}"),
    };
    let home = text(worker.process(&go("/")));
    let line = home.lines().find(|line| line.contains("\"Go\"")).unwrap();
    let id = line[1..line.find(']').unwrap()].to_string();
    let Reply::Error(crash) = worker.process(&Request::Click { id }) else {
        panic!("no crash");
    };
    assert!(crash.message.contains("your tab t2"), "{}", crash.message);
    assert!(
        crash.hint.contains("another of your tabs"),
        "{}",
        crash.hint
    );
    // What it is told to do works.
    let said = text(worker.process(&go("/ok")));
    assert!(said.starts_with("ok") && said.contains("Fine"), "{said}");
}

#[test]
fn a_page_the_agent_saw_is_not_called_another() {
    let (mut window, _, _) = in_a_second_tab(OPENS);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    // The person passes through its other tab on the way to one of theirs.
    window.key(TabKey::Nth(2));
    window.frame();
    window.key(TabKey::New);
    let mut rx = window.call(press("Tab"));
    window.frames(30);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn what_was_not_typed_is_told_however_its_question_ends() {
    for how in ["taken over", "closed", "closed itself", "refused"] {
        let ms = if how == "closed itself" {
            1_500
        } else {
            60_000
        };
        let home = format!(
            "<p>One</p><input id=q onfocus=\"if (!window.w) {{ window.w = window.open('/two');
                setTimeout(() => window.w.close(), {ms}) }}\">"
        );
        let two = "<form id=f method=post action='/order'></form>
            <script>document.getElementById('f').submit()</script>";
        let pages = [("/", &*home.leak()), ("/two", two)];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let id = window.id("textbox");
        let mut rx = window.call(Request::Type {
            id,
            text: "hello".into(),
            clear: false,
            submit: false,
        });
        window.frames(1_050);
        match how {
            "taken over" => {
                window.worker.answer(Answer::TakeOver);
                window.frames(1_050);
                window.worker.answer(Answer::HandBack);
            }
            "closed" => window.key(TabKey::Close),
            "refused" => window.worker.answer(Answer::Deny),
            _ => window.frames(1_200),
        }
        let said = window.reply(&mut rx);
        assert!(said.contains("nothing was typed"), "{how}: {said}");
    }
}

#[test]
fn a_look_after_the_person_closed_the_tab_says_so() {
    let (mut window, _, _) = in_a_second_tab(OPENS);
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    window.key(TabKey::Close);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains("the person closed your tab t2"), "{said}");
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(!said.contains("closed your tab"), "{said}");
}

#[test]
fn a_press_on_a_narrow_tab_is_not_on_its_close_button() {
    use mb_page::tab_strip::{StripPart, part_at};
    let (base, _) = serve(&[("/", "<p>One</p>")]);
    let mut window = Window::with(&base, |agent| agent.viewport_width = 700);
    for _ in 0..5 {
        let url = format!("{base}/");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        window.reply(&mut rx);
    }
    window.key(TabKey::New);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    window.frame();
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    // Its icon, where the `x` is once it is in front.
    let part = |front, at| part_at(700.0, 8, front, at);
    let mut spots = (0..700).map(|x| (x as f32, 20.0));
    let on_it = |at: &(f32, f32)| {
        (part(0, *at), part(2, *at)) == (Some(StripPart::Tab(2)), Some(StripPart::Close(2)))
    };
    let (x, y) = spots.find(on_it).unwrap();
    let came = Instant::now();
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 3 }));
    window.reply(&mut rx);
    for down in [true, false] {
        window.input(WindowInput {
            mouse_position: Some((x + 1.0, y)),
            left_mouse_pressed: down,
            left_mouse_held: down,
            came: Some(came),
            ..WindowInput::default()
        });
    }
    assert_eq!(window.tab_count(), 8);
}

#[test]
fn what_the_person_presses_in_the_agents_tab_opens_as_theirs() {
    // (By a script of the page, during a step they have.)
    let (other, _) = serve(&[("/login", "<p>Other</p>")]);
    let home = format!(
        "<p>One</p><label for=p>Password</label><input type=password id=p>
         <button onclick=\"window.open('{other}/login', 'pop')\">With</button>"
    );
    let (base, _) = serve(Box::leak(Box::new([("/", &*home.leak())])));
    let mut window = Window::on(&base);
    let id = window.id("textbox");
    let _handed = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frame();
    window.press("With", false);
    window.frames(300);
    assert_eq!(window.tab_count(), 2);
    assert!(window.agents_page().contains("/login"));
}

#[test]
fn a_window_that_is_told_of_no_other_is_whose_press_opened_it() {
    // (As a link with `rel=noopener`, also when there is one called so.)
    let (other, _) = serve(&[("/login", "<p>Other</p>")]);
    let home = format!(
        "<p>One</p><button onclick=\"window.open('/two', 'pop')\">Mine</button>
         <button onclick=\"window.open('{other}/login', '_blank', 'noopener')\">Apart</button>
         <button onclick=\"window.open('{other}/login', 'pop', 'noreferrer')\">Named</button>"
    );
    let pages = [("/", &*home.leak()), ("/two", "<p>Two</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Mine");
    assert!(window.reply(&mut rx).contains("t2 (this one)"));
    for name in ["Apart", "Named"] {
        window.key(TabKey::Nth(1));
        let tabs = window.tab_count();
        window.press(name, false);
        window.frames(200);
        assert!(window.worker.away_now(), "{name}");
        assert_eq!(window.tab_count(), tabs + 1);
        assert_eq!(window.worker.browser().tab_count(), 2);
    }
    // The agent's own press opens one of its.
    window.key(TabKey::Nth(1));
    window.frame();
    let _asks = window.click("Apart");
    assert!(window.worker.waiting().is_some());
}

/// The agent in t2 (`back`: in t1, with t2 behind), and the person closes that.
fn t2_closed(back: bool) -> Window {
    let (mut window, ..) = in_a_second_tab(OPENS);
    if back {
        let select = Request::Tabs(TabsAction::Select { tab: 1 });
        let mut rx = window.call(select);
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.key(TabKey::Nth(2));
    }
    window.key(TabKey::Close);
    window.frame();
    window
}

#[test]
fn a_tab_the_person_closed_is_told_whatever_is_called_next() {
    let list = || Request::Tabs(TabsAction::List);
    for (back, request) in [
        (false, list()),
        (true, list()),
        (true, observe()),
        (true, press("Tab")),
        (true, Request::Tabs(TabsAction::Select { tab: 2 })),
        (true, Request::Tabs(TabsAction::Close { tab: 2 })),
    ] {
        let mut window = t2_closed(back);
        let mut rx = window.call(request.clone());
        let said = window.reply(&mut rx);
        assert!(
            said.contains("person closed your tab t2"),
            "{request:?}: {said}"
        );
        assert_eq!(said.matches("closed your tab").count(), 1, "{said}");
        // Once.
        let mut rx = window.call(press("Tab"));
        let said = window.reply(&mut rx);
        assert!(said.starts_with("ok"), "{said}");
        assert!(!said.contains("closed your tab"), "{said}");
    }
}

#[test]
fn a_picture_does_not_stand_for_the_word_of_a_closed_tab() {
    let mut window = t2_closed(false);
    let mut shot = window.call(Request::Screenshot);
    window.frame();
    assert!(matches!(shot.try_recv(), Ok(Reply::Screenshot { .. })));
    let mut rx = window.call(press("Tab"));
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(said.contains("The person closed your tab t2"), "{said}");
}

#[test]
fn a_wait_whose_question_the_person_closed_only_waited() {
    let two = "<p>Two</p><form id=f method=post action='/order'></form>
        <script>setTimeout(() => document.getElementById('f').submit(), 300)</script>";
    let pages = [("/", OPENS), ("/two", two)];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut wait = window.call(Request::WaitFor {
        text: Some("Never".into()),
        id: None,
        timeout_ms: 30_000,
    });
    window.frames(600);
    assert!(window.worker.waiting().is_some());
    window.key(TabKey::Close);
    let (hint, said) = error(&mut window, &mut wait);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(said.contains("was not sent"), "{said}");
    assert!(hint.starts_with("Your wait ended there."), "{hint}");
    assert!(!asked.lock().unwrap().contains(&"/order".to_string()));
}

#[test]
fn a_step_of_theirs_in_a_tab_they_close_may_be_done() {
    let sign_in = "<form method=post action='/in'>
        <input type=password aria-label=Password><button>Sign in</button></form>";
    let pay = "<form method=post action='/order'><button>Pay</button></form>";
    let pages = [
        ("/", OPENS),
        ("/two", &*format!("{sign_in}{pay}").leak()),
        ("/in", "<p>Done, close this window</p>"),
        ("/order", "<p>Done, close this window</p>"),
    ];
    for (takes_over, sent) in [(false, "/in"), (true, "/order")] {
        let (base, asked) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        let mut rx = if takes_over {
            let rx = window.click("Pay");
            window.frames(1_100);
            window.worker.answer(Answer::TakeOver);
            window.frame();
            window.press("Pay", false);
            rx
        } else {
            let id = window.id("Password");
            let rx = window.call(Request::Type {
                id,
                text: "x".into(),
                clear: false,
                submit: false,
            });
            window.frame();
            window.press("Sign in", false);
            rx
        };
        window.frames(200);
        assert!(asked.lock().unwrap().contains(&sent.to_string()));
        window.key(TabKey::Close);
        let (hint, said) = error(&mut window, &mut rx);
        assert!(said.starts_with("tab_closed"), "{said}");
        assert!(hint.contains("Whether they finished it"), "{hint}");
        assert!(!hint.contains("not sent or done"), "{hint}");
    }
}

#[test]
fn a_wait_that_ends_in_a_crash_is_asked_nothing_more() {
    let two = format!(
        "<p id=p>Two</p><button onclick=\"document.getElementById('p').textContent =
            '{}'\">Boom</button>",
        crashing_text()
    );
    let pages = [
        (
            "/",
            "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
             <form id=f method=post action='/order'></form>
             <script>document.addEventListener('visibilitychange', () => {
                if (!document.hidden) setTimeout(() => document.getElementById('f').submit(), 300)
             })</script>",
        ),
        ("/two", &*two.leak()),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut wait = window.call(wait_for("Never"));
    window.press("Boom", false);
    window.frames(100);
    assert!(window.reply(&mut wait).starts_with("engine_crashed"));
    window.key(TabKey::Nth(1));
    window.frames(700);
    // (It is a question of the page's own.)
    assert!(window.worker.asks_alone());
}

#[test]
fn what_the_page_tried_under_a_card_is_not_the_calls() {
    let pages = [
        (
            "/",
            "<form method=post action='/order'><button>Order</button></form>
             <a id=l href='http://ads.test/x'></a>
             <script>setTimeout(() => document.getElementById('l').click(), 600)</script>",
        ),
        ("/order", "<p>Ordered</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with(&base, |agent| agent.allow_origins = vec![base.clone()]);
    let mut rx = window.click("Order");
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Ordered"), "{said}");
}

#[test]
fn a_tab_the_agent_never_heard_of_is_not_told() {
    let home = "<input type=password aria-label=Password>
        <button onclick=\"window.open('/two')\">Help</button>";
    let pages = [("/", home), ("/two", "<p>Two</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let id = window.id("Password");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frame();
    window.press("Help", false);
    window.frames(100);
    assert_eq!(window.worker.browser().tab_count(), 2);
    window.key(TabKey::Close);
    window.frames(1_100);
    window.worker.answer(Answer::HandoffDone);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert!(!said.contains("closed your tab"), "{said}");
}

#[test]
fn a_card_whose_window_went_elsewhere_is_answered_still() {
    let home = "<form id=f method=post action='/pay' target=pop></form>
        <button onclick=\"window.open('', 'pop');
            document.getElementById('f').submit()\">Pay</button>
        <button onclick=\"const w = window.open('', 'pop'); 
            w.location = location.href.replace('127.0.0.1', 'localhost') + 'pay';
            setTimeout(() => w.location = '/late', 700)\">Go</button>";
    // The person pays on the page, or its script sends the window elsewhere.
    for (name, by_person, sent) in [("Pay", true, 1), ("Go", false, 0)] {
        for approve in [false, true] {
            let pages = [("/", home), ("/pay", "<p>Paid</p>")];
            let (base, asked) = serve(Box::leak(Box::new(pages)));
            let mut window = Window::on(&base);
            let mut rx = window.click(name);
            window.frames(1_100);
            if by_person {
                window.press(name, false);
            }
            window.frames(300);
            window.key(TabKey::Nth(1));
            window.frames(1_100);
            assert!(window.worker.browser().held_action().is_some());
            window.worker.answer(match approve {
                true => Answer::Approve,
                false => Answer::Deny,
            });
            let said = window.reply(&mut rx);
            assert!(!said.contains("could not be asked"), "{said}");
            let went = approve && by_person;
            assert_eq!(said.starts_with("ok"), went, "{said}");
            assert_eq!(said.starts_with("approval_denied"), !went, "{said}");
            let paid = |asked: &Mutex<Vec<String>>| {
                let asked = asked.lock().unwrap();
                asked.iter().filter(|one| one.contains("/pay")).count()
            };
            assert_eq!(paid(&asked), sent, "{said}");
        }
    }
}

#[test]
fn a_closed_tab_the_agent_hears_of_late_is_told() {
    let home = "<form method=post action='/order' target=_blank><button>Order</button></form>";
    let pages = [("/", home), ("/order", "<p>Ordered</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let id = window.id("Order");
    window.worker.park_reply_after = Duration::ZERO;
    let mut rx = window.call(Request::Click { id: id.clone() });
    assert!(window.reply(&mut rx).starts_with("still_waiting"));
    window.worker.park_reply_after = Duration::from_secs(45);
    window.frames(1_050);
    window.worker.answer(Answer::Approve);
    window.frames(100);
    window.key(TabKey::Close);
    window.frames(50);
    let mut rx = window.call(Request::Click { id });
    assert!(window.reply(&mut rx).contains("t2 (this one)"));
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains("the person closed your tab t2"), "{said}");
}

#[test]
fn a_second_click_does_not_go_to_a_tab_the_first_brought_up() {
    let home =
        "<button onclick=\"window.w ? w.focus() : window.w = window.open('/two')\">Go</button>";
    let pages = [("/", home), ("/two", "<button>Delete</button>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.key(TabKey::Nth(1));
    window.frames(50);
    let mut person = crate::window_mode::Person::default();
    let switched = |window: &Window| window.shown.as_ref().unwrap().switched;
    let brought_up = switched(&window);
    person.is_shown(&mut window.worker, brought_up);
    let mut arrives = |window: &mut Window| {
        std::thread::sleep(Duration::from_millis(2));
        let press = WindowInput {
            mouse_position: Some((20.0, 100.0)),
            left_mouse_pressed: true,
            came: Some(Instant::now()),
            ..WindowInput::default()
        };
        let mut there = press.clone();
        let brought_up = switched(window);
        person.is_shown(&mut window.worker, brought_up);
        person.let_go_early(&mut there, &window.worker.picture(), &[]);
        there.left_mouse_pressed
    };
    assert!(arrives(&mut window));
    window.press("Go", false);
    assert!(switched(&window));
    // The window shows t1 still.
    assert!(!arrives(&mut window));
    window.frame();
    arrives(&mut window);
    assert!(arrives(&mut window));
}

#[test]
fn what_could_not_be_sent_any_more_was_not_refused() {
    let home = "<form id=f method=post action='/pay' target=pop></form>
        <button onclick=\"window.w = window.open('/two', 'pop')\">Go</button>
        <button onclick=\"document.getElementById('f').submit();
            setTimeout(() => window.w.close(), 700)\">Pay</button>";
    let pages = [("/", home), ("/two", "<p>Two</p>")];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.select(1);
    let mut rx = window.click("Pay");
    window.frames(1_300);
    window.worker.answer(Answer::Approve);
    let (hint, said) = error(&mut window, &mut rx);
    assert!(said.contains("The person approved this, but"), "{said}");
    assert!(hint.starts_with("Nobody refused it"), "{hint}");
    assert_eq!(asked.lock().unwrap().join(" "), "/ /two");
}

#[test]
fn after_calls_sent_together_the_agent_is_where_the_last_put_it() {
    let home = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
        <form action='/sent'><input name=q value=x></form><script>
        setTimeout(() => document.querySelector('p').textContent = 'Ready', 300)</script>";
    let pages = [
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/sent", "<p>Sent</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let (go, field) = (window.id("Go"), window.id("textbox"));
    let calls = [
        wait_for("Ready"),
        Request::Click { id: go },
        Request::Tabs(TabsAction::Select { tab: 1 }),
    ];
    let mut calls = calls.map(|request| window.call(request));
    window.frames(600);
    for rx in &mut calls {
        assert!(window.reply(rx).starts_with("ok"));
    }
    let mut rx = window.call(Request::Type {
        id: field,
        text: "y".into(),
        clear: false,
        submit: true,
    });
    let said = window.reply(&mut rx);
    assert!(
        said.starts_with("ok") && said.contains("/sent?q=xy"),
        "{said}"
    );
}

/// The id `said` gives what is called `name`.
pub(super) fn id_in(said: &str, name: &str) -> String {
    let line = said.lines().find(|line| line.contains(name)).unwrap();
    let id = line.trim_start().trim_start_matches('[');
    id.split(']').next().unwrap().into()
}

const READY: &str = "<script>setTimeout(() =>
    document.querySelector('p').textContent = 'Ready', 300)</script>";

#[test]
fn a_picture_after_a_wait_keeps_the_ids_of_that() {
    let home = format!("<p>One</p><a href='/two'>Next</a>{READY}");
    let two = "<p>Two</p><button>Pay</button>";
    let (base, _) = serve(Box::leak(Box::new([("/", &*home.leak()), ("/two", two)])));
    let mut window = Window::on(&base);
    let id = window.id("Next");
    let calls = [
        wait_for("Ready"),
        Request::Click { id },
        Request::Screenshot,
    ];
    let [mut wait, mut click, mut picture] = calls.map(|request| window.call(request));
    window.frames(900);
    window.reply(&mut wait);
    let said = window.reply(&mut click);
    assert!(matches!(picture.try_recv(), Ok(Reply::Screenshot { .. })));
    let id = id_in(&said, "Pay");
    let mut rx = window.call(Request::Click { id });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn the_agent_is_in_the_tab_that_crashed_also_after_a_wait() {
    let home = format!("<p>One</p><button onclick=\"window.open('/two')\">Go</button>{READY}");
    let two = format!("<p id=x>{}</p>", crashing_text());
    let pages = [
        ("/", &*home.leak()),
        ("/two", &*two.leak()),
        ("/ok", "<p>Fine</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let id = window.id("Go");
    let mut wait = window.call(wait_for("Ready"));
    let mut click = window.call(Request::Click { id });
    window.frames(900);
    window.reply(&mut wait);
    assert!(window.reply(&mut click).starts_with("engine_crashed"));
    let mut rx = window.call(Request::Navigate {
        url: format!("{base}/ok"),
    });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn a_queued_call_that_a_pause_held_is_for_the_page_before_still() {
    let home = format!("<p>One</p><a href='/form'>Next</a>{READY}");
    let form = format!(
        "{FORM}<p id=t>x</p><script>setTimeout(() =>
            document.getElementById('t').textContent = 'Soon', 900)</script>"
    );
    let pages = [
        ("/", &*home.leak()),
        ("/form", &*form.leak()),
        ("/sent", "<p>Sent</p>"),
    ];
    let (base, seen) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let id = window.id("Next");
    let calls = [
        wait_for("Ready"),
        Request::Click { id },
        wait_for("Soon"),
        press("Enter"),
    ];
    let mut calls = calls.map(|request| window.call(request));
    window.frames(700);
    window.worker.pause();
    window.frames(50);
    window.worker.resume();
    window.frames(1_500);
    let said = calls.each_mut().map(|rx| window.reply(rx));
    let codes = said.each_ref().map(|said| said.lines().next().unwrap());
    assert_eq!(codes, ["ok", "ok", "paused", "page_changed"]);
    let seen = seen.lock().unwrap();
    assert!(!seen.iter().any(|one| one.contains("/sent")), "{seen:?}");
}

#[test]
fn a_refusal_behind_is_told_though_its_result_went_to_nobody() {
    let home = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
        <form method=post action='/order'><button>Order</button></form>";
    let two = "<a href='http://ads.test/x'>x</a><script>setTimeout(() =>
        document.querySelector('a').click(), 1500)</script>";
    let pages = [("/", home), ("/two", two), ("/order", "<p>Ordered</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with(&base, |agent| agent.allow_origins = vec![base.clone()]);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.key(TabKey::Nth(1));
    window.frames(50);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    window.frames(3_000);
    let boxes = window.worker.browser().element_boxes();
    let order = boxes.iter().find(|one| one.name == "Order").unwrap();
    let id = mb_agent::id_text(order.id);
    let mut rx = window.call(Request::Click { id });
    window.frames(1_100);
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut rx).starts_with("still_waiting"));
    window.worker.answer(Answer::Approve);
    window.frames(50);
    let refused = "a navigation in tab t2 was refused";
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert_eq!(said.matches(refused).count(), 1, "{said}");
    let mut rx = window.call(observe());
    assert!(!window.reply(&mut rx).contains(refused));
}

#[test]
fn a_picture_does_not_tell_which_tab_the_agent_is_in() {
    let home = "<p>Home</p><button onclick=\"window.open('/two')\">Go</button>";
    let pages = [
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/three", "<p>Three</p>"),
    ];
    let (base, seen) = serve(Box::leak(Box::new(pages)));
    for (key, code) in [
        (TabKey::Nth(1), "tab_switched"),
        (TabKey::Close, "tab_closed"),
    ] {
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        window.key(key);
        window.frames(50);
        let mut rx = window.call(Request::Screenshot);
        assert!(matches!(rx.try_recv(), Ok(Reply::Screenshot { .. })));
        let mut rx = window.call(Request::Navigate {
            url: format!("{base}/three"),
        });
        let said = window.reply(&mut rx);
        assert!(said.starts_with(code), "{said}");
        assert!(!seen.lock().unwrap().iter().any(|one| one == "/three"));
    }
}

#[test]
fn without_a_window_a_call_that_was_cancelled_told_nothing() {
    let home = "<p>Home</p><button onclick=\"window.open('/slow')\">Go</button>";
    let slow = format!("<p>Two</p>{FORM}");
    let pages = [("/", home), ("/slow|400", &*slow.leak())];
    let (base, seen) = serve(Box::leak(Box::new(pages)));
    let (template, ..) = worker_on(&serve_page(), mb_agent::ApproveMode::Auto);
    let mut options = template.options().clone();
    options.start_url = None;
    let (jobs, queue) = std::sync::mpsc::channel::<Job>();
    let worker = std::thread::spawn(move || run(options, queue));
    let call = |request: Request| {
        let (reply, rx) = oneshot::channel();
        jobs.send(Job { request, reply }).unwrap();
        rx
    };
    let url = format!("{base}/");
    let said = text(call(Request::Navigate { url }).blocking_recv().unwrap());
    let id = id_in(&said, "Go");
    let click = call(Request::Click { id });
    while !seen.lock().unwrap().iter().any(|one| one == "/slow") {
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(click);
    let said = text(call(press("Enter")).blocking_recv().unwrap());
    assert!(said.starts_with("tab_switched"), "{said}");
    assert!(!seen.lock().unwrap().iter().any(|one| one.contains("/sent")));
    drop(jobs);
    worker.join().unwrap();
}

#[test]
fn a_refusal_behind_is_told_after_a_crash_too() {
    let home = format!(
        "<p id=x>One</p><button onclick=\"window.open('/two')\">Go</button>
        <button onclick=\"document.getElementById('x').textContent = '{}'\">Boom</button>",
        crashing_text()
    );
    let two = "<a href='http://ads.test/x'>x</a><script>setTimeout(() =>
        document.querySelector('a').click(), 1500)</script>";
    let pages = [("/", &*home.leak()), ("/two", two)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let sites = vec![base.clone()];
    window.worker.browser().set_allow_origins(sites);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.select(1);
    window.frames(3_000);
    let boxes = window.worker.browser().element_boxes();
    let boom = boxes.iter().find(|one| one.name == "Boom").unwrap();
    let id = mb_agent::id_text(boom.id);
    let mut rx = window.call(Request::Click { id });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("engine_crashed"), "{said}");
    let refused = "a navigation in tab t2 was refused";
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert_eq!(said.matches(refused).count(), 1, "{said}");
}

#[test]
fn a_held_call_that_comes_again_is_for_the_page_it_knows_now() {
    let home = "<form method=post action='/order'><button>Order</button></form>";
    let pages = [("/", home), ("/order", "<p>Ordered</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let id = window.id("Order");
    let order = Request::Click { id };
    window.worker.park_reply_after = Duration::ZERO;
    let mut rx = window.call(order.clone());
    assert!(window.reply(&mut rx).starts_with("still_waiting"));
    window.worker.pause();
    let mut rx = window.call(press("Tab"));
    assert!(window.reply(&mut rx).starts_with("paused"));
    window.key(TabKey::New);
    window.frames(50);
    window.key(TabKey::Nth(1));
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    window.frames(100);
    window.worker.park_reply_after = Duration::from_secs(45);
    let mut rx = window.call(order);
    assert!(window.reply(&mut rx).contains("/order"));
    let mut rx = window.call(press("Tab"));
    window.frames(20);
    window.worker.resume();
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn what_was_not_sent_is_told_after_a_page_that_crashes_again() {
    // (In a tab behind: in front it would have been refused in its own call's
    // sight, or asked.)
    let bad = format!("<p>{}</p>", crashing_text());
    let late = "<button onclick=\"window.open('/two')\">Go</button>";
    let two = "<a href='http://ads.test/x'>x</a><script>setTimeout(() =>
        document.querySelector('a').click(), 1500)</script>";
    let pages = [
        ("/", "<p>Home</p>"),
        ("/bad", &*bad.leak()),
        ("/late", late),
        ("/two", two),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    let sites = vec![base.clone()];
    window.worker.browser().set_allow_origins(sites);
    let url = format!("{base}/bad");
    let mut rx = window.call(Request::Navigate { url });
    assert!(window.reply(&mut rx).starts_with("engine_crashed"));
    let url = format!("{base}/late");
    let mut rx = window.call(Request::Navigate { url });
    assert!(window.reply(&mut rx).starts_with("ok"));
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.select(1);
    window.frames(3_000);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    let refused = "a navigation in tab t2 was refused";
    assert_eq!(said.matches(refused).count(), 1, "{said}");
}

#[test]
fn a_new_tab_closed_with_its_card_is_told_whatever_is_called_next() {
    let pay = "<form id=f method=post action='/order'></form><script>
        document.getElementById('f').submit()</script>";
    let home = "<button onclick=\"window.open('/pay')\">Go</button>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/pay", pay)])));
    let mut window = Window::on(&base);
    window.worker.park_reply_after = Duration::ZERO;
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("still_waiting"));
    window.key(TabKey::Close);
    window.frames(50);
    let closed = "the person closed your tab t2";
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains(closed), "{said}");
    let mut rx = window.call(observe());
    assert!(!window.reply(&mut rx).contains(closed));
}

#[test]
fn a_new_tab_closed_after_they_answered_in_it_is_told_too() {
    let pay = "<form id=f method=post action='/order'><button>Pay</button></form><script>
        document.getElementById('f').submit()</script>";
    let home = "<button onclick=\"window.open('/pay')\">Go</button>";
    let pages = [("/", home), ("/pay", pay), ("/order", "<p>Ordered</p>")];
    let (base, seen) = serve(Box::leak(Box::new(pages)));
    for takes_over in [true, false] {
        seen.lock().unwrap().clear();
        let mut window = Window::on(&base);
        window.worker.park_reply_after = Duration::ZERO;
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("still_waiting"));
        window.frames(1_100);
        if takes_over {
            window.worker.answer(Answer::TakeOver);
            window.frame();
            window.press("Pay", false);
        } else {
            window.worker.answer(Answer::Approve);
        }
        window.frames(300);
        assert!(seen.lock().unwrap().iter().any(|one| one == "/order"));
        window.key(TabKey::Close);
        window.frames(50);
        let closed = "the person closed your tab t2";
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(said.contains(closed), "{takes_over}: {said}");
        let mut rx = window.call(observe());
        assert!(!window.reply(&mut rx).contains(closed));
    }
}

#[test]
fn a_tab_a_call_opened_and_they_closed_under_its_card_is_told() {
    let home = "<form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/receipt');
            setTimeout(() => document.getElementById('f').submit(), 60)\">Go</button>";
    for (answer, late) in [
        (Answer::Approve, false),
        (Answer::Approve, true),
        (Answer::Deny, false),
        (Answer::TakeOver, false),
    ] {
        let pages = [
            ("/", home),
            ("/receipt", "<p>Receipt</p>"),
            ("/order", "<p>Ordered</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.frames(1_100);
        assert_eq!(window.worker.browser().tab_count(), 2);
        window.key(TabKey::Close);
        window.frames(1_100);
        if late {
            drop(rx);
            rx = oneshot::channel().1;
        }
        window.worker.answer(answer);
        if answer == Answer::TakeOver {
            window.frames(1_100);
            window.worker.answer(Answer::HandBack);
        }
        window.frames(50);
        let mut said = String::new();
        if !late {
            said.push_str(&window.reply(&mut rx));
        }
        let mut rx = window.call(observe());
        said.push_str(&window.reply(&mut rx));
        let told = said.matches("the person closed your tab t2").count();
        assert_eq!(told, 1, "{answer:?} {late}: {said}");
    }
}

#[test]
fn a_tab_of_a_step_of_theirs_that_nobody_heard_of_is_not_told() {
    let home = "<form method=post action='/order'><button>Order</button></form>
        <button onclick=\"window.open('/two')\">Help</button>";
    let pages = [
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/order", "<p>Ordered</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    drop(window.click("Order"));
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.press("Help", false);
    window.frames(100);
    assert_eq!(window.worker.browser().tab_count(), 2);
    window.worker.answer(Answer::HandBack);
    window.key(TabKey::Close);
    window.frames(100);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(!said.contains("closed your tab"), "{said}");
}

#[test]
fn no_other_page_closes_the_window_a_card_is_about() {
    let home = "<button onclick=\"window.open('', 'pop')\">Go</button>
        <button onclick=\"window.open('/b', 'b')\">Other</button>
        <form method=post action='/order' target=pop><button>Pay</button></form>";
    // (Nobody can be asked about that while the card is up.)
    let b = "<script>setTimeout(() =>
        window.open(location.href.replace('127.0.0.1', 'localhost'), 'pop'), 2500)</script>";
    let pages = [("/", home), ("/b", b), ("/order", "<p>Ordered</p>")];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    for name in ["Go", "Other"] {
        let mut rx = window.click(name);
        window.reply(&mut rx);
        window.key(TabKey::Nth(1));
        window.frames(50);
        let mut rx = window.call(observe());
        window.reply(&mut rx);
    }
    let mut rx = window.click("Pay");
    window.frames(4_500);
    assert_eq!(window.worker.browser().tab_count(), 3);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|one| one.contains("/order")), "{asked:?}");
}

#[test]
fn a_tab_they_opened_between_calls_is_not_told() {
    let home = "<button onclick=\"window.open('/help')\">Help</button>
        <form method=post action='/order'><button>Order</button></form>";
    let calls = [
        Request::Screenshot,
        Request::Click { id: "zz".into() },
        Request::Click { id: String::new() },
    ];
    for call in calls {
        let pages = [
            ("/", home),
            ("/help", "<p>Help</p>"),
            ("/order", "<p>Ordered</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let order = window.id("Order");
        window.press("Help", false);
        window.frames(50);
        window.key(TabKey::Nth(1));
        window.frames(50);
        let asks = matches!(&call, Request::Click { id } if id.is_empty());
        let mut rx = window.call(if asks {
            Request::Click { id: order }
        } else {
            call
        });
        window.frames(1_100);
        window.key(TabKey::Nth(2));
        window.key(TabKey::Close);
        window.frames(1_100);
        if asks {
            window.worker.answer(Answer::Approve);
        }
        window.frames(100);
        let mut said = match rx.try_recv() {
            Ok(Reply::Screenshot { .. }) => String::new(),
            reply => text(reply.unwrap()),
        };
        let mut rx = window.call(observe());
        said.push_str(&window.reply(&mut rx));
        assert_eq!(window.worker.browser().tab_count(), 1);
        assert!(!said.contains("closed your tab"), "{said}");
    }
}

#[test]
fn an_answer_to_a_card_whose_tab_just_closed_itself_is_none() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pop');
        setTimeout(() => w.close(), 2600)\">Go</button>";
    let two = "<form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    for answer in [Answer::Approve, Answer::Deny, Answer::TakeOver] {
        let (base, asked) = serve(Box::leak(Box::new([("/", home), ("/two", two)])));
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.frames(1_100);
        while window.worker.browser().tab_count() > 1 {
            window.frame();
        }
        window.worker.answer(answer);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("ok"), "{said}");
        let closed = "tab t2 closed itself before the person answered";
        assert!(said.contains(closed), "{answer:?}: {said}");
        assert!(!said.contains("approved this action"), "{said}");
        assert!(!asked.lock().unwrap().iter().any(|one| one == "/order"));
    }
}

#[test]
fn a_new_tab_that_crashed_and_they_closed_is_told_too() {
    let home = "<p>Home</p><button onclick=\"window.open('/bad')\">Go</button>";
    let bad: &'static str = Box::leak(format!("<p>{}</p>", crashing_text()).into_boxed_str());
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/bad", bad)])));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("engine_crashed"));
    window.key(TabKey::Close);
    window.frames(50);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains("the person closed your tab t2"), "{said}");
}

const SENDS: &str = "<p>One</p>
    <button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
    <a href='/three' target=pay>Link</a>
    <button onclick=\"w.location = '/three'\">Send</button>
    <button onclick=\"w.location = 'about:blank'\">Clear</button>
    <button onclick=\"setTimeout(() => { w.location = 'about:blank' }, 200)\">Later</button>";

const THEIRS: &str = "without you — the person used the window";

#[test]
fn a_tab_the_person_sent_somewhere_is_their_doing() {
    for press in ["Link", "Send", "Clear"] {
        let (base, _) = serve(&[
            ("/", SENDS),
            ("/two", "<p>Two</p>"),
            ("/three", "<p>Three</p>"),
        ]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        window.press(press, false);
        window.frames(300);
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
        assert!(!said.contains("a script"), "{press}: {said}");
        assert!(said.contains(THEIRS), "{press}: {said}");
    }
}

#[test]
fn a_page_the_person_goes_back_to_in_an_emptied_tab_is_their_doing() {
    for press in ["Clear", "Later"] {
        let (base, _) = serve(&[("/", SENDS), ("/two", "<p>Two</p>")]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click(press);
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.frames(500);
        window.key(TabKey::Nth(2));
        window.input(WindowInput {
            back_pressed: true,
            ..WindowInput::default()
        });
        window.frames(100);
        let said = window.run(observe());
        assert!(said.contains("Two"), "{press}: {said}");
        assert!(!said.contains("a script"), "{press}: {said}");
        assert!(said.contains(THEIRS), "{press}: {said}");
    }
}

#[test]
fn a_call_that_did_nothing_is_not_what_emptied_a_tab() {
    let (base, _) = serve(&[("/", SENDS), ("/two", "<p>Two</p>")]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let mut rx = window.click("Later");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.key(TabKey::Nth(2));
    window.frames(1_500);
    let said = window.run(Request::Tabs(TabsAction::Close { tab: 1 }));
    assert!(said.starts_with("tab_stays_open"), "{said}");
    let said = window.run(observe());
    assert!(said.contains("a script emptied this tab"), "{said}");
}

#[test]
fn a_page_the_person_sent_that_comes_as_the_agent_does_is_theirs() {
    let (base, _) = serve(&[
        ("/", SENDS),
        ("/two", "<p>Two</p>"),
        ("/three|900", "<p>Three</p>"),
    ]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    window.press("Send", false);
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
    assert!(said.contains("Three") && said.contains(THEIRS), "{said}");
}

#[test]
fn a_step_of_the_persons_within_a_page_is_theirs_whoever_brought_that() {
    const THREE: &str = "<p>Three</p><button onclick=\"Promise.resolve().then(() =>
        history.pushState(null, '', '/step'))\">Step</button>";
    for press in ["Send", "Soon"] {
        let home = SENDS.replace(
            "<a href",
            "<button onclick=\"setTimeout(() => { w.location = '/three' }, 200)\">Soon</button>
             <a href",
        );
        let pages = [
            ("/", &*home.leak()),
            ("/two", "<p>Two</p>"),
            ("/three", THREE),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let dir = window.record(&format!("step-{press}"));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click(press);
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.frames(500);
        window.key(TabKey::Nth(2));
        window.frames(50);
        window.press("Step", false);
        window.frames(100);
        window.key(TabKey::Nth(1));
        window.frames(50);
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
        assert!(said.contains("/step") && said.contains(THEIRS), "{said}");
        assert!(!said.contains("a script"), "{said}");
        let log = window.recorded(&dir);
        let last = log.lines().last().unwrap();
        assert!(last.contains("\"person_moved\":true"), "{log}");
    }
}

#[test]
fn what_a_page_calls_itself_is_not_the_persons_unless_they_were_at_it() {
    use mb_page::input::ImeEvent;
    const HOME: &str = "<p>One</p><a href='/slow'>Go</a>";
    const SLOW: &str = "<p>Slow</p><script>history.replaceState(null, '', '/came');
        setTimeout(() => history.replaceState(null, '', '/home'), 700)</script>";
    let press = |y| WindowInput {
        mouse_position: Some((400.0, y)),
        left_mouse_pressed: true,
        ..WindowInput::default()
    };
    // The window turns the input method off; the address bar; the page.
    let off = WindowInput {
        ime: vec![ImeEvent::Disabled],
        ..WindowInput::default()
    };
    for (input, theirs) in [(off, false), (press(64.0), false), (press(300.0), true)] {
        let (base, _) = serve(&[("/", HOME), ("/slow|900", SLOW)]);
        let mut window = Window::with(&base, |agent| {
            agent.settle_timeout = Duration::from_millis(200);
        });
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        let mut late = 0;
        while !window.agents_page().ends_with("/came") && late < 500 {
            window.frames(10);
            late += 1;
        }
        window.input(input);
        window.frames(1_000);
        let said = window.run(observe());
        assert!(said.contains("/home"), "{said}");
        assert_eq!(said.contains(THEIRS), theirs, "{said}");
    }
}

#[test]
fn what_a_call_brings_to_a_tab_the_person_had_moved_is_its_own() {
    const HOME: &str =
        "<p>One</p><button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <button onclick=\"window.open('/four', 'pay')\">Else</button>
        <button onclick=\"w.focus(); w.location = '/four'\">Send</button>
        <button onclick=\"w.location = '/four'\">Quiet</button>
        <form method=post action='/four' target=pay><button>Pay</button></form>";
    const TWO: &str = "<p>Two</p><a href='/three'>Three</a>";
    for press in ["Else", "Send", "Quiet", "Pay"] {
        let (base, _) = serve(&[
            ("/", HOME),
            ("/two", TWO),
            ("/three", "<p>There</p>"),
            ("/four", "<p>Four</p>"),
        ]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.press("Three", false);
        window.frames(200);
        window.key(TabKey::Nth(1));
        window.frames(50);
        let mut rx = window.click(press);
        if press == "Pay" {
            window.frames(1_200);
            window.worker.answer(Answer::Approve);
        }
        let mut said = window.reply(&mut rx);
        if !said.contains("Four") {
            said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
        }
        assert!(
            said.contains("Four") && !said.contains(THEIRS),
            "{press}: {said}"
        );
    }
}

#[test]
fn a_page_the_person_leaves_with_escape_is_their_doing() {
    const PHOTO: &str = "<p>Photo</p><script>document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') history.pushState(null, '', '/list') })</script>";
    let (base, _) = serve(&[
        ("/", "<p>One</p><a href='/photo'>Go</a>"),
        ("/photo|900", PHOTO),
    ]);
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(200);
    });
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.frames(1_200);
    window.input(WindowInput {
        escape_pressed: true,
        ..WindowInput::default()
    });
    window.frames(50);
    let said = window.run(observe());
    assert!(said.contains("/list") && said.contains(THEIRS), "{said}");
}

#[test]
fn what_the_person_did_to_the_tab_a_call_leaves_is_told_there() {
    const HOME: &str =
        "<p>One</p><button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <a href='/three'>Link</a><form method=post action='/pay' target=pay><button>Pay</button></form>";
    for how in ["open", "select", "card"] {
        let (base, _) = serve(&[
            ("/", HOME),
            ("/two", "<p>Two</p>"),
            ("/three", "<p>Three</p>"),
            ("/pay", "<p>Paid</p>"),
        ]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = match how {
            "card" => window.click("Pay"),
            _ => {
                window.press("Link", false);
                window.frames(300);
                let url = format!("{base}/two");
                window.call(Request::Tabs(match how {
                    "open" => TabsAction::Open { url },
                    _ => TabsAction::Select { tab: 2 },
                }))
            }
        };
        if how == "card" {
            window.frames(1_200);
            window.key(TabKey::Nth(1));
            window.press("Link", false);
            window.frames(300);
            window.worker.answer(Answer::Approve);
        }
        let said = window.reply(&mut rx);
        assert!(!said.contains(THEIRS), "{how}: {said}");
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
        assert!(
            said.contains(THEIRS) && said.contains("Three"),
            "{how}: {said}"
        );
        // (Once.)
        let said = window.run(observe());
        assert!(!said.contains(THEIRS), "{how}: {said}");
    }
}

#[test]
fn a_tab_that_crashes_behind_is_not_the_persons_doing() {
    let home = format!(
        "<p id=p>One</p><button onclick=\"window.open('/two'); setTimeout(() =>
            document.getElementById('p').textContent = '{}', 2500)\">Go</button>",
        crashing_text()
    );
    let (base, _) = serve(Box::leak(Box::new([
        ("/", &*home.leak()),
        ("/two", "<p>Two</p>"),
    ])));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).contains("Two"));
    window.frames(4_500);
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
    assert!(said.contains("this page crashed"), "{said}");
    assert!(!said.contains(THEIRS), "{said}");
    let note = "the page of this tab crashed since your last result";
    assert!(said.contains(note), "{said}");
}

#[test]
fn a_tab_moved_under_a_card_whose_page_left_is_told_as_theirs() {
    const HOME: &str = "<p>One</p><button onclick=\"window.open('/two', 'pay')\">First</button>
        <form id=f method=post action='/order'></form>
        <button onclick=\"document.getElementById('f').submit(); window.open('/four', 'pay')\">Go</button>
        <a href='/away'>Away</a>";
    let (base, asked) = serve(&[
        ("/", HOME),
        ("/two", "<p>Two</p>"),
        ("/four", "<p>Four</p><a href='/five'>Five</a>"),
        ("/five", "<p>Fifth</p>"),
        ("/away|900", "<p>Gone</p>"),
        ("/order", "<p>Ordered</p>"),
    ]);
    let mut window = Window::on(&base);
    let mut rx = window.click("First");
    window.reply(&mut rx);
    window.select(1);
    let mut rx = window.click("Go");
    window.frames(1_200);
    window.key(TabKey::Nth(2));
    window.frames(50);
    window.press("Five", false);
    window.frames(300);
    window.key(TabKey::Nth(1));
    window.frames(50);
    window.press("Away", false);
    window.key(TabKey::Nth(2));
    window.frames(1_500);
    let said = window.reply(&mut rx);
    assert!(said.contains("Fifth") && said.contains(THEIRS), "{said}");
    assert!(
        !asked
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("/order"))
    );
}

#[test]
fn what_the_person_sent_on_is_told_though_it_came_during_a_call_that_left() {
    let (base, _) = serve(&[
        ("/", "<p>One</p>"),
        (
            "/two",
            "<p>Two</p><script>setTimeout(() => fetch('/slow'), 1)</script>",
        ),
        ("/slow|1500", ""),
        ("/mine|1600", "<p>Mine</p>"),
    ]);
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(1_000);
    });
    window.enter(&format!("{base}/mine"));
    let url = format!("{base}/two");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    let said = window.reply(&mut rx);
    assert!(said.contains("Two") && !said.contains(THEIRS), "{said}");
    window.frames(1_800);
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
    assert!(said.contains("Mine") && said.contains(THEIRS), "{said}");
}

#[test]
fn a_tab_that_closes_itself_in_a_call_is_told_once_however_that_ends() {
    const HOME: &str =
        "<p>One</p><button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <button onclick=\"use(() => {})\">Nothing</button>
        <button onclick=\"use(() => document.forms[0].submit())\">Card</button>
        <button onclick=\"use(() => window.open('/three'))\">New</button>
        <form method=post action='/order'></form>
        <script>const use = (then) => { w = window.open('/bye', 'pay');
            setTimeout(() => w.close(), 60); setTimeout(then, 120) }</script>";
    let ends = [
        "nothing", "new", "approved", "denied", "sites", "handed", "headless",
    ];
    for how in ends {
        let (base, _) = serve(&[
            ("/", HOME),
            ("/two", "<p>Two</p>"),
            ("/bye", "<p>Bye</p>"),
            ("/three", "<p>Three</p>"),
            ("/order", "<p>Ordered</p>"),
        ]);
        let mut window = Window::on(&base);
        let press = match how {
            "nothing" | "headless" => "Nothing",
            "new" => "New",
            _ => "Card",
        };
        let said = |window: &mut Window, request| match how {
            "headless" => format!("{:?}", window.worker.process(&request)),
            _ => window.run(request),
        };
        let go = window.id("Go");
        said(&mut window, Request::Click { id: go });
        said(&mut window, Request::Tabs(TabsAction::Select { tab: 1 }));
        let id = window.id(press);
        let told = match press {
            "Card" => {
                let mut rx = window.call(Request::Click { id });
                window.frames(1_300);
                assert!(window.worker.waiting().is_some(), "{how}");
                match how {
                    "approved" => window.worker.answer(Answer::Approve),
                    "denied" => window.worker.answer(Answer::Deny),
                    "sites" => window
                        .worker
                        .set_allow_origins(vec!["http://x.test".into()]),
                    _ => {
                        window.worker.answer(Answer::TakeOver);
                        window.frames(1_200);
                        window.worker.answer(Answer::HandBack);
                    }
                }
                window.reply(&mut rx)
            }
            _ => said(&mut window, Request::Click { id }),
        };
        assert_eq!(
            told.matches("your tab t2 closed itself").count(),
            1,
            "{how}: {told}"
        );
        let next = said(&mut window, observe());
        assert!(!next.contains("closed itself"), "{how}: {next}");
    }
}

#[test]
fn an_empty_tab_the_agent_knew_is_told_when_it_goes() {
    let other = other_site("/x");
    let home = format!(
        "<p>One</p><button onclick=\"window.w = window.open('', 'x')\">Open</button>
        <button onclick=\"w.location = '/away'\">Redirects</button>
        <button onclick=\"w.location = '{other}/x'\">Direct</button>
        <button onclick=\"window.open('/away')\">Fresh</button>"
    );
    let away = format!(">{other}/x");
    for press in ["Redirects", "Direct", "Fresh"] {
        let pages = [
            ("/", &*home.clone().leak()),
            ("/away", &*away.clone().leak()),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::with(&base, |agent| agent.approve = ApproveMode::Deny);
        let mut rx = window.click("Open");
        assert!(window.reply(&mut rx).contains("t2 (empty)"));
        let mut rx = window.click(press);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("approval_denied"), "{press}: {said}");
        assert!(!said.contains("closed itself"), "{press}: {said}");
        let closed = said.contains("your tab t2 is closed: it was empty");
        assert_eq!(closed, press != "Fresh", "{press}: {said}");
        assert!(!said.contains("t3"), "{press}: {said}");
    }
}

#[test]
fn a_step_whose_page_crashed_behind_is_not_called_submitted() {
    let one = format!(
        "<p id=p>One</p><input type=password name=pw aria-label=Secret><script>
            setTimeout(() => document.getElementById('p').textContent = '{}', 2500)</script>",
        crashing_text()
    );
    let (base, _) = serve(Box::leak(Box::new([
        ("/", "<p>Zero</p>"),
        ("/one", &*one.leak()),
    ])));
    let mut window = Window::with_fonts(&base, true);
    let url = format!("{base}/one");
    window.run(Request::Tabs(TabsAction::Open { url }));
    let id = window.id("Secret");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.key(TabKey::Nth(1));
    window.frames(4_500);
    window.key(TabKey::Nth(2));
    window.frames(1_100);
    window.worker.answer(Answer::HandoffDone);
    let said = window.reply(&mut rx);
    assert!(!said.contains("submitted the form"), "{said}");
    assert!(said.contains("the page they were on crashed"), "{said}");
}

#[test]
fn a_page_of_theirs_that_moves_on_in_itself_stays_theirs() {
    const REWRITES: &str = "setTimeout(() => history.replaceState(0, '', '/mine?a=1'), 700)";
    const FRAGMENT: &str = "document.getElementById('a').click()";
    for (js, under_card) in [(REWRITES, false), (FRAGMENT, false), (FRAGMENT, true)] {
        let mine = format!("<p>Mine</p><a id=a href='#one'>One</a><script>{js}</script>");
        let (base, _) = serve(Box::leak(Box::new([
            (
                "/",
                "<p>One</p><a href='/mine'>Link</a><form method=post action='/paid' target=pay>
                <button>Pay</button></form>",
            ),
            ("/mine|700", &*mine.leak()),
            ("/two", "<p>Two</p>"),
            ("/paid", "<p>Paid</p>"),
        ])));
        let mut window = Window::on(&base);
        let mut rx = match under_card {
            true => window.click("Pay"),
            false => {
                let url = format!("{base}/two");
                window.call(Request::Tabs(TabsAction::Open { url }))
            }
        };
        if under_card {
            window.frames(1_200);
        } else {
            window.reply(&mut rx);
            window.key(TabKey::Nth(1));
        }
        window.press("Link", false);
        if under_card {
            window.worker.answer(Answer::Approve);
            window.reply(&mut rx);
        } else {
            window.key(TabKey::Nth(2));
        }
        window.frames(3_000);
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
        assert!(said.contains("Mine"), "{js} {under_card}: {said}");
        assert!(said.contains(THEIRS), "{js} {under_card}: {said}");
        assert!(!said.contains("a script"), "{js} {under_card}: {said}");
    }
}

// (The server's own loop, not `Worker::process`.)
#[test]
fn without_a_window_too_a_tab_that_closes_itself_is_told_once() {
    const HOME: &str = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"setTimeout(() => w.close(), 100)\">Close</button>";
    let (base, _) = serve(&[("/", HOME), ("/two", "<p>Two</p>")]);
    let page = crate::worker::tests::serve_page();
    let (template, ..) = crate::worker::tests::worker_on(&page, ApproveMode::Deny);
    let options = template.options().clone();
    let (jobs, queue) = std::sync::mpsc::channel();
    std::thread::spawn(move || crate::worker::run(options, queue));
    let ask = |request| {
        let (reply, answer) = oneshot::channel();
        jobs.send(Job { request, reply }).ok().unwrap();
        text(answer.blocking_recv().unwrap())
    };
    let home = ask(Request::Navigate {
        url: format!("{base}/"),
    });
    let click = |name: &str| {
        let line = home.lines().find(|line| line.contains(name)).unwrap();
        let (from, to) = (line.find('[').unwrap() + 1, line.find(']').unwrap());
        Request::Click {
            id: line[from..to].into(),
        }
    };
    ask(click("\"Go\""));
    ask(Request::Tabs(TabsAction::Select { tab: 1 }));
    ask(click("\"Close\""));
    let said = ask(Request::Tabs(TabsAction::Select { tab: 2 }));
    let note = "your tab t2 closed itself; you have only t1 now";
    assert!(said.contains(note), "{said}");
    let said = ask(observe());
    assert!(!said.contains("closed itself"), "{said}");
}

#[test]
fn a_tab_known_by_its_crash_alone_is_told_when_it_closes() {
    let bad: &'static str = format!("<p>{}</p>", crashing_text()).leak();
    let (base, _) = serve(Box::leak(Box::new([
        (
            "/",
            "<p>One</p><button onclick=\"window.w = window.open('/two');
                setTimeout(() => w.close(), 1500)\">Go</button>",
        ),
        ("/two", bad),
    ])));
    let mut window = Window::with_fonts(&base, true);
    let mut rx = window.click("Go");
    let said = window.reply(&mut rx);
    assert!(said.starts_with("engine_crashed"), "{said}");
    window.frames(2_200);
    let said = window.run(observe());
    // (After the crash there was no page in it.)
    assert!(said.contains("your tab t2 is closed"), "{said}");
}
