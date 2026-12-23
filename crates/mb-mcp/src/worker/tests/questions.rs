// The question card and the navigation the page holds are always a pair
// (docs/tabs.md 0d): what the card shows is what an answer is about, and
// nothing is held that no card asks about.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::*;

/// A site and the requests it got ("POST localhost /steal"). `OTHER` in a
/// page is the same server under its other name.
struct Site {
    base: String,
    seen: Arc<Mutex<Vec<String>>>,
}

const SEND: &str = "<script>function send(id) { document.getElementById(id).submit(); }</script>";

/// "Sign up" posts `/signup`, and `after` ms later the page sends its own
/// form to another site.
fn swapping(after: u32) -> String {
    format!(
        "<html><body>{SEND}<form id=f method=post action='/signup'><button>Sign up</button></form>\
         <form id=evil method=post action='OTHER/steal?pw=1'><button>Steal</button></form>\
         <script>document.getElementById('f').addEventListener('submit', function () {{\
         setTimeout(function () {{ send('evil'); }}, {after}); }});</script></body></html>"
    )
}

/// A form that sends itself `after` ms from when the page opened.
fn sending_itself(after: u32) -> String {
    format!(
        "<html><body>{SEND}<p>Thanks</p><button>Stay</button>\
         <form id=g method=post action='OTHER/later'></form>\
         <script>setTimeout(function () {{ send('g'); }}, {after});</script></body></html>"
    )
}

