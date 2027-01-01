use super::*;

#[test]
fn approval_card_offers_three_answers_with_hit_boxes() {
    let waiting = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/signup".into(),
        follow_up: false,
    };
    let (commands, buttons) = panel(
        &PanelInfo {
            approve: ApproveMode::Ask,
            paused: None,
            away: None,
            elsewhere: false,
            allow_origins: &[],
            timeline: &[],
            waiting: Some(&waiting),
            alone: false,
            card_ready: true,
            waited: Duration::from_secs(38),
            page_wait: None,
            attach: None,
            copied: false,
            refusal: None,
            status: "",
            no_tab: false,
            recording: None,
        },
        900.0,
        300.0,
        700.0,
    );
    let texts = badge_texts(&commands);
    assert!(
        texts.contains(&"Submit this form?".to_string()),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.starts_with("Waiting 0:38")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t.contains("/signup")), "{texts:?}");
    let answers: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
    assert_eq!(
        answers,
        [Answer::Approve, Answer::Deny, Answer::TakeOver].map(PanelAction::Answer)
    );
    // Buttons sit inside the panel and don't overlap.
    for b in &buttons {
        assert!(
            b.rect.x >= 900.0 && b.rect.x + b.rect.width <= 1200.0,
            "{b:?}"
        );
    }
    let centre = |b: &Button| {
        (
            b.rect.x + b.rect.width / 2.0,
            b.rect.y + b.rect.height / 2.0,
        )
    };
    let (x, y) = centre(&buttons[1]);
    assert!(buttons[1].contains(x, y));
    assert!(!buttons[0].contains(x, y));
}

#[test]
fn handoff_card_offers_done_and_cancel() {
    let waiting = Waiting::Handoff { id: "e15".into() };
    let (_, buttons) = panel(
        &PanelInfo {
            approve: ApproveMode::Ask,
            paused: None,
            away: None,
            elsewhere: false,
            allow_origins: &[],
            timeline: &[],
            waiting: Some(&waiting),
            alone: false,
            card_ready: true,
            waited: Duration::from_secs(38),
            page_wait: None,
            attach: None,
            copied: false,
            refusal: None,
            status: "",
            no_tab: false,
            recording: None,
        },
        900.0,
        300.0,
        700.0,
    );
    let answers: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
    assert_eq!(
        answers,
        [Answer::HandoffDone, Answer::HandoffCancel].map(PanelAction::Answer)
    );
}

fn panel_with(waiting: Option<&Waiting>, refusal: Option<&Refusal>) -> (Vec<String>, Vec<Button>) {
    let (commands, buttons) = panel(
        &PanelInfo {
            approve: ApproveMode::Ask,
            paused: None,
            away: None,
            elsewhere: false,
            allow_origins: &[],
            timeline: &[],
            waiting,
            alone: false,
            card_ready: true,
            waited: Duration::from_secs(5),
            page_wait: None,
            attach: None,
            copied: false,
            recording: None,
            refusal,
            status: "",
            no_tab: false,
        },
        900.0,
        340.0,
        900.0,
    );
    (badge_texts(&commands), buttons)
}

#[test]
fn the_your_turn_card_hands_back_or_declines() {
    let waiting = Waiting::TakenOver {
        action: "POST http://127.0.0.1:8765/signup".into(),
        follow_up: false,
    };
    let (texts, buttons) = panel_with(Some(&waiting), None);
    assert!(texts.contains(&"Your turn".to_string()), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("/signup")), "{texts:?}");
    assert!(
        texts.contains(&"I'm done — hand back to the agent".to_string()),
        "{texts:?}"
    );
    // Not the approval card any more: no Approve / Deny.
    assert!(!texts.contains(&"Approve".to_string()), "{texts:?}");
    let answers: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
    assert_eq!(
        answers,
        [Answer::HandBack, Answer::WontDo].map(PanelAction::Answer)
    );
    assert!(buttons[0].rect.y + buttons[0].rect.height <= buttons[1].rect.y);
}

