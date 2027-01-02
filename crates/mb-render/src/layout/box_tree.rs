// The box tree layout runs on, prepared once at the layout entry (compat
// round 4 step 3): fix-ups of the styled tree, made in one walk.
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
// 5. `display: -webkit-box` / `-webkit-inline-box` (compat round 5 4c):
//    Chrome's legacy flexbox. Vertical with a `-webkit-line-clamp` it is a
//    block container whose lines are clamped (CSS Overflow 4's legacy
//    rule — Blink lays that combination out as block flow); otherwise a
//    `flex` / `inline-flex` box with `-webkit-box-orient` / `-pack` /
//    `-align` as direction / justify / align and its items' `-webkit-box-
//    flex` as both grow and shrink (default 0 — items don't shrink). A
//    `-webkit-line-clamp` that doesn't apply is dropped from the copy, so
//    layout reads that property alone (`layout::line_clamp`).
//
// 6. The text right in a flex or grid container (WPT `wpt-shrink`): a run of
//    text nodes is one anonymous item (css-flexbox §4), so the white space
//    at the run's ends collapses away. A text node is an item of its own
//    here: the run's outer spaces go, and one space between two nodes
//    (React writes `3<!-- --> items`) stays, at the end of the first. A node
//    of white space alone makes no box, so its space goes there too.
//
// 7. An inline that says a width in a `<button>` with `display: flex` or
//    `grid` (WPT `wpt-shrink`): that is laid out on a line, but it is an item,
//    so a block. A button around a `<span>` that is a flex or grid box itself is
//    an `inline-flex` or `inline-grid`, so what is in it are items.
//
// 8. The text right in an `<a>` or `<label>` with `display: flex` or `grid`,
//    and in the flex and grid boxes in one: a run of texts and `<br>`s gets the
//    anonymous block of css-flexbox §4, so it has lines, as tall as its
//    `line-height` and where `text-align` puts them. (Elsewhere bare text is one
//    glyph row so far, docs/gotchas/layout.md. Such a link used to be laid out
//    on a line, and the links of a menu were as tall as one.) The block has the
//    `NodeId` of the first node in it, and `Pseudo::Text`. An `<svg>` there that
//    has a `viewBox` and no size is as wide as its box, as on a line, not 300×150
//    (`properties::svg_fill_size`).
//
// 9. Such a link that is a block was on a line before it was one: there it was
//    as wide as its content, and `align="center"` moved it. A width that isn't
//    read (`min-content`, `max-width: max-content`) is `fit-content` for it,
//    and what `align` says (HTML §15.3.3, "align descendants") is in its margins.
//
// 10. The `place-*` shorthands of such a link that is a grid, and of its items,
//    are said as the longhands they are of: those are what taffy is told of.
//    (On a line `text-align` put its pictures where they go.)
//
// The tree is fixed up in place when layout owns it (the per-frame view —
// compat round 6 3a; before, any of them meant a deep copy of the whole
// tree, most of round 5's enwiki regression), and copied only when a caller
// lends it and one of them occurs — so every layout path (block / inline runs / flex / grid /
// table legacy, and the taffy bridge's `native_child_slots`,
// `build_taffy_node`, `walk`) sees the same child list and none of them can
// iterate an unflattened one. `flatten_children` is the one function
// that decides that list (`layout_code_iterates_children_only_through_
// flattened_children` checks the entry still routes through it).
//
// The box-less element stays findable: each lifted child records it in
// `StyledNode::contents_ancestors` (innermost first) — link targets read an
// ancestor's `href`, the agent's index gives the element the union of its
// lifted boxes and clicks its first box with area.

use std::borrow::Cow;

use crate::{
    css::{
        Unit, Value,
        calc::{Calc, CalcSum},
    },
    dom::{ElementData, NodeType},
    style::{NodeStyle, Pseudo, PseudoPart, StyledNode},
};

use super::flex::is_flex_container;
use super::grid::is_grid_container;
use super::inline::{is_inline_node, is_splittable_inline};
use super::line_flow::collapsible_text;
use super::properties::svg_fill_ratio;
use super::{
    has_float, is_display_none, is_document_white_space, is_layout_whitespace_text, is_out_of_flow,
};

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
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => true,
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

