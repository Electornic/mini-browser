// A window's tabs (docs/tabs.md): the pages that are open and which of them
// is in front — the one that is drawn and takes the input.
//
// The window hands every frame's input to `Tabs::route` first. It takes
// what is the tabs' own — a click in the tab strip, a tab shortcut — and
// leaves the rest for the page in front, which knows of no other: it only
// gets the labels it draws in the strip.
//
// A tab behind stands still: nothing of it runs until it is in front again
// (stage 3 gives it a tick a second).

use std::rc::Rc;

use super::{BrowserState, Session, lifecycle::document_title};
use crate::{
    input::{ImeEvent, TabKey, WindowInput},
    palette,
    tab_strip::{StripPart, TabLabel, TabStrip, part_at},
    view::DocumentView,
};

/// The most tabs a person can have open.
pub const MAX_TABS: usize = 20;
/// The longest title a label carries, in characters: more never fits.
const MAX_TITLE_CHARS: usize = 120;

/// Whose tab it is: decided when it opens, and never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabOwner {
    /// An agent works in it (a person may too). What a script does there
    /// may be the agent's doing, so the policy gate is asked.
    #[default]
    Agent,
    /// Only a person uses it. Its pages go where they go, as in any browser.
    Person,
}

type NewPage = Box<dyn Fn(&Session) -> BrowserState>;

pub struct Tabs {
    /// The session of every page in `tabs`.
    session: Session,
    /// In the tab strip's order; never empty.
    tabs: Vec<Tab>,
    front: usize,
    /// Makes the page of a new tab.
    new_page: NewPage,
    next_id: u32,
    /// The `×` or `+` the button went down on: it acts on the release, if
    /// that is there too.
    strip_press: Option<(StripPart, u32)>,
    /// The button that is down was pressed on the strip, or in a tab that
    /// is no longer in front: nothing to the page in front.
    held_elsewhere: bool,
    hovered: Option<StripPart>,
    closed: Vec<BrowserState>,
}

struct Tab {
    id: u32,
    /// The tab it was opened from: the one shown when it closes.
    opener: Option<u32>,
    page: BrowserState,
}

/// What `Tabs::route` did that the window has a part in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Routed {
    /// The last tab was closed: so is the window.
    pub close_window: bool,
    /// Another tab came to the front.
    pub switched: bool,
}

