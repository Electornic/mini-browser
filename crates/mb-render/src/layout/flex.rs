// CSS Flexbox layout — grow/shrink, justify-content, align-items/-self,
// gaps and row wrapping (lines, align-content — compat round 4 5a′).

use crate::{
    css::Value,
    dom::{ElementData, NodeType},
    style::{NodeStyle, StyledNode},
};

use super::inline::{
    layout_flex_item_at_width, layout_grid_item, layout_inline_block_node, layout_out_of_flow,
    measure_inline_block_node,
};
use super::properties::ratio_holds_for_border_box;
use super::{
    LayoutBox, aspect_ratio, clamp_height, clamp_width, containing_block_height, has_height_limits,
    has_width_limits, in_intrinsic_probe, is_display_none, is_layout_whitespace_text,
    is_out_of_flow, length_like, outer_rect, shift_layout_subtree,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlexDirection {
    Row,
    Column,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JustifyContent {
    FlexStart,
    Center,
    FlexEnd,
    /// `start` and `end`: the container's, whichever way its items run.
    Start,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlignItems {
    Stretch,
    FlexStart,
    Center,
    FlexEnd,
    /// `start` and `end`: the container's sides, which `wrap-reverse` doesn't
    /// swap.
    Start,
    End,
}

pub(super) fn layout_flex_children(
    container: &StyledNode,
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
) -> (Vec<LayoutBox>, f32) {
    // Two-pass placement. Pass 1: lay out every in-flow item at the container's
    // content origin so we can measure each item's outer main/cross size
    // without committing to a final position. Pass 2: read justify-content
    // (main axis) and align-items (cross axis), shift each item by its
    // computed offset on each axis. For align-items: stretch, items without
    // an explicit cross size also have their content cross size grown to fill
    // the container.
    //
    // Sizing comes from the inline-block path (explicit width wins, otherwise
    // shrink-to-fit). Margin collapse and floats are skipped on flex items
    // per spec.
    let direction = flex_direction(container);
    let justify = justify_content(container);
    let align = align_items(container);
    // A wrapping column (compat round 5 4c) breaks its lines at its
    // definite height, else at a px `max-height` (yna's footer menu);
    // with neither it is one line.
    let column_wrap_size = match direction {
        FlexDirection::Column if flex_wrap(container) != FlexWrap::NoWrap => {
            containing_block_height().or_else(|| max_height_px(container))
        }
        _ => None,
    };

    let mut boxes: Vec<LayoutBox> = Vec::with_capacity(children.len());
    // Track (boxes index, source styled node) for each in-flow item so pass 2
    // can read the styled node again to decide whether stretch should grow
    // the item.
    let mut in_flow: Vec<(usize, &StyledNode)> = Vec::new();

    for child in children {
        if is_display_none(child) {
            continue;
        }
        // Inter-element whitespace text nodes (preserved by the HTML
        // parser to keep inline runs spaced) must not become flex
        // items — they would steal a slot in the main-axis packing
        // and break grow/shrink/align math.
        if is_layout_whitespace_text(child) {
            continue;
        }
        if is_out_of_flow(child) {
            // Static-position approximation, same trick as inline flow: drop
            // the absolute child at the container's content origin and let
            // the absolute reposition pass at the tree root move it.
            let abs_box = layout_out_of_flow(child, content_x, content_y, content_width);
            boxes.push(abs_box);
            continue;
        }
        in_flow.push((boxes.len(), child));
        // A column item that stretches is laid out at the container's
        // width up front (its children too) — growing only its box after a
        // shrink-to-fit layout left the children at the narrow width: a
        // banner whose only in-flow content was whitespace laid its
        // absolute slides and controls out 10px wide (korea-kr, exposed by
        // 3c-1). One layout either way. Not while probing a size: the
        // proxy width would become the item's (F1b/5f).
        // In a wrapping column the lines are as wide as their items, so
        // its items are laid out at their own width and stretched later.
        let stretch_now = matches!(direction, FlexDirection::Column)
            && column_wrap_size.is_none()
            && (super::fills_its_room_in(child, content_width)
                || matches!(align_self(child, align), AlignItems::Stretch)
                    && !has_explicit_cross_size(child, direction)
                    && !has_auto_cross_margin(child, direction))
            && !in_intrinsic_probe();
        boxes.push(if stretch_now {
            layout_grid_item(child, content_x, content_y, content_width)
        } else if matches!(direction, FlexDirection::Row) {
            // A row item is only measured here; it is laid out once, at the
            // width flexing gives it, below (S6).
            measure_inline_block_node(child, content_x, content_y, content_width)
        } else {
            layout_flex_item(child, content_x, content_y, content_width)
        });
    }

    // Apply explicit `flex-basis: <length>` as a content-axis override on
    // top of pass-1 sizing. CSS spec: flex-basis takes precedence over the
    // item's `width`/`height` along the main axis, so the override happens
    // after pass 1 even though it would also have been valid to substitute
    // the basis upstream.
    // A percentage basis resolves against the container's main size: the
    // content width for a row, its definite height for a column (`None` →
    // the basis behaves as `content`, i.e. auto) — step 1b, `flex: 1` is
    // `1 1 0%`.
    let main_size = match direction {
        FlexDirection::Row => Some(content_width),
        FlexDirection::Column => containing_block_height(),
    };
    // A row item with an aspect ratio (an `<img>`'s natural one) that
    // stretches to a definite cross size takes its base size from that
    // size through the ratio (css-flexbox §9.2 3B, "definite cross size"
    // includes a stretched one on a single line with a definite height).
    let stretched_cross = match direction {
        FlexDirection::Row if wrap_is_single_line(container) && !in_intrinsic_probe() => {
            containing_block_height()
        }
        _ => None,
    };
    // The widths that pictures get of the row's height: no narrower than
    // those do they shrink (§4.5), whatever their own size.
    let mut from_height: Vec<Option<f32>> = vec![None; boxes.len()];
    // How tall the items of a column stay, whatever its height (§4.5).
    let mut least_heights = vec![0.0; boxes.len()];
    let own_heights: Vec<f32> = boxes.iter().map(|b| b.dimensions.content.height).collect();
    for &(i, child) in &in_flow {
        if direction == FlexDirection::Row && super::inline::is_replaced(child) {
            from_height[i] = super::ratio_content_width(child, content_width);
        }
        if let Some(cross) = stretched_cross
            && matches!(align_self(child, align), AlignItems::Stretch)
            && !has_explicit_cross_size(child, direction)
            && length_like(child, "width").is_none()
            && let Some(ratio) = aspect_ratio(child)
        {
            let d = &boxes[i].dimensions;
            let edges = d.margin.top
                + d.margin.bottom
                + d.border.top
                + d.border.bottom
                + d.padding.top
                + d.padding.bottom;
            let content_height = clamp_height(child, (cross - edges).max(0.0));
            // Through the box the ratio holds for (a CSS ratio under
            // `box-sizing: border-box` — the border box).
            let content_width = if ratio_holds_for_border_box(child) {
                let vertical = d.border.top + d.border.bottom + d.padding.top + d.padding.bottom;
                let horizontal = d.border.left + d.border.right + d.padding.left + d.padding.right;
                ((content_height + vertical) * ratio - horizontal).max(0.0)
            } else {
                content_height * ratio
            };
            force_item_content_main(&mut boxes[i], content_width, direction);
            from_height[i] = Some(content_width);
        }
        if let Some(mut basis) = flex_basis_content_main(child, main_size) {
            if super::properties::is_border_box(child) {
                let [border, padding] = [boxes[i].dimensions.border, boxes[i].dimensions.padding];
                basis = match direction {
                    FlexDirection::Row => {
                        basis - border.left - border.right - padding.left - padding.right
                    }
                    FlexDirection::Column => {
                        basis - border.top - border.bottom - padding.top - padding.bottom
                    }
                };
            }
            force_item_content_main(&mut boxes[i], basis, direction);
        }
    }

    // Gaps (compat round 4 5a′): between items on the main axis
    // (`column-gap` for a row, `row-gap` for a column) and between lines
    // on the cross axis (`row-gap` for a row, `column-gap` for a column —
    // 4c).
    let main_gap = match direction {
        FlexDirection::Row => gap_px(container, "column-gap", Some(content_width)),
        FlexDirection::Column => gap_px(container, "row-gap", containing_block_height()),
    };
    let cross_gap = match direction {
        FlexDirection::Row => gap_px(container, "row-gap", containing_block_height()),
        FlexDirection::Column => gap_px(container, "column-gap", Some(content_width)),
    };
    let gaps = |n: usize| main_gap * n.saturating_sub(1) as f32;

    if direction == FlexDirection::Column && !in_intrinsic_probe() {
        for &(i, child) in &in_flow {
            if !has_no_automatic_min_height(child) {
                least_heights[i] = own_heights[i];
            }
        }
        // Those that say their height or have it from their width get as low as
        // what is in them. (Measured only where that counts.)
        let size = containing_block_height().or_else(|| max_height_px(container));
        let total: f32 = in_flow
            .iter()
            .map(|&(i, child)| hypothetical_outer_height(child, &boxes[i], least_heights[i]))
            .sum();
        let is_full = size.is_some_and(|size| total + gaps(in_flow.len()) > size);
        for &(i, child) in &in_flow {
            let laid = &boxes[i].dimensions.content;
            // (Only one that can be laid out again gets lower than what aligns
            // its content.)
            if super::reuse::is_again() && aligns_by_its_height(child) {
                continue;
            }
            if least_heights[i] > 0.0
                && super::definite_height(child).is_some()
                && (laid.height < own_heights[i] || is_full && flex_shrink(child) > 0.0)
            {
                least_heights[i] = own_heights[i].min(super::inline::height_of_its_content(
                    child,
                    content_width,
                    laid.width,
                ));
            }
        }
    }
    // One is no lower than what is in it where that has no height to be a share of.
    // (One that is as wide as its column or says a width is that wide anyway.)
    if direction == FlexDirection::Column && !in_intrinsic_probe() {
        for &(i, child) in &in_flow {
            if least_heights[i] > 0.0
                && super::definite_height(child).is_none()
                && length_like(child, "width").is_none()
                && !super::fills_its_room_in(child, content_width)
                && (!matches!(align_self(child, align), AlignItems::Stretch)
                    || has_auto_cross_margin(child, direction))
                && (super::inline::is_wide_by_shares(child)
                    || flex_grow(child) > 0.0
                        && super::aspect_ratio(child).is_some()
                        && !super::inline::is_replaced(child)
                        && has_a_share_of_its_height(child))
            {
                let natural = super::with_containing_block_height(None, || {
                    super::inline::inline_block_shrink_to_fit_width(child, content_width)
                });
                let width = natural.min(boxes[i].dimensions.content.width);
                let needs = super::inline::height_of_its_content(child, content_width, width);
                least_heights[i] = own_heights[i].min(needs);
            }
        }
    }
    // The size of an item before it is flexed, within its limits.
    let outer_heights = |line: &[(usize, &StyledNode)]| -> f32 {
        line.iter()
            .map(|&(i, child)| hypothetical_outer_height(child, &boxes[i], least_heights[i]))
            .sum::<f32>()
            + gaps(line.len())
    };

    // Container's main-axis content size. Row direction is anchored to the
    // already-resolved content_width. Column direction needs an explicit
    // height for `justify-content`/grow to have any leftover to distribute —
    // height: auto falls back to what the items need, within its limits, so
    // only those leave or take space.
    let mut container_main_size = match direction {
        FlexDirection::Row => content_width,
        // Inside our child layout the installed containing-block height
        // is this container's own definite height (step 1p).
        // (One with a ratio grows with its content, css-sizing-4 §5.1.)
        FlexDirection::Column => match containing_block_height() {
            Some(height) if grows_past_its_ratio(container) => match column_wrap_size {
                Some(_) => height,
                None => super::ratio_used_height(container, height, outer_heights(&in_flow)),
            },
            Some(height) => height,
            None => clamp_height(container, outer_heights(&in_flow)),
        },
    };

    // Flex lines (5a′): a wrapping row breaks before an item whose
    // hypothetical outer width (base size clamped by min/max-width) plus
    // the gap would overflow the line; the first item of a line always
    // stays. `nowrap` is one line; a column wraps the same way on heights
    // within `column_wrap_size` (4c).
    let wrap = match direction {
        FlexDirection::Row => flex_wrap(container),
        FlexDirection::Column if column_wrap_size.is_some() => flex_wrap(container),
        FlexDirection::Column => FlexWrap::NoWrap,
    };
    let break_size = column_wrap_size.unwrap_or(container_main_size);
    let lines: Vec<Vec<(usize, &StyledNode)>> = if wrap == FlexWrap::NoWrap {
        vec![in_flow.clone()]
    } else {
        let mut lines: Vec<Vec<(usize, &StyledNode)>> = Vec::new();
        let mut line: Vec<(usize, &StyledNode)> = Vec::new();
        let mut used = 0.0_f32;
        for &(i, child) in &in_flow {
            let hypothetical = match direction {
                FlexDirection::Row => {
                    let content = boxes[i].dimensions.content.width;
                    // One with a basis of its own has its longest word yet.
                    let own_basis = flex_basis_content_main(child, Some(content_width)).is_some();
                    let floor = if own_basis && !in_intrinsic_probe() {
                        super::min_content::automatic_min_width(child, content_width)
                    } else {
                        0.0
                    };
                    main_axis_outer(&boxes[i], direction) - content
                        + clamp_width(child, content, content_width).max(floor)
                }
                FlexDirection::Column => {
                    hypothetical_outer_height(child, &boxes[i], least_heights[i])
                }
            };
            let needed = if line.is_empty() {
                hypothetical
            } else {
                used + main_gap + hypothetical
            };
            if !line.is_empty() && needed > break_size + 0.01 {
                lines.push(std::mem::take(&mut line));
                used = hypothetical;
            } else {
                used = needed;
            }
            line.push((i, child));
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    };

    // A wrapping column with an auto height is as tall as its longest
    // line, within its limits (it broke at the `max-height`).
    if matches!(direction, FlexDirection::Column)
        && wrap != FlexWrap::NoWrap
        && let longest = lines.iter().map(|line| outer_heights(line))
    {
        let longest = longest.fold(0.0, f32::max);
        container_main_size = match containing_block_height() {
            Some(height) if grows_past_its_ratio(container) => {
                super::ratio_used_height(container, height, longest)
            }
            Some(height) => height,
            None => clamp_height(container, longest),
        };
    }

    // Distribute free space along the main axis, line by line.
    for line in &lines {
        flex_line(
            &mut boxes,
            line,
            direction,
            container_main_size - gaps(line.len()),
            content_width,
            &from_height,
            &least_heights,
        );
    }

    // Row items: now the layout, once, at the resolved width — their
    // children see the item's final width. Resizing the laid-out box after
    // the fact (as columns still do on the main axis) left them at the
    // base size: a 848px column whose articles were 1,240px wide (korea-kr),
    // a `width: 100%` menu wider than its shrunk parent (github), a search
    // box wider than its row (enwiki) — compat round 4 3단계 S6. Lines are
    // broken on the measured widths, so wrapping adds no layout pass.
    if matches!(direction, FlexDirection::Row) {
        for &(i, child) in &in_flow {
            let width = boxes[i].dimensions.content.width;
            boxes[i] = layout_flex_item_at_width(child, content_x, content_y, content_width, width);
        }
    }

    if direction == FlexDirection::Column && !in_intrinsic_probe() {
        for &(i, child) in &in_flow {
            // (What is in one that got lower goes by that.)
            let laid = boxes[i].dimensions.content;
            if laid.height + 0.01 < own_heights[i] && aligns_by_its_height(child) {
                let has_width = has_explicit_cross_size(child, direction)
                    || matches!(align_self(child, align), AlignItems::Stretch)
                        && !has_auto_cross_margin(child, direction);
                let tall = super::inline::Tall::is(containing_block_height().is_some());
                let width = (!has_width)
                    .then(|| {
                        let height = laid.height;
                        super::inline::width_at_its_height(child, content_width, height, tall)
                    })
                    .flatten();
                let size = (width.unwrap_or(laid.width), laid.height);
                let at = (content_x, content_y);
                if let Some(again) = super::inline::layout_in_size(child, at, content_width, size) {
                    boxes[i] = again;
                }
                continue;
            }
            let is_aligned = !matches!(align_self(child, align), AlignItems::Stretch)
                || has_auto_cross_margin(child, direction);
            if is_aligned && !has_explicit_cross_size(child, direction) {
                let laid = &boxes[i].dimensions.content;
                let (width, height) = (laid.width, laid.height);
                let again = super::inline::layout_at_flexed_height(
                    child,
                    (content_x, content_y),
                    content_width,
                    (width, height),
                );
                if let Some(again) = again {
                    boxes[i] = again;
                }
            }
        }
    }

    // Cross sizes. One line (`nowrap`, columns): the container's cross
    // size — a definite height, or the tallest item for a row; the width
    // for a column. Several lines: each as tall as its tallest item,
    // stacked with the cross gap and `align-content`.
    let line_natural: Vec<f32> = lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|&(i, _)| cross_axis_outer(&boxes[i], direction))
                .fold(0.0, f32::max)
        })
        .collect();
    let multi_line = wrap != FlexWrap::NoWrap;
    let lines_total =
        line_natural.iter().sum::<f32>() + cross_gap * line_natural.len().saturating_sub(1) as f32;
    let container_cross_size = match direction {
        FlexDirection::Row if multi_line => containing_block_height().unwrap_or(lines_total),
        FlexDirection::Row => containing_block_height()
            .unwrap_or_else(|| line_natural.first().copied().unwrap_or(0.0)),
        FlexDirection::Column => content_width,
    };
    let reverse = flex_wrap(container) == FlexWrap::WrapReverse;
    // (A column that could wrap is one line, as wide as its widest item.)
    let (line_offsets, line_sizes) = if flex_wrap(container) != FlexWrap::NoWrap {
        align_lines(
            align_content(container),
            &line_natural,
            cross_gap,
            container_cross_size,
            reverse,
        )
    } else {
        (vec![0.0], vec![container_cross_size])
    };
    let reversed = matches!(container.value("flex-direction"),
        Some(Value::Keyword(keyword)) if keyword.ends_with("-reverse"));

    let mut main_end = 0.0_f32;
    for (k, line) in lines.iter().enumerate() {
        // After grow/shrink, `used` is the actually-occupied main size;
        // what's left (gaps excluded) goes to justify-content.
        let used: f32 = line
            .iter()
            .map(|&(i, _)| main_axis_outer(&boxes[i], direction))
            .sum();
        // (Items that need more than there is stick out where they are
        // aligned to: both sides of the middle, css-align §4.4.)
        let leftover_main = container_main_size - used - gaps(line.len());
        let item_count = line.len();
        // `auto` margins take the free space before any alignment does
        // (css-flexbox §8.1).
        let autos: usize = line
            .iter()
            .map(|&(_, child)| {
                let (before, after) = auto_main_margins(child, direction);
                usize::from(before) + usize::from(after)
            })
            .sum();
        let auto_margin = match autos {
            0 => 0.0,
            _ => leftover_main.max(0.0) / autos as f32,
        };
        // Where backwards items start. (What sticks out at the start can't be
        // scrolled to yet, so in a scroll box nothing does.)
        let from_end = match reversed && scrolls(container) {
            true => leftover_main.max(0.0),
            false => leftover_main,
        };
        let (start_offset, between) = match justify {
            _ if auto_margin > 0.0 => (0.0, 0.0),
            JustifyContent::Start => (0.0, 0.0),
            JustifyContent::End => (from_end, 0.0),
            JustifyContent::FlexStart if reversed => (from_end, 0.0),
            JustifyContent::FlexStart => (0.0, 0.0),
            JustifyContent::FlexEnd if reversed => (0.0, 0.0),
            JustifyContent::FlexEnd => (leftover_main, 0.0),
            JustifyContent::Center => (leftover_main / 2.0, 0.0),
            JustifyContent::SpaceBetween if item_count > 1 => {
                (0.0, leftover_main.max(0.0) / (item_count - 1) as f32)
            }
            // Single-item space-between collapses to flex-start (no gap to distribute).
            JustifyContent::SpaceBetween if reversed => (leftover_main.max(0.0), 0.0),
            JustifyContent::SpaceBetween => (0.0, 0.0),
            // (With no space to share, both start at the start: `safe center`.)
            JustifyContent::SpaceAround => {
                let share = leftover_main.max(0.0) / item_count.max(1) as f32;
                (share / 2.0, share)
            }
            JustifyContent::SpaceEvenly => {
                let share = leftover_main.max(0.0) / (item_count + 1) as f32;
                (share, share)
            }
        };
        let (line_size, mut line_offset) = (line_sizes[k], line_offsets[k]);
        if reverse {
            // `wrap-reverse`: lines stack from the cross end.
            line_offset = container_cross_size - line_offset - line_size;
        }
        let mut cursor = start_offset;
        for idx_in_line in 0..item_count {
            let at = if reversed {
                item_count - 1 - idx_in_line
            } else {
                idx_in_line
            };
            let (i, child) = line[at];
            let align = align_self(child, align);
            // Stretch grows the item's content cross size to fill its line,
            // but only when the item didn't declare its own cross size —
            // explicit sizes and `auto` margins win over stretch per spec.
            let (cross_before, cross_after) = auto_cross_margins(child, direction);
            let has_auto = cross_before || cross_after;
            let fills = direction == FlexDirection::Column
                && super::fills_its_room_in(child, content_width);
            if fills
                || matches!(align, AlignItems::Stretch)
                    && !has_explicit_cross_size(child, direction)
                    && !has_auto
            {
                stretch_item_to_cross(&mut boxes[i], child, line_size, content_width, direction);
            }
            let main_size = main_axis_outer(&boxes[i], direction);
            let (auto_before, auto_after) = auto_main_margins(child, direction);
            if auto_before {
                cursor += auto_margin;
            }
            let room = line_size - cross_axis_outer(&boxes[i], direction);
            let from_start = match align {
                AlignItems::FlexStart | AlignItems::Stretch | AlignItems::Start => 0.0,
                AlignItems::Center => room / 2.0,
                AlignItems::FlexEnd | AlignItems::End => room,
            };
            let sides = matches!(align, AlignItems::Start | AlignItems::End);
            let cross_offset = if has_auto {
                // One that has an `auto` margin there isn't aligned: the margin
                // takes the room, and what is too big sticks out at the end only
                // (css-flexbox §8.1).
                match (cross_before, cross_after) {
                    (true, true) => room.max(0.0) / 2.0,
                    (true, false) => room.max(0.0),
                    _ => 0.0,
                }
            } else if reverse && !sides {
                // `wrap-reverse` also swaps cross-start and cross-end in a line.
                room - from_start
            } else {
                from_start
            };
            match direction {
                FlexDirection::Row => {
                    shift_layout_subtree(&mut boxes[i], cursor, line_offset + cross_offset)
                }
                FlexDirection::Column => {
                    shift_layout_subtree(&mut boxes[i], line_offset + cross_offset, cursor)
                }
            }
            cursor += main_size;
            if auto_after {
                cursor += auto_margin;
            }
            if idx_in_line + 1 < item_count {
                cursor += between + main_gap;
            }
        }
        main_end = main_end.max(cursor);
    }

    // Auto height for the container depends on direction:
    // - row:    cross axis = height — the line (or the lines) post-stretch.
    //           An explicit height wins anyway in layout_node.
    // - column: main axis  = height, so it grows to the cumulative cursor.
    let auto_content_height = match direction {
        FlexDirection::Row => container_cross_size,
        FlexDirection::Column => main_end,
    };
    (boxes, auto_content_height)
}

/// Whether an item of a column shrinks below what is in it by itself: it says
/// how low it may be, or clips what overflows it (css-flexbox §4.5). So do a
/// `<textarea>` and a list of options: they scroll, whatever the page says.
fn has_no_automatic_min_height(node: &StyledNode) -> bool {
    let scrolls = matches!(&node.node_type, NodeType::Element(element)
        if element.tag_name == "textarea" || element.tag_name == "select" && is_a_list(element));
    scrolls
        || !matches!(node.value("min-height"), None | Some(Value::Keyword(_)))
        || super::min_content::clips(node)
}

/// Whether `node` is as tall as its ratio makes it, or as what is in it. (Not up
/// to a share of what is around it: how tall that is isn't known in it.)
fn grows_past_its_ratio(node: &StyledNode) -> bool {
    length_like(node, "height").is_none()
        && !super::has_percent(node, "max-height")
        && matches!(node.value("aspect-ratio"), Some(Value::Number(_)))
}

/// Whether where things are in `node` is up to how tall it says it is.
fn aligns_by_its_height(node: &StyledNode) -> bool {
    super::definite_height(node).is_some()
        && !node.children.is_empty()
        && (super::is_flex_or_grid_container(node) || has_a_share_of_its_height(node))
}

fn has_a_share_of_its_height(node: &StyledNode) -> bool {
    node.children
        .iter()
        .any(|child| super::has_percent(child, "height"))
}

/// Whether a `<select>` shows its options one below another.
fn is_a_list(select: &ElementData) -> bool {
    let size = select
        .attributes
        .get("size")
        .and_then(|size| size.trim().parse::<u32>().ok());
    size.map_or(select.attributes.contains_key("multiple"), |size| size > 1)
}

/// How much of a column its item `node` takes before it is flexed, within its
/// limits and no less than `least` for its content.
fn hypothetical_outer_height(node: &StyledNode, laid: &LayoutBox, least: f32) -> f32 {
    let content = laid.dimensions.content.height;
    outer_rect(laid).height - content + clamp_height(node, content.max(least))
}

/// Grow or shrink one flex line's items into `available` main size (the
/// line's gaps already taken off). Positive free space goes to flex-grow
/// (proportional to grow weight); negative to flex-shrink (proportional to
/// shrink weight × basis, per spec, so larger items absorb more). Items
/// with zero weight are skipped; min/max limits go through §9.7.
fn flex_line(
    boxes: &mut [LayoutBox],
    line: &[(usize, &StyledNode)],
    direction: FlexDirection,
    available: f32,
    content_width: f32,
    from_height: &[Option<f32>],
    least_heights: &[f32],
) {
    let total: f32 = line
        .iter()
        .map(|&(i, _)| main_axis_outer(&boxes[i], direction))
        .sum();
    let free = available - total;
    let limited = line.iter().any(|&(_, child)| match direction {
        FlexDirection::Row => has_width_limits(child),
        FlexDirection::Column => has_height_limits(child),
    });
    // A row item is no narrower than its longest word, either (§4.5), a
    // column's no lower than its content.
    let floors_of = |full: bool| -> Vec<f32> {
        line.iter()
            .map(|&(i, child)| {
                if direction == FlexDirection::Column {
                    return least_heights[i];
                }
                let narrow = full || flex_basis_content_main(child, Some(available)).is_some();
                if !narrow || in_intrinsic_probe() {
                    return 0.0;
                }
                match from_height[i] {
                    None => super::min_content::automatic_min_width(child, content_width),
                    natural => {
                        super::min_content::automatic_min_width_of(child, content_width, natural)
                    }
                }
            })
            .collect()
    };
    // (An item was measured no wider than the line: with no room left over
    // it may want more.)
    let full = free < 0.01;
    let mut floors = floors_of(full);
    // What some of them need may leave too little for the others.
    let widened: f32 = line
        .iter()
        .zip(&floors)
        .map(|(&(i, child), floor)| {
            let width = boxes[i].dimensions.content.width;
            let least = match direction {
                FlexDirection::Row => clamp_width(child, width, content_width).max(*floor),
                FlexDirection::Column => width,
            };
            (least - width).max(0.0)
        })
        .sum();
    if !full && widened > free {
        floors = floors_of(true);
    }
    let limited = limited || floors.iter().any(|&floor| floor > 0.0);
    if limited {
        // Step 5m: an item's min-/max- main size takes part in flexing.
        // Unlimited lines keep the single distribution below unchanged.
        resolve_limited_flex(boxes, line, &floors, direction, available, content_width);
    } else if free > 0.0 {
        let total_grow: f32 = line.iter().map(|&(_, child)| flex_grow(child)).sum();
        if total_grow > 0.0 {
            for &(i, child) in line {
                let grow = flex_grow(child);
                if grow > 0.0 {
                    grow_item_main(&mut boxes[i], free * grow / total_grow, direction);
                }
            }
        }
    } else if free < 0.0 {
        let total_shrink_weight: f32 = line
            .iter()
            .map(|&(i, child)| flex_shrink(child) * main_axis_content(&boxes[i], direction))
            .sum();
        if total_shrink_weight > 0.0 {
            for &(i, child) in line {
                let weight = flex_shrink(child) * main_axis_content(&boxes[i], direction);
                if weight > 0.0 {
                    // free is negative; delta is the (negative) size delta to
                    // apply to this item, so larger weights shrink more.
                    let delta = free * weight / total_shrink_weight;
                    grow_item_main(&mut boxes[i], delta, direction);
                }
            }
        }
    }
}

/// The main-axis gaps a row flex container adds to its measured
/// (max-content) width: `column-gap` between its in-flow items (5a′) — the
/// shrink-to-fit sums of `inline.rs` add only the items, so without this a
/// shrink-to-fit flex row with a gap would come out narrower than its own
/// line (and wrap or overflow). 0 for anything else.
/// A flex container whose items stack vertically.
pub(super) fn is_column_flex(node: &StyledNode) -> bool {
    is_flex_container(node) && flex_direction(node) == FlexDirection::Column
}

/// The max-content width of a wrapping column flex container whose lines
/// break at a definite height (or a px `max-height`) — its lines side by
/// side: each as wide as its widest item, plus the column gaps between
/// them (css-flexbox §9.9.1). `None` for any other container. `outer_width`
/// is an item's outer width as the caller measures it; its height comes
/// from laying it out as the column does (`layout_flex_item` — stacked
/// block children summed), under the column's own height as their
/// containing block's, as in the layout. Items keep document order
/// (`order` isn't modelled), as the layout does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MeasureKind {
    LinesWidth,
    ItemHeight,
}

