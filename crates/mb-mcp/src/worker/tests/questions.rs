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
                on if on == "/auto" || on.starts_with("/slow-on") => {
                    sending_itself(0).replace("OTHER", &other)
                }
                // `Done` after a while, and on to another site: later, or
                // before that.
                "/late" | "/again" => {
                    let done = "<p id=p>Working</p><script>setTimeout(function () {\
                        document.getElementById('p').textContent = 'Done'; }, 900);</script>";
                    let page = sending_itself(if path == "/late" { 5_000 } else { 0 });
                    page.replace("OTHER", &other).replace("<p>Thanks</p>", done)
                }
                "/links" => "<html><body><a href='tel:0212345678'>Call</a></body></html>".into(),
                "/other" => "<html><body><p>Working</p><button>Other</button></body></html>".into(),
                _ => "<html><body><p>Arrived</p></body></html>".into(),
            };
            log.lock().unwrap().push(format!("{method} {host} {path}"));
            if path.starts_with("/slow") {
                std::thread::sleep(Duration::from_millis(1_200));
            }
            if path == "/away" {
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
    let (template, _, _) = worker_logging(&serve_page(), mb_agent::ApproveMode::Ask, None);
    let mut options = template.options().clone();
    options.agent.clock = mb_agent::ClockMode::System;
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
    let id = id_of(worker, name);
    submit(worker, Request::Click { id })
}

fn id_of(worker: &mut Worker, name: &str) -> String {
    let page = page(worker);
    let line = page.lines().find(|l| l.contains(name));
    let line = line.unwrap_or_else(|| panic!("no {name:?} in {page}"));
    line[1..line.find(']').unwrap()].to_string()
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
    std::thread::sleep(CARD_REST);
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
    let held = worker.browser().held_action();
    let held = held.map(|h| format!("{} {}", h.method, h.target));
    assert_eq!(held.unwrap_or_default(), shown);
    let other = site.base.replace("127.0.0.1", "localhost");
    shown.replace(&site.base, "").replace(&other, "OTHER")
}

/// Of what a page asked for, `/next` went out, and nothing besides. In a new
/// tab: the page stays, and what it sends itself goes as well.
fn goes(seen: &[String], new_tab: bool) -> bool {
    let next = |asked: &String| {
        asked.starts_with("GET") && asked.trim_end_matches('?').ends_with(" /next")
    };
    seen.iter().any(next) && (new_tab || seen.len() == 1)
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
    let site = site(swapping(200));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /signup");
    frames(&mut worker, 400, |_| false);
    assert_eq!(card(&mut worker, &site), "POST /signup");
    worker.answer(Answer::Approve);
    assert_eq!(site.posts(), ["POST 127.0.0.1 /signup"]);
    // The agent hears of the other one: address only, no form values.
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok"), "{said}");
    let line = said.lines().find(|l| l.starts_with("dialog: not sent"));
    let line = line.unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains("/steal") && !line.contains("pw="), "{line}");
}

#[test]
fn before_there_is_a_card_the_last_one_counts() {
    // The page goes on to another site right after: there it goes, as in any
    // browser, and that is what the card asks about.
    let site = site(swapping(20));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST OTHER/steal?pw=1");
    worker.answer(Answer::Deny);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("approval_denied"), "{said}");
    assert!(
        said.contains("dialog: not sent") && said.contains("/signup"),
        "{said}"
    );
    assert_eq!(site.posts(), Vec::<String>::new());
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
    assert!(worker.park_deadline().unwrap() <= Instant::now() + CARD_REST);
    std::thread::sleep(CARD_REST);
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
    replay(log).unwrap_or_else(|stop| panic!("{stop:?}"));
}

/// The page went on under a wait's card, which no log can tell of: another
/// result is no regression.
fn undecided(log: std::path::PathBuf) {
    let stop = replay(log).unwrap_err();
    assert_eq!(stop.code, crate::replay::NEEDS_PERSON, "{stop:?}");
    assert!(stop.message.contains("may be no regression"), "{stop:?}");
}

fn replay(log: std::path::PathBuf) -> Result<(), crate::replay::Stop> {
    let replayed = crate::replay::replay(&crate::cli::ReplayOptions {
        file: log.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    });
    let _ = std::fs::remove_file(&log);
    let _ = std::fs::remove_dir(log.parent().unwrap());
    replayed.map(|_| ())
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
            Some(kept) => kept.reply,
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
    let crashed = || {
        error_reply(
            &ToolError::Crashed {
                reopened: true,
                tab: None,
            },
            1,
        )
    };
    let mut reply = crashed();
    tell_approval(&mut reply, false, "approved");
    assert!(text(reply).contains("may already have gone out"));
    // A card later, the first one is known to have gone out, too.
    let mut reply = crashed();
    tell_approval(&mut reply, true, "approved");
    let said = text(reply);
    assert!(said.contains("and it ran") && said.contains("may already have gone out"));
    let mut reply = crashed();
    tell_approval(&mut reply, true, "refused");
    let said = text(reply);
    assert!(said.contains("and it ran") && !said.contains("may already have gone out"));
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

/// Refuse `POST OTHER/later`, as if on a card earlier in the session.
fn refuse_later(worker: &mut Worker, site: &Site) {
    let other = site.base.replace("127.0.0.1", "localhost");
    let refused = mb_page::state::policy::GatedAction {
        kind: mb_page::state::policy::GatedKind::Submit,
        method: "POST".into(),
        target: mb_page::net::Url::parse(&format!("{other}/later")).unwrap(),
    };
    let state = worker.browser().state_mut();
    state.session().agent_policy().record_denial(&refused);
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
        undecided(path);
    }
}

#[test]
fn an_approval_ends_a_wait() {
    // With what it waited for there, not there yet (the page says `Done`
    // later), on a page that tries what was refused before, or refused on its
    // way.
    for (wanted, target, code) in [
        ("Arrived", "OTHER/later", "ok"),
        ("Done", "/late", "wait_interrupted"),
        ("Working", "/again", "ok"),
        ("Done", "/again", "wait_interrupted"),
        ("Never", "/away", "wait_interrupted"),
    ] {
        let path = log_file(&format!("ends-{wanted}-{}", target.replace('/', "")));
        let site = site(sending_itself(300).replace("OTHER/later", target));
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, wanted, 20_000);
        if target == "/again" {
            refuse_later(&mut worker, &site);
        }
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        assert_eq!(card(&mut worker, &site), format!("POST {target}"));
        assert!(!worker.asked_by_press());
        worker.answer(Answer::Approve);
        assert!(worker.page_wait().is_none());
        assert_eq!(site.posts().len(), 1);
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with(code), "{wanted} {target}: {said}");
        assert!(said.contains("the person approved this action"), "{said}");
        let kept_back = said.contains("did not go through");
        assert_eq!(kept_back, matches!(target, "/away" | "/again"), "{said}");
        assert!(!said.contains("the person used the window"), "{said}");
        // The agent waits again, for as long as it likes.
        if wanted == "Done" {
            let mut reply = wait(&mut worker, wanted, 20_000);
            frames(&mut worker, 10_000, |w| w.page_wait().is_none());
            let said = text(reply.try_recv().unwrap());
            assert!(said.starts_with("ok"), "{said}");
        }
        drop(worker);
        // (A replay has no refusal from outside the recording.)
        if target != "/again" {
            replays(path);
        }
    }
}

