use super::*;

// Split on spaces into lines of at most `max` chars, `limit` lines.
pub fn wrap(s: &str, max: usize, limit: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in s.split(' ') {
        // (Once per word: a page's address may be of any length.)
        let chars: Vec<char> = word.chars().collect();
        let mut left = chars.as_slice();
        while let Some((line, _)) = left.split_at_checked(max)
            && left.len() > max
        {
            // A long URL breaks after a '/' when one falls in the back half
            // of the line, so a path segment isn't split mid-name.
            let take = line
                .iter()
                .rposition(|&c| c == '/')
                .filter(|&i| i + 1 > max / 2)
                .map_or(max, |i| i + 1);
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let (head, tail) = left.split_at(take);
            lines.push(head.iter().collect());
            left = tail;
        }
        let word: String = left.iter().collect();
        if current.is_empty() {
            current = word;
        } else if current.chars().count() + 1 + word.chars().count() <= max {
            current.push(' ');
            current.push_str(&word);
        } else {
            lines.push(std::mem::replace(&mut current, word));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > limit {
        lines.truncate(limit);
        if let Some(last) = lines.last_mut() {
            *last = clip(&format!("{last}…"), max);
        }
    }
    lines
}

// Average glyph width in this face, to turn the pixel budget into the char
// budget `wrap` splits long words by.
fn chars_in(width: f32, size: f32, mono: bool) -> usize {
    let sample = "abcdefghijklmnopqrstuvwxyz0123456789";
    let per_char = text_width(sample, size, mono, 400) / sample.len() as f32;
    ((width / per_char.max(1.0)) as usize).max(4)
}

/// `wrap` by pixel width: greedy on words, measured in the face that
/// paints them. At most `limit` lines.
pub fn wrap_px(s: &str, width: f32, size: f32, mono: bool, limit: usize) -> Vec<String> {
    let max_chars = chars_in(width, size, mono);
    let mut lines: Vec<String> = Vec::new();
    for line in wrap(s, max_chars, usize::MAX) {
        if lines.len() > limit {
            break;
        }
        // `wrap`'s char budget is an average; re-split a line that still
        // measures too wide at its last space.
        let mut rest = line;
        while text_width(&rest, size, mono, 400) > width {
            let Some(cut) = rest.rfind(' ') else { break };
            let tail = rest.split_off(cut);
            lines.push(rest);
            rest = tail.trim_start().to_string();
        }
        lines.push(rest);
    }
    if lines.len() > limit {
        lines.truncate(limit);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

// Wrapped paragraph at (x, *y); advances *y.
#[allow(clippy::too_many_arguments)]
pub(super) fn paragraph(
    commands: &mut Vec<DisplayCommand>,
    y: &mut f32,
    s: &str,
    x: f32,
    width: f32,
    size: f32,
    color: Color,
    limit: usize,
) {
    for line in wrap_px(s, width, size, false, limit) {
        commands.push(text(line, x, *y, size, color, false));
        *y += line_height(size);
    }
}

/// An action as its card shows it: `POST https://…` or the address alone.
/// A long one is cut in its path, never in its site: the end of the host says
/// whose site it is, and `https://bank.test.….evil.test/` cut at the end reads
/// as the bank's. A host too long to show loses its front instead.
pub(super) fn action_lines(action: &str, width: f32) -> Vec<String> {
    const LINES: usize = 3;
    let shown = action.strip_prefix("Navigation to ").unwrap_or(action);
    let per_line = chars_in(width, BODY, true);
    let whole = wrap_px(shown, width, BODY, true, LINES + 1);
    let Some(host) = shown.find("://").map(|at| at + "://".len()) else {
        return wrap_px(shown, width, BODY, true, LINES);
    };
    if whole.len() <= LINES {
        return whole;
    }
    let (scheme, rest) = shown.split_at(host);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let over = host.chars().count().saturating_sub(2 * per_line);
    let site = match host.char_indices().nth(over) {
        Some((at, _)) if over > 0 => format!("{scheme}…{}", &host[at..]),
        _ => format!("{scheme}{host}"),
    };
    let mut lines = wrap_px(&site, width, BODY, true, usize::MAX);
    let left = LINES.saturating_sub(lines.len()).max(1);
    lines.extend(wrap_px(path, width, BODY, true, left));
    lines
}

// A panel-grey box of monospace lines (the held call).
fn mono_box(commands: &mut Vec<DisplayCommand>, y: &mut f32, s: &str, x: f32, width: f32) {
    lines_box(
        commands,
        y,
        wrap_px(s, width - 24.0, BODY, true, 3),
        x,
        width,
    );
}

// The same for what a question or a refusal is about.
fn action_box(commands: &mut Vec<DisplayCommand>, y: &mut f32, action: &str, x: f32, width: f32) {
    lines_box(commands, y, action_lines(action, width - 24.0), x, width);
}

fn lines_box(
    commands: &mut Vec<DisplayCommand>,
    y: &mut f32,
    lines: Vec<String>,
    x: f32,
    width: f32,
) {
    let height = 16.0 + lines.len() as f32 * line_height(BODY);
    commands.push(rounded(
        p::panel(),
        Rect {
            x,
            y: *y,
            width,
            height,
        },
        8.0,
    ));
    let mut ly = *y + 8.0;
    for line in lines {
        commands.push(text_cmd(line, x + 12.0, ly, BODY, p::ink(), 400, true));
        ly += line_height(BODY);
    }
    *y += height;
}

// A card: white with a border, radius 14. `border_width` 2 for the cards
// that need the person (board 3), 1 otherwise.
fn card_frame(rect: Rect, border: Color, border_width: f32) -> Vec<DisplayCommand> {
    vec![
        rounded(border, rect, 14.0),
        rounded(
            p::page(),
            Rect {
                x: rect.x + border_width,
                y: rect.y + border_width,
                width: rect.width - 2.0 * border_width,
                height: rect.height - 2.0 * border_width,
            },
            14.0 - border_width,
        ),
    ]
}

// Lays a card's content out at `top` with `body`, then puts the frame
// behind it once its height is known. Returns the card's bottom.
pub(super) fn framed_card(
    commands: &mut Vec<DisplayCommand>,
    x: f32,
    width: f32,
    top: f32,
    border: Color,
    border_width: f32,
    body: impl FnOnce(&mut Vec<DisplayCommand>, f32, f32, f32) -> f32,
) -> f32 {
    let mut inner = Vec::new();
    let bottom = body(
        &mut inner,
        x + CARD_PAD,
        width - 2.0 * CARD_PAD,
        top + CARD_PAD,
    ) + CARD_PAD;
    commands.extend(card_frame(
        Rect {
            x,
            y: top,
            width,
            height: bottom - top,
        },
        border,
        border_width,
    ));
    commands.extend(inner);
    bottom
}

pub(super) fn minutes(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

// The card asking the person something (board 3 approval, board 4
// password handoff). Returns its bottom.
#[allow(clippy::too_many_arguments)]
fn question_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    // What, and whether a page asks it by itself (`PanelInfo::alone`).
    (waiting, alone): (&Waiting, bool),
    // Its buttons take presses already (`Worker::paint_card`).
    ready: bool,
    waited: Duration,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::person(),
        2.0,
        |c, left, inner, mut y| {
            let look_now = |look| if ready { look } else { Look::Disabled };
            let (lock, title) = match waiting {
                Waiting::Approval { action, .. } if action.starts_with("POST") => {
                    (false, "Submit this form?")
                }
                Waiting::Approval { action, .. } if action.starts_with("Navigation to") => {
                    (false, "Go to another site?")
                }
                // (A taken-over step is drawn by `turn_card`.)
                Waiting::Approval { .. } | Waiting::TakenOver { .. } => {
                    (false, "Allow this action?")
                }
                Waiting::Handoff { .. } => (true, "Type the password yourself"),
            };
            c.extend(card_badge(left, y, lock));
            c.push(text(
                title,
                left + 42.0,
                centered_text_y(y, 32.0, 16.0),
                16.0,
                p::ink(),
                true,
            ));
            y += 32.0 + 12.0;
            match waiting {
                Waiting::Approval { action, follow_up } => {
                    action_box(c, &mut y, action, left, inner);
                    y += 10.0;
                    let note = if alone {
                        "The page asks this by itself, not the agent. The agent waits until you answer."
                    } else if *follow_up {
                        // (The first one did go out.)
                        "You approved the last one. The page now asks for this one too."
                    } else if action.starts_with("POST") {
                        "Nothing has been sent yet."
                    } else {
                        "The page hasn't changed yet."
                    };
                    paragraph(c, &mut y, note, left, inner, BODY, p::muted(), 2);
                    y += 6.0;
                    let half = (inner - 8.0) / 2.0;
                    let row = [
                        ("Approve", Answer::Approve, Look::Filled(p::done()), left),
                        ("Deny", Answer::Deny, Look::Danger, left + half + 8.0),
                    ];
                    for (label, answer, look, bx) in row {
                        let rect = Rect {
                            x: bx,
                            y,
                            width: half,
                            height: BUTTON_HEIGHT,
                        };
                        c.extend(button(rect, label, look_now(look)));
                        buttons.push(Button {
                            rect,
                            action: PanelAction::Answer(answer),
                        });
                    }
                    if alone {
                        return y + BUTTON_HEIGHT;
                    }
                    y += BUTTON_HEIGHT + 8.0;
                    let rect = Rect {
                        x: left,
                        y,
                        width: inner,
                        height: 40.0,
                    };
                    c.extend(button(rect, "I'll do it myself", look_now(Look::Plain)));
                    buttons.push(Button {
                        rect,
                        action: PanelAction::Answer(Answer::TakeOver),
                    });
                    y += 40.0 + 10.0;
                    c.push(text(
                        format!(
                            "Waiting {} · the agent checks back every 45 s",
                            minutes(waited)
                        ),
                        left,
                        y,
                        SMALL,
                        p::muted(),
                        false,
                    ));
                    y + line_height(SMALL) - 4.0
                }
                Waiting::Handoff { id } => {
                    paragraph(
                        c,
                        &mut y,
                        &format!(
                            "Field {id} is outlined on the page. Click it, type, then press Done. \
                         The agent never sees what you type — only how many characters."
                        ),
                        left,
                        inner,
                        BODY,
                        p::muted(),
                        4,
                    );
                    y += 6.0;
                    let half = (inner - 8.0) / 2.0;
                    let row = [
                        ("Done", Answer::HandoffDone, Look::Filled(p::done()), left),
                        (
                            "Cancel",
                            Answer::HandoffCancel,
                            Look::Plain,
                            left + half + 8.0,
                        ),
                    ];
                    for (label, answer, look, bx) in row {
                        let rect = Rect {
                            x: bx,
                            y,
                            width: half,
                            height: BUTTON_HEIGHT,
                        };
                        c.extend(button(rect, label, look_now(look)));
                        buttons.push(Button {
                            rect,
                            action: PanelAction::Answer(answer),
                        });
                    }
                    y + BUTTON_HEIGHT
                }
                Waiting::TakenOver { .. } => y,
            }
        },
    )
}

// "Your turn" (board 9): the person took the step over. The agent's call
// waits until they hand back (or say they won't do it).
fn turn_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    (action, ready): (&str, bool),
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::person(),
        2.0,
        |c, left, inner, mut y| {
            let look_now = |look| if ready { look } else { Look::Disabled };
            c.push(text("Your turn", left, y, 16.0, p::ink(), true));
            y += line_height(16.0) + 6.0;
            action_box(c, &mut y, action, left, inner);
            y += 10.0;
            paragraph(
                c,
                &mut y,
                "Do this step in the page yourself. The agent's call waits; when you hand back, \
             it gets the page as it is then, with what you changed.",
                left,
                inner,
                BODY,
                p::muted(),
                4,
            );
            y += 6.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: BUTTON_HEIGHT,
            };
            c.extend(button(
                rect,
                "I'm done — hand back to the agent",
                look_now(Look::Filled(p::ink())),
            ));
            buttons.push(Button {
                rect,
                action: PanelAction::Answer(Answer::HandBack),
            });
            y += BUTTON_HEIGHT + 8.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: 36.0,
            };
            c.extend(button(rect, "I won't do it", look_now(Look::Plain)));
            buttons.push(Button {
                rect,
                action: PanelAction::Answer(Answer::WontDo),
            });
            y += 36.0 + 10.0;
            c.push(text(
                "The agent checks back every 45 s",
                left,
                y,
                SMALL,
                p::muted(),
                false,
            ));
            y + line_height(SMALL) - 4.0
        },
    )
}

