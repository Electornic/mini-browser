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
// 3. A closed `<details>` (compat round 5 1a, D3): only its first
//    `<summary>` child makes boxes — the rest of its children (text
//    included) make none. Chrome hides them through the details' shadow
//    slot, so author `display` can't bring them back; that is why this is
//    here and not a UA `display: none` rule (`is_hidden_by_ua` — author
//    wins). Without a `<summary>` nothing is hidden (Chrome makes a
//    "Details" summary — not modelled, the content stays observed).
//
// 4. Generated content (compat round 5 4a): an element's `::before` /
//    `::after` boxes (built by the style pass, `GeneratedContent::
//    before_box`/`after_box`) become its first and last child, and go
//    through the same fix-ups as any child (a `display: block` pseudo in an
//    inline makes it a block). They keep the host's `NodeId` and are told
//    apart by `StyledNode::pseudo`. The copied host keeps its name text but
//    drops the boxes (they are children now). Generated content is on most
//    pages, so most layouts copy.
//
// The copy happens only when one of the four occurs — so every layout path (block / inline runs / flex / grid /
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

use super::inline::{is_inline_node, is_splittable_inline};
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
            || closed_details_summary(node).is_some()
            || node.generated.as_ref().is_some_and(|g| g.has_boxes())
            || (is_splittable_inline(node) && node.children.iter().any(is_block_level))
        {
            return true;
        }
        stack.extend(node.children.iter());
    }
    false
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

/// `node` without its children (and without its generated boxes, which
/// [`flattened_children`] makes children; the name text stays).
fn shallow_copy(node: &StyledNode) -> StyledNode {
    StyledNode {
        node_id: node.node_id,
        node_type: node.node_type.clone(),
        specified_values: node.specified_values.clone(),
        children: Vec::new(),
        contents_ancestors: node.contents_ancestors.clone(),
        generated: node.generated.as_ref().map(|g| {
            Box::new(crate::style::GeneratedContent {
                before: g.before.clone(),
                after: g.after.clone(),
                before_box: None,
                after_box: None,
            })
        }),
        pseudo: node.pseudo,
    }
}

/// `node`'s children as boxes see them (both fix-ups applied below them):
/// a `display: contents` child is
/// replaced by its own (flattened) children, each recording the lifted
/// element in `contents_ancestors`; an unusual element's `contents` becomes
/// `display: none`. Each node is copied once (the recursion visits every
/// node of the tree exactly once).
/// For a closed `<details>` with a `<summary>` child: the index of its
/// first `<summary>` child (the only child that makes boxes).
fn closed_details_summary(node: &StyledNode) -> Option<usize> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    if element.tag_name != "details" || element.attributes.contains_key("open") {
        return None;
    }
    node.children.iter().position(
        |child| matches!(&child.node_type, NodeType::Element(e) if e.tag_name == "summary"),
    )
}

pub(super) fn flattened_children(node: &StyledNode) -> Vec<StyledNode> {
    let summary = closed_details_summary(node);
    let generated = node.generated.as_deref();
    let before = generated.and_then(|g| g.before_box.as_ref());
    let after = generated.and_then(|g| g.after_box.as_ref());
    let kept = node
        .children
        .iter()
        .enumerate()
        .filter(|(index, _)| summary.is_none_or(|s| s == *index))
        .map(|(_, child)| child);
    let mut out = Vec::with_capacity(node.children.len() + 2);
    for child in before.into_iter().chain(kept).chain(after) {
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
