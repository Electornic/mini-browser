// What a popup gives back to the page that opened it (docs/tabs.md "팝업이
// 결과를 돌려주는 길"), in a window: whose question comes of it, and what a
// recording replays to. (`Window`.)

use super::*;

/// It sends its form to `/order` once its popup says so.
const SHOP: &str = "<p id=p>Shop</p><button onclick=\"window.open('/pay', 'pay')\">Go</button>
    <form id=f method=post action='/order'></form><script>
    window.onmessage = e => { document.getElementById('p').textContent = e.data;
        if (e.data == 'paid') document.getElementById('f').submit() }</script>";

const ORDERED: (&str, &str) = ("/order", "<p>Ordered</p>");

fn sent(asked: &Arc<Mutex<Vec<String>>>) -> usize {
    let asked = asked.lock().unwrap();
    asked.iter().filter(|path| *path == "/order").count()
}

fn popup(says: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![("/", SHOP), ("/pay", says), ORDERED]
}

#[test]
fn what_a_popup_ends_in_is_asked_under_the_call_that_ended_it() {
    const PAY: &str = "<button onclick=\"opener.postMessage('paid', location.origin);
        window.close()\">Pay</button>";
    let (base, asked) = serve(Box::leak(popup(PAY).into_boxed_slice()));
    let mut window = Window::on(&base);
    window.record("paid");
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).contains("Pay"));
    let mut rx = window.click("Pay");
    window.frames(1_100);
    assert_eq!((window.tab_count(), sent(&asked)), (1, 0));
    let waiting = window.worker.waiting();
    assert!(
        matches!(waiting, Some(Waiting::Approval { action, .. }) if action.ends_with("/order"))
    );
    assert!(!window.worker.asks_alone());
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.starts_with("ok") && said.contains("Ordered"), "{said}");
    assert_eq!(sent(&asked), 1);
    // Pages say to each other in a replay what they said.
    assert_eq!(window.replayed(), Ok(4));
}

#[test]
fn what_a_popup_ends_in_by_itself_is_a_question_of_its_own() {
    const PAY: &str = "<p>Paying</p><script>setTimeout(() => {
        opener.postMessage('paid', '*'); window.close() }, 1500)</script>";
    let (base, asked) = serve(Box::leak(popup(PAY).into_boxed_slice()));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    assert!(window.reply(&mut rx).contains("Paying"));
    let end = Instant::now() + Duration::from_secs(20);
    while !window.worker.asks_alone() {
        assert!(Instant::now() < end, "no card");
        window.frames(10);
    }
    assert_eq!((window.tab_count(), sent(&asked)), (1, 0));
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    window.frames(300);
    assert_eq!(sent(&asked), 1);
}

#[test]
fn a_popup_the_person_opens_on_the_agents_page_answers_that_page() {
    const FIND: &str = "<button onclick=\"opener.postMessage('Seoul', '*');
        window.close()\">Seoul</button>";
    let (base, _) = serve(Box::leak(popup(FIND).into_boxed_slice()));
    let mut window = Window::on(&base);
    window.press("Go", false);
    window.frames(200);
    assert_eq!(window.agents_page(), "/pay");
    window.press("Seoul", false);
    window.frames(50);
    assert_eq!((window.tab_count(), &*window.agents_page()), (1, "/"));
    let mut rx = window.call(observe());
    let said = window.reply(&mut rx);
    assert!(said.contains("Seoul"), "{said}");
}

#[test]
fn a_popup_from_before_the_recording_can_close_itself_in_the_replay() {
    const DONE: &str = "<button onclick=\"window.close()\">Done</button>";
    let (base, _) = serve(Box::leak(popup(DONE).into_boxed_slice()));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.record("popup-before");
    let mut rx = window.click("Done");
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_eq!(window.tab_count(), 1);
    assert_eq!(window.replayed(), Ok(2));
}

