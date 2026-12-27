// The person gives the agent an address of theirs (docs/tabs.md
// "에이전트와 안전"): the address, and nothing of the tab. (`Window`.)

use mb_page::state::HandOver;

use super::*;

impl Window {
    pub(super) fn hand_over(&mut self) -> bool {
        let done = self.worker.browser().hand_over(&mut WindowInput::default());
        self.frames(200);
        done
    }

    fn may(&mut self) -> Option<Result<(), HandOver>> {
        self.worker.browser().may_hand_over()
    }
}

const MINE: &str = "<p id=p>Mine</p><script>
    document.getElementById('p').textContent = 'who ' + document.cookie;
    document.cookie = 'who=person';</script>";

#[test]
fn an_address_opens_in_a_tab_of_the_agents() {
    let (base, asked) = serve(&[("/", "<p>Work</p>"), ("/mine", MINE)]);
    let mut window = Window::on(&base);
    assert_eq!(window.may(), None, "this one is the agent's");
    window.key(TabKey::New);
    assert_eq!(window.may(), Some(Err(HandOver::Nothing)));
    window.enter(&format!("{base}/mine"));
    assert_eq!(window.may(), Some(Ok(())));
    assert!(window.hand_over());
    // It is in front, the person's is there still, and the agent works in it.
    assert!(window.worker.browser().shows_agent());
    assert_eq!(window.tab_count(), 3);
    assert_eq!(window.agents_page(), "/mine");
    let mine = asked.lock().unwrap();
    assert_eq!(mine.iter().filter(|path| *path == "/mine").count(), 2);
    drop(mine);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains("you are in tab t2 now"), "{said}");
    assert!(!said.contains("who=person"), "{said}");
}

#[test]
fn the_persons_word_goes_before_a_refusal_but_not_the_allowed_sites() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), ("/mine", MINE)]);
    let other = base.replace("127.0.0.1", "localhost");
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    // Another site than the agent's: no card for what they ask for.
    window.enter(&format!("{other}/mine"));
    assert!(window.hand_over());
    assert!(window.worker.waiting().is_none());
    assert_eq!(window.agents_page(), "/mine");
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{other}/mine"));
    assert_eq!(window.may(), Some(Err(HandOver::Outside)));
    assert!(!window.hand_over());
    assert_eq!(window.tab_count(), 2);
}

#[test]
fn an_address_that_leads_out_of_the_allowed_sites_opens_no_tab() {
    // (Its page calls itself by an address that leads elsewhere.)
    const PAGE: &str = "<p>Mine</p><script>history.replaceState(null, '', '/out');</script>";
    let (base, _) = serve(&[
        ("/", "<p>Work</p>"),
        ("/mine", PAGE),
        ("/out", ">http://localhost:1/x"),
    ]);
    // With no list it goes there: they asked for it.
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frames(300);
    assert_eq!(window.tab_count(), 3);
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frames(300);
    assert_eq!(window.tab_count(), 2);
    assert!(!window.worker.browser().shows_agent());
    let status = window.worker.browser().front_status().to_string();
    assert_eq!(status, "the agent may not go there");
    // It is none of the agent's doing.
    window.key(TabKey::Nth(1));
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(
        said.starts_with("ok") && !said.contains("localhost"),
        "{said}"
    );
}

#[test]
fn an_address_that_came_is_no_longer_theirs_to_go_back_from() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), ("/mine", MINE)]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    // None of the agent's opened it.
    let tabs = window.worker.browser().start_tabs();
    assert_eq!(tabs.open[1].opener, None);
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    // The agent closes it: the person stays with the agent.
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    assert!(window.reply(&mut rx).starts_with("ok"));
    window.frames(50);
    assert!(window.worker.browser().shows_agent());
    assert_eq!(window.agents_page(), "/");
    let status = window.worker.browser().front_status().to_string();
    assert!(!status.contains("may not go there"), "{status}");
}

