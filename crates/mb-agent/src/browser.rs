// `AgentBrowser`: a `BrowserState` driven by an agent (docs/concept.md
// "행동"). Every action becomes synthetic `WindowInput` frames tagged
// `from_agent`, fed through the same `display_list` loop a person's input
// takes — no DOM shortcuts (AGENTS.md "Agent-track Rules"). After each
// action the page is settled and a fresh observation is returned.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, Instant};

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::dom::NodeId;
use mb_page::input::{ScrollMove, ScrollMoveTarget, WindowInput};
use mb_page::js::{ConsoleMessage, DialogRecord, FixedClock};
use mb_page::layout::Rect;
use mb_page::net::Url;
use mb_page::render::{field_display_value, mask_text, rasterize};
use mb_page::state::policy::{ApproveMode, GatedAction, GatedKind, PolicyDecision, PolicyEvent};
use mb_page::state::{
    AgentTabInfo, BrowserState, ByPerson, CRASHED, GoneTab, MAX_FONT_ROUNDS, MESSAGE_HOPS, MovedBy,
    Session, discard,
};
use mb_page::view;

use crate::error::{AgentError, CallWas};
use crate::error::{ClipHint, Interceptor, NotInteractableReason as Why, PageLink};
use crate::frames::{id_in_frame, id_text, observe_frames, split_id};
use crate::index::find_rect;
use crate::observation::{
    self, Changes, Observation, ObserveInput, ObserveOptions, Scope, StartTab, StartTabs, TabLine,
    TabPage, observe,
};
use crate::reach;
use crate::window::AgentTabs;

/// Virtual-clock step per frame (≈60 fps).
const FRAME_MS: u64 = 16;
/// Consecutive quiet frames that count as "settled".
const QUIET_FRAMES: usize = 2;
/// A timer due within this many ms still counts as pending work; a timer
/// further out (clock, polling interval) doesn't hold up settling.
const TIMER_HORIZON_MS: u64 = 50;
/// Upper bound on frames per settle, on top of the wall-clock timeout.
const MAX_SETTLE_FRAMES: usize = 600;
/// How often what pages tell each other may go one way in a settle: there and
/// back 64 times.
const MAX_SETTLE_HOPS: usize = 8 * MESSAGE_HOPS;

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
    /// The page in the tab the agent works in (`window.rs`).
    pub(crate) state: AgentTabs,
    /// Which tab that was when this browser last looked ([`Self::follow`]).
    pub(crate) tab: u32,
    /// The call that runs a page now, if one does.
    call: Option<RunningCall>,
    /// How often the pages heard each other since a [`Self::settle`] began.
    hops: usize,
    /// The page's questions can be put to the person: a call waits for it.
    asking: bool,
    /// In a window: the pages wait for what they ask for.
    blocking: bool,
    /// What the pages of the tabs were told of those two and of asking with no
    /// call running, which of them has a card, which run, and which there were.
    told: Option<Told>,
    asks_only: Option<Vec<String>>,
    pub(crate) config: AgentConfig,
    /// In a window a person watches, with tabs of theirs beside this one.
    pub(crate) windowed: bool,
    clock: Option<FixedClock>,
    last_settled: Option<bool>,
    // The document that was about.
    settled_generation: u64,
    // Ids handed out in observations of the current document, and which
    // document that was. NodeIds restart at zero in every new document, so
    // an id is only accepted if this page's observations listed it.
    issued_generation: u64,
    /// The tabs a call of the agent's came to where the person had been, with
    /// another page, or one on its way: until it is told.
    theirs: Vec<(u32, Theirs)>,
    refused_in: Vec<u32>,
    dropped_in: Vec<u32>,
    issued: BTreeSet<NodeId>,
    // Element the last click/type aimed at, with the document it was on —
    // for the observation window's highlight.
    last_target: Option<(u64, NodeId)>,
    // Ask mode: an action waiting for the person watching.
    pub(crate) pending_approval: Option<PendingApproval>,
    // The same with no call running (`set_between_calls`).
    pub(crate) asked_alone: Option<AskedAlone>,
    between_calls: bool,
    /// [`Self::typed_a_secret`].
    typed_a_secret: bool,
    approval_went_out: bool,
    // Why the running action stopped halfway (`cut_short`).
    cut: Option<&'static str>,
    // Whether the page had a question at the last `poll_wait`.
    had_question: bool,
    /// For how many frames a wait whose tab closed itself goes on.
    last_words: u8,
    // The page of the last observation handed out, for each tab.
    pub(crate) reported: BTreeMap<u32, PageKey>,
    // The tab of the last one the agent got.
    shown_in: Option<u32>,
    // What was on its way is in, or was waited for long enough, and no frame
    // came since.
    pub(crate) caught_up: bool,
    // The `--start-url` page opens: its result goes to no one.
    nobody_sees: bool,
    // Notes for the next observation the agent gets (`drop_events`).
    untold: Vec<String>,
    // Those of observations that the agent may not have got yet.
    in_flight: Vec<String>,
    // A step handed to the person (window mode): a password field, or an
    // action they chose to do themselves. Holds the page when they got it.
    pub(crate) person_turn: Option<PersonTurn>,
    // The window's one pointer (compat round 5 1b, D5): where the agent
    // last pressed or hovered — every agent frame and screenshot carries
    // it, so `:hover` and the page's pointer state stay like a mouse left
    // in place. The person's frames take it over when they move or press
    // (last mover wins); `navigate` / `back` / `forward` drop it.
    pub(crate) pointer: Option<(f32, f32)>,
    // The person's window position in their last frame, to tell a move.
    pub(crate) person_pointer: Option<(f32, f32)>,
}

/// The most bytes of a `window.name` that a recording has. Some pages keep all
/// they know in it.
const MAX_WINDOW_NAME: usize = 200;

/// (`AgentBrowser::told`.)
type Told = ([bool; 3], Option<u32>, Vec<u32>, Vec<u32>);

/// What the person had done to a tab as a call of the agent's came to it.
#[derive(Clone, Copy)]
enum Theirs {
    /// Brought this document there.
    There(u64),
    /// Sent it on.
    Coming,
}

/// What the agent's action goes to, and where that leads.
struct RunningCall {
    /// The tab its input goes to, that of the question the person answered in
    /// the middle of it, and those a page of its told something.
    starts: Vec<u32>,
    /// Those, the ones that were in use since, and any they sent somewhere.
    went: Vec<u32>,
    /// And the last of these alone, with the page they had until then: `None`
    /// for a new one.
    sent: Vec<(u32, Option<PageKey>)>,
    /// It is the answer to a card of no call: a page's own doing.
    alone: bool,
    /// The documents the person had brought to those it starts in, which the
    /// agent was not told of.
    theirs: Vec<(u32, u64)>,
    /// The documents in those as it began.
    began: Vec<(u32, u64)>,
}

/// The page when a step was handed to the person, so the agent's result
/// can say what they changed.
pub(crate) struct PersonTurn {
    // Where.
    tab: u32,
    // The tab it goes on in, if they left that to answer another card.
    left_in: Option<u32>,
    // How the agent's call had come there from another one.
    note: Option<String>,
    // What else there is to tell of that call.
    what_else: Vec<String>,
    // What there was before, and in which tab.
    before: Observation,
    tab_before: u32,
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
    /// Whether they had sent it on the page themselves before.
    TakeOver(GatedAction, bool),
}

/// An agent action held for approval, with what's needed to report its
/// outcome later. There is one exactly while the page holds a navigation
/// (`BrowserState::held_action`): that one, as the card shows it.
pub(crate) struct PendingApproval {
    call: Asking,
    // The tab whose page holds it.
    pub(crate) tab: u32,
    action: String,
    // The page the card came up on (`None`: another one was on its way).
    page: Option<PageKey>,
}

/// The same for what a page tried between two calls of the agent's.
pub(crate) struct AskedAlone {
    pub(crate) tab: u32,
    action: String,
    // The tab of the step the person had then.
    step: Option<u32>,
}

/// The engine panicked in a page of the agent's that no call ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabCrash {
    /// ([`AgentBrowser::tab`].)
    pub tab: u32,
    /// What a call waits for the person's answer to is over with it.
    pub ends_question: bool,
    /// They had sent that themselves on the page.
    pub was_sent: bool,
}

/// Why nobody has to answer a question any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionGone {
    /// Its page is another one now.
    PageLeft,
    /// The same, and the person sent what it is about on the page themselves.
    Sent,
    TabClosed,
}

const REFUSED_BY: &str = "(by the person or the approval mode, or outside the allowed sites)";

// (Not what was refused before: that was told then.)
fn refused_now(event: &PolicyEvent) -> bool {
    kept_back(event) && event.decision != PolicyDecision::Denied { remembered: true }
}

const SENT_THEMSELVES: &str =
    "the person sent what waited for their approval themselves, on the page: do not send it again";

// An answered question ends a wait, too: with what it waited for (`there`),
// or without. The agent waits again when it still wants to.
fn finish_asking(
    call: &Asking,
    there: bool,
    result: Result<Observation, AgentError>,
    notes: Vec<String>,
) -> Result<Observation, AgentError> {
    if call.wait.is_none() {
        return result;
    }
    let mut observation = match result {
        Ok(observation) => Box::new(observation),
        Err(
            AgentError::ApprovalDenied { observation, .. }
            | AgentError::NavigationBlocked { observation, .. },
        ) if there => observation,
        Err(error) => return Err(error),
    };
    observation.notes.extend(notes);
    match there {
        true => Ok(*observation),
        false => Err(AgentError::WaitInterrupted { observation }),
    }
}

// Refused, or outside the allowed sites.
fn kept_back(event: &PolicyEvent) -> bool {
    matches!(
        event.decision,
        PolicyDecision::Denied { .. } | PolicyDecision::Blocked
    )
}

/// (document generation, URL): which page it is.
type PageKey = (u64, Option<String>);

/// The agent call a question belongs to.
#[derive(Debug, Clone)]
struct Asking {
    // The tab it started in, and the last one the agent had opened by then.
    tab: u32,
    last_tab: u32,
    before: Observation,
    generation_before: u64,
    // The person had changed the page before this call started (a
    // `wait_for`: or while it waited).
    moved: bool,
    // A `wait_for`: what it waits for.
    wait: Option<WaitCondition>,
    // The tab it had come to as it asked, and the page there.
    came_to: Option<(u32, PageKey)>,
    // An action: another navigation of it was refused with no question.
    refused: bool,
    // An action that was not done to its end, and why.
    cut: Option<&'static str>,
}

impl Asking {
    // What is to be told of the action besides its question.
    fn what_else(&self) -> Vec<String> {
        let refused = "another navigation of this action was refused (refused before, or outside the allowed sites)";
        let refused = self.refused.then_some(refused);
        let notes = self.cut.into_iter().chain(refused);
        notes.map(String::from).collect()
    }
}

/// `action`, as [`describe_action`] has it, for the agent before the person
/// has answered: a query may hold what they typed (a password).
pub fn without_query(action: &str) -> &str {
    action.split(['?', '#']).next().unwrap_or_default()
}

// What the password fields of `page` and its frames show in plain.
fn shown_secrets(page: &BrowserState, out: &mut HashSet<String>) {
    let document = page.parsed_document.borrow();
    let secret = document.elements().filter(|element| element.is_secret());
    out.extend(secret.filter_map(field_display_value));
    for frame in page.frames().filter_map(|frame| frame.page) {
        shown_secrets(frame, out);
    }
}

