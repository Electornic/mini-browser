//! Probe-only counters for real-site surveys (compat round 4 P4, round 5
//! step 0 P1).
//!
//! `compat_probe` reads how many scripts ran and how many finished without
//! a top-level exception — "how far did the page's JS get". Like
//! `net::survey_stats`, nothing in the browser reads these: they never
//! reach an observation, an action or a policy decision (determinism rule,
//! AGENTS.md).
//!
//! Per thread — the thread that owns the `BrowserState` runs every script
//! of its page, so a probe (one page per process) and a test (one browser
//! per test thread) each read exactly their own counts.
//!
//! Round 5 P1 (docs/compat-round5.md D9 ③) splits the column four ways:
//!   * classic — parser-inserted classic scripts that ran (`run` /
//!     `completed`, the old `js_scripts` value — unchanged);
//!   * nomodule — the subset of those carrying `nomodule` (they run today
//!     and stop running once modules do, step 3d);
//!   * module — the document's `type=module` scripts (they run from 3d —
//!     `completed` = evaluated to the end);
//!   * dynamic — JS-type scripts a page script connected through a DOM
//!     insertion method (`js/insertion.rs` — none run yet, step 3b).
//!
//! Round 6 P2 (docs/compat-round6.md D8): every uncaught exception's
//! console line, attributed to the script that was running — a classic,
//! module or dynamic script's own run, and for a callback (timer, rAF,
//! listener, observer, custom element reaction) the script that was
//! running when it was registered. The console line itself is unchanged
//! (the observation's `console:` block and the probe's classifier read
//! it); this side list is the probe's only (`js_first_err6_src`). 5차's
//! daum misattribution: index.js died inside a call into tiara, and the
//! top stack frame's URL named tiara.

use std::cell::{Cell, RefCell};

thread_local! {
    static RUN: Cell<usize> = const { Cell::new(0) };
    static COMPLETED: Cell<usize> = const { Cell::new(0) };
    static NOMODULE_RUN: Cell<usize> = const { Cell::new(0) };
    static NOMODULE_COMPLETED: Cell<usize> = const { Cell::new(0) };
    static MODULES: Cell<usize> = const { Cell::new(0) };
    static MODULES_COMPLETED: Cell<usize> = const { Cell::new(0) };
    static DYNAMIC: Cell<usize> = const { Cell::new(0) };
    static DYNAMIC_COMPLETED: Cell<usize> = const { Cell::new(0) };
    static SCRIPT_STACK: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static UNCAUGHT: RefCell<Vec<UncaughtNote>> = const { RefCell::new(Vec::new()) };
    static FAILED_INLINE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Round 6 P2: one uncaught exception — the script it is attributed to
/// (its URL or inline label, `""` when none was running) and its console
/// line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncaughtNote {
    pub script: String,
    pub text: String,
}

/// More than any page logs; past it the list stops growing.
const MAX_UNCAUGHT: usize = 10_000;

/// The uncaught exceptions this thread's pages reported, in console order.
pub fn uncaught_survey() -> Vec<UncaughtNote> {
    UNCAUGHT.with(|list| list.borrow().clone())
}

/// A script's run (or a callback attributed to `label`) begins.
pub(crate) fn enter_script(label: &str) {
    SCRIPT_STACK.with(|stack| {
        let mut stack = stack.borrow_mut();
        if stack.is_empty() {
            super::limits::begin_run();
        }
        stack.push(label.to_string());
    });
}

/// The run [`enter_script`] began ended.
pub(crate) fn leave_script() {
    SCRIPT_STACK.with(|stack| {
        let mut stack = stack.borrow_mut();
        stack.pop();
        if stack.is_empty() {
            super::limits::end_run();
        }
    });
}

/// No script runs now. (One that was stopped did not say so itself.)
pub(crate) fn no_script_runs() {
    SCRIPT_STACK.with(|stack| stack.borrow_mut().clear());
    super::limits::end_run();
}

/// The label of the script running now (`""` outside every script).
pub(crate) fn current_script() -> String {
    SCRIPT_STACK.with(|stack| stack.borrow().last().cloned().unwrap_or_default())
}

/// Record an uncaught exception's console line against `script`.
pub(crate) fn note_uncaught(script: &str, text: &str) {
    UNCAUGHT.with(|list| {
        let mut list = list.borrow_mut();
        if list.len() < MAX_UNCAUGHT {
            list.push(UncaughtNote {
                script: script.to_string(),
                text: text.to_string(),
            });
        }
    });
}

/// An inline dynamic script threw: its run has ended by the time the JS
/// caller reports the exception (`insertion_boot.js`), so the label waits
/// here for that report ([`take_failed_inline`]).
pub(crate) fn note_failed_inline(label: &str) {
    FAILED_INLINE.with(|slot| *slot.borrow_mut() = Some(label.to_string()));
}

pub(crate) fn take_failed_inline() -> Option<String> {
    FAILED_INLINE.with(|slot| slot.borrow_mut().take())
}

/// Scripts this thread's pages ran since the thread started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScriptSurveyStats {
    /// Parser-inserted classic scripts run / finished without throwing.
    pub run: usize,
    pub completed: usize,
    /// Of `run` / `completed`, those with a `nomodule` attribute.
    pub nomodule_run: usize,
    pub nomodule_completed: usize,
    /// The documents' module scripts (`type=module`, external or inline
    /// with text) / how many ran to the end (0 until step 3d).
    pub modules: usize,
    pub modules_completed: usize,
    /// JS-type scripts connected by a page script's DOM insertion / how many
    /// ran to the end (0 until step 3b).
    pub dynamic: usize,
    pub dynamic_completed: usize,
}

pub fn script_survey_stats() -> ScriptSurveyStats {
    ScriptSurveyStats {
        run: RUN.get(),
        completed: COMPLETED.get(),
        nomodule_run: NOMODULE_RUN.get(),
        nomodule_completed: NOMODULE_COMPLETED.get(),
        modules: MODULES.get(),
        modules_completed: MODULES_COMPLETED.get(),
        dynamic: DYNAMIC.get(),
        dynamic_completed: DYNAMIC_COMPLETED.get(),
    }
}

fn bump(counter: &'static std::thread::LocalKey<Cell<usize>>) {
    counter.with(|c| c.set(c.get() + 1));
}

/// One parser-inserted classic script's top-level run ended (`completed` =
/// no exception).
pub(crate) fn note_script_run(completed: bool, nomodule: bool) {
    bump(&RUN);
    if completed {
        bump(&COMPLETED);
    }
    if nomodule {
        bump(&NOMODULE_RUN);
        if completed {
            bump(&NOMODULE_COMPLETED);
        }
    }
}

/// The document holds one more module script (3d counts completions
/// beside it — [`note_module_completed`]).
pub(crate) fn note_module_script() {
    bump(&MODULES);
}

/// A document module script evaluated to its end (compat round 5 3d).
pub(crate) fn note_module_completed() {
    bump(&MODULES_COMPLETED);
}

/// A page script connected one more JS-type script (compat round 5 P1;
/// it runs from 3b — [`note_dynamic_completed`]).
pub(crate) fn note_dynamic_script() {
    bump(&DYNAMIC);
}

/// A dynamically inserted classic script ran to its end without an
/// exception (compat round 5 3b).
pub(crate) fn note_dynamic_completed() {
    bump(&DYNAMIC_COMPLETED);
}
