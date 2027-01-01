//! What ends a page's JavaScript that doesn't end by itself.
//!
//! A page is one thread with the window: `for (;;) {}` in it was a window
//! that had to be killed, and an agent's call that never came back. So a run
//! (one script, one listener, one timer callback …) that takes longer than
//! [`FIRST`] is stopped, as a browser's "page unresponsive" does. The error
//! can't be caught, so nothing of it runs on; the page's other scripts do.
//! Then the page has less time for each ([`AFTER`]): a loop in a `mousemove`
//! listener would stop the window again at every move.
//!
//! This is the wall clock deciding what a page does, which AGENTS.md's
//! determinism rule is against. A page that gets here has no result to be
//! the same.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{console, error_location::display_url, survey};

/// How long a run may take. The slowest script we measured on a real page
/// took under a second.
const FIRST: Duration = Duration::from_secs(10);

/// The same once the page had one stopped.
const AFTER: Duration = Duration::from_secs(2);

/// Runs without a break between them may take this many times as long: what
/// queues the next one forever is no better.
const IN_A_ROW: u32 = 6;

/// No look at the clock for this long means that control was back in Rust.
const BREAK: Duration = Duration::from_millis(20);

/// What a document's scripts may have at once, their own memory only (what
/// the DOM and canvases hold is the engine's). Past it allocations fail with
/// an "out of memory" error the page can catch.
pub(super) const MAX_MEMORY: usize = 1 << 30;

thread_local! {
    static RUN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// A run begins, in none other ([`survey::enter_script`]).
pub(super) fn begin_run() {
    RUN.set(Some(Instant::now()));
}

/// The same for what no script's name goes with. Whether it does: then
/// [`end_run`] is the caller's.
pub(super) fn begin_run_if_none() -> bool {
    let none = RUN.get().is_none();
    if none {
        begin_run();
    }
    none
}

pub(super) fn end_run() {
    RUN.set(None);
}

/// One document's.
pub(super) struct ScriptLimit {
    allowed: Cell<Duration>,
    /// The last look at the clock, and the first with no break since.
    last: Cell<Instant>,
    since: Cell<Instant>,
    /// When the run began that was told of: what called it ends with it.
    told: Cell<Option<Instant>>,
    stopped: Cell<bool>,
    console: console::ConsoleBuffer,
}

pub(super) type SharedScriptLimit = Rc<ScriptLimit>;

impl ScriptLimit {
    pub(super) fn new(console: console::ConsoleBuffer) -> SharedScriptLimit {
        let now = Instant::now();
        Rc::new(Self {
            allowed: Cell::new(FIRST),
            last: Cell::new(now),
            since: Cell::new(now),
            told: Cell::new(None),
            stopped: Cell::new(false),
            console,
        })
    }

    #[cfg(test)]
    pub(super) fn allow(&self, time: Duration) {
        self.allowed.set(time);
    }

    /// Asked by QuickJS every few thousand calls and jumps: whether to stop.
    pub(super) fn is_over(&self) -> bool {
        let now = Instant::now();
        if now - self.last.replace(now) > BREAK {
            self.since.set(now);
        }
        // (A host call that nothing announced has only the second.)
        let (since, allowed) = (self.since.get(), self.allowed.get());
        let run = RUN.get().filter(|&run| now - run > allowed);
        let Some(since) = run.or((now - since > allowed * IN_A_ROW).then_some(since)) else {
            return false;
        };
        self.stopped.set(true);
        if self.told.replace(Some(since)) != Some(since) {
            let script = match survey::current_script() {
                script if script.is_empty() => "a script".to_string(),
                script => display_url(&script),
            };
            let time = (now - since).as_secs_f32();
            let text = format!("[mb] {script} ran for {time:.0} s without an end and was stopped");
            page_log!("{text}");
            console::push(&self.console, "error", text);
        }
        true
    }

    /// Something was stopped since the last call. Its `finally` blocks did
    /// not run, the boot scripts' own among them.
    pub(super) fn take_stopped(&self) -> bool {
        let stopped = self.stopped.take();
        if stopped {
            self.allowed.set(self.allowed.get().min(AFTER));
            // What puts things right, and the scripts after it, have time of
            // their own.
            self.since.set(Instant::now());
        }
        stopped
    }
}

/// How long one drain of the job queue waits for the network, where it waits
/// at all (`wait_for_downloads`): a page that asks again at each answer, or
/// keeps one open, left no call of an agent's an end. What is still out then
/// is taken by a later frame.
const MAX_WAIT: Duration = Duration::from_secs(5);

/// And for how many answers, one after the other.
const MAX_ROUNDS: u32 = 64;

/// And how long one may take altogether, running scripts too, before the
/// frame goes on. What is left runs in the next one.
pub(super) const MAX_DRAIN: Duration = FIRST;

/// What is left of both in this drain.
#[derive(Default)]
pub(super) struct Patience(RefCell<Option<(Instant, u32)>>);

impl Patience {
    pub(super) fn begin(&self) {
        *self.0.borrow_mut() = Some((Instant::now() + MAX_WAIT, MAX_ROUNDS));
    }

    /// Until when to wait now.
    pub(super) fn until(&self) -> Option<Instant> {
        let left = *self.0.borrow();
        let (until, rounds) = left.unwrap_or((Instant::now() + MAX_WAIT, 1));
        (rounds > 0 && Instant::now() < until).then_some(until)
    }

    pub(super) fn waited(&self) {
        if let Some((_, rounds)) = &mut *self.0.borrow_mut() {
            *rounds = rounds.saturating_sub(1);
        }
    }
}
