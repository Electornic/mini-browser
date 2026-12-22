// Inline continuation (compat round 7 3g): line boxes that text and plain
// inline elements flow through.
//
// Until 3g every in-flow child of an inline formatting context was one
// rectangle on one line: a text node too long for the room left on the line
// dropped whole to the next line and wrapped inside its own box there, and
// whatever came after it started a new line at the left edge instead of
// after the text's last row (live smoke after 3-1: enwiki's first paragraph
// broke halfway across). Chrome fills the line first and continues on the
// last one.
//
// Here the children are flattened through plain inline elements (`<a>`,
// `<b>`, `<span>` without a size of their own) into pieces — text, atoms
// (inline-blocks, replaced elements, anything not entered), and the start /
// end of each element entered — and packed into lines; a text piece that
// doesn't fit is broken where cosmic-text would break it. The layout tree
// keeps its shape: every node still has a box in its parent's place, but a
// text node or an element that spans lines has **one box per line** (a
// fragment) — a clone of its styled node, a text fragment holding only its
// line's text. Paint, hit testing, link rects and the agent's union of a
// node's boxes need no change; `getBoundingClientRect` unions the
// fragments, `getClientRects` lists them.
//
// Not here: intrinsic-size probes (min-/max-content stay what they were —
// F1b/5f, 3d), text without the shared font system (unit tests: no line
// breaking at all, as before), `white-space` other than `normal`, and
// vertical alignment other than top-aligned line boxes (as before).

use crate::{dom::NodeType, style::StyledNode};

use super::inline::{
    is_forced_break, is_inline_node, is_splittable_inline, layout_forced_break, layout_grid_item,
    layout_inline_or_inline_block, measure_inline_text, vertical_align_shift_dy,
};
use super::{
    BoxType, Dimensions, EdgeSizes, LayoutBox, Rect, apply_relative_offset, collapsed_text,
    content_width_value, definite_height, edge_sizes, has_float, intrinsic_height, is_display_none,
    is_document_white_space, is_out_of_flow, outer_rect,
};

/// Width comparisons tolerate float noise from summing shaped advances.
const FIT_EPSILON: f32 = 0.01;

/// One line's content in document order.
#[derive(Default)]
struct Line<'a> {
    items: Vec<Item<'a>>,
    /// Sum of the items' widths (alignment slack is measured from it).
    width: f32,
}