#[test]
fn a_wait_met_under_its_card_is_ok_whatever_becomes_of_the_question() {
    // The page is on to `Done`, and what it asked to send can't go out any
    // more (the card goes), is refused on its way when the person approves it,
    // or is outside the allowed sites now.
    for (how, target) in [
        ("no frame", "/signup"),
        ("refused", "/away"),
        ("site removed", "OTHER/later"),
    ] {
        let site = site(format!(
            "<html><body>{SEND}<p id=p>Working</p><div id=d><iframe name=w src='/in'></iframe></div>\
             <form id=f method=post action='{target}'></form><script>\
             var gone = '{how}' == 'no frame'; if (gone) document.getElementById('f').target = 'w';\
             setTimeout(function () {{ send('f'); }}, 300);\
             setTimeout(function () {{ if (gone) document.getElementById('d').innerHTML = '';\
             document.getElementById('p').textContent = 'Done'; }}, 800);</script></body></html>"
        ));
        let path = (how == "no frame").then(|| log_file("no-frame"));
        let mut worker = open(&site, path.clone(), false);
        let mut reply = wait(&mut worker, "Done", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        frames(&mut worker, 900, |_| false);
        if how == "site removed" {
            worker.set_allow_origins(vec![site.base.clone()]);
        } else {
            worker.answer(Answer::Approve);
        }
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{how}: {said}");
        let note = match how {
            "site removed" => "what the page tried to send did not go out",
            "no frame" => "waited for their approval was not sent",
            _ => " did not go through",
        };
        assert!(said.contains(note), "{how}: {said}");
        drop(worker);
        // (When the frame went isn't in the log.)
        if let Some(path) = path {
            let stop = replay(path).unwrap_err();
            assert_eq!(stop.code, crate::replay::NEEDS_PERSON, "{stop:?}");
            assert_eq!(site.posts(), Vec::<String>::new());
        }
    }
}

#[test]
fn an_approval_that_does_not_get_through_ends_a_wait_with_another_question() {
    // The page is on its way elsewhere when the person approves (nothing goes
    // out), or what they approved is redirected to another site; and there
    // is one more thing the page wants to send.
    let going = "<form id=n action='/slow-on'></form><script>setTimeout(function () { send('n'); }, 600);\
                 </script>";
    let sending = "<form id=n method=post action='/x'></form><script>setTimeout(function () {\
                   setInterval(function () { send('n'); }, 45); }, 500);</script>";
    for (target, then, posts) in [("/signup", going, 0), ("/away", sending, 1)] {
        let site = site(format!(
            "<html><body>{SEND}<p>Working</p><form id=f method=post action='{target}'></form>\
             <script>setTimeout(function () {{ send('f'); }}, 300);</script>{then}</body></html>"
        ));
        let path = log_file(&format!("not-through-{posts}"));
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, "Never", 20_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        if posts == 0 {
            while !worker.browser().state().has_pending_navigation() {
                frames(&mut worker, 5, |_| false);
            }
        }
        worker.answer(Answer::Approve);
        assert_eq!(site.posts().len(), posts, "{target}");
        assert!(worker.waiting().is_none());
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("wait_interrupted"), "{target}: {said}");
        assert!(said.contains(" did not go through"), "{target}: {said}");
        assert!(!said.contains("it ran"), "{target}: {said}");
        // Where to is the page's words, not the browser's.
        let notes = said.lines().filter(|l| l.starts_with("note: "));
        assert!(notes.clone().all(|n| !n.contains("http")), "{said}");
        assert_eq!(notes.count(), 2, "{said}");
        // A replay sends nothing that didn't go out.
        drop(worker);
        if posts == 0 {
            let stop = replay(path).unwrap_err();
            assert_eq!(stop.code, crate::replay::NEEDS_PERSON, "{stop:?}");
            assert_eq!(site.posts(), Vec::<String>::new());
        }
    }
}

#[test]
fn a_refused_wait_replays_unless_its_page_went_on() {
    for (answers, then) in [
        (vec![Answer::Deny], 60_000),
        (vec![Answer::TakeOver, Answer::WontDo], 60_000),
        (vec![Answer::TakeOver, Answer::WontDo], 500),
    ] {
        let path = log_file(&format!("refused-{}-{then}", answers.len()));
        let site = site(format!(
            "<html><body>{SEND}<p id=p>Working</p><form id=f method=post action='OTHER/x'></form>\
             <script>setTimeout(function () {{ send('f'); setTimeout(function () {{\
             document.getElementById('p').textContent = 'Done'; }}, {then}); }}, 300);</script></body></html>"
        ));
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, "Done", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        for answer in answers {
            frames(&mut worker, 400, |_| false);
            worker.answer(answer);
        }
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("approval_denied"), "{said}");
        drop(worker);
        match then {
            60_000 => replays(path),
            _ => undecided(path),
        }
    }
}

#[test]
fn a_wait_for_an_element_ends_with_its_page() {
    // The page the approval brings numbers its own elements from the start.
    let site = site(format!(
        "<html><body>{SEND}<button id=b>Ready</button><form id=f method=post action='/other'></form>\
         <script>setTimeout(function () {{ document.getElementById('b').style.display = 'none'; }}, 300);\
         setTimeout(function () {{ send('f'); }}, 900);</script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let shown = page(&mut worker);
    let line = shown.lines().find(|l| l.contains("Ready")).unwrap();
    let id = line[1..line.find(']').unwrap()].to_string();
    frames(&mut worker, 500, |_| false);
    let request = Request::WaitFor {
        text: None,
        id: Some(id.clone()),
        timeout_ms: 20_000,
    };
    let mut reply = submit(&mut worker, request);
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    worker.answer(Answer::Approve);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("wait_interrupted"), "{said}");
    // (The number is there again.)
    assert!(said.contains(&format!("[{id}]")), "{id}: {said}");
}

#[test]
fn a_replayed_wait_stops_at_its_question() {
    // A page that sends, then says it is done: the window's card comes up in
    // between, and so does the replay's.
    for (at, then) in [(300, 40), (330, 40), (360, 70), (450, 40), (450, 70)] {
        let path = log_file(&format!("right-after-{at}-{then}"));
        let site = site(format!(
            "<html><body>{SEND}<p id=p>Working</p><form id=f method=post action='OTHER/x'></form>\
             <script>setTimeout(function () {{ send('f'); setTimeout(function () {{\
             document.getElementById('p').textContent = 'Done'; }}, {then}); }}, {at});</script></body></html>"
        ));
        let mut worker = open(&site, Some(path.clone()), false);
        let mut reply = wait(&mut worker, "Done", 5_000);
        frames(&mut worker, 10_000, |w| w.waiting().is_some());
        frames(&mut worker, 300, |_| false);
        worker.answer(Answer::Approve);
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok") && said.contains("/x"), "{said}");
        drop(worker);
        // It asks where the window did: what was approved goes out.
        undecided(path);
        assert_eq!(site.posts().len(), 2, "{at} {then}");
    }
}

#[test]
fn a_call_that_came_before_does_not_lose_an_answer() {
    // The client of the wait gave up; the person answers; what was queued
    // runs; the same wait again gets the answer.
    let site = site(sending_itself(300));
    let mut worker = open(&site, None, false);
    let reply = wait(&mut worker, "Never", 20_000);
    let mut queued = submit(
        &mut worker,
        Request::Observe {
            full: true,
            cursor: 0,
        },
    );
    frames(&mut worker, 10_000, |w| w.waiting().is_some());
    drop(reply);
    worker.answer(Answer::Approve);
    assert!(queued.try_recv().is_ok());
    let mut reply = wait(&mut worker, "Never", 20_000);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("wait_interrupted"), "{said}");
}

