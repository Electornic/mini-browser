// The browser thread (docs/concept.md "프로세스·스레드 배치"). `AgentBrowser`
// holds `Rc`s (DOM, JS runtime) and can't leave the thread it was built on,
// so the MCP server (tokio, other thread) sends it `Job`s over a channel and
// awaits each reply on a oneshot. Jobs run strictly one at a time.

use std::collections::{BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use mb_agent::{
    AgentBrowser, AgentError, ApproveMode, CallWas, NO_TAB, NO_TAB_HINT, Observation,
    ObserveOptions, PendingWait, QuestionGone, Scope, Screenshot, TabCrash, TabPage, WaitCondition,
    without_query,
};
use mb_page::dom::NodeId;
use mb_page::net::Url;
use mb_page::state::policy::GatedAction;
use mb_page::state::{ByPerson, MovedBy};
use tokio::sync::oneshot;

use mb_page::state::GoneTab;

use crate::cli::Options;
use crate::session_log::{
    SessionLog, StepRecord, Target, is_answer, is_their_step, resolved_by, result_record, target_of,
};

mod tool;
pub use tool::encode_rgb_png;
pub(crate) use tool::{ToolError, error_reply, execute, observation_reply};
use tool::{add_note, parse_id, tell_approval, tells, tells_of_closing, wait_condition};

// Debug is hand-written below: `Type.text` may be a (test) password, and
// requests end up in logs and in the repeat-tracker key.
#[derive(Clone, PartialEq)]
pub enum Request {
    Navigate {
        url: String,
    },
    Observe {
        full: bool,
        cursor: usize,
    },
    Click {
        id: String,
    },
    /// The `hover` tool (compat round 5 1b).
    Hover {
        id: String,
    },
    Type {
        id: String,
        text: String,
        clear: bool,
        submit: bool,
    },
    Press {
        key: String,
    },
    /// `id`: scroll the scroll container holding that element (compat
    /// round 5 1c); `None` = the page.
    Scroll {
        dy: f64,
        id: Option<String>,
    },
    Back,
    Forward,
    Screenshot,
    WaitFor {
        text: Option<String>,
        id: Option<String>,
        timeout_ms: u64,
    },
    /// The `tabs` tool (docs/tabs.md "도구와 관찰").
    Tabs(TabsAction),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TabsAction {
    List,
    Open {
        url: String,
    },
    /// The numbers are of the agent's tabs.
    Select {
        tab: u32,
    },
    Close {
        tab: u32,
    },
}

impl TabsAction {
    /// From what the tool is called with.
    pub fn parse(
        action: &str,
        url: Option<String>,
        tab: Option<String>,
    ) -> Result<Self, &'static str> {
        let number = || {
            let tab = tab.as_deref().and_then(|tab| tab.trim().strip_prefix('t'));
            let number = tab.and_then(|number| number.parse().ok());
            number.ok_or("this `action` needs the `tab`, like \"t2\".")
        };
        Ok(match action {
            "list" => Self::List,
            "open" => Self::Open {
                url: url.ok_or("`open` needs a `url`.")?,
            },
            "select" => Self::Select { tab: number()? },
            "close" => Self::Close { tab: number()? },
            _ => return Err("`action` must be \"list\", \"open\", \"select\" or \"close\"."),
        })
    }
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Request::Navigate { url } => f.debug_struct("Navigate").field("url", url).finish(),
            Request::Observe { full, cursor } => f
                .debug_struct("Observe")
                .field("full", full)
                .field("cursor", cursor)
                .finish(),
            Request::Click { id } => f.debug_struct("Click").field("id", id).finish(),
            Request::Hover { id } => f.debug_struct("Hover").field("id", id).finish(),
            Request::Type {
                id,
                text,
                clear,
                submit,
            } => f
                .debug_struct("Type")
                .field("id", id)
                .field(
                    "text",
                    &format_args!("<redacted, {} chars>", text.chars().count()),
                )
                .field("clear", clear)
                .field("submit", submit)
                .finish(),
            Request::Press { key } => f.debug_struct("Press").field("key", key).finish(),
            Request::Scroll { dy, id } => f
                .debug_struct("Scroll")
                .field("dy", dy)
                .field("id", id)
                .finish(),
            Request::Back => f.write_str("Back"),
            Request::Forward => f.write_str("Forward"),
            Request::Screenshot => f.write_str("Screenshot"),
            Request::WaitFor {
                text,
                id,
                timeout_ms,
            } => f
                .debug_struct("WaitFor")
                .field("text", text)
                .field("id", id)
                .field("timeout_ms", timeout_ms)
                .finish(),
            Request::Tabs(action) => f.debug_tuple("Tabs").field(action).finish(),
        }
    }
}

#[derive(Debug)]
pub enum Reply {
    /// (browser block, page block) — sent as two content items.
    Observation {
        browser: String,
        page: String,
    },
    Screenshot {
        png: Vec<u8>,
        width: usize,
        height: usize,
        /// Origin of the page shown, for the untrusted label.
        origin: Option<String>,
    },
    Error(ErrorReport),
}

impl Reply {
    fn is_crash(&self) -> bool {
        matches!(self, Reply::Error(report) if report.code == "engine_crashed")
    }

    fn has_observation(&self) -> bool {
        match self {
            Reply::Observation { .. } => true,
            Reply::Error(report) => report.observation.is_some(),
            Reply::Screenshot { .. } => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ErrorReport {
    pub code: String,
    pub message: String,
    pub hint: String,
    pub repeat_count: u32,
    /// The page after the failure, when the error carries one.
    pub observation: Option<(String, String)>,
    /// Page-written details of the error, already labelled as untrusted
    /// page content (`AgentError::page_content` — what took an intercepted
    /// click). Sent as its own content item after the error JSON, never
    /// inside `message`/`hint`.
    pub page: Option<String>,
}

pub struct Job {
    pub request: Request,
    pub reply: oneshot::Sender<Reply>,
}

/// From the third identical failure in a row the hint stops helping and
/// starts telling the model to stop (docs/concept.md "에러 응답 형식").
const REPEAT_LIMIT: u32 = 3;
const STOP_REPEATING: &str =
    "Stop repeating this action. Try a different approach or ask the user.";

#[derive(Default)]
struct RepeatTracker {
    last: Option<(String, String)>,
    count: u32,
}

impl RepeatTracker {
    fn failure(&mut self, request: &Request, code: &str) -> u32 {
        let key = (format!("{request:?}"), code.to_string());
        if self.last.as_ref() == Some(&key) {
            self.count += 1;
        } else {
            self.last = Some(key);
            self.count = 1;
        }
        self.count
    }

    fn success(&mut self) {
        self.last = None;
        self.count = 0;
    }
}

/// One line of the observation window's action timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineEntry {
    /// e.g. "click e24", "type e22 (8 chars)". Never the typed text.
    pub label: String,
    /// `None` = succeeded, `Some(code)` = failed with that error code.
    pub error: Option<String>,
}

const TIMELINE_LEN: usize = 50;

/// A parked call returns `still_waiting` after this long and the agent
/// calls again to keep waiting: HTTP clients give up on a tool call at
/// about 60 s (Claude Code), people take longer than that to type a
/// password.
const PARK_REPLY_AFTER: Duration = Duration::from_secs(45);

/// How long a card is up before its buttons take a press: a double click on
/// Approve, or a press made before the card was painted, must not answer a
/// question the person hasn't read — which one comes, and when, is the page's
/// choice.
const CARD_REST: Duration = Duration::from_secs(1);

/// The browser plus everything that survives across requests: repeat
/// tracking, the timeline, and how to rebuild after a panic. Both the
/// headless loop (`run`) and the observation window drive it.
pub struct Worker {
    options: Options,
    browser: AgentBrowser,
    repeats: RepeatTracker,
    timeline: Vec<TimelineEntry>,
    parked: Option<Parked>,
    // A question of a page's with no call of the agent's running (window
    // mode), and what the agent has not heard of those: a note each.
    alone: Option<Alone>,
    alone_notes: Vec<String>,
    // Those of a result that the agent may not have got yet.
    alone_told: Vec<String>,
    alone_answered: bool,
    // The page (document) under whose card a call waited and did not run, once
    // the agent has got it, and whether something went out at a card since the
    // agent saw a page.
    alone_kept: Option<u64>,
    alone_sent: bool,
    // Those that waited under it and were told to come again, until the agent
    // has seen a page after it.
    alone_missed: Vec<Request>,
    // The call that runs now has waited under one.
    after_card: bool,
    // Window mode: a `wait_for` the frames are checking (it must not block
    // the window), and jobs that arrived meanwhile, in order.
    page_wait: Option<PageWait>,
    deferred: VecDeque<Queued>,
    // The person answered while no call was attached: the reply waits for
    // the agent's next identical call.
    unclaimed: Option<Unclaimed>,
    // How long a call stays parked before it returns `still_waiting`.
    park_reply_after: Duration,
    // `--log`: one line per finished call (G5a). Also started / stopped
    // by the person from the ⋮ menu ("Record this session"); each start
    // bumps `log_generation` so a call that began under another log (or
    // none) isn't written into this one.
    log: Option<SessionLog>,
    log_generation: u64,
    recording_since: Option<std::time::Instant>,
    // The page when the person started recording: the first step's
    // `person_moved` is about changes since then, not since the agent's
    // last result (which the recording doesn't hold).
    record_baseline: Option<PageKey>,
    // What the agent last received: the two observation blocks of its
    // latest result that carried them ("What the agent sees").
    seen: Option<Seen>,
    // What the agent has been shown.
    shown: Shown,
    // What it had been shown when it made the call that runs now, if that had
    // to wait.
    shown_then: Option<Shown>,
    // Its tabs once the last call was over, and how many it had had.
    tabs_left: Option<(Vec<TabPage>, u32)>,
    // The person paused the agent from the window's ⋮ menu: no agent call
    // runs until they resume. The one call holding meanwhile (parked like
    // an approval: `paused` after `park_reply_after`, re-attach by
    // repeating it).
    paused: bool,
    // The person is in a tab of their own (`follow_tabs`): the same.
    away: bool,
    acts: u64,
    // A window paints the cards: one that isn't painted yet takes no press.
    windowed: bool,
    held: Option<Held>,
    // The engine panicked in the agent's page while no call ran.
    crashed: Option<u32>,
    // The receipt the last refusal card left (Deny, or "I won't do it"
    // after taking a step over): what was refused, with "Forget this
    // refusal". Until forgotten or replaced by the next one.
    refusal: Option<Refusal>,
    // The agent's tabs it knows of, and those of them it has been told the
    // person closed, by number.
    known_tabs: BTreeSet<u32>,
    // Those a result has shown.
    shown_tabs: BTreeSet<u32>,
    told_closed: BTreeSet<u32>,
}

/// A refusal the person made on a card, as its receipt shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// As the card showed it ("POST http://…/signup").
    pub action: String,
    /// "I won't do it" after taking the step over (vs Deny).
    pub taken_over: bool,
    // What the refusal memory holds, for "Forget this refusal".
    gated: GatedAction,
}

/// The result of a call the person answered for when its client had gone: for
/// the same call again.
struct Unclaimed {
    request: Request,
    reply: Reply,
    /// The document it is about, and the tab that is in.
    document: u64,
    tab: u32,
    /// The numbers of the tabs there were.
    tabs: Vec<u32>,
}

/// What the last result the agent got was of: not one that waits in
/// `unclaimed`, or went to a client that had given up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Shown {
    // The document of the last one that shows one.
    page: Option<u64>,
    // The same for one with ids in it (a picture has none).
    ids: Option<u64>,
    // Which of its tabs the agent was in then (`AgentBrowser::tab`): what it
    // calls is meant for that.
    tab: Option<u32>,
}

