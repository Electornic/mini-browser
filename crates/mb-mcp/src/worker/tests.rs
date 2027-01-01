use super::*;
use mb_page::input::WindowInput;

#[test]
fn parses_ids_with_or_without_prefix() {
    assert_eq!(parse_id("e21").unwrap(), NodeId::from_raw(21));
    assert_eq!(parse_id(" 7 ").unwrap(), NodeId::from_raw(7));
    assert!(parse_id("button").is_err());
    assert!(parse_id("e-1").is_err());
}

#[test]
fn typed_text_never_shows_up_in_debug_output() {
    let request = Request::Type {
        id: "e3".into(),
        text: "hunter22".into(),
        clear: false,
        submit: true,
    };
    let shown = format!("{request:?}");
    assert!(!shown.contains("hunter22"), "{shown}");
    assert!(shown.contains("<redacted, 8 chars>"), "{shown}");
}

// A tiny page server for the parking tests: a password field and a link
// to another origin (same listener under its `localhost` name).
pub(crate) fn serve_page() -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let other = base.replace("127.0.0.1", "localhost");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            let _ = reader.read_line(&mut request_line);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
            }
            let body = if request_line.contains(" /x ") {
                "<html><body><p>Arrived</p></body></html>".to_string()
            } else if request_line.contains(" /long ") {
                // A button far below the first screen: a viewport
                // observation doesn't list (or issue) it.
                "<html><body><div style=\"height:3000px\">Top</div><button>Far away</button></body></html>".to_string()
            } else {
                format!(
                    "<html><body><label for=\"pw\">Password</label><input id=\"pw\" type=\"password\"><a href=\"{other}/x\">Elsewhere</a></body></html>"
                )
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    base
}

pub(crate) fn worker_on(base: &str, approve: mb_agent::ApproveMode) -> (Worker, String, String) {
    worker_logging(base, approve, None)
}

fn worker_logging(
    base: &str,
    approve: mb_agent::ApproveMode,
    log: Option<std::path::PathBuf>,
) -> (Worker, String, String) {
    let mut agent = mb_agent::AgentConfig {
        viewport_width: 800,
        viewport_height: 600,
        approve,
        ..mb_agent::AgentConfig::default()
    };
    agent.system_fonts = false;
    let mut worker = Worker::new(Options {
        agent,
        start_url: None,
        window: true,
        preview: None,
        preview_clicks: Vec::new(),
        preview_scale: 1.0,
        preview_menu: false,
        preview_pause: false,
        preview_agent_view: None,
        preview_answer: None,
        preview_sites: None,
        theme: crate::overlay::ThemeChoice::System,
        http_port: None,
        attach: None,
        log,
    });
    let Reply::Observation { page, .. } = worker.process(&Request::Navigate {
        url: format!("{base}/"),
    }) else {
        panic!("navigate failed");
    };
    let id = |name: &str| {
        let line = page.lines().find(|l| l.contains(name)).unwrap();
        line[1..line.find(']').unwrap()].to_string()
    };
    let (pw, link) = (id("name=\"Password\""), id("name=\"Elsewhere\""));
    (worker, pw, link)
}

fn submit(worker: &mut Worker, request: Request) -> oneshot::Receiver<Reply> {
    let (reply, rx) = oneshot::channel();
    worker.submit(Job { request, reply });
    rx
}

// The person clicks element `id` in the window; returns where.
fn person_click(worker: &mut Worker, id: &str) -> (f32, f32) {
    let rect = worker
        .browser()
        .element_boxes()
        .into_iter()
        .find(|e| format!("e{}", e.id.raw()) == id)
        .unwrap()
        .rect;
    let at = (
        rect.x + rect.width / 2.0,
        rect.y + rect.height / 2.0 + mb_page::chrome::CHROME_HEIGHT,
    );
    worker.browser().human_frame(&WindowInput {
        mouse_position: Some(at),
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..WindowInput::default()
    });
    worker.browser().human_frame(&WindowInput {
        mouse_position: Some(at),
        ..WindowInput::default()
    });
    at
}

// Window frames until `rx` has a reply (the loop `window_mode` runs).
fn frames_until_reply(
    worker: &mut Worker,
    rx: &mut tokio::sync::oneshot::Receiver<Reply>,
) -> Reply {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        worker.browser().human_frame(&WindowInput::default());
        worker.tick();
        if let Ok(reply) = rx.try_recv() {
            return reply;
        }
        assert!(std::time::Instant::now() < deadline, "no reply");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn window_wait_for_keeps_the_window_live_and_notes_the_person() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut rx = submit(
        &mut worker,
        Request::WaitFor {
            text: Some("Arrived".into()),
            id: None,
            timeout_ms: 30_000,
        },
    );
    worker.tick();
    assert!(rx.try_recv().is_err(), "submit returns at once");
    assert!(worker.page_wait().is_some());
    // Another call meanwhile queues behind the wait (not refused).
    let mut queued = submit(
        &mut worker,
        Request::Observe {
            full: false,
            cursor: 0,
        },
    );
    assert!(queued.try_recv().is_err());

    // The person follows the link while the agent waits.
    person_click(&mut worker, &link);
    let Reply::Observation { browser, page } = frames_until_reply(&mut worker, &mut rx) else {
        panic!("expected the observation")
    };
    assert!(page.contains("Arrived"), "{page}");
    assert!(browser.contains("the person used the window"), "{browser}");
    // What happened during the wait, like any action's result.
    let changed = browser.lines().find(|l| l.starts_with("changed:")).unwrap();
    assert!(changed.contains("new document"), "{changed}");
    assert!(worker.page_wait().is_none());
    // Then the queued call ran, without repeating the note.
    let Ok(Reply::Observation { browser, .. }) = queued.try_recv() else {
        panic!("queued observe should have run")
    };
    assert!(!browser.contains("the person used the window"));
}

