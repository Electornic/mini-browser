// What a recording of a window with several of the agent's tabs replays to:
// what the person did there is not in it, and stops the replay. (`Window`.)

use super::*;
use crate::cli::ReplayOptions;

const NEEDS_PERSON: u8 = 3;

impl Window {
    /// How a replay of what was recorded ends: the steps, or why it stopped.
    pub(super) fn replayed(&self) -> Result<usize, (u8, String)> {
        let options = ReplayOptions {
            file: self.worker.recording().unwrap().file.unwrap(),
            secrets: vec![("Password".into(), "pw".into())],
            ignore_text: false,
            window: false,
            preview: None,
            preview_steps: 0,
            preview_scale: 1.0,
        };
        let steps = crate::replay::replay(&options);
        steps.map_err(|stop| (stop.code, stop.message))
    }

    pub(super) fn run(&mut self, request: Request) -> String {
        let mut rx = self.call(request);
        self.reply(&mut rx)
    }

    fn open(&mut self, url: String) {
        let said = self.run(Request::Tabs(TabsAction::Open { url }));
        assert!(said.starts_with("ok"), "{said}");
    }

    pub(super) fn select(&mut self, tab: u32) {
        let said = self.run(Request::Tabs(TabsAction::Select { tab }));
        assert!(said.starts_with("ok"), "{said}");
    }

    fn close_button(&mut self, tabs: usize, front: usize, index: usize) {
        use mb_page::tab_strip::{StripPart, part_at};
        let mut spots = (0..800).map(|x| (x as f32, 20.0));
        let wanted = Some(StripPart::Close(index));
        let on_it = |at: &(f32, f32)| part_at(800.0, tabs, front, *at) == wanted;
        let (x, y) = spots.find(on_it).unwrap();
        for down in [true, false] {
            self.input(WindowInput {
                mouse_position: Some((x + 3.0, y)),
                left_mouse_pressed: down,
                left_mouse_held: down,
                ..WindowInput::default()
            });
        }
    }
}

fn assert_needs_person(ended: Result<usize, (u8, String)>) {
    let (code, why) = ended.unwrap_err();
    assert_eq!(code, NEEDS_PERSON, "{why}");
}

const LINKED: &str = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
    <button onclick=\"window.open('/two'); setTimeout(() =>
        document.querySelector('a').click(), 700)\">Later</button>
    <a href='/three'>Three</a>";

#[test]
fn another_page_in_a_tab_behind_is_not_the_calls() {
    let pages = [
        ("/", LINKED),
        ("/two", "<button>Two</button>"),
        ("/three", "<p>Three</p>"),
    ];
    for by_person in [true, false] {
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        window.record(&format!("behind-{by_person}"));
        let mut rx = window.click(if by_person { "Go" } else { "Later" });
        window.reply(&mut rx);
        if by_person {
            window.key(TabKey::Nth(1));
            window.press("Three", false);
            window.frames(150);
            window.key(TabKey::Nth(2));
        } else {
            window.frames(2_200);
        }
        assert!(window.run(press("Tab")).starts_with("ok"));
        assert_needs_person(window.replayed());
    }
}

#[test]
fn a_look_at_another_tab_changes_nothing_in_a_replay() {
    let (base, _) = serve(&[("/", LINKED), ("/two", "<button>Two</button>")]);
    let mut window = Window::on(&base);
    window.record("a-look");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut wait = window.call(wait_for("Two"));
    window.reply(&mut wait);
    for tab in [1, 2] {
        window.key(TabKey::Nth(tab));
        window.frames(30);
    }
    assert!(window.run(press("Tab")).starts_with("ok"));
    // (`click` looks first.)
    assert_eq!(window.replayed(), Ok(4));
}

#[test]
fn a_call_whose_question_went_with_its_tab_did_run() {
    let home = "<p id=p>One</p><button onclick=\"window.open('/two');
        document.getElementById('p').textContent = 'Ordering'\">Go</button>";
    let two = "<form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = [("/", home), ("/two", two)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.record("question-closed");
    let mut rx = window.click("Go");
    window.frames(50);
    window.key(TabKey::Close);
    assert!(window.reply(&mut rx).starts_with("tab_closed"));
    let (code, why) = window.replayed().unwrap_err();
    assert_eq!(code, NEEDS_PERSON, "{why}");
    assert!(why.contains("was closed before they were done"), "{why}");
}

#[test]
fn a_tab_the_person_closes_under_a_wait_is_theirs() {
    let later = "<p>Two</p><script>setTimeout(() =>
        document.querySelector('p').textContent = 'Later', 1500)</script>";
    let pages = [("/", "<p>One</p>"), ("/two", later)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.record("closed-in-a-wait");
    window.open(format!("{base}/"));
    window.open(format!("{base}/two"));
    let mut rx = window.call(wait_for("Later"));
    window.frames(50);
    window.close_button(3, 2, 1);
    assert_eq!(window.tab_count(), 2);
    window.frames(2_000);
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_needs_person(window.replayed());
}

