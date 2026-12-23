// `AgentBrowser`: a `BrowserState` driven by an agent (docs/concept.md
// "행동"). Every action becomes synthetic `WindowInput` frames tagged
// `from_agent`, fed through the same `display_list` loop a person's input
// takes — no DOM shortcuts (AGENTS.md "Agent-track Rules"). After each
// action the page is settled and a fresh observation is returned.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::dom::NodeId;
use mb_page::input::{ScrollMove, ScrollMoveTarget, WindowInput};
use mb_page::js::{DialogRecord, FixedClock, JsOptions};
use mb_page::layout::Rect;
use mb_page::net::Url;
use mb_page::render::rasterize;
use mb_page::state::BrowserState;
use mb_page::state::policy::{
    AgentPolicy, ApproveMode, GatedAction, GatedKind, PolicyDecision, PolicyEvent,
};
use mb_page::view;

use crate::error::AgentError;
use crate::error::{ClipHint, Interceptor, NotInteractableReason as Why, PageLink};
use crate::frames::{id_in_frame, id_text, observe_frames, split_id};
use crate::index::find_rect;
use crate::observation::{
    self, Changes, Observation, ObserveInput, ObserveOptions, Scope, observe,
};
use crate::reach;

/// Virtual-clock step per frame (≈60 fps).
const FRAME_MS: u64 = 16;
/// Consecutive quiet frames that count as "settled".
const QUIET_FRAMES: usize = 2;
/// A timer due within this many ms still counts as pending work; a timer
/// further out (clock, polling interval) doesn't hold up settling.
const TIMER_HORIZON_MS: u64 = 50;
/// Upper bound on frames per settle, on top of the wall-clock timeout.
const MAX_SETTLE_FRAMES: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    /// Engine clock advanced by the agent loop: deterministic.
    Virtual,
    /// Wall clock: what a watching human expects.
    System,
}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// Page area (the browser chrome is added on top).
    pub viewport_width: usize,
    pub viewport_height: usize,
    pub approve: ApproveMode,
    pub allow_origins: Vec<String>,
    pub clock: ClockMode,
    pub seed: u32,
    /// Wall-clock cap on one settle (network loads run on real time).
    pub settle_timeout: Duration,
    /// Load system (and page) fonts like the window does. Real text metrics
    /// and readable screenshots, but layout then depends on the machine's
    /// fonts — so off by default, and off in the golden/determinism tests.
    pub system_fonts: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            viewport_width: 1280,
            viewport_height: 800,
            approve: ApproveMode::Deny,
            allow_origins: Vec::new(),
            clock: ClockMode::Virtual,
            seed: 1,
            settle_timeout: Duration::from_secs(5),
            system_fonts: false,
        }
    }
}

pub struct AgentBrowser {
    state: BrowserState,
    config: AgentConfig,
    clock: Option<FixedClock>,
    last_settled: Option<bool>,
    // Ids handed out in observations of the current document, and which
    // document that was. NodeIds restart at zero in every new document, so
    // an id is only accepted if this page's observations listed it.
    issued_generation: u64,
    issued: BTreeSet<NodeId>,
    // Element the last click/type aimed at, with the document it was on —
    // for the observation window's highlight.
    last_target: Option<(u64, NodeId)>,
    // Ask mode: an action waiting for the person watching.
    pending_approval: Option<PendingApproval>,
    approval_went_out: bool,
    wait_was_met: bool,
    // (document generation, url) of the last observation handed out.
    last_reported: Option<(u64, Option<String>)>,
    // A step handed to the person (window mode): a password field, or an
    // action they chose to do themselves. Holds the page when they got it.
    person_turn: Option<PersonTurn>,
    // The window's one pointer (compat round 5 1b, D5): where the agent
    // last pressed or hovered — every agent frame and screenshot carries
    // it, so `:hover` and the page's pointer state stay like a mouse left
    // in place. The person's frames take it over when they move or press
    // (last mover wins); `navigate` / `back` / `forward` drop it.
    pointer: Option<(f32, f32)>,
    // The person's window position in their last frame, to tell a move.
    person_pointer: Option<(f32, f32)>,
}

/// The page when a step was handed to the person, so the agent's result
/// can say what they changed.
struct PersonTurn {
    before: Observation,
    generation_before: u64,
    // The document they got; `generation_before` is older when the agent's
    // call had already left the page it knew.
    generation: u64,
    // They had changed the page before they got the step.
    moved: bool,
    kind: TurnKind,
}

enum TurnKind {
    /// "Type the password yourself": this field.
    Password(NodeId),
    /// "I'll do it myself" on an approval card.
    TakeOver,
}

/// An agent action held for approval, with what's needed to report its
/// outcome later. There is one exactly while the page holds a navigation
/// (`BrowserState::held_action`): that one, as the card shows it.
struct PendingApproval {
    call: Asking,
    action: String,
    // The page the card came up on (`None`: another one was on its way).
    page: Option<PageKey>,
}

/// (document generation, URL): which page it is.
type PageKey = (u64, Option<String>);

/// The agent call a question belongs to.
#[derive(Debug, Clone)]
struct Asking {
    before: Observation,
    generation_before: u64,
    // The person had changed the page before this call started (a
    // `wait_for`: or while it waited).
    moved: bool,
    // A `wait_for`: what is left of it.
    wait: Option<Wait>,
}

/// A `wait_for` and its time, without the time a question card was up.
#[derive(Debug, Clone)]
struct Wait {
    condition: WaitCondition,
    left: Duration,
    waited: Duration,
    // What it waits for was there when the person answered.
    met: bool,
}

/// What the person's answer led to (`AgentBrowser::answer`).
#[derive(Debug)]
pub enum Answered {
    /// The call's result (or its next question: `approval_pending`).
    Done(Box<Result<Observation, AgentError>>),
    /// A `wait_for`, and what it waits for isn't there yet: it goes on.
    /// `poll_wait` it, or `end_wait_early`.
    Waits(Box<PendingWait>),
}

impl Answered {
    fn done(result: Result<Observation, AgentError>) -> Self {
        Answered::Done(Box::new(result))
    }
}

// Something in `events` was refused.
fn refused(events: &[PolicyEvent]) -> bool {
    events.iter().any(|e| {
        matches!(
            e.decision,
            PolicyDecision::Denied { .. } | PolicyDecision::Blocked
        )
    })
}

/// "POST http://…/signup" / "Navigation to http://…" — browser-computed.
fn describe_action(action: &mb_page::state::policy::GatedAction) -> String {
    match action.kind {
        GatedKind::Submit => format!("{} {}", action.method, action.target),
        GatedKind::Navigate => format!("Navigation to {}", action.target),
    }
}

/// A `wait_for` in progress in the observation window: `poll_wait`
/// checks it once per frame, so the window keeps drawing and taking the
/// person's input while the agent waits.
#[derive(Debug, Clone)]
pub struct PendingWait {
    call: Asking,
    wait: Wait,
    // The page when it began, or went on after an answer: another one now
    // is the person's doing (the agent waits).
    // `None`: what the person approved is still on its way there
    // (`follow_approved`).
    page: Option<PageKey>,
    // It goes on after an approval.
    approved: bool,
    // From when its time counts: on the wall clock in a window, on the
    // page's (which may be virtual) without one.
    started: Instant,
    started_clock: u64,
    seen_clock: u64,
    headless: bool,
}

impl PendingWait {
    pub fn condition(&self) -> &WaitCondition {
        &self.wait.condition
    }

    /// How long it has waited, since it began or what was approved landed.
    pub fn elapsed(&self) -> Duration {
        match self.page {
            Some(_) => self.started.elapsed(),
            None => Duration::ZERO,
        }
    }

    /// Time left before `wait_timeout`.
    pub fn remaining(&self) -> Duration {
        self.wait.left.saturating_sub(self.elapsed())
    }

    /// The whole `wait_timeout`, for a progress bar (display only).
    pub fn timeout(&self) -> Duration {
        self.wait.left
    }
}

/// What `wait_for` waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitCondition {
    /// This text appears in the page text or an element name / value.
    Text(String),
    /// This element is rendered (and was handed out earlier, or appears now).
    Element(NodeId),
}

