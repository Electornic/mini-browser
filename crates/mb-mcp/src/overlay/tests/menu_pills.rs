use super::*;

#[test]
fn narrow_windows_drop_the_panel() {
    assert_eq!(layout(1280), (940, 340));
    assert_eq!(layout(600), (600, 0));
}

#[test]
fn attach_section_shows_the_url_masked_token_and_copy_button() {
    let attach = Attach {
        url: "http://127.0.0.1:7333/mcp".into(),
        token: "0123456789abcdef0123456789abcdef".into(),
    };
    let waiting = Waiting::Handoff { id: "e7".into() };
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
            waited: Duration::ZERO,
            page_wait: Some((
                "\"This page\"".into(),
                Duration::from_secs(42),
                Duration::from_secs(60),
            )),
            attach: Some(&attach),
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
    assert!(texts.iter().any(|t| t.contains("127.0.0.1:7333/mcp")));
    assert!(texts.iter().any(|t| t == "0123…cdef"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains(&attach.token)));
    assert!(texts.contains(&"Waiting for \"This page\"".to_string()));
    assert!(texts.contains(&"42 s left · you can keep using the page".to_string()));
    // The question comes first (it is what the person must act on),
    // then the attach card's copy button below it.
    assert_eq!(buttons.len(), 3);
    assert_eq!(buttons[2].action, PanelAction::CopySetup);
    assert!(buttons[2].rect.y > buttons[0].rect.y + buttons[0].rect.height);
}

#[test]
fn replay_panel_marks_steps_and_colors_the_diff() {
    let info = ReplayPanelInfo {
        file: "run.jsonl".into(),
        position: 2,
        total: 3,
        matched: 1,
        steps: vec![
            (StepMark::Matched, "1 navigate".into()),
            (StepMark::Differs, "2 click button \"Add\"".into()),
            (StepMark::Pending, "3 back".into()),
        ],
        next: None,
        last: Some((
            "step 2".into(),
            vec![
                "✗ 2 click".into(),
                "  - button \"Add\"".into(),
                "  + button \"Add item\"".into(),
            ],
        )),
    };
    let (commands, buttons) = replay_panel(&info, 900.0, 300.0, 700.0);
    let actions: Vec<PanelAction> = buttons.iter().map(|b| b.action).collect();
    assert_eq!(
        actions,
        [
            ReplayControl::Back,
            ReplayControl::Next,
            ReplayControl::RunAll,
            ReplayControl::Restart
        ]
        .map(PanelAction::Replay)
    );
    let texts = badge_texts(&commands);
    assert!(
        texts.contains(&"Stopped at step 2 of 3 · 1 matched".to_string()),
        "{texts:?}"
    );
    assert!(texts.contains(&"1 navigate".to_string()));
    assert!(texts.contains(&"2 click button \"Add\"".to_string()));
    let color_of = |needle: &str| {
        commands.iter().find_map(|c| match c {
            DisplayCommand::Text(t) if t.text.contains(needle) => Some(t.color),
            _ => None,
        })
    };
    assert_eq!(color_of("- button"), Some(p::stop_ink()));
    assert_eq!(color_of("+ button"), Some(p::done_ink()));
    // Nothing to step: Next and Run all are greyed out.
    let next_label = commands.iter().find_map(|c| match c {
        DisplayCommand::Text(t) if t.text == "Next" => Some(t.color),
        _ => None,
    });
    assert_eq!(next_label, Some(p::faint()));
}

#[test]
fn the_menu_offers_pause_the_three_approval_modes_record_and_view() {
    let menu = menu(
        &MenuInfo {
            paused: false,
            approve: ApproveMode::Ask,
            allow_origins: &[],
            recording: None,
            record_failed: false,
            theme: ThemeChoice::System,
            hand_over: None,
            hover: None,
        },
        900.0,
    );
    assert_eq!(
        controls(&menu),
        [
            Control::Pause,
            Control::Approve(ApproveMode::Ask),
            Control::Approve(ApproveMode::Deny),
            Control::Approve(ApproveMode::Auto),
            Control::StartRecording,
        ]
    );
    let texts = badge_texts(&menu.commands);
    for label in [
        "AGENT",
        "Pause the agent",
        "Ask me",
        "Refuse",
        "Allow",
        "RECORD",
        "Record this session",
        "VIEW",
        "What the agent sees",
    ] {
        assert!(texts.contains(&label.to_string()), "{label}: {texts:?}");
    }
    // The viewer and the appearance are the window's own: no worker
    // control behind them.
    assert!(
        menu.buttons
            .iter()
            .any(|b| b.action == PanelAction::Window(WindowAction::ShowAgentView))
    );
    assert_eq!(
        menu.buttons.last().map(|b| b.action),
        Some(PanelAction::Window(WindowAction::Theme(ThemeChoice::Dark)))
    );
    // Allowed sites opens its dialog (the window's own, like the viewer).
    assert_eq!(menu.buttons.len(), 10);
    assert!(
        menu.buttons
            .iter()
            .any(|b| b.action == PanelAction::Window(WindowAction::ShowAllowedSites))
    );
    // Hangs under the ⋮ button, right-aligned to it, inside the page.
    let button = mb_page::chrome::menu_button_rect(900.0);
    assert!(menu.rect.y > button.y + button.height);
    assert_eq!(menu.rect.x + menu.rect.width, button.x + button.width);
    for b in &menu.buttons {
        let (x, y) = centre(b);
        assert!(contains(&menu.rect, (x, y)), "{b:?}");
    }
    // Each click lands on exactly one item.
    for b in &menu.buttons {
        let (x, y) = centre(b);
        assert_eq!(menu.buttons.iter().filter(|o| o.contains(x, y)).count(), 1);
    }
}