/// A call that came while a `wait_for` was under way.
struct Queued {
    job: Job,
    // What the agent had been shown when it came.
    shown: Shown,
}

/// An agent call that arrived while the agent was paused, or the person in a
/// tab of their own.
struct Held {
    request: Request,
    // None once it answered `paused` or `person_away` (or its client gave up).
    reply: Option<oneshot::Sender<Reply>>,
    since: std::time::Instant,
    // The document when it came, of the tab it is meant for.
    document: u64,
    // What the agent had been shown when it came.
    shown: Shown,
    // The person was in another tab for some of the time.
    away: bool,
    // They were asked something of the page's meanwhile.
    asked: bool,
}

/// An approval card that is no call's: what a page tried by itself while none
/// ran. The answer is for the page, and the agent hears of it with its next
/// result.
struct Alone {
    waiting: Waiting,
    // The number of the tab.
    tab: Option<u32>,
    asked: std::time::Instant,
    painted: Option<std::time::Instant>,
}

impl Alone {
    fn action(&self) -> &str {
        match &self.waiting {
            Waiting::Approval { action, .. } => action,
            Waiting::Handoff { .. } | Waiting::TakenOver { .. } => "",
        }
    }
}

/// The outcome of an approval card answered by an allowed-sites edit.
pub const SITE_REMOVED: &str = "outside the allowed sites now";

/// The person approved, but it could not go out any more.
pub const NOT_SENT: &str = "approved, not sent";
pub const NOT_DONE: &str = "taken over, not done";

/// The page that asked is another one now, and the question gone with it.
pub const PAGE_LEFT: &str = "the page changed";

/// The tab the card was about is gone, and the question with it.
pub const TAB_CLOSED: &str = "its tab was closed";

/// Trusted note on a result that waited for the person to resume.
const RESUMED_NOTE: &str =
    "the person paused you from the window; this call ran after they resumed";

/// The same for the person coming back from a tab of theirs.
const BACK_NOTE: &str = "the person was in another tab; this call ran after they came back";

/// A `wait_for` the window's frames are checking.
struct PageWait {
    job: Job,
    wait: PendingWait,
    context: StepContext,
    /// The last tab there was when it began.
    last_tab: u32,
}

/// What a session-log line needs from before the action ran.
#[derive(Debug, Clone, Default)]
struct StepContext {
    /// The log generation the step began under (None = not recording).
    log: Option<u64>,
    target: Option<Target>,
    person_moved: bool,
    /// It was meant for another tab, and only answered.
    not_run: bool,
    /// What was in the agent's tabs.
    pages: Vec<TabPage>,
    /// The agent's tab it ran in, if it had several.
    tab: Option<u32>,
    approve: ApproveMode,
    /// The allowed sites the action started under.
    allow_origins: Vec<String>,
    /// A `wait_for`: what its cards asked about (`policy::loggable`).
    asked: Vec<String>,
    /// Under its card a page opened a tab, or went elsewhere in one.
    went_on: bool,
}

/// (document generation, URL): which page the browser is on.
type PageKey = (u64, Option<String>);

/// The observation text the agent last received, for the window's "What
/// the agent sees" viewer. Exactly the two blocks sent; never sent back.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub browser: String,
    pub page: String,
    /// The call it answered, with the error code if it failed
    /// ("click e26 · approval_denied").
    pub from: String,
}

impl Seen {
    fn of(request: &Request, reply: &Reply) -> Option<Seen> {
        let (browser, page, from) = match reply {
            Reply::Observation { browser, page } => (browser, page, request.label()),
            Reply::Error(ErrorReport {
                code,
                observation: Some((browser, page)),
                ..
            }) => (browser, page, format!("{} · {code}", request.label())),
            _ => return None,
        };
        Some(Seen {
            browser: browser.clone(),
            page: page.clone(),
            from,
        })
    }
}

/// The session log as the window shows it (REC pill, recording card).
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// The file, once the first step created it; else where it will go.
    pub file: Option<std::path::PathBuf>,
    pub dir: std::path::PathBuf,
    pub steps: u64,
    pub since: std::time::Instant,
}

impl Worker {
    pub fn new(options: Options) -> Self {
        let browser = new_browser(&options);
        let log = options.log.as_ref().map(|path| {
            SessionLog::create(path, &options).unwrap_or_else(|error| {
                eprintln!("mb-mcp: --log {}: {error}", path.display());
                std::process::exit(2);
            })
        });
        let recording_since = log.as_ref().map(|_| std::time::Instant::now());
        Self {
            options,
            browser,
            repeats: RepeatTracker::default(),
            timeline: Vec::new(),
            parked: None,
            alone: None,
            alone_notes: Vec::new(),
            alone_told: Vec::new(),
            alone_answered: false,
            alone_kept: None,
            alone_sent: false,
            alone_missed: Vec::new(),
            after_card: false,
            page_wait: None,
            deferred: VecDeque::new(),
            unclaimed: None,
            park_reply_after: PARK_REPLY_AFTER,
            log,
            log_generation: 0,
            recording_since,
            record_baseline: None,
            seen: None,
            shown: Shown::default(),
            shown_then: None,
            tabs_left: None,
            paused: false,
            away: false,
            acts: 0,
            windowed: false,
            held: None,
            crashed: None,
            refusal: None,
            known_tabs: BTreeSet::new(),
            shown_tabs: BTreeSet::new(),
            told_closed: BTreeSet::new(),
        }
    }

    /// For the observation window: the person can open tabs of their own in it
    /// (docs/tabs.md "사람이 다른 탭에 있을 때").
    pub fn in_window(options: Options) -> Self {
        let mut worker = Self::new(options);
        worker.browser.open_window();
        worker.browser.set_between_calls(true);
        worker.windowed = true;
        worker
    }

    /// The observation the agent last received (window viewer).
    pub fn seen(&self) -> Option<&Seen> {
        self.seen.as_ref()
    }

    // Send a final reply, remembering its observation if it got there: whether
    // the agent has seen a page with it.
    fn deliver(&mut self, request: &Request, sender: oneshot::Sender<Reply>, reply: Reply) -> bool {
        let of = (self.document(), self.browser.tab());
        let tabs = self.tab_numbers();
        self.deliver_of(of, tabs, request, sender, reply)
    }

    // The tabs after `last` came of a call of the agent's: it is to hear if the
    // person closes one, also when no result has shown it yet.
    fn know_tabs(&mut self, last: u32) {
        let tabs = self.tab_numbers().into_iter();
        self.known_tabs.extend(tabs.filter(|number| *number > last));
    }

    fn shows_tabs(&mut self, tabs: Vec<u32>) {
        self.known_tabs.extend(&tabs);
        self.shown_tabs.extend(tabs);
    }

    // The tabs that `reply` tells were closed.
    fn closed_as_told(&self, reply: &Reply) -> Vec<u32> {
        let gone = self.browser.gone_tabs();
        let told = gone.filter(|gone| tells_of_closing(reply, gone));
        told.map(|gone| gone.number).collect()
    }

    fn tab_numbers(&self) -> Vec<u32> {
        let tabs = self.browser.pages().into_iter();
        tabs.map(|tab| tab.number).collect()
    }

    // The same for a reply about a document in a tab that may be gone by now.
    fn deliver_of(
        &mut self,
        (document, tab): (u64, u32),
        tabs: Vec<u32>,
        request: &Request,
        sender: oneshot::Sender<Reply>,
        reply: Reply,
    ) -> bool {
        let seen = Seen::of(request, &reply);
        let shows = seen.is_some() || matches!(reply, Reply::Screenshot { .. });
        let closed = self.closed_as_told(&reply);
        let refusals = self.browser.told_refusals(|note| tells(&reply, note));
        let alone = self.told_alone(&reply);
        if sender.send(reply).is_err() {
            self.browser.tell_again(refusals);
            self.tell_alone_again(alone);
            return false;
        }
        self.told_closed.extend(closed);
        if shows {
            self.shown.page = Some(document);
            if self.alone.is_none() {
                self.alone_missed.clear();
                self.alone_sent = false;
            }
        }
        // (A picture does not say which tab it is of.)
        if seen.is_some() {
            self.shown.tab = Some(tab);
            self.shown.ids = Some(document);
            self.seen = seen;
            self.shows_tabs(tabs);
        }
        shows
    }

    // As `AgentBrowser::told_refusals`, for what became of the pages' own cards.
    fn told_alone(&mut self, reply: &Reply) -> Vec<String> {
        let told = self.alone_told.extract_if(.., |note| tells(reply, note));
        told.collect()
    }

    fn tell_alone_again(&mut self, notes: Vec<String>) {
        self.alone_notes.retain(|note| !notes.contains(note));
        self.alone_notes.splice(..0, notes);
    }

    fn document(&self) -> u64 {
        self.browser.state().document_generation()
    }

    // What the agent had been shown when it made the call that runs now.
    fn knows(&self) -> Shown {
        self.shown_then.unwrap_or(self.shown)
    }

    // The page open now is the one the agent was shown last, and no other is
    // on its way. (Another address is no other page: a page changes its own as
    // one scrolls. A tab with nothing in it has nothing to go wrong in.)
    fn agent_knows_page(&self) -> bool {
        let state = self.browser.state();
        let known = state.current_url.is_none() || self.knows().page == Some(self.document());
        known && !state.has_pending_navigation()
    }

    // The ids handed out last are ones the agent was given. Not so once a
    // result that names them reached nobody: an id the agent has from the page
    // before may be another element's here.
    fn agent_knows_ids(&self) -> bool {
        let of = self.browser.ids_document();
        of != self.document() || self.knows().ids == Some(of)
    }

