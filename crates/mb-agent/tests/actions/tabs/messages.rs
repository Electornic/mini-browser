// What a popup gives back to the page that opened it (docs/tabs.md "팝업이
// 결과를 돌려주는 길"), as an agent without a window sees it.

use super::*;

/// A page that opens `/login` of another origin, and does `heard` with what
/// that says.
fn home(heard: &str) -> String {
    format!(
        "<p id=p>Nobody</p><form id=pay method=post action=/paid></form>
         <button onclick=\"window.w = window.open('$other/login')\">Go</button>
         <script>window.addEventListener('message', e => {{ {heard} }})</script>"
    )
}

const SHOWS: &str = "document.getElementById('p').textContent = 'Hello ' + e.data.name";

/// A page that says who it is at a press, and does `then`.
fn login(then: &str) -> String {
    format!(
        "<button onclick=\"opener.postMessage({{ name: 'Kim' }}, '*'); {then}\">Sign in</button>"
    )
}

#[test]
fn what_a_popup_said_is_in_the_result_of_the_press_that_closed_it() {
    let (home, login) = (home(SHOWS), login("window.close()"));
    let pages = serve(&[("/", &home), ("/login", &login)]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let popup = b.click(button(&seen)).unwrap();
    assert_eq!(tabs(&popup), "tabs: t1 / · t2 (this one)");
    let now = b.click(find(&popup, Role::Button, "Sign in")).unwrap();
    assert!(now.to_text().contains("Hello Kim"), "{}", now.to_text());
    assert_eq!(now.settled, Some(true));
    assert_eq!(tabs(&now), "one tab");
    assert!(notes(&now).contains("t2"), "{}", notes(&now));
    // What pages say to each other is theirs, not the browser's word.
    let (trusted, _) = now.to_blocks();
    assert!(!trusted.contains("Kim"), "{trusted}");
}

#[test]
fn a_popup_behind_is_heard_while_the_agent_waits() {
    let home = home(SHOWS);
    let login = "<script>setTimeout(() => {
        opener.postMessage({ name: 'Kim' }, '*'); window.close() }, 3000)</script>";
    let pages = serve(&[("/", &home), ("/login", login)]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(button(&seen)).unwrap();
    b.select_tab(1).unwrap();
    let wait = Duration::from_secs(10);
    let now = b.wait_for(WaitCondition::Text("Hello Kim".into()), wait);
    assert_eq!(tabs(&now.unwrap()), "one tab");
}

#[test]
fn a_form_sent_for_what_a_popup_said_asks_as_any_script_does() {
    let home = home("document.getElementById('pay').submit()").replace("$other", "");
    // Also from a popup that stays.
    for then in ["window.close()", ""] {
        let login = login(then);
        let site = [("/", &*home), ("/login", &*login), ("/paid", "<p>Paid</p>")];
        for approve in [ApproveMode::Deny, ApproveMode::Ask] {
            let pages = serve(&site);
            let (mut b, seen) = pages.open(approve);
            let popup = b.click(button(&seen)).unwrap();
            let pressed = b.click(find(&popup, Role::Button, "Sign in"));
            let error = pressed.unwrap_err();
            assert_eq!(pages.asked("POST /paid"), 0);
            if approve == ApproveMode::Deny {
                assert_eq!(error.code(), "approval_denied", "{then:?}");
                continue;
            }
            assert_eq!(error.code(), "approval_pending", "{then:?}");
            let paid = b.resolve_approval(true).unwrap();
            assert_eq!(pages.asked("POST /paid"), 1, "{then:?}");
            let paid = match then {
                "" => b.select_tab(1).unwrap(),
                _ => paid,
            };
            assert!(paid.to_text().contains("Paid"), "{}", paid.to_text());
        }
    }
}

