// Inline / inline-block flow. Inline atoms are laid out left-to-right with
// optional shrink-to-fit width; inline-block boxes get full block layout
// inside but participate in the surrounding inline run.

use std::sync::Arc;

use crate::{
    css::{Unit, Value},
    dom::NodeType,
    style::{NodeStyle, StyledNode},
};

use super::block::{layout_block_flow_children, layout_float, text_indent};
use super::flex::{
    is_column_flex, is_flex_container, layout_flex_children, row_flex_gap, row_flex_measure_gaps,
};
use super::floats;
use super::grid::{is_grid_container, is_one_column_grid, layout_grid_children};
use super::{
    BoxType, Dimensions, LayoutBox, Rect, apply_relative_offset, clamp_height, clamp_width,
    collapsed_text, container_box_type, containing_block_height, content_width_value,
    definite_height, edge_sizes, has_float, in_intrinsic_probe, intrinsic_height, intrinsic_width,
    is_display_none, is_out_of_flow, length_like, length_value, outer_rect, ratio_content_height,
    ratio_content_width, ratio_used_height, with_containing_block_height, with_intrinsic_probe,
};

pub(super) fn layout_inline_children(
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
    line_style: LineStyle,
    indent: f32,
) -> (Vec<LayoutBox>, f32) {
    // First pass: pack children into lines using their measured widths so we can know
    // each line's total width before placing any box. The placement pass uses that
    // information to offset the line for non-left alignments. Percent-based widths on
    // inline children resolve against `content_width`, which is the parent's content box.
    // `text-indent` (compat round 7 3b): the first line starts `indent`
    // from the start edge and has that much less room (more, when it is
    // negative — `-9999px` puts the whole label on one line off screen).
    // Compat round 7 3g: text and plain inline elements continue on the
    // current line (`line_flow`). Intrinsic-size probes keep the one-box
    // packing below — min-/max-content stay what they were.
    if !in_intrinsic_probe() {
        return super::line_flow::layout_lines(
            children,
            content_x,
            content_y,
            content_width,
            line_style,
            indent,
        );
    }
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut line_widths: Vec<f32> = Vec::new();
    let mut current_line: Vec<usize> = Vec::new();
    let mut current_width: f32 = indent;
    // Inline elements wider than a whole line, laid out on lines of their
    // own (3c-2 — see `splits_across_lines`).
    let mut own_lines = vec![false; children.len()];
    let mut first_line_width: Option<f32> = None;

    for (idx, child) in children.iter().enumerate() {
        // `display: none` removes the child entirely — no width contribution,
        // no slot in the second-pass placement. Skipped before the out-of-flow
        // check so a hidden absolute also drops out.
        if is_display_none(child) {
            continue;
        }
        // Absolute children are out of flow — they neither contribute to line
        // width nor cause line breaks. They get laid out separately below.
        if is_out_of_flow(child) {
            continue;
        }
        // So are floats, for the lines: placed after them (the lines don't
        // shorten — this pass only measures).
        if has_float(child) {
            continue;
        }
        let child_w = inline_total_size(child, content_width).width;
        if splits_across_lines(child, child_w, content_width) {
            if !current_line.is_empty() {
                lines.push(std::mem::take(&mut current_line));
                line_widths.push(current_width);
                current_width = 0.0;
            }
            own_lines[idx] = true;
            lines.push(vec![idx]);
            line_widths.push(content_width);
            continue;
        }
        if !current_line.is_empty() && current_width + child_w > content_width {
            lines.push(std::mem::take(&mut current_line));
            line_widths.push(current_width);
            current_width = 0.0;
        } else if lines.is_empty() && current_line.is_empty() && indent != 0.0 {
            // A text run that starts the first line wraps at the room the
            // indent leaves it (its later rows too — one box, an
            // approximation for positive indents).
            first_line_width = Some((content_width - indent).max(0.0));
        }
        current_line.push(idx);
        current_width += child_w;
        if is_forced_break(child) {
            lines.push(std::mem::take(&mut current_line));
            line_widths.push(current_width);
            current_width = 0.0;
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
        line_widths.push(current_width);
    }

    // Second pass: place each line at its alignment-corrected offset. We read the
    // actual outer height from the laid-out box (rather than re-measuring) so
    // inline-block children, whose auto height is only known after their own
    // layout pass, contribute the right line height here.
    let mut boxes = Vec::new();
    let mut line_y = content_y;
    let mut max_bottom = content_y;

    for (line_idx, line_children) in lines.iter().enumerate() {
        let line_width = line_widths[line_idx];
        let line_offset = match line_style.align {
            InlineAlign::Left => 0.0,
            InlineAlign::Center => ((content_width - line_width) / 2.0).max(0.0),
            InlineAlign::Right => (content_width - line_width).max(0.0),
        };
        // `line_widths[0]` already holds the indent, so centring and
        // right alignment count it too.
        let first = line_idx == 0;
        let mut line_x = content_x + line_offset + if first { indent } else { 0.0 };
        let mut line_height = 0.0f32;
        for (slot, &child_idx) in line_children.iter().enumerate() {
            let child = &children[child_idx];
            let wrap_at = match (first && slot == 0, first_line_width) {
                (true, Some(width)) if matches!(child.node_type, NodeType::Text(_)) => width,
                _ => content_width,
            };
            let mut child_box = if own_lines[child_idx] {
                // The line's width, its content wrapping inside (nested
                // inlines that are too wide do the same, one level down).
                layout_grid_item(child, line_x, line_y, content_width)
            } else {
                layout_inline_or_inline_block(child, line_x, line_y, wrap_at)
            };
            let outer = outer_rect(&child_box);
            line_x += outer.width;
            line_height = line_height.max(outer.height);
            // `vertical-align: super`/`sub` shifts the child's whole
            // subtree up or down so super/subscript glyphs sit off the
            // baseline. The shift is folded in here (rather than during
            // the child's own layout) so line packing measures the
            // unshifted box for line-height — moving sup up doesn't
            // shrink the parent's line box, matching what Chrome does
            // for typographic super/subscript.
            if let Some(dy) = vertical_align_shift_dy(child) {
                super::shift_layout_subtree(&mut child_box, 0.0, dy);
            }
            boxes.push(child_box);
        }
        max_bottom = max_bottom.max(line_y + line_height);
        line_y += line_height;
    }

    place_out_of_flow(children, content_x, content_y, content_width, &mut boxes);
    for child in children
        .iter()
        // Absolute/fixed floats were placed above (CSS 2.1 §9.7: their
        // `float` computes to `none`) — not a second time here.
        .filter(|child| has_float(child) && !is_out_of_flow(child) && !is_display_none(child))
    {
        boxes.push(layout_float(child, content_y, content_x, content_width));
    }
    (boxes, max_bottom - content_y)
}

/// After the lines: absolute children at the content origin.
fn place_out_of_flow(
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
    boxes: &mut Vec<LayoutBox>,
) {
    // Lay out absolute children at the parent's content origin (their static
    // position approximation). Pass 2 will replace this with the offsets
    // resolved against their containing block.
    for child in children
        .iter()
        .filter(|child| is_out_of_flow(child) && !is_display_none(child))
    {
        let abs_box = layout_out_of_flow(child, content_x, content_y, content_width);
        boxes.push(abs_box);
    }
}

/// Compat round 4 3c-2 (shape S3): an inline element wider than a whole
/// line was one unbreakable atom — enwiki's references ran 2,338px to the
/// right in a 706px column. Chrome breaks the inline box into a fragment
/// per line. The bounded approximation here: such an element takes lines
/// of its own, laid out at the line's width with its content wrapping
/// inside (its box = the union of Chrome's fragments for anything longer
/// than a line). It starts a new line instead of continuing the one
/// before it — the difference from Chrome. Not while probing a size: the
/// min-/max-content of inline content stays what it was (F1b/5f).
pub(super) fn splits_across_lines(child: &StyledNode, child_width: f32, line_width: f32) -> bool {
    line_width > 0.0
        && child_width > line_width + 0.5
        && !in_intrinsic_probe()
        && is_splittable_inline(child)
        && !child.children.is_empty()
}

/// An inline box CSS can break across lines or split around a block: an
/// element laid out as plain `inline` (not an inline-block / inline-flex
/// atom, not a replaced element or form control — those are atomic).
pub(crate) fn is_splittable_inline(node: &NodeStyle) -> bool {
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
            "img"
                | "canvas"
                | "iframe"
                | "input"
                | "select"
                | "textarea"
                | "button"
                | "svg"
                | "br"
                | "wbr"
        )
}

/// An absolutely positioned / fixed child at its static position (pass 2
/// moves it). Such boxes are blockified and sized shrink-to-fit (CSS 2.1
/// §9.7, §10.3.7) — the inline-block path — whatever their `display`, so
/// their children resolve percentages against the box itself (step 1p).
/// Laying a `display: block` one out as an inline box gave its children the
/// container's width and no definite height.
pub(super) fn layout_out_of_flow(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
) -> LayoutBox {
    if matches!(node.node_type, NodeType::Text(_)) {
        return layout_inline_or_inline_block(node, x, y, available_width);
    }
    layout_inline_block_node(node, x, y, available_width)
}

/// A `<br>` in a line of inline content: what follows it starts a new line.
/// (One with `display: block`, floated or absolute is not on a line.)
pub(super) fn is_forced_break(node: &NodeStyle) -> bool {
    matches!(&node.node_type, NodeType::Element(element) if element.tag_name == "br")
        && is_inline_node(node)
        && !is_display_none(node)
        && !has_float(node)
        && !is_out_of_flow(node)
}

/// A `<br>`'s box: no width, one line-height tall (a line that holds
/// nothing else is still a line).
pub(super) fn layout_forced_break(node: &StyledNode, x: f32, y: f32) -> LayoutBox {
    LayoutBox {
        box_type: BoxType::BlockNode(Arc::clone(&node.own)),
        dimensions: Dimensions {
            content: Rect {
                x,
                y,
                width: 0.0,
                height: inline_line_height_px(node),
            },
            ..Dimensions::default()
        },
        children: Vec::new(),
    }
}