#[test]
fn a_last_tab_that_would_close_itself_is_who_it_was() {
    let home = "<button onclick=\"window.open('/one')\">Go</button>";
    let one = "<p id=p>One</p><button onclick=\"window.close()\">Close</button>
        <button onclick=\"window.open('/two')\">Two</button>
        <script>window.onmessage = e => document.getElementById('p').textContent += e.data +
            (e.origin === location.origin)</script>";
    let two = "<script>opener.postMessage('Heard ', location.origin); window.close()</script>";
    let pages = [("/", home), ("/one", one), ("/two", two)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.key(TabKey::New);
    window.key(TabKey::Nth(1));
    window.key(TabKey::Close);
    window.frames(50);
    window.key(TabKey::Nth(1));
    window.frames(50);
    let mut rx = window.click("Close");
    window.reply(&mut rx);
    assert_eq!(window.agents_page(), "/one");
    let mut rx = window.click("Two");
    let said = window.reply(&mut rx);
    assert!(said.contains("OneHeard true"), "{said}");
}

#[test]
fn what_a_popup_said_between_calls_is_the_persons() {
    // They press in the popup, which stays: only the page behind is another.
    const PICK: &str = "<button onclick=\"opener.postMessage('Seoul', '*')\">Pick</button>";
    let (base, _) = serve(Box::leak(popup(PICK).into_boxed_slice()));
    let mut window = Window::on(&base);
    window.record("said-between");
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.press("Pick", false);
    window.frames(200);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    let said = window.reply(&mut rx);
    assert!(said.contains("Seoul"), "{said}");
    let (code, said) = window.replayed().unwrap_err();
    assert_eq!(code, 3, "{said}");
}

#[test]
fn an_address_a_message_changes_is_not_called_the_persons() {
    let home = "<a href='/two'>Two</a>";
    let two = "<button onclick=\"window.open('/pay')\">Go</button>
        <script>onmessage = () => history.pushState(0, '', '/told')</script>";
    let pay = "<button onclick=\"opener.postMessage('x', '*')\">Done</button>";
    let pages = [("/", home), ("/two", two), ("/pay", pay)];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.press("Two", false);
    window.frames(200);
    // (`click` looks first, which tells of that.)
    for name in ["Go", "Done"] {
        let mut rx = window.click(name);
        window.reply(&mut rx);
    }
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    let said = window.reply(&mut rx);
    assert!(said.contains("/told"), "{said}");
    assert!(!said.contains("the person used the window"), "{said}");
}

#[test]
fn where_a_script_had_sent_a_tab_before_a_message_is_still_told() {
    let home = "<button onclick=\"window.open('/pay');
            setTimeout(() => document.getElementById('f').submit(), 1200)\">Go</button>
        <form id=f action='/other'></form>";
    for closes in ["", "window.close()"] {
        let pay =
            format!("<button onclick=\"opener.postMessage('x', '*');{closes}\">Done</button>");
        let pages = [
            ("/", home),
            ("/pay", &*pay.leak()),
            ("/other|2000", "<p>Other page</p>"),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        window.frames(2_400);
        let mut rx = window.click("Done");
        let mut said = window.reply(&mut rx);
        window.frames(2_500);
        let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
        said += &window.reply(&mut rx);
        let word = "a script loaded a new page in this tab";
        assert!(said.contains(word), "{closes}: {said}");
    }
}

#[test]
fn what_moved_a_tab_before_a_message_is_told_after_a_card_too() {
    let home = "<a href='/other'>Other</a><button onclick=\"window.open('/pay');
            setTimeout(() => document.getElementById('f').submit(), 600)\">Go</button>
        <button onclick=\"window.open('/pay')\">Wait</button><form id=f action='/other'></form>";
    let other = "<p>Other page</p><form id=g method=post action='/order'></form>
        <script>onmessage = () => document.getElementById('g').submit()</script>";
    for (first, closes) in [
        ("Go", "window.close()"),
        ("Go", ""),
        ("Wait", "window.close()"),
        ("Wait", ""),
    ] {
        let pay =
            format!("<button onclick=\"opener.postMessage('x', '*');{closes}\">Done</button>");
        let pages = [("/", home), ("/pay", &*pay.leak()), ("/other", other)];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = window.click(first);
        window.reply(&mut rx);
        let word = if first == "Go" {
            window.frames(1_500);
            "a script loaded a new page in this tab"
        } else {
            window.key(TabKey::Nth(1));
            window.press("Other", false);
            window.frames(200);
            window.key(TabKey::Nth(2));
            "the person used the window"
        };
        let mut rx = window.click("Done");
        window.frame();
        window.key(TabKey::Nth(1));
        window.frames(1_100);
        window.worker.answer(Answer::Deny);
        let said = window.reply(&mut rx);
        assert!(said.starts_with("approval_denied"), "{said}");
        assert!(said.contains("Other page"), "{said}");
        assert!(said.contains(word), "{first} {closes}: {said}");
    }
}

#[test]
fn a_popup_from_before_the_recording_gives_its_result_back_in_the_replay() {
    // (Also what it asks for as its page loads.)
    let home = "<p>Home</p><button onclick=\"window.open('/pop')\">Go</button>
        <form id=f method=post action='/order'></form><script>window.onmessage = e =>
            e.data == 'who' ? e.source.postMessage('token', '*')
                : document.getElementById('f').submit()</script>";
    let pop = "<p id=p>Pop</p><button onclick=\"opener.postMessage('paid', '*'); window.close()\">
        Pay</button><script>window.onmessage = e => p.textContent = e.data;
        const p = document.getElementById('p'); opener.postMessage('who', '*')</script>";
    let (base, asked) = serve(Box::leak(Box::new([("/", home), ("/pop", pop), ORDERED])));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.record("result-before");
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("token"));
    let mut rx = window.click("Pay");
    window.frames(1_100);
    window.worker.answer(Answer::Approve);
    let said = window.reply(&mut rx);
    assert!(said.contains("Ordered"), "{said}");
    assert_eq!(sent(&asked), 1);
    assert_eq!(window.replayed(), Ok(3));
}

#[test]
fn a_result_refused_between_calls_is_told_however_the_popup_ends() {
    let home = "<p>Home</p><button onclick=\"window.open('/pop')\">Go</button>
        <form id=f method=post action='http://other.test/order'></form>
        <script>window.onmessage = () => document.getElementById('f').submit()</script>";
    for (presses, ends) in [
        (false, ""),
        (false, "setTimeout(() => window.close(), 100)"),
        (false, "window.close()"),
        (true, "window.close()"),
    ] {
        let says = format!("opener.postMessage('x', '*'); {ends}");
        let pop = match presses {
            true => format!("<button onclick=\"{says}\">Pay</button>"),
            false => format!("<script>setTimeout(() => {{ {says} }}, 800)</script>"),
        };
        let pages = [("/", home), ("/pop", &*pop.leak())];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let site = base.clone();
        let mut window = Window::with(&base, move |agent| agent.allow_origins = vec![site]);
        let mut rx = window.click("Go");
        window.reply(&mut rx);
        if presses {
            window.press("Pay", false);
        }
        window.frames(1_300);
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(
            said.contains("navigation in tab t1 was refused"),
            "{ends}: {said}"
        );
        // (Once.)
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(!said.contains("was refused"), "{ends}: {said}");
    }
}

#[test]
fn a_page_that_came_after_the_popup_did_not_hear_what_it_said_as_it_loaded() {
    let every = "<p id=p>PAGE</p><button onclick=\"window.open('/chat')\">Chat</button>
        <a href='/next'>Next</a><form id=g action='/chatting'></form><script>
        window.onmessage = e => { if (e.data == 'ready') HEARD }</script>";
    let chat = "<p id=c>Chat</p><script>opener.postMessage('ready', '*');
        document.getElementById('c').textContent = 'Chatting'</script>";
    for heard in [
        "document.getElementById('p').textContent = 'You chat in the other window'",
        "document.getElementById('g').submit()",
    ] {
        let page = |what: &str| &*every.replace("PAGE", what).replace("HEARD", heard).leak();
        let (home, next) = (page("Home"), page("Next"));
        let pages = [
            ("/", home),
            ("/next", next),
            ("/chat", chat),
            ("/chatting", next),
        ];
        let (base, _) = serve(Box::leak(Box::new(pages)));
        let mut window = Window::on(&base);
        let mut rx = window.click("Chat");
        window.reply(&mut rx);
        let first = || Request::Tabs(TabsAction::Select { tab: 1 });
        let mut rx = window.call(first());
        window.reply(&mut rx);
        let mut rx = window.click("Next");
        window.reply(&mut rx);
        window.record("came-after");
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(said.contains("\"Next\""), "{said}");
        assert_eq!(window.agents_page(), "/next");
        let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 2 }));
        assert!(window.reply(&mut rx).contains("Chatting"));
        assert_eq!(window.replayed(), Ok(2), "{heard}");
    }
}

