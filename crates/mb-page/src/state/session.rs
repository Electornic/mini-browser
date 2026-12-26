// What the tabs of one browser share (docs/tabs.md "구조"). Each tab is a
// `BrowserState` that knows nothing of the others; the few things that have
// to be one for all of them live here.

use std::{cell::Cell, rc::Rc, sync::Arc};

use super::TabOwner;
use crate::js::{SharedCookieJar, wake::WakeSlot, windows::Windows};
use crate::page_log::Quiet;

/// A handle to it: a clone is the same session. A browser made on its own
/// has one of its own.
#[derive(Debug, Clone, Default)]
pub struct Session(Rc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    next_document: Cell<u64>,
    /// `document.cookie` of every page (compat round 4 D8 b): never mixed
    /// with HTTP cookies. The person's tabs and the agent's have one each:
    /// what is signed in to in one is not in the other.
    cookies: SharedCookieJar,
    agent_cookies: SharedCookieJar,
    /// The window's "draw a frame" hook, for every page and frame.
    wake: WakeSlot,
    /// The tabs, as scripts can reach them.
    windows: Windows,
    /// An agent's page is in a window with room for tabs: what the person
    /// opens from it in a new tab is a tab of theirs.
    person_tabs: Cell<bool>,
    /// An agent may read this program's stderr: nothing of the person's tabs
    /// goes there.
    private: Cell<bool>,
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

    pub(super) fn cookies(&self, owner: TabOwner) -> SharedCookieJar {
        match owner {
            TabOwner::Person => self.0.cookies.clone(),
            TabOwner::Agent => self.0.agent_cookies.clone(),
        }
    }

    pub(super) fn person_tabs(&self) -> bool {
        self.0.person_tabs.get()
    }

    /// Whether a link the person opens in a new tab from the agent's page
    /// gets one. (Not while they do a step for the agent there: what comes of
    /// it is for the agent.)
    pub fn set_person_tabs(&self, on: bool) {
        self.0.person_tabs.set(on);
    }

    /// Keep what the person's tabs write out of stderr.
    pub fn keep_private(&self) {
        self.0.private.set(true);
    }

    /// While the answer lives, a page of `owner` runs.
    pub(super) fn quiet_for(&self, owner: TabOwner) -> Quiet {
        Quiet::when(self.0.private.get() && owner == TabOwner::Person)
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
