// Block flow layout — the default layout mode for any element that isn't
// explicitly inline / inline-block / flex / grid.

use crate::{css::Value, style::StyledNode};

use super::flex::{is_flex_container, layout_flex_children};
use super::grid::{is_grid_container, layout_grid_children};
use super::inline::{
    BlockChild, group_block_children, inline_align_for, inline_block_shrink_to_fit_width,
    layout_inline_children, layout_inline_run, uses_inline_flow,
};
use super::table::{is_table_container, layout_table_children};
use super::{
    Dimensions, EdgeSizes, LayoutBox, Rect, apply_relative_offset, child_height, clamp_height,
    clamp_width, container_box_type, content_width_value, definite_height, edge_sizes,
    intrinsic_height, intrinsic_width, is_auto, is_display_none, is_float_left, is_float_right,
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
    let (mut children, mut auto_content_height) = with_containing_block_height(cb_height, || {
        super::reuse::under_clamp(clamps, || {
            super::reuse::below(node, || {
                if is_flex_container(node) {
                    layout_flex_children(node, &node.children, content_x, content_y, content_width)
                } else if is_grid_container(node) {
                    layout_grid_children(node, &node.children, content_x, content_y, content_width)
                } else if is_table_container(node) {
                    layout_table_children(node, &node.children, content_x, content_y, content_width)
                } else if uses_inline_flow(node) {
                    let align = inline_align_for(node);
                    let indent = text_indent(node, content_width);
                    layout_inline_children(
                        &node.children,
                        content_x,
                        content_y,
                        content_width,
                        align,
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
                        flow.in_flow_height - flow.trailing_margin
                    } else {
                        flow.in_flow_height
                    };
                    (flow.children, in_flow_height.max(flow.float_height))
                }
            })
        })
    });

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
            _ => clamp_height(node, auto_content_height.max(intrinsic_height(node))),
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
    // `aspect-ratio` with a definite height and an auto width (step 5a)
    // comes before a replaced element's default width.
    let specified_width = used_width
        .or_else(|| content_width_value(node, "width", parent_width))
        .or_else(|| content_keyword_width(node, parent_width, raw_margin, padding, border))
        .or_else(|| ratio_content_width(node, parent_width))
        .or_else(|| super::properties::svg_fill_size(node, parent_width).map(|(w, _)| w))
        .or_else(|| intrinsic_width(node));
    let left_auto = used_width.is_none() && is_auto(node, "margin-left");
    let right_auto = used_width.is_none() && is_auto(node, "margin-right");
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
/// in-flow neighbours that surround them. Floats are also out of flow but
/// they DO take horizontal space at the current cursor and let `clear`
/// push later siblings past them. Returns the boxes and the content
/// height (the in-flow cursor or the lowest float, whichever is lower).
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
    (flow.children, flow.in_flow_height.max(flow.float_height))
}

/// What [`layout_block_flow`] laid out.
pub(super) struct BlockFlow {
    pub(super) children: Vec<LayoutBox>,
    /// From the content top to the in-flow cursor — past the last in-flow
    /// child's bottom margin.
    pub(super) in_flow_height: f32,
    /// From the content top to the lowest float bottom (0 if none).
    pub(super) float_height: f32,
    /// The last in-flow child's bottom margin, when nothing in flow (an
    /// inline run, clearance) came after it; else 0.
    pub(super) trailing_margin: f32,
}

/// [`layout_block_flow_children`] with the in-flow and float heights apart
/// and the trailing margin, for a box whose bottom margin collapses with its
/// last child's.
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
    let mut floats = Floats::new(content_x, content_y, content_width);
    let mut children: Vec<LayoutBox> = Vec::with_capacity(node.children.len());
    let align = inline_align_for(node);
    let mut first_in_flow = true;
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
                    align,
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
        if is_float_left(child) || is_float_right(child) {
            children.push(floats.place(child, child_cursor_y));
            continue;
        }
        let absorbed = absorb_first && first_in_flow;
        first_in_flow = false;

        // `clear` jumps the cursor past prior floats on the named side(s).
        if let Some(cleared) = floats.clear(child, child_cursor_y) {
            child_cursor_y = cleared;
            prev_margin_bottom = 0.0;
            prev_bottom_set = MarginSet::default();
        }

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
        // The box the last frame made, when it holds no change and meets
        // the same inputs (compat round 9 2단계 C1 — `reuse.rs`).
        let laid_out =
            match super::reuse::take(child, content_x, &mut child_cursor_y, content_width) {
                Some(taken) => taken,
                None => {
                    let start = child_cursor_y;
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
                    );
                    laid
                }
            };
        prev_margin_bottom = laid_out.dimensions.margin.bottom;
        prev_bottom_set = bottom_margin_set(child, content_width);
        children.push(laid_out);
    }
    // Parent height needs to cover both the in-flow cursor and the
    // tallest float — without this, floats would spill below the parent's
    // background.
    let in_flow_height = child_height(node, content_y, child_cursor_y);
    let float_height = (floats.bottom() - content_y).max(0.0);
    BlockFlow {
        children,
        in_flow_height,
        float_height,
        trailing_margin: prev_margin_bottom,
    }
}

