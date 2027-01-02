// CSS Grid layout — track sizing, named lines, grid-area placement,
// occupancy-based auto-flow.

use crate::{
    css::{GridLine, TrackBreadth, TrackSize, Unit, Value, calc::Calc},
    style::{NodeStyle, StyledNode},
};

use super::inline::{
    layout_grid_item, layout_inline_block_node, layout_out_of_flow, measure_inline_block_node,
};
use super::{
    LayoutBox, containing_block_height, in_intrinsic_probe, is_display_none,
    is_layout_whitespace_text, is_out_of_flow, length_like, length_value, outer_rect,
    shift_layout_subtree,
};

/// `grid` or `inline-grid` (compat round 7 3c — see `is_flex_container`).
pub(super) fn is_grid_container(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(keyword)) if keyword == "grid" || keyword == "inline-grid")
}

#[derive(Debug, Clone, Copy)]
struct GridArea {
    row_start: usize,
    row_end: usize, // exclusive
    col_start: usize,
    col_end: usize, // exclusive
}

/// Grid lines past this are clamped, like Blink's implicit-grid cap. The
/// occupancy map and the track tables allocate one entry per line, so an
/// author value like `grid-row: 2000000000` must not reach them as is.
const MAX_GRID_LINES: usize = 1000;

/// The rows that items over several rows may make, as in taffy. 2,000 items
/// of 1,000 rows each took 2 GB and half a minute. Past it an item is in one
/// row, so a list of more items than this still has a row for each.
const MAX_SPANNED_ROWS: usize = 10_000;

#[derive(Debug, Clone, Copy)]
struct AxisHint {
    explicit_start: Option<usize>, // 0-indexed cell
    span: usize,                   // always >= 1
}

