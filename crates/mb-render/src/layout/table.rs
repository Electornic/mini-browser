// CSS table layout — `display: table` / `table-row` / `table-cell` plus the
// row groups (thead/tbody/tfoot): a box for each group and row, around the
// boxes of its cells. The algorithm is the
// auto-table flavour: column widths come from per-cell max-content
// measurements (with explicit `width` declarations contributing as a
// hint), then proportionally scaled to fit the table's content width.
// Each row's height is the tallest cell in that row, and every cell in
// the row is grown to that height so the row paints as one strip.
//
// What's NOT supported (deliberate scope cuts for the toy renderer):
//   - colspan / rowspan
//   - border-collapse (cells always paint with their own border, gaps
//     between cells are border-spacing)
//   - <caption> placement above/below the table
//   - <col> / <colgroup> column styling
//   - a real min-content measure (a shrinking table keeps only the
//     unbreakable pieces — see `min_content_width`)
//   - table-cell vertical-align (cells stretched to row height paint
//     their content from the top)

use std::{collections::HashSet, sync::Arc};

use crate::{
    css::Value,
    dom::NodeType,
    style::{NodeStyle, StyledNode},
};

use super::inline::{
    SizeKind, layout_flex_item_at_width, layout_inline_block_node, measure_inline_text,
    memoized_size, text_never_wraps,
};
use super::{
    BoxType, Dimensions, LayoutBox, Rect, apply_relative_offset, collapsed_text,
    content_width_value, edge_sizes, intrinsic_width, is_auto, is_display_none, is_out_of_flow,
    length_like, length_value, outer_rect, with_intrinsic_probe,
};

// Per-table call counters/accumulators. thread_local because layout is
// driven from a single thread; making them globals would conflate
// concurrent test runs. Snapshot at the bottom of `layout_table_children`
// when profiling is enabled so each table prints its own breakdown.
std::thread_local! {
    pub(super) static MEASURE_CELL_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static MEASURE_CELL_NANOS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static LAYOUT_CELL_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static LAYOUT_CELL_NANOS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

// Probe width for max-content measurement. A bounded sentinel (rather than
// f32::INFINITY) keeps any downstream multiplication / addition finite even
// in pathological author CSS (e.g. percent margins on a probed cell).
const MAX_PROBE_WIDTH: f32 = 100_000.0;

pub(super) fn is_table_container(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(kw)) if kw == "table")
}

fn is_table_row(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(kw)) if kw == "table-row")
}

pub(super) fn is_table_cell(node: &NodeStyle) -> bool {
    matches!(node.value("display"), Some(Value::Keyword(kw)) if kw == "table-cell")
}

/// Whether `node` is a row or a group of rows: a box that only holds cells.
/// Its background shows in them, not between them (CSS 2.1 §17.6.1), and it
/// has no border or padding and cuts nothing that is in it.
pub(crate) fn is_row_or_group(node: &NodeStyle) -> bool {
    is_table_row(node) || is_table_row_group(node)
}

/// The boxes under `root` of the rows and groups of every table there.
pub(crate) fn rows_of_tables(root: &LayoutBox) -> HashSet<*const LayoutBox> {
    let mut rows = HashSet::new();
    let mut boxes = vec![(root, false)];
    while let Some((layout_box, in_table)) = boxes.pop() {
        let is_row = in_table && layout_box.styled_node().is_some_and(is_row_or_group);
        if is_row {
            rows.insert(std::ptr::from_ref(layout_box));
        }
        let holds_rows = is_row || matches!(layout_box.box_type, BoxType::TableNode(_));
        boxes.extend(layout_box.children.iter().map(|child| (child, holds_rows)));
    }
    rows
}

/// The box of a row or a group, `width` wide at `x`, around `children` from
/// `top` to `bottom`.
fn strip(
    node: &StyledNode,
    (x, width): (f32, f32),
    (top, bottom): (f32, f32),
    children: Vec<LayoutBox>,
) -> LayoutBox {
    let content = Rect {
        x,
        y: top,
        width,
        height: (bottom - top).max(0.0),
    };
    LayoutBox {
        box_type: BoxType::BlockNode(Arc::clone(&node.own)),
        dimensions: Dimensions {
            content,
            ..Dimensions::default()
        },
        children,
    }
}

fn is_table_row_group(node: &NodeStyle) -> bool {
    matches!(
        node.value("display"),
        Some(Value::Keyword(kw))
            if kw == "table-row-group"
                || kw == "table-header-group"
                || kw == "table-footer-group"
    )
}