/// A styled tree handed to layout: lent (tests, probes that keep the tree)
/// or given (the per-frame view — `build_document_view` has no use for the
/// tree after layout, so the fix-ups happen in place, no copy).
pub trait StyledRoot {
    /// The prepared tree: a `Cow` for a lent tree, the tree itself (boxed —
    /// the root struct moves, nothing below it) for a given one.
    type Prepared: std::ops::Deref<Target = StyledNode>;

    /// The box tree layout runs on (see [`prepare`]).
    fn into_box_tree(self) -> Self::Prepared;
}

/// A lent tree stays borrowed when nothing applies, else is cloned once and
/// fixed up.
impl<'a> StyledRoot for &'a StyledNode {
    type Prepared = Cow<'a, StyledNode>;

    fn into_box_tree(self) -> Cow<'a, StyledNode> {
        if !needs_fixups(self) {
            return Cow::Borrowed(self);
        }
        let mut root = self.clone();
        prepare_root(&mut root);
        Cow::Owned(root)
    }
}

/// A given tree is fixed up in place (compat round 6 3a — the deep copy
/// was most of the round 5 enwiki regression).
impl StyledRoot for StyledNode {
    type Prepared = Box<StyledNode>;

    fn into_box_tree(mut self) -> Box<StyledNode> {
        prepare_root(&mut self);
        Box::new(self)
    }
}

/// The styled tree layout runs on, every `contents` element replaced by
/// its children, every inline holding a block made a block (and the other
/// fix-ups above). A `contents` root acts as `block`.
pub(super) fn prepare<R: StyledRoot>(root: R) -> R::Prepared {
    root.into_box_tree()
}

fn prepare_root(root: &mut StyledNode) {
    let contents = declares_contents(root);
    flatten_children(root);
    map_webkit_box(root);
    trim_item_texts(root);
    if contents {
        root.own_mut()
            .specified_values
            .insert("display".into(), Value::Keyword("block".into()));
    }
    blockify_if_holding_a_block(root);
    fix_items_of_inline_tags(root);
}

/// One walk, no recursion (page trees can be deep): a `contents` element,
/// or an inline whose own children include a block-level one. (A chain of
/// inlines around a block always has such an innermost inline.)
fn needs_fixups(root: &StyledNode) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if declares_contents(node)
            || closed_details_summary(node).is_some()
            || node.generated.as_ref().is_some_and(|g| g.has_boxes())
            || is_webkit_box(node)
            || node.specified_values.contains_key(LINE_CLAMP)
            || (is_splittable_inline(node) && node.children.iter().any(is_block_level))
            || !trimmed_item_texts(node).is_empty()
            || !items_with_a_width(node).is_empty()
            || super::inline::is_link_like_flex_box(node)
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

/// 3b on a node whose children are already prepared (so an inner inline
/// that became a block counts as block-level here).
fn blockify_if_holding_a_block(node: &mut StyledNode) {
    if is_splittable_inline(node) && node.children.iter().any(is_block_level) {
        node.own_mut()
            .specified_values
            .insert("display".into(), Value::Keyword("block".into()));
    }
}

/// The generated boxes of `node`, taken out (they become its children; the
/// name text stays in `generated`).
fn take_generated_boxes(node: &mut StyledNode) -> (Option<StyledNode>, Option<StyledNode>) {
    if !node.generated.as_ref().is_some_and(|g| g.has_boxes()) {
        return (None, None);
    }
    match node.own_mut().generated.as_deref_mut() {
        Some(g) => (g.before_box.take(), g.after_box.take()),
        None => (None, None),
    }
}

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

/// A `contents` child (not a text node — `display` on text is inherited
/// noise) — it is replaced by its children or, on an unusual element, made
/// `display: none`.
fn is_contents_child(child: &StyledNode) -> bool {
    declares_contents(child) && !matches!(child.node_type, NodeType::Text(_))
}

