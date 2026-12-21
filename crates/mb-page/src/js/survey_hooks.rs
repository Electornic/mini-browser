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
//   `[mb-budget]`: stderr only, never an observation or a log).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{Ctx, Runtime, prelude::Func};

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
        Self { prelude, watchdog }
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
    if let Err(err) = globals.set(PRELUDE_SINK, Func::from(move |text: String| sink(text))) {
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

/// Installs the watchdog on `runtime`; `report` gets each line (stderr in
/// a survey).
pub(crate) fn install_watchdog(
    runtime: &Runtime,
    limit: Duration,
    mut report: impl FnMut(String) + 'static,
) {
    let run_start: Rc<Cell<Instant>> = Rc::new(Cell::new(Instant::now()));
    let last_check: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let reported = Rc::new(Cell::new(false));
    runtime.set_interrupt_handler(Some(Box::new(move || {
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
            let script = survey::current_script();
            report(format!(
                "[mb-watchdog] JS has run {} ms without a break (script: {})",
                limit.as_millis(),
                if script.is_empty() {
                    "(none)".to_string()
                } else {
                    display_url(&script)
                }
            ));
        }
        // Never interrupts: the page runs exactly as without the hook.
        false
    })));
}
