// Per-frame input dispatch and the geometry helpers the frame loop
// uses to translate raw `WindowInput` into BrowserState transitions:
// chrome clicks, address-bar focus, page scroll, and (when focus is in
// the document) per-key JS dispatch via dispatch_typed_keys.
//
// Hit-testing helpers (hovered_link / hovered_chrome_action) live here
// because they answer "what does this mouse position land on?" — the same
// question apply_input reaches for first. A click's link is not one of
// them: it follows the page hit test (compat round 4 step 1b-link).

use crate::{
    chrome::{
        CHROME_HEIGHT, ChromeAction, address_bar_rect_with, back_button_rect, forward_button_rect,
        menu_button_rect, refresh_button_rect,
    },
    input,
    view::{LinkTarget, point_in_clip, point_in_rect},
};

use super::editing::has_type;
use super::{
    BrowserState, keyboard_kind, page_step, pop_char_from_input_value, push_char_to_input_value,
};

impl BrowserState {
    /// `input` for the chrome and the keys, before the page's own turn. What
    /// that turn is to have instead, when some of it was for nobody here
    /// (`TypedWith`).
    pub fn apply_input(
        &mut self,
        input: &input::WindowInput,
        viewport_width: usize,
        viewport_height: usize,
    ) -> Option<input::WindowInput> {
        // Chrome buttons get first chance at a click so they do not fall through to page links.
        // (A frame's document has no chrome — no address bar to type into.)
        let has_chrome = !self.is_embedded();
        if input.focus_address_bar && has_chrome {
            self.end_address_composition();
            self.address_bar_focused = true;
            self.address_bar_selected = true;
        }

        if input.left_mouse_pressed && has_chrome {
            if let Some(action) = self.hovered_chrome_action(input, viewport_width) {
                match action {
                    ChromeAction::Back => self.go_back(),
                    ChromeAction::Forward => self.go_forward(),
                    ChromeAction::Refresh => self.reload_current(),
                    // The dropdown itself is not implemented yet, but acknowledging the click
                    // proves the hit region works and prevents the click from falling through
                    // to the page underneath.
                    ChromeAction::Menu => {
                        self.set_status("menu (todo)", crate::palette::Tone::Muted)
                    }
                }
                self.address_bar_focused = false;
                self.address_bar_selected = false;
                return self.take_typing(input);
            }

            if let Some((mouse_x, mouse_y)) = input.mouse_position {
                let address = address_bar_rect_with(
                    viewport_width as f32,
                    self.chrome_extras.accessory_width,
                );
                if point_in_rect(mouse_x, mouse_y, address) {
                    self.end_address_composition();
                    self.address_bar_focused = true;
                    self.address_bar_selected = true;
                } else {
                    self.address_bar_focused = false;
                    self.address_bar_selected = false;
                }
            }
        }

        // Keyboard text entry only edits the address bar when it is focused
        // — with the input method's composition (compat round 5 1e).
        if !self.address_bar_focused {
            self.address_composing = 0;
        }
        let taken = has_chrome.then(|| self.take_typing(input)).flatten();
        let input = taken.as_ref().unwrap_or(input);
        let mut keys_for = None;
        if self.address_bar_focused {
            if crate::input::edit_line_ime(
                &mut self.address_input,
                &mut self.address_bar_selected,
                &mut self.address_composing,
                input,
            ) {
                self.address_bar_selected = false;
                self.navigate();
                self.address_bar_focused = false;
            }
        } else if let Some(frame) = self.focused_frame() {
            // The frame's document types (`frames/input.rs`).
            keys_for = Some(frame);
        } else if let Some(focused_id) = self.key_target() {
            // Address bar didn't claim the keystrokes — fire JS keyboard
            // events on the focused page element, then (if not prevented
            // and the target is an <input>) apply the default text-edit
            // action. Anything else — focused link, focused div, no focus
            // at all — still gets the keydown/keyup events but skips the
            // default action; Enter is reserved for #7 (form submit) and
            // currently has no default action of its own.
            self.dispatch_typed_keys(focused_id, input);
        }

        if input.tab_pressed {
            // Tab leaves the address bar for the page, then walks it.
            self.address_bar_focused = false;
            self.address_bar_selected = false;
            self.tab(true);
        }

        if input.escape_pressed {
            if self.address_bar_focused {
                self.address_bar_focused = false;
                self.address_bar_selected = false;
            } else if keys_for.is_none() {
                let prevented = match self.key_target() {
                    Some(id) => self.js.dispatch_keyboard_event(id, "keydown", "Escape"),
                    None => false,
                };
                if !prevented {
                    self.set_focus(None, super::FocusCause::Keyboard);
                }
            }
        }

        self.frame_aim.keys = keys_for;

        if input.back_pressed {
            self.go_back();
        }

        if input.forward_pressed {
            self.go_forward();
        }

        // Scrolling is applied after navigation shortcuts so the restored page starts at offset 0.
        // A wheel scrolls the innermost scroll container under the pointer
        // that can still move, else the page (compat round 5 1c).
        let wheel = -input.scroll_y * super::scroll::PX_PER_WHEEL_TICK;
        if wheel != 0.0 && wheel.is_finite() && !self.wheel_element(input, wheel) {
            self.scroll_offset += wheel;
        }
        // The agent's exact moves (never a wheel).
        self.apply_scroll_moves(input);
        let page = page_step(viewport_height);
        for (pressed, step) in [
            (input.move_up, -24.0),
            (input.move_down, 24.0),
            (input.page_up_pressed, -page),
            (input.page_down_pressed, page),
        ] {
            // The focused frame's document first, while it can move.
            if pressed && !self.key_scrolls_frame(step) {
                self.scroll_offset += step;
            }
        }
        taken
    }