// The receipt a refusal leaves (board 9): what was refused, that nothing
// happened, and "Forget this refusal".
fn refusal_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    refusal: &Refusal,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::line(),
        1.0,
        |c, left, inner, mut y| {
            c.extend(cross_icon(left, y + 1.0, p::stop()));
            c.push(text("Refused", left + 22.0, y, 14.0, p::ink(), true));
            y += line_height(14.0) + 4.0;
            let action = refusal.action.as_str();
            action_box(c, &mut y, action, left, inner);
            y += 8.0;
            let what = if refusal.taken_over {
                "You took this over and didn't do it."
            } else if action.starts_with("Navigation to") {
                "The page didn't change."
            } else {
                "Nothing was sent."
            };
            paragraph(
                c,
                &mut y,
                &format!(
                    "{what} The agent was told approval_denied and won't ask for this again this session."
                ),
                left,
                inner,
                BODY,
                p::muted(),
                6,
            );
            y += 6.0;
            let rect = Rect {
                x: left,
                y,
                width: text_width("Forget this refusal", BODY, false, 400) + 24.0,
                height: 36.0,
            };
            c.extend(button(rect, "Forget this refusal", Look::Plain));
            buttons.push(Button {
                rect,
                action: PanelAction::Control(Control::ForgetRefusal),
            });
            y + rect.height
        },
    )
}