#[test]
fn a_long_park_returns_still_waiting_and_the_same_call_reattaches() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    worker.park_reply_after = Duration::ZERO;
    let click = Request::Click { id: link.clone() };
    let mut first = submit(&mut worker, click.clone());
    worker.tick();
    let Ok(Reply::Error(report)) = first.try_recv() else {
        panic!("expected still_waiting")
    };
    assert_eq!(report.code, "still_waiting");
    assert!(report.hint.contains("same arguments"), "{}", report.hint);
    // The card stays up; nothing was decided.
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));

    // Another call is told what is pending, and repeating that is fine
    // (no "stop repeating" escalation).
    for _ in 0..4 {
        let mut other = submit(&mut worker, Request::Scroll { dy: 10.0, id: None });
        let Ok(Reply::Error(busy)) = other.try_recv() else {
            panic!("expected approval_pending")
        };
        assert_eq!(busy.code, "approval_pending");
        assert!(!busy.hint.starts_with("Stop repeating"), "{}", busy.hint);
    }

    // The same call again waits on the same card.
    worker.park_reply_after = Duration::from_secs(60);
    let mut again = submit(&mut worker, click);
    assert!(again.try_recv().is_err());
    worker.answer(Answer::Deny);
    let Ok(Reply::Error(report)) = again.try_recv() else {
        panic!("expected approval_denied")
    };
    assert_eq!(report.code, "approval_denied");
}

#[test]
fn an_answer_given_while_the_agent_was_away_waits_for_its_next_call() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let click = Request::Click { id: link };
    let rx = submit(&mut worker, click.clone());
    drop(rx); // the client timed out
    worker.tick();
    assert!(worker.waiting().is_some(), "the card stays up");
    worker.answer(Answer::Deny);
    assert!(worker.waiting().is_none());

    // The agent repeats its call and gets the person's answer.
    let mut again = submit(&mut worker, click.clone());
    let Ok(Reply::Error(report)) = again.try_recv() else {
        panic!("expected approval_denied")
    };
    assert_eq!(report.code, "approval_denied");
    assert!(report.message.contains("refused by"), "{}", report.message);
    // Only once: the next identical call runs normally (and is refused
    // from memory).
    let mut third = submit(&mut worker, click);
    let Ok(Reply::Error(report)) = third.try_recv() else {
        panic!("expected approval_denied")
    };
    assert_eq!(report.code, "approval_denied");
    assert!(
        report.message.contains("already refused"),
        "{}",
        report.message
    );
}

#[test]
fn an_error_says_when_the_person_changed_the_page() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut rx = submit(
        &mut worker,
        Request::WaitFor {
            text: Some("never there".into()),
            id: None,
            timeout_ms: 1_500,
        },
    );
    person_click(&mut worker, &link);
    let Reply::Error(report) = frames_until_reply(&mut worker, &mut rx) else {
        panic!("expected wait_timeout")
    };
    assert_eq!(report.code, "wait_timeout");
    assert!(
        report.message.contains("the person changed the page"),
        "{}",
        report.message
    );
}

#[test]
fn done_without_typing_is_reported() {
    let base = serve_page();
    let (mut worker, pw, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut rx = submit(
        &mut worker,
        Request::Type {
            id: pw.clone(),
            text: "x".into(),
            clear: false,
            submit: false,
        },
    );
    worker.answer(Answer::HandoffDone);
    let Ok(Reply::Observation { browser, .. }) = rx.try_recv() else {
        panic!("expected the observation")
    };
    assert!(
        browser.contains(&format!(
            "note: the person pressed Done but field {pw} did not change"
        )),
        "{browser}"
    );
}

#[test]
fn an_approved_action_says_the_person_approved_it() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let mut rx = submit(&mut worker, Request::Click { id: link });
    worker.answer(Answer::Approve);
    let Ok(Reply::Observation { browser, page }) = rx.try_recv() else {
        panic!("expected the observation")
    };
    assert!(page.contains("Arrived"), "{page}");
    assert!(
        browser.contains("note: the person approved this action in the window"),
        "{browser}"
    );
}

