// What a recording of a window with several of the agent's tabs replays to:
// what the person did there is not in it, and stops the replay. (`Window`.)

use super::*;
use crate::cli::ReplayOptions;

const NEEDS_PERSON: u8 = 3;

impl Window {
    /// How a replay of what was recorded ends: the steps, or why it stopped.
    fn replayed(&self) -> Result<usize, (u8, String)> {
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

    fn run(&mut self, request: Request) -> String {
        let mut rx = self.call(request);
        self.reply(&mut rx)
    }

    fn open(&mut self, url: String) {
        let said = self.run(Request::Tabs(TabsAction::Open { url }));
        assert!(said.starts_with("ok"), "{said}");
    }

    fn select(&mut self, tab: u32) {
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
    assert!(why.contains("was closed before they answered"), "{why}");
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
    // Whether it is still there once its opener has gone.
    for (name, buttons, stays) in [
        ("cleared", &["Go", "Clear"][..], true),
        ("awaits", &["Empty"], false),
    ] {
        let (base, _) = serve(&[("/", HOME), ("/two", "<p>Two</p>"), ("/three", "<p>3</p>")]);
        let mut window = Window::on(&base);
        for button in buttons {
            window.select(1);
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
