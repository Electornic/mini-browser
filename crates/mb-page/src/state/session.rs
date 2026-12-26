// What the tabs of one browser share (docs/tabs.md "구조"). Each tab is a
// `BrowserState` that knows nothing of the others; the few things that have
// to be one for all of them live here.

use std::{cell::Cell, rc::Rc, sync::Arc};

use crate::js::{SharedCookieJar, wake::WakeSlot, windows::Windows};

/// A handle to it: a clone is the same session. A browser made on its own
/// has one of its own.
#[derive(Debug, Clone, Default)]
pub struct Session(Rc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    next_document: Cell<u64>,
    /// `document.cookie` of every page (compat round 4 D8 b): never mixed
    /// with HTTP cookies.
    cookies: SharedCookieJar,
    /// The window's "draw a frame" hook, for every page and frame.
    wake: WakeSlot,
    /// The tabs, as scripts can reach them.
    windows: Windows,
}

impl Session {
    /// A document's number (`BrowserState::document_generation`): counted
    /// over all tabs and their frames, so a number is one document's
    /// whichever tab asks.
    pub(super) fn number_document(&self) -> u64 {
        let number = self.0.next_document.get();
        self.0.next_document.set(number + 1);
        number
    }

    pub(super) fn cookies(&self) -> SharedCookieJar {
        self.0.cookies.clone()
    }

    pub(super) fn wake(&self) -> &WakeSlot {
        &self.0.wake
    }

    pub(super) fn windows(&self) -> &Windows {
        &self.0.windows
    }

    /// Install the cross-thread hook that workers call when something a
    /// page asked for is in (a navigation, a frame's document, a picture, a
    /// `fetch`). The shell binds it to its winit `EventLoopProxy` on the
    /// first frame; what was asked for before that rings it too. Without
    /// one (tests, any embedder that drives `display_list` synchronously)
    /// the next frame finds the answer whenever it happens to run.
    pub fn set_wake(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.0.wake.set(hook);
    }
}