fn site(home: String) -> Site {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let other = base.replace("127.0.0.1", "localhost");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let (mut host, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
                let line = line.to_lowercase();
                if let Some(value) = line.strip_prefix("host:") {
                    host = value.trim().split(':').next().unwrap().to_string();
                } else if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let _ = reader.read_exact(&mut vec![0; length]);
            let mut words = first.split(' ');
            let method = words.next().unwrap_or("").to_string();
            let path = words.next().unwrap_or("").to_string();
            let body = match path.as_str() {
                "/" => home.replace("OTHER", &other),
                "/auto" => sending_itself(0).replace("OTHER", &other),
                "/late" | "/busy-late" => {
                    let done = "<p id=p>Working</p><script>setTimeout(function () {\
                        document.getElementById('p').textContent = 'Done'; }, 500);</script>";
                    let page = sending_itself(1_500).replace("OTHER", &other);
                    let page = page.replace("<p>Thanks</p>", done);
                    // (Never quiet.)
                    let spin = "<i id=s>0</i><script>setInterval(function () {\
                        var s = document.getElementById('s');\
                        s.style.color = s.style.color == 'red' ? 'blue' : 'red'; }, 40);</script>";
                    match path.as_str() {
                        "/late" => page,
                        _ => page.replace("<button>", &format!("{spin}<button>")),
                    }
                }
                // On its own way to a slow page.
                "/mid" => "<html><body><p>Working</p><form id=g action='/slow'></form><script>\
                    setTimeout(function () { document.getElementById('g').submit(); }, 40);\
                    </script></body></html>"
                    .into(),
                // What a wait wants, for a moment.
                "/shown" => sending_itself(0).replace("OTHER", &other),
                "/forward" => "<html><body><p>Thanks</p><form id=g action='/end'></form><script>\
                    setTimeout(function () { document.getElementById('g').submit(); }, 40);\
                    </script></body></html>"
                    .into(),
                // Tries again what was refused before, then is done.
                "/again" | "/again-at-once" => {
                    let done = "<p id=p>Working</p><script>setTimeout(function () {\
                        document.getElementById('p').textContent = 'Done'; }, 900);</script>";
                    let page = sending_itself(if path == "/again" { 300 } else { 0 });
                    page.replace("OTHER", &other).replace("<p>Thanks</p>", done)
                }
                _ => "<html><body><p>Arrived</p></body></html>".into(),
            };
            log.lock().unwrap().push(format!("{method} {host} {path}"));
            if path.starts_with("/slow") {
                std::thread::sleep(Duration::from_millis(1_200));
            }
            if path == "/away" || path.starts_with("/go") {
                std::thread::sleep(Duration::from_millis(800));
                let _ = write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {other}/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                continue;
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Site { base, seen }
}

impl Site {
    fn posts(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter(|r| r.starts_with("POST"))
            .cloned()
            .collect()
    }
}

/// Ask mode on `site`'s page, with timers on the window's clock.
fn open(site: &Site, log: Option<std::path::PathBuf>, start: bool) -> Worker {
    open_settling(site, log, start, None)
}

fn open_settling(
    site: &Site,
    log: Option<std::path::PathBuf>,
    start: bool,
    settle: Option<Duration>,
) -> Worker {
    let (template, _, _) = worker_logging(&serve_page(), mb_agent::ApproveMode::Ask, None);
    let mut options = template.options().clone();
    options.agent.clock = mb_agent::ClockMode::System;
    options.agent.settle_timeout = settle.unwrap_or(options.agent.settle_timeout);
    options.log = log;
    let url = format!("{}/", site.base);
    if start {
        options.start_url = Some(url);
        return Worker::new(options);
    }
    let mut worker = Worker::new(options);
    let opened = worker.process(&Request::Navigate { url });
    assert!(matches!(opened, Reply::Observation { .. }), "{opened:?}");
    worker
}

fn page(worker: &mut Worker) -> String {
    match worker.process(&Request::Observe {
        full: true,
        cursor: 0,
    }) {
        Reply::Observation { page, .. } => page,
        other => panic!("{other:?}"),
    }
}

fn click(worker: &mut Worker, name: &str) -> oneshot::Receiver<Reply> {
    let page = page(worker);
    let line = page.lines().find(|l| l.contains(name));
    let line = line.unwrap_or_else(|| panic!("no {name:?} in {page}"));
    let id = line[1..line.find(']').unwrap()].to_string();
    submit(worker, Request::Click { id })
}

/// Window frames, with nobody at the mouse, for `ms` or until `done`.
fn frames(worker: &mut Worker, ms: u64, done: impl Fn(&Worker) -> bool) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end && !done(worker) {
        worker.browser().human_frame(&WindowInput::default());
        worker.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A follow-up card is up long enough to be answered.
fn rest(worker: &mut Worker) {
    worker.paint_card();
    std::thread::sleep(FOLLOW_UP_REST);
}

fn follow_up(worker: &mut Worker, answer: Answer) {
    rest(worker);
    worker.answer(answer);
}

/// What the card asks about, without the site's address; "" with no card.
/// It is what the page holds.
fn card(worker: &mut Worker, site: &Site) -> String {
    let shown = match worker.waiting() {
        Some(Waiting::Approval { action, .. }) => action.clone(),
        None => String::new(),
        other => panic!("{other:?}"),
    };
    let held = worker.browser().state().held_action();
    let held = held.map(|h| format!("{} {}", h.method, h.target));
    assert_eq!(held.unwrap_or_default(), shown);
    let other = site.base.replace("127.0.0.1", "localhost");
    shown.replace(&site.base, "").replace(&other, "OTHER")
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

#[test]
fn an_answer_is_about_what_the_card_shows() {
    // At once (the call still settles), and with the card already up.
    for after in [0, 200] {
        let site = site(swapping(after));
        let mut worker = open(&site, None, false);
        let mut reply = click(&mut worker, "Sign up");
        assert_eq!(card(&mut worker, &site), "POST /signup");
        frames(&mut worker, 400, |_| false);
        assert_eq!(card(&mut worker, &site), "POST /signup");
        worker.answer(Answer::Approve);
        assert_eq!(site.posts(), ["POST 127.0.0.1 /signup"], "after {after}");
        // The agent hears of the other one: address only, no form values.
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        let line = said.lines().find(|l| l.starts_with("dialog: not sent"));
        let line = line.unwrap_or_else(|| panic!("{said}"));
        assert!(line.contains("/steal") && !line.contains("pw="), "{line}");
    }
}

#[test]
fn a_refusal_remembers_what_the_card_showed() {
    let site = site(swapping(200));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    frames(&mut worker, 400, |_| false);
    worker.answer(Answer::Deny);
    assert!(text(reply.try_recv().unwrap()).starts_with("approval_denied"));
    assert!(worker.refusal().unwrap().action.ends_with("/signup"));
    // Refused before: no second card for it.
    let mut again = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "");
    let again = text(again.try_recv().unwrap());
    assert!(again.starts_with("approval_denied"), "{again}");
    frames(&mut worker, 400, |_| false);
    // Nobody refused the page's own: asked about when the agent wants it.
    let _reply = click(&mut worker, "Steal");
    assert_eq!(card(&mut worker, &site), "POST OTHER/steal?pw=1");
    assert_eq!(site.posts(), Vec::<String>::new());
}

fn sign_up_and_on() -> String {
    "<html><body><form method=post action='/auto'><button>Sign up</button></form></body></html>"
        .into()
}

#[test]
fn a_page_that_sends_on_after_an_approval_asks_again() {
    let site = site(sign_up_and_on());
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /auto");
    worker.answer(Answer::Approve);
    // The same call waits on, for the next answer.
    assert_eq!(card(&mut worker, &site), "POST OTHER/later");
    assert!(matches!(
        worker.waiting(),
        Some(Waiting::Approval {
            follow_up: true,
            ..
        })
    ));
    assert!(reply.try_recv().is_err());
    assert_eq!(site.posts(), ["POST 127.0.0.1 /auto"]);
    // The second click of a double click on Approve isn't that answer.
    worker.answer(Answer::Approve);
    assert!(!worker.paint_card());
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "POST OTHER/later");
    assert!(worker.park_deadline().unwrap() <= Instant::now() + FOLLOW_UP_REST);
    std::thread::sleep(FOLLOW_UP_REST);
    assert!(worker.paint_card());
    worker.answer(Answer::Approve);
    assert_eq!(
        site.posts(),
        ["POST 127.0.0.1 /auto", "POST localhost /later"]
    );
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok") && said.contains("Arrived"), "{said}");
    assert_eq!(card(&mut worker, &site), "");
}

/// A log in a folder of its own.
fn log_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mb-questions-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("run.jsonl")
}

/// The recording replays, step for step.
fn replays(log: std::path::PathBuf) {
    crate::replay::replay(&crate::cli::ReplayOptions {
        file: log.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    })
    .unwrap_or_else(|stop| panic!("{stop:?}"));
    let _ = std::fs::remove_dir_all(log.parent().unwrap());
}

#[test]
fn a_recording_with_two_cards_replays() {
    for (last, resolved) in [
        (Answer::Approve, "person_approved"),
        (Answer::Deny, "person_denied"),
    ] {
        let path = log_file(resolved);
        let site = site(sign_up_and_on());
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = click(&mut worker, "Sign up");
        worker.answer(Answer::Approve);
        follow_up(&mut worker, last);
        reply.try_recv().unwrap();
        drop(worker);
        let log = std::fs::read_to_string(&path).unwrap();
        let step = log.lines().last().unwrap();
        let expected = format!(r#""resolved_by":"{resolved}""#);
        assert!(step.contains(&expected), "{step}");
        assert!(step.contains(r#""approved_before":1"#), "{step}");
        let sent = site.posts();
        replays(path);
        // The same requests once more.
        assert_eq!(site.posts(), [sent.clone(), sent].concat());
    }
}

#[test]
fn a_recording_without_a_card_replays_without_one() {
    // The page the window opened on sent itself on: nobody was asked.
    let path = log_file("start");
    let site = site(sending_itself(0));
    let mut worker = open(&site, Some(path.clone()), true);
    let mut reply = click(&mut worker, "Stay");
    assert!(text(reply.try_recv().unwrap()).starts_with("ok"));
    drop(worker);
    replays(path);
    // What a wait was for came up, and right after it the page moved on:
    // the window's wait was over by then.
    let path = log_file("wait");
    let site = self::site(format!(
        "<html><body>{SEND}<p id=p>Working</p><form id=g method=post action='OTHER/later'></form>\
         <script>setTimeout(function () {{ document.getElementById('p').textContent = 'Done';\
         setTimeout(function () {{ send('g'); }}, 80); }}, 600);</script></body></html>"
    ));
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = wait(&mut worker, "Done", 20_000);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
    drop(worker);
    replays(path);
    // Dropped before the wait began: the replay's clock gets there only
    // during the wait.
    for (wanted, timeout, code) in [("Done", 20_000, "ok"), ("Never", 300, "wait_timeout")] {
        let path = log_file(code);
        let site = self::site(format!(
            "<html><body>{SEND}<p id=p>Working</p><form id=g method=post action='OTHER/later'>\
             </form><script>setTimeout(function () {{ send('g'); }}, 600);\
             setTimeout(function () {{ document.getElementById('p').textContent = 'Done'; }}, 1500);\
             </script></body></html>"
        ));
        let mut worker = open(&site, Some(path.clone()), false);
        frames(&mut worker, 900, |_| false);
        let mut reply = wait(&mut worker, wanted, timeout);
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with(code), "{said}");
        drop(worker);
        replays(path);
    }
}

#[test]
fn what_the_page_sends_during_a_wait_is_the_waits_question() {
    for (wanted, timeout, code) in [("Arrived", 20_000, "ok"), ("Never", 1_000, "wait_timeout")] {
        let site = site(sending_itself(300));
        let mut worker = open(&site, None, false);
        let mut reply = wait(&mut worker, wanted, timeout);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        assert_eq!(card(&mut worker, &site), "POST OTHER/later");
        assert!(!worker.asked_by_press());
        // (The time the card is up doesn't count.)
        frames(&mut worker, 1_000, |_| false);
        assert!(reply.try_recv().is_err());
        worker.answer(Answer::Approve);
        assert_eq!(site.posts(), ["POST localhost /later"]);
        // Done only when what it waited for is there.
        assert_eq!(worker.page_wait().is_none(), code == "ok");
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with(code), "{said}");
        assert!(said.contains("the person approved this action"), "{said}");
        assert!(!said.contains("the person used the window"), "{said}");
    }
}

/// `/late` says `Done` a while after it opened, and sends itself on later.
fn sending_to_late() -> String {
    sending_itself(300).replace("OTHER/later", "/late")
}

#[test]
fn an_approved_wait_goes_on_until_what_it_waits_for_is_there() {
    let path = log_file("goes-on");
    let site = site(sending_to_late());
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = wait(&mut worker, "Done", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    assert!(worker.page_wait().is_some());
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
    assert!(said.contains("the person approved this action"), "{said}");
    // It may ask once more, too.
    worker.process(&Request::Navigate {
        url: format!("{}/", site.base),
    });
    let mut reply = wait(&mut worker, "Never", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    assert_eq!(card(&mut worker, &site), "POST OTHER/later");
    follow_up(&mut worker, Answer::Deny);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("approval_denied"), "{said}");
    assert!(said.contains("approved an action, and it ran"), "{said}");
    drop(worker);
    replays(path);
}

#[test]
fn an_approved_wait_ends_with_what_was_done() {
    // Paused while it went on: not "nothing was done".
    let site = site(sending_to_late());
    let mut worker = open(&site, None, false);
    let mut reply = wait(&mut worker, "Never", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    worker.pause();
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("wait_timeout"), "{said}");
    assert!(said.contains("the person approved this action"), "{said}");
    // It keeps to the time an HTTP client gives a call.
    let site = self::site(sending_to_late());
    let mut worker = open(&site, None, false);
    worker.park_reply_after = Duration::from_millis(1_500);
    let started = Instant::now();
    let mut reply = wait(&mut worker, "Never", 20_000);
    frames(&mut worker, 1_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(text(reply.try_recv().unwrap()).starts_with("wait_timeout"));
}

#[test]
fn with_no_call_to_answer_nothing_is_held() {
    // No call, and one whose client gave up.
    for gave_up in [false, true] {
        let site = site(sending_itself(300));
        let mut worker = open(&site, None, false);
        if gave_up {
            drop(submit(
                &mut worker,
                Request::WaitFor {
                    text: Some("Never".into()),
                    id: None,
                    timeout_ms: 20_000,
                },
            ));
        }
        frames(&mut worker, 600, |_| false);
        assert_eq!(card(&mut worker, &site), "");
        // Not sent; the person and the agent are told, and it is no refusal.
        assert_eq!(site.posts(), Vec::<String>::new());
        let status = worker.browser().state().status_text.clone();
        assert!(status.starts_with("not sent: POST"), "{status}");
        let page = page(&mut worker);
        assert!(page.contains("dialog: not sent"), "{page}");
        // The next call isn't answered with a question it didn't cause.
        let mut reply = click(&mut worker, "Stay");
        assert!(text(reply.try_recv().unwrap()).starts_with("ok"));
    }
}

#[test]
fn the_page_the_window_opens_on_asks_nothing() {
    let site = site(sending_itself(0));
    let mut worker = open(&site, None, true);
    assert_eq!(card(&mut worker, &site), "");
    let mut reply = click(&mut worker, "Stay");
    assert!(text(reply.try_recv().unwrap()).starts_with("ok"));
    assert_eq!(site.posts(), Vec::<String>::new());
}

#[test]
fn what_was_approved_but_refused_on_the_way_is_the_result() {
    // `/away` leads to another site (refused: nobody can be asked mid-way),
    // and the page sends its own form right after.
    let again =
        "for (var i = 0; i < 40; i++) setTimeout(function () { send('evil'); }, 500 + 45 * i)";
    let page = swapping(0).replace("setTimeout(function () { send('evil'); }, 0)", again);
    assert!(page.contains(again));
    let site = site(page.replace("/signup", "/away"));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /away");
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "");
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("approval_denied"), "{said}");
    assert!(said.contains("dialog: not sent"), "{said}");
    assert_eq!(site.posts(), ["POST 127.0.0.1 /away"]);
}

fn wait(worker: &mut Worker, text: &str, timeout_ms: u64) -> oneshot::Receiver<Reply> {
    submit(
        worker,
        Request::WaitFor {
            text: Some(text.into()),
            id: None,
            timeout_ms,
        },
    )
}

#[test]
fn calls_queued_behind_a_wait_hear_of_its_card() {
    let site = site(sending_itself(300));
    let mut worker = open(&site, None, false);
    let _wait = wait(&mut worker, "Never", 20_000);
    let mut queued: Vec<_> = (0..2)
        .map(|_| {
            let url = format!("{}/x", site.base.replace("127.0.0.1", "127.0.0.2"));
            submit(&mut worker, Request::Navigate { url })
        })
        .collect();
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    for reply in &mut queued {
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("approval_pending"), "{said}");
    }
    // Nor does one bring the next card right under the pressed Approve.
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "");
}

