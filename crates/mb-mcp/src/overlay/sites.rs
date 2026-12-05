use super::*;

// ------------------------------------------------------ "Allowed sites" ---

const SITES_MAX_WIDTH: f32 = 520.0;
const SITES_ROW: f32 = 44.0;
const SITES_GAP: f32 = 8.0;
const SITES_MONO: f32 = 13.0;
/// The add field keeps at most this many characters (no origin is longer;
/// a paste of a whole page is not a site).
pub const SITES_FIELD_MAX: usize = 200;
const SITES_PLACEHOLDER: &str = "https://staging.example.test";

/// What the "Allowed sites" dialog shows (board 8, right).
pub struct SitesInfo<'a> {
    /// The list now (empty = any site).
    pub origins: &'a [String],
    /// The origin of the page on screen, tagged "current" in the list.
    pub current: Option<&'a str>,
    /// What the person has typed into the add field.
    pub field: &'a str,
    /// Why the last Add didn't take ("Not a site address…").
    pub error: Option<&'a str>,
    pub hover: Option<(f32, f32)>,
}

/// The painted dialog: commands, its buttons and its rect (input over it
/// never reaches the page — it is modal).
pub struct SitesDialog {
    pub commands: Vec<DisplayCommand>,
    pub buttons: Vec<Button>,
    pub rect: Rect,
}

