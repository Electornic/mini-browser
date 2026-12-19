// Where a partial layout could start (compat round 8 4단계 — diagnostics
// first). A rebuild that restyled a few boxes could lay out again only the
// subtree of a **layout boundary** above them — a box whose outer size
// can't depend on its content — and keep the old layout everywhere else.
// Before building that, this says, for a real rebuild, whether such a
// boundary exists above every changed box and whether the new layout
// really changed nothing outside those subtrees (what the partial layout's
// result check would find). `frame_replay` prints it on enwiki's table of
// contents frames.
//
// A boundary (first, conservative rule — docs/compat-round8.md 4단계): a
// block, flex or grid box with a `px` width and a `px` height (and no
// `%` or content-keyword min/max), an overflow other than `visible` in
// both axes (so a flex or grid parent's automatic minimum is 0, not the
// content's), not floated, not absolutely or fixed positioned, and with no
// fixed descendant and no absolute descendant unless it is positioned
// itself (theirs is then its containing block). Never the changed box
// itself: its own style moved.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::layout::BoxKey;

/// [`super::style_changes`]' finding on partial layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Boundaries {
    /// The nearest boundary above each changed box (old view).
    pub boundaries: BTreeSet<BoxKey>,
    /// Changed boxes with no boundary above them.
    pub unbounded: BTreeSet<BoxKey>,
    /// Boxes that moved, came or went outside every boundary's subtree —
    /// a boundary box moving included. Non-empty: the result check would
    /// have sent the frame to a whole layout.
    pub changed_outside: BTreeSet<BoxKey>,
    /// Boundaries that are not boundaries any more in the new view (a box
    /// inside became fixed, or absolute under an unpositioned one).
    pub broken: BTreeSet<BoxKey>,
}

impl Boundaries {
    /// A partial layout of [`Boundaries::boundaries`] would have given this
    /// frame's layout: every change is under a boundary and nothing moved
    /// outside them.
    pub fn would_hold(&self) -> bool {
        !self.boundaries.is_empty()
            && self.unbounded.is_empty()
            && self.changed_outside.is_empty()
            && self.broken.is_empty()
    }
}

