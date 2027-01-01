use super::*;

// --------------------------------------------------------- the ⋮ menu ---

pub const MENU_WIDTH: f32 = 330.0;
const MENU_PAD: f32 = 8.0;
const MENU_ROW: f32 = 40.0;
const MENU_FONT: f32 = 14.0;
const MENU_HEADER: f32 = 11.0;
const SEGMENT_HEIGHT: f32 = 38.0;

/// What the ⋮ menu shows.
pub struct MenuInfo<'a> {
    pub paused: bool,
    pub approve: ApproveMode,
    pub allow_origins: &'a [String],
    /// Recording the session: for how long.
    pub recording: Option<Duration>,
    /// The last "Record this session" couldn't create its directory.
    pub record_failed: bool,
    /// The window's appearance setting.
    pub theme: ThemeChoice,
    /// The person's tab in front: whether the agent can be given its address,
    /// or why not. `None`: it is a tab of the agent's.
    pub hand_over: Option<Result<(), &'a str>>,
    /// The mouse, for the hover wash.
    pub hover: Option<(f32, f32)>,
}

/// The open ⋮ menu: its commands, clickable items, and its whole rect
/// (input over it never reaches the page).
pub struct Menu {
    pub commands: Vec<DisplayCommand>,
    pub buttons: Vec<Button>,
    pub rect: Rect,
}

/// The ⋮ menu (board 2b), hanging under the menu button at the right of
/// the page area. Agent section first (pause, approval mode): the controls
/// a watcher needs. Items that aren't built yet are listed greyed out.
pub fn menu(info: &MenuInfo<'_>, page_width: f32) -> Menu {
    let button = mb_page::chrome::menu_button_rect(page_width);
    let right = button.x + button.width;
    let x = (right - MENU_WIDTH).max(4.0);
    let width = MENU_WIDTH.min(page_width - 8.0).max(0.0);
    let top = button.y + button.height + 4.0;
    let inner_x = x + MENU_PAD;
    let inner_width = width - 2.0 * MENU_PAD;
    let mut commands = Vec::new();
    let mut buttons = Vec::new();
    let mut y = top + MENU_PAD;

    let header = |commands: &mut Vec<DisplayCommand>, y: &mut f32, label: &str| {
        commands.push(text(
            label,
            inner_x + 10.0,
            *y + 8.0,
            MENU_HEADER,
            p::muted(),
            true,
        ));
        *y += 26.0;
    };
    // One row: hover wash (or the given tint), optional icon slot, label,
    // a value at the right.
    let row = |commands: &mut Vec<DisplayCommand>,
               y: &mut f32,
               label: &str,
               value: &str,
               enabled: bool,
               tint: Option<Color>|
     -> Rect {
        let rect = Rect {
            x: inner_x,
            y: *y,
            width: inner_width,
            height: MENU_ROW,
        };
        let hovered = enabled && info.hover.is_some_and(|p| contains(&rect, p));
        if let Some(fill) = tint.or(hovered.then_some(p::panel())) {
            commands.push(rounded(fill, rect, 8.0));
        }
        let ink = if enabled { p::ink() } else { p::disabled() };
        commands.push(text(
            label,
            rect.x + 34.0,
            centered_text_y(rect.y, MENU_ROW, MENU_FONT),
            MENU_FONT,
            ink,
            false,
        ));
        if !value.is_empty() {
            let value_width = text_width(value, SMALL, false, 400);
            commands.push(text(
                value,
                rect.x + rect.width - 10.0 - value_width,
                centered_text_y(rect.y, MENU_ROW, SMALL),
                SMALL,
                if enabled { p::muted() } else { p::disabled() },
                false,
            ));
        }
        *y += MENU_ROW + 2.0;
        rect
    };
    let rule = |commands: &mut Vec<DisplayCommand>, y: &mut f32| {
        *y += 4.0;
        commands.push(DisplayCommand::SolidRect(
            p::line(),
            Rect {
                x: inner_x + 4.0,
                y: *y,
                width: inner_width - 8.0,
                height: 1.0,
            },
        ));
        *y += 5.0;
    };

    header(&mut commands, &mut y, "AGENT");
    // Pause / resume: the watcher's stop button, tinted with the color of
    // whoever it hands the page to.
    let (label, control, tint) = if info.paused {
        ("Resume the agent", Control::Resume, p::person_tint())
    } else {
        ("Pause the agent", Control::Pause, p::agent_tint())
    };
    let rect = row(&mut commands, &mut y, label, "", true, Some(tint));
    if info.paused {
        commands.extend(play_icon(rect.x + 11.0, rect.y + 13.0, 14.0, p::agent()));
    } else {
        commands.extend(pause_icon(rect.x + 11.0, rect.y + 13.0, 14.0, p::agent()));
    }
    buttons.push(Button {
        rect,
        action: PanelAction::Control(control),
    });

    // Approval mode: a segmented control, applied from the next action.
    segmented(
        &mut commands,
        &mut buttons,
        &mut y,
        (inner_x, inner_width),
        "Before POST or other origins",
        &[
            (
                "Ask me",
                PanelAction::Control(Control::Approve(ApproveMode::Ask)),
                info.approve == ApproveMode::Ask,
            ),
            (
                "Refuse",
                PanelAction::Control(Control::Approve(ApproveMode::Deny)),
                info.approve == ApproveMode::Deny,
            ),
            (
                "Allow",
                PanelAction::Control(Control::Approve(ApproveMode::Auto)),
                info.approve == ApproveMode::Auto,
            ),
        ],
        info.hover,
    );

    // Where the agent may go at all: opens the "Allowed sites" dialog.
    let origins = match info.allow_origins.len() {
        0 => "any site".to_string(),
        1 => clip_start(&info.allow_origins[0], 24),
        n => format!("{n} sites"),
    };
    let rect = row(&mut commands, &mut y, "Allowed sites", &origins, true, None);
    commands.extend(globe_icon(rect.x + 10.0, rect.y + 12.0, p::ink()));
    buttons.push(Button {
        rect,
        action: PanelAction::Window(WindowAction::ShowAllowedSites),
    });
    if let Some(can) = info.hand_over {
        let (why, enabled) = (can.err().unwrap_or_default(), can.is_ok());
        let label = match enabled {
            true => "Open this address in an agent tab",
            false => "Open in an agent tab",
        };
        let rect = row(&mut commands, &mut y, label, why, enabled, None);
        if enabled {
            buttons.push(Button {
                rect,
                action: PanelAction::Control(Control::HandOver),
            });
        }
    }
    rule(&mut commands, &mut y);

    // Record: start / stop the session log (person-only, like pause).
    header(&mut commands, &mut y, "RECORD");
    let (label, control, value) = match info.recording {
        Some(elapsed) => (
            "Stop recording",
            Control::StopRecording,
            format!("REC {}", clock(elapsed)),
        ),
        None if info.record_failed => (
            "Record this session",
            Control::StartRecording,
            "couldn't start".to_string(),
        ),
        None => (
            "Record this session",
            Control::StartRecording,
            String::new(),
        ),
    };
    let rect = row(&mut commands, &mut y, label, "", true, None);
    if info.recording.is_some() {
        // Stop: a red square.
        commands.push(rounded(
            p::stop(),
            Rect {
                x: rect.x + 13.0,
                y: rect.y + 15.0,
                width: 10.0,
                height: 10.0,
            },
            2.0,
        ));
    } else {
        commands.extend(ring_icon(
            rect.x + 10.0,
            rect.y + 12.0,
            16.0,
            10.0,
            p::stop(),
            None,
        ));
    }
    if !value.is_empty() {
        let value_width = text_width(&value, SMALL, false, 400);
        commands.push(text(
            value,
            rect.x + rect.width - 10.0 - value_width,
            centered_text_y(rect.y, MENU_ROW, SMALL),
            SMALL,
            p::stop_text(),
            false,
        ));
    }
    buttons.push(Button {
        rect,
        action: PanelAction::Control(control),
    });
    rule(&mut commands, &mut y);

    // View: the observation text, read-only.
    header(&mut commands, &mut y, "VIEW");
    let rect = row(&mut commands, &mut y, "What the agent sees", "", true, None);
    commands.extend(eye_icon(rect.x + 10.0, rect.y + 12.0, p::ink()));
    buttons.push(Button {
        rect,
        action: PanelAction::Window(WindowAction::ShowAgentView),
    });
    // The window's appearance (board 10): follow the OS, or pin one.
    y += 4.0;
    let themes = [
        ("System", ThemeChoice::System),
        ("Light", ThemeChoice::Light),
        ("Dark", ThemeChoice::Dark),
    ]
    .map(|(label, choice)| {
        (
            label,
            PanelAction::Window(WindowAction::Theme(choice)),
            info.theme == choice,
        )
    });
    segmented(
        &mut commands,
        &mut buttons,
        &mut y,
        (inner_x, inner_width),
        "Appearance",
        &themes,
        info.hover,
    );
    y += MENU_PAD - 10.0;

    let rect = Rect {
        x,
        y: top,
        width,
        height: y - top,
    };
    // No shadow (board 1 "drawable by our engine"): a frame-grey border
    // sets the menu off the page.
    let mut all = framed_rect(rect, 12.0, p::frame(), p::page()).to_vec();
    all.extend(commands);
    Menu {
        commands: all,
        buttons,
        rect,
    }
}

