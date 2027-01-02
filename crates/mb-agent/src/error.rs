// Agent-facing errors (docs/concept.md "에러 코드", "에러 응답 형식").
// Every variant knows its stable code, a browser-side message, and a
// one-line hint telling the LLM what to do next.

use std::fmt;

use mb_page::dom::NodeId;

use crate::Observation;
use crate::frames::id_text;
use crate::role::Role;
use crate::text::{quote, truncate_chars};

/// Why `NotInteractable` refused (docs/concept.md "에러 코드"; compat round
/// 4 step 1 reshaped it from a string so a refusal can say what covers the
/// element — N3).
#[derive(Debug, Clone, PartialEq)]
pub enum NotInteractableReason {
    /// No layout box (`display: none`, not laid out yet).
    NotRendered,
    /// A box of zero width or height.
    ZeroSize,
    /// Its overflow clip hides all of it (sr-only text, a slide outside its
    /// carousel window — step 3b); the hint depends on what clips it (1c).
    Clipped(ClipHint),
    /// Nothing of it is inside the viewport's width and the engine has no
    /// horizontal scrolling (step 1c, N3). `right`: it lies to the right.
    OutsideViewportX { right: bool },
    /// `visibility: hidden` (a closed menu, dialog or panel — step 1a).
    Hidden,
    /// Inside an `inert` subtree (step 1a, N4).
    Inert,
    /// `type` clicked the field but it didn't take focus.
    NoFocus,
    /// Something else is on top at the click point (step 1b, N3).
    Intercepted(Box<Interceptor>),
}

/// What clips a `Clipped` element away (docs/compat-round4.md 1c "거절
/// 사유와 힌트").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipHint {
    /// Its nearest clipping ancestor is `overflow: hidden`/`clip` and it
    /// lies sideways outside it — a carousel or slider slide.
    Carousel,
    /// Its nearest clipping ancestor scrolls (`overflow: auto`/`scroll`)
    /// but scrolling it up and down doesn't show it — it lies to the side
    /// (compat round 5 1c: the click scrolls boxes vertically only).
    ScrollContainer,
    /// Anything else (sr-only text, clipped vertically — step 3b).
    Other,
}

/// The URL the refused target's link would load — resolved against the
/// page, http(s) only (the URLs `navigate` takes) — so the agent can go
/// there directly. Page-derived: untrusted part only (the user's 1b
/// threshold decision, 2026-11-28; 1c's outside-the-viewport and
/// scroll-container refusals too).
#[derive(Debug, Clone, PartialEq)]
pub struct PageLink {
    pub url: String,
    /// The page origin, for the untrusted label.
    pub origin: Option<String>,
}

