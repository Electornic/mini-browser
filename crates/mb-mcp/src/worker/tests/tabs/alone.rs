// What a page tries while no call of the agent's runs is a question of its own
// (docs/tabs.md "승인 카드와 넘겨받기"), and what becomes of a card whose page
// goes away. (`Window`.)

use super::*;

/// The page sends its form to `/order` by itself after a while.
const SENDS: &str = "<p>One</p><button>Stay</button>
    <form id=f method=post action='/order'></form><script>
    setTimeout(() => document.getElementById('f').submit(), 1500);</script>";

const DONE: (&str, &str) = ("/order", "<p>Ordered</p>");

type Asked = Arc<Mutex<Vec<String>>>;

fn sent(asked: &Asked) -> usize {
    let asked = asked.lock().unwrap();
    asked.iter().filter(|path| *path == "/order").count()
}

impl Window {
    fn until(&mut self, what: &str, done: impl Fn(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(Instant::now() < end, "no {what}");
            self.frames(10);
        }
    }

    /// The page's own card is up, and can be answered.
    fn own_card(&mut self) {
        self.until("card", |window| window.worker.asks_alone());
        self.frames(1_100);
        assert!(self.action().ends_with("/order"), "{}", self.action());
    }

    fn action(&self) -> String {
        match self.worker.waiting() {
            Some(Waiting::Approval { action, .. }) => action.clone(),
            other => format!("{other:?}"),
        }
    }

    fn look(&mut self) -> String {
        let mut rx = self.call(observe());
        self.reply(&mut rx)
    }
}

fn sends_itself() -> (Window, Asked) {
    let (base, asked) = serve(&[("/", SENDS), DONE]);
    let mut window = Window::on(&base);
    window.own_card();
    (window, asked)
}

#[test]
fn what_a_page_sends_between_two_calls_is_asked() {
    for (answer, told) in [
        (Answer::Approve, "approved it, and it was sent"),
        (Answer::Deny, "refused it"),
    ] {
        let (mut window, asked) = sends_itself();
        assert_eq!(sent(&asked), 0);
        // (There is no step of the agent's to take over.)
        window.worker.answer(Answer::TakeOver);
        assert!(window.worker.asks_alone());
        window.worker.answer(answer);
        assert!(window.worker.waiting().is_none());
        window.frames(300);
        assert_eq!(sent(&asked), usize::from(answer == Answer::Approve));
        // The agent is told once, with its next result.
        let said = window.look();
        assert!(said.starts_with("ok") && said.contains(told), "{said}");
        assert!(!said.contains("dialog: not sent"), "{said}");
        assert!(!window.look().contains(told));
        let refused = window.worker.refusal().is_some();
        assert_eq!(refused, answer == Answer::Deny);
    }
}

#[test]
fn a_refusal_between_two_calls_is_remembered() {
    const AGAIN: &str = "<p>One</p><button>Stay</button>
        <form id=f method=post action='/order'></form><script>
        setInterval(() => document.getElementById('f').submit(), 1500);</script>";
    let (base, asked) = serve(&[("/", AGAIN), DONE]);
    let mut window = Window::on(&base);
    window.own_card();
    window.worker.answer(Answer::Deny);
    window.frames(3_500);
    assert!(window.worker.waiting().is_none());
    assert_eq!(sent(&asked), 0);
    // Until the person forgets it.
    window.worker.forget_refusal();
    window.own_card();
}

#[test]
fn no_call_runs_under_a_pages_own_card() {
    let (mut window, asked) = sends_itself();
    window.worker.park_reply_after = Duration::ZERO;
    let id = "e1".to_string();
    let mut rx = window.call(Request::Click { id: id.clone() });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("approval_pending"), "{said}");
    assert!(said.contains("by itself"), "{said}");
    // Again, and this one waits for the answer. It isn't run then: the page is
    // another one.
    window.worker.park_reply_after = Duration::from_secs(45);
    let mut rx = window.call(Request::Click { id });
    assert_eq!(window.reply(&mut rx), "");
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("page_changed"), "{said}");
    assert!(said.contains("Ordered"), "{said}");
    assert!(said.contains("approved it, and it was sent"), "{said}");
    assert_eq!(sent(&asked), 1);

    // A look is what it wants: that one runs.
    let (mut window, _) = sends_itself();
    let mut rx = window.call(observe());
    assert_eq!(window.reply(&mut rx), "");
    window.worker.answer(Answer::Deny);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Stay"), "{said}");
}

#[test]
fn the_log_says_that_the_person_answered_between_two_steps() {
    let (base, _) = serve(&[("/", SENDS), DONE]);
    let mut window = Window::on(&base);
    let dir = window.record("alone");
    assert!(window.look().starts_with("ok"));
    window.own_card();
    window.worker.answer(Answer::Deny);
    assert!(window.look().starts_with("ok"));
    assert!(window.look().starts_with("ok"));
    let log = window.recorded(&dir);
    let moved = |line: &str| line.contains(r#""person_moved":true"#);
    let steps: Vec<bool> = log.lines().skip(1).map(moved).collect();
    assert_eq!(steps, [false, true, false], "{log}");
}

#[test]
fn a_pages_own_question_comes_before_the_persons_step() {
    const HOME: &str = "<input type=password aria-label=Password>
        <form id=f method=post action='/order'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 2500);</script>";
    let (base, asked) = serve(&[("/", HOME), DONE]);
    let mut window = Window::on(&base);
    let id = window.id("Password");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frame();
    let step = |window: &Window| matches!(window.worker.waiting(), Some(Waiting::Handoff { .. }));
    assert!(step(&window));
    window.own_card();
    assert!(window.worker.person_has_step());
    // (Neither is an answer to this one.)
    window.worker.answer(Answer::HandoffDone);
    assert!(window.worker.asks_alone());
    window.worker.answer(Answer::Deny);
    assert!(step(&window), "the step is there still");
    assert_eq!(window.reply(&mut rx), "");
    window.frames(1_100);
    window.worker.answer(Answer::HandoffDone);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok"), "{said}");
    assert!(said.contains("by itself"), "{said}");
    assert_eq!(sent(&asked), 0);
}