#[test]
fn a_step_the_person_ends_in_another_tab_is_theirs() {
    let two = "<p>Two</p><form method=post action='/in'><label for=p>Password</label>
        <input type=password id=p><button>Sign in</button></form>";
    let pages = [("/", LINKED), ("/two", two)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.record("done-elsewhere");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let id = window.id("textbox");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frames(50);
    window.key(TabKey::Nth(1));
    window.frames(1_100);
    window.worker.answer(Answer::HandoffDone);
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_needs_person(window.replayed());
}

#[test]
fn a_tab_a_script_brings_up_in_a_wait_is_not_the_persons() {
    let home = "<p>One</p><button onclick=\"window.w = window.open('/two', 'pop')\">Go</button>
        <button onclick=\"setTimeout(() => window.w.focus(), 900)\">Again</button>";
    let (mut window, _, _) = in_a_second_tab(home);
    window.record("focus");
    window.select(1);
    let mut rx = window.click("Again");
    window.reply(&mut rx);
    let mut rx = window.call(wait_for("Never"));
    window.frames(1_500);
    assert!(window.reply(&mut rx).starts_with("tab_switched"));
    if let Err((code, why)) = window.replayed() {
        assert_ne!(code, NEEDS_PERSON, "{why}");
    }
}

#[test]
fn the_tab_used_last_comes_up_in_a_replay_too() {
    let (base, _) = serve(&[("/", "<p>One</p>"), ("/two", "<p>Two</p>")]);
    let mut window = Window::on(&base);
    for path in ["/", "/two", "/"] {
        window.open(format!("{base}{path}"));
    }
    // t4 came from t3, which is gone.
    let said = window.run(Request::Tabs(TabsAction::Close { tab: 3 }));
    assert!(said.starts_with("ok"), "{said}");
    for tab in [1, 2, 4] {
        window.select(tab);
    }
    window.record("order");
    let said = window.run(Request::Tabs(TabsAction::Close { tab: 4 }));
    assert!(said.contains("t2 (this one)"), "{said}");
    assert_eq!(window.replayed(), Ok(1));
}

#[test]
fn an_empty_tab_waits_in_a_replay_only_if_it_did() {
    const HOME: &str = "<p>One</p><button onclick=\"window.w = window.open('')\">Empty</button>
        <button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"window.w.location = 'about:blank'\">Clear</button>
        <a href='/three'>Three</a>";
    const TWO: &str = "<button onclick=\"window.open('about:blank', '_self')\">Clear</button>";
    // Whether it is still there once its opener has gone.
    for (name, buttons, stays) in [
        ("by itself", &[(1, "Go"), (2, "Clear")][..], true),
        ("cleared", &[(1, "Go"), (1, "Clear")], false),
        ("awaits", &[(1, "Empty")], false),
    ] {
        let (base, _) = serve(&[("/", HOME), ("/two", TWO), ("/three", "<p>3</p>")]);
        let mut window = Window::on(&base);
        for (tab, button) in buttons {
            window.select(*tab);
            let mut rx = window.click(button);
            assert!(window.reply(&mut rx).starts_with("ok"));
        }
        window.select(1);
        let dir = window.record(name);
        let said = window.run(Request::Tabs(TabsAction::List));
        assert!(said.contains("t2 (empty)"), "{said}");
        let mut rx = window.click("Three");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.frame();
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
        assert_eq!(said.starts_with("ok"), stays, "{name}: {said}");
        // (A look before the click was in it.)
        assert_eq!(window.replayed(), Ok(4), "{name}");
        window.recorded(&dir);
    }
}

#[test]
fn a_tab_that_waits_for_a_later_one_replays() {
    const SHOP: &str = "<p>Shop</p><button onclick=\"window.open('/item')\">One</button>
        <button onclick=\"window.open('/item2')\">Two</button><a href='/x'>Leave</a>";
    const ITEM: &str = "<button onclick=\"window.w = window.open('about:blank', 'pay');
        setTimeout(() => { w.location = '/card' }, 300)\">Pay</button>";
    for comes in [true, false] {
        let (base, _) = serve(&[
            ("/", SHOP),
            ("/item", ITEM),
            ("/item2", ITEM),
            ("/card", "<p>Card</p>"),
            ("/x", "<p>X</p>"),
        ]);
        let mut window = Window::on(&base);
        let press = |window: &mut Window, button| {
            let mut rx = window.click(button);
            assert!(window.reply(&mut rx).starts_with("ok"), "{button}");
        };
        press(&mut window, "One");
        press(&mut window, "Pay");
        window.frames(700);
        window.select(1);
        window.run(Request::Tabs(TabsAction::Close { tab: 2 }));
        press(&mut window, "Two");
        press(&mut window, "Pay");
        if comes {
            window.frames(700);
            window.run(observe());
        }
        let dir = window.record(if comes { "came" } else { "comes" });
        if comes {
            window.run(Request::Tabs(TabsAction::Close { tab: 3 }));
        } else {
            window.select(1);
            press(&mut window, "Leave");
        }
        assert!(window.run(observe()).starts_with("ok"));
        assert!(matches!(window.replayed(), Ok(2..)), "{comes}");
        window.recorded(&dir);
    }
}

#[test]
fn a_window_the_person_focuses_during_a_wait_is_their_doing() {
    const HOME: &str = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.focus()\">Help</button>";
    let (base, _) = serve(&[("/", HOME), ("/two", "<p>Two</p>")]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let dir = window.record("help-window");
    let mut wait = window.call(wait_for("Never"));
    window.frames(100);
    window.press("Help", false);
    window.frames(100);
    let said = window.reply(&mut wait);
    assert!(said.starts_with("tab_switched"), "{said}");
    assert_needs_person(window.replayed());
    window.recorded(&dir);
}

#[test]
fn forward_to_nowhere_is_nothing_the_person_did() {
    let (base, _) = serve(&[("/", "<p>One</p>")]);
    let mut window = Window::on(&base);
    let dir = window.record("nowhere");
    let mut wait = window.call(Request::WaitFor {
        text: Some("Never".into()),
        id: None,
        timeout_ms: 1_000,
    });
    window.frames(100);
    window.input(WindowInput {
        forward_pressed: true,
        ..WindowInput::default()
    });
    window.frames(1_500);
    let said = window.reply(&mut wait);
    assert!(said.starts_with("wait_timeout"), "{said}");
    assert_eq!(window.replayed(), Ok(1));
    window.recorded(&dir);
}

#[test]
fn where_the_person_goes_during_a_wait_is_theirs() {
    const HOME: &str = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
        <a href='/three'>Three</a>";
    // (The first brings up another tab, and in the second that is there.)
    for (name, text, ends) in [("Go", "Never", "tab_switched"), ("Three", "Other", "ok")] {
        let (base, _) = serve(&[
            ("/", HOME),
            ("/two", "<p>Two</p>"),
            ("/three", "<p>Other</p>"),
        ]);
        let mut window = Window::on(&base);
        let dir = window.record("goes");
        let mut wait = window.call(wait_for(text));
        window.frame();
        window.press(name, false);
        window.frames(200);
        let said = window.reply(&mut wait);
        assert!(said.starts_with(ends), "{said}");
        assert_needs_person(window.replayed());
        window.recorded(&dir);
    }
}

#[test]
fn a_look_changes_nothing_of_which_tab_comes_up_next() {
    for looks in [false, true] {
        let (base, _) = serve(&[("/", LINKED), ("/two", "<p>Two</p>")]);
        let mut window = Window::on(&base);
        for page in ["two", "two?3", "two?4"] {
            window.open(format!("{base}/{page}"));
        }
        window.run(Request::Tabs(TabsAction::Close { tab: 3 }));
        let dir = window.record("looks");
        window.run(observe());
        if looks {
            window.key(TabKey::Nth(1));
            window.key(TabKey::Nth(3));
        }
        let said = window.run(Request::Tabs(TabsAction::Close { tab: 4 }));
        assert!(said.contains("t2 (this one)"), "{said}");
        assert_eq!(window.replayed(), Ok(2));
        window.recorded(&dir);
    }
}

#[test]
fn both_cards_of_a_call_replay() {
    let (base, _) = serve(&[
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
    window.run(observe());
    let dir = window.record("cards");
    let mut rx = window.click("Go");
    for _ in 0..2 {
        window.frame();
        assert!(window.worker.waiting().is_some());
        let to_it = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(to_it);
        window.frames(1_100);
        window.worker.answer(Answer::Approve);
    }
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_eq!(window.replayed(), Ok(2));
    window.recorded(&dir);
}

#[test]
fn a_tab_that_came_and_went_between_calls_is_theirs() {
    let home = "<a href='/two' target=docs>Help</a> <a href='/three' target=_blank>Go</a>";
    let pages = [
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/three", "<p>Three</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("came-and-went");
    window.run(observe());
    window.press("Help", false);
    window.frames(100);
    assert_eq!(window.worker.browser().tab_count(), 2);
    window.key(TabKey::Close);
    window.frames(50);
    let mut rx = window.click("Go");
    let said = window.reply(&mut rx);
    assert!(said.contains("t3 (this one)"), "{said}");
    assert_needs_person(window.replayed());
    window.recorded(&dir);
}

#[test]
fn a_card_over_the_tab_it_came_from_replays() {
    let home = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/receipt');
            setTimeout(() => document.getElementById('f').submit(), 30)\">Go</button>";
    for approve in [false, true] {
        let pages = [
            ("/", home),
            ("/receipt", "<p>Receipt</p>"),
            ("/order", "<p>Ordered</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        window.run(observe());
        let dir = window.record(&format!("card-there-{approve}"));
        let mut rx = window.click("Go");
        window.frame();
        assert!(window.worker.asks_elsewhere());
        let to_it = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(to_it);
        window.frames(1_100);
        window.worker.answer(match approve {
            true => Answer::Approve,
            false => Answer::Deny,
        });
        let said = window.reply(&mut rx);
        assert!(said.contains("t1 (this one)"), "{said}");
        assert_eq!(window.replayed(), Ok(2));
        window.recorded(&dir);
    }
}

#[test]
fn a_page_on_its_way_to_a_tab_behind_is_the_same_in_a_replay() {
    let home = "<button onclick=\"window.w = window.open('/mid', 'pop')\">Go</button>
        <button onclick=\"window.w.location = '/on'\">Send</button>";
    for on in ["<p>On</p>", ">/there"] {
        let pages = [
            ("/", home),
            ("/mid", "<p>Mid</p>"),
            ("/on|300", on),
            ("/there", "<p>There</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let dir = window.record("on-its-way");
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).contains("Mid"));
        window.select(1);
        let mut rx = window.click("Send");
        window.reply(&mut rx);
        window.frames(1_500);
        window.run(press("Tab"));
        // (`click` looks first.)
        assert_eq!(window.replayed(), Ok(6), "{on}");
        window.recorded(&dir);
    }
}

#[test]
fn a_card_beside_what_its_call_loaded_replays() {
    let home = "<form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/help', 'pop')\">Help</button>
        <button onclick=\"window.open('/receipt', 'pop');
            document.getElementById('f').submit()\">Order</button>";
    let pages = [
        ("/", home),
        ("/help", "<p>Help</p>"),
        ("/receipt", "<p>Receipt</p>"),
        ("/order", "<p>Ordered</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("beside");
    let mut rx = window.click("Help");
    window.reply(&mut rx);
    window.select(1);
    let mut rx = window.click("Order");
    window.frame();
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert_eq!(window.replayed(), Ok(5));
    window.recorded(&dir);
}

#[test]
fn what_they_would_not_do_ends_where_they_are() {
    let pages = [
        ("/", LINKED),
        (
            "/two",
            "<form method=post action='/order'><button>Pay</button></form>",
        ),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("would-not");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut rx = window.click("Pay");
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.key(TabKey::Nth(1));
    window.frames(1_100);
    window.worker.answer(Answer::WontDo);
    let said = window.reply(&mut rx);
    assert!(said.contains("t1 (this one)"), "{said}");
    assert!(!said.contains("whether it worked"), "{said}");
    assert_needs_person(window.replayed());
    window.recorded(&dir);
}

#[test]
fn what_the_person_sets_going_during_a_wait_is_theirs() {
    let home = "<button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"window.w.close()\">Shut</button><a href='/slow'>Slow</a>";
    // They close a tab with a button of the page, or have just left it.
    for name in ["Shut", "Slow"] {
        let pages = [
            ("/", home),
            ("/two", "<p>Two</p>"),
            ("/slow|300", "<p>Slow</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let dir = window.record(&format!("sets-going-{name}"));
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        window.select(1);
        if name == "Slow" {
            window.press(name, false);
        }
        let mut wait = window.call(Request::WaitFor {
            text: Some("Never".into()),
            id: None,
            timeout_ms: 500,
        });
        window.frame();
        if name == "Shut" {
            window.press(name, false);
        }
        window.frames(800);
        assert!(window.reply(&mut wait).starts_with("wait_timeout"));
        assert_needs_person(window.replayed());
        window.recorded(&dir);
    }
}

#[test]
fn calls_sent_together_replay_though_a_tab_came_between() {
    let home = "<p>One</p><button onclick=\"window.open('/two')\">Go</button><script>
        setTimeout(() => document.querySelector('p').textContent = 'Ready', 300)</script>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/two", "<p>Two</p>")])));
    let mut window = Window::on(&base);
    let id = window.id("Go");
    let dir = window.record("together");
    let calls = [
        wait_for("Ready"),
        Request::Click { id },
        press("Tab"),
        wait_for("Never"),
    ];
    let mut calls = calls.map(|request| window.call(request));
    window.frames(600);
    let said = calls.each_mut().map(|rx| window.reply(rx));
    let codes = said.each_ref().map(|said| said.lines().next().unwrap());
    assert_eq!(codes, ["ok", "ok", "tab_switched", "tab_switched"]);
    let began = Instant::now();
    assert_eq!(window.replayed(), Ok(4));
    // (Nor does it wait for what was never waited for.)
    assert!(began.elapsed() < Duration::from_secs(8));
    window.recorded(&dir);
}

#[test]
fn a_call_for_the_page_before_is_not_the_persons() {
    let home = "<p>One</p><a href='/two'>Next</a><script>
        setTimeout(() => document.querySelector('p').textContent = 'Ready', 300)</script>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/two", "<p>Two</p>")])));
    let mut window = Window::on(&base);
    let id = window.id("Next");
    let dir = window.record("page-before");
    let calls = [wait_for("Ready"), Request::Click { id }, press("Tab")];
    let mut calls = calls.map(|request| window.call(request));
    window.frames(900);
    let said = calls.each_mut().map(|rx| window.reply(rx));
    let codes = said.each_ref().map(|said| said.lines().next().unwrap());
    assert_eq!(codes, ["ok", "ok", "page_changed"]);
    assert_eq!(window.replayed(), Ok(3));
    window.recorded(&dir);
}

#[test]
fn what_a_call_from_before_the_recording_does_is_not_in_it() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pop')\">Go</button>
        <button onclick=\"window.w.location =
            location.href.replace('127.0.0.1', 'localhost') + 'three'\">Ask</button>
        <button onclick=\"setTimeout(() => window.w.location = '/three', 400)\">Late</button>";
    let pages = [
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/three", "<p>Three</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    for asks in [true, false] {
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        window.select(1);
        let dir = if asks {
            rx = window.click("Ask");
            window.frames(1_100);
            let dir = window.record("under-a-card");
            window.worker.answer(Answer::Approve);
            window.frames(300);
            dir
        } else {
            rx = window.click("Late");
            window.reply(&mut rx);
            rx = window.call(Request::WaitFor {
                text: Some("Never".into()),
                id: None,
                timeout_ms: 1_200,
            });
            window.frame();
            let dir = window.record("under-a-wait");
            window.frames(1_400);
            dir
        };
        window.reply(&mut rx);
        window.run(observe());
        assert_needs_person(window.replayed());
        window.recorded(&dir);
    }
}

#[test]
fn a_recording_from_after_the_first_tab_was_closed_replays() {
    let pages = [
        ("/", "<p>Work</p>"),
        ("/two", "<p>Two</p>"),
        ("/three", "<p>Three</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    for more in [false, true] {
        let mut window = Window::on(&base);
        window.open(format!("{base}/two"));
        if more {
            window.open(format!("{base}/three"));
        }
        window.key(TabKey::Nth(1));
        window.key(TabKey::Close);
        window.frame();
        window.run(observe());
        let dir = window.record("first-closed");
        window.run(observe());
        window.run(press("Tab"));
        assert_eq!(window.replayed(), Ok(2));
        window.recorded(&dir);
    }
}

#[test]
fn a_password_for_another_page_is_not_in_the_log() {
    let home =
        "<p>Home</p><input aria-label=Search><button onclick=\"window.open('/login')\">Go</button>
        <a href='/login'>Here</a>";
    let login = "<p>Login</p><input type=password aria-label=Password>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/login", login)])));
    for (link, code) in [("Go", "tab_switched"), ("Here", "stale_element")] {
        let mut window = Window::on(&base);
        let dir = window.record("password");
        let mut rx = window.click(link);
        let said = window.reply(&mut rx);
        let id = super::told::id_in(&said, "Password");
        if link == "Go" {
            window.key(TabKey::Nth(1));
        } else {
            window.enter(&format!("{base}/"));
        }
        window.frames(50);
        let said = window.run(Request::Type {
            id,
            text: "hunter2".into(),
            clear: false,
            submit: false,
        });
        assert!(said.starts_with(code), "{said}");
        let log = window.recorded(&dir);
        assert!(!log.contains("hunter2"), "{log}");
    }
}

#[test]
fn a_recording_that_begins_while_a_call_waits_for_a_tab_replays_as_before_it() {
    // (The person came there for it: a replay asks for them. It is no
    // regression.)
    for early in [true, false] {
        let (base, _) = serve(&[("/", "<p>Work</p>"), ("/two", "<p>Two</p>")]);
        let mut window = Window::on(&base);
        window.key(TabKey::New);
        window.key(TabKey::Nth(1));
        window.key(TabKey::Close);
        window.frame();
        let mut dir = early.then(|| window.record("waits"));
        let url = format!("{base}/two");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        window.frames(30);
        let dir = dir.take().unwrap_or_else(|| window.record("waits"));
        window.key(TabKey::Nth(2));
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.run(observe());
        assert_needs_person(window.replayed());
        let log = window.recorded(&dir);
        let start = log.lines().next().unwrap();
        assert!(start.contains(r#""start_url":null"#), "{early} {log}");
        assert!(!start.contains(r#""tabs""#), "{early} {log}");
    }
}

#[test]
fn the_log_has_the_whole_address_of_a_tab_behind() {
    let home = "<button onclick=\"window.open('/two?del=1')\">Go</button>";
    let two = "<p>Two</p>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/two?del=1", two)])));
    let mut window = Window::on(&base);
    let dir = window.record("whole-address");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
    // (The line the agent gets has less.)
    let line = said
        .lines()
        .find(|line| line.starts_with("tabs: "))
        .unwrap();
    assert!(line.ends_with("/two"), "{line}");
    assert_eq!(window.replayed(), Ok(3));
    let log = window.recorded(&dir);
    let last: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    let behind = last["result"]["tabs"][1].as_str().unwrap();
    assert!(behind.ends_with("/two?del=1"), "{behind}");
}

#[test]
fn an_answer_from_before_the_recording_is_not_in_it() {
    let home = "<p>Home</p><form id=f method=post action='/order'></form>
        <script>setTimeout(() => document.getElementById('f').submit(), 500)</script>";
    let (base, _) = serve(Box::leak(Box::new([("/", home)])));
    let mut window = Window::on(&base);
    window.run(observe());
    window.frames(2_000);
    assert!(window.worker.asks_alone());
    window.worker.answer(Answer::Deny);
    let dir = window.record("answered-before");
    window.run(observe());
    window.run(press("Tab"));
    assert_eq!(window.replayed(), Ok(2));
    window.recorded(&dir);
}

#[test]
fn a_tab_they_open_in_a_password_step_is_no_regression() {
    let home = "<input type=password aria-label=Password>
        <button onclick=\"window.open('/help')\">Help</button>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/help", "<p>Help</p>")])));
    for answer in [Answer::HandoffDone, Answer::HandoffCancel] {
        let mut window = Window::on(&base);
        let id = window.id("Password");
        let dir = window.record("password-help");
        window.run(observe());
        let mut rx = window.call(Request::Type {
            id,
            text: "x".into(),
            clear: false,
            submit: false,
        });
        window.frame();
        window.press("Help", false);
        rests(&mut window);
        window.worker.answer(answer);
        window.reply(&mut rx);
        let (code, said) = window.replayed().unwrap_err();
        assert_eq!(code, 3, "{said}");
        window.recorded(&dir);
    }
}

#[test]
fn a_page_that_went_on_while_they_were_away_is_no_regression() {
    let home = "<p>Home</p><a href='/three'>Three</a>
        <script>setTimeout(() => document.querySelector('a').click(), 900)</script>";
    let pages = [("/", home), ("/three", "<p>Three</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("went-on");
    window.run(observe());
    window.key(TabKey::New);
    window.frames(2_500);
    window.key(TabKey::Nth(1));
    window.frame();
    assert!(window.run(observe()).contains("Three"));
    let (code, said) = window.replayed().unwrap_err();
    assert_eq!(code, 3, "{said}");
    window.recorded(&dir);
}

#[test]
fn a_step_they_refuse_from_another_tab_is_no_regression() {
    let home = "<form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/receipt'); document.getElementById('f').submit()\">
        Go</button>";
    let pages = [("/", home), ("/receipt", "<p>Receipt</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("refused-there");
    let mut rx = window.click("Go");
    window.frames(100);
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.key(TabKey::Nth(2));
    window.frames(1_100);
    window.worker.answer(Answer::WontDo);
    assert!(window.reply(&mut rx).starts_with("approval_denied"));
    let (code, said) = window.replayed().unwrap_err();
    assert_eq!(code, 3, "{said}");
    window.recorded(&dir);
}

#[test]
fn a_recording_begins_empty_where_the_page_was() {
    let home = "<button onclick=\"window.open('about:blank', '_self')\">Go</button>";
    let (base, _) = serve(Box::leak(Box::new([("/", home)])));
    let mut window = Window::on(&base);
    window.worker.options.start_url = Some(format!("{base}/"));
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    let dir = window.record("empty");
    window.run(observe());
    assert_eq!(window.replayed(), Ok(1));
    window.recorded(&dir);
}

#[test]
fn a_recording_begins_on_the_page_that_did_not_open() {
    // From a link, sent there, typed; and one that crashed.
    let bad = format!(
        "<p id=p>One</p><button onclick=\"document.getElementById('p').textContent = '{}'\">
         Boom</button>",
        crashing_text()
    );
    let home = "<a href='http://127.0.0.1:1/x?q=1'>Dead</a>
        <form method=post action='http://127.0.0.1:1/y'><button>Send</button></form>
        <a href='/bad'>Bad</a>";
    let pages = [("/", home), ("/bad", &*Box::leak(bad.into_boxed_str()))];
    let pages: &'static [_] = Box::leak(Box::new(pages));
    for how in ["Dead", "Send", "foo://no way", "Boom"] {
        for tabs in [1, 2] {
            let (base, _) = serve(pages);
            let mut window = Window::with_fonts(&base, true);
            window
                .worker
                .browser()
                .set_approve_mode(mb_agent::ApproveMode::Auto);
            if tabs == 2 {
                window.open(format!("{base}/"));
            }
            if how == "Boom" {
                let mut rx = window.click("Bad");
                window.reply(&mut rx);
            }
            match how {
                "foo://no way" => window.enter(how),
                _ => window.press(how, false),
            }
            window.frames(200);
            window.run(observe());
            let dir = window.record(&format!("failed-{}{tabs}", &how[..3]));
            let said = window.run(observe());
            assert!(
                said.contains("failed") || said.contains("crashed"),
                "{said}"
            );
            window.run(Request::Navigate {
                url: format!("{base}/"),
            });
            assert_eq!(window.replayed(), Ok(2), "{how} {tabs}");
            window.recorded(&dir);
        }
    }
}

#[test]
fn a_look_on_the_way_to_a_card_is_no_use_of_the_tab() {
    let two = "<form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/receipt'); document.getElementById('f').submit()\">
        Go</button>";
    let pages = [
        ("/", "<p>Home</p>"),
        ("/a", "<p>A</p>"),
        ("/b", two),
        ("/c", "<p>C</p>"),
        ("/receipt", "<p>Receipt</p>"),
        ("/order", "<p>Ordered</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("look-to-card");
    for path in ["c", "a", "b"] {
        window.open(format!("{base}/{path}"));
    }
    window.run(Request::Tabs(TabsAction::Close { tab: 3 }));
    let mut rx = window.click("Go");
    window.frames(100);
    window.key(TabKey::Nth(2));
    window.frames(30);
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    assert!(window.reply(&mut rx).contains("Ordered"));
    let said = window.run(Request::Tabs(TabsAction::Close { tab: 4 }));
    assert!(said.contains("Receipt"), "{said}");
    assert!(window.replayed().is_ok(), "{:?}", window.replayed());
    window.recorded(&dir);
}

#[test]
fn a_recording_begins_with_the_site_the_agent_comes_from() {
    let bad = format!(
        "<p id=p>One</p><button onclick=\"document.getElementById('p').textContent = '{}'\">
         Boom</button><button onclick=\"window.open('about:blank', '_self')\">Empty</button>
         <a href='http://127.0.0.1:1/x'>Dead</a>",
        crashing_text()
    );
    let bad: &str = Box::leak(bad.into_boxed_str());
    let pages = [("/", "<p>Home</p>"), ("/bad", bad), ("/o", "<p>Other</p>")];
    let pages: &'static [_] = Box::leak(Box::new(pages));
    for how in ["Dead", "Boom", "Empty"] {
        for tabs in [1, 2] {
            let (base, _) = serve(pages);
            let other = base.replace("127.0.0.1", "localhost");
            let mut window = Window::with_fonts(&base, true);
            window.worker.set_approve_mode(mb_agent::ApproveMode::Auto);
            let url = format!("{other}/bad");
            match tabs {
                1 => _ = window.run(Request::Navigate { url }),
                _ => window.open(url),
            }
            window.press(how, false);
            window.frames(200);
            window.run(observe());
            window.worker.set_approve_mode(mb_agent::ApproveMode::Deny);
            let dir = window.record(&format!("site-{how}{tabs}"));
            // Another site than it was on; then that one.
            for (site, says) in [(&base, "approval_denied"), (&other, "ok")] {
                let url = format!("{site}/o");
                let said = window.run(Request::Navigate { url });
                assert!(said.starts_with(says), "{how} {tabs}: {said}");
            }
            assert_eq!(window.replayed(), Ok(2), "{how} {tabs}");
            window.recorded(&dir);
        }
    }
}

/// A card is up, and has been for long enough to take a press.
fn rests(window: &mut Window) {
    window.frames(1_200);
    assert!(window.worker.waiting().is_some());
}

const FOCUS: &str = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
    <button onclick=\"w.focus()\">Help</button>
    <form method=post action='/in'><button>Send</button></form>";

#[test]
fn a_look_through_the_pages_button_under_a_card_is_a_look() {
    for answer in [Answer::Approve, Answer::Deny] {
        let (base, _) = serve(&[("/", FOCUS), ("/two", "<p>Two</p>"), ("/in", "<p>In</p>")]);
        let mut window = Window::on(&base);
        let dir = window.record(&format!("look-{answer:?}"));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click("Send");
        window.frames(100);
        window.press("Help", false);
        window.frames(100);
        let input = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(input);
        rests(&mut window);
        window.worker.answer(answer);
        window.reply(&mut rx);
        assert!(
            window.replayed().is_ok(),
            "{answer:?} {:?}",
            window.replayed()
        );
        window.recorded(&dir);
    }
}

#[test]
fn what_an_answer_brings_behind_is_not_theirs_though_they_looked() {
    let other = other_site("/x");
    let home = format!(
        "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
         <button onclick=\"w.location = '{other}/x'\">Send</button>"
    );
    let pages = [("/", &*home.leak()), ("/two", "<p>Two</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let dir = window.record("looked-then-yes");
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let mut rx = window.click("Send");
    window.frames(100);
    window.key(TabKey::Nth(2));
    window.frames(50);
    window.key(TabKey::Nth(1));
    rests(&mut window);
    window.worker.answer(Answer::Approve);
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert!(window.replayed().is_ok(), "{:?}", window.replayed());
    window.recorded(&dir);
}

#[test]
fn what_is_refused_behind_after_the_call_is_no_regression() {
    let other = other_site("/x");
    let hop: &'static str = format!(">{other}/x").leak();
    let home = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/hop'\">Send</button>";
    for list in [false, true] {
        let pages = [("/", home), ("/two", "<p>Two</p>"), ("/hop|900", hop)];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::with(&base, |agent| {
            if list {
                agent.allow_origins = vec![base.clone()];
            }
        });
        let dir = window.record(&format!("refused-behind-{list}"));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click("Send");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.frames(1_500);
        let said = window.run(observe());
        assert!(said.contains("in tab t2 was refused"), "{said}");
        assert!(window.replayed().is_ok(), "{:?}", window.replayed());
        let log = window.recorded(&dir);
        assert!(log.contains("t2 (no page)"), "{log}");
    }
}

#[test]
fn a_tab_a_page_opens_under_a_card_is_no_regression() {
    const PAY: &str = "<p>One</p><form id=f method=post action='/in'></form>
        <button onclick=\"document.getElementById('f').submit();
            setTimeout(() => window.open('/receipt'), 500)\">Pay</button>";
    let (base, _) = serve(&[("/", PAY), ("/in", "<p>In</p>"), ("/receipt", "<p>R</p>")]);
    let mut window = Window::on(&base);
    let dir = window.record("under-a-card");
    let mut rx = window.click("Pay");
    window.frames(900);
    let input = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(input);
    rests(&mut window);
    window.worker.answer(Answer::Deny);
    window.reply(&mut rx);
    assert_needs_person(window.replayed());
    window.recorded(&dir);
}

#[test]
fn where_the_person_sent_a_tab_that_was_loading_is_theirs() {
    let home = "<p>One</p><button onclick=\"window.open('/slow', 'pay')\">Go</button>
        <a href='/three' target=pay>Three</a>";
    let pages = [
        ("/", home),
        ("/slow|900", "<p>Slow</p>"),
        ("/three", "<p>Three</p>"),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(200);
    });
    let dir = window.record("was-loading");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 1 }));
    assert!(said.contains("t2 (no page)"), "{said}");
    // (It came since.)
    window.frames(1_100);
    window.press("Three", false);
    window.frames(400);
    window.key(TabKey::Nth(1));
    window.frames(50);
    window.run(observe());
    let log = window.recorded(&dir);
    let last = log.lines().last().unwrap();
    assert!(last.contains("\"person_moved\":true"), "{log}");
}

#[test]
fn what_is_refused_to_the_call_itself_is_a_regression_whatever_loads_behind() {
    let other = other_site("/x");
    let page = |save: &str| -> &'static str {
        let page = format!(
            "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
             <button onclick=\"w.location = '/slow'\">Send</button>
             <button onclick=\"{save}\">Save</button>
             <form method=post action='{other}/x'></form>"
        );
        page.leak()
    };
    let site = |home| {
        let pages = [
            ("/", home),
            ("/two", "<p>Two</p>"),
            ("/slow|1500", "<p>Slow</p>"),
        ];
        serve(Box::leak(Box::new(pages))).0
    };
    let good = site(page("window.saved = 1"));
    let bad = site(page("document.querySelector('form').submit()"));
    let mut window = Window::with(&good, |agent| agent.approve = ApproveMode::Deny);
    let dir = window.record("refused-itself");
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let (send, save) = (window.id("Send"), window.id("Save"));
    for id in [send, save] {
        let said = window.run(Request::Click { id });
        assert!(said.starts_with("ok"), "{said}");
    }
    assert!(window.replayed().is_ok(), "{:?}", window.replayed());
    let file = window.worker.recording().unwrap().file.unwrap();
    let log = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, log.replace(&good, &bad)).unwrap();
    let (code, why) = window.replayed().unwrap_err();
    assert!(code == 1 && why.contains("approval_denied"), "{why}");
    window.recorded(&dir);
}

#[test]
fn what_a_page_does_behind_under_any_card_is_no_regression() {
    let other = other_site("/x");
    for how in ["password", "sites", "wont do"] {
        let ms = if how == "wont do" { 2_500 } else { 500 };
        let home = format!(
            "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
             <button onclick=\"setTimeout(() => {{ w.location = '/three' }}, 500)\">Soon</button>
             <form method=post action='{other}/x'></form>
             <button onclick=\"document.querySelector('form').submit();
                 setTimeout(() => {{ w.location = '/three' }}, {ms})\">Pay</button>
             <label for=p>Password</label><input id=p type=password>"
        );
        let pages = [
            ("/", &*home.leak()),
            ("/two", "<p>Two</p>"),
            ("/three", "<p>Three</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let dir = window.record(&format!("any-card-{}", how.replace(' ', "-")));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = match how {
            "password" => {
                let mut rx = window.click("Soon");
                assert!(window.reply(&mut rx).starts_with("ok"));
                let id = window.id("Password");
                window.call(Request::Type {
                    id,
                    text: "x".into(),
                    clear: false,
                    submit: false,
                })
            }
            _ => window.click("Pay"),
        };
        rests(&mut window);
        match how {
            "password" => window.worker.answer(Answer::HandoffCancel),
            "sites" => window.worker.set_allow_origins(vec![base.clone()]),
            _ => {
                window.worker.answer(Answer::TakeOver);
                window.frames(2_300);
                window.worker.answer(Answer::WontDo);
            }
        }
        window.reply(&mut rx);
        assert_needs_person(window.replayed());
        let log = window.recorded(&dir);
        assert!(log.contains("\"went_on\":true"), "{how}: {log}");
    }
}

#[test]
fn what_is_refused_as_the_agent_goes_to_that_tab_replays() {
    let other = other_site("/x");
    let hop: &'static str = format!(">{other}/x").leak();
    let home = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/hop'\">Send</button>";
    for list in [false, true] {
        let pages = [("/", home), ("/two", "<p>Two</p>"), ("/hop|900", hop)];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::with(&base, |agent| {
            if list {
                agent.allow_origins = vec![base.clone()];
            }
        });
        let dir = window.record(&format!("refused-there-{list}"));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click("Send");
        assert!(window.reply(&mut rx).starts_with("ok"));
        let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
        let code = if list {
            "navigation_blocked"
        } else {
            "approval_denied"
        };
        assert!(said.starts_with(code), "{said}");
        assert!(window.replayed().is_ok(), "{:?}", window.replayed());
        window.recorded(&dir);
    }
}

#[test]
fn what_a_page_asks_as_the_agent_goes_to_it_is_no_regression() {
    let other = other_site("/bank");
    let home = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/pay'\">Send</button>";
    let pay: &'static str = format!(
        "<p>Paying</p><form method=post action='{other}/bank'></form>
         <script>document.querySelector('form').submit()</script>"
    )
    .leak();
    for how in ["approve", "deny", "hand-back", "sites"] {
        let (base, _) = serve(Box::leak(Box::new([
            ("/", home),
            ("/two", "<p>Two</p>"),
            ("/pay|900", pay),
        ])));
        let mut window = Window::on(&base);
        let dir = window.record(&format!("asks-there-{how}"));
        let mut rx = window.click("Go");
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.select(1);
        let mut rx = window.click("Send");
        assert!(window.reply(&mut rx).starts_with("ok"));
        let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 2 }));
        rests(&mut window);
        match how {
            "approve" => window.worker.answer(Answer::Approve),
            "deny" => window.worker.answer(Answer::Deny),
            "sites" => window.worker.set_allow_origins(vec![base.clone()]),
            _ => {
                window.worker.answer(Answer::TakeOver);
                window.frames(1_200);
                window.worker.answer(Answer::HandBack);
            }
        }
        window.reply(&mut rx);
        assert_needs_person(window.replayed());
        window.recorded(&dir);
    }
}

// (3-D Secure: a shop's page sends itself to the bank's, and that one back.)
#[test]
fn a_page_that_asks_twice_as_the_agent_goes_to_it_is_no_regression() {
    let sends_to = |action: String| -> &'static str {
        format!(
            "<p>Paying</p><form method=post action='{action}'></form>
             <script>document.querySelector('form').submit()</script>"
        )
        .leak()
    };
    let last = other_site("/done");
    let bank = sends_to(format!("{last}/done"));
    let (bank, _) = serve(Box::leak(Box::new([("/bank", bank)])));
    let bank = bank.replace("127.0.0.1", "localhost");
    let home = "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/pay'\">Send</button>";
    let (base, _) = serve(Box::leak(Box::new([
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/pay|900", sends_to(format!("{bank}/bank"))),
    ])));
    let mut window = Window::on(&base);
    let dir = window.record("asks-twice-there");
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let mut rx = window.click("Send");
    assert!(window.reply(&mut rx).starts_with("ok"));
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 2 }));
    for _ in 0..2 {
        rests(&mut window);
        window.worker.answer(Answer::Approve);
    }
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_needs_person(window.replayed());
    assert!(window.recorded(&dir).contains("\"approved_before\":1"));
}