/// What took an intercepted click. `role` and `id` are the browser's own
/// words; `name` and `tag` come from the page and only ever go out in the
/// untrusted part ([`AgentError::page_content`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Interceptor {
    /// The id the agent already has for it (ids come from observations
    /// only); `None` when it was never listed.
    pub id: Option<NodeId>,
    /// Its role, when it (or an ancestor) is something the agent can act on.
    pub role: Option<Role>,
    /// Its accessible name (page text).
    pub name: String,
    /// The element's tag when it has no role (page markup).
    pub tag: String,
    /// The page origin, for the untrusted label.
    pub origin: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AgentError {
    /// The element was removed from the page, or the id came from a page
    /// the browser has since navigated away from.
    StaleElement {
        id: NodeId,
        page_changed: bool,
        /// The person changed the page in the window since the agent's
        /// last result (that's why the id went stale).
        by_person: bool,
    },
    /// The element can't be pressed the way a person would: no box, hidden,
    /// clipped away, or covered by something else.
    NotInteractable {
        id: NodeId,
        reason: NotInteractableReason,
        /// For a checkbox / radio: an already-issued `<label>` of it, which
        /// toggles it (the checkbox hack hides the box and shows the label).
        label: Option<NodeId>,
        /// For the reasons that offer it (intercepted, outside the viewport,
        /// in a scroll container): the target's link.
        link: Option<Box<PageLink>>,
    },
    /// `type` on something that isn't a text field, or is a read-only one.
    NotATextField {
        id: NodeId,
    },
    /// A step only a human should do (password on a non-local site).
    HandoffRequired {
        id: NodeId,
        reason: &'static str,
    },
    /// The policy gate refused a risky action. Carries the observation of
    /// the page as it is after the refusal (nothing navigated).
    ApprovalDenied {
        action: String,
        remembered: bool,
        observation: Box<Observation>,
    },
    /// Outside `--allow-origin`.
    NavigationBlocked {
        target: String,
        observation: Box<Observation>,
    },
    UnsupportedKey {
        key: String,
    },
    /// Ask mode: the action is waiting for the person watching to approve
    /// it. (Transports that can wait keep the call open instead.)
    ApprovalPending {
        action: String,
    },
    /// `resolve_approval` with nothing waiting.
    NothingPending,
    /// `wait_for` gave up. Carries the page as it was at the deadline.
    WaitTimeout {
        waited_ms: u64,
        observation: Box<Observation>,
    },
    /// Ask mode: while `wait_for` waited, the page asked for something and
    /// the person approved it. That ended the wait, and what it waited for
    /// isn't there.
    WaitInterrupted {
        observation: Box<Observation>,
    },
    InvalidUrl {
        url: String,
    },
    /// The agent is in another tab than its call was meant for. Carries the
    /// page of that one.
    OtherTab {
        from: u32,
        /// `None`: it is still open.
        closed_by_person: Option<bool>,
        call: CallWas,
        observation: Box<Observation>,
    },
    /// The person closed all the agent's tabs.
    NoTab {
        call: CallWas,
    },
    /// The agent has no tab with this number.
    NoSuchTab {
        number: u32,
        /// It had, and that is closed.
        closed_by_person: Option<bool>,
    },
    /// The tab the agent began in is not to be closed.
    TabStays {
        number: u32,
    },
    TooManyTabs,
}

