// A page behind another tab (docs/tabs.md "뒤에 있는 탭"): what still runs
// of it, and when. Its document lands, its timers and the answers to its
// requests come once a second (`Tabs::run_behind` keeps the time), and it is
// laid out when they changed it: scripts read sizes from the last layout.
// The documents of its frames load too: it may send forms there.
//
// What belongs to being seen waits until it is in front again: input,
// `requestAnimationFrame`, scroll events, the resize and intersection
// observers, painting.

use std::rc::Rc;
use std::time::Duration;

use super::{BrowserState, MovedBy, TabOwner};
use crate::chrome::CHROME_HEIGHT;
use crate::input::WindowInput;
use crate::js::windows::Message;
use crate::view::DocumentView;

impl BrowserState {
    /// `document.hidden`, with its `visibilitychange`. Not the person's act:
    /// whoever changed the tab, they answered nothing here.
    pub(super) fn set_hidden(&mut self, hidden: bool) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.js.set_person_input(false);
            self.js.set_hidden(hidden);
        }
    }

    pub(super) fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// It is about to be seen again, in a window of this size: laid out for
    /// it first, so that a page that measures on `visibilitychange` reads
    /// what is shown.
    pub(super) fn come_to_front(&mut self, (width, height): (usize, usize)) {
        self.by_nobody();
        self.sync_fonts();
        self.resize_page(width, height);
        self.poll_pending_navigation();
        self.lay_out_behind(width, height);
        self.set_hidden(false);
    }

    /// [`Self::land_behind`] for the tab in front, where no frame ran since it
    /// is there: what comes is seen from its start.
    pub(super) fn land_in_front(&mut self, size: (usize, usize)) {
        if self.hidden && self.pending_navigation.is_some() {
            self.by_nobody();
            self.sync_fonts();
            self.resize_page(size.0, size.1);
            self.lay_out_behind(size.0, size.1);
            self.set_hidden(false);
        }
        self.land_behind(size);
    }

    /// Another tab sends it to a place in its page: laid out with its own fonts
    /// for a window of this size, as it is once seen.
    pub(super) fn lay_out_to_go(&mut self, (width, height): (usize, usize)) {
        self.sync_fonts();
        self.resize_page(width, height);
        self.settled_view(width, height, false);
        self.begin_going_behind();
    }

    /// Whether the load it waits for is in, if it waits for one.
    pub(super) fn load_is_in(&mut self) -> bool {
        let pending = self.pending_navigation.as_mut();
        pending.is_none_or(super::PendingNavigation::is_in)
    }

    /// Take in the load it was waiting for, if that is in: the new document
    /// gets the window's size, not the one its tab was last seen at.
    /// Whether one landed.
    pub(super) fn land_behind(&mut self, (width, height): (usize, usize)) -> bool {
        if self.pending_navigation.is_none() {
            return false;
        }
        self.by_nobody();
        let before = (self.document_generation, self.script_viewport);
        self.script_viewport = page_area(width, height);
        self.poll_pending_navigation();
        let landed = self.document_generation != before.0;
        if !landed {
            self.script_viewport = before.1;
        }
        landed
    }

    /// What a page behind does once a second at most.
    pub(super) fn tick_behind(&mut self) {
        self.by_nobody();
        self.sync_fonts();
        self.begin_going_behind();
        // The size it was last laid out at: what the window has become
        // since is for when it is seen.
        let (width, page_height) = self.script_viewport;
        let (width, height) = (width as usize, (page_height + CHROME_HEIGHT) as usize);
        let address = self.current_url.clone();
        self.poll_deferred_loads();
        self.js.drain_pending_jobs();
        self.finish_load_when_ready();
        self.sync_scroll_from_js();
        self.sync_url_from_js();
        self.absorb_script_images();
        self.poll_added_fonts();
        let view = self.lay_out_behind(width, height);
        // Its frames before its navigations: those may be for one of them.
        self.update_frames(&view, &WindowInput::default());
        self.drain_activation_queue();
        self.run_frame_navigations();
        if self.current_url != address {
            self.note_address(MovedBy::Script);
        }
    }

    /// What other windows' pages told this one. In the order they did, each in
    /// a task of its own.
    pub(super) fn hear(&mut self, messages: Vec<Message>) {
        if messages.is_empty() {
            return;
        }
        self.by_nobody();
        self.sync_fonts();
        let before = self.parsed_document.borrow().revision();
        for message in messages {
            self.windows().hears(&message);
            // (What it heard closed it, or put another document there.)
            if !self.windows().is_open(self.window) {
                break;
            }
            let origin = self.windows().origin(self.window);
            if message.is_for(&origin) {
                self.js.hear(message);
            } else {
                let target = message.target();
                self.js.warn(format!(
                    "A message for {target} was dropped: {origin} is there."
                ));
            }
        }
        self.changed_by_told += u64::from(self.parsed_document.borrow().revision() != before);
    }

    /// What runs now, no input of a person's is behind: in an agent's page the
    /// gate takes it for the agent's.
    pub(super) fn by_nobody(&mut self) {
        self.input_from_agent = self.owner == TabOwner::Agent;
    }

    /// How long until it has something to do, `None`: not before `rang` —
    /// something a page asked for is in, this one's or another's.
    pub(super) fn behind_delay(&self, rang: bool) -> Option<Duration> {
        if (rang && self.waits_for_downloads())
            || self.js.has_microtasks_left()
            || self.needs_fonts()
        {
            return Some(Duration::ZERO);
        }
        let deadline = self.js.next_timer_deadline()?;
        // +1 ms: see `next_frame_delay`.
        let left = deadline.saturating_sub(self.js.clock_now_ms());
        Some(Duration::from_millis(if left == 0 { 0 } else { left + 1 }))
    }

    pub(super) fn resize_page(&mut self, width: usize, height: usize) {
        self.script_viewport = page_area(width, height);
        self.js
            .set_viewport(self.script_viewport.0, self.script_viewport.1);
    }

    /// The layout scripts read sizes from, if anything it depends on moved.
    fn lay_out_behind(&mut self, width: usize, height: usize) -> Rc<DocumentView> {
        let view = self.settled_view(width, height, false);
        self.go_to_due_place(&view);
        self.clamp_scroll(height, view.document_height);
        self.push_scroll_to_js(&view, width, height);
        view
    }

    /// The view with the fonts its text asks for that are here.
    pub(super) fn settled_view(
        &mut self,
        width: usize,
        height: usize,
        active: bool,
    ) -> Rc<DocumentView> {
        let mut view = self.build_or_reuse_view(width, height, active);
        // The build is what finds new `@font-face` rules, and the characters
        // that need one. A font without a glyph for one leads to the next.
        for _ in 0..super::fonts::MAX_FONT_ROUNDS {
            if !self.load_added_fonts(width, height) {
                break;
            }
            view = self.build_or_reuse_view(width, height, active);
        }
        view
    }
}

/// The page's part of a window.
pub(super) fn page_area(width: usize, height: usize) -> (f32, f32) {
    (width as f32, (height as f32 - CHROME_HEIGHT).max(0.0))
}
