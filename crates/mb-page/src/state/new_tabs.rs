// What a page asks of the tabs of its window (docs/tabs.md "새 탭 링크와
// window.open"): a link or form for a new tab or one with a name, and what
// scripts do with `window.open`. A page only notes it down here; the tabs do
// it once the page has run (`tabs.rs` `Tabs::serve`).
//
// Only a person's tab has all of this. An agent's page has no window
// (`window` is 0): links for a new tab open in the page itself, as they always
// did, except those the person opens there (`opens_for_person`).

use super::frames::{Destination, FrameNavigation};
use super::policy::{GatedKind, origin_of};
use super::{BrowserState, HistoryEntry, TabOwner};
use crate::dom::NodeId;
use crate::input::{ImeEvent, WindowInput};
use crate::js::windows::{MAX_WINDOWS, Promised, Windows};
use crate::js::{self, WindowAction};
use crate::navigation::NavigationRequest;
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
    /// A new tab. `front`: shown at once, if the page that asks is.
    Open {
        window: Promised,
        load: Option<Load>,
        front: bool,
    },
    /// Another tab goes there; `None`: to nothing, an empty tab again.
    Go {
        window: u32,
        load: Option<Load>,
        front: bool,
    },
    Focus(u32),
}

/// What an empty tab has for a document.
const BLANK_PAGE: &str = "<body></body>";

impl HistoryEntry {
    pub(super) fn is_blank(&self) -> bool {
        self.current_url.is_none() && self.document_html == BLANK_PAGE
    }
}

impl BrowserState {
    /// Whose tab it is. A person's is a window of its session, as scripts see
    /// it. (An agent's page keeps to itself: its links ask first, and a new
    /// tab would be a way around that.)
    pub(super) fn own_by(&mut self, owner: TabOwner) {
        self.owner = owner;
        if owner == TabOwner::Person {
            let window = self.session.windows().add(None, "");
            self.join_tabs(window);
        }
    }

    /// This page is in tab `window` of its session.
    pub(super) fn join_tabs(&mut self, window: u32) {
        if self.window != window {
            self.session.windows().remove(self.window);
        }
        self.window = window;
        self.opens_tabs = true;
        self.js.set_window(window, self.session.windows().clone());
    }

    /// The document that was just put in has its tab, before its scripts run.
    pub(super) fn tell_window(&mut self) {
        if self.window == 0 {
            return;
        }
        let windows: &Windows = self.session.windows();
        if self.blank {
            windows.emptied(self.window);
        } else {
            let origin = self.current_url.as_ref().map(origin_of);
            let origin = origin.unwrap_or_default();
            self.window = windows.landed(self.window, origin, self.opener_policy);
        }
        self.js.set_window(self.window, windows.clone());
    }

    /// Nothing is in this tab yet: it was opened for a page that is on its
    /// way, or that a script sends later. What loads first takes the place
    /// of this, with no way back to it.
    pub(super) fn start_blank(&mut self) {
        let entry = self.blank_entry();
        self.restore_entry(entry);
        self.failed_address = None;
        self.address_bar_focused = false;
        self.favicon = None;
    }

    fn blank_entry(&self) -> HistoryEntry {
        let mut entry = self.error_entry("", "", "");
        entry.document_html = BLANK_PAGE.into();
        entry.stylesheet = String::new();
        entry.address_input = String::new();
        entry.status_text = String::new();
        entry
    }