    /// The person started recording from the ⋮ menu. Person-only: no MCP
    /// tool or `Request` reaches this. Same rules as `--log DIR/`: a new
    /// `run-<pid>-<n>.jsonl`, created atomically and owner-only at the
    /// agent's first call after this. Into `--log`'s directory if it
    /// named one, else `DEFAULT_RECORD_DIR` (a `--log FILE` from launch
    /// is never reopened — that would overwrite it).
    pub fn start_recording(&mut self) -> Result<(), String> {
        if self.log.is_some() {
            return Ok(());
        }
        let dir = self.record_dir();
        let page = self.browser.state();
        let session = page.session().clone();
        let url = page.current_url.as_ref().map(|url| url.to_string());
        // (Or the one it failed to open. An empty page has none.)
        let url = url.or_else(|| page.address());
        let url = url.map(|url| session.hide_secrets(&url));
        // (Then it is the person coming there that lets the call go on: a replay
        // begins with no tab, as before that call.)
        let (waits, mut start) = (self.browser.waits_in_new_tab(), self.browser.start_tabs());
        for tab in &mut start.open {
            tab.url = tab.url.take().map(|url| session.hide_secrets(&url));
        }
        let url = url.filter(|_| self.browser.has_tab() && !waits);
        let log = SessionLog::create(&dir, &self.options)
            .map_err(|error| format!("{}: {error}", dir.display()))?
            .starting_at(url)
            .with_tabs(&start);
        self.log = Some(log);
        self.tabs_left = Some(match waits {
            true => (Vec::new(), start.last),
            false => self.tabs_now(),
        });
        self.browser.forget_by_person();
        self.alone_answered = false;
        self.log_generation += 1;
        self.recording_since = Some(std::time::Instant::now());
        self.record_baseline = Some(self.page_key());
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn record_into(&mut self, dir: &std::path::Path) {
        self.options.log = Some(dir.to_path_buf());
        self.start_recording().unwrap();
    }

    /// The person stopped recording: the file is closed (it was flushed
    /// after every line). A call still running isn't written anywhere.
    pub fn stop_recording(&mut self) {
        self.log = None;
        self.recording_since = None;
        self.record_baseline = None;
    }

    /// The session log being written, if any (`--log` or the ⋮ menu).
    pub fn recording(&self) -> Option<Recording> {
        let log = self.log.as_ref()?;
        let dir = if crate::session_log::is_dir_path(log.path()) {
            log.path().to_path_buf()
        } else {
            log.path()
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default()
        };
        Some(Recording {
            file: log.file().map(std::path::Path::to_path_buf).or_else(|| {
                (!crate::session_log::is_dir_path(log.path())).then(|| log.path().to_path_buf())
            }),
            dir,
            steps: log.steps(),
            since: self.recording_since.unwrap_or_else(std::time::Instant::now),
        })
    }

    fn record_dir(&self) -> std::path::PathBuf {
        match &self.options.log {
            Some(path) if crate::session_log::is_dir_path(path) => path.clone(),
            _ => std::path::PathBuf::from(crate::session_log::DEFAULT_RECORD_DIR),
        }
    }

    fn page_key(&self) -> PageKey {
        let state = self.browser.state();
        (
            state.document_generation(),
            state.current_url.as_ref().map(|u| u.to_string()),
        )
    }

    pub fn has_tab(&self) -> bool {
        self.browser.has_tab()
    }

    pub fn browser(&mut self) -> &mut AgentBrowser {
        &mut self.browser
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    pub fn timeline(&self) -> &[TimelineEntry] {
        &self.timeline
    }

    /// Headless: run one request and reply. Nothing ever waits for a
    /// person here (`--approve ask` requires the window).
    pub fn process(&mut self, request: &Request) -> Reply {
        let reply = self.reply_to(request);
        let seen = Seen::of(request, &reply);
        let closed = self.closed_as_told(&reply);
        self.replied(seen, closed, true);
        reply
    }

    fn reply_to(&mut self, request: &Request) -> Reply {
        let elsewhere = self.meant_for_other_tab(request);
        let context = StepContext {
            not_run: elsewhere.is_some(),
            ..self.begin_step(request)
        };
        let result = self.execute_guarded(request, |browser| match elsewhere {
            Some(tab) => Err(browser.other_tab(tab).into()),
            None => execute(browser, request),
        });
        let mut reply = self.conclude(request, result, None);
        self.tell_tab_left(request, &mut reply);
        self.log_step(request, &context, None, &reply);
        reply
    }

    // The agent has got the last of these, or nobody has. `closed`: the tabs it
    // tells were closed.
    fn replied(&mut self, seen: Option<Seen>, closed: Vec<u32>, got: bool) {
        let refusals = self.browser.told_refusals(|_| true);
        if !got {
            self.browser.tell_again(refusals);
            return;
        }
        self.told_closed.extend(closed);
        if seen.is_some() {
            self.shows_tabs(self.tab_numbers());
            self.seen = seen;
            self.shown.tab = Some(self.browser.tab());
        }
    }

    /// Window mode: like `process`, but an action that needs the person
    /// watching — approval in Ask mode, or a password handoff — is parked
    /// with its reply channel until `answer`. Only one can wait at a time.
    pub fn submit(&mut self, job: Job) {
        // The client cancelled it while it waited its turn: nobody wants it
        // done, and what is kept for the next call is not for this one.
        if job.reply.is_closed() {
            let label = format!("{} (not run: cancelled)", job.request.label());
            self.push_timeline(label, None);
            return;
        }
        // (Its last tab may have been closed since the last frame: a page that
        // crashed is gone with that, and what was asked there has ended.)
        if !self.paused && !self.browser.has_tab() {
            self.notice_crash();
            self.crashed = None;
            self.notice_closed_question();
        }
        let Some(job) = self.claim(job) else {
            return;
        };
        let job = match self.reattach(job) {
            Some(job) => job,
            None => return,
        };
        // (Before it: what a page tried since the last frame has its card.)
        self.ask_alone();
        if !self.paused && !self.browser.has_tab() {
            // (A step under a card that was no call's, and the call that waited.)
            self.notice_closed_question();
            self.notice_no_tab();
        }
        let Some(job) = self.claim(job).and_then(|job| self.if_it_has_a_tab(job)) else {
            return;
        };
        let missed = self.alone_missed.contains(&job.request);
        if self.stopped().is_some() {
            self.hold(job, missed);
            return;
        }
        // (It gets the page as it is now, as it was told.)
        if missed && self.not_under_its_card(&job.request) {
            self.show_after_card(job);
            return;
        }
        self.run_now(job, None);
    }

    // The person answered while the agent was away: `job` gets what came of
    // that if it repeats the request; any other call means it moved on.
    fn claim(&mut self, job: Job) -> Option<Job> {
        let Some(mut kept) = self.unclaimed.take() else {
            return Some(job);
        };
        if kept.request == job.request {
            self.crashed.take_if(|_| kept.reply.is_crash());
            if let Reply::Error(report) = &mut kept.reply
                && self.browser.has_tab()
                && report.hint.contains(NO_TAB_HINT)
            {
                // (It got one since.)
                let then = "The person closed the tabs you had then.";
                report.message = report.message.replace(NO_TAB, then);
                let now = "You have one again since: `observe` shows it.";
                report.hint = report.hint.replace(NO_TAB_HINT, now);
            }
            let of = (kept.document, kept.tab);
            self.deliver_of(of, kept.tabs, &kept.request, job.reply, kept.reply);
            return None;
        }
        let told = |note: &str| tells(&kept.reply, note);
        let refusals = self.browser.told_refusals(told);
        self.browser.tell_again(refusals);
        let alone = self.told_alone(&kept.reply);
        self.tell_alone_again(alone);
        Some(job)
    }

    // `request` waited under a page's own card, which is gone: whether it is not
    // to run before the agent has seen what became of that page. (Once for one
    // that goes on trying while the person refuses: the agent has looked since.)
    fn not_under_its_card(&self, request: &Request) -> bool {
        let again = self.alone_kept == Some(self.document()) && !self.alone_sent;
        let free = self.crashed.is_none() && self.parked.is_none();
        !MeantFor::of(request).looks() && free && !again
    }

    fn show_after_card(&mut self, job: Job) {
        let request = job.request.clone();
        if self.answer_unrun(job, ToolError::Asked) {
            self.alone_kept = Some(self.document());
        } else {
            self.miss(request);
        }
    }

    // The person closed all the agent's tabs: there is nothing to wait for,
    // and `job` is told so. Handed back if there is a tab, or once there is one
    // for it to wait in.
    fn if_it_has_a_tab(&mut self, job: Job) -> Option<Job> {
        if self.paused || self.browser.has_tab() {
            return Some(job);
        }
        if matches!(job.request, Request::Tabs(TabsAction::Open { .. })) {
            self.browser.wait_in_new_tab();
            return Some(job);
        }
        self.answer_without_tab(job);
        None
    }

    fn answer_without_tab(&mut self, job: Job) {
        // (A replay can't do this: as when the person moved.)
        let context = StepContext {
            person_moved: true,
            ..self.begin_step(&job.request)
        };
        let result = match &job.request {
            Request::Tabs(TabsAction::List) => {
                self.execute_guarded(&job.request, |b| Ok(observation_reply(b.list_tabs())))
            }
            _ => Err(ToolError::from(AgentError::NoTab {
                call: CallWas::NotRun,
            })),
        };
        let reply = self.conclude(&job.request, result, None);
        self.log_step(&job.request, &context, None, &reply);
        self.deliver(&job.request, job.reply, reply);
    }

    // The same for the call that waits for the person, `open` too: they closed
    // the tab it waited in.
    fn notice_no_tab(&mut self) {
        if self.paused || self.browser.has_tab() {
            return;
        }
        let Some(held) = self.held.take() else {
            return;
        };
        match held.reply.filter(|reply| !reply.is_closed()) {
            Some(reply) => self.answer_without_tab(Job {
                request: held.request,
                reply,
            }),
            None => {
                let label = format!("{} (not run: tab_closed)", held.request.label());
                self.push_timeline(label, Some("tab_closed".into()));
            }
        }
    }

    // Why no call may run now.
    fn stopped(&self) -> Option<ToolError> {
        if self.paused {
            return Some(ToolError::Paused);
        }
        if self.away {
            return Some(ToolError::PersonAway);
        }
        // (Under a step of the person's it is told of that at once.)
        let asked = self.alone.as_ref().filter(|_| self.parked.is_none());
        asked.map(|alone| ToolError::PageAsks(without_query(alone.action()).into()))
    }

    /// Whether the person is in the agent's tab or in one of their own, as the
    /// window has it now: after their input, and again after the frame. Once
    /// they leave no call runs, no page is read, and nothing of the agent's
    /// page is waited for until they are back; then what waited runs.
    pub fn follow_tabs(&mut self) {
        if !self.browser.shows_question() {
            // (Its card comes up anew.)
            if let Some(alone) = &mut self.alone {
                alone.painted = None;
            } else if let Some(parked) = &mut self.parked {
                parked.painted = None;
            }
        }
        // (From one tab of the agent's to another is not away, though that
        // one's page is not shown before the next frame.)
        let away = match self.away {
            true => !self.browser.shows_agent(),
            false => self.away_now(),
        };
        if away == self.away {
            return;
        }
        self.away = away;
        if away {
            if let Some(held) = &mut self.held {
                held.away = true;
            }
            self.end_page_wait(match self.browser.has_tab() {
                true => ToolError::PersonAway,
                false => ToolError::from(AgentError::NoTab {
                    call: CallWas::Waiting,
                }),
            });
            return;
        }
        // (The call that waited is the one to hear of it.)
        self.notice_crash();
        self.notice_closed_question();
        self.notice_left_question();
        // The allowed sites may have changed meanwhile.
        if self.browser.asks_outside_sites() {
            self.block_parked();
        }
        self.release_held();
        self.run_deferred();
    }

    /// The same once a frame is composed. True: it is the first of the agent's
    /// tab since the person was away. The window has to show it before
    /// anything runs there, which the next frame's `follow_tabs` does.
    pub fn after_frame(&mut self) -> bool {
        let back = self.away && self.browser.shows_agent();
        if !back {
            self.follow_tabs();
        }
        back
    }

    pub fn picture(&self) -> Picture {
        Picture {
            document: self.document(),
            frames: self.browser.state().frame_serials(),
            focus: self.browser.state().focus_at(),
            address_bar: self.browser.state().address_bar_focused,
            acts: self.acts,
        }
    }

    /// The person is asked something in another tab of the agent's than the one
    /// they are in.
    pub fn asks_elsewhere(&self) -> bool {
        self.waiting().is_some() && !self.away_now() && !self.browser.shows_question()
    }

    /// The person is to come to a tab of the agent's: it has something to ask
    /// there, or got the tab to go on in.
    pub fn wants_person(&self) -> bool {
        self.waiting().is_some() || (self.held.is_some() && self.browser.waits_in_new_tab())
    }

    /// The person is in a tab of their own in this very frame.
    pub fn away_now(&self) -> bool {
        !self.browser.has_front()
    }

    // A `wait_for` under way is over, with `why`.
    fn end_page_wait(&mut self, why: ToolError) {
        if let Some(page_wait) = self.page_wait.take() {
            self.browser.end_wait();
            let job = page_wait.job;
            let reply = self.conclude(&job.request, Err(why), None);
            let _ = job.reply.send(reply);
        }
        // Calls queued behind it now hold (or are told why).
        self.run_deferred();
    }

    // The same call as the parked one, after it answered `still_waiting`
    // (or its client gave up): wait on the question again. Hands any
    // other job back.
    fn reattach(&mut self, job: Job) -> Option<Job> {
        match &mut self.parked {
            Some(parked)
                if parked.request == job.request
                    && parked.reply.as_ref().is_none_or(|r| r.is_closed()) =>
            {
                parked.reply = Some(job.reply);
                parked.since = std::time::Instant::now();
                None
            }
            _ => Some(job),
        }
    }

    // Paused, or the person is away: the call waits for them. One call holds
    // at a time — the same call again re-attaches, a different one replaces
    // a call nobody waits on any more (the agent moved on), and a second
    // call while one is still attached is told why right away.
    // `missed`: it waited under a page's own card before.
    fn hold(&mut self, job: Job, missed: bool) {
        let now = std::time::Instant::now();
        // (Of the tab it is meant for, wherever the person was on their way.)
        let meant = self.meant_for_other_tab(&job.request);
        let document = meant.and_then(|tab| self.browser.document_in(tab));
        let document = document.unwrap_or_else(|| self.document());
        let away = self.away;
        let shown = self.knows();
        let why = self.stopped().unwrap_or(ToolError::Paused);
        let attached = |held: &Held| held.reply.as_ref().is_some_and(|r| !r.is_closed());
        let asked = self.alone.is_some() || missed;
        match &mut self.held {
            Some(held) if attached(held) => {
                if asked {
                    self.miss(job.request.clone());
                }
                let reply = self.conclude(&job.request, Err(why), None);
                let _ = job.reply.send(reply);
            }
            Some(held) if held.request == job.request => {
                held.reply = Some(job.reply);
                held.since = now;
                // (It knows more by now, perhaps.)
                (held.document, held.shown, held.away) = (document, shown, away);
                held.asked |= asked;
            }
            _ => {
                if let Some(before) = self.held.take().filter(|held| held.asked) {
                    self.miss(before.request);
                }
                self.held = Some(Held {
                    request: job.request,
                    reply: Some(job.reply),
                    since: now,
                    document,
                    shown,
                    away,
                    asked,
                });
            }
        }
    }

    // `request` did not run under a page's own card.
    fn miss(&mut self, request: Request) {
        if !self.alone_missed.contains(&request) {
            self.alone_missed.push(request);
        }
    }

    // Run the call now (or start its wait, or park it for the person).
    // `note`: a trusted note for its result, when it comes right away.
    fn run_now(&mut self, job: Job, note: Option<&'static str>) {
        if self.page_wait.is_some() {
            // Runs once the wait ends (`tick`).
            let shown = self.knows();
            self.deferred.push_back(Queued { job, shown });
            return;
        }
        // (Under a question it hears of that.)
        if self.parked.is_none()
            && let Some(tab) = self.crashed.take()
        {
            // (A replay can't do this: as when the person moved.)
            let context = StepContext {
                person_moved: true,
                target: None,
                ..self.begin_step(&job.request)
            };
            let crashed = self.crash_in(tab);
            let reply = self.conclude(&job.request, Err(crashed), None);
            self.log_step(&job.request, &context, None, &reply);
            self.deliver(&job.request, job.reply, reply);
            return;
        }
        let Some(job) = self.if_in_its_tab(job) else {
            return;
        };
        if let Request::WaitFor {
            text,
            id,
            timeout_ms,
        } = &job.request
            && self.parked.is_none()
        {
            let timeout = Duration::from_millis(*timeout_ms);
            let context = self.begin_step(&job.request);
            let begun = wait_condition(text, id).and_then(|condition| {
                self.browser
                    .begin_wait(condition, timeout)
                    .map_err(ToolError::from)
            });
            match begun {
                Ok(wait) => {
                    self.page_wait = Some(PageWait {
                        job,
                        wait,
                        context,
                        last_tab: self.browser.last_tab_number(),
                    });
                }
                Err(error) => {
                    let reply = self.conclude(&job.request, Err(error), None);
                    self.log_step(&job.request, &context, None, &reply);
                    self.deliver(&job.request, job.reply, reply);
                }
            }
            return;
        }
        if let Some(parked) = &self.parked {
            let busy = ToolError::Busy(parked.waiting.clone());
            let reply = self.conclude(&job.request, Err(busy), None);
            let _ = job.reply.send(reply);
            return;
        }
        let job = if self.windowed {
            // (First what is on its way: the log says who moved the page.)
            let meant_for = MeantFor::of(&job.request);
            let job = self.if_still_on(job, false, |now| match meant_for {
                MeantFor::Page => now.agent_knows_page(),
                MeantFor::Element => now.agent_knows_ids(),
                // (Told with the tab it is.)
                MeantFor::Anything | MeantFor::AnyTab => true,
            });
            // (What came in may have opened a tab.)
            match job.and_then(|job| self.if_in_its_tab(job)) {
                Some(job) => job,
                None => return,
            }
        } else {
            job
        };
        // (Or that tried to send something by itself. But a page that does so
        // again and again keeps no call waiting for more than one card.)
        if !self.after_card {
            self.ask_alone();
        }
        if self.alone.is_some() {
            self.hold(job, false);
            return;
        }
        let context = self.begin_step(&job.request);
        let result = self.execute_guarded(&job.request, |browser| execute(browser, &job.request));
        let waiting = match &result {
            Err(ToolError::Agent(AgentError::ApprovalPending { action })) => {
                Some(Waiting::Approval {
                    action: action.clone(),
                    follow_up: false,
                })
            }
            Err(ToolError::Agent(AgentError::HandoffRequired { id, .. }))
                if matches!(job.request, Request::Type { .. }) =>
            {
                self.browser.highlight(*id);
                self.browser.begin_handoff(*id);
                Some(Waiting::Handoff {
                    id: mb_agent::id_text(*id),
                })
            }
            _ => None,
        };
        match waiting {
            Some(waiting) => {
                // (Where they go to answer, what this did is not theirs.)
                let pages = self.browser.pages();
                let context = StepContext { pages, ..context };
                self.parked = Some(Parked::new(job, waiting, context, self.tabs_now()));
            }
            None => {
                let mut reply = self.conclude(&job.request, result, None);
                if let Some(note) = note {
                    add_note(&mut reply, note);
                }
                self.tell_tab_left(&job.request, &mut reply);
                self.log_step(&job.request, &context, None, &reply);
                self.deliver(&job.request, job.reply, reply);
            }
        }
    }

    /// The person paused the agent (⋮ menu). Person-only: no MCP tool
    /// reaches this. Calls from now on wait for `resume`; a `wait_for` in
    /// progress ends with `paused` (its result would be the person's
    /// page). A question card already on screen stays answerable.
    pub fn pause(&mut self) {
        if self.paused {
            return;
        }
        self.paused = true;
        self.end_page_wait(ToolError::Paused);
    }

    /// The person resumed the agent. The held call runs now, against the
    /// page as it is (ids are checked as usual), if its caller is still
    /// waiting; a call that already answered `paused` and wasn't repeated
    /// is dropped — the agent gets on with its next call.
    pub fn resume(&mut self) {
        if !self.paused {
            return;
        }
        self.paused = false;
        self.open_waits_in_new_tab();
        self.release_held();
        self.run_deferred();
    }

    // The call that waited for the person to resume wants a tab, and they closed
    // the last: it waits on, in the new one.
    fn open_waits_in_new_tab(&mut self) {
        let opens = |held: &mut Held| {
            let open = matches!(held.request, Request::Tabs(TabsAction::Open { .. }));
            open && held.reply.as_ref().is_some_and(|reply| !reply.is_closed())
        };
        if self.browser.has_tab() || !self.held.as_mut().is_some_and(opens) {
            return;
        }
        self.browser.wait_in_new_tab();
        let document = self.document();
        if let Some(held) = &mut self.held {
            held.document = document;
        }
    }

    // Nothing holds the agent any more: the call that waited runs, if it is
    // still wanted. After the person was away only on the page it was meant
    // for: that went on without the agent, and a key would go anywhere.
    fn release_held(&mut self) {
        if self.stopped().is_some() {
            return;
        }
        let Some(held) = self.held.take() else {
            return;
        };
        let (code, note) = match held.away {
            true => ("person_away", Some(BACK_NOTE)),
            false if held.asked => ("approval_pending", None),
            false => ("paused", Some(RESUMED_NOTE)),
        };
        let Some(reply) = held.reply.filter(|reply| !reply.is_closed()) else {
            let label = format!("{} (not run: {code})", held.request.label());
            self.push_timeline(label, Some(code.into()));
            if held.asked {
                self.miss(held.request);
            }
            return;
        };
        let job = Job {
            request: held.request,
            reply,
        };
        let looks = MeantFor::of(&job.request).looks();
        self.knowing(held.shown, |worker| {
            let Some(mut job) = worker.if_in_its_tab(job) else {
                return;
            };
            let free = worker.crashed.is_none() && worker.parked.is_none();
            if held.asked && worker.not_under_its_card(&job.request) {
                worker.show_after_card(job);
                return;
            }
            if held.away && !looks && free {
                let same = |now: &Self| now.document() == held.document;
                match worker.if_still_on(job, true, same) {
                    Some(same) => job = same,
                    None => return,
                }
            }
            worker.after_card = held.asked;
            worker.run_now(job, note);
            worker.after_card = false;
        });
    }

    // `run` a call that came when the agent had been shown `shown`: what it got
    // since may be of another page or tab.
    fn knowing(&mut self, shown: Shown, run: impl FnOnce(&mut Self)) {
        let before = self.shown_then.replace(shown);
        run(self);
        self.shown_then = before;
    }

    // The tab the agent saw last, if `request` is meant for that and it is in
    // another by now: the person changed or closed it, or a script did.
    fn meant_for_other_tab(&self, request: &Request) -> Option<u32> {
        let looks = MeantFor::of(request).looks();
        let shown = self.knows().tab.filter(|_| !looks);
        shown.filter(|tab| *tab != self.browser.tab())
    }

    // `observe` looks at whatever tab it is, and says so if that is another one
    // than the agent knows of. (`tabs` tells of them all.)
    fn tell_tab_left(&self, request: &Request, reply: &mut Reply) {
        let looks = matches!(request, Request::Observe { .. });
        let shown = self.knows().tab.filter(|_| looks);
        let left = shown.filter(|tab| *tab != self.browser.tab());
        if let Some(note) = left.and_then(|tab| self.browser.tab_left(tab)) {
            add_note(reply, &note);
        }
    }

    // Hands `job` back if that is not so. Else it is answered with the page of
    // the tab the agent is in now, and not run. (Not under a question: there it
    // hears of that.)
    fn if_in_its_tab(&mut self, job: Job) -> Option<Job> {
        let from = self.meant_for_other_tab(&job.request);
        let Some(from) = from.filter(|_| self.parked.is_none() && self.crashed.is_none()) else {
            return Some(job);
        };
        let context = StepContext {
            not_run: true,
            ..self.begin_step(&job.request)
        };
        let result = self.execute_guarded(&job.request, |browser| {
            Err::<Reply, _>(browser.other_tab(from).into())
        });
        let reply = self.conclude(&job.request, result, None);
        self.log_step(&job.request, &context, None, &reply);
        self.deliver(&job.request, job.reply, reply);
        None
    }

    // Hands `job` back if the page is the one it was meant for (`same`) also
    // once what is on its way there has come in. Else it is answered with the
    // page as it is now, and not run. `away`: the person was in another tab.
    fn if_still_on(
        &mut self,
        job: Job,
        away: bool,
        same: impl FnOnce(&Self) -> bool,
    ) -> Option<Job> {
        let came = self.execute_guarded(&job.request, |browser| {
            browser.catch_up_first();
            Ok(())
        });
        if came.is_ok() && same(self) {
            return Some(job);
        }
        self.show_unrun(job, came, away, ToolError::PageMoved);
        None
    }

    // `job` is answered with the page as it is once what is on its way has come
    // in, and not run. `why`: with that page. Whether the agent got it.
    fn answer_unrun(&mut self, job: Job, why: fn((String, String)) -> ToolError) -> bool {
        let came = self.execute_guarded(&job.request, |browser| {
            browser.catch_up_first();
            Ok(())
        });
        self.show_unrun(job, came, true, why)
    }

    fn show_unrun(
        &mut self,
        job: Job,
        came: Result<(), ToolError>,
        away: bool,
        why: fn((String, String)) -> ToolError,
    ) -> bool {
        let step = self.begin_step(&job.request);
        let context = StepContext {
            person_moved: step.person_moved || away,
            not_run: came.is_ok(),
            target: None,
            ..step
        };
        let result = came.and_then(|()| {
            self.execute_guarded(&job.request, |browser| {
                let now = browser.observe(&ObserveOptions::default());
                Err(why(now.to_blocks()))
            })
        });
        let reply = self.conclude(&job.request, result, None);
        self.log_step(&job.request, &context, None, &reply);
        self.deliver(&job.request, job.reply, reply)
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The call waiting for the person to resume, for the panel.
    pub fn held_call(&self) -> Option<String> {
        self.held.as_ref().map(|held| held.request.label())
    }

    /// The approval mode the next agent action runs under.
    pub fn approve_mode(&self) -> ApproveMode {
        self.options.agent.approve
    }

    /// The person switched the approval mode (⋮ menu). Person-only: no
    /// MCP tool reaches this. Applies from the next agent action; an
    /// approval card already on screen keeps waiting for the person's
    /// answer (the mode change doesn't answer it). Kept in `options` too,
    /// so a browser rebuilt after a panic gets it.
    pub fn set_approve_mode(&mut self, mode: ApproveMode) {
        self.options.agent.approve = mode;
        self.browser.set_approve_mode(mode);
    }

    /// The sites the agent may go to (empty = any site).
    pub fn allow_origins(&self) -> &[String] {
        &self.options.agent.allow_origins
    }

    /// The person edited the allowed sites ("Allowed sites" dialog).
    /// Person-only: no MCP tool or `Request` reaches this. Applies from
    /// the next agent action; kept in `options` too, so a browser rebuilt
    /// after a panic and a recording started later get it. An approval
    /// card up for a site that is outside the new list is answered now
    /// with `navigation_blocked` — the list is checked before the approval
    /// mode, so that question has no answer left (docs/concept.md
    /// "허용 사이트").
    pub fn set_allow_origins(&mut self, origins: Vec<String>) {
        self.options.agent.allow_origins = origins.clone();
        let blocked = self.browser.set_allow_origins(origins);
        // (Else once the person is back in the agent's tab.)
        if blocked && !self.away {
            self.block_parked();
        }
    }

    // The question on screen is about a site that isn't allowed any more.
    fn block_parked(&mut self) {
        if self.alone.is_some() {
            self.end_alone(match self.browser.question_was_sent() {
                true => "the person sent it themselves, on the page",
                false => "it is outside the allowed sites now, and was not sent",
            });
            return;
        }
        let asks = |parked: &mut Parked| matches!(parked.waiting, Waiting::Approval { .. });
        let Some(mut parked) = self.parked.take_if(asks) else {
            return;
        };
        parked.context.went_on |= self.went_on(&parked.tabs);
        let result = self.execute_guarded(&parked.request, |b| {
            b.block_pending_approval()
                .map(observation_reply)
                .map_err(ToolError::from)
        });
        self.finish_parked(parked, result, SITE_REMOVED);
    }

    /// What the person is being asked, if anything.
    pub fn waiting(&self) -> Option<&Waiting> {
        let alone = self.alone.as_ref().map(|alone| &alone.waiting);
        alone.or(self.parked.as_ref().map(|p| &p.waiting))
    }

    /// The question is a page's own, of no call: only yes or no.
    pub fn asks_alone(&self) -> bool {
        self.alone.is_some()
    }

    /// The person does a step for the agent, whatever a page asks meanwhile.
    pub fn person_has_step(&self) -> bool {
        self.parked.as_ref().is_some_and(|parked| {
            let step = &parked.waiting;
            matches!(step, Waiting::Handoff { .. } | Waiting::TakenOver { .. })
        })
    }

    /// Whether the question is about what the agent's action did, not what
    /// the page did by itself: while the agent waited, or after an approval.
    pub fn asked_by_press(&self) -> bool {
        self.alone.is_none()
            && self.parked.as_ref().is_some_and(|parked| {
                !matches!(parked.request, Request::WaitFor { .. }) && parked.approved == 0
            })
    }

    /// The window paints the question card now. Whether its buttons take
    /// presses yet: not for its first second.
    pub fn paint_card(&mut self) -> bool {
        let windowed = self.windowed;
        if let Some(alone) = &mut self.alone {
            let now = std::time::Instant::now();
            return *alone.painted.get_or_insert(now) + CARD_REST <= now;
        }
        self.parked.as_mut().is_none_or(|parked| {
            parked.painted.get_or_insert_with(std::time::Instant::now);
            parked.takes_presses(windowed, std::time::Instant::now())
        })
    }

    /// The person's answer to the parked request; sends its reply. An
    /// approved action may bring one more question (`follow_up`): the call
    /// stays parked for that one.
    pub fn answer(&mut self, answer: Answer) {
        self.answer_from(answer, std::time::Instant::now());
    }

    /// The same for a press that `came` earlier (`WindowInput::came`): one
    /// that waited its turn is no answer to a card that came up meanwhile.
    pub fn answer_from(&mut self, answer: Answer, came: std::time::Instant) {
        // (A script may have closed its tab since the last frame.)
        if matches!(self.waiting(), Some(Waiting::Approval { .. })) {
            self.notice_closed_question();
        }
        let windowed = self.windowed;
        if let Some(alone) = &self.alone {
            let ready = alone.painted.is_some_and(|at| at + CARD_REST <= came);
            if ready && matches!(answer, Answer::Approve | Answer::Deny) {
                self.answer_alone(answer == Answer::Approve);
            }
            return;
        }
        let parked = self
            .parked
            .take_if(|parked| parked.takes_presses(windowed, came));
        let Some(mut parked) = parked else {
            return;
        };
        parked.context.went_on |= self.went_on(&parked.tabs);
        let (result, outcome) = match (&parked.waiting, answer) {
            (Waiting::Approval { .. }, Answer::Approve) => {
                // (What the answer brings is the call's doing, not what they did
                // until then. Where they are now is seen at the end.)
                let by = self.browser.by_person();
                parked.context.person_moved |= self.touched(&by, &parked.context);
                let result = self.execute_guarded(&parked.request, |b| {
                    b.resolve_approval(true)
                        .map(observation_reply)
                        .map_err(ToolError::from)
                });
                parked.sent |= self.browser.approval_went_out();
                parked.context.pages = self.browser.pages();
                if let Err(ToolError::Agent(AgentError::ApprovalPending { action })) = &result {
                    if matches!(parked.request, Request::WaitFor { .. }) {
                        parked.context.asked.extend(self.held_loggable());
                    }
                    parked.waiting = Waiting::Approval {
                        action: action.clone(),
                        follow_up: true,
                    };
                    parked.approved += 1;
                    parked.tabs = self.tabs_now();
                    parked.painted = None;
                    // (`since` stays: the call is as old as it was.)
                    parked.asked = std::time::Instant::now();
                    self.parked = Some(parked);
                    return;
                }
                let crashed = matches!(
                    result,
                    Err(ToolError::Crashed { .. } | ToolError::TabCrashed(_))
                );
                match crashed || self.browser.approval_went_out() {
                    true => (result, "approved"),
                    false => (result, NOT_SENT),
                }
            }
            (Waiting::Approval { action, .. }, Answer::Deny) => {
                let shown = action.clone();
                let gated = self.browser.held_action().cloned();
                let result = self.execute_guarded(&parked.request, |b| {
                    b.resolve_approval(false)
                        .map(observation_reply)
                        .map_err(ToolError::from)
                });
                if let Some(gated) = gated {
                    self.refusal = Some(Refusal {
                        action: shown,
                        taken_over: false,
                        gated,
                    });
                }
                (result, "refused")
            }
            (Waiting::Approval { action, .. }, Answer::TakeOver) => {
                // Not answered yet: the call stays parked (same 45 s
                // `still_waiting` and re-attach) while the person has the
                // step, and gets its result when they hand back.
                let action = action.clone();
                match self
                    .execute_guarded(&parked.request, |b| b.take_over().map_err(ToolError::from))
                {
                    Ok(gated) => {
                        parked.waiting = Waiting::TakenOver {
                            action,
                            follow_up: parked.approved > 0,
                        };
                        parked.taken = Some(gated);
                        // (Another card, where they just pressed.)
                        parked.painted = None;
                        self.parked = Some(parked);
                        return;
                    }
                    Err(error) => (Err(error), "person took over"),
                }
            }
            (Waiting::TakenOver { .. }, Answer::HandBack) => {
                let result = self.execute_guarded(&parked.request, |b| {
                    Err(ToolError::TakenOver(b.finish_take_over(true).to_blocks()))
                });
                (result, "handed back by the person")
            }
            (Waiting::TakenOver { action, .. }, Answer::WontDo) => {
                let shown = action.clone();
                // (A replay refuses it where it was asked, and stays there.)
                let asked_in = self.browser.question_was_in();
                parked.context.person_moved |= asked_in != Some(self.browser.tab());
                let result = self.execute_guarded(&parked.request, |b| {
                    Err(ToolError::NotDone(b.finish_take_over(false).to_blocks()))
                });
                if let Some(gated) = parked.taken.take() {
                    self.refusal = Some(Refusal {
                        action: shown,
                        taken_over: true,
                        gated,
                    });
                }
                (result, NOT_DONE)
            }
            (Waiting::Handoff { .. }, Answer::HandoffDone) => (
                self.execute_guarded(&parked.request, |b| {
                    Ok(observation_reply(b.finish_handoff()))
                }),
                "filled in by the person",
            ),
            (Waiting::Handoff { .. }, Answer::HandoffCancel) => {
                self.browser.cancel_handoff();
                (Err(ToolError::HandoffDeclined), "declined")
            }
            // A button from another card (a stale frame): not this
            // question's answer.
            _ => {
                self.parked = Some(parked);
                return;
            }
        };
        self.finish_parked(parked, result, outcome);
    }

    // The person answered a page's own question. Its page goes on in the next
    // frames; a call that came meanwhile gets that page.
    fn answer_alone(&mut self, approve: bool) {
        let sent = self.browser.question_was_sent();
        let gated = self.browser.held_action().cloned();
        // (Kept from a crash: what waits under the card goes on after that too.)
        let alone = self.alone.take();
        let went = self.execute_guarded(
            &Request::Observe {
                full: false,
                cursor: 0,
            },
            |b| Ok(b.answer_alone(approve)),
        );
        self.alone = alone;
        self.alone_sent |= sent || approve;
        if !approve && let (Some(gated), Some(alone)) = (gated, &self.alone) {
            self.refusal = Some(Refusal {
                action: alone.action().to_string(),
                taken_over: false,
                gated,
            });
        }
        self.end_alone(match (approve, went) {
            (_, Err(_)) => "the browser engine crashed over it",
            (false, _) if sent => {
                "the person sent it themselves, on the page, and refused it after that: do not try it yourself"
            }
            (false, _) => "the person refused it: do not try it yourself",
            (true, Ok(true)) => "the person approved it, and it was sent",
            (true, Ok(false)) => "the person approved it, but it could not be sent any more",
        });
    }

    // It is over, with `how` for the agent's next result.
    fn end_alone(&mut self, how: &str) {
        let tab = self
            .browser
            .alone_tab()
            .or(self.alone.as_ref().and_then(|alone| alone.tab));
        self.browser.drop_alone();
        let Some(_) = self.alone.take() else {
            return;
        };
        let several = self.browser.tab_count() > 1;
        let tab = tab.filter(|_| several);
        let place = tab.map_or_else(String::new, |tab| format!(" (tab t{tab})"));
        let note = format!(
            "while no call of yours ran, the page{place} tried to send something by itself: {how}"
        );
        // (Once, however often it tries.)
        if !self.alone_notes.contains(&note) {
            self.alone_notes.push(note);
        }
        self.alone_answered = true;
        // (Another card is where they just pressed.)
        if let Some(parked) = &mut self.parked {
            parked.painted = None;
        }
        self.release_held();
        self.run_deferred();
    }

    // What the pages tried by themselves since the last frame is asked, and a
    // card nobody has to answer any more goes.
    fn ask_alone(&mut self) {
        if self.alone.is_some() {
            match self.browser.question_gone() {
                Some(QuestionGone::PageLeft) => {
                    self.end_alone("that page is gone now, and nothing was sent");
                }
                Some(QuestionGone::Sent) => {
                    self.alone_sent = true;
                    self.end_alone("the person sent it themselves, on the page");
                }
                Some(QuestionGone::TabClosed) => {
                    self.end_alone("that tab is closed now, and nothing was sent");
                }
                None if self.browser.held_action().is_none() => {
                    self.end_alone("nothing was sent");
                }
                None => {}
            }
        }
        if !self.windowed || self.alone.is_some() || self.page_wait.is_some() {
            return;
        }
        if let Some(action) = self.browser.ask_alone() {
            self.alone = Some(Alone {
                waiting: Waiting::Approval {
                    action,
                    follow_up: false,
                },
                tab: self.browser.alone_tab(),
                asked: std::time::Instant::now(),
                painted: None,
            });
            if let Some(held) = &mut self.held {
                held.asked = true;
            }
        }
    }

    // The page of the question on a call's card is another one now.
    fn notice_left_question(&mut self) {
        let asks = |parked: &Parked| matches!(parked.waiting, Waiting::Approval { .. });
        if self.away || self.alone.is_some() || !self.parked.as_ref().is_some_and(asks) {
            return;
        }
        let gone = self.browser.question_gone();
        if matches!(gone, Some(QuestionGone::PageLeft | QuestionGone::Sent))
            && let Some(mut parked) = self.parked.take()
        {
            let result = self.execute_guarded(&parked.request, |browser| {
                let ended = browser.end_left_question();
                ended.map(observation_reply).map_err(ToolError::from)
            });
            parked.they_sent = gone == Some(QuestionGone::Sent)
                && matches!(
                    result,
                    Err(ToolError::Crashed { .. } | ToolError::TabCrashed(_))
                );
            self.finish_parked(parked, result, PAGE_LEFT);
        }
    }

    // A parked call got its final result: log it, send it (or keep it for
    // the agent's identical next call), run what queued behind it.
    fn finish_parked(
        &mut self,
        parked: Parked,
        result: Result<Reply, ToolError>,
        outcome: &'static str,
    ) {
        let mut reply = self.conclude(&parked.request, result, Some(outcome));
        if parked.sent || matches!(outcome, "approved" | NOT_SENT) {
            tell_approval(&mut reply, parked.sent, outcome);
        }
        if parked.they_sent
            && let Reply::Error(report) = &mut reply
        {
            report.message.push_str(" The person had just sent what they were asked about themselves, on the page: do not send it again.");
        }
        self.log_step(
            &parked.request,
            &parked.context,
            Some((outcome, parked.approved)),
            &reply,
        );
        match parked.reply {
            Some(sender) if !sender.is_closed() => {
                self.deliver(&parked.request, sender, reply);
            }
            _ => {
                self.unclaimed = Some(Unclaimed {
                    tabs: self.tab_numbers(),
                    request: parked.request,
                    reply,
                    document: self.document(),
                    tab: self.browser.tab(),
                });
            }
        }
        self.run_deferred();
    }

    // The tab with the question was closed. A step the person has goes on in the
    // one that came up, unless they closed it themselves.
    fn notice_closed_question(&mut self) {
        // (With no tab left nobody comes back to one.)
        let away = self.away && self.browser.has_tab();
        let Some(by_person) = self.browser.question_closed().filter(|_| !away) else {
            return;
        };
        // (A step they have goes on in the tab that came up, if one did.)
        let asked = self.parked.as_ref().map(|parked| &parked.waiting);
        let goes_on = !matches!(asked, Some(Waiting::Approval { .. })) && self.browser.has_tab();
        if !by_person && goes_on {
            return;
        }
        let Some(parked) = self.parked.take() else {
            return;
        };
        let result = self.execute_guarded(&parked.request, |browser| {
            let ended = browser.end_closed_question();
            ended.map(observation_reply).map_err(ToolError::from)
        });
        self.finish_parked(parked, result, TAB_CLOSED);
    }

    /// The receipt of the person's last refusal, for the panel.
    pub fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_ref()
    }

    /// "Forget this refusal" on the receipt. Person-only: no MCP tool or
    /// `Request` reaches this. The agent asking for that action again
    /// shows a new card (or follows the mode: Refuse refuses it by rule).
    pub fn forget_refusal(&mut self) {
        if let Some(refusal) = self.refusal.take() {
            self.browser.forget_refusal(&refusal.gated);
        }
    }

    /// Window mode, once per frame (after the person's input was applied):
    /// finish the pending `wait_for` if its condition holds or time is up,
    /// or park it when the page did something that needs their answer.
    pub fn tick(&mut self) {
        self.notice_crash();
        if !self.browser.has_tab() {
            // (That page is gone with its tab, which says it all.)
            self.crashed = None;
        }
        self.notice_closed_question();
        self.notice_no_tab();
        self.notice_left_question();
        self.ask_alone();
        self.release_long_parks();
        let Some(mut page_wait) = self.page_wait.take() else {
            return;
        };
        let polled =
            self.execute_guarded(&page_wait.job.request, |b| Ok(b.poll_wait(&page_wait.wait)));
        // (Not what they opened from its page meanwhile.)
        if !self.browser.by_person().went {
            self.know_tabs(page_wait.last_tab);
        }
        let result = match polled {
            Ok(None) => {
                self.page_wait = Some(page_wait);
                return;
            }
            Ok(Some(Err(AgentError::ApprovalPending { action }))) => {
                let waiting = Waiting::Approval {
                    action,
                    follow_up: false,
                };
                page_wait.context.asked.extend(self.held_loggable());
                let by = self.browser.by_person();
                page_wait.context.person_moved |= self.touched(&by, &page_wait.context);
                page_wait.context.pages = self.browser.pages();
                let mut parked =
                    Parked::new(page_wait.job, waiting, page_wait.context, self.tabs_now());
                parked.since = page_wait.wait.started();
                self.parked = Some(parked);
                // What queued behind the wait is told about the card.
                self.run_deferred();
                return;
            }
            Ok(Some(result)) => result.map(observation_reply).map_err(ToolError::from),
            Err(error) => Err(error),
        };
        let PageWait { job, context, .. } = page_wait;
        let reply = self.conclude(&job.request, result, None);
        self.log_step(&job.request, &context, None, &reply);
        self.deliver(&job.request, job.reply, reply);
        self.run_deferred();
    }

    // The agent's page panicked the engine with no call running: whatever
    // waited on it is over, and if nothing did the next call hears of it.
    fn notice_crash(&mut self) {
        let Some(TabCrash {
            tab,
            ends_question,
            was_sent,
        }) = self.browser.take_crash()
        else {
            return;
        };
        if !ends_question {
            self.crashed = Some(tab);
            return;
        }
        if let Some(mut parked) = self.parked.take() {
            parked.they_sent = was_sent;
            // (With its call gone, whatever the agent calls next hears of it.)
            let gone = parked.reply.as_ref().is_none_or(|reply| reply.is_closed());
            self.crashed = gone.then_some(tab);
            let crashed = self.crash_in(tab);
            self.finish_parked(parked, Err(crashed), "the page crashed");
        } else if let Some(PageWait { job, context, .. }) = self.page_wait.take() {
            self.browser.end_wait();
            let crashed = self.crash_in(tab);
            let reply = self.conclude(&job.request, Err(crashed), None);
            self.log_step(&job.request, &context, None, &reply);
            self.deliver(&job.request, job.reply, reply);
            self.run_deferred();
        } else {
            self.crashed = Some(tab);
        }
    }

    // What the agent is told of a crash in its tab `tab`: an error page is
    // there now.
    fn crash_in(&mut self, tab: u32) -> ToolError {
        if tab == self.browser.tab() {
            return self.crashed_here(false);
        }
        let number = self.browser.number(tab).unwrap_or_default();
        self.shows_tabs(vec![number]);
        ToolError::TabCrashed(number)
    }

    // The same for the tab it is in, which it knows then.
    fn crashed_here(&mut self, reopened: bool) -> ToolError {
        self.shown.tab = Some(self.browser.tab());
        self.shows_tabs(vec![self.browser.tab_number()]);
        let several = self.browser.tab_count() > 1;
        ToolError::Crashed {
            reopened,
            tab: several.then(|| self.browser.tab_number()),
        }
    }

    // What the page holds, as the log may show it.
    fn held_loggable(&self) -> Option<String> {
        let held = self.browser.held_action();
        held.map(mb_page::state::policy::loggable)
    }

    /// When the window needs a frame though nobody touches it: the attached
    /// parked call is due its `still_waiting` reply, or a card's buttons start
    /// to take presses.
    pub fn park_deadline(&self) -> Option<std::time::Instant> {
        let parked = self
            .parked
            .as_ref()
            .filter(|p| p.reply.is_some())
            .map(|p| p.since);
        let held = self
            .held
            .as_ref()
            .filter(|h| h.reply.is_some())
            .map(|h| h.since);
        let now = std::time::Instant::now();
        let ready = match &self.alone {
            Some(alone) => alone
                .painted
                .map(|at| at + CARD_REST)
                .filter(|at| *at > now),
            None => self
                .parked
                .as_ref()
                .filter(|p| !p.takes_presses(self.windowed, now))
                .and_then(Parked::ready_at),
        };
        parked
            .into_iter()
            .chain(held)
            .map(|since| since + self.park_reply_after)
            .chain(ready)
            .min()
    }

    /// The agent's pending `wait_for`, for the panel: what and time left.
    pub fn page_wait(&self) -> Option<(&WaitCondition, Duration)> {
        self.page_wait
            .as_ref()
            .map(|w| (w.wait.condition(), w.wait.remaining()))
    }

    /// The pending `wait_for`'s whole timeout (the panel's progress bar).
    pub fn page_wait_total(&self) -> Option<Duration> {
        self.page_wait.as_ref().map(|w| w.wait.timeout())
    }

    /// When the question card went up (the card's "Waiting m:ss").
    pub fn waiting_since(&self) -> Option<std::time::Instant> {
        let alone = self.alone.as_ref().map(|alone| alone.asked);
        alone.or(self.parked.as_ref().map(|p| p.since.max(p.asked)))
    }

    /// When that question was put to the person first.
    pub fn asked_at(&self) -> Option<std::time::Instant> {
        let alone = self.alone.as_ref().map(|alone| alone.asked);
        alone.or(self.parked.as_ref().map(|p| p.asked))
    }

    // Before an action: what the session log needs to know about it.
    fn begin_step(&mut self, request: &Request) -> StepContext {
        if self.log.is_none() {
            self.browser.forget_by_person();
            return StepContext::default();
        }
        // The first step of a recording started from the menu: did the
        // person move since they pressed Record? (Before that is outside
        // the recording; replay opens the page it started on.)
        // (And any tab that came or went between two calls: nothing runs there
        // in a replay.)
        // (Or a page they went to that only comes while this runs, or came where
        // another was still to come.)
        let coming = || {
            let left = self.tabs_left.iter().flat_map(|(tabs, _)| tabs);
            let mut tabs = self.browser.pages().into_iter().chain(left.cloned());
            tabs.any(|tab| tab.document.is_none())
        };
        let goes = self.browser.by_person().went && coming();
        let tabs = self.windowed && (goes || self.tabs_changed());
        self.browser.forget_by_person();
        let person_moved = match self.record_baseline.take() {
            Some(baseline) => baseline != self.page_key() || tabs,
            None => self.browser.changed_by_person() || tabs,
        };
        let id = match request {
            Request::Click { id } | Request::Hover { id } | Request::Type { id, .. } => Some(id),
            Request::WaitFor { id: Some(id), .. } | Request::Scroll { id: Some(id), .. } => {
                Some(id)
            }
            _ => None,
        };
        StepContext {
            log: Some(self.log_generation),
            target: id
                .and_then(|id| parse_id(id).ok())
                .and_then(|id| target_of(&mut self.browser, id)),
            person_moved,
            pages: self.browser.pages(),
            tab: (self.browser.tab_count() > 1).then(|| self.browser.tab_number()),
            approve: self.options.agent.approve,
            allow_origins: self.options.agent.allow_origins.clone(),
            ..StepContext::default()
        }
    }

    fn tabs_now(&self) -> (Vec<TabPage>, u32) {
        (self.browser.pages(), self.browser.last_tab_number())
    }

    // Whether the agent has other tabs, or had one meanwhile, or is in another,
    // or another page is in one, than when its last call was over. (With one tab
    // `changed_by_person` looks at its page, but not at what that did behind.)
    fn tabs_changed(&self) -> bool {
        let Some((left, last)) = &self.tabs_left else {
            return false;
        };
        let (now, last_now) = self.tabs_now();
        let same = last_now == *last
            && now.len() == left.len()
            && ((now.len() == 1 && self.browser.state().moved_by != MovedBy::Script)
                || now.iter().zip(left).all(|(now, left)| now.is_as(left)));
        let first = |tabs: &[TabPage]| tabs.first().map(|tab| tab.number);
        !same || first(&now) != first(left)
    }

    // Whether tabs came or went since `then`, or a page did in one.
    fn went_on(&self, (then, last): &(Vec<TabPage>, u32)) -> bool {
        let (now, last_now) = self.tabs_now();
        let mut pairs = now.iter().zip(then);
        last_now != *last
            || now.len() != then.len()
            // (Whichever they are in.)
            || pairs.any(|(now, then)| {
                let then = TabPage { used: now.used, ..then.clone() };
                !now.is_as(&then)
            })
    }

    // Whether the person did something to the agent's tabs while the call ran
    // or waited that its result shows: closed one, opened one or another page
    // from its page, or went to another tab and left the agent there, or some
    // other page in it. (They may look and come back.)
    fn person_had_a_hand(&self, by: &ByPerson, context: &StepContext) -> bool {
        by.elsewhere || self.touched(by, context)
    }

    fn touched(&self, by: &ByPerson, context: &StepContext) -> bool {
        let other_page = || {
            let behind = self.browser.pages().into_iter().filter(|tab| !tab.used);
            let mut before = behind.filter_map(|now| {
                let mut then = context.pages.iter();
                let then = then.find(|then| then.number == now.number)?;
                Some((now.document, now.address) != (then.document, then.address.clone()))
            });
            before.any(|other| other)
        };
        by.closed || by.went || (by.changed && other_page())
    }

    // After a call's final result (not `still_waiting` or a busy reply).
    fn log_step(
        &mut self,
        request: &Request,
        context: &StepContext,
        // How the person's card ended, and how many they approved before it.
        outcome: Option<(&str, u32)>,
        reply: &Reply,
    ) {
        // Not recording, or the step began before this recording started
        // (its target / mode weren't captured for it: what it did since is as
        // if the person had).
        if self.log.is_none() || context.log != Some(self.log_generation) {
            return;
        }
        let answered = std::mem::take(&mut self.alone_answered);
        self.tabs_left = Some(self.tabs_now());
        // (The end of a question's tab says that by itself.)
        // (So does that of a step of theirs, whatever pages it went through. And
        // a card is answered in its tab: a replay goes there, too. Not so what
        // they took over.)
        let how = outcome.and_then(|(how, _)| resolved_by(how));
        let closed = how == Some("tab_closed");
        let by = self.browser.by_person();
        let by = ByPerson {
            went: by.went && !how.is_some_and(is_their_step),
            elsewhere: by.elsewhere
                && (!how.is_some_and(is_answer) || outcome.is_some_and(|(how, _)| how == NOT_DONE)),
            ..by
        };
        let person_moved =
            context.person_moved || answered || (!closed && self.person_had_a_hand(&by, context));
        let result = result_record(&mut self.browser, reply);
        // (The id was one of another page: what has it here may be no password
        // field. Without a target what was to be typed is not written.)
        let missed = context.not_run
            || matches!(reply, Reply::Error(report)
                if ["stale_element", "page_changed"].contains(&report.code.as_str()));
        let typed_a_secret =
            matches!(request, Request::Type { .. }) && self.browser.typed_a_secret();
        let target = context.target.clone().filter(|_| !missed);
        let target = target.map(|target| Target {
            password: target.password || typed_a_secret,
            ..target
        });
        if let Some(log) = &mut self.log {
            log.step(
                request,
                StepRecord {
                    target: target.as_ref(),
                    person_moved,
                    not_run: context.not_run,
                    tab: context.tab,
                    resolved_by: how,
                    approved_before: outcome.map_or(0, |(_, before)| before),
                    approve: context.approve,
                    allow_origins: &context.allow_origins,
                    asked: &context.asked,
                    went_on: context.went_on,
                },
                result,
            );
        }
    }

    // A parked call answers `still_waiting` after `park_reply_after` (or
    // detaches once its client gave up) while the question stays on
    // screen; the agent's identical next call re-attaches (`submit`).
    fn release_long_parks(&mut self) {
        if let Some(parked) = &mut self.parked
            && let Some(sender) = parked
                .reply
                .take_if(|r| r.is_closed() || parked.since.elapsed() >= self.park_reply_after)
            && !sender.is_closed()
        {
            let waiting = match self.away {
                true => ToolError::PersonAway,
                false => ToolError::StillWaiting(parked.waiting.clone()),
            };
            let _ = sender.send(error_reply(&waiting, 1));
        }
        let why = self.stopped().unwrap_or(ToolError::Paused);
        if let Some(held) = &mut self.held
            && let Some(sender) = held
                .reply
                .take_if(|r| r.is_closed() || held.since.elapsed() >= self.park_reply_after)
            && !sender.is_closed()
        {
            let _ = sender.send(error_reply(&why, 1));
        }
        self.deferred.retain(|queued| !queued.job.reply.is_closed());
        if self
            .page_wait
            .take_if(|w| w.job.reply.is_closed())
            .is_some()
        {
            self.browser.end_wait();
            self.run_deferred();
        }
    }

    // Jobs that queued behind a wait, until one of them waits again. (Under a
    // question card each is told `approval_pending`, like any call then.)
    fn run_deferred(&mut self) {
        while self.page_wait.is_none()
            && let Some(Queued { job, shown }) = self.deferred.pop_front()
        {
            // (It came before the result that waits for the agent's next
            // call: not a sign that the agent moved on.)
            let kept = self.unclaimed.take_if(|kept| kept.request != job.request);
            self.knowing(shown, |worker| worker.submit(job));
            self.unclaimed = self.unclaimed.take().or(kept);
        }
    }

    /// The window closed: everything still waiting gets `browser_closed`.
    pub fn close(&mut self) {
        let parked = self.parked.take().map(|p| (p.reply, p.sent));
        let held = self.held.take().map(|h| (h.reply, false));
        let waiting = self.page_wait.take().map(|w| (Some(w.job.reply), false));
        let deferred = self.deferred.drain(..);
        let deferred = deferred.map(|queued| (Some(queued.job.reply), false));
        for (sender, sent) in parked
            .into_iter()
            .chain(held)
            .chain(waiting)
            .chain(deferred)
        {
            let mut reply = browser_closed();
            if sent {
                tell_approval(&mut reply, sent, "");
            }
            if let Some(sender) = sender {
                let _ = sender.send(reply);
            }
        }
    }

    // Run `op` on the browser, surviving engine panics: a panic throws the
    // state away and starts over on the same URL (concept.md "엔진 패닉").
    fn execute_guarded<T>(
        &mut self,
        request: &Request,
        op: impl FnOnce(&mut AgentBrowser) -> Result<T, ToolError>,
    ) -> Result<T, ToolError> {
        let before = self.picture();
        let last_tab = self.browser.last_tab_number();
        self.browser.set_between_calls(false);
        let done = catch_unwind(AssertUnwindSafe(|| op(&mut self.browser)));
        self.browser.set_between_calls(true);
        match done {
            Ok(result) => {
                self.know_tabs(last_tab);
                let after = self.picture();
                let acted = MeantFor::of(request).acts()
                    || after.document != before.document
                    || after.address_bar != before.address_bar;
                self.acts += u64::from(acted);
                result
            }
            Err(_) => {
                let last_url = self
                    .browser
                    .state()
                    .current_url
                    .as_ref()
                    .map(|u| u.to_string());
                let site = self.browser.state().site_left();
                eprintln!("[mb-mcp] engine panicked handling {request:?}; rebuilding");
                let reopened = self.rebuild(site, |browser| {
                    if let Some(url) = last_url {
                        let _ = browser.open_unseen(&url);
                    }
                });
                self.know_tabs(last_tab);
                self.acts += 1;
                self.parked = None;
                self.alone = None;
                self.browser.drop_alone();
                Err(reopened)
            }
        }
    }

    // A new page for the agent that comes from `site`, on what `reopen` opens
    // — or blank when that panics the engine again. Never on `--start-url`:
    // one more page that may panic, and one more site to come from. At the
    // window's size now, so that a page that panics the engine at that size
    // does it here and not in the window's next frame. The person's tabs stay.
    // Returns what the call is told.
    fn rebuild(&mut self, site: Option<Url>, reopen: impl FnOnce(&mut AgentBrowser)) -> ToolError {
        if let Some(tab) = self.browser.restart(site.clone()) {
            return ToolError::TabCrashed(tab);
        }
        if catch_unwind(AssertUnwindSafe(|| reopen(&mut self.browser))).is_err() {
            eprintln!("[mb-mcp] the page panicked the engine again; starting on a blank page");
            self.browser.restart(site);
        }
        // What the page asked on opening has no call to answer to.
        self.browser.drop_question();
        self.crashed_here(self.browser.state().current_url.is_some())
    }

    // Turn a result into the reply: error reports with repeat counting,
    // and a timeline entry either way.
    fn conclude(
        &mut self,
        request: &Request,
        result: Result<Reply, ToolError>,
        outcome: Option<&str>,
    ) -> Reply {
        let mut reply = match result {
            Ok(reply) => {
                self.repeats.success();
                reply
            }
            Err(error) => {
                let repeat_count = self.repeats.failure(request, error.code());
                error_reply(&error, repeat_count)
            }
        };
        if reply.has_observation() {
            for note in std::mem::take(&mut self.alone_notes) {
                add_note(&mut reply, &note);
                self.alone_told.push(note);
            }
        }
        for gone in self.browser.gone_tabs() {
            let number = gone.number;
            // (One they opened and closed in a step of theirs is no news, nor is
            // one that came and went by itself.)
            let known = match gone.by_person {
                true => self.known_tabs.contains(&number),
                false => self.shown_tabs.contains(&number),
            };
            if !known || self.told_closed.contains(&number) || tells_of_closing(&reply, gone) {
                continue;
            }
            let note = match (gone.by_person, gone.empty) {
                (true, _) => format!(
                    "the person closed your tab t{number}: if you still need it, ask them before you open it again"
                ),
                (_, true) => format!(
                    "your tab t{number} is closed: it was empty, and nothing is to open there any more"
                ),
                _ => format!("your tab t{number} closed itself"),
            };
            // (With one left no line tells where that is.)
            let left = match self.browser.tab_count() {
                1 if !gone.by_person => {
                    format!("; you have only t{} now", self.browser.tab_number())
                }
                _ => String::new(),
            };
            add_note(&mut reply, &format!("{note}{left}"));
        }
        let label = match outcome {
            Some(outcome) => format!("{} ({outcome})", request.label()),
            None => request.label(),
        };
        let error = match &reply {
            Reply::Error(report) => Some(report.code.clone()),
            _ => None,
        };
        self.push_timeline(label, error);
        reply
    }

    fn push_timeline(&mut self, label: String, error: Option<String>) {
        self.timeline.push(TimelineEntry { label, error });
        if self.timeline.len() > TIMELINE_LEN {
            self.timeline.remove(0);
        }
    }
}

/// What a call does its work on, as the agent had it in mind.
#[derive(Clone, Copy)]
enum MeantFor {
    /// Whatever page is there: no id goes stale when it is another one.
    Page,
    /// An element the agent was shown.
    Element,
    /// It waits, or goes elsewhere, in the tab the agent was in.
    Anything,
    /// It looks, or has to do with the tabs themselves.
    AnyTab,
}

/// The agent's page as calls left it. What the person pressed with another one
/// before them was for that.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub document: u64,
    /// The documents in its frames (`BrowserState::frame_serials`).
    pub frames: BTreeSet<u32>,
    /// `BrowserState::focus_at`.
    pub focus: (u32, Option<NodeId>),
    /// The keys go to the address bar instead.
    pub address_bar: bool,
    /// How many times a call did something to the page.
    pub acts: u64,
}

impl MeantFor {
    /// The call does something to the page there.
    fn acts(self) -> bool {
        matches!(self, Self::Page | Self::Element)
    }