// The card while the agent is paused (board 7): the person has the page,
// the one call waiting for them, and Resume.
fn paused_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    held: Option<&str>,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::person_border(),
        1.0,
        |c, left, inner, mut y| {
            c.extend(pause_icon(left, y + 3.0, 12.0, p::person()));
            c.push(text(
                "Agent paused · you have the wheel",
                left + 20.0,
                y,
                14.0,
                p::ink(),
                true,
            ));
            y += line_height(14.0) + 4.0;
            paragraph(
                c,
                &mut y,
                "The agent's calls wait until you resume — nothing it asks for happens meanwhile. \
             The page is yours.",
                left,
                inner,
                SMALL,
                p::muted(),
                3,
            );
            y += 6.0;
            match held {
                Some(call) => {
                    c.push(text(
                        "1 call is waiting for you to resume",
                        left,
                        y,
                        BODY,
                        p::ink(),
                        true,
                    ));
                    y += line_height(BODY) + 2.0;
                    mono_box(c, &mut y, call, left, inner);
                    y += 6.0;
                    paragraph(
                        c,
                        &mut y,
                        "On resume it runs against the page as it is then — ids are re-checked first.",
                        left,
                        inner,
                        SMALL,
                        p::muted(),
                        3,
                    );
                }
                None => {
                    c.push(text(
                        "No call is waiting.",
                        left,
                        y,
                        BODY,
                        p::muted(),
                        false,
                    ));
                    y += line_height(BODY);
                }
            }
            y += 8.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: BUTTON_HEIGHT,
            };
            c.extend(button(rect, "Resume agent", Look::Filled(p::ink())));
            buttons.push(Button {
                rect,
                action: PanelAction::Control(Control::Resume),
            });
            y + BUTTON_HEIGHT
        },
    )
}