pub(super) fn layout_table_children(
    container: &StyledNode,
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
) -> (Vec<LayoutBox>, f32) {
    let _pass_a = std::time::Instant::now();
    // Reset per-table cell counters; printed at the bottom so each
    // top-level `<table>` produces one self-contained breakdown.
    MEASURE_CELL_CALLS.with(|c| c.set(0));
    MEASURE_CELL_NANOS.with(|n| n.set(0));
    LAYOUT_CELL_CALLS.with(|c| c.set(0));
    LAYOUT_CELL_NANOS.with(|n| n.set(0));
    // Pass A: harvest rows, those in a row group (thead / tbody / tfoot)
    // among those that sit directly under the table. Hidden
    // rows (display:none) are dropped here so they never contribute to
    // column or row sizing.
    let rows = collect_rows(children);
    if rows.is_empty() {
        return (Vec::new(), 0.0);
    }
    let pass_a_ms = _pass_a.elapsed().as_secs_f64() * 1000.0;

    let _pass_b = std::time::Instant::now();
    // Pass B: each row's cell list, in document order. Non-cell children
    // (raw text whitespace, stray elements) are dropped so the row is
    // exactly its <td>/<th> sequence.
    let row_cells: Vec<Vec<&StyledNode>> = rows
        .iter()
        .map(|row| collect_cells(&row.children))
        .collect();
    let pass_b_ms = _pass_b.elapsed().as_secs_f64() * 1000.0;
    // Column count is the widest row measured by *colspan sum*, not by
    // physical cell count. HN's subtext row is `<td colspan="2"></td>
    // <td>…</td>` (two cells but three columns); without honouring the
    // colspan, the subtext column would land in column 1 instead of
    // column 2 and never align with the title row above it.
    let column_count = row_cells
        .iter()
        .map(|cells| cells.iter().map(|c| cell_colspan(c)).sum::<usize>())
        .max()
        .unwrap_or(0);
    if column_count == 0 {
        return (Vec::new(), 0.0);
    }

    // Pass C: per-column max-content measurement. For every cell, ask "how
    // wide would you want to be if no column constraint applied?" and keep
    // the largest answer per column. Explicit `width` on a cell flows
    // through layout_inline_block_node automatically (its first sizing
    // branch reads the declared width). Multi-column (colspan > 1) cells
    // come second: single-column cells drive sizing, then a spanning cell
    // wider than its columns widens them evenly (the spec's distribution
    // is intricate; even split is the toy's). HN's empty spacer colspans
    // measure 0 and change nothing.
    let _pass_c = std::time::Instant::now();
    let mut col_widths = vec![0.0_f32; column_count];
    // `available_for_cells` is computed after Pass D's border-spacing math
    // moves into this scope, so we precompute it here too — needed for the
    // 1-column shortcut below. It mirrors the math at the top of Pass D
    // exactly; if Pass D's formula changes, this needs to follow.
    let _bs_for_shortcut = length_value(container, "border-spacing", content_width).unwrap_or(0.0);
    let _gap_for_shortcut = (column_count as f32 + 1.0) * _bs_for_shortcut;
    let _available_for_shortcut = (content_width - _gap_for_shortcut).max(0.0);
    let table_has_explicit_width = length_like(container, "width").is_some();
    let fixed = is_fixed(container);
    // Pass C shortcut: a 1-column table with an explicit `width` always
    // resolves its single column to `available_for_cells` via Pass D's
    // `must_shrink || want_grow` branch — the natural max-content from
    // measure_cell_max_width is overwritten. Running a full recursive
    // layout of every cell only to discard the result is the dominant
    // cost on HN's `<table id="hnmain" width="85%">` wrapper (≈1.3s on
    // an 800px viewport). Skipping it gives the same final col_widths
    // and saves the layout pass entirely.
    let skip_pass_c = column_count == 1 && table_has_explicit_width;
    if skip_pass_c {
        // (No narrower than its longest word, which costs no layout.)
        let words = || column_min_widths(&row_cells, 1, &[f32::INFINITY], word_width)[0];
        let word = if fixed { 0.0 } else { words() };
        col_widths[0] = _available_for_shortcut.max(word);
    } else {
        for cells in &row_cells {
            let mut col_idx = 0usize;
            for cell in cells {
                let span = cell_colspan(cell).min(column_count.saturating_sub(col_idx));
                // span == 1 implies col_idx < column_count, so the index holds.
                if span == 1 {
                    let mut measured = measure_cell_max_width(cell).max(flex_min_width(cell));
                    if !fixed && length_like(cell, "width").is_some() {
                        // Its own width holds its longest word.
                        measured = measured.max(with_intrinsic_probe(true, || word_width(cell)));
                    }
                    if measured > col_widths[col_idx] {
                        col_widths[col_idx] = measured;
                    }
                }
                col_idx += span.max(1);
            }
        }
        // Spanning cells, once the single-column ones set their columns:
        // a cell wider than the columns it spans (plus the spacing between
        // them) widens them, split evenly. Without this a table whose rows
        // only hold `colspan` cells (Wikipedia's navbox) kept every column
        // at 0px. Each cell is still measured once.
        for cells in &row_cells {
            let mut col_idx = 0usize;
            for cell in cells {
                let span = cell_colspan(cell).min(column_count.saturating_sub(col_idx));
                if span > 1 {
                    let columns = col_idx..col_idx + span;
                    let inner_spacing = (span - 1) as f32 * _bs_for_shortcut;
                    let current: f32 =
                        col_widths[columns.clone()].iter().sum::<f32>() + inner_spacing;
                    let measured = measure_cell_max_width(cell);
                    if measured > current {
                        let extra = (measured - current) / span as f32;
                        for w in &mut col_widths[columns] {
                            *w += extra;
                        }
                    }
                }
                col_idx += span.max(1);
            }
        }
    }
    let pass_c_ms = _pass_c.elapsed().as_secs_f64() * 1000.0;

    let _pass_d = std::time::Instant::now();
    // Pass D: scale column widths so the row strip fits the table's content
    // box. CSS table-layout spec is intricate (min-content vs max-content,
    // distributing leftover by various heuristics); the toy uses a flat
    // proportional scale. Only scale UP when the table has an explicit
    // width — without that signal an "auto" table would stretch a 2-column
    // header across the entire viewport, which is exactly the HN
    // anti-pattern table layout is supposed to avoid.
    let border_spacing = length_value(container, "border-spacing", content_width).unwrap_or(0.0);
    // border-spacing applies between every adjacent pair of cells PLUS at
    // the outer edges (between table border and the outermost cells), so
    // the total horizontal gap consumed is (column_count + 1) × spacing.
    let total_gap = (column_count as f32 + 1.0) * border_spacing;
    let available_for_cells = (content_width - total_gap).max(0.0);
    let total_natural: f32 = col_widths.iter().sum();
    let table_has_explicit_width = length_like(container, "width").is_some();
    if total_natural > 0.0 {
        let percents = column_percents(
            &row_cells,
            column_count,
            available_for_cells,
            border_spacing,
        );
        let has_percents = percents.iter().any(Option::is_some);
        let must_shrink = has_percents || total_natural > available_for_cells;
        let want_grow = table_has_explicit_width && total_natural < available_for_cells;
        if must_shrink {
            let mins = column_min_widths(&row_cells, column_count, &col_widths, unbreakable_width);
            let words = column_min_widths(&row_cells, column_count, &col_widths, word_width);
            let mut spanned = words.clone();
            let mut wanted = col_widths.clone();
            if has_percents {
                let own_width = columns_with_a_width(&row_cells, column_count);
                let mut shared = col_widths.clone();
                share_by_percents(
                    &mut shared,
                    &mins,
                    &percents,
                    &own_width,
                    available_for_cells,
                );
                if !fixed {
                    let content = columns_max_width(&row_cells, column_count, border_spacing);
                    let spare = available_for_cells - content.iter().sum::<f32>();
                    if spare.abs() < 0.5 {
                        // A table shrunk to its content has just that room.
                        shared = content;
                    } else if spare > 0.0 {
                        // With room for all of it a share doesn't make its
                        // column wrap: a box shrunk around the table knows no
                        // percentages either. (But no column with a share
                        // gives of its own for that.)
                        let floors: Vec<f32> = (content.iter().zip(&shared).zip(&percents))
                            .map(|((content, shared), percent)| match percent {
                                Some(_) => content.max(*shared),
                                None => content.min(*shared),
                            })
                            .collect();
                        keep_floors(&mut shared, &floors);
                    }
                }
                col_widths = shared;
                for ((wanted, width), percent) in wanted.iter_mut().zip(&col_widths).zip(&percents)
                {
                    if percent.is_some() {
                        *wanted = *width;
                    }
                }
            } else {
                shrink_columns(&mut col_widths, &mins, available_for_cells);
            }
            cover_spans(&mut spanned, &wanted, &row_cells, border_spacing);
            // Then no column stays narrower than its longest word: without
            // room for them all the table grows — but not one whose own width
            // sizes its columns, whatever is in them.
            if !fixed && spanned.iter().sum::<f32>() > available_for_cells + 0.01 {
                // (Those of a width of their own give way down to their
                // words first, CSS Tables 3 §4.5.)
                let mut least =
                    column_min_widths(&row_cells, column_count, &words, content_width_of_words);
                cover_spans(&mut least, &wanted, &row_cells, border_spacing);
                if has_percents && least.iter().sum::<f32>() < available_for_cells {
                    // A share is asked for before a width is (there too).
                    let own_width = columns_with_a_width(&row_cells, column_count);
                    let room = available_for_cells;
                    share_by_percents(&mut wanted, &least, &percents, &own_width, room);
                    spanned = wanted;
                } else {
                    shrink_columns(&mut spanned, &least, available_for_cells);
                }
                col_widths = spanned;
            } else if keep_floors(&mut col_widths, &words) {
                widen_for_spans(&mut col_widths, &words, &wanted, &row_cells, border_spacing);
            }
        } else if want_grow {
            // The columns that say nothing take the rest, else all of them.
            let own_width = columns_with_a_width(&row_cells, column_count);
            let mut growing: Vec<usize> = (0..column_count).filter(|i| !own_width[*i]).collect();
            if growing.is_empty() {
                growing = (0..column_count).collect();
            }
            let weights = col_widths.clone();
            let left = available_for_cells - total_natural;
            widen_by(&mut col_widths, &growing, &weights, left);
        }
    }

    // Pre-compute each column's left edge (the outer x of a cell that
    // starts at column j). Sequential summation keeps a colspan cell's
    // x lookup as a single index and lets its width derive from the
    // difference between the start of column[j] and column[j+span].
    let mut column_x_starts = vec![0.0_f32; column_count + 1];
    {
        let mut x = content_x + border_spacing;
        for j in 0..column_count {
            column_x_starts[j] = x;
            x += col_widths[j] + border_spacing;
        }
        column_x_starts[column_count] = x;
    }

    let pass_d_ms = _pass_d.elapsed().as_secs_f64() * 1000.0;

    let _pass_e = std::time::Instant::now();
    // Pass E: lay out each row with the resolved column widths. Single-
    // column cells take their column's width; colspan cells span several
    // adjacent columns plus the (span - 1) border-spacings between them.
    // Cells in the same column share an x-offset and width; cells in the
    // same row share a y-offset and height (row height = tallest cell
    // after layout). Every cell is then grown to the row height so the
    // row paints as one continuous strip — without this, a tall cell
    // next to a short cell makes the row look ragged and any per-cell
    // background colour bleeds beyond the visible row outline.
    let mut all_children: Vec<LayoutBox> = Vec::new();
    let mut cursor_y = content_y + border_spacing;
    // The group each row is in. (A new look of a row or a group is one of what
    // is in the cells too.)
    let groups: std::collections::HashMap<*const StyledNode, &StyledNode> = children
        .iter()
        .flat_map(|group| {
            group
                .children
                .iter()
                .map(move |row| (&raw const *row, group))
        })
        .collect();
    // Where a row starts and how wide it is: from its first cell to its last.
    let across = {
        let start = column_x_starts[0];
        let end = column_x_starts[column_count] - border_spacing;
        (start, (end - start).max(0.0))
    };
    let mut open_group: Option<(&StyledNode, f32)> = None;
    for (row, cells) in rows.iter().zip(&row_cells) {
        let row: &StyledNode = row;
        let group = groups.get(&(&raw const *row)).copied().unwrap_or(row);
        let mut cell_boxes: Vec<LayoutBox> = Vec::with_capacity(cells.len());
        let mut col_idx = 0usize;
        let mut row_outer_height = 0.0_f32;
        for cell in cells {
            if col_idx >= column_count {
                // Excess cells past the table's widest row simply drop —
                // a malformed input pattern that real browsers also
                // tolerate by ignoring the overflow cells.
                break;
            }
            let span = cell_colspan(cell).min(column_count - col_idx).max(1);
            let cell_outer_width =
                (column_x_starts[col_idx + span] - column_x_starts[col_idx] - border_spacing)
                    .max(0.0);
            let cell_box = super::reuse::below(group, || {
                super::reuse::below(row, || {
                    layout_table_cell(cell, column_x_starts[col_idx], cursor_y, cell_outer_width)
                })
            });
            let outer_h = outer_rect(&cell_box).height;
            if outer_h > row_outer_height {
                row_outer_height = outer_h;
            }
            cell_boxes.push(cell_box);
            col_idx += span;
        }
        for cell_box in &mut cell_boxes {
            grow_cell_to_row_height(cell_box, row_outer_height);
        }
        let ends = (cursor_y, cursor_y + row_outer_height);
        let row_box = strip(row, across, ends, cell_boxes);
        cursor_y += row_outer_height + border_spacing;
        if !is_table_row_group(group) {
            all_children.push(row_box);
            continue;
        }
        if open_group.is_none_or(|(open, _)| !std::ptr::eq(open, group)) {
            all_children.push(strip(group, across, ends, Vec::new()));
            open_group = Some((group, ends.0));
        }
        let (Some(group_box), Some((_, top))) = (all_children.last_mut(), open_group) else {
            continue;
        };
        group_box.dimensions.content.height = ends.1 - top;
        group_box.children.push(row_box);
    }

    let pass_e_ms = _pass_e.elapsed().as_secs_f64() * 1000.0;

    if mb_dom::profile::enabled() {
        let mc = MEASURE_CELL_CALLS.with(|c| c.get());
        let mn = MEASURE_CELL_NANOS.with(|n| n.get());
        let lc = LAYOUT_CELL_CALLS.with(|c| c.get());
        let ln = LAYOUT_CELL_NANOS.with(|n| n.get());
        eprintln!(
            "[mb-profile] table::pass_a_collect_rows: {pass_a_ms:.2}ms  pass_b_collect_cells: {pass_b_ms:.2}ms  pass_c_measure: {pass_c_ms:.2}ms  pass_d_scale: {pass_d_ms:.2}ms  pass_e_layout: {pass_e_ms:.2}ms  rows={} cols={column_count}",
            row_cells.len()
        );
        eprintln!(
            "[mb-profile] table::measure_cell: calls={mc} total={:.2}ms  layout_cell: calls={lc} total={:.2}ms",
            mn as f64 / 1_000_000.0,
            ln as f64 / 1_000_000.0
        );
    }

    let auto_height = (cursor_y - content_y).max(0.0);
    (all_children, auto_height)
}

