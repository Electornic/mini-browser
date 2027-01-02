// Block flow layout — the default layout mode for any element that isn't
// explicitly inline / inline-block / flex / grid.

use crate::{css::Value, style::StyledNode};

use super::flex::{is_flex_container, layout_flex_children};
use super::floats;
use super::grid::{is_grid_container, layout_grid_children};
use super::inline::{
    BlockChild, group_block_children, inline_block_shrink_to_fit_width, layout_inline_children,
    layout_inline_run, line_style_for, shrink_to_fit_width, uses_inline_flow,
};
use super::table::{
    grown_table_shift, is_table_container, layout_table_children, move_relative_rows,
};
use super::{
    Dimensions, EdgeSizes, LayoutBox, Rect, apply_relative_offset, child_height, clamp_height,
    clamp_width, container_box_type, content_width_value, definite_height, edge_sizes, has_float,
    intrinsic_width, is_auto, is_display_none, is_float_left, is_float_right,
    is_layout_whitespace_text, is_out_of_flow, length_like, length_value, outer_rect,
    ratio_content_height, ratio_content_width, ratio_used_height, shift_layout_subtree,
    with_containing_block_height,
};

/// An absolute / fixed child of a block container at its static position
/// (pass 2 moves it). With `width: auto` it is shrink-to-fit (CSS 2.1
/// §10.3.7) unless both `left` and `right` are set: then its width is the
/// containing block's minus the insets, which filling the in-flow parent
/// approximates (pass 2 doesn't resize). Before 3단계 S7 every block-flow
/// absolute filled the parent: enwiki's 22px table-of-contents toggle was
/// 162px and covered the links beside it. Like a float (3d): the
/// shrink-to-fit width first, then the block algorithm at that width —
/// not `layout_out_of_flow`'s inline-block path, which stacks every child
/// (whitespace too) instead of grouping inline runs (yna's carousel
/// buttons fell below their 30px bar). A table keeps the block path (it
/// sizes itself). The cursor doesn't move — out of flow.
pub(super) fn layout_out_of_flow_in_block(
    child: &StyledNode,
    x: f32,
    y: f32,
    width: f32,
) -> LayoutBox {
    let both_insets = length_like(child, "left").is_some() && length_like(child, "right").is_some();
    let mut frozen = y;
    if both_insets || is_table_container(child) {
        return layout_node(child, x, &mut frozen, width);
    }
    layout_node_sized(child, x, &mut frozen, width, float_width(child, width))
}

pub(super) fn layout_node(
    node: &StyledNode,
    parent_x: f32,
    cursor_y: &mut f32,
    parent_width: f32,
) -> LayoutBox {
    layout_node_sized(node, parent_x, cursor_y, parent_width, None)
}

/// [`layout_node`] with a used content width decided by the caller — a
/// float's shrink-to-fit width (step 3d), a taffy leaf's resolved width
/// (compat round 6 3d). Such a box ignores `auto` margins (they are 0 on
/// floats; taffy already placed a leaf's).
pub(super) fn layout_node_sized(
    node: &StyledNode,
    parent_x: f32,
    cursor_y: &mut f32,
    parent_width: f32,
    used_width: Option<f32>,
) -> LayoutBox {
    layout_block_box(node, parent_x, cursor_y, parent_width, used_width, false)
}