/// A rendered frame of the page area (no browser chrome), row-major
/// `0x00RRGGBB` pixels.
pub struct Screenshot {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// Keys `press` accepts.
pub const SUPPORTED_KEYS: &[&str] = &[
    "Enter",
    "Space",
    "Backspace",
    "Tab",
    "Escape",
    "ArrowUp",
    "ArrowDown",
    "PageUp",
    "PageDown",
];

impl AgentBrowser {
    pub fn new(config: AgentConfig) -> Self {
        let mut state = BrowserState::new(
            "about:blank".into(),
            "<html><body></body></html>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        state.agent_policy = AgentPolicy::new(config.approve, config.allow_origins.clone());
        state.set_system_fonts(config.system_fonts);
        // Scripts of the first page already see the agent's page area.
        state.set_viewport(config.viewport_width, config.viewport_height);
        let clock = (config.clock == ClockMode::Virtual).then(|| FixedClock::from_millis(0));
        state.set_js_options(JsOptions {
            fixed_clock: clock.clone(),
            random_seed: Some(config.seed),
        });
        let mut browser = Self {
            state,
            config,
            clock,
            last_settled: None,
            issued_generation: 0,
            issued: BTreeSet::new(),
            last_target: None,
            pending_approval: None,
            approval_went_out: false,
            wait_was_met: false,
            last_reported: None,
            person_turn: None,
            pointer: None,
            person_pointer: None,
        };
        browser.settle();
        // From here on only while a call of the agent's runs.
        browser.state.can_ask = false;
        browser
    }

    pub fn state(&self) -> &BrowserState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut BrowserState {
        &mut self.state
    }

    pub fn config(&self) -> &AgentConfig {
        &self.config
    }

    // -----------------------------------------------------------------
    // Observation
    // -----------------------------------------------------------------

    /// The current page, as the agent reads it. Drains console / dialog
    /// records accumulated since the previous observation.
    pub fn observe(&mut self, options: &ObserveOptions) -> Observation {
        let moved = self.changed_by_person();
        self.report(options, moved)
    }

    // Did the document change since the agent's last result, without the
    // agent? (Only the person at the window can do that: page scripts have
    // no navigation API, and agent navigations update `last_reported`.)
    pub fn changed_by_person(&self) -> bool {
        self.left(self.last_reported.as_ref())
    }

    fn page_key(&self) -> PageKey {
        (
            self.state.document_generation(),
            self.state.current_url.as_ref().map(|u| u.to_string()),
        )
    }

    // `None` while a navigation is on its way.
    fn settled_page(&self) -> Option<PageKey> {
        (!self.state.has_pending_navigation()).then(|| self.page_key())
    }

    // Another page is open now than `page`.
    fn left(&self, page: Option<&PageKey>) -> bool {
        page.is_some_and(|page| *page != self.page_key())
    }

    // An observation handed to the agent: issues its ids, drains console /
    // dialog records, and becomes the baseline for `changed_by_person`.
    fn report(&mut self, options: &ObserveOptions, changed_by_person: bool) -> Observation {
        let mut observation = self.observe_raw(options);
        observation.changed_by_person = changed_by_person;
        self.last_reported = Some((
            self.state.document_generation(),
            self.state.current_url.as_ref().map(|u| u.to_string()),
        ));
        let generation = self.state.document_generation();
        if generation != self.issued_generation {
            self.issued.clear();
            self.issued_generation = generation;
        }
        self.issued.extend(observation.all_elements().map(|e| e.id));
        // The `<iframe>`s: what `scroll` takes to scroll one.
        self.issued.extend(observation.frames.iter().map(|f| f.id));
        observation.console = self.state.js.take_console_messages();
        observation.dialogs = self.state.js.take_dialogs();
        let unasked = self.state.take_unasked().into_iter();
        observation.dialogs.extend(unasked.map(|what| DialogRecord {
            kind: "not sent".into(),
            message: format!("{what} — the page tried this while nobody could be asked about it"),
        }));
        observation
    }

    fn observe_raw(&mut self, options: &ObserveOptions) -> Observation {
        if self.state.current_view().is_none() {
            self.frame(WindowInput::default());
        }
        let view = self
            .state
            .current_view()
            .expect("display_list always leaves a view behind");
        let listeners = self.state.js.nodes_with_listener("click");
        let document = self.state.parsed_document.borrow();
        // Pins (fixed / sticky) move with the page scroll (compat round 5 4b).
        let frame_scroll = self.state.frame_scroll();
        let mut observation = observe(
            &ObserveInput {
                document: &document,
                layout_root: &view.layout_root,
                url: self.state.current_url.as_ref(),
                scroll_y: self.state.scroll_offset,
                document_height: view.document_height,
                viewport_width: self.config.viewport_width as f32,
                viewport_height: self.config.viewport_height as f32,
                settled: self.last_settled,
                click_listeners: &listeners,
                scroll: Some((&view.scrolls, &frame_scroll)),
            },
            options,
        );
        drop(document);
        observation.frames = observe_frames(
            &self.state,
            options,
            (self.state.scroll_offset, self.config.viewport_height as f32),
            observation.text.iter().map(|t| t.chars().count()).sum(),
        );
        observation
    }

    /// The whole document as an observation, without issuing ids or
    /// draining console / dialog records (for diffs and session logs).
    pub fn full_snapshot(&mut self) -> Observation {
        self.observe_raw(&ObserveOptions {
            scope: Scope::Full,
            max_elements: usize::MAX,
            // Text is needed for the `changes:` text diff.
            max_text_chars: 100_000,
            cursor: 0,
        })
    }

    // -----------------------------------------------------------------
    // Observation window support (G3)
    // -----------------------------------------------------------------

    /// The page's size now, in CSS px ([`Self::set_viewport`]).
    pub fn viewport(&self) -> (usize, usize) {
        (self.config.viewport_width, self.config.viewport_height)
    }

    /// Follow the window: the page area the agent lays out against is the
    /// one the human sees.
    pub fn set_viewport(&mut self, width: usize, height: usize) {
        self.config.viewport_width = width.max(1);
        self.config.viewport_height = height.max(1);
        self.state
            .set_viewport(self.config.viewport_width, self.config.viewport_height);
    }

    /// A frame driven by the person at the window. Never tagged as agent
    /// input, so the policy gate lets it through like any human action.
    ///
    /// One pointer (compat round 5 1b, D5 — last mover wins): when the
    /// person's mouse moved or pressed since their last frame, the pointer
    /// is theirs from now on; while it sits still, their frames carry the
    /// agent's pointer, so the page doesn't see the pointer jump between
    /// the two every frame.
    pub fn human_frame(&mut self, input: &WindowInput) -> Vec<mb_page::render::DisplayCommand> {
        let mut input = input.clone();
        input.from_agent = false;
        let moved = input.mouse_position != self.person_pointer || input.left_mouse_pressed;
        self.person_pointer = input.mouse_position;
        if moved {
            self.pointer = input.mouse_position;
        } else {
            input.mouse_position = self.pointer;
        }
        let width = self.config.viewport_width;
        let height = self.config.viewport_height + CHROME_HEIGHT as usize;
        self.state.display_list(width, height, &input)
    }

    /// Every interactive element on the page with its rect, for drawing
    /// id badges. Read-only: unlike `observe` it issues no ids and drains
    /// no console/dialog records.
    /// Those in frames are where the page shows them (left out when it
    /// doesn't).
    pub fn element_boxes(&mut self) -> Vec<crate::ElementObservation> {
        let seen = self.observe_raw(&ObserveOptions {
            scope: Scope::Full,
            max_elements: usize::MAX,
            max_text_chars: 0,
            cursor: 0,
        });
        let mut boxes = seen.elements;
        for mut element in seen.frames.into_iter().flat_map(|frame| frame.elements) {
            if let Some(rect) = self.rect_on_page(split_id(element.id).0, element.rect) {
                element.rect = rect;
                boxes.push(element);
            }
        }
        boxes
    }

    /// Point the window's target outline at `id` (e.g. the password field a
    /// person is asked to fill in).
    pub fn highlight(&mut self, id: NodeId) {
        self.last_target = Some((self.state.document_generation(), id));
    }

    /// The element the last click / type aimed at, if it's on the current
    /// document.
    pub fn last_target(&self) -> Option<NodeId> {
        self.last_target
            .filter(|(generation, _)| *generation == self.state.document_generation())
            .map(|(_, id)| id)
    }

    // -----------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------

    pub fn navigate(&mut self, url: &str) -> Result<Observation, AgentError> {
        if Url::parse(url).is_err() {
            return Err(AgentError::InvalidUrl { url: url.into() });
        }
        self.act(|browser| {
            browser.pointer = None;
            // The URL bar path: focus selects its text, typing replaces it,
            // Enter navigates — all in one frame, like a quick typist.
            browser.frame(WindowInput {
                focus_address_bar: true,
                typed: url.to_string(),
                enter_pressed: true,
                ..WindowInput::default()
            });
            Ok(())
        })
    }

    pub fn click(&mut self, id: NodeId) -> Result<Observation, AgentError> {
        if let Err(refusal) = self.agent_target_rect(id) {
            // Step 1c′: a checkbox or radio a person would tick through its
            // label goes on to `click_raw`, which presses that label.
            if self.label_candidates(id, &refusal).is_empty() {
                return Err(refusal);
            }
        }
        self.act(|browser| browser.click_raw(id))
    }

    /// Move the pointer onto `id` and leave it there (compat round 5 1b —
    /// the MCP `hover` tool): the click's reach (scrolled into view, its
    /// in-view centre, refused when something else would take the pointer;
    /// no label stand-in), then the page's pointer events and `:hover`.
    /// Not a navigation, so no policy gate.
    pub fn hover(&mut self, id: NodeId) -> Result<Observation, AgentError> {
        self.agent_target_rect(id)?;
        self.act(|browser| {
            let point = browser.own_press_point(id)?;
            browser.frame(WindowInput {
                mouse_position: Some(point),
                ..WindowInput::default()
            });
            Ok(())
        })
    }

    /// Type into a text field. `clear` empties it first; `submit` presses
    /// Enter afterwards.
    pub fn type_text(
        &mut self,
        id: NodeId,
        text: &str,
        clear: bool,
        submit: bool,
    ) -> Result<Observation, AgentError> {
        self.agent_target_rect(id)?;
        let (is_text_field, is_password) = {
            let Some((scope, node)) = self.scope(id) else {
                return Err(self.not_interactable(id, Why::NotRendered));
            };
            let document = scope.parsed_document.borrow();
            let element = document.element_data(node);
            let input_type = element
                .and_then(|e| e.attributes.get("type"))
                .map(|t| t.trim().to_ascii_lowercase())
                .unwrap_or_default();
            // The engine's own rule — the field its keystrokes edit.
            let text_field = element.is_some_and(mb_page::state::is_text_field);
            (text_field, input_type == "password")
        };
        if !is_text_field {
            return Err(AgentError::NotATextField { id });
        }
        if is_password && !self.may_type_password() {
            return Err(AgentError::HandoffRequired {
                id,
                reason: "password fields are filled by the human unless this is a local test site in auto-approve mode",
            });
        }
        self.act(|browser| {
            browser.click_raw(id)?;
            browser.settle();
            let Some((scope, node)) = browser
                .scope(id)
                .filter(|(scope, node)| scope.focused_element() == Some(*node))
            else {
                return Err(browser.not_interactable(id, Why::NoFocus));
            };
            if clear {
                let length = scope
                    .parsed_document
                    .borrow()
                    .element_data(node)
                    .and_then(|e| e.attributes.get("value"))
                    .map(|v| v.chars().count())
                    .unwrap_or(0);
                // The runtime applies one Backspace per frame.
                for _ in 0..length {
                    browser.frame(WindowInput {
                        backspace_pressed: true,
                        ..WindowInput::default()
                    });
                }
            }
            if !text.is_empty() {
                browser.frame(WindowInput {
                    typed: text.to_string(),
                    ..WindowInput::default()
                });
            }
            if submit {
                browser.frame(WindowInput {
                    enter_pressed: true,
                    ..WindowInput::default()
                });
            }
            Ok(())
        })
    }

    pub fn press(&mut self, key: &str) -> Result<Observation, AgentError> {
        let mut input = WindowInput::default();
        match key {
            "Enter" => input.enter_pressed = true,
            // A space character: typed into a text field, else it
            // activates a focused button / checkbox / radio / summary on
            // keyup (compat round 5 1a).
            "Space" => input.typed = " ".into(),
            "Backspace" => input.backspace_pressed = true,
            "Tab" => input.tab_pressed = true,
            "Escape" => input.escape_pressed = true,
            "ArrowUp" => input.move_up = true,
            "ArrowDown" => input.move_down = true,
            "PageUp" => input.page_up_pressed = true,
            "PageDown" => input.page_down_pressed = true,
            _ => return Err(AgentError::UnsupportedKey { key: key.into() }),
        }
        self.act(|browser| {
            browser.frame(input);
            Ok(())
        })
    }

    /// Scroll the page by `dy` CSS px (negative = up).
    pub fn scroll(&mut self, dy: f32) -> Result<Observation, AgentError> {
        self.scroll_in(dy, None)
    }

    /// Scroll by `dy` CSS px (compat round 5 1c, D4): with `target`, the
    /// nearest scroll container a person's wheel would scroll that holds it
    /// (the element itself when it is one); without, or when there is
    /// none, the page. An exact scroll move, never a wheel — a wheel would
    /// go to whatever box is under the agent's pointer (it stays where it
    /// last clicked).
    pub fn scroll_in(
        &mut self,
        dy: f32,
        target: Option<NodeId>,
    ) -> Result<Observation, AgentError> {
        if let Some(id) = target {
            if !self.is_issued(id) {
                return Err(AgentError::StaleElement {
                    id,
                    page_changed: true,
                    by_person: self.changed_by_person(),
                });
            }
            if !self.is_there(id) {
                return Err(AgentError::StaleElement {
                    id,
                    page_changed: false,
                    by_person: self.changed_by_person(),
                });
            }
        }
        self.act(|browser| {
            let step = target
                .and_then(|id| browser.scroll_step(id, dy))
                .unwrap_or(ScrollMove {
                    frame: 0,
                    target: ScrollMoveTarget::Viewport,
                    y: browser.state.scroll_offset + dy,
                });
            let generation = browser.state.document_generation();
            browser.frame(WindowInput {
                scroll_moves: vec![step],
                scroll_moves_generation: generation,
                ..WindowInput::default()
            });
            Ok(())
        })
    }

    /// The move that scrolls what holds `id` by `dy`: the frame `id` is (its
    /// own document), the nearest container a person's wheel would scroll,
    /// or the frame's document around it. `None`: the page.
    fn scroll_step(&self, id: NodeId, dy: f32) -> Option<ScrollMove> {
        let (serial, node) = split_id(id);
        let (scope, _) = self.scope(id)?;
        let can_scroll = scope.frame_scroll_range(node).is_some_and(|r| r > 0.0);
        if can_scroll && let Some(frame) = scope.frames().find(|f| f.node == node) {
            return Some(ScrollMove {
                frame: frame.serial,
                target: ScrollMoveTarget::Viewport,
                y: frame.page?.scroll_offset + dy,
            });
        }
        let view = scope.current_view()?;
        let container = view.scrolls.chain(node).into_iter().find(|&c| {
            view.scrolls
                .scroll_box(c)
                .is_some_and(|b| b.user_scrollable)
        });
        if let Some(container) = container {
            return Some(ScrollMove {
                frame: serial,
                target: ScrollMoveTarget::Box(container),
                y: scope.element_scroll().offset(container).1 + dy,
            });
        }
        let (owner, frame) = self.state.frame_owner(serial)?;
        self.scroll_step(id_in_frame(owner, frame), dy)
    }

    pub fn back(&mut self) -> Result<Observation, AgentError> {
        self.act(|browser| {
            browser.pointer = None;
            browser.frame(WindowInput {
                back_pressed: true,
                ..WindowInput::default()
            });
            Ok(())
        })
    }

    pub fn forward(&mut self) -> Result<Observation, AgentError> {
        self.act(|browser| {
            browser.pointer = None;
            browser.frame(WindowInput {
                forward_pressed: true,
                ..WindowInput::default()
            });
            Ok(())
        })
    }

    /// Keep the page running until `condition` holds or `timeout` passes
    /// (virtual time under `ClockMode::Virtual`, wall time otherwise).
    /// Unlike settle, this lets slow timers fire: it's how an agent waits
    /// for "the toast that appears after 2 seconds".
    ///
    /// In Ask mode, something the page does meanwhile may need the person's
    /// answer: `approval_pending`, as for an action.
    pub fn wait_for(
        &mut self,
        condition: WaitCondition,
        timeout: Duration,
    ) -> Result<Observation, AgentError> {
        let wait = self.begin_wait(condition, timeout)?;
        self.wait_on(wait)
    }

    /// Replay only: what the page may ask (as recorded: method, origin and
    /// path); anything else it sends is dropped. `None`: anything.
    pub fn set_asks_only(&mut self, only: Option<Vec<String>>) {
        self.state.asks_only = only;
    }

    // `wait_for` without a window: runs the page until it is over. As a rule
    // it looks once the page is quiet. After an approval it looks at every
    // frame, as the window does.
    fn wait_on(&mut self, mut wait: PendingWait) -> Result<Observation, AgentError> {
        self.state.can_ask = true;
        wait.headless = true;
        loop {
            // (Up to the question: the time the card is up doesn't count.)
            let result = self.settle_with(|browser| {
                let look = wait.approved || browser.state.held_action().is_some();
                look.then(|| browser.poll_wait(&mut wait)).flatten()
            });
            if let Some(result) = result.or_else(|| self.poll_wait(&mut wait)) {
                return result;
            }
            if wait.started.elapsed() > wait.wait.left + self.config.settle_timeout {
                return Err(self.give_up_wait(&wait));
            }
            // Let time pass even when the page is "quiet": the thing we're
            // waiting for may sit behind a timer beyond settle's horizon.
            for _ in 0..8 {
                self.pass_frame();
                if wait.approved
                    && let Some(result) = self.poll_wait(&mut wait)
                {
                    return result;
                }
            }
        }
    }

    // A frame, however quiet the page is.
    fn pass_frame(&mut self) {
        if self.state.has_pending_navigation() {
            // The load runs on a worker thread in real time.
            std::thread::sleep(Duration::from_millis(2));
        } else if let Some(clock) = &self.clock {
            clock.advance(FRAME_MS);
        } else {
            std::thread::sleep(Duration::from_millis(FRAME_MS));
        }
        self.frame(WindowInput::default());
    }

    // A `wait_for` result: the observation plus what changed while
    // waiting (the agent did nothing meanwhile, so it's the page or the
    // person).
    fn finish_wait(&mut self, wait: &PendingWait) -> Observation {
        let call = &wait.call;
        let moved = call.moved || self.left(wait.page.as_ref());
        let after = self.full_snapshot();
        let new_document = self.state.document_generation() != call.generation_before;
        let mut observation = self.report(&ObserveOptions::default(), moved);
        observation.changed = Some(Changes::between(&call.before, &after, new_document));
        observation
    }

    /// Window mode: start a wait without blocking. The window's frames
    /// move the page along; `poll_wait` checks after each one.
    pub fn begin_wait(
        &mut self,
        condition: WaitCondition,
        timeout: Duration,
    ) -> Result<PendingWait, AgentError> {
        // Waiting on an element is only meaningful for an id this page's
        // observations handed out. Never grant ids here: a guessed or
        // previous-page id must stay unusable (same rule as `target_rect`).
        if let WaitCondition::Element(id) = condition
            && !self.is_issued(id)
        {
            return Err(AgentError::StaleElement {
                id,
                page_changed: true,
                by_person: self.changed_by_person(),
            });
        }
        self.refuse_while_asking()?;
        let call = Asking {
            moved: self.changed_by_person(),
            before: self.full_snapshot(),
            generation_before: self.state.document_generation(),
            wait: None,
        };
        // (Turned off once the wait is over.)
        self.state.can_ask = true;
        let wait = Wait {
            condition,
            left: timeout,
            waited: Duration::ZERO,
            met: false,
        };
        let page = Some(self.page_key());
        Ok(self.pending_wait(call, wait, page))
    }

    fn pending_wait(&self, call: Asking, wait: Wait, page: Option<PageKey>) -> PendingWait {
        PendingWait {
            call,
            wait,
            page,
            approved: false,
            started: Instant::now(),
            started_clock: self.state.js.clock_now_ms(),
            seen_clock: self.state.js.clock_now_ms(),
            headless: false,
        }
    }

    /// `None` while still waiting; the result once the condition holds or
    /// the time is up — or once the page asks for something that needs the
    /// person's answer (`approval_pending`: `answer` has the result then).
    /// Any page change during the wait was the person's (the agent is
    /// waiting), so the result notes it.
    pub fn poll_wait(&mut self, wait: &mut PendingWait) -> Option<Result<Observation, AgentError>> {
        if let Some(refused) = self.follow_approved(wait) {
            return Some(Err(refused));
        }
        // (Before a question: what it waits for may go away with the page.
        // Not on a page the approved navigation is about to leave.)
        let landed = wait.page.is_some();
        let over = self.waited(wait) >= wait.wait.left;
        let met = wait.wait.met && (landed || over);
        if met || landed && self.condition_holds(wait.condition()) {
            self.end_wait();
            // The returned observation issues whatever ids are on the page
            // now, through the normal path.
            return Some(Ok(self.finish_wait(wait)));
        }
        if landed && self.state.held_action().is_some() {
            return Some(Err(self.ask_for_wait(wait.clone())));
        }
        over.then(|| Err(self.give_up_wait(wait)))
    }

    /// The person or the window ends the wait before its time.
    pub fn end_wait_early(&mut self, wait: &PendingWait) -> Result<Observation, AgentError> {
        if wait.wait.met {
            self.end_wait();
            return Ok(self.finish_wait(wait));
        }
        Err(self.give_up_wait(wait))
    }

    // `wait_timeout`, with the page as it is.
    fn give_up_wait(&mut self, wait: &PendingWait) -> AgentError {
        let waited = wait.wait.waited + self.waited(wait);
        self.end_wait();
        AgentError::WaitTimeout {
            waited_ms: waited.as_millis() as u64,
            observation: Box::new(self.finish_wait(wait)),
        }
    }

    // The time that counts. What the person approved first gets as long to
    // arrive as a call settles.
    fn waited(&self, wait: &PendingWait) -> Duration {
        match self.clock {
            _ if wait.page.is_none() => {
                let settle = self.config.settle_timeout;
                wait.started.elapsed().saturating_sub(settle)
            }
            Some(_) if wait.headless => {
                let now = self.state.js.clock_now_ms();
                Duration::from_millis(now.saturating_sub(wait.started_clock))
            }
            _ => wait.started.elapsed(),
        }
    }

    // What the person approved during the wait: the time counts from where
    // it lands, which isn't the person moving. When a redirect on its way is
    // refused, that is the call's result, as for an action; what else a page
    // sends and the gate refuses means nothing to a wait.
    fn follow_approved(&mut self, wait: &mut PendingWait) -> Option<AgentError> {
        if !wait.approved {
            return None;
        }
        // (A page on its way takes real time: a virtual clock runs on, and
        // that doesn't count.)
        let now = self.state.js.clock_now_ms();
        if self.state.has_pending_navigation() {
            wait.started_clock += now.saturating_sub(wait.seen_clock);
        }
        wait.seen_clock = now;
        let mut events = self.state.take_policy_events();
        events.retain(|event| event.approved_hop);
        if wait.page.is_none() {
            wait.page = self.settled_page();
            if wait.page.is_some() {
                wait.started = Instant::now();
                wait.started_clock = self.state.js.clock_now_ms();
            }
        }
        if !refused(&events) {
            return None;
        }
        self.end_wait();
        self.finish_action(&wait.call, events).err()
    }

    /// The wait `begin_wait` started is over, or its call is gone: nobody
    /// is there any more for what the page may ask.
    pub fn end_wait(&mut self) {
        self.state.can_ask = false;
        self.drop_question();
    }

    fn condition_holds(&mut self, condition: &WaitCondition) -> bool {
        let snapshot = self.observe_raw(&ObserveOptions {
            scope: Scope::Full,
            max_elements: usize::MAX,
            max_text_chars: usize::MAX,
            cursor: 0,
        });
        match condition {
            WaitCondition::Text(needle) => {
                snapshot.text.iter().any(|t| t.contains(needle.as_str()))
                    || snapshot.frames.iter().any(|f| {
                        f.text.iter().chain(&f.title).any(|t| t.contains(needle.as_str()))
                    })
                    || snapshot.title.as_deref().is_some_and(|t| t.contains(needle.as_str()))
                    || snapshot.all_elements().any(|e| {
                        e.name.contains(needle.as_str())
                            || matches!(&e.value, Some(crate::ElementValue::Text(v)) if v.contains(needle.as_str()))
                    })
            }
            WaitCondition::Element(id) => {
                // A navigation during the wait makes the id meaningless.
                if !self.is_issued(*id) {
                    return false;
                }
                // (A hidden frame keeps its document, laid out as it was.)
                let serial = split_id(*id).0;
                let shown = serial == 0 || self.state.shows_frame(serial);
                shown
                    && self.is_there(*id)
                    && self
                        .scope(*id)
                        .and_then(|(scope, node)| {
                            find_rect(&scope.current_view()?.layout_root, node)
                        })
                        .is_some_and(|r| r.width > 0.0 && r.height > 0.0)
            }
        }
    }

    /// Render the page area as it looks now.
    pub fn screenshot(&mut self) -> Screenshot {
        let width = self.config.viewport_width;
        let chrome = CHROME_HEIGHT as usize;
        let window_height = self.config.viewport_height + chrome;
        // Light whatever the person's window shows: the agent's pixels must
        // not depend on their appearance setting (the page keeps its own
        // colors anyway; this pins the chrome the crop removes and anything
        // themed that might reach the page area).
        let commands = mb_page::palette::with_theme(mb_page::palette::Theme::Light, || {
            self.state.display_list(
                width,
                window_height,
                &WindowInput {
                    from_agent: true,
                    // The pointer stays (1b) — a screenshot frame must not
                    // read as the mouse leaving the page.
                    mouse_position: self.pointer,
                    ..WindowInput::default()
                },
            )
        });
        let full = rasterize(&commands, width, window_height);
        Screenshot {
            width,
            height: self.config.viewport_height,
            pixels: full[chrome * width..].to_vec(),
        }
    }

    // Shared action envelope: snapshot → act → settle → policy verdict →
    // observation with a `changed:` summary.
    fn act(
        &mut self,
        action: impl FnOnce(&mut Self) -> Result<(), AgentError>,
    ) -> Result<Observation, AgentError> {
        self.refuse_while_asking()?;
        let call = Asking {
            moved: self.changed_by_person(),
            before: self.full_snapshot(),
            generation_before: self.state.document_generation(),
            wait: None,
        };
        self.state.take_policy_events();
        self.state.renew_frame_patience();
        self.state.can_ask = true;
        let done = action(self).map(|()| self.settle());
        self.state.can_ask = false;
        if let Err(error) = done {
            // (The call is over; what the page asked meanwhile has nobody.)
            self.drop_question();
            return Err(error);
        }
        // Ask mode: the gate parked a navigation. Remember where we were so
        // the answer can be reported as this action's result.
        if self.state.held_action().is_some() {
            return Err(self.ask(call));
        }
        let events = self.state.take_policy_events();
        self.finish_action(&call, events)
    }

    // One question at a time: no other call runs under it.
    fn refuse_while_asking(&self) -> Result<(), AgentError> {
        match &self.pending_approval {
            Some(pending) => Err(AgentError::ApprovalPending {
                action: pending.action.clone(),
            }),
            None => Ok(()),
        }
    }

    // The page holds a navigation: `call` waits for the person's answer.
    fn ask(&mut self, call: Asking) -> AgentError {
        let Some(held) = self.state.held_action() else {
            return AgentError::NothingPending;
        };
        let action = describe_action(held);
        self.pending_approval = Some(PendingApproval {
            call,
            action: action.clone(),
            page: self.settled_page(),
        });
        AgentError::ApprovalPending { action }
    }

    // The same for a wait.
    fn ask_for_wait(&mut self, pending: PendingWait) -> AgentError {
        let elapsed = self.waited(&pending);
        self.state.can_ask = false;
        let moved = self.left(pending.page.as_ref());
        let PendingWait {
            mut call, mut wait, ..
        } = pending;
        call.moved |= moved;
        wait.left = wait.left.saturating_sub(elapsed);
        wait.waited += elapsed;
        call.wait = Some(wait);
        self.ask(call)
    }

    // The card is answered: the call it belongs to. A wait's page may have
    // been changed under the card, too.
    fn take_question(&mut self) -> Result<Asking, AgentError> {
        let Some(PendingApproval { mut call, page, .. }) = self.pending_approval.take() else {
            return Err(AgentError::NothingPending);
        };
        call.moved |= call.wait.is_some() && self.left(page.as_ref());
        Ok(call)
    }

    /// Take the question back without an answer: nothing runs, and nothing
    /// is remembered as refused. For when no call waits for the answer —
    /// the page that opens with the window asks on nobody's behalf.
    pub fn drop_question(&mut self) {
        self.pending_approval = None;
        self.state.drop_held();
    }

    // Observation with the `changed:` summary, or the policy verdict as an
    // error. Shared by `act` and `resolve_approval`.
    fn finish_action(
        &mut self,
        call: &Asking,
        events: Vec<PolicyEvent>,
    ) -> Result<Observation, AgentError> {
        let after = self.full_snapshot();
        let mut observation = self.report(&ObserveOptions::default(), call.moved);
        let new_document = self.state.document_generation() != call.generation_before;
        observation.changed = Some(Changes::between(&call.before, &after, new_document));

        for event in events {
            let target = event.action.target.to_string();
            match event.decision {
                PolicyDecision::Denied { remembered } => {
                    return Err(AgentError::ApprovalDenied {
                        action: describe_action(&event.action),
                        remembered,
                        observation: Box::new(observation),
                    });
                }
                PolicyDecision::Blocked => {
                    return Err(AgentError::NavigationBlocked {
                        target,
                        observation: Box::new(observation),
                    });
                }
                PolicyDecision::Allowed | PolicyDecision::Approved | PolicyDecision::Held => {}
            }
        }
        Ok(observation)
    }

    /// The person changed the approval mode in the observation window
    /// (person-only: mb-mcp exposes no tool for it). Applies from the next
    /// action — an action already held for approval keeps waiting for its
    /// answer. Also governs the local-test-site password exception
    /// (`Auto` only).
    pub fn set_approve_mode(&mut self, approve: ApproveMode) {
        self.config.approve = approve;
        self.state.agent_policy.set_approve(approve);
    }

    /// The person edited the allowed sites in the observation window
    /// (person-only: mb-mcp exposes no tool for it). Applies from the next
    /// action. Returns whether the action held for approval right now is
    /// outside the new list — the caller then answers it with
    /// `block_pending_approval` (the list is checked before the approval
    /// mode, so a card for a site that is no longer allowed has no
    /// answer left to give).
    pub fn set_allow_origins(&mut self, origins: Vec<String>) -> bool {
        self.config.allow_origins = origins.clone();
        self.state.agent_policy.allow_origins = origins;
        self.pending_approval.is_some()
            && self
                .state
                .held_action()
                .is_some_and(|held| !self.state.agent_policy.allows(&held.target))
    }

    /// End the action held for approval as `navigation_blocked`: its site
    /// was taken off the allowed sites while it waited. Nothing runs and
    /// nothing is remembered as a refusal (the list decides from now on).
    pub fn block_pending_approval(&mut self) -> Result<Observation, AgentError> {
        let call = self.take_question()?;
        self.state.take_policy_events();
        self.state.block_held();
        let events = self.state.take_policy_events();
        let result = self.finish_action(&call, events);
        result.map_err(|mut error| {
            if let AgentError::NavigationBlocked { observation, .. } = &mut error {
                observation.notes.push(
                    "the person changed the allowed sites while this action waited for approval; it is outside them now"
                        .into(),
                );
            }
            error
        })
    }

    /// The action waiting for a person's answer (`ApproveMode::Ask`), as
    /// shown to them, e.g. "POST http://localhost:3000/signup".
    pub fn pending_approval(&self) -> Option<&str> {
        self.pending_approval.as_ref().map(|p| p.action.as_str())
    }

    /// The person answered. Approved: the held navigation runs now and the
    /// result is the observation the original action would have returned —
    /// or `approval_pending` again when the page it brought asks for one
    /// more (a form that submits itself on to another site): the same call
    /// waits on, for that answer. A `wait_for` goes on until what it waits
    /// for is there. Refused: `approval_denied` (and the refusal is
    /// remembered).
    ///
    /// `within`: the call can't take longer. An approved wait is handed back
    /// by then.
    pub fn answer(&mut self, approve: bool, within: Duration) -> Answered {
        self.answer_in(approve, within, false)
    }

    fn answer_in(&mut self, approve: bool, within: Duration, headless: bool) -> Answered {
        let mut call = match self.take_question() {
            Ok(call) => call,
            Err(error) => return Answered::done(Err(error)),
        };
        // What a wait waits for may have come under its card, and may go
        // away with the page now: the wait has succeeded all the same.
        self.wait_was_met = false;
        if let Some(wait) = &mut call.wait {
            wait.met = wait.met || self.condition_holds(&wait.condition);
            self.wait_was_met = wait.met;
        }
        self.state.take_policy_events();
        self.state.resolve_held(approve);
        // (A refusal ends the call: it asks nothing more.)
        self.state.can_ask = approve;
        let mut events = self.state.take_policy_events();
        self.approval_went_out = events
            .iter()
            .any(|e| e.decision == PolicyDecision::Approved);
        if self.approval_went_out
            && let Some(wait) = call.wait.take()
        {
            let page = self.settled_page();
            let mut wait = self.pending_wait(call, wait, page);
            wait.approved = true;
            wait.headless = headless;
            // As long as a call settles, right here: the page it brings may
            // be over in a few frames.
            let began = Instant::now();
            let result = self.settle_with(|browser| match browser.poll_wait(&mut wait) {
                Some(result) => Some(Some(result)),
                None => (began.elapsed() >= within).then_some(None),
            });
            return match result.flatten() {
                Some(result) => Answered::done(result),
                None => Answered::Waits(Box::new(wait)),
            };
        }
        self.settle();
        self.state.can_ask = false;
        if let Some(wait) = call.wait.take_if(|wait| wait.met) {
            self.drop_question();
            let page = self.settled_page();
            let wait = self.pending_wait(call, wait, page);
            let mut observation = self.finish_wait(&wait);
            let note = match approve {
                true => "what the person approved could not be sent any more",
                false => "the person refused what the page tried to send meanwhile",
            };
            observation.notes.push(note.into());
            return Answered::done(Ok(observation));
        }
        events.extend(self.state.take_policy_events());
        if refused(&events) {
            // The call's result, whatever the page asked next: what the
            // person approved may not have got through (a redirect to a
            // third site).
            self.drop_question();
        } else if self.state.held_action().is_some() {
            return Answered::done(Err(self.ask(call)));
        }
        Answered::done(self.finish_action(&call, events))
    }

    /// Replay only, before a wait's question is approved: the window ended
    /// that wait `time` after what was approved had landed.
    pub fn set_wait_time(&mut self, time: Duration) {
        let wait = self.pending_approval.as_mut();
        if let Some(wait) = wait.and_then(|pending| pending.call.wait.as_mut()) {
            wait.left = time;
        }
    }

    /// Replay only: a wait's question is up, and what it waited for came
    /// before the person answered. Let the page run until it is there.
    pub fn run_until_met(&mut self, limit: Duration) {
        let wait = self.pending_approval.as_ref();
        let Some(wait) = wait.and_then(|pending| pending.call.wait.clone()) else {
            return;
        };
        let until = self.state.js.clock_now_ms() + limit.as_millis() as u64;
        while self.state.js.clock_now_ms() < until && !self.condition_holds(&wait.condition) {
            self.pass_frame();
        }
    }

    /// Whether what a wait waits for was there when its question was last
    /// answered.
    pub fn wait_was_met(&self) -> bool {
        self.wait_was_met
    }

    /// `answer` without a window: a `wait_for` goes on in here.
    pub fn resolve_approval(&mut self, approve: bool) -> Result<Observation, AgentError> {
        match self.answer_in(approve, Duration::MAX, true) {
            Answered::Done(result) => *result,
            Answered::Waits(wait) => self.wait_on(*wait),
        }
    }

    /// Open the page the browser starts on (`--start-url`, a replay's), on
    /// nobody's behalf: what it asks on opening has no call to answer to,
    /// and no agent saw it.
    pub fn open_start_page(&mut self, url: &str) -> Result<(), AgentError> {
        let opened = self.navigate(url);
        self.drop_question();
        self.forget_reported();
        match opened {
            Ok(_) | Err(AgentError::ApprovalPending { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Whether what the person approved last was sent (its frame may have
    /// gone, or the site left the allowed ones).
    pub fn approval_went_out(&self) -> bool {
        self.approval_went_out
    }

    /// Forget what the agent was last shown, so the next result doesn't
    /// count earlier changes as the person's (e.g. after `--start-url`,
    /// which no agent saw).
    pub fn forget_reported(&mut self) {
        self.last_reported = None;
    }

    /// A password handoff begins (window mode): remember the page so the
    /// result can say what the person changed.
    pub fn begin_handoff(&mut self, field: NodeId) {
        self.begin_turn(TurnKind::Password(field), None);
    }

    // `call`: the agent's, when it was already under way.
    fn begin_turn(&mut self, kind: TurnKind, call: Option<Asking>) {
        let generation = self.state.document_generation();
        let moved = call.as_ref().is_some_and(|call| call.moved);
        // What changed since they got it — unless the page the agent knows
        // is gone by now: then since the call began.
        let (before, generation_before) = match call {
            Some(call) if call.generation_before != generation => {
                (call.before, call.generation_before)
            }
            _ => (self.full_snapshot(), generation),
        };
        self.person_turn = Some(PersonTurn {
            before,
            generation_before,
            generation,
            moved,
            kind,
        });
    }

    // The observation when the person ends their turn: settled, with the
    // `changed:` summary since it began (values stay hidden), and the
    // person-moved note if they loaded a new document. `None` if no turn.
    fn end_turn(&mut self) -> Option<(Observation, TurnKind, bool)> {
        let turn = self.person_turn.take()?;
        self.settle();
        let after = self.full_snapshot();
        let generation = self.state.document_generation();
        let new_document = generation != turn.generation_before;
        let moved = turn.moved || generation != turn.generation;
        let mut observation = self.report(&ObserveOptions::default(), moved);
        observation.changed = Some(Changes::between(&turn.before, &after, new_document));
        Some((observation, turn.kind, new_document))
    }

    /// The person chose "I'll do it myself" on the approval card (window
    /// mode). The held action is dropped — it never runs as the agent's —
    /// and recorded as the person's refusal (the caller forgets it again
    /// if they hand the step back done). Nothing is reported to the agent
    /// yet: `finish_take_over` does that, with what the person changed
    /// from here on. Returns the action, for the refusal memory.
    pub fn take_over(&mut self) -> Result<GatedAction, AgentError> {
        let call = self.take_question()?;
        let action = self.state.held_action().cloned();
        self.state.take_policy_events();
        self.state.resolve_held(false);
        self.state.take_policy_events();
        let action = action.ok_or(AgentError::NothingPending)?;
        self.begin_turn(TurnKind::TakeOver, Some(call));
        Ok(action)
    }

    /// The person ended a take-over: `done` = "I'm done — hand back",
    /// else "I won't do it". The observation now, with a `changed:`
    /// summary since they took it over and a note saying which.
    pub fn finish_take_over(&mut self, done: bool) -> Observation {
        let Some((mut observation, _, _)) = self.end_turn() else {
            return self.observe(&ObserveOptions::default());
        };
        observation.notes.push(if done {
            "the person did this step themselves in the window and handed control back to you"
                .into()
        } else {
            "the person took this step over, then chose not to do it".into()
        });
        observation
    }

    /// The person pressed "Forget this refusal" (window only — no MCP
    /// tool reaches this): asking for `action` again shows a new card.
    pub fn forget_refusal(&mut self, action: &GatedAction) -> bool {
        self.state.agent_policy.forget_denial(action)
    }

    /// The person says they're done: the observation now, with a
    /// `changed:` summary since `begin_handoff` (values stay hidden).
    pub fn finish_handoff(&mut self) -> Observation {
        let Some((mut observation, kind, new_document)) = self.end_turn() else {
            return self.observe(&ObserveOptions::default());
        };
        let TurnKind::Password(field) = kind else {
            return observation;
        };
        // (Sent from a frame, the page stays and the frame's document goes.)
        let new_document = new_document || self.scope(field).is_none();
        // Done doesn't prove anything was typed: say so when the field the
        // person was handed didn't change (and they didn't submit).
        let filled = observation
            .changed
            .as_ref()
            .is_some_and(|c| c.values_changed.iter().any(|c| c.id == field));
        observation.notes.push(if new_document {
            "the person filled in the field and submitted the form themselves".into()
        } else if filled {
            format!("the person typed into field {} and pressed Done", id_text(field))
        } else {
            format!(
                "the person pressed Done but field {} did not change — the password was probably not entered",
                id_text(field)
            )
        });
        observation
    }

    /// Replay only (`mb-mcp replay`): do what the person did during a
    /// recorded password handoff — click field `id` and type `text` as
    /// *human* input (`from_agent = false`), so the policy and the
    /// password rule see exactly what they saw when it was recorded.
    pub fn fill_as_person(&mut self, id: NodeId, text: &str) -> Result<(), AgentError> {
        self.target_rect(id, false)?;
        self.scroll_into_view(id);
        let rect = self.target_rect(id, false)?;
        let point = self.click_point(id, rect)?;
        let press = WindowInput {
            mouse_position: Some(point),
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..WindowInput::default()
        };
        self.human_frame(&press);
        self.human_frame(&WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        });
        self.human_frame(&WindowInput {
            typed: text.to_string(),
            mouse_position: Some(point),
            ..WindowInput::default()
        });
        self.settle();
        Ok(())
    }

    fn click_raw(&mut self, id: NodeId) -> Result<(), AgentError> {
        let point = match self.own_press_point(id) {
            Ok(point) => point,
            Err(refusal) => match self.label_press_point(id, &refusal) {
                Some(point) => point,
                None => return Err(refusal),
            },
        };
        // Move first so :hover lands, then press and release on their own
        // frames — the same edge/level sequence the window produces.
        self.frame(WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        });
        self.frame(WindowInput {
            mouse_position: Some(point),
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..WindowInput::default()
        });
        self.frame(WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        });
        Ok(())
    }

    // Where the agent's click on `id` lands: scrolled into view, its
    // in-view centre, refused when something else would take it.
    fn own_press_point(&mut self, id: NodeId) -> Result<(f32, f32), AgentError> {
        self.agent_target_rect(id)?;
        self.last_target = Some((self.state.document_generation(), id));
        self.scroll_into_view(id);
        let rect = self.agent_target_rect(id)?;
        let point = self.click_point(id, rect)?;
        self.refuse_if_intercepted(id, point)?;
        Ok(point)
    }

    /// Step 1c′ (docs/compat-round4.md, inserted part ②): the labels of a
    /// checkbox or radio whose own click was refused (`refusal`) that the
    /// agent could press instead — not hidden or inert, with a pressable
    /// box inside the viewport's width. Empty when `refusal` isn't a
    /// `NotInteractable` this applies to (never an inert control's).
    fn label_candidates(&mut self, id: NodeId, refusal: &AgentError) -> Vec<NodeId> {
        let AgentError::NotInteractable { reason, .. } = refusal else {
            return Vec::new();
        };
        if matches!(reason, Why::Inert | Why::NoFocus) {
            return Vec::new();
        }
        self.labels_of(id)
            .into_iter()
            .filter(|&label| self.reach_rect(label, true).is_ok())
            .collect()
    }

    // The in-view centre of the first label of `id` that can be pressed
    // (scrolled into view, not intercepted) — `None`: keep the refusal.
    fn label_press_point(&mut self, id: NodeId, refusal: &AgentError) -> Option<(f32, f32)> {
        for label in self.label_candidates(id, refusal) {
            if self.reach_rect(label, true).is_err() {
                continue;
            }
            self.scroll_into_view(label);
            let Ok(rect) = self.reach_rect(label, true) else {
                continue;
            };
            let Ok(point) = self.click_point(label, rect) else {
                continue;
            };
            if self.refuse_if_intercepted(label, point).is_ok() {
                self.last_target = Some((self.state.document_generation(), id));
                return Some(point);
            }
        }
        None
    }

    // -----------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------

    /// The document `id` is in — the page or a frame's — and its node there.
    fn scope(&self, id: NodeId) -> Option<(&BrowserState, NodeId)> {
        match split_id(id) {
            (0, node) => Some((&self.state, node)),
            (serial, node) => Some((self.state.frame_by_serial(serial)?, node)),
        }
    }

    /// `id`'s node still exists.
    fn is_there(&self, id: NodeId) -> bool {
        self.scope(id)
            .is_some_and(|(scope, node)| scope.parsed_document.borrow().get(node).is_some())
    }

    /// The labels of checkbox or radio `id`.
    fn labels_of(&self, id: NodeId) -> Vec<NodeId> {
        let serial = split_id(id).0;
        let Some((scope, node)) = self.scope(id) else {
            return Vec::new();
        };
        let Some(view) = scope.current_view() else {
            return Vec::new();
        };
        let document = scope.parsed_document.borrow();
        observation::labels_of_checkable(&document, &view.layout_root, node)
            .into_iter()
            .map(|label| id_in_frame(serial, label))
            .collect()
    }

    /// `rect` of the document with `serial`, where the page shows it: cut to
    /// each frame around it. `None`: nothing of it shows.
    fn rect_on_page(&self, serial: u32, rect: Rect) -> Option<Rect> {
        if serial == 0 {
            return Some(rect);
        }
        let scope = self.state.frame_by_serial(serial)?;
        let (owner, node) = self.state.frame_owner(serial)?;
        let around = self.scope(id_in_frame(owner, node))?.0;
        let (width, height) = scope.viewport();
        let inside = overlap(
            Rect {
                y: rect.y - scope.scroll_offset,
                ..rect
            },
            Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
        )?;
        let shown = view::transformed_bounds(inside, around.frame_matrix(node)?);
        let view = around.current_view()?;
        let port = reach::visible_rect_in(
            &view.layout_root,
            node,
            &view.clips,
            &view.scrolls,
            &around.frame_scroll(),
        )?
        .ok()?;
        self.rect_on_page(owner, overlap(shown, port)?)
    }

    // Was `id` listed in an observation of the document currently shown?
    fn is_issued(&self, id: NodeId) -> bool {
        self.state.document_generation() == self.issued_generation && self.issued.contains(&id)
    }

    /// The agent's target: [`Self::target_rect`] with the refusals a
    /// replayed person (`fill_as_person`) doesn't get.
    fn agent_target_rect(&mut self, id: NodeId) -> Result<Rect, AgentError> {
        self.target_rect(id, true)
    }

    /// `agent`: also refuse a hidden or inert element (compat round 4
    /// step 1a) — checked before the clip, like the reach categories.
    fn target_rect(&mut self, id: NodeId, agent: bool) -> Result<Rect, AgentError> {
        if !self.is_issued(id) {
            return Err(AgentError::StaleElement {
                id,
                page_changed: true,
                by_person: self.changed_by_person(),
            });
        }
        if !self.is_there(id) {
            return Err(AgentError::StaleElement {
                id,
                page_changed: false,
                by_person: self.changed_by_person(),
            });
        }
        self.reach_rect(id, agent)
            .map_err(|why| self.not_interactable(id, why))
    }

    /// The click target of any element, issued or not (a label in step
    /// 1c′): what of its box shows, or why it can't be pressed.
    fn reach_rect(&mut self, id: NodeId, agent: bool) -> Result<Rect, Why> {
        if self.state.current_view().is_none() {
            self.frame(WindowInput::default());
        }
        let (serial, node) = split_id(id);
        if serial != 0 {
            // First the frame itself.
            let (owner, frame) = self.state.frame_owner(serial).ok_or(Why::NotRendered)?;
            self.reach_rect(id_in_frame(owner, frame), agent)?;
        }
        let viewport = self.reach_viewport(serial);
        let (scope, id) = self.scope(id).ok_or(Why::NotRendered)?;
        debug_assert_eq!(id, node);
        let view = scope.current_view().ok_or(Why::NotRendered)?;
        // The layout box decides "rendered" and "zero size"; the click
        // target is what of it shows: page coordinates (transforms
        // applied) cut to its overflow clip — the hit test's own terms, so
        // the click can't land on whatever lies under a clipped element
        // (compat round 3 step 3b).
        let refusal = match find_rect(&view.layout_root, id) {
            Some(rect) if rect.width > 0.0 && rect.height > 0.0 => None,
            Some(_) => Some(Why::ZeroSize),
            None => Some(Why::NotRendered),
        }
        .or_else(|| {
            agent
                .then(|| match reach::concealment(&view.layout_root, id)? {
                    reach::Concealment::Hidden => Some(Why::Hidden),
                    reach::Concealment::Inert => Some(Why::Inert),
                })
                .flatten()
        });
        // What shows now, with the frame's element scrolling; clipped away
        // but shown by scrolling its containers (compat round 5 1c — the
        // click scrolls them, `overflow: hidden` ones too): where it will
        // be once scrolled.
        let visible = match refusal {
            Some(_) => None,
            None => match reach::visible_rect_in(
                &view.layout_root,
                id,
                &view.clips,
                &view.scrolls,
                &scope.frame_scroll(),
            ) {
                Some(Err(())) => match reach::click_scroll(
                    &view.layout_root,
                    &view.scrolls,
                    &view.clips,
                    &scope.frame_scroll(),
                    id,
                    scope.scroll_offset,
                    viewport,
                    view.document_height,
                ) {
                    Some(scrolled) => Some(Ok(scrolled.visible)),
                    None => Some(Err(())),
                },
                other => other,
            },
        };
        match (refusal, visible) {
            (Some(why), _) => Err(why),
            // Step 1c: nothing of it inside the viewport's width — the
            // engine can't scroll sideways, a person can't see it.
            (None, Some(Ok(rect))) => match reach::outside_viewport_x(rect, viewport) {
                Some(right) if agent => Err(Why::OutsideViewportX { right }),
                _ => Ok(rect),
            },
            (None, Some(Err(()))) => {
                let document = scope.parsed_document.borrow();
                Err(Why::Clipped(reach::clip_hint(
                    &document,
                    &view.layout_root,
                    id,
                )))
            }
            (None, None) => Err(Why::NotRendered),
        }
    }

    /// A `NotInteractable` for `id`, naming an issued label of a checkbox
    /// or radio (the checkbox hack's way in — docs/compat-round4.md N3).
    /// For an intercepted click, one outside the viewport or one to the
    /// side in a scrolling box (scrolled vertically only), also the
    /// target's link URL (page content) to `navigate` to.
    fn not_interactable(&self, id: NodeId, reason: Why) -> AgentError {
        let label = self
            .labels_of(id)
            .into_iter()
            .find(|&label| self.is_issued(label));
        let offers_link = matches!(
            reason,
            Why::Intercepted(_)
                | Why::OutsideViewportX { .. }
                | Why::Clipped(ClipHint::ScrollContainer)
        );
        let link = offers_link
            .then(|| self.link_url_of(id))
            .flatten()
            .map(|url| {
                let page = self.scope(id).and_then(|(s, _)| s.current_url.as_ref());
                Box::new(PageLink {
                    url,
                    origin: page.map(observation::origin_of),
                })
            });
        AgentError::NotInteractable {
            id,
            reason,
            label,
            link,
        }
    }

    /// Refuse a click at window `point` whose hit isn't `id` (or inside it,
    /// or its label): something else is on top there and would take it —
    /// WebDriver's "element click intercepted" (step 1b, N3).
    ///
    /// In a frame: first each `<iframe>` down to it must take the click,
    /// then the element in its document.
    fn refuse_if_intercepted(&self, id: NodeId, point: (f32, f32)) -> Result<(), AgentError> {
        let mut targets = vec![split_id(id)];
        while let Some(owner) = targets.last().and_then(|&(s, _)| self.state.frame_owner(s)) {
            targets.push(owner);
        }
        let mut point = point;
        for &(serial, target) in targets.iter().rev() {
            let Some((scope, _)) = self.scope(id_in_frame(serial, target)) else {
                return Ok(());
            };
            if let Some(by) = self.interceptor(scope, serial, target, point) {
                return Err(self.not_interactable(id, Why::Intercepted(Box::new(by))));
            }
            if (serial, target) != targets[0] {
                match scope.point_in_frame(target, point) {
                    Some(inside) => point = inside,
                    None => return Ok(()),
                }
            }
        }
        Ok(())
    }

    /// What takes a click at `point` of document `scope`'s window, when it
    /// isn't `target`.
    fn interceptor(
        &self,
        scope: &BrowserState,
        serial: u32,
        target: NodeId,
        point: (f32, f32),
    ) -> Option<Interceptor> {
        let view = scope.current_view()?;
        let input = WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        };
        let hit = view::compute_hovered_hit_scrolled(
            &input,
            &view.layout_root,
            &view.clips,
            &view.scrolls,
            &scope.frame_scroll(),
            scope.scroll_offset,
        )
        .and_then(|hit| hit.node_id);
        let document = scope.parsed_document.borrow();
        if hit.is_some_and(|hit| reach::hit_reaches(&document, hit, target)) {
            return None;
        }
        let (acting, tag) = match hit {
            Some(hit) => {
                let listeners = scope.js.nodes_with_listener("click");
                observation::acting_element_at(&document, &view.layout_root, &listeners, hit)
            }
            None => (None, String::new()),
        };
        Some(Interceptor {
            id: acting
                .as_ref()
                .map(|(node, _, _)| id_in_frame(serial, *node))
                .filter(|&node| self.is_issued(node)),
            role: acting.as_ref().map(|(_, role, _)| *role),
            name: acting.map(|(_, _, name)| name).unwrap_or_default(),
            tag,
            origin: scope.current_url.as_ref().map(observation::origin_of),
        })
    }

    /// The URL the link at or around `id` would load — its nearest
    /// `<a href>`/`<area href>`, resolved against the page — when that is an
    /// http(s) URL `navigate` accepts (no `javascript:`, `mailto:`, …).
    fn link_url_of(&self, id: NodeId) -> Option<String> {
        let (scope, id) = self.scope(id)?;
        let document = scope.parsed_document.borrow();
        // Up the flat tree (4a): slotted text inside a shadow `<a>`.
        let href = std::iter::successors(Some(id), |&n| document.flat_parent(n)).find_map(|n| {
            let element = document.element_data(n)?;
            matches!(element.tag_name.as_str(), "a" | "area")
                .then(|| element.attributes.get("href"))
                .flatten()
                .cloned()
        })?;
        let resolved = match &scope.current_url {
            Some(base) => base.resolve(href.trim()).ok()?,
            None => Url::parse(href.trim()).ok()?,
        }
        .to_string();
        Url::parse(&resolved).is_ok().then_some(resolved)
    }

    // Bring `id` into view the way the click does (compat round 5 1c,
    // D4): its scroll containers — `overflow: hidden` ones too — by the
    // shared plan, then the page, centred (Puppeteer / Playwright), all as
    // one frame of exact scroll moves (`reach::click_scroll` — what the
    // probe's ②s measures). Not a wheel: the pointer stays and no inner
    // box catches it. Vertical only.
    //
    // In a frame: its own document first, then the one around it — by where
    // that puts the element, not the whole (maybe very tall) frame.
    fn scroll_into_view(&mut self, id: NodeId) {
        let (serial, _) = split_id(id);
        self.scroll_document(id, None);
        let mut inner = serial;
        while let Some((owner, frame)) = self.state.frame_owner(inner) {
            let rect = self
                .scope(id)
                .and_then(|(scope, node)| {
                    let view = scope.current_view()?;
                    reach::visible_rect_in(
                        &view.layout_root,
                        node,
                        &view.clips,
                        &view.scrolls,
                        &scope.frame_scroll(),
                    )?
                    .ok()
                })
                .map(|rect| (serial, rect));
            self.scroll_document(id_in_frame(owner, frame), rect);
            inner = owner;
        }
    }

    /// Scroll the document `id` is in to `id`. `inside`: `id` is an
    /// `<iframe>`, and what has to come into view is this rect of the
    /// document with that serial, somewhere in it.
    fn scroll_document(&mut self, id: NodeId, inside: Option<(u32, Rect)>) {
        let (frame, _) = split_id(id);
        let viewport = self.reach_viewport(frame);
        let Some((scope, node)) = self.scope(id) else {
            return;
        };
        let Some(view) = scope.current_view() else {
            return;
        };
        let (steps, page) = if let Some((serial, rect)) = inside {
            // The containers around the frame, to where the rect is in it …
            let Some(shown) = self.rect_in_document(serial, frame, rect) else {
                return;
            };
            let (dx, dy) = scope.frame_scroll().box_shift(&view.scrolls, node);
            let plan = view::scroll_plan_from(
                &view.scrolls,
                &view.clips,
                &scope.frame_scroll(),
                node,
                Rect {
                    x: shown.x + dx,
                    y: shown.y + dy,
                    ..shown
                },
                view::ScrollAlign::CentreIfNeeded,
            );
            (plan.steps, None)
        } else {
            let scrolled = reach::click_scroll(
                &view.layout_root,
                &view.scrolls,
                &view.clips,
                &scope.frame_scroll(),
                node,
                scope.scroll_offset,
                viewport,
                view.document_height,
            );
            let Some(scrolled) = scrolled else {
                return;
            };
            (scrolled.steps, Some(scrolled.page))
        };
        let mut moves: Vec<ScrollMove> = steps
            .into_iter()
            .map(|(container, y)| ScrollMove {
                frame,
                target: ScrollMoveTarget::Box(container),
                y,
            })
            .collect();
        let page = match (page, inside) {
            (Some(page), _) => Some(page),
            // … then this document, to where that put it.
            (None, Some((serial, rect))) => {
                self.send_scroll(std::mem::take(&mut moves));
                let scroll = self.scope(id).map(|(scope, _)| scope.scroll_offset);
                self.rect_in_document(serial, frame, rect)
                    .zip(scroll)
                    .map(|(rect, scroll)| {
                        reach::scroll_for_click(rect, scroll, viewport, view.document_height)
                    })
            }
            (None, None) => None,
        };
        if let Some(page) = page
            && self.scope(id).is_some_and(|(s, _)| s.scroll_offset != page)
        {
            moves.push(ScrollMove {
                frame,
                target: ScrollMoveTarget::Viewport,
                y: page,
            });
        }
        self.send_scroll(moves);
    }

    fn send_scroll(&mut self, moves: Vec<ScrollMove>) {
        if moves.is_empty() {
            return;
        }
        let generation = self.state.document_generation();
        self.frame(WindowInput {
            scroll_moves: moves,
            scroll_moves_generation: generation,
            ..WindowInput::default()
        });
    }

    /// `rect` of the document with `serial` in the coordinates of the
    /// document with `around`, a frame or the page it is in.
    fn rect_in_document(&self, serial: u32, around: u32, rect: Rect) -> Option<Rect> {
        if serial == around {
            return Some(rect);
        }
        let scope = self.state.frame_by_serial(serial)?;
        let (owner, node) = self.state.frame_owner(serial)?;
        let matrix = self.scope(id_in_frame(owner, node))?.0.frame_matrix(node)?;
        let inside = Rect {
            y: rect.y - scope.scroll_offset,
            ..rect
        };
        self.rect_in_document(owner, around, view::transformed_bounds(inside, matrix))
    }

    // Window coordinates of the press: WebDriver's in-view centre — the
    // middle of the box's part inside the viewport on both axes (step 1c).
    // The agent never gets here without a horizontal overlap (refused in
    // `target_rect`); the person path falls back to the box centre.
    // `rect` is in `id`'s document; refused when the frames around it show
    // none of it (one that doesn't scroll, a box that clips it).
    fn click_point(&self, id: NodeId, rect: Rect) -> Result<(f32, f32), AgentError> {
        let (serial, _) = split_id(id);
        let Some(rect) = self.rect_on_page(serial, rect) else {
            return Err(self.not_interactable(id, Why::Clipped(ClipHint::Other)));
        };
        Ok(reach::press_point(
            rect,
            self.state.scroll_offset,
            self.reach_viewport(0),
        ))
    }

    /// The viewport of the document with `serial` (0 = the page).
    fn reach_viewport(&self, serial: u32) -> reach::Viewport {
        let (width, height) = match self.state.frame_by_serial(serial) {
            Some(frame) if serial != 0 => frame.viewport(),
            _ => (
                self.config.viewport_width as f32,
                self.config.viewport_height as f32,
            ),
        };
        reach::Viewport { width, height }
    }

    fn may_type_password(&self) -> bool {
        self.config.approve == ApproveMode::Auto
            && self
                .state
                .current_url
                .as_ref()
                .is_some_and(|url| is_local_dev_host(&url.host))
    }

    fn frame(&mut self, mut input: WindowInput) {
        input.from_agent = true;
        // The agent's pointer stays where it last went (1b): a frame that
        // moves it updates it, every other frame carries it.
        match input.mouse_position {
            Some(point) => self.pointer = Some(point),
            None => input.mouse_position = self.pointer,
        }
        let width = self.config.viewport_width;
        let height = self.config.viewport_height + CHROME_HEIGHT as usize;
        let _ = self.state.display_list(width, height, &input);
    }

    fn revision(&self) -> u64 {
        self.state.parsed_document.borrow().revision()
    }

    /// Run frames until the page is quiet (docs/concept.md "settle"): no
    /// navigation in flight, no timer due within `TIMER_HORIZON_MS`, and
    /// the DOM revision unchanged for `QUIET_FRAMES` frames in a row.
    /// Returns false when the frame or wall-clock budget ran out first.
    ///
    /// Frames spent waiting on the load thread don't count against the
    /// frame budget: that wait is real network time, which only the wall
    /// clock (`settle_timeout`) may cut short. Counting them made any page
    /// slower than ~1.5 s look blank (compat round 3 corpus).
    pub fn settle(&mut self) -> bool {
        self.settle_with(|_| None::<()>);
        self.last_settled == Some(true)
    }

    // `settle`, unless `each` has something to say after a frame.
    fn settle_with<T>(&mut self, mut each: impl FnMut(&mut Self) -> Option<T>) -> Option<T> {
        let started = Instant::now();
        let mut quiet = 0;
        let mut frames = 0;
        let mut last_revision = self.revision();
        let mut last_url = self.state.current_url.clone();
        while frames < MAX_SETTLE_FRAMES {
            if let Some(clock) = &self.clock {
                clock.advance(FRAME_MS);
            }
            self.frame(WindowInput::default());
            let said = each(self);
            if said.is_some() {
                self.last_settled = Some(false);
                return said;
            }

            let navigating = self.state.has_pending_navigation();
            if !navigating {
                frames += 1;
            }
            // A ResizeObserver observation not yet checked, or a delivery
            // whose callback may change a size (compat round 6 2b), keeps
            // the page busy like a near timer.
            let timer_soon = self.state.js.next_timer_deadline().is_some_and(|deadline| {
                deadline.saturating_sub(self.state.js.clock_now_ms()) <= TIMER_HORIZON_MS
            }) || self.state.js.has_pending_resize_observations();
            let revision = self.revision();
            let url = self.state.current_url.clone();
            let unchanged = revision == last_revision && url == last_url;
            last_revision = revision;
            last_url = url;

            if !navigating && !timer_soon && unchanged {
                quiet += 1;
                if quiet >= QUIET_FRAMES {
                    self.last_settled = Some(true);
                    return None;
                }
            } else {
                quiet = 0;
            }
            if started.elapsed() > self.config.settle_timeout {
                break;
            }
            if navigating {
                // The load runs on a worker thread in real time.
                std::thread::sleep(Duration::from_millis(2));
            } else if self.clock.is_none() {
                std::thread::sleep(Duration::from_millis(FRAME_MS));
            }
        }
        self.last_settled = Some(false);
        None
    }
}

/// Hosts where an agent may type test credentials (docs/concept.md
/// "자격증명 규칙"): loopback and the reserved `.localhost` / `.test` names.
fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let width = (a.x + a.width).min(b.x + b.width) - x;
    let height = (a.y + a.height).min(b.y + b.height) - y;
    (width > 0.0 && height > 0.0).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

pub fn is_local_dev_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host == "127.0.0.1"
        || host == "::1"
        || host.ends_with(".localhost")
        || host.ends_with(".test")
}

#[cfg(test)]
mod tests {
    use super::is_local_dev_host;

    #[test]
    fn local_dev_hosts() {
        for host in [
            "localhost",
            "127.0.0.1",
            "[::1]",
            "app.localhost",
            "shop.test",
        ] {
            assert!(is_local_dev_host(host), "{host}");
        }
        for host in [
            "example.com",
            "localhost.evil.com",
            "test.example",
            "10.0.0.1",
        ] {
            assert!(!is_local_dev_host(host), "{host}");
        }
    }
}
