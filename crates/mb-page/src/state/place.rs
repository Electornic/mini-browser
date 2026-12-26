// Going to a place in the page: a link to `#fragment` (HTML "scroll to the
// fragment"), and back to where the page was.
//
// A place is measured on the layout as the click and `popstate` left the page
// (a menu that closed, a view drawn anew, `:target` itself), before
// `hashchange`: handlers step back under a header that stays on top. So the
// page is laid out right there, and the frame that follows finds that layout
// made. Once a frame: a
// page may press many links in one, or press the next in each `hashchange`.
// The rest go to the last place asked for on the next frame's layout, and
// after a while of that no frame is asked for (Robustness 3).

use crate::{
    chrome::CHROME_HEIGHT,
    js::{KeptScroll, ScrollWrite},
    view::{self, DocumentView, ScrollAlign},
};

use super::BrowserState;

/// Frames in a row that go to a place, before the page has to wait for
/// something else to make the next frame.
const MAX_FRAMES_IN_A_ROW: u8 = 8;

#[derive(Debug, Default)]
pub(super) struct Place {
    /// To go to on the next layout.
    pub(super) due: Option<Due>,
    /// The last layout was one: the page is yet to hear that it scrolled.
    arrived: bool,
    /// The last frame that went to a fragment.
    frame: Option<usize>,
    /// How many before it did, without one between that didn't.
    in_a_row: u8,
}

#[derive(Debug)]
pub(super) enum Due {
    /// The current URL's fragment.
    Fragment,
    Kept(KeptScroll),
}

impl Place {
    /// A script scrolled since: what that moved stays where it put it.
    pub(super) fn overtaken_by(&mut self, write: &ScrollWrite) {
        match (&mut self.due, write) {
            (Some(Due::Kept(kept)), ScrollWrite::Box(id, _)) => {
                kept.boxes.remove(id);
            }
            (Some(Due::Kept(kept)), write) if write.moves_page() => kept.page = None,
            (Some(Due::Fragment), write) if write.moves_page() => self.due = None,
            _ => {}
        }
    }
}

impl BrowserState {
    /// To `target`, this document at another `#fragment` (HTML "navigate to
    /// a fragment"): the entry and `popstate`, the scroll, `hashchange`.
    pub(super) fn navigate_to_fragment(&mut self, target: crate::net::Url) {
        let href = target.to_string();
        self.address_input = href.clone();
        self.address_bar_selected = false;
        self.address_bar_focused = false;
        self.current_url = Some(target);
        // Back comes here again, to the scroll it had.
        self.js.keep_history_scroll();
        self.js.navigate_to_fragment(&href);
        self.indicate_fragment();
        self.scroll_to_fragment();
        self.js.arrive_at_fragment();
        // What a handler moved on to (a step back under a fixed header).
        self.sync_scroll_from_js();
        if let Some(cached) = &self.cached_view {
            let document_height = cached.view.document_height;
            self.clamp_scroll(self.window_height(), document_height);
        }
    }

    /// The window's height now. (The cached view's may be from before it was
    /// resized.)
    fn window_height(&self) -> usize {
        (self.script_viewport.1.round() + CHROME_HEIGHT) as usize
    }

    /// Scroll to the current URL's fragment: its element's top to the top of
    /// every box it scrolls in, an empty one or `#top` to the top of the
    /// page; one that names nothing scrolls nothing. Scripts see it at once.
    fn scroll_to_fragment(&mut self) {
        // What scripts scrolled before this.
        self.sync_scroll_from_js();
        let Some(cached) = &self.cached_view else {
            return;
        };
        let (width, active) = (cached.viewport_width, cached.active);
        let last = self.place.frame.replace(self.frame_index);
        if last == Some(self.frame_index) {
            self.place.due = Some(Due::Fragment);
            return;
        }
        self.place.in_a_row = match last {
            Some(last) if last.wrapping_add(1) == self.frame_index => {
                self.place.in_a_row.saturating_add(1)
            }
            _ => 0,
        };
        self.place.due = None;
        let height = self.window_height();
        let view = self.build_or_reuse_view(width, height, active);
        self.go_to_fragment(&view);
        self.clamp_scroll(height, view.document_height);
        self.push_scroll_to_js(&view, width, height);
        // Shown, and told to the page, by a frame of its own.
        self.frames.repaint = self.place.in_a_row < MAX_FRAMES_IN_A_ROW;
    }

    /// Where the page was to go once it is laid out, on `view`
    /// (not clamped yet). Whether it was to.
    pub(super) fn go_to_due_place(&mut self, view: &DocumentView) -> bool {
        let due = self.place.due.take();
        self.place.arrived = due.is_some();
        match due {
            Some(Due::Fragment) => self.go_to_fragment(view),
            Some(Due::Kept(kept)) => {
                self.scroll_offset = kept.page.unwrap_or(self.scroll_offset);
                for (id, offset) in kept.boxes {
                    self.element_scroll.set(&view.scrolls, id, offset);
                }
            }
            None => return false,
        }
        true
    }

    /// Whether the page waits for a frame to go to its place, or to hear
    /// that it did (`scroll`).
    pub(super) fn place_is_due(&self) -> bool {
        (self.place.due.is_some() || self.place.arrived)
            && self.place.in_a_row < MAX_FRAMES_IN_A_ROW
    }

    fn go_to_fragment(&mut self, view: &DocumentView) {
        let target = self.parsed_document.borrow().target();
        if let Some(target) = target {
            if let Some((id, rect)) = view::fragment_place(&view.layout_root, target) {
                self.scroll_rect_into_view(view, id, rect, ScrollAlign::Place);
            }
            return;
        }
        let url = self.current_url.as_ref();
        let fragment = url.and_then(|url| url.path.split_once('#'));
        if fragment.is_some_and(|(_, f)| f.is_empty() || f.eq_ignore_ascii_case("top")) {
            self.scroll_offset = 0.0;
        }
    }
}
