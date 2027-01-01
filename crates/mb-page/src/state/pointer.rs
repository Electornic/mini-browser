// The pointer (compat round 5 step 1b — docs/compat-round5.md "1b", D5):
// Pointer Events + their mouse compatibility events, and the click moved
// to the frame the button is released on.
//
// Per frame, after layout and the hit test (`display_list`):
// 1. A press of the other provenance (person ↔ agent) is dropped: `mouseup`
//    on what it pressed, no click — otherwise the agent's frames (button
//    up) would read as the person letting go while they still hold it.
// 2. Boundary events when the element under the pointer changed: the old
//    one gets `pointerout`/`mouseout`, then `pointerleave`/`mouseleave` on
//    it and each ancestor up to the common one (inner first); the new one
//    `pointerover`/`mouseover`, then `pointerenter`/`mouseenter` from below
//    the common ancestor down to it (outer first). `…leave`/`…enter` don't
//    bubble. Each pointer event is followed by its mouse twin (UI Events /
//    Pointer Events order — Chrome's exact interleaving is unverified).
// 3. `pointermove`/`mousemove` when the pointer moved.
// 4. Press frame: `pointerdown` → `mousedown` → focus (unless `mousedown`
//    was canceled). A canceled `pointerdown` suppresses the mouse twins
//    until the release, not the click or the focus.
// 5. Release frame (button up after a press): the hit is this frame's (a
//    `mousedown` handler may have moved things), `pointerup` → `mouseup`
//    there, then the click (`JsRuntime::activate`) on the common ancestor of
//    the pressed and released elements. No click when the release is off
//    the page (over the chrome, or no pointer).
//
// Whose events they are (the policy gate's person scope, `js/dispatch.rs`)
// goes by the cause, not the frame: a person's press and release, and the
// focus and click they bring, are the person's. Steps 1–3 are nobody's
// act, in a person's frame too — a page makes a boundary event by putting
// an element under a pointer that rests (and the watch window's pointer is
// the agent's last one while the person's mouse is still), and passing
// over a page isn't an answer to it. What they start is asked about like
// anything a script starts.
//
// Only the page area: the chrome's buttons act on the press, in
// `apply_input`, as before. The pointer state belongs to one document —
// `document_generation` changes drop it (NodeIds are per document).

use crate::{
    chrome::CHROME_HEIGHT,
    dom::{self, NodeId, NodeType},
    input,
    js::PointerEventInit,
};

use super::{BrowserState, FocusCause, node_id_for_dom_path};

#[derive(Debug, Default)]
pub(super) struct PointerState {
    /// The element under the pointer at the end of the last frame.
    target: Option<NodeId>,
    /// The page-area point (viewport coordinates) it was at.
    position: Option<(f32, f32)>,
    press: Option<Press>,
    generation: u64,
    /// Window clock (ms) of the person's last wheel step (Q3).
    wheel_at: Option<u64>,
    /// A frame kept the hover while the wheel scrolled: the hit test is
    /// due once the wheel rests.
    hover_stale: bool,
    /// The held hover was just re-hit-tested and moved: the frame that
    /// styles it should come at once, not at the next input.
    hover_settled: bool,
    /// This frame took a wheel step: `wheel_at` moves to the frame's end
    /// once it is built (`set_frame_built_clock`).
    wheel_frame: bool,
}

/// How long the hover stays put after a person's wheel step (Firefox's
/// `ScheduleSyntheticMouseMove` interval).
const HOVER_SETTLE_MS: u64 = 100;

#[derive(Debug, Clone, Copy)]
struct Press {
    target: NodeId,
    from_agent: bool,
    /// `pointerdown` was canceled: no mouse twins until the release.
    mouse_suppressed: bool,
}

/// The element a hit node stands for (a text node's flat-tree parent).
fn element_of(document: &dom::Document, id: NodeId) -> Option<NodeId> {
    let mut cur = Some(id);
    while let Some(node_id) = cur {
        let node = document.get(node_id)?;
        match &node.node_type {
            NodeType::Element(_) => return Some(node_id),
            // The flat tree (4a): slotted text stands for its slot's
            // side, as Chrome's hit-test `InnerElement`.
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => {
                cur = document.flat_parent(node_id)
            }
        }
    }
    None
}