/// [`layout_node_sized`] for a box laid out in a block container's flow
/// (`in_flow`): its top margin may then collapse with its first in-flow
/// child's (CSS 2.1 §8.3.1 — see [`collapses_top_with_children`]). The
/// box's `margin.top` is the collapsed margin and the child's top border
/// edge meets the box's, as in Chrome (`<body>` 8px over a `<p>` 16px puts
/// both at 16). Without a flow parent (a float, an absolute box, a table
/// cell, the root, a flex or grid item) the box is a formatting-context
/// root and nothing collapses through it.
pub(super) fn layout_block_box(
    node: &StyledNode,
    parent_x: f32,
    cursor_y: &mut f32,
    parent_width: f32,
    used_width: Option<f32>,
    in_flow: bool,
) -> LayoutBox {
    let raw_margin = edge_sizes(node, "margin", parent_width);
    let padding = edge_sizes(node, "padding", parent_width);
    let border = edge_sizes(node, "border", parent_width);

    let (content_width, margin_left, margin_right) =
        used_content_width(node, parent_width, used_width, raw_margin, padding, border);

    // The first in-flow child's top margin (with whatever collapsed into
    // it) joins this box's own when they are adjoining.
    let first_child_top = in_flow
        .then(|| first_child_top_margin(node, parent_width, content_width))
        .flatten();
    // Likewise the last in-flow child's bottom margin, below an auto height.
    let last_child_bottom = in_flow
        .then(|| last_child_bottom_margin(node, parent_width, content_width))
        .flatten();
    let margin = EdgeSizes {
        left: margin_left,
        right: margin_right,
        top: first_child_top.map_or(raw_margin.top, |child| {
            MarginSet::of(raw_margin.top).join(child).value()
        }),
        bottom: last_child_bottom.map_or(raw_margin.bottom, |child| {
            MarginSet::of(raw_margin.bottom).join(child).value()
        }),
    };

    let content_x = parent_x + margin.left + border.left + padding.left;
    let content_y = *cursor_y + margin.top + border.top + padding.top;

    // Flex / Grid containers run their own child-placement algorithms and
    // bypass the inline-flow/block-flow paths entirely. Both ignore margin
    // collapse and floats per spec.
    // Otherwise: parents with only inline children lay them out left-to-right;
    // everything else stays block.
    // This box's definite content height (its `height` against our
    // containing block) is what its children's percentages resolve
    // against — known before they are laid out, or never (auto).
    // An auto height with `aspect-ratio` (step 5a) is definite for the
    // children too.
    let own_height = definite_height(node);
    let ratio_height = ratio_content_height(node, content_width, parent_width);
    let cb_height = children_containing_height(node, content_width, parent_width);
    let clamps = super::line_clamp::line_clamp(node).is_some();
    let lay_out_content = || {
        with_containing_block_height(cb_height, || {
            super::reuse::under_clamp(clamps, || {
                super::reuse::below(node, || {
                    if is_flex_container(node) {
                        layout_flex_children(
                            node,
                            &node.children,
                            content_x,
                            content_y,
                            content_width,
                        )
                    } else if is_grid_container(node) {
                        layout_grid_children(
                            node,
                            &node.children,
                            content_x,
                            content_y,
                            content_width,
                        )
                    } else if is_table_container(node) {
                        layout_table_children(
                            node,
                            &node.children,
                            content_x,
                            content_y,
                            content_width,
                        )
                    } else if uses_inline_flow(node) {
                        let line_style = line_style_for(node);
                        let indent = text_indent(node, content_width);
                        layout_inline_children(
                            &node.children,
                            content_x,
                            content_y,
                            content_width,
                            line_style,
                            indent,
                        )
                    } else {
                        let flow = layout_block_flow(
                            node,
                            content_x,
                            content_y,
                            content_width,
                            first_child_top.is_some(),
                        );
                        // The last child's bottom margin went into this box's own
                        // (`last_child_bottom`): the content ends at its border edge.
                        let in_flow_height = if last_child_bottom.is_some() {
                            // Both come from page coordinates: nothing but
                            // margins must stay nothing, not a rounding
                            // error that paints a row.
                            let height = flow.in_flow_height - flow.trailing_margin;
                            if height.abs() < 0.01 { 0.0 } else { height }
                        } else {
                            flow.in_flow_height
                        };
                        (flow.children, in_flow_height)
                    }
                })
            })
        })
    };
    // A box that starts a formatting context keeps its floats to itself
    // and grows to hold them (CSS 2.1 §10.6.7); any other leaves them to
    // the context around it and doesn't.
    let (mut children, mut auto_content_height) = if in_flow && in_parent_flow_context(node) {
        lay_out_content()
    } else {
        let ((children, height), floats_bottom) = floats::with_context(lay_out_content);
        let floats_height = floats_bottom.map_or(0.0, |bottom| bottom - content_y);
        (children, height.max(floats_height))
    };

    // A table is no narrower than its columns (CSS 2.1 §17.5.2.2).
    let own_width = content_width;
    let content_width = if is_table_container(node) {
        let spacing = length_value(node, "border-spacing", content_width).unwrap_or(0.0);
        let right = |cell: &LayoutBox| {
            let outer = outer_rect(cell);
            outer.x + outer.width + spacing - content_x
        };
        let needed = children.iter().map(right).fold(0.0, f32::max);
        let width = if needed > content_width + 0.01 {
            needed
        } else {
            content_width
        };
        with_containing_block_height(cb_height, || move_relative_rows(&mut children, width));
        width
    } else {
        content_width
    };

    // `-webkit-line-clamp` (compat round 5 4c): the auto height stops at
    // the clamped line, an ellipsis ends it.
    if let Some(lines) = super::line_clamp::line_clamp(node) {
        auto_content_height = super::line_clamp::clamp(
            lines,
            &mut children,
            content_x,
            content_width,
            content_y,
            auto_content_height,
        );
    }
    let content_height = match (own_height, ratio_height) {
        (Some(height), _) => height,
        (None, Some(ratio)) => ratio_used_height(node, ratio, auto_content_height),
        (None, None) => match super::properties::svg_fill_size(node, content_width) {
            Some((width, height)) if width > 0.0 => clamp_height(node, height),
            _ => {
                let own = super::inline::intrinsic_height_at(node, content_width);
                clamp_height(node, auto_content_height.max(own))
            }
        },
    };

    let dimensions = Dimensions {
        content: Rect {
            x: content_x,
            y: content_y,
            width: content_width,
            height: content_height,
        },
        padding,
        border,
        margin,
    };

    // Sibling cursor advances based on the *unoffset* outer bottom: a relative
    // element only shifts its own subtree, never its in-flow neighbors.
    *cursor_y = content_y + content_height + padding.bottom + border.bottom + margin.bottom;

    let mut layout_box = LayoutBox {
        box_type: container_box_type(node),
        dimensions,
        children,
    };
    if content_width > own_width && used_width.is_none() {
        let shift = grown_table_shift(node, margin.left, content_width - own_width);
        shift_layout_subtree(&mut layout_box, -shift, 0.0);
        layout_box.dimensions.margin.left -= shift;
    }
    apply_relative_offset(&mut layout_box, node, parent_width);
    layout_box
}

/// A block box's used content width and left/right margins in a container
/// `parent_width` wide (CSS 2.1 §10.3.3, with min/max-width and auto
/// margins) — `layout_block_box`'s, and the width the margin-collapse
/// prediction resolves a child's percentages against.
fn used_content_width(
    node: &StyledNode,
    parent_width: f32,
    used_width: Option<f32>,
    raw_margin: EdgeSizes,
    padding: EdgeSizes,
    border: EdgeSizes,
) -> (f32, f32, f32) {
    // CSS auto-margin centering only applies when a width is specified.
    let specified_width = used_width
        .or_else(|| specified_content_width(node, parent_width, raw_margin, padding, border));
    // They are 0 for a float (§10.3.5), and what is out of the flow shares
    // the room between its own sides (`absolute.rs`).
    let shares_room = used_width.is_none() && !has_float(node) && !is_out_of_flow(node);
    let left_auto = shares_room && is_auto(node, "margin-left");
    let right_auto = shares_room && is_auto(node, "margin-right");
    // min-/max-width (CSS 2.1 §10.4, step 5m): clamp the tentative width —
    // the specified one, or what `auto` would fill (auto margins as 0). A
    // clamped `auto` width is then used as if specified, so auto margins
    // share what's left: `max-width: 1200px; margin: 0 auto` centres.
    let tentative = specified_width.unwrap_or_else(|| {
        let margins = if left_auto { 0.0 } else { raw_margin.left }
            + if right_auto { 0.0 } else { raw_margin.right };
        (parent_width - margins - padding.left - padding.right - border.left - border.right)
            .max(0.0)
    });
    let room = parent_width
        - raw_margin.left
        - raw_margin.right
        - (padding.left + padding.right + border.left + border.right);
    let tentative = if used_width.is_none() && tentative > room && wants_its_width(node) {
        super::min_content::content_min(node)
            .max(room)
            .min(tentative)
    } else {
        tentative
    };
    let clamped = clamp_width(node, tentative, parent_width);
    let explicit_width = (specified_width.is_some() || clamped != tentative).then_some(clamped);

    if let Some(width) = explicit_width {
        let used = padding.left + padding.right + border.left + border.right + width;
        let total_margin_space = (parent_width - used).max(0.0);
        let (ml, mr) = match (left_auto, right_auto) {
            (true, true) => (total_margin_space / 2.0, total_margin_space / 2.0),
            (true, false) => (
                (total_margin_space - raw_margin.right).max(0.0),
                raw_margin.right,
            ),
            (false, true) => (
                raw_margin.left,
                (total_margin_space - raw_margin.left).max(0.0),
            ),
            (false, false) => (raw_margin.left, raw_margin.right),
        };
        (width, ml, mr)
    } else {
        // With width: auto, an auto horizontal margin collapses to 0 and the
        // content stretches to fill the parent.
        let ml = if left_auto { 0.0 } else { raw_margin.left };
        let mr = if right_auto { 0.0 } else { raw_margin.right };
        let horizontal_non_content =
            ml + mr + padding.left + padding.right + border.left + border.right;
        let width = (parent_width - horizontal_non_content).max(0.0);
        (width, ml, mr)
    }
}