/// "POST http://…/signup" / "Navigation to http://…" — browser-computed.
fn describe_action(action: &mb_page::state::policy::GatedAction, session: &Session) -> String {
    let target = session.hide_secrets(&action.target.to_string());
    match action.kind {
        GatedKind::Submit => format!("{} {target}", action.method),
        GatedKind::Navigate => format!("Navigation to {target}"),
    }
}

/// A `wait_for` in progress in the observation window: `poll_wait`
/// checks it once per frame, so the window keeps drawing and taking the
/// person's input while the agent waits.
#[derive(Debug, Clone)]
pub struct PendingWait {
    call: Asking,
    condition: WaitCondition,
    started: Instant,
    timeout: Duration,
}

impl PendingWait {
    pub fn condition(&self) -> &WaitCondition {
        &self.condition
    }

    /// When the agent's call began.
    pub fn started(&self) -> Instant {
        self.started
    }

    /// Time left before `wait_timeout`.
    pub fn remaining(&self) -> Duration {
        self.timeout.saturating_sub(self.started.elapsed())
    }

    /// The whole `wait_timeout`, for a progress bar (display only).
    pub fn timeout(&self) -> Duration {
        self.timeout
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
        let clock = (config.clock == ClockMode::Virtual).then(|| FixedClock::from_millis(0));
        let state = AgentTabs::new(&config, clock.clone());
        let mut browser = Self {
            tab: state.used(),
            state,
            call: None,
            hops: 0,
            asking: true,
            blocking: false,
            told: None,
            asks_only: None,
            config,
            clock,
            last_settled: None,
            settled_generation: 0,
            windowed: false,
            issued_generation: 0,
            theirs: Vec::new(),
            refused_in: Vec::new(),
            dropped_in: Vec::new(),
            issued: BTreeSet::new(),
            last_target: None,
            pending_approval: None,
            asked_alone: None,
            between_calls: false,
            typed_a_secret: false,
            approval_went_out: false,
            had_question: false,
            last_words: 0,
            cut: None,
            reported: BTreeMap::new(),
            shown_in: None,
            caught_up: false,
            nobody_sees: false,
            untold: Vec::new(),
            in_flight: Vec::new(),
            person_turn: None,
            pointer: None,
            person_pointer: None,
        };
        browser.settle();
        // From here on only while a call of the agent's runs.
        browser.set_asking(false);
        browser
    }

    /// The document the ids handed out last are of (its generation).
    pub fn ids_document(&self) -> u64 {
        self.issued_generation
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

    /// The page the agent knew is gone, and whatever it was about.
    pub(crate) fn forget_page(&mut self) {
        self.last_settled = None;
        self.issued.clear();
        self.last_target = None;
        self.pending_approval = None;
        self.approval_went_out = false;
        self.had_question = false;
        self.reported.remove(&self.tab);
        self.caught_up = false;
        self.person_turn = None;
        self.pointer = None;
    }

    // While a call of the agent's runs in a window, its page waits for what it
    // asks for, as it always does without one.
    fn waiting<R>(&mut self, call: impl FnOnce(&mut Self) -> R) -> R {
        if !self.windowed {
            return call(self);
        }
        self.blocking = true;
        self.tell_pages();
        let result = call(self);
        self.blocking = false;
        self.tell_pages();
        result
    }

    // The same for what comes in when the call has nothing to do with it (it is
    // over, or not begun): what a page tries by itself then is no call's.
    fn between<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        let between = std::mem::replace(&mut self.between_calls, self.windowed);
        self.tell_pages();
        let result = self.waiting(work);
        self.set_between_calls(between);
        result
    }

    // The pages' questions are for someone, or no more.
    pub(crate) fn set_asking(&mut self, asking: bool) {
        self.asking = asking;
        self.tell_pages();
    }

    /// Only the pages a call runs ask, and wait for what they load.
    fn tell_pages(&mut self) {
        let tabs = self.state.0.agent_tabs();
        let running = self.running();
        let there = tabs.iter().map(|tab| tab.id).collect();
        // (One question at a time, but not after one an answer changes nothing of.
        // Under a wait the others' cards come up once it is over.)
        let card = self.asked_tab().filter(|_| self.between_calls);
        let asked = card.and_then(|tab| self.state.0.agents_page(tab));
        let over = asked.is_none_or(BrowserState::held_is_over);
        let alone = self.between_calls && over;
        let now = ([self.asking, self.blocking, alone], card, running, there);
        if self.told.as_ref() == Some(&now) {
            return;
        }
        for tab in tabs {
            let runs = now.2.contains(&tab.id);
            if let Some(page) = self.state.0.agents_page_mut(tab.id) {
                page.has_card = card == Some(tab.id);
                let alone = alone && (!page.has_card || page.asked_before());
                page.asks_alone = alone && !(self.asking && runs);
                page.can_ask = page.asks_alone || (self.asking && runs);
                page.asks_only.clone_from(&self.asks_only);
                if self.windowed {
                    page.set_waits(self.blocking && runs);
                }
            }
        }
        self.told = Some(now);
    }

    /// In a window, no call of the agent's runs from here on, or one does. What
    /// its pages try by themselves meanwhile becomes a question of its own
    /// ([`Self::ask_alone`]).
    pub fn set_between_calls(&mut self, between: bool) {
        self.between_calls = between && self.windowed;
        self.tell_pages();
    }

    pub(crate) fn forget_told(&mut self) {
        self.told = None;
        self.tell_pages();
    }

    // The tab in use, and those behind it that the running action is about.
    fn running(&self) -> Vec<u32> {
        let used = self.state.used();
        let starts = self
            .call
            .iter()
            .flat_map(|call| call.starts.iter().copied());
        let behind =
            starts.filter(|start| *start != used && self.state.0.agents_page(*start).is_some());
        std::iter::once(used).chain(behind).collect()
    }

    /// The agent works in whatever tab of its the window shows. Another one
    /// than before is another page: what was known of that is not of this.
    pub(crate) fn follow(&mut self) {
        let used = self.state.used();
        if used != self.tab {
            self.tab = used;
            self.pointer = self.person_pointer.filter(|_| self.windowed);
            self.last_settled = None;
            self.caught_up = false;
            if let Some(turn) = &mut self.person_turn {
                turn.left_in.take_if(|step| *step == used);
            }
            // (Not what this call did to it: what it was refused is nothing.)
            let own = self.call.as_ref().is_none_or(|call| {
                let sent = call.sent.iter().any(|(sent, _)| *sent == used);
                call.starts.contains(&used)
                    || self.brought(used)
                    || call.went.contains(&used) && !sent
            });
            if !own {
                self.note_theirs(self.changed_by_person());
            }
            if let Some(call) = &mut self.call
                && !call.went.contains(&used)
            {
                call.went.push(used);
            }
        }
        self.tell_pages();
    }

    // What the running pages asked of the tabs is done.
    fn serve_tabs(&mut self) {
        let size = self.window_size();
        for tab in self.running() {
            let tabs = self.state.0.agent_tabs().into_iter();
            let had: Vec<_> = tabs.map(|tab| (tab.id, self.key_of(tab.id))).collect();
            let sent = self.state.0.serve_agent(tab, size);
            if let Some(call) = &mut self.call {
                let had = |tab: &u32| had.iter().find(|(had, _)| had == tab);
                let with = |tab: &u32| (*tab, had(tab).map(|(_, page)| page.clone()));
                call.sent.extend(sent.iter().map(with));
                let own = if call.alone { &[] } else { &sent[..] };
                for tab in own {
                    let there = self.brought(*tab);
                    self.on_page(*tab, |page| page.note_call(there));
                }
            }
            if let Some(call) = &mut self.call {
                // (What becomes of that is the call's doing, too.)
                let new = sent.into_iter().filter(|tab| !call.went.contains(tab));
                let new: Vec<u32> = new.collect();
                call.went.extend(new);
            }
        }
        self.follow();
    }

    // What a page of the call's said to another tab runs that for it: what comes
    // of it there is the call's, too.
    fn take_up_hearers(&mut self) {
        let Some(call) = &mut self.call else {
            return;
        };
        let new = self.state.0.agents_told_by(&call.went);
        let new = new.into_iter().filter(|tab| !call.starts.contains(tab));
        let new: Vec<u32> = new.collect();
        if new.is_empty() {
            return;
        }
        // (What was done there before is not.)
        for tab in &new {
            let now = self.key_of(*tab);
            self.on_page(*tab, BrowserState::note_sent_before);
            if let Some(call) = &mut self.call {
                call.began.push((*tab, now.0));
            }
            let page = self.state.0.agents_page(*tab);
            let told = self.reported.get(tab).is_none_or(|told| *told == now);
            let (Some(page), Some(call)) = (page.filter(|_| !told), &mut self.call) else {
                continue;
            };
            match page.moved_by {
                MovedBy::Person => {
                    call.theirs.push((*tab, now.0));
                    self.theirs.push((*tab, Theirs::There(now.0)));
                }
                MovedBy::Script => {
                    self.on_page(*tab, |page| page.came_unsaid = true);
                }
                MovedBy::Call => {}
            }
        }
        if let Some(call) = &mut self.call {
            call.went.extend(&new);
            call.starts.extend(new);
        }
        self.tell_pages();
    }

    // An action is about these tabs, whatever tab comes up meanwhile.
    fn begin_call(&mut self, mut starts: Vec<u32>) {
        starts.dedup();
        self.refused_in.clear();
        self.dropped_in.clear();
        let mut went = starts.clone();
        if !went.contains(&self.tab) {
            went.push(self.tab);
        }
        let theirs = starts.iter().filter_map(|start| {
            let by_person = self.state.0.agents_page(*start)?.moved_by == MovedBy::Person;
            let now = self.key_of(*start);
            let told = self.reported.get(start)? == &now;
            (by_person && !told).then_some((*start, now.0))
        });
        let began = starts.iter().map(|start| (*start, self.key_of(*start).0));
        self.call = Some(RunningCall {
            theirs: theirs.collect(),
            began: began.collect(),
            starts,
            went,
            sent: Vec::new(),
            alone: false,
        });
        self.tell_pages();
    }

    // (A panic ended it.)
    pub(crate) fn end_running(&mut self) {
        self.call = None;
        self.blocking = false;
        self.asking = false;
        self.nobody_sees = false;
    }

    // Those from before it are of no more use, but for what a page behind the
    // agent was refused since its last result: the next one that shows a page
    // tells of that. So of one that it was not shown: the popup that was in
    // front of it told it something and closed.
    fn drop_events(&mut self) {
        let tabs = self.state.0.agent_tabs();
        let mut notes = Vec::new();
        let refused = refused_now;
        for tab in tabs {
            let page = self.state.0.agents_page(tab.id);
            let unseen = page.is_some_and(BrowserState::was_refused_unseen);
            let events = self.state.0.take_agent_events(tab.id);
            let shown = tab.used && self.shown_in.is_none_or(|shown| shown == tab.id);
            if unseen || (!shown && events.iter().any(refused)) {
                notes.push(format!(
                    "since your last result a navigation in tab t{} was refused {REFUSED_BY}",
                    tab.number
                ));
            }
        }
        // (A tab that was opened for that navigation goes with it.)
        let gone = self.state.0.take_gone_events().into_iter();
        self.state.0.drop_agent_events();
        let mut gone: Vec<u32> = gone
            .filter(|(_, event)| refused(event))
            .map(|(number, _)| number)
            .collect();
        gone.dedup();
        notes.extend(gone.into_iter().map(|number| {
            format!("since your last result a navigation in tab t{number} was refused {REFUSED_BY}, and that tab is closed")
        }));
        self.untold.extend(notes);
    }