    fn looks(self) -> bool {
        matches!(self, Self::AnyTab)
    }

    fn of(request: &Request) -> Self {
        match request {
            Request::Press { .. }
            | Request::Scroll { id: None, .. }
            | Request::Back
            | Request::Forward => Self::Page,
            Request::Click { .. }
            | Request::Hover { .. }
            | Request::Type { .. }
            | Request::Scroll { id: Some(_), .. } => Self::Element,
            Request::Observe { .. } | Request::Screenshot | Request::Tabs(_) => Self::AnyTab,
            Request::Navigate { .. } | Request::WaitFor { .. } => Self::Anything,
        }
    }
}

/// What a parked request is waiting for.
#[derive(Debug, Clone, PartialEq)]
pub enum Waiting {
    /// Ask mode: approve this risky action ("POST http://…/signup").
    /// `follow_up`: the person already approved an earlier one of the same
    /// call, and the page it brought asks for this one.
    Approval { action: String, follow_up: bool },
    /// A password field the person has to fill in themselves.
    Handoff { id: String },
    /// The person chose "I'll do it myself" on the approval card for this
    /// action and has the step ("Your turn") until they hand back.
    TakenOver { action: String, follow_up: bool },
}

/// The person's answer from the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Approve,
    Deny,
    TakeOver,
    /// "I'm done — hand back to the agent" on the "Your turn" card.
    HandBack,
    /// "I won't do it" on the "Your turn" card.
    WontDo,
    HandoffDone,
    HandoffCancel,
}