/// Whether the px `width` of `node` is what it wants, not what it has to be: a
/// table cell gets no wider than its table (CSS 2.1 §17.5.2.2). (A `<span>`
/// or `<a>` that is one is on a line here, as an inline-block.)
pub(super) fn wants_its_width(node: &StyledNode) -> bool {
    super::table::is_table_cell(node)
        && !super::inline::is_inline_node(node)
        // (Those are blocks, whatever they say: CSS 2.1 §9.7.)
        && !has_float(node)
        && !is_out_of_flow(node)
        && super::length_like(node, "width").is_some_and(|width| !width.has_percent())
}

/// The content width a block box has of its own, before min/max-width:
/// `None` for one that fills the room its container gives it.
/// `aspect-ratio` with a definite height and an auto width (step 5a) comes
/// before a replaced element's default width.
fn specified_content_width(
    node: &StyledNode,
    parent_width: f32,
    raw_margin: EdgeSizes,
    padding: EdgeSizes,
    border: EdgeSizes,
) -> Option<f32> {
    content_width_value(node, "width", parent_width)
        .or_else(|| content_keyword_width(node, parent_width, raw_margin, padding, border))
        .or_else(|| ratio_content_width(node, parent_width))
        .or_else(|| super::properties::svg_fill_size(node, parent_width).map(|(w, _)| w))
        .or_else(|| intrinsic_width(node))
}

/// The containing block height `node`'s children see (what their
/// percentages resolve against): its definite height, else the height its
/// ratio gives its content width — `layout_block_box`'s scope for the
/// children, and the margin-collapse prediction's.
fn children_containing_height(
    node: &StyledNode,
    content_width: f32,
    containing_width: f32,
) -> Option<f32> {
    definite_height(node).or(ratio_content_height(node, content_width, containing_width)
        .map(|height| clamp_height(node, height)))
}

/// `width: max-content` / `fit-content` (CSS Sizing 3 §2.1): the box's
/// max-content width, or that clamped to the space the box has
/// (shrink-to-fit). They used to fill the line like `auto` (WPT
/// `col-wrap-*`). `min-content` isn't modelled (text has no min-content
/// measure here) and stays `auto`. Neither are they for a replaced element
/// (its natural width already is its content size — the paths after this
/// one give it), a grid or a table (their intrinsic widths come from their
/// tracks and columns, which the generic measure doesn't see): those keep
/// their old sizing ([`super::has_content_keyword_width`]).
fn content_keyword_width(
    node: &StyledNode,
    parent_width: f32,
    margin: EdgeSizes,
    padding: EdgeSizes,
    border: EdgeSizes,
) -> Option<f32> {
    if !super::has_content_keyword_width(node) {
        return None;
    }
    let Some(Value::Keyword(keyword)) = node.value("width") else {
        return None;
    };
    let available = match keyword.as_str() {
        "max-content" => super::MAX_CONTENT_WIDTH,
        "fit-content" | "-moz-fit-content" => (parent_width
            - margin.left
            - margin.right
            - padding.left
            - padding.right
            - border.left
            - border.right)
            .max(0.0),
        _ => return None,
    };
    Some(inline_block_shrink_to_fit_width(node, available))
}

/// Block flow: stack children top-to-bottom while collapsing the previous
/// in-flow child's margin-bottom against the next child's margin-top.
/// Out-of-flow children skip both the cursor advance and the collapse
/// chain — they neither push siblings down nor break adjacency between the
/// in-flow neighbours that surround them. Floats are also out of flow:
/// they go to the formatting context (`floats`), which the lines and boxes
/// beside them and `clear` read. Returns the boxes and the in-flow content
/// height (the box that starts the context adds its floats').
/// A block's and (since compat round 7 3c) an inline-block's block flow.
/// `absorb_first`: the container took its first in-flow child's top margin
/// into its own ([`first_child_top_margin`]), so that child's top border
/// edge sits at `content_y`.
pub(super) fn layout_block_flow_children(
    node: &StyledNode,
    content_x: f32,
    content_y: f32,
    content_width: f32,
    absorb_first: bool,
) -> (Vec<LayoutBox>, f32) {
    let flow = layout_block_flow(node, content_x, content_y, content_width, absorb_first);
    (flow.children, flow.in_flow_height)
}

/// What [`layout_block_flow`] laid out.
pub(super) struct BlockFlow {
    pub(super) children: Vec<LayoutBox>,
    /// From the content top to the in-flow cursor — past the last in-flow
    /// child's bottom margin.
    pub(super) in_flow_height: f32,
    /// The last in-flow child's bottom margin, when nothing in flow (an
    /// inline run, clearance) came after it; else 0.
    pub(super) trailing_margin: f32,
}

