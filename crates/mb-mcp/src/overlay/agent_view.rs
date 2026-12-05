use super::*;

// ------------------------------------------- "What the agent sees" ---

const VIEW_MAX_WIDTH: f32 = 760.0;
pub(super) const VIEW_MARGIN: f32 = 16.0;
const VIEW_HEADER: f32 = 64.0;
const VIEW_FOOTER: f32 = 40.0;
pub(super) const VIEW_PAD: f32 = 20.0;
const VIEW_MONO: f32 = 12.0;
const VIEW_LINE: f32 = 18.0;
const VIEW_LABEL: f32 = 24.0;
const VIEW_GAP: f32 = 14.0;
const VIEW_BOX_PAD: f32 = 8.0;

/// What the viewer shows (board 8).
pub struct AgentViewInfo<'a> {
    pub scope: ViewScope,
    /// (trusted browser block, untrusted page block), verbatim.
    pub blocks: Option<(&'a str, &'a str)>,
    /// One sentence under the title: where these blocks come from.
    pub source: &'a str,
    /// First row shown (clamped by the layout).
    pub scroll: usize,
    pub copied: bool,
    pub hover: Option<(f32, f32)>,
}

/// The painted viewer: commands, its buttons, the dialog rect (input over
/// it never reaches the page) and the scroll it ended up at.
pub struct AgentView {
    pub commands: Vec<DisplayCommand>,
    pub buttons: Vec<Button>,
    pub rect: Rect,
    /// `info.scroll`, clamped to what can scroll.
    pub scroll: usize,
    /// Rows a page-down moves.
    pub page_rows: usize,
    /// Text lines below the visible part ("… N more lines").
    #[cfg(test)]
    pub below: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewBlock {
    Browser,
    Page,
}

/// One row of the viewer's scrolling body.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ViewRow {
    Label(String, ViewBlock),
    /// Box padding: top (true) or bottom edge of a block's box.
    Pad(ViewBlock, bool),
    Line(ViewBlock, String),
    Gap,
}

impl ViewRow {
    fn height(&self) -> f32 {
        match self {
            ViewRow::Label(..) => VIEW_LABEL,
            ViewRow::Pad(..) => VIEW_BOX_PAD,
            ViewRow::Line(..) => VIEW_LINE,
            ViewRow::Gap => VIEW_GAP,
        }
    }
}

/// `# page content (untrusted, origin=X)` → X (the browser wrote it from
/// the URL; the rest of that block is the page's).
fn page_origin(page: &str) -> &str {
    page.lines()
        .next()
        .and_then(|line| line.split_once("origin="))
        .map(|(_, rest)| rest.trim_end_matches(')'))
        .unwrap_or("the page")
}

// The two blocks as rows: a label over each, then its lines hard-wrapped
// at `columns` (monospace, so a char count is a width).
pub(super) fn view_rows(browser: &str, page: &str, columns: usize) -> Vec<ViewRow> {
    let columns = columns.max(8);
    let mut rows = Vec::new();
    let blocks = [
        (
            ViewBlock::Browser,
            "Browser — trusted, written by mini-browser".to_string(),
            browser,
        ),
        (
            ViewBlock::Page,
            format!("Page content — untrusted, written by {}", page_origin(page)),
            page,
        ),
    ];
    for (i, (block, label, body)) in blocks.into_iter().enumerate() {
        if i > 0 {
            rows.push(ViewRow::Gap);
        }
        rows.push(ViewRow::Label(label, block));
        rows.push(ViewRow::Pad(block, true));
        for line in body.trim_end_matches('\n').split('\n') {
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                rows.push(ViewRow::Line(block, String::new()));
            }
            for chunk in chars.chunks(columns) {
                rows.push(ViewRow::Line(block, chunk.iter().collect()));
            }
        }
        rows.push(ViewRow::Pad(block, false));
    }
    rows
}

// The largest first row that still fills the body.
fn max_scroll(rows: &[ViewRow], body: f32) -> usize {
    let mut used = 0.0;
    for (i, row) in rows.iter().enumerate().rev() {
        used += row.height();
        if used > body {
            return i + 1;
        }
    }
    0
}

