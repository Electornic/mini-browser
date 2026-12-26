use super::*;

// ------------------------------------------------------------ the pill ---

/// The chrome pill of an agent window (boards 2, 6, 7), painted into the
/// accessory slot `chrome::accessory_rect` reserves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pill {
    /// An agent is driving: "Agent attached · ask".
    Attached(ApproveMode),
    /// `--http` and no agent has called yet.
    NoAgent,
    /// The person paused the agent.
    Paused,
    /// A tab of the person's: the agent has nothing of it.
    Yours,
    /// `mb-mcp replay --window`: the page only replays.
    Replaying,
    /// The session log is being written (board 7): "REC 02:41", seconds
    /// since recording started.
    Recording(u64),
}

impl Pill {
    pub(super) fn label(self) -> String {
        match self {
            Pill::Attached(mode) => format!("Agent attached · {}", mode_word(mode)),
            Pill::NoAgent => "No agent".into(),
            Pill::Paused => "Agent paused".into(),
            Pill::Yours => "Your tab".into(),
            Pill::Replaying => "Read-only · replaying".into(),
            Pill::Recording(secs) => format!("REC {}", clock(Duration::from_secs(secs))),
        }
    }

    fn bold(self) -> bool {
        !matches!(self, Pill::NoAgent | Pill::Yours | Pill::Replaying)
    }

    /// Width to reserve in the chrome for this pill.
    pub fn width(self) -> f32 {
        let icon = if self == Pill::Replaying { 0.0 } else { 16.0 };
        let weight = if self.bold() { 700 } else { 400 };
        12.0 + icon + text_width(&self.label(), BODY, false, weight) + 14.0
    }

    /// The pill at its slot right of the address field.
    pub fn commands(self, page_width: f32) -> Vec<DisplayCommand> {
        self.commands_at(accessory_rect(page_width, self.width()))
    }

    fn commands_at(self, rect: Rect) -> Vec<DisplayCommand> {
        let (border, fill, ink) = match self {
            Pill::Attached(_) => (p::agent_border(), p::agent_tint(), p::agent_ink()),
            Pill::NoAgent | Pill::Yours => (p::line(), p::page(), p::muted()),
            Pill::Paused => (p::person_border(), p::person_tint(), p::ink()),
            Pill::Replaying => (p::line(), p::panel(), p::muted()),
            Pill::Recording(_) => (p::stop_border(), p::stop_tint(), p::stop_ink()),
        };
        let mut commands = framed_rect(rect, rect.height / 2.0, border, fill).to_vec();
        let icon_x = rect.x + 12.0;
        let mid = rect.y + rect.height / 2.0;
        match self {
            Pill::Attached(_) => {
                commands.extend(ring_icon(icon_x, mid - 4.0, 8.0, 8.0, p::agent(), None))
            }
            Pill::NoAgent | Pill::Yours => commands.extend(ring_icon(
                icon_x,
                mid - 4.0,
                8.0,
                8.0,
                p::faint(),
                Some(p::page()),
            )),
            Pill::Paused => commands.extend(pause_icon(icon_x - 1.0, mid - 5.0, 10.0, p::person())),
            Pill::Recording(_) => {
                commands.extend(ring_icon(icon_x, mid - 4.0, 8.0, 8.0, p::stop(), None))
            }
            Pill::Replaying => {}
        }
        let label_x = if self == Pill::Replaying {
            rect.x + 12.0
        } else {
            icon_x + 16.0
        };
        commands.push(text(
            self.label(),
            label_x,
            centered_text_y(rect.y, rect.height, BODY),
            BODY,
            ink,
            self.bold(),
        ));
        commands
    }
}

pub(super) const PILL_GAP: f32 = 8.0;

/// Width to reserve for several pills side by side (agent + REC).
pub fn pills_width(pills: &[Pill]) -> f32 {
    let widths: f32 = pills.iter().map(|pill| pill.width()).sum();
    widths + PILL_GAP * pills.len().saturating_sub(1) as f32
}

/// Several pills in the accessory slot, left to right.
pub fn pills(pills: &[Pill], page_width: f32) -> Vec<DisplayCommand> {
    let slot = accessory_rect(page_width, pills_width(pills));
    let mut x = slot.x;
    let mut commands = Vec::new();
    for pill in pills {
        let width = pill.width();
        commands.extend(pill.commands_at(Rect { x, width, ..slot }));
        x += width + PILL_GAP;
    }
    commands
}

/// `02:41` — minutes can pass 99.
pub(super) fn clock(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub(super) fn mode_word(mode: ApproveMode) -> &'static str {
    match mode {
        ApproveMode::Ask => "ask",
        ApproveMode::Deny => "refuse",
        ApproveMode::Auto => "allow",
    }
}