    /// Who hears a key: the focused element, else the page itself (`/` for
    /// its search, Escape for the picture it shows).
    fn key_target(&self) -> Option<crate::dom::NodeId> {
        self.focused_element()
            .or_else(|| self.parsed_document.borrow().body())
    }

    /// Whose the next key of the frame is, the last one having been `last`'s:
    /// what a handler focused meanwhile gets the ones after (a code typed into
    /// as many fields as it has digits). `None`: an agent typed them for
    /// another field, and they would go into a password.
    fn focus_for_next_key(&mut self, last: crate::dom::NodeId) -> Option<crate::dom::NodeId> {
        self.follow_script_focus();
        let now = self.key_target()?;
        let document = self.parsed_document.borrow();
        let secret = document
            .element_data(now)
            .is_some_and(|element| has_type(element, "password"));
        (now == last || !(self.input_from_agent && secret)).then_some(now)
    }

    // Per-key dispatch path (compat round 5 1a — Chrome's keyboard
    // contract, docs/compat-round5.md D3). Every key fires `keydown`; a
    // key that makes a character (and Enter) then `keypress` unless the
    // keydown was canceled; then the default action unless either was
    // canceled; then `keyup`.
    //   * a character: appended to a focused text field (`is_text_field`
    //     — tag and type, so a checkbox's `value` is never typed into).
    //     Space on a focused button, checkbox, radio, button-type input or
    //     `<summary>` activates it on keyup instead — unless keyup was
    //     canceled too.
    //   * Enter: a newline in a textarea; activation of a focused link,
    //     button, button-type input or `<summary>`; implicit submission
    //     from a text field, checkbox or radio (the form's default
    //     button, `__mb_implicit_submit`).
    // Keyboard activation's `click` has `detail` 0 and moves no focus.
    fn dispatch_typed_keys(&mut self, focused_id: crate::dom::NodeId, input: &input::WindowInput) {
        if input.typed.is_empty()
            && !input.backspace_pressed
            && !input.enter_pressed
            && input.ime.is_empty()
        {
            return;
        }
        // The input method first (compat round 5 1e): an Enter that ends a
        // composition is the IME's, not a key for the page.
        let enter_was_ime = self.dispatch_ime(focused_id, input);

        for ch in input.typed.chars() {
            let Some(focused_id) = self.focus_for_next_key(focused_id) else {
                return;
            };
            let keyboard = keyboard_kind(&self.parsed_document.borrow(), focused_id);
            // `event.key` for printable characters is the character itself
            // ("a", " ", "2"); we surface even control chars (rare in the
            // typed buffer) but the default action drops them.
            let key = ch.to_string();
            let mut prevented = self.js.dispatch_keyboard_event(focused_id, "keydown", &key);
            if !prevented && !ch.is_control() {
                prevented = self
                    .js
                    .dispatch_keyboard_event(focused_id, "keypress", &key);
            }
            let before = self.parsed_document.borrow().revision();
            if !prevented
                && !ch.is_control()
                && push_char_to_input_value(&self.parsed_document, focused_id, ch)
            {
                self.note_value_edit(focused_id, before);
                // Per spec, `input` fires after the value is updated and
                // before `keyup`. Bubbles, so handlers on ancestors see
                // it too. Only after a real mutation — control chars and
                // a non-text field leave the helper as a no-op and we skip
                // the event so observers don't see phantom changes.
                self.focused_input_dirty = true;
                self.js.dispatch_event(focused_id, "input");
            }
            let keyup_prevented = self.js.dispatch_keyboard_event(focused_id, "keyup", &key);
            if ch == ' ' && keyboard.space_activates && !prevented && !keyup_prevented {
                self.js.activate(focused_id, None, false);
            }
        }

        let Some(focused_id) = self.focus_for_next_key(focused_id) else {
            return;
        };
        if input.backspace_pressed {
            let prevented = self
                .js
                .dispatch_keyboard_event(focused_id, "keydown", "Backspace");
            let before = self.parsed_document.borrow().revision();
            if !prevented && pop_char_from_input_value(&self.parsed_document, focused_id) {
                self.note_value_edit(focused_id, before);
                // Backspace on an empty value reports no mutation, so we
                // skip the `input` event — real browsers do the same.
                self.focused_input_dirty = true;
                self.js.dispatch_event(focused_id, "input");
            }
            self.js
                .dispatch_keyboard_event(focused_id, "keyup", "Backspace");
        }

        let Some(focused_id) = self.focus_for_next_key(focused_id) else {
            return;
        };
        if input.enter_pressed && !enter_was_ime {
            let keyboard = keyboard_kind(&self.parsed_document.borrow(), focused_id);
            let mut prevented = self
                .js
                .dispatch_keyboard_event(focused_id, "keydown", "Enter");
            if !prevented {
                prevented = self
                    .js
                    .dispatch_keyboard_event(focused_id, "keypress", "Enter");
            }
            if !prevented {
                if keyboard.is_textarea {
                    let before = self.parsed_document.borrow().revision();
                    if push_char_to_input_value(&self.parsed_document, focused_id, '\n') {
                        self.note_value_edit(focused_id, before);
                        self.focused_input_dirty = true;
                        self.js.dispatch_event(focused_id, "input");
                    }
                } else if keyboard.enter_activates {
                    self.js.activate(focused_id, None, false);
                } else if keyboard.submits_implicitly {
                    self.js.implicit_submit(focused_id);
                }
            }
            self.js
                .dispatch_keyboard_event(focused_id, "keyup", "Enter");
        }
    }