#[test]
fn a_tab_behind_asks_too() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 2500)\">Go</button>";
    let (mut window, _, asked) = in_a_second_tab(HOME);
    assert!(window.worker.waiting().is_none());
    window.until("card", |window| window.worker.asks_alone());
    assert!(window.worker.asks_elsewhere());
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    assert_eq!(window.agents_page(), "/");
    window.worker.answer(Answer::Approve);
    window.frames(300);
    assert_eq!(sent(&asked), 1);
    assert!(window.look().contains("the page (tab t1) tried"));
}

#[test]
fn a_card_goes_with_its_page() {
    // A page's own.
    const LEAVES: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <a href='/next'>Next</a><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);
        setTimeout(() => document.querySelector('a').click(), 2500);</script>";
    let (base, asked) = serve(&[("/", LEAVES), ("/next", "<p>Two</p>"), DONE]);
    let mut window = Window::on(&base);
    window.until("card", |window| window.worker.asks_alone());
    window.until("way out", |window| window.worker.waiting().is_none());
    assert!(window.look().contains("that page is gone now"));
    assert_eq!(sent(&asked), 0);

    // A call's: it ends with the page there is.
    const ORDERS: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <a href='/next'>Next</a><button onclick=\"document.getElementById('f').submit();
        setTimeout(() => document.querySelector('a').click(), 600)\">Go</button>";
    let (base, asked) = serve(&[("/", ORDERS), ("/next", "<p>Two</p>"), DONE]);
    let mut window = Window::on(&base);
    let dir = window.record("left");
    let mut rx = window.click("Go");
    window.frame();
    assert!(window.action().ends_with("/order"));
    window.until("way out", |window| window.worker.waiting().is_none());
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Two"), "{said}");
    assert!(said.contains("the page changed before"), "{said}");
    assert!(window.worker.refusal().is_none());
    assert_eq!(sent(&asked), 0);
    let log = window.recorded(&dir);
    assert!(log.contains(r#""resolved_by":"page_left""#), "{log}");
}

#[test]
fn a_card_of_another_tab_stays() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 50)\">Go</button>";
    const TWO: &str = "<p>Two</p><a href='/next'>Next</a><script>
        setTimeout(() => document.querySelector('a').click(), 900);</script>";
    let (base, asked) = serve(&[("/", HOME), ("/two", TWO), ("/next", "<p>Three</p>"), DONE]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.frame();
    assert!(window.worker.asks_elsewhere());
    window.until("next page", |window| window.agents_page() == "/next");
    window.frames(100);
    assert!(window.action().ends_with("/order"));
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_eq!(sent(&asked), 1);
}

#[test]
fn a_step_taken_over_is_refused_only_with_i_wont() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'>
        <button>Buy</button></form>";
    for done in [true, false] {
        let (base, _) = serve(&[("/", HOME), DONE]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Buy");
        window.frames(1_100);
        window.worker.answer(Answer::TakeOver);
        window.frames(1_100);
        window.worker.answer(match done {
            true => Answer::HandBack,
            false => Answer::WontDo,
        });
        window.reply(&mut rx);
        let mut again = window.click("Buy");
        let said = window.reply(&mut again);
        assert_eq!(said.is_empty(), done, "{said}");
        assert_eq!(window.worker.waiting().is_some(), done);
    }
    // Nor before they said which: the page's script sends it for them.
    const LATER: &str = "<p>One</p><form id=f method=post action='/order'
        onsubmit=\"setTimeout(() => this.submit(), 2500)\"><button>Buy</button></form>";
    let (base, asked) = serve(&[("/", LATER), DONE]);
    let mut window = Window::on(&base);
    let _rx = window.click("Buy");
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.own_card();
    window.worker.answer(Answer::Approve);
    window.frames(300);
    assert_eq!(sent(&asked), 1);
    assert!(window.worker.person_has_step());
}

