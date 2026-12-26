// Input inside frames (docs/iframe.md, stage 2): the page routes, the
// frame's own `BrowserState` does the rest — the same hit test, pointer
// events, focus, typing and activation as the page (`run_frame`), in its
// own coordinates.
//
// - The pointer goes to the frame its hit test lands on (the topmost box,
//   so a cover over a frame takes the click). The page around it sees the
//   pointer on the `<iframe>` element and nothing of the press, as in
//   browsers. A press keeps its document until the release.
// - The keyboard goes to the frame that holds the page's focus: a press
//   inside gives it, Tab walks into and out of it.
// - A frame that was never touched has no page API (`without_page_api`);
//   the first input aimed at it installs one (`wake`). Its scripts and
//   `on…` attributes still never run.

use super::*;
use crate::{
    input::{ScrollMove, WindowInput},
    js,
    layout::Rect,
    state::FocusCause,
    view,
};

/// This frame's input for the frames of a page.
#[derive(Debug, Default)]
pub(in crate::state) struct Aim {
    /// The frame under the pointer (or the one a press began in).
    pub(in crate::state) pointer: Option<NodeId>,
    /// The frame with the keyboard, when it was given keys.
    pub(in crate::state) keys: Option<NodeId>,
}

/// Whether `input` is for what is where the pointer or the focus is.
pub(super) fn is_for_what_shows(input: &WindowInput) -> bool {
    input.left_mouse_pressed
        || input.middle_clicked
        || input.enter_pressed
        || input.backspace_pressed
        || input.tab_pressed
        || input.escape_pressed
        || !input.typed.is_empty()
        || !input.ime.is_empty()
}

impl BrowserState {
    /// A new agent action: its frames may wait `frame_patience` again.
    pub fn renew_frame_patience(&mut self) {
        self.frames.budget.waited.set(Duration::ZERO);
    }

    /// The document of the frame with `serial`, however deep.
    pub fn frame_by_serial(&self, serial: u32) -> Option<&BrowserState> {
        self.frames.by_node.values().find_map(|frame| {
            let page = frame.page.as_deref()?;
            if frame.serial == serial {
                return Some(page);
            }
            page.frame_by_serial(serial)
        })
    }

    /// The loads that are in land now, this page's and its frames', and not in
    /// the frame that would have taken them in.
    pub(in crate::state) fn land(&mut self) {
        self.sync_fonts();
        self.poll_pending_navigation();
        self.land_frames();
    }

    fn land_frames(&mut self) {
        // (Nobody waits here.)
        let agent = std::mem::replace(&mut self.input_from_agent, false);
        self.receive_frames();
        self.input_from_agent = agent;
        let pages = self.frames.by_node.values_mut();
        for page in pages.filter_map(|frame| frame.page.as_mut()) {
            page.land_frames();
        }
    }

    /// The serials of the documents in the frames the page shows, however deep.
    pub fn frame_serials(&self) -> BTreeSet<u32> {
        let shown = self.frames.by_node.values().filter(|frame| frame.shown);
        shown
            .filter_map(|frame| Some((frame.serial, frame.page.as_deref()?)))
            .flat_map(|(serial, page)| page.frame_serials().into_iter().chain([serial]))
            .collect()
    }

    /// Those of them at `point` of this window.
    pub fn frame_serials_at(&self, point: (f32, f32)) -> Vec<u32> {
        let mut serials = Vec::new();
        for (&node, frame) in &self.frames.by_node {
            if let Some(page) = self.shown_frame(node)
                && let Some(inside) = self.point_in_frame(node, point)
                && page.has_point(inside)
            {
                serials.push(frame.serial);
                serials.extend(page.frame_serials_at(inside));
            }
        }
        serials
    }

    /// What the keys go to: the serial of the document (0: this one) and the
    /// element in it.
    pub fn focus_at(&self) -> (u32, Option<NodeId>) {
        let inner = self.focused_frame().and_then(|node| {
            let frame = self.frames.by_node.get(&node)?;
            let (serial, focus) = frame.page.as_deref()?.focus_at();
            Some((if serial == 0 { frame.serial } else { serial }, focus))
        });
        inner.unwrap_or((0, self.focused_element()))
    }

    /// Whether a point of this window (chrome included) is on the page.
    fn has_point(&self, (x, y): (f32, f32)) -> bool {
        let (width, height) = self.script_viewport;
        let y = y - CHROME_HEIGHT;
        x >= 0.0 && x < width && y >= 0.0 && y < height
    }

    /// Whether the page shows the frame with `serial`, and every frame
    /// around it.
    pub fn shows_frame(&self, serial: u32) -> bool {
        let mut shown = self.frames.by_node.values().filter(|frame| frame.shown);
        shown.any(|frame| {
            let page = frame.page.as_deref();
            page.is_some_and(|page| frame.serial == serial || page.shows_frame(serial))
        })
    }