/// Whether `node`'s box is a layout boundary by its own style (the
/// subtree conditions are checked by the caller).
pub fn is_layout_boundary_style(node: &style::StyledNode) -> bool {
    let keyword = |name: &str| match node.value(name) {
        Some(css::Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    };
    let px = |name: &str| matches!(node.value(name), Some(css::Value::Length(_, css::Unit::Px)));
    let no_limit = |name: &str| match node.value(name) {
        None => true,
        Some(css::Value::Length(_, css::Unit::Px)) => true,
        Some(css::Value::Keyword(k)) => {
            k.eq_ignore_ascii_case("none") || k.eq_ignore_ascii_case("auto")
        }
        _ => false,
    };
    let clips = |axis: &str| {
        let value = keyword(axis).or_else(|| keyword("overflow"));
        matches!(
            value.as_deref(),
            Some("hidden" | "auto" | "scroll" | "clip")
        )
    };
    !matches!(node.node_type, dom::NodeType::Text(_))
        && px("width")
        && px("height")
        && ["min-width", "max-width", "min-height", "max-height"]
            .into_iter()
            .all(no_limit)
        && clips("overflow-x")
        && clips("overflow-y")
        && keyword("float").is_none_or(|f| f == "none")
        && !matches!(keyword("position").as_deref(), Some("absolute" | "fixed"))
        && !matches!(
            keyword("display").as_deref(),
            Some("inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "none")
        )
}

fn position(layout_box: &layout::LayoutBox) -> Option<String> {
    match layout_box.styled_node()?.value("position") {
        Some(css::Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    }
}

/// Whether no descendant of `layout_box` is placed against something
/// outside it: no fixed box, and no absolute box unless `layout_box` is
/// positioned (then it is theirs).
fn keeps_its_positioned_descendants(layout_box: &layout::LayoutBox) -> bool {
    let positioned = matches!(position(layout_box).as_deref(), Some("relative" | "sticky"));
    let mut stack: Vec<&layout::LayoutBox> = layout_box.children.iter().collect();
    while let Some(b) = stack.pop() {
        match position(b).as_deref() {
            Some("fixed") => return false,
            Some("absolute") if !positioned => return false,
            _ => {}
        }
        stack.extend(b.children.iter());
    }
    true
}

fn is_boundary(layout_box: &layout::LayoutBox) -> bool {
    matches!(
        layout_box.box_type,
        layout::BoxType::BlockNode(_) | layout::BoxType::FlexNode(_) | layout::BoxType::GridNode(_)
    ) && layout_box
        .styled_node()
        .is_some_and(is_layout_boundary_style)
        && keeps_its_positioned_descendants(layout_box)
}

/// The nearest boundary above each box of `changed` in `root` — or at it,
/// for the boxes of `hosts` (a box whose own style stayed, where a new box
/// came in).
fn boundaries_above(
    root: &layout::LayoutBox,
    changed: &BTreeSet<BoxKey>,
    hosts: &BTreeSet<BoxKey>,
) -> BTreeMap<BoxKey, Option<BoxKey>> {
    // Iterative walk with the ancestor chain (the tree can be very deep).
    let mut above: BTreeMap<BoxKey, Option<BoxKey>> = BTreeMap::new();
    let mut memo: BTreeMap<*const layout::LayoutBox, bool> = BTreeMap::new();
    let mut chain: Vec<&layout::LayoutBox> = Vec::new();
    let mut stack: Vec<(&layout::LayoutBox, usize)> = vec![(root, 0)];
    while let Some((b, depth)) = stack.pop() {
        chain.truncate(depth);
        if let Some(key) = b.styled_node().map(BoxKey::of)
            && changed.contains(&key)
            && !above.contains_key(&key)
        {
            let at = hosts.contains(&key).then_some(b);
            let nearest = at
                .into_iter()
                .chain(chain.iter().rev().copied())
                .find(|ancestor| {
                    *memo
                        .entry(*ancestor as *const _)
                        .or_insert_with(|| is_boundary(ancestor))
                });
            above.insert(key, nearest.and_then(|b| b.styled_node()).map(BoxKey::of));
        }
        chain.push(b);
        for child in b.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    above
}

/// The keys of the boxes under (not at) the boxes of `boundaries`.
fn keys_under(root: &layout::LayoutBox, boundaries: &BTreeSet<BoxKey>) -> BTreeSet<BoxKey> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<(&layout::LayoutBox, bool)> = vec![(root, false)];
    while let Some((b, under)) = stack.pop() {
        let key = b.styled_node().map(BoxKey::of);
        if under && let Some(key) = key {
            out.insert(key);
        }
        let next = under || key.is_some_and(|k| boundaries.contains(&k));
        for child in &b.children {
            stack.push((child, next));
        }
    }
    out
}

/// For each box of `keys` in `root`, the nearest ancestor with a key that
/// `old_keys` has (where a box that came in a rebuild hangs in the old
/// view).
fn nearest_old_ancestors(
    root: &layout::LayoutBox,
    keys: &BTreeSet<BoxKey>,
    old_keys: &BTreeSet<BoxKey>,
) -> BTreeSet<BoxKey> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<(&layout::LayoutBox, Option<BoxKey>)> = vec![(root, None)];
    while let Some((b, old_ancestor)) = stack.pop() {
        let key = b.styled_node().map(BoxKey::of);
        if let Some(key) = key
            && keys.contains(&key)
            && let Some(ancestor) = old_ancestor
        {
            out.insert(ancestor);
        }
        let next = key.filter(|k| old_keys.contains(k)).or(old_ancestor);
        for child in &b.children {
            stack.push((child, next));
        }
    }
    out
}

pub(super) fn boundaries(
    old: &layout::LayoutBox,
    new: &layout::LayoutBox,
    changes: &StyleChanges,
    old_keys: &BTreeSet<BoxKey>,
) -> Boundaries {
    // Restyled and gone boxes are in the old view, and their boundary is
    // above them; a box that came hangs under its nearest old ancestor,
    // which may be the boundary itself unless its own style changed too.
    let mut changed: BTreeSet<BoxKey> = changes.restyled.keys().copied().collect();
    changed.extend(changes.disappeared.iter().copied());
    let hosts: BTreeSet<BoxKey> = nearest_old_ancestors(new, &changes.appeared, old_keys)
        .into_iter()
        .filter(|key| !changed.contains(key))
        .collect();
    changed.extend(hosts.iter().copied());
    let mut report = Boundaries::default();
    if changed.is_empty() {
        return report;
    }
    let above = boundaries_above(old, &changed, &hosts);
    for key in &changed {
        match above.get(key).copied().flatten() {
            Some(boundary) => {
                report.boundaries.insert(boundary);
            }
            None => {
                report.unbounded.insert(*key);
            }
        }
    }
    // A boundary still has to be one in the new view: a box inside that
    // became fixed (or absolute under an unpositioned one) is placed
    // against something outside it.
    let mut stack = vec![new];
    while let Some(b) = stack.pop() {
        if let Some(key) = b.styled_node().map(BoxKey::of)
            && report.boundaries.contains(&key)
            && !is_boundary(b)
        {
            report.broken.insert(key);
        }
        stack.extend(b.children.iter());
    }
    // What the chosen boundaries' subtrees hold, in each view: a box that
    // moved has to be inside in both (one moved out of a scroller into a
    // box outside it is placed where a partial layout won't reach), one
    // that came inside in the new view, one that went in the old.
    let inside_old = keys_under(old, &report.boundaries);
    let inside_new = keys_under(new, &report.boundaries);
    for key in &changes.moved {
        if !(inside_old.contains(key) && inside_new.contains(key)) {
            report.changed_outside.insert(*key);
        }
    }
    for key in &changes.appeared {
        if !inside_new.contains(key) {
            report.changed_outside.insert(*key);
        }
    }
    for key in &changes.disappeared {
        if !inside_old.contains(key) {
            report.changed_outside.insert(*key);
        }
    }
    report
}
