// What pages make the engine print on stderr: `console.*`, dialogs, script
// errors, addresses that didn't load. An agent started over stdio reads that
// stderr, and a person's tab is none of its business (docs/tabs.md "누구의
// 탭인가"). So while such a page runs, nothing of it is printed — nor what a
// panic says, which can quote the page.

use std::cell::Cell;
use std::fmt::Arguments;

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// `eprintln!` for what a page wrote or asked for.
macro_rules! page_log {
    ($($part:tt)*) => {
        $crate::page_log::print(format_args!($($part)*))
    };
}

pub(crate) fn print(line: Arguments<'_>) {
    if !QUIET.get() {
        eprintln!("{line}");
    }
}

/// While it lives, what runs is a page nobody hears of.
pub(crate) struct Quiet {
    before: bool,
}

impl Quiet {
    /// If `quiet`; else what was so stays so.
    pub(crate) fn when(quiet: bool) -> Self {
        let before = QUIET.get();
        QUIET.set(before || quiet);
        crate::profile::hide_details(before || quiet);
        Self { before }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        QUIET.set(self.before);
        crate::profile::hide_details(self.before);
    }
}

/// Keep what panics say of a quiet page out of stderr, too. For a program
/// whose stderr an agent may read, once, on the thread its pages run on.
pub fn hush_panics() {
    let print = std::panic::take_hook();
    let pages = std::thread::current().id();
    std::panic::set_hook(Box::new(move |panic| {
        if std::thread::current().id() != pages {
            // (A worker: whose page it works for, nobody can tell.)
            let place = panic.location().map(ToString::to_string);
            eprintln!("a worker panicked at {}", place.unwrap_or_default());
        } else if !QUIET.get() {
            print(panic);
        }
    }));
}