#[test]
fn a_popups_next_page_that_was_on_its_way_is_heard_in_the_replay() {
    let answers =
        "<button onclick=\"window.open('/login')\">Log in</button><a href='/next'>Next</a>
        <script>window.onmessage = e => e.source.postMessage('Order 7', '*')</script>";
    let login = "<p>Login</p><form id=f action='/agree'></form><script>
        setTimeout(() => document.getElementById('f').submit(), 900)</script>";
    let agree = "<p id=c>Loading</p><script>
        window.onmessage = e => document.getElementById('c').textContent = e.data;
        opener.postMessage('ready', '*')</script>";
    let pages = [
        ("/", answers),
        ("/next", answers),
        ("/login", login),
        ("/agree|1500", agree),
        ("/agree?|1500", agree),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    let mut rx = window.click("Log in");
    window.reply(&mut rx);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    let mut rx = window.click("Next");
    window.reply(&mut rx);
    // (Its timer sends it on, behind.)
    let end = Instant::now() + Duration::from_secs(20);
    let popup = |window: &mut Window| window.worker.browser().start_tabs().open[1].url.clone();
    while !popup(&mut window).is_some_and(|url| url.contains("/agree")) {
        assert!(Instant::now() < end, "it stays");
        window.frames(20);
    }
    let was = window.worker.browser().start_tabs();
    assert!(was.open[1].arriving && !was.open[0].arriving);
    window.record("popup-on-its-way");
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 2 }));
    let said = window.reply(&mut rx);
    assert!(said.contains("Order 7"), "{said}");
    assert_eq!(window.replayed(), Ok(1));
}