/// Moves the rows and groups of a table laid out `width` wide that are
/// `position: relative`. (After the table knows how wide its columns are: that
/// is where they would have been.)
pub(super) fn move_relative_rows(children: &mut [LayoutBox], width: f32) {
    for child in children {
        let Some(node) = super::box_styled_node(child).cloned() else {
            continue;
        };
        if is_table_row_group(&node) {
            move_relative_rows(&mut child.children, width);
        }
        apply_relative_offset(child, &node, width);
    }
}

fn collect_rows(children: &[StyledNode]) -> Vec<&StyledNode> {
    let mut rows = Vec::new();
    for child in children {
        if is_display_none(child) {
            continue;
        }
        if is_table_row(child) {
            rows.push(child);
        } else if is_table_row_group(child) {
            for grandchild in &child.children {
                if !is_display_none(grandchild) && is_table_row(grandchild) {
                    rows.push(grandchild);
                }
            }
        }
    }
    rows
}

fn collect_cells(children: &[StyledNode]) -> Vec<&StyledNode> {
    children
        .iter()
        .filter(|child| !is_display_none(child) && is_table_cell(child))
        .collect()
}

// Read the `colspan` attribute on a `<td>`/`<th>` cell. The HTML default
// (per spec and per every browser) is 1; anything missing, malformed,
// zero, or negative collapses to that default. Values larger than the
// table's column count are clamped at use sites — keeping the parse
// permissive lets garbage-in-the-wild ride through without panicking.
fn cell_colspan(cell: &StyledNode) -> usize {
    let NodeType::Element(element) = &cell.node_type else {
        return 1;
    };
    element
        .attributes
        .get("colspan")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|n| *n >= 1)
        // HTML: "if colspan is greater than 1000, let it be 1000". Without
        // the cap a huge value overflows the column-count sum.
        .map_or(1, |n| n.min(MAX_COLSPAN))
}

const MAX_COLSPAN: usize = 1000;

/// The width of the cell around its longest word, or its own.
fn word_width(cell: &StyledNode) -> f32 {
    spanning_width(cell).max(unbreakable_width(cell))
}

/// [`word_width`], whatever `width` the cell says: that is what it wants.
fn content_width_of_words(cell: &StyledNode) -> f32 {
    spanning_width(cell).max(flex_min_width(cell))
}

/// The least width of a cell that spans columns: a `width` of its own is
/// what it wants, not what the columns together must have.
fn spanning_width(cell: &StyledNode) -> f32 {
    let edges = ["margin", "border", "padding"].map(|name| edge_sizes(cell, name, 0.0));
    let edges = edges.iter().map(|edge| edge.left + edge.right).sum::<f32>();
    let content = super::min_content::limited(cell, super::min_content::content_min(cell));
    content + edges
}

/// Whether the table's own width sizes its columns, whatever is in them.
fn is_fixed(table: &StyledNode) -> bool {
    length_like(table, "width").is_some()
        && matches!(table.value("table-layout"), Some(Value::Keyword(kw)) if kw == "fixed")
}