/// `text-indent` of a block container: how far its first line starts from
/// the line's start edge (negative pulls it out — the image-replacement
/// `-9999px`). A percentage is of the container's content width.
pub(super) fn text_indent(node: &StyledNode, content_width: f32) -> f32 {
    length_value(node, "text-indent", content_width).unwrap_or(0.0)
}

/// The floats of one block container's flow, placed as they come: left
/// floats from the left edge rightwards, right floats from the right edge
/// leftwards, a float that doesn't fit beside the ones on its row starting
/// a new row below them (step 3d).
pub(super) struct Floats {
    content_x: f32,
    content_width: f32,
    next_left_x: f32,
    next_right_edge: f32,
    bottom_left: f32,
    bottom_right: f32,
    /// The top of the last float placed. CSS 2.1 §9.5.1 rule 5: a float's
    /// top is never above an earlier float's. Before compat round 7 3b a
    /// float that dropped to a new row didn't move this, so the next one
    /// went back to the first row and over the float before it (live-qa
    /// N2 — daum's 2×2 card boards put the fourth card on the second).
    top: f32,
}

impl Floats {
    pub(super) fn new(content_x: f32, content_y: f32, content_width: f32) -> Self {
        Self {
            content_x,
            content_width,
            next_left_x: content_x,
            next_right_edge: content_x + content_width,
            bottom_left: content_y,
            bottom_right: content_y,
            top: content_y,
        }
    }

    /// The lowest float bottom so far.
    pub(super) fn bottom(&self) -> f32 {
        self.bottom_left.max(self.bottom_right)
    }

    /// Lays out a left or right float whose flow position is `cursor_y`.
    pub(super) fn place(&mut self, child: &StyledNode, cursor_y: f32) -> LayoutBox {
        let y = cursor_y.max(self.top);
        // Floats the flow has already passed no longer narrow this row.
        if y >= self.bottom_left {
            self.next_left_x = self.content_x;
        }
        if y >= self.bottom_right {
            self.next_right_edge = self.content_x + self.content_width;
        }
        let right_edge = self.content_x + self.content_width;
        let width = float_width(child, self.content_width);
        if is_float_right(child) {
            // Right floats need their outer width before placement, so we
            // lay out at the left edge first to measure, then shift the
            // whole subtree to (right_edge - outer_width).
            let mut bottom = y;
            let mut float_box = layout_node_sized(
                child,
                self.content_x,
                &mut bottom,
                self.content_width,
                width,
            );
            let outer_width = outer_rect(&float_box).width;
            let mut top = y;
            if self.next_right_edge < right_edge
                && self.next_right_edge - outer_width < self.next_left_x - 0.01
            {
                // No room beside the floats on this row: a new row below.
                top = self.bottom_right.max(y);
                self.next_right_edge = right_edge;
                if top >= self.bottom_left {
                    self.next_left_x = self.content_x;
                }
            }
            let dx = (self.next_right_edge - outer_width) - self.content_x;
            let dy = top - y;
            if dx != 0.0 || dy != 0.0 {
                shift_layout_subtree(&mut float_box, dx, dy);
            }
            self.next_right_edge -= outer_width;
            self.bottom_right = self.bottom_right.max(bottom + dy);
            self.top = top;
            float_box
        } else {
            // Placed at the next free x of the left column; its outer top
            // sits at the flow position — siblings flow past it.
            let mut bottom = y;
            let mut float_box = layout_node_sized(
                child,
                self.next_left_x,
                &mut bottom,
                self.content_width,
                width,
            );
            let outer = outer_rect(&float_box);
            let mut top = y;
            if self.next_left_x > self.content_x
                && self.next_left_x + outer.width > self.next_right_edge + 0.01
            {
                // No room beside the floats on this row: a new row below
                // them, at the left edge.
                top = self.bottom_left.max(y);
                shift_layout_subtree(&mut float_box, self.content_x - self.next_left_x, top - y);
                self.next_left_x = self.content_x;
                if top >= self.bottom_right {
                    self.next_right_edge = right_edge;
                }
            }
            self.next_left_x += outer.width;
            self.bottom_left = self.bottom_left.max(bottom + (top - y));
            self.top = top;
            float_box
        }
    }