struct Parked {
    request: Request,
    // None while no call is attached (it returned `still_waiting`).
    reply: Option<oneshot::Sender<Reply>>,
    waiting: Waiting,
    // When the call came (or came back): what `still_waiting` counts from.
    since: std::time::Instant,
    // When this card went up, for its "Waiting m:ss".
    asked: std::time::Instant,
    context: StepContext,
    // Taken over: the refused action, forgotten again on hand-back.
    taken: Option<GatedAction>,
    // The cards of this call the person approved before this one.
    approved: u32,
    // Something they approved in this call was sent.
    sent: bool,
    // They sent what the card is about on the page, which crashed over it.
    they_sent: bool,
    // When the window first painted this card (`card_ready`).
    painted: Option<std::time::Instant>,
    // `Worker::tabs_now` as this card came up.
    tabs: (Vec<TabPage>, u32),
}

impl Parked {
    fn new(job: Job, waiting: Waiting, context: StepContext, tabs: (Vec<TabPage>, u32)) -> Self {
        Self {
            request: job.request,
            reply: Some(job.reply),
            waiting,
            since: std::time::Instant::now(),
            asked: std::time::Instant::now(),
            context,
            taken: None,
            approved: 0,
            sent: false,
            they_sent: false,
            painted: None,
            tabs,
        }
    }

