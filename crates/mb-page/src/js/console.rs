// Wires `console.log/warn/error` to stderr. rquickjs ships no console
// global; a three-method shim covers the debug-printf use case scripts
// rely on. Each call coerces every argument with the standard JS
// `String(v)` algorithm so `console.log("hi")` prints `hi` (not `"hi"`).
//
// Implementation note: the per-arg `String(v)` join happens in JS, not
// Rust. rquickjs closures with both `Ctx<'js>` and a lifetime-bearing
// arg can't satisfy the higher-rank `for<'js> Fn(...)` bound the
// `Func::from` signature requires (two independent lifetime placeholders
// don't unify), so we keep the Rust callback's signature down to a
// single `String` argument and do the variadic stringification in a
// JS bootstrap. Same observable behaviour as the boa version, less
// fighting with the borrow checker.

use super::util::Text;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

/// One `console.*` call, kept for the agent's observation (the line also
/// still goes to stderr — never stdout, which belongs to MCP).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleMessage {
    pub level: &'static str,
    pub text: String,
}

/// Oldest messages are dropped past this, so a chatty page can't grow the
/// buffer without bound between two agent observations.
const MAX_BUFFERED: usize = 200;

/// The same for the length of one: a page that logs all it has doesn't fill
/// the memory with it, or what the agent reads.
const MAX_TEXT: usize = 10_000;

/// `text`, cut to [`MAX_TEXT`] with a note of what is gone (for which there
/// is room, so that one cut already stays as it is).
fn cut(mut text: String) -> String {
    if text.len() > MAX_TEXT + 100 {
        let end = text.floor_char_boundary(MAX_TEXT);
        let gone = text.len() - end;
        text.truncate(end);
        text.push_str(&format!("… ({gone} more bytes)"));
    }
    text
}

pub(super) type ConsoleBuffer = Rc<RefCell<Vec<ConsoleMessage>>>;

/// Script label (`EvalOptions::filename`) → source text; see `JsRuntime::sources`.
pub(super) type ScriptSources = Rc<RefCell<HashMap<String, Rc<str>>>>;

pub(super) fn push(buffer: &ConsoleBuffer, level: &'static str, text: String) {
    let mut buf = buffer.borrow_mut();
    if buf.len() >= MAX_BUFFERED {
        buf.remove(0);
    }
    buf.push(ConsoleMessage {
        level,
        text: cut(text),
    });
}

fn sink(buffer: &ConsoleBuffer, level: &'static str) -> impl Fn(Text) + 'static {
    let buffer = buffer.clone();
    move |Text(s): Text| {
        let s = cut(s);
        page_log!("[console.{level}] {s}");
        push(&buffer, level, s);
    }
}

// `Uncaught in {where}: {message} (near "x") at {url}:{line}:{col}` for
// listener / timer / rAF errors — same locator as top-level script errors.
fn error_reporter(
    buffer: &ConsoleBuffer,
    sources: &ScriptSources,
) -> impl Fn(Text, Text, Text) + 'static {
    let buffer = buffer.clone();
    let sources = sources.clone();
    move |Text(place): Text, Text(message): Text, Text(stack): Text| {
        let line = {
            let sources = sources.borrow();
            let stack = Some(stack.as_str()).filter(|s| !s.is_empty());
            super::error_location::describe_error(&message, stack, |url| {
                sources.get(url).map(|s| &**s)
            })
        };
        let text = cut(format!("Uncaught in {place}: {line}"));
        page_log!("[console.error] {text}");
        // Round 6 P2: a failed inline dynamic script is reported by its JS
        // caller after its run ended; everything else while it runs (a
        // callback runs under the script that registered it).
        let script = (place == "script")
            .then(super::survey::take_failed_inline)
            .flatten()
            .unwrap_or_else(super::survey::current_script);
        super::survey::note_uncaught(&script, &text);
        push(&buffer, "error", text);
    }
}

/// Round 6 P2: `__mb_survey` — callbacks remember the script that
/// registered them (`src()`) and run under it (`enter` / `leave`).
fn register_survey(ctx: &Ctx<'_>) -> Result<()> {
    let globals = ctx.globals();
    globals.set("__mb_survey_src", Func::from(super::survey::current_script))?;
    globals.set(
        "__mb_survey_enter",
        Func::from(|Text(label): Text| super::survey::enter_script(&label)),
    )?;
    globals.set("__mb_survey_leave", Func::from(super::survey::leave_script))?;
    Ok(())
}

/// `console.time` / `timeLog` / `timeEnd` on the engine clock — run after
/// the timers have installed `__mb_clock_now` (whole milliseconds, so a
/// virtual-clock run prints the same line every time).
pub(super) fn register_console_timers(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(CONSOLE_TIMERS_BOOT)
}

const CONSOLE_TIMERS_BOOT: &str = include_str!("boot/console_timers_boot.js");

pub(super) fn register_console(
    ctx: &Ctx<'_>,
    buffer: ConsoleBuffer,
    sources: ScriptSources,
) -> Result<()> {
    let globals = ctx.globals();
    globals.set("__mb_console_log", Func::from(sink(&buffer, "log")))?;
    globals.set("__mb_console_warn", Func::from(sink(&buffer, "warn")))?;
    globals.set("__mb_console_error", Func::from(sink(&buffer, "error")))?;
    globals.set(
        "__mb_report_error_native",
        Func::from(error_reporter(&buffer, &sources)),
    )?;
    register_survey(ctx)?;
    ctx.eval::<(), _>(CONSOLE_BOOT)?;
    Ok(())
}

// Builds `console.{log,warn,error}` so each method captures its argument
// list, runs every arg through `String(v)`, and sinks the joined line
// to the matching Rust callback. The temporary `__mb_console_*` globals
// get deleted once the wrappers capture them — keeps `globalThis`
// observably clean for `Object.keys(globalThis)` style enumeration.
const CONSOLE_BOOT: &str = include_str!("boot/console_boot.js");
