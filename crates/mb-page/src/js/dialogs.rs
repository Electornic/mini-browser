// `alert` / `confirm` / `prompt` / `window.open` shims (docs/concept.md
// "범위"). Real browsers block on these; an agent-driven page
// can't wait for a human to dismiss a modal, so each returns immediately
// with the safe answer and the call is recorded for the agent to see:
//
//   alert(msg)        → undefined
//   confirm(msg)      → false   (never silently agree to "Delete account?")
//   prompt(msg, def)  → null    (as if cancelled)
//   window.open(url)  → null    (one page only; no popups)

use super::util::Text;
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogRecord {
    /// "alert" | "confirm" | "prompt" | "open"
    pub kind: String,
    /// The message (or URL for `open`), as the page passed it.
    pub message: String,
}

pub(super) type DialogBuffer = Rc<RefCell<Vec<DialogRecord>>>;

const MAX_BUFFERED: usize = 50;

pub(super) fn register_dialogs(ctx: &Ctx<'_>, buffer: DialogBuffer) -> Result<()> {
    ctx.globals().set(
        "__mb_dialog_record",
        Func::from(move |Text(kind): Text, Text(message): Text| record(&buffer, kind, message)),
    )?;
    ctx.eval::<(), _>(DIALOGS_BOOT)
}

pub(super) fn record(buffer: &DialogBuffer, kind: String, message: String) {
    page_log!("[dialog.{kind}] {message}");
    let mut buf = buffer.borrow_mut();
    if buf.len() >= MAX_BUFFERED {
        buf.remove(0);
    }
    buf.push(DialogRecord { kind, message });
}

const DIALOGS_BOOT: &str = include_str!("boot/dialogs_boot.js");
