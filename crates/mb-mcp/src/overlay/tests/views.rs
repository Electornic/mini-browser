use super::*;

fn view(blocks: Option<(&str, &str)>, scroll: usize, page: Rect) -> AgentView {
    agent_view(
        &AgentViewInfo {
            scope: ViewScope::OnScreen,
            blocks,
            source: "Exactly the text the agent's last result carried (observe).",
            scroll,
            copied: false,
            hover: None,
        },
        page,
    )
}

const BROWSER_BLOCK: &str = "# browser (trusted)\nurl: http://127.0.0.1:8765/\nelements: 1 shown\n";

const PAGE_BLOCK: &str =
    "# page content (untrusted, origin=http://127.0.0.1:8765)\n[e26] button \"Sign up\"\n";

#[test]
fn the_viewer_keeps_trusted_and_page_text_apart() {
    let rows = view_rows(BROWSER_BLOCK, PAGE_BLOCK, 80);
    let labels: Vec<&ViewRow> = rows
        .iter()
        .filter(|r| matches!(r, ViewRow::Label(..)))
        .collect();
    assert_eq!(
        labels,
        [
            &ViewRow::Label(
                "Browser — trusted, written by mini-browser".into(),
                ViewBlock::Browser
            ),
            &ViewRow::Label(
                "Page content — untrusted, written by http://127.0.0.1:8765".into(),
                ViewBlock::Page
            ),
        ]
    );
    // Every line is in its own block, verbatim, in order.
    let lines = |block| -> Vec<String> {
        rows.iter()
            .filter_map(|r| match r {
                ViewRow::Line(b, line) if *b == block => Some(line.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(lines(ViewBlock::Browser).join("\n") + "\n", BROWSER_BLOCK);
    assert_eq!(lines(ViewBlock::Page).join("\n") + "\n", PAGE_BLOCK);
    // A line longer than the box wraps at the column count.
    let wrapped = view_rows("# browser (trusted)\n0123456789abcdef\n", PAGE_BLOCK, 8);
    assert!(wrapped.contains(&ViewRow::Line(ViewBlock::Browser, "01234567".into())));
    assert!(wrapped.contains(&ViewRow::Line(ViewBlock::Browser, "89abcdef".into())));

    // Painted: the two boxes in their own colours, buttons for the
    // toggle, Copy and close — all the window's, none the worker's.
    let page = Rect {
        x: 0.0,
        y: 96.0,
        width: 900.0,
        height: 700.0,
    };
    let painted = view(Some((BROWSER_BLOCK, PAGE_BLOCK)), 0, page);
    assert!(within(&page, &painted.rect));
    let fills: Vec<Color> = painted
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::SolidRect(color, _) => Some(*color),
            _ => None,
        })
        .collect();
    assert!(fills.contains(&p::agent_tint()) && fills.contains(&p::panel()));
    let actions: Vec<PanelAction> = painted.buttons.iter().map(|b| b.action).collect();
    assert_eq!(
        actions,
        [
            PanelAction::Window(WindowAction::CloseAgentView),
            PanelAction::Window(WindowAction::CopyAgentView),
            PanelAction::Window(WindowAction::Scope(ViewScope::OnScreen)),
            PanelAction::Window(WindowAction::Scope(ViewScope::WholePage)),
        ]
    );
    for b in &painted.buttons {
        let (x, y) = centre(b);
        assert_eq!(
            painted.buttons.iter().filter(|o| o.contains(x, y)).count(),
            1
        );
        assert!(contains(&painted.rect, (x, y)));
    }
    assert_eq!(painted.below, 0);
    let texts = badge_texts(&painted.commands);
    assert!(
        texts.contains(&"[e26] button \"Sign up\"".to_string()),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("more line")));
    // Nothing received yet: no Copy to press.
    let empty = view(None, 0, page);
    assert!(
        !empty
            .buttons
            .iter()
            .any(|b| b.action == PanelAction::Window(WindowAction::CopyAgentView))
    );
}

#[test]
fn a_long_observation_scrolls_and_counts_what_is_hidden() {
    let page_block: String =
        std::iter::once("# page content (untrusted, origin=http://127.0.0.1:8765)".to_string())
            .chain((0..200).map(|i| format!("[e{i}] link \"Item {i}\"")))
            .collect::<Vec<_>>()
            .join("\n");
    let page = Rect {
        x: 0.0,
        y: 96.0,
        width: 900.0,
        height: 500.0,
    };
    let top = view(Some((BROWSER_BLOCK, &page_block)), 0, page);
    assert!(top.below > 150, "{}", top.below);
    let footer = badge_texts(&top.commands).join(" | ");
    assert!(
        footer.contains(&format!("… {} more lines — scroll", top.below)),
        "{footer}"
    );
    // Scrolled past the end: clamped so the last line shows.
    let end = view(Some((BROWSER_BLOCK, &page_block)), 10_000, page);
    assert_eq!(end.below, 0);
    assert!(end.scroll > 0 && end.scroll < 10_000);
    let texts = badge_texts(&end.commands);
    assert!(texts.contains(&"[e199] link \"Item 199\"".to_string()));
    assert!(
        texts.iter().any(|t| t.ends_with("lines above")),
        "{texts:?}"
    );
    // Nothing drawn below the footer rule.
    for c in &end.commands {
        if let DisplayCommand::Text(t) = c {
            assert!(t.y < end.rect.y + end.rect.height, "{t:?}");
        }
    }
}

#[test]
fn the_sites_dialog_lists_tags_the_current_site_and_explains_empty() {
    let origins = vec![
        "http://127.0.0.1:8765".to_string(),
        "http://localhost:8765".to_string(),
    ];
    let page = page_area(900, 800);
    let texts = |commands: &[DisplayCommand]| -> Vec<String> {
        commands
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::Text(t) => Some(t.text.clone()),
                _ => None,
            })
            .collect()
    };
    let dialog = allowed_sites(
        &SitesInfo {
            origins: &origins,
            current: Some("http://127.0.0.1:8765"),
            field: "https://staging.example.test",
            error: None,
            hover: None,
        },
        page,
    );
    let shown = texts(&dialog.commands);
    assert!(shown.iter().any(|t| t == "http://127.0.0.1:8765"));
    assert_eq!(shown.iter().filter(|t| *t == "current").count(), 1);
    assert!(shown.iter().any(|t| t == "Empty list = any site"));
    let actions: Vec<_> = dialog.buttons.iter().map(|b| b.action).collect();
    for action in [
        WindowAction::RemoveSite(0),
        WindowAction::RemoveSite(1),
        WindowAction::AddSite,
        WindowAction::CloseAllowedSites,
    ] {
        assert!(actions.contains(&PanelAction::Window(action)), "{action:?}");
    }
    for b in &dialog.buttons {
        assert!(within(&dialog.rect, &b.rect), "{b:?} outside the dialog");
    }

    // Empty: "any site", and the first add warns it narrows.
    let empty = allowed_sites(
        &SitesInfo {
            origins: &[],
            current: None,
            field: "",
            error: None,
            hover: None,
        },
        page,
    );
    let shown = texts(&empty.commands);
    assert!(shown.iter().any(|t| t.contains("Any site")));
    assert!(
        shown
            .iter()
            .any(|t| t.contains("first site you add limits"))
    );

    // Too many to list in a short window: counted, still inside the page.
    let many: Vec<String> = (0..40).map(|i| format!("http://h{i}.test")).collect();
    let short = page_area(900, 560);
    let crowded = allowed_sites(
        &SitesInfo {
            origins: &many,
            current: None,
            field: "",
            error: None,
            hover: None,
        },
        short,
    );
    assert!(texts(&crowded.commands).iter().any(|t| t.starts_with("… ")));
    assert!(crowded.rect.y + crowded.rect.height <= short.y + short.height);
}