pub(super) fn layout_grid_children<'a>(
    container: &'a StyledNode,
    children: &'a [StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
) -> (Vec<LayoutBox>, f32) {
    // Passes:
    //   0: give each in-flow item a GridArea — a `grid-area` name from the
    //      template, explicit `grid-column`/`grid-row`, or row-major
    //      auto-flow around the cells already claimed.
    //   1: measure natural outer widths, only for items starting in a column
    //      whose size depends on its content (`auto`, `min-content`,
    //      `max-content`, `minmax()` with one of those). Only measured: an
    //      item laid out here and again in pass 3, at a narrower column,
    //      doubles the work with every grid it is in. Spanning items
    //      contribute to their start column only (toy simplification).
    //   2: resolve the column tracks against the width left after the
    //      column gaps (`resolve_tracks`).
    //   3: lay every item out across its spanned columns — stretched to the
    //      span unless it has its own width (grid items stretch).
    //   4: rows — natural heights per row (a row-spanning item adds only
    //      what its rows lack, never to an `fr` row of a definite-height
    //      grid), `grid-template-rows`, row gaps; shift items down and grow
    //      them to cover their rows.
    //
    // Out-of-flow children skip the grid entirely — they sit at the container
    // origin and the absolute reposition pass at the tree root moves them to
    // their containing block.
    let column_gap = gap_value(container, "column-gap", content_width);
    let row_gap = gap_value(container, "row-gap", 0.0);
    let mut column_axis = effective_column_tracks(container, content_width, column_gap);
    let place_columns = place_of_the_columns(container);
    if place_columns.is_some() && column_axis.tracks.is_empty() {
        // One that isn't stretched over the box.
        column_axis.tracks.push(TrackSize::Auto);
    }
    let mut row_axis = expand_axis(
        container.value("grid-template-rows"),
        containing_block_height(),
        row_gap,
    );
    let column_tracks = &column_axis.tracks;
    let n_cols = column_tracks.len().max(1);
    let mut boxes: Vec<Option<LayoutBox>> = Vec::with_capacity(children.len());
    // For each in-flow item: its area + boxes index + source styled node.
    let mut cell_assignments: Vec<(GridArea, usize, &'a StyledNode)> = Vec::new();
    let mut placed = place_items(container, children, &column_axis, &row_axis).into_iter();
    for child in children {
        if is_display_none(child) || is_layout_whitespace_text(child) {
            continue;
        }
        if is_out_of_flow(child) {
            let abs_box = layout_out_of_flow(child, content_x, content_y, content_width);
            boxes.push(Some(abs_box));
        } else if let Some((area, child)) = placed.next() {
            cell_assignments.push((area, boxes.len(), child));
            boxes.push(None);
        }
    }

    // Pass 1. Indexing below is in bounds by construction: `box_idx` was
    // pushed with its assignment; every `col_start < n_cols ==
    // columns.len()` (place_grid_item clamps starts to `n_cols - span`,
    // template areas widen the tracks in effective_column_tracks);
    // `row_start < row_end <= n_rows` and resolve_tracks returns one size
    // per requested track.
    let mut natural_max_per_col = vec![0.0_f32; n_cols];
    if !column_tracks.is_empty() {
        let mut spanning = Vec::new();
        for &(area, box_idx, child) in &cell_assignments {
            let over = area.col_start..area.col_end.min(n_cols);
            if !column_tracks[over.clone()].iter().any(sizes_to_content) {
                continue;
            }
            let measured = measure_inline_block_node(child, content_x, content_y, content_width);
            let w = outer_rect(&measured).width;
            if over.len() > 1 {
                // Laid out below, in all the width it gets.
                spanning.push((over, w));
                continue;
            }
            // As narrow as its words let it where the column is.
            let known = || super::min_content::item_min_is_known(child);
            let w = if fits_min_content(&column_tracks[area.col_start]) && known() {
                w.min(super::min_content::outer_min(child))
            } else {
                w
            };
            if w > natural_max_per_col[area.col_start] {
                natural_max_per_col[area.col_start] = w;
            }
            boxes[box_idx] = Some(measured);
        }
        let calcs = &column_axis.calcs;
        let size = |column: usize, natural: f32| match column_tracks[column] {
            TrackSize::Length(..)
            | TrackSize::Calc(_)
            | TrackSize::MinMax(_, TrackBreadth::Length(..) | TrackBreadth::Calc(_)) => {
                definite_track_size(&column_tracks[column], calcs, Some(content_width))
            }
            TrackSize::FitContent(_) => {
                match plan(column_tracks[column], natural, Some(content_width), calcs) {
                    Plan::Fixed(width) => width,
                    _ => natural,
                }
            }
            // (No less than the minimum of a `minmax()`.)
            ref track => natural.max(definite_track_size(track, calcs, Some(content_width))),
        };
        let gives = |column: usize| match column_tracks[column] {
            TrackSize::Fraction(_) | TrackSize::MinMax(_, TrackBreadth::Fraction(_)) => None,
            ref track => Some(sizes_to_content(track)),
        };
        room_for_spanning(
            &mut natural_max_per_col,
            &mut spanning,
            column_gap,
            size,
            gives,
        );
    }

    // Pass 2. With no declaration a bare `display: grid` is one full-width
    // track.
    // `auto-fit` (step 5b): repeated columns no item reaches collapse —
    // size 0, and their gaps with them.
    let collapsed: Vec<bool> = (0..n_cols)
        .map(|c| {
            column_axis.collapsible.get(c).copied().unwrap_or(false)
                && !cell_assignments
                    .iter()
                    .any(|(area, _, _)| (area.col_start..area.col_end).contains(&c))
        })
        .collect();
    // A column with an `auto` minimum, like a plain `fr` one (`minmax(auto,
    // 1fr)`), is no narrower than what is in it alone needs.
    let widest = |column: usize, width: &dyn Fn(&StyledNode) -> f32| {
        cell_assignments
            .iter()
            .filter(|(area, _, _)| (area.col_start, area.col_end) == (column, column + 1))
            .map(|&(_, _, child)| width(child))
            .fold(0.0, f32::max)
    };
    let least = |column: usize| {
        widest(column, &|child| {
            super::min_content::automatic_outer_min(child, content_width)
        })
    };
    // As wide as its longest word, where that is known of all that starts in
    // it.
    let words = |column: usize| widest(column, &super::min_content::outer_min);
    let known = |column: usize| {
        cell_assignments
            .iter()
            .filter(|(area, _, _)| area.col_start == column)
            .all(|&(_, _, child)| super::min_content::item_min_is_known(child))
    };
    let column_template: Vec<TrackSize> = column_tracks
        .iter()
        .zip(&collapsed)
        .enumerate()
        .map(|(column, (track, &gone))| match *track {
            _ if gone => TrackSize::Length(0.0, Unit::Px),
            TrackSize::Fraction(weight) => TrackSize::MinMax(
                TrackBreadth::Length(least(column), Unit::Px),
                TrackBreadth::Fraction(weight),
            ),
            TrackSize::MinMax(TrackBreadth::Auto, max) => {
                // (No more than a px maximum, css-grid §6.6.)
                let least = match max {
                    TrackBreadth::Length(px, Unit::Px) => least(column).min(px),
                    _ => least(column),
                };
                TrackSize::MinMax(TrackBreadth::Length(least, Unit::Px), max)
            }
            TrackSize::MinMax(TrackBreadth::MinContent, max) if known(column) => {
                TrackSize::MinMax(TrackBreadth::Length(words(column), Unit::Px), max)
            }
            TrackSize::FitContent(_) => {
                let natural = natural_max_per_col[column];
                let width = match plan(*track, natural, Some(content_width), &column_axis.calcs) {
                    Plan::Fixed(width) => width.max(least(column)),
                    _ => natural,
                };
                // From here on an `auto` column with that much in it.
                natural_max_per_col[column] = width;
                TrackSize::Auto
            }
            track => track,
        })
        .collect();
    let columns = if column_tracks.is_empty() {
        vec![content_width]
    } else {
        let visible = collapsed.iter().filter(|gone| !**gone).count();
        let gaps = column_gap * visible.saturating_sub(1) as f32;
        if !in_intrinsic_probe() {
            // `auto` columns are as wide as their content where there is
            // room, and give way down to their longest words (css-grid
            // §12.4–12.6). One with content that nothing here knows the
            // least width of stays.
            let floors = |column: usize| known(column).then(|| least(column));
            auto_columns_give_way(
                &column_template,
                &column_axis.calcs,
                &mut natural_max_per_col,
                floors,
                content_width,
                gaps,
            );
        }
        // `%` tracks are cyclic against a probe's proxy width (5f).
        let base = (!in_intrinsic_probe()).then_some(content_width);
        resolve_tracks(
            &column_template,
            &column_axis.calcs,
            n_cols,
            &natural_max_per_col,
            Some((content_width - gaps).max(0.0)),
            base,
        )
    };
    let mut col_offsets = track_offsets(&columns, column_gap, &collapsed);
    if let Some(place) = place_columns {
        let free = content_width - span_size(&columns, column_gap, &collapsed, 0, columns.len());
        if free > 0.0 && !in_intrinsic_probe() {
            col_offsets.iter_mut().for_each(|x| *x += place * free);
        }
    }

    // Pass 3.
    for &(area, box_idx, child) in &cell_assignments {
        let span_width = span_size(
            &columns,
            column_gap,
            &collapsed,
            area.col_start,
            area.col_end,
        );
        let target_outer_x = content_x + col_offsets[area.col_start];
        let measured = boxes[box_idx]
            .take()
            .filter(|measured| outer_rect(measured).width <= span_width + 0.5);
        let place = place_in_its_area(child, container, Across::Columns);
        // (What is in one that is stretched goes by the width it gets.)
        let is_stretched = |measured: &LayoutBox| {
            place.is_none()
                && length_like(child, "width").is_none()
                && outer_rect(measured).width < span_width - 0.01
        };
        let item = match (measured, place) {
            (None, None) => layout_grid_item(child, target_outer_x, content_y, span_width),
            (Some(measured), _) if is_stretched(&measured) => {
                layout_grid_item(child, target_outer_x, content_y, span_width)
            }
            // (Where it wasn't measured its room is its columns.)
            (measured, _) => {
                let mut item = match measured {
                    Some(_) => layout_inline_block_node(child, content_x, content_y, content_width),
                    None => super::flex::layout_flex_item(child, content_x, content_y, span_width),
                };
                let free = (span_width - outer_rect(&item).width).max(0.0);
                // (Not from where it is: `position: relative` may have moved it.)
                let dx = target_outer_x + place.unwrap_or(0.0) * free - content_x;
                if dx != 0.0 {
                    shift_layout_subtree(&mut item, dx, 0.0);
                }
                item
            }
        };
        boxes[box_idx] = Some(item);
    }

    // Pass 4: natural row heights = max(item outer height) per row. An
    // item in one row sets that row's natural height; an item spanning
    // rows only adds what the spanned rows still lack (css-grid-1 §12.5
    // step 3–4, simplified): to the content-sized rows it crosses, split
    // evenly — or, when it crosses `fr` rows, to those alone, by weight
    // (in an auto-height grid that is the "find the size of an fr" of
    // §12.7.1). In a grid of definite height a plain `fr` row keeps its 0
    // floor and takes the free space, so such an item adds nothing there;
    // only a content-sized minimum (`minmax(min-content, 1fr)`) grows.
    // Before this, a spanning item put
    // its whole height into its first row, so a sidebar spanning a title
    // row and an `fr` content row stretched the title row (enwiki's
    // Appearance panel, docs/compat-survey10.md s10-7).
    let n_rows = cell_assignments
        .iter()
        .map(|&(area, _, _)| area.row_end)
        .max()
        .unwrap_or(0);
    row_axis.add_implicit(container, "grid-auto-rows", n_rows);
    let item_height = |box_idx: usize| {
        boxes[box_idx]
            .as_ref()
            .map_or(0.0, |b: &LayoutBox| outer_rect(b).height)
    };
    let mut natural_row_heights = vec![0.0_f32; n_rows];
    for &(area, box_idx, _) in &cell_assignments {
        if area.row_end - area.row_start <= 1 {
            let h = item_height(box_idx);
            if h > natural_row_heights[area.row_start] {
                natural_row_heights[area.row_start] = h;
            }
        }
    }

    // The container's own definite height (installed for its child layout,
    // step 1p) — `None` when auto.
    let container_explicit_height = containing_block_height();
    let row_gaps = row_gap * n_rows.saturating_sub(1) as f32;
    let row_available = container_explicit_height.map(|h| (h - row_gaps).max(0.0));
    let resolve_rows = |natural: &[f32]| {
        resolve_tracks(
            &row_axis.tracks,
            &row_axis.calcs,
            n_rows,
            natural,
            row_available,
            container_explicit_height,
        )
    };
    // What spanning items lack is measured against the rows' base sizes —
    // resolved without free space (as for an auto-height grid) — so space
    // that a `minmax()` row only took from a definite height never turns
    // into a content contribution of its own.
    // In a definite-height grid that is what the final resolution keeps
    // before it hands out free space: a fixed size, or a `minmax()` /
    // `fr` row's floor — a natural height above a fixed floor is thrown
    // away there, so it must not count as space the item already has.
    let base_rows = |natural: &[f32]| {
        if row_available.is_none() {
            return resolve_tracks(
                &row_axis.tracks,
                &row_axis.calcs,
                n_rows,
                natural,
                None,
                container_explicit_height,
            );
        }
        (0..n_rows)
            .map(|i| {
                let track = row_axis.tracks.get(i).copied().unwrap_or(TrackSize::Auto);
                let natural = natural.get(i).copied().unwrap_or(0.0);
                match plan(track, natural, container_explicit_height, &row_axis.calcs) {
                    Plan::Fixed(size) => size,
                    Plan::Capped { floor, .. } | Plan::Flex { floor, .. } => floor,
                }
            })
            .collect::<Vec<f32>>()
    };
    let mut base_heights = base_rows(&natural_row_heights);
    // Spanning items, fewest rows first, one span count at a time (§12.5
    // step 3): within a group each row takes the largest increase any item
    // planned for it, so the order of the items doesn't matter, and the
    // rows are resolved once a round, not once an item. A row that a cap
    // (`fit-content(20px)`, `minmax(auto, 20px)`) keeps below its planned
    // size is marked full, and the next round hands what it rejected to
    // the item's other rows.
    let mut spanning: Vec<(GridArea, usize)> = cell_assignments
        .iter()
        .filter(|&&(area, _, _)| area.row_end - area.row_start > 1)
        .map(|&(area, box_idx, _)| (area, box_idx))
        .collect();
    spanning.sort_by_key(|&(area, _)| area.row_end - area.row_start);
    let no_collapse = vec![false; n_rows];
    let track = |i: usize| row_axis.tracks.get(i).copied().unwrap_or(TrackSize::Auto);
    let mut full = vec![false; n_rows];
    let mut start = 0;
    while start < spanning.len() {
        let span = spanning[start].0.row_end - spanning[start].0.row_start;
        let end = start
            + spanning[start..]
                .iter()
                .take_while(|(area, _)| area.row_end - area.row_start == span)
                .count();
        let group = &spanning[start..end];
        start = end;
        // Each round either satisfies every item or fills a row, so a few
        // rounds do; the cap only bounds a pathological template.
        for _round in 0..span.min(8) + 1 {
            let mut planned = base_heights.clone();
            let mut grew = false;
            for &(area, box_idx) in group {
                let have = span_size(
                    &base_heights,
                    row_gap,
                    &no_collapse,
                    area.row_start,
                    area.row_end,
                );
                let lack = item_height(box_idx) - have;
                if lack <= 0.01 {
                    continue;
                }
                let rows = area.row_start..area.row_end;
                let flex: Vec<(usize, f32)> = rows
                    .clone()
                    .filter_map(|i| flex_weight(&track(i)).map(|w| (i, w)))
                    .collect();
                if !flex.is_empty() {
                    // Only the `fr` rows grow (§12.5 step 4). In a
                    // definite-height grid only a row whose minimum is
                    // content-sized (`minmax(min-content, 1fr)`) keeps what
                    // it gets — a plain `fr` or a fixed minimum has a fixed
                    // floor and takes free space — so the lack goes to those
                    // rows alone, or nowhere.
                    let flex: Vec<(usize, f32)> = if row_available.is_some() {
                        flex.into_iter()
                            .filter(|&(i, _)| content_sized_minimum(&track(i)))
                            .collect()
                    } else {
                        flex
                    };
                    if flex.is_empty() {
                        continue;
                    }
                    // By weight; equally when the weights add up to 0
                    // (`0fr 0fr`, css-grid-1 §11.5).
                    let weights: f32 = flex.iter().map(|&(_, w)| w).sum();
                    for &(i, w) in &flex {
                        let part = if weights > 0.0 {
                            w / weights
                        } else {
                            1.0 / flex.len() as f32
                        };
                        planned[i] = planned[i].max(base_heights[i] + lack * part);
                    }
                } else {
                    let grow: Vec<usize> = rows
                        .filter(|&i| {
                            !full[i]
                                && row_follows_content(
                                    &track(i),
                                    container_explicit_height,
                                    &row_axis.calcs,
                                )
                        })
                        .collect();
                    if grow.is_empty() {
                        continue;
                    }
                    let share = lack / grow.len() as f32;
                    for &i in &grow {
                        planned[i] = planned[i].max(base_heights[i] + share);
                    }
                }
                grew = true;
            }
            if !grew {
                break;
            }
            // Only the planned increases become contributions — every one,
            // however small (a 9px item over 1,000 rows plans 0.009 each);
            // the tolerance is on what an item still lacks, above.
            for i in 0..n_rows {
                if planned[i] > base_heights[i] {
                    natural_row_heights[i] = natural_row_heights[i].max(planned[i]);
                }
            }
            let resolved = base_rows(&natural_row_heights);
            let mut filled = false;
            for i in 0..n_rows {
                if planned[i] > base_heights[i]
                    && resolved[i] < planned[i] - planned[i].abs() * 1e-5
                    && !full[i]
                {
                    full[i] = true;
                    filled = true;
                }
            }
            base_heights = resolved;
            if !filled {
                break;
            }
        }
    }
    let row_heights = resolve_rows(&natural_row_heights);
    let row_offsets = track_offsets(&row_heights, row_gap, &no_collapse);
    for &(area, box_idx, child) in &cell_assignments {
        let Some(item) = boxes[box_idx].as_mut() else {
            continue;
        };
        let dy = row_offsets[area.row_start];
        if dy != 0.0 {
            shift_layout_subtree(item, 0.0, dy);
        }
        // Fill content to span the row range when no explicit height. This
        // covers single-row and multi-row spans uniformly: an item without
        // its own height takes the row's resolved height (or the sum across
        // a multi-row span). Items with explicit height keep their declared
        // size — this matches the column-track post-hoc fill on the main
        // axis. One that `align-self` puts somewhere in them isn't stretched.
        let span_height = span_size(
            &row_heights,
            row_gap,
            &no_collapse,
            area.row_start,
            area.row_end,
        );
        if let Some(place) = place_in_its_area(child, container, Across::Rows) {
            let free = span_height - outer_rect(item).height;
            if place > 0.0 && free > 0.0 {
                shift_layout_subtree(item, 0.0, place * free);
            }
        } else if length_like(child, "height").is_none() {
            let edges = outer_rect(item).height - item.dimensions.content.height;
            let target = (span_height - edges).max(0.0);
            if item.dimensions.content.height < target {
                item.dimensions.content.height = target;
                let span_width = span_size(
                    &columns,
                    column_gap,
                    &collapsed,
                    area.col_start,
                    area.col_end,
                );
                super::inline::lay_out_stretched(item, child, span_width);
            }
        }
    }

    let auto_content_height: f32 = row_heights.iter().sum::<f32>() + row_gaps;
    (boxes.into_iter().flatten().collect(), auto_content_height)
}

/// How much of the room beside all the columns of `grid` goes before them
/// (css-grid §10.5). `None` where `auto` ones are stretched over it (§12.8), and
/// for what isn't read: `space-between` and the like.
fn place_of_the_columns(grid: &StyledNode) -> Option<f32> {
    let place = grid
        .value("justify-content")
        .or_else(|| grid.value("place-content"))?;
    match place {
        Value::Keyword(keyword) => match keyword.as_str() {
            "start" | "flex-start" | "left" => Some(0.0),
            "center" => Some(0.5),
            "end" | "flex-end" | "right" => Some(1.0),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Across {
    Columns,
    Rows,
}

/// How much of the room beside `item` in its columns or rows of `grid` goes
/// before it (css-grid §10.3, §10.4). `None`: it is stretched over them.
/// (`place-self` and `place-items` count where the longhand isn't said.)
fn place_in_its_area(item: &StyledNode, grid: &StyledNode, axis: Across) -> Option<f32> {
    let (own, all, sides) = match axis {
        Across::Columns => (
            "justify-self",
            "justify-items",
            ["margin-left", "margin-right"],
        ),
        Across::Rows => ("align-self", "align-items", ["margin-top", "margin-bottom"]),
    };
    // `auto` margins take the room first (§10.2).
    match sides.map(|side| matches!(item.value(side), Some(Value::Keyword(k)) if k == "auto")) {
        [true, true] => return Some(0.5),
        [true, false] => return Some(1.0),
        [false, true] => return Some(0.0),
        [false, false] => {}
    }
    let says = |node: &StyledNode, name: &str| match node.value(name) {
        Some(Value::Keyword(keyword)) if keyword != "auto" => Some(keyword.clone()),
        _ => None,
    };
    let keyword = says(item, own)
        .or_else(|| says(item, "place-self"))
        .or_else(|| says(grid, all))
        .or_else(|| says(grid, "place-items"))?;
    match keyword.as_str() {
        "start" | "self-start" | "flex-start" | "left" | "baseline" => Some(0.0),
        "center" => Some(0.5),
        "end" | "self-end" | "flex-end" | "right" => Some(1.0),
        _ => None,
    }
}

/// Makes the `auto` columns (and `minmax()` ones that go up to their content,
/// from their least width) narrower than their content, `natural` wide,
/// where all the columns don't fit into `content_width` with their `gaps`:
/// each starts at its `floor` (`None`: it stays) and they share the room that
/// leaves evenly, up to their content.
fn auto_columns_give_way(
    template: &[TrackSize],
    calcs: &[Calc],
    natural: &mut [f32],
    floor: impl Fn(usize) -> Option<f32>,
    content_width: f32,
    gaps: f32,
) {
    let widths = template.iter().zip(&*natural).map(|(&track, &natural)| {
        match plan(track, natural, Some(content_width), calcs) {
            Plan::Fixed(size) => size,
            Plan::Capped { floor, .. } | Plan::Flex { floor, .. } => floor,
        }
    });
    let mut room = content_width - gaps - widths.sum::<f32>();
    if room >= -0.01 {
        return;
    }
    let mut growing: Vec<(usize, f32)> = Vec::new();
    for (column, track) in template.iter().enumerate() {
        let floor = match *track {
            TrackSize::Auto => floor(column),
            TrackSize::MinMax(min, TrackBreadth::Auto | TrackBreadth::MaxContent) => {
                breadth_px(min, natural[column], Some(content_width), calcs)
            }
            _ => None,
        };
        if let Some(floor) = floor
            && floor < natural[column]
        {
            room += natural[column] - floor;
            growing.push((column, natural[column]));
            natural[column] = floor;
        }
    }
    // Every round uses up the room or fills a column.
    while room > 0.0 && !growing.is_empty() {
        let share = room / growing.len() as f32;
        let full = |&(column, limit): &(usize, f32)| limit - natural[column] <= share;
        let (filled, rest): (Vec<_>, Vec<_>) = growing.iter().copied().partition(full);
        if filled.is_empty() {
            for (column, _) in rest {
                natural[column] += share;
            }
            return;
        }
        for (column, limit) in filled {
            room -= limit - natural[column];
            natural[column] = limit;
        }
        growing = rest;
    }
}

/// `column-gap` / `row-gap`, falling back to the `gap` value (one length);
/// a percentage resolves against `base`.
fn gap_value(container: &StyledNode, name: &str, base: f32) -> f32 {
    length_value(container, name, base)
        .or_else(|| length_value(container, "gap", base))
        .unwrap_or(0.0)
        .max(0.0)
}

/// Start offset of each track, gaps included — a collapsed track (empty
/// `auto-fit` repetition) has no gap after it.
fn track_offsets(sizes: &[f32], gap: f32, collapsed: &[bool]) -> Vec<f32> {
    let mut offsets = Vec::with_capacity(sizes.len());
    let mut acc = 0.0;
    for (i, size) in sizes.iter().enumerate() {
        offsets.push(acc);
        let gone = collapsed.get(i).copied().unwrap_or(false);
        acc += size + if gone { 0.0 } else { gap };
    }
    offsets
}

/// Size of tracks `start..end` plus the gaps between the visible ones.
fn span_size(sizes: &[f32], gap: f32, collapsed: &[bool], start: usize, end: usize) -> f32 {
    let end = end.min(sizes.len());
    let tracks = sizes.get(start..end).unwrap_or(&[]);
    let visible = (start..end)
        .filter(|&i| !collapsed.get(i).copied().unwrap_or(false))
        .count();
    tracks.iter().sum::<f32>() + gap * visible.saturating_sub(1) as f32
}

/// One axis's explicit tracks after `repeat(auto-fill | auto-fit, …)` is
/// counted (step 5b), with the line names and calc breadths that go with
/// them, and which tracks an `auto-fit` may collapse.
#[derive(Debug, Default)]
struct Axis {
    tracks: Vec<TrackSize>,
    names: Vec<Vec<String>>,
    collapsible: Vec<bool>,
    calcs: Vec<Calc>,
}

impl Axis {
    /// Up to `count` tracks, with the ones that `grid-auto-columns` or
    /// `grid-auto-rows` (`name`) says of, over and over.
    fn add_implicit(&mut self, container: &StyledNode, name: &str, count: usize) {
        let missing = count.saturating_sub(self.tracks.len());
        let list = match container.value(name) {
            Some(Value::TrackList(list)) if !list.tracks.is_empty() => list,
            _ => {
                self.tracks.extend(vec![TrackSize::Auto; missing]);
                return;
            }
        };
        // Its `calc()`s are after the ones that are here.
        let before = u16::try_from(self.calcs.len()).unwrap_or(u16::MAX);
        let breadth = |breadth| match breadth {
            TrackBreadth::Calc(i) => TrackBreadth::Calc(i.saturating_add(before)),
            other => other,
        };
        let own = list.tracks.iter().map(|track| match *track {
            TrackSize::Calc(i) => TrackSize::Calc(i.saturating_add(before)),
            TrackSize::MinMax(min, max) => TrackSize::MinMax(breadth(min), breadth(max)),
            TrackSize::FitContent(limit) => TrackSize::FitContent(breadth(limit)),
            other => other,
        });
        self.tracks.extend(own.cycle().take(missing));
        self.calcs.extend(list.calcs.iter().cloned());
    }

    /// `grid-area: <name>` in this axis: from the line named `<name>-start`
    /// (or `<name>`) to the one named `<name>-end` (or `<name>`) after it.
    fn named_span(&self, name: &str) -> Option<AxisHint> {
        let line = |suffix: &str| {
            let wanted = format!("{name}{suffix}");
            self.names
                .iter()
                .position(|names| names.iter().any(|n| *n == wanted || n == name))
        };
        let start = line("-start")?;
        let end = self
            .names
            .iter()
            .enumerate()
            .skip(start + 1)
            .find(|(_, names)| {
                names
                    .iter()
                    .any(|n| *n == format!("{name}-end") || n == name)
            })
            .map(|(i, _)| i)?;
        Some(AxisHint {
            explicit_start: Some(start.min(MAX_GRID_LINES - 1)),
            span: (end - start).clamp(1, MAX_GRID_LINES - start.min(MAX_GRID_LINES - 1)),
        })
    }
}

/// Expand a track list: an auto repeat repeats as many times as fit in
/// `available` (css-grid-1 §7.2.3.2 — gaps included, each track at its
/// definite max, else its definite min), at least once; once when the
/// size is indefinite or this is an intrinsic-size probe. At most
/// `MAX_GRID_LINES` tracks.
fn expand_axis(value: Option<&Value>, available: Option<f32>, gap: f32) -> Axis {
    let Some(Value::TrackList(list)) = value else {
        return Axis::default();
    };
    let Some(auto) = &list.auto_repeat else {
        return Axis {
            collapsible: vec![false; list.tracks.len()],
            tracks: list.tracks.clone(),
            names: list.names.clone(),
            calcs: list.calcs.clone(),
        };
    };
    let base = available;
    let size = |track: &TrackSize| definite_track_size(track, &list.calcs, base);
    let repeat = auto.tracks.len().max(1);
    let count = match available {
        Some(available) if !in_intrinsic_probe() => {
            let others = list.tracks.len() as f32;
            let fixed: f32 = list.tracks.iter().map(size).sum();
            let one: f32 = auto.tracks.iter().map(size).sum::<f32>() + gap * repeat as f32;
            let room = available - fixed - gap * (others - 1.0);
            if one > 0.0 && room.is_finite() {
                ((room / one).floor() as usize).max(1)
            } else {
                1
            }
        }
        _ => 1,
    };
    let room_for = MAX_GRID_LINES.saturating_sub(list.tracks.len()) / repeat;
    let count = count.min(room_for.max(1));
    let at = auto.at.min(list.tracks.len());
    let inserted = count * auto.tracks.len();
    let mut tracks = Vec::with_capacity(list.tracks.len() + inserted);
    tracks.extend_from_slice(&list.tracks[..at]);
    for _ in 0..count {
        tracks.extend_from_slice(&auto.tracks);
    }
    tracks.extend_from_slice(&list.tracks[at..]);
    let mut collapsible = vec![false; tracks.len()];
    if auto.fit {
        for flag in collapsible.iter_mut().skip(at).take(inserted) {
            *flag = true;
        }
    }
    // Names after the repeat move past the inserted tracks; the lines
    // inside it are unnamed.
    let names = if list.names.is_empty() {
        Vec::new()
    } else {
        let mut names = list.names[..=at.min(list.names.len() - 1)].to_vec();
        names.extend(std::iter::repeat_n(Vec::new(), inserted));
        names.extend_from_slice(list.names.get(at + 1..).unwrap_or(&[]));
        names
    };
    Axis {
        tracks,
        names,
        collapsible,
        calcs: list.calcs.clone(),
    }
}

/// A track's definite size for counting an auto repeat: its max sizing
/// function if that is definite, else its min (floored at the min).
fn definite_track_size(track: &TrackSize, calcs: &[Calc], base: Option<f32>) -> f32 {
    let definite = |breadth: TrackBreadth| match breadth {
        TrackBreadth::Length(..) | TrackBreadth::Calc(_) => breadth_px(breadth, 0.0, base, calcs),
        _ => None,
    };
    let (min, max) = match *track {
        TrackSize::Length(v, unit) => {
            (TrackBreadth::Length(v, unit), TrackBreadth::Length(v, unit))
        }
        TrackSize::Calc(i) => (TrackBreadth::Calc(i), TrackBreadth::Calc(i)),
        TrackSize::MinMax(min, max) => (min, max),
        _ => (TrackBreadth::Auto, TrackBreadth::Auto),
    };
    let min = definite(min);
    definite(max)
        .map(|max| max.max(min.unwrap_or(0.0)))
        .or(min)
        .unwrap_or(0.0)
        .max(0.0)
}

/// The in-flow items of the grid `container` with the area each goes in.
fn place_items<'a>(
    container: &StyledNode,
    children: &'a [StyledNode],
    column_axis: &Axis,
    row_axis: &Axis,
) -> Vec<(GridArea, &'a StyledNode)> {
    let n_cols = column_axis.tracks.len().max(1);
    let areas = match container.value("grid-template-areas") {
        Some(Value::TemplateAreas(rows)) => Some(rows.as_slice()),
        _ => None,
    };
    let column_lines = LineContext {
        axis: column_axis,
        areas,
        rows: false,
    };
    let row_lines = LineContext {
        axis: row_axis,
        areas,
        rows: true,
    };

    let mut asking = Vec::new();

    for child in children {
        if is_display_none(child) || is_out_of_flow(child) {
            continue;
        }
        // Inter-element whitespace text (preserved by the parser to keep
        // inline runs spaced) must not consume a grid cell. Without this
        // filter, a grid container with HTML like `<div></div>\n<div></div>`
        // sees one extra whitespace item per gap and the named placement
        // / auto-flow / track sizing all drift accordingly.
        if is_layout_whitespace_text(child) {
            continue;
        }
        let mut col_hint = axis_hint_from(child.value("grid-column"), &column_lines);
        let mut row_hint = axis_hint_from(child.value("grid-row"), &row_lines);
        // `grid-area: <name>` against line names (step 5b, mdn's layout):
        // the `<name>-start` / `<name>-end` lines of each axis that has them.
        if let Some(Value::Keyword(name)) = child.value("grid-area")
            && name != "auto"
        {
            if let Some(hint) = column_axis.named_span(name) {
                col_hint = hint;
            }
            if let Some(hint) = row_axis.named_span(name) {
                row_hint = hint;
            }
        }
        // grid-area: <name> wins over both auto-flow and grid-column/-row when
        // the container declares a matching template-area rectangle.
        if let Some(rect) = grid_area_from_template(container, child) {
            let hint = |start: usize, end: usize| AxisHint {
                explicit_start: Some(start),
                span: end - start,
            };
            row_hint = hint(rect.row_start, rect.row_end);
            col_hint = hint(rect.col_start, rect.col_end);
        }
        asking.push((row_hint, col_hint, child));
    }

    // Those that say both their row and their column have it, then those
    // that say their row, and the others go around them (css-grid §8.5).
    let mut occupancy = Occupancy::new(n_cols);
    let mut cursor = (0usize, 0usize);
    let mut areas: Vec<Option<GridArea>> = vec![None; asking.len()];
    let turn = |(rows, columns, _): &(AxisHint, AxisHint, &StyledNode)| match (
        rows.explicit_start,
        columns.explicit_start,
    ) {
        (Some(_), Some(_)) => 0,
        (Some(_), None) => 1,
        (None, _) => 2,
    };
    for now in 0..3 {
        for (area, item) in areas.iter_mut().zip(&asking) {
            if turn(item) == now {
                *area = Some(place_grid_item(
                    &mut occupancy,
                    &mut cursor,
                    n_cols,
                    item.1,
                    item.0,
                ));
            }
        }
    }
    let items = areas.into_iter().zip(asking);
    items
        .filter_map(|(area, (_, _, child))| Some((area?, child)))
        .collect()
}

/// The in-flow items with the columns each is in, where the width isn't
/// known.
pub(super) fn items_in_columns(
    container: &StyledNode,
) -> Vec<(std::ops::Range<usize>, &StyledNode)> {
    let columns = effective_column_tracks(container, 0.0, 0.0);
    let rows = expand_axis(container.value("grid-template-rows"), None, 0.0);
    place_items(container, &container.children, &columns, &rows)
        .into_iter()
        .map(|(area, item)| (area.col_start..area.col_end, item))
        .collect()
}

/// The items of a grid that taffy lays out which make their column as wide as
/// they need at least: those in one with an `auto` minimum, not one of px or
/// `minmax(0, 1fr)` (css-grid §6.6).
pub(super) fn items_in_auto_columns(
    container: &StyledNode,
) -> std::collections::HashSet<*const StyledNode> {
    let columns = Columns::of(container);
    let is_auto = |index: usize| {
        matches!(
            columns.0.get(index),
            None | Some(
                TrackSize::Auto
                    | TrackSize::Fraction(_)
                    | TrackSize::FitContent(_)
                    | TrackSize::MinMax(
                        TrackBreadth::Auto,
                        TrackBreadth::Auto | TrackBreadth::Fraction(_)
                    )
            )
        )
    };
    let flexes = |index: usize| {
        let track = columns.0.get(index);
        track.is_some_and(|track| flex_weight(track).is_some())
    };
    items_in_taffy_columns(container)
        .unwrap_or_else(|| items_in_columns(container))
        .into_iter()
        .filter(|(range, _)| {
            range.clone().any(is_auto) && (range.len() == 1 || !range.clone().any(flexes))
        })
        .map(|(_, item)| std::ptr::from_ref(item))
        .collect()
}

/// Whether a row of the grid has a least height that isn't of what is in it.
pub(super) fn has_rows_of_their_own(container: &StyledNode) -> bool {
    use TrackBreadth as B;
    let rows = expand_axis(container.value("grid-template-rows"), None, 0.0);
    let more = match container.value("grid-auto-rows") {
        Some(Value::TrackList(list)) => list.tracks.as_slice(),
        _ => &[],
    };
    rows.tracks.iter().chain(more).any(|row| {
        matches!(
            row,
            TrackSize::Length(..)
                | TrackSize::Calc(_)
                | TrackSize::MinMax(B::Length(..) | B::Calc(_), _)
        )
    })
}

pub(super) fn has_one_column(container: &StyledNode) -> bool {
    Columns::of(container).0.len() < 2
}

/// Whether a column of the grid is a share of how wide the grid is.
pub(super) fn has_percent_columns(container: &StyledNode) -> bool {
    let axis = effective_column_tracks(container, 0.0, 0.0);
    let is_share = |breadth: TrackBreadth| match breadth {
        TrackBreadth::Length(_, Unit::Percent) => true,
        TrackBreadth::Calc(i) => {
            let calc = axis.calcs.get(usize::from(i));
            calc.is_some_and(|calc| calc.has_percent())
        }
        _ => false,
    };
    axis.tracks.iter().any(|track| match *track {
        TrackSize::Length(share, unit) => is_share(TrackBreadth::Length(share, unit)),
        TrackSize::Calc(i) => is_share(TrackBreadth::Calc(i)),
        TrackSize::MinMax(min, max) => is_share(min) || is_share(max),
        _ => false,
    })
}

/// The in-flow items of a grid that taffy lays out, each with its columns,
/// where the legacy layout has them in others: `grid-auto-flow: column` starts
/// a new one after its last row, `grid-column: 2` makes a second in a grid
/// that says of one at most. `None` where they are the same.
pub(super) fn items_in_taffy_columns(
    container: &StyledNode,
) -> Option<Vec<(std::ops::Range<usize>, &StyledNode)>> {
    let mut columns = effective_column_tracks(container, 0.0, 0.0);
    let rows = expand_axis(container.value("grid-template-rows"), None, 0.0);
    let items = || {
        container.children.iter().filter(|child| {
            !is_display_none(child) && !is_out_of_flow(child) && !is_layout_whitespace_text(child)
        })
    };
    let by_flow = items().all(is_placed_by_flow);
    if says_column_flow(container) && (by_flow || columns.tracks.is_empty()) {
        // (One that says where it goes counts as a column of its own.)
        let per_column = if by_flow { rows.tracks.len().max(1) } else { 1 };
        let items = items().enumerate();
        let items = items.map(|(at, item)| (at / per_column..at / per_column + 1, item));
        return Some(items.collect());
    }
    if columns.tracks.len() > 1 {
        return None;
    }
    let count = items()
        .map(last_column)
        .max()
        .unwrap_or(1)
        .min(MAX_GRID_LINES);
    if count < 2 {
        return None;
    }
    columns.tracks.resize(count, TrackSize::Auto);
    columns.collapsible.resize(count, false);
    let placed = place_items(container, &container.children, &columns, &rows);
    let placed = placed.into_iter();
    Some(
        placed
            .map(|(area, item)| (area.col_start..area.col_end, item))
            .collect(),
    )
}

/// A grid with no column tracks (no template, no areas): one implicit
/// column, its items stacked.
pub(super) fn is_one_column_grid(container: &StyledNode) -> bool {
    is_grid_container(container) && effective_column_tracks(container, 0.0, 0.0).tracks.len() <= 1
}

/// Makes room in the columns, `natural` wide by the items in one of them, for
/// those over several (css-grid §12.5): what one lacks beside the gaps in it is
/// shared by its columns that are as wide as their content. `size` is the width
/// of a column with that content, and `grows` whether it is one of those
/// (`None` for an `fr` one: it takes what is left, so nothing lacks).
fn room_for_spanning(
    natural: &mut [f32],
    spanning: &mut [(std::ops::Range<usize>, f32)],
    gap: f32,
    size: impl Fn(usize, f32) -> f32,
    grows: impl Fn(usize) -> Option<bool>,
) {
    spanning.sort_by_key(|(over, _)| over.len());
    for (over, width) in spanning.iter() {
        let Some(growing) = over.clone().map(&grows).collect::<Option<Vec<_>>>() else {
            continue;
        };
        let mut growing: Vec<usize> = over
            .clone()
            .zip(growing)
            .filter_map(|(column, grows)| grows.then_some(column))
            .collect();
        let inside: f32 = over
            .clone()
            .map(|column| size(column, natural[column]))
            .sum();
        let mut lack = width - inside - gap * over.len().saturating_sub(1) as f32;
        // What a column at its limit (`fit-content()`) can't take goes to the
        // others (css-grid §12.5).
        for _ in over.clone() {
            if lack <= 0.0 || growing.is_empty() {
                break;
            }
            let share = lack / growing.len() as f32;
            growing.retain(|&column| {
                let from = size(column, natural[column]);
                let to = size(column, from + share);
                natural[column] = to;
                lack -= to - from;
                to - from >= share - 0.01
            });
        }
    }
}

/// The columns of a grid, as its max-content width needs them.
pub(super) struct Columns(Vec<TrackSize>);

impl Columns {
    pub(super) fn of(container: &StyledNode) -> Self {
        let axis = effective_column_tracks(container, 0.0, 0.0);
        // A `calc()` or `clamp()` of no percentage says a length too.
        let px = |breadth: TrackBreadth| match breadth {
            TrackBreadth::Calc(_) => breadth_px(breadth, 0.0, None, &axis.calcs)
                .map_or(breadth, |px| TrackBreadth::Length(px.max(0.0), Unit::Px)),
            _ => breadth,
        };
        let tracks = axis.tracks.iter().map(|track| match *track {
            TrackSize::Calc(index) => match px(TrackBreadth::Calc(index)) {
                TrackBreadth::Length(px, unit) => TrackSize::Length(px, unit),
                _ => *track,
            },
            TrackSize::MinMax(min, max) => TrackSize::MinMax(px(min), px(max)),
            TrackSize::FitContent(limit) => TrackSize::FitContent(px(limit)),
            _ => *track,
        });
        Self(tracks.collect())
    }

    /// With those that its items make behind them, up to `count`.
    pub(super) fn at_least(mut self, count: usize) -> Self {
        if self.0.len() < count {
            self.0.resize(count, TrackSize::Auto);
        }
        self
    }

    /// `width` within the limit of a `fit-content()` column at `range`, but no
    /// less than `least`.
    pub(super) fn fitting(
        &self,
        range: &std::ops::Range<usize>,
        width: f32,
        least: impl Fn() -> f32,
    ) -> f32 {
        match self.0.get(range.start) {
            Some(TrackSize::FitContent(TrackBreadth::Length(px, Unit::Px)))
                if range.len() == 1 && width > *px =>
            {
                least().clamp(*px, width.max(*px))
            }
            _ => width,
        }
    }

    /// Whether the column at `range` is only as wide as the longest word of
    /// what is in it.
    pub(super) fn fits_words(&self, range: &std::ops::Range<usize>) -> bool {
        range.len() == 1 && self.0.get(range.start).is_some_and(fits_min_content)
    }

    /// Whether the grid says of no column: one with its items stacked.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The least width of the columns together: each as wide as its items
    /// need, or as its px say. `needs` is an item's min-content width around
    /// its margins, `wants` its max-content one, `automatic` what it keeps of
    /// that by itself (§6.6). A percentage is of the width this helps to
    /// find: it counts as `auto` (§7.2.1).
    pub(super) fn min_width_for(
        &self,
        items: &[(std::ops::Range<usize>, &StyledNode)],
        gap: f32,
        needs: impl Fn(&StyledNode) -> f32,
        wants: impl Fn(&StyledNode) -> f32,
        automatic: impl Fn(&StyledNode) -> f32,
    ) -> f32 {
        let of = |index: usize, width: &dyn Fn(&StyledNode) -> f32| {
            let own = items
                .iter()
                .filter(|(columns, _)| *columns == (index..index + 1));
            own.map(|(_, item)| width(item)).fold(0.0, f32::max)
        };
        let least = |index: usize, min: TrackBreadth| match min {
            TrackBreadth::Length(px, Unit::Px) => px,
            TrackBreadth::MinContent => of(index, &needs),
            TrackBreadth::MaxContent => of(index, &wants),
            _ => of(index, &automatic),
        };
        let columns: Vec<f32> = (0..self.0.len().max(1))
            .map(|index| match self.0.get(index) {
                Some(TrackSize::Length(px, Unit::Px)) => *px,
                Some(TrackSize::MaxContent) => of(index, &wants),
                Some(TrackSize::MinMax(TrackBreadth::Auto, TrackBreadth::Length(px, Unit::Px))) => {
                    least(index, TrackBreadth::Auto).min(*px)
                }
                Some(TrackSize::MinMax(min, _)) => least(index, *min),
                Some(TrackSize::Fraction(_)) => of(index, &automatic),
                // (No wider than its limit, but for what an item keeps.)
                Some(TrackSize::FitContent(TrackBreadth::Length(px, Unit::Px))) => {
                    of(index, &|item| needs(item).min(px.max(automatic(item))))
                }
                _ => of(index, &needs),
            })
            .collect();
        // An item over several needs what the columns ask of one in them: all
        // of it for a `max-content` one, its longest word for a `min-content`
        // one, and no more than px limits leave it (css-grid §6.6).
        let minimum = |index: usize| match self.0.get(index) {
            Some(TrackSize::MinMax(min, _)) => *min,
            Some(TrackSize::MaxContent) => TrackBreadth::MaxContent,
            Some(TrackSize::MinContent) => TrackBreadth::MinContent,
            _ => TrackBreadth::Auto,
        };
        let limit = |index: usize| match self.0.get(index) {
            Some(
                TrackSize::Length(px, Unit::Px)
                | TrackSize::MinMax(_, TrackBreadth::Length(px, Unit::Px)),
            ) => Some(*px),
            _ => None,
        };
        // An item over an `fr` column gives its room to those alone.
        let is_fr = |index: usize| {
            matches!(
                self.0.get(index),
                Some(TrackSize::Fraction(_) | TrackSize::MinMax(_, TrackBreadth::Fraction(_)))
            )
        };
        let room_of = |range: &std::ops::Range<usize>, gaps: f32, item: &StyledNode| {
            let over_fr = range.clone().any(is_fr);
            let asks = |what: TrackBreadth| {
                let mut own = range.clone().filter(|&index| !over_fr || is_fr(index));
                own.any(|index| minimum(index) == what)
            };
            if asks(TrackBreadth::MaxContent) {
                return wants(item);
            }
            if asks(TrackBreadth::MinContent) {
                return needs(item);
            }
            let limits: Option<f32> = range.clone().map(limit).sum();
            limits.map_or(automatic(item), |limits| automatic(item).min(limits + gaps))
        };
        // Items over several of them need their room too, the gaps in it
        // included, one beside the other. (They stick out of px columns.)
        let mut columns = columns;
        let spanning: Vec<_> = items
            .iter()
            .map(|(range, item)| (range.start..range.end.min(columns.len()), item))
            .filter(|(range, _)| range.len() > 1)
            .map(|(range, item)| {
                let gaps = gap * (range.len() - 1) as f32;
                let width = room_of(&range, gaps, item);
                (range, width)
            })
            .collect();
        let is_px = |index: usize| {
            matches!(
                self.0.get(index),
                Some(
                    TrackSize::Length(_, Unit::Px)
                        | TrackSize::MinMax(TrackBreadth::Length(_, Unit::Px), _)
                )
            )
        };
        let (mut over_fr, mut others): (Vec<_>, Vec<_>) = spanning
            .into_iter()
            .partition(|(range, _)| range.clone().any(is_fr));
        let own = |_, width| width;
        room_for_spanning(&mut columns, &mut others, gap, own, |index| {
            Some(!is_px(index))
        });
        room_for_spanning(&mut columns, &mut over_fr, gap, own, |index| {
            Some(is_fr(index) && !is_px(index))
        });
        columns.iter().sum()
    }

    pub(super) fn count(&self) -> usize {
        self.0.len()
    }

    /// The gaps between them, beside empty ones too.
    pub(super) fn gaps(&self, gap: f32) -> f32 {
        gap * self.0.len().saturating_sub(1) as f32
    }

    /// The width that gives each of `items` its own (`f32`) in its columns:
    /// an `auto` column is as wide as the widest in it, a px one as it says,
    /// an `fr` as the largest share one in it asks for (css-grid-1 §12.7.1).
    /// `gap` is between two of them.
    pub(super) fn width_for(&self, items: &[(std::ops::Range<usize>, f32)], gap: f32) -> f32 {
        let weight = |track: &TrackSize| match track {
            TrackSize::Fraction(weight) | TrackSize::MinMax(_, TrackBreadth::Fraction(weight)) => {
                Some(*weight)
            }
            _ => None,
        };
        let count = items.iter().map(|(range, _)| range.end);
        let count = count.fold(self.0.len(), usize::max);
        let mut widths = vec![0.0_f32; count];
        for (range, width) in items.iter().filter(|(range, _)| range.len() == 1) {
            widths[range.start] = widths[range.start].max(*width);
        }
        let mut share = 0.0_f32;
        for (track, width) in self.0.iter().zip(&mut widths) {
            match track {
                TrackSize::Length(px, Unit::Px) => *width = *px,
                // (It grows to its limit.)
                TrackSize::MinMax(min, TrackBreadth::Length(px, Unit::Px)) => {
                    *width = match min {
                        TrackBreadth::Length(min, Unit::Px) => px.max(*min),
                        _ => *px,
                    };
                }
                TrackSize::MinMax(TrackBreadth::Length(px, Unit::Px), _) => *width = width.max(*px),
                _ => {}
            }
            if let Some(weight) = weight(track) {
                // (A flex factor below 1 counts as 1 here.)
                share = share.max(*width / weight.max(1.0));
            }
        }
        let mut spanning: Vec<_> = items
            .iter()
            .filter(|(range, _)| range.len() > 1)
            .cloned()
            .collect();
        let grows = |index: usize| match self.0.get(index) {
            Some(track) if weight(track).is_some() => None,
            Some(
                TrackSize::Length(_, Unit::Px)
                | TrackSize::MinMax(_, TrackBreadth::Length(_, Unit::Px)),
            ) => Some(false),
            _ => Some(true),
        };
        room_for_spanning(&mut widths, &mut spanning, gap, |_, width| width, grows);
        let weight_of = |index: usize| self.0.get(index).and_then(weight);
        let gaps = |columns: usize| gap * columns.saturating_sub(1) as f32;
        // One over `fr` columns asks for a larger share where they lack room.
        for (range, width) in &spanning {
            let shares: f32 = range.clone().filter_map(weight_of).sum();
            if shares > 0.0 {
                let rest = range.clone().filter(|index| weight_of(*index).is_none());
                let rest: f32 = rest.map(|index| widths[index]).sum();
                share = share.max((width - rest - gaps(range.len())) / shares.max(1.0));
            }
        }
        // (A share of less than 1 leaves its column no less than it needs.)
        let widths = widths.iter().enumerate().map(|(index, width)| {
            weight_of(index).map_or(*width, |weight| width.max(share * weight))
        });
        widths.sum::<f32>() + gaps(count)
    }
}

/// `grid-auto-flow: column` of a grid with one row: nothing says of more, and
/// no item says where it goes.
fn flows_by_column(container: &StyledNode) -> bool {
    let rows = expand_axis(container.value("grid-template-rows"), None, 0.0);
    says_column_flow(container)
        && rows.tracks.len() < 2
        && container.children.iter().all(is_placed_by_flow)
}

/// The columns that the in-flow items of `container` need: one for each where
/// they flow by column, else up to the last line that one says.
fn columns_of_its_items(container: &StyledNode) -> usize {
    let items = || {
        container.children.iter().filter(|child| {
            !is_display_none(child) && !is_out_of_flow(child) && !is_layout_whitespace_text(child)
        })
    };
    let count = if flows_by_column(container) {
        items().count()
    } else {
        items().map(last_column).max().unwrap_or(0)
    };
    count.min(MAX_GRID_LINES)
}

/// The last column that `item` says it is in, 1 where it says none.
fn last_column(item: &StyledNode) -> usize {
    let Some(Value::GridPlacement(placement)) = item.value("grid-column") else {
        return 1;
    };
    let start = match placement.start {
        GridLine::Index(line) => line.max(1) as usize,
        _ => 1,
    };
    let span = |line: &GridLine| match line {
        GridLine::Span(count) => *count as usize,
        _ => 1,
    };
    match placement.end {
        GridLine::Index(line) => (line.max(2) - 1) as usize,
        ref end => start - 1 + span(end).max(span(&placement.start)),
    }
    .max(start)
}

fn says_column_flow(container: &StyledNode) -> bool {
    matches!(container.value("grid-auto-flow"), Some(Value::Keyword(flow)) if flow.contains("column"))
}

/// Whether nothing on `item` says where in its grid it goes.
fn is_placed_by_flow(item: &StyledNode) -> bool {
    ["grid-column", "grid-row", "grid-area"]
        .iter()
        .all(|name| is_auto(item, name))
}

fn is_auto(node: &StyledNode, name: &str) -> bool {
    match node.value(name) {
        None => true,
        Some(Value::Keyword(keyword)) => keyword == "auto" || keyword == "none",
        Some(_) => false,
    }
}

/// `grid-template-columns`, widened to the column count
/// `grid-template-areas` implies. Areas may name more columns than the track
/// list declares (or the track list may use a value we can't parse — Vector
/// on Wikipedia does both); every named cell needs a track or placement
/// indexes past the table. Spec-wise the extra columns are implicit `auto`
/// tracks; with no track list at all we split the width evenly instead,
/// since this toy doesn't stretch `auto` tracks into free space.
fn effective_column_tracks(container: &StyledNode, available: f32, gap: f32) -> Axis {
    let mut axis = expand_axis(
        container.value("grid-template-columns"),
        Some(available),
        gap,
    );
    let tracks = &mut axis.tracks;
    let area_columns = match container.value("grid-template-areas") {
        Some(Value::TemplateAreas(rows)) => rows.iter().map(Vec::len).max().unwrap_or(0),
        _ => 0,
    };
    // (Which columns the items of others make is only known to taffy so far. The
    // ones of an `<a>` were beside each other on a line.)
    let makes_columns = area_columns == 0
        && (tracks.is_empty() && flows_by_column(container)
            || super::inline::is_link_like_flex_box(container));
    let count = if makes_columns {
        columns_of_its_items(container)
    } else {
        0
    };
    if count > tracks.len().max(1) {
        axis.add_implicit(container, "grid-auto-columns", count);
        axis.collapsible.resize(count, false);
        return axis;
    }
    let filler = if tracks.is_empty() {
        TrackSize::Fraction(1.0)
    } else {
        TrackSize::Auto
    };
    while tracks.len() < area_columns {
        tracks.push(filler);
        axis.collapsible.push(false);
    }
    axis
}

fn grid_area_from_template(container: &StyledNode, item: &StyledNode) -> Option<GridArea> {
    let area_name = match item.value("grid-area") {
        Some(Value::Keyword(name)) if name != "auto" => name.as_str(),
        _ => return None,
    };
    let rows = match container.value("grid-template-areas") {
        Some(Value::TemplateAreas(rows)) => rows,
        _ => return None,
    };
    // Sweep the map and build a bounding rectangle for cells matching the
    // area name. CSS spec actually requires the area to be rectangular and
    // contiguous; toy is lenient — we just take the bbox even if the named
    // cells are non-contiguous.
    let mut min_row: Option<usize> = None;
    let mut max_row: usize = 0;
    let mut min_col: Option<usize> = None;
    let mut max_col: usize = 0;
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.as_deref() == Some(area_name) {
                min_row = Some(min_row.map_or(r, |m| m.min(r)));
                if r > max_row {
                    max_row = r;
                }
                min_col = Some(min_col.map_or(c, |m| m.min(c)));
                if c > max_col {
                    max_col = c;
                }
            }
        }
    }
    Some(GridArea {
        row_start: min_row?,
        row_end: max_row + 1,
        col_start: min_col?,
        col_end: max_col + 1,
    })
}

/// What a grid line resolves against on one axis (step 5a): the explicit
/// tracks with their line names, and the container's template areas, whose
/// `<area>-start`/`<area>-end` lines are implicitly named.
struct LineContext<'a> {
    axis: &'a Axis,
    areas: Option<&'a [Vec<Option<String>>]>,
    rows: bool,
}