    /// The agent gets a result with those of its notes on refusals that
    /// `tells` says. They are given, for if it does not get it after all.
    pub fn told_refusals(&mut self, tells: impl Fn(&str) -> bool) -> Vec<String> {
        self.in_flight.extract_if(.., |note| tells(note)).collect()
    }

    /// `notes` reached nobody: they go with the next observation again.
    pub fn tell_again(&mut self, notes: Vec<String>) {
        self.untold.splice(..0, notes);
    }

    // The gate's decisions in the pages of the running action.
    fn take_events(&mut self) -> Vec<PolicyEvent> {
        let went = self.call.as_ref().map(|call| call.went.clone());
        let went = went.unwrap_or_else(|| vec![self.tab]).into_iter();
        went.flat_map(|tab| self.take_events_of(tab)).collect()
    }

    fn take_events_of(&mut self, tab: u32) -> Vec<PolicyEvent> {
        let events = self.state.0.take_agent_events(tab);
        if events.iter().any(kept_back) {
            self.refused_in.push(tab);
        }
        events
    }

    // The running call sent tab `tab` somewhere, and it is there.
    fn brought(&self, tab: u32) -> bool {
        let sent = self.call.iter().flat_map(|call| &call.sent);
        let mut sent = sent.filter(|(sent, _)| *sent == tab);
        sent.any(|(_, had)| had.as_ref() != Some(&self.key_of(tab)))
    }

    /// The numbers of the tabs whose navigations the last action was refused.
    pub fn refused_in(&self) -> Vec<u32> {
        let tabs = self.refused_in.iter();
        tabs.filter_map(|tab| self.number_of(*tab)).collect()
    }

    /// The same for those that nobody could be asked about, as told since the
    /// last action began.
    pub fn dropped_in(&self) -> &[u32] {
        &self.dropped_in
    }

    // What the running call made of the page in `tab`, one it started in, is
    // nothing to tell the agent of. (What the person did there is.)
    fn is_known(&mut self, tab: u32) {
        let Some(call) = &self.call else {
            return;
        };
        let now = self.key_of(tab);
        let page = self.state.0.agents_page(tab);
        let came = self.windowed && page.is_some_and(|page| page.came_by_hand);
        let came = came && !call.began.contains(&(tab, now.0));
        let before = (tab, now.0);
        let before = call.theirs.contains(&before) || page.is_some_and(|page| page.came_unsaid);
        if call.starts.contains(&tab) && !came && !before {
            self.reported.insert(tab, now);
            self.on_page(tab, |page| page.untold = false);
        }
    }

    fn end_call(&mut self) {
        for tab in self.running().into_iter().skip(1) {
            // (Where it left that page was its own doing, not the person's:
            // what was theirs is told when the agent is there again.)
            self.is_known(tab);
        }
        if self.pending_approval.is_some() {
            // (The answer is part of it, and what it did until now is, too.)
            self.is_known(self.tab);
        }
        let went = self.call.as_ref().map(|call| call.went.clone());
        for tab in went.into_iter().flatten() {
            // (So is what is still on its way, and what became of that.)
            let there = self.brought(tab);
            self.on_page(tab, |page| page.note_call(there));
            self.theirs.retain(|(theirs, _)| *theirs != tab || !there);
        }
        self.call = None;
        self.tell_pages();
        if !self.windowed {
            // (No frame comes after which to free them.)
            let (closed, _) = self.take_closed();
            closed.into_iter().for_each(discard);
        }
    }

    /// [`Self::catch_up`] for the call that runs right after this, which then
    /// does not wait for the same things once more.
    pub fn catch_up_first(&mut self) {
        self.catch_up();
        self.caught_up = true;
    }

    /// In a window the page goes on between the agent's calls without waiting
    /// for anything: what is still on its way comes in before the agent looks.
    /// (Without one nothing is.)
    fn catch_up(&mut self) {
        if std::mem::take(&mut self.caught_up) {
            return;
        }
        let new = self.settled_generation != self.state.document_generation();
        if self.windowed && (new || self.state.is_loading()) {
            self.between(|browser| browser.settle());
        }
    }

    // -----------------------------------------------------------------
    // Observation
    // -----------------------------------------------------------------

    /// The current page, as the agent reads it. Drains console / dialog
    /// records accumulated since the previous observation.
    pub fn observe(&mut self, options: &ObserveOptions) -> Observation {
        self.catch_up();
        let moved = self.changed_by_person();
        self.report(options, moved)
    }

    /// The same with the agent's tabs, also if it has only the one.
    pub fn list_tabs(&mut self) -> Observation {
        let mut observation = self.observe(&ObserveOptions::default());
        observation.tabs = self.tab_lines();
        if !self.has_tab() {
            let note =
                "you have no tab: the person closed them. `tabs` with `open` asks for a new one";
            observation.notes.push(note.into());
        }
        observation
    }

    fn tab_lines(&self) -> Vec<TabLine> {
        let tabs = self.state.0.agent_tabs().into_iter();
        tabs.map(|tab| TabLine {
            number: tab.number,
            used: tab.used,
            empty: self
                .state
                .0
                .agents_page(tab.id)
                .is_some_and(BrowserState::is_empty_tab),
            url: self.state.0.agents_page(tab.id).and_then(|page| {
                let mut url = page.current_url.clone()?;
                let end = url.path.find(['?', '#']).unwrap_or(url.path.len());
                url.path.truncate(end);
                Some(url.to_string())
            }),
        })
        .collect()
    }

    /// The number of the tab the agent works in.
    pub fn tab_number(&self) -> u32 {
        self.number_of(self.tab).unwrap_or_default()
    }

    /// How many tabs the agent has.
    pub fn tab_count(&self) -> usize {
        self.state.0.agent_tabs().len()
    }

    /// The number of its tab `id` ([`Self::tab`]), closed or not.
    pub fn number(&self, id: u32) -> Option<u32> {
        self.number_of(id)
    }

    // The number of a tab of its, closed ones too.
    pub(crate) fn number_of(&self, id: u32) -> Option<u32> {
        let mut tabs = self.state.0.agent_tabs().into_iter();
        let open = tabs.find(|tab| tab.id == id).map(|tab| tab.number);
        open.or_else(|| Some(self.state.0.gone_agent_tab(id)?.number))
    }

    fn tab_with(&self, number: u32) -> Result<u32, AgentError> {
        let mut tabs = self.state.0.agent_tabs().into_iter();
        let open = tabs.find(|tab| tab.number == number);
        open.map(|tab| tab.id).ok_or_else(|| {
            let mut gone = self.state.0.gone_agent_tabs().iter();
            let gone = gone.find(|tab| tab.number == number);
            AgentError::NoSuchTab {
                number,
                closed_by_person: gone.map(|tab| tab.by_person),
            }
        })
    }

    // Did the document change since the agent's last result, without the
    // agent? (Only the person at the window can do that, and a script of a tab
    // that was behind or of another tab: `moved_by`. The agent's own
    // navigations update `reported`.)
    pub fn changed_by_person(&self) -> bool {
        self.state.moved_by == MovedBy::Person && self.left(self.reported.get(&self.tab))
    }

    fn page_key(&self) -> PageKey {
        self.key_of(self.tab)
    }

    fn key_of(&self, tab: u32) -> PageKey {
        let page = self.state.0.agents_page(tab).unwrap_or(&self.state);
        let url = page.current_url.as_ref().map(|url| url.to_string());
        (page.document_generation(), url)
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
        // (And is it still? Not what a call has brought there since.)
        let theirs = self.theirs.iter().any(|(tab, what)| {
            *tab == self.tab
                && match what {
                    Theirs::There(document) => {
                        *document == self.state.document_generation() && !self.brought(*tab)
                    }
                    Theirs::Coming => self.state.moved_by == MovedBy::Person,
                }
        });
        let theirs = theirs && self.left(self.reported.get(&self.tab));
        self.theirs.retain(|(tab, _)| *tab != self.tab);
        observation.changed_by_person = changed_by_person || theirs;
        let by_script = std::mem::take(&mut self.state.moved_by) == MovedBy::Script;
        self.state.untold = false;
        let own = self.call.as_ref();
        let before = std::mem::take(&mut self.state.came_unsaid);
        let own = own.is_some_and(|call| call.starts.contains(&self.tab) && !before)
            || self.brought(self.tab);
        if by_script && !own && self.left(self.reported.get(&self.tab)) {
            let crashed = self
                .state
                .failure()
                .is_some_and(|(what, _)| what == CRASHED);
            let same = |known: &PageKey| known.0 == self.state.document_generation();
            let did = match self.state.is_empty_tab() {
                _ if crashed => "the page of this tab crashed",
                true => "a script emptied this tab",
                false if self.reported.get(&self.tab).is_some_and(same) => {
                    "a script changed the address of the page in this tab"
                }
                false => "a script loaded a new page in this tab",
            };
            let note = format!("{did} since your last result");
            observation.notes.push(note);
        }
        if self.state.0.agent_tabs().len() > 1 {
            observation.tabs = self.tab_lines();
        }
        self.reported.insert(self.tab, self.page_key());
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
        if self.nobody_sees {
            return observation;
        }
        for said in self.state.0.take_gone_said().into_iter().rev() {
            // (Before what the page here said.)
            let gone = format!("in t{}, which is closed", said.tab);
            let dialogs = said.dialogs.into_iter().map(|dialog| DialogRecord {
                kind: format!("{} ({gone})", dialog.kind),
                ..dialog
            });
            observation.dialogs.splice(..0, dialogs);
            let console = said.console.into_iter().map(|message| ConsoleMessage {
                text: format!("({gone}) {}", message.text),
                ..message
            });
            observation.console.splice(..0, console);
        }
        self.drop_events();
        self.shown_in = Some(self.tab);
        observation.notes.extend(self.untold.iter().cloned());
        self.in_flight.append(&mut self.untold);
        let gone = self.state.0.take_gone_unasked();
        let tabs = self.state.0.agent_tabs().into_iter();
        let dropped_in = &mut self.dropped_in;
        let unasked = tabs.flat_map(|tab| {
            let page = self.state.0.agents_page_mut(tab.id);
            let unasked = page.map(BrowserState::take_unasked).unwrap_or_default();
            dropped_in.extend((!unasked.is_empty()).then_some(tab.number));
            unasked
        });
        let unasked = unasked.chain(gone);
        observation.dialogs.extend(unasked.map(|what| DialogRecord {
            kind: "not sent".into(),
            message: format!(
                "{what} — the person could not be asked about it then (one question at a time)"
            ),
        }));
        observation
    }

    // The engine panicked on the page here.
    fn has_crashed(&self) -> bool {
        let failure = self.state.failure();
        failure.is_some_and(|(what, _)| what == CRASHED)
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
                session: self.state.session(),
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
        // (Behind a tab of the person's its page keeps the size it was seen at,
        // until it is seen again.)
        if self.has_front() {
            self.state
                .set_viewport(self.config.viewport_width, self.config.viewport_height);
        }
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
        let input = self.with_pointer(input);
        let width = self.config.viewport_width;
        let height = self.config.viewport_height + CHROME_HEIGHT as usize;
        let commands = self.state.display_list(width, height, &input);
        self.serve_tabs();
        commands
    }