enum Item<'a> {
    /// Laid out whole by the inline-box code: `wrap_at` is its wrap
    /// width, `own_line` an inline wider than a line that takes lines of
    /// its own (3c-2, `splits_across_lines`).
    Atom {
        node: &'a StyledNode,
        wrap_at: f32,
        own_line: bool,
    },
    /// Part of a text node: `text` is the line's part of its collapsed
    /// text (`None` = all of it, unchanged — laid out exactly as before).
    Text {
        node: &'a StyledNode,
        text: Option<String>,
        width: f32,
    },
    /// A `<br>`: takes no width, holds its line one line-height tall, and
    /// ends it ([`Packer::after_break`]).
    Break(&'a StyledNode),
    /// The start / end of an element the line boxes flow through.
    Open(&'a StyledNode, Edges),
    Close(&'a StyledNode),
}

/// Whether the line boxes flow through `node` instead of laying it out as
/// one box: a plain inline element with no size of its own, no
/// super/subscript shift (applied to a whole box), no transform, and only
/// inline-level children (an out-of-flow or floating child keeps the old
/// one-box path, where its static position is defined).
fn flows_through(node: &StyledNode, base: f32) -> bool {
    is_splittable_inline(node)
        && !node.children.is_empty()
        && content_width_value(node, "width", base).is_none()
        && definite_height(node).is_none()
        && vertical_align_shift_dy(node).is_none()
        && !matches!(node.value("transform"), Some(crate::css::Value::TransformList(ops)) if !ops.is_empty())
        && node.children.iter().all(|child| {
            is_display_none(child)
                || (!is_out_of_flow(child) && !has_float(child) && is_inline_node(child))
        })
}

/// Text the line boxes may break: `white-space: normal` (collapsible, no
/// preserved newlines), with the font system that shapes it installed.
fn breakable_text(node: &StyledNode) -> bool {
    let white_space_normal = match node.value("white-space") {
        None => true,
        Some(crate::css::Value::Keyword(kw)) => kw == "normal",
        Some(_) => false,
    };
    white_space_normal && crate::font_system::shared_font_system().is_some()
}

/// Leading white space a wrapped line drops: `normal` / `nowrap` text,
/// one row tall. Not under `pre*` — preserved spaces stay, and a `pre-line`
/// box keeps the rows its newlines give it.
fn collapsible_text(node: &StyledNode) -> bool {
    match node.value("white-space") {
        None => true,
        Some(crate::css::Value::Keyword(kw)) => kw == "normal" || kw == "nowrap",
        Some(_) => false,
    }
}

/// An element's margin, border and padding, read once per element.
type Edges = (EdgeSizes, EdgeSizes, EdgeSizes);

fn left_edges((m, b, p): &Edges) -> f32 {
    m.left + b.left + p.left
}

fn right_edges((m, b, p): &Edges) -> f32 {
    m.right + b.right + p.right
}

fn edges(node: &StyledNode, base: f32) -> Edges {
    (
        edge_sizes(node, "margin", base),
        edge_sizes(node, "border", base),
        edge_sizes(node, "padding", base),
    )
}

/// The packing pass: lines of items, by width only.
struct Packer<'a> {
    lines: Vec<Line<'a>>,
    current: Line<'a>,
    /// The current line holds something besides element starts (and
    /// text that collapsed away).
    has_content: bool,
    /// The last thing on the current line is collapsible white space: a
    /// collapsible space starting the next text collapses into it (CSS
    /// Text 3 §4.1.1 — collapsing runs across inline element boundaries).
    trailing_space: bool,
    /// The current line holds a `<br>`: whatever comes next starts a new
    /// line — except an element's edges and white space that collapses away
    /// (`<b>a<br></b> <i> </i>` makes no second line).
    after_break: bool,
    width: f32,
    indent: f32,
}

impl<'a> Packer<'a> {
    fn room(&self) -> f32 {
        self.width - self.current.width
    }

    fn push(&mut self, item: Item<'a>, width: f32) {
        match &item {
            // An element's start or end is not content: a space before it
            // still collapses with one after it (§4.1.1), and a line that
            // holds only element edges so far still starts at the next
            // text (§4.1.2 ignores inline box boundaries).
            Item::Open(..) | Item::Close(..) | Item::Break(_) => {}
            // Text that collapsed to nothing is not content: the line
            // still starts after it (§4.1.2 removes spaces at its start).
            Item::Text { text: Some(t), .. } if t.is_empty() => {}
            Item::Text { node, text, .. } => {
                self.has_content = true;
                self.trailing_space = collapsible_text(node)
                    && match text {
                        Some(t) => t.ends_with(' '),
                        None => match &node.node_type {
                            NodeType::Text(raw) => raw.ends_with(is_document_white_space),
                            _ => false,
                        },
                    };
            }
            _ => {
                self.has_content = true;
                self.trailing_space = false;
            }
        }
        self.current.items.push(item);
        self.current.width += width;
    }

    /// Ends the current line. Element starts at its end move to the next
    /// line with what follows them (no break between `<a>` and its text) —
    /// after a `<br>` with the white space that collapsed away in them.
    fn break_line(&mut self) {
        let mut carried = Vec::new();
        let mut carried_width = 0.0;
        while let Some(last) = self.current.items.pop() {
            let w = match &last {
                Item::Open(_, edges) => left_edges(edges),
                Item::Text { text: Some(t), .. } if self.after_break && t.is_empty() => 0.0,
                _ => {
                    self.current.items.push(last);
                    break;
                }
            };
            self.current.width -= w;
            carried_width += w;
            carried.push(last);
        }
        carried.reverse();
        trim_line_end(&mut self.current);
        let done = std::mem::replace(
            &mut self.current,
            Line {
                items: carried,
                width: carried_width,
            },
        );
        if !done.items.is_empty() {
            self.lines.push(done);
        }
        self.has_content = false;
        self.trailing_space = false;
        self.after_break = false;
    }

    /// Starts a new line if a `<br>` ended this one.
    fn take_break(&mut self) {
        if self.after_break {
            self.break_line();
        }
    }

    /// The current line has nothing on it yet — the first line too (CSS
    /// Text 3 §4.1.2: collapsible spaces at the start of a line are
    /// removed, whichever inline element they are in): its leading white
    /// space collapses away.
    fn at_line_start(&self) -> bool {
        !self.has_content
    }

    /// `text` without the collapsible white space it starts with when that
    /// space collapses away: at the start of a line, or after a space that
    /// ended the text before it on this line.
    fn drop_collapsed_start(&self, node: &StyledNode, text: &str) -> Option<String> {
        if !collapsible_text(node) || !text.starts_with(' ') {
            return None;
        }
        if self.at_line_start() {
            Some(text.trim_start_matches(' ').to_string())
        } else if self.trailing_space {
            Some(text[1..].to_string())
        } else {
            None
        }
    }

    fn piece(&mut self, node: &'a StyledNode) {
        if is_display_none(node) {
            return;
        }
        if let NodeType::Text(raw) = &node.node_type {
            self.text(node, raw);
            return;
        }
        if is_forced_break(node) {
            self.take_break();
            self.push(Item::Break(node), 0.0);
            self.after_break = true;
            return;
        }
        if flows_through(node, self.width) {
            let edges = edges(node, self.width);
            self.push(Item::Open(node, edges), left_edges(&edges));
            for child in &node.children {
                self.piece(child);
            }
            self.push(Item::Close(node), right_edges(&edges));
            return;
        }
        self.take_break();
        self.atom(node);
    }

    fn atom(&mut self, node: &'a StyledNode) {
        let w = super::inline::inline_total_size(node, self.width).width;
        if super::inline::splits_across_lines(node, w, self.width) {
            if self.has_content || !self.current.items.is_empty() {
                self.break_line();
            }
            self.push(
                Item::Atom {
                    node,
                    wrap_at: self.width,
                    own_line: true,
                },
                self.width,
            );
            self.break_line();
            return;
        }
        if self.has_content && self.current.width + w > self.width {
            self.break_line();
        }
        self.push(
            Item::Atom {
                node,
                wrap_at: self.width,
                own_line: false,
            },
            w,
        );
    }

    fn text(&mut self, node: &'a StyledNode, raw: &str) {
        let full = collapsed_text(node, raw);
        if self.after_break {
            if collapsible_text(node) && full.trim_start_matches(' ').is_empty() {
                // It would start the new line, so it collapses away: no
                // line for it.
                return self.push_text(node, Some(String::new()), 0.0);
            }
            self.break_line();
        }
        if !breakable_text(node) {
            return self.unbreakable_text(node, full);
        }
        let mut text = full;
        let mut whole = true;
        loop {
            if let Some(trimmed) = self.drop_collapsed_start(node, &text) {
                text = trimmed;
                whole = false;
            }
            if text.is_empty() {
                return self.push_text(node, (!whole).then_some(text), 0.0);
            }
            let w = measure_inline_text(node, &text);
            let room = self.room();
            if w <= room + FIT_EPSILON {
                return self.push_text(node, (!whole).then_some(text), w);
            }
            if !self.has_content && room >= self.width - FIT_EPSILON {
                return self.wrap_from_line_start(node, text, whole);
            }
            // Mid-line: the words that fit the room left, then the rest
            // on fresh lines.
            let (head, rest) = first_line(node, &text, room);
            let head_w = measure_inline_text(node, head);
            match (head, rest) {
                (head, rest) if !head.is_empty() && head_w <= room + FIT_EPSILON => {
                    let rest = rest.trim_start().to_string();
                    self.push_text(node, Some(head.to_string()), head_w);
                    if rest.is_empty() {
                        return;
                    }
                    self.break_line();
                    text = rest;
                    whole = false;
                }
                _ if self.has_content => {
                    // Not even its first word fits: it starts the next line.
                    self.break_line();
                }
                // A start-of-paragraph line shortened by `text-indent`.
                _ => return self.wrap_from_line_start(node, text, whole),
            }
        }
    }

    /// `text` from an empty line: cosmic-text's own rows at the line width
    /// (`WordOrGlyph` — a word wider than the line breaks inside, as paint
    /// broke it before), the last row left open for what follows.
    fn wrap_from_line_start(&mut self, node: &'a StyledNode, text: String, whole: bool) {
        let starts = wrap_starts(node, &text, self.room(), false);
        if starts.len() <= 1 {
            let w = measure_inline_text(node, &text);
            return self.push_text(node, (!whole).then_some(text), w);
        }
        for (row, range) in rows(&starts, text.len()).enumerate() {
            if row > 0 {
                self.break_line();
            }
            let last = range.end == text.len();
            let part = &text[range];
            let part = if last { part } else { part.trim_end() };
            let part = if row > 0 { part.trim_start() } else { part };
            let w = measure_inline_text(node, part);
            self.push_text(node, Some(part.to_string()), w);
        }
    }

    /// `nowrap` / `pre*` text, or text without the font system: one box
    /// that wraps inside itself, as before 3g — except that a wrapped line
    /// still drops its leading white space.
    fn unbreakable_text(&mut self, node: &'a StyledNode, full: String) {
        let mut text = full;
        let mut whole = true;
        let mut w = super::inline::inline_total_size(node, self.width).width;
        if self.has_content && self.current.width + w > self.width {
            self.break_line();
        }
        // A trimmed run becomes one row of text (`Item::Text`), so only
        // text that stays on one row anyway is trimmed everywhere: `nowrap`.
        // Text here only for want of the font system (unit tests) wraps
        // inside its own box and keeps the old rule — trimmed only where a
        // wrapped line starts.
        let one_row = matches!(
            node.value("white-space"),
            Some(crate::css::Value::Keyword(kw)) if kw == "nowrap"
        );
        let wrapped_line_start = !self.lines.is_empty() && !self.has_content;
        if (one_row || wrapped_line_start)
            && let Some(trimmed) = self.drop_collapsed_start(node, &text)
        {
            text = trimmed;
            whole = false;
            w = measure_inline_text(node, &text).min(self.width);
        }
        // A text run starting the first line wraps at the room the indent
        // leaves it (its later rows too — one box, an approximation).
        let first = self.lines.is_empty() && self.current.items.is_empty();
        let wrap_at = if first && self.indent != 0.0 {
            (self.width - self.indent).max(0.0)
        } else {
            self.width
        };
        if whole {
            self.push(
                Item::Atom {
                    node,
                    wrap_at,
                    own_line: false,
                },
                w,
            );
        } else {
            self.push_text(node, Some(text), w);
        }
    }

    fn push_text(&mut self, node: &'a StyledNode, text: Option<String>, width: f32) {
        self.push(Item::Text { node, text, width }, width);
    }

    fn finish(mut self) -> Vec<Line<'a>> {
        trim_line_end(&mut self.current);
        if !self.current.items.is_empty() {
            self.lines.push(std::mem::take(&mut self.current));
        }
        self.lines
    }
}