impl LineContext<'_> {
    /// Lines of the explicit grid (tracks + 1); template areas count.
    fn explicit_lines(&self) -> i64 {
        let from_areas = self.areas.map_or(0, |rows| {
            if self.rows {
                rows.len()
            } else {
                rows.iter().map(Vec::len).max().unwrap_or(0)
            }
        });
        self.axis.tracks.len().max(from_areas) as i64 + 1
    }

    /// 1-based numbers of the lines named `name`, ascending.
    fn lines_named(&self, name: &str) -> Vec<i64> {
        let mut lines: Vec<i64> = self
            .axis
            .names
            .iter()
            .enumerate()
            .filter(|(_, names)| names.iter().any(|n| n == name))
            .map(|(i, _)| i as i64 + 1)
            .collect();
        let area = name
            .strip_suffix("-start")
            .map(|area| (area, true))
            .or_else(|| name.strip_suffix("-end").map(|area| (area, false)));
        if let (Some((area, start)), Some(rows)) = (area, self.areas) {
            let cells = rows.iter().enumerate().flat_map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .filter(move |(_, cell)| cell.as_deref() == Some(area))
                    .map(move |(c, _)| (r, c))
            });
            let along: Vec<usize> = cells.map(|(r, c)| if self.rows { r } else { c }).collect();
            let edge = if start {
                along.iter().min().map(|&i| i as i64 + 1)
            } else {
                along.iter().max().map(|&i| i as i64 + 2)
            };
            lines.extend(edge);
        }
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// The 1-based line `line` names on this axis, `None` for `auto`, a
    /// span, or a name no line has (auto-placed — the toy has no implicit
    /// named lines). `end`: the line ends the placement (`<name>-end`).
    fn resolve(&self, line: &GridLine, end: bool) -> Option<i64> {
        match line {
            GridLine::Index(n) if *n > 0 => Some(i64::from(*n)),
            // From the end of the explicit grid: -1 is its last line. A
            // line before the first would add implicit tracks — clamped.
            GridLine::Index(n) => Some((self.explicit_lines() + 1 + i64::from(*n)).max(1)),
            GridLine::Named(name, nth) => {
                // A bare name first matches `<name>-start` / `<name>-end`
                // (css-grid-1 §8.3.1), then the first line called `<name>`.
                if *nth == 1 {
                    let suffix = if end { "-end" } else { "-start" };
                    if let Some(&first) = self.lines_named(&format!("{name}{suffix}")).first() {
                        return Some(first);
                    }
                }
                let lines = self.lines_named(name);
                let index = if *nth > 0 {
                    usize::try_from(*nth - 1).ok()?
                } else {
                    lines
                        .len()
                        .checked_sub(usize::try_from(nth.unsigned_abs()).ok()?)?
                };
                lines.get(index).copied()
            }
            GridLine::Auto | GridLine::Span(_) => None,
        }
    }
}