/// The read-only "What the agent sees" dialog (board 8) over the page
/// area `page`. Long text scrolls (`info.scroll`, in rows); what doesn't
/// fit is counted in the footer.
pub fn agent_view(info: &AgentViewInfo<'_>, page: Rect) -> AgentView {
    let width = (page.width - 2.0 * VIEW_MARGIN).clamp(0.0, VIEW_MAX_WIDTH);
    let rect = Rect {
        x: page.x + ((page.width - width) / 2.0).max(0.0),
        y: page.y + VIEW_MARGIN,
        width,
        height: (page.height - 2.0 * VIEW_MARGIN).max(VIEW_HEADER + VIEW_FOOTER),
    };
    let mut commands = framed_rect(rect, 14.0, p::frame(), p::page()).to_vec();
    let mut buttons = Vec::new();
    let left = rect.x + VIEW_PAD;
    let inner = rect.width - 2.0 * VIEW_PAD;
    let right = rect.x + rect.width - VIEW_PAD;
    let hovered = |r: &Rect| info.hover.is_some_and(|point| contains(r, point));

    // Header: eye, title, scope toggle, Copy, close.
    let row_y = rect.y + (VIEW_HEADER - 32.0) / 2.0;
    commands.extend(eye_icon(
        left,
        rect.y + (VIEW_HEADER - 16.0) / 2.0,
        p::ink(),
    ));
    commands.push(text(
        "What the agent sees",
        left + 26.0,
        centered_text_y(rect.y, VIEW_HEADER, 16.0),
        16.0,
        p::ink(),
        true,
    ));
    let close = Rect {
        x: right - 32.0,
        y: row_y,
        width: 32.0,
        height: 32.0,
    };
    if hovered(&close) {
        commands.push(rounded(p::panel(), close, 8.0));
    }
    commands.extend(cross_icon(close.x + 9.0, close.y + 9.0, p::muted()));
    buttons.push(Button {
        rect: close,
        action: PanelAction::Window(WindowAction::CloseAgentView),
    });
    let copy_label = if info.copied { "Copied" } else { "Copy" };
    let copy_width = text_width(copy_label, BODY, false, 400) + 24.0;
    let copy = Rect {
        x: close.x - 8.0 - copy_width,
        y: row_y,
        width: copy_width,
        height: 32.0,
    };
    let look = if info.blocks.is_some() {
        Look::Plain
    } else {
        Look::Disabled
    };
    commands.extend(button(copy, copy_label, look));
    if info.blocks.is_some() {
        buttons.push(Button {
            rect: copy,
            action: PanelAction::Window(WindowAction::CopyAgentView),
        });
    }
    let segments = [
        ("On screen", ViewScope::OnScreen),
        ("Whole page", ViewScope::WholePage),
    ];
    let segment_widths: Vec<f32> = segments
        .iter()
        .map(|(label, _)| text_width(label, BODY, false, 700) + 24.0)
        .collect();
    let track_width = segment_widths.iter().sum::<f32>() + 3.0 * 3.0;
    let track = Rect {
        x: copy.x - 12.0 - track_width,
        y: row_y - 1.0,
        width: track_width,
        height: 34.0,
    };
    commands.push(rounded(p::panel(), track, 8.0));
    let mut sx = track.x + 3.0;
    for ((label, scope), w) in segments.into_iter().zip(segment_widths) {
        let segment = Rect {
            x: sx,
            y: track.y + 3.0,
            width: w,
            height: 28.0,
        };
        let selected = info.scope == scope;
        if selected {
            commands.push(rounded(p::page(), segment, 6.0));
        } else if hovered(&segment) {
            commands.push(rounded(p::line(), segment, 6.0));
        }
        let weight = if selected { 700 } else { 400 };
        let label_width = text_width(label, BODY, false, weight);
        commands.push(text(
            label,
            segment.x + (w - label_width) / 2.0,
            centered_text_y(segment.y, segment.height, BODY),
            BODY,
            if selected { p::ink() } else { p::muted() },
            selected,
        ));
        buttons.push(Button {
            rect: segment,
            action: PanelAction::Window(WindowAction::Scope(scope)),
        });
        sx += w + 3.0;
    }
    let rule = |commands: &mut Vec<DisplayCommand>, y: f32| {
        commands.push(DisplayCommand::SolidRect(
            p::line(),
            Rect {
                x: rect.x + 1.0,
                y,
                width: rect.width - 2.0,
                height: 1.0,
            },
        ));
    };
    rule(&mut commands, rect.y + VIEW_HEADER);

    // Where the text comes from.
    let mut y = rect.y + VIEW_HEADER + 14.0;
    paragraph(
        &mut commands,
        &mut y,
        info.source,
        left,
        inner,
        BODY,
        p::muted(),
        2,
    );
    y += 8.0;

    // The scrolling body.
    let footer_top = rect.y + rect.height - VIEW_FOOTER;
    let body_top = y;
    let body_height = (footer_top - 8.0 - body_top).max(0.0);
    let box_inner = inner - 28.0;
    let per_char = text_width("0000000000", VIEW_MONO, true, 400) / 10.0;
    let columns = (box_inner / per_char.max(1.0)) as usize;
    let rows = match info.blocks {
        Some((browser, page_block)) => view_rows(browser, page_block, columns),
        None => Vec::new(),
    };
    let scroll = info.scroll.min(max_scroll(&rows, body_height));
    let mut shown = 0;
    for row in &rows[scroll..] {
        if y + row.height() > body_top + body_height {
            break;
        }
        let (fill, border) = match row {
            ViewRow::Pad(ViewBlock::Browser, _) | ViewRow::Line(ViewBlock::Browser, _) => {
                (p::agent_tint(), p::agent_border())
            }
            _ => (p::panel(), p::line()),
        };
        let strip = Rect {
            x: left,
            y,
            width: inner,
            height: row.height(),
        };
        match row {
            ViewRow::Label(label, block) => {
                let ink = match block {
                    ViewBlock::Browser => p::agent_ink(),
                    ViewBlock::Page => p::muted(),
                };
                commands.push(text(
                    clip(label, (inner / 6.5) as usize),
                    left,
                    y + 4.0,
                    SMALL,
                    ink,
                    true,
                ));
            }
            ViewRow::Pad(_, top) => {
                // Rounded on the box's outer edge; a 1 px border all round.
                let radius = |r: f32| {
                    if *top {
                        CornerRadii {
                            tl: r,
                            tr: r,
                            br: 0.0,
                            bl: 0.0,
                        }
                    } else {
                        CornerRadii {
                            tl: 0.0,
                            tr: 0.0,
                            br: r,
                            bl: r,
                        }
                    }
                };
                commands.push(DisplayCommand::RoundedRect(border, strip, radius(10.0)));
                let (dy, dh) = if *top { (1.0, -1.0) } else { (0.0, -1.0) };
                commands.push(DisplayCommand::RoundedRect(
                    fill,
                    Rect {
                        x: strip.x + 1.0,
                        y: strip.y + dy,
                        width: strip.width - 2.0,
                        height: strip.height + dh,
                    },
                    radius(9.0),
                ));
            }
            ViewRow::Line(_, line) => {
                commands.push(DisplayCommand::SolidRect(border, strip));
                commands.push(DisplayCommand::SolidRect(
                    fill,
                    Rect {
                        x: strip.x + 1.0,
                        width: strip.width - 2.0,
                        ..strip
                    },
                ));
                if !line.is_empty() {
                    commands.push(text_cmd(
                        line.clone(),
                        left + 14.0,
                        centered_text_y(y, VIEW_LINE, VIEW_MONO),
                        VIEW_MONO,
                        p::ink(),
                        400,
                        true,
                    ));
                }
            }
            ViewRow::Gap => {}
        }
        y += row.height();
        shown += 1;
    }
    if rows.is_empty() {
        commands.push(text(
            "Nothing yet — switch to Whole page to look at this page as the agent would.",
            left,
            body_top,
            BODY,
            p::faint(),
            false,
        ));
    }
    let lines = |rows: &[ViewRow]| {
        rows.iter()
            .filter(|row| matches!(row, ViewRow::Line(..)))
            .count()
    };
    let above = lines(&rows[..scroll]);
    let below = lines(&rows[(scroll + shown).min(rows.len())..]);

    // Footer: read-only note, and how much is out of view.
    rule(&mut commands, footer_top);
    let footer_y = centered_text_y(footer_top, VIEW_FOOTER, SMALL);
    commands.push(text(
        "Read-only · nothing here is sent to the agent",
        left,
        footer_y,
        SMALL,
        p::muted(),
        false,
    ));
    let more = match (above, below) {
        (0, 0) => String::new(),
        (0, n) => format!("… {n} more line{} — scroll", if n == 1 { "" } else { "s" }),
        (a, 0) => format!("{a} line{} above", if a == 1 { "" } else { "s" }),
        (a, n) => format!(
            "{a} above · … {n} more line{}",
            if n == 1 { "" } else { "s" }
        ),
    };
    if !more.is_empty() {
        let more_width = text_width(&more, SMALL, false, 700);
        commands.push(text(
            more,
            right - more_width,
            footer_y,
            SMALL,
            p::ink(),
            true,
        ));
    }
    AgentView {
        commands,
        buttons,
        rect,
        scroll,
        page_rows: shown.saturating_sub(1).max(1),
        #[cfg(test)]
        below,
    }
}