    pub(super) fn show_caret(&self) -> bool {
        self.address_bar_focused && !self.address_bar_selected && self.caret_on()
    }

    pub(super) fn clamp_scroll(&mut self, viewport_height: usize, document_height: f32) {
        self.scroll_offset = clamped_scroll(self.scroll_offset, viewport_height, document_height);
    }

    pub(super) fn hovered_link<'a>(
        &self,
        input: &input::WindowInput,
        links: &'a [LinkTarget],
    ) -> Option<&'a LinkTarget> {
        let (mouse_x, mouse_y) = input.mouse_position?;
        if mouse_y < CHROME_HEIGHT {
            return None;
        }

        let document_y = mouse_y - CHROME_HEIGHT + self.scroll_offset;
        links
            .iter()
            .rev()
            // Only the visible part of a link is clickable (step 3b).
            .find(|link| {
                point_in_rect(mouse_x, document_y, link.rect)
                    && point_in_clip(mouse_x, document_y, link.clip)
            })
    }

    pub fn hovered_chrome_action(
        &self,
        input: &input::WindowInput,
        viewport_width: usize,
    ) -> Option<ChromeAction> {
        let (mouse_x, mouse_y) = input.mouse_position?;

        if point_in_rect(mouse_x, mouse_y, back_button_rect()) && self.can_go_back() {
            return Some(ChromeAction::Back);
        }
        if point_in_rect(mouse_x, mouse_y, forward_button_rect()) && self.can_go_forward() {
            return Some(ChromeAction::Forward);
        }
        // Refresh stays hover-able on the NTP too; the click handler decides whether
        // there is anything to reload, mirroring how Chrome shows an enabled button
        // but with a no-op effect when there is no current document.
        if point_in_rect(mouse_x, mouse_y, refresh_button_rect()) {
            return Some(ChromeAction::Refresh);
        }
        // The menu button always reports as hover-able even though its action is still a stub,
        // so the user gets visual feedback that the hit region is wired up.
        if point_in_rect(mouse_x, mouse_y, menu_button_rect(viewport_width as f32)) {
            return Some(ChromeAction::Menu);
        }

        None
    }
}

/// Where a scroll `offset` ends up after the frame's clamp: between the top
/// and the last page-full of `document_height`. `viewport_height` is the
/// window's (chrome included), as `display_list` gets it. The agent's reach
/// check (`mb_agent::reach`) uses this to predict where a click scrolls.
pub fn clamped_scroll(offset: f32, viewport_height: usize, document_height: f32) -> f32 {
    let visible_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0);
    let max_scroll = (document_height - visible_height).max(0.0);
    offset.clamp(0.0, max_scroll)
}