pub(super) fn layout_inline_or_inline_block(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
) -> LayoutBox {
    if is_forced_break(node) {
        return layout_forced_break(node, x, y);
    }
    if is_inline_block(node) {
        layout_inline_block_node(node, x, y, available_width)
    } else {
        layout_inline_node(node, x, y, available_width)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InlineAlign {
    Left,
    Center,
    Right,
}

/// Whether the lines of `node` say that they start on the right. (They don't
/// yet; what says of their end goes by it.)
fn is_rtl(node: &StyledNode) -> bool {
    matches!(node.value("direction"), Some(Value::Keyword(keyword)) if keyword == "rtl")
}

fn inline_align_for(node: &StyledNode) -> InlineAlign {
    match node.value("text-align") {
        Some(Value::Keyword(keyword)) if keyword == "center" => InlineAlign::Center,
        Some(Value::Keyword(keyword)) if keyword == "right" => InlineAlign::Right,
        Some(Value::Keyword(keyword)) if keyword == "end" && !is_rtl(node) => InlineAlign::Right,
        _ => InlineAlign::Left,
    }
}

/// What a container says about its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LineStyle {
    pub(super) align: InlineAlign,
    /// `white-space: nowrap` / `pre` on the container itself: between its
    /// pieces a line breaks only at a space that wraps.
    pub(super) no_wrap: bool,
}

pub(super) fn line_style_for(node: &StyledNode) -> LineStyle {
    LineStyle {
        align: inline_align_for(node),
        no_wrap: matches!(node.value("white-space"), Some(Value::Keyword(keyword))
            if keyword == "nowrap" || keyword == "pre"),
    }
}

fn layout_inline_node(node: &StyledNode, x: f32, y: f32, parent_width: f32) -> LayoutBox {
    let margin = edge_sizes(node, "margin", parent_width);
    let padding = edge_sizes(node, "padding", parent_width);
    let border = edge_sizes(node, "border", parent_width);
    let (content_width, content_height) = inline_content_size(node, parent_width);
    let content_x = x + margin.left + border.left + padding.left;
    let content_y = y + margin.top + border.top + padding.top;

    // Nested inline children are positioned relative to their inline parent's content box,
    // honoring text-align so labels inside an inline element (e.g. <a class="tile">) can
    // be centered instead of always sticking to the left edge.
    let (children, lines_height) = if matches!(&node.node_type, NodeType::Element(element) if element.tag_name != "img")
    {
        let align = inline_align_for(node);
        super::reuse::below(node, || {
            layout_inline_sequence_no_wrap(
                &node.children,
                content_x,
                content_y,
                content_width,
                parent_width,
                align,
            )
        })
    } else {
        (Vec::new(), 0.0)
    };
    // What is laid out may be taller than it was measured (a line in a block
    // wraps): what follows goes below it.
    let content_height = match definite_height(node) {
        Some(_) => content_height,
        None => content_height.max(lines_height),
    };

    let mut layout_box = LayoutBox {
        box_type: BoxType::BlockNode(Arc::clone(&node.own)),
        dimensions: Dimensions {
            content: Rect {
                x: content_x,
                y: content_y,
                width: content_width,
                height: content_height,
            },
            padding,
            border,
            margin,
        },
        children,
    };
    apply_relative_offset(&mut layout_box, node, parent_width);
    layout_box
}

/// Lays out an inline box's children on one line. `content_width` is the
/// box's own width (for `text-align` slack); `containing_width` is the
/// width of the nearest block container — the base for the children's
/// percentages and their wrap limit, because an inline box is not a
/// containing block (CSS 2.1 §10.1). Passing the inline box's own
/// content-sized width there made nested `padding: 50%` grow level by
/// level (compat round 3 fuzzer).
fn layout_inline_sequence_no_wrap(
    children: &[StyledNode],
    content_x: f32,
    y: f32,
    content_width: f32,
    containing_width: f32,
    align: InlineAlign,
) -> (Vec<LayoutBox>, f32) {
    // Sum widths first so we know how much horizontal slack the line has
    // before placing boxes. Absolute children sit out of flow so they don't
    // contribute to the line, and `display: none` children don't exist as
    // far as layout is concerned.
    // A `<br>` ends a line here too: `rest` starts after it.
    let line_offset = |rest: &[StyledNode]| {
        let end = rest.iter().position(|child| is_forced_break(child));
        let line = &rest[..end.unwrap_or(rest.len())];
        let total_width: f32 = line
            .iter()
            .filter(|child| !is_out_of_flow(child) && !is_display_none(child))
            .map(|child| inline_total_size(child, containing_width).width)
            .sum();
        match align {
            InlineAlign::Left => 0.0,
            InlineAlign::Center => ((content_width - total_width) / 2.0).max(0.0),
            InlineAlign::Right => (content_width - total_width).max(0.0),
        }
    };

    let mut cursor_x = content_x + line_offset(children);
    let top = y;
    let mut y = y;
    let mut line_height = 0.0_f32;
    let mut boxes = Vec::new();

    for (index, child) in children.iter().enumerate() {
        if is_display_none(child) {
            continue;
        }
        if is_out_of_flow(child) {
            // Its static position: pass 2 moves it once the containing block
            // is known.
            let x = if is_inline_node(child) {
                cursor_x
            } else {
                content_x
            };
            let abs_box = layout_out_of_flow(child, x, y, containing_width);
            boxes.push(abs_box);
            continue;
        }
        // A float is a block whatever its `display`, and a block has lines
        // of its own, as they are measured.
        let child_box = if (has_float(child) || is_block_in_line(child)) && !is_replaced(child) {
            layout_inline_block_node(child, cursor_x, y, containing_width)
        } else {
            layout_inline_or_inline_block(child, cursor_x, y, containing_width)
        };
        let outer = outer_rect(&child_box);
        cursor_x += outer.width;
        line_height = line_height.max(outer.height);
        boxes.push(child_box);
        if is_forced_break(child) {
            cursor_x = content_x + line_offset(&children[index + 1..]);
            y += line_height;
            line_height = 0.0;
        }
    }

    (boxes, y + line_height - top)
}

pub(super) fn uses_inline_flow(node: &StyledNode) -> bool {
    // Floats with nothing but inter-element whitespace around them
    // (`<ul>\n<li style="float:left">…</li>\n…</ul>`) are a block
    // flow of floats, not a line of text (compat round 7 3b, live-qa 3 A).
    let has_floats = node
        .children
        .iter()
        .any(|child| has_float(child) && !is_display_none(child));
    if has_floats
        && node
            .children
            .iter()
            .filter(|child| !is_display_none(child) && !has_float(child))
            .all(|child| super::is_layout_whitespace_text(child))
    {
        return false;
    }
    // White space that collapses away makes no line either (CSS 2.1
    // §9.2.2.1): `<div>\n</div>` is as empty as `<div></div>`. A list item
    // keeps its marker's line.
    if !node.children.is_empty()
        && !matches!(node.value("display"), Some(Value::Keyword(keyword)) if keyword == "list-item")
        && node.children.iter().all(|child| {
            is_display_none(child)
                || (super::is_layout_whitespace_text(child)
                    && super::line_flow::collapsible_text(child))
        })
    {
        return false;
    }
    // Inline flow only kicks in when all visible **in-flow** children are
    // inline-ish. `display: none` siblings are invisible to flow detection —
    // a hidden <script> alongside inline text should not flip the parent
    // into block flow. Floats are skipped too: spec-wise a float is
    // out-of-flow for line packing, so a Tufte-style `<p>text<aside
    // style="float: right">note</aside>more text</p>` should still be
    // treated as inline flow even though `<aside>` defaults to block.
    // Without this filter the parent would route through block layout and
    // anonymously block-wrap each text run, which makes the surrounding
    // copy stack vertically instead of wrapping around the float.
    let mut visible = node
        .children
        .iter()
        .filter(|child| !is_display_none(child) && !has_float(child))
        .peekable();
    // (In a flex or grid container it only says who places the items, and the
    // legacy layout stretches such leaves, which taffy doesn't. A link that is a
    // flex box, and the block around a text, stay with the others there.)
    let holds_items = super::is_flex_or_grid_container(node);
    let is_inline_item = |child: &StyledNode| {
        is_inline_node(child)
            || holds_items && (is_link_like_flex_box(child) || child.is_around_a_text())
    };
    visible.peek().is_some() && visible.all(is_inline_item)
}

/// One in-flow slot of a block-flow parent: either a child laid out on its
/// own, or a run of consecutive inline-level children that share anonymous
/// line boxes (CSS 2.1 §9.2.1.1 — inline content beside block siblings is
/// wrapped in an anonymous block).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BlockChild {
    Single(usize),
    InlineRun(std::ops::Range<usize>),
}

/// Splits a block-flow parent's children into [`BlockChild`] slots, in
/// document order. Whitespace-only text at the edges of a run is trimmed and
/// an all-whitespace run is dropped (inter-element whitespace between block
/// siblings renders as nothing); whitespace *inside* a run stays so words
/// keep their separating spaces. `display: none` children never start a run
/// and are dropped; inside a run they are kept (inline layout skips them).
/// Floats and absolute/fixed children before and between blocks stay
/// `Single`, so the block algorithm places them; those after inline content
/// on the same line stay in the run, which places them beside that line (CSS
/// 2.1 §9.5) or where they stand on it.
pub(super) fn group_block_children(children: &[StyledNode]) -> Vec<BlockChild> {
    let is_run_member =
        |child: &StyledNode| is_inline_node(child) && !has_float(child) && !is_out_of_flow(child);
    let mut groups = Vec::new();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        if is_display_none(child) {
            i += 1;
            continue;
        }
        if !is_run_member(child) {
            groups.push(BlockChild::Single(i));
            i += 1;
            continue;
        }
        let start = i;
        let in_run = |child: &StyledNode| {
            is_run_member(child)
                || is_display_none(child)
                || has_float(child)
                || is_out_of_flow(child)
        };
        while i < children.len() && in_run(&children[i]) {
            i += 1;
        }
        let skippable = |c: &StyledNode| super::is_layout_whitespace_text(c) || is_display_none(c);
        let mut run = start..i;
        while run.start < run.end {
            let first = &children[run.start];
            if is_display_none(first) || !(has_float(first) || is_out_of_flow(first)) {
                if !skippable(first) {
                    break;
                }
            } else {
                groups.push(BlockChild::Single(run.start));
            }
            run.start += 1;
        }
        while run.end > run.start && skippable(&children[run.end - 1]) {
            run.end -= 1;
        }
        if !run.is_empty() {
            groups.push(BlockChild::InlineRun(run));
        }
    }
    groups
}

/// Lays out an anonymous block holding one inline run: line boxes packed at
/// `(x, y)` across `width`. Returns the boxes (flattened — there is no
/// anonymous wrapper in the layout tree, so layout children stay 1:1 with
/// styled children) and the run's height.
pub(super) fn layout_inline_run(
    run: &[StyledNode],
    x: f32,
    y: f32,
    width: f32,
    line_style: LineStyle,
    indent: f32,
) -> (Vec<LayoutBox>, f32) {
    layout_inline_children(run, x, y, width, line_style, indent)
}

pub(super) fn is_inline_node(node: &NodeStyle) -> bool {
    match node.value("display") {
        Some(Value::Keyword(keyword)) if keyword == "block" => return false,
        Some(Value::Keyword(keyword)) if keyword == "flex" || keyword == "grid" => {
            // An `<a>` that is one is a block-level box, as a `<div>` is (CSS
            // Display 3 §2.1): it fills its container.
            if !is_atomic_tag(node) {
                return false;
            }
        }
        // inline-block participates in inline flow (sits on a line) but is sized
        // and laid out internally like a block — that dispatch happens later.
        Some(Value::Keyword(keyword))
            if keyword == "inline" || is_atomic_inline_keyword(keyword) =>
        {
            return true;
        }
        _ => {}
    }
    is_inline_by_its_tag(node)
}

/// What [`is_inline_node`] says of a node without a `display`.
fn is_inline_by_its_tag(node: &NodeStyle) -> bool {
    match &node.node_type {
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => false,
        NodeType::Text(_) => true,
        // The inline set covers HTML5 "phrasing content" — the tags that
        // real pages mix freely with text inside paragraphs, headings, and
        // table cells. The full phrasing-content list is much larger; this
        // subset is the one that actually appears on the pages we test
        // against (HN, Wikipedia, blog posts). The crucial entries beyond
        // the obvious `a`/`span`/`img` are the text-styling tags
        // (b, i, em, strong, small, mark) — without them, a snippet like
        // `<span><b>name</b> hello</span>` falls into block flow and
        // stacks each child vertically, which is the failure mode that
        // turned the HN nav bar into a vertical list.
        NodeType::Element(element) => matches!(
            element.tag_name.as_str(),
            "a" | "abbr"
                | "b"
                | "button"
                | "input"
                | "select"
                | "textarea"
                | "bdi"
                | "bdo"
                | "big"
                | "br"
                | "canvas"
                | "cite"
                | "code"
                | "del"
                | "dfn"
                | "em"
                | "font"
                | "i"
                | "iframe"
                | "img"
                | "ins"
                | "kbd"
                | "label"
                | "mark"
                | "nobr"
                | "q"
                | "s"
                | "samp"
                | "small"
                | "span"
                | "strong"
                | "sub"
                | "sup"
                | "svg"
                | "time"
                | "tt"
                | "u"
                | "var"
                | "wbr"
        ),
    }
}