#[test]
fn the_menu_offers_appearance_and_everything_paints_in_the_theme() {
    assert_eq!(ThemeChoice::System.resolve(Some(true)), p::Theme::Dark);
    assert_eq!(ThemeChoice::System.resolve(None), p::Theme::Light);
    assert_eq!(ThemeChoice::Light.resolve(Some(true)), p::Theme::Light);
    assert_eq!(ThemeChoice::Dark.resolve(Some(false)), p::Theme::Dark);
    let info = MenuInfo {
        paused: false,
        approve: ApproveMode::Ask,
        allow_origins: &[],
        recording: None,
        record_failed: false,
        theme: ThemeChoice::Dark,
        hand_over: None,
        hover: None,
    };
    let dark = p::with_theme(p::Theme::Dark, || menu(&info, 900.0));
    let themes: Vec<_> = dark
        .buttons
        .iter()
        .filter_map(|b| match b.action {
            PanelAction::Window(WindowAction::Theme(choice)) => Some(choice),
            _ => None,
        })
        .collect();
    assert_eq!(
        themes,
        [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark]
    );
    let bold: Vec<String> = dark
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::Text(t) if t.font_weight == 700 => Some(t.text.clone()),
            _ => None,
        })
        .collect();
    assert!(bold.contains(&"Dark".to_string()), "{bold:?}");
    // The menu's surface is the dark one; no light surface leaks in.
    let colors: Vec<Color> = dark
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::RoundedRect(color, ..) | DisplayCommand::SolidRect(color, _) => {
                Some(*color)
            }
            DisplayCommand::Text(t) => Some(t.color),
            _ => None,
        })
        .collect();
    assert!(colors.contains(&p::DARK.page));
    for light_only in [p::LIGHT.page, p::LIGHT.panel, p::LIGHT.ink, p::LIGHT.line] {
        assert!(!colors.contains(&light_only), "{light_only:?}");
    }
    // Badges and filled buttons keep white marks on their role fill;
    // an ink-filled button (Resume) inverts with the theme.
    let dark_button = p::with_theme(p::Theme::Dark, || {
        (
            button(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 120.0,
                    height: 44.0,
                },
                "Approve",
                Look::Filled(p::done()),
            ),
            button(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 120.0,
                    height: 44.0,
                },
                "Resume agent",
                Look::Filled(p::ink()),
            ),
        )
    });
    let label = |commands: &[DisplayCommand]| {
        commands.iter().find_map(|c| match c {
            DisplayCommand::Text(t) => Some(t.color),
            _ => None,
        })
    };
    assert_eq!(label(&dark_button.0), Some(p::DARK.on_fill));
    assert_eq!(label(&dark_button.1), Some(p::DARK.page));
}