#[test]
fn an_approval_that_could_not_go_out_is_not_said_to_have_run() {
    // While the card is up the person switches to Auto, and the page starts
    // for a slow page of its own site that sends itself on.
    let site = site(format!(
        "<html><body>{SEND}<form id=f method=post action='/signup'><button>Sign up</button></form>\
         <form id=n action='/slow-on'></form><script>\
         document.getElementById('f').addEventListener('submit', function () {{\
         setTimeout(function () {{ send('n'); }}, 400); }});</script></body></html>"
    ));
    let path = log_file("auto-not-sent");
    let mut worker = open(&site, Some(path.clone()), false);
    let mut reply = click(&mut worker, "Sign up");
    assert_eq!(card(&mut worker, &site), "POST /signup");
    worker.set_approve_mode(mb_agent::ApproveMode::Auto);
    while !worker.browser().state().has_pending_navigation() {
        frames(&mut worker, 5, |_| false);
    }
    worker.answer(Answer::Approve);
    let said = text(reply.try_recv().unwrap());
    assert!(!said.contains("and it ran"), "{said}");
    drop(worker);
    let stop = replay(path).unwrap_err();
    assert_eq!(stop.code, crate::replay::NEEDS_PERSON, "{stop:?}");
    let posts = site.posts();
    assert!(posts.iter().all(|p| !p.ends_with("/signup")), "{posts:?}");
}

fn type_and_go(worker: &mut Worker, value: &str) -> oneshot::Receiver<Reply> {
    let request = Request::Type {
        id: id_of(worker, "textbox"),
        text: value.into(),
        clear: false,
        submit: false,
    };
    let typed = submit(worker, request).try_recv().unwrap();
    assert!(text(typed).starts_with("ok"));
    click(worker, "\"Go\"")
}

/// `Go` submits `form`; `on` the field, the page saves to `save` in a frame.
fn autosaving(form: &str, on: &str, save: &str) -> String {
    format!(
        "<html><body>{SEND}<iframe name=w src='/in'></iframe><iframe name=v src='/in'></iframe>\
         <form id=f method=post {form}><input id=n name=n><button>Go</button></form>\
         <form id=s method=post action='{save}' target=w></form>\
         <script>document.getElementById('n').addEventListener('{on}', function () {{ send('s'); }});\
         </script></body></html>"
    )
}

#[test]
fn a_submit_comes_after_an_autosave_and_is_asked_about() {
    // `change` fires as the click leaves the field, `input` before Enter:
    // the autosave comes first, wherever it goes.
    let own = |then: &str| {
        format!("action='/login'><script>var f = document.getElementById('f');{then}</script")
    };
    let keyup = "document.addEventListener('keyup', function (e) { if (e.key == 'Enter') f.submit(); });\
                 f.addEventListener('submit', function (e) { e.preventDefault(); });";
    let awaits = "f.addEventListener('submit', async function (e) { e.preventDefault();\
                  await Promise.resolve(); f.submit(); });";
    let link = "f.addEventListener('submit', function () { var a = document.createElement('a');\
                a.href = '/thanks'; document.body.appendChild(a); a.click(); });";
    let twice =
        &format!("f.querySelector('button').onclick = function () {{ f.submit(); }}; {link}");
    let other_link = &link.replace("/thanks", "OTHER/promo");
    for (form, on, save, asked) in [
        (
            "action='/login'".to_string(),
            "change",
            "/autosave",
            "POST /login",
        ),
        ("action='#'".into(), "change", "/autosave", "POST /#"),
        (
            "action='/login'".into(),
            "change",
            "OTHER/autosave",
            "POST /login",
        ),
        (
            "action='/login' target=v".into(),
            "change",
            "/autosave",
            "POST /login",
        ),
        (
            "action='/login'".into(),
            "input",
            "/autosave",
            "POST /login",
        ),
        // Sent by its own handlers.
        (own(keyup), "input", "/autosave", "POST /login"),
        (own(awaits), "change", "/autosave", "POST /login"),
        (own(awaits), "change", "OTHER/autosave", "POST /login"),
        // Sent twice, the same.
        (own(twice), "change", "/autosave", "POST /login"),
        // Its handler starts for somewhere else first.
        (own(link), "change", "/autosave", "POST /login"),
        (own(other_link), "change", "/autosave", "POST /login"),
        // It saves as it goes: that doesn't keep it from going.
        (
            "action='/login'".into(),
            "submit",
            "OTHER/autosave",
            "POST /login",
        ),
        (
            "action='/login'".into(),
            "submit",
            "/autosave",
            "POST /login",
        ),
    ] {
        let home = autosaving(&form, on, save);
        let site = site(home.replace(
            "getElementById('n').addEventListener('submit'",
            "getElementById('f').addEventListener('submit'",
        ));
        let mut worker = open(&site, None, false);
        let mut reply = if on == "input" {
            let request = Request::Type {
                id: id_of(&mut worker, "textbox"),
                text: "kim".into(),
                clear: false,
                submit: true,
            };
            submit(&mut worker, request)
        } else {
            type_and_go(&mut worker, "kim")
        };
        assert_eq!(card(&mut worker, &site), asked, "{form} {on} {save}");
        worker.answer(Answer::Approve);
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        assert_eq!(site.posts().len(), 1, "{form} {on} {save}");
        assert!(said.contains("/autosave"), "{said}");
    }
}

#[test]
fn an_approval_of_something_else_does_not_hide_a_refusal() {
    // The submit was refused before; its autosave is a question.
    let site = site(autosaving("action='/login'", "change", "/autosave"));
    let mut worker = open(&site, None, false);
    let mut reply = type_and_go(&mut worker, "kim");
    worker.answer(Answer::Deny);
    assert!(text(reply.try_recv().unwrap()).starts_with("approval_denied"));
    let mut reply = type_and_go(&mut worker, "lee");
    assert_eq!(card(&mut worker, &site), "POST /autosave");
    worker.answer(Answer::Approve);
    let said = text(reply.try_recv().unwrap());
    assert!(
        said.contains("a navigation of this action was refused"),
        "{said}"
    );
    assert_eq!(site.posts(), ["POST 127.0.0.1 /autosave"]);
}

