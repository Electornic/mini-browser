// What the observation window paints on top of the page (docs/concept.md
// G3, principle 1 "에이전트가 보는 것을 사람도 본다"):
//
//   * an id badge on every interactive element — the same `e21` the agent
//     sees in its observation;
//   * an outline around the element the agent's last click / type aimed at;
//   * the agent pill in the chrome, the side panel (policy, question cards,
//     the action timeline), the ⋮ menu and the replay panel.
//
// Styled after the design draft "Agent Browser" (docs/concept.md "디자인
// 적용"): colors come from `mb_page::palette` — blue = the agent,
// orange = needs the person, green = done, red = stop.
//
// Pure functions from data to display commands, so they're unit-tested
// without a window.

use std::time::Duration;

use mb_agent::{ApproveMode, ElementObservation};
use mb_page::chrome::{CHROME_HEIGHT, accessory_rect, framed_rect};
use mb_page::css::Color;
use mb_page::dom::NodeId;
use mb_page::layout::Rect;
use mb_page::palette::{self as p, centered_text_y, text_width};
use mb_page::render::{CornerRadii, DisplayCommand, TextCommand};

use crate::http::Attach;
use crate::worker::{Answer, Refusal, TimelineEntry, Waiting};

mod agent_view;
mod badges;
mod icons;
mod menu;
mod narrow;
mod panel;
mod pill;
mod replay;
mod sites;
pub use agent_view::*;
pub use badges::*;
use icons::*;
pub use menu::*;
pub use narrow::*;
pub use panel::*;
pub use pill::*;
pub use replay::*;
pub use sites::*;

/// Width of the agent panel on the right. Below `NARROW_BELOW` the panel
/// would squeeze the page (board 10): it folds into the agent bar in the
/// tab strip, and opens as a sheet from the bottom.
pub const PANEL_WIDTH: usize = 340;
pub const NARROW_BELOW: usize = 900;

const PANEL_PAD: f32 = 20.0;
const CARD_PAD: f32 = 16.0;
const TITLE: f32 = 15.0;
const BODY: f32 = 13.0;
const SMALL: f32 = 12.0;
const BUTTON_HEIGHT: f32 = 44.0;
const ROW: f32 = 24.0;

/// Split a window width into (page width, panel width). Panel width 0 =
/// the narrow layout (bar + sheet).
pub fn layout(window_width: usize) -> (usize, usize) {
    if window_width >= NARROW_BELOW {
        (window_width - PANEL_WIDTH, PANEL_WIDTH)
    } else {
        (window_width, 0)
    }
}

/// The window width that gives the page `viewport_width` (`--viewport`):
/// the page plus the panel, unless that is still narrow — then the panel
/// isn't there and the page is the whole width.
pub fn window_width_for(viewport_width: usize) -> usize {
    let wide = viewport_width + PANEL_WIDTH;
    if wide >= NARROW_BELOW {
        wide
    } else {
        viewport_width
    }
}

fn text_cmd(
    text: impl Into<String>,
    x: f32,
    y: f32,
    size: f32,
    color: Color,
    weight: u16,
    mono: bool,
) -> DisplayCommand {
    DisplayCommand::Text(TextCommand {
        text: text.into(),
        x,
        y,
        color,
        font_size: size,
        wrap_width: None,
        font_family: mono.then(|| p::MONO.to_string()),
        font_weight: weight,
        line_height: None,
    })
}

fn text(
    text: impl Into<String>,
    x: f32,
    y: f32,
    size: f32,
    color: Color,
    bold: bool,
) -> DisplayCommand {
    let weight = if bold {
        p::WEIGHT_STRONG
    } else {
        p::WEIGHT_REGULAR
    };
    text_cmd(text, x, y, size, color, weight, false)
}

fn rounded(color: Color, rect: Rect, radius: f32) -> DisplayCommand {
    DisplayCommand::RoundedRect(color, rect, CornerRadii::uniform(radius))
}

fn line_height(size: f32) -> f32 {
    (size * 1.5).round()
}

// ------------------------------------------------------------ the panel ---

pub struct PanelInfo<'a> {
    pub approve: ApproveMode,
    /// The person paused the agent: the call waiting for them to resume
    /// (`Some(None)` = paused, nothing waiting).
    pub paused: Option<Option<String>>,
    /// The person is in a tab of their own: the call waiting for them to come
    /// back. What `waiting` asks is not shown there.
    pub away: Option<Option<String>>,
    /// They are in one of the agent's tabs, but not the one `waiting` is about.
    pub elsewhere: bool,
    pub allow_origins: &'a [String],
    pub timeline: &'a [TimelineEntry],
    /// A request waiting for the person (approval / password handoff).
    pub waiting: Option<&'a Waiting>,
    /// `waiting` is what a page tried by itself, of no call: yes or no.
    pub alone: bool,
    /// Its card's buttons take presses (a follow-up card's rest at first).
    pub card_ready: bool,
    /// How long that request has waited (the card's "Waiting m:ss").
    pub waited: Duration,
    /// The agent's pending `wait_for`: what, time left, whole timeout.
    pub page_wait: Option<(String, Duration, Duration)>,
    /// `--http`: where an agent attaches (G3b).
    pub attach: Option<&'a Attach>,
    /// The setup command was copied (the button says so).
    pub copied: bool,
    /// The session log being written (board 7's recording card).
    pub recording: Option<RecordingCard>,
    /// The receipt of the person's last refusal (board 9).
    pub refusal: Option<&'a Refusal>,
    /// What the page in front says in its status text, which the narrow
    /// window's strip has no room for.
    pub status: &'a str,
    /// The person closed all the agent's tabs.
    pub no_tab: bool,
}