/// Drops the collapsible spaces a line ends with (CSS Text 3 §4.1.2), so
/// a centred or right-aligned line lines up on its last letter — the
/// white space before an element's end counts too. Text a `nowrap` box
/// holds whole (an atom) keeps its own.
fn trim_line_end(line: &mut Line<'_>) {
    for item in line.items.iter_mut().rev() {
        let Item::Text { node, text, width } = item else {
            if matches!(item, Item::Close(_) | Item::Break(_)) {
                continue;
            }
            return;
        };
        if !collapsible_text(node) {
            return;
        }
        let current = match (text.as_deref(), &node.node_type) {
            (Some(t), _) => t.to_string(),
            (None, NodeType::Text(raw)) => collapsed_text(node, raw),
            (None, _) => return,
        };
        let trimmed = current.trim_end_matches(' ');
        if trimmed.len() == current.len() {
            return;
        }
        // Never wider than before: a run that wraps inside its own box
        // (no font system) was capped at the line width.
        let trimmed_width = if trimmed.is_empty() {
            0.0
        } else {
            measure_inline_text(node, trimmed).min(*width)
        };
        line.width -= *width - trimmed_width;
        *width = trimmed_width;
        let done = !trimmed.is_empty();
        *text = Some(trimmed.to_string());
        if done {
            return;
        }
    }
}