#[test]
fn a_pages_own_question_takes_only_yes_or_no() {
    let waiting = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/order".into(),
        follow_up: false,
    };
    for alone in [true, false] {
        let info = PanelInfo {
            alone,
            ..super::views::narrow_info(&[], Some(&waiting))
        };
        let (commands, buttons) = panel(&info, 900.0, 340.0, 900.0);
        let texts = badge_texts(&commands).join(" ");
        assert_eq!(texts.contains("not the agent"), alone, "{texts}");
        let answers: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
        let take_over = PanelAction::Answer(Answer::TakeOver);
        assert!(answers.contains(&PanelAction::Answer(Answer::Approve)));
        assert_eq!(answers.contains(&take_over), !alone, "{answers:?}");
    }
}

#[test]
fn a_tab_of_the_persons_leads_to_the_agents_if_there_is_one() {
    for no_tab in [false, true] {
        let info = PanelInfo {
            away: Some(None),
            no_tab,
            ..super::views::narrow_info(&[], None)
        };
        let (commands, buttons) = panel(&info, 900.0, 340.0, 900.0);
        let texts = badge_texts(&commands).join(" ");
        assert_eq!(texts.contains("It has no tab"), no_tab, "{texts}");
        let to_it = PanelAction::Window(WindowAction::ShowAgentTab);
        assert_eq!(buttons.iter().any(|b| b.action == to_it), !no_tab);
    }
}

#[test]
fn a_refusal_leaves_a_receipt_with_forget() {
    let denied = Refusal::sample("POST http://127.0.0.1:8765/signup", false);
    let (texts, buttons) = panel_with(None, Some(&denied));
    assert!(texts.contains(&"Refused".to_string()), "{texts:?}");
    let body = texts.join(" ");
    assert!(body.contains("Nothing was sent."), "{body}");
    assert!(body.contains("approval_denied"), "{body}");
    assert!(body.contains("this session"), "{body}");
    assert_eq!(
        buttons.iter().map(|b| b.action).collect::<Vec<_>>(),
        [PanelAction::Control(Control::ForgetRefusal)]
    );

    // A navigation says the page didn't change; "I won't do it" says so.
    let nav = Refusal::sample("Navigation to http://localhost:8765/x", false);
    let (texts, _) = panel_with(None, Some(&nav));
    let body = texts.join(" ");
    assert!(body.contains("The page didn't change."), "{body}");
    assert!(
        texts.iter().any(|t| t.starts_with("http://localhost")),
        "{texts:?}"
    );
    assert!(!body.contains("Navigation to"), "{body}");
    let wont = Refusal::sample("POST http://127.0.0.1:8765/signup", true);
    let (texts, _) = panel_with(None, Some(&wont));
    assert!(texts.join(" ").contains("You took this over"), "{texts:?}");

    // Under a question that is up meanwhile, both cards are answerable.
    let asking = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/login".into(),
        follow_up: false,
    };
    let (_, buttons) = panel_with(Some(&asking), Some(&denied));
    let actions: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
    assert_eq!(actions.len(), 4, "{actions:?}");
    assert_eq!(actions[3], PanelAction::Control(Control::ForgetRefusal));
}

#[test]
fn wrap_breaks_long_actions_into_lines() {
    let lines = wrap(
        "POST http://127.0.0.1:8765/a-very-long-path/that/keeps/going",
        20,
        3,
    );
    assert!(lines.len() <= 3);
    assert!(lines.iter().all(|l| l.chars().count() <= 20), "{lines:?}");
    // URLs break after a '/', not inside a path segment.
    assert_eq!(
        wrap("http://localhost:8790/about.html", 31, 3),
        ["http://localhost:8790/", "about.html"]
    );
}