/// Whether `node` is an `<a>`, a `<span>` or another inline tag that is a flex or
/// grid box, and not on a line.
pub(super) fn is_link_like_flex_box(node: &StyledNode) -> bool {
    super::is_flex_or_grid_container(node) && is_inline_by_its_tag(node) && !is_atomic_tag(node)
}

/// Whether the tag of `node` is a box on a line whatever is in it: a picture, a
/// field, a `<button>`. (As a flex box it still is one here. Unlike an `<a>`, it
/// is no wider than what is in it then.)
fn is_atomic_tag(node: &NodeStyle) -> bool {
    matches!(&node.node_type, NodeType::Element(element)
        if matches!(element.tag_name.as_str(),
            "img" | "canvas" | "iframe" | "svg" | "input" | "select" | "textarea" | "button"))
}

/// The replaced elements the layout sizes on its own (`img`, `canvas`,
/// inline `svg`, `iframe`).
pub(super) fn is_replaced(node: &NodeStyle) -> bool {
    matches!(&node.node_type, NodeType::Element(element)
        if element.tag_name.eq_ignore_ascii_case("img")
            || element.tag_name.eq_ignore_ascii_case("canvas")
            || element.tag_name.eq_ignore_ascii_case("svg")
            || element.tag_name.eq_ignore_ascii_case("iframe"))
}

pub(super) fn is_frame(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element) if element.tag_name == "iframe")
}

/// A box sized by a picture's natural size: an `<img>` or a `<canvas>`.
fn is_image(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element)
        if matches!(element.tag_name.as_str(), "img" | "canvas"))
}

/// An atomic inline box laid out inside like a block container:
/// `inline-block`, and `inline-flex` / `inline-grid` (compat round 7 3c —
/// those two were left to the tag list, so a `div` one was a block and an
/// `a` one a plain inline box).
pub(super) fn is_inline_block(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(keyword)) if is_atomic_inline_keyword(keyword))
}

fn is_atomic_inline_keyword(keyword: &str) -> bool {
    matches!(keyword, "inline-block" | "inline-flex" | "inline-grid")
}

/// Keyed by node (and generated part — a `::before` box carries its host's
/// id, compat round 5 4a), available width, containing-block height and
/// whether an intrinsic-size probe is running (`%` padding differs there —
/// F1b).
type InlineSizeMemo = std::collections::HashMap<
    (
        crate::dom::NodeId,
        Option<crate::style::PseudoPart>,
        u32,
        u32,
        bool,
        bool,
        SizeKind,
    ),
    Rect,
>;

/// Which measurement a memo entry holds: the inline outer size, or a
/// block-level box's width measured as a block flow (its block children
/// one per line).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum SizeKind {
    Inline,
    BlockFlow,
    MinContent,
    /// Whether that is all of it: 1 or 0.
    MinContentKnown,
    /// Around its margins, as one box.
    MaxContent,
    /// Of a table cell with no column to keep to.
    CellMaxContent,
}

thread_local! {
    /// Inline outer sizes already computed in the current layout pass, by
    /// (DOM node, available width bits). `None` outside a pass.
    static INLINE_SIZE_MEMO: std::cell::RefCell<Option<InlineSizeMemo>> =
        const { std::cell::RefCell::new(None) };

    /// [`breaks_inside`]'s answers of the same pass (empty outside
    /// one).
    static BREAKS_MEMO: std::cell::RefCell<std::collections::HashMap<super::BoxKey, bool>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Run one layout pass with inline sizes memoised (compat round 3 R1).
///
/// Every inline box re-summed its whole subtree to find its own size, and
/// each descendant box did it again — O(n × inline depth); 10 000 nested
/// `<span>`s (flattened to depth 256) took 7.8 s in release.
/// `inline_total_size` is a pure function of the styled node and the
/// available width, so one pass can reuse each answer.
///
/// Keyed by the DOM `NodeId`, not the `StyledNode`'s address: taffy boundary
/// leaves hold *clones* of styled subtrees (same id, same values — layout
/// never edits styles), which are freed mid-pass, so an address could be reused by a different node. A
/// nested pass (another tree, same ids) gets its own memo; the outer one is
/// restored afterwards, also on a panic. Lookup only — the map's order
/// never leaks (determinism).
pub(super) fn with_inline_size_memo<R>(pass: impl FnOnce() -> R) -> R {
    struct Restore(
        Option<InlineSizeMemo>,
        std::collections::HashMap<super::BoxKey, bool>,
    );
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            INLINE_SIZE_MEMO.with(|memo| *memo.borrow_mut() = outer);
            let ends = std::mem::take(&mut self.1);
            BREAKS_MEMO.with(|memo| *memo.borrow_mut() = ends);
        }
    }
    let outer = INLINE_SIZE_MEMO.with(|memo| memo.borrow_mut().replace(InlineSizeMemo::new()));
    let ends = BREAKS_MEMO.with(|memo| std::mem::take(&mut *memo.borrow_mut()));
    let _restore = Restore(outer, ends);
    pass()
}

pub(super) fn inline_total_size(node: &StyledNode, parent_width: f32) -> Rect {
    memoized_size(node, parent_width, SizeKind::Inline, || {
        compute_inline_total_size(node, parent_width)
    })
}

/// A block-level child's outer width in its parent's block flow, measured
/// as a block flow too: a wrapper of two stacked 60px blocks wants 60, not
/// the 120 the inline measure sums (Codex review on PR #7). Only a plain
/// block or block-level flex box (a flex container measures along its own
/// axis — a column is its widest item, a grid has its columns) — a table
/// keeps the inline measure it had.
fn block_flow_outer_width(node: &StyledNode, parent_width: f32) -> f32 {
    if !is_plain_block(node) || is_replaced(node) {
        return inline_total_size(node, parent_width).width;
    }
    memoized_size(node, parent_width, SizeKind::BlockFlow, || {
        inline_block_outer_size(node, parent_width)
    })
    .width
}

/// Whether an inline laid out as one box has `node` in it as a block. (An
/// `<button>` with `display: flex` is laid out as an inline there.)
fn is_block_in_line(node: &StyledNode) -> bool {
    is_plain_block(node) && !is_inline_node(node)
}

/// Whether `node` is a block-level box, but for a table or a part of one.
fn is_plain_block(node: &StyledNode) -> bool {
    match node.value("display") {
        Some(Value::Keyword(keyword)) => {
            matches!(
                keyword.as_str(),
                "block" | "flow-root" | "list-item" | "flex" | "grid"
            )
        }
        None => !is_inline_node(node),
        _ => false,
    }
}

pub(super) fn memoized_size(
    node: &StyledNode,
    parent_width: f32,
    kind: SizeKind,
    compute: impl FnOnce() -> Rect,
) -> Rect {
    // Percent heights make the size depend on the containing block's
    // height too (step 1p).
    let cb_height = containing_block_height().map_or(u32::MAX, f32::to_bits);
    let key = (
        node.node_id,
        node.pseudo,
        parent_width.to_bits(),
        cb_height,
        in_intrinsic_probe(),
        super::taffy_bridge::measures_for_taffy(),
        kind,
    );
    let hit =
        INLINE_SIZE_MEMO.with(|memo| memo.borrow().as_ref().and_then(|m| m.get(&key).copied()));
    if let Some(size) = hit {
        return size;
    }
    let size = compute();
    INLINE_SIZE_MEMO.with(|memo| {
        if let Some(m) = memo.borrow_mut().as_mut() {
            m.insert(key, size);
        }
    });
    size
}