/// Widens the columns that a cell spans to its longest word: first those that
/// are narrower than `wanted`, by how much, then all of them.
fn cover_spans(columns: &mut [f32], wanted: &[f32], row_cells: &[Vec<&StyledNode>], spacing: f32) {
    for cells in row_cells {
        let mut start = 0;
        for cell in cells {
            let span = cell_colspan(cell).min(columns.len().saturating_sub(start));
            if span > 1 {
                let range = start..start + span;
                let has = columns[range.clone()].iter().sum::<f32>() + (span - 1) as f32 * spacing;
                let lacks = with_intrinsic_probe(true, || spanning_width(cell)) - has;
                let more = |i: usize, columns: &[f32]| (wanted[i] - columns[i]).max(0.0);
                let all_more: f32 = range.clone().map(|i| more(i, columns)).sum();
                let first = lacks.clamp(0.0, all_more);
                for i in range {
                    if all_more > 0.0 {
                        columns[i] += first * more(i, columns) / all_more;
                    }
                    columns[i] += (lacks - first).max(0.0) / span as f32;
                }
            }
            start += span.max(1);
        }
    }
}

/// The width of the cell around what in it doesn't break.
fn unbreakable_width(cell: &StyledNode) -> f32 {
    min_content_width(cell).max(flex_min_width(cell))
}

/// Each column's floor when the table must shrink: the widest single-column
/// cell's, as `width_of` measures it, never above the column's `max_widths`.
fn column_min_widths(
    row_cells: &[Vec<&StyledNode>],
    column_count: usize,
    max_widths: &[f32],
    width_of: impl Fn(&StyledNode) -> f32,
) -> Vec<f32> {
    let mut mins = vec![0.0_f32; column_count];
    with_intrinsic_probe(true, || {
        for cells in row_cells {
            let mut col_idx = 0usize;
            for cell in cells {
                let span = cell_colspan(cell).min(column_count.saturating_sub(col_idx));
                // span == 1 implies col_idx < column_count, so the index holds.
                if span == 1 {
                    mins[col_idx] = mins[col_idx].max(width_of(cell));
                }
                col_idx += span.max(1);
            }
        }
    });
    for (min, max) in mins.iter_mut().zip(max_widths) {
        *min = min.min(*max);
    }
    mins
}

/// How far left a table that grew by `over` starts of where its own width
/// had it, `margin_left` from its container: `auto` margins share the room.
pub(super) fn grown_table_shift(node: &StyledNode, margin_left: f32, over: f32) -> f32 {
    let share = match (is_auto(node, "margin-left"), is_auto(node, "margin-right")) {
        (true, true) => 0.5,
        (true, false) => 1.0,
        (false, _) => 0.0,
    };
    (over * share).min(margin_left).max(0.0)
}

/// Compat round 7 3a: a table narrower than its columns' max-content
/// widths used to scale every column by the same factor, so a column of
/// `white-space: nowrap` headers (Wikipedia's navbox groups) shrank below
/// its text — and once 3a stopped wrapping that text, it ran over the
/// next cell. Like CSS 2.1's auto table layout: each column keeps its
/// min-content width and the room left is shared in proportion to how
/// much more each one wants. Below the sum of the minimums the table
/// overflows at them.
fn shrink_columns(widths: &mut [f32], mins: &[f32], available: f32) {
    let total_min: f32 = mins.iter().sum();
    let total_max: f32 = widths.iter().sum();
    if total_min >= available || total_max <= total_min {
        widths.copy_from_slice(mins);
        return;
    }
    let share = (available - total_min) / (total_max - total_min);
    for (width, min) in widths.iter_mut().zip(mins) {
        *width = min + (*width - min) * share;
    }
}

/// Each cell with the columns it spans.
fn cells_and_columns<'a>(
    row_cells: &'a [Vec<&'a StyledNode>],
    column_count: usize,
) -> impl Iterator<Item = (&'a StyledNode, std::ops::Range<usize>)> {
    row_cells.iter().flat_map(move |cells| {
        let mut start = 0;
        cells.iter().map(move |cell| {
            let span = cell_colspan(cell).min(column_count - start);
            start += span;
            (*cell, start - span..start)
        })
    })
}

/// The share of `available` each column's cells ask for (`width: 30%`), all
/// of them together no more than the whole. What a cell over several columns
/// asks for beyond theirs goes to those that ask for nothing.
fn column_percents(
    row_cells: &[Vec<&StyledNode>],
    column_count: usize,
    available: f32,
    spacing: f32,
) -> Vec<Option<f32>> {
    let asked = || {
        cells_and_columns(row_cells, column_count).filter_map(|(cell, columns)| {
            let width = length_like(cell, "width").filter(|width| width.has_percent())?;
            let share = width.resolve(available) / available.max(0.01);
            Some((columns, share.max(0.0)))
        })
    };
    let mut percents = vec![None::<f32>; column_count];
    for (columns, percent) in asked().filter(|(columns, _)| columns.len() == 1) {
        let column = &mut percents[columns.start];
        *column = Some(column.map_or(percent, |other| other.max(percent)));
    }
    // By how wide their content wants to be (CSS Tables 3 §4.3).
    let content = std::cell::LazyCell::new(|| columns_max_width(row_cells, column_count, spacing));
    for (columns, percent) in asked().filter(|(columns, _)| columns.len() > 1) {
        let more = percent - percents[columns.clone()].iter().flatten().sum::<f32>();
        let without: Vec<usize> = columns.filter(|i| percents[*i].is_none()).collect();
        if more <= 0.0 || without.is_empty() {
            continue;
        }
        let total: f32 = without.iter().map(|i| content[*i]).sum();
        for i in &without {
            percents[*i] = Some(if total > 0.0 {
                more * content[*i] / total
            } else {
                more / without.len() as f32
            });
        }
    }
    let mut left = 1.0_f32;
    for percent in percents.iter_mut().flatten() {
        *percent = percent.min(left);
        left -= *percent;
    }
    percents
}

/// Which columns have a cell with a `width` of its own.
fn columns_with_a_width(row_cells: &[Vec<&StyledNode>], column_count: usize) -> Vec<bool> {
    let mut have = vec![false; column_count];
    for (cell, columns) in cells_and_columns(row_cells, column_count) {
        if columns.len() == 1 && length_like(cell, "width").is_some() {
            have[columns.start] = true;
        }
    }
    have
}

/// Gives the columns with a percentage that share of `available` and the
/// others the rest, those with a `width` of their own no more than it where
/// there are more (CSS Tables 3 §4.5). None gets less than its `mins`.
fn share_by_percents(
    widths: &mut [f32],
    mins: &[f32],
    percents: &[Option<f32>],
    own_width: &[bool],
    available: f32,
) {
    let pick = |wanted: &dyn Fn(usize) -> bool| -> Vec<usize> {
        (0..percents.len()).filter(|i| wanted(*i)).collect()
    };
    let of = |values: &[f32], columns: &[usize]| columns.iter().map(|i| values[*i]).sum::<f32>();
    let shrink = |widths: &mut [f32], columns: &[usize], room: f32| {
        if of(widths, columns) > room {
            let mut picked: Vec<f32> = columns.iter().map(|i| widths[*i]).collect();
            let mins: Vec<f32> = columns.iter().map(|i| mins[*i]).collect();
            shrink_columns(&mut picked, &mins, room);
            for (i, width) in columns.iter().zip(picked) {
                widths[*i] = width;
            }
        }
    };
    let with_percent = pick(&|i| percents[i].is_some());
    let others = pick(&|i| percents[i].is_none());
    for i in &with_percent {
        widths[*i] = (percents[*i].unwrap_or(0.0) * available).max(mins[*i]);
    }
    shrink(widths, &with_percent, available - of(mins, &others));
    let room = available - of(widths, &with_percent);
    shrink(widths, &others, room);
    // The rest goes to the columns that say nothing, else to those of a
    // width, by what they have — else to all, by what they asked for.
    let mut growing = pick(&|i| percents[i].is_none() && !own_width[i]);
    if growing.is_empty() {
        growing = others;
    }
    let mut weights = widths.to_vec();
    if growing.is_empty() {
        growing = with_percent;
        weights = percents.iter().map(|p| p.unwrap_or(0.0)).collect();
    }
    let left = available - widths.iter().sum::<f32>();
    widen_by(widths, &growing, &weights, left);
}

