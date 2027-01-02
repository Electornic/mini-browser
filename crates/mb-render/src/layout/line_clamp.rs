// `-webkit-line-clamp` (compat round 5 4c — CSS Overflow 4's legacy rule):
// a vertical `-webkit-box` with a line count is a block container (the box
// tree maps it, `box_tree::map_webkit_box`) whose auto height stops at the
// bottom of its Nth line, with an ellipsis ending that line.
//
// Lines are counted over the box's in-flow content in document order: a
// text box is as many lines as its height holds line heights, an atomic
// inline (inline-block, inline-flex, a replaced element) is one line, plain
// blocks and inline elements are entered, and boxes with their own
// formatting context (flex / grid / table blocks), out-of-flow boxes and
// floats are not counted. Line spans that overlap are one line.
//
// Lines after the Nth are not hidden — Chrome clips them only with
// `overflow: hidden` (which every clamping page sets), through the clip
// table like any overflow.

use crate::{css::Value, dom::NodeType, style::StyledNode};

use super::box_tree::LINE_CLAMP;
use super::inline::{
    inline_line_height_px, inline_text_line_count, is_replaced, measure_inline_text,
    words_stay_whole,
};
use super::{BoxType, LayoutBox, box_styled_node, collapsed_text, has_float, is_out_of_flow};

const ELLIPSIS: char = '\u{2026}';

/// The clamp of a box laid out by layout's own block paths: its
/// `-webkit-line-clamp` (the box tree keeps the property only where it
/// applies).
pub(super) fn line_clamp(node: &StyledNode) -> Option<usize> {
    match node.value(LINE_CLAMP) {
        Some(Value::Number(n)) if *n >= 1.0 && n.is_finite() => Some((*n as usize).max(1)),
        _ => None,
    }
}

/// One counted line: its vertical span.
#[derive(Clone, Copy)]
struct Span {
    top: f32,
    bottom: f32,
}

/// A text box's place in the children: its index path and its lines.
struct TextLeaf {
    path: Vec<usize>,
    lines: Vec<Span>,
}

/// The auto content height of a box clamped to `lines` lines, given its
/// laid-out `children` and the height they need; the ellipsis goes into
/// the text ending the last line (`children` change only there).
pub(super) fn clamp(
    lines: usize,
    children: &mut [LayoutBox],
    content_x: f32,
    content_width: f32,
    content_y: f32,
    auto_height: f32,
) -> f32 {
    let mut spans = Vec::new();
    let mut leaves = Vec::new();
    let mut path = Vec::new();
    for (index, child) in children.iter().enumerate() {
        path.push(index);
        collect(child, &mut path, &mut spans, &mut leaves);
        path.pop();
    }
    let rows = merge(spans);
    if rows.len() <= lines {
        return auto_height;
    }
    let last = rows[lines - 1];
    let Some(leaf) = leaves.iter().rev().find(|leaf| {
        leaf.lines
            .iter()
            .any(|l| l.top < last.bottom - 0.5 && l.bottom > last.top + 0.5)
    }) else {
        return (last.bottom - content_y).clamp(0.0, auto_height.max(0.0));
    };
    let kept = leaf
        .lines
        .iter()
        .filter(|l| l.top < last.bottom - 0.5)
        .count()
        .max(1);
    let continues = kept < leaf.lines.len();
    let line_height = leaf
        .lines
        .first()
        .map_or(0.0, |l| (l.bottom - l.top).max(0.0));
    if let Some(text_box) = at_path(children, &leaf.path) {
        add_ellipsis(
            text_box,
            kept,
            continues,
            line_height,
            content_x + content_width,
        );
    }
    (last.bottom - content_y).clamp(0.0, auto_height.max(0.0))
}

fn at_path<'a>(children: &'a mut [LayoutBox], path: &[usize]) -> Option<&'a mut LayoutBox> {
    let (&first, rest) = path.split_first()?;
    let mut node = children.get_mut(first)?;
    for &index in rest {
        node = node.children.get_mut(index)?;
    }
    Some(node)
}

/// Overlapping spans are one line; sorted top to bottom.
fn merge(mut spans: Vec<Span>) -> Vec<Span> {
    spans.retain(|s| s.top.is_finite() && s.bottom.is_finite());
    spans.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut rows: Vec<Span> = Vec::new();
    for span in spans {
        match rows.last_mut() {
            Some(row) if span.top < row.bottom - 0.5 => row.bottom = row.bottom.max(span.bottom),
            _ => rows.push(span),
        }
    }
    rows
}

