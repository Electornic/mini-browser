// `mb-mcp replay FILE` (docs/concept.md "기록·재생 (G5a 설계)"): run a
// session log again without an LLM and report the first step whose result
// differs from the recording — the regression point.
//
// Steps go through `worker::execute`, the same code an MCP tool call
// runs, so a replay does exactly what the agent did. Headless, virtual
// clock: the result is deterministic for a given page.

use std::process::ExitCode;

use mb_agent::{
    AgentBrowser, AgentConfig, AgentError, ApproveMode, ClockMode, ObserveOptions, Scope, StartTab,
    StartTabs,
};
use mb_page::dom::NodeId;
use mb_page::input::WindowInput;
use mb_page::state::HIDDEN_SECRET;
use serde_json::{Value, json};

use crate::cli::ReplayOptions;
use crate::session_log::{
    REDACTED, Target, find_target, had_card, is_answer, request_from_json, result_record,
};
use crate::worker::{self, Reply, Request, ToolError};

/// Exit codes (also in `--help`).
pub const SAME: u8 = 0;
pub const DIFFERS: u8 = 1;
pub const BAD_INPUT: u8 = 2;
pub const NEEDS_PERSON: u8 = 3;

const DIFF_LINES: usize = 20;

pub fn run(options: &ReplayOptions) -> ExitCode {
    if options.window || options.preview.is_some() {
        return crate::replay_window::run(options);
    }
    match replay(options) {
        Ok(steps) => {
            eprintln!("replay: {steps} steps, all results match the recording");
            ExitCode::from(SAME)
        }
        Err(Stop { code, message }) => {
            eprintln!("{message}");
            ExitCode::from(code)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Stop {
    pub code: u8,
    pub message: String,
}

fn stop(code: u8, message: impl Into<String>) -> Stop {
    Stop {
        code,
        message: message.into(),
    }
}

/// Replays every step; `Ok(step count)` when all results match.
pub fn replay(options: &ReplayOptions) -> Result<usize, Stop> {
    let mut replayer = Replayer::open(options)?;
    while !replayer.finished() {
        match replayer.step() {
            Some(StepOutcome::Matched(line)) => eprintln!("{line}"),
            Some(StepOutcome::Stopped(stopped)) => {
                let mut stopped = stopped.clone();
                stopped
                    .message
                    .push_str(&format!("\n{}", replayer.summary()));
                return Err(stopped);
            }
            None => break,
        }
    }
    Ok(replayer.position())
}

/// How one replayed step ended.
#[derive(Debug)]
pub enum StepOutcome {
    /// `✓ …` line: the result matched the recording.
    Matched(String),
    /// Differs (the regression point), needs the person, or a bad line.
    Stopped(Stop),
}

/// What came of a page that was still on its way behind in the recording, and is
/// here already: a later step there tells of it. (Numbers of tabs.)
#[derive(Default)]
struct Early {
    /// It was refused, or outside the allowed sites.
    refused: Vec<u32>,
    /// It asked for something, and nobody could be asked.
    dropped: Vec<u32>,
}

/// A replay in progress, one step at a time: the headless `replay` and
/// the replay window both drive it.
pub struct Replayer {
    options: ReplayOptions,
    header: Value,
    steps: Vec<Value>,
    browser: AgentBrowser,
    done: Vec<StepOutcome>,
    early: Early,
}

impl Replayer {
    pub fn open(options: &ReplayOptions) -> Result<Self, Stop> {
        let raw = std::fs::read_to_string(&options.file).map_err(|e| {
            stop(
                BAD_INPUT,
                format!("replay: {}: {e}", options.file.display()),
            )
        })?;
        let mut lines = raw.lines().filter(|l| !l.trim().is_empty()).enumerate();
        let header: Value = match lines.next() {
            Some((_, line)) => serde_json::from_str(line)
                .map_err(|e| stop(BAD_INPUT, format!("replay: header: {e}")))?,
            None => return Err(stop(BAD_INPUT, "replay: empty log")),
        };
        if header["type"] != "session" || header["version"] != crate::session_log::VERSION {
            return Err(stop(
                BAD_INPUT,
                "replay: not a mb-mcp session log (version 1)",
            ));
        }
        if header["prompts"] != crate::prompts::fingerprint() {
            eprintln!(
                "replay: note: recorded with different prompts (only matters for G5c comparisons)"
            );
        }
        let steps = lines
            .map(|(index, line)| {
                serde_json::from_str(line)
                    .map_err(|e| stop(BAD_INPUT, format!("replay: line {}: {e}", index + 1)))
            })
            .collect::<Result<Vec<Value>, Stop>>()?;
        let browser = start_browser(&header, options)?;
        Ok(Replayer {
            options: options.clone(),
            header,
            steps,
            browser,
            done: Vec::new(),
            early: Early::default(),
        })
    }

    /// The recorded viewport (the replay window's page area).
    pub fn viewport(&self) -> (usize, usize) {
        let v = &self.header["viewport"];
        (
            v[0].as_u64().unwrap_or(1280) as usize,
            v[1].as_u64().unwrap_or(800) as usize,
        )
    }

    pub fn total(&self) -> usize {
        self.steps.len()
    }

    /// Steps run so far (the next one is `steps[position]`).
    pub fn position(&self) -> usize {
        self.done.len()
    }

    pub fn matched(&self) -> usize {
        self.done
            .iter()
            .filter(|o| matches!(o, StepOutcome::Matched(_)))
            .count()
    }

    /// All steps ran, or one stopped the replay.
    pub fn finished(&self) -> bool {
        self.position() == self.total() || matches!(self.done.last(), Some(StepOutcome::Stopped(_)))
    }

    pub fn outcomes(&self) -> &[StepOutcome] {
        &self.done
    }

    pub fn browser(&mut self) -> &mut AgentBrowser {
        &mut self.browser
    }

    pub fn file_name(&self) -> String {
        self.options
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// `3 click button "Sign up"` for step `index` (0-based).
    pub fn label(&self, index: usize) -> String {
        self.steps.get(index).map(step_label).unwrap_or_default()
    }

    /// Run the next step; `None` when finished.
    pub fn step(&mut self) -> Option<&StepOutcome> {
        if self.finished() {
            return None;
        }
        let step = &self.steps[self.position()];
        // The person may have switched the approval mode mid-session (the
        // window's ⋮ menu): the step records the mode it ran under.
        let mode = match step.get("approve") {
            Some(mode) => approve_mode(mode),
            None => approve_mode(&self.header["approve"]),
        };
        // And the allowed sites ("Allowed sites" dialog).
        let sites = origins(
            step.get("allow_origins")
                .unwrap_or(&self.header["allow_origins"]),
        );
        let outcome = match mode.and_then(|mode| {
            self.browser.set_approve_mode(mode);
            self.browser.set_allow_origins(sites);
            replay_step(
                &mut self.browser,
                step,
                &self.options.secrets,
                self.options.ignore_text,
                &mut self.early,
            )
        }) {
            Ok(line) => StepOutcome::Matched(line),
            Err(mut stopped) => {
                // A page may echo what was typed: never print a secret.
                for (_, value) in &self.options.secrets {
                    if !value.is_empty() {
                        stopped.message = stopped.message.replace(value.as_str(), REDACTED);
                    }
                }
                StepOutcome::Stopped(stopped)
            }
        };
        self.done.push(outcome);
        self.done.last()
    }

    /// Back to before step 1 (a fresh browser on the start URL).
    pub fn restart(&mut self) {
        if let Ok(browser) = start_browser(&self.header, &self.options) {
            self.browser = browser;
        }
        self.done.clear();
    }

    /// Re-run from the start up to `steps` steps: the replay is
    /// deterministic, so this is how the window goes back.
    pub fn go_to(&mut self, steps: usize) {
        self.restart();
        while self.position() < steps && !self.finished() {
            self.step();
        }
    }

    /// The element the next step will act on, if it has one on the page
    /// (for the window's outline). Issues ids like the step itself would.
    pub fn next_target(&mut self) -> Option<NodeId> {
        if self.finished() {
            return None;
        }
        let target = self.steps[self.position()]
            .get("target")
            .and_then(Target::from_json)?;
        let snapshot = self.browser.observe(&full_observation());
        find_target(&snapshot, &target)
    }

    /// `replay: stopped at step 10 of 10 (9 matched): needs the person`
    pub fn summary(&self) -> String {
        let (total, matched) = (self.total(), self.matched());
        match self.done.last() {
            Some(StepOutcome::Stopped(stopped)) => {
                let why = match stopped.code {
                    DIFFERS => "a result differs",
                    NEEDS_PERSON => "needs the person",
                    _ => "bad log",
                };
                format!(
                    "replay: stopped at step {} of {total} ({matched} matched): {why}",
                    self.position()
                )
            }
            _ if self.position() == total => {
                format!("replay: {total} steps, all results match the recording")
            }
            _ => format!(
                "replay: step {} of {total} ({matched} matched)",
                self.position()
            ),
        }
    }
}

fn start_browser(header: &Value, options: &ReplayOptions) -> Result<AgentBrowser, Stop> {
    let mut config = config_from(header)?;
    // The dots in place of the password would go to the site as one.
    let tabs = header["tabs"].as_array().into_iter().flatten();
    let mut starts = tabs.map(|tab| &tab["url"]).chain([&header["start_url"]]);
    let is_hidden = |url: &Value| url.as_str().is_some_and(|url| url.contains(HIDDEN_SECRET));
    if let Some(url) = starts.find(|url| is_hidden(url)) {
        let what = "this recording begins on a page whose address had a password in it";
        return Err(stop(
            BAD_INPUT,
            format!(
                "replay: {what}, which no log keeps ({url}). Record again from the page before"
            ),
        ));
    }
    // Real text for a person to read; the comparison doesn't depend on
    // fonts (no rects in the log).
    config.system_fonts = options.window || options.preview.is_some();
    let mut browser = AgentBrowser::new(config);
    // (With several tabs that is the one in use, and one of `tabs`.)
    if let Some(url) = header["start_url"].as_str()
        && !header["tabs"].is_array()
    {
        let _ = browser.open_start_page(url);
    }
    if let Some(tabs) = header["tabs"].as_array() {
        let number = |tab: &Value| tab.as_u64().and_then(|n| u32::try_from(n).ok());
        let open = tabs.iter().filter_map(|tab| {
            Some(StartTab {
                number: number(&tab["tab"])?,
                url: tab["url"].as_str().map(String::from),
                failure: serde_json::from_value(tab["failure"].clone()).unwrap_or_default(),
                site: serde_json::from_value(tab["site"].clone()).unwrap_or_default(),
                opener: number(&tab["opener"]),
                awaits: serde_json::from_value(tab["awaits"].clone()).unwrap_or_default(),
                popup: tab["popup"] == true,
                arriving: tab["arriving"] == true,
                linked: tab["linked"] == true,
                unheard: tab["unheard"] == true,
                name: tab["name"].as_str().unwrap_or_default().into(),
                renamed: tab["renamed"].as_str().map(String::from),
            })
        });
        let order = header["tab_order"].as_array();
        let order = order.map_or(&[][..], |order| order).iter();
        browser.open_start_tabs(&StartTabs {
            open: open.collect(),
            used: number(&header["tab"]).unwrap_or(1),
            last: number(&header["last_tab"]).unwrap_or(1),
            order: order.filter_map(number).collect(),
        });
    }
    Ok(browser)
}

fn full_observation() -> ObserveOptions {
    ObserveOptions {
        scope: Scope::Full,
        max_elements: usize::MAX,
        max_text_chars: 0,
        cursor: 0,
    }
}

pub(crate) fn step_label(step: &Value) -> String {
    let n = step["n"].as_u64().unwrap_or(0);
    let tool = step["tool"].as_str().unwrap_or("");
    match step.get("target").and_then(Target::from_json) {
        Some(target) => format!("{n} {tool} {}", target.describe()),
        None => format!("{n} {tool}"),
    }
}

fn approve_mode(value: &Value) -> Result<ApproveMode, Stop> {
    match value.as_str() {
        Some("auto") => Ok(ApproveMode::Auto),
        Some("ask") => Ok(ApproveMode::Ask),
        Some("deny") | None => Ok(ApproveMode::Deny),
        Some(other) => Err(stop(BAD_INPUT, format!("replay: approve {other:?}?"))),
    }
}

fn origins(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|o| o.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn config_from(header: &Value) -> Result<AgentConfig, Stop> {
    let mut config = AgentConfig::default();
    if let Some([w, h]) = header["viewport"].as_array().map(Vec::as_slice) {
        config.viewport_width = w.as_u64().unwrap_or(1280) as usize;
        config.viewport_height = h.as_u64().unwrap_or(800) as usize;
    }
    config.approve = approve_mode(&header["approve"])?;
    config.allow_origins = origins(&header["allow_origins"]);
    if let Some(seed) = header["seed"].as_u64().and_then(|s| u32::try_from(s).ok()) {
        config.seed = seed;
    }
    // Deterministic whatever the recording used.
    config.clock = ClockMode::Virtual;
    config.system_fonts = false;
    Ok(config)
}

fn replay_step(
    browser: &mut AgentBrowser,
    step: &Value,
    secrets: &[(String, String)],
    ignore_text: bool,
    early: &mut Early,
) -> Result<String, Stop> {
    let n = step["n"].as_u64().unwrap_or(0);
    let tool = step["tool"].as_str().unwrap_or("");
    let mut request = request_from_json(tool, &step["args"])
        .map_err(|e| stop(BAD_INPUT, format!("replay: step {n}: {e}")))?;
    let target = step.get("target").and_then(Target::from_json);
    let label = step_label(step);

    if step["person_moved"] == true {
        return Err(stop(
            NEEDS_PERSON,
            format!(
                "✗ {label}: before this step the person changed the page in the window — that isn't in the log, so it can't be replayed"
            ),
        ));
    }

    // Ids are only accepted once an observation listed them, and the
    // recorded id may belong to a different element now.
    let snapshot = browser.observe(&full_observation());
    if let Some(target) = &target {
        let id = find_target(&snapshot, target).ok_or_else(|| {
            stop(
                DIFFERS,
                format!(
                    "✗ {label}: target {} not found on the page",
                    target.describe()
                ),
            )
        })?;
        set_id(&mut request, id);
    }

    // A password: the value isn't in the log. A log is input from
    // whoever wrote it, so a secret only ever goes into a real password
    // field on a local development host — never wherever a log points.
    let local = browser
        .state()
        .current_url
        .as_ref()
        .is_some_and(|u| mb_agent::is_local_dev_host(&u.host));
    let field = request_id(&request);
    let password_field = snapshot.all_elements().any(|e| {
        Some(e.id) == field && matches!(e.value, Some(mb_agent::ElementValue::Hidden { .. }))
    });
    let secret = |target: &Option<Target>| -> Result<String, Stop> {
        let name = target.as_ref().map(|t| t.name.as_str()).unwrap_or("");
        if !local || !password_field {
            return Err(stop(
                NEEDS_PERSON,
                format!(
                    "✗ {label}: won't type a --secret here: secrets go only into password fields on local development hosts"
                ),
            ));
        }
        secrets
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.clone())
            .ok_or_else(|| {
                stop(
                    NEEDS_PERSON,
                    format!(
                        "✗ {label}: needs the password for field {name:?}: pass --secret \"{name}\" with {} set",
                        crate::cli::secret_env_var(name)
                    ),
                )
            })
    };
    let resolved_by = step["resolved_by"].as_str();
    let recorded_error = step["result"]["error"].as_str();
    // A redacted password is only needed if it was actually typed: by the
    // agent (the step succeeded) — the person's case is handled below.
    // A step that ended in `handoff_required` runs as is and must end
    // there again.
    if let Request::Type { text, .. } = &mut request
        && text == REDACTED
        && recorded_error.is_none()
        && resolved_by.is_none()
    {
        *text = secret(&target)?;
    }

    if resolved_by == Some("page_left") {
        return Err(stop(
            NEEDS_PERSON,
            format!(
                "✗ {label}: the page changed under the approval card — when isn't in the log, so it can't be replayed"
            ),
        ));
    }

    if resolved_by == Some("tab_closed") {
        return Err(stop(
            NEEDS_PERSON,
            format!(
                "✗ {label}: the tab the person was asked in, or did a step in, was closed before they were done — when isn't in the log, so it can't be replayed"
            ),
        ));
    }

    // `stale_element` says what the agent had *observed*, which replay
    // doesn't reproduce (it observes the whole page every step): compare
    // the page without re-running the step.
    // The same for a call meant for another tab than the agent is in.
    let not_run = step["not_run"] == true;
    if let Some(code) = recorded_error.filter(|code| not_run || *code == "stale_element") {
        let reply = Reply::Error(worker::ErrorReport {
            code: code.into(),
            message: String::new(),
            hint: String::new(),
            repeat_count: 1,
            observation: None,
            page: None,
        });
        return compare(
            browser,
            step,
            &reply,
            &format!("{label} (not re-run)"),
            ignore_text,
            early,
        );
    }

    // The page's clock runs only during calls here: what it sent by itself
    // between two calls, and the window dropped, may come during a wait.
    // Only what the recorded wait asked about is a question.
    browser.set_asks_only(match (&request, resolved_by) {
        (Request::WaitFor { .. }, None) => Some(Vec::new()),
        (Request::WaitFor { .. }, Some(_)) if step["asked"].is_array() => {
            Some(origins(&step["asked"]))
        }
        _ => None,
    });
    let mut executed = worker::execute(browser, &request);
    let asked = matches!(
        executed,
        Err(ToolError::Agent(AgentError::ApprovalPending { .. }))
    );
    // Cards the person approved one after another in this call.
    for _ in 0..step["approved_before"].as_u64().unwrap_or(0) {
        if !matches!(
            executed,
            Err(ToolError::Agent(AgentError::ApprovalPending { .. }))
        ) {
            break;
        }
        browser.show_agent_tab(&mut WindowInput::default());
        executed = browser
            .resolve_approval(true)
            .map(worker::observation_reply)
            .map_err(ToolError::from);
    }
    // (The person answers a card in its tab.)
    if resolved_by.is_some_and(is_answer) {
        browser.show_agent_tab(&mut WindowInput::default());
    }
    let reply = match executed {
        Ok(reply) => reply,
        Err(ToolError::Agent(AgentError::ApprovalPending { action })) => match resolved_by {
            Some("person_approved") => outcome(browser.resolve_approval(true)),
            // It couldn't go out any more: the page was leaving, or its frame
            // gone. How far it was isn't in the log, and here it might be sent.
            Some("person_approved_not_sent") => {
                return Err(stop(
                    NEEDS_PERSON,
                    format!(
                        "✗ {label}: the person approved this when it could no longer be sent (the page had moved on under the card) — when that was isn't in the log, so it can't be replayed"
                    ),
                ));
            }
            Some("person_denied") => outcome(browser.resolve_approval(false)),
            // The person took the site off the allowed sites while the
            // card was up (the next step carries the new list).
            Some("person_changed_sites") => outcome(browser.block_pending_approval()),
            // The person did the step in the window: what they did isn't
            // in the log (only the agent's steps are).
            Some("person_handed_back") => {
                return Err(stop(
                    NEEDS_PERSON,
                    format!(
                        "✗ {label}: the person did this step themselves in the window — that isn't in the log, so it can't be replayed"
                    ),
                ));
            }
            // Logs from before hand-back (2026-11-22): `taken_over` came
            // right away.
            Some("person_took_over") => match browser.resolve_approval(false) {
                Err(AgentError::ApprovalDenied { observation, .. }) => {
                    worker::error_reply(&ToolError::TakenOver(observation.to_blocks()), 1)
                }
                other => outcome(other),
            },
            _ => {
                return Err(stop(
                    DIFFERS,
                    format!(
                        "✗ {label}: now needs approval ({action}), which the recording didn't ask for"
                    ),
                ));
            }
        },
        Err(ToolError::Agent(AgentError::HandoffRequired { id, .. }))
            if resolved_by == Some("person_filled") =>
        {
            let value = secret(&target)?;
            browser.begin_handoff(id);
            browser
                .fill_as_person(id, &value)
                .map_err(|e| stop(DIFFERS, format!("✗ {label}: {}", e.message())))?;
            worker::observation_reply(browser.finish_handoff())
        }
        Err(ToolError::Agent(AgentError::HandoffRequired { .. }))
            if resolved_by == Some("person_declined") =>
        {
            worker::error_reply(&ToolError::HandoffDeclined, 1)
        }
        Err(error) => worker::error_reply(&error, 1),
    };

    // Nor is it one if the page that asked had asked before it could, here.
    let asked_early = !asked
        && resolved_by.is_some_and(had_card)
        && early
            .dropped
            .iter()
            .any(|number| has_tab(step, *number, "in use"));
    let compared = compare(browser, step, &reply, &label, ignore_text, early);
    // Under the card of a `wait_for` the page went on, and that is what the
    // call waited for: the same result is the same, another one says nothing.
    // So does one of a call under whose card a page opened a tab.
    let went_on = matches!(request, Request::WaitFor { .. }) || step["went_on"] == true;
    let went_on = went_on || asked_early;
    if went_on && resolved_by.is_some() {
        return compared.map_err(|differs| {
            stop(
                NEEDS_PERSON,
                format!(
                    "{}\n(may be no regression: the page went on while the person decided, and for how long isn't in the log)",
                    differs.message.replace(" (regression point)", "")
                ),
            )
        });
    }
    compared
}

/// Tab `number` was so in the recorded result: "in use", "no page".
fn has_tab(step: &Value, number: u32, how: &str) -> bool {
    let line = json!(format!("t{number} ({how})"));
    let tabs = step["result"]["tabs"].as_array();
    tabs.into_iter().flatten().any(|tab| *tab == line)
}

fn compare(
    browser: &mut AgentBrowser,
    step: &Value,
    reply: &Reply,
    label: &str,
    ignore_text: bool,
    early: &mut Early,
) -> Result<String, Stop> {
    let got = result_record(browser, reply);
    let mut recorded = step["result"].clone();
    let mut got = got;
    // Logs from before text was recorded have none to compare.
    if ignore_text || recorded.get("text").is_none() {
        recorded.as_object_mut().map(|o| o.remove("text"));
        got.as_object_mut().map(|o| o.remove("text"));
    }
    // What was on its way behind in the recording may be refused here within the
    // call, and there in a later one that goes to that tab.
    let is = |number: &u32, how: &str| has_tab(step, *number, how);
    let of_refusal = |result: &Value| {
        let code = result["error"].as_str();
        matches!(code, Some("approval_denied" | "navigation_blocked"))
    };
    let refused_in = browser.refused_in();
    let late = |number: &u32| is(number, "no page");
    if of_refusal(&got) && recorded["ok"] == true {
        if !refused_in.is_empty() && refused_in.iter().all(late) {
            got["ok"] = json!(true);
            got.as_object_mut().map(|o| o.remove("error"));
        }
    } else if of_refusal(&recorded)
        && got["ok"] == true
        && early.refused.iter().any(|number| is(number, "in use"))
    {
        got["ok"] = json!(false);
        got["error"] = recorded["error"].clone();
    }
    early.refused.extend(refused_in);
    early.dropped.extend(browser.dropped_in());
    early.refused.retain(late);
    early.dropped.retain(late);
    // An error that was recorded is the expected result: say so.
    let expected_error = match recorded["error"].as_str() {
        Some(code) => format!(" ({code}, as recorded)"),
        None => String::new(),
    };
    match difference(&recorded, &got) {
        None => Ok(format!("✓ {label}{expected_error}")),
        Some(diff) => Err(stop(
            DIFFERS,
            format!("✗ {label}: result differs from the recording (regression point)\n{diff}"),
        )),
    }
}

fn outcome(result: Result<mb_agent::Observation, AgentError>) -> Reply {
    match result {
        Ok(observation) => worker::observation_reply(observation),
        Err(error) => worker::error_reply(&ToolError::Agent(error), 1),
    }
}

fn request_id(request: &Request) -> Option<NodeId> {
    let id = match request {
        Request::Click { id } | Request::Hover { id } | Request::Type { id, .. } => id,
        Request::WaitFor { id: Some(id), .. } | Request::Scroll { id: Some(id), .. } => id,
        _ => return None,
    };
    mb_agent::parse_id(id)
}

fn set_id(request: &mut Request, id: NodeId) {
    let new = mb_agent::id_text(id);
    match request {
        Request::Click { id } | Request::Hover { id } | Request::Type { id, .. } => *id = new,
        Request::WaitFor { id: Some(id), .. } | Request::Scroll { id: Some(id), .. } => *id = new,
        _ => {}
    }
}

/// `None` when the recorded and replayed results agree; otherwise a
/// readable difference.
pub fn difference(recorded: &Value, got: &Value) -> Option<String> {
    let mut out = String::new();
    for field in ["ok", "error", "url", "title"] {
        if recorded.get(field) != got.get(field) {
            out.push_str(&format!(
                "  {field}: recorded {} · now {}\n",
                recorded.get(field).unwrap_or(&Value::Null),
                got.get(field).unwrap_or(&Value::Null)
            ));
        }
    }
    let list = |v: &Value, key: &str| -> Vec<String> {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|e| e.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    for (key, prefix) in [("elements", ""), ("text", "text "), ("tabs", "tab ")] {
        let (before, mut after) = (list(recorded, key), list(got, key));
        if key == "tabs" {
            // (The window did not wait for what loaded behind: whatever came is
            // what the recording had on its way.)
            for line in before.iter().filter(|line| line.ends_with("(no page)")) {
                let number = line.split(' ').next().unwrap_or_default();
                let its = |one: &&mut String| one.split(' ').next() == Some(number);
                if let Some(one) = after.iter_mut().find(its)
                    && !one.ends_with("(in use)")
                {
                    one.clone_from(line);
                }
            }
        }
        if before != after {
            let mut remaining = after.clone();
            let mut lines = Vec::new();
            for line in &before {
                match remaining.iter().position(|l| l == line) {
                    Some(i) => {
                        remaining.remove(i);
                    }
                    None => lines.push(format!("  - {prefix}{line}")),
                }
            }
            lines.extend(remaining.iter().map(|line| format!("  + {prefix}{line}")));
            if lines.is_empty() {
                lines.push(format!("  (same {key}, different order)"));
            }
            let extra = lines.len().saturating_sub(DIFF_LINES);
            for line in lines.into_iter().take(DIFF_LINES) {
                out.push_str(&line);
                out.push('\n');
            }
            if extra > 0 {
                out.push_str(&format!("  … {extra} more\n"));
            }
        }
    }
    (!out.is_empty()).then(|| out.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::cli::Options;
    use crate::worker::{TabsAction, Worker};

    // A fixture server whose home page can be swapped between recording
    // and replay (to simulate a regression).
    fn server(home: Arc<Mutex<String>>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                let _ = reader.read_line(&mut request_line);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                }
                let body = if request_line.contains(" /next ") {
                    "<html><head><title>Next</title></head><body><p>Second</p></body></html>"
                        .to_string()
                } else {
                    home.lock().unwrap().clone()
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        base
    }

    fn home(button: &str) -> String {
        home_with(button, "2 items")
    }

    fn home_with(button: &str, note: &str) -> String {
        format!(
            "<html><head><title>Home</title></head><body><p>{note}</p><label for=\"n\">Name</label><input id=\"n\"><label for=\"p\">Password</label><input id=\"p\" type=\"password\"><button onclick=\"var c = document.createElement('input'); c.setAttribute('type', 'checkbox'); document.body.appendChild(c);\">{button}</button><a href=\"/next\">Next</a></body></html>"
        )
    }

    fn log_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mb-replay-{}-{name}.jsonl", std::process::id()))
    }

    fn headless_with_log(path: &std::path::Path) -> Worker {
        let mut agent = AgentConfig {
            viewport_width: 800,
            viewport_height: 600,
            ..AgentConfig::default()
        };
        agent.system_fonts = false;
        Worker::new(Options {
            agent,
            start_url: None,
            window: false,
            preview: None,
            preview_clicks: Vec::new(),
            preview_scale: 1.0,
            preview_menu: false,
            preview_pause: false,
            preview_agent_view: None,
            preview_answer: None,
            preview_sites: None,
            theme: crate::overlay::ThemeChoice::System,
            http_port: None,
            attach: None,
            log: Some(path.to_path_buf()),
        })
    }

    fn id_in(reply: &Reply, needle: &str) -> String {
        let Reply::Observation { page, .. } = reply else {
            panic!("expected an observation: {reply:?}")
        };
        let line = page.lines().find(|l| l.contains(needle)).unwrap();
        line[1..line.find(']').unwrap()].to_string()
    }

    // navigate → type → click (adds an element) → click link
    fn record(base: &str, path: &std::path::Path) {
        let mut worker = headless_with_log(path);
        let page = worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        let (name, password, add, next) = (
            id_in(&page, "name=\"Name\""),
            id_in(&page, "name=\"Password\""),
            id_in(&page, "button"),
            id_in(&page, "name=\"Next\""),
        );
        let steps = [
            (
                Request::Type {
                    id: name,
                    text: "hello".into(),
                    clear: false,
                    submit: false,
                },
                None,
            ),
            // Headless: the password is handed to a person (who isn't there).
            (
                Request::Type {
                    id: password,
                    text: "secret-probe".into(),
                    clear: false,
                    submit: false,
                },
                Some("handoff_required"),
            ),
            (Request::Click { id: add }, None),
            // A made-up id: the agent's mistake is part of the run.
            (Request::Click { id: "e999".into() }, Some("stale_element")),
            (Request::Click { id: next }, None),
        ];
        for (request, error) in steps {
            match (worker.process(&request), error) {
                (Reply::Observation { .. }, None) => {}
                (Reply::Error(report), Some(code)) => assert_eq!(report.code, code),
                (reply, _) => panic!("{request:?}: unexpected {reply:?}"),
            }
        }
    }

    fn options(path: &std::path::Path) -> ReplayOptions {
        ReplayOptions {
            file: path.to_path_buf(),
            secrets: Vec::new(),
            ignore_text: false,
            window: false,
            preview: None,
            preview_steps: 0,
            preview_scale: 1.0,
        }
    }

    #[test]
    fn a_recorded_session_replays_and_matches() {
        let page = Arc::new(Mutex::new(home("Add")));
        let base = server(page);
        let path = log_path("match");
        record(&base, &path);
        let log = std::fs::read_to_string(&path).unwrap();
        assert_eq!(log.lines().count(), 7, "header + 6 steps:\n{log}");
        assert!(!log.contains("secret-probe"), "{log}");
        assert!(
            log.contains(r#""target":{"name":"Add","nth":0,"role":"button"}"#),
            "{log}"
        );
        assert!(log.contains(r#""text":"hello""#));
        // No --secret needed: the password was never typed.
        assert_eq!(replay(&options(&path)).unwrap(), 6);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn hover_is_logged_and_replayed() {
        // compat round 5 1b: the `hover` tool is a step like `click` —
        // logged with its target (argument `id`, as `click`), replayed through
        // `worker::execute`.
        let page = Arc::new(Mutex::new(home("Add")));
        let base = server(page);
        let path = log_path("hover");
        let mut worker = headless_with_log(&path);
        let home_page = worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        let add = id_in(&home_page, "button");
        let reply = worker.process(&Request::Hover { id: add });
        assert!(matches!(reply, Reply::Observation { .. }), "{reply:?}");
        drop(worker);
        let log = std::fs::read_to_string(&path).unwrap();
        assert!(log.contains(r#""tool":"hover""#), "{log}");
        assert!(log.contains(r#""id":"e"#), "{log}");
        assert!(
            log.contains(r#""target":{"name":"Add","nth":0,"role":"button"}"#),
            "{log}"
        );
        assert_eq!(replay(&options(&path)).unwrap(), 2);
        let _ = std::fs::remove_file(&path);
    }

    const OPENS: &str = "<html><head><title>Home</title></head><body><p>First</p>\
        <button onclick=\"window.open('/next')\">Open</button></body></html>";

    #[test]
    fn tabs_replay_by_their_numbers() {
        let base = server(Arc::new(Mutex::new(OPENS.into())));
        let path = log_path("tabs");
        let mut worker = headless_with_log(&path);
        let home = worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        let open = id_in(&home, "button");
        let tabs = |action| Request::Tabs(action);
        for request in [
            Request::Click { id: open },
            tabs(TabsAction::Select { tab: 1 }),
            tabs(TabsAction::Open {
                url: format!("{base}/next"),
            }),
            tabs(TabsAction::Close { tab: 2 }),
            tabs(TabsAction::List),
        ] {
            let reply = worker.process(&request);
            assert!(matches!(reply, Reply::Observation { .. }), "{reply:?}");
        }
        drop(worker);
        let log = std::fs::read_to_string(&path).unwrap();
        assert!(log.contains(r#""tabs":["t1 http://"#), "{log}");
        assert_eq!(replay(&options(&path)).unwrap(), 6);
        // A page that opens none any more is a regression.
        let log = log.replace(r#""t2 (in use)""#, r#""t5 (in use)""#);
        std::fs::write(&path, log).unwrap();
        let stopped = replay(&options(&path)).unwrap_err();
        assert_eq!(stopped.code, DIFFERS);
        assert!(
            stopped.message.contains("- tab t5 (in use)"),
            "{}",
            stopped.message
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_recording_begun_with_several_tabs_opens_them() {
        let base = server(Arc::new(Mutex::new(OPENS.into())));
        let dir = std::env::temp_dir().join(format!("mb-replay-{}-several/", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut worker = headless_with_log(&dir.join("x"));
        worker.stop_recording();
        let open = |url: &str| {
            Request::Tabs(TabsAction::Open {
                url: format!("{base}{url}"),
            })
        };
        worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        // t2 is closed when it begins: its number is not used again.
        for request in [
            open("/next"),
            open("/next"),
            open("/"),
            Request::Tabs(TabsAction::Close { tab: 2 }),
            Request::Tabs(TabsAction::Select { tab: 3 }),
        ] {
            worker.process(&request);
        }
        worker.record_into(&dir);
        for request in [
            Request::Tabs(TabsAction::List),
            Request::Tabs(TabsAction::Select { tab: 4 }),
            open("/next"),
        ] {
            worker.process(&request);
        }
        let path = worker.recording().unwrap().file.unwrap();
        drop(worker);
        assert_eq!(replay(&options(&path)).unwrap(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_opens_its_tabs_as_they_were() {
        const HOME: &str = "<html><body><p>First</p>
            <button onclick=\"window.open('/next')\">Two</button>
            <button onclick=\"window.w = window.open('')\">Empty</button>
            <button onclick=\"window.w.location = '/next'\">Fill</button></body></html>";
        let base = server(Arc::new(Mutex::new(HOME.into())));
        let dir = std::env::temp_dir().join(format!("mb-replay-{}-as-were/", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut worker = headless_with_log(&dir.join("x"));
        worker.stop_recording();
        let tab = |action| Request::Tabs(action);
        let page = worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        let (two, empty) = (id_in(&page, "\"Two\""), id_in(&page, "\"Empty\""));
        worker.process(&Request::Click { id: empty });
        worker.process(&tab(TabsAction::Select { tab: 1 }));
        worker.process(&Request::Click { id: two });
        // (Its address with all of it: `/next` alone is another page.)
        for action in [
            TabsAction::Open {
                url: format!("{base}/next?page=2"),
            },
            TabsAction::Open {
                url: format!("{base}/next"),
            },
            // The last one is closed again; one that t1 opened is in use.
            TabsAction::Close { tab: 5 },
            TabsAction::Select { tab: 3 },
        ] {
            let reply = worker.process(&tab(action));
            assert!(matches!(reply, Reply::Observation { .. }), "{reply:?}");
        }
        worker.record_into(&dir);
        let steps = [
            (tab(TabsAction::List), "t2 (empty)"),
            (tab(TabsAction::Close { tab: 3 }), "t1 (this one)"),
            (tab(TabsAction::Select { tab: 4 }), "First"),
            (
                tab(TabsAction::Open {
                    url: format!("{base}/next"),
                }),
                "t6 (this one)",
            ),
        ];
        for (request, says) in steps {
            let Reply::Observation { browser, page } = worker.process(&request) else {
                panic!("{request:?}");
            };
            let said = browser + &page;
            assert!(said.contains(says), "{says}: {said}");
        }
        let path = worker.recording().unwrap().file.unwrap();
        drop(worker);
        assert_eq!(replay(&options(&path)).unwrap(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Codex (#70): the same for what stands in a frame.
    #[test]
    fn typing_in_a_frame_is_logged_and_replayed() {
        let framed = |note: &str| {
            format!(
                "<html><body><input aria-label=Word><iframe srcdoc=\"<p>{note}</p>\
                 <input aria-label=Word><input type=password aria-label=Pin>\"></iframe></body></html>"
            )
        };
        let page = Arc::new(Mutex::new(framed("inner words")));
        let base = server(page.clone());
        let path = log_path("frame");
        let mut worker = headless_with_log(&path);
        let seen = worker.process(&Request::Navigate {
            url: format!("{base}/"),
        });
        let Reply::Observation { page: text, .. } = &seen else {
            panic!("{seen:?}")
        };
        let ids: Vec<String> = text
            .lines()
            .filter(|l| l.contains("name=\"Word\""))
            .map(|l| l[1..l.find(']').unwrap()].to_string())
            .collect();
        assert!(ids[1].starts_with('f'), "{ids:?}");
        for (id, text, error) in [
            (ids[1].clone(), "typed inside", false),
            (id_in(&seen, "name=\"Pin\""), "secret-probe", true),
        ] {
            let reply = worker.process(&Request::Type {
                id,
                text: text.into(),
                clear: false,
                submit: false,
            });
            assert_eq!(matches!(reply, Reply::Error(_)), error, "{reply:?}");
        }
        drop(worker);
        let log = std::fs::read_to_string(&path).unwrap();
        assert!(log.contains("typed inside"), "{log}");
        assert!(log.contains(r#""target":{"name":"Word","nth":1,"#), "{log}");
        assert!(!log.contains("secret-probe"), "{log}");
        assert_eq!(replay(&options(&path)).unwrap(), 3);

        // Aimed at the frame's password field, a secret may be typed; at
        // its plain field never.
        let aim = |field: &str| {
            let doctored = log.replace("typed inside", REDACTED).replacen(
                r#""name":"Word","nth":1"#,
                &format!(r#""name":"{field}","nth":{}"#, usize::from(field == "Word")),
                1,
            );
            std::fs::write(&path, doctored).unwrap();
            let mut options = options(&path);
            options.secrets.push((field.into(), "hunter2".into()));
            replay(&options).unwrap_err().message
        };
        assert!(aim("Word").contains("won't type a --secret here"));
        assert!(!aim("Pin").contains("won't type a --secret here"));

        // What the frame says is part of the page.
        std::fs::write(&path, &log).unwrap();
        *page.lock().unwrap() = framed("other words");
        let stop = replay(&options(&path)).unwrap_err();
        assert!(
            stop.message.contains("- text inner words"),
            "{}",
            stop.message
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_changed_page_is_reported_as_the_regression_point() {
        let page = Arc::new(Mutex::new(home("Add")));
        let base = server(page.clone());
        let path = log_path("regress");
        record(&base, &path);
        *page.lock().unwrap() = home("Add item");
        let stop = replay(&options(&path)).unwrap_err();
        assert_eq!(stop.code, DIFFERS);
        // Step 1 (navigate) already differs: the button's name changed.
        assert!(stop.message.starts_with("✗ 1 navigate"), "{}", stop.message);
        assert!(
            stop.message.contains("- button \"Add\""),
            "{}",
            stop.message
        );
        assert!(
            stop.message.contains("+ button \"Add item\""),
            "{}",
            stop.message
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_text_only_change_is_caught_unless_ignored() {
        let page = Arc::new(Mutex::new(home("Add")));
        let base = server(page.clone());
        let path = log_path("text");
        record(&base, &path);
        *page.lock().unwrap() = home_with("Add", "3 items");
        let stop = replay(&options(&path)).unwrap_err();
        assert!(stop.message.contains("- text 2 items"), "{}", stop.message);
        assert!(stop.message.contains("+ text 3 items"), "{}", stop.message);
        assert!(
            stop.message
                .contains("stopped at step 1 of 6 (0 matched): a result differs"),
            "{}",
            stop.message
        );
        let mut ignoring = options(&path);
        ignoring.ignore_text = true;
        assert_eq!(replay(&ignoring).unwrap(), 6);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_doctored_log_cannot_aim_a_secret_at_a_plain_field() {
        let base = server(Arc::new(Mutex::new(home("Add"))));
        let path = log_path("doctored");
        record(&base, &path);
        // Someone edits the log so the "Name" step types a secret.
        let log = std::fs::read_to_string(&path)
            .unwrap()
            .replace(r#""text":"hello""#, r#""text":"<redacted>""#);
        std::fs::write(&path, log).unwrap();
        let mut options = options(&path);
        options
            .secrets
            .push(("Name".into(), "real-password".into()));
        let stop = replay(&options).unwrap_err();
        assert_eq!(stop.code, NEEDS_PERSON);
        assert!(
            stop.message.contains("won't type a --secret here"),
            "{}",
            stop.message
        );
        assert!(!stop.message.contains("real-password"));
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn the_log_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let base = server(Arc::new(Mutex::new(home("Add"))));
        let path = log_path("mode");
        // An old, world-readable file at that path gets tightened too.
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        record(&base, &path);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn stepping_back_reaches_the_same_state() {
        let base = server(Arc::new(Mutex::new(home("Add"))));
        let path = log_path("back");
        record(&base, &path);
        let mut replayer = Replayer::open(&options(&path)).unwrap();
        assert_eq!((replayer.position(), replayer.total()), (0, 6));
        // Step 4 (click Add) is next after three steps: its target exists.
        for _ in 0..3 {
            assert!(matches!(replayer.step(), Some(StepOutcome::Matched(_))));
        }
        let target = replayer.next_target();
        assert!(target.is_some());
        let page = |r: &mut Replayer| {
            let snapshot = r.browser().full_snapshot();
            snapshot
                .elements
                .iter()
                .map(crate::session_log::element_line)
                .collect::<Vec<_>>()
        };
        replayer.step();
        let after_four = page(&mut replayer);
        // Back one, then forward again: same page, same next target.
        replayer.go_to(3);
        assert_eq!(replayer.position(), 3);
        assert_eq!(replayer.next_target(), target);
        replayer.step();
        assert_eq!(page(&mut replayer), after_four);
        while replayer.step().is_some() {}
        assert!(replayer.finished());
        assert_eq!(replayer.matched(), 6);
        assert_eq!(
            replayer.summary(),
            "replay: 6 steps, all results match the recording"
        );
        replayer.restart();
        assert_eq!(replayer.position(), 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_same_run_logs_the_same_bytes() {
        let base = server(Arc::new(Mutex::new(home("Add"))));
        let (a, b) = (log_path("det-a"), log_path("det-b"));
        record(&base, &a);
        record(&base, &b);
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            std::fs::read_to_string(&b).unwrap()
        );
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn differences_list_lost_and_new_elements() {
        let recorded = serde_json::json!({"ok": true, "url": "u", "title": "t",
            "elements": ["button \"A\"", "link \"B\""]});
        let got = serde_json::json!({"ok": false, "error": "stale_element", "url": "u", "title": "t",
            "elements": ["link \"B\"", "checkbox \"C\" [ ]"]});
        let diff = difference(&recorded, &got).unwrap();
        assert!(diff.contains("ok: recorded true · now false"), "{diff}");
        assert!(diff.contains("- button \"A\""));
        assert!(diff.contains("+ checkbox \"C\" [ ]"));
        assert!(difference(&recorded, &recorded).is_none());
    }
}
