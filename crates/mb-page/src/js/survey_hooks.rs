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
//   `BREAK` between QuickJS interrupt checks) is interrupted once, with one
//   console error naming the script it is attributed to — a
//   page stuck in a loop otherwise holds the thread until the probe's
//   time limit. An interrupt is uncatchable; whatever was running stops.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{Ctx, Runtime};

use super::console::{self, ConsoleBuffer};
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

/// Runs the prelude in `ctx` (an error is reported, never fatal).
pub(crate) fn run_prelude(ctx: &Ctx<'_>, source: &str) {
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
}

/// Installs the watchdog on `runtime`.
pub(crate) fn install_watchdog(runtime: &Runtime, limit: Duration, console: &ConsoleBuffer) {
    let console = console.clone();
    let run_start: Rc<Cell<Instant>> = Rc::new(Cell::new(Instant::now()));
    let last_check: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let now = Instant::now();
        let fresh = last_check
            .get()
            .is_none_or(|last| now.duration_since(last) > BREAK);
        last_check.set(Some(now));
        if fresh {
            run_start.set(now);
            return false;
        }
        if now.duration_since(run_start.get()) < limit {
            return false;
        }
        // One interrupt ends the run (the error is uncatchable); the next
        // check belongs to whatever JS runs after it.
        last_check.set(None);
        let script = survey::current_script();
        let text = format!(
            "[mb-watchdog] JS ran {} ms without a break; interrupted (script: {})",
            limit.as_millis(),
            if script.is_empty() { "(none)" } else { &script }
        );
        eprintln!("{text}");
        console::push(&console, "error", text);
        true
    })));
}