fn collect(
    layout_box: &LayoutBox,
    path: &mut Vec<usize>,
    spans: &mut Vec<Span>,
    leaves: &mut Vec<TextLeaf>,
) {
    // Generous but finite: the tree is as deep as the parser allows.
    if path.len() > crate::dom::MAX_DOM_DEPTH {
        return;
    }
    let Some(node) = box_styled_node(layout_box) else {
        // An anonymous block: its lines are its children's.
        enter(layout_box, path, spans, leaves);
        return;
    };
    if is_out_of_flow(node) || has_float(node) {
        return;
    }
    let content = layout_box.dimensions.content;
    match &node.node_type {
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => {}
        NodeType::Text(text) => {
            let line_height = inline_line_height_px(node);
            let count = if line_height > 0.0 {
                ((content.height / line_height).round() as usize).max(1)
            } else {
                1
            };
            let each = content.height / count as f32;
            let lines: Vec<Span> = (0..count)
                .map(|i| Span {
                    top: content.y + each * i as f32,
                    bottom: content.y + each * (i + 1) as f32,
                })
                .collect();
            spans.extend(lines.iter().copied());
            if !collapsed_text(node, text).trim().is_empty() {
                leaves.push(TextLeaf {
                    path: path.clone(),
                    lines,
                });
            }
        }
        NodeType::Element(_) if super::inline::is_forced_break(node) => spans.push(Span {
            top: content.y,
            bottom: content.y + content.height,
        }),
        NodeType::Element(_) => {
            let display = match node.value("display") {
                Some(Value::Keyword(k)) => k.to_ascii_lowercase(),
                _ => "inline".into(),
            };
            let atomic = is_replaced(node)
                || matches!(
                    display.as_str(),
                    "inline-block" | "inline-flex" | "inline-grid" | "inline-table"
                );
            let own_context = matches!(
                layout_box.box_type,
                BoxType::FlexNode(_) | BoxType::GridNode(_) | BoxType::TableNode(_)
            );
            if atomic {
                let outer = super::outer_rect(layout_box);
                spans.push(Span {
                    top: outer.y,
                    bottom: outer.y + outer.height,
                });
            } else if !own_context {
                enter(layout_box, path, spans, leaves);
            }
        }
    }
}

fn enter(
    layout_box: &LayoutBox,
    path: &mut Vec<usize>,
    spans: &mut Vec<Span>,
    leaves: &mut Vec<TextLeaf>,
) {
    for (index, child) in layout_box.children.iter().enumerate() {
        path.push(index);
        collect(child, path, spans, leaves);
        path.pop();
    }
}

/// End `text_box`'s text with "…": kept to `kept` lines when it runs past
/// the clamp (`continues`), else with the ellipsis after it, inside
/// `right` (the clamped box's content edge).
fn add_ellipsis(
    text_box: &mut LayoutBox,
    kept: usize,
    continues: bool,
    line_height: f32,
    right: f32,
) {
    let BoxType::BlockNode(node) = &text_box.box_type else {
        return;
    };
    let NodeType::Text(raw) = &node.node_type else {
        return;
    };
    let text: Vec<char> = collapsed_text(node, raw).chars().collect();
    let content = text_box.dimensions.content;
    // (A word wider than the box makes its text wider than that.)
    let to_the_edge = (right - content.x).max(0.0);
    let wrap = content.width.clamp(0.0, to_the_edge);
    let room = if continues { wrap } else { to_the_edge };
    let with_ellipsis = |count: usize| -> String {
        let mut s: String = text[..count].iter().collect();
        s.truncate(s.trim_end().len());
        s.push(ELLIPSIS);
        s
    };
    let fits = |candidate: &str| {
        if kept <= 1 {
            measure_inline_text(node, candidate) <= room + 0.01
        } else if !words_stay_whole(node) {
            inline_text_line_count(node, candidate, wrap) as usize <= kept
        } else {
            let starts = super::line_flow::wrap_starts(node, candidate, wrap, true);
            let last = starts
                .last()
                .map_or("", |&start| candidate[start..].trim_end());
            starts.len() < kept
                || starts.len() == kept && measure_inline_text(node, last) <= wrap + 0.01
        }
    };
    // The longest prefix that fits (a shorter one always does as well).
    let (mut low, mut high) = (0usize, text.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(&with_ellipsis(mid)) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let clipped = with_ellipsis(low);
    let width = if kept <= 1 {
        measure_inline_text(node, &clipped).min(room)
    } else {
        content.width
    };
    let mut node = node.clone();
    node.own_mut().node_type = NodeType::Text(clipped);
    text_box.box_type = BoxType::BlockNode(node);
    text_box.dimensions.content.width = width;
    if continues {
        text_box.dimensions.content.height = line_height * kept as f32;
    }
}