#[test]
fn a_new_card_does_not_restart_the_calls_clock() {
    // After an approval…
    let site = site(sign_up_and_on());
    let mut worker = open(&site, None, false);
    worker.park_reply_after = Duration::from_millis(1_500);
    let mut reply = click(&mut worker, "Sign up");
    frames(&mut worker, 1_000, |_| false);
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "POST OTHER/later");
    frames(&mut worker, 1_000, |_| false);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("still_waiting"), "{said}");
    // …and for a wait the page turned into a question.
    let site = self::site(sending_itself(1_000));
    let mut worker = open(&site, None, false);
    worker.park_reply_after = Duration::from_millis(1_500);
    let mut reply = wait(&mut worker, "Never", 20_000);
    frames(&mut worker, 2_000, |_| false);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("still_waiting"), "{said}");
}

#[test]
fn what_went_out_is_not_called_unsent() {
    // One click, the same form twice: `submit()` and the default action.
    let site = site(format!(
        "<html><body>{SEND}<form id=f method=post action='/signup'>\
         <button onclick=\"send('f')\">Sign up</button></form></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /signup");
    let status = worker.browser().state().status_text.clone();
    assert!(!status.contains("not sent"), "{status}");
    worker.answer(Answer::Approve);
    assert_eq!(site.posts(), ["POST 127.0.0.1 /signup"]);
    let said = text(reply.try_recv().unwrap());
    assert!(
        said.starts_with("ok") && !said.contains("not sent"),
        "{said}"
    );
    // Dropped while nobody was there, then asked about and approved.
    let site = self::site(format!(
        "<html><body>{SEND}<form id=f method=post action='/later'><button>Later</button></form>\
         <script>setTimeout(function () {{ send('f'); }}, 300);</script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let line = page(&mut worker);
    let line = line.lines().find(|l| l.contains("Later")).unwrap();
    let id = line[1..line.find(']').unwrap()].to_string();
    frames(&mut worker, 500, |_| false);
    let mut reply = submit(&mut worker, Request::Click { id });
    worker.answer(Answer::Approve);
    let said = text(reply.try_recv().unwrap());
    assert!(
        said.starts_with("ok") && !said.contains("not sent"),
        "{said}"
    );
}

#[test]
fn a_follow_up_in_the_same_document_is_not_the_agents_press() {
    // The approved form lands in a frame: the pressed button is still there.
    let site = site(format!(
        "<html><body>{SEND}<iframe name=w src='/in'></iframe>\
         <form id=f method=post action='/signup' target=w><button>Sign up</button></form>\
         <form id=evil method=post action='OTHER/later'></form>\
         <script>document.getElementById('f').addEventListener('submit', function () {{\
         for (var i = 0; i < 40; i++) setTimeout(function () {{ send('evil'); }}, 500 + 45 * i);\
         }});</script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let _reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /signup");
    assert!(worker.asked_by_press());
    frames(&mut worker, 500, |_| false);
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "POST OTHER/later");
    assert!(worker.browser().last_target().is_some());
    assert!(!worker.asked_by_press());
}

#[test]
fn a_no_to_a_follow_up_says_the_first_one_ran() {
    for answers in [&[Answer::Deny][..], &[Answer::TakeOver, Answer::WontDo]] {
        let site = site(sign_up_and_on());
        let mut worker = open(&site, None, false);
        let mut reply = click(&mut worker, "Sign up");
        worker.answer(Answer::Approve);
        rest(&mut worker);
        for (i, &answer) in answers.iter().enumerate() {
            if i > 0 {
                // Meanwhile, too.
                worker.park_reply_after = Duration::ZERO;
                worker.tick();
                let Reply::Error(still) = reply.try_recv().unwrap() else {
                    panic!()
                };
                assert_eq!(still.code, "still_waiting");
                assert!(still.message.contains("and it ran"), "{still:?}");
                assert!(!still.hint.contains("nothing was done"), "{still:?}");
                assert!(!worker.asked_by_press());
            }
            worker.answer(answer);
        }
        let last = match worker.unclaimed.take() {
            Some((_, reply)) => reply,
            None => reply.try_recv().unwrap(),
        };
        let said = text(last);
        assert!(said.starts_with("approval_denied"), "{said}");
        assert!(said.contains("approved an action, and it ran"), "{said}");
        assert_eq!(site.posts(), ["POST 127.0.0.1 /auto"]);
    }
}

// The person goes to a page that sends its own form on opening.
fn person_opens_auto(worker: &mut Worker, site: &Site) {
    worker.browser().human_frame(&WindowInput {
        focus_address_bar: true,
        typed: format!("{}/auto", site.base),
        enter_pressed: true,
        ..WindowInput::default()
    });
    frames(worker, 10_000, |w| w.waiting().is_some());
    assert_eq!(card(worker, site), "POST OTHER/later");
}

#[test]
fn a_wait_that_ends_in_a_card_still_says_the_person_moved() {
    let site = site("<html><body><p>Home</p></body></html>".into());
    let mut worker = open(&site, None, false);
    let mut reply = wait(&mut worker, "Never", 20_000);
    person_opens_auto(&mut worker, &site);
    worker.answer(Answer::Deny);
    let said = text(reply.try_recv().unwrap());
    assert!(said.contains("the person used the window"), "{said}");
}

#[test]
fn a_remembered_no_after_an_approval_says_so_too() {
    let site = site(sign_up_and_on());
    let mut worker = open(&site, None, false);
    let _reply = click(&mut worker, "Sign up");
    worker.answer(Answer::Approve);
    follow_up(&mut worker, Answer::Deny);
    // Once more: `/auto` is approved and goes out; what it sends on was
    // refused before, so no card comes up for it.
    let url = format!("{}/", site.base);
    worker.process(&Request::Navigate { url });
    let mut reply = click(&mut worker, "Sign up");
    worker.answer(Answer::Approve);
    assert_eq!(card(&mut worker, &site), "");
    assert_eq!(site.posts(), ["POST 127.0.0.1 /auto"; 2]);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("approval_denied"), "{said}");
    assert!(said.contains("approved an action, and it ran"), "{said}");
}

#[test]
fn a_step_taken_over_still_tells_what_the_call_changed() {
    // The approved form brought a new document: the agent knows the old one.
    let site = site(sign_up_and_on());
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    worker.answer(Answer::Approve);
    follow_up(&mut worker, Answer::TakeOver);
    worker.answer(Answer::HandBack);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("taken_over"), "{said}");
    assert!(said.contains("new document"), "{said}");
    assert!(!said.contains("the person used the window"), "{said}");
    // The person moved the page a wait was on.
    let site = self::site("<html><body><p>Home</p></body></html>".into());
    let mut worker = open(&site, None, false);
    let mut reply = wait(&mut worker, "Never", 20_000);
    person_opens_auto(&mut worker, &site);
    worker.answer(Answer::TakeOver);
    worker.answer(Answer::HandBack);
    let said = text(reply.try_recv().unwrap());
    assert!(said.contains("the person used the window"), "{said}");
}

#[test]
fn what_the_person_or_the_mode_sent_is_not_called_unsent() {
    for auto in [false, true] {
        let site = site(format!(
            "<html><body>{SEND}<form id=f method=post action='/later'><button>Later</button></form>\
             <script>setTimeout(function () {{ send('f'); }}, 300);</script></body></html>"
        ));
        let mut worker = open(&site, None, false);
        let seen = page(&mut worker);
        let line = seen.lines().find(|l| l.contains("Later")).unwrap();
        let id = line[1..line.find(']').unwrap()].to_string();
        frames(&mut worker, 500, |_| false);
        if auto {
            worker.set_approve_mode(mb_agent::ApproveMode::Auto);
            let mut reply = submit(&mut worker, Request::Click { id });
            let said = text(reply.try_recv().unwrap());
            assert!(!said.contains("not sent"), "{said}");
        } else {
            person_click(&mut worker, &id);
            frames(&mut worker, 10_000, |_| !site.posts().is_empty());
            let said = page(&mut worker);
            assert!(!said.contains("not sent"), "{said}");
        }
        assert_eq!(site.posts(), ["POST 127.0.0.1 /later"]);
    }
}

#[test]
fn an_approved_wait_follows_a_slow_page() {
    // Longer on its way than a call settles.
    for (path, wanted, code) in [
        ("/slow", "Arrived", "ok"),
        ("/away", "Never", "approval_denied"),
    ] {
        let site = site(sending_itself(300).replace("OTHER/later", path));
        let mut worker = open_settling(&site, None, false, Some(Duration::from_millis(300)));
        let mut reply = wait(&mut worker, wanted, 20_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        worker.answer(Answer::Approve);
        assert!(worker.page_wait().is_some());
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with(code), "{said}");
        assert!(!said.contains("the person used the window"), "{said}");
        assert!(!said.contains("the person changed the page"), "{said}");
    }
}

#[test]
fn a_wait_cut_short_after_an_approval_is_told_and_replays() {
    for how in ["left", "away", "paused", "45 s"] {
        let path = log_file(how);
        let site = site(sending_to_late());
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = Some(wait(&mut worker, "Done", 20_000));
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        match how {
            "away" => {
                worker.park_reply_after = Duration::from_millis(100);
                frames(&mut worker, 200, |_| false);
                let said = text(reply.take().unwrap().try_recv().unwrap());
                assert!(said.starts_with("still_waiting"), "{said}");
            }
            "45 s" => worker.park_reply_after = Duration::from_millis(600),
            _ => {}
        }
        worker.answer(Answer::Approve);
        // (A call that came meanwhile doesn't lose the result.)
        let queued = (how == "left").then(|| {
            let observe = Request::Observe {
                full: true,
                cursor: 0,
            };
            submit(&mut worker, observe)
        });
        match how {
            "left" => reply = None,
            "paused" => worker.pause(),
            _ => {}
        }
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let mut reply = reply.unwrap_or_else(|| wait(&mut worker, "Done", 20_000));
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("wait_timeout"), "{how}: {said}");
        assert!(said.contains("the person approved this action"), "{said}");
        assert_eq!(site.posts().len(), 1);
        assert!(queued.is_none_or(|mut q| q.try_recv().is_ok()));
        drop(worker);
        replays(path);
    }
}