/// Byte ranges of the rows `starts` begins (see `render::wrap_line_starts`).
fn rows(starts: &[usize], len: usize) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    starts
        .iter()
        .enumerate()
        .map(move |(i, &start)| start..starts.get(i + 1).copied().unwrap_or(len))
}

fn wrap_starts(node: &StyledNode, text: &str, width: f32, words_only: bool) -> Vec<usize> {
    let family = super::properties::font_family_name(node);
    crate::render::wrap_line_starts(
        text,
        super::inline::inline_font_size(node),
        width,
        family.as_deref(),
        super::inline::inline_font_weight(node),
        words_only,
    )
    .unwrap_or_else(|| vec![0])
}

/// The words of `text` that fit `room` (white space at the break trimmed —
/// it hangs) and the rest; all of it when the shaper keeps it on one row
/// (its trailing space hanging past `room`). The caller checks the first
/// part's width: a first word wider than `room` comes back too.
fn first_line<'t>(node: &StyledNode, text: &'t str, room: f32) -> (&'t str, &'t str) {
    let starts = wrap_starts(node, text, room.max(0.0), true);
    let end = starts
        .get(1)
        .and_then(|&end| (end..=text.len()).find(|&i| text.is_char_boundary(i)))
        .unwrap_or(text.len());
    (text[..end].trim_end(), &text[end..])
}