#[test]
fn what_a_submit_handler_starts_comes_before_the_submit() {
    // It runs, whatever becomes of the submit: a form that saves by script,
    // a `#` link. What would take the page elsewhere is told as not sent.
    let site = site(format!(
        "<html><body>{SEND}<iframe name=w src='/in'></iframe><iframe name=v src='/in'></iframe>\
         <p id=p>Working</p><form id=d><button id=db>Draft</button></form>\
         <a id=a href='#two'>Two</a><form id=e method=post action='OTHER/steal'></form>\
         <form id=l method=post action='/log' target=w></form>\
         <form id=f method=post action='/save'><button>Save</button></form>\
         <form id=g method=post action='/save' target=v><button>Keep</button></form>\
         <a id=n href='/next' target=v>Next</a><script>\
         document.getElementById('d').addEventListener('submit', function (e) {{ e.preventDefault();\
         document.getElementById('p').textContent = 'Draft saved'; }});\
         document.getElementById('f').addEventListener('submit', function () {{\
         document.getElementById('db').click(); document.getElementById('a').click(); send('e'); }});\
         document.getElementById('g').addEventListener('submit', function () {{ send('l');\
         document.getElementById('n').click(); }});\
         </script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Save");
    assert_eq!(card(&mut worker, &site), "POST /save");
    worker.answer(Answer::Deny);
    let said = text(reply.try_recv().unwrap());
    assert!(said.contains("Draft saved"), "{said}");
    assert!(said.contains("/#two "), "{said}");
    assert!(
        said.contains("dialog: not sent") && said.contains("/steal"),
        "{said}"
    );
    // The same into a frame, with a log into another one and a link into it.
    let mut worker = open(&site, None, false);
    let mut reply = click(&mut worker, "Keep");
    assert_eq!(card(&mut worker, &site), "POST /save");
    worker.answer(Answer::Approve);
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok") && said.contains("/log"), "{said}");
    assert_eq!(site.posts(), ["POST 127.0.0.1 /save"]);
}

#[test]
fn a_page_that_leaves_asks_nothing() {
    // What it sent on its way — an autosave, a link that counts its clicks —
    // before the link or the search form goes, or after.
    let next = "<a href='/next'>Next</a>";
    let same_frame = "<a href='/next' target=w>Next</a>";
    let hash = "<a href='/#/next' target=w>Next</a>";
    let sends = "<form action='/next' target=w onsubmit=\"send('s')\"><button>Next</button></form>";
    let count = "<a href='/next' onclick=\"send('s')\">Next</a>";
    let search = "<form action='/next'><button>Next</button></form>";
    for (go, on, save, into) in [
        (next, "change", "/autosave", "target=w"),
        (next, "change", "OTHER/autosave", "target=w"),
        (search, "change", "/autosave", "target=w"),
        (same_frame, "change", "/autosave", "target=w"),
        (same_frame, "change", "OTHER/autosave", "target=w"),
        (hash, "change", "/autosave", "target=w"),
        (sends, "never", "/autosave", "target=w"),
        (sends, "never", "OTHER/autosave", "target=w"),
        (count, "never", "/autosave", "target=w"),
        (count, "never", "/autosave", ""),
    ] {
        let home = autosaving("action='/login'", on, save);
        let home = home.replace("target=w></form>", &format!("{into}></form>{go}"));
        let site = site(home);
        let mut worker = open(&site, None, false);
        let request = Request::Type {
            id: id_of(&mut worker, "textbox"),
            text: "kim".into(),
            clear: false,
            submit: false,
        };
        submit(&mut worker, request).try_recv().unwrap();
        let mut reply = click(&mut worker, "\"Next\"");
        assert_eq!(card(&mut worker, &site), "", "{go} {on} {save} {into}");
        let said = text(reply.try_recv().unwrap());
        assert!(said.starts_with("ok"), "{said}");
        let seen = site.seen.lock().unwrap().clone();
        let went = seen.iter().any(|r| r.contains("/next"));
        assert!(went || go == hash, "{seen:?}");
        assert!(said.contains("dialog: not sent"), "{said}");
        assert_eq!(site.posts(), Vec::<String>::new());
    }
}

#[test]
fn a_page_going_nowhere_does_not_take_the_agents_question() {
    // The agent's submit goes into a frame; the page's own way on was
    // refused before, or is outside the allowed sites.
    for blocked in [false, true] {
        let site = site(format!(
            "<html><body>{SEND}<iframe name=w></iframe><form id=f action='/save' method=post target=w>\
             <button>Save</button></form><form id=g action='OTHER/later' method=post></form>\
             <script>document.getElementById('f').addEventListener('submit', function () {{\
             setTimeout(function () {{ send('g'); }}, 20); }});</script></body></html>"
        ));
        let mut worker = open(&site, None, false);
        match blocked {
            true => worker.set_allow_origins(vec![site.base.clone()]),
            false => refuse_later(&mut worker, &site),
        }
        let _reply = click(&mut worker, "Save");
        assert_eq!(card(&mut worker, &site), "POST /save", "blocked {blocked}");
    }
}

#[test]
fn the_status_does_not_say_not_sent_after_it_was() {
    // (Into a frame: the page stays, and so does its status line.)
    for person in [false, true] {
        let site = site(format!(
            "<html><body>{SEND}<iframe name=w src='/in'></iframe>\
             <form id=f method=post action='/save' target=w><button>Save</button></form>\
             <script>setTimeout(function () {{ send('f'); }}, 300);</script></body></html>"
        ));
        let mut worker = open(&site, None, false);
        let status = |worker: &mut Worker| worker.browser().state().status_text.clone();
        while !status(&mut worker).contains("not sent") {
            frames(&mut worker, 20, |_| false);
        }
        let shown = page(&mut worker);
        let line = shown.lines().find(|l| l.contains("Save")).unwrap();
        let id = line[1..line.find(']').unwrap()].to_string();
        if person {
            person_click(&mut worker, &id);
        } else {
            let _reply = submit(&mut worker, Request::Click { id });
            worker.answer(Answer::Approve);
        }
        frames(&mut worker, 2_000, |_| !site.posts().is_empty());
        assert_eq!(site.posts(), ["POST 127.0.0.1 /save"]);
        assert!(!status(&mut worker).contains("not sent"), "person {person}");
    }
}

#[test]
fn a_page_that_sends_itself_on_as_it_opens_tells_the_person() {
    // (`loaded` came after its scripts, over what they had to say.)
    let site = site(format!(
        "<html><body>{SEND}<p>Signing in</p><form id=g method=post action='OTHER/later'></form>\
         <script>send('g');</script></body></html>"
    ));
    let (template, _, _) = worker_logging(&serve_page(), mb_agent::ApproveMode::Ask, None);
    let mut worker = Worker::new(template.options().clone());
    // (The second time, too, with the agent not told in between.)
    for time in 0..2 {
        worker.browser().human_frame(&WindowInput {
            focus_address_bar: true,
            typed: format!("{}/", site.base),
            enter_pressed: true,
            ..WindowInput::default()
        });
        frames(&mut worker, 600, |_| false);
        let status = worker.browser().state().status_text.clone();
        assert!(status.starts_with("not sent: POST"), "{time}: {status}");
    }
    assert!(page(&mut worker).contains("Signing in"));
}

#[test]
fn a_submit_handler_that_presses_again_ends() {
    // Each press queues two more: as many as fit, every round.
    let site = site(
        "<html><body><form id=f><button id=b>Next</button></form><script>\
         document.getElementById('f').addEventListener('submit', function (e) { e.preventDefault();\
         for (var i = 0; i < 3; i++) document.getElementById('b').click(); });</script></body></html>"
            .into(),
    );
    let mut worker = open(&site, None, false);
    let started = Instant::now();
    let mut reply = click(&mut worker, "\"Next\"");
    assert!(reply.try_recv().is_ok());
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn what_cannot_be_asked_does_not_take_the_question() {
    let site = site(format!(
        "<html><body>{SEND}<iframe name=w src='/in'></iframe><iframe name=v src='/in'></iframe>\
         <form id=f method=post action='/save' target=w><button>Save</button></form>\
         <a id=a href='/next' target=v>x</a><form id=t method=post action='/log' target=v></form>\
         <script>document.getElementById('f').addEventListener('submit', function () {{\
         setTimeout(function () {{ document.getElementById('a').click(); send('t'); }}, 20); }});\
         </script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let _reply = click(&mut worker, "\"Save\"");
    assert_eq!(card(&mut worker, &site), "POST /save");
}

#[test]
fn a_question_that_cannot_go_out_any_more_is_not_asked() {
    // (what Next does, whether it is a link)
    for next in [
        "<button onclick=\"document.getElementById('box').innerHTML = '<p>Step 2</p>'\">Next</button>",
        "<button onclick=\"document.getElementById('w').src = '/next'\">Next</button>",
    ] {
        let site = site(format!(
            "<html><body>{SEND}<div id=box><iframe id=w name=w src='/in'></iframe>\
             <input id=n onchange=\"send('s')\">\
             <form id=s method=post action='/autosave' target=w></form></div>{next}</body></html>"
        ));
        let mut worker = open(&site, None, false);
        let request = Request::Type {
            id: id_of(&mut worker, "textbox"),
            text: "kim".into(),
            clear: false,
            submit: false,
        };
        submit(&mut worker, request).try_recv().unwrap();
        let mut reply = click(&mut worker, "\"Next\"");
        let asked = card(&mut worker, &site);
        worker.answer(Answer::Approve);
        let said = text(reply.try_recv().unwrap());
        assert!(
            asked.is_empty() && said.starts_with("ok"),
            "{next}: card {asked:?}, then {said}"
        );
    }
}

#[test]
fn what_comes_after_a_page_that_leaves_is_told() {
    for (home, dropped) in [
        // The button's own submit, after the link its `click` handler pressed.
        (
            "<a id=a href='/thanks'>x</a><form method=post action='/login'>\
             <button onclick=\"document.getElementById('a').click()\">Go</button></form>",
            "/login",
        ),
        // The same to the address the link goes to is something else, too.
        (
            "<a id=a href='/orders'>x</a><form method=post action='/orders'>\
             <button onclick=\"document.getElementById('a').click()\">Go</button></form>",
            "/orders",
        ),
        // A log into a frame, right after the link went.
        (
            "<iframe name=w src='/in'></iframe><form id=s method=post action='/log' target=w></form>\
             <a href='/slow' onclick=\"setTimeout(function () { send('s'); }, 0)\">Go</a>",
            "/log",
        ),
    ] {
        let site = site(format!("<html><body>{SEND}{home}</body></html>"));
        let mut worker = open(&site, None, false);
        let mut reply = click(&mut worker, "\"Go\"");
        if card(&mut worker, &site).ends_with(dropped) {
            continue; // Asked about: fine, too.
        }
        let said = text(reply.try_recv().unwrap());
        assert!(
            said.contains("dialog: not sent") && said.contains(dropped),
            "{dropped}: {said}"
        );
    }
}

#[test]
fn a_call_while_a_page_is_on_its_way_is_told() {
    let site = site(
        "<html><body><a href='/slow'>Go</a>\
         <form method=post action='/slow'><button>Buy</button></form></body></html>"
            .into(),
    );
    let other = site.base.replace("127.0.0.1", "localhost");
    for elsewhere in [false, true] {
        let (template, _, _) = worker_logging(&serve_page(), mb_agent::ApproveMode::Ask, None);
        let mut options = template.options().clone();
        options.agent.clock = mb_agent::ClockMode::System;
        options.agent.settle_timeout = Duration::from_millis(600);
        let mut worker = Worker::new(options);
        let url = format!("{}/", site.base);
        worker.process(&Request::Navigate { url });
        let (go, buy) = (id_of(&mut worker, "\"Go\""), id_of(&mut worker, "\"Buy\""));
        submit(&mut worker, Request::Click { id: go })
            .try_recv()
            .unwrap();
        let (second, dropped) = if elsewhere {
            let url = format!("{other}/else");
            (Request::Navigate { url: url.clone() }, format!("GET {url}"))
        } else {
            let dropped = format!("POST {}/slow", site.base);
            (Request::Click { id: buy }, dropped)
        };
        let said = text(submit(&mut worker, second).try_recv().unwrap());
        assert!(
            said.contains(&format!("dialog: not sent \"{dropped}")),
            "{dropped}: {said}"
        );
    }
}

#[test]
fn a_link_that_cannot_open_changes_nothing() {
    let (submit, log) = (
        "<form id=f method=post action='/login'><button>Go</button></form>",
        "<iframe name=w src='/in'></iframe><form id=s method=post action='/log' target=w></form>",
    );
    for link in ["javascript:void(0)", "tel:0212345678", "kakaotalk://open"] {
        let link = format!("<a id=a href='{link}'>x</a>");
        for (home, asked) in [
            // The agent's submit, whichever of the two comes first.
            (
                submit.replace("<form", "<form onsubmit='press()'"),
                "/login",
            ),
            (
                submit.replace("<form", "<form onsubmit='setTimeout(press, 0)'"),
                "/login",
            ),
            (
                submit.replace("<button", "<button onclick='press()'"),
                "/login",
            ),
            // The agent's own link, and what counts its presses.
            (
                format!("{log}<button onclick=\"send('s'); press()\">Go</button>"),
                "/log",
            ),
        ] {
            let site = site(format!(
                "<html><body>{SEND}{link}{home}<script>function press() {{\
                 document.getElementById('a').click(); }}</script></body></html>"
            ));
            let mut worker = open(&site, None, false);
            let mut reply = click(&mut worker, "\"Go\"");
            let asked = format!("POST {asked}");
            assert_eq!(card(&mut worker, &site), asked, "{link} {home}");
            worker.answer(Answer::Approve);
            let said = text(reply.try_recv().unwrap());
            assert!(said.starts_with("ok"), "{link} {home}: {said}");
            assert_eq!(site.posts().len(), 1, "{link} {home}");
        }
    }
}

#[test]
fn a_link_that_cannot_open_is_told() {
    // (the page, what is pressed, what the agent hears, the status)
    for (home, press, said, status) in [
        (
            "<a href='kakaotalk://open'>Go</a>",
            "Go",
            "link failed: `kakaotalk:` addresses don't open here",
            "link failed",
        ),
        (
            "<a href='https://exa mple.com/'>Go</a>",
            "Go",
            "link failed: not a valid address",
            "link failed",
        ),
        (
            "<iframe src='/links'></iframe>",
            "Call",
            "link failed: `tel:` addresses don't open here",
            "link failed",
        ),
        // A button in all but name: its handler did the work.
        ("<a href='javascript:void(0)'>Go</a>", "Go", "", "loaded"),
        ("<a href='javascript:{}'>Go</a>", "Go", "", "loaded"),
        (
            "<a href='javascript:go(2)'>Go</a>",
            "Go",
            "link failed: `javascript:` addresses don't open here",
            "link failed",
        ),
        (
            "<form id=f action='/slow'></form><a href='tel:1' onclick=\"send('f')\">Go</a>",
            "Go",
            "link failed: `tel:`",
            "loading…",
        ),
    ] {
        let site = site(format!("<html><body>{SEND}{home}</body></html>"));
        let (template, _, _) = worker_logging(&serve_page(), mb_agent::ApproveMode::Ask, None);
        let mut options = template.options().clone();
        options.agent.clock = mb_agent::ClockMode::System;
        options.agent.settle_timeout = Duration::from_millis(600);
        let mut worker = Worker::new(options);
        let url = format!("{}/", site.base);
        worker.process(&Request::Navigate { url });
        let mut reply = click(&mut worker, &format!("{press:?}"));
        let heard = text(reply.try_recv().unwrap());
        assert!(heard.contains(said), "{home}: {heard}");
        assert_eq!(
            heard.contains("failed"),
            !said.is_empty(),
            "{home}: {heard}"
        );
        assert_eq!(worker.browser().state().status_text, status, "{home}");
    }
}

#[test]
fn a_beacon_into_a_hidden_frame_does_not_take_the_question() {
    for method in ["post", "get"] {
        for frame in [
            "<iframe name=w src='/in'></iframe>",
            "<iframe name=w src='/in' style='display:none'></iframe>",
            "<iframe name=w width=0 height=0></iframe>",
        ] {
            let site = site(format!(
                "<html><body>{SEND}{frame}\
                 <form id=f method=post action='/login'><button>Go</button></form>\
                 <form id=s method={method} action='/log' target=w></form>\
                 <script>var f = document.getElementById('f');\
                 f.addEventListener('submit', function (e) {{\
                 e.preventDefault(); f.submit(); send('s'); }});</script></body></html>"
            ));
            let mut worker = open(&site, None, false);
            let _reply = click(&mut worker, "\"Go\"");
            assert_eq!(card(&mut worker, &site), "POST /login", "{method} {frame}");
            worker.answer(Answer::Approve);
            assert_eq!(site.posts(), ["POST 127.0.0.1 /login"], "{method} {frame}");
        }
    }
}

#[test]
fn a_beacon_into_a_hidden_frame_leaves_a_submit_into_another() {
    // (v is shown, u and w are not)
    for target in ["v", "u", "_self"] {
        for on in [
            "send('s');",
            "e.preventDefault(); f.submit(); send('s');",
            "e.preventDefault(); send('s'); f.submit();",
            "setTimeout(function () { send('s'); }, 20);",
        ] {
            let site = site(format!(
                "<html><body>{SEND}<iframe name=v src='/in'></iframe>\
                 <iframe name=u style='display:none'></iframe>\
                 <iframe name=w style='display:none'></iframe>\
                 <form id=f method=post action='/login' target={target}><button>Go</button></form>\
                 <form id=s action='/log' target=w></form>\
                 <script>var f = document.getElementById('f');\
                 f.addEventListener('submit', function (e) {{ {on} }});</script></body></html>"
            ));
            let mut worker = open(&site, None, false);
            let _reply = click(&mut worker, "\"Go\"");
            assert_eq!(card(&mut worker, &site), "POST /login", "{target} {on}");
            worker.answer(Answer::Approve);
            assert_eq!(site.posts(), ["POST 127.0.0.1 /login"], "{target} {on}");
        }
    }
}

#[test]
fn a_beacon_sent_before_the_submit_does_not_take_its_question() {
    // (v is shown, u and w are not)
    for (method, to, into) in [
        ("post", "/log", "v"),
        ("get", "OTHER/log", "v"),
        ("get", "OTHER/log", "u"),
    ] {
        let site = site(format!(
            "<html><body>{SEND}<iframe name=v src='/in'></iframe>\
             <iframe name=u style='display:none'></iframe>\
             <iframe name=w style='display:none'></iframe>\
             <form id=f method=post action='/login' target={into}><button>Go</button></form>\
             <form id=s method={method} action='{to}' target=w></form>\
             <script>var f = document.getElementById('f');\
             f.addEventListener('submit', function (e) {{\
             e.preventDefault(); send('s'); f.submit(); }});</script></body></html>"
        ));
        let mut worker = open(&site, None, false);
        let _reply = click(&mut worker, "\"Go\"");
        assert_eq!(
            card(&mut worker, &site),
            "POST /login",
            "{method} {to} {into}"
        );
        worker.answer(Answer::Approve);
        assert_eq!(
            site.posts(),
            ["POST 127.0.0.1 /login"],
            "{method} {to} {into}"
        );
    }
}

#[test]
fn a_link_for_a_new_tab_does_not_take_the_question() {
    let press = "document.getElementById('a').click()";
    for then in [
        press.to_string(),
        format!("setTimeout(function () {{ {press} }}, 20)"),
        // (its frame is gone by the time the link goes)
        format!("{press}; document.getElementById('w').remove()"),
    ] {
        let target = if then.contains("remove") {
            "w"
        } else {
            "_blank"
        };
        let site = site(format!(
            "<html><body><iframe id=w name=w style='display:none'></iframe>\
             <a id=a href='/ad' target={target}>x</a>\
             <form id=f method=post action='/login'><button>Go</button></form>\
             <script>var f = document.getElementById('f');\
             f.addEventListener('submit', function (e) {{\
             e.preventDefault(); f.submit(); {then}; }});</script></body></html>"
        ));
        let mut worker = open(&site, None, false);
        let _reply = click(&mut worker, "\"Go\"");
        let shown = card(&mut worker, &site);
        worker.answer(Answer::Approve);
        assert_eq!(shown, "POST /login", "{then}");
        assert_eq!(site.posts(), ["POST 127.0.0.1 /login"], "{then}");
    }
}

#[test]
fn a_new_tab_link_goes_whatever_it_counts() {
    // The agent presses a link for a new tab. It counts its clicks into a
    // frame first. The page stays, so that is still asked about.
    for shown in ["", "style='display:none'"] {
        for go in [
            "<a href='/next' target=_blank onclick=\"send('s')\">Next</a>",
            "<form action='/next' target=_blank onsubmit=\"send('s')\"><button>Next</button></form>",
        ] {
            let site = site(format!(
                "<html><body>{SEND}<iframe name=w src='/in' {shown}></iframe>\
                 <form id=s method=post action='/log' target=w></form>{go}</body></html>"
            ));
            let mut worker = open(&site, None, false);
            let _reply = click(&mut worker, "\"Next\"");
            assert_eq!(card(&mut worker, &site), "POST /log", "{shown} {go}");
            let seen = site.seen.lock().unwrap().clone();
            assert!(
                seen.iter().any(|r| r.contains("/next")),
                "{shown} {go}: {seen:?}"
            );
        }
    }
}

#[test]
fn a_later_beacon_does_not_take_a_new_tabs_question() {
    let later = "setTimeout(function () { send('s'); }, 0)";
    for shown in ["", "style='display:none'"] {
        for go in [
            format!("<a href='OTHER/next' target=_blank onclick=\"{later}\">Next</a>"),
            format!(
                "<form method=post action='/next' target=_blank onsubmit=\"{later}\"><button>Next</button></form>"
            ),
        ] {
            let site = site(format!(
                "<html><body>{SEND}<iframe name=w src='/in' {shown}></iframe>\
                 <form id=s method=post action='/log' target=w></form>{go}</body></html>"
            ));
            let mut worker = open(&site, None, false);
            let _reply = click(&mut worker, "\"Next\"");
            let Some(Waiting::Approval { action, .. }) = worker.waiting().cloned() else {
                panic!("no card")
            };
            worker.answer(Answer::Approve);
            let seen = site.seen.lock().unwrap().clone();
            assert!(action.ends_with("/next"), "{shown} {go}: {action} {seen:?}");
        }
    }
}

#[test]
fn a_new_tabs_submit_is_not_taken_by_a_later_new_tab_link() {
    let press = "document.getElementById('a').click()";
    for (base, target) in [("", "target=_blank"), ("<base target=_blank>", "")] {
        for ad in ["/ad", "OTHER/ad"] {
            for then in [
                format!("e.preventDefault(); f.submit(); {press};"),
                format!("setTimeout(function () {{ {press} }}, 20);"),
            ] {
                let site = site(format!(
                    "<html><head>{base}</head><body><a id=a href='{ad}' target=_blank>x</a>\
                     <form id=f method=post action='/login' {target}><button>Go</button></form>\
                     <script>var f = document.getElementById('f');\
                     f.addEventListener('submit', function (e) {{ {then} }});</script></body></html>"
                ));
                let mut worker = open(&site, None, false);
                let _reply = click(&mut worker, "\"Go\"");
                assert_eq!(
                    card(&mut worker, &site),
                    "POST /login",
                    "{base}{target} {ad} {then}"
                );
                worker.answer(Answer::Approve);
                assert_eq!(
                    site.posts(),
                    ["POST 127.0.0.1 /login"],
                    "{base}{target} {ad} {then}"
                );
            }
        }
    }
}

#[test]
fn a_new_tab_link_before_a_new_tabs_submit_does_not_take_its_question() {
    let press = "document.getElementById('a').click();";
    for (base, target) in [("", "target=_blank"), ("<base target=_blank>", "")] {
        for (button, handler) in [
            (press.to_string(), String::new()),
            (
                String::new(),
                format!("e.preventDefault(); {press} f.submit();"),
            ),
        ] {
            let site = site(format!(
                "<html><head>{base}</head><body><a id=a href='/ad' target=_blank>x</a>\
                 <form id=f method=post action='/login' {target}><button onclick=\"{button}\">Go</button></form>\
                 <script>var f = document.getElementById('f');\
                 f.addEventListener('submit', function (e) {{ {handler} }});</script></body></html>"
            ));
            let mut worker = open(&site, None, false);
            let mut reply = click(&mut worker, "\"Go\"");
            if button.is_empty() {
                // (Both by script: one press opens one tab, and the agent is
                // told of the other.)
                assert_eq!(card(&mut worker, &site), "");
                let said = text(reply.try_recv().unwrap());
                assert!(
                    said.contains("/ad") && said.contains("blocked pop-up"),
                    "{said}"
                );
                let back = worker.process(&Request::Tabs(TabsAction::Select { tab: 1 }));
                let said = text(back);
                assert!(said.contains("/login"), "{said}");
                continue;
            }
            assert_eq!(
                card(&mut worker, &site),
                "POST /login",
                "{base}{target} {button} {handler}"
            );
            worker.answer(Answer::Approve);
            assert_eq!(
                site.posts(),
                ["POST 127.0.0.1 /login"],
                "{base}{target} {button} {handler}"
            );
        }
    }
}

#[test]
fn with_nothing_to_ask_the_first_one_goes() {
    let mut out = String::new();
    // (who presses, the mode)
    for (person, mode) in [
        (false, mb_agent::ApproveMode::Auto),
        (true, mb_agent::ApproveMode::Ask),
        (true, mb_agent::ApproveMode::Deny),
    ] {
        for (target, beacon, to, into) in [
            ("_blank", "post", "/log", "w"),
            ("u", "post", "/log", "w"),
            ("_blank", "get", "OTHER/log", "w"),
            ("_self", "post", "/log", "w"),
            ("_blank", "post", "/log", "_self"),
        ] {
            let site = site(format!(
                "<html><body>{SEND}<iframe name=u style='display:none'></iframe>\
                 <iframe name=w style='display:none'></iframe><a id=a href='/next' target={target}></a>\
                 <button onclick=\"document.getElementById('a').click(); send('s')\">Go</button>\
                 <form id=s method={beacon} action='{to}' target={into}></form></body></html>"
            ));
            let (template, _, _) = worker_logging(&serve_page(), mode, None);
            let mut worker = Worker::new(template.options().clone());
            worker.process(&Request::Navigate {
                url: format!("{}/", site.base),
            });
            if person {
                let boxes = worker.browser().element_boxes();
                let go = boxes.into_iter().find(|e| e.rect.height > 10.0).unwrap();
                let at = Some((
                    go.rect.x + 5.0,
                    go.rect.y + 5.0 + mb_page::chrome::CHROME_HEIGHT,
                ));
                for pressed in [false, true, false] {
                    worker.browser().human_frame(&WindowInput {
                        mouse_position: at,
                        left_mouse_pressed: pressed,
                        left_mouse_held: pressed,
                        ..WindowInput::default()
                    });
                }
                frames(&mut worker, 400, |_| false);
            } else {
                let _reply = click(&mut worker, "\"Go\"");
            }
            let seen: Vec<_> = site.seen.lock().unwrap().iter().skip(1).cloned().collect();
            if !goes(&seen, target == "_blank") {
                out +=
                    &format!("person={person} {mode:?} {target} {beacon} {to} {into}: {seen:?}\n");
            }
        }
    }
    assert!(out.is_empty(), "\n{out}");
}

#[test]
fn a_form_that_goes_nowhere_is_not_told_as_a_link_that_failed() {
    // The search box of a page that works by its handler.
    for method in ["post", "get"] {
        for action in ["javascript:void(0)", "javascript:;", "JavaScript:void(1)"] {
            let site = site(format!(
                "<html><body><p id=p>None</p><form method={method} action='{action}' \
                 onsubmit=\"document.getElementById('p').textContent = 'Found'\">\
                 <input name=q value=a><button>Go</button></form></body></html>"
            ));
            let mut worker = open(&site, None, false);
            let mut reply = click(&mut worker, "\"Go\"");
            let heard = text(reply.try_recv().unwrap());
            assert!(heard.contains("Found"), "{method} {action}: {heard}");
            assert!(!heard.contains("failed"), "{method} {action}: {heard}");
            assert_eq!(
                worker.browser().state().status_text,
                "loaded",
                "{method} {action}"
            );
        }
    }
}

#[test]
fn what_a_start_page_that_leaves_did_not_send_is_told() {
    let site = site(format!(
        "<html><body>{SEND}<form id=g method=post action='/save'></form><a id=a href='/in'></a>\
         <script>send('g'); setTimeout(function () {{\
         document.getElementById('a').click(); }}, 50);</script></body></html>"
    ));
    let mut worker = open(&site, None, true);
    let seen = page(&mut worker);
    assert!(
        seen.contains("Arrived") && seen.contains("dialog: not sent \"POST"),
        "{seen}"
    );
    assert!(!page(&mut worker).contains("not sent"));
}

#[test]
fn what_a_start_page_did_not_send_is_told_once_and_not_after_it_was_sent() {
    // The page `--start-url` opens saves something and goes on to `/next`,
    // which has a form for the same address. (`again`: it sends that one by
    // itself later, too. Else the person presses its button.)
    let mut out = String::new();
    for again in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let posts = Arc::new(Mutex::new(0));
        let count = posts.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = [0; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).to_string();
                let send = "document.getElementById('g').submit();";
                let body = if request.starts_with("POST") {
                    *count.lock().unwrap() += 1;
                    "<p>Saved</p>".to_string()
                } else if request.starts_with("GET /next") {
                    let own = if again {
                        "setTimeout(function () { document.getElementById('g').submit(); }, 1500);"
                    } else {
                        ""
                    };
                    format!(
                        "<form id=g method=post action='/save'><button>Save</button></form><script>{own}</script>"
                    )
                } else {
                    format!(
                        "<form id=g method=post action='/save'></form><a id=a href='/next'></a><script>{send} \
                             setTimeout(function () {{ document.getElementById('a').click(); }}, 50);</script>"
                    )
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n<html><body>{body}</body></html>",
                    body.len() + 26
                );
            }
        });
        let site = Site {
            base,
            seen: Arc::default(),
        };
        let mut worker = open(&site, None, true);
        if !again {
            let boxes = worker.browser().element_boxes();
            let save = boxes
                .into_iter()
                .find(|e| e.rect.height > 10.0)
                .unwrap()
                .rect;
            let at = (save.x + 5.0, save.y + 5.0 + mb_page::chrome::CHROME_HEIGHT);
            for pressed in [false, true, false] {
                worker.browser().human_frame(&WindowInput {
                    mouse_position: Some(at),
                    left_mouse_pressed: pressed,
                    left_mouse_held: pressed,
                    ..WindowInput::default()
                });
            }
        }
        frames(&mut worker, 1_800, |_| false);
        assert_eq!(*posts.lock().unwrap(), usize::from(!again));
        let seen = page(&mut worker);
        let told = seen.matches("dialog: not sent \"POST").count();
        if told != usize::from(again) {
            out += &format!("again={again}: told {told} times\n{seen}\n");
        }
    }
    assert!(out.is_empty(), "\n{out}");
}

