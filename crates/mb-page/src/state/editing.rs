use super::*;
use crate::js::InlineHandler;

pub fn page_step(viewport_height: usize) -> f32 {
    (viewport_height as f32 - CHROME_HEIGHT - 24.0).max(24.0)
}

// Append `ch` to the focused input's `value` attribute. Returns true when
// the value actually changed — that's the signal the caller uses to fire
// the `input` event and mark the input dirty. Silent no-op (returns false)
// when the slot has been removed by a previous handler, the focused element
// is no field that can be typed into (`is_editable`), or it is full.
pub(super) fn push_char_to_input_value(
    document: &Rc<RefCell<dom::Document>>,
    node_id: NodeId,
    ch: char,
) -> bool {
    let mut document = document.borrow_mut();
    let mut value = document.control_value(node_id);
    let Some(elem) = document.element_data_mut(node_id) else {
        return false;
    };
    let units = |text: &str| text.encode_utf16().count();
    if !is_editable(elem)
        || max_length(elem).is_some_and(|max| units(&value) + ch.len_utf16() > max)
    {
        return false;
    }
    value.push(ch);
    let before = elem.attributes.insert("value".into(), value);
    // The keystroke went through `element_data_mut`, which doesn't bump the
    // Document's revision on its own — touch explicitly so the next frame's
    // view cache rebuilds and the user actually sees the new caret position
    // and value text rather than a stale paint. Logged as an attribute
    // write (compat round 8 1b).
    document.touch_attribute(node_id, "value", before.as_deref());
    true
}

// Pop the last character off the focused field's `value` attribute.
// Returns true only when there was a character to pop — pop on an empty
// value reports false so the caller can skip the `input` event (real
// browsers don't fire `input` when there's no actual change).
pub(super) fn pop_char_from_input_value(
    document: &Rc<RefCell<dom::Document>>,
    node_id: NodeId,
) -> bool {
    let mut document = document.borrow_mut();
    let mut value = document.control_value(node_id);
    let Some(elem) = document.element_data_mut(node_id) else {
        return false;
    };
    if !is_editable(elem) || value.is_empty() {
        return false;
    }
    value.pop();
    let before = elem.attributes.insert("value".into(), value);
    document.touch_attribute(node_id, "value", before.as_deref());
    true
}

/// A text field whose text a person can change: not a `readonly` one.
pub fn is_editable(element: &dom::ElementData) -> bool {
    is_text_field(element) && !element.attributes.contains_key("readonly")
}

pub(super) fn has_type(element: &dom::ElementData, name: &str) -> bool {
    let kind = element.attributes.get("type");
    kind.is_some_and(|kind| kind.trim().eq_ignore_ascii_case(name))
}

/// How long typing can make the text of a field, in the units scripts count
/// (UTF-16). (A `number` field has no such limit.)
pub(super) fn max_length(element: &dom::ElementData) -> Option<usize> {
    if has_type(element, "number") {
        return None;
    }
    element.attributes.get("maxlength")?.trim().parse().ok()
}

/// Single source of truth for "is this a field a person types into?":
/// `<textarea>` and the text-like `<input>` types (compat round 5 1a — the
/// tag alone let typed characters land in a checkbox's or a submit
/// button's `value`). The typing path, Backspace and the agent's `type`
/// all ask this.
pub fn is_text_field(element: &dom::ElementData) -> bool {
    match element.tag_name.as_str() {
        "textarea" => true,
        "input" => matches!(
            element
                .attributes
                .get("type")
                .map(|t| t.trim().to_ascii_lowercase())
                .as_deref(),
            None | Some("" | "text" | "email" | "search" | "url" | "tel" | "number" | "password")
        ),
        _ => false,
    }
}

/// What the keyboard does on a focused element (compat round 5 1a, D3).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KeyboardKind {
    pub(super) is_textarea: bool,
    /// Enter activates it: a link, a button, a button-type input, a summary.
    pub(super) enter_activates: bool,
    /// Space activates it (on keyup): a button, a checkbox or radio, a
    /// button-type input, a summary — not a link.
    pub(super) space_activates: bool,
    /// Enter submits its form implicitly: a text field, checkbox, radio.
    pub(super) submits_implicitly: bool,
}

