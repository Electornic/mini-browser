// What a page asks of the tabs of its window (docs/tabs.md "새 탭 링크와
// window.open"): a link or form for a new tab or one with a name, and what
// scripts do with `window.open`. A page only notes it down here; the tabs do
// it once the page has run (`tabs.rs` `Tabs::serve`).
//
// What an agent's page asks for goes through the policy gate first, as seen
// from that page: held or refused, it makes no tab. What the person opens there
// is a tab of theirs, if the two pages are not to reach each other
// (`opens_for_person`).

use super::frames::{Destination, FrameNavigation};
use super::policy::{GatedKind, HopGuard, origin_of};
use super::{BrowserState, HistoryEntry, MovedBy, TabOwner};
use crate::dom::NodeId;
use crate::input::{ImeEvent, WindowInput};
use crate::js::windows::{Promised, Windows};
use crate::js::{self, WindowAction};
use crate::navigation::{NavigationRequest, error_words};
use crate::net::Url;
use crate::palette::Tone;

/// A navigation as a page asked for it.
#[derive(Debug)]
pub(super) struct Load {
    pub(super) kind: GatedKind,
    pub(super) url: Url,
    pub(super) request: NavigationRequest,
    pub(super) error_title: &'static str,
    /// The form it sends, and the document that is in.
    pub(super) form: Option<(u64, NodeId)>,
    /// The agent's doing, and the site it leaves: what redirects are judged
    /// by.
    pub(super) from_agent: Option<Option<Url>>,
    /// The person approved it.
    pub(super) approved: bool,
    /// The person gave the agent this address.
    pub(super) handed: bool,
}

impl Load {
    /// Of two that a page asks of one window, in the order it did: the later
    /// one, but a form is sent once the script is done and so after any
    /// address the script gives.
    fn that_counts(earlier: Option<Self>, later: Option<Self>) -> Option<Self> {
        let sends = |load: &Option<Self>| load.as_ref().is_some_and(|load| load.form.is_some());
        if sends(&earlier) && !sends(&later) {
            earlier
        } else {
            later
        }
    }
}

#[derive(Debug)]
pub(super) enum TabRequest {
    /// A new tab of `owner`'s. `front`: shown at once, if the page that asks
    /// is.
    Open {
        owner: TabOwner,
        window: Promised,
        load: Option<Load>,
        front: bool,
    },
    /// Another tab goes there; `None`: to nothing, an empty tab again.
    /// `by_hand`: the person had it do so, in an agent's page.
    Go {
        window: u32,
        load: Option<Load>,
        front: bool,
        by_hand: bool,
    },
    Focus {
        window: u32,
        by_hand: bool,
    },
    /// This page has something for that window, if it is empty.
    Take(u32),
}

impl TabRequest {
    pub(super) fn window(&self) -> Option<u32> {
        match self {
            Self::Open { window, .. } => Some(window.id()),
            Self::Go { window, .. } => Some(*window),
            Self::Focus { .. } | Self::Take(_) => None,
        }
    }

    /// The person said yes to it.
    pub(super) fn approve(&mut self) {
        if let Self::Open { load, .. } | Self::Go { load, .. } = self
            && let Some(load) = load
        {
            load.approved = true;
        }
    }

    fn load(&self) -> &Option<Load> {
        match self {
            Self::Open { load, .. } | Self::Go { load, .. } => load,
            Self::Focus { .. } | Self::Take(_) => &None,
        }
    }
}

/// What the gate said to a load for a tab.
#[derive(Clone, Copy, PartialEq)]
enum Gate {
    Open,
    /// Once the person says so.
    Held,
    Shut,
}

const OPEN_FAILED: &str = "window.open failed";

/// What an empty tab has for a document.
const BLANK_PAGE: &str = "<body></body>";

impl HistoryEntry {
    pub(super) fn is_blank(&self) -> bool {
        self.current_url.is_none() && self.document_html == BLANK_PAGE
    }
}

impl BrowserState {
    /// Whose tab it is. A person's is a window of its session, as scripts see
    /// it. (An agent's page is once it has tabs around it: [`Tabs`].)
    ///
    /// [`Tabs`]: super::Tabs
    pub(super) fn own_by(&mut self, owner: TabOwner) {
        self.owner = owner;
        if owner == TabOwner::Person {
            self.have_tabs();
        }
    }