fn axis_hint_from(value: Option<&Value>, lines: &LineContext) -> AxisHint {
    let placement = match value {
        Some(Value::GridPlacement(p)) => p,
        _ => {
            return AxisHint {
                explicit_start: None,
                span: 1,
            };
        }
    };
    let span_of = |line: &GridLine| match line {
        GridLine::Span(n) => Some(i64::from(*n)),
        _ => None,
    };
    let (start, end) = (
        lines.resolve(&placement.start, false),
        lines.resolve(&placement.end, true),
    );
    // css-grid-1 §8.3.1: two lines in the wrong order swap, equal lines
    // span one track; a span against a line counts from that line; one
    // definite line with `auto` on the other side spans one track.
    let (first, count) = match (start, end) {
        (Some(a), Some(b)) if a == b => (Some(a), 1),
        (Some(a), Some(b)) => (Some(a.min(b)), (a - b).abs()),
        (Some(a), None) => (Some(a), span_of(&placement.end).unwrap_or(1)),
        (None, Some(b)) => {
            let n = span_of(&placement.start).unwrap_or(1);
            let a = (b - n).max(1);
            (Some(a), (b - a).max(1))
        }
        (None, None) => (None, span_of(&placement.start).unwrap_or(1)),
    };
    // Clamp the start so at least one cell fits, then the span so start +
    // span stays in bounds (`grid-row: 2000000000` — Blink caps at 1000).
    let cap = MAX_GRID_LINES as i64;
    let explicit_start = first.map(|a| (a.clamp(1, cap) - 1) as usize);
    let from = explicit_start.unwrap_or(0) as i64;
    AxisHint {
        explicit_start,
        span: count.clamp(1, cap - from) as usize,
    }
}

