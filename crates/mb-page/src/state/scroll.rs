// Element scrolling in the frame loop (compat round 5 step 1c —
// docs/compat-round5.md "1c", D4).
//
// `BrowserState::element_scroll` (`view::ScrollState`) holds each scroll
// container's offset; the page's own stays `scroll_offset`. Both are frame
// input, outside the view cache — paint (`view::apply_scroll`), the hit
// test, links, the caret, JS geometry and the agent all read them, and a
// scroll never restyles or relays out.
//
// Who moves them:
// - A person's wheel: the innermost container under the pointer that a
//   wheel may scroll (`overflow: auto/scroll/overlay` — not `hidden`) and
//   that can still move that way; one container per frame (when it is at
//   its end, the next wheel goes outward); none = the page.
// - The agent: exact `scroll_moves` (a whole plan in one frame — no
//   pointer move, no inner box catching a wheel).
// - Scripts: writes through the JS scroll model (`js/scroll.rs`), taken
//   after each call into JS.
// `scroll` events fire in the rendering step, before rAF: once per
// container whose offset changed since the last time (not bubbling), and
// for the page at `document` (bubbling to `window`).
//
// Lifetime: cleared with the document (`install_document`); after each new
// layout every offset is clamped to its container's new range and a
// container that is gone is dropped (`ScrollState::reconcile`).

use std::collections::{BTreeSet, HashMap};

use crate::{
    chrome::CHROME_HEIGHT,
    dom::NodeId,
    input::{self, ScrollMoveTarget},
    js::{ScrollBoxModel, ScrollWrite},
    layout,
    view::{self, DocumentView, ScrollAlign},
};

use super::{BrowserState, events::clamped_scroll};

/// Wheel ticks → CSS px (the page's own step).
pub(super) const PX_PER_WHEEL_TICK: f32 = 24.0;

impl BrowserState {
    /// The scroll containers' offsets this frame.
    pub fn element_scroll(&self) -> &view::ScrollState {
        &self.element_scroll
    }

    /// Everything that moves boxes this frame (compat round 5 4b): the
    /// containers' offsets plus the page's scroll and the page area's size,
    /// which pinned (`fixed` / `sticky`) boxes move against. Geometry
    /// consumers (paint, links, the caret, the agent's index and reach)
    /// read this one — [`Self::element_scroll`] alone leaves pins at rest.
    pub fn frame_scroll(&self) -> view::ScrollState {
        self.element_scroll
            .with_page(self.scroll_offset, Some(self.script_viewport))
    }

    /// A person's wheel (`delta` px, down positive): the innermost
    /// container under the pointer a wheel scrolls that can still move
    /// that way. Returns false when none takes it (the page does).
    pub(super) fn wheel_element(&mut self, input: &input::WindowInput, delta: f32) -> bool {
        let Some(view) = self.cached_view.as_ref().map(|c| c.view.clone()) else {
            return false;
        };
        let hit = view::compute_hovered_hit_scrolled(
            input,
            &view.layout_root,
            &view.clips,
            &view.scrolls,
            &self.frame_scroll(),
            self.scroll_offset,
        )
        .and_then(|hit| hit.node_id);
        let Some(hit) = hit else {
            return false;
        };
        // Over a frame: its document, until it is at its end.
        if self.frame_page(hit).is_some() && self.wheel_frame(hit, input, delta) {
            return true;
        }
        for id in view.scrolls.chain(hit) {
            let Some(scroll_box) = view.scrolls.scroll_box(id) else {
                continue;
            };
            if !scroll_box.user_scrollable {
                continue;
            }
            let (x, y) = self.element_scroll.offset(id);
            let can = if delta > 0.0 {
                y < scroll_box.max_scroll_y()
            } else {
                y > 0.0
            };
            if can {
                self.element_scroll.set(&view.scrolls, id, (x, y + delta));
                return true;
            }
        }
        false
    }

    /// The agent's exact scroll moves (`WindowInput::scroll_moves`), all in
    /// this frame — only for the document they were planned on.
    pub(super) fn apply_scroll_moves(&mut self, input: &input::WindowInput) {
        if input.scroll_moves.is_empty()
            || input.scroll_moves_generation != self.document_generation()
        {
            return;
        }
        for step in &input.scroll_moves {
            if !step.y.is_finite() {
                continue;
            }
            if step.frame == 0 {
                self.apply_scroll_move(step);
            } else {
                self.scroll_in_frame(step);
            }
        }
    }

