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

use std::cell::Cell;

thread_local! {
    static RUN: Cell<usize> = const { Cell::new(0) };
    static COMPLETED: Cell<usize> = const { Cell::new(0) };
    static NOMODULE_RUN: Cell<usize> = const { Cell::new(0) };
    static NOMODULE_COMPLETED: Cell<usize> = const { Cell::new(0) };
    static MODULES: Cell<usize> = const { Cell::new(0) };
    static MODULES_COMPLETED: Cell<usize> = const { Cell::new(0) };
    static DYNAMIC: Cell<usize> = const { Cell::new(0) };
    static DYNAMIC_COMPLETED: Cell<usize> = const { Cell::new(0) };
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