#[derive(Debug)]
struct Occupancy {
    cells: Vec<Vec<bool>>,
    n_cols: usize,
}

impl Occupancy {
    fn new(n_cols: usize) -> Self {
        Self {
            cells: Vec::new(),
            n_cols,
        }
    }

    fn ensure_rows(&mut self, target_rows: usize) {
        while self.cells.len() < target_rows {
            self.cells.push(vec![false; self.n_cols]);
        }
    }

    fn is_free(&self, row: usize, row_span: usize, col: usize, col_span: usize) -> bool {
        self.last_taken_row(row, row_span, col, col_span).is_none()
    }

    /// The last of these rows with an item in one of these columns.
    fn last_taken_row(
        &self,
        row: usize,
        row_span: usize,
        col: usize,
        col_span: usize,
    ) -> Option<usize> {
        let columns = col.min(self.n_cols)..(col + col_span).min(self.n_cols);
        let rows = row..(row + row_span).min(self.cells.len());
        rows.rev()
            .find(|&r| self.cells[r][columns.clone()].contains(&true))
    }

    fn mark(&mut self, row: usize, row_span: usize, col: usize, col_span: usize) {
        self.ensure_rows(row + row_span);
        for r in row..row + row_span {
            for c in col..col + col_span {
                if c < self.n_cols {
                    self.cells[r][c] = true;
                }
            }
        }
    }
}