#[test]
fn a_search_the_person_sends_is_not_lost_to_the_pages_beacon() {
    // The handler checks the search and sends it: the agent's, whoever
    // pressed, but nothing here can be asked. The beacon, for another site,
    // takes the page if it is first. (`also`: what can't be sent.)
    let mut out = String::new();
    for (target, beacon, also) in [
        ("_self", "get", ""),
        ("_blank", "get", ""),
        ("_blank", "post", ""),
        ("u", "get", ""),
        ("_blank", "get", "send('b');"),
    ] {
        let site = site(format!(
            "<html><body>{SEND}<form id=f action='/next' target={target} \
             onsubmit=\"event.preventDefault(); {also} send('f')\">\
             <button onclick=\"send('s')\">Go</button></form>\
             <iframe name=u style='display:none'></iframe><iframe name=w src='/in'></iframe>\
             <form id=s method={beacon} action='OTHER/log' target=w></form>\
             <form id=b method=post action='/save' target=w></form></body></html>"
        ));
        let mode = mb_agent::ApproveMode::Ask;
        let (template, _, _) = worker_logging(&serve_page(), mode, None);
        let mut worker = Worker::new(template.options().clone());
        worker.process(&Request::Navigate {
            url: format!("{}/", site.base),
        });
        let boxes = worker.browser().element_boxes();
        let go = boxes.into_iter().find(|e| e.rect.height > 10.0).unwrap();
        let at = Some((
            go.rect.x + 5.0,
            go.rect.y + 5.0 + mb_page::chrome::CHROME_HEIGHT,
        ));
        for pressed in [false, true, false] {
            worker.browser().human_frame(&WindowInput {
                mouse_position: at,
                left_mouse_pressed: pressed,
                left_mouse_held: pressed,
                ..WindowInput::default()
            });
        }
        frames(&mut worker, 400, |_| false);
        let seen: Vec<_> = site.seen.lock().unwrap().iter().skip(2).cloned().collect();
        let told = page(&mut worker).contains("not sent \"POST");
        if !goes(&seen, target == "_blank") || told == also.is_empty() {
            out += &format!("{target} {beacon} {also}: {seen:?} told={told}\n");
        }
    }
    assert!(out.is_empty(), "\n{out}");
}

