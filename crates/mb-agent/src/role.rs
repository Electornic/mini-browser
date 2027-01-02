// Which elements an agent can act on, what kind they are, and what to call
// them. A deliberately small slice of HTML-AAM / accname — enough for forms,
// links and buttons, not the full ARIA spec (docs/concept.md "role/name 계산").

use std::fmt;

use mb_page::dom::NodeId;

use crate::index::DomIndex;
use crate::text::{collapse_whitespace, truncate_chars};

const MAX_NAME_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Link,
    Button,
    Textbox,
    Checkbox,
    Radio,
    Combobox,
    /// Not a native control, but the page made it clickable (`onclick`,
    /// `tabindex`, or an ARIA role we don't model separately).
    Clickable,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Link => "link",
            Role::Button => "button",
            Role::Textbox => "textbox",
            Role::Checkbox => "checkbox",
            Role::Radio => "radio",
            Role::Combobox => "combobox",
            Role::Clickable => "clickable",
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `type` values that render as a single-line text field.
fn is_text_input_type(input_type: &str) -> bool {
    matches!(
        input_type,
        "" | "text" | "email" | "search" | "url" | "tel" | "number" | "password"
    )
}

pub(crate) fn input_type(index: &DomIndex<'_>, id: NodeId) -> String {
    index
        .attr(id, "type")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// Whether `id` is a field that text is typed in, whatever role the page gives
/// it.
pub(crate) fn is_typed_in(index: &DomIndex<'_>, id: NodeId) -> bool {
    match index.tag(id) {
        Some("textarea") => true,
        Some("input") => is_text_input_type(&input_type(index, id)),
        _ => false,
    }
}

/// `None` = not interactive (or hidden by type). Explicit ARIA roles win
/// over the tag, matching how assistive tech reads the page.
pub(crate) fn classify(index: &DomIndex<'_>, id: NodeId) -> Option<Role> {
    let tag = index.tag(id)?;

    if let Some(role) = index.attr(id, "role") {
        match role.trim().to_ascii_lowercase().as_str() {
            "link" => return Some(Role::Link),
            "button" => return Some(Role::Button),
            "textbox" | "searchbox" => return Some(Role::Textbox),
            "checkbox" | "switch" => return Some(Role::Checkbox),
            "radio" => return Some(Role::Radio),
            "combobox" | "listbox" => return Some(Role::Combobox),
            "tab" | "menuitem" | "option" => return Some(Role::Clickable),
            _ => {}
        }
    }

    match tag {
        "a" if index.has_attr(id, "href") => return Some(Role::Link),
        "button" => return Some(Role::Button),
        // A details' summary is its disclosure button (compat round 5 1a).
        "summary" if is_details_summary(index, id) => return Some(Role::Button),
        "textarea" => return Some(Role::Textbox),
        "select" => return Some(Role::Combobox),
        "input" => {
            let input_type = input_type(index, id);
            return match input_type.as_str() {
                "hidden" => None,
                "checkbox" => Some(Role::Checkbox),
                "radio" => Some(Role::Radio),
                "submit" | "button" | "reset" | "image" => Some(Role::Button),
                t if is_text_input_type(t) => Some(Role::Textbox),
                // date/color/range/file/...: not modelled yet, but still
                // something the agent can focus and click.
                _ => Some(Role::Clickable),
            };
        }
        _ => {}
    }

    let tabbable = index
        .attr(id, "tabindex")
        .and_then(|v| v.trim().parse::<i32>().ok())
        .is_some_and(|v| v >= 0);
    // `on*` props and addEventListener both land in the JS listener
    // registry; the `onclick` attribute covers markup the runtime hasn't
    // compiled into a listener.
    // <html>/<body> listeners are event delegation for the whole page, not
    // a sign that the page itself is a button.
    let delegated_root = matches!(tag, "html" | "body");
    if index.has_attr(id, "onclick")
        || tabbable
        || (index.has_click_listener(id) && !delegated_root)
    {
        return Some(Role::Clickable);
    }
    None
}

/// `id` is the first `<summary>` child of a `<details>`.
fn is_details_summary(index: &DomIndex<'_>, id: NodeId) -> bool {
    index.parent(id).is_some_and(|parent| {
        index.tag(parent) == Some("details")
            && index
                .children(parent)
                .iter()
                .copied()
                .find(|&c| index.tag(c) == Some("summary"))
                == Some(id)
    })
}

/// Accessible name, in priority order: `aria-label`, `aria-labelledby`,
/// then role-specific sources, then `title`. Empty string if nothing fits.
pub(crate) fn accessible_name(index: &DomIndex<'_>, id: NodeId, role: Role) -> String {
    let name = aria_label(index, id)
        .or_else(|| aria_labelledby(index, id))
        .or_else(|| role_specific_name(index, id, role))
        .or_else(|| non_empty(index.attr(id, "title").unwrap_or("")))
        .unwrap_or_default();
    truncate_chars(&name, MAX_NAME_CHARS)
}

fn non_empty(raw: &str) -> Option<String> {
    let collapsed = collapse_whitespace(raw);
    (!collapsed.is_empty()).then_some(collapsed)
}

fn aria_label(index: &DomIndex<'_>, id: NodeId) -> Option<String> {
    non_empty(index.attr(id, "aria-label")?)
}

fn aria_labelledby(index: &DomIndex<'_>, id: NodeId) -> Option<String> {
    let refs = index.attr(id, "aria-labelledby")?;
    let joined: Vec<String> = refs
        .split_whitespace()
        .filter_map(|r| index.by_id_attr(id, r))
        // accname 1.2 §2A: a hidden element referenced directly still
        // names (all of it); a shown one leaves out its hidden parts —
        // `visibility` and `aria-hidden` alike (compat round 5 1d).
        .map(|target| {
            if index.is_invisible(target) || index.is_aria_hidden(target) {
                index.text_content(target, &|_| false)
            } else {
                index.text_content(target, &|n| hidden_part(index, target, n))
            }
        })
        .filter(|text| !text.is_empty())
        .collect();
    non_empty(&joined.join(" "))
}

fn role_specific_name(index: &DomIndex<'_>, id: NodeId, role: Role) -> Option<String> {
    let tag = index.tag(id).unwrap_or("");
    if tag == "input" {
        let input_type = input_type(index, id);
        match input_type.as_str() {
            "submit" | "button" | "reset" => {
                return non_empty(index.attr(id, "value").unwrap_or("")).or_else(
                    || match input_type.as_str() {
                        "submit" => Some("Submit".into()),
                        "reset" => Some("Reset".into()),
                        _ => None,
                    },
                );
            }
            "image" => return non_empty(index.attr(id, "alt").unwrap_or("")),
            _ => {}
        }
    }

    match role {
        Role::Textbox | Role::Checkbox | Role::Radio | Role::Combobox => label_text(index, id)
            .or_else(|| match role {
                _ if role == Role::Textbox || is_typed_in(index, id) => {
                    non_empty(index.attr(id, "placeholder").unwrap_or(""))
                }
                // (One the page made has its words in it.)
                Role::Checkbox | Role::Radio if tag != "input" => name_from_content(index, id),
                _ => None,
            }),
        Role::Link | Role::Button | Role::Clickable => name_from_content(index, id),
    }
}

fn name_from_content(index: &DomIndex<'_>, id: NodeId) -> Option<String> {
    // Hidden descendants don't name it (accname 1.2 §2A) — `visibility`
    // and, from round 5 1d, `aria-hidden`.
    non_empty(&index.text_content(id, &|n| hidden_part(index, id, n)))
        .or_else(|| descendant_img_alt(index, id))
}

/// Below `root`, a part accname leaves out of a name from content: not
/// rendered visibly, or `aria-hidden="true"` set on it (its subtree goes
/// with it). `root` itself never counts — an element inside an
/// `aria-hidden` region is still observed (D7, marked) and its own text
/// still names it.
fn hidden_part(index: &DomIndex<'_>, root: NodeId, node: NodeId) -> bool {
    index.is_invisible(node) || (node != root && index.sets_aria_hidden(node))
}

/// `<label for="x">` first, then an enclosing `<label>`. The control's own
/// subtree (and other controls inside the label) don't contribute text.
fn label_text(index: &DomIndex<'_>, id: NodeId) -> Option<String> {
    let skip_controls = |label: NodeId| {
        move |node: NodeId| {
            matches!(
                index.tag(node),
                Some("input" | "select" | "textarea" | "button")
            ) || hidden_part(index, label, node)
        }
    };
    if let Some(label) = index
        .attr(id, "id")
        .and_then(|attr_id| index.label_for(id, attr_id))
        && let Some(text) = non_empty(&index.text_content(label, &skip_controls(label)))
    {
        return Some(text);
    }
    let label = index.ancestor_with_tag(id, "label")?;
    non_empty(&index.text_content(label, &skip_controls(label)))
}

fn descendant_img_alt(index: &DomIndex<'_>, id: NodeId) -> Option<String> {
    for &child in index.children(id).iter() {
        if index.sets_aria_hidden(child) {
            continue;
        }
        if index.tag(child) == Some("img")
            && !index.is_invisible(child)
            && let Some(alt) = non_empty(index.attr(child, "alt").unwrap_or(""))
        {
            return Some(alt);
        }
        if let Some(alt) = descendant_img_alt(index, child) {
            return Some(alt);
        }
    }
    None
}