#[test]
fn without_a_tab_it_opens_none_either() {
    const PAGE: &str = "<p>Mine</p><script>history.replaceState(null, '', '/out');</script>";
    let (base, _) = serve(&[
        ("/", "<p>Work</p>"),
        ("/mine", PAGE),
        ("/out", ">http://localhost:1/x"),
    ]);
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(window.hand_over());
    window.frames(300);
    // The person is where they were, and the agent without a tab.
    assert_eq!(window.tab_count(), 1);
    assert!(!window.worker.has_tab() && !window.worker.browser().shows_agent());
    let status = window.worker.browser().front_status().to_string();
    assert_eq!(status, "the agent may not go there");
}

#[test]
fn an_address_refused_while_the_person_is_elsewhere_is_over_too() {
    const PAGE: &str = "<p>Mine</p><script>history.replaceState(null, '', '/out');</script>";
    for none in [true, false] {
        let (base, _) = serve(&[
            ("/", "<p>Work</p>"),
            ("/mine", PAGE),
            ("/out|300", ">http://localhost:1/x"),
            ("/n", "<p>N</p>"),
        ]);
        let mut window = Window::on(&base);
        window.worker.set_allow_origins(vec![base.clone()]);
        window.key(TabKey::New);
        window.enter(&format!("{base}/mine"));
        window.key(TabKey::New);
        if none {
            window.key(TabKey::Nth(1));
            window.key(TabKey::Close);
        }
        window.key(TabKey::Nth(if none { 1 } else { 2 }));
        window.frame();
        let tabs = window.tab_count();
        assert!(window.hand_over());
        assert_eq!(window.tab_count(), tabs + 1);
        // They look at their other tab meanwhile, and stay there.
        let theirs = if none { 2 } else { 3 };
        window.key(TabKey::Nth(theirs));
        window.frames(800);
        let status = window.worker.browser().front_status().to_string();
        assert_eq!(status, "the agent may not go there");
        assert_eq!(window.tab_count(), tabs);
        assert_eq!(window.worker.has_tab(), !none);
        assert!(!window.worker.browser().shows_agent());
        // Nor is anything left of it for later.
        let url = format!("{base}/n");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        window.frame();
        if none {
            window.key(TabKey::Nth(3));
        } else {
            window.key(TabKey::Nth(1));
        }
        assert!(window.reply(&mut rx).starts_with("ok"));
        window.frames(50);
        assert!(window.worker.browser().shows_agent());
        let status = window.worker.browser().front_status().to_string();
        assert!(!status.contains("may not go there"), "{status}");
    }
}

#[test]
fn two_addresses_that_are_both_refused_leave_no_tab() {
    const PAGE: &str = "<p>Mine</p><script>history.replaceState(null, '', '/out');</script>";
    let (base, _) = serve(&[
        ("/", "<p>Work</p>"),
        ("/mine", PAGE),
        ("/out|400", ">http://localhost:1/x"),
    ]);
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(window.hand_over());
    // (Again, before the first is there.)
    window.key(TabKey::Nth(1));
    window.frame();
    assert!(window.hand_over());
    window.frames(1_200);
    assert_eq!(window.tab_count(), 1);
    assert!(!window.worker.has_tab() && !window.worker.browser().shows_agent());
    let status = window.worker.browser().front_status().to_string();
    assert_eq!(status, "the agent may not go there");
}

#[test]
fn an_address_handed_into_an_empty_tab_the_agent_saw_is_the_persons_doing() {
    let (base, _) = serve(&[
        ("/", "<p>Work</p>"),
        ("/mine", "<p>Mine</p>"),
        ("/n", "<p>N</p>"),
    ]);
    let mut window = Window::on(&base);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    window.worker.park_reply_after = Duration::ZERO;
    let url = format!("{base}/n");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    window.reply(&mut rx); // person_away
    window.worker.park_reply_after = Duration::from_secs(45);
    window.key(TabKey::Nth(2));
    window.frames(50);
    let mut rx = window.call(observe());
    window.reply(&mut rx); // url: (none)
    window.key(TabKey::Nth(1));
    window.frames(50);
    assert!(window.hand_over());
    window.frames(200);
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(!said.contains("a script loaded"), "{said}");
    assert!(said.contains("the person used the window"), "{said}");
}