/// Shares `left` out among the columns `growing`, by their `weights`.
fn widen_by(widths: &mut [f32], growing: &[usize], weights: &[f32], left: f32) {
    if left <= 0.0 {
        return;
    }
    let total: f32 = growing.iter().map(|i| weights[*i]).sum();
    for i in growing {
        widths[*i] += if total > 0.0 {
            left * weights[*i] / total
        } else {
            left / growing.len() as f32
        };
    }
}

/// How wide the content of each column wants to be, or the `width` in px of
/// its cells makes it, whatever percentage they ask for.
fn columns_max_width(
    row_cells: &[Vec<&StyledNode>],
    column_count: usize,
    spacing: f32,
) -> Vec<f32> {
    let width_of = |cell: &StyledNode| {
        with_intrinsic_probe(true, || {
            // (Its own width holds its longest word.)
            let measure = || super::Rect {
                width: super::min_content::outer_max(cell).max(word_width(cell)),
                ..Default::default()
            };
            memoized_size(cell, 0.0, SizeKind::MaxContent, measure).width
        })
    };
    let mut widths = vec![0.0_f32; column_count];
    let cells = || cells_and_columns(row_cells, column_count);
    for (cell, columns) in cells().filter(|(_, columns)| columns.len() == 1) {
        widths[columns.start] = widths[columns.start].max(width_of(cell));
    }
    for (cell, columns) in cells().filter(|(_, columns)| columns.len() > 1) {
        let inner = (columns.len() - 1) as f32 * spacing;
        let lacks = width_of(cell) - inner - widths[columns.clone()].iter().sum::<f32>();
        let each = lacks.max(0.0) / columns.len() as f32;
        widths[columns].iter_mut().for_each(|width| *width += each);
    }
    widths
}

/// The max-content width of `node`, whose widest line is `lines` wide: with
/// the gaps between the columns of a table. One with widths of its cells is as
/// wide as the widest cell of each column, as it is laid out.
pub(super) fn max_width(node: &StyledNode, lines: f32) -> f32 {
    if !is_table_container(node) {
        return lines;
    }
    let rows = collect_rows(&node.children);
    let row_cells: Vec<Vec<&StyledNode>> = rows
        .iter()
        .map(|row| collect_cells(&row.children))
        .collect();
    let spans = |cells: &Vec<&StyledNode>| cells.iter().map(|cell| cell_colspan(cell)).sum();
    let count: usize = row_cells.iter().map(spans).max().unwrap_or(0);
    let has_width = |cell: &&StyledNode| length_like(cell, "width").is_some();
    if is_fixed(node) || !row_cells.iter().flatten().any(has_width) {
        return lines + column_gaps(node);
    }
    let spacing = length_value(node, "border-spacing", 0.0).unwrap_or(0.0);
    let columns = columns_max_width(&row_cells, count, spacing);
    columns.iter().sum::<f32>() + (count as f32 + 1.0) * spacing
}

/// Widens the columns narrower than their `floors` to them, with what the
/// others have above theirs — those that aren't too narrow keep their
/// proportions. `false`, and nothing changes, where that isn't enough.
fn keep_floors(widths: &mut [f32], floors: &[f32]) -> bool {
    let columns = || widths.iter().zip(floors);
    let missing: f32 = columns().map(|(w, floor)| (floor - w).max(0.0)).sum();
    let spare: f32 = columns().map(|(w, floor)| (w - floor).max(0.0)).sum();
    // (A box shrunk to the table has just that room, but for a rounding.)
    if missing > spare + 0.01 {
        return false;
    }
    if missing > 0.0 {
        let left = (1.0 - missing / spare.max(missing)).max(0.0);
        for (width, floor) in widths.iter_mut().zip(floors) {
            *width = floor + (*width - floor).max(0.0) * left;
        }
    }
    true
}

/// Widens the columns that a cell spans where they are narrower together
/// than its longest word, with what the others have above their `floors`:
/// first those that are narrower than `wanted`, by how much. Not where that
/// would leave another such cell too narrow.
fn widen_for_spans(
    widths: &mut [f32],
    floors: &[f32],
    wanted: &[f32],
    row_cells: &[Vec<&StyledNode>],
    spacing: f32,
) {
    let mut spans = Vec::new();
    for cells in row_cells {
        let mut start = 0usize;
        for cell in cells {
            let span = cell_colspan(cell).min(widths.len().saturating_sub(start));
            if span > 1 && span < widths.len() {
                let inner = (span - 1) as f32 * spacing;
                let needed = with_intrinsic_probe(true, || spanning_width(cell)) - inner;
                spans.push((start..start + span, needed));
            }
            start += span.max(1);
        }
    }
    let mut floors = floors.to_vec();
    for (columns, needed) in &spans {
        let missing = needed - widths[columns.clone()].iter().sum::<f32>();
        if missing <= 0.0 {
            continue;
        }
        let more = |i: usize| (wanted[i] - widths[i]).max(0.0);
        let all_more: f32 = columns.clone().map(more).sum();
        let first = missing.min(all_more);
        let mut widened = floors.clone();
        for i in columns.clone() {
            let share = if all_more > 0.0 {
                first * more(i) / all_more
            } else {
                0.0
            };
            widened[i] = widths[i] + share + (missing - first) / columns.len() as f32;
        }
        let mut result = widths.to_vec();
        let fits = keep_floors(&mut result, &widened)
            && spans.iter().all(|(other, needed)| {
                let of = |widths: &[f32]| widths[other.clone()].iter().sum::<f32>();
                of(&result) + 0.01 >= needed.min(of(widths))
            });
        if fits {
            widths.copy_from_slice(&result);
            floors = widened;
        }
    }
}

/// The narrowest `node` can be laid out without its content overflowing,
/// counting only what can't break: `white-space: nowrap` / `pre` text (a
/// whole line of it), replaced elements and form controls, boxes with a
/// fixed width. Wrappable text counts as 0 — its longest word is
/// [`word_width`]'s. Called inside an intrinsic probe, so
/// `%` widths and edges are 0.
fn min_content_width(node: &StyledNode) -> f32 {
    if is_display_none(node) || is_out_of_flow(node) {
        return 0.0;
    }
    match &node.node_type {
        NodeType::Text(text) => {
            if text_never_wraps(node) {
                measure_inline_text(node, &collapsed_text(node, text))
            } else {
                0.0
            }
        }
        NodeType::Element(_) => {
            let margin = edge_sizes(node, "margin", 0.0);
            let padding = edge_sizes(node, "padding", 0.0);
            let border = edge_sizes(node, "border", 0.0);
            let edges = margin.left
                + margin.right
                + padding.left
                + padding.right
                + border.left
                + border.right;
            if super::min_content::gives_way(node) {
                return 0.0;
            }
            let fixed = content_width_value(node, "width", 0.0)
                .or_else(|| super::min_content::natural_width(node))
                .or_else(|| intrinsic_width(node));
            let inner = match fixed {
                Some(width) => width,
                // Lines that can't break are as wide as they are together.
                None if text_never_wraps(node) => super::min_content::content_min(node),
                None => node
                    .children
                    .iter()
                    .map(min_content_width)
                    .fold(0.0, f32::max),
            };
            (super::min_content::limited(node, inner) + edges).max(0.0)
        }
        NodeType::Comment(_) | NodeType::DocumentFragment => 0.0,
    }
}