    /// This page is a tab, one that no script opened.
    pub(super) fn have_tabs(&mut self) {
        let window = self.windows().add(None, "");
        self.join_tabs(window);
    }

    /// The windows this page can be one of.
    pub(super) fn windows(&self) -> &Windows {
        self.session.windows(self.owner)
    }

    /// This page is in tab `window` of its session.
    pub(super) fn join_tabs(&mut self, window: u32) {
        if self.window != window {
            self.windows().remove(self.window);
        }
        self.window = window;
        self.opens_tabs = true;
        self.js.set_window(window, self.windows().clone());
    }

    /// The document that was just put in has its tab, before its scripts run.
    pub(super) fn tell_window(&mut self) {
        if self.window == 0 {
            return;
        }
        let windows = self.windows().clone();
        if self.blank {
            windows.emptied(self.window);
        } else {
            let origin = self.current_url.as_ref().map(origin_of);
            let origin = origin.unwrap_or_default();
            self.window = windows.landed(self.window, origin, self.opener_policy);
        }
        self.js.set_window(self.window, windows);
    }

    /// Nothing is in this tab yet: it was opened for a page that is on its
    /// way, or that a script sends later. What loads first takes the place
    /// of this, with no way back to it.
    pub(super) fn start_blank(&mut self) {
        let entry = self.blank_entry();
        self.restore_entry(entry);
        self.failed_address = None;
        self.address_bar_focused = false;
    }

    fn blank_entry(&self) -> HistoryEntry {
        let mut entry = self.error_entry("", "", "");
        entry.document_html = BLANK_PAGE.into();
        entry.stylesheet = String::new();
        entry.address_input = String::new();
        entry.status_text = String::new();
        entry
    }

    /// This is to be a page of the agent's in a window of `size`, opened from
    /// another of its.
    pub(super) fn come_from(&mut self, from: &Self, size: (usize, usize)) {
        self.resize_page(size.0, size.1);
        self.set_waits(!from.progressive_load);
        // (Until the call that opened it takes it up.)
        self.can_ask = false;
        self.asks_only.clone_from(&from.asks_only);
        if let Some(site) = from.site_left() {
            self.continue_from(site);
        }
    }

    /// Another tab empties this one, for what it loads next.
    pub(super) fn go_blank(&mut self, by: MovedBy) {
        if !self.blank {
            self.moved_by = by;
            self.untold = true;
            self.came_by_hand = false;
            self.came_unsaid = false;
        }
        if self.pending_navigation.take().is_some() {
            self.set_status("", Tone::Muted);
            self.windows().set_awaits(self.window, false);
        }
        if self.blank {
            // (Not where it was on its way to.)
            self.address_input.clear();
        } else {
            // (To come back to.)
            let left = self.snapshot();
            super::history::remember(&mut self.back_stack, left);
            self.forward_stack.clear();
            self.start_blank();
        }
    }

    /// Keys pressed on the page let its scripts open a tab, as a click does.
    /// (Escape doesn't: it is how people get away from a page.)
    pub(super) fn note_keys(&mut self, input: &WindowInput) {
        // (The input method being switched off is no key: the window does it.)
        let composed = input.ime.iter().any(|event| match event {
            ImeEvent::Preedit(text, _) => !text.is_empty(),
            ImeEvent::Commit(_) => true,
            ImeEvent::Disabled => false,
        });
        let keys = composed
            || !input.typed.is_empty()
            || input.enter_pressed
            || input.backspace_pressed
            || input.tab_pressed
            || input.move_up
            || input.move_down
            || input.page_up_pressed
            || input.page_down_pressed;
        let keys = keys && !self.address_bar_focused && !input.focus_address_bar;
        if keys {
            self.js.note_press();
        }
        let on_page = |(_, y): &(f32, f32)| *y >= crate::chrome::CHROME_HEIGHT;
        let pressed = (input.left_mouse_pressed || input.middle_clicked)
            && input.mouse_position.as_ref().is_some_and(on_page);
        let escapes = input.escape_pressed && !self.address_bar_focused;
        self.touched |= (keys || escapes || pressed) && self.is_by_hand();
    }

    /// In an agent's page beside the person's tabs: the person is at it, or a
    /// script that answers what they do.
    fn acts_for_person(&self) -> bool {
        self.owner == TabOwner::Agent && self.session.person_tabs() && !self.input_from_agent
    }

    /// The same, and it is their own click.
    pub(super) fn opens_for_person(&self) -> bool {
        self.acts_for_person() && self.opening.trusted
    }

