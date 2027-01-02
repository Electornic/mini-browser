// 10th survey diagnostics (docs/compat-survey10.md "진단"): two hooks for
// pages that fail without an error. Both run only in a survey — with
// `MB_NET_CACHE` set, like the record/replay cache — so normal browsing
// and every test without them are unaffected.
//
// - `MB_JS_PRELUDE=FILE`: the file's JS runs once per runtime after every
//   engine global is installed and before any page script
//   (scripts/survey-missing-names.js logs the global and `document` names
//   a page looks up and the engine lacks — a feature check that silently
//   picks another path).
// - `MB_JS_WATCHDOG_MS=N`: JS that runs N ms without a break (no gap of
//   `BREAK` between QuickJS interrupt checks) gets one stderr line naming
//   the script it is attributed to (URL without its query) — where a page
//   stuck in a loop is stuck. It only reports: the JS keeps running, so
//   what the page does and what the agent observes don't depend on the
//   wall clock (AGENTS.md determinism rule — the same exception as
//   `[mb-budget]`: stderr only, never an observation or a log). The line
//   also gives the interrupt check it fired at.
// - `MB_JS_STOP_AT_CHECK=N`: the Nth QuickJS interrupt check stops the JS
//   running then, once — an uncatchable `InternalError: interrupted`
//   whose "Uncaught" line (and stack, with `MB_JS_STACK`) says where a
//   loop the watchdog reported is. QuickJS checks after a fixed count of
//   calls and backward jumps, so the Nth check is the same point of the
//   same run every time: this changes the page, but deterministically —
//   no wall clock decides it. A survey asks for it explicitly, with the
//   number a watchdog line gave.

use super::util::Text;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{Ctx, prelude::Func};

use super::error_location::display_url;
use super::survey;

/// Host time between two interrupt checks that ends a "run": QuickJS
/// checks every few thousand operations, so a gap this long means control
/// was back in Rust (or one host call took that long).
const BREAK: Duration = Duration::from_millis(20);

/// The survey hooks the environment asks for.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SurveyHooks {
    pub prelude: Option<String>,
    pub watchdog: Option<Duration>,
    pub stop_at: Option<u64>,
}

impl SurveyHooks {
    /// Whether an interrupt handler is wanted.
    pub(crate) fn interrupts(&self) -> bool {
        self.watchdog.is_some() || self.stop_at.is_some()
    }
}

impl SurveyHooks {
    pub(crate) fn from_env() -> Self {
        if std::env::var_os("MB_NET_CACHE").is_none() {
            return Self::default();
        }
        let prelude = std::env::var_os("MB_JS_PRELUDE").and_then(|path| {
            std::fs::read_to_string(&path)
                .map_err(|err| eprintln!("[survey] MB_JS_PRELUDE {path:?}: {err}"))
                .ok()
        });
        let watchdog = std::env::var("MB_JS_WATCHDOG_MS")
            .ok()
            .and_then(|ms| ms.trim().parse::<u64>().ok())
            .filter(|ms| *ms > 0)
            .map(Duration::from_millis);
        let stop_at = std::env::var("MB_JS_STOP_AT_CHECK")
            .ok()
            .and_then(|n| n.trim().parse::<u64>().ok())
            .filter(|n| *n > 0);
        Self {
            prelude,
            watchdog,
            stop_at,
        }
    }
}

/// The name the prelude finds its stderr-only sink under, removed again
/// once the prelude has run (a page never sees it).
const PRELUDE_SINK: &str = "__mb_survey_stderr";

/// Runs the prelude in `ctx` (an error is reported, never fatal). While it
/// runs, `globalThis.__mb_survey_stderr(text)` hands a line to `sink`
/// (stderr in a survey) — not the console, whose 200-line buffer the
/// probe's `console.txt` and error counts read.
pub(crate) fn run_prelude(ctx: &Ctx<'_>, source: &str, sink: impl Fn(String) + 'static) {
    let globals = ctx.globals();
    if let Err(err) = globals.set(PRELUDE_SINK, Func::from(move |Text(text): Text| sink(text))) {
        eprintln!("[survey] prelude sink: {err}");
        return;
    }
    let options = {
        let mut options = rquickjs::context::EvalOptions::default();
        options.strict = false;
        options.filename = Some("mb-survey-prelude".into());
        options
    };
    if let Err(err) = ctx.eval_with_options::<(), _>(source, options) {
        let detail = ctx
            .catch()
            .as_exception()
            .and_then(|exc| exc.message())
            .unwrap_or_else(|| err.to_string());
        eprintln!("[survey] prelude failed: {detail}");
    }
    let _ = globals.remove(PRELUDE_SINK);
}