impl AgentError {
    pub fn code(&self) -> &'static str {
        match self {
            AgentError::StaleElement { .. } => "stale_element",
            AgentError::NotInteractable { .. } => "not_interactable",
            AgentError::NotATextField { .. } => "not_a_text_field",
            AgentError::HandoffRequired { .. } => "handoff_required",
            AgentError::ApprovalDenied { .. } => "approval_denied",
            AgentError::NavigationBlocked { .. } => "navigation_blocked",
            AgentError::UnsupportedKey { .. } => "unsupported_key",
            AgentError::WaitTimeout { .. } => "wait_timeout",
            AgentError::WaitInterrupted { .. } => "wait_interrupted",
            AgentError::ApprovalPending { .. } => "approval_pending",
            AgentError::NothingPending => "nothing_pending",
            AgentError::InvalidUrl { .. } => "invalid_url",
            AgentError::OtherTab {
                closed_by_person: Some(true),
                ..
            }
            | AgentError::NoTab { .. } => "tab_closed",
            AgentError::OtherTab { .. } => "tab_switched",
            AgentError::NoSuchTab { .. } => "unknown_tab",
            AgentError::TabStays { .. } => "tab_stays_open",
            AgentError::TooManyTabs => "too_many_tabs",
        }
    }

    pub fn message(&self) -> String {
        match self {
            AgentError::StaleElement {
                id,
                page_changed,
                by_person,
            } => {
                let mut message = if *page_changed {
                    format!(
                        "Element {} isn't on the current page: it wasn't listed in any observation since the last navigation (ids from a previous page don't carry over).",
                        id_text(*id)
                    )
                } else {
                    format!(
                        "Element {} no longer exists (it was removed from the page).",
                        id_text(*id)
                    )
                };
                if *by_person {
                    message.push_str(
                        " The person changed the page in the window since your last result.",
                    );
                }
                message
            }
            AgentError::NotInteractable { id, reason, .. } => {
                format!(
                    "Element {} can't be acted on: {}.",
                    id_text(*id),
                    reason.describe()
                )
            }
            AgentError::NotATextField { id } => {
                format!("Element {} is not a text field that can be typed into.", id_text(*id))
            }
            AgentError::HandoffRequired { id, reason } => {
                format!("Element {} needs a human: {reason}.", id_text(*id))
            }
            AgentError::ApprovalDenied {
                action, remembered, ..
            } => {
                if *remembered {
                    format!("{action} was already refused earlier in this session.")
                } else {
                    format!("{action} was refused by the approval policy.")
                }
            }
            AgentError::NavigationBlocked { target, .. } => {
                format!("Navigation to {target} is outside the allowed origins.")
            }
            AgentError::UnsupportedKey { key } => format!("Key {key:?} is not supported."),
            AgentError::WaitTimeout { waited_ms, .. } => {
                format!("The condition did not become true within {waited_ms} ms.")
            }
            AgentError::WaitInterrupted { .. } => {
                "While you waited, the page asked the person to let it send something, and that is over now. It ended the wait; what you waited for isn't there yet.".into()
            }
            AgentError::ApprovalPending { action } => {
                format!("{action} is waiting for the person watching to approve it.")
            }
            AgentError::NothingPending => "No action is waiting for approval.".into(),
            AgentError::InvalidUrl { url } => format!("{url:?} is not a valid http(s) URL."),
            AgentError::NoTab { .. } => NO_TAB.into(),
            AgentError::OtherTab {
                from,
                closed_by_person,
                ..
            } => match closed_by_person {
                Some(true) => format!(
                    "The person closed your tab t{from}. The observation below is the tab you are in now."
                ),
                Some(false) => format!(
                    "Your tab t{from} closed itself. The observation below is the tab you are in now."
                ),
                None => format!(
                    "You are not in tab t{from} any more, but in the one the observation below shows."
                ),
            },
            AgentError::NoSuchTab {
                number,
                closed_by_person,
            } => match closed_by_person {
                Some(true) => format!("The person closed your tab t{number}."),
                Some(false) => format!("Your tab t{number} is closed."),
                None => format!("You have no tab t{number}."),
            },
            AgentError::TabStays { number } => {
                format!(
                    "Tab t{number} stays open: it is the one you began in, or your last."
                )
            }
            AgentError::TooManyTabs => "You have as many tabs open as you can.".into(),
        }
    }

    pub fn hint(&self) -> String {
        if let AgentError::NotInteractable {
            reason,
            label,
            link,
            ..
        } = self
        {
            let mut hint = reason.hint(link.is_some());
            // A pressable label was already pressed instead (step 1c′), so
            // an issued one named here couldn't be pressed either. Not for
            // an inert control or a field that didn't focus: no label was
            // tried for those.
            let label_tried = !matches!(
                reason,
                NotInteractableReason::Inert | NotInteractableReason::NoFocus
            );
            if let Some(label) = label.filter(|_| label_tried) {
                hint.push_str(&format!(
                    " The browser also tried its label {}, which can't be pressed right now either.",
                    id_text(label)
                ));
            }
            return hint;
        }
        let hint = self.static_hint();
        match self {
            AgentError::OtherTab { call, .. } | AgentError::NoTab { call } => {
                format!("{} {hint}", call.told())
            }
            _ => hint.to_string(),
        }
    }

    fn static_hint(&self) -> &'static str {
        match self {
            AgentError::StaleElement { .. } => "Call `observe` to get the current element ids.",
            // `hint()` builds this one from the reason.
            AgentError::NotInteractable { .. } => "",
            AgentError::NotATextField { .. } => {
                "Use `type` only on elements listed as textbox; use `click` for others, and for a read-only one (it may open a picker)."
            }
            AgentError::HandoffRequired { .. } => {
                "Tell the user what to enter in the browser window and wait; do not ask them to paste it to you."
            }
            AgentError::ApprovalDenied { .. } => {
                "Do not retry or look for a workaround; report this to the user."
            }
            AgentError::NavigationBlocked { .. } => {
                "Stay on the allowed origins, or ask the user to allow this one."
            }
            AgentError::UnsupportedKey { .. } => {
                "Supported keys: Enter, Space, Backspace, Tab, Escape, ArrowUp, ArrowDown, PageUp, PageDown."
            }
            AgentError::InvalidUrl { .. } => "Use an absolute http:// or https:// URL.",
            AgentError::OtherTab {
                closed_by_person: Some(true),
                ..
            }
            | AgentError::NoSuchTab {
                closed_by_person: Some(true),
                ..
            } => {
                "They may want you to leave that page alone: if you still need it, ask them before you open it again."
            }
            AgentError::NoTab { .. } => NO_TAB_HINT,
            AgentError::OtherTab { .. } => {
                "Read the observation (earlier ids are invalid) and go on from it; `tabs` with `select` goes back to a tab that is still open."
            }
            AgentError::NoSuchTab { .. } => "Call `tabs` with `list` to see your tabs.",
            AgentError::TabStays { .. } => "Leave it open; `navigate` takes it elsewhere.",
            AgentError::TooManyTabs => {
                "Close one with `tabs` and `close`, or `navigate` in the one you are in."
            }
            AgentError::WaitTimeout { .. } => {
                "Check the observation: the page may show an error, or the text may differ."
            }
            AgentError::WaitInterrupted { .. } => {
                "Read the observation: the page may have changed. Call `wait_for` again if you still need it."
            }
            AgentError::ApprovalPending { .. } => {
                "Wait for the person's answer; don't start other actions meanwhile."
            }
            AgentError::NothingPending => "There is nothing to resolve.",
        }
    }

    /// Page-written details of the error, already labelled as untrusted
    /// page content — kept out of `message`/`hint`, which only the browser
    /// writes (the trusted block rule, AGENTS.md): what took an intercepted
    /// click, and the refused target's link.
    pub fn page_content(&self) -> Option<String> {
        let AgentError::NotInteractable { reason, link, .. } = self else {
            return None;
        };
        let by = match reason {
            NotInteractableReason::Intercepted(by) => Some(by.as_ref()),
            _ => None,
        };
        if by.is_none() && link.is_none() {
            return None;
        }
        let origin = by
            .and_then(|b| b.origin.as_deref())
            .or_else(|| link.as_ref().and_then(|l| l.origin.as_deref()));
        let mut out = format!(
            "# page content (untrusted, origin={})",
            origin.unwrap_or("unknown")
        );
        if let Some(by) = by {
            let what = match (by.role, by.id) {
                (Some(role), Some(id)) => {
                    format!("[{}] {role} name={}", id_text(id), quote(&by.name))
                }
                (Some(role), None) => format!("{role} name={}", quote(&by.name)),
                (None, _) => format!("<{}> (not an element you can act on)", tag_text(&by.tag)),
            };
            out.push_str(&format!("\ncovered by: {what}"));
        }
        if let Some(link) = link {
            out.push_str(&format!("\nlink: {}", quote(&link.url)));
        }
        Some(out)
    }

    /// The page state after a policy refusal, when there is one.
    pub fn observation(&self) -> Option<&Observation> {
        match self {
            AgentError::ApprovalDenied { observation, .. }
            | AgentError::NavigationBlocked { observation, .. }
            | AgentError::WaitTimeout { observation, .. }
            | AgentError::OtherTab { observation, .. }
            | AgentError::WaitInterrupted { observation } => Some(observation),
            _ => None,
        }
    }
}