    /// `load` for the tab called `name`, or a new one (`self.opening` says
    /// how it may).
    pub(super) fn send_to_tab(&mut self, name: &str, load: Load) {
        let opening = self.opening.clone();
        // As in browsers: `_blank` ties nothing unless it says so.
        let tied = !opening.behind
            && match opening.opener {
                Some(tied) => tied,
                None => !name.is_empty(),
            };
        let owner = match opening.window.is_none() && !tied && self.opens_for_person() {
            true => TabOwner::Person,
            false => self.owner,
        };
        let windows = self.session.windows(owner).clone();
        let found = match opening.window {
            Some(_) => None,
            None if opening.behind || owner != self.owner => None,
            None => windows.find(self.window, name),
        };
        // (The tab the form's last submission was to open does for this one.)
        let mut reuses = false;
        if opening.window.is_none() && found.is_none() {
            // (As in browsers: what was for a frame that a script then took
            // out goes nowhere.)
            if opening.elsewhere {
                return;
            }
            if !opening.allowed {
                // (What was typed into a form is nobody's to read.)
                let mut told = load.url.clone();
                if load.form.is_some() {
                    let end = told.path.find(['?', '#']).unwrap_or(told.path.len());
                    told.path.truncate(end);
                }
                self.js.record_dialog("open", &told.to_string());
                self.tell_refused();
                return;
            }
            reuses = name.is_empty() && self.has_unnamed_submission(owner);
            if !reuses && windows.is_full() {
                self.tell_full(owner);
                return;
            }
        }
        let goal = opening.window.as_ref().map(Promised::id).or(found);
        let gate = self.gate_for_tab(&load, goal);
        if gate == Gate::Shut {
            if let Some(window) = found {
                self.leave_blank(window);
            }
            return;
        }
        let unnamed = self.take_back_submission();
        if let Some(window) = opening.window {
            let request = TabRequest::Open {
                owner,
                window,
                load: Some(load),
                front: opening.live,
            };
            self.ask_once_let(gate, request);
            return;
        }
        if let Some(window) = found {
            let request = TabRequest::Go {
                window,
                load: Some(load),
                front: opening.live,
                by_hand: self.is_by_hand(),
            };
            self.ask_once_let(gate, request);
            return;
        }
        if let Some((window, front)) = unnamed
            && reuses
        {
            let request = TabRequest::Open {
                owner,
                window,
                load: Some(load),
                front: front && !opening.behind,
            };
            self.ask_once_let(gate, request);
            return;
        }
        self.js.use_press();
        let (opener, name) = if tied {
            (Some(self.window), name)
        } else {
            (None, "")
        };
        let request = TabRequest::Open {
            owner,
            window: match opening.behind {
                true => Promised::new(&windows, opener, name),
                false => Promised::by_page(&windows, opener, name),
            },
            load: Some(load),
            front: opening.live && !opening.behind,
        };
        self.ask_once_let(gate, request);
    }

    fn handed(&self, url: Url) -> Load {
        Load {
            kind: GatedKind::Navigate,
            request: NavigationRequest::get(url.to_string()),
            url,
            error_title: "navigation failed",
            form: None,
            from_agent: Some(self.site_left()),
            approved: false,
            handed: true,
        }
    }

    /// The person gives the agent `url`, in this tab of its, which is empty.
    pub(super) fn go_to_handed(&mut self, url: Url, size: (usize, usize)) {
        self.go_for_another(self.handed(url), size);
    }

    /// The same in a tab more, from this one.
    pub(super) fn open_handed_tab(&mut self, url: Url) {
        let load = self.handed(url);
        let request = TabRequest::Open {
            owner: self.owner,
            window: Promised::new(self.windows(), None, ""),
            load: Some(load),
            front: false,
        };
        self.expect(&request, true);
        self.tab_requests.push(request);
    }

    /// The agent opens `url` in a tab more, from this one. False: it has as
    /// many as it can.
    pub fn open_agent_tab(&mut self, url: Url) -> bool {
        let windows = self.windows().clone();
        if windows.is_full() {
            return false;
        }
        let previous = std::mem::replace(&mut self.input_from_agent, true);
        let load = Load {
            kind: GatedKind::Navigate,
            request: NavigationRequest::get(url.to_string()),
            url,
            error_title: "navigation failed",
            form: None,
            from_agent: None,
            approved: false,
            handed: false,
        };
        let gate = self.gate_for_tab(&load, None);
        if gate != Gate::Shut {
            let request = TabRequest::Open {
                owner: self.owner,
                window: Promised::new(&windows, None, ""),
                load: Some(load),
                front: true,
            };
            self.ask_once_let(gate, request);
        }
        self.input_from_agent = previous;
        true
    }

