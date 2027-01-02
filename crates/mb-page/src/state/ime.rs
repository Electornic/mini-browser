// A person's input method — Korean and the like (compat round 5 step 1e,
// docs/compat-round5.md "1e", D8).
//
// The shell turns the IME on (`Frame::set_ime`) when `ime_request` says a
// field that takes text has focus — the address bar or a page text field,
// never a password field (Chrome; and the OS candidate window would show
// it in the clear) — and hands its events over as
// `WindowInput::ime` (several per frame: a Korean key commits "안" and
// starts "ㄴ" at once).
//
// Page text field, Chrome's order: one `keydown` per frame's batch (key
// "Process", keyCode 229 — winit sends no key event while composing, so
// it is made here; an empty preedit with nothing composing is no key);
// the first composing text `compositionstart`; every change
// `compositionupdate` → `beforeinput` → `input` (`insertCompositionText`,
// `isComposing`) with the composing text **in the value** (replaced as it
// changes — what a search box's autocomplete reads), underlined when
// painted; a commit's last `input`, then `compositionend`. The
// composition is always the end of the value (this engine's caret is
// always at the end); a script that rewrites the value under it ends it.
//
// Enter (D8): an Enter that arrives while a composition is still open is
// the IME's — it ends the composition and submits nothing. A Korean IME
// commits and hands Enter on as its own key, which then submits (once).
// Typing or Backspace while composing end it first.
//
// What takes the text can change under a composition: back and forward put
// another address in the bar, a press or a script moves the focus, another
// page lands. The input method doesn't know: it commits what it had, or goes
// on with it, wherever the text goes now. So `TypedWith` follows what it has
// open and where, the shell starts it over (`ImeRequest::restart`), and what
// it still hands over of the old composition is dropped — that text is
// already where it was typed, or gone with it.
//
// The address bar and the dialogs' fields run the same machine without
// page events (`input::edit_line_ime`).

use crate::{
    chrome::{CHROME_HEIGHT, address_bar_rect_with},
    dom::NodeId,
    input::{ImeEvent, WindowInput},
    layout, view,
};

use super::BrowserState;
use super::editing::{has_type, is_editable, max_length};

/// What the shell should do with the input method this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ImeRequest {
    /// Something that takes typed text has focus (not a password field).
    pub allowed: bool,
    /// Where the text goes, in window coordinates (CSS px) — the IME puts
    /// its candidate window next to it.
    pub cursor: Option<layout::Rect>,
    /// What it was composing into is gone, or takes the text no more: start
    /// it over (`Frame::restart_ime`). Only [`BrowserState::take_ime_request`]
    /// says so.
    pub restart: bool,
}

/// What takes typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TypingPlace {
    AddressBar,
    /// An element of the document with this `document_generation`.
    Element(u64, NodeId),
}

/// What the input method has open, by its own events.
#[derive(Debug, Default)]
pub(super) struct TypedWith {
    /// The composing text.
    open: Option<String>,
    /// Where its events went.
    place: Option<TypingPlace>,
    /// The address bar let go of it.
    bar_left: bool,
    /// What was open where the text goes no more.
    left: Option<Left>,
    /// The shell is yet to start the input method over.
    restart: bool,
}

/// A composition whose place is gone: nothing more of it is to be taken.
#[derive(Debug)]
struct Left {
    text: String,
    /// The input method emptied it, as it does before it commits.
    emptied: bool,
}

impl TypedWith {
    /// `events` came, and typed text goes to `now`: how many of the first are
    /// still those of a composition that was left.
    fn take_events(&mut self, events: &[ImeEvent], now: Option<TypingPlace>) -> usize {
        let late = self.late_events(events);
        for event in &events[late..] {
            self.open = match event {
                ImeEvent::Preedit(text, _) if !text.is_empty() => Some(text.clone()),
                _ => None,
            };
            self.place = now;
        }
        late
    }

    /// What is open stays behind if typed text goes to `now` instead: whether
    /// it does.
    fn leave_unless_at(&mut self, now: Option<TypingPlace>) -> bool {
        let bar_left = std::mem::take(&mut self.bar_left);
        if !bar_left && self.place == now {
            return false;
        }
        let Some(text) = self.open.take() else {
            return false;
        };
        let emptied = false;
        self.left = Some(Left { text, emptied });
        self.restart = true;
        true
    }

