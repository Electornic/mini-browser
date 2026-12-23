// The browser thread (docs/concept.md "프로세스·스레드 배치"). `AgentBrowser`
// holds `Rc`s (DOM, JS runtime) and can't leave the thread it was built on,
// so the MCP server (tokio, other thread) sends it `Job`s over a channel and
// awaits each reply on a oneshot. Jobs run strictly one at a time.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use mb_agent::{
    AgentBrowser, AgentError, Answered, ApproveMode, Observation, ObserveOptions, PendingWait,
    Scope, Screenshot, WaitCondition,
};
use mb_page::dom::NodeId;
use mb_page::net::Url;
use mb_page::state::policy::GatedAction;
use tokio::sync::oneshot;

use crate::cli::Options;
use crate::session_log::{SessionLog, StepRecord, Target, resolved_by, result_record, target_of};

mod tool;
pub use tool::encode_rgb_png;
pub(crate) use tool::{ToolError, error_reply, execute, observation_reply};
use tool::{add_note, parse_id, tell_approval, wait_condition};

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

/// How long a follow-up card is up before its buttons take a press: a double
/// click on Approve, or a press made before the new card was painted, must not
/// answer a question the person hasn't read — which one comes, and when, is
/// the page's choice.
const FOLLOW_UP_REST: Duration = Duration::from_secs(1);

/// The browser plus everything that survives across requests: repeat
/// tracking, the timeline, and how to rebuild after a panic. Both the
/// headless loop (`run`) and the observation window drive it.
pub struct Worker {
    options: Options,
    browser: AgentBrowser,
    repeats: RepeatTracker,
    timeline: Vec<TimelineEntry>,
    parked: Option<Parked>,
    // Window mode: a `wait_for` the frames are checking (it must not block
    // the window), and jobs that arrived meanwhile, in order.
    page_wait: Option<PageWait>,
    deferred: VecDeque<Job>,
    // The person answered while no call was attached: the reply waits for
    // the agent's next identical call.
    unclaimed: Option<(Request, Reply)>,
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
    // The person paused the agent from the window's ⋮ menu: no agent call
    // runs until they resume. The one call holding meanwhile (parked like
    // an approval: `paused` after `park_reply_after`, re-attach by
    // repeating it).
    paused: bool,
    held: Option<Held>,
    // The receipt the last refusal card left (Deny, or "I won't do it"
    // after taking a step over): what was refused, with "Forget this
    // refusal". Until forgotten or replaced by the next one.
    refusal: Option<Refusal>,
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

/// An agent call that arrived while the agent was paused.
struct Held {
    request: Request,
    // None once it answered `paused` (or its client gave up).
    reply: Option<oneshot::Sender<Reply>>,
    since: std::time::Instant,
}

/// Trusted note on a result that waited for the person to resume.
/// The outcome of an approval card answered by an allowed-sites edit.
pub const SITE_REMOVED: &str = "outside the allowed sites now";

const RESUMED_NOTE: &str =
    "the person paused you from the window; this call ran after they resumed";

/// A `wait_for` the window's frames are checking.
struct PageWait {
    request: Request,
    // None while no call is attached, as in `Parked`.
    reply: Option<oneshot::Sender<Reply>>,
    wait: PendingWait,
    context: StepContext,
    // When the call came.
    since: std::time::Instant,
    // The cards the person approved while it waited, and whether something
    // was sent for them.
    approved: u32,
    sent: bool,
    // It went on after an approval: the call can't wait longer than this
    // (`PARK_REPLY_AFTER`).
    until: Option<std::time::Instant>,
}

impl PageWait {
    fn attached(&self) -> bool {
        self.reply.as_ref().is_some_and(|r| !r.is_closed())
    }

    fn overdue(&self) -> bool {
        self.until
            .is_some_and(|until| until <= std::time::Instant::now())
    }