/// [`layout_block_flow_children`] with the trailing margin, for a box whose
/// bottom margin collapses with its last child's.
pub(super) fn layout_block_flow(
    node: &StyledNode,
    content_x: f32,
    content_y: f32,
    content_width: f32,
    absorb_first: bool,
) -> BlockFlow {
    let mut child_cursor_y = content_y;
    let mut prev_margin_bottom: f32 = 0.0;
    // The same margin as a set — a bottom margin with collapsed
    // descendants of both signs joins the next top margin part by part.
    let mut prev_bottom_set = MarginSet::default();
    let mut children: Vec<LayoutBox> = Vec::with_capacity(node.children.len());
    let line_style = line_style_for(node);
    let mut first_in_flow = true;
    let mut floats_before = FloatSides::default();
    for group in group_block_children(&node.children) {
        let child = match group {
            BlockChild::Single(i) => &node.children[i],
            BlockChild::InlineRun(range) => {
                // Anonymous block: no margins of its own, so the previous
                // child's margin-bottom (already in the cursor) stands
                // and ends the collapse chain. `text-indent` indents the
                // block's first line only (3b).
                let indent = if first_in_flow {
                    text_indent(node, content_width)
                } else {
                    0.0
                };
                first_in_flow = false;
                let (boxes, height) = layout_inline_run(
                    &node.children[range],
                    content_x,
                    child_cursor_y,
                    content_width,
                    line_style,
                    indent,
                );
                children.extend(boxes);
                child_cursor_y += height;
                prev_margin_bottom = 0.0;
                prev_bottom_set = MarginSet::default();
                continue;
            }
        };
        if is_display_none(child) {
            continue;
        }
        // Pure-whitespace text children come from the HTML parser's
        // inter-element whitespace preservation (so inline runs keep
        // their separating spaces). In block flow that whitespace
        // would otherwise lay out as a font-size-tall full-width
        // line — a visible vertical gap between every pair of block
        // siblings on the page. Real browsers anonymous-inline this
        // whitespace and then collapse it to nothing in pure-block
        // context; the toy approximates the same observable result
        // by dropping the child outright.
        if is_layout_whitespace_text(child) {
            continue;
        }
        if is_out_of_flow(child) {
            children.push(layout_out_of_flow_in_block(
                child,
                content_x,
                child_cursor_y,
                content_width,
            ));
            continue;
        }
        if has_float(child) {
            floats_before.add(child);
            children.push(layout_float(
                child,
                child_cursor_y,
                content_x,
                content_width,
            ));
            continue;
        }
        // A box with nothing in it lets margins through: the ones around it
        // and its own are one (CSS 2.1 §8.3.1).
        let through = through_margin(child, content_width);
        // The container didn't take the margin of a child that clears a
        // float before it (`first_child_top_margin`): it goes where the
        // float ends, whatever its margin — or, when that float is over
        // already, its margin below the content edge.
        let absorbed = absorb_first
            && first_in_flow
            && (!floats_before.cleared_by(child)
                || floats::clears(child)
                    .is_some_and(|sides| floats::cleared(sides, content_y).is_some()));
        floats_before.add(child);
        first_in_flow = absorbed && through.is_some();
        let flow_before = (child_cursor_y - prev_margin_bottom, prev_bottom_set);

        // The child's top margin as it will lay itself out: its own, with
        // its first child's collapsed in (`layout_block_box`, in flow).
        let next_margin_top = top_margin_set(child, content_width);
        if absorbed {
            // The container already stands at the collapsed margin: the
            // child's border edge meets the container's content edge.
            child_cursor_y -= next_margin_top.value();
        } else {
            // The cursor at this point already includes prev_margin_bottom
            // from the previous in-flow child's tail. Subtracting `(sum -
            // combined)` collapses it against the next margin-top before
            // the child uses the cursor as its own starting position.
            let combined = prev_bottom_set.join(next_margin_top).value();
            child_cursor_y += combined - (prev_margin_bottom + next_margin_top.value());
        }
        // `clear` (CSS 2.1 §9.5.2): when the child's top border edge would
        // sit beside an earlier float of the named side(s) — of any box in
        // the formatting context — it goes to that float's bottom instead,
        // whatever its margin.
        let border_top = child_cursor_y + next_margin_top.value();
        if let Some(cleared) =
            floats::clears(child).and_then(|sides| floats::cleared(sides, border_top))
        {
            child_cursor_y = cleared - next_margin_top.value();
        }
        let border_top = child_cursor_y + next_margin_top.value();
        // A box with a formatting context of its own (or a replaced one)
        // doesn't overlap floats (§9.5).
        if !in_parent_flow_context(child) && floats::any_below(border_top) {
            let start = child_cursor_y;
            let (laid_out, cursor) =
                layout_beside_floats(child, border_top, content_x, content_width);
            child_cursor_y = cursor;
            super::reuse::record(
                child,
                content_x,
                start,
                cursor,
                content_width,
                &laid_out,
                None,
            );
            prev_margin_bottom = laid_out.dimensions.margin.bottom;
            prev_bottom_set = MarginSet::of(prev_margin_bottom);
            children.push(laid_out);
            continue;
        }
        // The box the last frame made, when it holds no change and meets
        // the same inputs (compat round 9 2단계 C1 — `reuse.rs`).
        let laid_out =
            match super::reuse::take(child, content_x, &mut child_cursor_y, content_width) {
                Some(taken) => taken,
                None => {
                    let start = child_cursor_y;
                    let before = floats::enter_child();
                    let laid = layout_block_box(
                        child,
                        content_x,
                        &mut child_cursor_y,
                        content_width,
                        None,
                        true,
                    );
                    super::reuse::record(
                        child,
                        content_x,
                        start,
                        child_cursor_y,
                        content_width,
                        &laid,
                        floats::leave_child(before),
                    );
                    laid
                }
            };
        children.push(laid_out);
        match through {
            Some(_) if absorbed => {
                child_cursor_y = content_y;
                prev_margin_bottom = 0.0;
                prev_bottom_set = MarginSet::default();
            }
            Some(margins) => {
                prev_bottom_set = flow_before.1.join(margins);
                prev_margin_bottom = prev_bottom_set.value();
                child_cursor_y = flow_before.0 + prev_margin_bottom;
            }
            None => {
                let last = &children[children.len() - 1];
                prev_margin_bottom = last.dimensions.margin.bottom;
                prev_bottom_set = bottom_margin_set(child, content_width);
            }
        }
    }
    let in_flow_height = child_height(node, content_y, child_cursor_y);
    BlockFlow {
        children,
        in_flow_height,
        trailing_margin: prev_margin_bottom,
    }
}

/// `text-indent` of a block container: how far its first line starts from
/// the line's start edge (negative pulls it out — the image-replacement
/// `-9999px`). A percentage is of the container's content width.
pub(super) fn text_indent(node: &StyledNode, content_width: f32) -> f32 {
    length_value(node, "text-indent", content_width).unwrap_or(0.0)
}

/// Lays out a float whose flow position is `cursor_y` in a container
/// `content_width` wide, places it in the formatting context and records it
/// there.
pub(super) fn layout_float(
    child: &StyledNode,
    cursor_y: f32,
    content_x: f32,
    content_width: f32,
) -> LayoutBox {
    FloatBox::lay_out(child, cursor_y, content_x, content_width).place(cursor_y)
}

/// A float laid out, not placed yet: its size decides where it goes.
pub(super) struct FloatBox {
    laid: LayoutBox,
    room: FloatRoom,
}

/// What a float laid out but not placed yet asks of the place it goes to.
#[derive(Debug, Clone, Copy)]
pub(super) struct FloatRoom {
    /// Where it was laid out (its margin box's corner).
    at: (f32, f32),
    /// Its margin box's size (a relative offset doesn't count).
    pub(super) width: f32,
    height: f32,
    floats_right: bool,
    /// Its container's content edges.
    left: f32,
    right: f32,
    /// The sides whose floats it clears.
    clears: Option<(bool, bool)>,
}