// The card while the person is in a tab of their own (docs/tabs.md "사람이
// 다른 탭에 있을 때"): the agent has nothing of it and waits, and the way back.
fn away_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    info: &PanelInfo<'_>,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    let asks = info.waiting.is_some();
    let held = info.away.as_ref().and_then(Option::as_deref);
    let border = if asks { p::person_border() } else { p::line() };
    framed_card(
        commands,
        x,
        width,
        top,
        border,
        1.0,
        |c, left, inner, mut y| {
            c.push(text("This tab is yours", left, y, 14.0, p::ink(), true));
            y += line_height(14.0) + 4.0;
            let about = match info.no_tab {
                false => {
                    "The agent can't see it, or that it is open. It works in its own \
                     tab, and waits while you are here."
                }
                true => {
                    "The agent can't see it, or that it is open. It has no tab: you \
                     closed them. If it asks for a new one, that waits for you."
                }
            };
            paragraph(c, &mut y, about, left, inner, SMALL, p::muted(), 3);
            y += 6.0;
            let state = match (asks, held) {
                (true, _) => "It needs an answer from you",
                (false, Some(_)) => "1 call is waiting for you to come back",
                (false, None) => "No call is waiting.",
            };
            let strong = asks || held.is_some();
            let color = if strong { p::ink() } else { p::muted() };
            c.push(text(state, left, y, BODY, color, strong));
            y += line_height(BODY) + 2.0;
            if let Some(call) = held.filter(|_| !asks) {
                mono_box(c, &mut y, call, left, inner);
            }
            if info.no_tab {
                return y;
            }
            y += 8.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: BUTTON_HEIGHT,
            };
            let look = match strong {
                true => Look::Filled(p::ink()),
                false => Look::Plain,
            };
            c.extend(button(rect, "Go to the agent's tab", look));
            buttons.push(Button {
                rect,
                action: PanelAction::Window(WindowAction::ShowAgentTab),
            });
            y + BUTTON_HEIGHT
        },
    )
}