#[test]
fn what_the_person_sends_themselves_is_not_called_unsent() {
    // On a call's card, and on a page's own.
    const BUY: &str = "<p>One</p><form method=post action='/order'><button>Buy</button></form>";
    let (base, asked) = serve(&[("/", BUY), DONE]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Buy");
    window.frames(1_100);
    assert!(window.action().ends_with("/order"));
    window.press("Buy", false);
    window.frames(300);
    let said = window.reply(&mut rx);
    assert!(said.contains("do not send it again"), "{said}");
    assert!(!said.contains("was not sent"), "{said}");
    assert_eq!(sent(&asked), 1);

    const PAGE: &str = "<p>One</p><form id=f method=post action='/order'><button>Buy</button>
        </form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    let (base, asked) = serve(&[("/", PAGE), DONE]);
    let mut window = Window::on(&base);
    window.own_card();
    window.press("Buy", false);
    window.frames(300);
    assert!(window.worker.waiting().is_none());
    let said = window.look();
    assert!(said.contains("the person sent it themselves"), "{said}");
    assert_eq!(sent(&asked), 1);
}

#[test]
fn what_they_sent_into_a_new_tab_is_not_sent_again() {
    // Asked for a call, and of the page's own; then they say yes, or take its
    // site off the list.
    const BUY: &str = "<p>One</p><form method=post action='/order' target=_blank>
        <button>Buy</button></form>";
    const OWN: &str = "<p>One</p><form id=f method=post action='/order' target=_blank>
        <button>Buy</button></form><button onclick=\"setTimeout(() =>
        document.getElementById('f').submit(), 900)\">Go</button>";
    for (own, yes) in [(false, true), (false, false), (true, false)] {
        let page = if own { OWN } else { BUY };
        let (base, asked) = serve(Box::leak(Box::new([("/", page), DONE])));
        let mut window = Window::on(&base);
        window.worker.browser().set_person_has_step(false);
        let rx = match own {
            true => {
                let mut go = window.click("Go");
                window.reply(&mut go);
                window.until("card", |window| window.worker.asks_alone());
                None
            }
            false => Some(window.click("Buy")),
        };
        window.frames(1_100);
        assert!(window.action().ends_with("/order"));
        window.press("Buy", false);
        window.frames(300);
        assert_eq!(sent(&asked), 1);
        let to_it = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(to_it);
        window.frames(1_100);
        match yes {
            true => window.worker.answer(Answer::Approve),
            false => window
                .worker
                .set_allow_origins(vec!["http://example.test".into()]),
        }
        window.frames(300);
        assert_eq!(sent(&asked), 1);
        let said = match rx {
            Some(mut rx) => window.reply(&mut rx),
            None => window.look(),
        };
        let told = match own {
            true => "the person sent it themselves",
            false => "do not send it again",
        };
        assert!(said.contains(told), "{own} {yes}: {said}");
        assert!(!said.contains("was not sent"), "{own} {yes}: {said}");
    }
}

#[test]
fn what_is_in_a_query_is_not_told_before_the_answer() {
    // They fill in a password, and the page goes on with it by itself.
    let page = "<form id=f action='http://localhost:1/callback'>
        <input type=password name=pw aria-label=Password></form><script>
        document.querySelector('input').addEventListener('input', () =>
            setTimeout(() => document.getElementById('f').submit(), 1200))</script>";
    let (base, _) = serve(Box::leak(Box::new([("/", page)])));
    let mut window = Window::on(&base);
    let id = window.id("Password");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frames(1_100);
    window.press("Password", false);
    window.input(WindowInput {
        typed: "hunter2".into(),
        ..WindowInput::default()
    });
    window.worker.answer(Answer::HandoffDone);
    window.reply(&mut rx);
    window.until("card", |window| window.worker.asks_alone());
    // (The person sees what goes out, but for the password itself.)
    assert!(window.action().contains("callback?pw=•••"));
    window.worker.park_reply_after = Duration::ZERO;
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.starts_with("approval_pending"), "{said}");
    assert!(said.contains("localhost:1/callback") && !said.contains("hunter2"));
    let asks = window.worker.browser().navigate("http://localhost:1/");
    assert!(!format!("{asks:?}").contains("hunter2"));
}

#[test]
fn a_step_they_refused_does_not_hold_the_agent_in_its_tab() {
    const TWO: &str = "<p>Two</p><form id=f method=post action='/order'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 2500)</script>";
    let home = "<p>One</p><input type=password aria-label=Password>";
    let (base, _) = serve(Box::leak(Box::new([("/", home), ("/two", TWO), DONE])));
    let mut window = Window::on(&base);
    let url = format!("{base}/two");
    for action in [TabsAction::Open { url }, TabsAction::Select { tab: 1 }] {
        let mut rx = window.call(Request::Tabs(action));
        window.reply(&mut rx);
    }
    let id = window.id("Password");
    let mut rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.frames(1_100);
    window.worker.answer(Answer::HandoffCancel);
    window.reply(&mut rx);
    window.until("card", |window| window.worker.asks_alone());
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    window.frames(300);
    // They were in the card's tab, and that is where they come back to.
    window.key(TabKey::New);
    window.frames(50);
    window.worker.browser().show_agent_tab(to_it);
    window.frames(50);
    assert_eq!(window.agents_page(), "/order");
}

/// Its form goes to a page that sends one more by itself.
const CHAIN: &str = "<p>One</p><form id=f method=post action='/b'></form><script>
    setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
const BEE: &str = "<p>Bee</p><form id=f method=post action='/order'></form><script>
    document.getElementById('f').submit();</script>";

#[test]
fn what_the_approved_page_sends_is_asked_though_a_call_waits() {
    for waits in [false, true] {
        let (base, asked) = serve(&[("/", CHAIN), ("/b|200", BEE), DONE]);
        let mut window = Window::on(&base);
        window.until("card", |window| window.worker.asks_alone());
        window.frames(1_100);
        // One that came under the card, or right after the answer.
        let before = waits.then(|| window.call(press("Tab")));
        window.worker.answer(Answer::Approve);
        let mut rx = before.unwrap_or_else(|| window.call(observe()));
        window.frames(500);
        assert!(window.worker.asks_alone(), "{waits}");
        assert!(window.action().ends_with("/order"));
        assert_eq!(sent(&asked), 0);
        window.frames(1_100);
        window.worker.answer(Answer::Approve);
        window.frames(300);
        assert_eq!(sent(&asked), 1);
        let said = window.reply(&mut rx);
        assert!(!said.contains("not sent"), "{said}");
    }
}

#[test]
fn what_another_tab_tries_during_a_wait_is_asked_after_it() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 1500)\">Go</button>";
    let (mut window, _, asked) = in_a_second_tab(HOME);
    let mut rx = window.call(Request::WaitFor {
        text: Some("Never".into()),
        id: None,
        timeout_ms: 3_500,
    });
    window.frames(3_000);
    assert!(window.worker.waiting().is_none(), "the wait goes on");
    window.frames(800);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("wait_timeout"), "{said}");
    assert!(!said.contains("not sent"), "{said}");
    assert!(window.worker.asks_alone() && window.worker.asks_elsewhere());
    assert_eq!(sent(&asked), 0);
}

