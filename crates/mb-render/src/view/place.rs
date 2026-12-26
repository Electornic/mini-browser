// The place a `#fragment` names: which box a link to it scrolls to.
//
// Mostly the element's own box. An empty anchor (`<a name="x"></a>`, the old
// way to name a place) has none, or one without height at the top of its
// line's text: its place is what comes next beside it, else its line, else the
// end of what comes before.

use std::collections::{HashMap, HashSet};

use super::scroll::{for_each_page_rect, union};
use super::*;
use crate::layout::{self, Rect};
use crate::style::StyledNode;

/// A box to scroll to, and the node whose box it is (or moves with).
pub type Place = (NodeId, Rect);

/// The place `node` names. `None` when it isn't rendered.
pub fn fragment_place(layout_root: &layout::LayoutBox, node: NodeId) -> Option<Place> {
    let path = styled_path(layout_root.styled_node()?, node)?;
    if path.iter().any(|n| layout::is_display_none(n)) {
        return None;
    }
    let (&target, around) = path.split_last()?;
    let boxes = Boxes::of(layout_root);
    let own = boxes.whole.get(&target.node_id).copied();
    if let Some(own) = own
        && (own.height > 0.0 || !is_empty_inline(target))
    {
        return Some((target.node_id, with_area(own)));
    }
    // (Moved off its line, up from under a header that stays on top.)
    let moved = layout::relative_offset(target, 0.0).map_or(0.0, |(_, dy)| dy);
    let on_line = own.and_then(|own| {
        let y = line_top(around, target, &boxes, own.y - moved)?;
        Some((target.node_id, Rect { y, ..own }))
    });
    let (next, before) = beside(around, target, &boxes);
    let (id, rect) = next
        .or(on_line)
        .or(before)
        .or(own.map(|own| (target.node_id, own)))?;
    let rect = Rect {
        y: rect.y + moved,
        ..rect
    };
    Some((id, with_area(rect)))
}

/// The view's boxes, by node.
struct Boxes {
    whole: HashMap<NodeId, Rect>,
    /// The last of several (the last line of a text).
    last: HashMap<NodeId, Rect>,
    each: Vec<(NodeId, Rect)>,
}

impl Boxes {
    fn of(layout_root: &layout::LayoutBox) -> Self {
        let (mut whole, mut last) = (HashMap::new(), HashMap::new());
        let mut each = Vec::new();
        for_each_page_rect(layout_root, |id, rect| {
            whole
                .entry(id)
                .and_modify(|seen| *seen = union(*seen, rect))
                .or_insert(rect);
            last.entry(id)
                .and_modify(|seen: &mut Rect| {
                    if rect.y > seen.y {
                        *seen = rect;
                    }
                })
                .or_insert(rect);
            each.push((id, rect));
        });
        Self { whole, last, each }
    }

    /// Whether `node` is something to see where it stands in the document.
    fn show(&self, node: &StyledNode) -> bool {
        !node.is_generated()
            && !layout::is_out_of_flow(node)
            && self
                .whole
                .get(&node.node_id)
                .is_some_and(|r| r.height > 0.0)
    }
}

/// An inline box, which without content has no height. One taken out of the
/// line, or that is a box of its own on it, is where it was put.
fn is_empty_inline(node: &StyledNode) -> bool {
    layout::is_inline_level(node)
        && !layout::is_atomic_inline(node)
        && !layout::is_out_of_flow(node)
        && !layout::is_floated(node)
}