    /// Another tab empties this one, for what it loads next.
    pub(super) fn go_blank(&mut self) {
        if self.pending_navigation.take().is_some() {
            self.set_status("", Tone::Muted);
        }
        if self.blank {
            // (Not where it was on its way to.)
            self.address_input.clear();
        } else {
            // (To come back to.)
            self.back_stack.push(self.snapshot());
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
        if keys && !self.address_bar_focused && !input.focus_address_bar {
            self.js.note_press();
        }
    }

    /// In an agent's page beside the person's tabs: the person's own click
    /// (not a script's) is what is being done.
    pub(super) fn opens_for_person(&self) -> bool {
        self.owner == TabOwner::Agent
            && self.session.person_tabs()
            && self.opening.trusted
            && !self.input_from_agent
    }

    /// `load` for the tab called `name`, or a new one (`self.opening` says
    /// how it may).
    pub(super) fn send_to_tab(&mut self, name: &str, load: Load) {
        if !self.may_send(&load) {
            return;
        }
        let opening = self.opening.clone();
        let windows = self.session.windows().clone();
        let found = match opening.window {
            Some(_) => None,
            None if opening.behind => None,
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
            reuses = name.is_empty() && self.has_unnamed_submission();
            if !reuses && windows.is_full() {
                self.tell_full();
                return;
            }
        }
        let unnamed = self.take_back_submission();
        if let Some(window) = opening.window {
            self.ask_for_tab(TabRequest::Open {
                window,
                load: Some(load),
                front: opening.live,
            });
            return;
        }
        if let Some(window) = found {
            self.ask_for_tab(TabRequest::Go {
                window,
                load: Some(load),
                front: opening.live,
            });
            return;
        }
        if let Some((window, front)) = unnamed
            && reuses
        {
            self.ask_for_tab(TabRequest::Open {
                window,
                load: Some(load),
                front: front && !opening.behind,
            });
            return;
        }
        self.js.use_press();
        // As in browsers: `_blank` ties nothing unless it says so.
        let tied = !opening.behind
            && match opening.opener {
                Some(tied) => tied,
                None => !name.is_empty(),
            };
        let (opener, name) = if tied {
            (Some(self.window), name)
        } else {
            (None, "")
        };
        self.ask_for_tab(TabRequest::Open {
            window: Promised::new(&windows, opener, name),
            load: Some(load),
            front: opening.live && !opening.behind,
        });
    }

    /// Note `request` for the tabs. What a window is to load is asked for once
    /// the page has run, so of several addresses for one window only one is
    /// ([`Load::that_counts`]) — also when the window itself is asked for after
    /// it.
    fn ask_for_tab(&mut self, mut request: TabRequest) {
        let asked = &mut self.tab_requests;
        match &mut request {
            TabRequest::Open {
                window,
                load,
                front,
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
            } => {
                let same = asked.iter_mut().find_map(|one| match one {
                    TabRequest::Open {
                        window,
                        load,
                        front,
                    } if window.id() == *to => Some((load, front)),
                    TabRequest::Go {
                        window,
                        load,
                        front,
                    } if window == to => Some((load, front)),
                    _ => None,
                });
                if let Some((sent, shown)) = same {
                    *sent = Load::that_counts(sent.take(), load.take());
                    *shown |= *front;
                    return;
                }
            }
            TabRequest::Focus(_) => {}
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
            && self.session.windows().is_named(window.id())
        {
            *load = None;
            return None;
        }
        match self.tab_requests.remove(at) {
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
            TabRequest::Focus(_) => false,
        })
    }

    /// That was to open a tab nothing else can find.
    fn has_unnamed_submission(&self) -> bool {
        self.submission_for_a_tab().is_some_and(|at| {
            matches!(&self.tab_requests[at], TabRequest::Open { window, .. }
                if !self.session.windows().is_named(window.id()))
        })
    }

    /// What the handlers of the event that just ran asked of the windows: that
    /// comes before what the event itself goes on to do.
    pub(super) fn act_on_windows(&mut self) {
        let queued = std::mem::take(&mut self.opening);
        let next = self.order.saturating_sub(1);
        for item in self.js.take_queued_actions() {
            match item.action {
                // (These two go to the page or a frame of it, in the order
                // the queue gives them.)
                js::ActivationAction::Window(
                    action @ (WindowAction::Open { .. }
                    | WindowAction::Go {
                        window: Some(_), ..
                    }
                    | WindowAction::Focus(_)
                    | WindowAction::Full
                    | WindowAction::Refused),
                ) => {
                    self.opening = item.opening;
                    self.act_on_window(action);
                }
                _ => self.queued.push((Some(next), item)),
            }
        }
        self.opening = queued;
    }

    /// Do what a script asked of a window.
    pub(super) fn act_on_window(&mut self, action: WindowAction) {
        const TITLE: &str = "window.open failed";
        let front = self.opening.live;
        match action {
            WindowAction::Open { window, url } => {
                let load = if is_blank(&url) {
                    None
                } else {
                    // (One that doesn't open: the page's stand-in is closed.)
                    let Some(load) = self.load_for(&url, TITLE) else {
                        return;
                    };
                    Some(load)
                };
                self.ask_for_tab(TabRequest::Open {
                    window,
                    load,
                    front,
                });
            }
            WindowAction::Go { window: None, url } if is_about_blank(&url) => {
                self.ask_for_tab(TabRequest::Go {
                    window: self.window,
                    load: None,
                    front: false,
                });
            }
            WindowAction::Go {
                window: Some(window),
                url,
            } => {
                let blank = is_about_blank(&url);
                let load = (!blank).then(|| self.load_for(&url, TITLE));
                if load.as_ref().is_none_or(Option::is_some) {
                    self.ask_for_tab(TabRequest::Go {
                        window,
                        load: load.flatten(),
                        front,
                    });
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
                self.tab_requests.push(TabRequest::Focus(window));
            }
            WindowAction::Focus(_) => {}
            WindowAction::Full => self.tell_full(),
            WindowAction::Refused => self.tell_refused(),
        }
    }

    fn load_for(&mut self, href: &str, error_title: &'static str) -> Option<Load> {
        let url = self.resolve_or_report(href, error_title)?;
        let load = Load {
            kind: GatedKind::Navigate,
            request: NavigationRequest::get(url.to_string()),
            url,
            error_title,
            form: None,
        };
        self.may_send(&load).then_some(load)
    }

    /// The policy gate, asked as the page that opens or sends the tab. (A
    /// person's page passes it. One an agent has gets tabs in step 5: what is
    /// held or refused then makes none.)
    fn may_send(&mut self, load: &Load) -> bool {
        self.gate(load.kind, &load.url, &load.request, load.error_title, None)
    }

    pub(super) fn tell_full(&mut self) {
        self.set_status(format!("{MAX_WINDOWS} tabs are open"), Tone::Stop);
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
        let previous = std::mem::replace(&mut self.input_from_agent, false);
        let was_loading = self.pending_navigation.take().is_some();
        if load.kind == GatedKind::Navigate && self.is_same_document_fragment(&load.url) {
            if was_loading {
                self.set_status("loaded", Tone::Muted);
            }
            self.lay_out_to_go(size);
            self.navigate_to_fragment(load.url);
        } else {
            self.address_input = load.url.to_string();
            self.address_bar_selected = false;
            self.address_bar_focused = false;
            self.spawn_navigation(load.request, load.error_title);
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