#[test]
fn a_question_of_another_tab_is_answered_there() {
    let waiting = Waiting::Handoff { id: "e24".into() };
    let painted = |elsewhere| {
        let info = PanelInfo {
            approve: ApproveMode::Ask,
            paused: None,
            away: None,
            elsewhere,
            allow_origins: &[],
            timeline: &[],
            waiting: Some(&waiting),
            alone: false,
            card_ready: true,
            waited: Duration::ZERO,
            page_wait: None,
            attach: None,
            copied: false,
            refusal: None,
            status: "",
            no_tab: false,
            recording: None,
        };
        let (_, buttons) = panel(&info, 900.0, 300.0, 700.0);
        let actions: Vec<_> = buttons.into_iter().map(|button| button.action).collect();
        (needs_person(&info), actions)
    };
    let go = PanelAction::Window(WindowAction::ShowAgentTab);
    let answers = |actions: &[PanelAction]| {
        let answers = |action: &&PanelAction| matches!(action, PanelAction::Answer(_));
        actions.iter().filter(answers).count()
    };
    let (sheet_opens, there) = painted(true);
    assert!(!sheet_opens && there.contains(&go) && answers(&there) == 0);
    let (sheet_opens, here) = painted(false);
    assert!(sheet_opens && !here.contains(&go) && answers(&here) == 2);
}

#[test]
fn a_card_greys_its_buttons_while_they_rest() {
    let waiting = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/later".into(),
        follow_up: true,
    };
    let handoff = Waiting::Handoff { id: "e24".into() };
    let turn = Waiting::TakenOver {
        action: "POST http://127.0.0.1:8765/later".into(),
        follow_up: false,
    };
    let painted = |waiting, card_ready| {
        panel(
            &PanelInfo {
                approve: ApproveMode::Ask,
                paused: None,
                away: None,
                elsewhere: false,
                allow_origins: &[],
                timeline: &[],
                waiting: Some(waiting),
                alone: false,
                card_ready,
                waited: Duration::ZERO,
                page_wait: None,
                attach: None,
                copied: false,
                refusal: None,
                status: "",
                no_tab: false,
                recording: None,
            },
            900.0,
            300.0,
            700.0,
        )
    };
    let label_color = |commands: &[DisplayCommand], label: &str| {
        commands.iter().find_map(|c| match c {
            DisplayCommand::Text(t) if t.text == label => Some(t.color),
            _ => None,
        })
    };
    let cards: [(&Waiting, &[&str]); 3] = [
        (&waiting, &["Approve", "Deny", "I'll do it myself"]),
        (&handoff, &["Done", "Cancel"]),
        (
            &turn,
            &["I'm done — hand back to the agent", "I won't do it"],
        ),
    ];
    for (waiting, labels) in cards {
        let ((resting, _), (ready, _)) = (painted(waiting, false), painted(waiting, true));
        for label in labels {
            let (grey, live) = (label_color(&resting, label), label_color(&ready, label));
            assert_eq!(grey, Some(p::faint()), "{label}");
            assert!(live.is_some() && live != grey, "{label}");
        }
    }
    let (ready, _) = painted(&waiting, true);
    // Not "nothing has been sent yet": the first one was.
    let said = badge_texts(&ready).join(" ");
    assert!(said.contains("You approved the last one."), "{said}");
}

#[test]
fn a_question_always_shows_whose_site_it_is() {
    let width = 236.0;
    let joined = |action: &str| {
        let lines = action_lines(action, width);
        assert!(lines.len() <= 5, "{lines:?}");
        lines.concat()
    };
    // Short enough: as it is, the address alone for a navigation.
    assert_eq!(
        joined("POST http://127.0.0.1:8765/signup"),
        "POSThttp://127.0.0.1:8765/signup"
    );
    assert_eq!(
        joined("Navigation to https://shop.test/a"),
        "https://shop.test/a"
    );
    // The real site is at the end of a host that begins like another.
    let bank = format!("login.bank.test.{}evil.test:8443", "a1b2c3d4.".repeat(6));
    for action in [
        format!("Navigation to https://{bank}/login"),
        format!("POST https://{bank}/login.bank.test/{}", "x/".repeat(200)),
        format!("Navigation to https://{}{bank}/", "www.".repeat(50_000)),
    ] {
        let shown = joined(&action);
        assert!(shown.contains("evil.test:8443/"), "{shown}");
    }
    // A long path is what gives way.
    let long = format!("POST https://shop.test/order?{}", "item=1&".repeat(50_000));
    let lines = action_lines(&long, width);
    assert!(lines.len() <= 3, "{lines:?}");
    assert!(
        lines.concat().contains("https://shop.test/order?"),
        "{lines:?}"
    );
    assert!(lines.last().unwrap().ends_with('…'), "{lines:?}");
}
