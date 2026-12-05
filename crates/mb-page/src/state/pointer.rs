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
// Only the page area: the chrome's buttons act on the press, in
// `apply_input`, as before. The pointer state belongs to one document —
// `document_generation` changes drop it (NodeIds are per document).

use crate::{
    chrome::CHROME_HEIGHT,
    dom::{self, NodeId, NodeType},
    input,
    js::PointerEventInit,
};

use super::{BrowserState, FocusCause, dom_path_for_node};

#[derive(Debug, Default)]
pub(super) struct PointerState {
    /// The element under the pointer at the end of the last frame.
    target: Option<NodeId>,
    /// The page-area point (viewport coordinates) it was at.
    position: Option<(f32, f32)>,
    press: Option<Press>,
    generation: u64,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    target: NodeId,
    from_agent: bool,
    /// `pointerdown` was canceled: no mouse twins until the release.
    mouse_suppressed: bool,
}

/// The element a hit node stands for (a text node's parent).
fn element_of(document: &dom::Document, id: NodeId) -> Option<NodeId> {
    let mut cur = Some(id);
    while let Some(node_id) = cur {
        let node = document.get(node_id)?;
        match &node.node_type {
            NodeType::Element(_) => return Some(node_id),
            NodeType::Text(_) => cur = node.parent,
        }
    }
    None
}

/// `id` and its ancestors, innermost first (elements only).
fn chain(document: &dom::Document, id: NodeId) -> Vec<NodeId> {
    std::iter::successors(Some(id), |&n| document.get(n)?.parent)
        .filter(|&n| document.element_data(n).is_some())
        .collect()
}

fn common_ancestor(document: &dom::Document, a: NodeId, b: NodeId) -> Option<NodeId> {
    let of_b = chain(document, b);
    chain(document, a).into_iter().find(|n| of_b.contains(n))
}

impl BrowserState {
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
        if let (Some(new), Some(p)) = (target, point)
            && self.pointer.position != Some(p)
        {
            self.fire_pair(new, "move", p, buttons, None, suppressed);
        }
        self.pointer.target = target;
        self.pointer.position = point;

        // 4. Press.
        if input.left_mouse_pressed {
            match (target, point) {
                (Some(pressed), Some(p)) => {
                    let down = self.fire_pointer(pressed, "pointerdown", p, 1, None);
                    let mouse_suppressed = !down;
                    let focus =
                        mouse_suppressed || self.fire_pointer(pressed, "mousedown", p, 1, None);
                    if focus {
                        // The hit's DOM path now (a handler may have moved
                        // it), else the layout path.
                        let path = hit
                            .and_then(|id| dom_path_for_node(&self.parsed_document.borrow(), id))
                            .or(hit_path);
                        self.set_focus_path(path, FocusCause::Pointer);
                    }
                    self.pointer.press = Some(Press {
                        target: pressed,
                        from_agent: input.from_agent,
                        mouse_suppressed,
                    });
                }
                // A press outside the page (the chrome, the address bar)
                // takes focus off the page.
                _ => self.set_focus_path(None, FocusCause::Pointer),
            }
        }

        // 5. Release (the same frame as the press when the input says the
        // button is already up again).
        if !input.left_mouse_held
            && let Some(press) = self.pointer.press.take()
        {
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
                    self.js.activate(click, Some(p));
                }
            }
        }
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
