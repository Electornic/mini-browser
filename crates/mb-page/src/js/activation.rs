// Activation (compat round 5 step 1a — docs/compat-round5.md "1a", D3).
//
// One function runs a click's default action for every way of clicking:
// a mouse click, keyboard activation (Enter / Space), `el.click()`, a
// `<label>` forwarding its click, implicit form submission. It is JS
// (`__mb_activate` below) because `el.click()` runs inside a script call,
// where Rust can't take the runtime again (rquickjs locks it with a
// `RefCell` — re-entering panics) — so the synchronous part lives where
// both callers can reach it, and Rust calls it with `context.with`.
//
// The synchronous part, in HTML's order:
// 1. The activation target: from the clicked element up, the first one
//    whose default action handles the click (Blink's default event
//    handlers bubble the same way — a `type=button` inside a link lets the
//    link navigate). Interactive form fields stop the walk.
// 2. Legacy pre-activation: a checkbox flips, a radio is checked (the
//    previously checked radio of its group remembered).
// 3. `click` is dispatched (trusted unless `el.click()`; keyboard ones have
//    `detail` 0 and coordinates 0).
// 4. Canceled: the checkbox / radio goes back. Otherwise `input` +
//    `change` for a changed checkbox / radio, or the target's action:
//    a link or a submit queues a navigation / submission (below), a
//    `popovertarget` button opens its popover, a `<summary>` toggles its
//    `<details>`, a `<label>` clicks its control.
//
// Navigations and submissions only go into a queue here
// (`__mb_act_queue`); `BrowserState` drains it once per frame and through
// the policy gate (`drain_activation_queue`). Each entry remembers whether
// it was queued while a person's input event was being dispatched — the
// only case it counts as the person's (a page timer's `a.click()` during a
// person's frame is not the person's: 1a(b)).
//
// The DOM questions (which element, which form, which button) are flat
// Rust hooks that only borrow the document; the boot takes and deletes
// them (AGENTS.md: bootstrap shims don't read what the page can change).
//
// `<details>` (D3): a change to a details' `open` attribute — from the
// summary, `.open =`, `setAttribute` — is recorded by the attribute hooks
// (`element.rs`) and fired as one `toggle` per element in a later task
// (`JsRuntime::fire_details_toggles`, from `drain_pending_jobs`); several
// changes in one task coalesce, keeping the first old state.

use super::util::Text;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::timers::ClockSource;
use super::windows::{Promised, SharedOwnWindow, WindowAction};
use crate::dom::{Document, NodeId, NodeType};

/// What an activation asks the browser to do after the script returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationAction {
    /// Follow a link: its `href` and `target` as they were then (a script
    /// may put them back right after its `click()`).
    Navigate { href: String, target: String },
    /// Submit this `<form>`. `submitter`: the button that submitted it
    /// (its name / value join the data, its `formaction` / `formmethod`
    /// win). `target`: `None` fires `submit` first, whose handlers may still
    /// change it. As it was for `form.submit()` (HTML: no event, no
    /// validation) and for `requestSubmit()`, which fired its own event
    /// inside the call (compat round 7 1a).
    Submit {
        form: NodeId,
        submitter: Option<NodeId>,
        target: Option<String>,
    },
    /// `el.focus()` (compat round 6 2d): move page focus here if the
    /// element can take it — after the script returns, like the rest of
    /// this queue, so the `focus` / `blur` events fire then, not inside
    /// the call (an approximation; Chrome fires them synchronously).
    Focus(NodeId),
    /// `el.blur()`: drop page focus if this element has it.
    Blur(NodeId),
    /// `window.open` and what a page does with what that gave it.
    Window(WindowAction),
}