#[test]
fn a_step_stays_in_its_tab_after_a_card_of_another() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <button onclick=\"window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 2500)\">Go</button>";
    const TWO: &str = "<p>Two</p><input type=password aria-label=Password>";
    let (base, _) = serve(&[("/", HOME), ("/two", TWO), DONE]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let id = window.id("Password");
    let _rx = window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    });
    window.until("card", |window| window.worker.asks_alone());
    let to_it = |window: &mut Window| {
        let input = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(input);
        window.frames(1_100);
    };
    to_it(&mut window);
    assert_eq!(window.agents_page(), "/");
    window.worker.answer(Answer::Deny);
    window.frames(50);
    let handoff = matches!(window.worker.waiting(), Some(Waiting::Handoff { .. }));
    assert!(handoff && window.worker.asks_elsewhere());
    to_it(&mut window);
    assert_eq!(window.agents_page(), "/two");
    assert!(window.worker.browser().shows_question());
}

#[test]
fn a_page_after_a_crash_can_ask() {
    let bad = format!("<p>{}</p>", crashing_text());
    let pages = [
        ("/", "<p>W</p>"),
        ("/bad", &*bad.leak()),
        ("/s", SENDS),
        DONE,
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::with_fonts(&base, true);
    window.enter(&format!("{base}/bad"));
    window.frames(100);
    window.enter(&format!("{base}/s"));
    window.until("card", |window| window.worker.asks_alone());
}

#[test]
fn a_page_that_tries_again_and_again_is_told_once() {
    const TRIES: &str = "<p>One</p><form id=f method=post action='/order'></form>
        <a href='/'>Again</a><script>
        setTimeout(() => document.getElementById('f').submit(), 200);
        setTimeout(() => document.querySelector('a').click(), 500);</script>";
    let (base, _) = serve(&[("/", TRIES), DONE]);
    let mut window = Window::on(&base);
    window.frames(3_000);
    let mut rx = window.call(Request::Tabs(TabsAction::List));
    window.frames(1_500);
    let said = window.reply(&mut rx);
    assert_eq!(said.matches("tried to send something").count(), 1, "{said}");
}

/// Sends its form to `/order` as soon as it comes in, as after a sign-in.
const GOES_ON: &str = "<p>Bee</p><form id=f method=post action='/order'></form>
    <script>document.getElementById('f').submit();</script>";

fn password(window: &mut Window) -> oneshot::Receiver<Reply> {
    let id = window.id("Password");
    window.call(Request::Type {
        id,
        text: "x".into(),
        clear: false,
        submit: false,
    })
}

#[test]
fn what_comes_in_as_the_persons_step_ends_can_ask() {
    const HOME: &str = "<form action='/login' method=post><input type=password
        aria-label=Password><button>Sign in</button></form>";
    for taken in [false, true] {
        let (base, asked) = serve(&[("/", HOME), ("/login|1500", GOES_ON), DONE]);
        let mut window = Window::on(&base);
        let mut rx = match taken {
            false => password(&mut window),
            true => window.click("Sign in"),
        };
        window.frames(1_200);
        if taken {
            window.worker.answer(Answer::TakeOver);
            window.frames(1_200);
        }
        window.press("Sign in", false);
        // (The page they went on to is still on its way.)
        window.worker.answer(match taken {
            false => Answer::HandoffDone,
            true => Answer::HandBack,
        });
        let said = window.reply(&mut rx);
        assert!(said.contains("Bee"), "{said}");
        assert!(!said.contains("not sent"), "{said}");
        window.own_card();
        assert_eq!(sent(&asked), 0);
        window.worker.answer(Answer::Approve);
        window.frames(300);
        assert_eq!(sent(&asked), 1);
    }
}

#[test]
fn what_comes_in_as_a_call_hears_of_another_tab_can_ask() {
    // The person closes the tab with the card, and the page of the one that
    // comes up is still on its way.
    const HOME: &str = "<p>One</p><a href='/slow'>S</a><button onclick=\"window.open('/two');
        setTimeout(() => document.querySelector('a').click(), 1300)\">Go</button>";
    const TWO: &str = "<p>Two</p><form method=post action='/x'><button>Buy</button></form>";
    let pages = [("/", HOME), ("/two", TWO), ("/slow|1200", GOES_ON), DONE];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    let mut rx = window.click("Buy");
    let to_it = asked.clone();
    window.until("way to it", |_| {
        to_it.lock().unwrap().iter().any(|path| path == "/slow")
    });
    assert!(window.action().ends_with("/x"), "{}", window.action());
    window.key(TabKey::Close);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("tab_closed"), "{said}");
    assert!(!said.contains("dialog: not sent"), "{said}");
    window.own_card();
    assert_eq!(sent(&asked), 0);

    // They opened a tab from the page, and the call was for the page before.
    const OPENS: &str = "<p>One</p><button onclick=\"window.open('/two')\">Go</button>
        <button>Stay</button>";
    let (base, asked) = serve(&[("/", OPENS), ("/two|500", GOES_ON), DONE]);
    let mut window = Window::on(&base);
    let id = window.id("Stay");
    window.press("Go", false);
    let mut rx = window.call(Request::Click { id });
    window.own_card();
    let said = window.reply(&mut rx);
    assert!(!said.contains("dialog: not sent"), "{said}");
    assert_eq!(sent(&asked), 0);
}