    /// Until it is started over the input method goes on with what was left,
    /// and ends it with any text. After that it may only commit what it had.
    fn late_events(&mut self, events: &[ImeEvent]) -> usize {
        let mut late = 0;
        while let (Some(left), Some(event)) = (&mut self.left, events.get(late)) {
            let still = self.restart && !left.emptied;
            match event {
                ImeEvent::Preedit(text, _) if text.is_empty() => left.emptied = true,
                ImeEvent::Preedit(text, _) if still => left.text.clone_from(text),
                ImeEvent::Disabled => {}
                ImeEvent::Commit(text) if self.restart || *text == left.text => {
                    self.left = None;
                    self.restart = false;
                }
                // Another one.
                _ => {
                    self.left = None;
                    self.restart = false;
                    break;
                }
            }
            late += 1;
        }
        late
    }
}

/// The composition in progress in a page text field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Composition {
    pub(super) node: NodeId,
    /// The composing text: the end of the field's value.
    pub(super) text: String,
}

impl BrowserState {
    /// The frame's `ime` events are about to go where typed text goes now:
    /// `input` without those of a composition that was left (`None`: as it
    /// is).
    pub(super) fn take_typing(&mut self, input: &WindowInput) -> Option<WindowInput> {
        let now = self.leave_composition();
        let late = self.typed_with.take_events(&input.ime, now);
        (late > 0).then(|| {
            let mut input = input.clone();
            input.ime.drain(..late);
            input
        })
    }

    /// The frame is over, and may have taken the text elsewhere.
    pub(super) fn end_typing(&mut self) {
        self.leave_composition();
    }

    /// Where typed text goes now. A composition that is open elsewhere ends
    /// there, with the text it has: its field hears of it no more.
    fn leave_composition(&mut self) -> Option<TypingPlace> {
        let now = self.typing_place();
        if self.typed_with.leave_unless_at(now) {
            self.end_compositions();
            // For what its handlers did.
            self.frames.repaint = true;
        }
        now
    }

    pub(super) fn end_compositions(&mut self) {
        if let Some(node) = self.composition.as_ref().map(|c| c.node) {
            self.end_composition(node);
        }
        self.frames.end_compositions();
    }

    /// The address bar holds another address now, or all of it is selected:
    /// a composition in it is over.
    pub(super) fn end_address_composition(&mut self) {
        self.typed_with.bar_left |= self.address_composing > 0;
        self.address_composing = 0;
    }

    /// The address bar has what was typed in it back, the last `composing`
    /// bytes still being composed.
    pub(super) fn put_back_typed(&mut self, typed: String, composing: usize) {
        self.address_input = typed;
        self.address_composing = composing;
        self.typed_with.bar_left = false;
    }

    /// Take what is still of a composition that was left out of `input`, which
    /// goes to another tab.
    pub(super) fn drop_late_typing(&mut self, input: &mut WindowInput) {
        let late = self.typed_with.late_events(&input.ime);
        input.ime.drain(..late);
    }

    /// The page goes behind another tab: whoever changed it sees to the
    /// input method.
    pub(super) fn forget_typing(&mut self) {
        self.typed_with = TypedWith::default();
    }

    fn typing_place(&self) -> Option<TypingPlace> {
        if self.address_bar_focused {
            return Some(TypingPlace::AddressBar);
        }
        if let Some(frame) = self.focused_frame() {
            return self.frame_page(frame)?.typing_place();
        }
        let id = self.focused_element()?;
        Some(TypingPlace::Element(self.document_generation, id))
    }

    /// [`Self::ime_request`] for the window's frame, with `restart` said
    /// once.
    pub fn take_ime_request(&mut self) -> ImeRequest {
        ImeRequest {
            restart: std::mem::take(&mut self.typed_with.restart),
            ..self.ime_request()
        }
    }

    /// Whether the input method should be on, and where (compat round 5
    /// 1e). The shell (`Frame::set_ime`) asks every frame.
    pub fn ime_request(&self) -> ImeRequest {
        if self.address_bar_focused {
            let rect =
                address_bar_rect_with(self.script_viewport.0, self.chrome_extras.accessory_width);
            return ImeRequest {
                allowed: true,
                cursor: Some(rect),
                restart: false,
            };
        }
        if let Some(frame) = self.focused_frame() {
            return self.frame_ime_request(frame);
        }
        let Some(id) = self.focused_node_id() else {
            return ImeRequest::default();
        };
        if !self.takes_composition(id) {
            return ImeRequest::default();
        }
        let cursor = self.cached_view.as_ref().and_then(|cached| {
            let view = &cached.view;
            let caret = view::field_caret_rect(view, id)?;
            let (dx, dy) = self.frame_scroll().box_shift(&view.scrolls, id);
            Some(layout::Rect {
                x: caret.x - dx,
                y: caret.y - dy - self.scroll_offset + CHROME_HEIGHT,
                ..caret
            })
        });
        ImeRequest {
            allowed: true,
            cursor,
            restart: false,
        }
    }