// The card while the question is about another of the agent's tabs than the one
// the person looks at.
fn elsewhere_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    let border = p::person_border();
    framed_card(
        commands,
        x,
        width,
        top,
        border,
        1.0,
        |c, left, inner, mut y| {
            c.push(text(
                "The agent needs an answer from you",
                left,
                y,
                14.0,
                p::ink(),
                true,
            ));
            y += line_height(14.0) + 4.0;
            let about = "It is about the page in another of its tabs.";
            paragraph(c, &mut y, about, left, inner, SMALL, p::muted(), 2);
            y += 8.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: BUTTON_HEIGHT,
            };
            c.extend(button(rect, "Go to that tab", Look::Filled(p::ink())));
            buttons.push(Button {
                rect,
                action: PanelAction::Window(WindowAction::ShowAgentTab),
            });
            y + BUTTON_HEIGHT
        },
    )
}

// Board 7: the session log being written, with Stop.
fn recording_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    card: &RecordingCard,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::line(),
        1.0,
        |c, left, inner, mut y| {
            c.extend(ring_icon(left, y + 4.0, 8.0, 8.0, p::stop(), None));
            c.push(text(
                "Recording this session",
                left + 16.0,
                y,
                14.0,
                p::ink(),
                true,
            ));
            y += line_height(14.0) + 4.0;
            let steps = match card.steps {
                1 => "1 step".to_string(),
                n => format!("{n} steps"),
            };
            let line = format!("{} · {steps}", card.file);
            // A path has no spaces to wrap at: keep its end (the file name).
            let per_char = text_width("0000000000", SMALL, true, 400) / 10.0;
            let max_chars = (inner / per_char.max(1.0)) as usize;
            c.push(text_cmd(
                clip_start(&line, max_chars),
                left,
                y,
                SMALL,
                p::muted(),
                400,
                true,
            ));
            y += line_height(SMALL) + 4.0;
            let note = if card.created {
                "Only the agent's steps are recorded, not your typing. Password fields are always redacted."
            } else {
                "The file is created at the agent's next call. Only the agent's steps are recorded, not your typing; password fields are always redacted."
            };
            paragraph(c, &mut y, note, left, inner, SMALL, p::muted(), 4);
            y += 6.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: 36.0,
            };
            c.extend(button(rect, "Stop recording", Look::Plain));
            buttons.push(Button {
                rect,
                action: PanelAction::Control(Control::StopRecording),
            });
            y + rect.height
        },
    )
}