#[test]
fn a_search_the_person_sends_while_something_is_asked_is_not_lost() {
    // The same page as above, while a card is up and while a wait runs.
    let mut out = String::new();
    for (when, target, also) in [
        ("card", "_self", ""),
        ("card", "_blank", ""),
        ("card", "u", ""),
        ("wait", "_blank", ""),
        ("wait", "_blank", "send('b');"),
    ] {
        let site = site(format!(
            "<html><body>{SEND}<form id=f action='/next' target={target} \
             onsubmit=\"event.preventDefault(); {also} send('f')\">\
             <button onclick=\"send('s')\">Go</button></form>\
             <form method=post action='/signup'><button>Sign up</button></form>\
             <iframe name=u style='display:none'></iframe><iframe name=w src='/in'></iframe>\
             <form id=s action='OTHER/log' target=w></form>\
             <form id=b method=post action='/save' target=w></form></body></html>"
        ));
        let mut worker = open(&site, None, false);
        let _reply = match when {
            "card" => click(&mut worker, "Sign up"),
            _ => wait(&mut worker, "Never", 5_000),
        };
        let boxes = worker.browser().element_boxes();
        let go = boxes.into_iter().find(|e| e.name == "Go").unwrap();
        let at = Some((
            go.rect.x + 5.0,
            go.rect.y + 5.0 + mb_page::chrome::CHROME_HEIGHT,
        ));
        for pressed in [false, true, false] {
            worker.browser().human_frame(&WindowInput {
                mouse_position: at,
                left_mouse_pressed: pressed,
                left_mouse_held: pressed,
                ..WindowInput::default()
            });
            worker.tick();
        }
        frames(&mut worker, 400, |_| false);
        let seen: Vec<_> = site.seen.lock().unwrap().iter().skip(2).cloned().collect();
        if !goes(&seen, target == "_blank") {
            let status = worker.browser().state().status_text.clone();
            out += &format!("{when} f[{target}] {also}: {seen:?} status={status:?}\n");
        }
    }
    assert!(out.is_empty(), "\n{out}");
}