impl Tabs {
    /// A window that opens with `page`. `new_page` makes the page of each
    /// tab opened later, a tab of the session it is given.
    pub fn new(page: BrowserState, new_page: impl Fn(&Session) -> BrowserState + 'static) -> Self {
        Self {
            session: page.session().clone(),
            tabs: vec![Tab {
                id: 0,
                opener: None,
                page,
            }],
            front: 0,
            new_page: Box::new(new_page),
            next_id: 1,
            strip_press: None,
            held_elsewhere: false,
            hovered: None,
            closed: Vec::new(),
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The page in front.
    pub fn front(&self) -> &BrowserState {
        &self.tabs[self.front].page
    }

    /// The page in front, with the strip it draws as it is now.
    pub fn front_mut(&mut self) -> &mut BrowserState {
        let strip = TabStrip {
            tabs: self.tabs.iter().map(|tab| tab.page.tab_label()).collect(),
            front: self.front,
            hovered: self.hovered,
        };
        let page = &mut self.tabs[self.front].page;
        page.tab_strip = Some(strip);
        page
    }

    /// Which tab is in front, counted from the left.
    pub fn front_index(&self) -> usize {
        self.front
    }

    /// How many tabs are open.
    pub fn count(&self) -> usize {
        self.tabs.len()
    }

    /// Do what `input` asks of the tabs, in a window `window_width` wide,
    /// and take it out of `input`: what is left is for the page in front.
    pub fn route(&mut self, input: &mut WindowInput, window_width: usize) -> Routed {
        let mut routed = Routed::default();
        let shown = self.tabs[self.front].id;
        if input.left_mouse_pressed {
            self.held_elsewhere = false;
        }
        // The shortcut came first: a press in this input is the next tab's,
        // a button already down is the last one's.
        let dragging = input.left_mouse_held && !input.left_mouse_pressed;
        if let Some(key) = input.tab_key.take() {
            routed.close_window = self.press_key(key, input);
            self.held_elsewhere |= dragging && self.tabs[self.front].id != shown;
        }
        if !routed.close_window {
            routed.close_window = self.click(input, window_width);
        }
        self.hovered = self.part_under(input, window_width);
        let held = input.left_mouse_held;
        if self.held_elsewhere {
            input.left_mouse_pressed = false;
            input.left_mouse_held = false;
        }
        self.held_elsewhere &= held;
        routed.switched = self.tabs[self.front].id != shown;
        routed
    }

    /// The pages of the tabs closed since the last call. Freeing one takes a
    /// while: after the frame is shown.
    pub fn take_closed(&mut self) -> Vec<BrowserState> {
        std::mem::take(&mut self.closed)
    }

    fn part_under(&self, input: &WindowInput, window_width: usize) -> Option<StripPart> {
        let point = input.mouse_position?;
        part_at(window_width as f32, self.count(), self.front, point)
    }

    fn press_key(&mut self, key: TabKey, input: &mut WindowInput) -> bool {
        let count = self.count();
        let to = match key {
            TabKey::New => {
                self.open(input);
                return false;
            }
            TabKey::Close => return self.close(self.front, input),
            TabKey::Nth(place) => place.wrapping_sub(1),
            TabKey::Last => count - 1,
            TabKey::Next => (self.front + 1) % count,
            TabKey::Previous => (self.front + count - 1) % count,
        };
        if to < count {
            self.show(to, input);
        }
        false
    }

    /// The button on the strip: a tab comes to the front on the press, `×`
    /// and `+` act on the release. True: the last tab was closed.
    fn click(&mut self, input: &mut WindowInput, window_width: usize) -> bool {
        let part = self.part_under(input, window_width);
        if input.left_mouse_pressed {
            self.strip_press = None;
            match part {
                Some(StripPart::Tab(index)) if index != self.front => {
                    self.held_elsewhere = true;
                    self.show(index, input);
                }
                Some(StripPart::Close(index)) => {
                    self.held_elsewhere = true;
                    self.strip_press = part.zip(Some(self.tabs[index].id));
                }
                Some(StripPart::New) => {
                    self.held_elsewhere = true;
                    self.strip_press = Some((StripPart::New, 0));
                }
                // The front tab itself, or nothing: a press on the chrome,
                // which takes the focus off the address bar.
                _ => {}
            }
        }
        if input.left_mouse_held {
            return false;
        }
        match (self.strip_press.take(), part) {
            (Some((StripPart::New, _)), Some(StripPart::New)) => {
                self.open(input);
                false
            }
            // (By its id: a shortcut may have closed a tab since the press.)
            (Some((StripPart::Close(_), id)), Some(StripPart::Close(index)))
                if self.tabs[index].id == id =>
            {
                self.close(index, input)
            }
            _ => false,
        }
    }

    /// Open a tab at the right end and show it.
    fn open(&mut self, input: &mut WindowInput) {
        if self.count() >= MAX_TABS {
            let text = format!("{MAX_TABS} tabs are open");
            let front = &mut self.tabs[self.front].page;
            front.set_status(text, palette::Tone::Stop);
            return;
        }
        let page = (self.new_page)(&self.session);
        self.tabs.push(Tab {
            id: self.next_id,
            opener: Some(self.tabs[self.front].id),
            page,
        });
        self.next_id += 1;
        self.show(self.count() - 1, input);
    }

    /// Bring tab `index` to the front.
    fn show(&mut self, index: usize, input: &mut WindowInput) {
        if index == self.front {
            return;
        }
        self.leave_front(input);
        self.front = index;
    }

    /// Close tab `index`. The last one stays and the answer is true: it is
    /// the window that closes.
    fn close(&mut self, index: usize, input: &mut WindowInput) -> bool {
        if self.count() == 1 {
            return true;
        }
        if index == self.front {
            self.leave_front(input);
        }
        let front = self.tabs[self.front].id;
        let closed = self.tabs.remove(index);
        let place = |id: u32| self.tabs.iter().position(|tab| tab.id == id);
        self.front = place(front)
            // It was the front one: the tab it was opened from, else the one
            // to its right, else to its left.
            .or_else(|| closed.opener.and_then(place))
            .unwrap_or(index.min(self.tabs.len() - 1));
        self.closed.push(closed.page);
        false
    }

    /// The front page is about to go behind.
    fn leave_front(&mut self, input: &mut WindowInput) {
        let page = &mut self.tabs[self.front].page;
        if page.is_composing() {
            // The input method finishing what was composed in the page that
            // leaves, which keeps that text (`leave_front`): not typing for
            // the page that comes. (winit sends an empty preedit before
            // every commit.)
            let empty =
                |event: &&ImeEvent| matches!(event, ImeEvent::Preedit(t, _) if t.is_empty());
            let emptied = input.ime.iter().take_while(empty).count();
            if matches!(input.ime.get(emptied), Some(ImeEvent::Commit(_))) {
                input.ime.drain(..=emptied);
            }
        }
        page.leave_front();
    }
}

impl BrowserState {
    /// What the tab strip shows of this page: its document's title, else
    /// its host.
    pub(super) fn tab_label(&self) -> TabLabel {
        let title = document_title(&self.parsed_document.borrow());
        let title = title.split_whitespace().take(MAX_TITLE_CHARS);
        let title: String = title.collect::<Vec<_>>().join(" ");
        let mut title: String = title.chars().take(MAX_TITLE_CHARS).collect();
        if title.is_empty() {
            let host = self.current_url.as_ref().map(|url| url.host.as_str());
            let host = host.filter(|host| !host.is_empty());
            title = host.unwrap_or("New tab").to_string();
        }
        TabLabel {
            title,
            favicon: self.favicon.clone(),
        }
    }

    /// Take the view this page was last painted from: the largest part of a
    /// closed tab, and one that another thread can free.
    pub fn take_view(&mut self) -> Option<Rc<DocumentView>> {
        self.cached_view.take().map(|cached| cached.view)
    }
}
