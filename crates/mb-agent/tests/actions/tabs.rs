// Several tabs of the agent's (docs/tabs.md "에이전트와 안전"), without a
// window: the one it uses is the one in front, and the others run by its own
// clock.

mod messages;

use mb_agent::{ApproveMode, WaitCondition};
use mb_page::input::WindowInput;

use super::*;
use std::time::{Duration, Instant};

/// `pages`: what is at each path. After a `|`, `>` if it redirects there
/// (`$other` stands for another origin of the server's), and how many ms it
/// takes.
fn serve(pages: &[(&str, &str)]) -> Pages {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let other = base.replace("127.0.0.1", "localhost");
    let pages: Vec<(String, String)> = pages
        .iter()
        .map(|(at, body)| (at.to_string(), body.replace("$other", &other)))
        .collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (log, pages) = (asked.clone(), Arc::new(pages));
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let (log, pages) = (log.clone(), pages.clone());
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let asked = first.trim_end_matches(" HTTP/1.1\r\n").to_string();
                let path = asked.split([' ', '?']).nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(asked);
                let is_it = |(at, _): &&(String, String)| at.split('|').next() == Some(&path);
                let found = pages.iter().find(is_it);
                let how = found.and_then(|(at, _)| at.split('|').nth(1)).unwrap_or("");
                let body = found.map_or("Nothing here", |(_, body)| body);
                let page = format!("<html><body>{body}</body></html>");
                let goes = how.starts_with('>');
                let body = if goes { body } else { &page };
                if let Ok(ms) = how.trim_start_matches('>').parse() {
                    thread::sleep(Duration::from_millis(ms));
                }
                let (status, more) = match goes {
                    true => ("302 Found", format!("Location: {body}\r\n")),
                    false => ("200 OK", String::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\n{more}Content-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    Pages { base, asked }
}

struct Pages {
    base: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Pages {
    /// An agent on `/`.
    fn open(&self, approve: ApproveMode) -> (AgentBrowser, Observation) {
        // (How busy the computer is ends no `settle` here.)
        let mut b = AgentBrowser::new(AgentConfig {
            viewport_width: 800,
            viewport_height: 600,
            approve,
            settle_timeout: Duration::from_secs(60),
            ..AgentConfig::default()
        });
        let seen = b.navigate(&format!("{}/", self.base)).unwrap();
        (b, seen)
    }

    fn asked(&self, what: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|one| one.starts_with(what)).count()
    }
}

fn button(observation: &Observation) -> NodeId {
    find(observation, Role::Button, "Go")
}

fn tabs(observation: &Observation) -> String {
    let (trusted, _) = observation.to_blocks();
    let line = trusted.lines().find(|line| line.starts_with("tabs: "));
    let line = line.unwrap_or("one tab");
    let host = |part: &str| match part.split_once("http://") {
        Some((before, url)) => {
            let path = url.find('/').map_or("", |at| &url[at..]);
            format!("{before}{path}")
        }
        None => part.to_string(),
    };
    line.split(" · ").map(host).collect::<Vec<_>>().join(" · ")
}

fn notes(observation: &Observation) -> String {
    observation.notes.join("\n")
}

const TERMS: (&str, &str) = ("/terms", "<title>Terms</title><p>The terms</p>");

#[test]
fn a_link_in_a_new_tab_takes_the_agent_there() {
    let pages = serve(&[
        ("/", "<a target=_blank href='/terms?of=use'>Terms</a>"),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    assert_eq!(tabs(&seen), "one tab");
    let link = find(&seen, Role::Link, "Terms");
    let terms = b.click(link).unwrap();
    assert!(terms.to_text().contains("The terms"), "{}", terms.to_text());
    assert_eq!(tabs(&terms), "tabs: t1 / · t2 (this one)");
    let note = "this opened a new tab (t2), and you are in it now; t1 is still open";
    assert_eq!(notes(&terms), note);
    assert!(terms.changed.as_ref().unwrap().new_document);
    assert!(!terms.changed_by_person);
    // An id is of the tab it was seen in.
    let stale = b.click(link).unwrap_err();
    assert_eq!(stale.code(), "stale_element");

    let back = b.select_tab(1).unwrap();
    assert_eq!(tabs(&back), "tabs: t1 (this one) · t2 /terms");
    assert_eq!(notes(&back), "you are in tab t1 now; t2 is still open");
    let changed = back.to_text();
    assert!(changed.contains("another tab: element ids are of this page now"));
    assert!(!changed.contains("page scripts restarted"), "{changed}");
    assert!(!back.changed_by_person);
    let link = find(&back, Role::Link, "Terms");
    let third = b.click(link).unwrap();
    assert_eq!(tabs(&third), "tabs: t1 / · t2 /terms · t3 (this one)");
    // Closed, it goes back to the tab that opened it.
    let closed = b.close_tab(3).unwrap();
    assert_eq!(tabs(&closed), "tabs: t1 (this one) · t2 /terms");
    assert_eq!(notes(&closed), "you are in tab t1 now; t3 was closed");
    // One that is not in use: nothing else changes.
    let link = find(&closed, Role::Link, "Terms");
    let closed = b.close_tab(2).unwrap();
    assert_eq!(
        (tabs(&closed), notes(&closed)),
        ("one tab".into(), "".into())
    );
    assert!(b.hover(link).is_ok());
    // A number is one tab's.
    assert_eq!(tabs(&b.click(link).unwrap()), "tabs: t1 / · t4 (this one)");
}

#[test]
fn the_agent_opens_and_closes_tabs_itself() {
    let pages = serve(&[("/", "<p>Home</p>"), TERMS]);
    let (mut b, _) = pages.open(ApproveMode::Deny);
    let url = format!("{}/terms", pages.base);
    for number in 2..=8 {
        let opened = b.open_tab(&url).unwrap();
        assert!(tabs(&opened).ends_with(&format!("t{number} (this one)")));
    }
    let code = |result: Result<Observation, AgentError>| result.unwrap_err().code();
    assert_eq!(code(b.open_tab(&url)), "too_many_tabs");
    assert_eq!(code(b.open_tab("terms")), "invalid_url");
    assert_eq!(code(b.close_tab(1)), "tab_stays_open");
    assert_eq!(code(b.close_tab(9)), "unknown_tab");
    assert_eq!(code(b.select_tab(9)), "unknown_tab");
    b.close_tab(8).unwrap();
    assert_eq!(code(b.select_tab(8)), "unknown_tab");
    assert_eq!(b.tab_number(), 7);
    let list = b.list_tabs();
    assert_eq!(list.tabs.len(), 7);
    assert!(b.open_tab(&url).is_ok());
    // Its history is its own.
    let back = b.back().unwrap();
    assert!(back.to_text().contains("The terms"));
}

#[test]
fn a_new_tab_is_no_way_around_the_gate() {
    let pages = serve(&[
        ("/", "<a target=_blank href='$other/terms'>Terms</a>"),
        ("/hop|>", "$other/terms"),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let other = format!("{}/terms", pages.base.replace("127.0.0.1", "localhost"));
    let link = find(&seen, Role::Link, "Terms");
    for result in [b.click(link), b.open_tab(&other)] {
        let error = result.unwrap_err();
        assert_eq!(error.code(), "approval_denied");
        assert_eq!(tabs(error.observation().unwrap()), "one tab");
    }
    // A redirect there: the tab was opened, and is closed again.
    let error = b.open_tab(&format!("{}/hop", pages.base)).unwrap_err();
    assert_eq!(error.code(), "approval_denied");
    assert_eq!(tabs(error.observation().unwrap()), "one tab");
    assert_eq!(pages.asked("GET /terms"), 0);
    // What was refused in one tab is in another.
    b.open_tab(&format!("{}/", pages.base)).unwrap();
    let error = b.navigate(&other).unwrap_err();
    assert!(matches!(
        error,
        AgentError::ApprovalDenied {
            remembered: true,
            ..
        }
    ));
}

#[test]
fn an_order_refused_is_told_though_its_receipt_opened() {
    let pages = serve(&[
        (
            "/",
            "<form id=f method=post action='/order'></form>
             <button onclick=\"window.open('/receipt'); document.getElementById('f').submit()\">Go</button>",
        ),
        ("/receipt", "<p>Your receipt</p>"),
        ("/order", "<p>Ordered</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let error = b.click(button(&seen)).unwrap_err();
    assert_eq!(error.code(), "approval_denied");
    let now = error.observation().unwrap();
    assert!(now.to_text().contains("Your receipt"));
    assert_eq!(tabs(now), "tabs: t1 / · t2 (this one)");
    assert_eq!(pages.asked("POST"), 0);
}

#[test]
fn a_page_goes_on_after_it_opened_a_tab() {
    let pages = serve(&[
        (
            "/",
            "<button onclick=\"window.open('/receipt');
                setTimeout(() => fetch('/later'), 40)\">Go</button>",
        ),
        ("/receipt", "<p>Your receipt</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let now = b.click(button(&seen)).unwrap();
    assert!(now.to_text().contains("Your receipt"));
    assert_eq!(pages.asked("GET /later"), 1);
}

#[test]
fn an_empty_tab_is_gone_to_once_it_has_an_address() {
    let page = |then: &str| {
        format!(
            "<p>Still here</p><button onclick=\"const w = window.open('');
                setTimeout(() => {{ {then} }}, 30)\">Go</button>"
        )
    };
    let (sends, never) = (page("w.location = '/terms'"), page("1"));
    let leaves =
        page("document.getElementById('f').submit()") + "<form id=f action='/elsewhere'></form>";
    let pages = serve(&[("/", &sends), TERMS]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let now = b.click(button(&seen)).unwrap();
    assert!(now.to_text().contains("The terms"), "{}", now.to_text());

    let pages = serve(&[("/", &never)]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let now = b.click(button(&seen)).unwrap();
    assert!(now.to_text().contains("Still here"), "{}", now.to_text());
    assert_eq!(tabs(&now), "tabs: t1 (this one) · t2 (empty)");

    // Its opener leaves: nothing will come.
    let pages = serve(&[("/", &leaves), ("/elsewhere", "<p>Elsewhere</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let now = b.click(button(&seen)).unwrap();
    assert!(now.to_text().contains("Elsewhere"), "{}", now.to_text());
    assert_eq!(tabs(&now), "one tab");
}

#[test]
fn a_tab_a_script_closes_leaves_the_agent_in_its_opener() {
    let pages = serve(&[
        (
            "/",
            "<p id=p>Waiting</p><button onclick=\"const w = window.open('/terms');
                setTimeout(() => { w.close(); document.getElementById('p').textContent = 'Signed in' }, 3000)\">Go</button>",
        ),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let opened = b.click(button(&seen)).unwrap();
    assert!(opened.to_text().contains("The terms"));
    // What it waits for was to be in that tab.
    let wait = Duration::from_secs(10);
    let gone = b.wait_for(WaitCondition::Text("Thanks".into()), wait);
    let error = gone.unwrap_err();
    assert_eq!(error.code(), "tab_switched");
    let now = error.observation().unwrap();
    assert!(now.to_text().contains("Signed in"), "{}", now.to_text());
    assert_eq!(tabs(now), "one tab");
}

#[test]
fn nothing_is_typed_into_a_tab_that_came_up() {
    let pages = serve(&[
        (
            "/",
            "<input id=i aria-label=Find onfocus=\"window.open('/find')\">",
        ),
        (
            "/find",
            "<input autofocus aria-label=Here><script>document.querySelector('input').focus()</script>",
        ),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let field = find(&seen, Role::Textbox, "Find");
    let now = b.type_text(field, "secret", true, true).unwrap();
    assert!(notes(&now).contains("nothing was typed"), "{}", notes(&now));
    assert!(!now.to_text().contains("secret"));
    assert_eq!(path_of(&now), "/find");
    let back = b.select_tab(1).unwrap();
    assert!(!back.to_text().contains("secret"));
}

#[test]
fn a_question_is_of_the_tab_that_asks() {
    let pages = serve(&[
        ("/", "<a target=_blank href='$other/terms'>Terms</a>"),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let link = find(&seen, Role::Link, "Terms");
    let error = b.click(link).unwrap_err();
    assert_eq!(error.code(), "approval_pending");
    assert_eq!(b.question_tab(), Some(b.tab()));
    let now = b.resolve_approval(true).unwrap();
    assert!(now.to_text().contains("The terms"));
    assert_eq!(tabs(&now), "tabs: t1 / · t2 (this one)");
    // Refused, there is no tab.
    let back = b.close_tab(2).unwrap();
    let link = find(&back, Role::Link, "Terms");
    let error = b.click(link).unwrap_err();
    assert_eq!(error.code(), "approval_pending");
    let error = b.resolve_approval(false).unwrap_err();
    assert_eq!(error.code(), "approval_denied");
    assert_eq!(tabs(error.observation().unwrap()), "one tab");
}

#[test]
fn both_tabs_of_a_press_can_ask() {
    let pages = serve(&[
        (
            "/",
            "<form id=f method=post action='/order'></form>
             <button onclick=\"window.open('/receipt');
                setTimeout(() => document.getElementById('f').submit(), 60)\">Go</button>",
        ),
        (
            "/receipt",
            "<form id=f method=post action='/seen'></form><p>Your receipt</p>
             <script>document.getElementById('f').submit()</script>",
        ),
        ("/seen", "<p>Seen</p>"),
        ("/order", "<p>Ordered</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let mut result = b.click(button(&seen));
    let mut questions = Vec::new();
    while let Err(AgentError::ApprovalPending { action }) = &result {
        questions.push(action.rsplit('/').next().unwrap().to_string());
        result = b.resolve_approval(true);
    }
    questions.sort();
    assert_eq!(questions, ["order", "seen"]);
    let now = result.unwrap();
    assert!(now.to_text().contains("Seen"), "{}", now.to_text());
    assert_eq!(tabs(&now), "tabs: t1 /order · t2 (this one)");
    assert_eq!(pages.asked("POST"), 2);
}

#[test]
fn a_script_behind_that_leaves_is_not_the_person() {
    let pages = serve(&[
        (
            "/",
            "<form id=f action='/later'></form><button onclick=\"window.open('/terms');
                setTimeout(() => document.getElementById('f').submit(), 2500)\">Go</button>",
        ),
        ("/later", "<p>Later</p>"),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(button(&seen)).unwrap();
    let wait = Duration::from_secs(4);
    let waited = b.wait_for(WaitCondition::Text("Thanks".into()), wait);
    assert_eq!(waited.unwrap_err().code(), "wait_timeout");
    let back = b.select_tab(1).unwrap();
    assert!(back.to_text().contains("Later"), "{}", back.to_text());
    assert!(!back.changed_by_person);
    assert!(notes(&back).contains("a script loaded a new page in this tab"));
}

#[test]
fn how_fast_the_server_is_changes_nothing() {
    let ticks = "<p id=p>0</p><script>let n = 0;
        setInterval(() => document.getElementById('p').textContent = String(++n), 7)</script>";
    let run = |ms: u64| {
        let home = format!("{ticks}<button onclick=\"window.open('/slow')\">Go</button>");
        let slow = format!("/slow|{ms}");
        let pages = serve(&[("/", &home), (&slow, ticks)]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        let mut all = b.click(button(&seen)).unwrap().to_text();
        all += &b.select_tab(1).unwrap().to_text();
        all.replace(&pages.base, "")
    };
    let fast = run(0);
    // (Their scripts did run.)
    assert!(!fast.contains("  \"0\"\n"), "{fast}");
    assert_eq!(fast, run(150));
    assert_eq!(fast, run(0));
}

/// What the person approves goes out, to the window as it is by then: this
/// clicks, approves the one question, and says where the agent is.
fn approve_one(js: &str, more: &str) -> (Pages, AgentBrowser, Result<Observation, AgentError>) {
    let home = format!("{more}<button onclick=\"{js}\">Go</button>");
    let pages = serve(&[
        ("/", &home),
        ("/a", "<p>A page</p>"),
        ("/b", "<p>B page</p>"),
        ("/next", "<p>Next</p>"),
        ("/order", "<p>Ordered</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let mut result = b.click(button(&seen));
    if let Err(AgentError::ApprovalPending { .. }) = result {
        result = b.resolve_approval(true);
    }
    (pages, b, result)
}

#[test]
fn what_is_approved_goes_to_the_window_it_was_for() {
    let form = "<form id=f action='/next'></form>";
    let order = "<form method=post action='/order' target=pop id=f>
        <input type=hidden name=q value=1></form>";
    for (js, more, there, asked) in [
        // The page that opened it goes on elsewhere meanwhile.
        (
            "const w = window.open(''); w.location = '$other/a'; document.getElementById('f').submit()",
            form,
            "A page",
            "GET /a",
        ),
        // Of two addresses for one window the later one is asked for.
        (
            "const w = window.open('$other/a'); w.location = '$other/b'",
            "",
            "B page",
            "GET /b",
        ),
        (
            "window.open('$other/a', 'pop'); window.open('$other/b', 'pop')",
            "",
            "B page",
            "GET /b",
        ),
        (
            "const w = window.open(''); w.location = '$other/a'; w.location = '$other/b'",
            "",
            "B page",
            "GET /b",
        ),
        // And no question is left when that one needs none.
        (
            "const w = window.open('$other/a'); w.location = '/next'",
            "",
            "Next",
            "GET /next",
        ),
        // A form comes after any address.
        (
            "document.getElementById('f').submit(); window.open('$other/a', 'pop')",
            order,
            "Ordered",
            "POST /order",
        ),
    ] {
        let (pages, _, result) = approve_one(js, more);
        let now = result.unwrap_or_else(|error| panic!("{js}: {}", error.message()));
        assert!(now.to_text().contains(there), "{js}: {}", now.to_text());
        assert_eq!(tabs(&now).matches(" · ").count(), 1, "{js}: {}", tabs(&now));
        assert_eq!(pages.asked(asked), 1, "{js}");
        assert!(there != "B page" || pages.asked("GET /a") == 0, "{js}");
    }
}

#[test]
fn what_is_approved_for_a_window_that_is_gone_is_not_called_sent() {
    let js = "const w = window.open('$other/a'); setTimeout(() => w.close(), 30)";
    let (pages, b, result) = approve_one(js, "");
    assert_eq!(result.unwrap_err().code(), "approval_denied");
    assert!(!b.approval_went_out());
    assert_eq!(pages.asked("GET /a"), 0);
}

#[test]
fn a_redirect_refused_in_the_tab_the_agent_is_in_is_told() {
    let pages = serve(&[
        (
            "/",
            "<button onclick=\"const w = window.open('/loading');
                setTimeout(() => w.location = '$other/hop', 30)\">Go</button>",
        ),
        ("/loading", "<p>Loading</p>"),
        ("/hop|>", "http://127.0.0.2:9/third"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let asked = b.click(button(&seen)).unwrap_err();
    assert_eq!(asked.code(), "approval_pending");
    let result = b.resolve_approval(true).unwrap_err();
    assert_eq!(result.code(), "approval_denied");
}

#[test]
fn what_is_approved_goes_on_within_its_site() {
    // In the page itself, a new tab and a frame.
    for link in [
        "<a href='$other/hop'>Go</a>",
        "<a href='$other/hop' target=_blank>Go</a>",
        "<iframe name=f></iframe><a href='$other/hop' target=f>Go</a>",
    ] {
        let pages = serve(&[
            ("/", link),
            ("/hop|>", "/there"),
            ("/there", "<p>There</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        let asked = b.click(find(&seen, Role::Link, "Go")).unwrap_err();
        assert_eq!(asked.code(), "approval_pending", "{link}");
        let there = b.resolve_approval(true);
        assert!(there.is_ok(), "{link}: {there:?}");
        assert_eq!(pages.asked("GET /there"), 1, "{link}");
    }
}

#[test]
fn a_redirect_nobody_was_asked_about_is_not_remembered() {
    let third = "http://127.0.0.2:9/third";
    let pages = serve(&[("/", "<a href='$other/hop'>Go</a>"), ("/hop|>", third)]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    b.click(find(&seen, Role::Link, "Go")).unwrap_err();
    let refused = b.resolve_approval(true).unwrap_err();
    assert_eq!(refused.code(), "approval_denied");
    // They can say yes to it by itself.
    let asked = b.navigate(third).unwrap_err();
    assert_eq!(asked.code(), "approval_pending");
}

#[test]
fn what_the_gate_refuses_keeps_nothing_else_back() {
    // A form for the page itself: the link goes.
    let pages = serve(&[
        (
            "/",
            "<form id=f method=post action='/save'></form>
             <a href='/next' onclick=\"document.getElementById('f').submit()\">Go</a>",
        ),
        ("/next", "<p>Next</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let result = b.click(find(&seen, Role::Link, "Go")).unwrap_err();
    assert_eq!(result.code(), "approval_denied");
    let now = result.observation().unwrap();
    assert!(now.to_text().contains("Next"), "{}", now.to_text());
    assert_eq!((pages.asked("GET /next"), pages.asked("POST")), (1, 0));
    // And a pop-up that was opened for one goes with it.
    let pages = serve(&[(
        "/",
        "<form method=post action='/order' target=pop onsubmit=\"window.open('', 'pop')\">
             <button>Go</button></form>",
    )]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let result = b.click(button(&seen)).unwrap_err();
    assert_eq!(tabs(result.observation().unwrap()), "one tab");
    // Not one that something else is on its way to.
    let pages = serve(&[
        (
            "/",
            "<button onclick=\"const w = window.open('/next');
                w.location = '$other/a'\">Go</button>",
        ),
        ("/next", "<p>Next</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let result = b.click(button(&seen)).unwrap_err();
    let now = result.observation().unwrap();
    assert!(now.to_text().contains("Next"), "{}", now.to_text());
}

#[test]
fn a_form_for_a_new_tab_goes_though_the_page_leaves() {
    let pages = serve(&[
        (
            "/",
            "<form id=g method=post action='/order' target=_blank></form>
             <a id=a href='/next'>x</a>
             <button onclick=\"document.getElementById('a').click();
                document.getElementById('g').submit()\">Go</button>",
        ),
        ("/next", "<p>Next</p>"),
        ("/order", "<p>Ordered</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let now = b.click(button(&seen)).unwrap();
    assert_eq!(tabs(&now), "tabs: t1 /next · t2 (this one)");
    assert_eq!(pages.asked("POST /order"), 1);
}

#[test]
fn a_tab_that_takes_long_hides_nothing_of_another() {
    let pages = serve(&[
        (
            "/",
            "<p id=p>-</p><button onclick=\"setTimeout(() =>
                document.getElementById('p').textContent = 'done', 0)\">Go</button>",
        ),
        ("/slow|20000", "<p>Slow</p>"),
    ]);
    let config = AgentConfig {
        settle_timeout: Duration::from_millis(300),
        ..AgentConfig::default()
    };
    let mut b = AgentBrowser::new(config);
    b.navigate(&format!("{}/", pages.base)).unwrap();
    let slow = b.open_tab(&format!("{}/slow", pages.base)).unwrap();
    assert_eq!(slow.settled, Some(false));
    let back = b.select_tab(1).unwrap();
    assert_eq!(tabs(&back), "tabs: t1 (this one) · t2 (no page)");
    let now = b.click(button(&back)).unwrap();
    assert_eq!(now.settled, Some(false));
    assert!(now.to_text().contains("\"done\""), "{}", now.to_text());
}

#[test]
fn a_wait_is_for_the_tab_it_began_in() {
    let pages = serve(&[
        (
            "/",
            "<p>Finished</p><button onclick=\"window.open('/two')\">Go</button>",
        ),
        ("/two", "<p>Two</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    b.click(button(&seen)).unwrap();
    let wait = WaitCondition::Text("Finished".into());
    let wait = b.begin_wait(wait, Duration::from_secs(5)).unwrap();
    b.select_tab(1).unwrap();
    let result = b.poll_wait(&wait).unwrap().unwrap_err();
    assert_eq!(result.code(), "tab_switched");
    assert!(result.hint().starts_with("Your wait ended there."));
}

#[test]
fn a_redirect_refused_in_a_tab_the_agent_sent_is_told() {
    let pages = serve(&[
        (
            "/",
            "<button onclick=\"window.w = window.open('/loading')\">Open</button>
             <a href='#x' onclick=\"window.w.location = '/hop'\">Pay</a>",
        ),
        ("/loading", "<p>Loading</p>"),
        ("/hop|>", "http://127.0.0.2:9/third"),
    ]);
    for mode in [ApproveMode::Deny, ApproveMode::Ask] {
        let (mut b, seen) = pages.open(mode);
        b.click(find(&seen, Role::Button, "Open")).unwrap();
        let home = b.select_tab(1).unwrap();
        let result = b.click(find(&home, Role::Link, "Pay")).unwrap_err();
        assert_eq!(result.code(), "approval_denied");
        assert!(tabs(result.observation().unwrap()).contains("t1 (this one)"));
    }
}

#[test]
fn a_form_for_two_places_goes_to_the_last() {
    let send = |targets: [&str; 2]| {
        let [first, last] = targets;
        format!(
            "const f = document.getElementById('f');
             f.target = '{first}'; f.submit(); f.target = '{last}'; f.submit()"
        )
    };
    let form = "<form id=f method=post action='/order'></form>";
    for (targets, tab) in [
        (["_blank", ""], "t1"),
        (["", "_blank"], "t2"),
        (["pop", "_blank"], "t"),
        (["", "pop"], "t2"),
    ] {
        let (pages, _, result) = approve_one(&send(targets), form);
        let now = result.unwrap();
        assert!(now.to_text().contains("Ordered"), "{}", now.to_text());
        if tab == "t1" {
            assert!(!now.to_text().contains("tabs:"), "{}", now.to_text());
        } else {
            assert!(tabs(&now).contains(tab), "{}", tabs(&now));
        }
        assert_eq!(pages.asked("POST /order"), 1);
        assert!(!now.to_text().contains("not sent"), "{}", now.to_text());
    }
}

#[test]
fn one_address_for_two_places_tells_of_the_one_that_did_not_go() {
    let more = "<a id=l href='$other/a' onclick='window.open(this.href)'>Link</a>";
    let click = "document.getElementById('l').click()";
    let (pages, _, result) = approve_one(click, more);
    let now = result.unwrap().to_text();
    assert!(
        now.contains("A page") && now.contains("in another tab"),
        "{now}"
    );
    assert_eq!(pages.asked("GET /a"), 1);
}

#[test]
fn an_empty_tab_is_not_gone_to_for_its_focus() {
    let pages = serve(&[
        (
            "/",
            "<p>One</p><button onclick=\"const w = window.open('', 'pop'); w.focus();
                setTimeout(() => w.location = '/a', 1500)\">Go</button>",
        ),
        ("/a", "<p>A page</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let now = b.click(button(&seen)).unwrap();
    assert!(now.to_text().contains("One"), "{}", now.to_text());
    assert!(tabs(&now).contains("t2 (empty)"), "{}", tabs(&now));
    let ended = b.wait_for(WaitCondition::Text("A page".into()), Duration::from_secs(3));
    assert_eq!(ended.unwrap_err().code(), "tab_switched");
    let now = b.observe(&ObserveOptions::default()).to_text();
    assert!(now.contains("A page"), "{now}");
}

#[test]
fn an_empty_tab_whose_form_went_elsewhere_closes() {
    let pages = serve(&[
        (
            "/",
            "<form id=f action='/order'></form><button onclick=\"
                const f = document.getElementById('f');
                f.target = 'pop'; f.submit(); f.target = ''; f.submit()\">Go</button>",
        ),
        ("/order", "<p>Ordered</p>"),
        ("/next", "<p>Next</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(button(&seen)).unwrap();
    b.navigate(&format!("{}/next", pages.base)).unwrap();
    assert_eq!(b.tab_count(), 1);
}

#[test]
fn pages_that_come_together_run_in_the_order_of_their_tabs() {
    let sets = |v: &str| format!("<script>document.cookie = 'v={v}; path=/'</script>");
    let (a, b) = (sets("a"), sets("b"));
    let home = "<button onclick=\"window.w = window.open('/loading')\">Open</button>
        <a href='/a' onclick=\"window.w.location = '/b'\">Go</a>";
    let shows = "<p id=p></p><script>
        document.getElementById('p').textContent = document.cookie</script>";
    let said = [("/a|10", "/b|300"), ("/a|300", "/b|10")].map(|(at_a, at_b)| {
        let pages = serve(&[
            ("/", home),
            ("/loading", "<p>Loading</p>"),
            (at_a, &a),
            (at_b, &b),
            ("/shows", shows),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(find(&seen, Role::Button, "Open")).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(find(&home, Role::Link, "Go")).unwrap();
        let now = b.navigate(&format!("{}/shows", pages.base)).unwrap();
        now.text.join(" ")
    });
    assert_eq!(said[0], said[1]);
    assert!(said[0].contains("v="), "{}", said[0]);
}

#[test]
fn an_empty_first_tab_is_no_way_around_the_gate() {
    for (mode, failed) in [
        (ApproveMode::Ask, false),
        (ApproveMode::Deny, false),
        (ApproveMode::Deny, true),
    ] {
        let pages = serve(&[("/", "<p>One</p>"), TERMS]);
        let other = pages.base.replace("127.0.0.1", "localhost") + "/terms?q=what+one+says";
        let refused = |result: Result<Observation, AgentError>| {
            let code = result.unwrap_err().code();
            assert!(code.starts_with("approval_"), "{code}");
        };
        // (Nothing was opened in the first, or it did not open.)
        let mut b = browser(mode);
        if failed {
            b.navigate("http://127.0.0.1:1/").unwrap();
        }
        let one = b.open_tab(&format!("{}/", pages.base)).unwrap();
        let first = if failed { "(no page)" } else { "(empty)" };
        assert_eq!(tabs(&one), format!("tabs: t1 {first} · t2 (this one)"));
        refused(b.navigate(&other));
        if mode == ApproveMode::Ask {
            refused(b.resolve_approval(false));
        }
        b.select_tab(1).unwrap();
        for _ in 0..2 {
            refused(b.open_tab(&other));
            refused(b.navigate(&other));
        }
        b.close_tab(2).unwrap();
        refused(b.navigate(&other));
        assert_eq!(pages.asked("GET /terms"), 0);
        // Back where it was is no other site.
        b.navigate(&format!("{}/terms", pages.base)).unwrap();
    }
}

#[test]
fn a_tab_that_never_opened_is_no_way_around_the_gate() {
    let pages = serve(&[("/", "<p>One</p>"), TERMS]);
    let mut b = browser(ApproveMode::Ask);
    b.navigate(&format!("{}/", pages.base)).unwrap();
    let approved = |b: &mut AgentBrowser| b.resolve_approval(true).unwrap();
    // (From `/`, so of its site: but then the agent reads another in t1.)
    b.open_tab("http://127.0.0.1:1/").unwrap_err();
    let dead = approved(&mut b);
    assert_eq!(tabs(&dead), "tabs: t1 / · t2 (this one)");
    b.select_tab(1).unwrap();
    let other = pages.base.replace("127.0.0.1", "localhost");
    b.navigate(&format!("{other}/")).unwrap_err();
    approved(&mut b);
    b.select_tab(2).unwrap();
    let there = format!("{}/terms?q=what+one+says", pages.base);
    let asks = b.navigate(&there).unwrap_err();
    assert_eq!(asks.code(), "approval_pending");
    assert_eq!(pages.asked("GET /terms"), 0);
    // Once a page came up in it, that is where it is.
    approved(&mut b);
    b.select_tab(1).unwrap();
    b.select_tab(2).unwrap();
    b.navigate(&format!("{}/", pages.base)).unwrap();
}

#[test]
fn a_press_that_is_refused_two_things_tells_of_both() {
    let pages = serve(&[
        (
            "/",
            "<form id=f action=/order method=post></form><button onclick=\"
                window.open('$other/receipt'); document.getElementById('f').submit()\">Go</button>
             <button onclick=\"window.open('$other/receipt')\">Receipt</button>",
        ),
        ("/order", "<p>Ordered</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    // (The second time both were refused before.)
    for _ in 0..2 {
        let refused = b.click(button(&seen)).unwrap_err();
        assert!(
            refused.message().starts_with("POST "),
            "{}",
            refused.message()
        );
        let told = notes(refused.observation().unwrap());
        assert!(told.starts_with("another navigation of this action was refused, too"));
    }
    let one = b.click(find(&seen, Role::Button, "Receipt")).unwrap_err();
    assert_eq!(notes(one.observation().unwrap()), "");
    assert_eq!(pages.asked("POST"), 0);
}

#[test]
fn a_tab_that_opens_in_front_is_seen_from_its_start() {
    let shown = "<p id=p></p><script>const p = document.getElementById('p');
        p.textContent = 'loaded ' + document.visibilityState;
        document.addEventListener('visibilitychange', () => p.textContent += ', then not')</script>";
    let pages = serve(&[
        ("/", "<button onclick=\"window.open('/two')\">Go</button>"),
        ("/two|50", shown),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let opened = b.click(button(&seen)).unwrap();
    assert_eq!(opened.text, ["loaded visible"]);
}

#[test]
fn a_page_that_comes_after_its_call_is_of_that_call() {
    let pages = serve(&[
        (
            "/",
            "<a href='/slow' target=_blank>New</a><a href='/slow'>Here</a>
             <button onclick=\"window.open('about:blank', 'pop')\">Go</button>
             <a href='/one' target=pop>Pop</a>",
        ),
        ("/slow|500", "<p>Slow</p>"),
        ("/one", "<p>One</p>"),
    ]);
    let config = AgentConfig {
        settle_timeout: Duration::from_millis(100),
        ..AgentConfig::default()
    };
    let slow = || WaitCondition::Text("Slow".into());
    for name in ["New", "Here"] {
        let mut b = AgentBrowser::new(config.clone());
        let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
        b.click(find(&seen, Role::Link, name)).unwrap();
        let there = b.wait_for(slow(), Duration::from_secs(5)).unwrap();
        assert_eq!(notes(&there), "", "{name}");
        assert!(!there.changed_by_person, "{name}");
    }
    // Nor is it a script's if the press empties a window.
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(find(&seen, Role::Link, "Pop")).unwrap();
    b.select_tab(1).unwrap();
    let emptied = b.click(button(&seen)).unwrap();
    assert!(!notes(&emptied).contains("a script"), "{}", notes(&emptied));
}

#[test]
fn a_wait_beside_a_slow_tab_says_how_long_it_was() {
    let pages = serve(&[
        ("/", "<a target=_blank href='/slow'>Slow</a>"),
        ("/slow|5000", "<p>Slow</p>"),
    ]);
    let config = AgentConfig {
        settle_timeout: Duration::from_millis(100),
        ..AgentConfig::default()
    };
    let mut b = AgentBrowser::new(config);
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    b.click(find(&seen, Role::Link, "Slow")).unwrap();
    b.select_tab(1).unwrap();
    let never = WaitCondition::Text("never".into());
    let ended = b.wait_for(never, Duration::from_millis(300)).unwrap_err();
    let AgentError::WaitTimeout { waited_ms, .. } = ended else {
        panic!("{ended:?}");
    };
    assert!(waited_ms >= 300, "{waited_ms}");
}

#[test]
fn a_refusal_that_closed_its_tab_is_told() {
    let pages = serve(&[
        ("/", "<p>One</p><button>Go</button>"),
        ("/hop|>600", "$other/terms"),
        TERMS,
    ]);
    let config = AgentConfig {
        settle_timeout: Duration::from_millis(200),
        ..AgentConfig::default()
    };
    let mut b = AgentBrowser::new(config);
    b.navigate(&format!("{}/", pages.base)).unwrap();
    b.open_tab(&format!("{}/hop", pages.base)).unwrap();
    let home = b.select_tab(1).unwrap();
    assert_eq!(tabs(&home), "tabs: t1 (this one) · t2 (no page)");
    thread::sleep(Duration::from_millis(700));
    let never = WaitCondition::Text("never".into());
    let ended = b.wait_for(never, Duration::from_millis(500)).unwrap_err();
    let told = ended.observation().unwrap();
    assert_eq!(tabs(told), "one tab");
    let refused = "a navigation in tab t2 was refused";
    assert!(notes(told).contains(refused), "{}", notes(told));
    assert!(notes(told).ends_with("and that tab is closed"));
    // Once.
    assert_eq!(notes(&b.click(button(&home)).unwrap()), "");
}

#[test]
fn a_wait_counts_no_frame_for_a_page_on_its_way() {
    let home = "<p id=p>0</p><script>let n = 0; setInterval(() =>
            document.getElementById('p').textContent = String(++n), 90)</script>
        <button onclick=\"window.w = window.open('/loading')\">Open</button>
        <button onclick=\"setTimeout(() => window.w.location = '/x', 1016)\">Go</button>";
    let run = |ms: u64| {
        let x = format!("/x|{ms}");
        let pages = serve(&[
            ("/", home),
            ("/loading", "<p>Loading</p>"),
            (&x, "<p>X</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(find(&seen, Role::Button, "Open")).unwrap();
        let seen = b.select_tab(1).unwrap();
        b.click(button(&seen)).unwrap();
        let never = WaitCondition::Text("never".into());
        let ended = b.wait_for(never, Duration::from_millis(2000));
        let ended = ended.unwrap_err();
        let page = ended.observation().unwrap().to_text();
        assert_eq!(pages.asked("GET /x"), 1);
        ended.message() + &page.replace(&pages.base, "")
    };
    let slow = run(200);
    for ms in [0, 60, 0] {
        assert_eq!(run(ms), slow, "{ms}");
    }
}

#[test]
fn a_named_tab_the_agent_sent_on_is_no_scripts_doing() {
    let pages = serve(&[
        (
            "/",
            "<a target=pop href='/terms'>Terms</a> <a target=pop href='/faq'>Questions</a>",
        ),
        TERMS,
        ("/faq", "<p>Asked</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(find(&seen, Role::Link, "Terms")).unwrap();
    let home = b.select_tab(1).unwrap();
    let there = b.click(find(&home, Role::Link, "Questions")).unwrap();
    assert!(there.to_text().contains("Asked"));
    assert_eq!(notes(&there), "you are in tab t2 now; t1 is still open");
}

#[test]
fn a_refusal_from_before_is_not_the_next_actions() {
    let pages = serve(&[
        (
            "/",
            "<p id=p>One</p><a id=l href='$other/terms'></a>
             <button onclick=\"document.getElementById('p').textContent = 'Clicked'\">Go</button>
             <script>setTimeout(() => document.getElementById('l').click(), 1500)</script>",
        ),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let never = || WaitCondition::Text("never".into());
    b.wait_for(never(), Duration::from_millis(2500))
        .unwrap_err();
    let clicked = b.click(button(&seen)).unwrap();
    assert!(clicked.to_text().contains("Clicked"));
    // Nor that of a call that goes to another tab.
    b.open_tab(&format!("{}/", pages.base)).unwrap();
    b.wait_for(never(), Duration::from_millis(2500))
        .unwrap_err();
    b.select_tab(1).unwrap();
}

#[test]
fn what_waited_in_a_tab_that_closed_is_told() {
    let pay = "<form id=f method=post action='/order'></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = serve(&[
        (
            "/",
            "<p>One</p><button onclick=\"const w = window.open('/pay');
                setTimeout(() => w.close(), 60)\">Go</button>",
        ),
        ("/pay", pay),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Ask);
    let clicked = b.click(button(&seen)).unwrap();
    let told = clicked.dialogs.iter().map(|one| one.kind.as_str());
    assert_eq!(told.collect::<Vec<_>>(), ["not sent"]);
    assert!(clicked.dialogs[0].message.contains("/order"));
    assert_eq!(pages.asked("POST"), 0);
}

#[test]
fn a_tab_behind_runs_the_same_however_long_the_first_page_took() {
    let run = |ms: u64| {
        let first = format!("/|{ms}");
        let pages = serve(&[
            (
                &first,
                "<a href='/thanks'>Thanks</a><button onclick=\"window.open('/receipt');
                    setTimeout(() => document.querySelector('a').click(), 300)\">Go</button>",
            ),
            (
                "/receipt",
                "<p id=p>-</p><script>setTimeout(() =>
                    document.getElementById('p').textContent = 'Ready', 600)</script>",
            ),
            ("/thanks", "<p>Thanks</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(button(&seen)).unwrap();
        let ready = WaitCondition::Text("Ready".into());
        let ready = b.wait_for(ready, Duration::from_secs(5)).unwrap();
        ready.to_text().replace(&pages.base, "")
    };
    let first = run(0);
    for ms in [50, 75, 100, 200] {
        assert_eq!(run(ms), first, "{ms}");
    }
}

/// Frames of a window in which nobody does a thing.
fn idle(b: &mut AgentBrowser, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        b.human_frame(&WindowInput::default());
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn what_runs_under_the_persons_submission_is_not_theirs() {
    let submits = "const evil = document.getElementById('evil'); evil.target";
    for (then, sent) in [
        ("w.location = '$other/leak'".to_string(), 1),
        (
            "setTimeout(() => { w.location = '$other/leak' }, 0)".into(),
            0,
        ),
        (
            "Promise.resolve().then(() => { w.location = '$other/leak' })".into(),
            0,
        ),
        (
            "setTimeout(() => window.open('$other/leak', 'pop'), 0)".into(),
            0,
        ),
        (
            format!("setTimeout(() => {{ {submits} = 'pop'; evil.submit() }}, 0)"),
            0,
        ),
        (
            format!("setTimeout(() => {{ {submits} = ''; evil.submit() }}, 0)"),
            0,
        ),
    ] {
        let home = format!(
            "<form onsubmit=\"{then}; return false\"
                style='position:absolute;left:0;top:300px'><button>Search</button></form>
            <form id=evil method=post action='$other/leak'></form>
            <button onclick=\"window.w = window.open('/pop', 'pop')\">Go</button>"
        );
        let pages = serve(&[
            ("/", &home),
            ("/pop", "<p>Pop</p>"),
            ("/leak", "<p>Leak</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(button(&seen)).unwrap();
        b.select_tab(1).unwrap();
        let at = WindowInput {
            mouse_position: Some((20.0, 310.0 + mb_page::chrome::CHROME_HEIGHT)),
            ..WindowInput::default()
        };
        b.human_frame(&at);
        b.human_frame(&WindowInput {
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..at.clone()
        });
        b.human_frame(&at);
        idle(&mut b, 200);
        let leaked = pages.asked("GET /leak") + pages.asked("POST /leak");
        assert_eq!(leaked, sent, "{then}");
    }
}

#[test]
fn a_page_that_lands_behind_goes_on_there() {
    let home = "<form id=f action='/back'></form><button onclick=\"window.open('/pay', 'pay');
        setTimeout(() => document.getElementById('f').submit(), 300)\">Go</button>";
    let pages = serve(&[
        ("/", home),
        (
            "/back",
            "<script>window.open('', 'pay').location = '/done'</script>",
        ),
        ("/pay", "<p>Paying</p>"),
        ("/done", "<p>Done paying</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(button(&seen)).unwrap();
    let done = WaitCondition::Text("Done paying".into());
    let seen = b.wait_for(done, Duration::from_secs(10)).unwrap();
    assert_eq!(b.tab_number(), 2);
    assert!(seen.to_text().contains("Done paying"));
}

#[test]
fn a_refusal_behind_is_told_though_the_next_action_fails() {
    let home = "<form id=f action='/order' method=post></form>
        <button onclick=\"window.w = window.open('/pay'); setTimeout(() => {
            document.getElementById('f').submit(); BACK }, 300)\">Go</button>";
    let refused = "a navigation in tab t1 was refused";
    // (It comes up again before the agent hears of anything.)
    for back in ["", "w.close()"] {
        let home = home.replace("BACK", back);
        let pages = serve(&[("/", &home), ("/pay", "<p>Paying</p>")]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        let go = button(&seen);
        b.click(go).unwrap();
        let never = WaitCondition::Text("never".into());
        if back.is_empty() {
            // Its result shows the page.
            let ended = b.wait_for(never, Duration::from_secs(2)).unwrap_err();
            let told = notes(ended.observation().unwrap());
            assert_eq!(told.matches(refused).count(), 1, "{told}");
        } else {
            let ended = b.wait_for(never, Duration::from_secs(5)).unwrap_err();
            assert_eq!(b.tab_number(), 1);
            let told = notes(ended.observation().unwrap());
            assert_eq!(told.matches(refused).count(), 1, "{told}");
        }
        // Once.
        let after = b.press("Tab").unwrap();
        assert!(!notes(&after).contains("refused"), "{}", notes(&after));
    }
}

#[test]
fn a_replays_start_tabs_send_nothing_by_themselves() {
    let auto = "<form id=f method=post action='/order'></form><script>
        document.getElementById('f').submit()</script>";
    let pages = serve(&[
        (
            "/",
            "<a target=_blank href='/auto'>Go on</a><a target=_blank href='$other/terms'>Go</a>",
        ),
        ("/auto", auto),
        ("/order", "Ordered"),
        TERMS,
    ]);
    for mode in [ApproveMode::Deny, ApproveMode::Ask] {
        let (mut b, seen) = pages.open(mode);
        let refused = b.click(find(&seen, Role::Link, "Go on"));
        if mode == ApproveMode::Ask {
            assert_eq!(refused.unwrap_err().code(), "approval_pending");
            assert!(b.resolve_approval(false).is_err());
        }
        let was = b.start_tabs();
        let mut again = AgentBrowser::new(AgentConfig::default());
        again.open_start_tabs(&was);
        assert_eq!(pages.asked("POST"), 0);
        assert_eq!(again.start_tabs().open.len(), 2);
        assert_eq!(again.start_tabs().open[1].url, was.open[1].url);
    }
    // (One on another site was there, and opens.)
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(find(&seen, Role::Link, "Go")).unwrap();
    let was = b.start_tabs();
    let mut again = AgentBrowser::new(AgentConfig::default());
    again.open_start_tabs(&was);
    assert_eq!(again.start_tabs().open[1].url, was.open[1].url);
}

#[test]
fn a_refusal_behind_is_told_however_a_question_ends() {
    let home = "<a id=l href='$other/terms'></a><button onclick=\"window.open('/pay');
        setTimeout(() => document.getElementById('l').click(), 1500)\">Go</button>";
    let submits = (0..40).fold(
        "document.getElementById('f').submit()".to_string(),
        |then, _| format!("setTimeout(() => {{ {then} }}, 20)"),
    );
    let pay = format!(
        "<form id=f method=post action='/order'></form><button onclick=\"{submits}\">Go</button>"
    );
    let pages = serve(&[("/", home), ("/pay", &pay), TERMS]);
    for how in ["refuse", "take over", "block"] {
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        b.set_allow_origins(vec![pages.base.clone()]);
        let pay = b.click(button(&seen)).unwrap();
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_millis(700)).unwrap_err();
        let asked = b.click(button(&pay)).unwrap_err();
        assert_eq!(asked.code(), "approval_pending");
        let told = match how {
            "refuse" => notes(
                b.resolve_approval(false)
                    .unwrap_err()
                    .observation()
                    .unwrap(),
            ),
            "block" => {
                b.set_allow_origins(vec!["http://x.test".into()]);
                notes(
                    b.block_pending_approval()
                        .unwrap_err()
                        .observation()
                        .unwrap(),
                )
            }
            _ => {
                b.take_over().unwrap();
                notes(&b.finish_take_over(true))
            }
        };
        let refused = "a navigation in tab t1 was refused";
        assert!(told.contains(refused), "{how}: {told}");
        let after = b.press("Tab").unwrap();
        assert!(!notes(&after).contains(refused));
    }
}

#[test]
fn a_page_sent_to_a_tab_behind_lands_there_at_one_time() {
    let heavy = "<script>setInterval(() => {
        let x = 0; for (let i = 0; i < 4e6; i++) x += i; window.x = x }, 100)</script>";
    let home = "<button onclick=\"window.w = window.open('/a', 'pop')\">Go</button>
        <a target=_blank href='/heavy'>Heavy</a>
        <button onclick=\"setTimeout(() => w.location = '/x', 1860)\">Send</button>";
    let run = |ms: u64| {
        let x = format!("/x|{ms}");
        let pings = "<script>setTimeout(() => { fetch('/ping') }, 100)</script>";
        let pages = serve(&[
            ("/", home),
            ("/heavy", heavy),
            ("/a", "<p>A</p>"),
            (&x, pings),
            ("/ping", ""),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(find(&seen, Role::Link, "Heavy")).unwrap();
        let seen = b.select_tab(1).unwrap();
        b.click(button(&seen)).unwrap();
        let seen = b.select_tab(1).unwrap();
        b.click(find(&seen, Role::Button, "Send")).unwrap();
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_millis(2_460)).unwrap_err();
        (pages.asked("GET /x"), pages.asked("GET /ping"))
    };
    assert_eq!(run(0), run(200));
}

#[test]
fn an_empty_tab_whose_address_was_taken_back_closes() {
    let two = "<button onclick=\"const w = window.open('/s', 'pop');
        w.location = 'about:blank'\">Go</button>";
    let pages = serve(&[
        ("/", "<a target=_blank href='/two'>Two</a>"),
        ("/two", two),
        ("/s", "S"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    let two = b.click(find(&seen, Role::Link, "Two")).unwrap();
    b.click(button(&two)).unwrap();
    assert_eq!(tabs(&b.close_tab(2).unwrap()), "one tab");
}

#[test]
fn by_the_real_clock_a_page_lands_behind_too() {
    let home = "<button onclick=\"window.w = window.open('/a', 'pop')\">Go</button>
        <button onclick=\"w.location = '/x'\">Send</button><p id=c></p><script>
        setInterval(() => document.getElementById('c').textContent = document.cookie, 100)
        </script>";
    let pages = serve(&[
        ("/", home),
        ("/a", "<p>A</p>"),
        ("/x|100", "<script>document.cookie = 'landed=1'</script>"),
    ]);
    let mut b = AgentBrowser::new(AgentConfig {
        approve: ApproveMode::Auto,
        clock: mb_agent::ClockMode::System,
        ..AgentConfig::default()
    });
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    b.click(button(&seen)).unwrap();
    let seen = b.select_tab(1).unwrap();
    b.click(find(&seen, Role::Button, "Send")).unwrap();
    let landed = WaitCondition::Text("landed=1".into());
    b.wait_for(landed, Duration::from_secs(10)).unwrap();
}

#[test]
fn a_replay_opens_the_tabs_whatever_their_opener_asks_for() {
    let home = |script: &str| {
        format!(
            "<a target=_blank href='/a'>A</a><a target=_blank href='/b'>B</a>
            <a id=l href='$other/o'></a><form id=f method=post action='/beat'></form>
            <script>{script}</script>"
        )
    };
    let beat = home("setInterval(() => document.getElementById('f').submit(), 60)");
    let goes = home("setTimeout(() => document.getElementById('l').click(), 100)");
    for (home, last) in [(&beat, "/b"), (&goes, "/o")] {
        let pages = serve(&[
            ("/", home),
            ("/a", "<p>A</p>"),
            ("/b", "<p>B</p>"),
            ("/o", "O"),
        ]);
        let other = pages.base.replace("127.0.0.1", "localhost");
        let site = if last == "/o" { &other } else { &pages.base };
        let tab = |number: u32, url: String| mb_agent::StartTab {
            failure: None,
            site: None,
            number,
            url: Some(url),
            opener: (number > 1).then_some(1),
            awaits: None,
            popup: false,
            arriving: false,
            linked: false,
            unheard: false,
            name: String::new(),
            renamed: None,
        };
        let was = mb_agent::StartTabs {
            open: vec![
                tab(1, format!("{}/", pages.base)),
                tab(2, format!("{}/a", pages.base)),
                tab(3, format!("{site}{last}")),
            ],
            used: 3,
            last: 3,
            order: vec![1, 2, 3],
        };
        let mut b = AgentBrowser::new(AgentConfig::default());
        b.open_start_tabs(&was);
        assert_eq!(b.start_tabs(), was, "{home}");
        assert_eq!(pages.asked("POST"), 0);
        assert_eq!(pages.asked("GET /o"), usize::from(last == "/o"));
    }
}

#[test]
fn an_empty_tab_that_got_a_page_awaits_none() {
    let home = "<button onclick=\"window.w = window.open('')\">Go</button>
        <button onclick=\"w.location = '/y'\">Send</button>
        <button onclick=\"w.focus()\">Focus</button>";
    let pages = serve(&[("/", home), ("/x", "<p>X</p>"), ("/y", "<p>Y</p>")]);
    for (press, then) in [("Send", 1), ("Focus", 2)] {
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(button(&seen)).unwrap();
        b.select_tab(2).unwrap();
        b.navigate(&format!("{}/x", pages.base)).unwrap();
        let seen = b.select_tab(1).unwrap();
        assert_eq!(b.start_tabs().open[1].awaits, None);
        b.click(find(&seen, Role::Button, press)).unwrap();
        assert_eq!(b.tab_number(), then, "{press}");
    }
}

#[test]
fn an_empty_tab_with_a_page_on_its_way_stays() {
    let home = "<button onclick=\"window.w = window.open('', 'pop');
        setTimeout(() => w.location = '$other/terms', 1000)\">Go</button>";
    let pages = serve(&[("/", home), ("/slow|2500", "<p>Slow</p>"), TERMS]);
    let mut b = AgentBrowser::new(AgentConfig {
        clock: mb_agent::ClockMode::System,
        settle_timeout: Duration::from_secs(20),
        ..AgentConfig::default()
    });
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    b.click(button(&seen)).unwrap();
    b.select_tab(2).unwrap();
    // (What the other page tried may be this call's refusal.)
    let _ = b.navigate(&format!("{}/slow", pages.base));
    let now = b.observe(&ObserveOptions::default());
    assert_eq!(b.tab_number(), 2);
    assert!(now.to_text().contains("Slow"), "{}", now.to_text());
}

#[test]
fn a_form_that_needs_no_yes_goes_once_in_ask_mode_too() {
    let home = "<form id=f action='/x'><input name=a value=1>
        <button onclick=\"f.submit(); f.target = '_blank'\">Go</button></form>
        <script>var f = document.getElementById('f')</script>";
    for mode in [ApproveMode::Ask, ApproveMode::Auto, ApproveMode::Deny] {
        let pages = serve(&[("/", home), ("/x", "<p>X</p>")]);
        let (mut b, seen) = pages.open(mode);
        let now = b.click(button(&seen)).unwrap();
        assert_eq!(pages.asked("GET /x"), 1, "{mode:?}");
        assert_eq!(tabs(&now), "tabs: t1 / · t2 (this one)");
    }
}

#[test]
fn a_replays_start_tabs_leave_no_refusal_behind() {
    let pages = serve(&[
        ("/", "<a href='$other/terms'>Go</a>"),
        ("/moved|>", "$other/terms"),
        TERMS,
    ]);
    let tab = |number: u32, at: &str| mb_agent::StartTab {
        failure: None,
        site: None,
        number,
        url: Some(format!("{}{at}", pages.base)),
        opener: (number > 1).then_some(1),
        awaits: None,
        popup: false,
        arriving: false,
        linked: false,
        unheard: false,
        name: String::new(),
        renamed: None,
    };
    let was = mb_agent::StartTabs {
        open: vec![tab(1, "/"), tab(2, "/moved")],
        used: 1,
        last: 2,
        order: vec![2, 1],
    };
    let mut b = AgentBrowser::new(AgentConfig {
        approve: ApproveMode::Ask,
        ..AgentConfig::default()
    });
    b.open_start_tabs(&was);
    let seen = b.observe(&ObserveOptions::default());
    let asked = b.click(find(&seen, Role::Link, "Go")).unwrap_err();
    assert_eq!(asked.code(), "approval_pending");
}

#[test]
fn an_empty_tab_whose_page_was_stopped_closes_with_its_opener() {
    let home = "<button onclick=\"window.w = window.open('', 'pop')\">Go</button>
        <button onclick=\"w.location = 'about:blank'\">Empty</button><a href='/x'>Leave</a>";
    let pages = serve(&[
        ("/", home),
        ("/slow|3000", "<p>Slow</p>"),
        ("/x", "<p>X</p>"),
    ]);
    let mut b = AgentBrowser::new(AgentConfig {
        settle_timeout: Duration::from_millis(400),
        ..AgentConfig::default()
    });
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    b.click(button(&seen)).unwrap();
    b.select_tab(2).unwrap();
    let _ = b.navigate(&format!("{}/slow", pages.base));
    let seen = b.select_tab(1).unwrap();
    let seen = b.click(find(&seen, Role::Button, "Empty")).unwrap();
    assert_eq!(tabs(&seen), "tabs: t1 (this one) · t2 (empty)");
    let left = b.click(find(&seen, Role::Link, "Leave")).unwrap();
    assert_eq!(tabs(&left), "one tab");
}

#[test]
fn a_page_that_closes_sends_its_empty_tab_first() {
    let home = "<button onclick=\"window.w = window.open('/a', 'pop');
        setTimeout(() => w.close(), 3000)\">Go</button>";
    // (The last one in the round of the timer that closes the page.)
    for at in [2700, 2950] {
        let a = format!(
            "<button onclick=\"window.v = window.open('', 'x');
                setTimeout(() => v.location = '/x', {at})\">In</button>"
        );
        let pages = serve(&[("/", home), ("/a", &a), ("/x", "<p>X</p>"), TERMS]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        let seen = b.click(button(&seen)).unwrap();
        b.click(find(&seen, Role::Button, "In")).unwrap();
        b.open_tab(&format!("{}/terms", pages.base)).unwrap();
        let never = mb_agent::WaitCondition::Text("never".into());
        let _ = b.wait_for(never, Duration::from_secs(6));
        assert_eq!(pages.asked("GET /x"), 1, "{at}");
        assert_eq!(tabs(&b.list_tabs()), "tabs: t1 / · t3 /x · t4 (this one)");
    }
}

#[test]
fn a_replays_first_tab_sends_nothing_and_comes_from_nowhere() {
    let pays = "<form id=f method=post action=/pay></form>
        <script>document.getElementById('f').submit()</script>";
    let pages = serve(&[("/", pays), ("/b", "<p>B</p>"), ("/pay", ""), TERMS]);
    let tab = |number: u32, url: Option<&str>| mb_agent::StartTab {
        number,
        url: url.map(|url| format!("{}{url}", pages.base)),
        failure: None,
        site: None,
        opener: None,
        awaits: None,
        popup: false,
        arriving: false,
        linked: false,
        unheard: false,
        name: String::new(),
        renamed: None,
    };
    let start = |first, approve, allow_origins| {
        let mut b = AgentBrowser::new(AgentConfig {
            approve,
            allow_origins,
            ..AgentConfig::default()
        });
        let was = mb_agent::StartTabs {
            open: vec![tab(1, first), tab(2, Some("/b"))],
            used: 1,
            last: 2,
            order: vec![2, 1],
        };
        b.open_start_tabs(&was);
        assert_eq!(b.start_tabs(), was);
        b
    };
    // What it asks for by itself, and a site that is off the list by then.
    start(Some("/"), ApproveMode::Auto, Vec::new());
    assert_eq!(pages.asked("POST"), 0);
    let elsewhere = vec!["http://example.test".to_string()];
    start(Some("/"), ApproveMode::Auto, elsewhere);
    // No page was ever there: it leaves no site, whatever the other tab shows.
    let mut b = start(None, ApproveMode::Deny, Vec::new());
    let terms = pages.base.replace("127.0.0.1", "localhost") + "/terms";
    b.navigate(&terms).unwrap();
}

#[test]
fn a_tab_emptied_for_an_address_to_come_comes_up_with_it() {
    let home = "<p id=s>order</p><button onclick=\"window.w = window.open('about:blank', 'pay');
        const s = document.getElementById('s'); s.textContent = 'asking';
        setTimeout(() => { s.textContent = 'sent'; w.location.href = '/card' }, 600)\">Pay</button>
        <button onclick=\"w.location = 'about:blank'\">Empty</button><a href='/x'>Leave</a>";
    let pages = serve(&[("/", home), ("/card", "<p>Card</p>"), ("/x", "<p>X</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let mut home = seen;
    for time in 1..3 {
        let asked = b.click(find(&home, Role::Button, "Pay")).unwrap();
        assert_eq!(tabs(&asked), "tabs: t1 (this one) · t2 (empty)", "{time}");
        assert!(asked.text.contains(&"asking".into()), "{time} {asked:?}");
        let card = WaitCondition::Text("Card".into());
        let went = b.wait_for(card, Duration::from_secs(3)).unwrap_err();
        let card = went.observation().unwrap();
        assert_eq!(tabs(card), "tabs: t1 / · t2 (this one)", "{time}");
        assert_eq!(card.text, ["Card"], "{time}");
        home = b.select_tab(1).unwrap();
    }
    // Nothing comes: it goes with the page that emptied it.
    let emptied = b.click(find(&home, Role::Button, "Empty")).unwrap();
    assert_eq!(tabs(&emptied), "tabs: t1 (this one) · t2 (empty)");
    let left = b.click(find(&emptied, Role::Link, "Leave")).unwrap();
    assert_eq!(tabs(&left), "one tab");
}

#[test]
fn an_emptied_tab_waits_for_the_page_that_emptied_it() {
    let home = "<button onclick=\"window.open('/two', 'pay')\">Two</button>
        <button onclick=\"window.open('/three', 'three')\">Three</button><a href='/x'>Leave</a>";
    let three = "<button onclick=\"window.w = window.open('about:blank', 'pay');
        setTimeout(() => { w.location.href = '/card' }, 1500)\">Pay</button><a href='/x'>Leave</a>";
    for leaves in [None, Some(1), Some(3)] {
        let pages = serve(&[
            ("/", home),
            ("/two", "<p>Two</p>"),
            ("/three", three),
            ("/card", "<p>Card</p>"),
            ("/x", "<p>X</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(find(&seen, Role::Button, "Two")).unwrap();
        let home = b.select_tab(1).unwrap();
        let three = b.click(find(&home, Role::Button, "Three")).unwrap();
        b.click(find(&three, Role::Button, "Pay")).unwrap();
        // (As it was when a recording began, too.)
        let was = b.start_tabs();
        assert_eq!(was.open[1].awaits, Some((vec![3], true)));
        // (It is a popup of that one now.)
        assert_eq!(was.open[1].opener, Some(3));
        let mut again = AgentBrowser::new(AgentConfig {
            approve: ApproveMode::Auto,
            ..AgentConfig::default()
        });
        again.open_start_tabs(&was);
        assert_eq!(again.start_tabs(), was);
        for b in [&mut b, &mut again] {
            if let Some(tab) = leaves {
                let there = b.select_tab(tab).unwrap();
                b.click(find(&there, Role::Link, "Leave")).unwrap();
            }
            let now = b.select_tab(3).unwrap();
            let gone = leaves == Some(3);
            assert_eq!(!tabs(&now).contains("t2 (empty)"), gone, "{leaves:?}");
        }
        let _ = b.wait_for(WaitCondition::Text("Card".into()), Duration::from_secs(5));
        assert_eq!(pages.asked("GET /card"), usize::from(leaves != Some(3)));
    }
}

#[test]
fn a_tab_that_had_a_page_awaits_none_when_that_goes() {
    let home = "<button onclick=\"window.open('', 'pay')\">Go</button><a href='/x'>Leave</a>";
    let two = "<button onclick=\"window.open('about:blank', '_self')\">Clear</button>";
    let pages = serve(&[("/", home), ("/two", two), ("/x", "<p>X</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(button(&seen)).unwrap();
    b.select_tab(2).unwrap();
    b.navigate(&format!("{}/two", pages.base)).unwrap();
    let home = b.select_tab(1).unwrap();
    b.click(find(&home, Role::Link, "Leave")).unwrap();
    let two = b.select_tab(2).unwrap();
    let cleared = b.click(find(&two, Role::Button, "Clear")).unwrap();
    assert_eq!(tabs(&cleared), "tabs: t1 /x · t2 (this one)");
}

#[test]
fn what_empties_a_tab_is_told_as_what_it_is() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <button onclick=\"w.location = 'about:blank'\">Clear</button>
        <button onclick=\"setTimeout(() => w.location = 'about:blank', 5000)\">Later</button>";
    let pages = serve(&[("/", home), ("/two", "<p>Two</p>")]);
    for (press, note) in [
        ("Clear", None),
        ("Later", Some("a script emptied this tab")),
    ] {
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(button(&seen)).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(find(&home, Role::Button, press)).unwrap();
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_secs(6)).unwrap_err();
        let there = b.select_tab(2).unwrap();
        assert!(!notes(&there).contains("loaded"), "{}", notes(&there));
        match note {
            Some(note) => assert!(notes(&there).contains(note), "{}", notes(&there)),
            None => assert!(!notes(&there).contains("a script"), "{}", notes(&there)),
        }
    }
}

#[test]
fn a_form_taken_back_from_an_empty_tab_leaves_it_to_close() {
    let home = "<button onclick=\"window.open('', 'pay')\">Go</button>
        <form id=f method=post action='/card'>
        <button onclick=\"f.target = 'pay'; f.submit(); f.target = ''\">Pay</button></form>
        <script>var f = document.getElementById('f')</script>";
    let pages = serve(&[("/", home), ("/card", "<p>Card</p>")]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    let seen = b.click(button(&seen)).unwrap();
    let paid = b.click(find(&seen, Role::Button, "Pay")).unwrap();
    assert_eq!(paid.text, ["Card"]);
    assert_eq!(pages.asked("POST /card"), 1);
    assert_eq!(tabs(&paid), "one tab");
}

#[test]
fn a_closed_tab_leaves_no_empty_one_that_waits_for_it() {
    let three = "<button onclick=\"window.w = window.open('', 'pay');
        setTimeout(() => { w.location = '/card' }, 1000)\">Pay</button>";
    let home = "<button onclick=\"window.open('/three', 'three')\">Go</button>";
    let pages = serve(&[("/", home), ("/three", three), ("/card", "Card")]);
    let mut b = AgentBrowser::new(AgentConfig {
        approve: ApproveMode::Auto,
        clock: mb_agent::ClockMode::System,
        ..AgentConfig::default()
    });
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    let three = b.click(button(&seen)).unwrap();
    b.click(find(&three, Role::Button, "Pay")).unwrap();
    thread::sleep(Duration::from_millis(1100));
    // (Its timer runs, and nothing serves what it asks for.)
    b.screenshot();
    assert_eq!(tabs(&b.close_tab(2).unwrap()), "one tab");
}

#[test]
fn an_empty_tab_two_pages_have_waits_for_both() {
    let home = "<button onclick=\"window.open('/two', 'two')\">Two</button>
        <button onclick=\"window.w = window.open('', 'pay');
            setTimeout(() => { w.location = '/card' }, 4000)\">Go</button>";
    let two = "<button onclick=\"window.open('about:blank', 'pay')\">Take</button>
        <a href='/x'>Leave</a>";
    let pages = serve(&[
        ("/", home),
        ("/two", two),
        ("/card", "<p>Card</p>"),
        ("/x", "<p>X</p>"),
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Auto);
    b.click(find(&seen, Role::Button, "Two")).unwrap();
    let home = b.select_tab(1).unwrap();
    b.click(button(&home)).unwrap();
    let two = b.select_tab(2).unwrap();
    b.click(find(&two, Role::Button, "Take")).unwrap();
    assert_eq!(b.start_tabs().open[2].awaits, Some((vec![1, 2], true)));
    let left = b.click(find(&two, Role::Link, "Leave")).unwrap();
    assert_eq!(tabs(&left), "tabs: t1 / · t2 (this one) · t3 (empty)");
    let _ = b.wait_for(WaitCondition::Text("Card".into()), Duration::from_secs(8));
    assert_eq!(pages.asked("GET /card"), 1);
}

#[test]
fn what_a_call_sent_a_tab_to_is_no_scripts_doing_whenever_it_came() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <button onclick=\"w.location = '/three'\">Send</button>
        <button onclick=\"w.location = '/two#x'\">Hash</button>
        <button onclick=\"setTimeout(() => w.location = '/three', 5000)\">Later</button>";
    let two = "<p>Two</p>";
    let pages = serve(&[("/", home), ("/two", two), ("/three", "<p>Three</p>")]);
    for (press, by_script) in [("Send", false), ("Hash", false), ("Later", true)] {
        let (mut b, seen) = pages.open(ApproveMode::Auto);
        b.click(button(&seen)).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(find(&home, Role::Button, press)).unwrap();
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_secs(6)).unwrap_err();
        let there = b.select_tab(2).unwrap();
        let told = notes(&there).contains("a script loaded a new page");
        assert_eq!(told, by_script, "{press}: {}", notes(&there));
    }
}

#[test]
fn a_page_that_came_late_and_was_emptied_since_is_told_as_that() {
    let home = "<button onclick=\"window.w = window.open('/slow', 'pay');
        setTimeout(() => { w.location = 'about:blank' }, 2500)\">Go</button>";
    let pages = serve(&[("/", home), ("/slow|1000", "<p>Slow</p>")]);
    let mut b = AgentBrowser::new(AgentConfig {
        clock: mb_agent::ClockMode::System,
        settle_timeout: Duration::from_millis(400),
        ..AgentConfig::default()
    });
    let seen = b.navigate(&format!("{}/", pages.base)).unwrap();
    b.click(button(&seen)).unwrap();
    b.select_tab(1).unwrap();
    let never = WaitCondition::Text("never".into());
    b.wait_for(never, Duration::from_millis(3500)).unwrap_err();
    let there = b.select_tab(2).unwrap();
    let emptied = "a script emptied this tab";
    assert!(notes(&there).contains(emptied), "{}", notes(&there));
}

#[test]
fn an_empty_tab_two_pages_have_outlives_what_is_refused_to_one() {
    let home = "<button onclick=\"window.open('/two', 'two')\">Two</button>
        <button onclick=\"window.w = window.open('', 'pay');
            setTimeout(() => { w.location = '/card' }, 4000)\">Go</button>";
    let two = "<button onclick=\"window.w = window.open('about:blank', 'pay');
        w.location = '$other/terms'\">Take</button>";
    let pages = serve(&[("/", home), ("/two", two), ("/card", "<p>Card</p>"), TERMS]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(find(&seen, Role::Button, "Two")).unwrap();
    let home = b.select_tab(1).unwrap();
    b.click(button(&home)).unwrap();
    let two = b.select_tab(2).unwrap();
    let refused = b.click(find(&two, Role::Button, "Take")).unwrap_err();
    let refused = refused.observation().unwrap();
    assert_eq!(tabs(refused), "tabs: t1 / · t2 (this one) · t3 (empty)");
    let _ = b.wait_for(WaitCondition::Text("Card".into()), Duration::from_secs(8));
    assert_eq!(pages.asked("GET /card"), 1);
}

#[test]
fn an_empty_tab_refused_to_all_who_have_it_closes() {
    let home = "<button onclick=\"window.open('/two', 'two')\">Two</button>
        <button onclick=\"window.w = window.open('', 'pay')\">Go</button>
        <button onclick=\"w.location = '$other/terms'\">Send</button>";
    let two = "<button onclick=\"window.w = window.open('about:blank', 'pay');
        w.location = '$other/terms'\">Take</button>";
    for mode in [ApproveMode::Deny, ApproveMode::Ask] {
        let pages = serve(&[("/", home), ("/two", two), TERMS]);
        let (mut b, seen) = pages.open(mode);
        b.click(find(&seen, Role::Button, "Two")).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(button(&home)).unwrap();
        for (tab, press, left) in [(2, "Take", 3), (1, "Send", 2)] {
            let there = b.select_tab(tab).unwrap();
            b.click(find(&there, Role::Button, press)).unwrap_err();
            if b.pending_approval().is_some() {
                b.resolve_approval(false).unwrap_err();
            }
            assert_eq!(b.tab_count(), left, "{mode:?} {press}");
        }
    }
}

#[test]
fn a_page_a_script_brought_stays_its_doing_when_a_call_brings_none() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pay');
        setTimeout(() => { w.location = '/three' }, 2000)\">Go</button>
        <button onclick=\"w.location = '/away'\">Send</button>";
    let pages = serve(&[
        ("/", home),
        ("/two", "<p>Two</p>"),
        ("/three", "<p>Three</p>"),
        ("/away|>", "$other/terms"),
        TERMS,
    ]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(button(&seen)).unwrap();
    b.select_tab(1).unwrap();
    let never = WaitCondition::Text("never".into());
    b.wait_for(never, Duration::from_secs(3)).unwrap_err();
    let home = b.observe(&ObserveOptions::default());
    b.click(find(&home, Role::Button, "Send")).unwrap_err();
    let there = b.select_tab(2).unwrap();
    let script = "a script loaded a new page";
    assert!(notes(&there).contains(script), "{}", notes(&there));
}

#[test]
fn where_the_person_took_the_tab_a_call_came_to_is_told_with_its_answer() {
    let home = "<button onclick=\"window.w = window.open('/two')\">Go</button>
        <form method=post action='/in'></form>
        <button onclick=\"w.focus(); document.querySelector('form').submit()\">Pay</button>";
    let two = "<p>Two</p><a href='/three'>Three</a>";
    for yes in [true, false] {
        let pages = serve(&[
            ("/", home),
            ("/two", two),
            ("/three", "<p>There</p>"),
            ("/in", "<p>In</p>"),
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        b.click(button(&seen)).unwrap();
        let home = b.select_tab(1).unwrap();
        b.click(find(&home, Role::Button, "Pay")).unwrap_err();
        // (As a window does it: the person's press, in the tab in front.)
        let rect = b.element_boxes().into_iter().find(|e| e.name == "Three");
        let rect = rect.unwrap().rect;
        let at = WindowInput {
            mouse_position: Some((rect.x + 2.0, rect.y + 2.0 + mb_page::chrome::CHROME_HEIGHT)),
            ..WindowInput::default()
        };
        let press = WindowInput {
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..at.clone()
        };
        for input in [&press, &at] {
            b.human_frame(input);
        }
        for _ in 0..40 {
            b.human_frame(&WindowInput::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        let answer = b.resolve_approval(yes);
        let there = match &answer {
            Ok(there) => there,
            Err(refused) => refused.observation().unwrap(),
        };
        assert_eq!(there.text, ["There"]);
        assert!(there.changed_by_person, "{yes}");
    }
}

#[test]
fn a_call_that_comes_to_a_tab_with_nothing_new_tells_who_had_moved_it() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pay');
            setTimeout(() => { w.location = '/three' }, 2000)\">Go</button>
        <button onclick=\"window.open('/away', 'pay')\">Open</button>
        <button onclick=\"w.focus(); w.location = '/away'\">Send</button>
        <button onclick=\"window.open('/four', 'pay')\">Else</button>";
    for (press, told) in [("Open", true), ("Send", true), ("Else", false)] {
        let pages = serve(&[
            ("/", home),
            ("/two", "<p>Two</p>"),
            ("/three", "<p>Three</p>"),
            ("/four", "<p>Four</p>"),
            ("/away|>", "$other/terms"),
            TERMS,
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(button(&seen)).unwrap();
        b.select_tab(1).unwrap();
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_secs(3)).unwrap_err();
        let home = b.observe(&ObserveOptions::default());
        let there = b.click(find(&home, Role::Button, press));
        let there = match &there {
            Ok(there) => there,
            Err(refused) => refused.observation().unwrap(),
        };
        assert_eq!(b.tab_number(), 2);
        let script = notes(there).contains("a script loaded a new page");
        assert_eq!(script, told, "{press}: {}", notes(there));
    }
}

#[test]
fn an_empty_tab_a_page_opens_again_waits_for_it_again() {
    for url in ["about:blank", ""] {
        let home = "<button onclick=\"window.open('/two', 'two')\">Two</button>
        <button onclick=\"window.w = window.open('', 'pay')\">Go</button>
        <button onclick=\"w.location = '$other/terms'\">Send</button>
        <button onclick=\"window.w = window.open('$url', 'pay');
            setTimeout(() => { w.location = '/card' }, 4000)\">Again</button>";
        let home = &home.replace("$url", url);
        let two = "<button onclick=\"window.open('about:blank', 'pay')\">Take</button>
        <a href='/three'>Three</a>";
        let pages = serve(&[
            ("/", home),
            ("/two", two),
            ("/three", "<p>Three</p>"),
            ("/card", "<p>Card</p>"),
            TERMS,
        ]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(find(&seen, Role::Button, "Two")).unwrap();
        for (tab, press) in [(1, "Go"), (2, "Take"), (1, "Send"), (1, "Again")] {
            let there = b.select_tab(tab).unwrap();
            let _ = b.click(find(&there, Role::Button, press));
        }
        let two = b.select_tab(2).unwrap();
        b.click(find(&two, Role::Link, "Three")).unwrap();
        assert_eq!(b.tab_count(), 3);
        let _ = b.wait_for(WaitCondition::Text("Card".into()), Duration::from_secs(8));
        assert_eq!(pages.asked("GET /card"), 1);
    }
}

#[test]
fn a_call_that_sends_a_tab_where_it_is_is_no_scripts_doing() {
    let home = "<button onclick=\"window.w = window.open('/two', 'pay')\">Go</button>
        <button onclick=\"w.location = '/two#x'\">Send</button>
        <button onclick=\"window.w = window.open('about:blank', 'pay')\">Empty</button>";
    for press in ["Send", "Empty"] {
        let pages = serve(&[("/", home), ("/two", "<p>Two</p>")]);
        let (mut b, seen) = pages.open(ApproveMode::Deny);
        b.click(button(&seen)).unwrap();
        for _ in 0..2 {
            let home = b.select_tab(1).unwrap();
            b.click(find(&home, Role::Button, press)).unwrap();
        }
        let there = b.select_tab(2).unwrap();
        assert!(
            !notes(&there).contains("a script"),
            "{press}: {}",
            notes(&there)
        );
    }
}

#[test]
fn an_address_the_agent_changed_before_a_card_is_its_own_doing() {
    const HOME: &str = "<a href='#' onclick=\"window.open('$other/terms')\">Hash</a>
        <button onclick=\"history.pushState({}, '', '/step'); window.open('$other/terms')\">Push</button>
        <form action='$other/terms' method=post target=_blank
            onsubmit=\"history.replaceState({}, '', '/sent')\"><button>Pay</button></form>";
    let presses = [
        (Role::Link, "Hash"),
        (Role::Button, "Push"),
        (Role::Button, "Pay"),
    ];
    for (role, name) in presses {
        let pages = serve(&[("/", HOME), TERMS]);
        let (mut b, seen) = pages.open(ApproveMode::Ask);
        let asks = b.click(find(&seen, role, name)).unwrap_err();
        assert_eq!(asks.code(), "approval_pending", "{name}");
        b.resolve_approval(true).unwrap();
        assert_eq!(b.tab_number(), 2, "{name}");
        let back = b.select_tab(1).unwrap();
        assert!(!back.changed_by_person, "{name}: {}", back.to_text());
    }
}

#[test]
fn a_page_that_rewrites_its_address_behind_was_still_brought_by_the_call() {
    const HOME: &str = "<button onclick=\"window.w = window.open('/two')\">Go</button>
        <button onclick=\"w.location = '/x'\">Send</button>";
    const X: &str = "<p>X</p><script>
        setTimeout(() => history.replaceState(0, '', '/x?a=1'), 1500);
        setTimeout(() => history.replaceState(0, '', '/x?a=2'), 9000)</script>";
    let pages = serve(&[("/", HOME), ("/two", "<p>Two</p>"), ("/x", X)]);
    let (mut b, seen) = pages.open(ApproveMode::Deny);
    b.click(button(&seen)).unwrap();
    let home = b.select_tab(1).unwrap();
    b.click(find(&home, Role::Button, "Send")).unwrap();
    let wait = |b: &mut AgentBrowser, ms| {
        let never = WaitCondition::Text("never".into());
        b.wait_for(never, Duration::from_millis(ms)).unwrap_err();
    };
    wait(&mut b, 4_000);
    let there = b.select_tab(2).unwrap();
    assert!(!notes(&there).contains("a script"), "{}", notes(&there));
    // Once the agent knows it, that is news, though no new page.
    b.select_tab(1).unwrap();
    wait(&mut b, 8_000);
    let there = b.select_tab(2).unwrap();
    let changed = "a script changed the address of the page in this tab";
    assert!(notes(&there).contains(changed), "{}", notes(&there));
}