#[cfg(test)]
thread_local! {
    /// How many times an inline outer size was actually computed (not
    /// served from the per-pass memo) — for the R1 complexity test.
    pub(super) static INLINE_SIZE_COMPUTATIONS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

fn compute_inline_total_size(node: &StyledNode, parent_width: f32) -> Rect {
    #[cfg(test)]
    INLINE_SIZE_COMPUTATIONS.with(|c| c.set(c.get() + 1));
    if is_forced_break(node) {
        return layout_forced_break(node, 0.0, 0.0).dimensions.content;
    }
    // A float is laid out as a block, its width shrunk to fit whatever its
    // `display` (`float_width`): `min-width` holds for a floated `<span>`.
    if is_inline_block(node) || has_float(node) || is_block_in_line(node) {
        return inline_block_outer_size(node, parent_width);
    }
    // A block has line boxes of its own (as an inline-block has).
    let in_lines = matches!(node.node_type, NodeType::Element(_)) && !is_inline_node(node);
    let mut content = content_size(node, parent_width, in_lines);
    if super::table::is_table_container(node) {
        // It grows past its own width.
        content.0 = content.0.max(super::min_content::content_min(node));
    }
    outer_size(node, parent_width, content)
}

/// `content` with the margins, borders and padding of `node` around it.
fn outer_size(node: &StyledNode, parent_width: f32, content: (f32, f32)) -> Rect {
    let margin = edge_sizes(node, "margin", parent_width);
    let padding = edge_sizes(node, "padding", parent_width);
    let border = edge_sizes(node, "border", parent_width);
    let (content_width, content_height) = content;
    let width = margin.left
        + border.left
        + padding.left
        + content_width
        + padding.right
        + border.right
        + margin.right;
    let height = margin.top
        + border.top
        + padding.top
        + content_height
        + padding.bottom
        + border.bottom
        + margin.bottom;

    Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

fn inline_block_outer_size(node: &StyledNode, available_width: f32) -> Rect {
    // Line packing only reads the width; the height feeds an enclosing
    // inline box's content height (`inline_content_size`). A definite
    // `height` wins; otherwise the box's own inline content height — through
    // the same memoised measurement, so still one visit per (node, width).
    // It used to be 0, which an inline box sized only by inline-block
    // children (GitHub's breadcrumb `a > span`) came out 0 tall from — hidden
    // until step 1p stopped resolving its `height: 100%` against the width.
    let margin = edge_sizes(node, "margin", available_width);
    let padding = edge_sizes(node, "padding", available_width);
    let border = edge_sizes(node, "border", available_width);
    let content_width = inline_block_resolved_width(node, available_width);
    let content_height = definite_height(node).unwrap_or_else(|| {
        let content = content_size(node, content_width, true).1;
        match ratio_content_height(node, content_width, available_width) {
            Some(ratio) => ratio_used_height(node, ratio, content),
            None => clamp_height(node, content),
        }
    });
    Rect {
        x: 0.0,
        y: 0.0,
        width: margin.left
            + border.left
            + padding.left
            + content_width
            + padding.right
            + border.right
            + margin.right,
        height: margin.top
            + border.top
            + padding.top
            + content_height
            + padding.bottom
            + border.bottom
            + margin.bottom,
    }
}

/// The content width of an inline-block (also an out-of-flow box or a
/// flex item before flexing): its own width or shrink-to-fit, clamped by
/// min-/max-width (step 5m).
fn inline_block_resolved_width(node: &StyledNode, available_width: f32) -> f32 {
    let width = content_width_value(node, "width", available_width)
        .or_else(|| ratio_content_width(node, available_width))
        .or_else(|| intrinsic_width(node))
        .unwrap_or_else(|| shrink_to_fit_width(node, available_width));
    let width = clamp_width(node, width, available_width);
    if super::table::is_table_container(node) && width < available_width {
        // It grows past its own width.
        width.max(super::min_content::content_min(node))
    } else {
        width
    }
}

/// The content width of an item with no width of its own that doesn't fit in
/// `available_width` with its margins, borders and padding: what they leave of
/// it (css-sizing-3 §5.1, fit-content), or its longest word. Or one that has
/// more room than that: beside negative margins. `None` for others.
pub(super) fn width_beside_its_edges(node: &StyledNode, available_width: f32) -> Option<f32> {
    let edges_of = |available_width| -> f32 {
        ["margin", "border", "padding"]
            .iter()
            .map(|name| edge_sizes(node, name, available_width))
            .map(|edge| edge.left + edge.right)
            .sum()
    };
    let edges = edges_of(available_width);
    let has_width = !matches!(node.value("width"), None | Some(Value::Keyword(_)))
        || matches!(node.value("width"), Some(Value::Keyword(k)) if k.ends_with("-content") && k != "fit-content");
    if edges == 0.0 || has_width || in_intrinsic_probe() || is_replaced(node) {
        return None;
    }
    let width = inline_block_resolved_width(node, available_width);
    if edges < 0.0 {
        let wide = inline_block_shrink_to_fit_width(node, available_width - edges);
        let wide = clamp_width(node, wide, available_width);
        return (wide > width + 0.01).then_some(wide);
    }
    if width + edges <= available_width + 0.01
        || ratio_content_width(node, available_width).is_some()
    {
        return None;
    }
    let least = super::min_content::content_min(node);
    // (One that clips its content is no narrower for that in a column.)
    let width = match is_block_in_line(node) {
        true => width.max(clamp_width(node, least, available_width)),
        false => width,
    };
    let room = (available_width - edges).max(least);
    Some(clamp_width(node, width.min(room), available_width))
}

/// The content width of a column's item whose longest word doesn't fit in
/// `available_width`, where [`shrink_to_fit_width`] makes it narrower than that
/// because it clips its content: that holds along a row only (css-flexbox
/// §4.5). `None` for others.
pub(super) fn width_of_its_longest_word(node: &StyledNode, available_width: f32) -> Option<f32> {
    let has_width = !matches!(node.value("width"), None | Some(Value::Keyword(_)))
        || intrinsic_width(node).is_some()
        || ratio_content_width(node, available_width).is_some();
    if has_width || !is_block_in_line(node) || is_replaced(node) || in_intrinsic_probe() {
        return None;
    }
    let least = super::min_content::content_min(node);
    let least = clamp_width(node, least, available_width);
    (least > inline_block_resolved_width(node, available_width) + 0.01).then_some(least)
}

/// [`inline_block_shrink_to_fit_width`], but no narrower than the longest word
/// in it (CSS 2.1 §10.3.5): what is left for it is often next to nothing.
pub(super) fn shrink_to_fit_width(node: &StyledNode, available_width: f32) -> f32 {
    let width = inline_block_shrink_to_fit_width(node, available_width);
    // Between `left` and `right` there is so much room, whatever is in it
    // (§10.3.7): it may clip or scroll that. (How much isn't known here: its
    // edges are often in its parent's padding.)
    let is_set = |name| length_like(node, name).is_some();
    let is_between = || is_out_of_flow(node) && is_set("left") && is_set("right");
    if width + 0.01 < available_width || is_between() {
        // As wide as its content wants to be, or gets there.
        width
    } else if is_block_in_line(node) && !has_float(node) && !is_out_of_flow(node) {
        // (A block in there is an item of an `<a>` with `display: flex`: one
        // that clips its content is no wider for that, css-flexbox §4.5.)
        width.max(super::min_content::automatic_min_width(node, 0.0))
    } else {
        width.max(super::min_content::content_min(node))
    }
}

pub(super) fn inline_block_shrink_to_fit_width(node: &StyledNode, available_width: f32) -> f32 {
    // Toy shrink-to-fit: text uses approximate glyph width; element uses the
    // sum of inline child widths, capped to the available content width so a
    // long run still wraps rather than overflowing the container. Floored at
    // 0: negative child margins can make the sum negative, and a wrapper
    // summing several such children multiplied it level by level (compat
    // round 3 fuzzer — `-1e7px` ten levels down). Chrome's intrinsic sizes
    // are clamped the same way.
    let natural = match &node.node_type {
        _ if let Some(width) = super::min_content::auto_field_width(node) => width,
        // (A player of a percentage is one that says no width here.)
        _ if super::min_content::is_player(node) => {
            super::min_content::own_width_of_a_picture(node)
        }
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => 0.0,
        // CSS-collapsed character count: runs of whitespace render as a
        // single space, so width must be measured against the collapsed
        // form, not the raw source. Same form display_list emits, so the
        // glyph row aligns with the inline box.
        NodeType::Text(text) => measure_inline_text(node, &collapsed_text(node, text)),
        // Compat round 7 3d (live-qa 5, google "Google 정보" on two lines):
        // the natural width is an intrinsic size, so a percentage width
        // below is cyclic and behaves as `auto` (CSS Sizing 3 §5.2.1) — it
        // took the whole line and made a `flex-grow` inline-block's flex
        // base size the line, squeezing its siblings.
        NodeType::Element(_) => {
            with_intrinsic_probe(true, || natural_children_width(node, available_width))
        }
    };
    natural.min(available_width).max(0.0)
}

/// The max-content width of what is in `node`.
pub(super) fn natural_width_of_children(node: &StyledNode) -> f32 {
    with_intrinsic_probe(true, || {
        natural_children_width(node, super::MAX_CONTENT_WIDTH)
    })
}

/// `node`'s collapsed `text` without the spaces that collapse away when it
/// has a line to itself.
fn without_edge_spaces<'t>(node: &StyledNode, text: &'t str) -> &'t str {
    if super::line_flow::collapsible_text(node) {
        text.trim_matches(' ')
    } else {
        text
    }
}

/// The width `node`'s children want side by side where they share a line.
/// A row flex container or grid, or inline content: all of them, summed.
/// A block flow (compat round 7 3c, live-qa G1b): its widest line — an
/// inline run and the floats beside it — or its widest block child; each
/// block child is a line of its own. Summing every block child made
/// enwiki's logo 290px for Chrome's 140 and pushed its search box onto a
/// second row. A column flex container, or a grid with one column (no
/// tracks): its widest item.
fn natural_children_width(node: &StyledNode, available_width: f32) -> f32 {
    // Flex items are blockified: each measures as a shrink-to-fit box
    // (its block children stacked, inter-element white space dropped).
    if let Some(width) = super::flex::column_wrap_natural_width(node, available_width, |child| {
        inline_block_outer_size(child, available_width).width
    }) {
        return width;
    }
    // A percentage height in there is of `node`'s own. One without may still
    // get its container's: a stretched item, an absolute box between `top`
    // and `bottom`.
    let height = definite_height(node).or_else(containing_block_height);
    with_containing_block_height(height, || {
        children_width_in_its_height(node, available_width)
    })
}

/// Measures `child`, in a block or on its lines, with no height around it if
/// what is in it can't see one: an `auto` height hides it from the percentages
/// there (CSS 2.1 §10.5).
/// (An inline that is an item is a block.)
fn within_its_height<R>(child: &StyledNode, is_item: bool, measure: impl FnOnce() -> R) -> R {
    let hides_it = containing_block_height().is_some()
        && !matches!(child.node_type, NodeType::Text(_))
        && (is_item || !is_splittable_inline(child))
        && !is_replaced(child)
        && child.value("aspect-ratio").is_none()
        && definite_height(child).is_none();
    if hides_it {
        with_containing_block_height(None, measure)
    } else {
        measure()
    }
}

/// [`natural_children_width`] with `node`'s height as its children's
/// containing block's.
fn children_width_in_its_height(node: &StyledNode, available_width: f32) -> f32 {
    // A flex or grid container's items: white space between them is no
    // item (the layouts drop it — Codex review on PR #7).
    let is_item =
        |child: &&StyledNode| takes_inline_space(child) && !super::is_layout_whitespace_text(child);
    // …and each item is blockified: a block item measures as a block flow
    // (its stacked block children one per line — Codex review on PR #7).
    let own_width = |child: &StyledNode| {
        if matches!(child.node_type, NodeType::Text(_)) || is_splittable_inline(child) {
            return memoized_size(child, available_width, SizeKind::BlockFlow, || {
                inline_block_outer_size(child, available_width)
            })
            .width;
        }
        block_flow_outer_width(child, available_width)
    };
    // Is one as tall as the container?
    let one_row = is_grid_container(node)
        && node.children.iter().filter(is_item).count()
            <= super::grid::Columns::of(node).count().max(1);
    let item_width = |child: &StyledNode| {
        let as_tall = if is_flex_container(node) {
            super::flex::is_as_tall_as(node, child)
        } else {
            one_row
        };
        if as_tall {
            own_width(child)
        } else {
            within_its_height(child, true, || own_width(child))
        }
    };
    // How far items side by side reach, `gap` apart. As on a line
    // (`MeasuredLines::reached`), what a negative margin draws back counts,
    // and each has room for itself.
    fn reach<'a>(items: impl IntoIterator<Item = (f32, &'a StyledNode)>, gap: f32) -> f32 {
        let (mut end, mut reached, mut first) = (0.0_f32, 0.0_f32, true);
        for (outer, item) in items {
            let margin = edge_sizes(item, "margin", 0.0);
            let (before, after) = (margin.left.min(0.0), margin.right.min(0.0));
            let width = outer - before - after;
            end += before + width + if first { 0.0 } else { gap };
            reached = reached.max(end).max(width);
            end += after;
            first = false;
        }
        end.max(reached)
    }
    let columns = is_grid_container(node).then(|| super::grid::Columns::of(node));
    let by_taffy = columns
        .as_ref()
        .filter(|_| super::taffy_bridge::places(node))
        .and_then(|_| super::grid::items_in_taffy_columns(node));
    if is_column_flex(node)
        || by_taffy.is_none() && columns.as_ref().is_some_and(super::grid::Columns::is_empty)
    {
        return node
            .children
            .iter()
            .filter(is_item)
            .map(|child| reach([(item_width(child), child)], 0.0))
            .fold(0.0, f32::max);
    }
    if is_flex_container(node) {
        let items = node.children.iter().filter(is_item).map(|child| {
            let width = item_width(child);
            let width =
                super::flex::row_item_max_content_contribution(child, width, available_width);
            (width, child)
        });
        return reach(items, row_flex_gap(node, available_width));
    }
    if let Some(columns) = columns {
        let widths: Vec<_> = by_taffy
            .unwrap_or_else(|| super::grid::items_in_columns(node))
            .into_iter()
            .map(|(range, child)| {
                let width = reach([(item_width(child), child)], 0.0);
                let known = || super::min_content::item_min_is_known(child);
                let width = if columns.fits_words(&range) && known() {
                    width.min(super::min_content::outer_min(child))
                } else {
                    width
                };
                let least = || super::min_content::automatic_outer_min(child, 0.0);
                let width = columns.fitting(&range, width, least);
                (range, width)
            })
            .collect();
        return columns.width_for(&widths, super::flex::gap_px(node, "column-gap", None));
    }
    // A percentage of the width it helps to find is 0.
    let indent = text_indent(node, 0.0);
    if uses_inline_flow(node) {
        let mut lines = MeasuredLines::flowing(indent);
        lines.add(&node.children, available_width);
        return lines.width();
    }
    // The floats since the last block child: a block beside them that
    // starts a formatting context doesn't share their room.
    let mut floats_width = 0.0;
    let mut lines = MeasuredLines::flowing(0.0);
    let mut first_in_flow = true;
    for group in group_block_children(&node.children) {
        match group {
            BlockChild::InlineRun(range) => {
                if std::mem::take(&mut first_in_flow) {
                    lines.line += indent.max(0.0);
                }
                lines.add(&node.children[range], available_width);
            }
            BlockChild::Single(i) => {
                let child = &node.children[i];
                if !takes_inline_space(child) {
                    continue;
                }
                if has_float(child) {
                    let room = room_with_margins(child, available_width);
                    let size = within_its_height(child, false, || inline_total_size(child, room));
                    let width = size.width.max(0.0);
                    floats_width += width;
                    lines.floats += width;
                } else {
                    lines.end_line();
                    first_in_flow = first_in_flow
                        && indent > 0.0
                        && super::block::through_margin(child, available_width).is_some();
                    let beside = !super::block::in_parent_flow_context(child)
                        && super::floats::clears(child).is_none();
                    let room = room_with_margins(child, available_width);
                    let width =
                        within_its_height(child, false, || block_flow_outer_width(child, room))
                            + if beside { floats_width } else { 0.0 };
                    lines.widest = lines.widest.max(width);
                    floats_width = 0.0;
                }
            }
        }
    }
    super::table::max_width(node, lines.width())
}