#[test]
fn a_page_that_was_on_its_way_did_not_hear_what_the_popup_had_said() {
    let home = "<p>Home</p><button onclick=\"window.open('/chat')\">Chat</button><form id=g action='/chatting'></form>
        <script>window.onmessage = () => document.getElementById('g').submit()</script>";
    let chatting = "<p id=p>Chatting</p><script>
        window.onmessage = () => document.getElementById('p').textContent = 'Another one came'</script>";
    let chat = "<p>Chat</p><script>opener.postMessage('ready', '*')</script>";
    let pages = [
        ("/", home),
        ("/chat", chat),
        ("/chatting|900", chatting),
        ("/chatting?|900", chatting),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.press("Chat", false);
    let end = Instant::now() + Duration::from_secs(20);
    let first = |window: &mut Window| window.worker.browser().start_tabs().open[0].url.clone();
    while !first(&mut window).is_some_and(|url| url.contains("/chatting")) {
        assert!(Instant::now() < end, "it stays");
        window.frames(10);
    }
    window.record("opener-on-its-way");
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    let said = window.reply(&mut rx);
    assert!(said.contains("\"Chatting\""), "{said}");
    assert_eq!(window.replayed(), Ok(1));
}

#[test]
fn a_window_has_its_name_in_the_replay() {
    // (Read as its page loads, and the way back to it.)
    let home = "<button onclick=\"window.open('/pop', 'lookup')\">Go</button>
        <button onclick=\"window.name = 'shop'\">Name</button><p id=h>Home</p>
        <script>document.getElementById('h').textContent = 'here ' + window.name;
        window.onmessage = () => window.open('/other', 'lookup')</script>";
    let pop = "<p id=p></p><button onclick=\"opener.postMessage(1, '*')\">On</button><script>
        document.getElementById('p').textContent = 'I am ' + window.name</script>";
    let pages = [("/", home), ("/pop", pop), ("/other", "<p>Other</p>")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    // The first tab alone.
    let mut rx = window.click("Name");
    window.reply(&mut rx);
    let mut rx = window.call(Request::Navigate { url: base.clone() });
    assert!(window.reply(&mut rx).contains("here shop"));
    window.record("name-alone");
    let mut rx = window.call(observe());
    window.reply(&mut rx);
    assert_eq!(window.replayed(), Ok(1));
    let mut window = Window::on(&base);
    let mut rx = window.click("Go");
    window.reply(&mut rx);
    window.record("name");
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("I am lookup"));
    let mut rx = window.click("On");
    let said = window.reply(&mut rx);
    assert!(said.contains("Other"), "{said}");
    assert_eq!(window.tab_count(), 2);
    assert_eq!(window.replayed(), Ok(3));
}

#[test]
fn a_page_finds_the_name_in_the_replay_that_it_found() {
    // (Not the one that it or a button gave its window since.)
    let first = "if (!window.name) { window.name = 'seen'; p.textContent = 'First visit' }";
    let shows = "p.textContent = 'Found [' + window.name + ']'";
    let clears = "p.textContent = 'Item ' + window.name; window.name = ''";
    for (found, script) in [
        ("First visit", first),
        ("Found []", shows),
        ("Item 42", clears),
    ] {
        let page = format!(
            "<p id=p>Again</p><button onclick=\"window.name = 'shop'\">Name</button>
            <button onclick=\"window.open('/', '42')\">Go</button><button
            onclick=\"document.getElementById('p').textContent = 'now ' + window.name\">Tell</button>
            <script>const p = document.getElementById('p'); {script}</script>"
        );
        let (base, _) = serve(Box::leak(Box::new([("/", &*page.leak())])));
        let mut window = Window::on(&base);
        let press = if found == "Item 42" { "Go" } else { "Name" };
        let mut rx = window.click(press);
        window.reply(&mut rx);
        window.record("found-name");
        let mut rx = window.call(observe());
        let said = window.reply(&mut rx);
        assert!(said.contains(found), "{said}");
        let mut rx = window.click("Tell");
        assert!(window.reply(&mut rx).contains("now"));
        assert_eq!(window.replayed(), Ok(3), "{found}");
    }
}

#[test]
fn a_page_that_renames_itself_back_has_that_name_in_the_replay() {
    // (To the one it found, before its script gave it another; and the popup
    // looks for it as it loads.)
    let home = "<p>Shop</p><script>window.name = 'main'</script><button
        onclick=\"window.name = 'shop'; window.open('/pay', 'pay')\">Order</button>";
    let pay = "<p id=p></p><script>document.getElementById('p').textContent =
            'Pay ' + !!window.open('', 'shop')</script><form action=/done target=shop><button>Pay now</button></form>";
    let done = "<p>Done</p><a href=/>Again</a>";
    let pages = [
        ("/", home),
        ("/pay", pay),
        ("/done", done),
        ("/done?", done),
    ];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    for name in ["Order", "Pay now"] {
        let mut rx = window.click(name);
        window.reply(&mut rx);
    }
    let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 2 }));
    window.reply(&mut rx);
    for name in ["Again", "Order"] {
        let mut rx = window.click(name);
        window.reply(&mut rx);
    }
    window.record("renamed-back");
    let mut rx = window.call(observe());
    assert!(window.reply(&mut rx).contains("Pay true"));
    let mut rx = window.click("Pay now");
    let said = window.reply(&mut rx);
    assert!(said.contains("Done"), "{said}");
    assert_eq!(window.tab_count(), 2);
    assert_eq!(window.replayed(), Ok(3));
}