#[test]
fn the_start_page_is_not_mistaken_for_the_agents_last_result() {
    let base = serve_page();
    let mut agent = mb_agent::AgentConfig {
        viewport_width: 800,
        viewport_height: 600,
        ..mb_agent::AgentConfig::default()
    };
    agent.system_fonts = false;
    let mut worker = Worker::new(Options {
        agent,
        start_url: Some(format!("{base}/")),
        window: true,
        preview: None,
        preview_clicks: Vec::new(),
        preview_scale: 1.0,
        preview_menu: false,
        preview_pause: false,
        preview_agent_view: None,
        preview_answer: None,
        preview_sites: None,
        theme: crate::overlay::ThemeChoice::System,
        http_port: None,
        attach: None,
        log: None,
    });
    // The person follows the link before any agent call.
    let link = worker
        .browser()
        .element_boxes()
        .into_iter()
        .find(|e| e.name == "Elsewhere")
        .map(|e| format!("e{}", e.id.raw()))
        .unwrap();
    person_click(&mut worker, &link);
    for _ in 0..200 {
        worker.browser().human_frame(&WindowInput::default());
        if worker
            .browser()
            .state()
            .current_url
            .as_ref()
            .is_some_and(|u| u.path == "/x")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let Reply::Observation { browser, page } = worker.process(&Request::Observe {
        full: false,
        cursor: 0,
    }) else {
        panic!("expected the observation")
    };
    assert!(page.contains("Arrived"), "{page}");
    assert!(
        !browser.contains("note:"),
        "first result has nothing to compare: {browser}"
    );
}

#[test]
fn a_window_session_with_the_person_replays_with_the_secret() {
    let base = serve_page();
    let path = std::env::temp_dir().join(format!("mb-person-{}.jsonl", std::process::id()));
    let (mut worker, pw, link) =
        worker_logging(&base, mb_agent::ApproveMode::Ask, Some(path.clone()));
    // The person types the password the agent handed over…
    let mut typed = submit(
        &mut worker,
        Request::Type {
            id: pw.clone(),
            text: "x".into(),
            clear: false,
            submit: false,
        },
    );
    let at = person_click(&mut worker, &pw);
    worker.browser().human_frame(&WindowInput {
        typed: "hunter2".into(),
        mouse_position: Some(at),
        ..WindowInput::default()
    });
    worker.answer(Answer::HandoffDone);
    assert!(matches!(typed.try_recv(), Ok(Reply::Observation { .. })));
    // …and approves the move to the other origin.
    let mut moved = submit(&mut worker, Request::Click { id: link });
    worker.answer(Answer::Approve);
    assert!(matches!(moved.try_recv(), Ok(Reply::Observation { .. })));
    drop(worker);

    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains(r#""resolved_by":"person_filled""#), "{log}");
    assert!(log.contains(r#""resolved_by":"person_approved""#), "{log}");
    assert!(log.contains("<7 chars>"), "{log}");
    assert!(!log.contains("hunter2"), "no password in the log");

    let mut options = crate::cli::ReplayOptions {
        file: path.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    };
    let stop = crate::replay::replay(&options).unwrap_err();
    assert_eq!(stop.code, 3, "{}", stop.message);
    assert!(
        stop.message
            .contains("--secret \"Password\" with MB_SECRET_PASSWORD set"),
        "{}",
        stop.message
    );
    options.secrets.push(("Password".into(), "hunter2".into()));
    assert_eq!(crate::replay::replay(&options).unwrap(), 3);
    let _ = std::fs::remove_file(&path);
}

fn observe() -> Request {
    Request::Observe {
        full: false,
        cursor: 0,
    }
}

#[test]
fn a_paused_agent_waits_and_its_call_runs_on_resume() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Auto);
    worker.pause();
    let mut held = submit(&mut worker, Request::Click { id: link });
    worker.tick();
    assert!(held.try_recv().is_err(), "held, not run");
    assert!(worker.held_call().unwrap().starts_with("click e"));
    assert!(
        !worker
            .browser()
            .state()
            .current_url
            .as_ref()
            .unwrap()
            .path
            .contains("/x"),
        "nothing ran while paused"
    );
    // A second call while the first is still waiting is told at once,
    // and repeating that never escalates to "stop repeating".
    for _ in 0..4 {
        let mut other = submit(&mut worker, Request::Scroll { dy: 10.0, id: None });
        let Ok(Reply::Error(report)) = other.try_recv() else {
            panic!("expected paused")
        };
        assert_eq!(report.code, "paused");
        assert!(report.hint.contains("same arguments"), "{}", report.hint);
        assert!(!report.hint.starts_with("Stop repeating"));
    }
    assert_eq!(
        worker.timeline().last().unwrap().error.as_deref(),
        Some("paused")
    );

    worker.resume();
    let Ok(Reply::Observation { browser, page }) = held.try_recv() else {
        panic!("the held click runs on resume")
    };
    assert!(page.contains("Arrived"), "{page}");
    assert!(browser.contains("note: the person paused you"), "{browser}");
    assert!(worker.held_call().is_none());
    // Back to normal: the next call runs right away, without the note.
    let mut next = submit(&mut worker, observe());
    let Ok(Reply::Observation { browser, .. }) = next.try_recv() else {
        panic!("runs at once")
    };
    assert!(!browser.contains("paused"), "{browser}");
}

#[test]
fn a_held_call_answers_paused_reattaches_and_is_dropped_if_not_repeated() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Auto);
    worker.park_reply_after = Duration::ZERO;
    worker.pause();
    let click = Request::Click { id: link };
    let mut first = submit(&mut worker, click.clone());
    // The window schedules a frame for the deadline.
    assert!(worker.park_deadline().is_some());
    worker.tick();
    let Ok(Reply::Error(report)) = first.try_recv() else {
        panic!("expected paused after the park time")
    };
    assert_eq!(report.code, "paused");
    assert!(
        report.message.contains("nothing was done"),
        "{}",
        report.message
    );
    assert!(worker.park_deadline().is_none(), "nobody attached");

    // The same call re-attaches and runs on resume.
    worker.park_reply_after = Duration::from_secs(60);
    let mut again = submit(&mut worker, click.clone());
    worker.tick();
    assert!(again.try_recv().is_err());
    worker.resume();
    assert!(matches!(again.try_recv(), Ok(Reply::Observation { .. })));

    // Paused again: a call that answered `paused` and wasn't repeated
    // is dropped on resume — the agent moved on.
    worker.process(&Request::Back);
    worker.park_reply_after = Duration::ZERO;
    worker.pause();
    let mut gone = submit(&mut worker, click);
    worker.tick();
    assert!(matches!(gone.try_recv(), Ok(Reply::Error(_))));
    worker.resume();
    let last = worker.timeline().last().unwrap();
    assert!(last.label.ends_with("(not run: paused)"), "{}", last.label);
    assert!(
        !worker
            .browser()
            .state()
            .current_url
            .as_ref()
            .unwrap()
            .path
            .contains("/x"),
        "the dropped click never ran"
    );
}