#[test]
fn the_page_after_the_one_with_the_card_can_ask() {
    const CALLS: &str = "<p>One</p><form id=f method=post action='/b'><button>Buy</button></form>
        <form action='/b'><button>Away</button></form>";
    const OWN: &str = "<p>One</p><form id=f method=post action='/b'><button>Buy</button></form>
        <form action='/b'><button>Away</button></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1000);</script>";
    for (page, presses) in [(CALLS, "Buy"), (OWN, "Buy"), (CALLS, "Away"), (OWN, "Away")] {
        let pages = [("/", page), ("/b|100", GOES_ON), ("/b?|100", GOES_ON), DONE];
        let (base, asked) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = (page == CALLS).then(|| window.click("Buy"));
        window.until("card", |window| window.worker.waiting().is_some());
        window.frames(1_100);
        assert!(window.action().ends_with("/b"), "{}", window.action());
        // The person does it on the page, or goes elsewhere there.
        window.press(presses, false);
        window.until("next card", |window| window.action().ends_with("/order"));
        assert!(window.worker.asks_alone());
        let what = match presses {
            "Buy" if page == CALLS => "do not send it again",
            "Buy" => "the person sent it themselves",
            _ if page == CALLS => "the page changed before the person answered",
            _ => "that page is gone now, and nothing was sent",
        };
        if let Some(rx) = &mut rx {
            let said = window.reply(rx);
            assert!(said.contains(what), "{said}");
            assert!(!said.contains("dialog: not sent"), "{said}");
        }
        window.frames(1_100);
        assert_eq!(sent(&asked), 0);
        window.worker.answer(Answer::Approve);
        window.frames(300);
        assert_eq!(sent(&asked), 1);
        let said = window.look();
        assert_eq!(said.contains(what), page == OWN, "{said}");
        assert!(said.contains("approved it, and it was sent"), "{said}");
    }
}