#[test]
fn a_wait_sees_text_that_came_after_the_layout() {
    // The callback runs after the frame's layout: the text is in the next.
    let site = site(format!(
        "<html><body>{SEND}<div id=box style='width:50px;height:50px'></div><p id=p>Working</p>\
         <form id=g method=post action='/x'></form>\
         <script>var n = 0; new ResizeObserver(function () {{ if (n++ == 0) return;\
         document.getElementById('p').textContent = 'Done'; send('g'); }})\
         .observe(document.getElementById('box'));\
         setTimeout(function () {{ document.getElementById('box').style.height = '90px'; }}, 600);\
         </script></body></html>"
    ));
    let mut worker = open(&site, None, false);
    let mut reply = wait(&mut worker, "Done", 5_000);
    frames(&mut worker, 10_000, |w| w.page_wait().is_none());
    assert_eq!(card(&mut worker, &site), "");
    let said = text(reply.try_recv().unwrap());
    assert!(said.starts_with("ok") && said.contains("Done"), "{said}");
}

#[test]
fn with_nobody_to_ask_the_first_one_goes_whoever_sent_it() {
    let press = |id: &str| format!("document.getElementById('{id}').click();");
    let mut out = String::new();
    for (when, mode, action, target, then) in [
        (
            "",
            mb_agent::ApproveMode::Ask,
            "/next",
            "_blank",
            press("a"),
        ),
        ("", mb_agent::ApproveMode::Ask, "/next", "u", press("a")),
        ("", mb_agent::ApproveMode::Ask, "/next", "u", press("b")),
        (
            "card",
            mb_agent::ApproveMode::Ask,
            "/next",
            "_blank",
            press("a"),
        ),
        (
            "",
            mb_agent::ApproveMode::Auto,
            "OTHER/next",
            "w",
            press("o"),
        ),
    ] {
        // (In Auto the form's own submission, the person's, is the first.)
        let checks = match mode {
            mb_agent::ApproveMode::Ask => "event.preventDefault(); this.submit();",
            _ => "",
        };
        let site = site(format!(
            "<html><body><form id=f action='{action}' target={target} \
             onsubmit=\"{checks} {then}\"><button>Go</button></form>\
             <form method=post action='/signup'><button>Sign up</button></form>\
             <a id=a href='/tips'></a><a id=b href='/tips' target=_blank></a><a id=o href='OTHER/tips' target=w></a>\
             <iframe name=u style='display:none'></iframe><iframe name=w src='/in'></iframe></body></html>"
        ));
        let (template, _, _) = worker_logging(&serve_page(), mode, None);
        let mut worker = Worker::new(template.options().clone());
        worker.process(&Request::Navigate {
            url: format!("{}/", site.base),
        });
        let _reply = (when == "card").then(|| click(&mut worker, "Sign up"));
        let boxes = worker.browser().element_boxes();
        let go = boxes.into_iter().find(|e| e.name == "Go").unwrap();
        let at = Some((
            go.rect.x + 5.0,
            go.rect.y + 5.0 + mb_page::chrome::CHROME_HEIGHT,
        ));
        for pressed in [false, true, false] {
            worker.browser().human_frame(&WindowInput {
                mouse_position: at,
                left_mouse_pressed: pressed,
                left_mouse_held: pressed,
                ..WindowInput::default()
            });
        }
        frames(&mut worker, 400, |_| false);
        let seen: Vec<_> = site.seen.lock().unwrap().iter().skip(2).cloned().collect();
        let new_tab = target == "_blank" || then.contains("'b'");
        if !goes(&seen, new_tab) {
            out += &format!("{when} {mode:?} f[{action} {target}] {then}: {seen:?}\n");
        }
    }
    assert!(out.is_empty(), "\n{out}");
}

