// `WindowInput` is the per-frame input snapshot mb-render and mb-page read.
// The winit driver lives in `mb-shell::window`; this module just owns the
// shape so rendering and the page can speak it without depending on winit.

#[derive(Debug, Clone, Default)]
pub struct WindowInput {
    pub typed: String,
    pub enter_pressed: bool,
    pub backspace_pressed: bool,
    pub focus_address_bar: bool,
    pub back_pressed: bool,
    pub forward_pressed: bool,
    pub scroll_y: f32,
    pub move_up: bool,
    pub move_down: bool,
    pub page_up_pressed: bool,
    pub page_down_pressed: bool,
    pub mouse_position: Option<(f32, f32)>,
    // `left_mouse_pressed` is the *edge* (true only on the frame the button
    // transitions from up to down). `left_mouse_held` is the *level*, which is
    // what `:active` needs.
    pub left_mouse_pressed: bool,
    pub left_mouse_held: bool,
    /// Tab: move page focus to the next focusable element.
    pub tab_pressed: bool,
    /// Escape: drop focus (address bar or page element).
    pub escape_pressed: bool,
    /// Provenance: this frame's input was synthesised by an agent, not
    /// typed or clicked by a person. The runtime's policy gate judges only
    /// agent-originated actions (docs/concept.md "정책 게이트").
    pub from_agent: bool,
    /// Exact scroll moves (compat round 5 1c — the agent's way to scroll,
    /// never a person's): the whole plan of a click / `hover` / `type` /
    /// `scroll`, applied in one frame so no rAF or timer runs between its
    /// steps. Not a wheel: the pointer doesn't move and no inner box takes
    /// it. Each offset is clamped by the engine like any scroll. Ignored
    /// unless `scroll_moves_generation` is the document's generation (the
    /// node ids belong to one document).
    pub scroll_moves: Vec<ScrollMove>,
    pub scroll_moves_generation: u64,
    /// The input method's events this frame, in order (compat round 5 1e,
    /// D8 — a person's Korean etc.). Several can come in one frame (a
    /// Korean key: `Commit("안")` then `Preedit("ㄴ")`), so a list.
    pub ime: Vec<ImeEvent>,
    /// A shortcut for the window's tabs. It comes before the rest of this
    /// input, which is the then front tab's (`mb-page`'s `Tabs::route`; a
    /// page doesn't read it).
    pub tab_key: Option<TabKey>,
    /// Cmd (Ctrl but on macOS) is down: a link clicked opens in a tab behind.
    pub command_held: bool,
    /// The middle button went down and up here.
    pub middle_clicked: bool,
    /// When the first press or key of this came, or before: from when the
    /// person had the picture before them that they answered with it. (The
    /// system hands over what came during a frame only after it.) `None`: now.
    pub came: Option<std::time::Instant>,
}

/// The tab shortcuts (docs/tabs.md "열기·닫기·바꾸기").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKey {
    New,
    Close,
    /// Cmd+1–8: the tab in that place, from 1.
    Nth(usize),
    /// Cmd+9: the last tab, however many there are.
    Last,
    Next,
    Previous,
}

/// One input-method event (winit's `Ime`, minus `Enabled`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// The text being composed (replaces the previous one; empty = the
    /// composition was emptied) and the IME's cursor inside it, in bytes.
    Preedit(String, Option<(usize, usize)>),
    /// Finished text: replaces the composition and ends it.
    Commit(String),
    /// The input method was turned off (keeps what was composed).
    Disabled,
}

/// One step of a [`WindowInput::scroll_moves`] plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMove {
    /// The document: 0 = the page, else the serial of the `<iframe>`
    /// document `target` is in (`BrowserState::frame_by_serial`).
    pub frame: u32,
    pub target: ScrollMoveTarget,
    /// The new `scrollTop` (page: the page's scroll offset).
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollMoveTarget {
    /// The document itself (the page's or the frame's viewport).
    Viewport,
    /// A scroll container.
    Box(crate::dom::NodeId),
}

/// One frame of single-line text editing, the way the address bar takes
/// typed text: printable characters append (replacing the text when it is
/// all selected), Backspace deletes the last character (or the selection).
/// Control characters winit lets through are dropped. Returns whether
/// Enter was pressed — what it means is the caller's.
pub fn edit_line(text: &mut String, selected: &mut bool, input: &WindowInput) -> bool {
    let mut composing = 0;
    edit_line_ime(text, selected, &mut composing, input)
}

/// [`edit_line`] with the input method (compat round 5 1e, D8 — the
/// address bar and the dialogs' fields; no page events). `composing` is
/// how many bytes at the end of `text` are the composition in progress:
/// each `Preedit` replaces them (shown in the field as it is typed), a
/// `Commit` replaces them with the final text and ends the composition,
/// `Disabled` keeps them. Typing, Backspace or Enter while composing end
/// it first; an Enter that arrives while still composing is the IME's
/// (it ends the composition, `false` — no navigation). A Korean IME
/// commits first and hands Enter on separately, so that Enter counts.
pub fn edit_line_ime(
    text: &mut String,
    selected: &mut bool,
    composing: &mut usize,
    input: &WindowInput,
) -> bool {
    for event in &input.ime {
        match event {
            ImeEvent::Preedit(new, _) => {
                drop_composition(text, composing);
                if *selected && !new.is_empty() {
                    text.clear();
                    *selected = false;
                }
                text.push_str(new);
                *composing = new.len();
            }
            ImeEvent::Commit(new) => {
                drop_composition(text, composing);
                if *selected {
                    text.clear();
                    *selected = false;
                }
                text.push_str(new);
            }
            ImeEvent::Disabled => *composing = 0,
        }
    }
    if *composing > 0 && input.enter_pressed {
        *composing = 0;
        return false;
    }
    if *composing > 0 && (!input.typed.is_empty() || input.backspace_pressed) {
        *composing = 0;
    }
    for ch in input.typed.chars() {
        if !ch.is_control() {
            if *selected {
                text.clear();
                *selected = false;
            }
            text.push(ch);
        }
    }
    if input.backspace_pressed {
        if *selected {
            text.clear();
            *selected = false;
        } else {
            text.pop();
        }
    }
    input.enter_pressed
}

/// Take the composition (the last `composing` bytes) off `text`.
fn drop_composition(text: &mut String, composing: &mut usize) {
    let keep = text.len().saturating_sub(*composing);
    if text.is_char_boundary(keep) {
        text.truncate(keep);
    }
    *composing = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_line_appends_replaces_a_selection_and_backspaces() {
        let mut text = "old".to_string();
        let mut selected = true;
        let typed = WindowInput {
            typed: "a\u{7}b".into(),
            ..WindowInput::default()
        };
        assert!(!edit_line(&mut text, &mut selected, &typed));
        assert_eq!((text.as_str(), selected), ("ab", false));
        let back = WindowInput {
            backspace_pressed: true,
            enter_pressed: true,
            ..WindowInput::default()
        };
        assert!(edit_line(&mut text, &mut selected, &back));
        assert_eq!(text, "a");
    }
}