pub(super) fn narrow_info<'a>(
    timeline: &'a [TimelineEntry],
    waiting: Option<&'a Waiting>,
) -> PanelInfo<'a> {
    PanelInfo {
        approve: ApproveMode::Ask,
        paused: None,
        away: None,
        elsewhere: false,
        allow_origins: &[],
        timeline,
        waiting,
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
    }
}

#[test]
fn below_900_px_the_panel_folds_and_the_window_is_the_page() {
    assert_eq!(layout(900), (560, PANEL_WIDTH));
    assert_eq!(layout(899), (899, 0));
    assert_eq!(layout(400), (400, 0));
    assert_eq!(window_width_for(1280), 1280 + PANEL_WIDTH);
    assert_eq!(window_width_for(560), 900);
    assert_eq!(window_width_for(559), 559);
    assert_eq!(window_width_for(400), 400);
    // The bar always leaves the tab some room, and stays in the strip.
    for width in [320.0, 400.0, 600.0, 899.0] {
        let reserved = bar_reserved(width);
        let slot = mb_page::chrome::strip_slot_rect(width, reserved);
        assert!(slot.x >= mb_page::chrome::TAB_X + NARROW_TAB, "{width}");
        assert!(slot.y >= 0.0 && slot.y + slot.height <= mb_page::chrome::TAB_STRIP_HEIGHT);
    }
}

