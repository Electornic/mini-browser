use super::*;

// ------------------------------------------------------ the replay panel ---

/// The replay panel (`mb-mcp replay --window`, board 5) at `[x, x + width)`.
pub fn replay_panel(
    info: &ReplayPanelInfo,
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
    let inner = width - PANEL_PAD * 2.0;
    let mut y = PANEL_PAD;

    commands.push(text(
        clip(&format!("Replay · {}", info.file), (inner / 7.5) as usize),
        left,
        y,
        TITLE,
        p::ink(),
        true,
    ));
    y += line_height(TITLE);
    let stopped = info
        .steps
        .iter()
        .any(|(mark, _)| matches!(mark, StepMark::Differs | StepMark::NeedsPerson));
    let progress_line = if stopped {
        format!(
            "Stopped at step {} of {} · {} matched",
            info.position, info.total, info.matched
        )
    } else {
        format!(
            "step {} of {} · {} matched",
            info.position, info.total, info.matched
        )
    };
    commands.push(text(progress_line, left, y, BODY, p::muted(), false));
    y += line_height(BODY) + 8.0;

    // One segment per step, colored by outcome.
    commands.extend(progress_segments(&info.steps, left, y, inner));
    y += 8.0 + 12.0;

    // Back / Next / Run all / Restart
    let can_step = info.next.is_some();
    let controls = [
        ("Back", ReplayControl::Back, Look::Plain),
        // Nothing to step when the replay is over or stopped.
        (
            "Next",
            ReplayControl::Next,
            if can_step {
                Look::Filled(p::ink())
            } else {
                Look::Disabled
            },
        ),
        (
            "Run all",
            ReplayControl::RunAll,
            if can_step {
                Look::Plain
            } else {
                Look::Disabled
            },
        ),
        ("Restart", ReplayControl::Restart, Look::Plain),
    ];
    let gap = 6.0;
    let button_width = (inner - gap * 3.0) / 4.0;
    let mut buttons = Vec::new();
    for (i, (label, control, look)) in controls.into_iter().enumerate() {
        let rect = Rect {
            x: left + i as f32 * (button_width + gap),
            y,
            width: button_width,
            height: 40.0,
        };
        commands.extend(button(rect, label, look));
        buttons.push(Button {
            rect,
            action: PanelAction::Replay(control),
        });
    }
    y += 40.0 + 16.0;

    // The result card is drawn last but needs its room reserved.
    let result_lines = info
        .last
        .as_ref()
        .map_or(0, |(_, lines)| lines.len().min(12) + 3);
    let next_lines = usize::from(info.next.as_ref().is_some_and(|(_, outlined)| *outlined));
    let reserved = (result_lines + next_lines) as f32 * line_height(BODY) + 2.0 * CARD_PAD;
    let rows = (((height - y - PANEL_PAD - reserved) / ROW).max(3.0)) as usize;

    // A window of rows around the next step.
    let focus = info.position.min(info.steps.len().saturating_sub(1));
    let start = focus
        .saturating_sub(rows / 2)
        .min(info.steps.len().saturating_sub(rows));
    for (mark, label) in info.steps.iter().skip(start).take(rows) {
        let (icon, ink, bold) = match mark {
            StepMark::Matched => (check_icon(left, y + 3.0, p::done()), p::ink(), false),
            StepMark::Differs => (cross_icon(left, y + 3.0, p::stop()), p::ink(), true),
            StepMark::NeedsPerson => (
                ring_icon(left, y + 3.0, 14.0, 10.0, p::person(), None),
                p::ink(),
                true,
            ),
            StepMark::Next => (
                ring_icon(left, y + 3.0, 14.0, 10.0, p::agent(), Some(p::panel())),
                p::ink(),
                true,
            ),
            StepMark::Pending => (Vec::new(), p::faint(), false),
        };
        // The step that stopped the replay is tinted.
        let tint = match mark {
            StepMark::Differs => Some(p::stop_tint()),
            StepMark::NeedsPerson => Some(p::person_tint()),
            _ => None,
        };
        if let Some(tint) = tint {
            commands.push(rounded(
                tint,
                Rect {
                    x: left - 6.0,
                    y: y - 1.0,
                    width: inner + 12.0,
                    height: ROW,
                },
                6.0,
            ));
        }
        if *mark == StepMark::Pending {
            commands.push(text("·", left + 5.0, y + 1.0, BODY, p::faint(), false));
        }
        commands.extend(icon);
        commands.push(text(
            clip(label, ((inner - 22.0) / 6.8) as usize),
            left + 22.0,
            y + 2.0,
            BODY,
            ink,
            bold,
        ));
        y += ROW;
    }
    y += 8.0;

    if let Some((_, true)) = &info.next {
        commands.push(text(
            "The next step's target is outlined on the page.",
            left,
            y,
            SMALL,
            p::muted(),
            false,
        ));
        y += line_height(BODY);
    }
    if let Some((label, lines)) = &info.last {
        y += 4.0;
        framed_card(
            &mut commands,
            left,
            inner,
            y,
            p::line(),
            1.0,
            |c, cl, cw, mut cy| {
                c.push(text(capitalize(label), cl, cy, 14.0, p::ink(), true));
                cy += line_height(14.0) + 4.0;
                let extra = lines.len().saturating_sub(12);
                for result in lines.iter().take(12) {
                    let trimmed = result.trim_start();
                    let diff = if trimmed.starts_with("- ") {
                        Some((p::stop_tint(), p::stop_ink()))
                    } else if trimmed.starts_with("+ ") {
                        Some((p::done_tint(), p::done_ink()))
                    } else {
                        None
                    };
                    match diff {
                        Some((tint, ink)) => {
                            c.push(rounded(
                                tint,
                                Rect {
                                    x: cl,
                                    y: cy - 1.0,
                                    width: cw,
                                    height: line_height(SMALL) + 4.0,
                                },
                                4.0,
                            ));
                            c.push(text_cmd(
                                clip(trimmed, (cw / 7.3) as usize),
                                cl + 6.0,
                                cy + 1.0,
                                SMALL,
                                ink,
                                400,
                                true,
                            ));
                            cy += line_height(SMALL) + 6.0;
                        }
                        None => {
                            let color = if trimmed == "matches the recording" {
                                p::done_ink()
                            } else {
                                p::muted()
                            };
                            c.push(text(result.clone(), cl, cy, BODY, color, false));
                            cy += line_height(BODY);
                        }
                    }
                }
                if extra > 0 {
                    c.push(text(
                        format!("… {extra} more"),
                        cl,
                        cy,
                        SMALL,
                        p::muted(),
                        false,
                    ));
                    cy += line_height(SMALL);
                }
                cy - 4.0
            },
        );
    }
    (commands, buttons)
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Board 5's progress strip: one rounded segment per step (green matched,
/// red differs, orange needs the person, grey not run). Long logs share
/// segments so they never get thinner than 3 px.
pub fn progress_segments(
    steps: &[(StepMark, String)],
    x: f32,
    y: f32,
    width: f32,
) -> Vec<DisplayCommand> {
    if steps.is_empty() {
        return Vec::new();
    }
    let gap = 4.0;
    let max_segments = ((width + gap) / (3.0 + gap)).floor().max(1.0) as usize;
    let segments = steps.len().min(max_segments);
    let segment_width = (width - gap * (segments - 1) as f32) / segments as f32;
    (0..segments)
        .map(|i| {
            // The steps this segment stands for; the "worst" mark wins.
            let from = i * steps.len() / segments;
            let to = ((i + 1) * steps.len() / segments).max(from + 1);
            let marks = &steps[from..to];
            let has = |m: StepMark| marks.iter().any(|(mark, _)| *mark == m);
            let color = if has(StepMark::Differs) {
                p::stop()
            } else if has(StepMark::NeedsPerson) {
                p::person()
            } else if marks.iter().all(|(mark, _)| *mark == StepMark::Matched) {
                p::done()
            } else {
                p::frame()
            };
            rounded(
                color,
                Rect {
                    x: x + i as f32 * (segment_width + gap),
                    y,
                    width: segment_width,
                    height: 8.0,
                },
                4.0,
            )
        })
        .collect()
}