impl FloatBox {
    pub(super) fn lay_out(
        child: &StyledNode,
        cursor_y: f32,
        content_x: f32,
        content_width: f32,
    ) -> Self {
        let (left, right) = (content_x, content_x + content_width);
        let floats_right = is_float_right(child);
        // Where it goes unless it has to drop: laid out there, a left
        // float needs no move.
        let y = floats::float_top(cursor_y);
        let x = if floats_right {
            left
        } else {
            floats::band(y, 0.0, left, right).left
        };
        let mut bottom = y;
        let laid = layout_node_sized(
            child,
            x,
            &mut bottom,
            content_width,
            float_width(child, content_width),
        );
        let room = FloatRoom {
            at: (x, y),
            width: outer_rect(&laid).width,
            height: bottom - y,
            floats_right,
            left,
            right,
            clears: floats::clears(child),
        };
        Self { laid, room }
    }

    /// Places it at `cursor_y` or below and records it in the context.
    pub(super) fn place(self, cursor_y: f32) -> LayoutBox {
        let (dx, dy) = self.room.take(cursor_y);
        let mut laid = self.laid;
        if dx != 0.0 || dy != 0.0 {
            shift_layout_subtree(&mut laid, dx, dy);
        }
        laid
    }

    pub(super) fn room(&self) -> FloatRoom {
        self.room
    }

    /// The box where it was laid out, for a caller that moves it itself
    /// once [`FloatRoom::take`] says where to.
    pub(super) fn unplaced(self) -> (LayoutBox, FloatRoom) {
        (self.laid, self.room)
    }
}

impl FloatRoom {
    /// Takes the place at `cursor_y` or below in the context; how far the
    /// box moves to it from where it was laid out.
    pub(super) fn take(self, cursor_y: f32) -> (f32, f32) {
        let mut y = floats::float_top(cursor_y);
        if let Some(cleared) = self.clears.and_then(|sides| floats::cleared(sides, y)) {
            y = cleared;
        }
        let (x, y) = floats::find_place(self.floats_right, self.width, y, self.left, self.right);
        floats::add(self.floats_right, x, y, self.width, self.height);
        (x - self.at.0, y - self.at.1)
    }

    /// Where it would go at `cursor_y`: its top.
    pub(super) fn top_at(&self, cursor_y: f32) -> f32 {
        let y = floats::float_top(cursor_y);
        let y = self
            .clears
            .and_then(|sides| floats::cleared(sides, y))
            .unwrap_or(y);
        floats::find_place(self.floats_right, self.width, y, self.left, self.right).1
    }
}

/// How often [`layout_beside_floats`] lays a box out to know its height at
/// the width it has beside the floats, and at all: a staircase of floats
/// gives it another width at every step.
const EXACT_LAYOUTS: u32 = 3;
const MAX_LAYOUTS: u32 = 6;

/// An in-flow box that starts a formatting context of its own (or is
/// replaced), its top border edge at `border_top` or below, next to floats:
/// its border box goes beside them where it fits, else below (CSS 2.1
/// §9.5). An `auto` width fills the room beside them; its margins may run
/// under the floats. Gives back the box and the flow cursor after it.
fn layout_beside_floats(
    child: &StyledNode,
    border_top: f32,
    content_x: f32,
    content_width: f32,
) -> (LayoutBox, f32) {
    let margin = edge_sizes(child, "margin", content_width);
    let padding = edge_sizes(child, "padding", content_width);
    let border = edge_sizes(child, "border", content_width);
    let edges = padding.left + padding.right + border.left + border.right;
    let specified = specified_content_width(child, content_width, margin, padding, border)
        .map(|width| clamp_width(child, width, content_width));
    let (left_auto, right_auto) = (
        is_auto(child, "margin-left"),
        is_auto(child, "margin-right"),
    );
    // `fit-content` fits the room beside the floats too.
    let shrinks = specified.is_some()
        && matches!(child.value("width"), Some(Value::Keyword(keyword))
            if matches!(keyword.as_str(), "fit-content" | "-moz-fit-content"));
    // A table is as wide as its cells need at least: known once it is laid
    // out in less.
    let mut table_needs = 0.0f32;
    let side = |auto: bool, value: f32| if auto { 0.0 } else { value };
    let (margin_left, margin_right) =
        (side(left_auto, margin.left), side(right_auto, margin.right));
    // Where its border box may go with no float around: its margins count
    // from the container's edges, not the floats'.
    let (left, right) = (
        content_x + margin_left,
        content_x + content_width - margin_right,
    );
    let lay_out = |x: f32, y: f32, width: f32| {
        let mut cursor = y - margin.top;
        let laid = layout_block_box(
            child,
            x - margin.left,
            &mut cursor,
            content_width,
            Some(width),
            true,
        );
        (laid, cursor)
    };
    let mut y = border_top;
    // How far down the room has to reach: its height — set, or once it is
    // laid out.
    let set_height = definite_height(child).map_or(0.0, |height| {
        height + padding.top + padding.bottom + border.top + border.bottom
    });
    let mut height = set_height;
    let mut layouts = 0;
    // The last try: the box, the cursor after it, its corner and width.
    let mut tried: Option<(LayoutBox, f32, (f32, f32), f32)> = None;
    loop {
        let band = floats::band(y, height, left, right);
        let (from, to) = (band.left, band.right);
        let alone = band.left <= left && band.right >= right;
        let room = (to - from - edges).max(0.0);
        let width = match specified {
            Some(width) if shrinks => width.min(clamp_width(child, room, content_width)),
            Some(width) => width,
            None => clamp_width(child, room, content_width),
        };
        let next = floats::next_edge(y);
        // An `auto` width takes what room there is, however little — but
        // none at all is no room (a `width: 100%` float, never cleared,
        // before an `overflow: hidden` box). What a grid's column is rounded
        // up by is none either.
        let no_room =
            (specified.is_none() || shrinks) && to - from <= floats::FIT_EPSILON + super::GRID_STEP;
        let too_wide = width.max(table_needs) + edges > (to - from).max(0.0) + floats::FIT_EPSILON;
        if !alone && next.is_some() && (no_room || too_wide) {
            // With more room further down it may be shorter: found out by
            // laying it out again, but only a few times — past them it
            // goes where it fits at the height it had.
            y = next.unwrap_or(y);
            if layouts < EXACT_LAYOUTS {
                height = set_height;
            }
            continue;
        }
        // `auto` side margins share what the floats leave.
        let slack = (to - from - width - edges).max(0.0);
        let x = from
            + match (specified.is_some() || slack > 0.0, left_auto, right_auto) {
                (true, true, true) => slack / 2.0,
                (true, true, false) => slack,
                _ => 0.0,
            };
        let mut settled = false;
        layouts += 1;
        let (laid, cursor) = match tried.take() {
            None => lay_out(x, y, width),
            Some((mut laid, cursor, at, tried_width)) => {
                let again = (tried_width != width)
                    .then(|| floats::retrying(|| lay_out(x, y, width)))
                    .flatten();
                again.unwrap_or_else(|| {
                    // The same box somewhere else (or the last one made,
                    // when re-layouts nest too deep).
                    settled = tried_width != width;
                    shift_layout_subtree(&mut laid, x - at.0, y - at.1);
                    (laid, cursor + (y - at.1))
                })
            }
        };
        let d = &laid.dimensions;
        let tall =
            d.content.height + d.padding.top + d.padding.bottom + d.border.top + d.border.bottom;
        if is_table_container(child) && !settled && !alone && next.is_some() {
            let cells_end = laid
                .children
                .iter()
                .map(|cell| {
                    let cell = outer_rect(cell);
                    cell.x + cell.width
                })
                .fold(d.content.x, f32::max);
            // Cells that fill just the width given would take less too.
            if cells_end - d.content.x > width + floats::FIT_EPSILON {
                table_needs = table_needs.max(cells_end - d.content.x);
            }
            if table_needs + edges > (to - from).max(0.0) + floats::FIT_EPSILON {
                tried = Some((laid, cursor, (x, y), width));
                continue;
            }
        }
        // Laid out for room this tall already, or no float is in the way
        // lower down.
        if settled || tall <= height || floats::band(y, tall, left, right) == band {
            return (laid, cursor);
        }
        // Taller with every try: a place beside no float it could still
        // grow into.
        height = if layouts < MAX_LAYOUTS {
            tall
        } else {
            f32::INFINITY
        };
        tried = Some((laid, cursor, (x, y), width));
    }
}