#[test]
fn a_popup_that_had_not_closed_as_it_loaded_does_not_in_the_replay() {
    // (Its opener is gone then, or let go of.)
    let home = "<button onclick=\"window.open('/pop')\">Pop</button>";
    let pop = "<p id=p>Lookup</p>
        <button onclick=\"document.getElementById('p').textContent = 'Found'\">Find</button>
        <button onclick='window.close()'>Close</button>
        <script>if (!window.opener) { window.close() } window.opener = null</script>";
    for closes in [false, true] {
        let (base, _) = serve(Box::leak(Box::new([("/", home), ("/pop", pop)])));
        let mut window = Window::on(&base);
        let mut rx = window.click("Pop");
        window.reply(&mut rx);
        if closes {
            let mut rx = window.call(Request::Tabs(TabsAction::Close { tab: 1 }));
            window.reply(&mut rx);
        }
        window.record(&format!("popup-stays-{closes}"));
        let mut rx = window.click("Find");
        let said = window.reply(&mut rx);
        assert!(said.contains("Found"), "{said}");
        // (And may close still.)
        let mut rx = window.click("Close");
        window.reply(&mut rx);
        assert_eq!(window.replayed(), Ok(4), "{closes}");
    }
}

#[test]
fn a_popup_that_waited_for_an_answer_closes_itself_in_the_replay() {
    let home = "<p id=p>Home</p><button onclick=\"window.open('/pop')\">Go</button>
        <script>window.onmessage = e => document.getElementById('p').textContent = 'Got ' + e.data</script>";
    let pop = "<p>Signing in</p><script>fetch('/verify').then(r => r.text()).then(() => {
        opener.postMessage('token', '*'); window.close() })</script>";
    let pages = [("/", home), ("/pop", pop), ("/verify|1500", "ok")];
    let (base, _) = serve(Box::leak(Box::new(pages)));
    let mut window = Window::on(&base);
    window.press("Go", false);
    window.frames(100);
    window.key(TabKey::Nth(1));
    window.frames(100);
    let mut rx = window.call(Request::Tabs(TabsAction::Select { tab: 1 }));
    window.reply(&mut rx);
    assert_eq!(window.tab_count(), 2);
    window.record("popup-waits");
    let mut rx = window.call(Request::WaitFor {
        text: Some("Got token".into()),
        id: None,
        timeout_ms: 8_000,
    });
    window.frames(2_100);
    assert!(window.reply(&mut rx).starts_with("ok"));
    assert_eq!(window.tab_count(), 1);
    assert_eq!(window.replayed(), Ok(1));
}