    /// The `<iframe>` of the frame with `serial`, and the serial of the
    /// document that holds it (0 = this one, the page).
    pub fn frame_owner(&self, serial: u32) -> Option<(u32, NodeId)> {
        self.frames.by_node.iter().find_map(|(&node, frame)| {
            let page = frame.page.as_deref()?;
            if frame.serial == serial {
                return Some((0, node));
            }
            let (owner, node) = page.frame_owner(serial)?;
            let owner = if owner == 0 { frame.serial } else { owner };
            Some((owner, node))
        })
    }

    /// A point of this window (chrome included) in frame `node`'s window.
    pub fn point_in_frame(&self, node: NodeId, (x, y): (f32, f32)) -> Option<(f32, f32)> {
        let matrix = self.frame_matrix(node)?;
        let (x, y) = matrix
            .inverse()
            .apply_point(x, y - CHROME_HEIGHT + self.scroll_offset);
        Some((x, y + CHROME_HEIGHT))
    }

    /// The loaded frame of `<iframe>` `node`, if the page shows it.
    fn shown_frame(&self, node: NodeId) -> Option<&BrowserState> {
        let frame = self.frames.by_node.get(&node).filter(|f| f.shown)?;
        frame.page.as_deref()
    }

    /// Whether input can go to frame `node`: loaded, and shown.
    pub(in crate::state) fn takes_input(&self, node: NodeId) -> bool {
        self.shown_frame(node).is_some()
    }

    /// The frame that has this page's focus.
    pub(in crate::state) fn focused_frame(&self) -> Option<NodeId> {
        self.focused_element().filter(|&id| self.takes_input(id))
    }

    /// The frame this frame's pointer belongs to: where a press began, else
    /// what `hit` is — inside its viewport, not on its border or padding.
    pub(in crate::state) fn aimed_frame(
        &self,
        hit: Option<NodeId>,
        point: Option<(f32, f32)>,
    ) -> Option<NodeId> {
        let pressed = self.frames.by_node.keys().find(|&&node| {
            self.shown_frame(node)
                .is_some_and(BrowserState::holds_press)
        });
        if let Some(&node) = pressed {
            return Some(node);
        }
        if self.pointer_pressed() {
            return None;
        }
        let node = hit.filter(|&id| self.takes_input(id))?;
        let point = self.point_in_frame(node, point?)?;
        self.shown_frame(node)?.has_point(point).then_some(node)
    }

    /// The page stopped showing this frame: a press in it is over.
    pub(super) fn let_go(&mut self) {
        self.drop_press();
        for frame in self.frames.by_node.values_mut() {
            if let Some(page) = frame.page.as_mut() {
                page.let_go();
            }
        }
    }

    /// A press began in this page or a frame of it and isn't over.
    fn holds_press(&self) -> bool {
        self.pointer_pressed()
            || self
                .frames
                .by_node
                .values()
                .any(|f| f.page.as_deref().is_some_and(BrowserState::holds_press))
    }

    /// What of `input` frame `node` gets, in its own window coordinates.
    pub(super) fn frame_input(&self, node: NodeId, input: &WindowInput) -> WindowInput {
        let mut own = WindowInput {
            from_agent: input.from_agent,
            ..WindowInput::default()
        };
        if self.frame_aim.pointer == Some(node) {
            own.mouse_position = input
                .mouse_position
                .and_then(|point| self.point_in_frame(node, point));
            own.left_mouse_pressed = input.left_mouse_pressed && own.mouse_position.is_some();
            own.left_mouse_held = input.left_mouse_held;
            own.middle_clicked = input.middle_clicked && own.mouse_position.is_some();
            own.command_held = input.command_held;
        }
        if self.frame_aim.keys == Some(node) {
            own.typed = input.typed.clone();
            own.enter_pressed = input.enter_pressed;
            own.backspace_pressed = input.backspace_pressed;
            own.escape_pressed = input.escape_pressed;
            own.ime = input.ime.clone();
            // (Tab is `tab` — it may leave the frame.)
        }
        own
    }

    /// Whether frame `node` has to take part in this frame's input: the
    /// pointer or the keyboard is on it, or was (it must see them leave).
    pub(super) fn frame_wants_input(&self, node: NodeId) -> bool {
        self.frame_aim.pointer == Some(node)
            || self.frame_aim.keys == Some(node)
            || self.frame_page(node).is_some_and(|page| page.awake)
    }

    /// Give this frame's document the page API its runtime was built
    /// without: the default actions of clicks and keys (links, forms,
    /// checkboxes, labels, `<details>`) live there.
    pub(super) fn wake(&mut self) {
        if std::mem::replace(&mut self.awake, true) {
            return;
        }
        let js = js::JsRuntime::with_session(
            self.parsed_document.clone(),
            &self.js_options,
            self.session.cookies(self.owner),
        );
        js.start_viewport(self.script_viewport.0, self.script_viewport.1);
        js.set_page_css(&self.stylesheet);
        if let Some(url) = &self.current_url {
            js.set_location_url(url.to_string());
        }
        js.install_link_sheets(&self.link_sheets);
        js.set_wait_for_downloads(false);
        js.set_wake(self.session.wake().forward());
        js.adopt_images(&self.js);
        self.js = js;
    }