    // Time left, however it ends.
    fn remaining(&self) -> Duration {
        let left = self.wait.remaining();
        self.until.map_or(left, |until| {
            left.min(until.saturating_duration_since(std::time::Instant::now()))
        })
    }
}

/// What a session-log line needs from before the action ran.
#[derive(Debug, Clone, Default)]
struct StepContext {
    /// The log generation the step began under (None = not recording).
    log: Option<u64>,
    target: Option<Target>,
    person_moved: bool,
    approve: ApproveMode,
    /// The allowed sites the action started under.
    allow_origins: Vec<String>,
    /// A `wait_for`: what its cards asked about (`policy::loggable`).
    asked: Vec<String>,
    /// A `wait_for` that ended before its time (the agent was away, the
    /// person paused it, 45 s were over): ms after the last approval.
    cut_short: Option<u64>,
    /// A `wait_for`: what it waited for came while its card was up.
    met: bool,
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
            page_wait: None,
            deferred: VecDeque::new(),
            unclaimed: None,
            park_reply_after: PARK_REPLY_AFTER,
            log,
            log_generation: 0,
            recording_since,
            record_baseline: None,
            seen: None,
            paused: false,
            held: None,
            refusal: None,
        }
    }

    /// The observation the agent last received (window viewer).
    pub fn seen(&self) -> Option<&Seen> {
        self.seen.as_ref()
    }

    // Send a final reply, remembering its observation if it got there.
    fn deliver(&mut self, request: &Request, sender: oneshot::Sender<Reply>, reply: Reply) {
        let seen = Seen::of(request, &reply);
        if sender.send(reply).is_ok() && seen.is_some() {
            self.seen = seen;
        }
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
        let url = self
            .browser
            .state()
            .current_url
            .as_ref()
            .map(|u| u.to_string());
        let log = SessionLog::create(&dir, &self.options)
            .map_err(|error| format!("{}: {error}", dir.display()))?
            .starting_at(url);
        self.log = Some(log);
        self.log_generation += 1;
        self.recording_since = Some(std::time::Instant::now());
        self.record_baseline = Some(self.page_key());
        Ok(())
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
        let context = self.begin_step(request);
        let result = self.execute_guarded(request, |browser| execute(browser, request));
        let reply = self.conclude(request, result, None);
        self.log_step(request, &context, None, &reply);
        // The caller hands it to the agent.
        if let Some(seen) = Seen::of(request, &reply) {
            self.seen = Some(seen);
        }
        reply
    }

    /// Window mode: like `process`, but an action that needs the person
    /// watching — approval in Ask mode, or a password handoff — is parked
    /// with its reply channel until `answer`. Only one can wait at a time.
    pub fn submit(&mut self, job: Job) {
        // The person answered while the agent was away: this call gets it
        // if it repeats the request; any other call means it moved on.
        if let Some((request, reply)) = self.unclaimed.take()
            && request == job.request
        {
            self.deliver(&request, job.reply, reply);
            return;
        }
        let job = match self.reattach(job) {
            Some(job) => job,
            None => return,
        };
        if self.paused {
            self.hold(job);
            return;
        }
        self.run_now(job, None);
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

    // Paused: the call waits for the person to resume. One call holds at
    // a time — the same call again re-attaches, a different one replaces
    // a call nobody waits on any more (the agent moved on), and a second
    // call while one is still attached is told `paused` right away.
    fn hold(&mut self, job: Job) {
        let now = std::time::Instant::now();
        let attached = |held: &Held| held.reply.as_ref().is_some_and(|r| !r.is_closed());
        match &mut self.held {
            Some(held) if attached(held) => {
                let reply = self.conclude(&job.request, Err(ToolError::Paused), None);
                let _ = job.reply.send(reply);
            }
            Some(held) if held.request == job.request => {
                held.reply = Some(job.reply);
                held.since = now;
            }
            _ => {
                self.held = Some(Held {
                    request: job.request,
                    reply: Some(job.reply),
                    since: now,
                });
            }
        }
    }

    // Run the call now (or start its wait, or park it for the person).
    // `note`: a trusted note for its result, when it comes right away.
    fn run_now(&mut self, job: Job, note: Option<&'static str>) {
        if self.page_wait.is_some() {
            // Runs once the wait ends (`tick`).
            self.deferred.push_back(job);
            return;
        }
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
                        request: job.request,
                        reply: Some(job.reply),
                        wait,
                        context,
                        since: std::time::Instant::now(),
                        approved: 0,
                        sent: false,
                        until: None,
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
                self.parked = Some(Parked::new(job.request, Some(job.reply), waiting, context));
            }
            None => {
                let mut reply = self.conclude(&job.request, result, None);
                if let Some(note) = note {
                    add_note(&mut reply, note);
                }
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
        if let Some(page_wait) = self.page_wait.take() {
            if page_wait.approved > 0 {
                // (`paused` says nothing was done; something was.)
                self.cut_wait_short(page_wait);
            } else {
                self.browser.end_wait();
                let reply = self.conclude(&page_wait.request, Err(ToolError::Paused), None);
                if let Some(sender) = page_wait.reply {
                    let _ = sender.send(reply);
                }
            }
        }
        // Calls queued behind that wait now hold (or are told `paused`).
        self.run_deferred();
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
        if let Some(held) = self.held.take() {
            match held.reply {
                Some(reply) if !reply.is_closed() => self.run_now(
                    Job {
                        request: held.request,
                        reply,
                    },
                    Some(RESUMED_NOTE),
                ),
                _ => self.push_timeline(
                    format!("{} (not run: paused)", held.request.label()),
                    Some("paused".into()),
                ),
            }
        }
        self.run_deferred();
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
        if !blocked || !matches!(self.waiting(), Some(Waiting::Approval { .. })) {
            return;
        }
        let Some(parked) = self.parked.take() else {
            return;
        };
        let result = self.execute_guarded(&parked.request, |b| {
            b.block_pending_approval()
                .map(observation_reply)
                .map_err(ToolError::from)
        });
        self.finish_parked(parked, result, SITE_REMOVED);
    }

    /// What the person is being asked, if anything.
    pub fn waiting(&self) -> Option<&Waiting> {
        self.parked.as_ref().map(|p| &p.waiting)
    }

    /// Whether the question is about what the agent's action did, not what
    /// the page did by itself: while the agent waited, or after an approval.
    pub fn asked_by_press(&self) -> bool {
        self.parked.as_ref().is_some_and(|parked| {
            !matches!(parked.request, Request::WaitFor { .. }) && parked.approved == 0
        })
    }

    /// The window paints the question card now. Whether its buttons take
    /// presses yet: a follow-up card's don't for its first second.
    pub fn paint_card(&mut self) -> bool {
        self.parked.as_mut().is_none_or(|parked| {
            parked.painted.get_or_insert_with(std::time::Instant::now);
            parked.takes_presses()
        })
    }

    /// The person's answer to the parked request; sends its reply. An
    /// approved action may bring one more question (`follow_up`): the call
    /// stays parked for that one.
    pub fn answer(&mut self, answer: Answer) {
        let Some(mut parked) = self.parked.take_if(|parked| parked.takes_presses()) else {
            return;
        };
        let (result, outcome) = match (&parked.waiting, answer) {
            (Waiting::Approval { .. }, Answer::Approve) => {
                // (With nobody waiting there is no hurry.)
                let within = match &parked.reply {
                    Some(reply) if !reply.is_closed() => {
                        self.park_reply_after.saturating_sub(parked.since.elapsed())
                    }
                    _ => Duration::MAX,
                };
                let answered =
                    self.execute_guarded(&parked.request, |b| Ok(b.answer(true, within)));
                parked.sent |= self.browser.approval_went_out();
                parked.context.met = self.browser.wait_was_met();
                let result = match answered {
                    // The wait goes on, for the window to keep drawing —
                    // unless its call is away, or the agent is paused.
                    Ok(Answered::Waits(wait)) => {
                        let page_wait = PageWait {
                            request: parked.request,
                            reply: parked.reply,
                            wait: *wait,
                            context: parked.context,
                            since: parked.since,
                            approved: parked.approved + 1,
                            sent: parked.sent,
                            until: Some(parked.since + self.park_reply_after),
                        };
                        if page_wait.attached() && !self.paused {
                            self.page_wait = Some(page_wait);
                        } else {
                            self.cut_wait_short(page_wait);
                            self.run_deferred();
                        }
                        return;
                    }
                    Ok(Answered::Done(result)) => {
                        (*result).map(observation_reply).map_err(ToolError::from)
                    }
                    Err(crashed) => Err(crashed),
                };
                if let Err(ToolError::Agent(AgentError::ApprovalPending { action })) = &result {
                    if matches!(parked.request, Request::WaitFor { .. }) {
                        parked.context.asked.extend(self.held_loggable());
                    }
                    parked.waiting = Waiting::Approval {
                        action: action.clone(),
                        follow_up: true,
                    };
                    parked.approved += 1;
                    parked.painted = None;
                    // (`since` stays: the call is as old as it was.)
                    parked.asked = std::time::Instant::now();
                    self.parked = Some(parked);
                    return;
                }
                (result, "approved")
            }
            (Waiting::Approval { action, .. }, Answer::Deny) => {
                let shown = action.clone();
                let gated = self.browser.state().held_action().cloned();
                let result = self.execute_guarded(&parked.request, |b| {
                    b.resolve_approval(false)
                        .map(observation_reply)
                        .map_err(ToolError::from)
                });
                parked.context.met = self.browser.wait_was_met();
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
                // Done by the person, not refused: the agent asking for it
                // again (a second item through the same form) is a new
                // question, not a remembered `approval_denied`.
                if let Some(gated) = &parked.taken {
                    self.browser.forget_refusal(gated);
                }
                (result, "handed back by the person")
            }
            (Waiting::TakenOver { action, .. }, Answer::WontDo) => {
                let shown = action.clone();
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
                (result, "taken over, not done")
            }
            (Waiting::Handoff { .. }, Answer::HandoffDone) => (
                self.execute_guarded(&parked.request, |b| {
                    Ok(observation_reply(b.finish_handoff()))
                }),
                "filled in by the person",
            ),
            (Waiting::Handoff { .. }, Answer::HandoffCancel) => {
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

    // A parked call got its final result: log it, send it (or keep it for
    // the agent's identical next call), run what queued behind it.
    fn finish_parked(
        &mut self,
        parked: Parked,
        result: Result<Reply, ToolError>,
        outcome: &'static str,
    ) {
        let mut reply = self.conclude(&parked.request, result, Some(outcome));
        if parked.sent || outcome == "approved" {
            tell_approval(&mut reply, parked.sent);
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
            _ => self.unclaimed = Some((parked.request, reply)),
        }
        self.run_deferred();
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
        self.release_long_parks();
        let Some(mut page_wait) = self.page_wait.take() else {
            return;
        };
        let polled =
            self.execute_guarded(&page_wait.request, |b| Ok(b.poll_wait(&mut page_wait.wait)));
        let result = match polled {
            Ok(None) if page_wait.overdue() => {
                self.cut_wait_short(page_wait);
                self.run_deferred();
                return;
            }
            Ok(None) => {
                self.page_wait = Some(page_wait);
                return;
            }
            Ok(Some(Err(AgentError::ApprovalPending { action }))) => {
                let waiting = Waiting::Approval {
                    action,
                    follow_up: page_wait.approved > 0,
                };
                page_wait.context.asked.extend(self.held_loggable());
                let mut parked = Parked::new(
                    page_wait.request,
                    page_wait.reply,
                    waiting,
                    page_wait.context,
                );
                parked.since = page_wait.since;
                parked.approved = page_wait.approved;
                parked.sent = page_wait.sent;
                self.parked = Some(parked);
                // What queued behind the wait is told about the card.
                self.run_deferred();
                return;
            }
            Ok(Some(result)) => result.map(observation_reply).map_err(ToolError::from),
            Err(error) => Err(error),
        };
        self.finish_wait(page_wait, result);
        self.run_deferred();
    }

    // A `wait_for` got its final result: log it and send it (or keep it for
    // the agent's identical next call, when it tells of an approval).
    fn finish_wait(&mut self, page_wait: PageWait, result: Result<Reply, ToolError>) {
        let PageWait {
            request,
            reply: sender,
            context,
            approved,
            sent,
            ..
        } = page_wait;
        let outcome = (approved > 0).then_some("approved");
        let mut reply = self.conclude(&request, result, outcome);
        if approved > 0 {
            tell_approval(&mut reply, sent);
        }
        let outcome = outcome.map(|how| (how, approved - 1));
        self.log_step(&request, &context, outcome, &reply);
        match sender {
            Some(sender) if approved == 0 || !sender.is_closed() => {
                self.deliver(&request, sender, reply);
            }
            _ => self.unclaimed = Some((request, reply)),
        }
    }

    // `wait_timeout` before the time is up. The log says so: a replay has
    // nobody who leaves or pauses it.
    fn cut_wait_short(&mut self, mut page_wait: PageWait) {
        let over = self.browser.end_wait_early(&page_wait.wait);
        page_wait.context.cut_short = Some(page_wait.wait.elapsed().as_millis() as u64);
        let result = over.map(observation_reply).map_err(ToolError::from);
        self.finish_wait(page_wait, result);
    }

    // What the page holds, as the log may show it.
    fn held_loggable(&self) -> Option<String> {
        let held = self.browser.state().held_action();
        held.map(mb_page::state::policy::loggable)
    }

    /// When the window needs a frame though nobody touches it: the attached
    /// parked call is due its `still_waiting` reply, or a follow-up card's
    /// buttons start to take presses.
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
        let ready = self
            .parked
            .as_ref()
            .filter(|p| p.is_follow_up() && !p.takes_presses())
            .and_then(Parked::ready_at);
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
            .map(|w| (w.wait.condition(), w.remaining()))
    }

    /// The pending `wait_for`'s whole timeout (the panel's progress bar).
    pub fn page_wait_total(&self) -> Option<Duration> {
        self.page_wait.as_ref().map(|w| {
            let total = w.wait.timeout();
            // (How long it went on already, and what is left.)
            total.min(total.saturating_sub(w.wait.remaining()) + w.remaining())
        })
    }

    /// When the question card went up (the card's "Waiting m:ss").
    pub fn waiting_since(&self) -> Option<std::time::Instant> {
        self.parked.as_ref().map(|p| p.since.max(p.asked))
    }

    // Before an action: what the session log needs to know about it.
    fn begin_step(&mut self, request: &Request) -> StepContext {
        if self.log.is_none() {
            return StepContext::default();
        }
        // The first step of a recording started from the menu: did the
        // person move since they pressed Record? (Before that is outside
        // the recording; replay opens the page it started on.)
        let person_moved = match self.record_baseline.take() {
            Some(baseline) => baseline != self.page_key(),
            None => self.browser.changed_by_person(),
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
            approve: self.options.agent.approve,
            allow_origins: self.options.agent.allow_origins.clone(),
            ..StepContext::default()
        }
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
        // (its target / mode weren't captured for it).
        if self.log.is_none() || context.log != Some(self.log_generation) {
            return;
        }
        let result = result_record(&mut self.browser, reply);
        if let Some(log) = &mut self.log {
            log.step(
                request,
                StepRecord {
                    target: context.target.as_ref(),
                    person_moved: context.person_moved,
                    resolved_by: outcome.and_then(|(how, _)| resolved_by(how)),
                    approved_before: outcome.map_or(0, |(_, before)| before),
                    approve: context.approve,
                    allow_origins: &context.allow_origins,
                    asked: &context.asked,
                    cut_short: context.cut_short,
                    met: context.met,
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
            let waiting = ToolError::StillWaiting(parked.waiting.clone());
            let _ = sender.send(error_reply(&waiting, 1));
        }
        if let Some(held) = &mut self.held
            && let Some(sender) = held
                .reply
                .take_if(|r| r.is_closed() || held.since.elapsed() >= self.park_reply_after)
            && !sender.is_closed()
        {
            let _ = sender.send(error_reply(&ToolError::Paused, 1));
        }
        self.deferred.retain(|job| !job.reply.is_closed());
        if let Some(page_wait) = self.page_wait.take_if(|w| !w.attached()) {
            if page_wait.approved > 0 {
                self.cut_wait_short(page_wait);
            } else {
                self.browser.end_wait();
            }
            self.run_deferred();
        }
    }

    // Jobs that queued behind a wait, until one of them waits again. (Under a
    // question card each is told `approval_pending`, like any call then.)
    fn run_deferred(&mut self) {
        while self.page_wait.is_none()
            && let Some(job) = self.deferred.pop_front()
        {
            // (It came before the result that waits for the agent's next
            // call: not a sign that the agent moved on.)
            let kept = self
                .unclaimed
                .take_if(|(request, _)| *request != job.request);
            self.submit(job);
            self.unclaimed = self.unclaimed.take().or(kept);
        }
    }

    /// The window closed: everything still waiting gets `browser_closed`.
    pub fn close(&mut self) {
        let parked = self.parked.take().map(|p| (p.reply, p.sent));
        let held = self.held.take().map(|h| (h.reply, false));
        let waiting = self.page_wait.take().map(|w| (w.reply, w.sent));
        let deferred = self.deferred.drain(..).map(|job| (Some(job.reply), false));
        for (sender, sent) in parked
            .into_iter()
            .chain(held)
            .chain(waiting)
            .chain(deferred)
        {
            let mut reply = browser_closed();
            if sent {
                tell_approval(&mut reply, sent);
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
        match catch_unwind(AssertUnwindSafe(|| op(&mut self.browser))) {
            Ok(result) => result,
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
                        let _ = browser.navigate(&url);
                    }
                });
                self.parked = None;
                // The new browser remembers no refusals: nothing to forget.
                self.refusal = None;
                Err(ToolError::Crashed { reopened })
            }
        }
    }

    // A new browser that comes from `site`, on the page `reopen` opens — or
    // on a blank page when that one panics the engine again. Never on
    // `--start-url`: one more page that may panic, and one more site to come
    // from. At the window's size now, so that a page that panics the engine
    // at that size does it here and not in the window's next frame. Returns
    // whether a page is open.
    fn rebuild(&mut self, site: Option<Url>, reopen: impl FnOnce(&mut AgentBrowser)) -> bool {
        let wake = self.browser.state().navigation_wake();
        let agent = self.options.agent.clone();
        let (width, height) = self.browser.viewport();
        let blank = || {
            let mut browser = AgentBrowser::new(agent.clone());
            browser.set_viewport(width, height);
            if let Some(wake) = &wake {
                browser.state_mut().set_navigation_wake(wake.clone());
            }
            if let Some(site) = &site {
                browser.state_mut().continue_from(site.clone());
            }
            browser
        };
        self.browser = blank();
        if catch_unwind(AssertUnwindSafe(|| reopen(&mut self.browser))).is_err() {
            eprintln!("[mb-mcp] the page panicked the engine again; starting on a blank page");
            self.browser = blank();
        }
        // What the page asked on opening has no call to answer to.
        self.browser.drop_question();
        self.browser.state().current_url.is_some()
    }

    // Turn a result into the reply: error reports with repeat counting,
    // and a timeline entry either way.
    fn conclude(
        &mut self,
        request: &Request,
        result: Result<Reply, ToolError>,
        outcome: Option<&str>,
    ) -> Reply {
        let reply = match result {
            Ok(reply) => {
                self.repeats.success();
                reply
            }
            Err(error) => {
                let repeat_count = self.repeats.failure(request, error.code());
                error_reply(&error, repeat_count)
            }
        };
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
    // When the window first painted this card (`card_ready`).
    painted: Option<std::time::Instant>,
}

impl Parked {
    fn new(
        request: Request,
        reply: Option<oneshot::Sender<Reply>>,
        waiting: Waiting,
        context: StepContext,
    ) -> Self {
        Self {
            request,
            reply,
            waiting,
            since: std::time::Instant::now(),
            asked: std::time::Instant::now(),
            context,
            taken: None,
            approved: 0,
            sent: false,
            painted: None,
        }
    }

    // From when on a follow-up card takes presses: it comes up right where
    // the person just pressed Approve. `None`: not painted yet.
    fn ready_at(&self) -> Option<std::time::Instant> {
        self.painted.map(|at| at + FOLLOW_UP_REST)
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

    fn takes_presses(&self) -> bool {
        !self.is_follow_up()
            || self
                .ready_at()
                .is_some_and(|at| at <= std::time::Instant::now())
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
        let reply = worker.process(&job.request);
        // The server side may have given up (client cancelled): fine.
        let _ = job.reply.send(reply);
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