// Keep the end of `s` (`…/mb-runs/run-1-2.jsonl · 3 steps`).
pub(super) fn clip_start(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out = String::from("…");
    out.extend(s.chars().skip(count - keep));
    out
}

// `--http` (board 4): where an agent attaches and the copy button.
fn attach_card(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    attach: &Attach,
    copied: bool,
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::line(),
        1.0,
        |c, left, inner, mut y| {
            c.push(text(
                "Let an agent drive this window",
                left,
                y,
                TITLE,
                p::ink(),
                true,
            ));
            y += line_height(TITLE) + 4.0;
            for (label, value) in [
                ("Endpoint", attach.url.clone()),
                ("Token", crate::http::masked(&attach.token)),
            ] {
                c.push(text(label, left, y, SMALL, p::muted(), false));
                y += line_height(SMALL);
                c.push(text_cmd(value, left, y, BODY, p::ink(), 400, true));
                y += line_height(BODY) + 4.0;
            }
            y += 4.0;
            let rect = Rect {
                x: left,
                y,
                width: inner,
                height: BUTTON_HEIGHT,
            };
            let label = if copied {
                "Copied — paste it in a terminal"
            } else {
                "Copy setup command"
            };
            c.extend(button(rect, label, Look::Filled(p::agent())));
            buttons.push(Button {
                rect,
                action: PanelAction::CopySetup,
            });
            y += BUTTON_HEIGHT + 10.0;
            paragraph(
                c,
                &mut y,
                "Paste it in a terminal. The token stays on your clipboard, never on screen in full. \
             Only this machine can connect.",
                left,
                inner,
                SMALL,
                p::muted(),
                4,
            );
            y - 4.0
        },
    )
}

// The agent's `wait_for` (board 4): what it waits for, a progress bar.
fn wait_card(
    commands: &mut Vec<DisplayCommand>,
    (what, left_time, total): &(String, Duration, Duration),
    x: f32,
    width: f32,
    top: f32,
) -> f32 {
    framed_card(
        commands,
        x,
        width,
        top,
        p::agent_border(),
        1.0,
        |c, left, inner, mut y| {
            c.push(text(
                clip(&format!("Waiting for {what}"), 40),
                left,
                y,
                14.0,
                p::ink(),
                true,
            ));
            y += line_height(14.0) + 4.0;
            let track = Rect {
                x: left,
                y,
                width: inner,
                height: 6.0,
            };
            c.push(rounded(p::line(), track, 3.0));
            let done = progress(*left_time, *total);
            if done > 0.0 {
                c.push(rounded(
                    p::agent(),
                    Rect {
                        width: (inner * done).max(6.0),
                        ..track
                    },
                    3.0,
                ));
            }
            y += 6.0 + 10.0;
            c.push(text(
                format!(
                    "{} s left · you can keep using the page",
                    left_time.as_secs()
                ),
                left,
                y,
                BODY,
                p::muted(),
                false,
            ));
            y + line_height(BODY) - 4.0
        },
    )
}

