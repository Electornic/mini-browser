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

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId, NodeType};

/// What an activation asks the browser to do after the script returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationAction {
    /// Follow a link (`href` as written).
    Navigate(String),
    /// Submit this `<form>`.
    Submit(NodeId),
}

/// A queued [`ActivationAction`] and whether a person's input caused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedAction {
    pub action: ActivationAction,
    pub from_person: bool,
}

pub(super) type ActionQueue = Rc<RefCell<Vec<QueuedAction>>>;

/// `<details>` whose `open` changed since the last flush: (node, was open).
pub(super) type DetailsToggles = Rc<RefCell<Vec<(u32, bool)>>>;

/// Most queued actions kept per drain — a page clicking links in a loop
/// can't grow the queue without end (Robustness 2).
const MAX_QUEUED: usize = 64;

const LINK: u32 = 1;
const SUBMIT: u32 = 2;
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
        Func::from(move |id: u32| -> bool {
            dom_g
                .borrow()
                .element_data(NodeId::from_raw(id))
                .is_some_and(is_disabled_control)
        }),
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
    let dom_g = dom;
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
    globals.set(
        "__mb_act_queue",
        Func::from(move |kind: u32, form: u32, href: String| {
            let mut queue = queue.borrow_mut();
            if queue.len() >= MAX_QUEUED {
                return;
            }
            let action = if kind == LINK {
                ActivationAction::Navigate(href)
            } else {
                ActivationAction::Submit(NodeId::from_raw(form))
            };
            queue.push(QueuedAction {
                action,
                from_person: person.get(),
            });
        }),
    )?;
    ctx.eval::<(), _>(ACTIVATION_BOOT)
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
fn is_submit_button(element: &crate::dom::ElementData) -> bool {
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

fn is_disabled_control(element: &crate::dom::ElementData) -> bool {
    matches!(
        element.tag_name.as_str(),
        "button" | "input" | "select" | "textarea"
    ) && element.attributes.contains_key("disabled")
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
            NodeType::Text(_) => cur = node.parent,
        }
    };
    let mut cur = Some(element);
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
                    if is_disabled_control(e) {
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
                }
                _ => {}
            }
        }
        cur = node.parent;
    }
    vec![element.raw()]
}

/// Every node in tree order (iterative — page trees can be deep).
fn tree_order(document: &Document) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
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
    let element = document.element_data(id)?;
    if matches!(
        element.tag_name.as_str(),
        "button" | "input" | "select" | "textarea" | "fieldset" | "output" | "object"
    ) && let Some(form) = element.attributes.get("form")
    {
        return element_by_id(document, form).filter(|&f| tag_of(document, f) == Some("form"));
    }
    let mut cur = document.get(id)?.parent;
    while let Some(node_id) = cur {
        if tag_of(document, node_id) == Some("form") {
            return Some(node_id);
        }
        cur = document.get(node_id)?.parent;
    }
    None
}

/// The form's default button: the first submit button in tree order whose
/// form owner is `form` (`form=` controls outside it included).
pub(crate) fn form_default_button(document: &Document, form: NodeId) -> Option<NodeId> {
    tree_order(document).into_iter().find(|&id| {
        document.element_data(id).is_some_and(is_submit_button)
            && form_owner(document, id) == Some(form)
    })
}

/// How many of `form`'s fields block implicit submission (HTML: text-like
/// `<input>` types).
fn implicit_submission_blockers(document: &Document, form: NodeId) -> u32 {
    tree_order(document)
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
            }) && form_owner(document, id) == Some(form)
        })
        .count() as u32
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
    let owner = form_owner(document, radio);
    tree_order(document)
        .into_iter()
        .filter(|&id| {
            document.element_data(id).is_some_and(|e| {
                e.tag_name == "input"
                    && input_type(e) == "radio"
                    && e.attributes.get("name").is_some_and(|n| n == name)
            }) && form_owner(document, id) == owner
        })
        .collect()
}