    /// Replay: an empty tab of the agent's. (Not yet one a page opened.)
    pub fn open_empty_agent_tab(&mut self) {
        let request = TabRequest::Open {
            owner: self.owner,
            window: Promised::new(self.windows(), None, ""),
            load: None,
            front: false,
        };
        self.ask_for_tab(request);
    }

    /// Where this page is, or was to be when it failed, or is on its way to.
    pub fn address(&self) -> Option<String> {
        let going = self.pending_navigation.as_ref();
        let going = going.map(|pending| pending.request.url.clone());
        let here = self.current_url.as_ref().map(|url| url.to_string());
        going.or(here).or_else(|| self.failed_address.clone())
    }

    /// What the error page here says, its title and message, unless another
    /// page is on its way.
    pub fn failure(&self) -> Option<(String, String)> {
        let here = self.current_url.is_none() && self.pending_navigation.is_none();
        here.then(|| error_words(&self.document_html))?
    }

    /// Replay: have the error page that said that of `address`.
    pub fn show_failure(&mut self, address: &str, (title, message): &(String, String)) {
        self.address_input = address.into();
        self.show_error_page(title, message);
    }

    /// Nothing has loaded in this tab, or failed to, or is about to.
    pub fn is_empty_tab(&self) -> bool {
        self.address().is_none()
    }

    /// Note `request`, now or once the person lets what it sends go.
    fn ask_once_let(&mut self, gate: Gate, mut request: TabRequest) {
        if let TabRequest::Open { load, .. } | TabRequest::Go { load, .. } = &mut request
            && let Some(load) = load
        {
            let agents = self.input_from_agent || gate == Gate::Held;
            load.from_agent = agents.then(|| self.site_left());
        }
        // (A question about the same window that this one took the place of.)
        if let Some(earlier) = self.replaced.take() {
            request = self.instead_of(earlier, request);
        }
        if gate == Gate::Held {
            self.hold_tab(request);
            return;
        }
        // One address for a window: not the one the person is to be asked
        // about any more, but for a form.
        if let TabRequest::Go { window, load, .. } = &request
            && self.holds_for(*window)
        {
            let sends = |load: &Option<Load>| load.as_ref().is_some_and(|l| l.form.is_some());
            let held = self.held_navigation.as_ref();
            let held = held.and_then(|held| held.tab.as_ref()?.load().as_ref());
            // (Not to what the person asks for while its card is up.)
            if held.is_some_and(|held| held.form.is_some())
                && !sends(load)
                && (self.can_ask || self.input_from_agent)
            {
                return;
            }
            // (An answer to a card that is up has its question still.)
            if !self.can_ask
                && let Some(held) = &mut self.held_navigation
                && let Some(earlier) = held.tab.take()
            {
                let sent = |load: &Load| load.request == held.request;
                held.overtaken = Some(load.as_ref().is_some_and(sent));
                request = self.instead_of(earlier, request);
            } else if let Some(held) = self.held_navigation.take()
                && let Some(earlier) = held.tab
            {
                self.drop_unasked(&held.action, false);
                request = self.instead_of(earlier, request);
            }
        }
        self.ask_for_tab(request);
    }

    /// What `request` is to load is on its way to its window, or no more. (Also
    /// one to nothing says that the page has something for it again.)
    pub(super) fn expect(&self, request: &TabRequest, comes: bool) {
        if let TabRequest::Go { window, .. } = request
            && comes
        {
            self.windows().come_back(*window, self.window);
        }
        if let Some(window) = request.window().filter(|_| request.load().is_some()) {
            self.windows().set_awaits(window, comes);
        }
    }

    /// `later` takes the place of `earlier`: also in the window that one was
    /// to open.
    fn instead_of(&self, earlier: TabRequest, later: TabRequest) -> TabRequest {
        match (earlier, later) {
            (
                TabRequest::Open {
                    owner,
                    window,
                    front: shown,
                    ..
                },
                TabRequest::Go {
                    window: to,
                    load,
                    front,
                    ..
                },
            ) if window.id() == to => TabRequest::Open {
                owner,
                window,
                load,
                front: front || shown,
            },
            (earlier, later) => {
                if earlier.window() != later.window() {
                    self.drop_tab(Some(earlier));
                }
                later
            }
        }
    }