/// Make `node`'s children the list boxes see (all fix-ups applied below
/// them): its generated boxes first and last, a closed `<details>`' only
/// its summary, a `display: contents` child replaced by its own (flattened)
/// children, each recording the lifted element in `contents_ancestors`; an
/// unusual element's `contents` becomes `display: none`. Each node is
/// visited once. `layout_code_iterates_children_only_through_flattened_
/// children` holds the layout entry to this function's caller.
pub(super) fn flatten_children(node: &mut StyledNode) {
    let summary = closed_details_summary(node);
    let (before, after) = take_generated_boxes(node);
    let restructures = summary.is_some()
        || before.is_some()
        || after.is_some()
        || node.children.iter().any(is_contents_child);
    if restructures {
        let children = std::mem::take(&mut node.children);
        let mut out = Vec::with_capacity(children.len() + 2);
        let kept = children
            .into_iter()
            .enumerate()
            .filter(|(index, _)| summary.is_none_or(|s| s == *index))
            .map(|(_, child)| child);
        for mut child in before.into_iter().chain(kept).chain(after) {
            if is_contents_child(&child) {
                if contents_acts_as_none(&child) {
                    child.children = Vec::new();
                    take_generated_boxes(&mut child);
                    child
                        .own_mut()
                        .specified_values
                        .insert("display".into(), Value::Keyword("none".into()));
                    out.push(child);
                    continue;
                }
                flatten_children(&mut child);
                let lifted_through = child.node_id;
                for mut lifted in child.children {
                    lifted.own_mut().contents_ancestors.push(lifted_through);
                    out.push(lifted);
                }
                continue;
            }
            prepare_box(&mut child);
            out.push(child);
        }
        node.children = out;
    } else {
        for child in &mut node.children {
            prepare_box(child);
        }
    }
    if is_webkit_box(node) && !clamps_lines(node) {
        for item in &mut node.children {
            webkit_box_item(item);
        }
    }
}

/// A node that keeps its box: its children flattened, then 5 and 3b on it.
fn prepare_box(node: &mut StyledNode) {
    flatten_children(node);
    map_webkit_box(node);
    trim_item_texts(node);
    blockify_if_holding_a_block(node);
}