    // From when on the card takes presses. `None`: not painted yet.
    fn ready_at(&self) -> Option<std::time::Instant> {
        self.painted.map(|at| at + CARD_REST)
    }

    fn is_follow_up(&self) -> bool {
        matches!(
            self.waiting,
            Waiting::Approval {
                follow_up: true,
                ..
            }
        )
    }

    // Not before it is painted, either: the press was for what was there
    // before. (Without a window no card is painted, and only one that follows
    // another has something before it.)
    fn takes_presses(&self, windowed: bool, came: std::time::Instant) -> bool {
        match self.ready_at() {
            Some(at) => at <= came,
            None => !windowed && !self.is_follow_up(),
        }
    }
}

#[cfg(test)]
impl Refusal {
    /// A receipt for panel tests (the refusal memory isn't involved).
    pub(crate) fn sample(action: &str, taken_over: bool) -> Self {
        Refusal {
            action: action.into(),
            taken_over,
            gated: GatedAction {
                kind: mb_page::state::policy::GatedKind::Submit,
                method: "POST".into(),
                target: mb_page::net::Url::parse("http://127.0.0.1:8765/signup").unwrap(),
            },
        }
    }
}

impl Request {
    /// Short, log-safe description (typed text reduced to its length).
    pub fn label(&self) -> String {
        match self {
            Request::Navigate { url } => format!("navigate {url}"),
            Request::Observe { full, .. } => {
                if *full {
                    "observe (full)".into()
                } else {
                    "observe".into()
                }
            }
            Request::Click { id } => format!("click {id}"),
            Request::Hover { id } => format!("hover {id}"),
            Request::Type {
                id, text, submit, ..
            } => format!(
                "type {id} ({} chars){}",
                text.chars().count(),
                if *submit { " + Enter" } else { "" }
            ),
            Request::Press { key } => format!("press {key}"),
            Request::Scroll { dy, id: None } => format!("scroll {dy:+}"),
            Request::Scroll { dy, id: Some(id) } => format!("scroll {id} {dy:+}"),
            Request::Back => "back".into(),
            Request::Forward => "forward".into(),
            Request::Screenshot => "screenshot".into(),
            Request::WaitFor { text, id, .. } => match (text, id) {
                (Some(_), _) => "wait_for text".into(),
                (_, Some(id)) => format!("wait_for {id}"),
                _ => "wait_for".into(),
            },
            Request::Tabs(action) => match action {
                TabsAction::List => "tabs".into(),
                TabsAction::Open { url } => format!("open {url} in a tab"),
                TabsAction::Select { tab } => format!("go to tab t{tab}"),
                TabsAction::Close { tab } => format!("close tab t{tab}"),
            },
        }
    }
}