#[test]
fn a_slow_address_handed_over_stays_the_persons_doing() {
    let (base, _) = serve(&[("/", "<p>Work</p>"), ("/mine|1500", "<p>Mine</p>")]);
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(200);
    });
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.frames(1_800);
    assert!(window.hand_over());
    window.frames(50);
    // (Calls come and go while it is on its way.)
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    window.frames(1_800);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 2 }));
    let said = window.reply(&mut rx);
    assert!(said.contains("Mine"), "{said}");
    assert!(said.contains("the person used the window"), "{said}");
}

/// A page of the person's whose address is `/out` by now.
const MINE_AT_OUT: &str = "<p>Mine</p><script>history.replaceState(null, '', '/out')</script>";

/// The agent has no tab, and gets one for an address that is redirected, after
/// `ms`, to where it may not go. `settle`: how long a call waits for a page.
fn gets_one_that_is_refused(ms: u64, settle: u64) -> (Window, String, Arc<Mutex<Vec<String>>>) {
    gets_one_for(ms, settle, ">http://localhost:1/x")
}

/// As above, for an address that gives `page`.
fn gets_one_for(
    ms: u64,
    settle: u64,
    page: &'static str,
) -> (Window, String, Arc<Mutex<Vec<String>>>) {
    let out: &'static str = format!("/out|{ms}").leak();
    let (base, asked) = serve(Box::leak(Box::new([
        ("/", "<p>Work</p>"),
        ("/mine", MINE_AT_OUT),
        (out, page),
        ("/n", "<p>New</p>"),
        ("/order", "<p>Ordered</p>"),
    ])));
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(settle);
        // (That needs real fonts.)
        agent.system_fonts = page.contains(&crashing_text());
    });
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frame();
    assert!(window.hand_over());
    window.frame();
    (window, base, asked)
}

#[test]
fn a_refused_address_closes_its_tab_only_after_the_call_that_runs() {
    let looks = [
        observe(),
        Request::Screenshot,
        Request::Tabs(TabsAction::List),
        Request::Tabs(TabsAction::Select { tab: 2 }),
    ];
    for request in looks {
        let (mut window, ..) = gets_one_that_is_refused(600, 5_000);
        let mut rx = window.call(request.clone());
        // It has that tab still, and the person is in it.
        assert!(window.worker.has_tab() && !window.worker.away_now());
        if !matches!(request, Request::Screenshot) {
            let said = window.reply(&mut rx);
            assert!(said.starts_with("ok") && !said.contains("no tab"), "{said}");
        }
        window.frame();
        assert!(!window.worker.has_tab() && window.worker.away_now());
        let mut rx = window.call(press("Tab"));
        let said = window.reply(&mut rx);
        assert!(said.starts_with("tab_closed"), "{request:?}: {said}");
        assert!(!said.contains("person closed your tab t2"), "{said}");
    }
}

#[test]
fn an_open_where_the_address_was_refused_opens_there() {
    // (A page that takes longer than a call waits is refused in the call.)
    for (ms, settle) in [(600, 5_000), (600, 200)] {
        let (mut window, base, _) = gets_one_that_is_refused(ms, settle);
        let url = format!("{base}/n");
        let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
        assert!(!window.worker.away_now());
        let said = window.reply(&mut rx);
        assert!(said.starts_with("ok"), "{said}");
        window.frames(1_000);
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(said.starts_with("ok") && said.contains("New"), "{said}");
    }
}

#[test]
fn an_agent_with_another_tab_does_not_go_on_there_when_an_address_is_refused() {
    let (base, asked) = serve(&[
        ("/", "<p>Work</p>"),
        ("/out|600", ">http://localhost:1/x"),
        ("/n", "<p>New</p>"),
        ("/mine", MINE_AT_OUT),
    ]);
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frame();
    let mut seen = window.call(observe());
    window.reply(&mut seen);
    // The person is back in their own tab by the next call: that waits.
    window.frames(50);
    assert!(window.worker.away_now());
    let url = format!("{base}/n");
    let mut rx = window.call(Request::Tabs(TabsAction::Open { url }));
    window.frames(200);
    assert!(rx.try_recv().is_err());
    assert!(!asked.lock().unwrap().iter().any(|line| line == "/n"));
}