/// What the flex boxes in `node` need: their items don't get narrower than
/// their longest words (`min_content`), so a column that did would leave
/// them over the next one. 0 without one. Not `node`'s own `width`: a cell
/// is no narrower than its content.
fn flex_min_width(node: &StyledNode) -> f32 {
    if is_display_none(node) || is_out_of_flow(node) || node.children.is_empty() {
        return 0.0;
    }
    let content = if super::flex::is_flex_container(node) {
        super::min_content::flex_on_a_line_min(node)
            .unwrap_or_else(|| super::min_content::content_min(node))
    } else {
        let has_width = |node| content_width_value(node, "width", 0.0).is_some();
        let children = node.children.iter().filter(|child| !has_width(child));
        children.map(flex_min_width).fold(0.0, f32::max)
    };
    if content <= 0.0 {
        return 0.0;
    }
    let edges = ["margin", "border", "padding"].map(|name| edge_sizes(node, name, 0.0));
    let edges = edges.iter().map(|edge| edge.left + edge.right).sum::<f32>();
    (super::min_content::limited(node, content) + edges).max(0.0)
}

/// The `border-spacing` around and between the columns of a table, which its
/// width has room for; 0 of anything else.
fn column_gaps(node: &StyledNode) -> f32 {
    if !is_table_container(node) {
        return 0.0;
    }
    let spacing = length_value(node, "border-spacing", 0.0).unwrap_or(0.0);
    let columns = collect_rows(&node.children)
        .iter()
        .map(|row| {
            collect_cells(&row.children)
                .into_iter()
                .map(cell_colspan)
                .sum::<usize>()
        })
        .max()
        .unwrap_or(0);
    if columns == 0 {
        return 0.0;
    }
    (columns as f32 + 1.0) * spacing
}

/// Whether [`table_min_width`] has the least width of `node`: a table with no
/// row in it (`display: table` around text, or around just a cell) is measured
/// as a block. (It isn't drawn: the rows CSS 2.1 §17.2.1 puts around those are
/// not made yet.)
pub(super) fn has_rows(node: &StyledNode) -> bool {
    is_fixed(node) || !collect_rows(&node.children).is_empty()
}

/// The narrowest a table's content gets: its columns at their longest words
/// and the gaps around them. Nothing where its own width sizes them.
pub(super) fn table_min_width(node: &StyledNode) -> f32 {
    if is_fixed(node) {
        return 0.0;
    }
    let rows = collect_rows(&node.children);
    let row_cells: Vec<Vec<&StyledNode>> = rows
        .iter()
        .map(|row| collect_cells(&row.children))
        .collect();
    let spans = |cells: &Vec<&StyledNode>| cells.iter().map(|cell| cell_colspan(cell)).sum();
    let count: usize = row_cells.iter().map(spans).max().unwrap_or(0);
    if count == 0 {
        return 0.0;
    }
    let unlimited = vec![f32::INFINITY; count];
    let mut columns = column_min_widths(&row_cells, count, &unlimited, content_width_of_words);
    let spacing = length_value(node, "border-spacing", 0.0).unwrap_or(0.0);
    cover_spans(&mut columns, &vec![0.0; count], &row_cells, spacing);
    columns.iter().sum::<f32>() + (count as f32 + 1.0) * spacing
}

fn measure_cell_max_width(cell: &StyledNode) -> f32 {
    // Run the cell through the inline-block path with effectively unbounded
    // available width. Whatever outer width comes back is what the cell
    // would *want* if no column constraint applied — that becomes the
    // cell's contribution to the column's max-content width. The probe
    // box is thrown away; the real layout in Pass E builds a fresh box at
    // the resolved cell width. Once in a layout pass: the probe measures the
    // cells of a table in this one too, and so does its real layout, so a
    // table 25 deep was measured 2^25 times.
    memoized_size(cell, MAX_PROBE_WIDTH, SizeKind::CellMaxContent, || {
        let _t = std::time::Instant::now();
        let probe = layout_inline_block_node(cell, 0.0, 0.0, MAX_PROBE_WIDTH);
        MEASURE_CELL_CALLS.with(|c| c.set(c.get() + 1));
        MEASURE_CELL_NANOS.with(|n| n.set(n.get() + _t.elapsed().as_nanos() as u64));
        outer_rect(&probe)
    })
    .width
}

fn layout_table_cell(cell: &StyledNode, x: f32, y: f32, cell_outer_width: f32) -> LayoutBox {
    let _t = std::time::Instant::now();
    LAYOUT_CELL_CALLS.with(|c| c.set(c.get() + 1));
    // Defer the NANOS update until the function returns; the early-return
    // path doesn't exist today, but using a guard keeps the metric honest
    // if one is added later. (We just sample at the bottom for now.)
    // The column has already decided this cell's outer width — author CSS
    // on the cell's `width` was a hint that fed column sizing in Pass C,
    // not a binding constraint here. Margins / borders / padding stay as
    // declared, and whatever space remains becomes the content width.
    let margin = edge_sizes(cell, "margin", cell_outer_width);
    let padding = edge_sizes(cell, "padding", cell_outer_width);
    let border = edge_sizes(cell, "border", cell_outer_width);
    let horizontal_non_content =
        margin.left + margin.right + border.left + border.right + padding.left + padding.right;
    let content_width = (cell_outer_width - horizontal_non_content).max(0.0);
    // A cell is a block container with a formatting context of its own
    // (CSS 2.1 §17.5.3), as an inline-block is: the same content layout at
    // the column's width. Its children used to be laid out one by one, a
    // text node beside a `<b>` on a line of its own and floats stacked.
    let result = layout_flex_item_at_width(cell, x, y, cell_outer_width, content_width);
    LAYOUT_CELL_NANOS.with(|n| n.set(n.get() + _t.elapsed().as_nanos() as u64));
    result
}

fn grow_cell_to_row_height(cell_box: &mut LayoutBox, row_outer_height: f32) {
    // Pad the cell's content height so its outer height matches the
    // tallest cell in the row. Only grow — never shrink — so a cell that
    // already exceeds row_outer_height (shouldn't happen given the way
    // row_outer_height is computed, but cheap to defend against) keeps
    // its true height.
    let outer_h = outer_rect(cell_box).height;
    if outer_h >= row_outer_height {
        return;
    }
    cell_box.dimensions.content.height += row_outer_height - outer_h;
}

#[cfg(test)]
mod tests {
    use crate::layout::{LayoutBox, box_styled_node, layout_tree};
    use crate::{css, html, style};

    /// The cells of the one table in `layout`, in order.
    fn cells(layout: &LayoutBox) -> Vec<&LayoutBox> {
        let is_cell = |it: &LayoutBox| box_styled_node(it).is_some_and(super::is_table_cell);
        let inside = layout.children.iter();
        inside
            .flat_map(|it| if is_cell(it) { vec![it] } else { cells(it) })
            .collect()
    }

    fn styled_root(html_source: &str, css_source: &str) -> style::StyledNode {
        let document = html::parse(html_source).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(css_source).unwrap();
        style::style_tree(&document, root, &[stylesheet])
    }