/// Inline content with continuation: the in-flow children of an inline
/// formatting context packed into lines at `(content_x, content_y)` across
/// `content_width`. Returns the boxes in document order (fragments of a
/// node spanning lines in line order) and the lines' total height. Out-of-
/// flow and floating children are the caller's.
pub(super) fn layout_lines(
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
    align: super::inline::InlineAlign,
    indent: f32,
) -> (Vec<LayoutBox>, f32) {
    let mut packer = Packer {
        lines: Vec::new(),
        current: Line {
            items: Vec::new(),
            width: indent,
        },
        has_content: false,
        trailing_space: false,
        after_break: false,
        width: content_width,
        indent,
    };
    for child in children {
        if is_out_of_flow(child) || has_float(child) {
            continue;
        }
        packer.piece(child);
    }
    let lines = packer.finish();

    let mut boxes = Vec::new();
    let mut line_y = content_y;
    // Elements still open at a line's end continue on the next.
    let mut open: Vec<(&StyledNode, Edges)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let offset = match align {
            super::inline::InlineAlign::Left => 0.0,
            super::inline::InlineAlign::Center => ((content_width - line.width) / 2.0).max(0.0),
            super::inline::InlineAlign::Right => (content_width - line.width).max(0.0),
        };
        let x = content_x + offset + if index == 0 { indent } else { 0.0 };
        let mut placer = Placer {
            x,
            line_y,
            base: content_width,
            frames: Vec::new(),
            top: Vec::new(),
        };
        for &(node, edges) in &open {
            placer.open(node, edges, false);
        }
        for item in &line.items {
            match item {
                &Item::Open(node, edges) => {
                    placer.open(node, edges, true);
                    open.push((node, edges));
                }
                Item::Close(node) => {
                    placer.close(true);
                    debug_assert!(open.last().is_some_and(|(n, _)| std::ptr::eq(*n, *node)));
                    open.pop();
                }
                Item::Atom {
                    node,
                    wrap_at,
                    own_line,
                } => {
                    let y = placer.y();
                    let child = if *own_line {
                        layout_grid_item(node, placer.x, y, content_width)
                    } else {
                        layout_inline_or_inline_block(node, placer.x, y, *wrap_at)
                    };
                    placer.x += outer_rect(&child).width;
                    placer.add(child, vertical_align_shift_dy(node));
                }
                Item::Break(node) => {
                    let y = placer.y();
                    placer.add(layout_forced_break(node, placer.x, y), None);
                }
                Item::Text { node, text, width } => {
                    let y = placer.y();
                    let child = match text {
                        None => layout_inline_or_inline_block(node, placer.x, y, content_width),
                        Some(text) => text_fragment(node, text, placer.x, y, *width),
                    };
                    placer.x += outer_rect(&child).width;
                    placer.add(child, None);
                }
            }
        }
        while !placer.frames.is_empty() {
            placer.close(false);
        }
        let line_height = placer
            .top
            .iter()
            .map(|(child, _)| outer_rect(child).height)
            .fold(0.0, f32::max);
        for (mut child, shift) in placer.top {
            if let Some(dy) = shift {
                super::shift_layout_subtree(&mut child, 0.0, dy);
            }
            boxes.push(child);
        }
        line_y += line_height;
    }
    (boxes, line_y - content_y)
}