#[test]
fn the_selected_mode_is_bold_and_a_paused_menu_offers_resume() {
    let bold_texts = |m: &Menu| -> Vec<String> {
        m.commands
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::Text(t) if t.font_weight == 700 => Some(t.text.clone()),
                _ => None,
            })
            .collect()
    };
    let menu = menu(
        &MenuInfo {
            paused: true,
            approve: ApproveMode::Auto,
            allow_origins: &["http://127.0.0.1:8765".into()],
            recording: None,
            record_failed: false,
            theme: ThemeChoice::System,
            hand_over: None,
            hover: None,
        },
        900.0,
    );
    assert_eq!(controls(&menu)[0], Control::Resume);
    let bold = bold_texts(&menu);
    assert!(bold.contains(&"Allow".to_string()), "{bold:?}");
    assert!(!bold.contains(&"Ask me".to_string()), "{bold:?}");
    let texts = badge_texts(&menu.commands);
    assert!(texts.contains(&"Resume the agent".to_string()));
    assert!(texts.contains(&"http://127.0.0.1:8765".to_string()));
}

#[test]
fn the_menu_gives_the_agent_an_address_from_a_tab_of_the_persons() {
    let with = |hand_over| {
        menu(
            &MenuInfo {
                paused: false,
                approve: ApproveMode::Ask,
                allow_origins: &[],
                recording: None,
                record_failed: false,
                theme: ThemeChoice::System,
                hand_over,
                hover: None,
            },
            900.0,
        )
    };
    let can = with(Some(Ok(())));
    assert!(controls(&can).contains(&Control::HandOver));
    let label = "Open this address in an agent tab".to_string();
    assert!(badge_texts(&can.commands).contains(&label));
    let cannot = with(Some(Err("not an allowed site")));
    assert!(!controls(&cannot).contains(&Control::HandOver));
    assert!(badge_texts(&cannot.commands).contains(&"not an allowed site".to_string()));
    // In a tab of the agent's there is nothing to give.
    let none = with(None);
    assert!(
        !badge_texts(&none.commands)
            .iter()
            .any(|t| t.contains("agent tab"))
    );
}

#[test]
fn a_narrow_page_keeps_the_menu_on_screen() {
    let menu = menu(
        &MenuInfo {
            paused: false,
            approve: ApproveMode::Deny,
            allow_origins: &[],
            recording: None,
            record_failed: false,
            theme: ThemeChoice::System,
            hand_over: None,
            hover: None,
        },
        250.0,
    );
    assert!(menu.rect.x >= 0.0 && menu.rect.x + menu.rect.width <= 250.0);
}