#[test]
fn a_call_refused_in_two_tabs_replays_as_recorded() {
    let other = other_site("/x");
    let hop: &'static str = format!(">{other}/x").leak();
    let home: &'static str = format!(
        "<p>One</p><button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/hop'; document.querySelector('form').submit()\">Send</button>
        <form method=post action='{other}/x'></form>"
    )
    .leak();
    let (base, _) = serve(Box::leak(Box::new([
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/hop|900", hop),
    ])));
    let mut window = Window::with(&base, |agent| agent.approve = ApproveMode::Deny);
    let dir = window.record("refused-twice");
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.select(1);
    let mut rx = window.click("Send");
    assert!(window.reply(&mut rx).contains("approval_denied"));
    let said = window.run(Request::Tabs(TabsAction::Select { tab: 2 }));
    assert!(said.contains("approval_denied"), "{said}");
    window.replayed().unwrap();
    window.recorded(&dir);
}

#[test]
fn what_went_into_a_password_field_is_in_no_recording() {
    const PAGE: &str = "<input aria-label=Key onfocus=\"this.type='password'\">
        <form action='/in'><input name=pw type=password aria-label=Password><button>Go</button></form>";
    let (base, seen) = serve(&[("/", PAGE), ("/in?pw=hunter2", "<p>In</p>")]);
    let mut window = Window::on(&base);
    let dir = window.record("secrets");
    // A field that only becomes one as the agent presses it.
    let id = window.id("Key");
    let mut typed = window.call(Request::Type {
        id,
        text: "hunter2".into(),
        clear: false,
        submit: false,
    });
    assert_eq!(window.reply(&mut typed), "");
    assert!(matches!(
        window.worker.waiting(),
        Some(Waiting::Handoff { .. })
    ));
    rests(&mut window);
    window.worker.answer(Answer::HandoffCancel);
    assert!(!window.reply(&mut typed).is_empty());
    // One the person fills in, and a form that puts it in the address.
    window.press("Password", false);
    window.input(WindowInput {
        typed: "hunter2".into(),
        ..WindowInput::default()
    });
    let mut sent = window.click("Go");
    let said = window.reply(&mut sent);
    assert!(said.contains("/in?pw=•••"), "{said}");
    assert!(!said.contains("hunter2"), "{said}");
    assert_eq!(seen.lock().unwrap().last().unwrap(), "/in?pw=hunter2");
    let log = window.recorded(&dir);
    assert!(!log.contains("hunter2"), "{log}");
    assert!(log.contains("/in?pw=•••"), "{log}");

    // One that begins on that page.
    window.worker.stop_recording();
    let dir = window.record("secrets");
    window.run(observe());
    // The dots don't go to the site as if they were the password.
    let asked = seen.lock().unwrap().len();
    let (_, why) = window.replayed().unwrap_err();
    assert!(why.contains("had a password in it"), "{why}");
    assert_eq!(seen.lock().unwrap().len(), asked);
    let log = window.recorded(&dir);
    assert!(
        log.contains("/in?pw=•••") && !log.contains("hunter2"),
        "{log}"
    );
}