    /// Tab: the next focusable element, through the frames. With `wrap`
    /// (the page) the walk starts over at the end; without (a frame), focus
    /// leaves: false.
    pub(in crate::state) fn tab(&mut self, wrap: bool) -> bool {
        if let Some(frame) = self.focused_frame() {
            if self.tab_in_frame(frame) {
                return true;
            }
        } else if let Some(id) = self.focused_element()
            && self.js.dispatch_keyboard_event(id, "keydown", "Tab")
        {
            return true;
        }
        let moved = self.focus_next(wrap);
        if moved && let Some(frame) = self.focused_frame() {
            self.tab_in_frame(frame);
        }
        moved
    }

    fn tab_in_frame(&mut self, node: NodeId) -> bool {
        let Some(page) = self
            .frames
            .by_node
            .get_mut(&node)
            .and_then(|frame| frame.page.as_mut())
        else {
            return false;
        };
        page.wake();
        let moved = page.tab(false);
        if !moved {
            page.set_focus(None, FocusCause::Keyboard);
        }
        moved
    }

    /// The page's focus went elsewhere: so did its frames'.
    pub(super) fn blur_other_frames(&mut self) {
        let focused = self.focused_element();
        for (&node, frame) in &mut self.frames.by_node {
            if Some(node) != focused
                && let Some(page) = frame.page.as_mut()
                && page.focused_element().is_some()
            {
                page.set_focus(None, FocusCause::Pointer);
                page.blur_other_frames();
            }
        }
    }

    /// A scrolling key while a frame has focus: its document moves by
    /// `step`, at most its own height less a line. False: none does.
    pub(in crate::state) fn key_scrolls_frame(&mut self, step: f32) -> bool {
        let Some(node) = self.focused_frame() else {
            return false;
        };
        let Some(page) = self
            .frames
            .by_node
            .get_mut(&node)
            .and_then(|frame| frame.page.as_mut())
        else {
            return false;
        };
        if page.key_scrolls_frame(step) {
            return true;
        }
        let most = (page.script_viewport.1 - 24.0).max(24.0);
        let y = page.scroll_offset + step.clamp(-most, most);
        self.scroll_frame_to(node, y)
    }

    /// A wheel over frame `node`: its innermost container or document that
    /// can still move. False: the page around it scrolls.
    pub(in crate::state) fn wheel_frame(
        &mut self,
        node: NodeId,
        input: &WindowInput,
        delta: f32,
    ) -> bool {
        let point = input
            .mouse_position
            .and_then(|point| self.point_in_frame(node, point));
        let inner = WindowInput {
            mouse_position: point,
            ..WindowInput::default()
        };
        let Some(y) = self
            .frames
            .by_node
            .get_mut(&node)
            .and_then(|frame| frame.page.as_mut())
            .map(|page| (page.wheel_element(&inner, delta), page.scroll_offset))
        else {
            return false;
        };
        match y {
            (true, _) => true,
            (false, y) => self.scroll_frame_to(node, y + delta),
        }
    }

    /// The agent's exact scroll moves inside the frame with
    /// `step.frame`'s serial.
    pub(in crate::state) fn scroll_in_frame(&mut self, step: &ScrollMove) -> bool {
        for (&node, frame) in &mut self.frames.by_node {
            let Some(page) = frame.page.as_mut() else {
                continue;
            };
            if frame.serial == step.frame {
                match step.target {
                    crate::input::ScrollMoveTarget::Viewport => {
                        self.scroll_frame_to(node, step.y);
                    }
                    crate::input::ScrollMoveTarget::Box(_) => page.apply_scroll_move(step),
                }
                return true;
            }
            if page.scroll_in_frame(step) {
                return true;
            }
        }
        false
    }

    /// The caret of the focused frame's field, for the input method
    /// (window coordinates).
    pub(in crate::state) fn frame_ime_request(&self, node: NodeId) -> super::super::ImeRequest {
        let Some(page) = self.frame_page(node) else {
            return super::super::ImeRequest {
                allowed: false,
                cursor: None,
            };
        };
        let mut request = page.ime_request();
        request.cursor = request.cursor.zip(self.frame_matrix(node)).map(|(at, m)| {
            let inside = Rect {
                y: at.y - CHROME_HEIGHT,
                ..at
            };
            let there = view::transformed_bounds(inside, m);
            Rect {
                y: there.y - self.scroll_offset + CHROME_HEIGHT,
                ..there
            }
        });
        request
    }
}