    /// `clear` on an in-flow block at `cursor_y`: the cursor it jumps to
    /// past the floats on the named side(s), if that is lower; the float
    /// columns on that side start over there.
    pub(super) fn clear(&mut self, child: &StyledNode, cursor_y: f32) -> Option<f32> {
        let cleared = clear_target_y(child, self.bottom_left, self.bottom_right);
        if cleared <= cursor_y {
            return None;
        }
        if cleared >= self.bottom_left {
            self.next_left_x = self.content_x;
        }
        if cleared >= self.bottom_right {
            self.next_right_edge = self.content_x + self.content_width;
        }
        Some(cleared)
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
    // A percentage resolves against the containing block's height (`auto`
    // — so 0 — when that is indefinite), never the width.
    let min_height_zero = length_like(node, "min-height").is_none()
        || super::properties::height_value(node, "min-height").is_none_or(|min| min <= 0.0);
    in_parent_flow_context(node)
        && length_like(node, "height").is_none()
        && min_height_zero
        && super::aspect_ratio(node).is_none()
        && edge_sizes(node, "border", containing_width).bottom == 0.0
        && edge_sizes(node, "padding", containing_width).bottom == 0.0
}

/// A block container (`block` / `list-item`) that starts no block
/// formatting context of its own — its children's margins can reach its
/// own. The caller knows the box is in a block flow.
fn in_parent_flow_context(node: &StyledNode) -> bool {
    let crate::dom::NodeType::Element(element) = &node.node_type else {
        return false;
    };
    if element.tag_name.eq_ignore_ascii_case("html") {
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
    let mut float_before = false;
    for group in group_block_children(&node.children) {
        let child = match group {
            BlockChild::Single(i) => &node.children[i],
            BlockChild::InlineRun(_) => return None,
        };
        if is_display_none(child) || is_layout_whitespace_text(child) || is_out_of_flow(child) {
            continue;
        }
        if is_float_left(child) || is_float_right(child) {
            float_before = true;
            continue;
        }
        if !matches!(child.node_type, crate::dom::NodeType::Element(_)) {
            return None;
        }
        if float_before
            && child
                .value("clear")
                .is_some_and(|clear| !matches!(clear, Value::Keyword(k) if k == "none"))
        {
            return None;
        }
        // The child is sized against `node`'s height, as when it is laid
        // out (its percentage height, its ratio width).
        let cb_height = children_containing_height(node, content_width, containing_width);
        return Some(with_containing_block_height(cb_height, || {
            top_margin_set(child, content_width)
        }));
    }
    None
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
    for group in group_block_children(&node.children).into_iter().rev() {
        let child = match group {
            BlockChild::Single(i) => &node.children[i],
            BlockChild::InlineRun(_) => return None,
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
            return None;
        }
        // The child's own children sit in a block with an `auto` height
        // (`node`'s, since its bottom collapses): their percentage
        // `min-height` is 0.
        return Some(with_containing_block_height(None, || {
            bottom_margin_set(child, content_width)
        }));
    }
    None
}

/// The used content width of a float with `width: auto` — shrink-to-fit
/// (CSS 2.1 §10.3.5), measured like an inline-block against what's left of
/// the containing block after the float's own margins, borders and padding.
/// `None` when the float has a width of its own (or an intrinsic one).
/// Before step 3d an auto-width float stretched to the whole container,
/// so floated `dt`/`dd` pairs marched off to the right one container-width
/// apart.
fn float_width(node: &StyledNode, containing_width: f32) -> Option<f32> {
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
        inline_block_shrink_to_fit_width(node, available),
        containing_width,
    ))
}

fn clear_target_y(node: &StyledNode, float_bottom_left: f32, float_bottom_right: f32) -> f32 {
    // CSS `clear` makes the box's outer top jump down past preceding floats
    // on the named side(s). Returning -∞ means the cursor is left untouched.
    match node.value("clear") {
        Some(Value::Keyword(keyword)) if keyword == "left" => float_bottom_left,
        Some(Value::Keyword(keyword)) if keyword == "right" => float_bottom_right,
        Some(Value::Keyword(keyword)) if keyword == "both" => {
            float_bottom_left.max(float_bottom_right)
        }
        _ => f32::NEG_INFINITY,
    }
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
