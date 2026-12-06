use super::*;

// Walks the form subtree and collects (name, value) pairs from every
// text field (`<input>` / `<textarea>`) with a `name` attribute. Fields
// without `name` are not submittable per the HTML spec — same rule
// real browsers apply. Recursive so fields nested inside
// `<div>`/`<fieldset>` still surface.
//
// `submitter` (compat round 7 1a): the button that submitted the form —
// its own name / value join the list where it stands in tree order (an
// image button sends `name.x` / `name.y`, 0 here — no click point).
pub(super) fn collect_form_data(
    document: &dom::Document,
    form_id: NodeId,
    submitter: Option<NodeId>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk_form_subtree(document, form_id, submitter, &mut out);
    out
}

fn walk_form_subtree(
    document: &dom::Document,
    node_id: NodeId,
    submitter: Option<NodeId>,
    out: &mut Vec<(String, String)>,
) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type
        && Some(node_id) == submitter
        && !elem.attributes.contains_key("disabled")
    {
        let image = elem.tag_name == "input"
            && elem
                .attributes
                .get("type")
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("image"));
        let name = elem.attributes.get("name").cloned().unwrap_or_default();
        if image {
            let prefix = if name.is_empty() {
                String::new()
            } else {
                format!("{name}.")
            };
            out.push((format!("{prefix}x"), "0".into()));
            out.push((format!("{prefix}y"), "0".into()));
        } else if !name.is_empty() {
            let value = elem.attributes.get("value").cloned().unwrap_or_default();
            out.push((name, value));
        }
    } else if let NodeType::Element(elem) = &node.node_type
        && let Some(name) = elem.attributes.get("name")
        && !elem.attributes.contains_key("disabled")
    {
        match elem.tag_name.as_str() {
            "input" => {
                let input_type = elem
                    .attributes
                    .get("type")
                    .map(|t| t.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                match input_type.as_str() {
                    // Buttons submit their value only as the submitter
                    // (above).
                    "submit" | "button" | "reset" | "image" | "file" => {}
                    // Unchecked boxes aren't part of the form data at all;
                    // a checked one without a value sends "on".
                    "checkbox" | "radio" => {
                        if elem.attributes.contains_key("checked") {
                            let value = elem
                                .attributes
                                .get("value")
                                .cloned()
                                .unwrap_or_else(|| "on".into());
                            out.push((name.clone(), value));
                        }
                    }
                    _ => {
                        let value = elem.attributes.get("value").cloned().unwrap_or_default();
                        out.push((name.clone(), value));
                    }
                }
            }
            "textarea" => {
                let value = elem.attributes.get("value").cloned().unwrap_or_else(|| {
                    // Untouched <textarea>: its text content is the value.
                    node.children
                        .iter()
                        .filter_map(|c| document.text(*c))
                        .collect::<String>()
                });
                out.push((name.clone(), value));
            }
            "select" => {
                if let Some(value) = selected_option_value(document, node_id) {
                    out.push((name.clone(), value));
                }
            }
            _ => {}
        }
    }
    for child in &node.children {
        walk_form_subtree(document, *child, submitter, out);
    }
}

/// The `<option>` a `<select>` submits: the one marked `selected`, else
/// the first. Its `value` attribute, falling back to its text.
pub(crate) fn selected_option_value(document: &dom::Document, select_id: NodeId) -> Option<String> {
    fn options(document: &dom::Document, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = document.get(id) else {
            return;
        };
        for &child in &node.children {
            if document
                .element_data(child)
                .is_some_and(|e| e.tag_name == "option")
            {
                out.push(child);
            }
            options(document, child, out);
        }
    }
    let mut found = Vec::new();
    options(document, select_id, &mut found);
    let chosen = found
        .iter()
        .copied()
        .find(|&id| {
            document
                .element_data(id)
                .is_some_and(|e| e.attributes.contains_key("selected"))
        })
        .or_else(|| found.first().copied())?;
    let elem = document.element_data(chosen)?;
    Some(elem.attributes.get("value").cloned().unwrap_or_else(|| {
        document
            .get(chosen)
            .map(|n| {
                n.children
                    .iter()
                    .filter_map(|c| document.text(*c))
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    }))
}

// Percent-encode a single form field per `application/x-www-form-urlencoded`
// — unreserved chars pass through, spaces become `+`, everything else
// becomes `%HH` per UTF-8 byte. Good enough for a toy GET form; the
// spec's full algorithm has more nuance around CR/LF normalisation that
// real apps rarely depend on.
pub(super) fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(ch),
            ' ' => out.push('+'),
            _ => {
                let mut buf = [0u8; 4];
                let bytes = ch.encode_utf8(&mut buf);
                for &b in bytes.as_bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
        }
    }
    out
}

// Build the GET-form submission URL: `action` with the encoded query
// appended. If `action` already has a `?`, fields append with `&`;
// otherwise we introduce `?`. An empty data list returns `action`
// unchanged so a buttonless form with no fields still routes through
// the navigator (rare, but exercises the same path).
/// `name=value&...` in `application/x-www-form-urlencoded`. Shared by the
/// GET query string and the POST body.
pub(super) fn encode_form_body(data: &[(String, String)]) -> String {
    data.iter()
        .map(|(name, value)| format!("{}={}", url_encode(name), url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub(super) fn build_form_submit_url(action: &str, data: &[(String, String)]) -> String {
    let query = encode_form_body(data);
    if query.is_empty() {
        return action.to_string();
    }
    let separator = if action.contains('?') { '&' } else { '?' };
    format!("{action}{separator}{query}")
}

// Walks a stored hover/focus path back to its NodeId. The path is a
// sequence of child indices starting at the document's last root —
// matching the convention in `view::build_document_view`, which
// picks `roots().last()` as the visible page root, and the hit-test in
// `compute_hovered_hit`, which produces paths against the same tree.
// Layout child positions still mirror DOM child positions today (no
// anonymous boxes are produced), so a path computed against the layout
// tree resolves to the same NodeId here.
pub(super) fn node_id_for_dom_path(document: &dom::Document, path: &[usize]) -> Option<NodeId> {
    let mut current = *document.roots().last()?;
    for &idx in path {
        let node = document.get(current)?;
        current = *node.children.get(idx)?;
    }
    Some(current)
}