/// `id` and its flat-tree ancestors, innermost first (elements only).
fn chain(document: &dom::Document, id: NodeId) -> Vec<NodeId> {
    std::iter::successors(Some(id), |&n| document.flat_parent(n))
        .filter(|&n| document.element_data(n).is_some())
        .collect()
}

fn common_ancestor(document: &dom::Document, a: NodeId, b: NodeId) -> Option<NodeId> {
    let of_b = chain(document, b);
    chain(document, a).into_iter().find(|n| of_b.contains(n))
}

impl BrowserState {
    /// A press that began in this document isn't over.
    pub(super) fn pointer_pressed(&self) -> bool {
        self.pointer.press.is_some()
    }

    /// Forget a press without a release or a click (a frame's document the
    /// page no longer shows — `frames/input.rs`).
    pub(super) fn drop_press(&mut self) {
        self.pointer.press = None;
    }

    /// This page goes behind another tab: what the window holds of it ends.
    /// A composition keeps its text, the pointer leaves the page, a press is
    /// let go without a click — here and in its frames. None of it is the
    /// person's act: whoever changed the tab, they answered nothing here.
    pub(super) fn leave_front(&mut self) {
        // Its handlers run here, before a frame of it: after a tab behind had
        // its turn, that one's fonts are in.
        self.sync_fonts();
        if let Some(node) = self.composition.as_ref().map(|c| c.node) {
            self.end_composition(node);
        }
        self.address_composing = 0;
        self.forget_typing();
        self.dispatch_pointer(&input::WindowInput::default(), None, None, None);
        // Its style too: it is laid out behind, and another document may land
        // there.
        self.hovered_node = None;
        // The first frame back finds it again: the next is to show it.
        self.pointer.hover_stale = true;
        self.frame_aim = super::frames::Aim::default();
        self.frames.leave_front();
    }

    /// Hold the hover still while a person's wheel scrolls the page (round
    /// 5.5 Q3). A wheel step moves the content under a still pointer, and
    /// a new element under it is a new `:hover` — a full restyle and
    /// relayout every step (enwiki: 170 ms a frame). Browsers wait: Chrome
    /// re-hit-tests once the scroll has ended (`MarkHoverStateDirty` on
    /// scroll end, then one fake mouse move at the next frame), Firefox
    /// 100 ms after the last scroll step (`ScheduleSyntheticMouseMove`),
    /// and Pointer Events lets these boundary events wait "because of
    /// performance reasons". Here Firefox's 100 ms, by the window's clock.
    ///
    /// True when this frame keeps the last frame's hover, hit and pointer
    /// events: within 100 ms of the person's last wheel step, the pointer
    /// didn't move, no button is down or pending, and the frame is the
    /// person's and has a clock (the shell's frames). An agent's frames,
    /// frames without a clock (tests, MCP) and keyboard scrolling
    /// hit-test as before. The frame after the hold ends hit-tests where
    /// the pointer is: boundary events, no move (the pointer stood still).
    pub(super) fn hover_held_by_wheel(&mut self, input: &input::WindowInput) -> bool {
        self.pointer.hover_settled = false;
        self.pointer.wheel_frame = false;
        let Some(now) = self.frame_caret_clock.filter(|_| !input.from_agent) else {
            return false;
        };
        if input.scroll_y != 0.0 {
            self.pointer.wheel_at = Some(now);
            self.pointer.wheel_frame = true;
        }
        let held = self
            .pointer
            .wheel_at
            .is_some_and(|at| now < at + HOVER_SETTLE_MS)
            && page_point(input) == self.pointer.position
            && !input.left_mouse_pressed
            && !input.left_mouse_held
            && !input.middle_clicked
            && self.pointer.press.is_none();
        self.pointer.hover_stale |= held;
        held
    }