#[test]
fn a_popup_sends_the_page_that_opened_it_on_by_its_name() {
    let home = "<button onclick=\"name = 'shop'; window.open('/pop')\">Go</button>";
    let pop = "<form action=/done target=shop id=f></form>
        <button onclick=\"document.getElementById('f').submit(); window.close()\">Pay</button>";
    let pages = serve(&[("/", home), ("/pop", pop), ("/done", "<p>Thanks</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let popup = b.click(button(&seen)).unwrap();
    let done = b.click(find(&popup, Role::Button, "Pay")).unwrap();
    assert!(done.to_text().contains("Thanks"), "{}", done.to_text());
    assert_eq!(tabs(&done), "one tab");
    // One that is to be asked about goes with the popup, and the agent is told.
    let pop = pop.replace("<form", "<form method=post");
    let pages = serve(&[("/", home), ("/pop", &pop), ("/done", "<p>Thanks</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let popup = b.click(button(&seen)).unwrap();
    let kept = b.click(find(&popup, Role::Button, "Pay")).unwrap();
    assert_eq!(
        (tabs(&kept), pages.asked("POST /done")),
        ("one tab".into(), 0)
    );
    let told = kept.to_text();
    assert!(
        told.contains("not sent") && told.contains("/done"),
        "{told}"
    );
}

#[test]
fn pages_that_answer_each_other_forever_never_settle() {
    let answer = "<p id=p>0</p><script>let n = 0; onmessage = e => {
        document.getElementById('p').textContent = `Heard ${++n}.`; e.source.postMessage(0, '*') }";
    let home = format!("{answer}</script><button onclick=\"window.open('/b')\">Go</button>");
    let other = format!("{answer}; opener.postMessage(0, '*')</script>");
    let run = |ms: u64| {
        let slow = format!("/b|{ms}");
        let pages = serve(&[("/", &home), (&slow, &other)]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        let popup = b.click(button(&seen)).unwrap();
        assert_eq!(popup.settled, Some(false));
        // (There and back 64 times.)
        assert!(popup.to_text().contains("Heard 64."), "{}", popup.to_text());
        let back = b.select_tab(1).unwrap();
        assert_eq!(back.settled, Some(false));
        (popup.to_text() + &back.to_text()).replace(&pages.base, "")
    };
    assert_eq!(run(0), run(150));
}

#[test]
fn a_popup_that_talks_for_a_while_settles() {
    let home = home(
        "if (e.data.name) w.postMessage(5, '*'); else if (e.data) { \
         document.getElementById('p').textContent += e.data; w.postMessage(e.data - 1, '*') }",
    );
    let login = "<script>onmessage = e => opener.postMessage(e.data, '*');
        opener.postMessage({ name: 'Kim' }, '*')</script>";
    let pages = serve(&[("/", &home), ("/login", login)]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let popup = b.click(button(&seen)).unwrap();
    assert_eq!(popup.settled, Some(true));
    let back = b.select_tab(1).unwrap();
    assert!(back.to_text().contains("Nobody54321"), "{}", back.to_text());
}

#[test]
fn a_wait_whose_popup_ended_tells_what_was_refused_of_its_result() {
    let home = home("document.getElementById('pay').submit()").replace("$other", "");
    let login = "<script>setTimeout(() => {
        opener.postMessage('paid', '*'); window.close() }, 1500)</script>";
    let pages = serve(&[("/", &*home), ("/login", login)]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(button(&seen)).unwrap();
    let wait = Duration::from_secs(10);
    let left = b.wait_for(WaitCondition::Text("Paid".into()), wait);
    let Err(AgentError::OtherTab { observation, .. }) = left else {
        panic!("{left:?}");
    };
    let told = "meanwhile a navigation in tab t1 was refused";
    assert!(notes(&observation).contains(told), "{observation:?}");
    assert_eq!(pages.asked("POST /paid"), 0);
}

/// Its button opens `/pop`, which it takes for a refusal when it finds that
/// closed and has heard nothing.
const LOGIN: &str = "<p id=p>-</p><button onclick=\"window.w = window.open('/pop', 'pop');
    const t = setInterval(() => { if (w.closed) { clearInterval(t); log('cancelled') } }, 10);
    window.done = () => clearInterval(t)\">Go</button><script>
    window.log = s => { document.getElementById('p').textContent += ' ' + s };
    window.onmessage = e => { if (e.data == 'token') done(); log(e.data) }</script>";

#[test]
fn a_popup_that_ends_by_itself_is_heard_before_it_is_closed() {
    for says in ["", "opener.postMessage('loading', '*');"] {
        let pop = format!(
            "<p>Pop</p><script>{says} setTimeout(() => {{
                opener.postMessage('token', '*'); window.close() }}, 40)</script>"
        );
        let pages = serve(&[("/", LOGIN), ("/pop", &pop)]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        let now = b.click(button(&seen)).unwrap().to_text();
        assert!(now.contains("token") && !now.contains("cancelled"), "{now}");
    }
}

#[test]
fn what_a_page_does_about_a_popup_is_asked_whenever_it_hears() {
    // Around the second at which a tab behind has its turn.
    for at in (940..1000).step_by(10) {
        let home = "<form id=pay method=post action=/paid></form>
            <button onclick=\"window.open('/pop', 'pop')\">Go</button><script>
            window.onmessage = e => document.getElementById('pay').submit()</script>";
        let pop = format!(
            "<p id=n>0</p><button onclick=\"const end = Date.now() + {at};
             const tick = () => {{ document.getElementById('n').textContent = Date.now();
                 if (Date.now() >= end) opener.postMessage('paid', '*');
                 else setTimeout(tick, 16) }}; tick()\">Ok</button>"
        );
        let pages = serve(&[("/", home), ("/pop", &pop), ("/paid", "<p>Paid</p>")]);
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        let popup = b.click(button(&seen)).unwrap();
        let asks = b.click(find(&popup, Role::Button, "Ok")).unwrap_err();
        assert_eq!(asks.code(), "approval_pending", "{at}");
    }
}

#[test]
fn a_popup_opened_again_by_another_tab_goes_back_to_that() {
    let page = "<p id=p>-</p><form id=pay method=post action=/paid></form>
        <button onclick=\"window.open('/login', 'login')\">Go</button>
        <button onclick=\"window.open('/b', 'b')\">More</button><script>
        window.onmessage = e => document.getElementById('pay').submit()</script>";
    for then in ["", "window.close()"] {
        let popup =
            format!("<button onclick=\"opener.postMessage('token', '*'); {then}\">Ok</button>");
        let pages = serve(&[("/", page), ("/b", page), ("/login", &popup), ("/paid", "")]);
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        b.click(find(&seen, Role::Button, "More")).unwrap();
        let one = b.select_tab(1).unwrap();
        b.click(button(&one)).unwrap();
        let two = b.select_tab(2).unwrap();
        let popup = b.click(button(&two)).unwrap();
        assert_eq!(tabs(&popup), "tabs: t1 / · t2 /b · t3 (this one)");
        let asks = b.click(find(&popup, Role::Button, "Ok")).unwrap_err();
        assert_eq!(asks.code(), "approval_pending", "{then}");
        if !then.is_empty() {
            assert_eq!(b.tab_number(), 2);
        }
    }
}

#[test]
fn an_empty_popup_opened_again_by_another_tab_waits_for_that() {
    // Each makes a window first, and sends it on when the server has answered.
    let page = "<button onclick=\"window.w = window.open('', 'pay');
            setTimeout(() => { w.location = '/pay' }, WAIT)\">Go</button>
        <button onclick=\"window.open('/b', 'b')\">More</button>";
    let (one, two) = (page.replace("WAIT", "90000"), page.replace("WAIT", "1000"));
    let pages = serve(&[("/", &one), ("/b", &two), ("/pay", "<p>Pay here</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(find(&seen, Role::Button, "More")).unwrap();
    let one = b.select_tab(1).unwrap();
    b.click(button(&one)).unwrap();
    let two = b.select_tab(2).unwrap();
    b.click(button(&two)).unwrap();
    // (As it was when a recording began, too.)
    let was = b.start_tabs();
    assert_eq!(
        (was.open[2].opener, was.open[2].awaits.clone()),
        (Some(2), Some((vec![1, 2], true)))
    );
    let mut again = AgentBrowser::new(AgentConfig::default());
    again.open_start_tabs(&was);
    assert_eq!(again.start_tabs(), was);
    let wait = Duration::from_secs(10);
    // (It comes up then.)
    let _ = b.wait_for(WaitCondition::Text("Pay here".into()), wait);
    assert_eq!(b.tab_number(), 3);
    let there = b.observe(&ObserveOptions::default()).to_text();
    assert!(there.contains("Pay here"), "{there}");
}

#[test]
fn a_replay_begins_with_a_tab_that_a_later_one_opened_again() {
    let page = "<button onclick=\"window.open('/login', 'login')\">Go</button>
        <button onclick=\"window.open('/b', 'b')\">More</button>";
    let pages = serve(&[("/", page), ("/b", page), ("/login", "<p>Login</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(button(&seen)).unwrap();
    let one = b.select_tab(1).unwrap();
    let two = b.click(find(&one, Role::Button, "More")).unwrap();
    b.click(button(&two)).unwrap();
    let was = b.start_tabs();
    assert_eq!(was.open[1].opener, Some(3));
    let mut again = AgentBrowser::new(AgentConfig::default());
    again.open_start_tabs(&was);
    let mut now = again.start_tabs();
    // (There its page came before that tab, and is tied to it once that is in.)
    assert!(std::mem::take(&mut now.open[1].unheard));
    assert_eq!(now, was);
}

#[test]
fn a_tab_of_the_agents_that_failed_is_no_popup_in_a_replay() {
    let end = "<p id=p></p><button onclick=\"window.close()\">Done</button><script>
        document.getElementById('p').textContent = 'opener ' + window.opener</script>";
    let pages = serve(&[("/", "<p>Home</p>"), ("/end", end)]);
    let (mut b, _) = pages.open(ApproveMode::Auto);
    b.open_tab("http://127.0.0.1:9/").unwrap();
    let was = b.start_tabs();
    let mut again = AgentBrowser::new(AgentConfig::default());
    again.open_start_tabs(&was);
    assert_eq!(again.start_tabs(), was);
    for b in [&mut b, &mut again] {
        let end = b.navigate(&format!("{}/end", pages.base)).unwrap();
        assert!(end.text.contains(&"opener null".into()), "{end:?}");
        let stays = b.click(find(&end, Role::Button, "Done")).unwrap();
        assert_eq!(tabs(&stays), "tabs: t1 / · t2 (this one)");
    }
}

#[test]
fn a_popup_that_empties_its_opener_and_leaves_ends() {
    let home = "<button onclick=\"window.name = 'shop'; window.open('/pop', 'pop')\">Go</button>";
    let pop = "<button onclick=\"window.open('about:blank', 'shop')\">Empty</button>
        <a href='/x'>Leave</a>";
    let pages = serve(&[("/", home), ("/pop", pop), ("/x", "<p>X</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let pop = b.click(button(&seen)).unwrap();
    b.click(find(&pop, Role::Button, "Empty")).unwrap();
    let left = b.click(find(&pop, Role::Link, "Leave")).unwrap();
    // (The first tab stays.)
    assert_eq!(tabs(&left), "tabs: t1 (empty) · t2 (this one)");
}

#[test]
fn an_empty_popup_another_tab_had_too_still_waits_for_the_first() {
    let home = "<button onclick=\"window.open('/b', 'b')\">More</button>
        <button onclick=\"window.w = window.open('', 'pay');
            setTimeout(() => { w.location = '/pay' }, 4000)\">Go</button>";
    let other = "<button onclick=\"window.open('', 'pay')\">Look</button>
        <button onclick=\"window.open('', 'pay'); window.close()\">Close</button>
        <a href='/x'>Leave</a>";
    for closes in [true, false] {
        let pages = serve(&[
            ("/", home),
            ("/b", other),
            ("/pay", "<p>Pay here</p>"),
            ("/x", "<p>X</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(find(&seen, Role::Button, "More")).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(button(&home)).unwrap();
        let other = b.select_tab(2).unwrap();
        if closes {
            b.click(find(&other, Role::Button, "Close")).unwrap();
        } else {
            let other = b.click(find(&other, Role::Button, "Look")).unwrap();
            b.click(find(&other, Role::Link, "Leave")).unwrap();
        }
        let there = WaitCondition::Text("Pay here".into());
        let _ = b.wait_for(there, Duration::from_secs(8));
        assert_eq!(pages.asked("GET /pay"), 1, "{closes}");
    }
}

#[test]
fn an_empty_popup_waits_for_the_next_document_that_opens_it() {
    let one = "<form action=/two><button onclick=\"window.open('', 'pay')\">Go</button></form>";
    let two = "<p id=p></p><script>const w = window.open('', 'pay');
        setTimeout(() => { document.getElementById('p').textContent = 'closed ' + w.closed;
            w.location = '/pay' }, 300)</script>";
    let pages = serve(&[("/", one), ("/two", two), ("/pay", "<p>Pay here</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let _ = b.click(button(&seen));
    let there = WaitCondition::Text("Pay here".into());
    let _ = b.wait_for(there, Duration::from_secs(3));
    assert_eq!(pages.asked("GET /pay"), 1);
    let first = b.select_tab(1).unwrap();
    assert_eq!(first.text, ["closed false"]);
}

#[test]
fn what_a_popup_alerts_before_it_closes_is_in_the_result() {
    let home = "<p>Home</p><button onclick=\"window.w = window.open('/pay')\">Pay</button>";
    let own = "<script>alert('card declined'); window.close()</script>";
    let late = "<script>console.error('boom'); confirm('sure?');
        setTimeout(() => window.close(), 40)</script>";
    let press = "<button onclick=\"alert('declined'); window.close()\">Card</button>";
    for (page, says) in [
        (
            own,
            "dialog: alert (in t2, which is closed) \"card declined\"",
        ),
        (late, "(in t2, which is closed) boom"),
        (
            late,
            "dialog: confirm (in t2, which is closed) \"sure?\" → false",
        ),
        (press, "dialog: alert (in t2, which is closed) \"declined\""),
    ] {
        let pages = serve(&[("/", home), ("/pay", page)]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        let mut now = b.click(find(&seen, Role::Button, "Pay")).unwrap();
        if page == press {
            now = b.click(find(&now, Role::Button, "Card")).unwrap();
        }
        assert_eq!(tabs(&now), "one tab");
        let (trusted, untrusted) = now.to_blocks();
        assert!(untrusted.contains(says), "{says}: {untrusted}");
        assert!(!trusted.contains("declined"), "{trusted}");
        // Once.
        let now = b.observe(&ObserveOptions::default()).to_text();
        assert!(!now.contains("closed"), "{now}");
    }
}

#[test]
fn what_a_tab_did_before_it_was_told_something_is_still_told() {
    let home = "<p>Home</p><button onclick=\"window.open('/pop', 'pop');
            setTimeout(() => document.getElementById('f').submit(), 3000)\">Go</button>
        <form id=f action=/other></form>";
    for says in ["", "opener.postMessage('x', '*');"] {
        let pop = format!(
            "<p id=n>0</p><button onclick=\"{says} window.close()\">Done</button><script>
             setTimeout(() => document.getElementById('n').textContent = 'Later', 6000)</script>"
        );
        let pages = serve(&[("/", home), ("/pop", &pop), ("/other", "<p>Other page</p>")]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(button(&seen)).unwrap();
        let wait = Duration::from_secs(10);
        let popup = b
            .wait_for(WaitCondition::Text("Later".into()), wait)
            .unwrap();
        let now = b.click(find(&popup, Role::Button, "Done")).unwrap();
        assert!(now.to_text().contains("Other page"), "{}", now.to_text());
        let word = "a script loaded a new page in this tab";
        assert!(notes(&now).contains(word), "{says}: {}", notes(&now));
    }
}

#[test]
fn a_popup_that_a_replay_opens_can_close_itself_as_it_loads() {
    // (It was on its way as the recording began.)
    let home = "<p id=p>Home</p><script>
        window.onmessage = e => document.getElementById('p').textContent = e.data</script>";
    let pop = "<script>opener.postMessage('Paid', '*'); window.close()</script>";
    let pages = serve(&[("/", home), ("/pop", pop)]);
    let tab = |number: u32, at: &str| mb_agent::StartTab {
        number,
        url: Some(format!("{}{at}", pages.base)),
        failure: None,
        site: None,
        opener: (number > 1).then_some(1),
        awaits: None,
        popup: number > 1,
        arriving: number > 1,
        linked: number > 1,
        unheard: false,
        name: String::new(),
        renamed: None,
    };
    let mut b = AgentBrowser::new(AgentConfig::default());
    b.open_start_tabs(&mb_agent::StartTabs {
        open: vec![tab(1, "/"), tab(2, "/pop")],
        used: 2,
        last: 2,
        order: vec![1, 2],
    });
    assert_eq!(b.start_tabs().open.len(), 1);
    let seen = b.observe(&ObserveOptions::default());
    assert!(seen.text.contains(&"Paid".into()), "{seen:?}");
}