/// Adjoining vertical margins (CSS 2.1 §8.3.1): they collapse to the
/// largest positive one plus the most negative one — both non-negative →
/// max, both non-positive → min, mixed signs → sum.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct MarginSet {
    positive: f32,
    negative: f32,
}

impl MarginSet {
    pub(super) fn of(margin: f32) -> Self {
        Self::default().with(margin)
    }

    fn with(self, margin: f32) -> Self {
        Self {
            positive: self.positive.max(margin),
            negative: self.negative.min(margin),
        }
    }

    pub(super) fn join(self, other: Self) -> Self {
        Self {
            positive: self.positive.max(other.positive),
            negative: self.negative.min(other.negative),
        }
    }

    pub(super) fn value(self) -> f32 {
        self.positive + self.negative
    }

    /// The largest positive and the most negative margin.
    pub(super) fn parts(self) -> (f32, f32) {
        (self.positive, self.negative)
    }
}

/// Whether a block box in normal flow lets its first in-flow child's top
/// margin collapse with its own (CSS 2.1 §8.3.1): a block container
/// (`block` / `list-item`) that starts no new block formatting context
/// (not a float, an absolute box, `overflow` other than `visible`/`clip`,
/// `flow-root`, the root element) and has no top border or padding between
/// the two margins. The caller knows the box is in a block flow.
pub(super) fn collapses_top_with_children(node: &StyledNode, containing_width: f32) -> bool {
    in_parent_flow_context(node)
        && edge_sizes(node, "border", containing_width).top == 0.0
        && edge_sizes(node, "padding", containing_width).top == 0.0
}

/// Whether a block box in normal flow lets its last in-flow child's bottom
/// margin collapse with its own (CSS 2.1 §8.3.1): as for the top
/// ([`collapses_top_with_children`]) with the bottom border and padding, and
/// only below an `auto` height with no `min-height` (nor `aspect-ratio`)
/// that could hold the bottom edge away.
pub(super) fn collapses_bottom_with_children(node: &StyledNode, containing_width: f32) -> bool {
    length_like(node, "height").is_none() && collapses_through_bottom(node, containing_width)
}

/// [`collapses_bottom_with_children`] whatever `height` is.
fn collapses_through_bottom(node: &StyledNode, containing_width: f32) -> bool {
    // A percentage resolves against the containing block's height (`auto`
    // — so 0 — when that is indefinite), never the width.
    let min_height_zero = length_like(node, "min-height").is_none()
        || super::properties::height_value(node, "min-height").is_none_or(|min| min <= 0.0);
    in_parent_flow_context(node)
        && min_height_zero
        && super::aspect_ratio(node).is_none()
        && edge_sizes(node, "border", containing_width).bottom == 0.0
        && edge_sizes(node, "padding", containing_width).bottom == 0.0
}

/// Whether `node` starts no block formatting context of its own but takes
/// part in its parent's: a block container (`block` / `list-item`) whose
/// children's margins can reach its own and whose floats and its
/// neighbours' affect each other. The caller knows the box is in a block
/// flow.
pub(super) fn in_parent_flow_context(node: &StyledNode) -> bool {
    let crate::dom::NodeType::Element(element) = &node.node_type else {
        return false;
    };
    // The root; replaced elements and form controls; `<fieldset>`; `<hr>`
    // (`overflow: hidden` in the UA sheet).
    if matches!(
        element.tag_name.as_str(),
        "html"
            | "img"
            | "svg"
            | "video"
            | "canvas"
            | "iframe"
            | "embed"
            | "object"
            | "input"
            | "select"
            | "textarea"
            | "button"
            | "fieldset"
            | "hr"
    ) {
        return false;
    }
    // No `display` value: the tag decides (block unless phrasing content —
    // the UA defaults live in `is_inline_node`).
    let block_display = match node.value("display") {
        Some(Value::Keyword(display)) => display == "block" || display == "list-item",
        Some(_) => false,
        None => !super::inline::is_inline_node(node),
    };
    let visible = |name: &str| {
        let value = node.value(name).or_else(|| node.value("overflow"));
        match value {
            Some(Value::Keyword(overflow)) => overflow == "visible" || overflow == "clip",
            _ => true,
        }
    };
    block_display
        && !is_flex_container(node)
        && !is_grid_container(node)
        && !is_table_container(node)
        && !is_float_left(node)
        && !is_float_right(node)
        && !is_out_of_flow(node)
        && visible("overflow-x")
        && visible("overflow-y")
        && super::line_clamp::line_clamp(node).is_none()
        && !is_contained(node)
        && !is_multicol_container(node)
}