    /// The person's `input` for the agent's page, with whichever pointer moved
    /// last.
    pub(crate) fn with_pointer(&mut self, input: &WindowInput) -> WindowInput {
        let mut input = input.clone();
        input.from_agent = false;
        let pressed = input.left_mouse_pressed || input.middle_clicked;
        let moved = input.mouse_position != self.person_pointer || pressed;
        self.person_pointer = input.mouse_position;
        if moved {
            self.pointer = input.mouse_position;
        } else {
            input.mouse_position = self.pointer;
        }
        input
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
        self.typed_a_secret = false;
        let is_text_field = {
            let Some((scope, node)) = self.scope(id) else {
                return Err(self.not_interactable(id, Why::NotRendered));
            };
            let document = scope.parsed_document.borrow();
            let element = document.element_data(node);
            // The engine's own rule — the field its keystrokes edit.
            element.is_some_and(mb_page::state::is_text_field)
        };
        if !is_text_field {
            return Err(AgentError::NotATextField { id });
        }
        self.check_password(id)?;
        self.act(|browser| {
            let tab = browser.tab;
            browser.click_raw(id)?;
            browser.settle();
            if browser.tab != tab {
                browser
                    .cut_short("pressing the field brought up another tab, so nothing was typed");
                return Ok(());
            }
            let Some((scope, node)) = browser
                .scope(id)
                .filter(|(scope, node)| scope.focused_element() == Some(*node))
            else {
                return Err(browser.not_interactable(id, Why::NoFocus));
            };
            let length = scope
                .parsed_document
                .borrow()
                .element_data(node)
                .and_then(|e| e.attributes.get("value"))
                .map(|v| v.chars().count())
                .unwrap_or(0);
            // (Focus alone makes some a password field.)
            browser.check_password(id)?;
            if clear {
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
                // (Or the first letter does.)
                browser.typed_a_secret |= browser.is_secret(id);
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

    fn is_secret(&self, id: NodeId) -> bool {
        self.scope(id).is_some_and(|(scope, node)| {
            let document = scope.parsed_document.borrow();
            document.element_data(node).is_some_and(|e| e.is_secret())
        })
    }

    // Whether the agent may type into `id` as far as passwords go.
    fn check_password(&mut self, id: NodeId) -> Result<(), AgentError> {
        let secret = self.is_secret(id);
        self.typed_a_secret |= secret;
        if secret && !self.may_type_password() {
            return Err(AgentError::HandoffRequired {
                id,
                reason: "password fields are filled by the human unless this is a local test site in auto-approve mode",
            });
        }
        Ok(())
    }

    /// The last [`Self::type_text`] was for a password field, if only one by
    /// then: a log leaves out its text.
    pub fn typed_a_secret(&self) -> bool {
        self.typed_a_secret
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
        self.asks_only = only;
        self.forget_told();
    }

    // `wait_for` without a window: runs the page until it is over.
    fn wait_on(&mut self, wait: PendingWait) -> Result<Observation, AgentError> {
        let start_clock = self.state.js.clock_now_ms();
        let give_up = wait.timeout + self.config.settle_timeout;
        loop {
            // (Up to a question: the window stops there, too.)
            self.settle_until(|browser| browser.held_tab().is_some());
            let waited = match self.clock {
                Some(_) => {
                    let now = self.state.js.clock_now_ms();
                    Duration::from_millis(now.saturating_sub(start_clock))
                }
                None => wait.started.elapsed(),
            };
            let slow = wait.started.elapsed() > give_up;
            // (As in `poll_wait`.)
            if self.held_tab().is_some() && !self.condition_holds(&wait.condition) {
                self.run_frame();
            }
            if let Some(result) = self.check_wait(&wait, waited, slow) {
                return result;
            }
            // Let time pass even when the page is "quiet": the thing we're
            // waiting for may sit behind a timer beyond settle's horizon.
            for _ in 0..8 {
                // (Not counted, as in `settle`: how long that takes is up to
                // the server.)
                while self.still_loading() && wait.started.elapsed() <= give_up {
                    std::thread::sleep(Duration::from_millis(2));
                }
                self.pass_frame();
                if self.held_tab().is_some() || self.tab != wait.call.tab {
                    break;
                }
            }
        }
    }

    // A frame, however quiet the page is.
    fn pass_frame(&mut self) {
        if self.still_loading() {
            // (As in `settle`: no time passes for the pages.)
            std::thread::sleep(Duration::from_millis(2));
            return;
        }
        if self.state.has_pending_navigation() {
            // The load runs on a worker thread in real time.
            std::thread::sleep(Duration::from_millis(2));
        } else if let Some(clock) = &self.clock {
            clock.advance(FRAME_MS);
        } else {
            std::thread::sleep(Duration::from_millis(FRAME_MS));
        }
        self.run_frame();
    }

    // A `wait_for` result: the observation plus what changed while
    // waiting (the agent did nothing meanwhile, so it's the page or the
    // person).
    fn finish_wait(&mut self, call: &Asking) -> Observation {
        self.catch_up();
        let moved = call.moved || self.changed_by_person();
        let after = self.full_snapshot();
        let mut observation = self.report(&ObserveOptions::default(), moved);
        observation.changed =
            Some(self.changes((&call.before, call.tab, call.generation_before), &after));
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
        // (Turned off once the wait is over.)
        self.set_asking(true);
        self.had_question = false;
        self.last_words = 2;
        let wait = Some(condition.clone());
        Ok(PendingWait {
            call: Asking {
                wait,
                ..self.new_call()
            },
            condition,
            started: Instant::now(),
            timeout,
        })
    }

    /// `None` while still waiting; the result once the condition holds or
    /// the time is up — or once the page asks for something that needs the
    /// person's answer (`approval_pending`: `resolve_approval` has the
    /// result then). Any page change during the wait was the person's (the
    /// agent is waiting), so the result notes it.
    pub fn poll_wait(&mut self, wait: &PendingWait) -> Option<Result<Observation, AgentError>> {
        // What a script changed after the last layout, with the question, is
        // in the next frame's: the window's own, as one of the agent's would
        // end a press of the person's.
        let has = self.held_tab().is_some();
        let had = std::mem::replace(&mut self.had_question, has);
        if self.had_question && !had && !self.holds(&wait.call) {
            return None;
        }
        self.check_wait(wait, wait.started.elapsed(), false)
    }

    fn check_wait(
        &mut self,
        wait: &PendingWait,
        waited: Duration,
        give_up: bool,
    ) -> Option<Result<Observation, AgentError>> {
        // (Before a question: what it waits for may go away with the page.)
        let done = self.holds(&wait.call);
        if !done && self.has_question() {
            self.set_asking(false);
            return Some(Err(self.ask_for_wait(wait.call.clone())));
        }
        if self.tab != wait.call.tab {
            // (What a popup says as it closes is heard first, and what the page
            // that hears it does has a frame.)
            let gone = self.state.0.gone_agent_tab(wait.call.tab);
            if gone.is_some_and(|gone| !gone.by_person) && self.last_words > 0 && !give_up {
                self.last_words -= 1;
                return None;
            }
            // (What it waited for was to be in the other one.)
            self.end_wait();
            let events = self.state.0.take_agent_events(self.tab);
            let refused = events.iter().any(refused_now);
            let mut left = self.left_tab(wait.call.tab, CallWas::Waiting);
            if refused && let AgentError::OtherTab { observation, .. } = &mut left {
                let note = format!(
                    "meanwhile a navigation in tab t{} was refused {REFUSED_BY}",
                    self.tab_number()
                );
                observation.notes.push(note);
            }
            return Some(Err(left));
        }
        if !done && waited < wait.timeout && !give_up {
            return None;
        }
        self.end_wait();
        // (The observation issues whatever ids are on the page now, through
        // the normal path.)
        let observation = self.finish_wait(&wait.call);
        Some(if done {
            Ok(observation)
        } else {
            Err(AgentError::WaitTimeout {
                // (The pages' clock may have stood still: `still_loading`.)
                waited_ms: match give_up {
                    true => waited.max(wait.started.elapsed()).as_millis() as u64,
                    false => waited.as_millis() as u64,
                },
                observation: Box::new(observation),
            })
        })
    }

    /// The wait `begin_wait` started is over, or its call is gone: nobody
    /// is there any more for what the page may ask.
    pub fn end_wait(&mut self) {
        self.set_asking(false);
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
        self.catch_up();
        let width = self.config.viewport_width;
        let chrome = CHROME_HEIGHT as usize;
        let window_height = self.config.viewport_height + chrome;
        // Light whatever the person's window shows: the agent's pixels must
        // not depend on their appearance setting (the page keeps its own
        // colors anyway; this pins the chrome the crop removes and anything
        // themed that might reach the page area).
        let light = mb_page::palette::Theme::Light;
        let input = WindowInput {
            from_agent: true,
            // The pointer stays (1b) — a screenshot frame must not
            // read as the mouse leaving the page.
            mouse_position: self.pointer,
            ..WindowInput::default()
        };
        let mut commands = mb_page::palette::with_theme(light, || {
            self.state.display_list(width, window_height, &input)
        });
        // (The person's window shows what "show password" does, this does not.)
        let mut secrets = HashSet::new();
        shown_secrets(&self.state, &mut secrets);
        mask_text(&mut commands, &secrets);
        let mut full = rasterize(&commands, width, window_height);
        // A field's text is first measured when it is painted: only then is it
        // known which files of the page's fonts it needs (docs/font-family.md
        // 6a). The page runs no other frame for that: how many it ran must not
        // depend on fonts.
        for _ in 0..MAX_FONT_ROUNDS {
            let again = mb_page::palette::with_theme(light, || {
                let state = &mut self.state;
                state.display_list_with_new_fonts(width, window_height, &input)
            });
            let Some(mut commands) = again else {
                break;
            };
            mask_text(&mut commands, &secrets);
            full = rasterize(&commands, width, window_height);
        }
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
        // (Else that comes in under the action's own first frame, and what was
        // to be pressed moves away.)
        self.catch_up();
        let mut call = self.new_call();
        self.cut = None;
        self.drop_events();
        self.state.renew_frame_patience();
        self.begin_call(vec![call.tab]);
        self.set_asking(true);
        let done = self.waiting(|browser| action(browser).map(|()| browser.settle()));
        self.set_asking(false);
        call.cut = self.cut.take();
        let result = match done {
            Err(error) => {
                // (The call is over; what the page asked meanwhile has nobody.)
                self.drop_question();
                Err(error)
            }
            Ok(_) => {
                let events = self.take_events();
                if self.has_question() {
                    // Ask mode: the gate parked a navigation. Remember where we
                    // were so the answer can be reported as this action's
                    // result.
                    call.refused = events.iter().any(kept_back);
                    Err(self.ask(call))
                } else {
                    self.finish_action(&call, events)
                }
            }
        };
        self.end_call();
        result
    }

    // A call that starts now, on the page as it is.
    fn new_call(&mut self) -> Asking {
        Asking {
            tab: self.tab,
            last_tab: self.state.0.last_agent_number(),
            moved: self.changed_by_person(),
            before: self.full_snapshot(),
            generation_before: self.state.document_generation(),
            wait: None,
            came_to: None,
            refused: false,
            cut: None,
        }
    }

    // The rest of the running action would go to a page it wasn't meant for.
    fn cut_short(&mut self, why: &'static str) {
        self.cut = Some(why);
    }

    // -----------------------------------------------------------------
    // Tabs (docs/tabs.md "도구와 관찰")
    // -----------------------------------------------------------------

    /// Open `url` in a new tab and go there. Its first request passes the gate
    /// as one of the page the agent is on.
    pub fn open_tab(&mut self, url: &str) -> Result<Observation, AgentError> {
        let Ok(to) = Url::parse(url) else {
            return Err(AgentError::InvalidUrl { url: url.into() });
        };
        if self.state.0.agent_waits_in() == Some(self.tab) {
            // (The person let it have this one for that.)
            return self.navigate(url);
        }
        self.act(|browser| match browser.state.open_agent_tab(to) {
            true => Ok(()),
            false => Err(AgentError::TooManyTabs),
        })
    }

    /// Go to tab `number`.
    pub fn select_tab(&mut self, number: u32) -> Result<Observation, AgentError> {
        let tab = self.tab_with(number)?;
        self.act(|browser| {
            browser.state.0.use_agent_tab(tab);
            browser.follow();
            Ok(())
        })
    }

    /// Close tab `number`. Not the first one, or the last: that stays.
    pub fn close_tab(&mut self, number: u32) -> Result<Observation, AgentError> {
        let tab = self.tab_with(number)?;
        self.act(|browser| {
            if !browser.state.0.close_agent_tab(tab) {
                return Err(AgentError::TabStays { number });
            }
            browser.follow();
            Ok(())
        })
    }

    /// The agent is not in the tab `from` any more, where its call was meant
    /// for: what became of that, and the page of the one it is in now.
    pub fn other_tab(&mut self, from: u32) -> AgentError {
        self.left_tab(from, CallWas::NotRun)
    }

    /// Not once the person closed all its tabs: then there is no page to look
    /// at or to act on until [`Self::wait_in_new_tab`].
    pub fn has_tab(&self) -> bool {
        self.state.0.has_agent_tab()
    }

    /// The agent has no tab and wants one: it gets an empty one behind the
    /// person's, and goes on in it once they come there.
    pub fn wait_in_new_tab(&mut self) {
        self.state.0.give_agent_tab();
        self.follow();
    }

    /// It has one like that, and nothing was loaded there yet.
    pub fn waits_in_new_tab(&self) -> bool {
        self.state.0.agent_waits_in().is_some()
    }

    fn left_tab(&mut self, from: u32, call: CallWas) -> AgentError {
        if !self.has_tab() {
            return AgentError::NoTab { call };
        }
        let gone = self.state.0.gone_agent_tab(from);
        AgentError::OtherTab {
            from: self.number_of(from).unwrap_or_default(),
            closed_by_person: gone.map(|gone| gone.by_person),
            call,
            observation: Box::new(self.observe(&ObserveOptions::default())),
        }
    }

    /// The agent's tabs as they are, for a recording that begins now.
    pub fn start_tabs(&self) -> StartTabs {
        // (An empty one it waits for the person in is none yet: what it asked for
        // that with begins once they are there.)
        if let Some(waits) = self.state.0.agent_waits_in() {
            let number = self.number_of(waits).unwrap_or(1);
            return StartTabs {
                open: Vec::new(),
                used: 0,
                last: number.saturating_sub(1),
                order: Vec::new(),
            };
        }
        let tabs = self.state.0.agent_tabs().into_iter();
        let page = |id| self.state.0.agents_page(id);
        let one = |tab: AgentTabInfo| {
            let (name, now) = self.state.0.agent_window_names(tab.id);
            let fits = |name: &String| name.len() <= MAX_WINDOW_NAME;
            let popup = self.state.0.is_agent_popup(tab.id);
            let comes = page(tab.id).is_some_and(BrowserState::has_pending_navigation);
            StartTab {
                number: tab.number,
                url: page(tab.id).and_then(BrowserState::address),
                failure: page(tab.id).and_then(BrowserState::failure),
                site: page(tab.id).and_then(BrowserState::unseen_site),
                opener: self.state.0.agent_opener(tab.id),
                awaits: self.state.0.agent_awaits(tab.id),
                popup,
                arriving: popup && comes,
                linked: self.state.0.is_agent_linked(tab.id),
                unheard: self.state.0.is_agent_unheard(tab.id),
                renamed: now.filter(fits),
                name: Some(name).filter(fits).unwrap_or_default(),
            }
        };
        StartTabs {
            open: tabs.map(one).collect(),
            used: self.tab_number(),
            last: self.state.0.last_agent_number(),
            order: self.state.0.agent_order(),
        }
    }

    // Replay: the error page that `tab` began with. (Opened again its address
    // may say something else, or load, and a crash does not come back.)
    fn show_failure(&mut self, tab: &StartTab) {
        let page = self.tab_with(tab.number).ok();
        let page = page.and_then(|id| self.state.0.agents_page_mut(id));
        if let Some((page, failure)) = page.zip(tab.failure.as_ref()) {
            page.show_failure(tab.url.as_deref().unwrap_or_default(), failure);
        }
    }

    // Replay: what `tab` began with besides its page. (As far as its opener is
    // there.)
    fn tie(&mut self, tab: &StartTab) {
        let Ok(id) = self.tab_with(tab.number) else {
            return;
        };
        let opener = tab.opener.and_then(|number| self.tab_with(number).ok());
        self.state.0.set_agent_opener(id, opener, tab.linked);
        if tab.url.is_none() || tab.failure.is_some() {
            let awaits = tab.awaits.as_ref().map(|(from, front)| {
                let from = from.iter().filter_map(|number| self.tab_with(*number).ok());
                (from.collect::<Vec<_>>(), *front)
            });
            // (Nothing closes it before the tab it is for is there.)
            let awaits = awaits.filter(|(from, _)| !from.is_empty());
            self.state.0.set_agent_awaits(id, awaits);
        }
        if tab.popup {
            self.state.0.set_agent_popup(id);
        }
    }

    // Replay: the name it was given once its page was in. (Now: one that opens
    // next may look for it.)
    fn rename_window(&mut self, tab: &StartTab) {
        if let (Some(name), Ok(id)) = (&tab.renamed, self.tab_with(tab.number)) {
            self.state.0.name_agent_window(id, name);
        }
    }

    // Replay: the person had closed the tab the agent began in.
    fn close_first_tab(&mut self) {
        if let Ok(id) = self.tab_with(1) {
            self.state.0.close_as_person(id);
            self.follow();
        }
    }

    /// Replay: the tabs there were when the recording began.
    pub fn open_start_tabs(&mut self, tabs: &StartTabs) {
        let (approve, sites) = (self.config.approve, self.config.allow_origins.clone());
        // (Each may open, and nothing it sends by itself goes out.)
        self.set_approve_mode(ApproveMode::Ask);
        self.set_allow_origins(Vec::new());
        let first = tabs.open.iter().find(|tab| tab.number == 1);
        if let Some(first) = first {
            if let Ok(id) = self.tab_with(1) {
                self.state.0.name_agent_window(id, &first.name);
            }
            match (&first.failure, &first.url) {
                (Some(_), _) => self.show_failure(first),
                (None, Some(url)) => drop(self.open_start_page(url)),
                (None, None) => {}
            }
            self.rename_window(first);
        }
        self.nobody_sees = true;
        for tab in tabs.open.iter().filter(|tab| tab.number > 1) {
            // (The one there is now is to go: here, if its room is needed.)
            if first.is_none() && self.state.0.agent_is_full() {
                self.close_first_tab();
            }
            let _ = self.select_tab(tab.opener.unwrap_or(1));
            self.drop_question();
            self.state.0.number_next_agent_tab(tab.number);
            // (There as its page loads: that may ask for it, and tell it something.)
            let linked = tab.opener.filter(|_| tab.linked);
            let linked = linked.and_then(|number| self.tab_with(number).ok());
            // (Without the opener that it had, one that was there may close at once
            // now.)
            let closes = tab.arriving || tab.popup && linked.is_some();
            self.state
                .0
                .set_next_agent_window(linked, &tab.name, closes, tab.unheard);
            match tab.url.as_ref().filter(|_| tab.failure.is_none()) {
                Some(url) => {
                    let asks = self.open_tab(url).is_err();
                    // (Not what a page asks for by itself.)
                    let held = self.held_action().filter(|_| asks && self.asks_for_a_tab());
                    if held
                        .is_some_and(|held| held.method == "GET" && held.target.to_string() == *url)
                        && self.last_tab_number() < tab.number
                    {
                        let _ = self.resolve_approval(true);
                    }
                    self.drop_question();
                }
                None => {
                    self.state.open_empty_agent_tab();
                    self.serve_tabs();
                    self.show_failure(tab);
                }
            }
            self.state.0.end_next_agent_window();
            self.rename_window(tab);
            self.tie(tab);
        }
        // (Also to one with a higher number, which opened it again or is to send
        // it somewhere.)
        for tab in &tabs.open {
            self.tie(tab);
        }
        self.state
            .0
            .number_next_agent_tab(tabs.last.saturating_add(1));
        // (An empty tab goes on from the site of the one before it.)
        for number in &tabs.order {
            if let Ok(id) = self.tab_with(*number) {
                self.state.0.use_agent_tab(id);
            }
        }
        self.follow();
        let _ = self.select_tab(tabs.used);
        if first.is_none() && !tabs.open.is_empty() {
            self.close_first_tab();
        }
        // (Now: a tab in which no page loaded goes on from the one before it.
        // Also that there was none.)
        let pageless = |tab: &&StartTab| tab.url.is_none() || tab.failure.is_some();
        for tab in tabs.open.iter().filter(pageless) {
            let page = self.tab_with(tab.number).ok();
            if let Some(page) = page.and_then(|id| self.state.0.agents_page_mut(id)) {
                page.restore_unseen_site(tab.site.as_ref());
            }
        }
        if !tabs.order.is_empty() {
            self.state.0.set_agent_order(&tabs.order);
        }
        self.nobody_sees = false;
        self.drop_question();
        self.forget_reported();
        // (What was refused on the way is no refusal of the recording's: another
        // mode forgets it.)
        self.set_approve_mode(ApproveMode::Deny);
        self.set_approve_mode(approve);
        self.set_allow_origins(sites);
    }

    /// What the person did to the agent's tabs since
    /// [`Self::forget_by_person`].
    pub fn by_person(&self) -> ByPerson {
        self.state.0.by_person()
    }

    pub fn forget_by_person(&mut self) {
        self.state.0.forget_by_person();
    }

    /// The document in the agent's tab `id`.
    pub fn document_in(&self, id: u32) -> Option<u64> {
        let page = self.state.0.agents_page(id)?;
        Some(page.document_generation())
    }

    /// How many tabs the agent has had: the number of its last one.
    pub fn last_tab_number(&self) -> u32 {
        self.state.0.last_agent_number()
    }

    /// What is in the agent's tabs, to tell whether that changes.
    pub fn pages(&self) -> Vec<TabPage> {
        let tabs = self.state.0.agent_tabs().into_iter();
        let one = |tab: AgentTabInfo| {
            let page = self.state.0.agents_page(tab.id)?;
            let document = page.document_generation();
            Some(TabPage {
                number: tab.number,
                used: tab.used,
                address: page.address(),
                document: (!page.has_pending_navigation()).then_some(document),
                changed_by_told: page.changed_by_told,
            })
        };
        tabs.filter_map(one).collect()
    }

    /// The agent's tab `from` is not the one it is in any more, and it does
    /// not know: what became of that.
    pub fn tab_left(&self, from: u32) -> Option<String> {
        let (number, now) = (self.number_of(from)?, self.tab_number());
        let what = match self.state.0.gone_agent_tab(from) {
            // ([`Self::gone_tabs`] tells of that.)
            Some(_) => String::new(),
            None => format!("; t{number} is still open"),
        };
        Some(format!("you are in tab t{now} now{what}"))
    }

    /// The agent's tabs that were closed, though not by a call of its.
    pub fn gone_tabs(&self) -> impl Iterator<Item = &GoneTab> {
        let gone = self.state.0.gone_agent_tabs().iter();
        gone.filter(|gone| !gone.by_agent)
    }

    /// The agent's tabs, for a log.
    pub fn tabs(&self) -> Vec<TabLine> {
        self.tab_lines()
    }

    /// The tab the agent works in: not its number ([`Self::tab_number`]).
    pub fn tab(&self) -> u32 {
        self.tab
    }

    // One question at a time: no other call runs under it.
    fn refuse_while_asking(&self) -> Result<(), AgentError> {
        let pending = self.pending_approval.as_ref();
        let pending = pending.map(|asked| asked.action.as_str());
        let alone = self.asked_alone.as_ref();
        match pending.or(alone.map(|asked| without_query(&asked.action))) {
            Some(action) => Err(AgentError::ApprovalPending {
                action: action.into(),
            }),
            None => Ok(()),
        }
    }

    // A page the call runs holds a navigation that can still go out.
    fn has_question(&mut self) -> bool {
        self.drop_stale();
        self.held_tab().is_some()
    }

    fn drop_stale(&mut self) {
        for tab in self.state.0.agent_tabs() {
            if let Some(page) = self.state.0.agents_page_mut(tab.id) {
                page.drop_stale_held();
            }
        }
    }

    // The tab whose page holds a navigation: the one a card is up for, or the
    // first there is in which the call can answer for it.
    fn held_tab(&self) -> Option<u32> {
        if let Some(asked) = self.asked_tab() {
            let page = self.state.0.agents_page(asked);
            return page?.held_action().map(|_| asked);
        }
        self.first_held(false)
    }

    // `alone`: what no call answers for.
    fn first_held(&self, alone: bool) -> Option<u32> {
        let holds = |tab: &u32| {
            let page = self.state.0.agents_page(*tab);
            page.is_some_and(|page| page.held_action().is_some() && page.holds_alone() == alone)
        };
        let mut tabs = self.state.0.agent_tabs().into_iter().map(|tab| tab.id);
        tabs.find(holds)
    }

    // The tab a card is up for.
    fn asked_tab(&self) -> Option<u32> {
        let alone = self.asked_alone.as_ref().map(|asked| asked.tab);
        alone.or(self.pending_approval.as_ref().map(|pending| pending.tab))
    }

    /// The navigation that waits for the person's answer.
    pub fn held_action(&self) -> Option<&GatedAction> {
        self.state.0.agents_page(self.held_tab()?)?.held_action()
    }

    // What is held is to open or go to another tab.
    fn asks_for_a_tab(&self) -> bool {
        let page = self
            .held_tab()
            .and_then(|tab| self.state.0.agents_page(tab));
        page.is_some_and(BrowserState::holds_for_a_tab)
    }

    /// The tab in which the person has something to answer or to do.
    pub fn question_tab(&self) -> Option<u32> {
        // (A step of theirs goes on in whichever tab of the agent's it leads
        // to, but not in the one of another card they went to answer.)
        self.asked_tab().or_else(|| self.step_tab())
    }

    // Where the step goes on that the person has, also under another card.
    pub(crate) fn step_tab(&self) -> Option<u32> {
        let turn = self.person_turn.as_ref()?;
        let asked = self.asked_alone.as_ref().and_then(|asked| asked.step);
        let left = asked.or(turn.left_in);
        let left = left.filter(|tab| self.state.0.agents_page(*tab).is_some());
        Some(left.unwrap_or(self.tab))
    }

    // The card that was no call's is over: the step the person has is where it
    // was.
    fn back_to_step(&mut self, asked: &AskedAlone) {
        if let Some(turn) = &mut self.person_turn {
            turn.left_in = asked.step.filter(|step| *step != self.tab);
        }
    }

    /// The tab of the question, or of the step the person has, was closed.
    /// `Some(true)`: by them.
    pub fn question_closed(&self) -> Option<bool> {
        if self.asked_alone.is_some() {
            return None;
        }
        let gone = self.state.0.gone_agent_tab(self.question_was_in()?)?;
        Some(gone.by_person)
    }

    /// The tab the person's answer or step was for, though it is closed and
    /// they are in another.
    pub fn question_was_in(&self) -> Option<u32> {
        let turn = self.person_turn.as_ref().map(|turn| turn.tab);
        let tab = self.pending_approval.as_ref().map(|pending| pending.tab);
        tab.or(turn)
    }

    /// The call whose question that was is over: nothing was sent, and nothing
    /// is remembered as refused. By the person: `tab_closed`. Else the page
    /// closed it: that is no failure of the call.
    pub fn end_closed_question(&mut self) -> Result<Observation, AgentError> {
        let by_person = self.question_closed() == Some(true);
        let turn = self.person_turn.take();
        let pending = self.pending_approval.take();
        let tab = pending.as_ref().map(|pending| pending.tab);
        let Some(tab) = tab.or(turn.as_ref().map(|turn| turn.tab)) else {
            return Err(AgentError::NothingPending);
        };
        self.drop_question();
        self.state.0.forget_gone_held(tab);
        let sent = pending.is_some() && self.sent_before_it_closed(tab);
        let call = pending.map(|pending| pending.call);
        let what_else = match (&call, turn) {
            (Some(call), _) => call.what_else(),
            (None, Some(turn)) => turn.what_else,
            (None, None) => Vec::new(),
        };
        if by_person || !self.has_tab() {
            let waited = call.as_ref().is_some_and(|call| call.wait.is_some());
            let was = match call {
                // (With no tab there is nothing else to say it with.)
                Some(_) if waited && self.has_tab() => CallWas::Waiting,
                Some(_) if sent => CallWas::Sent,
                Some(_) => CallWas::Asking,
                None => CallWas::Theirs,
            };
            let mut error = self.left_tab(tab, was);
            if let AgentError::OtherTab { observation, .. } = &mut error {
                if waited {
                    let note = match sent {
                        true => SENT_THEMSELVES,
                        false => "what the page tried to send meanwhile was not sent",
                    };
                    observation.notes.push(note.into());
                }
                observation.notes.extend(what_else);
            }
            return Err(error);
        }
        let mut observation = self.observe(&ObserveOptions::default());
        let number = self.number_of(tab).unwrap_or_default();
        let what = match sent {
            true => SENT_THEMSELVES,
            false => "what waited there for approval was not sent",
        };
        let note = format!("tab t{number} closed itself before the person answered: {what}");
        observation.notes.push(note);
        observation.notes.extend(what_else);
        match call {
            Some(call) => {
                let there = self.holds(&call);
                finish_asking(&call, there, Ok(observation), Vec::new())
            }
            None => Ok(observation),
        }
    }

    // What the person did to the tab in use, for the next result there.
    fn note_theirs(&mut self, brought: bool) {
        let there = Theirs::There(self.state.document_generation());
        let coming = self.state.is_sent_by_person();
        let theirs = [(brought, there), (coming, Theirs::Coming)];
        let theirs = theirs.into_iter().filter(|(is, _)| *is);
        self.theirs.extend(theirs.map(|(_, what)| (self.tab, what)));
    }

    // The call goes on with the answer to its question: the person may have had
    // the tab it had come to go elsewhere under the card.
    fn note_theirs_under_card(&mut self, call: &Asking) {
        let came_to = call.came_to.as_ref().filter(|_| call.tab != self.tab);
        let Some((_, page)) = came_to.filter(|(tab, _)| *tab == self.tab) else {
            return;
        };
        let went = *page != self.page_key() && self.state.moved_by == MovedBy::Person;
        self.note_theirs(went);
    }

    // The page holds a navigation: `call` waits for the person's answer.
    fn ask(&mut self, mut call: Asking) -> AgentError {
        call.came_to = Some((self.tab, self.page_key()));
        let session = self.state.session();
        let held = self.held_action();
        let held = held.map(|held| describe_action(held, session));
        let Some((action, tab)) = held.zip(self.held_tab()) else {
            return AgentError::NothingPending;
        };
        self.pending_approval = Some(PendingApproval {
            call,
            tab,
            action: action.clone(),
            page: self.settled_page(),
        });
        AgentError::ApprovalPending { action }
    }

    // The same for a wait. Whatever changed the page until now, the agent
    // didn't: the result says so, as when the wait ends by itself.
    fn ask_for_wait(&mut self, mut call: Asking) -> AgentError {
        call.moved |= self.changed_by_person();
        self.ask(call)
    }

    /// A page of the agent's tried to send something with no call running, and
    /// no card is up: ask about it. What, as the card shows it.
    pub fn ask_alone(&mut self) -> Option<String> {
        if !self.between_calls || self.asking || self.asked_tab().is_some() {
            return None;
        }
        self.drop_stale();
        while let Some(tab) = self.first_held(true) {
            let held = self.state.0.agents_page(tab)?.held_action()?.clone();
            // (The list may have changed since.)
            if !self.state.session().agent_policy().allows(&held.target) {
                self.on_page(tab, BrowserState::block_held);
                continue;
            }
            let action = describe_action(&held, self.state.session());
            let asked = AskedAlone {
                tab,
                action: action.clone(),
                step: self.question_tab(),
            };
            self.asked_alone = Some(asked);
            self.tell_pages();
            return Some(action);
        }
        None
    }

    /// Whether [`Self::ask_alone`] has something to ask.
    pub fn wants_to_ask(&self) -> bool {
        self.between_calls && self.asked_tab().is_none() && self.first_held(true).is_some()
    }

    /// The tab of the question that is no call's, by number.
    pub fn alone_tab(&self) -> Option<u32> {
        self.number_of(self.asked_alone.as_ref()?.tab)
    }

    /// The person answered it: the page goes on in the window's frames, and the
    /// agent is shown nothing yet. Whether what it asked about was sent.
    pub fn answer_alone(&mut self, approve: bool) -> bool {
        let Some(asked) = self.asked_alone.take() else {
            return false;
        };
        self.back_to_step(&asked);
        let between = std::mem::replace(&mut self.between_calls, false);
        self.begin_call(vec![self.tab, asked.tab]);
        if let Some(call) = &mut self.call {
            call.alone = true;
        }
        let own = self.on_page(asked.tab, |page| {
            page.resolve_held(approve).then(|| page.take_last_event())
        });
        let events: Vec<PolicyEvent> = own.flatten().flatten().into_iter().collect();
        self.serve_tabs();
        self.call = None;
        self.set_between_calls(between);
        let went = |event: &PolicyEvent| event.decision == PolicyDecision::Approved;
        events.iter().any(went)
    }

    /// It needs no answer any more, and nothing is sent.
    pub fn drop_alone(&mut self) {
        if let Some(asked) = self.asked_alone.take() {
            self.back_to_step(&asked);
            self.on_page(asked.tab, BrowserState::take_held);
            self.state.0.forget_gone_held(asked.tab);
            self.tell_pages();
        }
    }

    /// Why the question on the card is no question any more, if so.
    pub fn question_gone(&mut self) -> Option<QuestionGone> {
        let tab = self.asked_tab()?;
        let gone = |page: &mut BrowserState| (page.held_is_lost(), page.held_was_sent());
        match self.on_page(tab, gone) {
            Some((true, true)) => Some(QuestionGone::Sent),
            Some((true, false)) => Some(QuestionGone::PageLeft),
            Some((false, _)) => None,
            None if self.sent_before_it_closed(tab) => Some(QuestionGone::Sent),
            None => Some(QuestionGone::TabClosed),
        }
    }

    /// The person sent what the card is about on its page already.
    pub fn question_was_sent(&self) -> bool {
        let page = self
            .asked_tab()
            .and_then(|tab| self.state.0.agents_page(tab));
        page.is_some_and(BrowserState::held_was_sent)
    }

    // The tab is closed, and the person had sent there what its card was about.
    fn sent_before_it_closed(&self, tab: u32) -> bool {
        let gone = self.state.0.gone_agent_tab(tab);
        gone.is_some_and(|gone| gone.was_sent)
    }

    /// The call whose question went with its page is over: nothing was sent for
    /// it, and nothing is remembered as refused.
    pub fn end_left_question(&mut self) -> Result<Observation, AgentError> {
        let sent = self.question_gone() == Some(QuestionGone::Sent);
        let (call, tab) = self.take_question()?;
        self.note_theirs_under_card(&call);
        self.on_page(tab, BrowserState::take_held);
        self.drop_question();
        self.between(|browser| browser.settle());
        let there = self.holds(&call);
        let mut result = self.finish_action(&call, Vec::new());
        if let Ok(observation) = &mut result {
            let note = match sent {
                true => SENT_THEMSELVES,
                false => {
                    "the page changed before the person answered: what waited for their approval was not sent"
                }
            };
            observation.notes.push(note.into());
            observation.notes.extend(call.what_else());
        }
        finish_asking(&call, there, result, Vec::new())
    }

    // The card is answered: the call it belongs to. A wait's page may have
    // been changed under the card, too.
    fn take_question(&mut self) -> Result<(Asking, u32), AgentError> {
        let Some(pending) = self.pending_approval.take() else {
            return Err(AgentError::NothingPending);
        };
        let PendingApproval {
            mut call,
            tab,
            page,
            ..
        } = pending;
        call.moved |= call.wait.is_some() && self.left(page.as_ref());
        Ok((call, tab))
    }

    // `work` on the page of tab `tab`.
    fn on_page<R>(&mut self, tab: u32, work: impl FnOnce(&mut BrowserState) -> R) -> Option<R> {
        self.state.0.agents_page_mut(tab).map(work)
    }

    /// Take the question back without an answer: nothing runs, and nothing
    /// is remembered as refused. For when no call waits for the answer —
    /// the page that opens with the window asks on nobody's behalf.
    pub fn drop_question(&mut self) {
        self.pending_approval = None;
        for tab in self.state.0.agent_tabs() {
            self.on_page(tab.id, BrowserState::drop_calls_held);
        }
    }

    // What is different since `before`, which was of that tab and document.
    fn changes(&self, before: (&Observation, u32, u64), after: &Observation) -> Changes {
        let (before, tab, generation) = before;
        let new_document = self.state.document_generation() != generation;
        Changes {
            other_tab: tab != self.tab,
            ..Changes::between(before, after, new_document)
        }
    }

    // Observation with the `changed:` summary, or the policy verdict as an
    // error. Shared by `act` and `resolve_approval`.
    fn finish_action(
        &mut self,
        call: &Asking,
        events: Vec<PolicyEvent>,
    ) -> Result<Observation, AgentError> {
        let after = self.full_snapshot();
        // (What they did to the page it started on is told there.)
        let moved = call.moved && call.tab == self.tab;
        let mut observation = self.report(&ObserveOptions::default(), moved);
        observation.changed =
            Some(self.changes((&call.before, call.tab, call.generation_before), &after));
        observation.notes.extend(call.cut.map(String::from));
        observation.notes.extend(self.tab_note(call));

        // Of several refused, a form the action was to send counts more than
        // the pop-up that came with it.
        let mut refused = events.into_iter().filter(kept_back).collect::<Vec<_>>();
        let sends = |event: &PolicyEvent| event.action.kind == GatedKind::Submit;
        let first = refused.iter().position(sends).unwrap_or(0);
        if first < refused.len() {
            let event = refused.remove(first);
            if refused.iter().any(|other| other.action != event.action) {
                let what = match refused.iter().any(sends) {
                    true => "another form",
                    false => "another navigation",
                };
                observation.notes.push(format!(
                    "{what} of this action was refused, too (by the approval policy, or outside the allowed sites)"
                ));
            }
            let session = self.state.session();
            let target = session.hide_secrets(&event.action.target.to_string());
            match event.decision {
                PolicyDecision::Denied { remembered } => {
                    return Err(AgentError::ApprovalDenied {
                        action: describe_action(&event.action, session),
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
        self.state.session().agent_policy().set_approve(approve);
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
        self.state.session().agent_policy().allow_origins = origins;
        self.asks_outside_sites()
    }

    /// The action held for approval goes to a site the list doesn't have.
    pub fn asks_outside_sites(&self) -> bool {
        self.asked_tab().is_some()
            && self
                .held_action()
                .is_some_and(|held| !self.state.session().agent_policy().allows(&held.target))
    }

    /// End the action held for approval as `navigation_blocked`: its site
    /// was taken off the allowed sites while it waited. Nothing runs and
    /// nothing is remembered as a refusal (the list decides from now on).
    pub fn block_pending_approval(&mut self) -> Result<Observation, AgentError> {
        let (call, tab) = self.take_question()?;
        let sent = self.on_page(tab, |page| page.held_was_sent()) == Some(true);
        self.drop_events();
        self.note_theirs_under_card(&call);
        self.on_page(tab, BrowserState::block_held);
        let events = self.state.0.take_agent_events(tab);
        // (Nor is anybody asked for this call any more.)
        self.drop_question();
        self.catch_up();
        let there = self.holds(&call);
        let result = self.finish_action(&call, events);
        let result = result.map_err(|mut error| {
            if let AgentError::NavigationBlocked { observation, .. } = &mut error {
                observation.notes.push(
                    "the person changed the allowed sites while this action waited for approval; it is outside them now"
                        .into(),
                );
                observation.notes.extend(sent.then(|| SENT_THEMSELVES.into()));
            }
            error
        });
        let note = "what the page tried to send did not go out";
        let notes = (!sent).then(|| note.into()).into_iter().collect();
        finish_asking(&call, there, result, notes)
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
    /// waits on, for that answer. Refused: `approval_denied` (and the refusal
    /// is remembered). A `wait_for` is over with the answer: a success when
    /// what it waits for is there, `wait_interrupted` when it isn't yet.
    pub fn resolve_approval(&mut self, approve: bool) -> Result<Observation, AgentError> {
        let (call, tab) = self.take_question()?;
        // (What a wait waits for may have come under the card, and may go away
        // with the page now.)
        let met = self.holds(&call);
        let sent = self.on_page(tab, |page| page.held_was_sent()) == Some(true);
        self.drop_events();
        self.note_theirs_under_card(&call);
        self.begin_call(vec![call.tab, tab]);
        self.on_page(tab, |page| page.resolve_held(approve));
        // (What goes to another tab goes there before this page runs on.)
        self.serve_tabs();
        let mut events = self.take_events_of(tab);
        // (Before the page runs on: in Auto what it sends is approved, too.)
        self.approval_went_out = events
            .iter()
            .any(|e| e.decision == PolicyDecision::Approved);
        // (A refusal ends the call: it asks nothing more.)
        self.set_asking(approve);
        self.waiting(|browser| browser.settle());
        self.set_asking(false);
        events.extend(self.take_events());
        let kept_back = events.iter().any(kept_back);
        // (Now: the report gives out the ids of the page as it is.)
        let there = met || self.holds(&call);
        if there || kept_back {
            // The call's result, whatever the page asked next: what the
            // person approved may not have got through (a redirect to a
            // third site). Or a wait is over.
            self.drop_question();
        } else if self.has_question() {
            let more = self.ask(call);
            self.end_call();
            return Err(more);
        }
        let mut notes: Vec<String> = Vec::new();
        if call.wait.is_some() && approve {
            // Whether it was what the person approved or something else of
            // the page's: a wait says so, and goes by what it waits for.
            // (Never where to: a host's name is the page's words.)
            events.clear();
            if kept_back {
                notes.push("a navigation did not go through meanwhile: what the person approved, or another of the page's".into());
            }
        } else if call.wait.is_some() {
            notes.push("the person refused what the page tried to send meanwhile".into());
        }
        let mut result = self.finish_action(&call, events);
        self.end_call();
        if let Ok(observation) = &mut result
            && call.refused
        {
            // (What was approved may not be what the agent was after.)
            let note = "besides what the person approved, a navigation of this action was refused (refused before, or outside the allowed sites)";
            observation.notes.push(note.into());
        }
        // (Then an approval sends nothing, either.)
        let told = match &mut result {
            Ok(observation) => Some(observation),
            Err(AgentError::ApprovalDenied { observation, .. }) => Some(&mut **observation),
            Err(_) => None,
        };
        if let Some(observation) = told.filter(|_| sent) {
            observation.notes.push(SENT_THEMSELVES.into());
        }
        finish_asking(&call, there, result, notes)
    }

    // Whether `call` is a wait, and what it waits for is there: in its tab.
    fn holds(&mut self, call: &Asking) -> bool {
        let here = self.tab == call.tab;
        let wait = call.wait.as_ref().filter(|_| here);
        wait.is_some_and(|condition| self.condition_holds(condition))
    }

    /// Open the page the browser starts on (`--start-url`, a replay's), on
    /// nobody's behalf: what it asks on opening has no call to answer to,
    /// and no agent saw it.
    pub fn open_start_page(&mut self, url: &str) -> Result<(), AgentError> {
        let opened = self.open_unseen(url);
        self.drop_question();
        self.forget_reported();
        match opened {
            Ok(_) | Err(AgentError::ApprovalPending { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// `navigate` whose result goes to no one: what wasn't sent or was refused
    /// stays for the next, which someone sees.
    pub fn open_unseen(&mut self, url: &str) -> Result<Observation, AgentError> {
        self.nobody_sees = true;
        let opened = self.navigate(url);
        self.nobody_sees = false;
        opened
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
        self.reported.clear();
    }

    // Where the call left the agent, if that is another tab.
    fn tab_note(&self, call: &Asking) -> Option<String> {
        if self.tab == call.tab {
            return None;
        }
        let (from, now) = (self.number_of(call.tab)?, self.tab_number());
        let left = match self.state.0.gone_agent_tab(call.tab) {
            Some(_) => "was closed",
            None => "is still open",
        };
        // (What they say is that page's, and is told where it is.)
        let page = self.state.0.agents_page(call.tab);
        let told = match page.is_some_and(|page| page.js.has_dialogs()) {
            true => " and has a dialog or a blocked pop-up to tell you of",
            false => "",
        };
        Some(if now > call.last_tab {
            format!("this opened a new tab (t{now}), and you are in it now; t{from} {left}{told}")
        } else {
            format!("you are in tab t{now} now; t{from} {left}{told}")
        })
    }

    /// A password handoff begins (window mode): remember the page so the
    /// result can say what the person changed.
    pub fn begin_handoff(&mut self, field: NodeId) {
        self.begin_turn(TurnKind::Password(field), None);
    }

    // `call`: the agent's, when it was already under way.
    fn begin_turn(&mut self, kind: TurnKind, call: Option<Asking>) {
        let generation = self.state.document_generation();
        let moved = call
            .as_ref()
            .is_some_and(|call| call.moved && call.tab == self.tab);
        // What changed since they got it — unless the page the agent knows
        // is gone by now: then since the call began.
        let note = call.as_ref().and_then(|call| self.tab_note(call));
        let what_else = call.as_ref().map_or_else(Vec::new, Asking::what_else);
        let (before, tab_before, generation_before) = match call {
            Some(call) if call.generation_before != generation => {
                (call.before, call.tab, call.generation_before)
            }
            _ => (self.full_snapshot(), self.tab, generation),
        };
        self.person_turn = Some(PersonTurn {
            tab: self.tab,
            left_in: None,
            note,
            what_else,
            before,
            tab_before,
            generation_before,
            generation,
            moved,
            kind,
        });
    }

    // The observation when the person ends their turn: settled, with the
    // `changed:` summary since it began (values stay hidden), and the
    // person-moved note if they loaded a new document. `None` if no turn.
    //
    // `None` in place of whether the document is new: they are in another tab
    // now, and what became of the page they did it on is not to be seen here.
    fn end_turn(&mut self, done: bool) -> Option<(Observation, TurnKind, Option<bool>)> {
        let turn = self.person_turn.take()?;
        self.between(|browser| browser.settle());
        let after = self.full_snapshot();
        let generation = self.state.document_generation();
        let new_document = generation != turn.generation_before;
        let same_tab = turn.tab == self.tab;
        let moved = turn.moved || generation != turn.generation;
        let mut observation = self.report(&ObserveOptions::default(), moved);
        observation.changed = Some(self.changes(
            (&turn.before, turn.tab_before, turn.generation_before),
            &after,
        ));
        if same_tab {
            observation.notes.extend(turn.note);
        } else {
            let from = self.number_of(turn.tab).unwrap_or_default();
            let what = match self.state.0.gone_agent_tab(turn.tab) {
                Some(_) => "closed itself while the person was doing this step",
                None => "is not where the person ended this step",
            };
            let check = if done {
                "; check here whether it worked"
            } else {
                ""
            };
            let note = format!("tab t{from} {what}{check}");
            observation.notes.push(note);
        }
        observation.notes.extend(turn.what_else);
        Some((observation, turn.kind, same_tab.then_some(new_document)))
    }

    /// The person chose "I'll do it myself" on the approval card (window
    /// mode). The held action is dropped — it never runs as the agent's —
    /// but not refused: what they do now may send it again, from a script.
    /// Nothing is reported to the agent yet: `finish_take_over` does that,
    /// with what the person changed from here on. Returns the action, for the
    /// refusal memory if they won't do it.
    pub fn take_over(&mut self) -> Result<GatedAction, AgentError> {
        let (call, tab) = self.take_question()?;
        self.drop_events();
        let sent = self.on_page(tab, |page| page.held_was_sent()) == Some(true);
        let action = self.on_page(tab, BrowserState::take_held).flatten();
        self.drop_question();
        self.state.0.drop_agent_events();
        let action = action.ok_or(AgentError::NothingPending)?;
        self.begin_turn(TurnKind::TakeOver(action.clone(), sent), Some(call));
        Ok(action)
    }

    /// The person ended a take-over: `done` = "I'm done — hand back",
    /// else "I won't do it", which is a refusal. The observation now, with a `changed:`
    /// summary since they took it over and a note saying which.
    pub fn finish_take_over(&mut self, done: bool) -> Observation {
        let Some((mut observation, kind, _)) = self.end_turn(done) else {
            return self.observe(&ObserveOptions::default());
        };
        if let TurnKind::TakeOver(action, sent) = kind
            && !done
        {
            self.state.session().agent_policy().record_denial(&action);
            if sent {
                observation.notes.push(SENT_THEMSELVES.into());
            }
        }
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
        self.state.session().agent_policy().forget_denial(action)
    }

    /// The person won't do the step `begin_handoff` began: it is over.
    pub fn cancel_handoff(&mut self) {
        self.person_turn = None;
    }

    /// The person says they're done: the observation now, with a
    /// `changed:` summary since `begin_handoff` (values stay hidden).
    pub fn finish_handoff(&mut self) -> Observation {
        let Some((mut observation, kind, new_document)) = self.end_turn(true) else {
            return self.observe(&ObserveOptions::default());
        };
        let TurnKind::Password(field) = kind else {
            return observation;
        };
        // (Sent from a frame, the page stays and the frame's document goes.)
        let Some(new_document) = new_document else {
            return observation;
        };
        if self.has_crashed() {
            let note = "the person was done, but the page they were on crashed: look whether what they did went through";
            observation.notes.push(note.into());
            return observation;
        }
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
        self.uncovered_point(id, point)
    }

    /// `point`, where a click on `id` lands, or where it does once `id` is
    /// scrolled out from under what covers it there.
    fn uncovered_point(&mut self, id: NodeId, point: (f32, f32)) -> Result<(f32, f32), AgentError> {
        let Err(refused) = self.refuse_if_intercepted(id, point) else {
            return Ok(point);
        };
        if !self.scroll_clear(id) {
            return Err(refused);
        }
        let rect = self
            .reach_rect(id, true)
            .map_err(|why| self.not_interactable(id, why))?;
        let point = self.click_point(id, rect)?;
        self.refuse_if_intercepted(id, point)?;
        Ok(point)
    }

    /// Scroll the page's `id` to the middle, out from under a header that
    /// stays on top — where a link to a place in the page leaves what comes
    /// next. Only if it can be pressed there: under a dialog nothing moves.
    fn scroll_clear(&mut self, id: NodeId) -> bool {
        let (serial, node) = split_id(id);
        if serial != 0 {
            return false;
        }
        let scope = &self.state;
        let viewport = self.reach_viewport(serial);
        let Some(view) = scope.current_view() else {
            return false;
        };
        let Some(scrolled) = reach::click_scroll(
            &view.layout_root,
            &view.scrolls,
            &view.clips,
            &scope.frame_scroll(),
            node,
            scope.scroll_offset,
            viewport,
            view.document_height,
            view::ScrollAlign::Center,
        ) else {
            return false;
        };
        let at = scrolled
            .state
            .with_page(scrolled.page, Some((viewport.width, viewport.height)));
        let clear = reach::in_view_centre(scrolled.visible, scrolled.page, viewport)
            .is_some_and(|point| self.interceptor(scope, serial, node, point, &at).is_none());
        if clear {
            let page = (ScrollMoveTarget::Viewport, scrolled.page);
            let boxes = scrolled.steps.into_iter();
            let boxes = boxes.map(|(container, y)| (ScrollMoveTarget::Box(container), y));
            let moves = boxes.chain([page]).map(|(target, y)| ScrollMove {
                frame: serial,
                target,
                y,
            });
            self.send_scroll(moves.collect());
        }
        clear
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
            if let Ok(point) = self.uncovered_point(label, point) {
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
                    view::ScrollAlign::CentreIfNeeded,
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
                    url: self.state.session().hide_secrets(&url),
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
            if let Some(by) = self.interceptor(scope, serial, target, point, &scope.frame_scroll())
            {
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

    /// What takes a click at `point` of document `scope`'s window, scrolled
    /// as `scroll`, when it isn't `target`.
    fn interceptor(
        &self,
        scope: &BrowserState,
        serial: u32,
        target: NodeId,
        point: (f32, f32),
        scroll: &view::ScrollState,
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
            scroll,
            scroll.page(),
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
                view::ScrollAlign::CentreIfNeeded,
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
        self.state
            .0
            .agent_frame(self.tab, self.window_size(), &input);
    }

    // A frame of the running pages, and what they ask of the tabs. Without a
    // window the agent's other tabs get their turn.
    // (Before that they hear what was said in the last one: what they do about
    // it is laid out then.)
    fn run_frame(&mut self) {
        self.serve_tabs();
        for _ in 0..MESSAGE_HOPS {
            self.take_up_hearers();
            let running = self.running();
            if !self.state.0.agents_hear(self.window_size(), &running) {
                break;
            }
            self.hops += 1;
            self.serve_tabs();
        }
        self.frame(WindowInput::default());
        for tab in self.running().into_iter().skip(1) {
            let input = WindowInput {
                from_agent: true,
                ..WindowInput::default()
            };
            self.state.0.agent_frame(tab, self.window_size(), &input);
        }
        self.serve_tabs();
        if !self.windowed && self.tab_count() > 1 {
            let (size, running) = (self.window_size(), self.running());
            let clock = self.state.js.clock_now_ms();
            // (With a clock of its own `still_loading` lands them.)
            let lands = self.clock.is_none();
            self.state.0.run_agents_behind(size, clock, &running, lands);
            self.follow();
        }
    }

    // With several tabs the engine's clock stands still, and no script runs,
    // while a page of one is on its way: which timers go off meanwhile must not
    // depend on how fast the server is. (docs/tabs.md "결정성")
    fn still_loading(&mut self) -> bool {
        if self.clock.is_none() || self.windowed {
            return false;
        }
        self.serve_tabs();
        if self.tab_count() < 2 {
            return false;
        }
        let loading = self.state.0.land_agents(self.window_size());
        self.serve_tabs();
        loading
    }

    // What the running pages look like: the same twice is a quiet frame.
    fn looks(&self) -> Vec<(u32, u64, Option<Url>)> {
        let running = self.running().into_iter();
        let look = |tab| {
            let page = self.state.0.agents_page(tab)?;
            let revision = page.parsed_document.borrow().revision();
            Some((tab, revision, page.current_url.clone()))
        };
        running.filter_map(look).collect()
    }

    fn any_running(&self, is: impl Fn(&BrowserState) -> bool) -> bool {
        let mut running = self.running().into_iter();
        running.any(|tab| self.state.0.agents_page(tab).is_some_and(&is))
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
        self.settle_until(|_| false)
    }

    // `settle`, or until `stop` (then `false`).
    fn settle_until(&mut self, stop: impl Fn(&Self) -> bool) -> bool {
        let settled = self.settled_or_stopped(stop);
        self.last_settled = Some(settled);
        self.settled_generation = self.state.document_generation();
        settled
    }

    fn settled_or_stopped(&mut self, stop: impl Fn(&Self) -> bool) -> bool {
        let started = Instant::now();
        let mut quiet = 0;
        let mut frames = 0;
        let mut last = self.looks();
        self.hops = 0;
        while frames < MAX_SETTLE_FRAMES {
            if self.still_loading() {
                quiet = 0;
                if started.elapsed() > self.config.settle_timeout {
                    // (What its scripts did so far is laid out.)
                    self.run_frame();
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            if let Some(clock) = &self.clock {
                clock.advance(FRAME_MS);
            }
            let hops = self.hops;
            self.run_frame();
            if stop(self) || self.hops >= MAX_SETTLE_HOPS {
                break;
            }
            let talking = self.hops != hops || self.state.0.agents_have_messages();

            let navigating =
                self.any_running(|page| page.has_pending_navigation() || page.has_deferred_loads());
            if !navigating {
                frames += 1;
            }
            // A ResizeObserver observation not yet checked, or a delivery
            // whose callback may change a size (compat round 6 2b), keeps
            // the page busy like a near timer.
            let timer_soon = self.any_running(|page| {
                page.js.next_timer_deadline().is_some_and(|deadline| {
                    deadline.saturating_sub(page.js.clock_now_ms()) <= TIMER_HORIZON_MS
                }) || page.js.has_pending_resize_observations()
            });
            let looks = self.looks();
            let unchanged = looks == last;
            last = looks;

            if !navigating && !timer_soon && !talking && unchanged {
                quiet += 1;
                if quiet >= QUIET_FRAMES {
                    return true;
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
        false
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
