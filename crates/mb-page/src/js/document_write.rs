// `document.write` / `writeln` / `open` / `close` (10th survey A6 —
// docs/compat-survey10.md "document.write 고침").
//
// The engine parses the whole document before any script runs
// (`state/scripts.rs`), so there is no parser to write into. What pages
// rely on is narrower: a parser-run classic script writes markup — most
// often another `<script src>` (ad tags, map SDK loaders) — and expects it
// right after itself, run before the next script of the document. So:
//   * while a parser-blocking classic script runs at top level (the host
//     opens the buffer for its element, `JsRuntime::open_document_write`),
//     its writes are kept, joined;
//   * when it ends, the host parses the text as a fragment and puts the
//     nodes right after the script (`BrowserState::insert_written`); their
//     scripts run next, in order, before the rest of the document's (a
//     written external one is fetched there and then, as Chrome's parser
//     waits for it); they may write in turn;
//   * any other write — from a listener, a timer, an async / deferred /
//     inserted script, or after parsing — is ignored with one console
//     warning. Chrome ignores writes from async scripts the same way, and
//     after load it would replace the whole document (`document.open`);
//     keeping the page is the safer half of that.
// `document.open()` returns the document and changes nothing;
// `document.close()` does nothing.

use super::util::Text;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::console::{self, ConsoleBuffer};

const DOCUMENT_WRITE_BOOT: &str = include_str!("boot/document_write_boot.js");

/// What one script may write, in bytes (D11-style cap — a script that
/// writes forever stops here; one console line).
pub(crate) const MAX_WRITTEN_BYTES: usize = 4 << 20;

/// The written text of the parser-run script running now.
#[derive(Default)]
pub(super) struct DocumentWrite {
    /// The script element whose writes land (`None` = writes are ignored).
    open_for: Option<u32>,
    buffer: String,
    ignored_reported: bool,
    cap_reported: bool,
}

pub(super) type SharedDocumentWrite = Rc<RefCell<DocumentWrite>>;

impl DocumentWrite {
    pub(super) fn open(&mut self, script: u32) {
        self.open_for = Some(script);
        self.buffer.clear();
    }

    pub(super) fn close(&mut self) -> Option<String> {
        self.open_for = None;
        let text = std::mem::take(&mut self.buffer);
        (!text.is_empty()).then_some(text)
    }

    /// Keep `text` if the running script is the one the buffer is open
    /// for; otherwise the console line (once per document) and `false`.
    fn write(&mut self, current: Option<u32>, text: &str, console: &ConsoleBuffer) -> bool {
        if self.open_for.is_none() || self.open_for != current {
            if !self.ignored_reported {
                self.ignored_reported = true;
                let line = "document.write() outside a script the parser runs was ignored (the engine does not reopen a parsed document)".to_string();
                page_log!("[console.warn] {line}");
                console::push(console, "warn", line);
            }
            return false;
        }
        if self.buffer.len() + text.len() > MAX_WRITTEN_BYTES {
            if !self.cap_reported {
                self.cap_reported = true;
                let line = format!(
                    "document.write(): more than {MAX_WRITTEN_BYTES} bytes from one script; the rest is dropped"
                );
                page_log!("[console.warn] {line}");
                console::push(console, "warn", line);
            }
            return false;
        }
        self.buffer.push_str(text);
        true
    }
}

pub(super) fn register_document_write(
    ctx: &Ctx<'_>,
    state: SharedDocumentWrite,
    current_script: Rc<Cell<Option<u32>>>,
    console: ConsoleBuffer,
) -> Result<()> {
    ctx.globals().set(
        "__mb_doc_write",
        Func::from(move |Text(text): Text| -> bool {
            state
                .borrow_mut()
                .write(current_script.get(), &text, &console)
        }),
    )?;
    ctx.eval::<(), _>(DOCUMENT_WRITE_BOOT)
}
