// A window's tabs (docs/tabs.md): the pages that are open and which of them
// is in front — the one that is drawn and takes the input. One tab for now.

use super::{BrowserState, Session};

#[derive(Debug)]
pub struct Tabs {
    /// The session of every page in `pages`.
    session: Session,
    /// In the tab strip's order; never empty.
    pages: Vec<BrowserState>,
    front: usize,
}

impl Tabs {
    /// A window that opens with `page`.
    pub fn new(page: BrowserState) -> Self {
        Self {
            session: page.session().clone(),
            pages: vec![page],
            front: 0,
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The page in front.
    pub fn front(&self) -> &BrowserState {
        &self.pages[self.front]
    }

    pub fn front_mut(&mut self) -> &mut BrowserState {
        &mut self.pages[self.front]
    }
}