pub(super) fn keyboard_kind(document: &dom::Document, id: NodeId) -> KeyboardKind {
    let Some(element) = document.element_data(id) else {
        return KeyboardKind::default();
    };
    let input_type = element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let summary = element.tag_name == "summary"
        && document
            .get(id)
            .and_then(|n| n.parent)
            .is_some_and(|parent| {
                document
                    .element_data(parent)
                    .is_some_and(|p| p.tag_name == "details")
                    && document.get(parent).is_some_and(|p| {
                        p.children.iter().copied().find(|&c| {
                            document
                                .element_data(c)
                                .is_some_and(|e| e.tag_name == "summary")
                        }) == Some(id)
                    })
            });
    let button_input = element.tag_name == "input"
        && matches!(input_type.as_str(), "submit" | "reset" | "button" | "image");
    let checkable =
        element.tag_name == "input" && matches!(input_type.as_str(), "checkbox" | "radio");
    let link = matches!(element.tag_name.as_str(), "a" | "area")
        && element.attributes.contains_key("href");
    let button = element.tag_name == "button" || button_input || summary;
    KeyboardKind {
        is_textarea: element.tag_name == "textarea",
        enter_activates: link || button,
        space_activates: button || checkable,
        submits_implicitly: checkable || (element.tag_name == "input" && is_text_field(element)),
    }
}

// HTML's "Window-reflecting body element event handler set" plus the
// `WindowEventHandlers`: on `<body>` and `<frameset>` these attributes set
// the *window's* handler (`<body onload>` is `window.onload`), not the
// element's.
const WINDOW_REFLECTING_BODY_HANDLERS: &[&str] = &[
    "blur",
    "error",
    "focus",
    "load",
    "resize",
    "scroll",
    "afterprint",
    "beforeprint",
    "beforeunload",
    "hashchange",
    "languagechange",
    "message",
    "messageerror",
    "offline",
    "online",
    "pagehide",
    "pagereveal",
    "pageshow",
    "pageswap",
    "popstate",
    "rejectionhandled",
    "storage",
    "unhandledrejection",
    "unload",
];

// Every `on*` attribute as an [`InlineHandler`], in document order. On
// `<body>`/`<frameset>` the window-reflecting ones target the window.
pub(super) fn collect_inline_handlers(
    document: &dom::Document,
    id: NodeId,
    out: &mut Vec<InlineHandler>,
) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type {
        let body_like = elem.tag_name.eq_ignore_ascii_case("body")
            || elem.tag_name.eq_ignore_ascii_case("frameset");
        for (name, value) in &elem.attributes {
            let lower = name.to_ascii_lowercase();
            if let Some(event) = lower.strip_prefix("on")
                && !event.is_empty()
                && event.chars().all(|c| c.is_ascii_alphabetic())
            {
                out.push(InlineHandler {
                    node: id,
                    event: event.to_string(),
                    source: value.clone(),
                    on_window: body_like && WINDOW_REFLECTING_BODY_HANDLERS.contains(&event),
                });
            }
        }
    }
    for &child in &node.children {
        collect_inline_handlers(document, child, out);
    }
}

/// Nodes with a box Tab may stop at: rendered, and neither
/// `visibility: hidden` nor inert (compat round 4 step 1a).
pub(super) fn collect_box_node_ids(
    layout_box: &layout::LayoutBox,
    out: &mut std::collections::BTreeSet<NodeId>,
) {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => {
            // A generated box is its host's, not a focus stop of its own.
            if node.is_generated() {
                return;
            }
            if !node.visibility_hidden() && !node.inert() {
                out.insert(node.node_id);
            }
        }
        layout::BoxType::AnonymousBlock => {}
    }
    for child in &layout_box.children {
        collect_box_node_ids(child, out);
    }
}