/// The reply every tool call gets once the observation window was closed.
pub fn browser_closed() -> Reply {
    Reply::Error(ErrorReport {
        code: "browser_closed".into(),
        message: "The person watching closed the browser window.".into(),
        hint:
            "Tell the user the browser was closed; it can't be used until the MCP server restarts."
                .into(),
        repeat_count: 1,
        observation: None,
        page: None,
    })
}

/// Headless: serve jobs until every sender is gone (the MCP server shut down).
pub fn run(options: Options, jobs: Receiver<Job>) {
    let mut worker = Worker::new(options);
    while let Ok(job) = jobs.recv() {
        // Cancelled while it waited its turn.
        if job.reply.is_closed() {
            continue;
        }
        let reply = worker.reply_to(&job.request);
        // The server side may have given up (client cancelled): fine.
        let seen = Seen::of(&job.request, &reply);
        let closed = worker.closed_as_told(&reply);
        let got = job.reply.send(reply).is_ok();
        worker.replied(seen, closed, got);
    }
}

fn new_browser(options: &Options) -> AgentBrowser {
    let mut browser = AgentBrowser::new(options.agent.clone());
    if let Some(url) = &options.start_url
        && let Err(error) = browser.open_start_page(url)
    {
        eprintln!("[mb-mcp] --start-url {url}: {error}");
    }
    browser
}

#[cfg(test)]
pub(crate) mod tests;