/// The top of the line that `y` is in, among the text and pictures
/// that share `target`'s lines.
fn line_top(around: &[&StyledNode], target: &StyledNode, boxes: &Boxes, y: f32) -> Option<f32> {
    // The line is of the nearest block; its inline children next to each
    // other fill lines together.
    let block = around
        .iter()
        .rposition(|n| !layout::is_inline_level(n) || layout::is_atomic_inline(n))?;
    let inside = around.get(block + 1).copied().unwrap_or(target);
    let children = &around[block].children;
    let at = children.iter().position(|c| std::ptr::eq(c, inside))?;
    let inline = |n: &&StyledNode| layout::is_inline_level(n);
    let mut stack: Vec<&StyledNode> = children[..at].iter().rev().take_while(inline).collect();
    stack.extend(children[at..].iter().take_while(inline));
    let mut content = HashSet::new();
    while let Some(node) = stack.pop() {
        if !boxes.show(node) || layout::is_floated(node) {
            continue;
        }
        if node.children.is_empty() || layout::is_atomic_inline(node) {
            content.insert(node.node_id);
        } else {
            stack.extend(&node.children);
        }
    }
    let y = y + 0.5; // (what rounding leaves between two lines)
    let on_line = |r: &Rect| r.y <= y && y < r.y + r.height;
    boxes
        .each
        .iter()
        .filter(|(id, rect)| content.contains(id) && on_line(rect))
        .map(|(_, rect)| rect.y)
        .reduce(f32::min)
}

/// What comes next in document order, and the end of what comes before — no
/// further than the box that holds `target`, else that box.
fn beside(
    around: &[&StyledNode],
    target: &StyledNode,
    boxes: &Boxes,
) -> (Option<Place>, Option<Place>) {
    let whole = |n: &StyledNode| (n.node_id, boxes.whole[&n.node_id]);
    let mut next = first_shown(&target.children, boxes).map(whole);
    let mut before = None;
    let mut inside = target;
    for &parent in around.iter().rev() {
        let mut children = parent.children.iter();
        let Some(at) = children.position(|c| std::ptr::eq(c, inside)) else {
            break;
        };
        next = next.or_else(|| first_shown(&parent.children[at + 1..], boxes).map(whole));
        if next.is_some() {
            return (next, None);
        }
        before = before.or_else(|| {
            let ahead = parent.children[..at].iter();
            let last = ahead.rev().find(|n| boxes.show(n))?;
            let rect = boxes.last[&last.node_id];
            let foot = Rect {
                y: rect.y + rect.height,
                height: 0.0,
                ..rect
            };
            // (Text and the like: on its last line.)
            let inline = layout::is_inline_level(last);
            Some((last.node_id, if inline { rect } else { foot }))
        });
        inside = parent;
        if boxes.whole.contains_key(&parent.node_id) {
            break;
        }
    }
    let holder = || Some((inside.node_id, *boxes.whole.get(&inside.node_id)?));
    (None, before.or_else(holder))
}

/// The first of `nodes` and what they hold that shows, in document order.
fn first_shown<'a>(nodes: &'a [StyledNode], boxes: &Boxes) -> Option<&'a StyledNode> {
    let mut stack: Vec<_> = nodes.iter().rev().collect();
    while let Some(node) = stack.pop() {
        if boxes.show(node) {
            return Some(node);
        }
        if !layout::is_out_of_flow(node) {
            stack.extend(node.children.iter().rev());
        }
    }
    None
}

/// A box without area is cut away by the first clip.
fn with_area(rect: Rect) -> Rect {
    Rect {
        width: rect.width.max(1.0),
        height: rect.height.max(1.0),
        ..rect
    }
}

/// From `root` to `node`. (No recursion: page trees can be deep.)
fn styled_path(root: &StyledNode, node: NodeId) -> Option<Vec<&StyledNode>> {
    let mut path: Vec<&StyledNode> = Vec::new();
    let mut stack = vec![(root, 0)];
    while let Some((at, depth)) = stack.pop() {
        path.truncate(depth);
        path.push(at);
        // (A `display: contents` element: the first it holds that shows.)
        let stands_in = at.contents_ancestors.contains(&node) && !layout::is_display_none(at);
        if (at.node_id == node || stands_in) && !at.is_generated() {
            return Some(path);
        }
        stack.extend(at.children.iter().rev().map(|child| (child, depth + 1)));
    }
    None
}