/// Share of a wait that has elapsed, 0..=1.
pub fn progress(left: Duration, total: Duration) -> f32 {
    if total.is_zero() {
        return 1.0;
    }
    (1.0 - left.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
}

// Chips under the header: what the agent may do, which sites (board 3).
fn policy_chips(info: &PanelInfo<'_>) -> Vec<String> {
    let mut chips: Vec<String> = match info.approve {
        ApproveMode::Ask => vec![
            "Asks before POST".into(),
            "Asks before other origins".into(),
        ],
        ApproveMode::Deny => vec!["Refuses POST".into(), "Refuses other origins".into()],
        ApproveMode::Auto => vec!["Allows POST and other origins".into()],
    };
    chips.push(match info.allow_origins {
        [] => "Sites: any".into(),
        [one] => format!("Sites: {one}"),
        many => format!("Sites: {} origins", many.len()),
    });
    chips
}

// A row of the action timeline: icon, label, outcome.
fn timeline_row(
    commands: &mut Vec<DisplayCommand>,
    x: f32,
    y: f32,
    width: f32,
    icon: Vec<DisplayCommand>,
    label: &str,
    bold: bool,
) {
    commands.extend(icon);
    let max = (width - 22.0) / 6.8;
    commands.push(text(
        clip(label, max as usize),
        x + 22.0,
        y + 1.0,
        BODY,
        p::ink(),
        bold,
    ));
}

/// The agent panel occupying `[x, x + width) × [0, height)`, plus the
/// buttons of any card in it.
pub fn panel(
    info: &PanelInfo<'_>,
    x: f32,
    width: f32,
    height: f32,
) -> (Vec<DisplayCommand>, Vec<Button>) {
    let mut commands = vec![
        DisplayCommand::SolidRect(
            p::panel(),
            Rect {
                x,
                y: 0.0,
                width,
                height,
            },
        ),
        DisplayCommand::SolidRect(
            p::line(),
            Rect {
                x,
                y: 0.0,
                width: 1.0,
                height,
            },
        ),
    ];
    let left = x + PANEL_PAD;
    let inner = width - 2.0 * PANEL_PAD;
    let mut buttons = Vec::new();
    let mut y = PANEL_PAD;

    // Header: who is driving, and how they are attached.
    let (title, sub) = if info.no_agent_yet() {
        ("No agent attached", "")
    } else if info.paused.is_some() {
        ("Agent · paused", "")
    } else if info.attach.is_some() {
        ("Agent", "attached over HTTP")
    } else {
        ("Agent", "attached over stdio")
    };
    let dot = if info.no_agent_yet() {
        ring_icon(left, y + 4.0, 8.0, 8.0, p::faint(), Some(p::panel()))
    } else if info.paused.is_some() {
        ring_icon(left, y + 4.0, 8.0, 8.0, p::person(), None)
    } else {
        ring_icon(left, y + 4.0, 8.0, 8.0, p::agent(), None)
    };
    commands.extend(dot);
    commands.push(text(title, left + 16.0, y - 1.0, TITLE, p::ink(), true));
    if !sub.is_empty() {
        let title_width = text_width(title, TITLE, false, 700);
        commands.push(text(
            sub,
            left + 16.0 + title_width + 8.0,
            y + 2.0,
            SMALL,
            p::muted(),
            false,
        ));
    }
    y += line_height(TITLE) + 6.0;

    // Policy chips, wrapping.
    let mut cx = left;
    for chip in policy_chips(info) {
        let chip_width = text_width(&chip, SMALL, false, 400) + 18.0;
        if cx > left && cx + chip_width > left + inner {
            cx = left;
            y += 28.0;
        }
        let rect = Rect {
            x: cx,
            y,
            width: chip_width.min(inner),
            height: 22.0,
        };
        commands.extend(framed_rect(rect, 11.0, p::line(), p::page()));
        commands.push(text(
            chip,
            rect.x + 9.0,
            centered_text_y(rect.y, rect.height, SMALL),
            SMALL,
            p::ink(),
            false,
        ));
        cx += chip_width + 6.0;
    }
    y += 22.0 + 8.0;
    paragraph(
        &mut commands,
        &mut y,
        "You can use this window too — only the agent's actions are gated. Change the rules in the menu at the top right.",
        left,
        inner,
        SMALL,
        p::muted(),
        3,
    );
    y += 10.0;

    y = panel_cards(&mut commands, &mut buttons, info, left, inner, y);

    let rows = ((height - (y + line_height(BODY) + 4.0) - PANEL_PAD) / ROW).max(0.0) as usize;
    panel_timeline(&mut commands, info, left, inner, y, rows);
    (commands, buttons)
}

// "Agent actions": the newest `rows` entries of the timeline (the
// running wait_for last). Returns the y below it.
pub(super) fn panel_timeline(
    commands: &mut Vec<DisplayCommand>,
    info: &PanelInfo<'_>,
    left: f32,
    inner: f32,
    mut y: f32,
    rows: usize,
) -> f32 {
    commands.push(text("Agent actions", left, y, BODY, p::muted(), true));
    y += line_height(BODY) + 4.0;
    // Newest at the bottom, as many as fit; the running wait_for last.
    let running = info.page_wait.is_some() as usize;
    if info.timeline.is_empty() && running == 0 {
        commands.push(text(
            "(waiting for the agent)",
            left,
            y,
            BODY,
            p::muted(),
            false,
        ));
    }
    let start = info
        .timeline
        .len()
        .saturating_sub(rows.saturating_sub(running));
    for entry in &info.timeline[start..] {
        let (icon, label) = match &entry.error {
            None => (check_icon(left, y + 2.0, p::done()), entry.label.clone()),
            Some(code) => (
                cross_icon(left, y + 2.0, p::stop()),
                format!("{} · {code}", entry.label),
            ),
        };
        timeline_row(commands, left, y, inner, icon, &label, false);
        y += ROW;
    }
    if running == 1 {
        let icon = ring_icon(left, y + 2.0, 14.0, 10.0, p::agent(), Some(p::panel()));
        timeline_row(
            commands,
            left,
            y,
            inner,
            icon,
            "wait_for · in progress",
            true,
        );
    }
    y
}

// The cards, in their order (docs/concept.md "패널·카드"): paused, the
// person's own tab, the
// question (approval / password / your turn), the refusal receipt,
// wait_for, recording, HTTP attach. Shared by the side panel and the
// narrow window's sheet. Returns the y below the last card.
pub(super) fn panel_cards(
    commands: &mut Vec<DisplayCommand>,
    buttons: &mut Vec<Button>,
    info: &PanelInfo<'_>,
    left: f32,
    inner: f32,
    mut y: f32,
) -> f32 {
    if let Some(held) = &info.paused {
        y = paused_card(commands, buttons, held.as_deref(), left, inner, y) + 14.0;
    }
    if info.away.is_some() {
        y = away_card(commands, buttons, info, left, inner, y) + 14.0;
    }
    // (A question is answered over the page it is about.)
    match info.waiting.filter(|_| info.away.is_none()) {
        Some(_) if info.elsewhere => {
            y = elsewhere_card(commands, buttons, left, inner, y) + 14.0;
        }
        Some(Waiting::TakenOver { action, .. }) => {
            let turn = (action.as_str(), info.card_ready);
            y = turn_card(commands, buttons, turn, left, inner, y) + 14.0;
        }
        Some(waiting) => {
            y = question_card(
                commands,
                buttons,
                (waiting, info.alone),
                info.card_ready,
                info.waited,
                left,
                inner,
                y,
            ) + 14.0;
        }
        None => {}
    }
    if let Some(refusal) = info.refusal {
        y = refusal_card(commands, buttons, refusal, left, inner, y) + 14.0;
    }
    if let Some(wait) = &info.page_wait {
        y = wait_card(commands, wait, left, inner, y) + 14.0;
    }
    if let Some(recording) = &info.recording {
        y = recording_card(commands, buttons, recording, left, inner, y) + 14.0;
    }
    if let Some(attach) = info.attach {
        y = attach_card(commands, buttons, attach, info.copied, left, inner, y) + 14.0;
    }
    y
}
