use super::*;

// ------------------------------------------- narrow window: bar + sheet ---

/// The tab keeps at least this much of the strip beside the bar.
pub(super) const NARROW_TAB: f32 = 120.0;
const BAR_MAX: f32 = 420.0;
const SHEET_PAD: f32 = 16.0;
const SHEET_HANDLE: f32 = 22.0;
/// The sheet never covers more of the page area than this.
pub(super) const SHEET_MAX: f32 = 0.85;
const SHEET_ROWS: usize = 4;

/// Width the narrow window reserves in the tab strip for the agent bar
/// (`ChromeExtras::strip_reserved`).
pub fn bar_reserved(page_width: f32) -> f32 {
    (page_width - 12.0 - mb_page::chrome::TAB_X - 8.0 - NARROW_TAB).clamp(0.0, BAR_MAX)
}

/// Whether something on the panel needs the person (a question card or the
/// pause): the bar turns orange and the sheet opens by itself. (Not over a tab
/// of theirs for a question in the agent's: there only the bar says so.)
pub fn needs_person(info: &PanelInfo<'_>) -> bool {
    let asks = info.waiting.is_some() && info.away.is_none() && !info.elsewhere;
    asks || info.paused.is_some()
}

/// The agent bar: the side panel folded into one line (board 10).
pub struct AgentBar {
    pub commands: Vec<DisplayCommand>,
    pub button: Button,
}

// What the bar says: (tone, bold part, the rest).
fn bar_text(
    info: &PanelInfo<'_>,
    recording: Option<Duration>,
) -> (Color, Color, Color, String, String) {
    let person = (p::person_tint(), p::person_border(), p::person());
    let agent = (p::agent_tint(), p::agent_border(), p::agent());
    let idle = (p::panel(), p::line(), p::faint());
    let ((fill, border, dot), bold, mut rest) = if info.paused.is_some() {
        (
            person,
            "Paused".to_string(),
            "you have the wheel".to_string(),
        )
    } else if let Some(held) = &info.away {
        let (tone, bold, rest) = match (info.waiting, held) {
            (Some(_), _) => (person, "Needs you", "in the agent's tab"),
            (None, Some(_)) => (agent, "Agent waiting", "for you to come back"),
            (None, None) => (idle, "Your tab", "the agent can't see it"),
        };
        (tone, bold.into(), rest.into())
    } else {
        match info.waiting {
            Some(_) if info.elsewhere => (
                person,
                "Needs you".into(),
                "in another tab of the agent's".into(),
            ),
            Some(Waiting::Approval { .. }) => (person, "Needs you".into(), "1 approval".into()),
            Some(Waiting::Handoff { .. }) => (person, "Needs you".into(), "a password".into()),
            Some(Waiting::TakenOver { .. }) => {
                (person, "Your turn".into(), "hand back when done".into())
            }
            None if info.no_agent_yet() => (idle, "No agent attached".into(), String::new()),
            None => {
                let n = info.timeline.len();
                let mut rest = format!(
                    "{} · {n} action{}",
                    mode_word(info.approve),
                    if n == 1 { "" } else { "s" }
                );
                if info.page_wait.is_some() {
                    rest.push_str(" · waiting");
                }
                (agent, "Agent".into(), rest)
            }
        }
    };
    // (What needs the person matters more, and a page that is there says so
    // itself.)
    if dot != person.2 && !matches!(info.status, "" | "loaded") {
        rest = info.status.to_string();
    }
    if let Some(elapsed) = recording {
        if !rest.is_empty() {
            rest.push_str(" · ");
        }
        rest.push_str(&format!("REC {}", clock(elapsed)));
    }
    (fill, border, dot, bold, rest)
}