#[test]
fn a_card_waits_while_the_person_is_away_and_so_does_the_next() {
    const BUY: &str = "<p>One</p><form method=post action='/b'><button>Buy</button></form>";
    let (base, asked) = serve(&[("/", BUY), ("/b|400", GOES_ON), DONE]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    window.frame();
    let mut rx = window.click("Buy");
    window.frames(1_100);
    window.press("Buy", false);
    window.key(TabKey::Nth(2));
    // (The next page comes in and tries, and the first card is still up.)
    window.frames(2_500);
    window.key(TabKey::Nth(1));
    let said = window.reply(&mut rx);
    assert!(said.contains("do not send it again"), "{said}");
    assert!(!said.contains("dialog: not sent"), "{said}");
    window.own_card();
    window.worker.answer(Answer::Approve);
    window.frames(300);
    assert_eq!(sent(&asked), 1);
}

#[test]
fn the_tab_the_person_sent_it_to_can_ask() {
    const BUY: &str = "<p>One</p><form method=post action='/pay' target=pay>
        <button>Buy</button></form>";
    let (base, asked) = serve(&[("/", BUY), ("/pay|200", GOES_ON), DONE]);
    let mut window = Window::on(&base);
    let mut rx = window.click("Buy");
    window.frames(1_100);
    window.press("Buy", false);
    window.frames(500);
    // (That card stays, and has its answer first.)
    assert!(window.action().ends_with("/pay"), "{}", window.action());
    assert_eq!(sent(&asked), 0);
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(!said.contains("dialog: not sent"), "{said}");
    window.own_card();
    assert_eq!(sent(&asked), 0);
}

#[test]
fn what_the_person_sent_is_sent_though_they_close_the_tab() {
    const CALLS: &str = "<p>One</p><form id=f method=post action='/order'>
        <button>Buy</button></form>";
    const OWN: &str = "<p>One</p><form id=f method=post action='/order'>
        <button>Buy</button></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    for page in [CALLS, OWN] {
        for sends in [true, false] {
            let pages = [
                ("/", "<p>Home</p>"),
                ("/buy", page),
                ("/order|1500", "Done"),
            ];
            let (base, asked) = serve(Box::leak(Box::new(pages)));
            let mut window = Window::on(&base);
            let url = format!("{base}/buy");
            let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
            window.reply(&mut rx);
            let mut rx = (page == CALLS).then(|| window.click("Buy"));
            window.until("card", |window| window.worker.waiting().is_some());
            window.frames(1_100);
            if sends {
                window.press("Buy", false);
                window.frames(300);
            }
            assert_eq!(sent(&asked), usize::from(sends));
            window.key(TabKey::Close);
            let mut rx = rx.take().unwrap_or_else(|| window.call(observe()));
            window.frames(100);
            // (With its hint.)
            let said = format!("{:?}", rx.try_recv().unwrap());
            let again = said.contains("sent that themselves, on the page. Do not send it again")
                || said.contains("the person sent it themselves, on the page");
            assert_eq!(again, sends, "{said}");
            let not = said.contains("not sent or done") || said.contains("nothing was sent");
            assert_eq!(not, !sends, "{said}");
        }
    }
}

#[test]
fn what_the_person_sent_and_then_refused_was_sent() {
    const BUY: &str = "<p>One</p><form method=post action='/order' target=_blank>
        <button>Buy</button></form>";
    for answers in [&[Answer::Deny][..], &[Answer::TakeOver, Answer::WontDo]] {
        let (base, asked) = serve(&[("/", BUY), DONE]);
        let mut window = Window::on(&base);
        let mut rx = window.click("Buy");
        window.frames(1_100);
        window.press("Buy", false);
        window.frames(300);
        let to_it = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(to_it);
        for answer in answers {
            window.frames(1_100);
            window.worker.answer(*answer);
        }
        let said = window.reply(&mut rx);
        assert!(said.starts_with("approval_denied"), "{said}");
        assert!(said.contains("do not send it again"), "{said}");
        assert!(!said.contains("not done"), "{said}");
        assert_eq!(sent(&asked), 1);
    }
}

#[test]
fn what_became_of_a_pages_own_card_is_not_lost_with_a_result() {
    const HOME: &str = "<p>One</p><input type=password aria-label=Password>
        <form id=f method=post action='/order'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    const TOLD: &str = "approved it, and it was sent";
    let (base, _) = serve(&[("/", HOME), DONE]);
    let mut window = Window::on(&base);
    let mut rx = password(&mut window);
    window.own_card();
    window.worker.park_reply_after = Duration::ZERO;
    assert!(window.reply(&mut rx).starts_with("still_waiting"));
    window.worker.answer(Answer::Approve);
    window.frames(1_200);
    // The step's result has nobody to go to, and the agent goes on to
    // something else.
    window.worker.answer(Answer::HandoffDone);
    let said = window.look();
    assert!(said.contains(TOLD), "{said}");
    assert!(!window.look().contains(TOLD));
}

#[test]
fn a_crash_under_a_pages_own_card_leaves_the_persons_step() {
    for visit in [false, true] {
        let home = format!(
            "<p id=p>One</p><form id=f method=post action='/order'></form>
            <button onclick=\"window.open('/two');
            setTimeout(() => document.getElementById('f').submit(), 2000);
            setTimeout(() => document.getElementById('p').textContent = '{}', 5000)\">Go</button>",
            crashing_text()
        );
        let two = "<p>Two</p><input type=password aria-label=Password>";
        let pages = [("/", &*home.leak()), ("/two", two), DONE];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::with_fonts(&base, true);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        let mut rx = password(&mut window);
        window.until("card", |window| window.worker.asks_alone());
        if visit {
            let to_it = &mut WindowInput::default();
            window.worker.browser().show_agent_tab(to_it);
        }
        window.until("crash", |window| !window.worker.asks_alone());
        window.frames(300);
        assert!(window.worker.person_has_step(), "{visit}");
        assert_eq!(window.reply(&mut rx), "");
        let to_it = &mut WindowInput::default();
        window.worker.browser().show_agent_tab(to_it);
        window.frames(1_100);
        assert_eq!(window.agents_page(), "/two");
        window.worker.answer(Answer::HandoffDone);
        assert!(window.reply(&mut rx).contains("Two"));
    }
}

#[test]
fn what_the_person_sent_is_sent_though_the_page_it_brings_crashes() {
    const CALLS: &str = "<p>One</p><form id=f method=post action='/order'>
        <button>Buy</button></form>";
    const OWN: &str = "<p>One</p><form id=f method=post action='/order'>
        <button>Buy</button></form><script>
        setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
    for page in [CALLS, OWN] {
        for sends in [true, false] {
            let bad: &str = format!("<p>{}</p>", crashing_text()).leak();
            let away = "<p><a href='/bad'>Away</a></p>";
            let page = format!("{page}{away}").leak();
            let pages = [("/", &*page), ("/order", bad), ("/bad", bad)];
            let (base, asked) = serve(Box::leak(Box::new(pages)));
            let mut window = Window::with_fonts(&base, true);
            let call = !page.contains("script");
            let mut rx = call.then(|| window.click("Buy"));
            window.until("card", |window| window.worker.waiting().is_some());
            window.frames(1_100);
            window.press(if sends { "Buy" } else { "Away" }, false);
            window.until("end", |window| window.worker.waiting().is_none());
            assert_eq!(sent(&asked), usize::from(sends));
            let said = match &mut rx {
                Some(rx) => window.reply(rx),
                None => {
                    // (The crash first.)
                    let first = window.look();
                    assert!(first.starts_with("engine_crashed"), "{first}");
                    first + &window.look()
                }
            };
            let told = match call {
                true => "do not send it again",
                false => "the person sent it themselves",
            };
            assert_eq!(said.contains(told), sends, "{said}");
            assert_eq!(said.contains("nothing was sent"), !sends && !call, "{said}");
        }
    }
}

#[test]
fn a_page_that_goes_on_trying_keeps_the_agent_out_once() {
    const PINGS: &str = "<p>One</p><iframe name=t src='/in'></iframe>
        <form id=f method=post target=t></form>
        <button onclick=\"document.querySelector('p').textContent = 'Pressed'\">Go</button>
        <script>let n = 0; setInterval(() => { const f = document.getElementById('f');
            f.action = '/ping?n=' + n++; f.submit() }, 700)</script>";
    let (base, asked) = serve(&[("/", PINGS), ("/in", "<p>In</p>")]);
    let mut window = Window::on(&base);
    let id = window.id("Go");
    let mut said = Vec::new();
    for _ in 0..2 {
        while !window.worker.asks_alone() {
            window.frame();
        }
        let mut rx = window.call(Request::Click { id: id.clone() });
        window.frames(1_100);
        window.worker.answer(Answer::Deny);
        said.push(window.reply(&mut rx));
    }
    assert!(said[0].starts_with("page_changed"), "{}", said[0]);
    assert!(said[1].starts_with("ok"), "{}", said[1]);
    assert!(said[1].contains("Pressed"), "{}", said[1]);
    assert!(
        !asked
            .lock()
            .unwrap()
            .iter()
            .any(|one| one.contains("/ping"))
    );
}

#[test]
fn a_recording_of_as_many_tabs_as_there_can_be_replays_without_the_first() {
    let (base, _) = serve(&[("/", "<p>One</p>"), ("/two", "<p>Two</p>")]);
    let mut window = Window::on(&base);
    let open = |window: &mut Window, n: u32| {
        let url = format!("{base}/two?{n}");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        assert!(window.reply(&mut rx).starts_with("ok"), "{n}");
    };
    open(&mut window, 2);
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.look();
    (3..10).for_each(|n| open(&mut window, n));
    window.record("all-but-first");
    window.look();
    assert_eq!(window.replayed(), Ok(1));
}

#[test]
fn a_call_that_comes_again_after_the_answer_gets_the_page_first() {
    let page = "<p id=p>One</p><iframe name=t src='/in'></iframe>
        <form id=f method=post action='/order' target=t></form>
        <button onclick=\"document.getElementById('p').textContent = 'Paid'\">Pay</button>
        <script>setTimeout(() => document.getElementById('f').submit(), 800)</script>";
    for answer in [Answer::Approve, Answer::Deny] {
        for same in [true, false] {
            let (base, _) = serve(Box::leak(Box::new([("/", page), ("/in", ""), DONE])));
            let mut window = Window::on(&base);
            let id = window.id("Pay");
            window.own_card();
            window.worker.park_reply_after = Duration::ZERO;
            let first = match same {
                true => Request::Click { id: id.clone() },
                false => press("Tab"),
            };
            let mut rx = window.call(first);
            assert!(window.reply(&mut rx).starts_with("approval_pending"));
            window.worker.park_reply_after = Duration::from_secs(45);
            window.worker.answer(answer);
            window.frames(50);
            let mut rx = window.call(Request::Click { id: id.clone() });
            let said = window.reply(&mut rx);
            // (Another call: the agent has moved on.)
            let code = if same { "page_changed" } else { "ok" };
            assert!(said.starts_with(code), "{answer:?}: {said}");
            assert_eq!(said.contains("Paid"), !same, "{answer:?}: {said}");
            // Now it has seen that.
            let mut rx = window.call(Request::Click { id });
            let said = window.reply(&mut rx);
            assert!(said.contains("Paid"), "{answer:?}: {said}");
        }
    }
}

#[test]
fn a_call_that_missed_a_card_gets_the_page_first_whatever_came_between() {
    let page = "<p id=p>One</p><iframe name=t src='/in'></iframe>
        <form id=f method=post action='/order' target=t></form>
        <button onclick=\"document.getElementById('p').textContent = 'Paid'\">Pay</button>
        <script>setTimeout(() => document.getElementById('f').submit(), 800)</script>";
    // (`held`: beside a call that still waits.)
    for how in ["away", "pause", "observe", "press", "held", "paused then"] {
        let (base, _) = serve(Box::leak(Box::new([("/", page), ("/in", ""), DONE])));
        let mut window = Window::on(&base);
        let id = window.id("Pay");
        window.own_card();
        let mut waits = (how == "held").then(|| window.call(observe()));
        let pending = |window: &mut Window, request, code: &str| {
            window.worker.park_reply_after = Duration::ZERO;
            let mut rx = window.call(request);
            let said = window.reply(&mut rx);
            assert!(said.starts_with(code), "{how}: {said}");
            window.worker.park_reply_after = Duration::from_secs(45);
        };
        let pay = || Request::Click { id: id.clone() };
        if how == "held" {
            // (The other waits on.)
            let said = window.call(pay()).try_recv().map(text);
            assert!(said.unwrap().starts_with("approval_pending"));
        } else {
            pending(&mut window, pay(), "approval_pending");
        }
        match how {
            "observe" => pending(&mut window, observe(), "approval_pending"),
            "press" => pending(&mut window, press("Tab"), "approval_pending"),
            _ => {}
        }
        window.worker.answer(Answer::Approve);
        if how == "paused then" {
            window.worker.pause();
            pending(&mut window, pay(), "paused");
            window.worker.resume();
        }
        if let Some(rx) = &mut waits {
            // (What it saw is after the answer: the agent knows the page.)
            assert!(window.reply(rx).starts_with("ok"));
        }
        window.frames(50);
        match how {
            "away" => window.key(TabKey::New),
            "pause" => window.worker.pause(),
            _ => {}
        }
        let mut rx = window.call(pay());
        window.frames(50);
        match how {
            "away" => window.key(TabKey::Nth(1)),
            "pause" => window.worker.resume(),
            _ => {}
        }
        let said = window.reply(&mut rx);
        let seen = how == "held";
        let code = if seen { "ok" } else { "page_changed" };
        assert!(said.starts_with(code), "{how}: {said}");
        assert_eq!(said.contains("Paid"), seen, "{how}: {said}");
        // Now it has seen that.
        let mut rx = window.call(pay());
        let said = window.reply(&mut rx);
        assert!(said.contains("Paid"), "{how}: {said}");
    }
}

#[test]
fn what_went_out_is_seen_first_though_another_card_was_refused_since() {
    let page = "<p id=p>One</p><iframe name=t src='/in'></iframe>
        <form id=f method=post target=t></form>
        <button onclick=\"document.getElementById('p').textContent = 'Paid'\">Pay</button>
        <script>let n = 0; setInterval(() => { const f = document.getElementById('f');
            f.action = '/ping?n=' + n++; f.submit() }, 700)</script>";
    for paused in [false, true] {
        let (base, _) = serve(Box::leak(Box::new([("/", page), ("/in", "<p>In</p>")])));
        let mut window = Window::on(&base);
        let id = window.id("Pay");
        let pay = || Request::Click { id: id.clone() };
        let card = |window: &mut Window| {
            window.until("card", |window| window.worker.asks_alone());
            window.frames(1_050);
        };
        card(&mut window);
        let mut rx = window.call(pay());
        window.worker.answer(Answer::Deny);
        assert!(window.reply(&mut rx).starts_with("page_changed"));
        // The agent has seen the page once. Now one goes out, and one doesn't.
        card(&mut window);
        let mut waits = window.call(pay());
        if paused {
            window.worker.pause();
        } else {
            window.worker.park_reply_after = Duration::ZERO;
            let said = window.reply(&mut waits);
            assert!(said.starts_with("approval_pending"), "{said}");
            window.worker.park_reply_after = Duration::from_secs(45);
        }
        window.worker.answer(Answer::Approve);
        card(&mut window);
        window.worker.answer(Answer::Deny);
        if paused {
            window.worker.resume();
        } else {
            waits = window.call(pay());
        }
        let said = window.reply(&mut waits);
        assert!(said.starts_with("page_changed"), "{paused}: {said}");
        assert!(!said.contains("Paid"), "{paused}: {said}");
    }
}

#[test]
fn a_page_that_reached_nobody_is_shown_again() {
    let page = "<p id=p>One</p><iframe name=t src='/in'></iframe>
        <form id=f method=post action='/ping' target=t></form>
        <button onclick=\"document.getElementById('p').textContent = 'Paid'\">Pay</button><script>
        setTimeout(() => document.getElementById('f').submit(), 700);
        setTimeout(() => fetch('/slow').then(() =>
            document.getElementById('p').textContent = 'Changed'), 1500)</script>";
    let (base, seen) = serve(Box::leak(Box::new([
        ("/", page),
        ("/in", ""),
        ("/slow|2000", "x"),
    ])));
    let mut window = Window::on(&base);
    let id = window.id("Pay");
    window.until("card", |window| window.worker.asks_alone());
    let rx = window.call(Request::Click { id: id.clone() });
    window.until_slow(&seen);
    window.frames(400);
    // Its client leaves while the page is waited for.
    let gone = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(rx);
    });
    window.worker.answer(Answer::Deny);
    gone.join().unwrap();
    let mut rx = window.call(Request::Click { id });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("page_changed"), "{said}");
    assert!(said.contains("Changed") && !said.contains("Paid"), "{said}");
}