    #[test]
    fn places_cells_side_by_side_in_a_single_row() {
        // Two cells with image content of distinct widths drive distinct
        // column widths. With border-spacing 0 and zero padding, the
        // second cell's outer left edge sits exactly where the first
        // cell's outer right edge ended.
        let styled = styled_root(
            r#"<table><tr><td><img width="40" height="20"></td><td><img width="80" height="20"></td></tr></table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        assert_eq!(cells(&layout).len(), 2);
        let cell0 = cells(&layout)[0];
        let cell1 = cells(&layout)[1];
        assert_eq!(cell0.dimensions.content.width, 40.0);
        assert_eq!(cell1.dimensions.content.width, 80.0);
        assert_eq!(cell0.dimensions.content.y, cell1.dimensions.content.y);
        assert_eq!(
            cell1.dimensions.content.x,
            cell0.dimensions.content.x + 40.0
        );
    }

    #[test]
    fn aligns_cells_in_the_same_column_across_rows() {
        // Column 0 width is max(60, 20) = 60; column 1 width is
        // max(40, 100) = 100. Same-column cells must share x and width
        // — that is the entire point of having a table layout instead of
        // independent block-flow rows.
        let styled = styled_root(
            r#"<table>
                <tr><td><img width="60" height="20"></td><td><img width="40" height="20"></td></tr>
                <tr><td><img width="20" height="20"></td><td><img width="100" height="20"></td></tr>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        assert_eq!(cells(&layout).len(), 4);
        let row0_col0 = cells(&layout)[0];
        let row0_col1 = cells(&layout)[1];
        let row1_col0 = cells(&layout)[2];
        let row1_col1 = cells(&layout)[3];
        assert_eq!(row0_col0.dimensions.content.width, 60.0);
        assert_eq!(row1_col0.dimensions.content.width, 60.0);
        assert_eq!(row0_col1.dimensions.content.width, 100.0);
        assert_eq!(row1_col1.dimensions.content.width, 100.0);
        assert_eq!(
            row0_col0.dimensions.content.x,
            row1_col0.dimensions.content.x
        );
        assert_eq!(
            row0_col1.dimensions.content.x,
            row1_col1.dimensions.content.x
        );
        assert!(row1_col0.dimensions.content.y > row0_col0.dimensions.content.y);
    }

    #[test]
    fn flattens_tbody_rows_into_the_table_directly() {
        // <tbody>'s only job at layout time is to hold its rows, which are
        // rows of the table. Without that
        // transparency, the table would see one "row" (the tbody) with
        // no cells and bail out at column_count == 0.
        let styled = styled_root(
            r#"<table>
                <tbody>
                    <tr><td><img width="30" height="20"></td></tr>
                    <tr><td><img width="50" height="20"></td></tr>
                </tbody>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        assert_eq!(cells(&layout).len(), 2);
        // Column max is 50, so both cells share that width.
        assert_eq!(cells(&layout)[0].dimensions.content.width, 50.0);
        assert_eq!(cells(&layout)[1].dimensions.content.width, 50.0);
    }

    #[test]
    fn merges_thead_and_tbody_rows_in_document_order() {
        // <thead> and <tbody> are both row groups, both transparent.
        // Their <tr> children land in the table's row sequence in
        // document order, which means thead rows appear before tbody
        // rows. Column max-content sees every cell across all groups.
        let styled = styled_root(
            r#"<table>
                <thead><tr><td><img width="20" height="20"></td></tr></thead>
                <tbody>
                    <tr><td><img width="40" height="20"></td></tr>
                    <tr><td><img width="60" height="20"></td></tr>
                </tbody>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        assert_eq!(cells(&layout).len(), 3);
        // Column 0 max-content = max(20, 40, 60) = 60.
        for cell in cells(&layout) {
            assert_eq!(cell.dimensions.content.width, 60.0);
        }
    }

    #[test]
    fn applies_border_spacing_around_and_between_cells() {
        // cellspacing=10 (presentational hint → border-spacing: 10px)
        // adds 10 px gap before the first cell, between adjacent cells,
        // and after the last cell. The test verifies the first two; the
        // trailing edge spacing is implicit in the table's content
        // height/width but not asserted here.
        let styled = styled_root(
            r#"<table cellspacing="10"><tr><td><img width="40" height="20"></td><td><img width="40" height="20"></td></tr></table>"#,
            r#"td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        let table_x = layout.dimensions.content.x;
        let cell0 = cells(&layout)[0];
        let cell1 = cells(&layout)[1];
        assert_eq!(cell0.dimensions.content.x, table_x + 10.0);
        assert_eq!(
            cell1.dimensions.content.x,
            cell0.dimensions.content.x + 40.0 + 10.0
        );
    }

    #[test]
    fn grows_short_cells_to_match_the_tallest_cell_in_the_row() {
        // The tallest cell drives the row height, and every other cell
        // in that row gets its content height grown to match. Without
        // this, per-cell backgrounds and borders would paint as ragged
        // strips inside what should be a uniform row.
        let styled = styled_root(
            r#"<table><tr><td><img width="40" height="100"></td><td><img width="40" height="20"></td></tr></table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        let cell0 = cells(&layout)[0];
        let cell1 = cells(&layout)[1];
        // Cell 0 already at 100 (its image height); cell 1 grew from 20
        // to 100. Both should report the same content height.
        assert_eq!(cell0.dimensions.content.height, 100.0);
        assert_eq!(cell1.dimensions.content.height, 100.0);
    }

    #[test]
    fn absurd_colspan_is_clamped_like_html_says() {
        // HTML clamps colspan to 1000. Unclamped, `usize::MAX` overflowed
        // the column-count sum / the column table allocation and panicked.
        let styled = styled_root(
            r#"<table><tr><td colspan="18446744073709551615">a</td><td colspan="99999">b</td></tr></table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        assert_eq!(cells(&layout).len(), 2);
        for cell in cells(&layout) {
            assert!(cell.dimensions.content.width.is_finite());
            assert!(cell.dimensions.content.x.is_finite());
        }
    }

    #[test]
    fn colspan_lets_a_cell_span_multiple_columns() {
        // Spanning row: a single `colspan="2"` cell should span the full
        // width of two columns plus the border-spacing between them.
        // Reference row: two single-column cells set the column widths
        // (60 and 40). The spanning cell's outer width = 60 + 40 = 100
        // when border-spacing is zero.
        let styled = styled_root(
            r#"<table>
                <tr><td><img width="60" height="20"></td><td><img width="40" height="20"></td></tr>
                <tr><td colspan="2"><img width="20" height="20"></td></tr>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        // 3 cells laid out: row0 col0, row0 col1, row1 colspan-2.
        assert_eq!(cells(&layout).len(), 3);
        let row0_col0 = cells(&layout)[0];
        let row0_col1 = cells(&layout)[1];
        let span_cell = cells(&layout)[2];
        assert_eq!(row0_col0.dimensions.content.width, 60.0);
        assert_eq!(row0_col1.dimensions.content.width, 40.0);
        // Spanning cell occupies columns 0..2, so its outer width is the
        // sum (no inner border-spacing because spacing is 0).
        assert_eq!(span_cell.dimensions.content.width, 100.0);
        // It also starts at the same x as column 0.
        assert_eq!(
            span_cell.dimensions.content.x,
            row0_col0.dimensions.content.x
        );
    }

    #[test]
    fn colspan_only_rows_still_size_their_columns() {
        // Wikipedia's navbox: the outer table's rows hold only
        // `colspan="2"` cells. Columns were sized from single-column cells
        // alone, so every column — and every cell — came out 0px wide.
        let styled = styled_root(
            r#"<div><table>
                <tr><th colspan="2">Web browsers</th></tr>
                <tr><td colspan="2"><img width="120" height="20"></td></tr>
            </table></div>"#,
            r#"div { width: 600px; } table { width: 100%; border-spacing: 0; } td, th { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 800.0);
        let table = &layout.children[0];
        assert_eq!(cells(table).len(), 2);
        for cell in cells(table) {
            assert_eq!(cell.dimensions.content.width, 600.0, "{cell:?}");
        }
    }

    #[test]
    fn a_wide_colspan_cell_widens_the_columns_it_spans() {
        // An auto-width table: the spanning cell (200px) is wider than the
        // two columns it spans (60 + 40), so they grow by the difference,
        // split evenly.
        let styled = styled_root(
            r#"<table>
                <tr><td><img width="60" height="20"></td><td><img width="40" height="20"></td></tr>
                <tr><td colspan="2"><img width="200" height="20"></td></tr>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 800.0);
        assert_eq!(cells(&layout)[0].dimensions.content.width, 110.0);
        assert_eq!(cells(&layout)[1].dimensions.content.width, 90.0);
        assert_eq!(cells(&layout)[2].dimensions.content.width, 200.0);
    }

    #[test]
    fn colspan_aligns_subsequent_cells_to_the_right_column() {
        // HN's subtext row pattern: a `colspan="2"` placeholder eats up
        // the rank + vote-arrow columns so the subtext cell lands in
        // column 2 directly under the title cell. Without colspan
        // support, the subtext cell would slide left into column 1 and
        // never align with the title column above it.
        let styled = styled_root(
            r#"<table>
                <tr><td><img width="20" height="20"></td><td><img width="20" height="20"></td><td><img width="80" height="20"></td></tr>
                <tr><td colspan="2"></td><td><img width="80" height="20"></td></tr>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        // 4 cells: row0 has 3, row1 has 2 (the colspan-2 + the subtext).
        assert_eq!(cells(&layout).len(), 5);
        let row0_col2 = cells(&layout)[2];
        let row1_subtext = cells(&layout)[4];
        // Title and subtext share the same column-2 x-coordinate.
        assert_eq!(
            row1_subtext.dimensions.content.x, row0_col2.dimensions.content.x,
            "subtext must align with title column under its colspan-2 placeholder"
        );
        assert_eq!(row1_subtext.dimensions.content.width, 80.0);
    }

    #[test]
    fn colspan_includes_inner_border_spacing_in_the_spanned_width() {
        // With non-zero border-spacing, a `colspan="2"` cell spans the
        // two columns AND the gap between them. So if both columns are
        // 40 wide and spacing is 10, the spanning cell's outer width
        // is 40 + 10 + 40 = 90.
        let styled = styled_root(
            r#"<table cellspacing="10">
                <tr><td><img width="40" height="20"></td><td><img width="40" height="20"></td></tr>
                <tr><td colspan="2"><img width="20" height="20"></td></tr>
            </table>"#,
            r#"td { padding: 0; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        let span_cell = cells(&layout)[2];
        assert_eq!(span_cell.dimensions.content.width, 90.0);
    }

    #[test]
    fn drops_hidden_rows_and_cells_from_the_layout_tree() {
        // display:none is honoured at row and cell granularity. A hidden
        // row never reaches the cell harvest step, so it doesn't push
        // following rows down or contribute to column width measurement.
        let styled = styled_root(
            r#"<table>
                <tr><td><img width="30" height="20"></td><td><img width="30" height="20"></td></tr>
                <tr class="hidden"><td><img width="500" height="20"></td><td><img width="500" height="20"></td></tr>
                <tr><td><img width="40" height="20"></td><td><img width="40" height="20"></td></tr>
            </table>"#,
            r#"table { border-spacing: 0; } td { padding: 0; } .hidden { display: none; }"#,
        );
        let layout = layout_tree(&styled, 400.0);
        // Two visible rows × two columns = 4 cells. The hidden row's
        // 500px cells should not influence column widths.
        assert_eq!(cells(&layout).len(), 4);
        for cell in cells(&layout) {
            // Column max-content (across visible rows only) is 40, not 500.
            assert_eq!(cell.dimensions.content.width, 40.0);
        }
    }

    fn cell_children(html_source: &str, css_source: &str) -> (f32, Vec<(f32, f32)>) {
        let layout = layout_tree(&styled_root(html_source, css_source), 400.0);
        fn cell(b: &crate::layout::LayoutBox) -> Option<&crate::layout::LayoutBox> {
            if crate::layout::box_styled_node(b).is_some_and(super::is_table_cell) {
                return Some(b);
            }
            b.children.iter().find_map(cell)
        }
        let cell = cell(&layout).expect("a cell");
        let corners = cell
            .children
            .iter()
            .map(|b| (b.dimensions.content.x, b.dimensions.content.y))
            .collect();
        (cell.dimensions.content.height, corners)
    }

    #[test]
    fn a_cells_inline_content_shares_its_lines() {
        // Text and a `<b>` were laid out one by one, each on its own line.
        let (height, corners) = cell_children(
            "<table><tr><td>ab<b>cd</b>ef</td></tr></table>",
            "table { display: table; width: 200px; border-spacing: 0 } tr { display: table-row } \
             td { display: table-cell; line-height: 20px }",
        );
        assert_eq!(height, 20.0);
        assert_eq!(corners, [(0.0, 0.0), (24.0, 0.0), (48.0, 0.0)]);
    }

    #[test]
    fn a_cell_holds_its_floats_and_its_blocks_run_beside_them() {
        let (height, corners) = cell_children(
            r#"<table><tr><td><i class="f"></i><div class="own"></div></td></tr></table>"#,
            "table { display: table; width: 200px; border-spacing: 0 } tr { display: table-row } \
             td { display: table-cell } .f { float: left; width: 50px; height: 40px } \
             .own { overflow: hidden; height: 10px }",
        );
        assert_eq!(height, 40.0);
        assert_eq!(corners, [(0.0, 0.0), (50.0, 0.0)]);
    }

    #[test]
    fn a_cell_takes_no_height_from_an_aspect_ratio() {
        let (height, _) = cell_children(
            r#"<table><tr><td><div class="own"></div></td></tr></table>"#,
            "table { display: table; width: 200px; border-spacing: 0 } tr { display: table-row } \
             td { display: table-cell; aspect-ratio: 1 } .own { height: 20px }",
        );
        assert_eq!(height, 20.0);
    }

    #[test]
    fn rows_and_groups_are_around_their_cells() {
        let styled = styled_root(
            r#"<table><thead><tr><th class="c"></th></tr></thead>
               <tr id="b"><td class="c"></td><td class="c"></td></tr>
               <tr id="d"><td class="c tall"></td></tr></table>"#,
            "table { border-spacing: 2px } .c { width: 50px; height: 20px }
             .tall { height: 30px }",
        );
        let layout = layout_tree(&styled, 400.0);
        fn rects(it: &LayoutBox, out: &mut Vec<(String, [f32; 4])>) {
            if let Some(node) = box_styled_node(it)
                && let crate::dom::NodeType::Element(element) = &node.node_type
                && super::is_row_or_group(node)
            {
                let r = it.dimensions.border_box();
                out.push((element.tag_name.clone(), [r.x, r.y, r.width, r.height]));
            }
            it.children.iter().for_each(|child| rects(child, out));
        }
        let mut found = Vec::new();
        rects(&layout, &mut found);
        let at = |tag: &str, y, height| (tag.to_string(), [2.0, y, 102.0, height]);
        assert_eq!(
            found,
            [
                at("thead", 2.0, 20.0),
                at("tr", 2.0, 20.0),
                at("tbody", 24.0, 52.0),
                at("tr", 24.0, 20.0),
                at("tr", 46.0, 30.0),
            ]
        );
    }
}