    /// A page field the IME composes into: a text field, not a password.
    fn takes_composition(&self, id: NodeId) -> bool {
        self.parsed_document
            .borrow()
            .element_data(id)
            .is_some_and(|e| is_editable(e) && !has_type(e, "password"))
    }

    /// The frame's IME events into the focused page field `id` (see the
    /// module comment). Returns whether this frame's Enter belonged to the
    /// IME (it ended a composition — no keydown, no submit).
    pub(super) fn dispatch_ime(&mut self, id: NodeId, input: &WindowInput) -> bool {
        // A composition on another element, or whose text a script took
        // out of the value, is over.
        if let Some(composition) = &self.composition
            && (composition.node != id || !self.value_of(id).ends_with(&composition.text))
        {
            self.composition = None;
        }
        if !self.takes_composition(id) {
            self.composition = None;
            return false;
        }
        let open = self.composition.is_some();
        let is_key = input.ime.iter().any(|event| match event {
            ImeEvent::Preedit(text, _) => !text.is_empty() || open,
            ImeEvent::Commit(_) => true,
            ImeEvent::Disabled => false,
        });
        if is_key {
            self.js.ime_event(id, "keydown", "", open);
        }
        for event in &input.ime {
            match event {
                ImeEvent::Preedit(text, _) if text.is_empty() => {
                    if self.composition.is_some() {
                        self.replace_composition(id, "");
                        self.js.ime_event(id, "compositionupdate", "", true);
                        self.composition_input(id, "");
                        self.end_composition(id);
                    }
                }
                ImeEvent::Preedit(text, _) => {
                    self.start_composition(id);
                    self.replace_composition(id, text);
                    self.js.ime_event(id, "compositionupdate", text, true);
                    self.composition_input(id, text);
                }
                ImeEvent::Commit(text) => {
                    let started = self.composition.is_none();
                    self.start_composition(id);
                    let changed = self.composition.as_ref().is_some_and(|c| c.text != *text);
                    self.replace_composition(id, text);
                    if started || changed {
                        self.js.ime_event(id, "compositionupdate", text, true);
                    }
                    self.composition_input(id, text);
                    self.end_composition(id);
                }
                ImeEvent::Disabled => {
                    if self.composition.is_some() {
                        self.end_composition(id);
                    }
                }
            }
        }
        if self.composition.is_some() && input.enter_pressed {
            self.end_composition(id);
            return true;
        }
        if self.composition.is_some() && (!input.typed.is_empty() || input.backspace_pressed) {
            self.end_composition(id);
        }
        false
    }

    fn value_of(&self, id: NodeId) -> String {
        self.parsed_document.borrow().control_value(id)
    }

    fn start_composition(&mut self, id: NodeId) {
        if self.composition.is_none() {
            self.composition = Some(Composition {
                node: id,
                text: String::new(),
            });
            self.js.ime_event(id, "compositionstart", "", true);
        }
    }

    /// The composing text (the end of the value) becomes `text`.
    fn replace_composition(&mut self, id: NodeId, text: &str) {
        let Some(composition) = self.composition.as_mut() else {
            return;
        };
        let mut document = self.parsed_document.borrow_mut();
        let before = document.revision();
        let mut value = document.control_value(id);
        let Some(element) = document.element_data_mut(id) else {
            return;
        };
        let keep = value.len().saturating_sub(composition.text.len());
        if value.is_char_boundary(keep) {
            value.truncate(keep);
        }
        // What a field has no room for is not in it.
        let mut room = max_length(element).unwrap_or(usize::MAX);
        room = room.saturating_sub(value.encode_utf16().count());
        let fits = text.char_indices().find(|(_, ch)| {
            let left = room.checked_sub(ch.len_utf16());
            room = left.unwrap_or(room);
            left.is_none()
        });
        let text = &text[..fits.map_or(text.len(), |(at, _)| at)];
        value.push_str(text);
        let old = element.attributes.insert("value".into(), value);
        document.touch_attribute(id, "value", old.as_deref());
        drop(document);
        composition.text = text.to_string();
        self.focused_input_dirty = true;
        self.note_value_edit(id, before);
    }

    fn composition_input(&mut self, id: NodeId, text: &str) {
        self.js.ime_event(id, "beforeinput", text, true);
        self.js.ime_event(id, "input", text, true);
    }

    /// Text is being composed in this page or its address bar.
    pub(super) fn is_composing(&self) -> bool {
        self.address_composing > 0 || self.composition.is_some() || self.frames.composing()
    }

    pub(super) fn end_composition(&mut self, id: NodeId) {
        if let Some(composition) = self.composition.take() {
            self.js
                .ime_event(id, "compositionend", &composition.text, true);
        }
    }
}