#[test]
fn what_a_page_sends_another_tab_on_its_own_card_is_told_there() {
    const HOME: &str = "<p>One</p><form id=f method=post action='/order' target=two></form>
        <button onclick=\"window.open('/two', 'two');
            setTimeout(() => document.getElementById('f').submit(), 2500)\">Go</button>";
    let pages = [
        ("/", HOME),
        ("/two", "<p>Two</p>"),
        ("/order|400", "<p>Ordered</p>"),
    ];
    let (base, asked) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.until("card", |window| window.worker.asks_alone());
    let to_it = &mut WindowInput::default();
    window.worker.browser().show_agent_tab(to_it);
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    window.key(TabKey::Nth(2));
    window.frames(1_000);
    assert_eq!(sent(&asked), 1);
    let said = window.look();
    assert!(said.contains("a script loaded a new page"), "{said}");
}

#[test]
fn a_crash_behind_with_a_card_of_its_own_leaves_the_tab_in_use_alone() {
    let two = format!(
        "<p id=p>Two</p><form id=f method=post action='/order'></form><script>
            setTimeout(() => document.getElementById('f').submit(), 1500);
            setTimeout(() => document.getElementById('p').textContent = '{}', 4000)</script>",
        crashing_text()
    );
    let (base, asked) = serve(Box::leak(Box::new([
        (
            "/",
            "<p>One</p><button onclick=\"this.textContent = 'Pressed'\">Press</button>",
        ),
        ("/two", &*two.leak()),
    ])));
    let mut window = Window::with_fonts(&base, true);
    let url = format!("{base}/two");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    window.reply(&mut rx);
    window.select(1);
    let id = window.id("Press");
    window.until("card", |window| window.worker.asks_alone());
    window.frames(4_500);
    let mut rx = window.call(Request::Click { id: id.clone() });
    let said = window.reply(&mut rx);
    assert!(said.contains("The tab you are in is as it was"), "{said}");
    let mut rx = window.call(Request::Click { id });
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Pressed"), "{said}");
    assert_eq!(sent(&asked), 0);
}