// A labelled segmented control in the menu (approval mode, appearance):
// the selected segment is the surface color and bold.
#[allow(clippy::too_many_arguments)]
fn segmented(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    y: &mut f32,
    (inner_x, inner_width): (f32, f32),
    label: &str,
    items: &[(&str, PanelAction, bool)],
    hover: Option<(f32, f32)>,
) {
    commands.push(text(
        label,
        inner_x + 10.0,
        *y + 4.0,
        BODY,
        p::muted(),
        false,
    ));
    *y += 24.0;
    let track = Rect {
        x: inner_x + 10.0,
        y: *y,
        width: inner_width - 20.0,
        height: SEGMENT_HEIGHT,
    };
    commands.push(rounded(p::panel(), track, 8.0));
    let gap = 4.0;
    let n = items.len().max(1) as f32;
    let segment_width = (track.width - 6.0 - gap * (n - 1.0)) / n;
    for (i, (label, action, selected)) in items.iter().enumerate() {
        let rect = Rect {
            x: track.x + 3.0 + i as f32 * (segment_width + gap),
            y: track.y + 3.0,
            width: segment_width,
            height: SEGMENT_HEIGHT - 6.0,
        };
        if *selected {
            commands.push(rounded(p::page(), rect, 6.0));
        } else if hover.is_some_and(|p| contains(&rect, p)) {
            commands.push(rounded(p::line(), rect, 6.0));
        }
        let weight = if *selected { 700 } else { 400 };
        let label_width = text_width(label, BODY, false, weight);
        commands.push(text(
            *label,
            rect.x + (rect.width - label_width).max(0.0) / 2.0,
            centered_text_y(rect.y, rect.height, BODY),
            BODY,
            if *selected { p::ink() } else { p::muted() },
            *selected,
        ));
        buttons.push(Button {
            rect,
            action: *action,
        });
    }
    *y += SEGMENT_HEIGHT + 8.0;
}