#[test]
fn paused_panel_shows_the_held_call_and_resume() {
    let info = |held: Option<Option<String>>| PanelInfo {
        approve: ApproveMode::Ask,
        paused: held,
        away: None,
        elsewhere: false,
        allow_origins: &[],
        timeline: &[],
        waiting: None,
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
    let (commands, buttons) = panel(&info(Some(Some("click e26".into()))), 900.0, 300.0, 700.0);
    let texts = badge_texts(&commands);
    assert!(
        texts.iter().any(|t| t.starts_with("Agent paused")),
        "{texts:?}"
    );
    assert!(texts.contains(&"click e26".to_string()), "{texts:?}");
    assert_eq!(
        buttons.iter().map(|b| b.action).collect::<Vec<_>>(),
        [PanelAction::Control(Control::Resume)]
    );
    let (_, buttons) = panel(&info(None), 900.0, 300.0, 700.0);
    assert!(buttons.is_empty(), "running: no Resume button");
}

#[test]
fn pills_fill_the_chrome_accessory_slot() {
    for pill in [
        Pill::Attached(ApproveMode::Ask),
        Pill::NoAgent,
        Pill::Paused,
        Pill::Replaying,
    ] {
        let slot = accessory_rect(900.0, pill.width());
        let commands = pill.commands(900.0);
        let DisplayCommand::RoundedRect(_, outer, _) = &commands[0] else {
            panic!("pill frame first");
        };
        assert_eq!(*outer, slot, "{pill:?}");
        // Everything stays inside the slot, which ends before ⋮.
        for command in &commands {
            match command {
                DisplayCommand::RoundedRect(_, r, _) | DisplayCommand::SolidRect(_, r) => {
                    assert!(r.x >= slot.x && r.x + r.width <= slot.x + slot.width + 0.01);
                }
                _ => {}
            }
        }
        assert!(slot.x + slot.width < mb_page::chrome::menu_button_rect(900.0).x);
    }
    let texts = badge_texts(&Pill::Attached(ApproveMode::Deny).commands(900.0));
    assert_eq!(texts, ["Agent attached · refuse"]);
    assert_eq!(badge_texts(&Pill::Paused.commands(900.0)), ["Agent paused"]);
}

#[test]
fn a_waiting_target_gets_a_note_beside_its_outline() {
    let elements = [element(5, 20.0)];
    let commands = page_overlay(
        &elements,
        Some(NodeId::from_raw(5)),
        Some("The agent wants to press this"),
        0.0,
        page_area(900, 700),
        &[],
    );
    let texts = badge_texts(&commands);
    assert!(texts.contains(&"The agent wants to press this".to_string()));
    // The note starts right of the element (x 10, width 80) and its outline.
    let note_box = commands.iter().find_map(|c| match c {
        DisplayCommand::RoundedRect(color, r, _) if *color == p::person_soft() => Some(*r),
        _ => None,
    });
    assert!(
        note_box.is_some_and(|r| r.x >= 10.0 + 80.0 + 4.0),
        "{note_box:?}"
    );
}

#[test]
fn progress_segments_color_each_step_and_never_get_too_thin() {
    let steps: Vec<(StepMark, String)> = [StepMark::Matched, StepMark::Differs, StepMark::Pending]
        .into_iter()
        .map(|m| (m, String::new()))
        .collect();
    let segments = progress_segments(&steps, 0.0, 0.0, 300.0);
    let colors: Vec<Color> = segments
        .iter()
        .map(|c| match c {
            DisplayCommand::RoundedRect(color, _, _) => *color,
            _ => panic!("segments are rounded rects"),
        })
        .collect();
    assert_eq!(colors, [p::done(), p::stop(), p::frame()]);
    // 300 steps in 300 px: merged so each is ≥ 3 px, and a failure
    // anywhere in a merged segment still shows red.
    let mut many: Vec<(StepMark, String)> = (0..300)
        .map(|_| (StepMark::Matched, String::new()))
        .collect();
    many[150].0 = StepMark::Differs;
    let segments = progress_segments(&many, 0.0, 0.0, 300.0);
    assert!(segments.len() < 300);
    let mut reds = 0;
    for c in &segments {
        let DisplayCommand::RoundedRect(color, r, _) = c else {
            panic!()
        };
        assert!(r.width >= 3.0, "{r:?}");
        reds += usize::from(*color == p::stop());
    }
    assert_eq!(reds, 1);
}

#[test]
fn wait_progress_is_the_elapsed_share() {
    let s = Duration::from_secs;
    assert_eq!(progress(s(30), s(60)), 0.5);
    assert_eq!(progress(s(60), s(60)), 0.0);
    assert_eq!(progress(s(0), s(0)), 1.0);
}

#[test]
fn wrap_px_keeps_lines_inside_the_width() {
    let lines = wrap_px(
        "The agent's calls wait until you resume — nothing it asks for happens meanwhile.",
        120.0,
        12.0,
        false,
        10,
    );
    assert!(lines.len() > 1);
    for line in &lines {
        assert!(
            text_width(line, 12.0, false, 400) <= 120.0 || !line.contains(' '),
            "{line}"
        );
    }
}

#[test]
fn http_panel_says_no_agent_until_the_first_call() {
    let attach = Attach {
        url: "http://127.0.0.1:7333/mcp".into(),
        token: "0123456789abcdef0123456789abcdef".into(),
    };
    let timeline = [TimelineEntry {
        label: "observe".into(),
        error: None,
    }];
    let info = |timeline: &'static [TimelineEntry]| PanelInfo {
        approve: ApproveMode::Ask,
        paused: None,
        away: None,
        elsewhere: false,
        allow_origins: &[],
        timeline,
        waiting: None,
        alone: false,
        card_ready: true,
        waited: Duration::ZERO,
        page_wait: None,
        attach: Some(&attach),
        copied: false,
        refusal: None,
        status: "",
        no_tab: false,
        recording: None,
    };
    let before = badge_texts(&panel(&info(&[]), 900.0, 340.0, 700.0).0);
    assert!(
        before.contains(&"No agent attached".to_string()),
        "{before:?}"
    );
    let leaked: &'static [TimelineEntry] = Box::leak(Box::new(timeline));
    let after = badge_texts(&panel(&info(leaked), 900.0, 340.0, 700.0).0);
    assert!(
        after.contains(&"attached over HTTP".to_string()),
        "{after:?}"
    );
}