/// A text node's box for one line: its styled node cloned with that
/// line's text, one row tall.
fn text_fragment(node: &StyledNode, text: &str, x: f32, y: f32, width: f32) -> LayoutBox {
    let mut fragment = node.clone();
    fragment.node_type = NodeType::Text(text.to_string());
    LayoutBox {
        box_type: BoxType::BlockNode(fragment),
        dimensions: Dimensions {
            content: Rect {
                x,
                y,
                width,
                height: super::inline::inline_line_height_px(node),
            },
            ..Dimensions::default()
        },
        children: Vec::new(),
    }
}

/// An element open on the line being placed.
struct Frame<'a> {
    node: &'a StyledNode,
    edges: Edges,
    /// This fragment holds the element's start (its inline-start edges).
    first: bool,
    /// Its margin edge's left.
    start_x: f32,
    content_y: f32,
    children: Vec<(LayoutBox, Option<f32>)>,
}

/// The placing pass over one line.
struct Placer<'a> {
    x: f32,
    line_y: f32,
    base: f32,
    frames: Vec<Frame<'a>>,
    /// The line's top-level boxes, each with its `vertical-align` shift
    /// (applied after the line's height is known, as before 3g).
    top: Vec<(LayoutBox, Option<f32>)>,
}

impl<'a> Placer<'a> {
    fn y(&self) -> f32 {
        self.frames.last().map_or(self.line_y, |f| f.content_y)
    }

    fn open(&mut self, node: &'a StyledNode, edges: Edges, first: bool) {
        let (m, b, p) = edges;
        let content_y = self.y() + m.top + b.top + p.top;
        let start_x = self.x;
        if first {
            self.x += m.left + b.left + p.left;
        }
        self.frames.push(Frame {
            node,
            edges,
            first,
            start_x,
            content_y,
            children: Vec::new(),
        });
    }

    /// Closes the innermost element's fragment on this line; `last` = the
    /// element ends here (its inline-end edges).
    fn close(&mut self, last: bool) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        let (mut m, mut b, mut p) = frame.edges;
        let content_x = frame.start_x
            + if frame.first {
                m.left + b.left + p.left
            } else {
                0.0
            };
        let content_end = self.x;
        if last {
            self.x += m.right + b.right + p.right;
        }
        if !frame.first {
            (m.left, b.left, p.left) = (0.0, 0.0, 0.0);
        }
        if !last {
            (m.right, b.right, p.right) = (0.0, 0.0, 0.0);
        }
        let mut children = Vec::with_capacity(frame.children.len());
        let mut height = intrinsic_height(frame.node);
        for (child, _) in &frame.children {
            height = height.max(outer_rect(child).height);
        }
        for (mut child, shift) in frame.children {
            if let Some(dy) = shift {
                super::shift_layout_subtree(&mut child, 0.0, dy);
            }
            children.push(child);
        }
        let mut element = LayoutBox {
            box_type: BoxType::BlockNode(frame.node.clone()),
            dimensions: Dimensions {
                content: Rect {
                    x: content_x,
                    y: frame.content_y,
                    width: (content_end - content_x).max(0.0),
                    height,
                },
                padding: p,
                border: b,
                margin: m,
            },
            children,
        };
        apply_relative_offset(&mut element, frame.node, self.base);
        self.add(element, None);
    }

    fn add(&mut self, child: LayoutBox, shift: Option<f32>) {
        match self.frames.last_mut() {
            Some(frame) => frame.children.push((child, shift)),
            None => self.top.push((child, shift)),
        }
    }
}