    /// Note `request` for the tabs. What a window is to load is asked for once
    /// the page has run, so of several addresses for one window only one is
    /// ([`Load::that_counts`]) — also when the window itself is asked for after
    /// it.
    fn ask_for_tab(&mut self, mut request: TabRequest) {
        if !matches!(&request, TabRequest::Open { owner, .. } if *owner != self.owner) {
            self.note_hand();
        }
        self.expect(&request, true);
        let asked = &mut self.tab_requests;
        match &mut request {
            TabRequest::Open {
                window,
                load,
                front,
                ..
            } => {
                let id = window.id();
                let earlier = asked
                    .iter()
                    .position(|one| matches!(one, TabRequest::Go { window, .. } if *window == id));
                if let Some(at) = earlier
                    && let TabRequest::Go {
                        load: sent,
                        front: shown,
                        ..
                    } = asked.remove(at)
                {
                    *front |= shown;
                    *load = match load.take() {
                        None => sent,
                        load => Load::that_counts(sent, load),
                    };
                }
            }
            TabRequest::Go {
                window: to,
                load,
                front,
                by_hand,
            } => {
                let same = asked.iter_mut().find_map(|one| match one {
                    TabRequest::Open {
                        window,
                        load,
                        front,
                        ..
                    } if window.id() == *to => Some((load, front)),
                    TabRequest::Go {
                        window,
                        load,
                        front,
                        by_hand: hand,
                    } if window == to => {
                        *hand = *by_hand;
                        Some((load, front))
                    }
                    _ => None,
                });
                if let Some((sent, shown)) = same {
                    *sent = Load::that_counts(sent.take(), load.take());
                    *shown |= *front;
                    let (window, comes) = (*to, sent.is_some());
                    self.windows().set_awaits(window, comes);
                    return;
                }
            }
            TabRequest::Focus { .. } | TabRequest::Take(_) => {}
        }
        asked.push(request);
    }

    /// As in browsers a form is on its way to one place: sent again before
    /// it went, as when a button's handler calls `submit()` and the button
    /// does too, only the last counts. This forgets the last one. A tab it was
    /// to open that nothing else can find is the answer, and whether that was
    /// to be in front.
    pub(super) fn take_back_submission(&mut self) -> Option<(Promised, bool)> {
        let form = self.opening.form.filter(|_| self.opens_tabs)?;
        let is_its = |one: &mut FrameNavigation| one.opening.form == Some(form);
        self.waiting_form.take_if(is_its);
        self.frame_navigations.retain_mut(|one| !is_its(one));
        let at = self.submission_for_a_tab()?;
        if let TabRequest::Open { window, load, .. } = &mut self.tab_requests[at]
            && self.session.windows(self.owner).is_named(window.id())
        {
            *load = None;
            let window = window.id();
            self.windows().set_awaits(window, false);
            return None;
        }
        let taken = self.tab_requests.remove(at);
        self.expect(&taken, false);
        match taken {
            TabRequest::Open { window, front, .. } => Some((window, front)),
            _ => None,
        }
    }

    /// The request that sends the form that is being sent, if a tab was to
    /// have it before.
    fn submission_for_a_tab(&self) -> Option<usize> {
        let form = self.opening.form?;
        self.tab_requests.iter().position(|one| match one {
            TabRequest::Open { load, .. } | TabRequest::Go { load, .. } => {
                load.as_ref().is_some_and(|load| load.form == Some(form))
            }
            TabRequest::Focus { .. } | TabRequest::Take(_) => false,
        })
    }

    /// That was to open a tab of `whose` nothing else can find.
    fn has_unnamed_submission(&self, whose: TabOwner) -> bool {
        self.submission_for_a_tab().is_some_and(|at| {
            matches!(&self.tab_requests[at], TabRequest::Open { owner, window, .. }
                if *owner == whose && !self.windows().is_named(window.id()))
        })
    }

