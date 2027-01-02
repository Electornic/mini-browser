// Pass-2 of layout: walk the laid-out tree and reposition every
// `position: absolute` / `position: fixed` subtree against its
// containing block. Pass-1 (block/flex/grid) ran with absolute boxes
// still in static flow position; this module is what moves them to
// their final spot using the `top`/`right`/`bottom`/`left` values.
//
// `ContainingBlock` lives here because the only callers that build one
// are the entry shim in mod.rs and this module itself.

use std::sync::Arc;

use super::{
    BoxType, LayoutBox, Nodes, Rect,
    block::{float_width, layout_node, layout_out_of_flow_in_block},
    box_is_absolute, box_is_fixed, box_is_positioned, box_styled_node, clamp_height,
    content_width_value, definite_height, establishes_fixed_containing_block, has_percent,
    inline::is_replaced,
    is_out_of_flow, is_table_container, length_like, length_value, outer_rect,
    shift_layout_subtree, with_containing_block_height,
};
use crate::{
    css::{Unit, Value},
    dom::NodeType,
    style::StyledNode,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct ContainingBlock {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

/// How many boxes [`widen_squeezed`] lays out again inside one another.
const MAX_NESTED_WIDENINGS: u32 = 4;

pub(super) fn reposition_absolutes(
    layout_box: &mut LayoutBox,
    cb: ContainingBlock,
    fixed_cb: ContainingBlock,
    tree: &StyledNode,
) {
    let tree = Nodes::of(tree, is_out_of_flow);
    reposition(layout_box, cb, fixed_cb, cb.width, 0, &tree);
}

/// The containing blocks that boxes in a subtree were laid out again for
/// ([`widen_squeezed`]).
#[derive(Debug, Clone, Copy, Default)]
struct WidenedFor {
    absolute: bool,
    fixed: bool,
}

/// `parent_width` is the content width of the box's parent, `widened` how
/// many boxes around it [`widen_squeezed`] laid out again. A box between a
/// widened one and its containing block holds more than its own inputs
/// made: the layout cache doesn't take it (`reuse::spoil`).
fn reposition(
    layout_box: &mut LayoutBox,
    cb: ContainingBlock,
    fixed_cb: ContainingBlock,
    parent_width: f32,
    mut widened: u32,
    tree: &Nodes<'_>,
) -> WidenedFor {
    let mut widened_for = WidenedFor::default();
    let resolution_cb = if box_is_fixed(layout_box) {
        Some(fixed_cb)
    } else if box_is_absolute(layout_box) {
        Some(cb)
    } else {
        None
    };
    // The box's own height first (compat round 5 4c): its descendants'
    // containing block is its padding box.
    if let Some(target_cb) = resolution_cb {
        if widened < MAX_NESTED_WIDENINGS
            && widen_squeezed(layout_box, target_cb, parent_width, tree)
        {
            widened += 1;
            if box_is_fixed(layout_box) {
                widened_for.fixed = true;
            } else {
                widened_for.absolute = true;
            }
        }
        resolve_percent_height(layout_box, target_cb, tree);
        resolve_inset_height(layout_box, target_cb, tree);
        // Then to its place, before what is in it: a fixed box in it is
        // placed in the window and stays there.
        share_room_between_sides(layout_box, target_cb);
        let (delta_x, delta_y) = absolute_offset_delta(layout_box, target_cb);
        if delta_x != 0.0 || delta_y != 0.0 {
            shift_layout_subtree(layout_box, delta_x, delta_y);
        }
    }

    // If THIS box is positioned, descendants resolve their containing block
    // against this box's padding box. The CB inherited from above is what
    // applies to THIS box itself when it is `position: absolute`. Fixed
    // boxes ignore it and use `fixed_cb`: the viewport (the initial
    // containing block), or the padding box of the nearest `transform` /
    // `filter` / `contain` ancestor (compat round 5 4b, D6).
    let child_cb = if box_is_positioned(layout_box) {
        padding_box_as_cb(layout_box)
    } else {
        cb
    };
    let child_fixed_cb =
        if box_styled_node(layout_box).is_some_and(establishes_fixed_containing_block) {
            padding_box_as_cb(layout_box)
        } else {
            fixed_cb
        };

    let width = layout_box.dimensions.content.width;
    let mut inside = WidenedFor::default();
    for child in &mut layout_box.children {
        let child = reposition(child, child_cb, child_fixed_cb, width, widened, tree);
        inside.absolute |= child.absolute;
        inside.fixed |= child.fixed;
    }
    if box_is_positioned(layout_box) {
        inside.absolute = false;
    }
    if box_styled_node(layout_box).is_some_and(establishes_fixed_containing_block) {
        inside.fixed = false;
    }
    if (inside.absolute || inside.fixed)
        && let Some(node) = box_styled_node(layout_box)
    {
        super::reuse::spoil(node);
    }

    WidenedFor {
        absolute: inside.absolute || widened_for.absolute,
        fixed: inside.fixed || widened_for.fixed,
    }
}

/// Pass 1 fits an absolutely positioned box of `auto` width into its in-flow
/// parent, but the room it has is its containing block's (CSS 2.1 §10.3.7).
/// A parent narrower than that squeezed it — one that only holds a float
/// with nothing in flow has no width at all, and the text broke after every
/// letter. Such a box is laid out again at the width it wants there; so is
/// one with a `%` width of no width at all (`%` of a parent that has some
/// stays as pass 1 resolved it), and a picture whose size has any (a photo
/// over a flex item that has nothing else in it).
fn widen_squeezed(
    layout_box: &mut LayoutBox,
    cb: ContainingBlock,
    parent_width: f32,
    tree: &Nodes<'_>,
) -> bool {
    let Some(node) = box_styled_node(layout_box) else {
        return false;
    };
    let outer = outer_rect(layout_box);
    // (Where the walk of changes ended may be above it: nothing in it counts
    // as unchanged.)
    let at = |available| {
        let node = tree.get(node)?;
        Some(super::reuse::with_under(true, || {
            with_containing_block_height(Some(cb.height), || {
                layout_out_of_flow_in_block(node, outer.x, outer.y, available)
            })
        }))
    };
    let is_percent = |names: &[&str]| names.iter().any(|name| has_percent(node, name));
    if is_replaced(node)
        && cb.width.is_finite()
        && cb.width > parent_width + 0.5
        && is_percent(&["width", "max-width", "min-width"])
    {
        let Some(relaid) = at(cb.width) else {
            return false;
        };
        if relaid.dimensions.content.width <= layout_box.dimensions.content.width + 0.5 {
            return false;
        }
        *layout_box = relaid;
        return true;
    }
    if cb.width <= parent_width + 0.5
        || outer.width + 0.5 < parent_width
        || matches!(node.node_type, NodeType::Text(_))
        || is_replaced(node)
        || is_table_container(node)
    {
        return false;
    }
    let left = length_value(node, "left", cb.width);
    let right = length_value(node, "right", cb.width);
    let percent = parent_width <= 0.5
        && (has_percent(node, "width")
            || has_percent(node, "max-width") && length_like(node, "width").is_some());
    // Between `left` and `right` it fills its parent (see
    // `layout_out_of_flow_in_block`): the room there is what it gets.
    if let (Some(left), Some(right), false) = (left, right, percent) {
        let available = cb.width - left - right;
        if parent_width > 0.5 || !available.is_finite() || available <= 0.5 {
            return false;
        }
        // A `%` limit is of the whole containing block, not of that room.
        let widest = match node.value("max-width") {
            Some(Value::Length(share, Unit::Percent)) if *share > 0.0 && *share < 100.0 => {
                let is_border_box = matches!(node.value("box-sizing"),
                    Some(Value::Keyword(it)) if it == "border-box");
                let edges = outer.width - layout_box.dimensions.content.width;
                let edges = if is_border_box { 0.0 } else { edges };
                ((available - edges) * 100.0 / share).min(cb.width)
            }
            _ => available,
        };
        let Some(relaid) = at(widest.max(available)) else {
            return false;
        };
        *layout_box = relaid;
        return true;
    }
    let taken = left.or(right).unwrap_or(outer.x - cb.x);
    let available = if percent {
        cb.width
    } else {
        cb.width - taken.max(0.0)
    };
    if !available.is_finite() || available <= parent_width + 0.5 {
        return false;
    }
    let wanted = if percent {
        content_width_value(node, "width", available)
            .map(|width| super::clamp_width(node, width, available))
    } else {
        tree.get(node).and_then(|node| float_width(node, available))
    };
    if wanted.is_none_or(|width| width <= layout_box.dimensions.content.width + 0.5) {
        return false;
    }
    let Some(relaid) = at(available) else {
        return false;
    };
    *layout_box = relaid;
    true
}

/// An absolutely positioned box's `height` / `min-height` / `max-height`
/// percentages resolve against its containing block's padding box, which is
/// always definite here — unlike pass 1, where the box was sized in static
/// flow against its in-flow parent (CSS 2.1 §10.5, step 1p). What is in the
/// box is laid out again at that height (an icon centred beside a field).
fn resolve_percent_height(layout_box: &mut LayoutBox, cb: ContainingBlock, tree: &Nodes<'_>) {
    let Some(node) = box_styled_node(layout_box) else {
        return;
    };
    let percent = |name: &str| has_percent(node, name);
    if !(percent("height") || percent("min-height") || percent("max-height")) {
        return;
    }
    let current = layout_box.dimensions.content.height;
    let (height, auto) = with_containing_block_height(Some(cb.height), || {
        let own = definite_height(node);
        let height = own.unwrap_or_else(|| clamp_height(node, current));
        (height, own.is_none())
    });
    if (height - current).abs() < 0.5 || is_replaced(node) {
        layout_box.dimensions.content.height = height;
        return;
    }
    lay_out_as_tall_as(layout_box, height, auto, cb, tree);
}

/// An absolutely positioned non-replaced box with `top` and `bottom` and
/// an auto height is as tall as its containing block leaves (CSS 2.1
/// §10.6.4 — auto margins are 0), clamped by min/max (compat round 5 4c —
/// korea-kr's `.visual_item { top: 0; bottom: 0 }` came out 580px in a
/// 320px slide). Pass 1 sized it by its content, so a different height
/// lays the box out again at it — its flex items stretch, its centring
/// and its children's `%` heights follow — at the same place, width and
/// edges (its descendants are repositioned afterwards, by the caller).
fn resolve_inset_height(layout_box: &mut LayoutBox, cb: ContainingBlock, tree: &Nodes<'_>) {
    let Some(node) = box_styled_node(layout_box) else {
        return;
    };
    if matches!(node.node_type, NodeType::Text(_)) || is_replaced(node) {
        return;
    }
    let auto_height = match node.value("height") {
        None => true,
        Some(Value::Keyword(k)) => k.eq_ignore_ascii_case("auto"),
        Some(_) => false,
    };
    if !auto_height {
        return;
    }
    let (Some(top), Some(bottom)) = (length_like(node, "top"), length_like(node, "bottom")) else {
        return;
    };
    let d = layout_box.dimensions;
    let used = cb.height
        - top.resolve(cb.height)
        - bottom.resolve(cb.height)
        - d.margin.top
        - d.margin.bottom
        - d.border.top
        - d.border.bottom
        - d.padding.top
        - d.padding.bottom;
    if !used.is_finite() {
        return;
    }
    let used = with_containing_block_height(Some(cb.height), || clamp_height(node, used.max(0.0)));
    if (used - d.content.height).abs() < 0.5 {
        return;
    }
    lay_out_as_tall_as(layout_box, used, false, cb, tree);
}

/// Lays the box out again with its pass-1 width and edges fixed and a content
/// height of `used`, then gives it back its own styles. Where it is `auto` and
/// only limited to that, a percentage in it is still of no height.
fn lay_out_as_tall_as(
    layout_box: &mut LayoutBox,
    used: f32,
    auto: bool,
    cb: ContainingBlock,
    tree: &Nodes<'_>,
) {
    let Some(node) = box_styled_node(layout_box) else {
        return;
    };
    let d = layout_box.dimensions;
    let px = |v: f32| Value::Length(v, Unit::Px);
    let forced_values = [
        ("height", (!auto).then(|| px(used))),
        ("min-height", auto.then(|| px(used))),
        ("max-height", auto.then(|| px(used))),
        ("width", Some(px(d.content.width))),
        ("min-width", None),
        ("max-width", None),
        ("box-sizing", Some(Value::Keyword("content-box".into()))),
        ("margin-top", Some(px(d.margin.top))),
        ("margin-right", Some(px(d.margin.right))),
        ("margin-bottom", Some(px(d.margin.bottom))),
        ("margin-left", Some(px(d.margin.left))),
        ("padding-top", Some(px(d.padding.top))),
        ("padding-right", Some(px(d.padding.right))),
        ("padding-bottom", Some(px(d.padding.bottom))),
        ("padding-left", Some(px(d.padding.left))),
        ("aspect-ratio", None),
    ];
    let Some(node) = tree.get(node) else {
        return;
    };
    let own = Arc::clone(&node.own);
    let mut forced = node.clone();
    let values = &mut forced.own_mut().specified_values;
    for (name, value) in forced_values {
        match value {
            Some(value) => values.insert(name.into(), value),
            None => values.remove(name),
        };
    }
    let outer = outer_rect(layout_box);
    let mut cursor = outer.y;
    let mut relaid = super::reuse::with_under(true, || {
        with_containing_block_height(Some(cb.height), || {
            layout_node(&forced, outer.x, &mut cursor, outer.width)
        })
    });
    if let BoxType::BlockNode(n)
    | BoxType::FlexNode(n)
    | BoxType::GridNode(n)
    | BoxType::TableNode(n) = &mut relaid.box_type
    {
        *n = own;
    }
    *layout_box = relaid;
}

fn padding_box_as_cb(layout_box: &LayoutBox) -> ContainingBlock {
    let d = &layout_box.dimensions;
    ContainingBlock {
        x: d.content.x - d.padding.left,
        y: d.content.y - d.padding.top,
        width: d.padding.left + d.content.width + d.padding.right,
        height: d.padding.top + d.content.height + d.padding.bottom,
    }
}

/// The `auto` margins of a box that is pinned on both sides get what it leaves
/// of the room between them (CSS 2.1 §10.3.7, §10.6.4): `inset: 0; margin:
/// auto` is in the middle. One wider than that keeps its left side in; one
/// taller is as far out at the top as at the bottom.
fn share_room_between_sides(layout_box: &mut LayoutBox, cb: ContainingBlock) {
    let Some(node) = box_styled_node(layout_box) else {
        return;
    };
    let is_auto = |name: &str| matches!(node.value(name), Some(Value::Keyword(k)) if k == "auto");
    let d = &layout_box.dimensions;
    let mut margin = d.margin;
    // `room` is what the box leaves between its sides with `auto` as 0.
    let share = |names: (&str, &str), margins: (&mut f32, &mut f32), room: Option<f32>| {
        let autos = (is_auto(names.0), is_auto(names.1));
        let room = room.filter(|room| room.is_finite()).unwrap_or(0.0);
        let share = match autos {
            (true, true) if names.0 == "margin-left" => room.max(0.0) * 0.5,
            (true, true) => room * 0.5,
            _ => room,
        };
        if autos.0 {
            *margins.0 = share;
        }
        if autos.1 {
            *margins.1 = share;
        }
    };
    let room = |sides: [&str; 4], all: f32, size: f32| {
        let margin = |name: &str| length_value(node, name, cb.width).unwrap_or(0.0);
        let [start, end, before, after] = sides;
        let between = all - length_value(node, start, all)? - length_value(node, end, all)?;
        Some(between - size - margin(before) - margin(after))
    };
    let width = d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
    share(
        ("margin-left", "margin-right"),
        (&mut margin.left, &mut margin.right),
        room(
            ["left", "right", "margin-left", "margin-right"],
            cb.width,
            width,
        ),
    );
    let height =
        d.content.height + d.padding.top + d.padding.bottom + d.border.top + d.border.bottom;
    share(
        ("margin-top", "margin-bottom"),
        (&mut margin.top, &mut margin.bottom),
        room(
            ["top", "bottom", "margin-top", "margin-bottom"],
            cb.height,
            height,
        ),
    );
    layout_box.dimensions.margin = margin;
}

fn absolute_offset_delta(layout_box: &LayoutBox, cb: ContainingBlock) -> (f32, f32) {
    // Resolve `top`/`right`/`bottom`/`left` against the containing block.
    // When the start side is set we pin to it; otherwise the end side pins
    // the OUTER edge to (cb_end - end_value). Falling through to neither
    // means stay put at the static position computed in pass 1.
    let node = match box_styled_node(layout_box) {
        Some(node) => node,
        None => return (0.0, 0.0),
    };
    let outer: Rect = outer_rect(layout_box);
    let left = length_value(node, "left", cb.width);
    let right = length_value(node, "right", cb.width);
    let top = length_value(node, "top", cb.height);
    let bottom = length_value(node, "bottom", cb.height);

    let target_outer_x = if let Some(value) = left {
        cb.x + value
    } else if let Some(value) = right {
        cb.x + cb.width - value - outer.width
    } else {
        outer.x
    };
    let target_outer_y = if let Some(value) = top {
        cb.y + value
    } else if let Some(value) = bottom {
        cb.y + cb.height - value - outer.height
    } else {
        outer.y
    };

    (target_outer_x - outer.x, target_outer_y - outer.y)
}