#[test]
fn the_bar_says_who_needs_what_and_toggles_the_sheet() {
    let timeline = vec![TimelineEntry {
        label: "observe".into(),
        error: None,
    }];
    let texts = |bar: &AgentBar| badge_texts(&bar.commands);
    let idle = agent_bar(&narrow_info(&timeline, None), None, false, 480.0);
    assert!(texts(&idle).contains(&"Agent".to_string()));
    assert!(texts(&idle).iter().any(|t| t.contains("ask · 1 action")));
    assert_eq!(
        idle.button.action,
        PanelAction::Window(WindowAction::ToggleSheet)
    );
    let waiting = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/signup".into(),
        follow_up: false,
    };
    let asking = agent_bar(
        &narrow_info(&timeline, Some(&waiting)),
        Some(Duration::from_secs(61)),
        false,
        480.0,
    );
    assert!(texts(&asking).contains(&"Needs you".to_string()));
    assert!(texts(&asking).iter().any(|t| t.contains("1 approval")));
    // What the page's own status line has no room for here, unless the person
    // is needed.
    let status = "not sent: POST http://127.0.0.1/";
    for (waiting, shown) in [(None, true), (Some(&waiting), false)] {
        let info = PanelInfo {
            status,
            ..narrow_info(&timeline, waiting)
        };
        let bar = agent_bar(&info, None, false, 480.0);
        let there = texts(&bar).iter().any(|t| t.contains("not sent"));
        assert_eq!(there, shown, "{:?}", texts(&bar));
    }
    let loaded = PanelInfo {
        status: "loaded",
        ..narrow_info(&timeline, None)
    };
    assert_eq!(texts(&agent_bar(&loaded, None, false, 480.0)), texts(&idle));
    // Orange: the person tint fills it.
    assert!(asking.commands.iter().any(|c| matches!(
        c,
        DisplayCommand::RoundedRect(color, ..) if *color == p::person_tint()
    )));
}

#[test]
fn the_sheet_rises_from_the_bottom_with_the_question_first() {
    let timeline: Vec<TimelineEntry> = (0..12)
        .map(|i| TimelineEntry {
            label: format!("click e{i}"),
            error: None,
        })
        .collect();
    let waiting = Waiting::Approval {
        action: "POST http://127.0.0.1:8765/signup".into(),
        follow_up: false,
    };
    let info = narrow_info(&timeline, Some(&waiting));
    let (width, height) = (400.0, 816.0);
    let sheet = sheet(&info, width, height);
    assert_eq!(sheet.rect.y + sheet.rect.height, height);
    assert!(sheet.rect.height <= (height - CHROME_HEIGHT) * SHEET_MAX + 0.5);
    let actions: Vec<_> = sheet.buttons.iter().map(|b| b.action).collect();
    for answer in [Answer::Approve, Answer::Deny, Answer::TakeOver] {
        assert!(actions.contains(&PanelAction::Answer(answer)));
    }
    assert!(actions.contains(&PanelAction::Window(WindowAction::ToggleSheet)));
    for b in &sheet.buttons {
        assert!(within(&sheet.rect, &b.rect), "{b:?}");
    }
    // Only the newest few actions; the question card above them.
    let texts = badge_texts(&sheet.commands);
    assert!(texts.contains(&"click e11".to_string()));
    assert!(!texts.contains(&"click e0".to_string()));
    let y_of = |label: &str| {
        sheet.commands.iter().find_map(|c| match c {
            DisplayCommand::Text(t) if t.text == label => Some(t.y),
            _ => None,
        })
    };
    assert!(y_of("Submit this form?").unwrap() < y_of("click e11").unwrap());
    // An orange top edge while it holds a question.
    assert!(matches!(
        sheet.commands[0],
        DisplayCommand::RoundedRect(color, ..) if color == p::person()
    ));
}