/// The "Allowed sites" dialog (board 8, right) at the top of the page
/// area `page`: the list with × on each row, the add field (always
/// focused — the dialog's only text box) with its Add button, and the
/// "empty list = any site" note. Rows that don't fit are counted.
pub fn allowed_sites(info: &SitesInfo<'_>, page: Rect) -> SitesDialog {
    let width = (page.width - 2.0 * VIEW_MARGIN).clamp(0.0, SITES_MAX_WIDTH);
    let x = page.x + ((page.width - width) / 2.0).max(0.0);
    let top = page.y + VIEW_MARGIN;
    let left = x + VIEW_PAD;
    let inner = (width - 2.0 * VIEW_PAD).max(0.0);
    let right = x + width - VIEW_PAD;
    let hovered = |r: &Rect| info.hover.is_some_and(|point| contains(r, point));
    let per_char = text_width("0000000000", SITES_MONO, true, 400) / 10.0;
    let mut commands = Vec::new();
    let mut buttons = Vec::new();

    // Header: title, what the list does, close.
    let close = Rect {
        x: right - 32.0 + 8.0,
        y: top + 12.0,
        width: 32.0,
        height: 32.0,
    };
    if hovered(&close) {
        commands.push(rounded(p::panel(), close, 8.0));
    }
    commands.extend(cross_icon(close.x + 9.0, close.y + 9.0, p::muted()));
    buttons.push(Button {
        rect: close,
        action: PanelAction::Window(WindowAction::CloseAllowedSites),
    });
    commands.push(text(
        "Allowed sites",
        left,
        top + 18.0,
        16.0,
        p::ink(),
        true,
    ));
    let mut y = top + 18.0 + line_height(16.0) + 2.0;
    paragraph(
        &mut commands,
        &mut y,
        "The agent can only go to these. Anything else is refused at once — no card, no asking.",
        left,
        inner - 24.0,
        BODY,
        p::muted(),
        3,
    );
    y += 14.0;
    let rule = |commands: &mut Vec<DisplayCommand>, y: f32| {
        commands.push(DisplayCommand::SolidRect(
            p::line(),
            Rect {
                x: x + 1.0,
                y,
                width: width - 2.0,
                height: 1.0,
            },
        ));
    };
    rule(&mut commands, y);
    y += 14.0;

    // The list. Leave room below for the field, its note and the footer.
    // (field, its note, the footer's title and note, the "… N more" line)
    let reserved =
        4.0 + SITES_ROW + 6.0 + 2.0 * 18.0 + 12.0 + 14.0 + 22.0 + 4.0 * 18.0 + 14.0 + 24.0;
    let room = (page.y + page.height - VIEW_MARGIN - reserved - y).max(0.0);
    let fits = ((room + SITES_GAP) / (SITES_ROW + SITES_GAP)).floor() as usize;
    let shown = if info.origins.len() > fits {
        // The last row that would fit becomes the "… N more" line.
        fits.saturating_sub(1)
    } else {
        info.origins.len()
    };
    if info.origins.is_empty() {
        let row = Rect {
            x: left,
            y,
            width: inner,
            height: SITES_ROW,
        };
        commands.push(rounded(p::panel(), row, 10.0));
        commands.push(text(
            "Any site — the list is empty",
            row.x + 14.0,
            centered_text_y(row.y, row.height, BODY),
            BODY,
            p::muted(),
            false,
        ));
        y += SITES_ROW + SITES_GAP;
    }
    for (i, origin) in info.origins.iter().enumerate().take(shown) {
        let row = Rect {
            x: left,
            y,
            width: inner,
            height: SITES_ROW,
        };
        commands.extend(framed_rect(row, 10.0, p::line(), p::page()));
        let remove = Rect {
            x: row.x + row.width - 8.0 - 32.0,
            y: row.y + (SITES_ROW - 32.0) / 2.0,
            width: 32.0,
            height: 32.0,
        };
        if hovered(&remove) {
            commands.push(rounded(p::panel(), remove, 8.0));
        }
        commands.extend(cross_icon(remove.x + 9.0, remove.y + 9.0, p::muted()));
        buttons.push(Button {
            rect: remove,
            action: PanelAction::Window(WindowAction::RemoveSite(i)),
        });
        let mut text_right = remove.x - 10.0;
        if info.current == Some(origin.as_str()) {
            let tag_width = text_width("current", SMALL, false, 400);
            text_right -= tag_width;
            commands.push(text(
                "current",
                text_right,
                centered_text_y(row.y, row.height, SMALL),
                SMALL,
                p::muted(),
                false,
            ));
            text_right -= 10.0;
        }
        let columns = ((text_right - row.x - 14.0) / per_char.max(1.0)) as usize;
        commands.push(text_cmd(
            clip(origin, columns),
            row.x + 14.0,
            centered_text_y(row.y, row.height, SITES_MONO),
            SITES_MONO,
            p::ink(),
            400,
            true,
        ));
        y += SITES_ROW + SITES_GAP;
    }
    if shown < info.origins.len() {
        let more = info.origins.len() - shown;
        commands.push(text(
            format!(
                "… {more} {}site{} — the window is too short to list them",
                if shown > 0 { "more " } else { "" },
                if more == 1 { "" } else { "s" }
            ),
            left + 14.0,
            y,
            SMALL,
            p::muted(),
            false,
        ));
        y += 24.0;
    }

    // The add field (always focused) and Add.
    y += 4.0;
    let add_width = text_width("Add", 14.0, false, 700) + 36.0;
    let add = Rect {
        x: right - add_width,
        y,
        width: add_width,
        height: SITES_ROW,
    };
    let field = Rect {
        x: left,
        y,
        width: (add.x - 8.0 - left).max(0.0),
        height: SITES_ROW,
    };
    let border = if info.error.is_some() {
        p::stop_border()
    } else {
        p::agent()
    };
    commands.extend(framed_rect(field, 10.0, border, p::page()));
    let columns = ((field.width - 30.0) / per_char.max(1.0)) as usize;
    let text_y = centered_text_y(field.y, field.height, SITES_MONO);
    let shown_text = clip_start(info.field, columns);
    let typed_width = if info.field.is_empty() {
        commands.push(text_cmd(
            SITES_PLACEHOLDER,
            field.x + 12.0,
            text_y,
            SITES_MONO,
            p::faint(),
            400,
            true,
        ));
        0.0
    } else {
        let w = text_width(&shown_text, SITES_MONO, true, 400);
        commands.push(text_cmd(
            shown_text,
            field.x + 12.0,
            text_y,
            SITES_MONO,
            p::ink(),
            400,
            true,
        ));
        w
    };
    // A steady caret: the field always has the keyboard while open.
    commands.push(DisplayCommand::SolidRect(
        p::agent_ink(),
        Rect {
            x: field.x + 12.0 + typed_width + 1.0,
            y: field.y + 12.0,
            width: 1.5,
            height: SITES_ROW - 24.0,
        },
    ));
    let can_add = !info.field.trim().is_empty();
    commands.extend(button(
        add,
        "Add",
        if can_add {
            Look::Filled(p::agent())
        } else {
            Look::Disabled
        },
    ));
    if can_add {
        buttons.push(Button {
            rect: add,
            action: PanelAction::Window(WindowAction::AddSite),
        });
    }
    y += SITES_ROW + 6.0;
    let (note, color) = match info.error {
        Some(error) => (error, p::stop_text()),
        None if info.origins.is_empty() => (
            "The first site you add limits the agent to the list.",
            p::muted(),
        ),
        None => ("Type a site and press Enter or Add.", p::faint()),
    };
    paragraph(&mut commands, &mut y, note, left, inner, SMALL, color, 2);
    y += 12.0;

    // Footer: what an empty list means, and when changes apply.
    rule(&mut commands, y);
    y += 14.0;
    commands.push(text("Empty list = any site", left, y, BODY, p::ink(), true));
    y += line_height(BODY) + 2.0;
    paragraph(
        &mut commands,
        &mut y,
        "Then leaving the current site still goes through the approval mode (Ask me / Refuse / Allow). Changes apply to the agent's next action; the agent is not told the list.",
        left,
        inner,
        SMALL,
        p::muted(),
        4,
    );
    y += 14.0;

    let rect = Rect {
        x,
        y: top,
        width,
        height: y - top,
    };
    let mut all = framed_rect(rect, 14.0, p::frame(), p::page()).to_vec();
    all.extend(commands);
    SitesDialog {
        commands: all,
        buttons,
        rect,
    }
}