#[test]
fn what_a_page_was_refused_around_its_card_is_told_once() {
    // Twice behind, or before their eyes: before the card, and under it.
    for (out, order, looks) in [(600, 1600, false), (1500, 2200, true), (2200, 1500, true)] {
        let two = format!(
            "<p>Two</p><iframe name=a src='/in'></iframe><iframe name=b src='/in'></iframe>
            <form id=x target=a method=post action='http://localhost:9/out'></form>
            <form id=f target=b method=post action='/order'></form><script>
            const sends = (id, at) =>
                setTimeout(() => document.getElementById(id).submit(), at);
            sends('x', {out}); sends('f', {order}); sends('x', 4500); sends('f', 5500);</script>"
        );
        let pages = [
            ("/", "<p>Work</p>"),
            ("/two", &*two.leak()),
            ("/in", "<p>In</p>"),
            DONE,
        ];
        let (base, asked) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        window.worker.set_allow_origins(vec![base.clone()]);
        let url = format!("{base}/two");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        window.reply(&mut rx);
        window.key(TabKey::Nth(1));
        let mut rx = window.call(observe());
        window.reply(&mut rx);
        for times in 1..=if looks { 1 } else { 2 } {
            if looks {
                window.key(TabKey::Nth(2));
            }
            let end = Instant::now() + Duration::from_secs(15);
            while window.worker.waiting().is_none() && Instant::now() < end {
                window.frames(10);
            }
            window.key(TabKey::Nth(2));
            window.frames(1_100);
            window.worker.answer(Answer::Approve);
            window.frames(200);
            assert_eq!(sent(&asked), times);
            window.key(TabKey::Nth(1));
        }
        let mut rx = window.call(press("Tab"));
        let said = window.reply(&mut rx);
        assert_eq!(said.matches("was refused").count(), 1, "{out}: {said}");
    }
}