fn place_grid_item(
    occupancy: &mut Occupancy,
    cursor: &mut (usize, usize),
    n_cols: usize,
    col_hint: AxisHint,
    row_hint: AxisHint,
) -> GridArea {
    // Clamp spans to the declared track count: a cell range overflowing the
    // explicit grid would create implicit tracks per spec, but the toy
    // ignores those.
    let col_span = col_hint.span.clamp(1, n_cols.max(1));
    let row_span = row_hint.span.max(1);

    let (row_s, col_s) = match (row_hint.explicit_start, col_hint.explicit_start) {
        // Both axes anchored — drop the item exactly at (rs, cs), clamped.
        (Some(rs), Some(cs)) => {
            let cs = cs.min(n_cols.saturating_sub(col_span));
            (rs, cs)
        }
        // Column anchored — scan rows for one where the item's spanned
        // columns are all free for `row_span` rows.
        (None, Some(cs)) => {
            let cs = cs.min(n_cols.saturating_sub(col_span));
            let mut row = 0usize;
            while let Some(taken) = occupancy.last_taken_row(row, row_span, cs, col_span) {
                row = taken + 1;
            }
            (row, cs)
        }
        // Row anchored — scan columns at that row for the first free run.
        (Some(rs), None) => {
            let mut col = 0usize;
            while col + col_span <= n_cols && !occupancy.is_free(rs, row_span, col, col_span) {
                col += 1;
            }
            // Items wider than n_cols overflow at col 0 (toy fallback).
            let col = col.min(n_cols.saturating_sub(col_span));
            (rs, col)
        }
        // No anchors — walk the auto-flow cursor row-major, wrapping when
        // we'd exceed n_cols and skipping cells already occupied by the
        // explicit-placed items above.
        (None, None) => {
            let (mut row, mut col) = *cursor;
            loop {
                if col + col_span > n_cols {
                    row += 1;
                    col = 0;
                    continue;
                }
                if occupancy.is_free(row, row_span, col, col_span) {
                    break;
                }
                col += 1;
            }
            *cursor = (row, col + col_span);
            if cursor.1 >= n_cols {
                cursor.0 += 1;
                cursor.1 = 0;
            }
            (row, col)
        }
    };

    let row_span = row_span.min(MAX_SPANNED_ROWS.saturating_sub(row_s)).max(1);
    occupancy.mark(row_s, row_span, col_s, col_span);
    GridArea {
        row_start: row_s,
        row_end: row_s + row_span,
        col_start: col_s,
        col_end: col_s + col_span,
    }
}