/// The room `node` has in `width` where its width is looked for: what its
/// negative margins take off its outer width is room for its content.
fn room_with_margins(node: &StyledNode, width: f32) -> f32 {
    if !in_intrinsic_probe() || matches!(node.node_type, NodeType::Text(_)) {
        return width;
    }
    let margin = edge_sizes(node, "margin", 0.0);
    width - margin.left.min(0.0) - margin.right.min(0.0)
}

/// The lines inline content takes when only `<br>` ends one — or a newline
/// its text keeps — as they are measured: a `<br>` inside a plain inline
/// element ends the line the element is on (`a<b>b<br>c</b>d` is `ab` and
/// `cd`).
#[derive(Default)]
struct MeasuredLines<'a> {
    /// The widest line that ended, and all their heights.
    widest: f32,
    above: f32,
    ended: usize,
    /// The line still open.
    line: f32,
    line_height: f32,
    /// As far as something on it reached, where a negative margin then drew
    /// back what follows. The box holds that too: Chrome's is narrower by
    /// the margin and lets it stick out, which a line here can't, and a box
    /// in it would have less room than its content.
    reached: f32,
    /// The floats beside it.
    floats: f32,
    /// Something is on it.
    has_content: bool,
    /// The text it ends with and its width, when that ends with a
    /// collapsible space.
    trailing_space: Option<(&'a StyledNode, String, f32)>,
    /// Measured as line boxes lay it out (`line_flow`): the white space at a
    /// line's start and end collapses away, and the newlines in `pre*` text
    /// end lines too. Not where the content is laid out as one box
    /// (`layout_inline_sequence_no_wrap`): each thing keeps its spaces
    /// there, and a text with several rows is one box.
    flows: bool,
    /// A `<br>` is on the line: whatever comes next starts a new one, except
    /// an element's edges and white space (as `line_flow`'s `after_break`).
    after_break: bool,
    /// The left edges of the elements opened since.
    opened: f32,
    /// Of what has line boxes, but measured for how tall it is: see
    /// `content_size`.
    in_lines: bool,
    /// Lines that don't wrap, measured for how narrow they get: what is on
    /// them that gets narrower by itself counts as narrow as that.
    at_least: bool,
}

impl<'a> MeasuredLines<'a> {
    /// A negative `indent` counts for nothing: what is on the first line may
    /// start outside, but the lines below it and the boxes on it have the
    /// container's width.
    fn flowing(indent: f32) -> Self {
        Self {
            flows: true,
            line: indent.max(0.0),
            ..Self::default()
        }
    }

    fn add(&mut self, children: &'a [StyledNode], parent_width: f32) {
        for child in children.iter().filter(|child| takes_inline_space(child)) {
            if self.flows
                && let NodeType::Text(raw) = &child.node_type
            {
                self.text(child, raw);
                continue;
            }
            // Line boxes go on inside the elements they flow through; any
            // other is one box on them, whatever ends a line in it.
            let least = if self.at_least {
                super::min_content::least_on_an_unwrapped_line(child)
            } else {
                None
            };
            let goes_on_inside = if least.is_some() {
                false
            } else if self.flows {
                !has_float(child) && super::line_flow::flows_through(child, parent_width)
            } else {
                breaks_inside(child)
            };
            if goes_on_inside {
                let edges = ["margin", "border", "padding"]
                    .map(|name| edge_sizes(child, name, parent_width));
                let (left, right) = edges.iter().fold((0.0, 0.0), |(left, right), edge| {
                    (left + edge.left, right + edge.right)
                });
                // An element opened after a `<br>` goes on the next line with
                // what is in it — or stays, with nothing.
                let (waits, ended) = (self.after_break, self.ended);
                if waits {
                    self.opened += left;
                } else {
                    self.advance(left);
                }
                self.add(&child.children, parent_width);
                if waits && self.after_break && ended == self.ended {
                    self.opened -= left;
                    self.advance(left);
                }
                self.advance(right);
                continue;
            }
            let mut size = if self.in_lines
                && (matches!(child.node_type, NodeType::Text(_))
                    || !has_float(child) && super::line_flow::flows_through(child, parent_width))
            {
                outer_size(child, parent_width, content_size(child, parent_width, true))
            } else {
                let room = room_with_margins(child, parent_width);
                within_its_height(child, false, || inline_total_size(child, room))
            };
            size.width = size.width.min(least.unwrap_or(f32::INFINITY));
            self.take_break();
            self.line_height = self.line_height.max(size.height);
            if has_float(child) {
                // Its negative margins take no room from the text.
                self.floats += size.width.max(0.0);
                continue;
            }
            if is_forced_break(child) {
                self.line += size.width;
                self.after_break = true;
                if !self.flows {
                    self.take_break();
                }
                continue;
            }
            let margin = edge_sizes(child, "margin", parent_width);
            let (before, after) = (margin.left.min(0.0), margin.right.min(0.0));
            let width = size.width - before - after;
            self.advance(before);
            if self.line < 0.0 {
                self.reached = self.reached.max(width);
            }
            self.line += width;
            self.put_content();
            self.advance(after);
        }
    }

    /// Moves the end of the line on, or back.
    fn advance(&mut self, by: f32) {
        if by < 0.0 && self.flows {
            self.reached = self.reached.max(self.line - self.hanging_space());
        }
        self.line += by;
    }

    /// Starts the new line a `<br>` asked for.
    fn take_break(&mut self) {
        if self.after_break {
            self.end_line();
            let opened = std::mem::take(&mut self.opened);
            self.advance(opened);
        }
    }

    /// Something that isn't collapsible text is on the line: the spaces
    /// around it stay.
    fn put_content(&mut self) {
        self.has_content = true;
        self.trailing_space = None;
    }

    /// A text on the lines: what is left of it once its spaces collapsed
    /// with what is there (as `line_flow`'s `drop_collapsed_start`).
    fn text(&mut self, node: &'a StyledNode, raw: &str) {
        if self.after_break
            && super::line_flow::collapsible_text(node)
            && collapsed_text(node, raw).trim_start_matches(' ').is_empty()
        {
            return;
        }
        self.take_break();
        if let Some(rows) = super::line_flow::rows_of(node, raw) {
            for (index, row) in rows.split('\n').enumerate() {
                if index > 0 {
                    self.end_line();
                }
                self.line += measure_inline_text(node, row);
                self.put_content();
            }
            return;
        }
        let text = collapsed_text(node, raw);
        if !super::line_flow::collapsible_text(node) {
            self.line += measure_inline_text(node, &text);
            self.put_content();
            return;
        }
        let text = if !self.has_content || self.trailing_space.is_some() {
            text.trim_start_matches(' ')
        } else {
            &text
        };
        if text.is_empty() {
            return;
        }
        let width = measure_inline_text(node, text);
        self.line += width;
        self.put_content();
        // Measured without it only where the line ends there.
        self.trailing_space = text.ends_with(' ').then(|| (node, text.to_string(), width));
    }

    fn end_line(&mut self) {
        self.widest = self.widest.max(self.open_line());
        self.above += self.line_height;
        self.ended += 1;
        (self.line, self.line_height, self.floats) = (0.0, 0.0, 0.0);
        self.reached = 0.0;
        self.after_break = false;
        (self.has_content, self.trailing_space) = (false, None);
    }

    /// The open line's width with the floats beside it, which a line of
    /// less than nothing takes no room from.
    fn open_line(&self) -> f32 {
        let mut line = self.line - self.hanging_space();
        if self.flows {
            line = line.max(self.reached);
        }
        if self.floats > 0.0 {
            line.max(0.0) + self.floats
        } else {
            line
        }
    }

    /// The width of the space the open line ends with.
    fn hanging_space(&self) -> f32 {
        let Some((node, text, width)) = &self.trailing_space else {
            return 0.0;
        };
        let kept = text.trim_end_matches(' ');
        let kept = if kept.is_empty() {
            0.0
        } else {
            measure_inline_text(node, kept)
        };
        (width - kept).max(0.0)
    }

    /// The widest line. (The only one as it is: negative margins can make
    /// it negative.)
    fn width(&self) -> f32 {
        if self.ended > 0 {
            self.widest.max(self.open_line())
        } else {
            self.open_line()
        }
    }
}

/// Whether a plain inline element has a `<br>` in it, at any depth of plain
/// inline elements.
///
/// Each measured ancestor asks again: remembered for the pass, or a chain
/// of nested elements would be walked once per level.
fn breaks_inside(node: &StyledNode) -> bool {
    if node.children.is_empty()
        || !is_splittable_inline(node)
        || !takes_inline_space(node)
        || has_float(node)
    {
        return false;
    }
    let key = super::BoxKey::of(node);
    let known = BREAKS_MEMO.with(|memo| memo.borrow().get(&key).copied());
    if let Some(known) = known {
        return known;
    }
    let breaks = node
        .children
        .iter()
        .any(|child| is_forced_break(child) || breaks_inside(child));
    if INLINE_SIZE_MEMO.with(|memo| memo.borrow().is_some()) {
        BREAKS_MEMO.with(|memo| memo.borrow_mut().insert(key, breaks));
    }
    breaks
}

/// The max-content width of inline content: its widest line, as line boxes
/// lay it out, the first one `indent` in.
pub(super) fn max_content_width_of_lines(children: &[StyledNode], indent: f32) -> f32 {
    with_intrinsic_probe(true, || {
        let mut lines = MeasuredLines::flowing(indent);
        lines.add(children, super::MAX_CONTENT_WIDTH);
        lines.width().max(0.0)
    })
}

/// [`min_width_of_unwrapped_lines`] of what is laid out as one box.
pub(super) fn min_width_in_one_box(children: &[StyledNode]) -> f32 {
    with_intrinsic_probe(true, || {
        let mut lines = MeasuredLines {
            at_least: true,
            ..MeasuredLines::default()
        };
        lines.add(children, super::MAX_CONTENT_WIDTH);
        lines.width()
    })
}

/// The min-content width of inline content that doesn't wrap: its widest line
/// with what gets narrower by itself as narrow as it gets.
pub(super) fn min_width_of_unwrapped_lines(children: &[StyledNode], indent: f32) -> f32 {
    with_intrinsic_probe(true, || {
        let mut lines = MeasuredLines {
            at_least: true,
            ..MeasuredLines::flowing(indent)
        };
        lines.add(children, super::MAX_CONTENT_WIDTH);
        lines.width().max(0.0)
    })
}