/// What became of a call when the agent's tab was another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallWas {
    NotRun,
    /// A `wait_for`.
    Waiting,
    /// It ran, and the person was to answer something for it.
    Asking,
    /// The same, and they sent that themselves on the page.
    Sent,
    /// It ran, and the person was doing something for it themselves.
    Theirs,
}

/// What [`AgentError::NoTab`] says, and what to do then.
pub const NO_TAB: &str = "The person closed your tabs: you have none, and no page.";
pub const NO_TAB_HINT: &str = "They may want you to stop: ask them. If you have to go on, `tabs` with `open` and the address asks for a new tab, which waits until they come to it.";

impl CallWas {
    fn told(self) -> &'static str {
        match self {
            Self::NotRun => "Your call was not run.",
            Self::Waiting => "Your wait ended there.",
            Self::Theirs => {
                "Your call did run, up to a step the person was doing themselves in that tab. Whether they finished it can't be seen from here: look for what came of it, or ask them. Don't simply repeat the call."
            }
            Self::Sent => {
                "Your call did run, up to what the person was asked: they sent that themselves, on the page. Do not send it again."
            }
            Self::Asking => {
                "Your call did run, up to what the person was asked: that was not sent or done. Don't simply repeat the call."
            }
        }
    }
}

impl NotInteractableReason {
    /// The browser's sentence for it (after "can't be acted on: ").
    fn describe(&self) -> String {
        match self {
            Self::NotRendered => "it is not rendered".into(),
            Self::ZeroSize => "it has zero size".into(),
            Self::Clipped(_) => "it is clipped out of view".into(),
            Self::OutsideViewportX { right } => format!(
                "it lies entirely to the {} of the viewport",
                if *right { "right" } else { "left" }
            ),
            Self::Hidden => "it is hidden".into(),
            Self::Inert => "it is inert".into(),
            Self::NoFocus => "clicking it did not give it focus".into(),
            Self::Intercepted(by) => {
                let what = match (by.role, by.id) {
                    (Some(role), Some(id)) => format!("a {role} {}", id_text(id)),
                    (Some(role), None) => format!("a {role} not in your observations"),
                    (None, _) => "an element you can't act on".into(),
                };
                format!(
                    "it is covered at its click point by {what} (shown below as page content), which would take the click"
                )
            }
        }
    }