/// Whether containment gives `node` a formatting context of its own:
/// `contain` with layout or paint (Containment 2 §3.3·§3.4), a size
/// container (Conditional 5 §2.1).
fn is_contained(node: &StyledNode) -> bool {
    let has_word = |name: &str, words: &[&str]| {
        matches!(node.value(name), Some(Value::Keyword(value)) if value
            .split_ascii_whitespace()
            .any(|word| words.iter().any(|w| word.eq_ignore_ascii_case(w))))
    };
    has_word("contain", &["layout", "paint", "content", "strict"])
        || has_word("container-type", &["size", "inline-size"])
}

/// A multi-column container starts a formatting context (Multicol 1 §2),
/// though its content is laid out in one column here.
fn is_multicol_container(node: &StyledNode) -> bool {
    let set = |name: &str| match node.value(name) {
        None => false,
        Some(Value::Keyword(value)) => value
            .split_ascii_whitespace()
            .any(|word| word.starts_with(|first: char| first.is_ascii_digit() || first == '.')),
        Some(_) => true,
    };
    set("column-count") || set("column-width") || set("columns")
}

/// The sides that floats earlier in a container are on, for whether `clear`
/// on a later child may move it (approximated: floats from outside the
/// container aren't known before the layout).
#[derive(Debug, Clone, Copy, Default)]
struct FloatSides {
    left: bool,
    right: bool,
}

impl FloatSides {
    /// `child` is before what comes next: a float, or a box with floats
    /// that leave it.
    fn add(&mut self, child: &StyledNode) {
        if is_display_none(child) || is_out_of_flow(child) {
            return;
        }
        let (left, right) = if has_float(child) {
            (is_float_left(child), is_float_right(child))
        } else {
            floats::escaping_sides(child)
        };
        self.left |= left;
        self.right |= right;
    }

    fn cleared_by(self, child: &StyledNode) -> bool {
        floats::clears(child)
            .is_some_and(|(left, right)| (left && self.left) || (right && self.right))
    }
}

/// The top margin a box in a block flow lays itself out with: its own,
/// joined with its first in-flow child's when they collapse.
/// `containing_width` resolves percentages — the child's against it too
/// (the box's own content width would be exact; the difference only
/// matters for a percentage margin under a box with side margins).
pub(super) fn top_margin_set(node: &StyledNode, containing_width: f32) -> MarginSet {
    let own = MarginSet::of(edge_sizes(node, "margin", containing_width).top);
    first_child_top_margin(
        node,
        containing_width,
        flow_content_width(node, containing_width),
    )
    .map_or(own, |child| own.join(child))
}

/// The content width `layout_block_box` gives `node` in a block flow
/// `containing_width` wide — what its children's percentages resolve
/// against.
fn flow_content_width(node: &StyledNode, containing_width: f32) -> f32 {
    let margin = edge_sizes(node, "margin", containing_width);
    let padding = edge_sizes(node, "padding", containing_width);
    let border = edge_sizes(node, "border", containing_width);
    used_content_width(node, containing_width, None, margin, padding, border).0
}

/// The top margin of `node`'s first in-flow child, when it collapses with
/// `node`'s own (see [`collapses_top_with_children`]). `None` when nothing
/// collapses: a border or padding between them, a new formatting context,
/// line boxes first (text, inline content), no in-flow child at all, or a
/// first child with clearance (a `clear` after a float sibling —
/// approximated: any float sibling before it). Floats and absolute boxes
/// before the first in-flow child don't separate the margins.
/// `containing_width` is `node`'s containing block's width (its own
/// padding and border resolve against it), `content_width` its own content
/// width (its children's margins do).
pub(super) fn first_child_top_margin(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
) -> Option<MarginSet> {
    memoized(node, containing_width, content_width, Side::Top, || {
        first_child_top_margin_uncached(node, containing_width, content_width)
    })
}

fn first_child_top_margin_uncached(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
) -> Option<MarginSet> {
    if !collapses_top_with_children(node, containing_width) {
        return None;
    }
    let mut floats_before = FloatSides::default();
    // The children are sized against `node`'s height, as when they are laid
    // out (a percentage height, a ratio width).
    let cb_height = children_containing_height(node, content_width, containing_width);
    // The margins of empty children before the first one that isn't.
    let mut through: Option<MarginSet> = None;
    for group in group_block_children(&node.children) {
        let child = match group {
            BlockChild::Single(i) => &node.children[i],
            BlockChild::InlineRun(_) => return through,
        };
        if is_display_none(child) || is_layout_whitespace_text(child) || is_out_of_flow(child) {
            continue;
        }
        if is_float_left(child) || is_float_right(child) {
            floats_before.add(child);
            continue;
        }
        if !matches!(child.node_type, crate::dom::NodeType::Element(_)) {
            return through;
        }
        if floats_before.cleared_by(child) {
            return through;
        }
        let empty =
            with_containing_block_height(cb_height, || through_margin(child, content_width));
        if let Some(margins) = empty {
            floats_before.add(child);
            through = Some(through.unwrap_or_default().join(margins));
            continue;
        }
        let top = with_containing_block_height(cb_height, || top_margin_set(child, content_width));
        return Some(through.unwrap_or_default().join(top));
    }
    through
}

/// The margins of a box that holds nothing between its top and bottom ones
/// (CSS 2.1 §8.3.1): they collapse through it, with whatever is before and
/// after it. No border, padding, height, line box or `clear`; floats and
/// absolute boxes don't count, children that are empty themselves give
/// their margins. `None` for any other box.
pub(super) fn through_margin(node: &StyledNode, containing_width: f32) -> Option<MarginSet> {
    let content_width = flow_content_width(node, containing_width);
    memoized(node, containing_width, content_width, Side::Through, || {
        if floats::clears(node).is_some() {
            return None;
        }
        holds_nothing(node, containing_width, content_width)
    })
}

/// [`through_margin`] whether or not `node` has `clear`.
fn holds_nothing(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
) -> Option<MarginSet> {
    let zero_height = length_like(node, "height").is_none()
        || super::properties::height_value(node, "height").is_some_and(|height| height <= 0.0);
    if !zero_height
        || !collapses_top_with_children(node, containing_width)
        || !collapses_through_bottom(node, containing_width)
    {
        return None;
    }
    let margin = edge_sizes(node, "margin", containing_width);
    let mut margins = MarginSet::of(margin.top).join(MarginSet::of(margin.bottom));
    for group in group_block_children(&node.children) {
        let BlockChild::Single(i) = group else {
            return None;
        };
        let child = &node.children[i];
        if is_display_none(child)
            || is_layout_whitespace_text(child)
            || is_out_of_flow(child)
            || has_float(child)
        {
            continue;
        }
        margins = margins.join(with_containing_block_height(None, || {
            through_margin(child, content_width)
        })?);
    }
    Some(margins)
}