    /// The window clock (ms) when this frame's scene was built — the
    /// shell's, after `display_scene` (compat round 7 4a). A wheel step
    /// counts from here, not from the frame's start: a slow wheel frame (a
    /// page script restyling the whole page, 200 ms on enwiki) no longer
    /// uses up the 100 ms and lets the next timer frame re-hit-test
    /// mid-scroll — a new `:hover` there is one more full restyle. The
    /// hover settles once, 100 ms after the wheel really went quiet.
    /// Embedders without a window clock don't call it (a hold then counts
    /// from the frame's start, as before).
    pub fn set_frame_built_clock(&mut self, now_ms: u64) {
        if std::mem::take(&mut self.pointer.wheel_frame)
            && let Some(at) = self.pointer.wheel_at.as_mut()
        {
            *at = (*at).max(now_ms);
        }
    }

    /// A frame hit-tested the hover (`changed`: to another path). Ends a
    /// hold; a held hover that moved asks for the next frame at once.
    pub(super) fn hover_hit_tested(&mut self, changed: bool) {
        if std::mem::take(&mut self.pointer.hover_stale) && changed {
            self.pointer.hover_settled = true;
        }
    }

    /// When the hover wants a frame without input: right away after a held
    /// hover moved (its style), or when a hold ends (window clock `now`).
    pub(super) fn hover_wake(&self, now: u64) -> Option<std::time::Duration> {
        use std::time::Duration;
        if self.pointer.hover_settled {
            return Some(Duration::ZERO);
        }
        let due = self.pointer.wheel_at.filter(|_| self.pointer.hover_stale)? + HOVER_SETTLE_MS;
        // +1 ms: a hair early would still find the hold on.
        Some(Duration::from_millis(due.saturating_sub(now) + 1))
    }

    /// This frame's pointer events and click (see the module comment).
    /// `point` is the pointer in the page area (viewport coordinates) or
    /// `None` (off the page); `hit` the node the hit test found there.
    pub(super) fn dispatch_pointer(
        &mut self,
        input: &input::WindowInput,
        point: Option<(f32, f32)>,
        hit: Option<NodeId>,
        hit_path: Option<Vec<usize>>,
    ) {
        let generation = self.document_generation();
        if self.pointer.generation != generation {
            self.pointer = PointerState {
                generation,
                ..PointerState::default()
            };
        }
        let target = hit
            .filter(|_| point.is_some())
            .and_then(|id| element_of(&self.parsed_document.borrow(), id));

        // 1. The other side's frame ends a press without a click.
        if let Some(press) = self.pointer.press
            && press.from_agent != input.from_agent
        {
            self.pointer.press = None;
            if self.is_alive(press.target) {
                let at = self.pointer.position.unwrap_or_default();
                self.fire_pair(press.target, "up", at, 0, None, press.mouse_suppressed);
            }
        }

        // 2. Boundary events.
        let old = self.pointer.target.filter(|&id| self.is_alive(id));
        let at = point.unwrap_or_else(|| self.pointer.position.unwrap_or_default());
        let suppressed = self.pointer.press.is_some_and(|p| p.mouse_suppressed);
        let buttons = u8::from(self.pointer.press.is_some() && input.left_mouse_held);
        if old != target {
            let (leaving, entering) = {
                let document = self.parsed_document.borrow();
                let old_chain = old.map(|o| chain(&document, o)).unwrap_or_default();
                let new_chain = target.map(|t| chain(&document, t)).unwrap_or_default();
                let leaving: Vec<NodeId> = old_chain
                    .iter()
                    .copied()
                    .take_while(|n| !new_chain.contains(n))
                    .collect();
                let mut entering: Vec<NodeId> = new_chain
                    .iter()
                    .copied()
                    .take_while(|n| !old_chain.contains(n))
                    .collect();
                entering.reverse();
                (leaving, entering)
            };
            if let Some(old) = old {
                self.fire_pair(old, "out", at, buttons, target, suppressed);
                for node in leaving {
                    self.fire_pair(node, "leave", at, buttons, target, suppressed);
                }
            }
            if let Some(new) = target {
                self.fire_pair(new, "over", at, buttons, old, suppressed);
                for node in entering {
                    self.fire_pair(node, "enter", at, buttons, old, suppressed);
                }
            }
        }

        // 3. Moves.
        // (Over a frame they are its document's.)
        if let (Some(new), Some(p)) = (target, point)
            && self.pointer.position != Some(p)
            && self.frame_aim.pointer.is_none()
        {
            self.fire_pair(new, "move", p, buttons, None, suppressed);
        }
        self.pointer.target = target;
        self.pointer.position = point;

        // From here on the person's own act, in a person's frame.
        self.js.set_person_input(!input.from_agent);

        // 4. Press.
        if input.left_mouse_pressed {
            match (target, point) {
                (Some(pressed), Some(p)) => {
                    self.js.note_press();
                    let down = self.fire_pointer(pressed, "pointerdown", p, 1, None);
                    let mouse_suppressed = !down;
                    let focus =
                        mouse_suppressed || self.fire_pointer(pressed, "mousedown", p, 1, None);
                    if focus {
                        // The hit, else the layout path read as a DOM path.
                        let node = hit.or_else(|| {
                            hit_path.as_deref().and_then(|path| {
                                node_id_for_dom_path(&self.parsed_document.borrow(), path)
                            })
                        });
                        // (Nothing is typed into a disabled control.)
                        let node =
                            node.filter(|&id| !self.parsed_document.borrow().is_disabled(id));
                        self.set_focus(node, FocusCause::Pointer);
                    }
                    self.pointer.press = Some(Press {
                        target: pressed,
                        from_agent: input.from_agent,
                        mouse_suppressed,
                    });
                }
                // A press outside the page (the chrome, the address bar)
                // takes focus off the page.
                _ => self.set_focus(None, FocusCause::Pointer),
            }
        }

        // 5. Release (the same frame as the press when the input says the
        // button is already up again).
        if !input.left_mouse_held
            && let Some(press) = self.pointer.press.take()
        {
            self.js.note_release();
            let released = target.zip(point);
            if let Some((released, p)) = released {
                self.fire_pair(released, "up", p, 0, None, press.mouse_suppressed);
                let click = self
                    .is_alive(press.target)
                    .then(|| {
                        common_ancestor(&self.parsed_document.borrow(), press.target, released)
                    })
                    .flatten();
                if let Some(click) = click {
                    self.js.activate(click, Some(p), input.command_held);
                }
            }
        }

        // 6. The middle button: a link opens in a tab behind.
        if input.middle_clicked
            && (self.opens_tabs || self.session.person_tabs())
            && let Some((clicked, p)) = target.zip(point)
        {
            self.js.note_press();
            self.js.middle_click(clicked, p);
        }
        self.js.set_person_input(false);
    }