/// The `href` of the nearest `<a href>`/`<area href>` at or above `id` —
/// the link a click on `id` follows.
// Sequential-focus candidates: links with href, form controls (not
// hidden / disabled), and anything with tabindex >= 0. Document order;
// positive tabindex ordering isn't modelled.
pub(super) fn collect_focusable(document: &dom::Document, id: NodeId, out: &mut Vec<NodeId>) {
    collect_focusable_at(document, id, out, 1);
}

/// In flat-tree order (compat round 6 4a): a shadow tree's controls in
/// their host's place — one sequential order for the page, an
/// approximation of per-tree focus navigation scopes.
fn collect_focusable_at(document: &dom::Document, id: NodeId, out: &mut Vec<NodeId>, depth: usize) {
    if document.get(id).is_none() {
        return;
    }
    if is_focusable(document, id) {
        out.push(id);
    }
    if depth >= dom::MAX_FLAT_DEPTH {
        return;
    }
    for &child in document.flat_children(id).iter() {
        collect_focusable_at(document, child, out, depth + 1);
    }
}

/// One element of [`collect_focusable`]'s rule (also `el.focus()` —
/// compat round 6 2d).
pub(super) fn is_focusable(document: &dom::Document, id: NodeId) -> bool {
    let Some(node) = document.get(id) else {
        return false;
    };
    if let NodeType::Element(elem) = &node.node_type {
        let attr = |name: &str| elem.attributes.get(name);
        let tabindex = attr("tabindex").and_then(|v| v.trim().parse::<i32>().ok());
        let focusable = match tabindex {
            Some(t) if t < 0 => false,
            Some(_) => true,
            None => match elem.tag_name.as_str() {
                "a" => attr("href").is_some(),
                "button" | "select" | "textarea" | "iframe" => true,
                // A details' summary (compat round 5 1a — Enter / Space
                // toggle it).
                "summary" => node.parent.is_some_and(|parent| {
                    document.get(parent).is_some_and(|p| {
                        document
                            .element_data(parent)
                            .is_some_and(|d| d.tag_name == "details")
                            && p.children.iter().copied().find(|&c| {
                                document
                                    .element_data(c)
                                    .is_some_and(|e| e.tag_name == "summary")
                            }) == Some(id)
                    })
                }),
                "input" => !attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("hidden")),
                _ => false,
            },
        };
        return focusable && !document.is_disabled(id) && attr("hidden").is_none();
    }
    false
}

/// HTML "find a potential indicated element": the first element whose
/// `id` is the fragment (as written, then percent-decoded), else the first
/// `<a name>` of the decoded fragment. Empty → none (`#top` too — it only
/// scrolls).
pub(super) fn indicated_element(document: &dom::Document, fragment: &str) -> Option<NodeId> {
    if fragment.is_empty() {
        return None;
    }
    let decoded = percent_decode(fragment);
    if let Some(found) = find_by_id_attr(document, fragment) {
        return Some(found);
    }
    if decoded.is_empty() {
        return None;
    }
    if let Some(found) = find_by_id_attr(document, &decoded) {
        return Some(found);
    }
    document.roots().iter().find_map(|&root| {
        first_descendant_or_self(document, root, &|e| {
            e.tag_name == "a" && e.attributes.get("name").is_some_and(|v| *v == decoded)
        })
    })
}

/// `%XX` → byte, as UTF-8 (lossy); anything else kept.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_by_id_attr(document: &dom::Document, value: &str) -> Option<NodeId> {
    document.roots().iter().find_map(|&root| {
        first_descendant_or_self(document, root, &|e| {
            e.attributes.get("id").is_some_and(|v| v == value)
        })
    })
}

fn first_descendant(
    document: &dom::Document,
    id: NodeId,
    pred: &dyn Fn(&dom::ElementData) -> bool,
) -> Option<NodeId> {
    document
        .get(id)?
        .children
        .iter()
        .find_map(|&child| first_descendant_or_self(document, child, pred))
}

fn first_descendant_or_self(
    document: &dom::Document,
    id: NodeId,
    pred: &dyn Fn(&dom::ElementData) -> bool,
) -> Option<NodeId> {
    if document.element_data(id).is_some_and(pred) {
        return Some(id);
    }
    first_descendant(document, id, pred)
}
