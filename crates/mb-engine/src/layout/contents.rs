// `display: contents` (CSS Display 3 §2.5, compat round 4 3a): the element
// generates no box; its children take its place in its parent's box tree.
//
// The flattening happens once, at the layout entry, on a copy of the
// styled tree — so every layout path (block / inline runs / flex / grid /
// table legacy, and the taffy bridge's `native_child_slots`,
// `build_taffy_node`, `walk`) sees the same child list and none of them can
// iterate an unflattened one. `flattened_children` is the one function
// that decides that list (`layout_code_iterates_children_only_through_
// flattened_children` checks the entry still routes through it).
//
// The box-less element stays findable: each lifted child records it in
// `StyledNode::contents_ancestors` (innermost first) — link targets read an
// ancestor's `href`, the agent's index gives the element the union of its
// lifted boxes and clicks its first box with area.

use std::borrow::Cow;

use crate::{css::Value, dom::NodeType, style::StyledNode};

/// `display: contents` as specified (before the unusual-element and root
/// exceptions).
fn declares_contents(node: &StyledNode) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(k)) if k == "contents")
}

/// HTML's "unusual elements" for `display: contents` (HTML Rendering
/// §15.3.? / CSS Display 3 appendix B): replaced elements and the form
/// controls whose rendering is their own box. On these `contents` computes
/// to `none`. `<button>` is not on the list — a `contents` button renders
/// its children (Chrome too).
fn contents_acts_as_none(node: &StyledNode) -> bool {
    match &node.node_type {
        NodeType::Element(element) => matches!(
            element.tag_name.as_str(),
            "br" | "wbr"
                | "meter"
                | "progress"
                | "canvas"
                | "embed"
                | "object"
                | "audio"
                | "iframe"
                | "img"
                | "video"
                | "frame"
                | "frameset"
                | "input"
                | "textarea"
                | "select"
                | "svg"
        ),
        NodeType::Text(_) => false,
    }
}

/// The styled tree layout runs on: `root` itself when nothing in it is
/// `display: contents` (no copy), else a copy with every `contents`
/// element replaced by its children. The root acts as `block`.
pub(super) fn flatten_display_contents(root: &StyledNode) -> Cow<'_, StyledNode> {
    if !any_contents(root) {
        return Cow::Borrowed(root);
    }
    let mut copy = shallow_copy(root);
    if declares_contents(root) {
        copy.specified_values
            .insert("display".into(), Value::Keyword("block".into()));
    }
    copy.children = flattened_children(root);
    Cow::Owned(copy)
}

/// One walk, no recursion (page trees can be deep).
fn any_contents(root: &StyledNode) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if declares_contents(node) {
            return true;
        }
        stack.extend(node.children.iter());
    }
    false
}

/// `node` without its children.
fn shallow_copy(node: &StyledNode) -> StyledNode {
    StyledNode {
        node_id: node.node_id,
        node_type: node.node_type.clone(),
        specified_values: node.specified_values.clone(),
        children: Vec::new(),
        contents_ancestors: node.contents_ancestors.clone(),
    }
}

/// `node`'s children as boxes see them: a `display: contents` child is
/// replaced by its own (flattened) children, each recording the lifted
/// element in `contents_ancestors`; an unusual element's `contents` becomes
/// `display: none`. Each node is copied once (the recursion visits every
/// node of the tree exactly once).
pub(super) fn flattened_children(node: &StyledNode) -> Vec<StyledNode> {
    let mut out = Vec::with_capacity(node.children.len());
    for child in &node.children {
        if declares_contents(child) && !matches!(child.node_type, NodeType::Text(_)) {
            if contents_acts_as_none(child) {
                let mut hidden = shallow_copy(child);
                hidden
                    .specified_values
                    .insert("display".into(), Value::Keyword("none".into()));
                out.push(hidden);
                continue;
            }
            for mut lifted in flattened_children(child) {
                lifted.contents_ancestors.push(child.node_id);
                out.push(lifted);
            }
            continue;
        }
        let mut copy = shallow_copy(child);
        copy.children = flattened_children(child);
        out.push(copy);
    }
    out
}