/// Whether a track's size depends on the natural width of its items (the
/// pre-pass measures only items starting in such a column).
fn sizes_to_content(track: &TrackSize) -> bool {
    match track {
        TrackSize::Auto | TrackSize::MinContent | TrackSize::MaxContent => true,
        TrackSize::MinMax(min, max) => {
            matches!(min, TrackBreadth::MinContent | TrackBreadth::MaxContent)
                || matches!(
                    max,
                    TrackBreadth::Auto | TrackBreadth::MinContent | TrackBreadth::MaxContent
                )
        }
        TrackSize::FitContent(_) => true,
        TrackSize::Length(_, _) | TrackSize::Fraction(_) | TrackSize::Calc(_) => false,
    }
}

/// Whether the content of a column makes it only as wide as its longest word:
/// `min-content`, also as the maximum of a `minmax()`.
fn fits_min_content(track: &TrackSize) -> bool {
    matches!(
        track,
        TrackSize::MinContent | TrackSize::MinMax(_, TrackBreadth::MinContent)
    )
}

/// A flexible track's `fr` weight (`1fr`, `minmax(<min>, 2fr)`), `None`
/// for any other track.
fn flex_weight(track: &TrackSize) -> Option<f32> {
    match track {
        TrackSize::Fraction(w) | TrackSize::MinMax(_, TrackBreadth::Fraction(w)) => Some(*w),
        _ => None,
    }
}

/// Whether a row's base size (resolved without free space) follows its
/// natural height, so a spanning item can grow it: a content-sized track,
/// any `minmax()` (its natural size clamped between its bounds; the `fr`
/// ones are handled apart), or a percentage one in a grid of indefinite
/// height (`base` `None`), which behaves as `auto`.
fn row_follows_content(track: &TrackSize, base: Option<f32>, calcs: &[Calc]) -> bool {
    if sizes_to_content(track) || matches!(track, TrackSize::MinMax(..)) {
        return true;
    }
    if base.is_some() {
        return false;
    }
    match track {
        TrackSize::Length(_, Unit::Percent) => true,
        TrackSize::Calc(i) => calcs
            .get(usize::from(*i))
            .is_some_and(|calc| calc.has_percent()),
        _ => false,
    }
}