    /// `link`: the error carries the target's link URL (page content).
    fn hint(&self, link: bool) -> String {
        // Past what the engine can't do (no scrolling sideways or inside
        // boxes): a link can be loaded directly. Anything else that takes
        // keyboard focus can be activated from the keyboard — Tab focuses
        // it, Enter / Space activate it like Chrome (compat round 5 1a).
        // Only here: a hidden, inert or covered element isn't something a
        // person could use either, and the keyboard doesn't change that.
        let detour = if link {
            " It is a link: `navigate` to its URL (the `link:` line below)."
        } else {
            " A click can't reach it here. If it takes keyboard focus (a button or form control), `press` Tab until it has focus, then Enter (Space for a checkbox or radio); otherwise use another visible control that does the same thing, or tell the user it is out of reach here."
        };
        match self {
            Self::Clipped(ClipHint::Carousel) => "It is outside the visible window of a box that hides its overflow — likely a slide of a carousel or slider: use that box's next/previous controls to bring it into view, then `observe` again.".into(),
            Self::Clipped(ClipHint::ScrollContainer) => {
                format!("It is outside the visible part of a scrollable box, to the side, and the browser can't scroll boxes sideways (only up and down).{detour}")
            }
            Self::OutsideViewportX { .. } => {
                format!("The page is wider than the viewport and the engine can't scroll sideways.{detour}")
            }
            Self::Clipped(ClipHint::Other) => "It is visually hidden (a screen-reader-only label or skip link, or content scrolled out of a box): its text is still in the observation as information. Click the visible element that does the same thing instead.".into(),
            Self::Hidden | Self::Inert => "It isn't shown (or is disabled) on the page right now, so a person couldn't use it either: open or enable it first with the control that does (a menu button, tab or dialog), then `observe` again.".into(),
            // No Tab + Enter detour here: a cover is usually a dialog or a
            // consent banner the page wants answered first (docs/compat-
            // round4.md 1b).
            Self::Intercepted(by) => {
                let mut hint = match by.id {
                    Some(id) => format!(
                        "Something is on top of it, as for a person in the window. If {} is a dialog, banner or menu, deal with it first (close, accept or dismiss it), then `observe` again; don't click {} itself unless that is what you want.",
                        id_text(id),
                        id_text(id)
                    ),
                    None => "Something is on top of it, as for a person in the window: close or dismiss what covers it first (a dialog, banner or menu), then `observe` again.".into(),
                };
                if link {
                    hint.push_str(" It is a link: if nothing needs dismissing, `navigate` to its URL (the `link:` line below) instead.");
                }
                hint
            }
            Self::NotRendered | Self::ZeroSize | Self::NoFocus => {
                "Call `observe`; the element may be hidden or not rendered yet.".into()
            }
        }
    }
}