/// The bottom margin a box in a block flow lays itself out with: its own,
/// joined with its last in-flow child's when they collapse.
pub(super) fn bottom_margin_set(node: &StyledNode, containing_width: f32) -> MarginSet {
    let own = MarginSet::of(edge_sizes(node, "margin", containing_width).bottom);
    last_child_bottom_margin(
        node,
        containing_width,
        flow_content_width(node, containing_width),
    )
    .map_or(own, |child| own.join(child))
}

/// The bottom margin of `node`'s last in-flow child, when it collapses with
/// `node`'s own (see [`collapses_bottom_with_children`]). `None` when line
/// boxes (an inline run) or nothing in flow come last; floats and absolute
/// boxes after the last in-flow child don't separate the margins.
/// The widths as for [`first_child_top_margin`].
pub(super) fn last_child_bottom_margin(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
) -> Option<MarginSet> {
    memoized(node, containing_width, content_width, Side::Bottom, || {
        last_child_bottom_margin_uncached(node, containing_width, content_width)
    })
}

fn last_child_bottom_margin_uncached(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
) -> Option<MarginSet> {
    if !collapses_bottom_with_children(node, containing_width) {
        return None;
    }
    // The margins of empty children after the last one that isn't.
    let mut through: Option<MarginSet> = None;
    let groups = group_block_children(&node.children);
    for (index, group) in groups.iter().enumerate().rev() {
        let child = match group {
            BlockChild::Single(i) => &node.children[*i],
            BlockChild::InlineRun(_) => return through,
        };
        if is_display_none(child)
            || is_layout_whitespace_text(child)
            || is_out_of_flow(child)
            || is_float_left(child)
            || is_float_right(child)
        {
            continue;
        }
        if !matches!(child.node_type, crate::dom::NodeType::Element(_)) {
            return through;
        }
        // The child's own children sit in a block with an `auto` height
        // (`node`'s, since its bottom collapses): their percentage
        // `min-height` is 0.
        let empty = with_containing_block_height(None, || through_margin(child, content_width));
        if let Some(margins) = empty {
            through = Some(through.unwrap_or_default().join(margins));
            continue;
        }
        // An empty box moved down by `clear` joins its margins with those
        // after it, but the lot stays inside `node` (§8.3.1). Whether the
        // floats before it move it is approximated as for the top margin.
        if floats::clears(child).is_some()
            && with_containing_block_height(None, || {
                holds_nothing(
                    child,
                    content_width,
                    flow_content_width(child, content_width),
                )
            })
            .is_some()
            && {
                let mut floats_before = FloatSides::default();
                for group in &groups[..index] {
                    if let BlockChild::Single(i) = group {
                        floats_before.add(&node.children[*i]);
                    }
                }
                floats_before.cleared_by(child)
            }
        {
            return None;
        }
        let bottom = with_containing_block_height(None, || bottom_margin_set(child, content_width));
        return Some(through.unwrap_or_default().join(bottom));
    }
    through
}

/// The used content width of a float with `width: auto` — shrink-to-fit
/// (CSS 2.1 §10.3.5), measured like an inline-block against what's left of
/// the containing block after the float's own margins, borders and padding.
/// `None` when the float has a width of its own (or an intrinsic one).
/// Before step 3d an auto-width float stretched to the whole container,
/// so floated `dt`/`dd` pairs marched off to the right one container-width
/// apart.
pub(super) fn float_width(node: &StyledNode, containing_width: f32) -> Option<f32> {
    if content_width_value(node, "width", containing_width).is_some()
        || intrinsic_width(node).is_some()
    {
        return None;
    }
    let margin = edge_sizes(node, "margin", containing_width);
    let padding = edge_sizes(node, "padding", containing_width);
    let border = edge_sizes(node, "border", containing_width);
    let available = (containing_width
        - margin.left
        - margin.right
        - padding.left
        - padding.right
        - border.left
        - border.right)
        .max(0.0);
    Some(clamp_width(
        node,
        shrink_to_fit_width(node, available),
        containing_width,
    ))
}

// ---- Margin-collapse memo ----------------------------------------------
//
// `first_child_top_margin` / `last_child_bottom_margin` walk a chain of
// first (last) children; a box asks for its own, its flow asks for each
// child's, and each child asks again when it is laid out — quadratic in a
// deep chain without this. One memo per layout pass (`with_margin_memo`,
// beside the inline-size memo), keyed like that one by node and the inputs
// the answer reads: the widths percentages resolve against, the containing
// block height a `min-height` percentage reads, the intrinsic probe.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Top,
    Bottom,
    /// Both, through a box with nothing in it.
    Through,
}

type MarginMemoKey = (
    crate::dom::NodeId,
    Option<crate::style::PseudoPart>,
    u32,
    u32,
    u32,
    bool,
    Side,
);

type MarginMemo = std::collections::HashMap<MarginMemoKey, Option<MarginSet>>;

std::thread_local! {
    static MARGIN_MEMO: std::cell::RefCell<Option<MarginMemo>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs one layout pass with the margin-collapse memo (a nested pass gets
/// its own and the outer one comes back after it).
pub(super) fn with_margin_memo<R>(pass: impl FnOnce() -> R) -> R {
    struct Restore(Option<MarginMemo>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            MARGIN_MEMO.with(|memo| *memo.borrow_mut() = outer);
        }
    }
    let outer = MARGIN_MEMO.with(|memo| memo.borrow_mut().replace(MarginMemo::new()));
    let _restore = Restore(outer);
    pass()
}

fn memoized(
    node: &StyledNode,
    containing_width: f32,
    content_width: f32,
    side: Side,
    compute: impl FnOnce() -> Option<MarginSet>,
) -> Option<MarginSet> {
    let cb_height = super::containing_block_height().map_or(u32::MAX, f32::to_bits);
    let key = (
        node.node_id,
        node.pseudo,
        containing_width.to_bits(),
        content_width.to_bits(),
        cb_height,
        super::in_intrinsic_probe(),
        side,
    );
    let hit = MARGIN_MEMO.with(|memo| memo.borrow().as_ref().and_then(|m| m.get(&key).copied()));
    if let Some(hit) = hit {
        return hit;
    }
    let value = compute();
    MARGIN_MEMO.with(|memo| {
        if let Some(memo) = memo.borrow_mut().as_mut() {
            memo.insert(key, value);
        }
    });
    value
}