#[test]
fn a_recording_menu_offers_stop_with_the_clock_and_a_failure_says_so() {
    let info = |recording, record_failed| MenuInfo {
        paused: false,
        approve: ApproveMode::Ask,
        allow_origins: &[],
        recording,
        record_failed,
        theme: ThemeChoice::System,
        hand_over: None,
        hover: None,
    };
    let on = menu(&info(Some(Duration::from_secs(161)), false), 900.0);
    assert!(controls(&on).contains(&Control::StopRecording));
    assert!(!controls(&on).contains(&Control::StartRecording));
    let texts = badge_texts(&on.commands);
    assert!(texts.contains(&"Stop recording".to_string()), "{texts:?}");
    assert!(texts.contains(&"REC 02:41".to_string()), "{texts:?}");
    let failed = menu(&info(None, true), 900.0);
    assert!(controls(&failed).contains(&Control::StartRecording));
    assert!(badge_texts(&failed.commands).contains(&"couldn't start".to_string()));
}

#[test]
fn the_rec_pill_sits_after_the_agent_pill_in_the_reserved_slot() {
    let pair = [
        Pill::Attached(ApproveMode::Ask),
        Pill::Recording(3 * 60 + 5),
    ];
    let width = pills_width(&pair);
    assert_eq!(width, pair[0].width() + PILL_GAP + pair[1].width());
    let commands = pills(&pair, 1000.0);
    let texts = badge_texts(&commands);
    assert_eq!(texts, ["Agent attached · ask", "REC 03:05"]);
    // Both inside the slot the chrome reserved, agent first.
    let slot = accessory_rect(1000.0, width);
    let xs: Vec<f32> = commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::Text(t) => Some(t.x),
            _ => None,
        })
        .collect();
    assert!(xs[0] > slot.x && xs[0] < xs[1] && xs[1] < slot.x + slot.width);
    assert_eq!(Pill::Recording(6001).label(), "REC 100:01");
}

#[test]
fn the_recording_card_shows_the_file_steps_and_stop() {
    let card = |file: &str, created, steps| PanelInfo {
        approve: ApproveMode::Ask,
        paused: None,
        away: None,
        elsewhere: false,
        allow_origins: &[],
        timeline: &[],
        waiting: None,
        alone: false,
        card_ready: true,
        waited: Duration::ZERO,
        page_wait: None,
        attach: None,
        copied: false,
        refusal: None,
        status: "",
        no_tab: false,
        recording: Some(RecordingCard {
            file: file.into(),
            created,
            steps,
        }),
    };
    let (commands, buttons) = panel(&card("runs/r-1.jsonl", true, 6), 900.0, 340.0, 800.0);
    let texts = badge_texts(&commands);
    assert!(texts.contains(&"Recording this session".to_string()));
    // The path keeps its end when it doesn't fit (test fonts are wide).
    assert!(
        texts.iter().any(|t| t.ends_with("1.jsonl · 6 steps")),
        "{texts:?}"
    );
    assert!(texts.contains(&"Stop recording".to_string()));
    assert_eq!(
        buttons.iter().map(|b| b.action).collect::<Vec<_>>(),
        [PanelAction::Control(Control::StopRecording)]
    );
    // Before the first call: the directory, and when the file appears.
    let (commands, _) = panel(&card("mb-runs/", false, 0), 900.0, 340.0, 800.0);
    let texts = badge_texts(&commands).join(" ");
    assert!(texts.contains("mb-runs/ · 0 steps"), "{texts}");
    assert!(texts.contains("The file is created"), "{texts}");
    // A long path keeps its end.
    assert_eq!(clip_start("abcdefgh", 5), "…efgh");
}