pub(super) fn layout_inline_block_node(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
) -> LayoutBox {
    layout_inline_block_node_as(node, x, y, available_width, ItemWidth::ShrinkToFit)
}

/// A grid item in its area: like an inline-block, except that with no
/// width of its own it stretches to fill `area_width` (`justify-self:
/// stretch`, the default) instead of shrinking to fit — so its content is
/// laid out at the column's width, not the container's.
pub(super) fn layout_grid_item(node: &StyledNode, x: f32, y: f32, area_width: f32) -> LayoutBox {
    layout_inline_block_node_as(node, x, y, area_width, ItemWidth::Stretch)
}

/// A row flex item laid out once at the content width its flex line
/// resolved (compat round 4 3단계 S6) — its children see the final width.
pub(super) fn layout_flex_item_at_width(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
    content_width: f32,
) -> LayoutBox {
    layout_inline_block_node_as(node, x, y, available_width, ItemWidth::Exact(content_width))
}

/// How wide a picture or a `<video>` is where CSS says neither its width nor its
/// height.
fn width_by_nature(node: &StyledNode) -> f32 {
    let NodeType::Element(element) = &node.node_type else {
        return 0.0;
    };
    let said = |name| super::attribute_length(element, name);
    said("width")
        .or_else(|| Some(said("height")? * super::aspect_ratio(node)?))
        .or_else(|| super::images::natural_size(node).map(|(width, _)| width))
        .unwrap_or(300.0)
}

/// Whether its height made `node` as wide as it is.
fn is_wide_by_its_height(node: &StyledNode, content_width: f32, available_width: f32) -> bool {
    length_like(node, "width").is_none()
        && super::ratio_content_width(node, available_width).is_some_and(|width| {
            (super::clamp_width(node, width, available_width) - content_width).abs() < 0.01
        })
}

/// How tall the content of an item of a column is that says its height, at the
/// `content_width` it has: percentages in it are of no height (css-flexbox
/// §4.5). Lays it out, unless that happens inside such a measure already: how
/// tall an outer box is isn't up to it then.
pub(super) fn height_of_its_content(
    node: &StyledNode,
    available_width: f32,
    content_width: f32,
) -> f32 {
    let is_picture = is_replaced(node);
    let is_player = super::min_content::is_player(node);
    if is_picture || is_player {
        // (A width that the height made says nothing about its content.)
        let content_width = match is_wide_by_its_height(node, content_width, available_width) {
            true => super::clamp_width(node, width_by_nature(node), available_width),
            false => content_width,
        };
        let height = super::properties::height_by_its_ratio(node, content_width, available_width);
        return height.unwrap_or_else(|| match is_picture {
            true => intrinsic_height(node),
            false => player_height(node, content_width),
        });
    }
    let height = super::reuse::unless_measuring(|| {
        let mode = ItemWidth::ForContentHeight(content_width);
        let laid = layout_inline_block_node_as(node, 0.0, 0.0, available_width, mode);
        laid.dimensions.content.height
    });
    // (Its `aspect-ratio` counts as its content, too.)
    let by_ratio = super::properties::height_by_its_ratio(node, content_width, available_width);
    let is_wide = !is_wide_by_its_height(node, content_width, available_width);
    let by_ratio = by_ratio.filter(|_| is_wide).unwrap_or(0.0);
    height.unwrap_or(f32::INFINITY).max(by_ratio)
}

/// How tall a player that has no ratio is by itself: its attributes are one.
fn player_height(node: &StyledNode, content_width: f32) -> f32 {
    let NodeType::Element(element) = &node.node_type else {
        return 150.0;
    };
    let said = |name| super::attribute_length(element, name);
    match (said("width"), said("height")) {
        (Some(width), Some(height)) if width > 0.0 => content_width * height / width,
        (_, height) => height.unwrap_or(150.0),
    }
}

/// Whether a box has a height for what is in it to go by.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tall {
    No,
    /// Only for what is a share of it: that of a row or a grid, which what is in
    /// it can make higher.
    ForShares,
    Yes,
}

impl Tall {
    pub(super) fn is(tall: bool) -> Tall {
        match tall {
            true => Tall::Yes,
            false => Tall::No,
        }
    }
}

/// How wide an item of a column is, with no width of its own, once it is as tall
/// as its column makes it (css-flexbox §9.4): through its ratio, or that of what
/// has a percentage of its height. `None` where the height doesn't matter, as in
/// a column that has none to go by (not `Tall::Yes`), unless it says how tall it
/// starts.
pub(super) fn width_at_its_height(
    node: &StyledNode,
    available_width: f32,
    height: f32,
    tall: Tall,
) -> Option<f32> {
    if is_replaced(node) {
        return None;
    }
    let by_shares = || {
        // (With a height of its own, that is still a share of its column's.)
        let natural = |height| {
            with_containing_block_height(height, || {
                inline_block_shrink_to_fit_width(node, super::MAX_CONTENT_WIDTH)
            })
        };
        let natural = match node.value("height") {
            Some(Value::Length(share, Unit::Percent)) if *share > 0.0 => {
                let edges = ["border", "padding"].map(|name| edge_sizes(node, name, 0.0));
                let edges = edges.iter().map(|it| it.top + it.bottom).sum::<f32>();
                let edges = match super::properties::is_border_box(node) {
                    true => edges,
                    false => 0.0,
                };
                natural(Some((height + edges) * 100.0 / share))
            }
            _ => natural(Some(height)),
        };
        with_containing_block_height(Some(height), || {
            width_by_shares(node, available_width, natural)
        })
    };
    if super::definite_height(node).is_some() {
        return by_shares().filter(|_| super::aspect_ratio(node).is_none());
    }
    let grows = super::flex::flex_grow(node) > 0.0;
    let starts_px =
        matches!(node.value("flex-basis"), Some(Value::Length(_, unit)) if *unit != Unit::Percent);
    let starts_low = !matches!(node.value("flex-basis"), None | Some(Value::Keyword(_)));
    // (Where its column has none, one that grows is no wider than that: it may be
    // all that is in it.)
    let room = {
        let edges = ["margin", "border", "padding"];
        let edges = edges.map(|name| edge_sizes(node, name, available_width));
        let edges = edges.iter().map(|it| it.left + it.right).sum::<f32>();
        (available_width - edges).max(0.0)
    };
    if let Some(width) = super::properties::width_by_its_ratio(node, height, available_width) {
        // (One that is as tall as what is in it isn't as wide as that where it
        // has no room for it.)
        let width = super::clamp_width(node, width, available_width);
        let is_flexed = grows || starts_low;
        return match tall {
            Tall::Yes => (is_flexed || width <= room + 0.01).then_some(width),
            _ if starts_px => Some(width),
            Tall::ForShares => grows.then_some(width.min(room)),
            Tall::No if grows => {
                // (That is as tall as what is in it by its own width.)
                let width = width.min(room);
                let needs = height_of_its_content(node, available_width, width);
                (needs <= height + 0.5).then_some(width)
            }
            Tall::No => None,
        };
    }
    // (One that is as tall as what is in it has no share for that.)
    match grows || starts_low {
        true => by_shares().filter(|_| tall == Tall::Yes || starts_px),
        false => None,
    }
}

/// Whether [`width_at_its_height`] may be up to what has a percentage of it.
pub(super) fn is_wide_by_shares(node: &StyledNode) -> bool {
    let says_height = length_like(node, "height").is_some();
    let starts_low = !matches!(node.value("flex-basis"), None | Some(Value::Keyword(_)));
    (says_height || starts_low || super::flex::flex_grow(node) > 0.0)
        && node.children.iter().any(is_wide_by_a_share)
}

/// [`width_at_its_height`] of a `node` that is no picture and has no ratio, with
/// its height as the one that its children go by. (`natural`: how wide it is
/// without them.)
fn width_by_shares(node: &StyledNode, available_width: f32, natural: f32) -> Option<f32> {
    // (All that is in it leaves out what is beside its content.)
    let edges_of = |node: &StyledNode, base: f32| -> f32 {
        let edges = ["margin", "border", "padding"].map(|name| edge_sizes(node, name, base));
        edges.iter().map(|it| it.left + it.right).sum()
    };
    let room = (available_width - edges_of(node, available_width)).max(0.0);
    let of_a_share = |child: &StyledNode| {
        if !is_wide_by_a_share(child) || !takes_inline_space(child) {
            return None;
        }
        let width = super::ratio_content_width(child, room)?;
        let width = super::clamp_width(child, width, room) + edges_of(child, 0.0);
        // (And how much wider that is than it is by itself.)
        let own = with_intrinsic_probe(true, || {
            inline_block_outer_size(child, super::MAX_CONTENT_WIDTH).width
        });
        Some((width, width - own))
    };
    let shares: Vec<(f32, f32)> = node.children.iter().filter_map(of_a_share).collect();
    let widest = shares.iter().map(|(width, _)| *width).reduce(f32::max)?;
    let is_line =
        uses_inline_flow(node) || is_flex_container(node) && !super::flex::is_column_flex(node);
    let says_px = length_like(node, "height").is_some_and(|height| !height.has_percent());
    let width = match is_line {
        true => natural + shares.iter().map(|(_, more)| more).sum::<f32>(),
        // (That is at the height it says, which isn't the one it has.)
        false if says_px => {
            let others = node
                .children
                .iter()
                .filter(|child| !is_wide_by_a_share(child) && takes_inline_space(child));
            others
                .map(|child| inline_block_outer_size(child, super::MAX_CONTENT_WIDTH).width)
                .fold(0.0, f32::max)
        }
        false => natural,
    };
    let least = match says_px && !is_line {
        true => widest,
        false => widest.max(super::min_content::content_min(node)),
    };
    let width = width.max(widest).min(room).max(least);
    Some(super::clamp_width(node, width, available_width))
}

/// Whether a percentage of its container's height makes `node` as wide as it is.
pub(super) fn is_wide_by_a_share(node: &StyledNode) -> bool {
    super::has_percent(node, "height")
        && super::aspect_ratio(node).is_some()
        && length_like(node, "width").is_none()
}

/// `node` laid out again as an item of a column that made it `height` tall, if
/// it is another width than `width` at that. (Not in such a layout.)
pub(super) fn layout_at_flexed_height(
    node: &StyledNode,
    (x, y): (f32, f32),
    available_width: f32,
    (width, height): (f32, f32),
) -> Option<LayoutBox> {
    let tall = Tall::is(super::containing_block_height().is_some());
    let wide = width_at_its_height(node, available_width, height, tall)?;
    if (wide - width).abs() < 0.01 {
        return None;
    }
    super::reuse::unless_again(|| {
        let mode = ItemWidth::ExactBox(wide, height);
        layout_inline_block_node_as(node, x, y, available_width, mode)
    })
}

/// `node` laid out again as an item of a column that made it so large. (Not in
/// such a layout.)
pub(super) fn layout_in_size(
    node: &StyledNode,
    (x, y): (f32, f32),
    available_width: f32,
    (width, height): (f32, f32),
) -> Option<LayoutBox> {
    super::reuse::unless_nested(|| {
        let mode = ItemWidth::ExactBox(width, height);
        layout_inline_block_node_as(node, x, y, available_width, mode)
    })
}