/// What the recording card says.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingCard {
    /// The file, or the directory it will be created in.
    pub file: String,
    /// The file exists (the agent called since recording started).
    pub created: bool,
    pub steps: u64,
}

impl PanelInfo<'_> {
    /// No agent has called yet (`--http` before anyone attached). A stdio
    /// agent started us, so it is always there.
    pub fn no_agent_yet(&self) -> bool {
        self.attach.is_some()
            && self.timeline.is_empty()
            && self.waiting.is_none()
            && self.page_wait.is_none()
            && !matches!(self.paused, Some(Some(_)))
    }
}

/// What a panel button does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PanelAction {
    /// Answer the parked request.
    Answer(Answer),
    /// Copy the `claude mcp add ...` command for `--http`.
    CopySetup,
    /// `mb-mcp replay --window` controls (G5b).
    Replay(ReplayControl),
    /// Pause / resume / approval mode / recording — the person running
    /// the agent.
    Control(Control),
    /// The window's own views ("What the agent sees"): nothing reaches the
    /// worker or the agent.
    Window(WindowAction),
}

/// The window's own dialogs ("What the agent sees", "Allowed sites") and
/// the menu items that open them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    ShowAgentView,
    Scope(ViewScope),
    CopyAgentView,
    CloseAgentView,
    ShowAllowedSites,
    /// × on the n-th allowed site.
    RemoveSite(usize),
    /// Add what the field holds.
    AddSite,
    CloseAllowedSites,
    /// The ⋮ menu's Appearance segment.
    Theme(ThemeChoice),
    /// The narrow window's agent bar (or the sheet's handle): open / fold
    /// the sheet.
    ToggleSheet,
    /// From a tab of the person's to the agent's.
    ShowAgentTab,
}

/// The observation window's appearance (board 10): follow the OS, or pin
/// one. Window-only — nothing reaches the worker or the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    /// The theme to paint in, given what the OS says (`None` = unknown).
    pub fn resolve(self, system_dark: Option<bool>) -> p::Theme {
        match self {
            ThemeChoice::System => p::Theme::from_system(system_dark),
            ThemeChoice::Light => p::Theme::Light,
            ThemeChoice::Dark => p::Theme::Dark,
        }
    }
}

/// What the viewer shows (board 8's toggle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewScope {
    /// The observation the agent last received, as it was sent.
    #[default]
    OnScreen,
    /// A fresh look at the whole page (never sent, issues no ids).
    WholePage,
}

/// What the person can do to the agent from the ⋮ menu or the panel.
/// Window input only: no MCP tool maps to these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Approve(ApproveMode),
    /// "Record this session": start / stop the session log.
    StartRecording,
    StopRecording,
    /// "Forget this refusal" on the receipt a refusal card left.
    ForgetRefusal,
    /// "Open this address in an agent tab", from a tab of the person's.
    HandOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayControl {
    Back,
    Next,
    RunAll,
    Restart,
}

/// How a step in the replay list is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMark {
    Matched,
    Differs,
    NeedsPerson,
    Next,
    Pending,
}

/// What the replay panel shows.
pub struct ReplayPanelInfo {
    pub file: String,
    /// Steps run, steps in the log, steps that matched.
    pub position: usize,
    pub total: usize,
    pub matched: usize,
    pub steps: Vec<(StepMark, String)>,
    /// The next step, and whether its target is outlined on the page.
    pub next: Option<(String, bool)>,
    /// The last step run: its label and result lines (`- …` / `+ …` for
    /// a diff).
    pub last: Option<(String, Vec<String>)>,
}

/// A clickable button in the panel, in window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    pub rect: Rect,
    pub action: PanelAction,
}

impl Button {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.rect.x
            && x < self.rect.x + self.rect.width
            && y >= self.rect.y
            && y < self.rect.y + self.rect.height
    }
}

/// How a button looks (boards 1, 3, 4, 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Filled: green Approve / Done, ink Resume / Next, blue Copy.
    Filled(Color),
    /// White with a line border.
    Plain,
    /// White, red label: Deny.
    Danger,
    /// Greyed: nothing to do right now.
    Disabled,
}

fn button(rect: Rect, label: &str, look: Look) -> Vec<DisplayCommand> {
    let (border, fill, ink, bold) = match look {
        // Ink-filled (Resume, Next) inverts with the theme: its label is
        // the surface color. Role fills always carry white.
        Look::Filled(color) if color == p::ink() => (color, color, p::page(), true),
        Look::Filled(color) => (color, color, p::on_fill(), true),
        Look::Plain => (p::line(), p::page(), p::ink(), false),
        Look::Danger => (p::stop_border(), p::page(), p::stop_text(), true),
        Look::Disabled => (p::line(), p::disabled_bg(), p::faint(), false),
    };
    let mut commands = framed_rect(rect, 8.0, border, fill).to_vec();
    let size = if rect.height >= 40.0 { 14.0 } else { BODY };
    let weight = if bold { 700 } else { 400 };
    let label_width = text_width(label, size, false, weight);
    commands.push(text(
        label.to_string(),
        rect.x + (rect.width - label_width).max(0.0) / 2.0,
        centered_text_y(rect.y, rect.height, size),
        size,
        ink,
        bold,
    ));
    commands
}

fn contains(rect: &Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

fn clip(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