    /// What the handlers of the event that just ran asked of the windows: that
    /// comes before what the event itself goes on to do. (Timers and promises
    /// ran, too: those are not the person's.) `person`: whether the rest they
    /// asked for can be.
    pub(super) fn act_on_windows(&mut self, person: bool) {
        let queued = std::mem::take(&mut self.opening);
        let next = self.order.saturating_sub(1);
        for mut item in self.js.take_queued_actions() {
            match item.action {
                // (These two go to the page or a frame of it, in the order
                // the queue gives them.)
                js::ActivationAction::Window(
                    action @ (WindowAction::Open { .. }
                    | WindowAction::OpenApart { .. }
                    | WindowAction::Go {
                        window: Some(_), ..
                    }
                    | WindowAction::Focus(_)
                    | WindowAction::Take(_)
                    | WindowAction::Full
                    | WindowAction::Refused),
                ) => {
                    self.opening = item.opening;
                    let previous = self.input_from_agent;
                    self.input_from_agent = !item.from_person && self.owner == TabOwner::Agent;
                    self.act_on_window(action);
                    self.input_from_agent = previous;
                }
                _ => {
                    item.from_person &= person;
                    self.queued.push((Some(next), item));
                }
            }
        }
        self.opening = queued;
    }

    /// Do what a script asked of a window.
    pub(super) fn act_on_window(&mut self, action: WindowAction) {
        let front = self.opening.live;
        match action {
            WindowAction::Open { window, url } => {
                self.open_window(self.owner, window, &url);
            }
            WindowAction::OpenApart { url, found } => {
                let owner = match self.acts_for_person() {
                    true => TabOwner::Person,
                    false => self.owner,
                };
                if let Some(window) = found.filter(|_| owner == self.owner) {
                    let window = Some(window);
                    self.act_on_window(WindowAction::Go { window, url });
                    return;
                }
                let windows = self.session.windows(owner).clone();
                if windows.is_full() {
                    self.tell_full(owner);
                    return;
                }
                self.open_window(owner, Promised::by_page(&windows, None, ""), &url);
            }
            WindowAction::Go { window: None, url } if is_about_blank(&url) => {
                self.ask_for_tab(TabRequest::Go {
                    window: self.window,
                    load: None,
                    front: false,
                    by_hand: self.is_by_hand(),
                });
            }
            WindowAction::Go {
                window: Some(window),
                url,
            } => {
                let blank = is_about_blank(&url);
                let load = (!blank).then(|| self.load_for(&url, OPEN_FAILED, window));
                if load.as_ref().is_none_or(Option::is_some) {
                    let (load, gate) = load.flatten().unzip();
                    let request = TabRequest::Go {
                        window,
                        load,
                        front,
                        by_hand: self.is_by_hand(),
                    };
                    self.ask_once_let(gate.unwrap_or(Gate::Open), request);
                } else {
                    self.leave_blank(window);
                }
            }
            WindowAction::Go { window: None, url } => self.navigate_in(&url, ""),
            // (A frame that shows nothing or is gone loads nothing, and the
            // page doesn't go there for it: `open` never took a page away.)
            WindowAction::GoInFrame { name, url } => {
                if matches!(self.destination(&name), Destination::Path(_)) {
                    self.navigate_in(&url, &name);
                }
            }
            WindowAction::Focus(window) if front => {
                let by_hand = self.is_by_hand();
                let request = TabRequest::Focus { window, by_hand };
                self.tab_requests.push(request);
            }
            WindowAction::Focus(_) => {}
            WindowAction::Take(window) => {
                self.windows().come_back(window, self.window);
                self.tab_requests.push(TabRequest::Take(window));
                self.act_on_window(WindowAction::Focus(window));
            }
            WindowAction::Full => self.tell_full(self.owner),
            WindowAction::Refused => self.tell_refused(),
        }
    }

    fn open_window(&mut self, owner: TabOwner, window: Promised, url: &str) {
        let (load, gate) = if is_blank(url) {
            (None, Gate::Open)
        } else {
            // (One that doesn't open: the page's stand-in is closed.)
            let Some((load, gate)) = self.load_for(url, OPEN_FAILED, window.id()) else {
                return;
            };
            (Some(load), gate)
        };
        let request = TabRequest::Open {
            owner,
            window,
            load,
            front: self.opening.live,
        };
        self.ask_once_let(gate, request);
    }

