// The box tree layout runs on, prepared once at the layout entry (compat
// round 4 step 3): two fix-ups of the styled tree, decided in one copy.
//
// 1. `display: contents` (CSS Display 3 §2.5, 3a): the element generates no
//    box; its children take its place in its parent's box tree.
// 2. Block-in-inline (CSS 2.1 §9.2.1.1, 3b): an inline element holding a
//    block-level child is laid out as a block box. Chrome splits the inline
//    around the block (anonymous block boxes) — the block child gets the
//    container's width and the inline's fragments sit on lines before and
//    after it; its box (`getBoundingClientRect`) is their union, which the
//    block box here equals. Before, the inline was one unbreakable atom and
//    its block children sat side by side (apple's footnote `<p>`s, 2,947px).
//
// The copy happens only when one of the two occurs — so every layout path (block / inline runs / flex / grid /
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

use super::inline::is_inline_node;
use super::{has_float, is_display_none, is_layout_whitespace_text, is_out_of_flow};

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

/// The styled tree layout runs on: `root` itself when neither fix-up
/// applies anywhere (no copy), else a copy with every `contents` element
/// replaced by its children and every inline holding a block made a block.
/// A `contents` root acts as `block`.
pub(super) fn prepare(root: &StyledNode) -> Cow<'_, StyledNode> {
    if !needs_copy(root) {
        return Cow::Borrowed(root);
    }
    let mut copy = shallow_copy(root);
    if declares_contents(root) {
        copy.specified_values
            .insert("display".into(), Value::Keyword("block".into()));
    }
    copy.children = flattened_children(root);
    blockify_if_holding_a_block(&mut copy);
    Cow::Owned(copy)
}

/// One walk, no recursion (page trees can be deep): a `contents` element,
/// or an inline whose own children include a block-level one. (A chain of
/// inlines around a block always has such an innermost inline.)
fn needs_copy(root: &StyledNode) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if declares_contents(node)
            || (is_splittable_inline(node) && node.children.iter().any(is_block_level))
        {
            return true;
        }
        stack.extend(node.children.iter());
    }
    false
}

/// An inline box that CSS splits around a block child: an element laid
/// out as plain `inline` (not an inline-block / inline-flex atom, not a
/// replaced element or form control — those are atomic boxes).
fn is_splittable_inline(node: &StyledNode) -> bool {
    let NodeType::Element(element) = &node.node_type else {
        return false;
    };
    let plain_inline = match node.value("display") {
        None => true,
        Some(Value::Keyword(k)) => k == "inline",
        Some(_) => false,
    };
    plain_inline
        && is_inline_node(node)
        && !matches!(
            element.tag_name.as_str(),
            "img" | "input" | "select" | "textarea" | "button" | "svg" | "br" | "wbr"
        )
}

/// An in-flow child that is a block-level box (not inline-level, not
/// `display: none`, not a float or an absolute / fixed box — those don't
/// split an inline).
fn is_block_level(child: &StyledNode) -> bool {
    !is_inline_node(child)
        && !is_display_none(child)
        && !is_out_of_flow(child)
        && !has_float(child)
        && !is_layout_whitespace_text(child)
}

/// 3b on a copied node whose children are already prepared (so an inner
/// inline that became a block counts as block-level here).
fn blockify_if_holding_a_block(node: &mut StyledNode) {
    if is_splittable_inline(node) && node.children.iter().any(is_block_level) {
        node.specified_values
            .insert("display".into(), Value::Keyword("block".into()));
    }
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

/// `node`'s children as boxes see them (both fix-ups applied below them):
/// a `display: contents` child is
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
        blockify_if_holding_a_block(&mut copy);
        out.push(copy);
    }
    out
}