    /// Still in this document's tree.
    fn is_alive(&self, id: NodeId) -> bool {
        let document = self.parsed_document.borrow();
        let Some(top) = chain(&document, id).last().copied() else {
            return false;
        };
        document.roots().contains(&top)
    }

    /// `pointer<kind>` then (unless suppressed) `mouse<kind>`.
    fn fire_pair(
        &mut self,
        target: NodeId,
        kind: &str,
        at: (f32, f32),
        buttons: u8,
        related: Option<NodeId>,
        suppressed: bool,
    ) {
        self.fire_pointer(target, &format!("pointer{kind}"), at, buttons, related);
        if !suppressed {
            self.fire_pointer(target, &format!("mouse{kind}"), at, buttons, related);
        }
    }

    /// Fire one pointer / mouse event; true when it was not canceled.
    fn fire_pointer(
        &mut self,
        target: NodeId,
        event_type: &str,
        at: (f32, f32),
        buttons: u8,
        related: Option<NodeId>,
    ) -> bool {
        let (x, y) = at;
        let detail = u32::from(matches!(event_type, "mousedown" | "mouseup"));
        self.js.pointer_event(
            target,
            event_type,
            PointerEventInit {
                client: (x, y),
                page: (x, y + self.scroll_offset),
                buttons,
                related,
                detail,
            },
        )
    }
}

/// The page-area point of a window position (`None` over the chrome).
pub(super) fn page_point(input: &input::WindowInput) -> Option<(f32, f32)> {
    input
        .mouse_position
        .filter(|&(_, y)| y >= CHROME_HEIGHT)
        .map(|(x, y)| (x, y - CHROME_HEIGHT))
}