/// How a queued action may open a tab (docs/tabs.md "살아 있는 누름").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Opening {
    /// The person's (or agent's) own click or key on it.
    pub trusted: bool,
    /// It may: the click on the link itself, or a script with a press that
    /// is still good.
    pub allowed: bool,
    /// It is for a frame or window there was: with that gone, for none.
    pub elsewhere: bool,
    /// There was a press lately: what opens comes to the front.
    pub live: bool,
    /// Cmd+click, the middle button: a tab behind, whatever `target` says.
    pub behind: bool,
    /// `rel`: `Some(true)` with `opener`, `Some(false)` with `noopener`.
    pub opener: Option<bool>,
    /// The window a script's `submit()` or `click()` made for its name:
    /// `window.open` finds it from then on.
    pub window: Option<Promised>,
    /// The form that is sent, and the document it is in.
    pub form: Option<(u64, NodeId)>,
}

/// A queued [`ActivationAction`] and whether a person's input caused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedAction {
    pub action: ActivationAction,
    pub from_person: bool,
    pub opening: Opening,
}

pub(super) type ActionQueue = Rc<RefCell<Vec<QueuedAction>>>;

/// `<details>` whose `open` changed since the last flush: (node, was open).
pub(super) type DetailsToggles = Rc<RefCell<Vec<(u32, bool)>>>;

/// Most queued actions kept per drain — a page clicking links in a loop
/// can't grow the queue without end (Robustness 2).
pub(crate) const MAX_QUEUED: usize = 64;

const LINK: u32 = 1;
const SUBMIT: u32 = 2;
const FOCUS: u32 = 8;
const BLUR: u32 = 9;
/// A submission whose `submit` event already ran or never runs —
/// `form.submit()` / `requestSubmit()` (compat round 7 1a).
const SUBMIT_SILENT: u32 = 10;
const CHECKBOX: u32 = 3;
const RADIO: u32 = 4;
const SUMMARY: u32 = 5;
const LABEL: u32 = 6;
const POPOVER: u32 = 7;