/// 7, 8 and 9, on the whole tree once the rest is done. A tag that is an item
/// itself, a float or out of the flow is a flex or grid box, and its items are
/// ones.
fn fix_items_of_inline_tags(root: &mut StyledNode) {
    let mut stack = vec![(root, false, false, None)];
    while let Some((node, is_box, in_a_link, align)) = stack.pop() {
        let has_items = is_flex_container(node) || is_grid_container(node);
        let is_a_line = !is_box && is_inline_node(node) && !super::inline::is_inline_block(node);
        let is_a_button_around_boxes = has_items
            && is_a_line
            && (node.children.iter()).any(super::inline::is_link_like_flex_box);
        if is_a_button_around_boxes {
            let grid = is_grid_container(node);
            set(
                node,
                "display",
                if grid { "inline-grid" } else { "inline-flex" },
            );
        }
        let is_a_line = is_a_line && !is_a_button_around_boxes;
        let in_a_link = in_a_link
            || is_a_button_around_boxes
            || !is_box && super::inline::is_link_like_flex_box(node);
        if has_items && is_a_line {
            for index in items_with_a_width(node) {
                set(&mut node.children[index], "display", "block");
            }
        } else if has_items && in_a_link {
            wrap_texts(node);
            fit_pictures(node);
        }
        if is_grid_container(node) && super::inline::is_link_like_flex_box(node) {
            say_where_items_go(node);
        }
        let holds_boxes = has_items && !is_a_line;
        let align = align_of_blocks_in(node, align);
        for child in &mut node.children {
            let is_box = holds_boxes || has_float(child) || is_out_of_flow(child);
            // (`inline-flex` is on a line: `text-align` puts it there.)
            let is_block = !is_box && !super::inline::is_inline_block(child);
            if is_block && super::inline::is_link_like_flex_box(child) {
                fit_and_align(child, align);
            }
            stack.push((child, is_box, in_a_link, align));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum BlockAlign {
    Center,
    Right,
}

/// Where the blocks in `node` go that are narrower than it: what `align` or
/// `<center>` says there, or what they say around it (`outer`), as long as the
/// `text-align` that comes from the same place holds.
fn align_of_blocks_in(node: &StyledNode, outer: Option<BlockAlign>) -> Option<BlockAlign> {
    let NodeType::Element(element) = &node.node_type else {
        return outer;
    };
    let said = match element.tag_name.as_str() {
        "center" => Some("center"),
        "div" | "p" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "caption" => {
            element.attributes.get("align").map(|align| align.trim())
        }
        _ => None,
    };
    let own = match said {
        Some(said) if said.eq_ignore_ascii_case("center") => Some(BlockAlign::Center),
        Some(said) if said.eq_ignore_ascii_case("right") => Some(BlockAlign::Right),
        Some(_) => None,
        None => outer,
    };
    let holds = match own? {
        BlockAlign::Center => "center",
        BlockAlign::Right => "right",
    };
    own.filter(|_| keyword(node, "text-align") == Some(holds))
}

/// 10 on the grid `node`.
fn say_where_items_go(node: &mut StyledNode) {
    fn say(node: &mut StyledNode, both: &str, each: [&str; 2]) {
        let Some(place) = keyword(node, both).map(String::from) else {
            return;
        };
        for name in each {
            if matches!(keyword(node, name), None | Some("auto")) {
                set(node, name, &place);
            }
        }
    }
    say(node, "place-items", ["align-items", "justify-items"]);
    say(node, "place-content", ["align-content", "justify-content"]);
    for child in &mut node.children {
        say(child, "place-self", ["align-self", "justify-self"]);
    }
}

/// 9 on the link `node`.
fn fit_and_align(node: &mut StyledNode, align: Option<BlockAlign>) {
    let is_content = |k: &str| k.ends_with("-content");
    let fits = match keyword(node, "width") {
        Some("max-content" | "fit-content" | "-moz-fit-content") => false,
        Some(width) if is_content(width) => true,
        Some("auto") => keyword(node, "max-width").is_some_and(is_content),
        Some(_) => false,
        None => node.value("width").is_none() && keyword(node, "max-width").is_some_and(is_content),
    };
    if fits {
        set(node, "width", "fit-content");
    }
    let Some(align) = align else { return };
    let has_width =
        !matches!(keyword(node, "width"), Some("auto")) && node.value("width").is_some();
    let sides: &[&str] = match align {
        BlockAlign::Center => &["margin-left", "margin-right"],
        BlockAlign::Right => &["margin-left"],
    };
    // A link as wide as its line keeps its margins, whatever its `max-width`.
    let has_margin = |side: &&str| match node.value(side) {
        None => false,
        Some(Value::Length(margin, _)) => *margin != 0.0,
        Some(_) => true,
    };
    let has_margins = ["margin-left", "margin-right"].iter().any(has_margin);
    let moves = has_width || !sides.iter().any(has_margin) || leave_room_for_margins(node);
    let is_auto = |side: &&str| keyword(node, side) == Some("auto");
    if !moves || ["margin-left", "margin-right"].iter().any(is_auto) {
        return;
    }
    if has_margins && let Some(margin) = margin_beside(node, align) {
        let margin = Value::Calc(Box::new(margin));
        node.own_mut()
            .specified_values
            .insert("margin-left".into(), margin);
        return;
    }
    for side in sides {
        set(node, side, "auto");
    }
}

/// The left margin of `node`, which says its width and has margins: with its
/// share of the room beside them. `None` where its width comes from its content.
fn margin_beside(node: &StyledNode, align: BlockAlign) -> Option<Calc> {
    let of = |value: &Value| match value {
        Value::Length(px, Unit::Px) => Some(Calc::Sum(CalcSum {
            px: *px,
            ..CalcSum::default()
        })),
        Value::Length(percent, Unit::Percent) => Some(Calc::Sum(CalcSum {
            percent: *percent,
            ..CalcSum::default()
        })),
        Value::Calc(calc) => Some((**calc).clone()),
        _ => None,
    };
    let says = |name: &str| node.value(name).and_then(of);
    let width = match (says("width"), says("max-width")) {
        (Some(width), Some(max)) => Calc::Min(vec![width, max]),
        (width, max) => width.or(max)?,
    };
    let width = match says("min-width") {
        Some(min) => Calc::Max(vec![width, min]),
        None => width,
    };
    let names: &[&str] = match super::properties::is_border_box(node) {
        true => &["margin"],
        false => &["margin", "border", "padding"],
    };
    let mut room = Calc::Sum(CalcSum {
        percent: 100.0,
        ..CalcSum::default()
    });
    let mut less = |edge: Calc| {
        let room_before = std::mem::replace(&mut room, Calc::Sum(CalcSum::default()));
        let edge = Calc::Scaled(-1.0, Box::new(edge));
        room = Calc::Plus(Box::new(room_before), Box::new(edge));
    };
    less(width);
    for name in names {
        for side in ["left", "right"] {
            says(&format!("{name}-{side}")).map(&mut less);
        }
    }
    let share = match align {
        BlockAlign::Center => 0.5,
        BlockAlign::Right => 1.0,
    };
    let none = Calc::Sum(CalcSum::default());
    let room = Calc::Max(vec![none.clone(), Calc::Scaled(share, Box::new(room))]);
    let margin = says("margin-left").unwrap_or(none);
    Some(Calc::Plus(Box::new(margin), Box::new(room)))
}

/// Makes the px `max-width` of `node` what its margins leave of its line, where
/// that is less. Whether it has one.
fn leave_room_for_margins(node: &mut StyledNode) -> bool {
    let Some(Value::Length(max, Unit::Px)) = node.value("max-width") else {
        return false;
    };
    let max = CalcSum {
        px: *max,
        ..CalcSum::default()
    };
    let mut room = CalcSum {
        percent: 100.0,
        ..CalcSum::default()
    };
    let names: &[&str] = match super::properties::is_border_box(node) {
        true => &["margin"],
        false => &["margin", "border", "padding"],
    };
    for name in names {
        for side in ["left", "right"] {
            match node.value(&format!("{name}-{side}")) {
                Some(Value::Length(edge, Unit::Px)) => room.px -= edge,
                Some(Value::Length(edge, Unit::Percent)) => room.percent -= edge,
                _ => {}
            }
        }
    }
    let least = Calc::Min(vec![Calc::Sum(max), Calc::Sum(room)]);
    node.own_mut()
        .specified_values
        .insert("max-width".into(), Value::Calc(Box::new(least)));
    true
}

/// Whether `child` of a flex or grid container is in the anonymous item around
/// a text, and whether it makes one. (What makes no box is between two texts
/// without parting them, and a `<wbr>` is a place in a text.)
fn is_in_a_text_item(child: &StyledNode) -> (bool, bool) {
    match &child.node_type {
        NodeType::Text(_) => (true, !is_layout_whitespace_text(child)),
        _ if is_display_none(child) => (true, false),
        NodeType::Element(element) if element.tag_name == "wbr" => (true, false),
        _ => {
            let is_break = super::inline::is_forced_break(child);
            (is_break, is_break)
        }
    }
}

/// Takes `name` off `node`. (Most have nothing to take off: they stay shared
/// with the styled tree.)
fn unset(node: &mut StyledNode, name: &str) {
    if node.specified_values.contains_key(name) {
        node.own_mut().specified_values.remove(name);
    }
}

fn set(node: &mut StyledNode, name: &str, value: &str) {
    node.own_mut()
        .specified_values
        .insert(name.into(), Value::Keyword(value.into()));
}

/// Gives the pictures without a size in the flex or grid container `node` that
/// of [`svg_fill_ratio`]. (In a row what is beside one takes its room first.)
fn fit_pictures(node: &mut StyledNode) {
    let in_row = is_flex_container(node) && !super::flex::is_column_flex(node);
    for child in &mut node.children {
        let Some(ratio) = svg_fill_ratio(child) else {
            continue;
        };
        let values = &mut child.own_mut().specified_values;
        if !matches!(values.get("aspect-ratio"), Some(Value::Number(_))) {
            values.insert("aspect-ratio".into(), Value::Number(ratio));
        }
        if !in_row {
            values.insert("width".into(), Value::Length(100.0, Unit::Percent));
        }
    }
}

/// 8 on the flex or grid container `node`.
fn wrap_texts(node: &mut StyledNode) {
    if !node.children.iter().any(|child| is_in_a_text_item(child).1) {
        return;
    }
    let mut out = Vec::with_capacity(node.children.len());
    let mut run = Vec::new();
    let end_run = |run: &mut Vec<StyledNode>, out: &mut Vec<StyledNode>| {
        if run.iter().any(|child| is_in_a_text_item(child).1) {
            out.push(text_item(std::mem::take(run)));
        } else {
            out.append(run);
        }
    };
    for child in std::mem::take(&mut node.children) {
        if is_in_a_text_item(&child).0 {
            run.push(child);
        } else {
            end_run(&mut run, &mut out);
            out.push(child);
        }
    }
    end_run(&mut run, &mut out);
    node.children = out;
}

/// The anonymous block around `children`, with what they got from their parent.
fn text_item(children: Vec<StyledNode>) -> StyledNode {
    let first = children.iter().find(|child| is_in_a_text_item(child).1);
    let first = first.unwrap_or(&children[0]);
    let mut values = first.values_from_its_parent();
    values.insert("display".into(), Value::Keyword("block".into()));
    // (The texts of `::before` and `::after` have one id, their host's.)
    let item = first.pseudo.map_or(0, |part| {
        let of_two = u16::from(part.pseudo == Pseudo::After);
        part.item.saturating_mul(2).saturating_add(1 + of_two)
    });
    let mut item = StyledNode::from(NodeStyle {
        node_id: first.node_id,
        node_type: NodeType::Element(ElementData::new(Pseudo::Text.tag(), Default::default())),
        specified_values: values,
        contents_ancestors: Vec::new(),
        generated: None,
        pseudo: Some(PseudoPart {
            pseudo: Pseudo::Text,
            item,
        }),
        svg: None,
    });
    item.children = children;
    item
}

/// The inline children that say a width of a `<button>` with `display: flex` or
/// `grid`. Such a box is laid out on a line (`is_inline_node`), but what is in it
/// are items: a width applies to them (css-flexbox §4).
fn items_with_a_width(node: &StyledNode) -> Vec<usize> {
    let has_items = is_flex_container(node) || is_grid_container(node);
    if !has_items || !is_inline_node(node) || super::inline::is_inline_block(node) {
        return Vec::new();
    }
    let in_row = is_flex_container(node) && !super::flex::is_column_flex(node);
    // Where an item of a row grows or has another `flex-basis`, its width isn't
    // what it gets: `flex: 1; width: 0` takes the rest of the row, which an
    // inline comes closer to. A share of the row (`flex: 1; width: 33%`) is.
    let is_a_start = |child: &StyledNode| {
        let [basis, width] =
            ["flex-basis", "width"].map(|name| super::length_value(child, name, 1000.0));
        let least = if super::has_percent(child, "width") {
            50.0
        } else {
            500.0
        };
        let basis = basis.filter(|basis| *basis > 0.0);
        in_row
            && (basis.is_some() || super::flex::flex_grow(child) > 0.0)
            && (basis.is_none() || basis != width)
            && width.is_none_or(|width| width < least)
    };
    let says_width = |child: &StyledNode| {
        !matches!(child.value("width"), None | Some(Value::Keyword(_)))
            && !is_a_start(child)
            && is_splittable_inline(child)
            && !is_out_of_flow(child)
            && !has_float(child)
    };
    let children = node.children.iter().enumerate();
    children
        .filter_map(|(index, child)| says_width(child).then_some(index))
        .collect()
}

/// 6 on a node whose children and `display` are already fixed up.
fn trim_item_texts(node: &mut StyledNode) {
    for (index, text) in trimmed_item_texts(node) {
        node.children[index].own_mut().node_type = NodeType::Text(text);
    }
}

/// The texts right in the flex or grid container `node` that lose or gain a
/// space, and what they become.
fn trimmed_item_texts(node: &StyledNode) -> Vec<(usize, String)> {
    let mut changed = Vec::new();
    if !is_flex_container(node) && !is_grid_container(node) {
        return changed;
    }
    // The last text of the run so far, and whether a space follows it.
    let mut before: Option<(usize, &str)> = None;
    let mut space = false;
    let mut finish = |text: Option<(usize, &str)>, space: bool| {
        if let Some((index, kept)) = text
            && let NodeType::Text(raw) = &node.children[index].node_type
        {
            let text = if space {
                format!("{kept} ")
            } else {
                kept.to_string()
            };
            if text != *raw {
                changed.push((index, text));
            }
        }
    };
    for (index, child) in node.children.iter().enumerate() {
        let NodeType::Text(raw) = &child.node_type else {
            // What makes no box doesn't end a run.
            if !is_display_none(child) {
                finish(before.take(), false);
                space = false;
            }
            continue;
        };
        if !collapsible_text(child) {
            continue;
        }
        let kept = raw.trim_matches(is_document_white_space);
        space |= raw.starts_with(is_document_white_space);
        if kept.is_empty() {
            continue;
        }
        finish(before.replace((index, kept)), space);
        space = raw.ends_with(is_document_white_space);
    }
    finish(before, false);
    changed
}

/// The legacy line-clamp property (CSS Overflow 4 appendix): a number of
/// lines, on a vertical `-webkit-box` only.
pub(super) const LINE_CLAMP: &str = "-webkit-line-clamp";

fn keyword<'a>(node: &'a StyledNode, name: &str) -> Option<&'a str> {
    match node.value(name) {
        Some(Value::Keyword(k)) => Some(k.as_str()),
        _ => None,
    }
}

/// `display: -webkit-box` or `-webkit-inline-box` as specified.
fn is_webkit_box(node: &StyledNode) -> bool {
    matches!(
        keyword(node, "display"),
        Some(k) if k.eq_ignore_ascii_case("-webkit-box") || k.eq_ignore_ascii_case("-webkit-inline-box")
    )
}

fn is_vertical_webkit_box(node: &StyledNode) -> bool {
    matches!(
        keyword(node, "-webkit-box-orient"),
        Some(k) if k.eq_ignore_ascii_case("vertical") || k.eq_ignore_ascii_case("block-axis")
    )
}

/// A vertical `-webkit-box` with a positive whole `-webkit-line-clamp`
/// (`none` and anything else: no clamp).
fn clamps_lines(node: &StyledNode) -> bool {
    is_webkit_box(node)
        && is_vertical_webkit_box(node)
        && matches!(node.value(LINE_CLAMP), Some(Value::Number(n)) if *n >= 1.0 && n.fract() == 0.0)
}

/// 5 on `node` (read before any of its values is rewritten): the
/// `display` it lays out as.
fn map_webkit_box(node: &mut StyledNode) {
    if !is_webkit_box(node) {
        unset(node, LINE_CLAMP);
        return;
    }
    let inline =
        keyword(node, "display").is_some_and(|k| k.eq_ignore_ascii_case("-webkit-inline-box"));
    if clamps_lines(node) {
        set(
            node,
            "display",
            if inline { "inline-block" } else { "block" },
        );
        return;
    }
    let vertical = is_vertical_webkit_box(node);
    let justify =
        keyword(node, "-webkit-box-pack").map(|pack| match pack.to_ascii_lowercase().as_str() {
            "end" => "flex-end",
            "center" => "center",
            "justify" => "space-between",
            _ => "flex-start",
        });
    let items =
        keyword(node, "-webkit-box-align").map(|align| match align.to_ascii_lowercase().as_str() {
            "start" | "baseline" => "flex-start",
            "end" => "flex-end",
            "center" => "center",
            _ => "stretch",
        });
    unset(node, LINE_CLAMP);
    set(node, "display", if inline { "inline-flex" } else { "flex" });
    set(
        node,
        "flex-direction",
        if vertical { "column" } else { "row" },
    );
    set(node, "flex-wrap", "nowrap");
    match justify {
        Some(justify) => set(node, "justify-content", justify),
        None => {
            unset(node, "justify-content");
        }
    }
    match items {
        Some(items) => set(node, "align-items", items),
        None => {
            unset(node, "align-items");
        }
    }
    for name in ["column-gap", "row-gap", "gap"] {
        unset(node, name);
    }
}

/// An item of a flex-mapped `-webkit-box`: `-webkit-box-flex` (default 0)
/// is its grow and its shrink; `flex-basis` stays auto.
fn webkit_box_item(item: &mut StyledNode) {
    let flex = match item.value("-webkit-box-flex") {
        Some(Value::Number(n)) if *n >= 0.0 && n.is_finite() => *n,
        _ => 0.0,
    };
    item.own_mut()
        .specified_values
        .insert("flex-grow".into(), Value::Number(flex));
    item.own_mut()
        .specified_values
        .insert("flex-shrink".into(), Value::Number(flex));
    unset(item, "flex-basis");
}

/// The round 5 copy-based preparation, kept verbatim as the reference the
/// in-place one must equal (compat round 6 3a — behaviour change 0). 6 came
/// later: both use the one function.
#[cfg(test)]
pub(super) mod reference {
    use std::borrow::Cow;

    use super::{
        LINE_CLAMP, clamps_lines, closed_details_summary, contents_acts_as_none, declares_contents,
        is_block_level, is_vertical_webkit_box, is_webkit_box, keyword, webkit_box_item,
    };
    use crate::{
        css::Value,
        dom::NodeType,
        style::{NodeStyle, StyledNode},
    };

    use super::{is_splittable_inline, set, unset};

    /// The styled tree layout runs on: `root` itself when neither fix-up
    /// applies anywhere (no copy), else a copy with every `contents` element
    /// replaced by its children and every inline holding a block made a block.
    /// A `contents` root acts as `block`.
    pub(in crate::layout) fn prepare(root: &StyledNode) -> Cow<'_, StyledNode> {
        if !needs_copy(root) {
            return Cow::Borrowed(root);
        }
        let mut copy = shallow_copy(root);
        if declares_contents(root) {
            copy.own_mut()
                .specified_values
                .insert("display".into(), Value::Keyword("block".into()));
        }
        copy.children = flattened_children(root);
        map_webkit_box(&mut copy, root);
        super::trim_item_texts(&mut copy);
        blockify_if_holding_a_block(&mut copy);
        super::fix_items_of_inline_tags(&mut copy);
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
                || is_webkit_box(node)
                || node.specified_values.contains_key(LINE_CLAMP)
                || (is_splittable_inline(node) && node.children.iter().any(is_block_level))
                || !super::trimmed_item_texts(node).is_empty()
                || !super::items_with_a_width(node).is_empty()
                || super::super::inline::is_link_like_flex_box(node)
            {
                return true;
            }
            stack.extend(node.children.iter());
        }
        false
    }

    /// 3b on a copied node whose children are already prepared (so an inner
    /// inline that became a block counts as block-level here).
    fn blockify_if_holding_a_block(node: &mut StyledNode) {
        if is_splittable_inline(node) && node.children.iter().any(is_block_level) {
            node.own_mut()
                .specified_values
                .insert("display".into(), Value::Keyword("block".into()));
        }
    }

    /// `node` without its children (and without its generated boxes, which
    /// [`flattened_children`] makes children; the name text stays).
    fn shallow_copy(node: &StyledNode) -> StyledNode {
        StyledNode::from(NodeStyle {
            node_id: node.node_id,
            node_type: node.node_type.clone(),
            specified_values: node.specified_values.clone(),
            contents_ancestors: node.contents_ancestors.clone(),
            generated: node.generated.as_ref().map(|g| {
                Box::new(crate::style::GeneratedContent {
                    before: g.before.clone(),
                    after: g.after.clone(),
                    before_box: None,
                    after_box: None,
                    marker: g.marker.clone(),
                })
            }),
            pseudo: node.pseudo,
            svg: node.svg.clone(),
        })
    }

    fn flattened_children(node: &StyledNode) -> Vec<StyledNode> {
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
                        .own_mut()
                        .specified_values
                        .insert("display".into(), Value::Keyword("none".into()));
                    out.push(hidden);
                    continue;
                }
                for mut lifted in flattened_children(child) {
                    lifted.own_mut().contents_ancestors.push(child.node_id);
                    out.push(lifted);
                }
                continue;
            }
            let mut copy = shallow_copy(child);
            copy.children = flattened_children(child);
            map_webkit_box(&mut copy, child);
            super::trim_item_texts(&mut copy);
            blockify_if_holding_a_block(&mut copy);
            out.push(copy);
        }
        if is_webkit_box(node) && !clamps_lines(node) {
            for item in &mut out {
                webkit_box_item(item);
            }
        }
        out
    }

    /// 5 on a copy of `original`: the `display` it lays out as.
    fn map_webkit_box(copy: &mut StyledNode, original: &StyledNode) {
        if !is_webkit_box(original) {
            unset(copy, LINE_CLAMP);
            return;
        }
        let inline = keyword(original, "display")
            .is_some_and(|k| k.eq_ignore_ascii_case("-webkit-inline-box"));
        if clamps_lines(original) {
            set(
                copy,
                "display",
                if inline { "inline-block" } else { "block" },
            );
            return;
        }
        unset(copy, LINE_CLAMP);
        set(copy, "display", if inline { "inline-flex" } else { "flex" });
        let vertical = is_vertical_webkit_box(original);
        set(
            copy,
            "flex-direction",
            if vertical { "column" } else { "row" },
        );
        set(copy, "flex-wrap", "nowrap");
        if let Some(pack) = keyword(original, "-webkit-box-pack") {
            let justify = match pack.to_ascii_lowercase().as_str() {
                "end" => "flex-end",
                "center" => "center",
                "justify" => "space-between",
                _ => "flex-start",
            };
            set(copy, "justify-content", justify);
        } else {
            unset(copy, "justify-content");
        }
        if let Some(align) = keyword(original, "-webkit-box-align") {
            let items = match align.to_ascii_lowercase().as_str() {
                "start" | "baseline" => "flex-start",
                "end" => "flex-end",
                "center" => "center",
                _ => "stretch",
            };
            set(copy, "align-items", items);
        } else {
            unset(copy, "align-items");
        }
        for name in ["column-gap", "row-gap", "gap"] {
            unset(copy, name);
        }
    }
}