/// The bar in the tab strip slot (`chrome::strip_slot_rect`): a dot, who
/// needs what, a chevron. Clicking it opens or folds the sheet.
pub fn agent_bar(
    info: &PanelInfo<'_>,
    recording: Option<Duration>,
    open: bool,
    page_width: f32,
) -> AgentBar {
    let rect = mb_page::chrome::strip_slot_rect(page_width, bar_reserved(page_width));
    let (fill, border, dot, bold, rest) = bar_text(info, recording);
    let mut commands = framed_rect(rect, 10.0, border, fill).to_vec();
    commands.extend(ring_icon(
        rect.x + 10.0,
        rect.y + (rect.height - 8.0) / 2.0,
        8.0,
        8.0,
        dot,
        None,
    ));
    let text_x = rect.x + 26.0;
    let room = (rect.x + rect.width - 30.0 - text_x).max(0.0);
    let y = centered_text_y(rect.y, rect.height, BODY);
    let bold_width = text_width(&bold, BODY, false, 700);
    let per_char = text_width("abcdefghij", BODY, false, 400) / 10.0;
    if bold_width <= room {
        commands.push(text(bold, text_x, y, BODY, p::ink(), true));
        let rest_room = room - bold_width;
        if !rest.is_empty() && rest_room > 30.0 {
            let rest = clip(&format!(" · {rest}"), (rest_room / per_char) as usize);
            commands.push(text(rest, text_x + bold_width, y, BODY, p::ink(), false));
        }
    } else {
        commands.push(text(
            clip(&bold, (room / per_char) as usize),
            text_x,
            y,
            BODY,
            p::ink(),
            true,
        ));
    }
    // Chevron: down = the sheet opens, up = it folds.
    let (cx, cy) = (rect.x + rect.width - 22.0, rect.y + rect.height / 2.0 - 3.0);
    let points: &[(f32, f32)] = if open {
        &[(1.0, 5.0), (5.0, 1.0), (9.0, 5.0)]
    } else {
        &[(1.0, 1.0), (5.0, 5.0), (9.0, 1.0)]
    };
    commands.extend(stroke(points, cx, cy, 1.5, p::ink()));
    AgentBar {
        commands,
        button: Button {
            rect,
            action: PanelAction::Window(WindowAction::ToggleSheet),
        },
    }
}

/// The narrow window's sheet: the panel's cards and the newest actions,
/// rising from the bottom of the window over the page.
pub struct Sheet {
    pub commands: Vec<DisplayCommand>,
    pub buttons: Vec<Button>,
    pub rect: Rect,
}

/// The sheet for a `width` × `window_height` window (board 10: "a question
/// for the person opens as a sheet from the bottom"). Its height is its
/// content, at most `SHEET_MAX` of the page area; the cards come first so a
/// question is never the part cut off.
pub fn sheet(info: &PanelInfo<'_>, width: f32, window_height: f32) -> Sheet {
    let max_height = ((window_height - CHROME_HEIGHT) * SHEET_MAX).max(SHEET_HANDLE + 40.0);
    let left = SHEET_PAD;
    let inner = (width - 2.0 * SHEET_PAD).max(0.0);
    // Drawn at the origin, then moved up from the bottom once its height
    // is known.
    let mut body = Vec::new();
    let mut buttons = Vec::new();
    let mut y = panel_cards(
        &mut body,
        &mut buttons,
        info,
        left,
        inner,
        SHEET_HANDLE + 6.0,
    );
    let header = line_height(BODY) + 4.0;
    let rows = ((max_height - SHEET_PAD - y - header) / ROW).clamp(0.0, SHEET_ROWS as f32) as usize;
    if rows > 0 || info.timeline.is_empty() {
        y = panel_timeline(&mut body, info, left, inner, y, rows.max(1));
        // The last line (the "waiting" note, the running wait_for) isn't
        // counted in the y it returns.
        if info.timeline.is_empty() || info.page_wait.is_some() {
            y += ROW;
        }
    }
    let height = (y + SHEET_PAD).clamp(SHEET_HANDLE + 40.0, max_height);
    let top = window_height - height;
    let rect = Rect {
        x: 0.0,
        y: top,
        width,
        height,
    };
    let radii = |r: f32| CornerRadii {
        tl: r,
        tr: r,
        br: 0.0,
        bl: 0.0,
    };
    // A 2 px orange top edge while it holds a question (board 10), a
    // frame-grey one otherwise.
    let edge = if needs_person(info) {
        p::person()
    } else {
        p::frame()
    };
    let mut commands = vec![
        DisplayCommand::RoundedRect(edge, rect, radii(16.0)),
        DisplayCommand::RoundedRect(
            p::page(),
            Rect {
                x: rect.x,
                y: rect.y + 2.0,
                width: rect.width,
                height: rect.height - 2.0,
            },
            radii(15.0),
        ),
        rounded(
            p::frame(),
            Rect {
                x: width / 2.0 - 18.0,
                y: top + 9.0,
                width: 36.0,
                height: 4.0,
            },
            2.0,
        ),
    ];
    commands.extend(mb_page::render::translate(body, 0.0, top));
    let mut buttons: Vec<Button> = buttons
        .into_iter()
        .map(|b| Button {
            rect: Rect {
                y: b.rect.y + top,
                ..b.rect
            },
            ..b
        })
        .collect();
    // The handle folds it (the bar does too).
    buttons.push(Button {
        rect: Rect {
            x: 0.0,
            y: top,
            width,
            height: SHEET_HANDLE,
        },
        action: PanelAction::Window(WindowAction::ToggleSheet),
    });
    Sheet {
        commands,
        buttons,
        rect,
    }
}