    /// What window `goal` is to load.
    fn load_for(
        &mut self,
        href: &str,
        error_title: &'static str,
        goal: u32,
    ) -> Option<(Load, Gate)> {
        let url = self.resolve_or_report(href, error_title)?;
        let load = Load {
            kind: GatedKind::Navigate,
            request: NavigationRequest::get(url.to_string()),
            url,
            error_title,
            form: None,
            from_agent: None,
            approved: false,
            handed: false,
        };
        let gate = self.gate_for_tab(&load, Some(goal));
        (gate != Gate::Shut).then_some((load, gate))
    }

    /// The policy gate, asked as the page that opens or sends the tab. (A
    /// person's page passes it.) `goal`: its window, if there is one.
    fn gate_for_tab(&mut self, load: &Load, goal: Option<u32>) -> Gate {
        self.for_a_frame = Some(self.new_tab_address());
        self.for_window = goal;
        let open = self.gate(load.kind, &load.url, &load.request, load.error_title, None);
        self.for_a_frame = None;
        self.for_window = None;
        if open {
            Gate::Open
        } else if self.waits_for_tab() {
            Gate::Held
        } else {
            Gate::Shut
        }
    }

    /// The person still has to say whether something goes to window `id`.
    pub(super) fn holds_for(&self, id: u32) -> bool {
        let held = self.held_navigation.as_ref();
        let held = held.and_then(|held| held.tab.as_ref());
        held.is_some_and(|tab| tab.window() == Some(id))
    }

    /// The window `request` is for can still be gone to.
    pub(super) fn has_window(&self, request: &TabRequest) -> bool {
        let owner = match request {
            TabRequest::Open { owner, .. } => *owner,
            _ => self.owner,
        };
        let windows = self.session.windows(owner);
        request.window().is_some_and(|id| windows.is_open(id))
    }

    /// Nothing comes for window `id` that was opened empty: it goes.
    pub(super) fn leave_blank(&self, id: u32) {
        if self.owner == TabOwner::Agent {
            self.windows().leave(id, self.window);
        }
    }

    pub(super) fn tell_full(&mut self, owner: TabOwner) {
        let room = self.session.windows(owner).room();
        self.set_status(format!("{room} tabs are open"), Tone::Stop);
        // (How many the person has is not for the agent to know.)
        if owner == TabOwner::Agent {
            let what = format!("no new tab: {room} are open already");
            self.js.record_dialog("open", &what);
        }
    }

    fn tell_refused(&mut self) {
        if self.pending_navigation.is_none() {
            self.set_status("a pop-up was blocked", Tone::Muted);
        }
    }

    /// Another tab sends this one to `load`. Of two such the later counts,
    /// also when the first is still on its way: a pop-up that shows
    /// "loading" until its page knows the address. `size`: the window's.
    pub(super) fn go_for_another(&mut self, load: Load, size: (usize, usize)) {
        let agents = load.from_agent.is_some();
        let by = match agents && !load.handed {
            true => MovedBy::Script,
            false => MovedBy::Person,
        };
        let previous = std::mem::replace(&mut self.input_from_agent, agents);
        let was_loading = self.pending_navigation.take().is_some();
        if load.kind == GatedKind::Navigate && self.is_same_document_fragment(&load.url) {
            if was_loading {
                self.set_status("loaded", Tone::Muted);
            }
            let there = |url: &Url| url.to_string() == load.url.to_string();
            if !self.current_url.as_ref().is_some_and(there) {
                self.note_address(by);
            }
            self.lay_out_to_go(size);
            self.navigate_to_fragment(load.url);
        } else {
            self.address_input = load.url.to_string();
            self.address_bar_selected = false;
            self.address_bar_focused = false;
            let guard = HopGuard {
                origin_page: load.from_agent.unwrap_or_else(|| self.site_left()),
                approved: load.approved.then_some(load.url),
                ..self.hop_guard()
            };
            let guard = match load.handed {
                true => HopGuard {
                    policy: guard.policy.for_handed(),
                    ..guard
                },
                false => guard,
            };
            self.spawn_guarded(load.request, load.error_title, guard);
            self.handed = load.handed;
            self.sent_by = by;
        }
        self.input_from_agent = previous;
    }
}

/// `url` of a window that opens empty.
fn is_blank(url: &str) -> bool {
    url.trim().is_empty() || is_about_blank(url)
}

fn is_about_blank(url: &str) -> bool {
    let url = url.trim();
    let blank = url
        .get(..11)
        .is_some_and(|u| u.eq_ignore_ascii_case("about:blank"));
    blank && matches!(url.as_bytes().get(11), None | Some(b'#' | b'?'))
}