type ColumnWrapMemoKey = (
    crate::dom::NodeId,
    Option<crate::style::PseudoPart>,
    u32,
    u32,
    bool,
    MeasureKind,
);

type ColumnWrapMemo = std::collections::HashMap<ColumnWrapMemoKey, Option<f32>>;

thread_local! {
    /// Wrapping-column measurements already done in the current layout
    /// pass. A column measures each item by a trial layout, and that
    /// layout measures the item's own columns again — without the memo a
    /// nest of columns did 2^depth trial layouts. `None` outside a pass.
    static COLUMN_WRAP_MEMO: std::cell::RefCell<Option<ColumnWrapMemo>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs one layout pass with the wrapping-column memo (a nested pass gets
/// its own and the outer one comes back after it, also on a panic).
pub(super) fn with_column_wrap_memo<R>(pass: impl FnOnce() -> R) -> R {
    struct Restore(Option<ColumnWrapMemo>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            COLUMN_WRAP_MEMO.with(|memo| *memo.borrow_mut() = outer);
        }
    }
    let outer = COLUMN_WRAP_MEMO.with(|memo| memo.borrow_mut().replace(ColumnWrapMemo::new()));
    let _restore = Restore(outer);
    pass()
}

/// A measurement keyed like the inline size memo: the DOM node (layout
/// holds clones of styled subtrees), the available width, the containing
/// block height and whether an intrinsic probe is running.
fn column_wrap_memoized(
    node: &StyledNode,
    available_width: f32,
    kind: MeasureKind,
    compute: impl FnOnce() -> Option<f32>,
) -> Option<f32> {
    let cb_height = super::containing_block_height().map_or(u32::MAX, f32::to_bits);
    let key = (
        node.node_id,
        node.pseudo,
        available_width.to_bits(),
        cb_height,
        in_intrinsic_probe(),
        kind,
    );
    let hit =
        COLUMN_WRAP_MEMO.with(|memo| memo.borrow().as_ref().and_then(|m| m.get(&key).copied()));
    if let Some(hit) = hit {
        return hit;
    }
    let value = compute();
    COLUMN_WRAP_MEMO.with(|memo| {
        if let Some(memo) = memo.borrow_mut().as_mut() {
            memo.insert(key, value);
        }
    });
    value
}

#[cfg(test)]
thread_local! {
    /// Trial item layouts done to measure wrapping columns — for the
    /// nesting complexity test.
    pub(super) static COLUMN_WRAP_ITEM_LAYOUTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

pub(super) fn column_wrap_natural_width(
    node: &StyledNode,
    available_width: f32,
    outer_width: impl Fn(&StyledNode) -> f32,
) -> Option<f32> {
    if !is_column_flex(node) || flex_wrap(node) == FlexWrap::NoWrap {
        return None;
    }
    column_wrap_memoized(node, available_width, MeasureKind::LinesWidth, || {
        measure_column_wrap_width(node, available_width, outer_width)
    })
}

fn measure_column_wrap_width(
    node: &StyledNode,
    available_width: f32,
    outer_width: impl Fn(&StyledNode) -> f32,
) -> Option<f32> {
    // The height the layout breaks lines at: the definite height clamped by
    // min/max-height (what `layout_block_box` installs), else a px
    // `max-height`.
    let definite = super::definite_height(node).filter(|limit| limit.is_finite());
    let limit = definite
        .or_else(|| max_height_px(node))
        .filter(|limit| limit.is_finite())?;
    // The items' containing block height: the column's definite height,
    // indefinite when only `max-height` breaks the lines.
    super::with_containing_block_height(definite, || {
        column_wrap_lines_width(node, definite, limit, available_width, outer_width)
    })
}

fn column_wrap_lines_width(
    node: &StyledNode,
    definite: Option<f32>,
    limit: f32,
    available_width: f32,
    outer_width: impl Fn(&StyledNode) -> f32,
) -> Option<f32> {
    // Percentages on the main axis (`row-gap`, `flex-basis`) are of the
    // column's definite height — a real base, not the intrinsic-size
    // probe's proxy this runs under — and indefinite (gap 0, basis =
    // content) when only `max-height` breaks the lines, as in the layout.
    let main_gap = match (length_like(node, "row-gap"), definite) {
        (Some(gap), Some(height)) if gap.has_percent() => gap.resolve(height).max(0.0),
        _ => gap_px(node, "row-gap", definite),
    };
    let cross_gap = gap_px(node, "column-gap", None);
    let mut lines: Vec<f32> = Vec::new();
    let (mut used, mut cross, mut first) = (0.0_f32, 0.0_f32, true);
    for child in node
        .children
        .iter()
        .filter(|c| !is_display_none(c) && !is_layout_whitespace_text(c) && !is_out_of_flow(c))
    {
        let width = outer_width(child);
        // The item's hypothetical main size: a `flex-basis` stands for its
        // content height; otherwise what it measures.
        // (A percentage basis is of the column's definite height and stands
        // for the content when that is indefinite, as
        // `flex_basis_content_main` resolves it in the layout.)
        let basis = length_like(child, "flex-basis")
            .filter(|basis| !basis.has_percent() || definite.is_some());
        let laid_out = || {
            column_wrap_memoized(child, available_width, MeasureKind::ItemHeight, || {
                #[cfg(test)]
                COLUMN_WRAP_ITEM_LAYOUTS.with(|c| c.set(c.get() + 1));
                Some(outer_rect(&layout_flex_item(child, 0.0, 0.0, available_width)).height)
            })
            .unwrap_or(0.0)
        };
        let main = match basis {
            Some(basis) => {
                let edges = super::edge_sizes(child, "margin", 0.0);
                let padding = super::edge_sizes(child, "padding", 0.0);
                let border = super::edge_sizes(child, "border", 0.0);
                // The basis is in the item's box-sizing box.
                let vertical = padding.top + padding.bottom + border.top + border.bottom;
                let mut content = basis.resolve(definite.unwrap_or(0.0));
                if super::properties::is_border_box(child) {
                    content = (content - vertical).max(0.0);
                }
                let from_basis = clamp_height(child, content)
                    + edges.top
                    + edges.bottom
                    + padding.top
                    + padding.bottom
                    + border.top
                    + border.bottom;
                // `min-height: auto` keeps a non-scrolling item at least as
                // tall as its content (css-flexbox §4.5) — what its trial
                // layout measures when it has no `height` of its own
                // (Codex review on PR #7).
                if has_automatic_min_height(child) {
                    from_basis.max(laid_out())
                } else {
                    from_basis
                }
            }
            _ => laid_out(),
        };
        if !first && used + main_gap + main > limit + 0.01 {
            lines.push(cross);
            (used, cross) = (main, width);
        } else {
            used = if first { main } else { used + main_gap + main };
            cross = cross.max(width);
        }
        first = false;
    }
    if !first {
        lines.push(cross);
    }
    let gaps = cross_gap * lines.len().saturating_sub(1) as f32;
    Some(lines.iter().sum::<f32>() + gaps)
}

/// A column item whose content sets its minimum height: `min-height` is
/// `auto`, it doesn't scroll, and it has no `height` (with one, the
/// minimum is the smaller of the two, which this measure leaves alone).
fn has_automatic_min_height(child: &StyledNode) -> bool {
    let auto = |name: &str| match child.value(name) {
        None => true,
        Some(Value::Keyword(k)) => k == "auto",
        Some(_) => false,
    };
    let visible = |name: &str| match child.value(name).or_else(|| child.value("overflow")) {
        Some(Value::Keyword(overflow)) => overflow == "visible" || overflow == "clip",
        _ => true,
    };
    auto("min-height") && auto("height") && visible("overflow-y")
}

/// A row flex item's contribution to its container's max-content width:
/// what it measures, but at least its flex base size when it can't shrink
/// (css-flexbox §9.9.1) — two `width: 0; flex: 0 0 100px` items would
/// otherwise measure 0 and be laid out at 200 outside the container
/// (Codex review on PR #7). Only a length basis: a percentage one is
/// cyclic here. The other half of §9.9.1 (a non-growable item no larger
/// than its base) is left out — it only ever narrows the container.
pub(super) fn row_item_max_content_contribution(
    child: &StyledNode,
    measured: f32,
    available_width: f32,
) -> f32 {
    if flex_shrink(child) > 0.0 {
        return measured;
    }
    outer_px_basis(child, available_width).map_or(measured, |basis| measured.max(basis))
}

/// The width around its margins that a length `flex-basis` gives an item of a
/// row, within its limits. (A percentage is of the width it helps to find.)
pub(super) fn outer_px_basis(child: &StyledNode, available_width: f32) -> Option<f32> {
    let basis = length_like(child, "flex-basis").filter(|basis| !basis.has_percent())?;
    let margin = super::edge_sizes(child, "margin", available_width);
    let padding = super::edge_sizes(child, "padding", available_width);
    let border = super::edge_sizes(child, "border", available_width);
    let edges = padding.left + padding.right + border.left + border.right;
    let mut content = basis.resolve(0.0);
    if super::properties::is_border_box(child) {
        content -= edges;
    }
    let content = super::min_content::limited(child, content.max(0.0));
    Some(content + edges + margin.left + margin.right)
}

pub(super) fn row_flex_measure_gaps(node: &StyledNode, base: f32) -> f32 {
    if !is_flex_container(node) || flex_direction(node) != FlexDirection::Row {
        return 0.0;
    }
    let items = node
        .children
        .iter()
        .filter(|c| !is_display_none(c) && !is_layout_whitespace_text(c) && !is_out_of_flow(c))
        .count();
    row_flex_gap(node, base) * items.saturating_sub(1) as f32
}

/// The gap between the items of a row (0 in a column).
pub(super) fn row_flex_gap(node: &StyledNode, base: f32) -> f32 {
    if flex_direction(node) != FlexDirection::Row {
        return 0.0;
    }
    gap_px(node, "column-gap", Some(base))
}

/// A gap property in px (5a′): `normal` and anything unset are 0; a
/// percentage is of `base` (the content box in that axis), 0 against an
/// indefinite one — and inside an intrinsic-size probe, where the base is
/// a proxy (cyclic, F1b/5f).
pub(super) fn gap_px(node: &StyledNode, name: &str, base: Option<f32>) -> f32 {
    let Some(length) = length_like(node, name) else {
        return 0.0;
    };
    let base = if length.has_percent() && in_intrinsic_probe() {
        0.0
    } else {
        base.unwrap_or(0.0)
    };
    length.resolve(base).max(0.0)
}

/// A container's `max-height` in px, when it has one that doesn't need a
/// percentage base (4c — the line length of a wrapping column with an auto
/// height).
fn max_height_px(node: &StyledNode) -> Option<f32> {
    // Through the height helper: the content-box limit (a border-box
    // `max-height` less the vertical padding and borders — Codex review on
    // PR #7); a percentage of an indefinite height is none.
    super::properties::height_value(node, "max-height").filter(|v| v.is_finite())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlexWrap {
    NoWrap,
    Wrap,
    WrapReverse,
}

/// Whether a flex container's items may take several lines.
pub(super) fn wraps(node: &StyledNode) -> bool {
    !wrap_is_single_line(node)
}

/// Whether the item `child` of the flex container `node` is as tall as it,
/// stretched in a row of one line (css-flexbox §9.8). (One of a column gets its
/// height only once the column's width is known.)
pub(super) fn is_as_tall_as(node: &StyledNode, child: &StyledNode) -> bool {
    if is_column_flex(node) {
        return false;
    }
    let says = |node: &StyledNode, name: &str| match node.value(name) {
        Some(Value::Keyword(keyword)) if keyword != "auto" => Some(keyword.clone()),
        _ => None,
    };
    let align = says(child, "align-self").or_else(|| says(node, "align-items"));
    wrap_is_single_line(node)
        && align.is_none_or(|align| matches!(align.as_str(), "stretch" | "normal"))
        && !has_auto_cross_margin(child, FlexDirection::Row)
}

/// `flex-wrap: nowrap` — the container is one flex line.
fn wrap_is_single_line(node: &StyledNode) -> bool {
    flex_wrap(node) == FlexWrap::NoWrap
}

fn flex_wrap(node: &StyledNode) -> FlexWrap {
    match node.value("flex-wrap") {
        Some(Value::Keyword(keyword)) if keyword == "wrap" => FlexWrap::Wrap,
        Some(Value::Keyword(keyword)) if keyword == "wrap-reverse" => FlexWrap::WrapReverse,
        _ => FlexWrap::NoWrap,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlignContent {
    Stretch,
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

fn align_content(node: &StyledNode) -> AlignContent {
    // `wrap-reverse` turns the lines around, but not where the container
    // starts and ends.
    let around = flex_wrap(node) == FlexWrap::WrapReverse;
    match node.value("align-content") {
        Some(Value::Keyword(k)) => match k.as_str() {
            "start" if around => AlignContent::End,
            "end" if around => AlignContent::Start,
            "flex-start" | "start" => AlignContent::Start,
            "center" => AlignContent::Center,
            "flex-end" | "end" => AlignContent::End,
            "space-between" => AlignContent::SpaceBetween,
            "space-around" => AlignContent::SpaceAround,
            "space-evenly" => AlignContent::SpaceEvenly,
            // `normal` behaves as `stretch` in a flex container.
            _ => AlignContent::Stretch,
        },
        _ => AlignContent::Stretch,
    }
}

/// Each line's cross offset and size (5a′): the lines at their natural
/// sizes with `gap` between them, the container's spare cross space
/// (only a definite height has any) spread by `align-content`.
fn align_lines(
    align: AlignContent,
    natural: &[f32],
    gap: f32,
    container: f32,
    is_reversed: bool,
) -> (Vec<f32>, Vec<f32>) {
    let n = natural.len();
    let total = natural.iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
    let spare = (container - total).max(0.0);
    // Lines that would share the spare space but need more than there is start
    // where the container does, also when they are turned around.
    let start = match is_reversed {
        true => (container - total).min(0.0),
        false => 0.0,
    };
    let mut sizes = natural.to_vec();
    let (mut offset, between) = match align {
        AlignContent::Stretch => {
            if n > 0 {
                for size in &mut sizes {
                    *size += spare / n as f32;
                }
            }
            (start, 0.0)
        }
        AlignContent::Start => (0.0, 0.0),
        // (Lines that need more than there is stick out where they are aligned
        // to, as items do.)
        AlignContent::Center => ((container - total) / 2.0, 0.0),
        AlignContent::End => (container - total, 0.0),
        AlignContent::SpaceBetween if n > 1 => (start, spare / (n - 1) as f32),
        AlignContent::SpaceBetween => (start, 0.0),
        AlignContent::SpaceAround if n > 0 => (start + spare / n as f32 / 2.0, spare / n as f32),
        AlignContent::SpaceAround => (start, 0.0),
        AlignContent::SpaceEvenly => {
            let share = spare / (n + 1) as f32;
            (start + share, share)
        }
    };
    let mut offsets = Vec::with_capacity(n);
    for size in &sizes {
        offsets.push(offset);
        offset += size + gap + between;
    }
    (offsets, sizes)
}

/// An item's `align-self` (5a′), `auto` (or unset) = the container's
/// `align-items`.
fn align_self(node: &StyledNode, container: AlignItems) -> AlignItems {
    match node.value("align-self") {
        Some(Value::Keyword(k)) if k == "auto" => container,
        Some(Value::Keyword(_)) => align_items_value(node.value("align-self")),
        _ => container,
    }
}

/// Resolve flexible lengths with min/max constraints (CSS Flexbox §9.7):
/// distribute the free space, clamp each item, freeze the items whose
/// clamp moved them the way the total violation points (or all of them
/// when it is 0), and distribute again among the rest. At most one round
/// per item. Weights are the same as the unlimited path (grow factor;
/// shrink factor × inner base size).
fn resolve_limited_flex(
    boxes: &mut [LayoutBox],
    in_flow: &[(usize, &StyledNode)],
    floors: &[f32],
    direction: FlexDirection,
    container_main: f32,
    content_width: f32,
) {
    // `floors`: the items' automatic minimum sizes.
    let clamp = |k: usize, child: &StyledNode, size: f32| match direction {
        FlexDirection::Row => clamp_width(child, size.max(floors[k]), content_width),
        FlexDirection::Column => clamp_height(child, size.max(floors[k])),
    };
    let items: Vec<(f32, f32)> = in_flow
        .iter()
        .map(|&(i, _)| {
            let base = main_axis_content(&boxes[i], direction);
            (base, main_axis_outer(&boxes[i], direction) - base)
        })
        .collect();
    let hypothetical: f32 = in_flow
        .iter()
        .zip(&items)
        .enumerate()
        .map(|(k, (&(_, child), &(base, edges)))| clamp(k, child, base) + edges)
        .sum();
    let growing = container_main > hypothetical;
    let factor = |child: &StyledNode| {
        if growing {
            flex_grow(child)
        } else {
            flex_shrink(child)
        }
    };
    // Inflexible items sit at their hypothetical size from the start.
    let mut target: Vec<f32> = Vec::with_capacity(items.len());
    let mut frozen: Vec<bool> = Vec::with_capacity(items.len());
    for (k, (&(_, child), &(base, _))) in in_flow.iter().zip(&items).enumerate() {
        let hypothetical = clamp(k, child, base);
        let inflexible = factor(child) <= 0.0
            || (growing && base > hypothetical)
            || (!growing && base < hypothetical);
        target.push(if inflexible { hypothetical } else { base });
        frozen.push(inflexible);
    }
    for _ in 0..=items.len() {
        if frozen.iter().all(|&f| f) {
            break;
        }
        let used: f32 = items
            .iter()
            .zip(&target)
            .zip(&frozen)
            .map(|((&(base, edges), &t), &f)| if f { t } else { base } + edges)
            .sum();
        let free = container_main - used;
        let weight = |k: usize, child: &StyledNode| {
            if growing {
                flex_grow(child)
            } else {
                flex_shrink(child) * items[k].0
            }
        };
        let total_weight: f32 = (0..items.len())
            .filter(|&k| !frozen[k])
            .map(|k| weight(k, in_flow[k].1))
            .sum();
        let mut violation = 0.0;
        let mut clamped = vec![0.0_f32; items.len()];
        for k in (0..items.len()).filter(|&k| !frozen[k]) {
            let child = in_flow[k].1;
            let share = if total_weight > 0.0 {
                free * weight(k, child) / total_weight
            } else {
                0.0
            };
            let unclamped = (items[k].0 + share).max(0.0);
            target[k] = clamp(k, child, unclamped);
            clamped[k] = target[k] - unclamped;
            violation += clamped[k];
        }
        for k in 0..items.len() {
            frozen[k] = frozen[k]
                || violation == 0.0
                || (violation > 0.0 && clamped[k] > 0.0)
                || (violation < 0.0 && clamped[k] < 0.0);
        }
    }
    for (&(i, _), &t) in in_flow.iter().zip(&target) {
        force_item_content_main(&mut boxes[i], t, direction);
    }
}

fn stretch_item_to_cross(
    layout_box: &mut LayoutBox,
    node: &StyledNode,
    container_cross_size: f32,
    content_width: f32,
    direction: FlexDirection,
) {
    // Grow the item's content rect on the cross axis so its outer size matches
    // the container's cross, within its limits. Margins/borders/padding stay as declared, so the
    // delta lands on content size only. Children that already laid out inside
    // do not move — they stay at their original positions and any gained
    // space appears as background area at the trailing edge, which is the
    // simplest reasonable visual approximation of stretch for a toy renderer.
    let outer = outer_rect(layout_box);
    let current_outer_cross = match direction {
        FlexDirection::Row => outer.height,
        FlexDirection::Column => outer.width,
    };
    if current_outer_cross >= container_cross_size {
        return;
    }
    let delta = container_cross_size - current_outer_cross;
    let content = &mut layout_box.dimensions.content;
    match direction {
        FlexDirection::Row => {
            let height = clamp_height(node, content.height + delta);
            content.height = content.height.max(height);
            super::inline::lay_out_stretched(layout_box, node, content_width);
        }
        FlexDirection::Column => {
            let width = clamp_width(node, content.width + delta, content_width);
            content.width = content.width.max(width);
        }
    }
}

fn align_items(node: &StyledNode) -> AlignItems {
    align_items_value(node.value("align-items"))
}

fn align_items_value(value: Option<&Value>) -> AlignItems {
    let Some(Value::Keyword(keyword)) = value else {
        return AlignItems::Stretch;
    };
    match keyword.as_str() {
        // (Baselines aren't lined up here; such an item isn't stretched.)
        "flex-start" | "baseline" => AlignItems::FlexStart,
        "flex-end" => AlignItems::FlexEnd,
        "start" | "self-start" => AlignItems::Start,
        "end" | "self-end" => AlignItems::End,
        "center" => AlignItems::Center,
        // CSS default for align-items is `stretch`.
        _ => AlignItems::Stretch,
    }
}

fn has_explicit_cross_size(node: &StyledNode, direction: FlexDirection) -> bool {
    let prop = match direction {
        FlexDirection::Row => "height",
        FlexDirection::Column => "width",
    };
    length_like(node, prop).is_some()
        || direction == FlexDirection::Column && super::has_content_keyword_width(node)
}

fn has_auto_cross_margin(node: &StyledNode, direction: FlexDirection) -> bool {
    let (before, after) = auto_cross_margins(node, direction);
    before || after
}

/// Whether an item's margins before and after it across the main axis are
/// `auto`.
fn auto_cross_margins(node: &StyledNode, direction: FlexDirection) -> (bool, bool) {
    match direction {
        FlexDirection::Row => auto_main_margins(node, FlexDirection::Column),
        FlexDirection::Column => auto_main_margins(node, FlexDirection::Row),
    }
}

/// Whether an item's margins before and after it along the main axis are
/// `auto`.
fn auto_main_margins(node: &StyledNode, direction: FlexDirection) -> (bool, bool) {
    let (before, after) = match direction {
        FlexDirection::Row => ("margin-left", "margin-right"),
        FlexDirection::Column => ("margin-top", "margin-bottom"),
    };
    (is_auto_margin(node, before), is_auto_margin(node, after))
}

fn is_auto_margin(node: &StyledNode, name: &str) -> bool {
    let value = node.value(name).or_else(|| node.value("margin"));
    matches!(value, Some(Value::Keyword(keyword)) if keyword == "auto")
}

pub(super) fn flex_grow(node: &StyledNode) -> f32 {
    // CSS default is 0 — items don't grow unless the author opts in.
    match node.value("flex-grow") {
        Some(Value::Number(value)) if *value >= 0.0 => *value,
        _ => 0.0,
    }
}

pub(super) fn flex_shrink(node: &StyledNode) -> f32 {
    // CSS default is 1 — items shrink to fit by default.
    match node.value("flex-shrink") {
        Some(Value::Number(value)) if *value >= 0.0 => *value,
        _ => 1.0,
    }
}

fn flex_basis_content_main(node: &StyledNode, main_size: Option<f32>) -> Option<f32> {
    // A length or a resolvable percentage drives the content-axis
    // override; `auto` / `content` leave layout_flex_item's width /
    // shrink-to-fit logic in charge.
    // A percentage (or a calc with one) is of the main size, and is `auto`
    // when that is indefinite — or a proxy (intrinsic-size probe, 5f).
    match length_like(node, "flex-basis")? {
        length if length.has_percent() => main_size
            .filter(|_| !in_intrinsic_probe())
            .map(|size| length.resolve(size)),
        length => Some(length.resolve(0.0)),
    }
}

fn force_item_content_main(
    layout_box: &mut LayoutBox,
    content_main: f32,
    direction: FlexDirection,
) {
    let value = content_main.max(0.0);
    match direction {
        FlexDirection::Row => layout_box.dimensions.content.width = value,
        FlexDirection::Column => layout_box.dimensions.content.height = value,
    }
}

fn grow_item_main(layout_box: &mut LayoutBox, delta: f32, direction: FlexDirection) {
    // Resize of the item's content rect. A row item is still only measured
    // at this point and is laid out at the result afterwards; a column
    // item's children keep their pass-1 positions (extra height appears as
    // background at the bottom).
    match direction {
        FlexDirection::Row => {
            layout_box.dimensions.content.width =
                (layout_box.dimensions.content.width + delta).max(0.0);
        }
        FlexDirection::Column => {
            layout_box.dimensions.content.height =
                (layout_box.dimensions.content.height + delta).max(0.0);
        }
    }
}

/// How big an item itself is, which is what it shrinks by (§9.7): not its
/// margins, borders and padding.
fn main_axis_content(layout_box: &LayoutBox, direction: FlexDirection) -> f32 {
    let content = layout_box.dimensions.content;
    match direction {
        FlexDirection::Row => content.width,
        FlexDirection::Column => content.height,
    }
}

fn main_axis_outer(layout_box: &LayoutBox, direction: FlexDirection) -> f32 {
    let outer = outer_rect(layout_box);
    match direction {
        FlexDirection::Row => outer.width,
        FlexDirection::Column => outer.height,
    }
}

fn cross_axis_outer(layout_box: &LayoutBox, direction: FlexDirection) -> f32 {
    let outer = outer_rect(layout_box);
    match direction {
        FlexDirection::Row => outer.height,
        FlexDirection::Column => outer.width,
    }
}

pub(super) fn layout_flex_item(
    node: &StyledNode,
    x: f32,
    y: f32,
    available_width: f32,
) -> LayoutBox {
    // Flex items are block-level boxes from the inside (their own children
    // still lay out as block/inline/flex), but on the outside they get
    // shrink-to-fit sizing rather than stretching to fill the parent. The
    // inline-block path already implements exactly that sizing rule, so we
    // reuse it directly.
    let width = super::inline::width_beside_its_edges(node, available_width)
        .or_else(|| super::inline::width_of_its_longest_word(node, available_width));
    match width {
        Some(width) => layout_flex_item_at_width(node, x, y, available_width, width),
        None => layout_inline_block_node(node, x, y, available_width),
    }
}

/// Whether what is too long for `node` along its main axis can be scrolled to.
pub(super) fn scrolls(node: &StyledNode) -> bool {
    let axis = match flex_direction(node) {
        FlexDirection::Row => "overflow-x",
        FlexDirection::Column => "overflow-y",
    };
    matches!(node.value(axis).or_else(|| node.value("overflow")),
        Some(Value::Keyword(keyword)) if matches!(keyword.as_str(), "auto" | "scroll"))
}

/// `flex` or `inline-flex` — the legacy path read only `flex`, so an
/// `inline-flex` box was laid out as a block of stacked children (compat
/// round 7 3c, live-qa F1: github's tabs spread across the whole row).
pub(super) fn is_flex_container(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(keyword)) if keyword == "flex" || keyword == "inline-flex")
}

fn flex_direction(node: &StyledNode) -> FlexDirection {
    // `column-reverse` is a column too: its items run backwards, but the
    // axis — and so the measured width — is the column's (Codex review on
    // PR #7; it read as a row).
    // `row-reverse` likewise stays a row.
    match node.value("flex-direction") {
        Some(Value::Keyword(keyword)) if keyword == "column" || keyword == "column-reverse" => {
            FlexDirection::Column
        }
        _ => FlexDirection::Row,
    }
}

fn justify_content(node: &StyledNode) -> JustifyContent {
    let Some(Value::Keyword(keyword)) = node.value("justify-content") else {
        return JustifyContent::FlexStart;
    };
    match keyword.as_str() {
        "center" => JustifyContent::Center,
        "flex-end" => JustifyContent::FlexEnd,
        "start" | "left" => JustifyContent::Start,
        "end" => JustifyContent::End,
        // (A column's main axis has no left or right: both are `start`.)
        "right" if flex_direction(node) == FlexDirection::Row => JustifyContent::End,
        "right" => JustifyContent::Start,
        "space-between" => JustifyContent::SpaceBetween,
        "space-around" => JustifyContent::SpaceAround,
        "space-evenly" => JustifyContent::SpaceEvenly,
        _ => JustifyContent::FlexStart,
    }
}