/// Lays `node` out again, now that its row made it as tall as `laid` is, where
/// that says how wide something in it is (css-flexbox §9.4, step 11).
pub(super) fn lay_out_stretched(laid: &mut LayoutBox, node: &StyledNode, available_width: f32) {
    let is_by_height = |child: &StyledNode| {
        is_wide_by_a_share(child)
            || super::flex::flex_grow(child) > 0.0
                && !is_replaced(child)
                && super::aspect_ratio(child).is_some()
                && length_like(child, "width").is_none()
    };
    if !super::flex::is_column_flex(node) || !node.children.iter().any(is_by_height) {
        return;
    }
    let outer = outer_rect(laid);
    let size = (
        laid.dimensions.content.width,
        laid.dimensions.content.height,
    );
    if let Some(mut again) = layout_in_size(node, (outer.x, outer.y), available_width, size) {
        // (A `position: relative` moved it already.)
        let at = outer_rect(&again);
        super::shift_layout_subtree(&mut again, outer.x - at.x, outer.y - at.y);
        *laid = again;
    }
}

/// What a row flex item would measure without laying it out: its edges
/// and the content width `layout_inline_block_node` would give it (the
/// flex line's base size). Same functions, memoised — no layout pass.
pub(super) fn measure_inline_block_node(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
) -> LayoutBox {
    let margin = edge_sizes(node, "margin", available_width);
    let padding = edge_sizes(node, "padding", available_width);
    let border = edge_sizes(node, "border", available_width);
    LayoutBox {
        box_type: container_box_type(node),
        dimensions: Dimensions {
            content: Rect {
                x: x + margin.left + border.left + padding.left,
                y: y + margin.top + border.top + padding.top,
                width: inline_block_resolved_width(node, available_width),
                height: 0.0,
            },
            padding,
            border,
            margin,
        },
        children: Vec::new(),
    }
}

/// How an inline-block-like box gets its content width.
#[derive(Clone, Copy)]
enum ItemWidth {
    /// Its own `width`, else shrink-to-fit (inline-block, out of flow).
    ShrinkToFit,
    /// Fill the available width unless it has a width (grid item).
    Stretch,
    /// Decided by the caller (a row flex item after flexing).
    Exact(f32),
    /// Its height, too (a column's item after flexing).
    ExactBox(f32, f32),
    /// The same, for how tall what is in it is: it has no height of its own.
    ForContentHeight(f32),
}

fn layout_inline_block_node_as(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
    mode: ItemWidth,
) -> LayoutBox {
    // Inline-block ignores `margin: auto` (auto only collapses for in-flow
    // blocks), so we just take the raw declared margins here.
    let margin = edge_sizes(node, "margin", available_width);
    let padding = edge_sizes(node, "padding", available_width);
    let border = edge_sizes(node, "border", available_width);
    let stretched = (matches!(mode, ItemWidth::Stretch)
        && content_width_value(node, "width", available_width).is_none()
        && intrinsic_width(node).is_none())
    .then(|| {
        let fill = (available_width
            - margin.left
            - margin.right
            - border.left
            - border.right
            - padding.left
            - padding.right)
            .max(0.0);
        clamp_width(node, fill, available_width)
    });
    let content_width = match mode {
        ItemWidth::Exact(width)
        | ItemWidth::ExactBox(width, _)
        | ItemWidth::ForContentHeight(width) => width.max(0.0),
        _ => stretched.unwrap_or_else(|| inline_block_resolved_width(node, available_width)),
    };
    // A text that is an item itself wraps at its box, not on lines.
    let is_text = matches!(node.node_type, NodeType::Text(_));
    let content_width = if is_text {
        width_of_its_words(node, content_width)
    } else {
        content_width
    };

    let content_x = x + margin.left + border.left + padding.left;
    let content_y = y + margin.top + border.top + padding.top;

    // Same dispatch as the regular block path with extra branches for flex
    // and grid containers: dispatch to their respective placement algorithms
    // first; else if every child is inline, run inline flow; otherwise stack
    // block children top-to-bottom inside our content box.
    let measures = matches!(mode, ItemWidth::ForContentHeight(_));
    let own_height = match mode {
        ItemWidth::ExactBox(_, height) => Some(height),
        _ => definite_height(node).filter(|_| !measures),
    };
    // A table cell's row sizes it: `aspect-ratio` is for boxes other than
    // internal table boxes (CSS Sizing 4 §5.1 — Codex review on PR #67).
    let ratio_height = (!super::table::is_table_cell(node) && !measures)
        .then(|| ratio_content_height(node, content_width, available_width))
        .flatten();
    let cb_height = own_height.or(ratio_height.map(|h| clamp_height(node, h)));
    // Under a blocking change or a clamp, nothing below comes from the
    // last frame (compat round 9 2단계 C1, as in `layout_block_box` — Codex
    // review on PR #45).
    let clamps = super::line_clamp::line_clamp(node).is_some();
    // It starts a formatting context: it grows to hold its floats.
    let ((mut children, content_height), floats_bottom) = floats::with_context(|| {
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
                        // The same block flow a block runs (compat round 7 3c, live-qa
                        // G1a): inline runs grouped into line boxes, inter-element
                        // whitespace dropped, floats placed, sibling margins collapsed.
                        // Each child used to be laid out on its own — a whitespace text
                        // node between two blocks became a line of its own (enwiki's
                        // header was 256px tall for Chrome's ~80), and floats were
                        // stacked as blocks.
                        layout_block_flow_children(node, content_x, content_y, content_width, false)
                    }
                })
            })
        })
    });
    let mut auto_content_height =
        content_height.max(floats_bottom.map_or(0.0, |bottom| bottom - content_y));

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
        (None, None) => {
            let own = intrinsic_height_at(node, content_width);
            clamp_height(node, auto_content_height.max(own))
        }
    };

    let mut layout_box = LayoutBox {
        box_type: container_box_type(node),
        dimensions: Dimensions {
            content: Rect {
                x: content_x,
                y: content_y,
                width: content_width,
                height: content_height,
            },
            padding,
            border,
            margin,
        },
        children,
    };
    apply_relative_offset(&mut layout_box, node, available_width);
    layout_box
}

/// Content-box width and height of an inline box. One function for both
/// because both come from the same walk over the children: measuring them
/// separately visited every child twice per nesting level (2^depth on
/// Wikipedia's nested spans).
///
/// Width: text uses `measure_inline_text` (cosmic-text advances when fonts
/// are installed, a `font_size * 0.75` per-char estimate in tests), capped at
/// `parent_width` so a paragraph wider than its container settles into one
/// content box that paint soft-wraps in the same budget. Height: text
/// reserves `line_count * line_height` for that same wrap (one line in the
/// no-fonts test path). Percent heights should reference the parent's
/// height, but only `parent_width` is on hand — toy pages haven't needed it.
fn inline_content_size(node: &StyledNode, parent_width: f32) -> (f32, f32) {
    content_size(node, parent_width, false)
}

/// `in_lines`: `node` has line boxes, or is on some — the space a text
/// starts with collapses away at a line's start. In an inline laid out as one
/// box it stays (`layout_inline_sequence_no_wrap`).
fn content_size(node: &StyledNode, parent_width: f32, in_lines: bool) -> (f32, f32) {
    if let Some(size) = super::properties::svg_fill_size(node, parent_width) {
        return size;
    }
    // A percentage is no size of a plain inline (as in `flows_through`), nor
    // is any width of one with lines of its own: none applies (CSS 2.1
    // §10.2), and a line longer than it would be left without room.
    let sized = |name: &str| {
        !(is_splittable_inline(node)
            && !node.children.is_empty()
            && (super::has_percent(node, name) || name == "width" && breaks_inside(node)))
    };
    let declared_width = content_width_value(node, "width", parent_width)
        .filter(|_| sized("width"))
        .or_else(|| ratio_content_width(node, parent_width).filter(|_| is_replaced(node)))
        .or_else(|| intrinsic_width(node))
        .or_else(|| super::min_content::auto_field_width(node))
        // `min-width`/`max-width` apply to an inline picture too (CSS 2.1
        // §10.4; they don't to a non-replaced inline box). Its height then
        // follows the limited width: rust-lang.org's icons are 512px SVGs
        // under `max-width: 8rem`.
        .map(|width| {
            if is_image(node) || is_frame(node) {
                clamp_width(node, width, parent_width)
            } else if is_splittable_inline(node) && !node.children.is_empty() {
                // Nor does a px width: a word longer than it isn't left to
                // run over what is next.
                width.max(super::min_content::content_min(node))
            } else {
                width
            }
        });
    if let Some(width) = declared_width.filter(|_| is_frame(node)) {
        let height = definite_height(node)
            .or_else(|| ratio_content_height(node, width, parent_width))
            .unwrap_or_else(|| intrinsic_height(node));
        return (width, clamp_height(node, height));
    }
    // An inline replaced element takes `aspect-ratio` (step 5a); a
    // non-replaced inline box doesn't.
    let declared_height = definite_height(node)
        .filter(|_| sized("height"))
        .or_else(|| {
            let width = declared_width.filter(|_| is_replaced(node))?;
            ratio_content_height(node, width, parent_width).map(|height| clamp_height(node, height))
        });
    if let (Some(width), Some(height)) = (declared_width, declared_height) {
        return (width, height);
    }
    let (width, height) = match &node.node_type {
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => (0.0, 0.0),
        NodeType::Text(text) => {
            let text = collapsed_text(node, text);
            let width = match declared_width {
                Some(width) => width,
                None => {
                    measure_inline_text(node, &text).min(width_of_its_words(node, parent_width))
                }
            };
            let height = match declared_height {
                Some(height) => height,
                None => {
                    // The space it ends with hangs: a box as wide as the
                    // rest of it still has it on one line.
                    let text = if in_lines {
                        without_edge_spaces(node, &text)
                    } else if super::line_flow::collapsible_text(node) {
                        text.trim_end_matches(' ')
                    } else {
                        &text
                    };
                    let lines = inline_text_line_count(node, text, parent_width);
                    inline_line_height_px(node) * lines.max(1) as f32
                }
            };
            (width, height)
        }
        NodeType::Element(element) if element.tag_name == "img" => (200.0, intrinsic_height(node)),
        NodeType::Element(_) => {
            let mut lines = MeasuredLines {
                in_lines,
                ..MeasuredLines::default()
            };
            lines.add(&node.children, parent_width);
            let (width, height) = (lines.width(), lines.above + lines.line_height);
            let height = if in_lines {
                stacked_height(node, parent_width).unwrap_or(height)
            } else {
                height
            };
            let width =
                super::table::max_width(node, width + row_flex_measure_gaps(node, parent_width));
            // The lines after a clamp aren't in it (they are only drawn).
            let height = if super::line_clamp::line_clamp(node).is_some() {
                let laid_out = layout_inline_block_node(node, 0.0, 0.0, parent_width);
                height.min(laid_out.dimensions.content.height)
            } else {
                height
            };
            // A size, so never negative: children with negative side
            // margins can sum below 0, and nested wrappers then multiply it
            // (see `inline_block_shrink_to_fit_width`).
            (width.max(0.0), height.max(intrinsic_height(node)))
        }
    };
    (
        declared_width.unwrap_or(width),
        declared_height.unwrap_or(height),
    )
}