/// Whether a track's minimum is its content (`minmax(min-content, …)`,
/// `minmax(max-content, …)`): such a floor keeps a spanning item's
/// contribution in a definite-height grid. (`auto` minimums are 0 here.)
fn content_sized_minimum(track: &TrackSize) -> bool {
    matches!(
        track,
        TrackSize::MinMax(TrackBreadth::MinContent | TrackBreadth::MaxContent, _)
    )
}

/// How one track takes space.
#[derive(Debug, Clone, Copy)]
enum Plan {
    Fixed(f32),
    /// `minmax(<min>, <length>)`: starts at `floor`, grows to `cap` from
    /// free space before any `fr` track gets some.
    Capped {
        floor: f32,
        cap: f32,
    },
    /// `fr` (and `minmax(<min>, <n>fr)`): a share of what is left.
    Flex {
        weight: f32,
        floor: f32,
    },
}

/// A breadth in px: a percentage needs a definite `base` (`None` = behaves
/// as `auto`); the content keywords are the measured `natural` size.
fn breadth_px(
    breadth: TrackBreadth,
    natural: f32,
    base: Option<f32>,
    calcs: &[Calc],
) -> Option<f32> {
    match breadth {
        TrackBreadth::Length(v, Unit::Percent) => base.map(|b| v / 100.0 * b),
        // A track calc keeps a `%` (else it was folded to px): it needs a
        // definite basis too (step 5b).
        TrackBreadth::Calc(i) => {
            let calc = calcs.get(usize::from(i))?;
            if calc.has_percent() {
                base.map(|b| calc.eval(b))
            } else {
                Some(calc.eval(0.0))
            }
        }
        // em/rem/ch/pt are resolved to px at style time.
        TrackBreadth::Length(v, _) => Some(v),
        TrackBreadth::MinContent | TrackBreadth::MaxContent => Some(natural),
        TrackBreadth::Auto | TrackBreadth::Fraction(_) => None,
    }
}

fn plan(track: TrackSize, natural: f32, base: Option<f32>, calcs: &[Calc]) -> Plan {
    // `fit-content(limit)` (step 5b): the content's size, at most `limit`
    // (a limit without a definite basis behaves as `auto`).
    if let TrackSize::FitContent(limit) = track {
        let size = match breadth_px(limit, natural, base, calcs) {
            Some(limit) => natural.min(limit),
            None => natural,
        };
        return Plan::Fixed(size.max(0.0));
    }
    let as_breadth = |track| match track {
        TrackSize::Length(v, unit) => TrackBreadth::Length(v, unit),
        TrackSize::Calc(i) => TrackBreadth::Calc(i),
        TrackSize::Fraction(w) => TrackBreadth::Fraction(w),
        TrackSize::MinContent => TrackBreadth::MinContent,
        TrackSize::MaxContent => TrackBreadth::MaxContent,
        TrackSize::Auto | TrackSize::MinMax(..) | TrackSize::FitContent(_) => TrackBreadth::Auto,
    };
    let (min, max) = match track {
        TrackSize::MinMax(min, max) => (min, max),
        // A plain `fr` row keeps the toy's 0 floor (spec: `minmax(auto, 1fr)`).
        TrackSize::Fraction(w) => (
            TrackBreadth::Length(0.0, Unit::Px),
            TrackBreadth::Fraction(w),
        ),
        other => (as_breadth(other), as_breadth(other)),
    };
    // An `auto` minimum is 0 here — the toy has no separate min-content
    // measurement (the natural size is max-content-like).
    let floor = breadth_px(min, natural, base, calcs)
        .unwrap_or(0.0)
        .max(0.0);
    match max {
        TrackBreadth::Fraction(weight) => Plan::Flex {
            weight: weight.max(0.0),
            floor,
        },
        TrackBreadth::Length(..) | TrackBreadth::Calc(_) => {
            match breadth_px(max, natural, base, calcs) {
                // A max below the min is the min (css-grid-1 §7.2.3).
                Some(cap) if matches!(track, TrackSize::MinMax(..)) => Plan::Capped {
                    floor,
                    cap: cap.max(floor),
                },
                Some(size) => Plan::Fixed(size.max(0.0)),
                // A percentage without a definite base behaves as `auto`.
                None => Plan::Fixed(natural.max(floor)),
            }
        }
        TrackBreadth::Auto | TrackBreadth::MinContent | TrackBreadth::MaxContent => {
            Plan::Fixed(natural.max(floor))
        }
    }
}

/// Resolve `count` tracks (template first, `auto` past its end) to sizes.
/// `available` is the space for the tracks (gaps already taken out), `None`
/// when indefinite (auto-height rows): flexible and capped tracks then size
/// to their content, as Chrome does for `fr` rows in an auto-height grid.
/// `base` is what percentages resolve against.
fn resolve_tracks(
    template: &[TrackSize],
    calcs: &[Calc],
    count: usize,
    natural: &[f32],
    available: Option<f32>,
    base: Option<f32>,
) -> Vec<f32> {
    let plans: Vec<Plan> = (0..count)
        .map(|i| {
            let track = template.get(i).copied().unwrap_or(TrackSize::Auto);
            plan(track, natural.get(i).copied().unwrap_or(0.0), base, calcs)
        })
        .collect();
    let Some(available) = available else {
        return plans
            .iter()
            .zip(natural.iter().chain(std::iter::repeat(&0.0)))
            .map(|(plan, &natural)| match *plan {
                Plan::Fixed(size) => size,
                Plan::Capped { floor, cap } => natural.clamp(floor, cap),
                Plan::Flex { floor, .. } => natural.max(floor),
            })
            .collect();
    };
    let mut sizes: Vec<f32> = plans
        .iter()
        .map(|plan| match *plan {
            Plan::Fixed(size) => size,
            Plan::Capped { floor, .. } | Plan::Flex { floor, .. } => floor,
        })
        .collect();
    let mut free = available - sizes.iter().sum::<f32>();
    // Capped tracks grow first, evenly, each up to its cap. Every round
    // either uses up the free space or caps at least one track, so this
    // runs at most `count` times.
    for _ in 0..plans.len() {
        let growable: Vec<usize> = (0..plans.len())
            .filter(|&i| matches!(plans[i], Plan::Capped { cap, .. } if sizes[i] < cap))
            .collect();
        if free <= 0.0 || growable.is_empty() {
            break;
        }
        let share = free / growable.len() as f32;
        for i in growable {
            if let Plan::Capped { cap, .. } = plans[i] {
                let add = share.min(cap - sizes[i]);
                sizes[i] += add;
                free -= add;
            }
        }
    }
    // Then `fr` tracks split what is left, by css-grid-1 "find the size of
    // an fr": a track whose floor beats its share keeps its floor and
    // leaves the split, which is redone without it (`minmax(300px,1fr)
    // 1fr` in 400px is 300 / 100, not 300 / 200). A weight sum below 1
    // counts as 1, so `0.5fr` alone takes half. Each round fixes at least
    // one track, so this runs at most `count` times.
    let mut flexible: Vec<usize> = (0..plans.len())
        .filter(|&i| matches!(plans[i], Plan::Flex { .. }))
        .collect();
    if !flexible.is_empty() {
        let mut space = free.max(0.0) + flexible.iter().map(|&i| sizes[i]).sum::<f32>();
        loop {
            let weights: f32 = flexible
                .iter()
                .map(|&i| match plans[i] {
                    Plan::Flex { weight, .. } => weight,
                    _ => 0.0,
                })
                .sum();
            let fr = space / weights.max(1.0);
            let (stuck, rest): (Vec<usize>, Vec<usize>) =
                flexible.iter().partition(|&&i| match plans[i] {
                    Plan::Flex { weight, floor } => floor > fr * weight,
                    _ => false,
                });
            if stuck.is_empty() {
                for &i in &flexible {
                    if let Plan::Flex { weight, .. } = plans[i] {
                        sizes[i] = fr * weight;
                    }
                }
                break;
            }
            // `sizes` already holds the floors of the stuck tracks.
            space -= stuck.iter().map(|&i| sizes[i]).sum::<f32>();
            flexible = rest;
            if flexible.is_empty() {
                break;
            }
        }
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::{Axis, AxisHint, LineContext, MAX_GRID_LINES, axis_hint_from};
    use crate::css::{GridLine, GridPlacement, Value};

    fn hint(start: GridLine, end: GridLine) -> AxisHint {
        let axis = Axis::default();
        let lines = LineContext {
            axis: &axis,
            areas: None,
            rows: false,
        };
        axis_hint_from(
            Some(&Value::GridPlacement(GridPlacement { start, end })),
            &lines,
        )
    }

    #[test]
    fn huge_grid_lines_and_spans_are_clamped() {
        // `grid-row: 2000000000` / `span 1000000000` made the occupancy map
        // and the row table allocate one entry per line — gigabytes, then
        // an abort. Browsers cap the implicit grid (Blink: 1000 lines).
        let far = hint(GridLine::Index(2_000_000_000), GridLine::Auto);
        assert!(far.explicit_start.unwrap() < MAX_GRID_LINES);
        let wide = hint(GridLine::Span(1_000_000_000), GridLine::Auto);
        assert!(wide.span <= MAX_GRID_LINES);
        let both = hint(GridLine::Index(1), GridLine::Index(i32::MAX));
        assert!(both.span <= MAX_GRID_LINES);
        let back = hint(GridLine::Index(i32::MIN), GridLine::Index(i32::MAX));
        assert!(back.explicit_start.unwrap() + back.span <= MAX_GRID_LINES);
        let anchored = hint(GridLine::Index(i32::MAX), GridLine::Span(u32::MAX));
        assert!(anchored.explicit_start.unwrap() + anchored.span <= MAX_GRID_LINES);
    }
}