    /// One move in this document.
    pub(super) fn apply_scroll_move(&mut self, step: &input::ScrollMove) {
        match step.target {
            ScrollMoveTarget::Viewport => self.scroll_offset = step.y,
            ScrollMoveTarget::Box(id) => {
                if let Some(view) = self.cached_view.as_ref().map(|c| c.view.clone()) {
                    let x = self.element_scroll.offset(id).0;
                    self.element_scroll.set(&view.scrolls, id, (x, step.y));
                }
            }
        }
    }

    /// Apply what scripts scrolled since the last call (`js/scroll.rs`).
    pub(super) fn sync_scroll_from_js(&mut self) {
        let writes = self.js.take_scroll_writes();
        if writes.is_empty() {
            return;
        }
        let view = self.cached_view.as_ref().map(|c| c.view.clone());
        for write in writes {
            match write {
                ScrollWrite::Page(y) => self.scroll_offset = y,
                ScrollWrite::Box(id, offset) => {
                    if let Some(view) = &view {
                        self.element_scroll.set(&view.scrolls, id, offset);
                    }
                }
                ScrollWrite::IntoView(id, block) => {
                    if let Some(view) = &view {
                        self.scroll_into_view(view, id, block);
                    }
                }
            }
        }
    }

    /// `scrollIntoView` (`block`: 0 start, 1 center, 2 end, 3 nearest):
    /// the containers by the shared plan, then the page.
    fn scroll_into_view(&mut self, view: &DocumentView, id: NodeId, block: u8) {
        let Some(rect) = view::node_page_rect(&view.layout_root, id) else {
            return;
        };
        let align = match block {
            1 => ScrollAlign::Center,
            2 => ScrollAlign::End,
            3 => ScrollAlign::Nearest,
            _ => ScrollAlign::Start,
        };
        self.scroll_rect_into_view(view, id, rect, align);
    }

    /// `rect`: a box that moves as `id`'s do.
    fn scroll_rect_into_view(
        &mut self,
        view: &DocumentView,
        id: NodeId,
        rect: layout::Rect,
        align: ScrollAlign,
    ) {
        let plan = view::scroll_plan_from(
            &view.scrolls,
            &view.clips,
            &self.element_scroll,
            id,
            rect,
            align,
        );
        for (container, y) in plan.steps {
            let x = self.element_scroll.offset(container).0;
            self.element_scroll.set(&view.scrolls, container, (x, y));
        }
        let Some(shown) = plan.visible else {
            return;
        };
        let height = self.script_viewport.1;
        let top = self.scroll_offset;
        let fits = shown.y >= top && shown.y + shown.height <= top + height;
        self.scroll_offset = match align {
            ScrollAlign::Start => shown.y,
            ScrollAlign::Center => shown.y + shown.height / 2.0 - height / 2.0,
            ScrollAlign::End => shown.y + shown.height - height,
            ScrollAlign::Nearest | ScrollAlign::CentreIfNeeded if fits => top,
            ScrollAlign::Nearest | ScrollAlign::CentreIfNeeded if shown.y < top => shown.y,
            ScrollAlign::Nearest | ScrollAlign::CentreIfNeeded => shown.y + shown.height - height,
        };
    }

    /// Scroll to the current URL's fragment (HTML "scroll to the
    /// fragment"): its element's top to the top of every box it scrolls in,
    /// an empty one or `#top` to the top of the page; one that names nothing
    /// scrolls nothing. Scripts see it at once.
    pub(super) fn scroll_to_fragment(&mut self) {
        // What scripts scrolled before this.
        self.sync_scroll_from_js();
        let Some(cached) = &self.cached_view else {
            return;
        };
        let place = {
            let document = self.parsed_document.borrow();
            let fragment = self
                .current_url
                .as_ref()
                .and_then(|u| u.path.split_once('#'));
            match document.target() {
                Some(id) => Some(id),
                None if fragment
                    .is_some_and(|(_, f)| f.is_empty() || f.eq_ignore_ascii_case("top")) =>
                {
                    None
                }
                None => return,
            }
        };
        // As the click left the page (a menu it closed, `:target` itself):
        // the next frame finds this layout made.
        let width = cached.viewport_width;
        let height = cached.page_height + CHROME_HEIGHT as usize;
        let active = cached.active;
        let view = self.build_or_reuse_view(width, height, active);
        match place {
            Some(id) => {
                if let Some((id, rect)) = view::fragment_place(&view.layout_root, id) {
                    self.scroll_rect_into_view(&view, id, rect, ScrollAlign::Start);
                }
            }
            None => self.scroll_offset = 0.0,
        }
        self.clamp_scroll(height, view.document_height);
        self.push_scroll_to_js(&view, width, height);
        // Shown, and told to the page, by a frame of its own.
        self.frames.repaint = true;
    }