#[test]
fn a_crash_in_the_tab_it_was_given_is_told() {
    let bad: &'static str = format!("<p>{}</p>", crashing_text()).leak();
    for request in [observe(), press("Tab"), Request::Tabs(TabsAction::List)] {
        let (mut window, ..) = gets_one_for(400, 5_000, bad);
        let mut rx = window.call(request);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("engine_crashed"), "{said}");
    }
}

#[test]
fn a_wait_in_the_tab_it_was_given_holds_neither_the_window_nor_a_card() {
    let sends = "<p>Out</p><form method=post action='/order'></form>\
                 <script>document.forms[0].submit()</script>";
    let (mut window, ..) = gets_one_for(900, 300, sends);
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("settled: false"));
    let start = Instant::now();
    let mut rx = window.call(Request::WaitFor {
        text: Some("Ordered".into()),
        id: None,
        timeout_ms: 20_000,
    });
    assert!(start.elapsed() < Duration::from_millis(200));
    window.frames(1_000);
    assert!(window.worker.waiting().is_some(), "no card yet");
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Ordered"), "{said}");
}

#[test]
fn a_refused_address_in_the_last_tab_leaves_the_window_open() {
    let (mut window, ..) = gets_one_that_is_refused(300, 5_000);
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    assert_eq!(window.tab_count(), 1);
    let ended = Instant::now() + Duration::from_millis(600);
    while Instant::now() < ended {
        let mut input = WindowInput::default();
        assert!(!window.worker.browser().route(&mut input).close_window);
        window.frame();
    }
    assert!(window.worker.has_tab() && window.tab_count() == 1);
    // (An empty one it can use.)
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).starts_with("ok"));
}