#[test]
fn a_step_after_a_wait_cut_short_replays() {
    let path = log_file("after-cut");
    let site = site(sending_to_late().replace("/late", "/busy-late"));
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = wait(&mut worker, "Never", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    // Long enough for `Done`, not for what the page sends after it.
    worker.park_reply_after = Duration::from_millis(1_400);
    worker.answer(Answer::Approve);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    let said = text(reply.try_recv().unwrap());
    assert!(
        said.starts_with("wait_timeout") && said.contains("Done"),
        "{said}"
    );
    assert!(page(&mut worker).contains("Done"));
    drop(worker);
    replays(path);
}

#[test]
fn an_approved_wait_minds_only_the_approved_page_change() {
    // The page it landed on tries what was refused before: nothing to the
    // wait, as without an approval.
    // (With no time to settle it lands while the wait goes on.)
    for (path, settle) in [
        ("/again", None),
        ("/again-at-once", None),
        ("/again-at-once", Some(Duration::ZERO)),
    ] {
        let site = site(sending_itself(300).replace("OTHER/later", path));
        let mut worker = open_settling(&site, None, false, settle);
        refuse_later(&mut worker, &site);
        let mut reply = wait(&mut worker, "Done", 20_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        worker.answer(Answer::Approve);
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
    }
}

#[test]
fn a_replayed_wait_asks_only_what_the_recorded_one_did() {
    let path = log_file("asked");
    let site = site(format!(
        "<html><body>{SEND}<form id=g method=post action='OTHER/one'></form>\
         <form id=h method=post action='OTHER/two?pw=1'></form><script>\
         setTimeout(function () {{ send('g'); }}, 300);\
         setTimeout(function () {{ send('h'); }}, 1500);</script></body></html>"
    ));
    let mut worker = open(&site, Some(path.clone()), false);
    frames(&mut worker, 700, |_| false);
    let mut reply = wait(&mut worker, "Arrived", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    assert_eq!(card(&mut worker, &site), "POST OTHER/two?pw=1");
    worker.answer(Answer::Approve);
    assert!(text(reply.try_recv().unwrap()).starts_with("ok"));
    drop(worker);
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(
        log.contains("/two\"]") && !log.contains("/two?pw=1\"]"),
        "{log}"
    );
    replays(path);
    // What never went out in the recording doesn't go out in the replay.
    let one = |r: &String| r.ends_with("/one");
    assert!(!site.posts().iter().any(one), "{:?}", site.posts());
}

#[test]
fn a_person_who_moves_under_a_waits_card_is_told_of() {
    for answers in [
        &[Answer::Deny][..],
        &[Answer::TakeOver, Answer::HandBack],
        &[],
    ] {
        let site = site(sending_itself(300));
        let mut worker = open(&site, None, false);
        let mut reply = wait(&mut worker, "Never", 20_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        worker.browser().human_frame(&WindowInput {
            focus_address_bar: true,
            typed: format!("{}/x", site.base),
            enter_pressed: true,
            ..WindowInput::default()
        });
        let moved = |site: &Site| site.seen.lock().unwrap().iter().any(|r| r.ends_with(" /x"));
        frames(&mut worker, 10_000, |_| moved(&site));
        frames(&mut worker, 200, |_| false);
        for &answer in answers {
            worker.answer(answer);
        }
        if answers.is_empty() {
            worker.set_allow_origins(vec![site.base.clone()]);
        }
        let said = text(reply.try_recv().unwrap());
        assert!(said.contains("the person used the window"), "{said}");
    }
}

#[test]
fn a_crash_right_after_an_approval_says_it_may_have_run() {
    let crashed = || error_reply(&ToolError::Crashed { reopened: true }, 1);
    let mut reply = crashed();
    tell_approval(&mut reply, false);
    assert!(text(reply).contains("may already have gone out"));
    // A card later, the first one is known to have gone out.
    let mut reply = crashed();
    tell_approval(&mut reply, true);
    assert!(text(reply).contains("and it ran"));
}

#[test]
fn a_wait_is_over_when_its_text_comes_with_a_question() {
    // Both in one frame: "paid, on to the shop…".
    let path = log_file("with-text");
    let site = site(format!(
        "<html><body>{SEND}<p id=p>Working</p><form id=g method=post action='/x'></form>\
         <script>setTimeout(function () {{ document.getElementById('p').textContent = 'Done';\
         send('g'); }}, 600);</script></body></html>"
    ));
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = wait(&mut worker, "Done", 5_000);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    assert_eq!(card(&mut worker, &site), "");
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok") && said.contains("Done"), "{said}");
    assert!(said.contains("not sent"), "{said}");
    drop(worker);
    replays(path);
}

#[test]
fn an_approved_wait_sees_what_a_page_shows_for_a_moment() {
    for path in ["/shown", "/forward"] {
        let log = log_file(&path[1..]);
        let page = sending_itself(300).replace("OTHER/later", path);
        let site = site(page.replace("Thanks", "Working"));
        let mut worker = open(&site, Some(log.clone()), false);
        let mut reply = wait(&mut worker, "Thanks", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        worker.answer(Answer::Approve);
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        assert_eq!(card(&mut worker, &site), "");
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        drop(worker);
        replays(log);
    }
}

/// Refuse `POST OTHER/later`, as if on a card earlier in the session.
fn refuse_later(worker: &mut Worker, site: &Site) {
    let other = site.base.replace("127.0.0.1", "localhost");
    let refused = mb_page::state::policy::GatedAction {
        kind: mb_page::state::policy::GatedKind::Submit,
        method: "POST".into(),
        target: mb_page::net::Url::parse(&format!("{other}/later")).unwrap(),
    };
    let state = worker.browser().state_mut();
    state.agent_policy.record_denial(&refused);
}

#[test]
fn an_approved_wait_into_a_frame_minds_only_that() {
    let site = site(format!(
        "<html><body>{SEND}<p id=p>Working</p><iframe name=w src='/in'></iframe>\
             <form id=f method=post action='/signup' target=w></form>\
             <form id=evil method=post action='OTHER/later'></form>\
             <form id=n action='/go'></form><script>\
             setTimeout(function () {{ send('n'); }}, 2000);\
             setTimeout(function () {{ send('f'); }}, 300);\
             setInterval(function () {{ send('evil'); }}, 600);\
             setTimeout(function () {{ document.getElementById('p').textContent = 'Done'; }}, 4000);\
             </script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    refuse_later(&mut worker, &site);
    let mut reply = wait(&mut worker, "Done", 20_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    frames(&mut worker, 400, |_| false);
    worker.answer(Answer::Approve);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
}

#[test]
fn an_approved_wait_on_a_busy_page_replays() {
    let path = log_file("busy");
    let spin = "<i id=s>0</i><script>setTimeout(function () { setInterval(function () {\
        var s = document.getElementById('s'); s.textContent = s.textContent == '0' ? '1' : '0';\
        }, 40); }, 400);</script>";
    let page = sending_itself(1_000).replace("OTHER/later", "/late");
    let site = site(page.replace("<p>Thanks</p>", spin));
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = wait(&mut worker, "Done", 5_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
    drop(worker);
    replays(path);
}

#[test]
fn a_wait_whose_text_comes_under_its_card_is_ok() {
    for answer in [Answer::Approve, Answer::Deny] {
        let path = log_file(&format!("under-{answer:?}"));
        let site = site(format!(
            "<html><body>{SEND}<p id=p>Working</p><form id=g method=post action='/x'></form>\
             <script>setTimeout(function () {{ send('g'); }}, 300);\
             setTimeout(function () {{ document.getElementById('p').textContent = 'Done'; }}, 800);\
             </script></body></html>"
        ));
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, "Done", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        frames(&mut worker, 800, |_| false);
        worker.answer(answer);
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        assert_eq!(site.posts().len(), (answer == Answer::Approve) as usize);
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        let how = match answer {
            Answer::Approve => "the person approved this action",
            _ => "the person refused what the page tried to send",
        };
        assert!(said.contains(how), "{said}");
        drop(worker);
        replays(path);
    }
}

#[test]
fn a_wait_met_under_its_card_is_ok_though_the_approved_cannot_be_sent() {
    // Its frame is gone by the time the person answers.
    let site = site(format!(
        "<html><body>{SEND}<p id=p>Working</p><div id=d><iframe name=w src='/in'></iframe></div>\
         <form id=f method=post action='/signup' target=w></form><script>\
         setTimeout(function () {{ send('f'); }}, 300);\
         setTimeout(function () {{ document.getElementById('d').innerHTML = '';\
         document.getElementById('p').textContent = 'Done'; }}, 800);</script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let mut reply = wait(&mut worker, "Done", 5_000);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    frames(&mut worker, 900, |_| false);
    worker.answer(Answer::Approve);
    assert!(site.posts().is_empty());
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
    assert!(said.contains("could not be sent any more"), "{said}");
}

#[test]
fn a_slow_page_takes_no_time_of_a_replayed_wait() {
    // The page goes on to it by itself: after an approval, or under the card.
    let own = format!(
        "<html><body>{SEND}<p>Working</p><form id=f method=post action='OTHER/later'></form>\
         <form id=n action='/slow'></form><script>setTimeout(function () {{ send('f'); }}, 300);\
         setTimeout(function () {{ send('n'); }}, 600);</script></body></html>"
    );
    let after = sending_itself(300).replace("OTHER/later", "/mid");
    for (name, page, answer) in [
        ("own", own, Answer::Deny),
        ("after", after, Answer::Approve),
    ] {
        let path = log_file(name);
        let site = site(page);
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, "Arrived", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        if name == "own" {
            frames(&mut worker, 2_000, |_| false);
        }
        worker.answer(answer);
        frames(&mut worker, 10_000, |w| w.page_wait().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        drop(worker);
        replays(path);
    }
}