    /// The rendering step's `scroll` events (before rAF): one per
    /// container whose offset changed since the last call, at the element
    /// (not bubbling); the page's at `document`, bubbling to `window`.
    pub(super) fn fire_scroll_events(&mut self, viewport_height: usize) {
        // The page offset as the frame will clamp it (a wheel past the end
        // isn't a scroll).
        if let Some(cached) = &self.cached_view {
            self.scroll_offset = clamped_scroll(
                self.scroll_offset,
                viewport_height,
                cached.view.document_height,
            );
        }
        let (seen_page, seen) = &self.scroll_seen;
        let page_changed = *seen_page != self.scroll_offset;
        let ids: BTreeSet<NodeId> = seen
            .iter()
            .chain(self.element_scroll.iter())
            .map(|(id, _)| id)
            .collect();
        let changed: Vec<NodeId> = ids
            .into_iter()
            .filter(|&id| seen.offset(id) != self.element_scroll.offset(id))
            .collect();
        if !page_changed && changed.is_empty() {
            return;
        }
        self.scroll_seen = (self.scroll_offset, self.element_scroll.clone());
        for id in changed {
            if self.parsed_document.borrow().get(id).is_some() {
                self.js.dispatch_event_at(id, "scroll");
            }
        }
        if page_changed {
            self.js.dispatch_global_event("document", "scroll");
        }
    }

    /// Push this frame's scroll state to scripts (after the frame's layout
    /// and clamp); `view`'s containers when it is a new layout.
    pub(super) fn push_scroll_to_js(
        &mut self,
        view: &DocumentView,
        viewport_width: usize,
        viewport_height: usize,
    ) {
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0);
        let width = viewport_width as f32;
        let max_y = (view.document_height - page_height).max(0.0);
        let boxes = std::mem::take(&mut self.scroll_boxes_dirty).then(|| scroll_box_models(view));
        // Pinned chains read their link's shift (compat round 5 4b).
        let link_shifts = if view.scrolls.has_pins() {
            let state = self.frame_scroll();
            view.scrolls
                .containers()
                .map(|(id, _)| layout::Link::Scroll(id))
                .chain(view.scrolls.pins().map(|(id, _)| layout::Link::Pin(id)))
                .map(|link| (link, state.link_shift(&view.scrolls, link)))
                .collect()
        } else {
            HashMap::new()
        };
        self.js.set_scroll_model(
            (0.0, self.scroll_offset),
            (0.0, max_y),
            (width, page_height),
            (width, view.document_height),
            boxes,
            self.element_scroll.iter().collect(),
        );
        self.js.set_link_shifts(link_shifts);
        self.js.set_layout_scroll(self.scroll_offset);
    }
}

/// What scripts need of each scroll container of `view`.
fn scroll_box_models(view: &DocumentView) -> HashMap<NodeId, ScrollBoxModel> {
    view.scrolls
        .containers()
        .map(|(id, b)| {
            (
                id,
                ScrollBoxModel {
                    max: (b.max_scroll_x(), b.max_scroll_y()),
                    scroll_size: (b.extent.width, b.extent.height),
                    client_size: (b.port.width, b.port.height),
                    parent: b.parent,
                },
            )
        })
        .collect()
}

/// The container a box of `node` scrolls in (`ElementRect::container`).
pub(super) fn container_of(scrolls: &layout::ScrollTable, node: NodeId) -> Option<NodeId> {
    scrolls.member(node).map(|m| m.container)
}