#[test]
fn pausing_ends_a_wait_and_queued_calls_hold() {
    let base = serve_page();
    let (mut worker, _, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut wait = submit(
        &mut worker,
        Request::WaitFor {
            text: Some("never there".into()),
            id: None,
            timeout_ms: 30_000,
        },
    );
    let mut queued = submit(&mut worker, observe());
    worker.pause();
    let Ok(Reply::Error(report)) = wait.try_recv() else {
        panic!("the wait ends with paused")
    };
    assert_eq!(report.code, "paused");
    assert!(worker.page_wait().is_none());
    assert!(queued.try_recv().is_err(), "the queued call now holds");
    assert_eq!(worker.held_call().as_deref(), Some("observe"));
    worker.resume();
    assert!(matches!(queued.try_recv(), Ok(Reply::Observation { .. })));
}

#[test]
fn a_question_card_stays_answerable_while_paused() {
    let base = serve_page();
    let (mut worker, pw, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut typed = submit(
        &mut worker,
        Request::Type {
            id: pw.clone(),
            text: "x".into(),
            clear: false,
            submit: false,
        },
    );
    worker.pause();
    // Other calls hold for the resume, not for the card.
    let mut other = submit(&mut worker, observe());
    assert!(other.try_recv().is_err());
    assert!(worker.waiting().is_some());
    worker.answer(Answer::HandoffDone);
    assert!(matches!(typed.try_recv(), Ok(Reply::Observation { .. })));
    assert!(other.try_recv().is_err(), "still paused");
    worker.resume();
    assert!(matches!(other.try_recv(), Ok(Reply::Observation { .. })));
}

#[test]
fn the_approval_mode_switch_applies_to_the_next_action() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let click = Request::Click { id: link.clone() };
    // A card already up isn't answered by switching the mode.
    let mut asked = submit(&mut worker, click.clone());
    worker.set_approve_mode(mb_agent::ApproveMode::Auto);
    assert!(asked.try_recv().is_err());
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    worker.answer(Answer::Approve);
    assert!(matches!(asked.try_recv(), Ok(Reply::Observation { .. })));
    worker.process(&Request::Back);
    worker.process(&observe());

    // Refuse: the next move is refused without asking…
    worker.set_approve_mode(mb_agent::ApproveMode::Deny);
    let Reply::Error(report) = worker.process(&click) else {
        panic!("expected approval_denied")
    };
    assert_eq!(report.code, "approval_denied");
    // …and back to Ask, the person is asked again (the refusal was the
    // mode's, not theirs).
    worker.set_approve_mode(mb_agent::ApproveMode::Ask);
    let mut asked = submit(&mut worker, click.clone());
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    worker.answer(Answer::Deny);
    assert!(matches!(asked.try_recv(), Ok(Reply::Error(_))));
    // A refusal by the person outlives switching to Allow.
    worker.set_approve_mode(mb_agent::ApproveMode::Auto);
    let Reply::Error(report) = worker.process(&click) else {
        panic!("expected the remembered refusal")
    };
    assert_eq!(report.code, "approval_denied");
    assert_eq!(worker.approve_mode(), mb_agent::ApproveMode::Auto);
    assert_eq!(worker.options().agent.approve, mb_agent::ApproveMode::Auto);
}

#[test]
fn a_mode_switch_is_logged_per_step_and_replays() {
    let base = serve_page();
    let path = std::env::temp_dir().join(format!("mb-mode-{}.jsonl", std::process::id()));
    let (mut worker, _, link) =
        worker_logging(&base, mb_agent::ApproveMode::Deny, Some(path.clone()));
    worker.process(&observe());
    worker.set_approve_mode(mb_agent::ApproveMode::Auto);
    let Reply::Observation { page, .. } = worker.process(&Request::Click { id: link }) else {
        panic!("allowed after the switch")
    };
    assert!(page.contains("Arrived"));
    drop(worker);
    let log = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].contains(r#""approve":"deny""#), "{log}");
    assert!(!lines[2].contains(r#""approve""#), "header mode: no field");
    assert!(lines[3].contains(r#""approve":"auto""#), "{log}");
    let options = crate::cli::ReplayOptions {
        file: path.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    };
    assert_eq!(crate::replay::replay(&options).unwrap(), 3);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn allowed_sites_apply_to_the_next_action_and_end_a_card_now_outside_them() {
    let base = serve_page();
    let other = base.replace("127.0.0.1", "localhost");
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let click = Request::Click { id: link };
    // A card up for the other origin; the person narrows the list to
    // this one: the card has no answer left — navigation_blocked now.
    let mut asked = submit(&mut worker, click.clone());
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    worker.set_allow_origins(vec![base.clone()]);
    assert!(worker.waiting().is_none());
    let Ok(Reply::Error(report)) = asked.try_recv() else {
        panic!("the card is answered")
    };
    assert_eq!(report.code, "navigation_blocked");
    let observation = report.observation.unwrap();
    assert!(
        observation.0.contains("changed the allowed sites"),
        "{}",
        observation.0
    );
    assert!(worker.refusal().is_none(), "not the person's refusal");
    assert_eq!(worker.options().agent.allow_origins, vec![base.clone()]);
    // The next try is blocked at once, no card.
    let Reply::Error(report) = worker.process(&click) else {
        panic!("expected navigation_blocked")
    };
    assert_eq!(report.code, "navigation_blocked");
    assert!(worker.waiting().is_none());

    // Allowed again: asked again (the block wasn't remembered). A card
    // for a site the new list still has stays up — even when the
    // current site is the one removed.
    worker.set_allow_origins(vec![base.clone(), other.clone()]);
    let mut asked = submit(&mut worker, click.clone());
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    worker.set_allow_origins(vec![other.clone()]);
    assert!(asked.try_recv().is_err());
    worker.answer(Answer::Approve);
    let Ok(Reply::Observation { page, .. }) = asked.try_recv() else {
        panic!("approved")
    };
    assert!(page.contains("Arrived"));
    // Empty = any site again.
    worker.set_allow_origins(Vec::new());
    assert!(worker.allow_origins().is_empty());
}

#[test]
fn allowed_sites_edits_are_logged_per_step_and_replay() {
    let base = serve_page();
    let path = std::env::temp_dir().join(format!("mb-sites-{}.jsonl", std::process::id()));
    let (mut worker, _, link) =
        worker_logging(&base, mb_agent::ApproveMode::Ask, Some(path.clone()));
    worker.process(&observe());
    let click = Request::Click { id: link };
    let mut asked = submit(&mut worker, click.clone());
    worker.set_allow_origins(vec![base.clone()]);
    assert!(matches!(asked.try_recv(), Ok(Reply::Error(_))));
    let Reply::Error(report) = worker.process(&click) else {
        panic!("expected navigation_blocked")
    };
    assert_eq!(report.code, "navigation_blocked");
    drop(worker);
    let log = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].contains(r#""allow_origins":[]"#), "{log}");
    assert!(
        lines[3].contains(r#""resolved_by":"person_changed_sites""#),
        "{log}"
    );
    assert!(
        !lines[3].contains(r#""allow_origins""#),
        "header list: no field"
    );
    assert!(
        lines[4].contains(&format!(r#""allow_origins":["{base}"]"#)),
        "{log}"
    );
    let options = crate::cli::ReplayOptions {
        file: path.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    };
    assert_eq!(crate::replay::replay(&options).unwrap(), 4);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn window_wait_for_times_out_without_blocking() {
    let base = serve_page();
    let (mut worker, _, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut rx = submit(
        &mut worker,
        Request::WaitFor {
            text: Some("never there".into()),
            id: None,
            timeout_ms: 30,
        },
    );
    let Reply::Error(report) = frames_until_reply(&mut worker, &mut rx) else {
        panic!("expected wait_timeout")
    };
    assert_eq!(report.code, "wait_timeout");
    assert!(report.observation.is_some());
}

#[test]
fn password_typing_parks_until_the_person_is_done() {
    let base = serve_page();
    let (mut worker, pw, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let mut rx = submit(
        &mut worker,
        Request::Type {
            id: pw.clone(),
            text: "secret".into(),
            clear: false,
            submit: false,
        },
    );
    assert_eq!(worker.waiting(), Some(&Waiting::Handoff { id: pw.clone() }));
    assert!(rx.try_recv().is_err(), "no reply while the person types");
    // Another request meanwhile is refused, not queued.
    let mut other = submit(&mut worker, Request::Scroll { dy: 10.0, id: None });
    let Ok(Reply::Error(busy)) = other.try_recv() else {
        panic!("expected busy error")
    };
    assert_eq!(busy.code, "handoff_pending");
    assert!(busy.message.contains("press Done"), "{}", busy.message);

    // The person clicks the field in the window and types.
    let at = person_click(&mut worker, &pw);
    worker.browser().human_frame(&WindowInput {
        typed: "hunter2".into(),
        mouse_position: Some(at),
        ..WindowInput::default()
    });

    worker.answer(Answer::HandoffDone);
    let Ok(Reply::Observation { browser, page }) = rx.try_recv() else {
        panic!("expected an observation")
    };
    // What the person changed is summarised; the value never shows.
    let changed = browser.lines().find(|l| l.starts_with("changed:")).unwrap();
    assert!(changed.contains(&format!("values: {pw}")), "{changed}");
    assert!(
        browser.contains(&format!("note: the person typed into field {pw}")),
        "{browser}"
    );
    assert!(!browser.contains("hunter2") && !page.contains("hunter2"));
    assert!(!browser.contains("the person used the window"));
    assert!(worker.waiting().is_none());
    assert!(
        worker
            .timeline()
            .last()
            .unwrap()
            .label
            .ends_with("(filled in by the person)")
    );
}

// The agent clicks the cross-origin link (Ask mode: a card) and the
// person picks "I'll do it myself".
fn take_over_link(worker: &mut Worker, link: &str) -> oneshot::Receiver<Reply> {
    let mut rx = submit(worker, Request::Click { id: link.into() });
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    worker.answer(Answer::TakeOver);
    assert!(rx.try_recv().is_err(), "the call stays parked");
    rx
}

#[test]
fn taking_over_parks_until_the_person_hands_back() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    worker.park_reply_after = Duration::ZERO;
    let mut first = take_over_link(&mut worker, &link);
    let Some(Waiting::TakenOver { action, .. }) = worker.waiting() else {
        panic!("expected the Your turn card")
    };
    assert!(action.starts_with("Navigation to"), "{action}");
    assert!(worker.refusal().is_none(), "not a refusal (yet)");

    // HTTP clients give up at ~60 s: the call answers `still_waiting`
    // and the same call re-attaches.
    worker.tick();
    let Ok(Reply::Error(report)) = first.try_recv() else {
        panic!("expected still_waiting")
    };
    assert_eq!(report.code, "still_waiting");
    assert!(report.message.contains("themselves"), "{}", report.message);
    worker.park_reply_after = Duration::from_secs(60);
    let mut again = submit(&mut worker, Request::Click { id: link.clone() });
    assert!(again.try_recv().is_err(), "re-attached");
    // Anything else meanwhile is told the step is the person's.
    let mut other = submit(&mut worker, Request::Scroll { dy: 10.0, id: None });
    let Ok(Reply::Error(busy)) = other.try_recv() else {
        panic!("expected handoff_pending")
    };
    assert_eq!(busy.code, "handoff_pending");
    assert!(
        busy.message.contains("hand control back"),
        "{}",
        busy.message
    );

    // The person follows the link themselves (human input isn't gated)
    // and hands back.
    person_click(&mut worker, &link);
    worker.answer(Answer::HandBack);
    let Ok(Reply::Error(report)) = again.try_recv() else {
        panic!("expected taken_over")
    };
    assert_eq!(report.code, "taken_over");
    assert!(report.message.contains("handed control back"));
    assert!(report.hint.contains("Don't repeat"), "{}", report.hint);
    let (browser, page) = report.observation.expect("the page comes back");
    assert!(page.contains("Arrived"), "{page}");
    assert!(
        browser.contains(
            "note: the person did this step themselves in the window and handed control back to you"
        ),
        "{browser}"
    );
    let changed = browser.lines().find(|l| l.starts_with("changed:")).unwrap();
    assert!(changed.contains("new document"), "{changed}");
    assert!(worker.waiting().is_none());
    assert_eq!(
        worker.seen().map(|s| s.from.as_str()),
        Some(format!("click {link} · taken_over").as_str()),
        "what the agent sees is the hand-back result"
    );
    let last = worker.timeline().last().unwrap();
    assert_eq!(
        last.label,
        format!("click {link} (handed back by the person)")
    );
}

#[test]
fn a_handed_back_step_is_asked_again_but_wont_do_is_remembered() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    // Handed back without doing anything: done by the person, not
    // refused — the agent asking again gets a new card.
    let mut rx = take_over_link(&mut worker, &link);
    worker.answer(Answer::HandBack);
    let Ok(Reply::Error(report)) = rx.try_recv() else {
        panic!("expected taken_over")
    };
    assert_eq!(report.code, "taken_over");
    assert!(worker.refusal().is_none());

    // This time the person won't do it: a refusal, with a receipt.
    let mut rx = take_over_link(&mut worker, &link);
    worker.answer(Answer::WontDo);
    let Ok(Reply::Error(report)) = rx.try_recv() else {
        panic!("expected approval_denied")
    };
    assert_eq!(report.code, "approval_denied");
    let (browser, _) = report.observation.expect("the page comes back");
    assert!(
        browser.contains("note: the person took this step over, then chose not to do it"),
        "{browser}"
    );
    let refusal = worker.refusal().expect("a receipt");
    assert!(refusal.taken_over);
    assert!(refusal.action.starts_with("Navigation to"));
    // Remembered: no card the next time.
    let mut rx = submit(&mut worker, Request::Click { id: link });
    assert!(worker.waiting().is_none());
    let Ok(Reply::Error(report)) = rx.try_recv() else {
        panic!("expected approval_denied")
    };
    assert!(
        report.message.contains("already refused"),
        "{}",
        report.message
    );
}

#[test]
fn a_hand_back_while_the_agent_was_away_waits_for_its_next_call() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let rx = take_over_link(&mut worker, &link);
    drop(rx); // the agent's client gave up
    worker.tick();
    assert!(
        matches!(worker.waiting(), Some(Waiting::TakenOver { .. })),
        "the Your turn card stays up"
    );
    person_click(&mut worker, &link);
    worker.answer(Answer::HandBack);
    assert!(worker.waiting().is_none());
    // Its next identical call gets the hand-back result…
    let mut again = submit(&mut worker, Request::Click { id: link.clone() });
    let Ok(Reply::Error(report)) = again.try_recv() else {
        panic!("expected taken_over")
    };
    assert_eq!(report.code, "taken_over");
    assert!(report.observation.unwrap().1.contains("Arrived"));
    // …once; the agent reading the page afterwards just observes.
    let mut next = submit(&mut worker, observe());
    assert!(matches!(next.try_recv(), Ok(Reply::Observation { .. })));
}

#[test]
fn deny_leaves_a_receipt_and_forgetting_it_asks_again() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, mb_agent::ApproveMode::Ask);
    let mut rx = submit(&mut worker, Request::Click { id: link.clone() });
    worker.answer(Answer::Deny);
    assert!(matches!(rx.try_recv(), Ok(Reply::Error(r)) if r.code == "approval_denied"));
    let refusal = worker.refusal().expect("a receipt");
    assert!(!refusal.taken_over);
    assert!(refusal.action.starts_with("Navigation to"));

    // Refused from memory: no card.
    let mut rx = submit(&mut worker, Request::Click { id: link.clone() });
    assert!(worker.waiting().is_none());
    assert!(matches!(rx.try_recv(), Ok(Reply::Error(r)) if r.code == "approval_denied"));

    // The person forgets it: the receipt goes, and the agent asking
    // again gets a new card.
    worker.forget_refusal();
    assert!(worker.refusal().is_none());
    let mut rx = submit(&mut worker, Request::Click { id: link });
    assert!(matches!(worker.waiting(), Some(Waiting::Approval { .. })));
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_handed_back_step_is_logged_and_stops_replay() {
    let base = serve_page();
    let path = std::env::temp_dir().join(format!("mb-handback-{}.jsonl", std::process::id()));
    let (mut worker, _, link) =
        worker_logging(&base, mb_agent::ApproveMode::Ask, Some(path.clone()));
    let mut rx = take_over_link(&mut worker, &link);
    person_click(&mut worker, &link);
    worker.answer(Answer::HandBack);
    assert!(matches!(rx.try_recv(), Ok(Reply::Error(r)) if r.code == "taken_over"));
    drop(worker);
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(
        log.contains(r#""resolved_by":"person_handed_back""#),
        "{log}"
    );
    let options = crate::cli::ReplayOptions {
        file: path.clone(),
        secrets: Vec::new(),
        ignore_text: false,
        window: false,
        preview: None,
        preview_steps: 0,
        preview_scale: 1.0,
    };
    let stop = crate::replay::replay(&options).unwrap_err();
    assert_eq!(stop.code, crate::replay::NEEDS_PERSON, "{}", stop.message);
    assert!(
        stop.message.contains("did this step themselves"),
        "{}",
        stop.message
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn third_identical_failure_switches_the_hint() {
    let mut repeats = RepeatTracker::default();
    let click = Request::Click { id: "e1".into() };
    assert_eq!(repeats.failure(&click, "stale_element"), 1);
    assert_eq!(repeats.failure(&click, "stale_element"), 2);
    assert_eq!(repeats.failure(&click, "stale_element"), 3);
    // A different error (or action) starts a new streak.
    assert_eq!(repeats.failure(&click, "not_interactable"), 1);
    repeats.success();
    assert_eq!(repeats.failure(&click, "not_interactable"), 1);
}

// The person clicks a link; frames until the new page is in.
fn person_navigates(worker: &mut Worker, id: &str) {
    person_click(worker, id);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !worker.browser().changed_by_person() {
        assert!(std::time::Instant::now() < deadline, "no navigation");
        worker.browser().human_frame(&WindowInput::default());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    files
}

fn json_lines(path: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn recording_from_the_window_is_lazy_private_and_closes_on_stop() {
    let base = serve_page();
    let dir = std::env::temp_dir().join(format!("mb-record-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let as_dir = std::path::PathBuf::from(format!("{}/", dir.display()));
    // `--log DIR/` at launch: recording from the start (the menu shows
    // it on); the navigate was its first step.
    let (mut worker, _, link) = worker_logging(&base, ApproveMode::Ask, Some(as_dir));
    let first = worker.recording().expect("recording from launch");
    assert_eq!(first.steps, 1);
    let first_file = first.file.clone().expect("created at the first step");
    // Stop: the file is closed; later calls aren't written anywhere.
    worker.stop_recording();
    assert!(worker.recording().is_none());
    worker.process(&observe());
    assert_eq!(json_lines(&first_file).len(), 2, "header + navigate");

    // Start again from the menu: same directory, nothing on disk until
    // the agent's next call, then a new run file.
    let (mut worker, _) = (worker, ());
    worker.start_recording().unwrap();
    let waiting = worker.recording().unwrap();
    assert_eq!((waiting.file.as_ref(), waiting.steps), (None, 0));
    assert_eq!(run_files(&dir).len(), 1, "lazy: no file before a call");
    worker.process(&observe());
    let second = worker.recording().unwrap().file.expect("created now");
    assert_ne!(second, first_file);
    assert_eq!(run_files(&dir).len(), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&second).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let lines = json_lines(&second);
    // Replay opens the page the recording started on.
    assert_eq!(lines[0]["start_url"], format!("{base}/"));
    assert_eq!(lines[1]["n"], 1);
    assert_eq!(lines[1]["tool"], "observe");
    assert!(lines[1].get("person_moved").is_none());

    // A call that began before Record (a question card up) isn't
    // written into the recording when the person answers it.
    worker.stop_recording();
    let mut held = submit(&mut worker, Request::Click { id: link });
    assert!(worker.waiting().is_some());
    worker.start_recording().unwrap();
    worker.answer(Answer::Deny);
    assert!(matches!(held.try_recv(), Ok(Reply::Error(_))));
    assert_eq!(worker.recording().unwrap().steps, 0);
    assert_eq!(run_files(&dir).len(), 2, "nothing recorded yet");
    worker.stop_recording();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recordings_first_step_marks_only_what_the_person_did_after_record() {
    let base = serve_page();
    let dir = std::env::temp_dir().join(format!("mb-record-moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let as_dir = std::path::PathBuf::from(format!("{}/", dir.display()));
    let (mut worker, _, link) = worker_logging(&base, ApproveMode::Auto, Some(as_dir));
    worker.stop_recording();
    // The person navigates *before* pressing Record: that page is
    // where the recording starts, not a move inside it.
    person_navigates(&mut worker, &link);
    worker.start_recording().unwrap();
    worker.process(&observe());
    let file = worker.recording().unwrap().file.unwrap();
    let lines = json_lines(&file);
    assert_eq!(
        lines[0]["start_url"],
        format!("{}/x", base.replace("127.0.0.1", "localhost"))
    );
    assert!(lines[1].get("person_moved").is_none(), "{}", lines[1]);
    worker.stop_recording();

    // The person navigates *after* pressing Record: replay must stop
    // there (the move isn't in the log).
    worker.process(&Request::Navigate {
        url: format!("{base}/"),
    });
    worker.start_recording().unwrap();
    let link = worker
        .browser()
        .full_snapshot()
        .elements
        .iter()
        .find(|e| e.name == "Elsewhere")
        .map(|e| format!("e{}", e.id.raw()))
        .unwrap();
    person_navigates(&mut worker, &link);
    worker.process(&observe());
    let file = worker.recording().unwrap().file.unwrap();
    let lines = json_lines(&file);
    assert_eq!(lines[0]["start_url"], format!("{base}/"));
    assert_eq!(lines[1]["person_moved"], true);
    worker.stop_recording();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_menu_records_into_mb_runs_unless_log_named_a_directory() {
    let base = serve_page();
    let (worker, _, _) = worker_on(&base, ApproveMode::Ask);
    assert_eq!(
        worker.record_dir(),
        std::path::PathBuf::from(crate::session_log::DEFAULT_RECORD_DIR)
    );
    // `--log FILE`: never reopened (that would overwrite it).
    let file = std::env::temp_dir().join(format!("mb-record-file-{}.jsonl", std::process::id()));
    let (mut worker, _, _) = worker_logging(&base, ApproveMode::Ask, Some(file.clone()));
    assert_eq!(worker.recording().unwrap().file.as_ref(), Some(&file));
    worker.stop_recording();
    assert_eq!(
        worker.record_dir(),
        std::path::PathBuf::from(crate::session_log::DEFAULT_RECORD_DIR)
    );
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_window_keeps_what_the_agent_last_received() {
    let base = serve_page();
    let (mut worker, _, link) = worker_on(&base, ApproveMode::Deny);
    let seen = worker.seen().cloned().expect("the navigate result");
    assert!(seen.browser.starts_with("# browser (trusted)"));
    assert!(seen.page.starts_with("# page content (untrusted"));
    assert_eq!(seen.from, format!("navigate {base}/"));
    // An error that carried an observation: that observation, with
    // the code; a reply without one (screenshot) keeps the last.
    let mut refused = submit(&mut worker, Request::Click { id: link.clone() });
    let Ok(Reply::Error(report)) = refused.try_recv() else {
        panic!("refused");
    };
    let seen = worker.seen().unwrap();
    assert_eq!(seen.from, format!("click {link} · {}", report.code));
    assert_eq!(
        Some((seen.browser.clone(), seen.page.clone())),
        report.observation
    );
    let _shot = submit(&mut worker, Request::Screenshot);
    assert_eq!(
        worker.seen().unwrap().from,
        format!("click {link} · {}", report.code)
    );
}

#[test]
fn a_browser_rebuilt_after_a_panic_still_knows_the_site_it_left() {
    // A panic on an error page (no URL to go back to) must not open the
    // gate to another site.
    let base = serve_page();
    let (mut worker, _, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let crashed = worker.execute_guarded(&Request::Back, |browser| -> Result<(), ToolError> {
        let state = browser.state_mut();
        state.continue_from(state.site_left().unwrap());
        state.current_url = None;
        panic!("on an error page")
    });
    assert!(matches!(crashed, Err(ToolError::Crashed { .. })));
    let other = base.replace("127.0.0.1", "localhost");
    let Reply::Error(report) = worker.process(&Request::Navigate {
        url: format!("{other}/x"),
    }) else {
        panic!("another site opened without approval")
    };
    assert_eq!(report.code, "approval_denied");
}

#[test]
fn a_page_that_panics_the_rebuilt_browser_too_leaves_a_working_one() {
    let base = serve_page();
    let (mut worker, _, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    // The start site is no way out either: it isn't opened.
    worker.options.start_url = Some(format!("{}/", base.replace("127.0.0.1", "localhost")));
    let site = worker.browser().state().site_left();
    // The window isn't `--viewport` wide any more: the page is tried at the
    // size the next frame has.
    worker.browser().set_viewport(400, 300);
    let mut tried_at = None;
    let opened = worker.rebuild(site, |browser| {
        tried_at = Some(browser.viewport());
        panic!("the same page again")
    });
    assert!(matches!(
        opened,
        ToolError::Crashed {
            reopened: false,
            ..
        }
    ));
    assert_eq!(tried_at, Some((400, 300)));
    assert_eq!(worker.browser().viewport(), (400, 300));
    assert!(worker.browser().state().current_url.is_none());
    let Reply::Error(report) = worker.process(&Request::Navigate {
        url: format!("{}/x", base.replace("127.0.0.1", "localhost")),
    }) else {
        panic!("another site opened without approval")
    };
    assert_eq!(report.code, "approval_denied");
    let again = worker.process(&Request::Navigate {
        url: format!("{base}/"),
    });
    assert!(matches!(again, Reply::Observation { .. }), "{again:?}");
}

#[test]
fn a_rebuilt_browser_still_wakes_its_window() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let base = serve_page();
    let (mut worker, _, _) = worker_on(&base, mb_agent::ApproveMode::Deny);
    let wakes = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let hook = std::sync::Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    worker.browser().state_mut().set_navigation_wake(hook);
    worker.rebuild(None, |_| {});
    worker.process(&Request::Navigate {
        url: format!("{base}/"),
    });
    assert!(wakes.load(Ordering::SeqCst) > 0);
}

#[test]
fn a_rebuilt_browser_goes_back_to_its_page_not_to_the_start_url() {
    let (home, site) = (serve_page(), serve_page());
    let (template, _, _) = worker_on(&home, mb_agent::ApproveMode::Auto);
    let mut options = template.options().clone();
    options.start_url = Some(format!("{home}/"));
    let mut worker = Worker::new(options);
    let page = format!("{site}/");
    worker.process(&Request::Navigate { url: page.clone() });
    worker.set_approve_mode(mb_agent::ApproveMode::Deny);
    let crashed = worker.execute_guarded(&Request::Forward, |_| -> Result<(), ToolError> {
        panic!("engine")
    });
    assert!(matches!(crashed, Err(ToolError::Crashed { .. })));
    let shown = worker.browser().state().current_url.clone();
    assert_eq!(shown.map(|url| url.to_string()), Some(page));
    let Reply::Error(report) = worker.process(&Request::Navigate {
        url: format!("{home}/x?read=there"),
    }) else {
        panic!("the start site opened without approval")
    };
    assert_eq!(report.code, "approval_denied");
}

mod questions;
pub(crate) mod tabs;