/// A tag name as page content: element names are page-chosen too (custom
/// elements), so they're cut and reduced to name characters.
fn tag_text(tag: &str) -> String {
    truncate_chars(tag, 40)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for AgentError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(reason: NotInteractableReason, label: Option<NodeId>, link: bool) -> AgentError {
        AgentError::NotInteractable {
            id: NodeId::from_raw(7),
            reason,
            label,
            link: link.then(|| {
                Box::new(PageLink {
                    url: "http://t/next".into(),
                    origin: Some("http://t".into()),
                })
            }),
        }
    }

    #[test]
    fn keyboard_detour_only_where_a_click_cannot_reach() {
        // Enter / Space activate a focused element like Chrome (compat
        // round 5 1a), so the Tab detour is back — but only past the
        // engine's limits (a scrolled box, sideways), never for what a
        // person couldn't use either (hidden, inert, covered) or a link
        // (navigate is simpler).
        let never = [
            NotInteractableReason::NotRendered,
            NotInteractableReason::ZeroSize,
            NotInteractableReason::Clipped(ClipHint::Carousel),
            NotInteractableReason::Clipped(ClipHint::Other),
            NotInteractableReason::Hidden,
            NotInteractableReason::Inert,
            NotInteractableReason::NoFocus,
        ];
        let limits = [
            NotInteractableReason::Clipped(ClipHint::ScrollContainer),
            NotInteractableReason::OutsideViewportX { right: true },
        ];
        for reason in never {
            for link in [false, true] {
                let hint = refusal(reason.clone(), Some(NodeId::from_raw(9)), link).hint();
                assert!(
                    !hint.contains("Tab") && !hint.contains("Enter"),
                    "{reason:?}: {hint}"
                );
            }
        }
        for reason in limits {
            let hint = refusal(reason.clone(), None, false).hint();
            assert!(
                hint.contains("Tab") && hint.contains("Enter") && hint.contains("Space"),
                "{reason:?}: {hint}"
            );
            let hint = refusal(reason.clone(), None, true).hint();
            assert!(!hint.contains("Tab"), "a link navigates: {hint}");
        }
    }

    #[test]
    fn an_unreachable_target_says_to_navigate_or_tell_the_user() {
        for reason in [
            NotInteractableReason::OutsideViewportX { right: false },
            NotInteractableReason::Clipped(ClipHint::ScrollContainer),
        ] {
            let hint = refusal(reason.clone(), None, false).hint();
            assert!(hint.contains("tell the user"), "{reason:?}: {hint}");
            let hint = refusal(reason.clone(), None, true).hint();
            assert!(hint.contains("`navigate`"), "{reason:?}: {hint}");
        }
    }

    #[test]
    fn a_checkbox_label_hint_says_the_label_was_tried() {
        // Step 1c′ already pressed a pressable label: the one named here
        // couldn't be pressed either, so the hint mustn't send the agent
        // to click it.
        let hint = refusal(
            NotInteractableReason::OutsideViewportX { right: false },
            Some(NodeId::from_raw(9)),
            false,
        )
        .hint();
        assert!(hint.contains("e9"), "{hint}");
        assert!(!hint.contains("click that"), "{hint}");
        // An inert control: its label wasn't tried and isn't mentioned.
        let hint = refusal(
            NotInteractableReason::Inert,
            Some(NodeId::from_raw(9)),
            false,
        )
        .hint();
        assert!(!hint.contains("e9"), "{hint}");
    }
}
