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
// The address bar and the dialogs' fields run the same machine without
// page events (`input::edit_line_ime`).

use crate::{
    chrome::{CHROME_HEIGHT, address_bar_rect_with},
    dom::NodeId,
    input::{ImeEvent, WindowInput},
    layout, view,
};

use super::{BrowserState, is_text_field};

/// What the shell should do with the input method this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ImeRequest {
    /// Something that takes typed text has focus (not a password field).
    pub allowed: bool,
    /// Where the text goes, in window coordinates (CSS px) — the IME puts
    /// its candidate window next to it.
    pub cursor: Option<layout::Rect>,
}

/// The composition in progress in a page text field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Composition {
    pub(super) node: NodeId,
    /// The composing text: the end of the field's value.
    pub(super) text: String,
}

impl BrowserState {
    /// Whether the input method should be on, and where (compat round 5
    /// 1e). The shell (`Frame::set_ime`) asks every frame.
    pub fn ime_request(&self) -> ImeRequest {
        if self.address_bar_focused {
            let rect =
                address_bar_rect_with(self.script_viewport.0, self.chrome_extras.accessory_width);
            return ImeRequest {
                allowed: true,
                cursor: Some(rect),
            };
        }
        if let Some(frame) = self.focused_frame() {
            return self.frame_ime_request(frame);
        }
        let Some(id) = self.focused_node_id() else {
            return ImeRequest {
                allowed: false,
                cursor: None,
            };
        };
        if !self.takes_composition(id) {
            return ImeRequest {
                allowed: false,
                cursor: None,
            };
        }
        let cursor = self.cached_view.as_ref().and_then(|cached| {
            let view = &cached.view;
            let caret = view::field_caret_rect(&view.layout_root, &view.transforms, id)?;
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
        }
    }

    /// A page field the IME composes into: a text field, not a password.
    fn takes_composition(&self, id: NodeId) -> bool {
        self.parsed_document
            .borrow()
            .element_data(id)
            .is_some_and(|e| {
                is_text_field(e)
                    && !e
                        .attributes
                        .get("type")
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("password"))
            })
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
        self.parsed_document
            .borrow()
            .element_data(id)
            .and_then(|e| e.attributes.get("value").cloned())
            .unwrap_or_default()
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
        let Some(element) = document.element_data_mut(id) else {
            return;
        };
        let mut value = element.attributes.get("value").cloned().unwrap_or_default();
        let keep = value.len().saturating_sub(composition.text.len());
        if value.is_char_boundary(keep) {
            value.truncate(keep);
        }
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