/// The content height of a box whose children lie one below another: the
/// blocks in it — each inline run between them is one — or the items of a
/// column. `None` where they share lines.
fn stacked_height(node: &StyledNode, width: f32) -> Option<f32> {
    let is_column = is_column_flex(node) || is_one_column_grid(node);
    if is_column {
        let gap = super::flex::gap_px(node, "row-gap", None);
        let items = node
            .children
            .iter()
            .filter(|child| takes_inline_space(child) && !super::is_layout_whitespace_text(child));
        let (height, count) = items.fold((0.0, 0_usize), |(sum, count), item| {
            (sum + inline_total_size(item, width).height, count + 1)
        });
        return Some(height + gap * count.saturating_sub(1) as f32);
    }
    let is_block = !is_inline_node(node) || is_inline_block(node) || has_float(node);
    if !is_block
        || is_flex_container(node)
        || is_grid_container(node)
        || super::table::is_table_container(node)
        || uses_inline_flow(node)
    {
        return None;
    }
    // Floats go beside what follows them, and the box is around them too.
    let (mut y, mut floats_end, mut margin_above) = (0.0_f32, 0.0_f32, 0.0_f32);
    for group in group_block_children(&node.children) {
        let height = match group {
            BlockChild::InlineRun(range) => {
                let mut lines = MeasuredLines {
                    in_lines: true,
                    ..MeasuredLines::default()
                };
                lines.add(&node.children[range], width);
                margin_above = 0.0;
                lines.above + lines.line_height
            }
            BlockChild::Single(i) => {
                let child = &node.children[i];
                if !takes_inline_space(child) {
                    continue;
                }
                let height = inline_total_size(child, width).height;
                if has_float(child) {
                    floats_end = floats_end.max(y + height);
                    continue;
                }
                // The margins between two blocks are one.
                let margin = edge_sizes(child, "margin", width);
                let shared = margin.top.min(margin_above).max(0.0);
                margin_above = margin.bottom;
                height - shared
            }
        };
        y += height;
    }
    Some(y.max(floats_end))
}

/// Whether a child adds to its inline parent's measured size: not
/// `display: none` (a `<style>` measured its CSS text as words — kowiki's
/// 2,528px empty span) and not absolute / fixed (out of flow — a hidden
/// flyout menu inflated every nav item's flex basis, apple). The same
/// filter `layout_inline_sequence_no_wrap` applies when it places them
/// (compat round 4 3c-1, shape S2).
fn takes_inline_space(child: &StyledNode) -> bool {
    !is_display_none(child) && !is_out_of_flow(child)
}

/// Whether the words of a text that wraps stick out of a narrower box.
pub(super) fn words_stay_whole(node: &NodeStyle) -> bool {
    super::line_flow::stay_whole(node)
        && super::line_flow::collapsible_text(node)
        && !text_never_wraps(node)
}

/// Whether `room` is enough for the longest word of a text, whatever its
/// letters: none is much wider than its font is tall.
fn holds_any_word(node: &StyledNode, room: f32) -> bool {
    let NodeType::Text(text) = &node.node_type else {
        return false;
    };
    let words = text.split(super::is_document_white_space);
    let longest = words.map(|word| word.chars().count()).max().unwrap_or(0);
    longest as f32 * inline_font_size(node) * 3.0 <= room
}

/// The width a text wraps in as one box with `room` for it.
fn width_of_its_words(node: &StyledNode, room: f32) -> f32 {
    if words_stay_whole(node) && !holds_any_word(node, room) {
        room.max(super::min_content::content_min(node))
    } else {
        room
    }
}

/// [`intrinsic_height`] of `node` with `width` for its content: a text that is
/// a flex or grid item itself and has several rows there is as tall as they
/// are. (One row is a glyph row: see docs/gotchas/layout.md.)
pub(super) fn intrinsic_height_at(node: &StyledNode, width: f32) -> f32 {
    let one = intrinsic_height(node);
    let NodeType::Text(raw) = &node.node_type else {
        return one;
    };
    let text = collapsed_text(node, raw);
    let text = without_edge_spaces(node, &text);
    // A kept newline ends its row; nothing after it starts another.
    let rows = super::line_flow::rows_of(node, text);
    let text = rows.as_deref().unwrap_or(text);
    let text = text.strip_suffix('\n').unwrap_or(text);
    // (The width it was given can lack the last bits of its own.)
    if !text.contains('\n') && measure_inline_text(node, text) <= width + 0.1 {
        return one;
    }
    match inline_text_line_count(node, text, width) {
        0 | 1 => one,
        rows => inline_line_height_px(node) * rows as f32,
    }
}

fn inline_text_line_count(node: &StyledNode, text: &str, wrap_width: f32) -> u32 {
    if words_stay_whole(node) {
        let room = width_of_its_words(node, wrap_width.max(0.0));
        return super::line_flow::wrap_starts(node, text, room, true).len() as u32;
    }
    broken_text_line_count(node, text, wrap_width)
}

/// [`inline_text_line_count`] of a text whose words may break.
pub(super) fn broken_text_line_count(node: &NodeStyle, text: &str, wrap_width: f32) -> u32 {
    let wrap = (!text_never_wraps(node)).then_some(wrap_width);
    text_line_count(node, text, wrap)
}

/// Rows of `text` (already collapsed) at `node`'s font, broken at
/// `wrap_width` when it is `Some` — and at preserved newlines either way.
/// Layout reserves this many line boxes; paint lays the rows out the same.
pub(crate) fn text_line_count(node: &NodeStyle, text: &str, wrap_width: Option<f32>) -> u32 {
    if crate::font_system::shared_font_system().is_none() {
        return 1;
    }
    let family = inline_font_family(node);
    crate::render::measure_text_wrap_with_family(
        text,
        inline_font_size(node),
        wrap_width,
        family.as_deref(),
        inline_font_weight(node),
    )
    .1
}

/// `white-space: nowrap` / `pre`: the text breaks only at preserved
/// newlines, never to fit the width (compat round 7 3a — line counting
/// wrapped it anyway, and cosmic-text's default wrap broke inside words:
/// github's "Branche/s", daum's one-line titles on two rows).
pub(crate) fn text_never_wraps(node: &NodeStyle) -> bool {
    matches!(
        node.value("white-space"),
        Some(Value::Keyword(kw)) if kw == "nowrap" || kw == "pre"
    )
}

pub(super) fn inline_font_size(node: &NodeStyle) -> f32 {
    // font-size is always Px after the style pass, so the percent base is irrelevant here.
    length_value(node, "font-size", 0.0).unwrap_or(16.0)
}

/// Multiplier used for `line-height: normal` (and unset). The spec lets a UA
/// derive this from font metrics (ascent + descent + line gap), which Chrome
/// and Firefox do per font; 1.2 is the conservative average that proportional
/// body fonts (Helvetica, Arial, Times, system UI) cluster around — close
/// enough that text renders within ~1px per line of Chrome on the pages
/// Phase 6 targets, without plumbing per-font metrics through cosmic-text.
pub(crate) const NORMAL_LINE_HEIGHT_RATIO: f32 = 1.2;

/// One line's height for `node`'s text (`line-height` against its own
/// `font-size`). A text box is this times its line count tall.
pub fn inline_line_height_px(node: &NodeStyle) -> f32 {
    // CSS `line-height` resolves against the element's *own* font-size:
    // - <number>: bare multiplier (inherits as the number, applied per element)
    // - <length>: absolute (em/rem already converted to Px during style)
    // - <percent>: applied to this node's font-size
    // - keyword `normal` / unset: metric-driven; we approximate with 1.2×.
    let font_size = inline_font_size(node);
    match node.value("line-height") {
        Some(Value::Number(multiplier)) => font_size * multiplier,
        Some(Value::Length(value, Unit::Px)) => *value,
        Some(Value::Length(value, Unit::Percent)) => font_size * value / 100.0,
        Some(Value::Length(value, _)) => *value,
        _ => font_size * NORMAL_LINE_HEIGHT_RATIO,
    }
}

fn inline_char_width(node: &NodeStyle) -> f32 {
    inline_font_size(node) * 0.75
}

// Measure the rendered width of `text` at `node`'s font size. When the
// shared cosmic-text FontSystem is installed (the binary at runtime) we
// route through `render::measure_text_width` for shaped advances; the
// uninstalled branch (every unit test that does not call
// `state::install_fonts`) falls back to the legacy character-count ×
// `font_size * 0.75` estimate so layout assertions stay deterministic
// without touching the host's font set.
pub(super) fn measure_inline_text(node: &NodeStyle, text: &str) -> f32 {
    if crate::font_system::shared_font_system().is_none() {
        return text.chars().count() as f32 * inline_char_width(node);
    }
    let family = inline_font_family(node);
    crate::render::measure_text_wrap_with_family(
        text,
        inline_font_size(node),
        None,
        family.as_deref(),
        inline_font_weight(node),
    )
    .0
}

fn inline_font_family(node: &NodeStyle) -> Option<String> {
    super::properties::font_families(node)
}

/// CSS `vertical-align` shift in pixels relative to the line's baseline.
/// Positive moves down (sub), negative moves up (super); `None` means
/// the child stays at the line's natural top-aligned position. The shift
/// is rooted in the child's own font-size so a sup nested in a 30px
/// heading lifts further than a sup inside 14px body copy. 0.4× the
/// child's font (which is ~0.33× the parent under the `font-size:
/// smaller` ratio) is the conservative offset Chrome and Firefox both
/// land near for footnote markers.
pub(super) fn vertical_align_shift_dy(node: &StyledNode) -> Option<f32> {
    match node.value("vertical-align") {
        Some(Value::Keyword(keyword)) => match keyword.as_str() {
            "super" => Some(-0.4 * inline_font_size(node)),
            "sub" => Some(0.4 * inline_font_size(node)),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn inline_font_weight(node: &NodeStyle) -> u16 {
    // Mirrors `display_list::font_weight_value`: keyword bold/normal map to
    // 700/400, numeric values pass through clamped, anything else falls
    // back to the cosmic-text default of 400. Inline measurement consults
    // this so a `<b>` run shapes against the same bold face the paint pass
    // will render, keeping shrink-to-fit widths consistent.
    match node.value("font-weight") {
        Some(Value::Keyword(keyword)) => match keyword.to_ascii_lowercase().as_str() {
            "bold" => 700,
            "normal" => 400,
            _ => 400,
        },
        Some(Value::Number(n)) => (n.round() as i32).clamp(1, 1000) as u16,
        _ => 400,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{css, html, style};

    #[test]
    fn pseudo_part_is_in_the_inline_memo_key() {
        // Compat round 5 4a: a `::before` box carries its host's NodeId.
        // Measuring the host measures the box first with the same width;
        // without the part in the key the host's size then overwrote the
        // box's, and the next read of the box got the host's.
        let document = html::parse("<html><body><span id=s>ab</span></body></html>").unwrap();
        let root = document.roots()[0];
        let sheet = css::parse("#s::before { content: 'WWWWWWWW'; }").unwrap();
        let styled = style::style_tree(&document, root, &[sheet]);
        let prepared = super::super::box_tree::prepare(&styled);
        fn find(n: &StyledNode) -> Option<&StyledNode> {
            if matches!(&n.node_type, NodeType::Element(e) if e.attributes.get("id").is_some_and(|v| v == "s"))
            {
                return Some(n);
            }
            n.children.iter().find_map(find)
        }
        let host = find(&prepared).expect("the span");
        let wrapper = &host.children[0];
        assert!(wrapper.pseudo.is_some(), "the ::before box comes first");
        let fresh = compute_inline_total_size(wrapper, 400.0).width;
        let (host_w, wrapper_w) = with_inline_size_memo(|| {
            let host_w = inline_total_size(host, 400.0).width;
            (host_w, inline_total_size(wrapper, 400.0).width)
        });
        assert_eq!(wrapper_w, fresh);
        assert!(wrapper_w < host_w, "{wrapper_w} < {host_w}");
    }
}