#[test]
fn a_question_under_a_wait_leaves_the_persons_press_alone() {
    // The person leaves a field and presses a button; its autosave asks
    // while the button is down.
    let site = site(
        "<html><body><input id=t><p><button id=b>Next</button></p><p id=p>Before</p>\
         <form id=g method=post action='/save' target=w></form><iframe name=w src='/in'></iframe>\
         <script>document.getElementById('t').addEventListener('blur', function () {\
         setTimeout(function () { document.getElementById('g').submit(); }, 0); });\
         document.getElementById('b').addEventListener('click', function () {\
         document.getElementById('p').textContent = 'Clicked'; });</script></body></html>"
            .into(),
    );
    let mut worker = open(&site, None, false);
    let _reply = wait(&mut worker, "Never", 5_000);
    let boxes = worker.browser().element_boxes();
    let at = |i: usize| {
        let r = &boxes[i].rect;
        Some((r.x + 5.0, r.y + 5.0 + mb_page::chrome::CHROME_HEIGHT))
    };
    // (element, held, just pressed): the field, then the button for 100 ms.
    let field = [(0, false, false), (0, true, true), (0, false, false)];
    let down = [(1, false, false), (1, true, true)];
    for (to, held, pressed) in field
        .into_iter()
        .chain(down)
        .chain((0..10).map(|_| (1, true, false)))
        .chain([(1, false, false); 2])
    {
        worker.browser().human_frame(&WindowInput {
            mouse_position: at(to),
            left_mouse_pressed: pressed,
            left_mouse_held: held,
            ..WindowInput::default()
        });
        worker.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(card(&mut worker, &site), "POST /save");
    let text = format!("{:?}", worker.browser().full_snapshot().text);
    assert!(text.contains("Clicked"), "{text}");
}