/// The popover a `popovertarget` button invokes, and how (0 toggle, 1
/// show, 2 hide) — compat round 4 step 4a′.
fn popover_target(document: &Document, button: NodeId) -> Option<(NodeId, u32)> {
    let element = document.element_data(button)?;
    if !is_button_like(element) || is_disabled_control(element) {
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

const ACTIVATION_BOOT: &str = r#"
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var find = take('__mb_act_find');
    var isDisabled = take('__mb_act_disabled');
    var formOwner = take('__mb_act_form_owner');
    var defaultButton = take('__mb_act_default_button');
    var blockers = take('__mb_act_implicit_blockers');
    var labelControl = take('__mb_act_label_control');
    var radioGroup = take('__mb_act_radio_group');
    var popoverOf = take('__mb_act_popover');
    var hrefOf = take('__mb_act_href');
    var detailsOf = take('__mb_act_details_of');
    var queue = take('__mb_act_queue');
    var fire = take('__mb_fire_internal');
    var getAttr = g.__mb_elem_get_attribute;
    var setAttr = g.__mb_elem_set_attribute;
    var removeAttr = g.__mb_elem_remove_attribute;
    var popoverInvoke = g.__mb_popover_invoke;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var LINK = 1, SUBMIT = 2, CHECKBOX = 3, RADIO = 4, SUMMARY = 5, LABEL = 6, POPOVER = 7;
    var POPOVER_ACTIONS = ['toggle', 'show', 'hide'];
    // HTML's "click in progress" flag, per element.
    var inProgress = create(null);

    function has(id, name) { return getAttr(id, name) != null; }
    function setChecked(id, on) {
        if (on) setAttr(id, 'checked', ''); else removeAttr(id, 'checked');
    }
    function changed(id, trusted) {
        fire(id, 'input', {}, true, false, trusted);
        fire(id, 'change', {}, true, false, trusted);
    }

    function activate(id, mouse, x, y, trusted) {
        var found = find(id);
        if (!found.length) return;
        var el = found[0];
        // A disabled form control gets no click at all (HTML `click()`;
        // Chrome doesn't dispatch a mouse click to one either).
        if (isDisabled(el) || inProgress[el]) return;
        inProgress[el] = true;
        try {
            run(el, found.length > 1 ? found[1] : -1, found.length > 1 ? found[2] : 0,
                found.length > 1 ? found[3] : 0, mouse, x, y, trusted);
        } finally {
            delete inProgress[el];
        }
    }

    function run(el, target, kind, extra, mouse, x, y, trusted) {
        // Legacy pre-activation: the handler sees the new state.
        var wasChecked = false, previous = -1, i;
        if (kind === CHECKBOX) {
            wasChecked = has(target, 'checked');
            setChecked(target, !wasChecked);
        } else if (kind === RADIO) {
            wasChecked = has(target, 'checked');
            var group = radioGroup(target);
            for (i = 0; i < group.length; i++) {
                if (group[i] !== target && has(group[i], 'checked')) previous = group[i];
            }
            if (!wasChecked) {
                for (i = 0; i < group.length; i++) {
                    if (group[i] !== target) setChecked(group[i], false);
                }
                setChecked(target, true);
            }
        }
        var props = {
            detail: mouse ? 1 : 0, clientX: x, clientY: y, screenX: x, screenY: y,
            pageX: x, pageY: y, offsetX: 0, offsetY: 0, button: 0, buttons: 0,
            ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
            relatedTarget: null,
        };
        var ok = fire(el, 'click', props, true, true, trusted);
        if (kind === CHECKBOX || kind === RADIO) {
            if (!ok) {
                if (kind === CHECKBOX) setChecked(target, wasChecked);
                else if (!wasChecked) {
                    setChecked(target, false);
                    if (previous >= 0) setChecked(previous, true);
                }
            } else if (kind === CHECKBOX || !wasChecked) {
                changed(target, trusted);
            }
            return;
        }
        if (!ok) return;
        if (kind === LINK) {
            var href = hrefOf(target);
            if (href != null) queue(LINK, 0, String(href));
        } else if (kind === SUBMIT) {
            queue(SUBMIT, extra, '');
        } else if (kind === POPOVER) {
            var p = popoverOf(target);
            if (p.length) popoverInvoke(p[0], POPOVER_ACTIONS[p[1]]);
        } else if (kind === SUMMARY) {
            var details = detailsOf(target);
            if (details >= 0) {
                if (has(details, 'open')) removeAttr(details, 'open');
                else setAttr(details, 'open', '');
            }
        } else if (kind === LABEL) {
            // Chrome clicks the labelled control a second time.
            var control = labelControl(target);
            if (control >= 0 && control !== el) activate(control, mouse, x, y, trusted);
        }
    }

    function hidden(name, value) {
        defineProperty(g, name, {
            value: value, writable: false, configurable: false, enumerable: false,
        });
    }

    // Rust: a person's or the agent's click (`mouse` true, page
    // coordinates of the viewport) or keyboard activation (`mouse` false).
    hidden('__mb_activate', function (id, mouse, x, y) {
        activate(id, mouse, mouse ? x : 0, mouse ? y : 0, true);
    });

    // Rust: Enter in a field that submits implicitly (text field,
    // checkbox, radio). The default button is clicked; a disabled one
    // blocks it; without one the form submits only if this is its only
    // blocking field (HTML).
    hidden('__mb_implicit_submit', function (field) {
        var form = formOwner(field);
        if (form < 0) return;
        var button = defaultButton(form);
        if (button >= 0) {
            if (!isDisabled(button)) activate(button, false, 0, 0, true);
            return;
        }
        if (blockers(form) <= 1) queue(SUBMIT, form, '');
    });

    // Rust: `toggle` for details whose `open` changed — flat pairs of
    // (node, was open).
    hidden('__mb_details_toggled', function (pairs) {
        for (var i = 0; i + 1 < pairs.length; i += 2) {
            var id = pairs[i];
            var oldState = pairs[i + 1] ? 'open' : 'closed';
            var newState = has(id, 'open') ? 'open' : 'closed';
            try {
                fire(id, 'toggle', { oldState: oldState, newState: newState }, false, false, true);
            } catch (e) { /* a stale node */ }
        }
    });

    // Rust (compat round 5 1b): one pointer / mouse event at `id` — the
    // shape Pointer Events and UI Events give a mouse. Returns whether it
    // was NOT canceled. `related` < 0: no related target.
    hidden('__mb_pointer_event', function (id, type, at, buttons, related, detail) {
        var cx = at[0], cy = at[1], px = at[2], py = at[3];
        var boundary = type === 'pointerenter' || type === 'pointerleave' ||
            type === 'mouseenter' || type === 'mouseleave';
        var pointer = type.charAt(0) === 'p';
        var press = type === 'pointerdown' || type === 'pointerup' ||
            type === 'mousedown' || type === 'mouseup';
        var props = {
            clientX: cx, clientY: cy, pageX: px, pageY: py, screenX: cx, screenY: cy,
            x: cx, y: cy, offsetX: 0, offsetY: 0, movementX: 0, movementY: 0,
            button: press ? 0 : (pointer ? -1 : 0), buttons: buttons, detail: detail,
            ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
            relatedTarget: related >= 0 ? g.__mb_make_element(related) : null,
        };
        if (pointer) {
            props.pointerId = 1; props.pointerType = 'mouse'; props.isPrimary = true;
            props.width = 1; props.height = 1; props.pressure = buttons ? 0.5 : 0;
            props.tiltX = 0; props.tiltY = 0;
        }
        return fire(id, type, props, !boundary, !boundary, true);
    });

    // Rust (compat round 5 1e, D8): an input-method event at `id` —
    // `keydown` (key "Process", keyCode 229), `composition*` (`data`),
    // `beforeinput` / `input` (`insertCompositionText`, `isComposing`).
    // `composing`: the composition was open (the keydown's `isComposing`).
    // Returns whether it was NOT canceled.
    hidden('__mb_ime_event', function (id, type, data, composing) {
        var props;
        if (type === 'keydown') {
            props = { key: 'Process', code: '', keyCode: 229, which: 229, charCode: 0,
                      isComposing: composing, repeat: false, location: 0,
                      ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
            return fire(id, type, props, true, true, true);
        }
        if (type === 'beforeinput' || type === 'input') {
            props = { data: data, inputType: 'insertCompositionText', isComposing: true,
                      dataTransfer: null };
            return fire(id, type, props, true, false, true);
        }
        props = { data: data, locale: '' };
        return fire(id, type, props, true, type === 'compositionstart', true);
    });

    g.HTMLElement.prototype.click = function () {
        activate(this._nodeId, false, 0, 0, false);
    };
})();
"#;