/// The agent has a tab, and gets another for an address that is refused.
fn gets_another_that_is_refused(settle: u64) -> (Window, String, Arc<Mutex<Vec<String>>>) {
    let (base, asked) = serve(&[
        ("/", "<p>Work</p>"),
        ("/mine", MINE_AT_OUT),
        ("/out|900", ">http://localhost:1/x"),
        ("/n", "<p>New</p>"),
    ]);
    let mut window = Window::with(&base, |agent| {
        agent.settle_timeout = Duration::from_millis(settle);
    });
    let other = base.replace("127.0.0.1", "localhost");
    window
        .worker
        .set_allow_origins(vec![base.clone(), other.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frame();
    (window, other, asked)
}

#[test]
fn a_card_about_where_a_refused_tab_goes_on_to_keeps_it() {
    for answer in [Answer::Approve, Answer::Deny] {
        let (mut window, other, _) = gets_another_that_is_refused(300);
        // (Till it is refused, and nothing is drawn yet.)
        for _ in 0..4 {
            let mut rx = window.call(observe());
            window.reply(&mut rx);
        }
        let url = format!("{other}/n");
        let mut rx = window.call(Request::Navigate { url });
        assert!(window.worker.waiting().is_some());
        window.frames(1_100);
        assert!(window.worker.waiting().is_some() && !window.worker.away_now());
        window.worker.answer(answer);
        let said = window.reply(&mut rx);
        window.frames(50);
        let stays = answer == Answer::Approve;
        assert_eq!(said.starts_with("ok"), stays, "{said}");
        assert_eq!(!window.worker.away_now(), stays);
    }
}

#[test]
fn a_call_that_closes_a_refused_tab_leaves_the_person_with_the_agent() {
    let (mut window, ..) = gets_another_that_is_refused(5_000);
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert!(!window.worker.away_now());
}

#[test]
fn the_window_comes_back_for_a_refused_tab_at_once() {
    let (mut window, ..) = gets_another_that_is_refused(5_000);
    let ended = Instant::now() + Duration::from_millis(3_000);
    while !window
        .worker
        .browser()
        .state()
        .status_text
        .contains("policy")
    {
        assert!(Instant::now() < ended);
        window.frame();
    }
    let next = window.shown.as_ref().and_then(|shown| shown.next);
    assert_eq!(next, Some(Duration::ZERO));
    window.frame();
    assert!(window.worker.away_now());
}

#[test]
fn a_step_the_person_took_over_in_a_refused_tab_keeps_it() {
    let (mut window, other, _) = gets_another_that_is_refused(5_000);
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    let url = format!("{other}/n");
    let _rx = window.call(Request::Navigate { url });
    window.frames(1_100);
    window.worker.answer(Answer::TakeOver);
    window.frames(1_100);
    assert!(window.worker.person_has_step() && !window.worker.away_now());
    window.worker.answer(Answer::HandBack);
    window.frames(50);
    assert!(window.worker.away_now(), "it closes when that is over");
}

#[test]
fn what_is_composed_in_a_refused_tab_is_not_for_the_persons_page() {
    use mb_page::input::ImeEvent;
    let field = "<input id=q><p id=p>none</p>\
        <script>history.replaceState(null, '', '/out'); q = document.getElementById('q');
        q.focus(); q.addEventListener('input', () => {
            document.getElementById('p').textContent = 'got ' + q.value; });</script>";
    let (base, _) = serve(Box::leak(Box::new([
        ("/", "<p>Work</p>"),
        ("/mine", field),
        ("/out|600", ">http://localhost:1/x"),
    ])));
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frame();
    let ime = |ime| WindowInput {
        ime,
        ..WindowInput::default()
    };
    window.input(WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    });
    window.input(ime(vec![ImeEvent::Preedit("하".into(), None)]));
    let refused = |window: &mut Window| {
        let page = window.worker.browser().state();
        page.status_text.contains("policy")
    };
    while !refused(&mut window) {
        window.frame();
    }
    window.input(ime(vec![
        ImeEvent::Preedit(String::new(), None),
        ImeEvent::Commit("하".into()),
    ]));
    assert!(window.worker.away_now());
    let clock = window.opened.elapsed().as_millis() as u64;
    let frame = window
        .worker
        .browser()
        .window_frame(&WindowInput::default(), clock);
    let shows = |word: &str| {
        frame.commands.iter().any(|command| {
            matches!(command, mb_page::render::DisplayCommand::Text(text) if text.text.contains(word))
        })
    };
    assert!(shows("none") && !shows("got"));
}

#[test]
fn keys_meant_for_a_refused_tab_do_nothing_in_the_persons() {
    let form = "<form action='/sent'><input id=q name=q></form>\
        <script>history.replaceState(null, '', '/out');
        document.getElementById('q').focus();</script>";
    let (base, asked) = serve(Box::leak(Box::new([
        ("/", "<p>Work</p>"),
        ("/mine", form),
        ("/out|600", ">http://localhost:1/x"),
        ("/sent", "<p>Sent</p>"),
    ])));
    let mut window = Window::on(&base);
    window.worker.set_allow_origins(vec![base.clone()]);
    window.key(TabKey::New);
    window.enter(&format!("{base}/mine"));
    assert!(window.hand_over());
    window.frame();
    window.input(WindowInput {
        focus_address_bar: true,
        ..WindowInput::default()
    });
    // (They type on while the window stands still.)
    let _rx = window.call(observe());
    assert!(!window.worker.away_now());
    let came = Some(Instant::now());
    std::thread::sleep(Duration::from_millis(5));
    window.input(WindowInput {
        typed: "secret".into(),
        enter_pressed: true,
        came,
        ..WindowInput::default()
    });
    assert!(window.worker.away_now());
    // (More of it came before the window showed the other.)
    window.input(WindowInput {
        typed: "ret".into(),
        enter_pressed: true,
        came,
        ..WindowInput::default()
    });
    window.frames(300);
    let asked = asked.lock().unwrap();
    assert!(
        !asked.iter().any(|line| line.contains("/sent")),
        "{asked:?}"
    );
}

#[test]
fn a_shortcut_meant_for_a_refused_tab_leaves_the_persons_open() {
    let (mut window, ..) = gets_another_that_is_refused(5_000);
    let refused = |window: &mut Window| {
        let page = window.worker.browser().state();
        page.status_text.contains("policy")
    };
    while !refused(&mut window) {
        window.frame();
    }
    let came = Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    window.frame();
    assert!(window.worker.away_now() && window.tab_count() == 2);
    window.input(WindowInput {
        tab_key: Some(TabKey::Close),
        came: Some(came),
        ..WindowInput::default()
    });
    assert_eq!(window.tab_count(), 2);
}