/// The script the running JS is attributed to, for a line (URL without
/// its query).
fn current_script_label() -> String {
    let script = survey::current_script();
    if script.is_empty() {
        "(none)".to_string()
    } else {
        display_url(&script)
    }
}

/// What an interrupt handler asks: the watchdog (`limit`) and/or the stop at
/// check `stop_at` (counted from 1, every check of the runtime); `report`
/// gets each line (stderr in a survey).
pub(crate) fn interrupt_hooks(
    limit: Option<Duration>,
    stop_at: Option<u64>,
    mut report: impl FnMut(String) + 'static,
) -> impl FnMut() -> bool + 'static {
    let run_start: Rc<Cell<Instant>> = Rc::new(Cell::new(Instant::now()));
    let last_check: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let reported = Rc::new(Cell::new(false));
    let checks = Rc::new(Cell::new(0u64));
    move || {
        let check = checks.get() + 1;
        checks.set(check);
        if let Some(limit) = limit {
            let now = Instant::now();
            let fresh = last_check
                .get()
                .is_none_or(|last| now.duration_since(last) > BREAK);
            last_check.set(Some(now));
            if fresh {
                run_start.set(now);
                reported.set(false);
            } else if !reported.get() && now.duration_since(run_start.get()) >= limit {
                reported.set(true);
                report(format!(
                    "[mb-watchdog] JS has run {} ms without a break (script: {}, check {check})",
                    limit.as_millis(),
                    current_script_label()
                ));
            }
        }
        // The watchdog never interrupts: the page runs exactly as without
        // it. Only the asked-for check stops — once.
        if stop_at == Some(check) {
            report(format!(
                "[mb-watchdog] stopping JS at check {check} (script: {})",
                current_script_label()
            ));
            return true;
        }
        false
    }
}

/// Those alone, for a test.
#[cfg(test)]
pub(crate) fn install_interrupt_hooks(
    runtime: &rquickjs::Runtime,
    limit: Option<Duration>,
    stop_at: Option<u64>,
    report: impl FnMut(String) + 'static,
) {
    let hooks = interrupt_hooks(limit, stop_at, report);
    runtime.set_interrupt_handler(Some(Box::new(hooks)));
}

thread_local! {
    /// Stops (`MB_JS_STOP_AT_CHECK`) that ended a host call whose errors
    /// nothing reports — kept for `JsRuntime::report_kept_stops`.
    static KEPT_STOPS: std::cell::RefCell<Vec<super::CaughtMessage>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// After a host call into page JS whose result the engine ignores (event
/// and task settlers, observers, hooks — their JS catches the page's
/// errors itself): when it ended in the stop's uncatchable error, keep
/// it (message and stack) so the next job drain reports where the JS
/// was; any other pending exception is left as it was (s10-4: twitch's
/// loop stopped inside one of these and said nothing).
pub(crate) fn keep_stop<T>(ctx: &Ctx<'_>, result: rquickjs::Result<T>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(rquickjs::Error::Exception) => {
            let pending = ctx.catch();
            // SAFETY: a borrowed value's raw handle, only inspected.
            if unsafe { rquickjs::qjs::JS_IsUncatchableError(pending.as_raw()) } {
                let caught = match pending.as_exception() {
                    Some(exc) => super::CaughtMessage {
                        message: exc
                            .message()
                            .filter(|m| !m.is_empty())
                            .unwrap_or_else(|| "interrupted".to_string()),
                        stack: exc.stack().filter(|s| !s.is_empty()),
                    },
                    None => super::CaughtMessage::plain("interrupted".to_string()),
                };
                KEPT_STOPS.with(|kept| kept.borrow_mut().push(caught));
            } else {
                let _ = ctx.throw(pending);
            }
            None
        }
        Err(_) => None,
    }
}

/// The stops [`keep_stop`] kept, oldest first.
pub(super) fn take_kept_stops() -> Vec<super::CaughtMessage> {
    KEPT_STOPS.with(|kept| std::mem::take(&mut *kept.borrow_mut()))
}