pub(super) fn register_activation(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    queue: ActionQueue,
    person: Rc<Cell<bool>>,
    own: SharedOwnWindow,
    clock: ClockSource,
) -> Result<()> {
    let globals = ctx.globals();

    let dom_g = dom.clone();
    globals.set(
        "__mb_act_find",
        Func::from(move |id: u32| -> Vec<u32> {
            find_activation(&dom_g.borrow(), NodeId::from_raw(id))
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_disabled",
        Func::from(move |id: u32| -> bool { dom_g.borrow().is_disabled(NodeId::from_raw(id)) }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_form_owner",
        Func::from(move |id: u32| -> i64 {
            raw_or_none(form_owner(&dom_g.borrow(), NodeId::from_raw(id)))
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_default_button",
        Func::from(move |form: u32| -> i64 {
            raw_or_none(form_default_button(&dom_g.borrow(), NodeId::from_raw(form)))
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_implicit_blockers",
        Func::from(move |form: u32| -> u32 {
            implicit_submission_blockers(&dom_g.borrow(), NodeId::from_raw(form))
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_label_control",
        Func::from(move |label: u32| -> i64 {
            raw_or_none(label_control(&dom_g.borrow(), NodeId::from_raw(label)))
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_radio_group",
        Func::from(move |id: u32| -> Vec<u32> {
            radio_group(&dom_g.borrow(), NodeId::from_raw(id))
                .into_iter()
                .map(NodeId::raw)
                .collect()
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_popover",
        Func::from(move |id: u32| -> Vec<u32> {
            popover_target(&dom_g.borrow(), NodeId::from_raw(id))
                .map(|(target, action)| vec![target.raw(), action])
                .unwrap_or_default()
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_href",
        Func::from(move |id: u32| -> Option<String> {
            dom_g
                .borrow()
                .element_data(NodeId::from_raw(id))
                .and_then(|e| e.attributes.get("href").cloned())
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_details_of",
        Func::from(move |summary: u32| -> i64 {
            let document = dom_g.borrow();
            let summary = NodeId::from_raw(summary);
            raw_or_none(
                document
                    .get(summary)
                    .and_then(|n| n.parent)
                    .filter(|&d| summary_of(&document, d) == Some(summary)),
            )
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_invalid_controls",
        Func::from(move |form: u32, submitter: i64| -> Vec<u32> {
            let submitter = u32::try_from(submitter).ok().map(NodeId::from_raw);
            invalid_controls(&dom_g.borrow(), NodeId::from_raw(form), submitter)
                .into_iter()
                .map(NodeId::raw)
                .collect()
        }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_act_is_submit_button",
        Func::from(move |id: u32| -> bool {
            dom_g
                .borrow()
                .element_data(NodeId::from_raw(id))
                .is_some_and(is_submit_button)
        }),
    )?;
    let queue_hook = move |kind: u32, form: u32, Text(href): Text, submitter: i64, ticket: f64| {
        let mut queue = queue.borrow_mut();
        if queue.len() >= MAX_QUEUED {
            return;
        }
        let submitter = u32::try_from(submitter).ok().map(NodeId::from_raw);
        let form = NodeId::from_raw(form);
        let trusted = ticket != 0.0 && ticket == own.ticket.get();
        let by = (trusted, trusted && own.command.get());
        let mut opening = Opening {
            trusted: by.0,
            behind: by.1,
            ..Opening::default()
        };
        // Where it goes, and that it may, as of now.
        let mut settle = |submitter| {
            let document = dom.borrow();
            let target = target_of(&document, form, submitter);
            opening = own.opening(&document, form, &target, by, clock.now_ms());
            target
        };
        let action = match kind {
            LINK => ActivationAction::Navigate {
                href,
                target: settle(None),
            },
            FOCUS => ActivationAction::Focus(form),
            BLUR => ActivationAction::Blur(form),
            _ => ActivationAction::Submit {
                form,
                submitter,
                target: (kind == SUBMIT_SILENT).then(|| settle(submitter)),
            },
        };
        queue.push(QueuedAction {
            action,
            from_person: person.get(),
            opening,
        });
    };
    globals.set("__mb_act_queue", Func::from(queue_hook))?;
    ctx.eval::<(), _>(ACTIVATION_BOOT)
}

/// The `target` of link or form `id`, else the first `<base target>`'s.
/// `submitter`: its `formtarget` wins.
pub(crate) fn target_of(document: &Document, id: NodeId, submitter: Option<NodeId>) -> String {
    let base = || {
        let children = document.get(document.head()?)?.children.iter();
        children.copied().find_map(|child| {
            (tag_of(document, child) == Some("base"))
                .then(|| attr(document, child, "target"))
                .flatten()
        })
    };
    submitter
        .and_then(|submitter| attr(document, submitter, "formtarget"))
        .or_else(|| attr(document, id, "target"))
        .or_else(base)
        .unwrap_or_default()
        .to_string()
}

/// What `rel` of link or form `id` says of the window it opens.
pub(super) fn opener_wanted(document: &Document, id: NodeId) -> Option<bool> {
    let rel = attr(document, id, "rel")?.to_ascii_lowercase();
    let has = |word: &str| rel.split_ascii_whitespace().any(|w| w == word);
    if has("noopener") || has("noreferrer") {
        return Some(false);
    }
    has("opener").then_some(true)
}

fn raw_or_none(id: Option<NodeId>) -> i64 {
    id.map_or(-1, |id| i64::from(id.raw()))
}

fn tag_of(document: &Document, id: NodeId) -> Option<&str> {
    document.element_data(id).map(|e| e.tag_name.as_str())
}

fn attr<'a>(document: &'a Document, id: NodeId, name: &str) -> Option<&'a str> {
    document
        .element_data(id)
        .and_then(|e| e.attributes.get(name))
        .map(String::as_str)
}

/// An `<input>`'s type as HTML reads it: lowercased, a missing type a text
/// field.
fn input_type(element: &crate::dom::ElementData) -> String {
    element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "text".into())
}

/// Whether `element` is a submit button: `<button>` of type submit (or a
/// missing / unknown type), `<input type=submit|image>`.
pub(crate) fn is_submit_button(element: &crate::dom::ElementData) -> bool {
    match element.tag_name.as_str() {
        "button" => !matches!(
            element
                .attributes
                .get("type")
                .map(|t| t.trim().to_ascii_lowercase())
                .as_deref(),
            Some("button" | "reset")
        ),
        "input" => matches!(input_type(element).as_str(), "submit" | "image"),
        _ => false,
    }
}

fn is_button_like(element: &crate::dom::ElementData) -> bool {
    element.tag_name == "button"
        || (element.tag_name == "input"
            && matches!(
                input_type(element).as_str(),
                "submit" | "image" | "reset" | "button"
            ))
}

/// The `<summary>` that is `details`'s summary: its first `<summary>`
/// element child.
fn summary_of(document: &Document, details: NodeId) -> Option<NodeId> {
    if tag_of(document, details) != Some("details") {
        return None;
    }
    document
        .get(details)?
        .children
        .iter()
        .copied()
        .find(|&c| tag_of(document, c) == Some("summary"))
}

/// `[element, target, kind, extra]` for a click on `id`: `element` is the
/// clicked element (a text node's parent), `target` the element whose
/// default action handles the click and `kind` that action (`extra` = the
/// form for SUBMIT). `[element]` alone: nothing handles it. `[]`: no
/// element.
fn find_activation(document: &Document, id: NodeId) -> Vec<u32> {
    let mut cur = Some(id);
    let element = loop {
        let Some(node_id) = cur else {
            return Vec::new();
        };
        let node = match document.get(node_id) {
            Some(node) => node,
            None => return Vec::new(),
        };
        match &node.node_type {
            NodeType::Element(_) => break node_id,
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => {
                cur = document.flat_parent(node_id)
            }
        }
    };
    let mut cur = Some(element);
    let mut in_button = false;
    while let Some(node_id) = cur {
        let Some(node) = document.get(node_id) else {
            break;
        };
        let found = |kind: u32, extra: u32| vec![element.raw(), node_id.raw(), kind, extra];
        if let NodeType::Element(e) = &node.node_type {
            match e.tag_name.as_str() {
                "a" | "area" if e.attributes.contains_key("href") => return found(LINK, 0),
                "summary" => {
                    if let Some(parent) = node.parent
                        && summary_of(document, parent) == Some(node_id)
                    {
                        return found(SUMMARY, 0);
                    }
                }
                // A click on a button in it is the button's (HTML: not for
                // "interactive content" inside the label).
                "label" if in_button => return vec![element.raw()],
                "label" => return found(LABEL, 0),
                "select" | "textarea" => return vec![element.raw()],
                "input" if !is_button_like(e) => {
                    return match input_type(e).as_str() {
                        "checkbox" => found(CHECKBOX, 0),
                        "radio" => found(RADIO, 0),
                        _ => vec![element.raw()],
                    };
                }
                _ if is_button_like(e) => {
                    if document.is_disabled(node_id) {
                        return vec![element.raw()];
                    }
                    if is_submit_button(e)
                        && let Some(form) = form_owner(document, node_id)
                    {
                        return found(SUBMIT, form.raw());
                    }
                    if popover_target(document, node_id).is_some() {
                        return found(POPOVER, 0);
                    }
                    // A button that does nothing lets its ancestors act
                    // (Blink: a `type=button` inside a link follows it).
                    in_button = true;
                }
                _ => {}
            }
        }
        // The event path (4a): a slot's side, then out to the host — a
        // click inside a component inside a link follows the link.
        cur = document.flat_parent(node_id);
    }
    vec![element.raw()]
}

/// Every node in tree order (iterative — page trees can be deep).
fn tree_order(document: &Document) -> Vec<NodeId> {
    in_order(document, document.roots())
}

fn in_order(document: &Document, roots: &[NodeId]) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        out.push(id);
        stack.extend(node.children.iter().rev().copied());
    }
    out
}

fn element_by_id(document: &Document, value: &str) -> Option<NodeId> {
    tree_order(document)
        .into_iter()
        .find(|&id| attr(document, id, "id") == Some(value))
}

/// HTML's form owner: the `<form>` a `form=` attribute names (none if it
/// names something else), else the nearest ancestor `<form>`.
pub(crate) fn form_owner(document: &Document, id: NodeId) -> Option<NodeId> {
    match form_attribute(document, id) {
        Some(form) => {
            element_by_id(document, form).filter(|&f| tag_of(document, f) == Some("form"))
        }
        None => closest_form(document, id),
    }
}

/// The `form=` of an element that can have one.
fn form_attribute(document: &Document, id: NodeId) -> Option<&str> {
    matches!(
        tag_of(document, id)?,
        "button" | "input" | "select" | "textarea" | "fieldset" | "output" | "object"
    )
    .then(|| attr(document, id, "form"))?
}

fn closest_form(document: &Document, id: NodeId) -> Option<NodeId> {
    let mut cur = document.get(id)?.parent;
    while let Some(node_id) = cur {
        if tag_of(document, node_id) == Some("form") {
            return Some(node_id);
        }
        cur = document.get(node_id)?.parent;
    }
    None
}

/// What has `form` for its form owner, in tree order: all that is in it,
/// unless their `form=` names another, and those anywhere whose `form=`
/// names it.
pub(crate) fn form_controls(document: &Document, form: NodeId) -> Vec<NodeId> {
    let root = document.tree_root(form);
    if !root.is_some_and(|root| document.roots().contains(&root)) {
        // (A name counts only in the document.)
        let mut inside = in_order(document, &[form]);
        inside.retain(|&id| closest_form(document, id) == Some(form));
        return inside;
    }
    let named = attr(document, form, "id").filter(|id| element_by_id(document, id) == Some(form));
    let mut all = tree_order(document);
    all.retain(|&id| match form_attribute(document, id) {
        Some(name) => Some(name) == named,
        None => closest_form(document, id) == Some(form),
    });
    all
}

/// The form's default button: the first submit button in tree order whose
/// form owner is `form` (`form=` controls outside it included).
pub(crate) fn form_default_button(document: &Document, form: NodeId) -> Option<NodeId> {
    form_controls(document, form)
        .into_iter()
        .find(|&id| document.element_data(id).is_some_and(is_submit_button))
}

/// How many of `form`'s fields block implicit submission (HTML: text-like
/// `<input>` types).
fn implicit_submission_blockers(document: &Document, form: NodeId) -> u32 {
    form_controls(document, form)
        .into_iter()
        .filter(|&id| {
            document.element_data(id).is_some_and(|e| {
                e.tag_name == "input"
                    && matches!(
                        input_type(e).as_str(),
                        "text"
                            | "search"
                            | "url"
                            | "tel"
                            | "email"
                            | "password"
                            | "date"
                            | "month"
                            | "week"
                            | "time"
                            | "datetime-local"
                            | "number"
                    )
            })
        })
        .count() as u32
}

/// The controls that fail constraint validation when `form` is submitted
/// with `submitter` (compat round 7 1a — `requestSubmit()`,
/// `checkValidity()`): none when the form has `novalidate` or the
/// submitter `formnovalidate`. Only `required` is checked — an empty
/// text-like field / textarea, an unchecked checkbox, a radio group with
/// nothing checked, a select whose chosen option has an empty value.
/// `pattern`, `min` / `max`, type mismatches are not.
pub(crate) fn invalid_controls(
    document: &Document,
    form: NodeId,
    submitter: Option<NodeId>,
) -> Vec<NodeId> {
    if attr(document, form, "novalidate").is_some()
        || submitter.is_some_and(|s| attr(document, s, "formnovalidate").is_some())
    {
        return Vec::new();
    }
    tree_order(document)
        .into_iter()
        .filter(|&id| {
            document.element_data(id).is_some_and(|e| {
                e.attributes.contains_key("required")
                    && !document.is_disabled(id)
                    && !e.attributes.contains_key("readonly")
                    && missing_value(document, id, e)
            }) && form_owner(document, id) == Some(form)
        })
        .collect()
}

fn missing_value(document: &Document, id: NodeId, e: &crate::dom::ElementData) -> bool {
    let value = || e.attributes.get("value").map_or("", String::as_str);
    match e.tag_name.as_str() {
        "input" => match input_type(e).as_str() {
            "checkbox" => !e.attributes.contains_key("checked"),
            "radio" => radio_group(document, id)
                .iter()
                .all(|&r| attr(document, r, "checked").is_none()),
            "hidden" | "submit" | "image" | "reset" | "button" | "range" | "color" => false,
            _ => value().is_empty(),
        },
        "textarea" | "select" => document.control_value(id).is_empty(),
        _ => false,
    }
}

fn is_labelable(element: &crate::dom::ElementData) -> bool {
    match element.tag_name.as_str() {
        "button" | "meter" | "output" | "progress" | "select" | "textarea" => true,
        "input" => input_type(element) != "hidden",
        _ => false,
    }
}

/// A `<label>`'s control: the element `for=` names (if labelable), else
/// its first labelable descendant.
fn label_control(document: &Document, label: NodeId) -> Option<NodeId> {
    if let Some(target) = attr(document, label, "for") {
        let control = element_by_id(document, target)?;
        return document
            .element_data(control)
            .is_some_and(is_labelable)
            .then_some(control);
    }
    let mut stack: Vec<NodeId> = document
        .get(label)?
        .children
        .iter()
        .rev()
        .copied()
        .collect();
    while let Some(id) = stack.pop() {
        if document.element_data(id).is_some_and(is_labelable) {
            return Some(id);
        }
        if let Some(node) = document.get(id) {
            stack.extend(node.children.iter().rev().copied());
        }
    }
    None
}

/// The radios of `radio`'s group: same `name`, same form owner.
fn radio_group(document: &Document, radio: NodeId) -> Vec<NodeId> {
    let Some(name) = attr(document, radio, "name").filter(|n| !n.is_empty()) else {
        return vec![radio];
    };
    // (Those in no form are a group too.)
    let among = match form_owner(document, radio) {
        Some(form) => form_controls(document, form),
        None => {
            let mut all = tree_order(document);
            all.retain(|&id| is_radio(document, id, name) && form_owner(document, id).is_none());
            all
        }
    };
    among
        .into_iter()
        .filter(|&id| is_radio(document, id, name))
        .collect()
}

/// Whether `id` is a radio named `name`.
fn is_radio(document: &Document, id: NodeId, name: &str) -> bool {
    document.element_data(id).is_some_and(|e| {
        e.tag_name == "input"
            && input_type(e) == "radio"
            && e.attributes.get("name").is_some_and(|n| n == name)
    })
}

/// The popover a `popovertarget` button invokes, and how (0 toggle, 1
/// show, 2 hide) — compat round 4 step 4a′.
fn popover_target(document: &Document, button: NodeId) -> Option<(NodeId, u32)> {
    let element = document.element_data(button)?;
    if !is_button_like(element) || document.is_disabled(button) {
        return None;
    }
    let target = element_by_id(document, element.attributes.get("popovertarget")?)?;
    document
        .element_data(target)?
        .attributes
        .contains_key("popover")
        .then_some(())?;
    let action = match element
        .attributes
        .get("popovertargetaction")
        .map(|a| a.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("show") => 1,
        Some("hide") => 2,
        _ => 0,
    };
    Some((target, action))
}

const ACTIVATION_BOOT: &str = include_str!("boot/activation_boot.js");
