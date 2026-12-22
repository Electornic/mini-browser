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
// Each line is placed as soon as it is full: where the next one goes, and
// how wide it is, depends on the floats beside it (`floats`, WPT
// `wpt-floats`). A float among the content goes beside the current line
// when it fits there, else below it.
//
// A newline that `pre*` text keeps ends its line as a `<br>` does
// (`text_with_newlines`); the text gets a box per line only where something
// shares one of its lines, else the rows are one box.
//
// Not here: intrinsic-size probes (min-/max-content stay what they were —
// F1b/5f, 3d), text without the shared font system (unit tests: no line
// breaking at all, as before), wrapping `pre-wrap` / `pre-line` text with
// no newline, and vertical alignment other than top-aligned line boxes (as before).

use crate::{dom::NodeType, style::StyledNode};

use super::block::{FloatBox, FloatRoom};
use super::floats::{self, FIT_EPSILON};
use super::inline::{
    is_forced_break, is_inline_node, is_splittable_inline, layout_forced_break, layout_grid_item,
    layout_inline_or_inline_block, measure_inline_text, text_never_wraps, vertical_align_shift_dy,
};
use super::{
    BoxType, Dimensions, EdgeSizes, LayoutBox, Rect, apply_relative_offset, collapsed_text,
    content_width_value, definite_height, edge_sizes, has_float, has_percent, intrinsic_height,
    is_display_none, is_document_white_space, is_out_of_flow, outer_rect,
};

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
        /// Laid out already, at this corner: its height was needed to
        /// find a line beside the floats.
        laid: Option<(LayoutBox, f32, f32)>,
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
    /// A float placed beside this line. No part of it: it takes no width
    /// and adds no height.
    Float(LayoutBox),
    /// A float that goes below this line. It stays where the content has
    /// it (its inline ancestors move and hold it), and gets its place once
    /// the line has its height.
    LowerFloat(LayoutBox, FloatRoom),
    /// The start / end of an element the line boxes flow through.
    Open(&'a StyledNode, Edges),
    Close(&'a StyledNode),
}

/// Whether the line boxes flow through `node` instead of laying it out as
/// one box: a plain inline element with no size of its own, no
/// super/subscript shift (applied to a whole box), no transform, and only
/// inline-level or floating children (an out-of-flow child keeps the old
/// one-box path, where its static position is defined). A percentage is no
/// size here (CSS 2.1 §10.2: none applies): it is one or not depending on
/// when it is asked, and the measure has to answer as the line boxes do.
pub(super) fn flows_through(node: &StyledNode, base: f32) -> bool {
    is_splittable_inline(node)
        && !node.children.is_empty()
        && (has_percent(node, "width") || content_width_value(node, "width", base).is_none())
        && (has_percent(node, "height") || definite_height(node).is_none())
        && vertical_align_shift_dy(node).is_none()
        && !matches!(node.value("transform"), Some(crate::css::Value::TransformList(ops)) if !ops.is_empty())
        && node.children.iter().all(|child| {
            is_display_none(child)
                || (!is_out_of_flow(child) && (has_float(child) || is_inline_node(child)))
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
pub(super) fn collapsible_text(node: &StyledNode) -> bool {
    match node.value("white-space") {
        None => true,
        Some(crate::css::Value::Keyword(kw)) => kw == "normal" || kw == "nowrap",
        Some(_) => false,
    }
}

/// Text that wraps and keeps its newlines, with the font system that
/// shapes it installed.
fn wraps_with_newlines(node: &StyledNode) -> bool {
    matches!(node.value("white-space"), Some(crate::css::Value::Keyword(kw))
        if matches!(kw.as_str(), "pre-wrap" | "pre-line" | "break-spaces"))
        && crate::font_system::shared_font_system().is_some()
}

/// `text` (a part of `node`'s, with preserved white space) when it holds a
/// newline that ends a line: `pre*`, with the font system that shapes it
/// installed. Under `pre-line` without the spaces around its newlines, which
/// collapse away.
pub(super) fn rows_of(node: &StyledNode, text: &str) -> Option<String> {
    let Some(crate::css::Value::Keyword(kw)) = node.value("white-space") else {
        return None;
    };
    if !matches!(kw.as_str(), "pre" | "pre-wrap" | "pre-line")
        || !text.contains('\n')
        || crate::font_system::shared_font_system().is_none()
    {
        return None;
    }
    if kw != "pre-line" {
        return Some(text.to_string());
    }
    let is_space = |c: char| c == ' ' || c == '\t';
    let last = text.split('\n').count() - 1;
    let rows = text.split('\n').enumerate().map(|(index, row)| {
        let row = if index > 0 {
            row.trim_start_matches(is_space)
        } else {
            row
        };
        if index < last {
            row.trim_end_matches(is_space)
        } else {
            row
        }
    });
    Some(rows.collect::<Vec<_>>().join("\n"))
}

/// How many things `nodes` put on lines — texts and boxes, floats too —
/// counted up to `most`.
fn pieces(nodes: &[StyledNode], most: usize) -> usize {
    let mut found = 0;
    for node in nodes {
        if found >= most {
            break;
        }
        if is_display_none(node) || is_out_of_flow(node) {
            continue;
        }
        found += if is_splittable_inline(node) && !has_float(node) {
            pieces(&node.children, most - found)
        } else {
            1
        };
    }
    found
}

/// The widest part of `node` that no line break can split: a word, an
/// inline-block, an image.
fn widest_piece(node: &StyledNode, base: f32) -> f32 {
    if is_display_none(node) || is_out_of_flow(node) {
        return 0.0;
    }
    match &node.node_type {
        NodeType::Text(raw) => collapsed_text(node, raw)
            .split(is_document_white_space)
            .filter(|word| !word.is_empty())
            .map(|word| measure_inline_text(node, word))
            .fold(0.0, f32::max),
        _ if is_splittable_inline(node) => node
            .children
            .iter()
            .map(|child| widest_piece(child, base))
            .fold(0.0, f32::max),
        _ => super::inline::inline_total_size(node, base).width,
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

/// The packing pass: fills a line by width, places it, goes on below it.
struct Packer<'a> {
    /// The lines placed so far.
    placed: PlacedLines<'a>,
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
    /// The floats that `<br>` clears (`<br clear="all">`).
    break_clears: Option<(bool, bool)>,
    /// The container's content width: what percentages resolve against,
    /// and a line's width with no float beside it.
    base: f32,
    /// The current line's top, and its left edge and width between the
    /// floats beside it.
    line_y: f32,
    left: f32,
    width: f32,
    /// A float takes some of the line's width.
    narrowed: bool,
    /// The height the current line is known to need.
    height: f32,
    /// The current line holds floats that didn't fit beside it: they go
    /// below it, before the next.
    waiting: bool,
    indent: f32,
    /// The container's lines don't wrap: what doesn't fit runs out of its
    /// line, floats beside it or not (Chrome looks for a wider place further
    /// down only where lines wrap).
    no_wrap: bool,
    /// The current line ends with white space of an element whose text does
    /// wrap: a line may end there all the same.
    after_wrapping_space: bool,
    /// The container holds one text and nothing else on its lines: under
    /// `pre*` that is one box, however many rows it has.
    only_text: bool,
}

impl<'a> Packer<'a> {
    fn room(&self) -> f32 {
        self.width - self.current.width
    }

    /// Whether `width` more fits on the current line once it is `height`
    /// tall.
    fn has_room(&self, width: f32, height: f32) -> bool {
        let band = self.band(height);
        let line = band.map_or(self.base, |band| band.width());
        self.current.width + width <= line + FIT_EPSILON
    }

    /// The room between the floats for the current line at `height` or its
    /// own (`None`: all of the container's).
    fn band(&self, height: f32) -> Option<floats::Band> {
        let (left, right) = (self.placed.content_x, self.placed.content_x + self.base);
        let band = floats::band(self.line_y, self.height.max(height), left, right);
        (band.left > left || band.right < right).then_some(band)
    }

    /// Ends the current line without what made it taller since `before`
    /// (its height and room then): that goes to the next one.
    fn break_line_before(&mut self, before: (f32, f32, f32, bool)) {
        (self.height, self.left, self.width, self.narrowed) = before;
        self.break_line();
    }

    /// The current line's height and room, for [`Self::break_line_before`].
    fn line_so_far(&self) -> (f32, f32, f32, bool) {
        (self.height, self.left, self.width, self.narrowed)
    }

    /// Whether the next piece may start a new line.
    fn may_break(&self) -> bool {
        self.has_content && (!self.no_wrap || self.after_wrapping_space)
    }

    /// Measures the current line's room again: it has to be `height` tall
    /// at least, or the floats changed.
    fn fit(&mut self, height: f32) {
        self.height = self.height.max(height);
        let band = self.band(0.0);
        self.narrowed = band.is_some();
        (self.left, self.width) = match band {
            Some(band) => (band.left, band.width().max(0.0)),
            None => (self.placed.content_x, self.base),
        };
    }

    /// Moves a line with nothing on it yet down to where the next float
    /// beside it ends. `false`: no float narrows it.
    ///
    /// Down to the first place with room for `width`, at least one step.
    fn move_down_for(&mut self, width: f32) -> bool {
        let moved = self.move_down();
        while moved && self.room() + FIT_EPSILON < width && self.move_down() {}
        moved
    }

    /// One step of [`Self::move_down_for`]: past the next float's end.
    fn move_down(&mut self) -> bool {
        if self.has_content || !self.narrowed {
            return false;
        }
        let Some(edge) = floats::next_edge(self.line_y) else {
            return false;
        };
        self.line_y = edge;
        self.fit(0.0);
        true
    }

    /// Whether a line from here down can be narrower than the container.
    fn beside_floats(&self) -> bool {
        self.waiting || floats::any_below(self.line_y)
    }

    fn push(&mut self, item: Item<'a>, width: f32) {
        match &item {
            // An element's start or end is not content: a space before it
            // still collapses with one after it (§4.1.1), and a line that
            // holds only element edges so far still starts at the next
            // text (§4.1.2 ignores inline box boundaries).
            Item::Open(..)
            | Item::Close(..)
            | Item::Break(_)
            | Item::Float(_)
            | Item::LowerFloat(..) => {}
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
                self.after_wrapping_space = self.trailing_space && breakable_text(node);
            }
            _ => {
                self.has_content = true;
                self.trailing_space = false;
                self.after_wrapping_space = false;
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
        self.place_line(done);
        self.has_content = false;
        self.trailing_space = false;
        self.after_break = false;
        self.fit(0.0);
    }

    /// Places a finished line, then the floats that waited for its end.
    fn place_line(&mut self, line: Line<'a>) {
        if !line.items.is_empty() {
            self.line_y += self
                .placed
                .add(line, self.left, self.width, self.line_y, self.indent);
        }
        self.height = 0.0;
        self.waiting = false;
        if let Some(cleared) = self
            .break_clears
            .take()
            .and_then(|sides| floats::cleared(sides, self.line_y))
        {
            self.line_y = cleared;
        }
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
    fn drop_collapsed_start<'t>(&self, node: &StyledNode, text: &'t str) -> Option<&'t str> {
        if !collapsible_text(node) || !text.starts_with(' ') {
            return None;
        }
        if self.at_line_start() {
            Some(text.trim_start_matches(' '))
        } else if self.trailing_space {
            Some(&text[1..])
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
        if has_float(node) {
            self.take_break();
            self.float(node);
            return;
        }
        if is_forced_break(node) {
            self.take_break();
            self.push(Item::Break(node), 0.0);
            self.after_break = true;
            self.break_clears = break_clears(node);
            return;
        }
        if flows_through(node, self.base) {
            let edges = edges(node, self.base);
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

    /// A float among the content: beside the current line when it fits in
    /// the room left there (or nothing is on the line yet), else below it —
    /// and so do the floats after one that waits (CSS 2.1 §9.5.1 rules 5
    /// and 6).
    fn float(&mut self, node: &'a StyledNode) {
        let float = FloatBox::lay_out(node, self.line_y, self.placed.content_x, self.base);
        let room = float.room();
        let beside = !self.waiting
            && (!self.has_content
                || (room.width <= self.room() + self.trailing_space_width() + FIT_EPSILON
                    && room.top_at(self.line_y) <= self.line_y));
        if !beside {
            let (laid, room) = float.unplaced();
            self.push(Item::LowerFloat(laid, room), 0.0);
            self.waiting = true;
            return;
        }
        let laid = float.place(self.line_y);
        self.push(Item::Float(laid), 0.0);
        self.fit(0.0);
    }

    /// The width of the white space the current line ends with (it hangs:
    /// a float may take its place).
    fn trailing_space_width(&self) -> f32 {
        if !self.trailing_space {
            return 0.0;
        }
        let mut hanging = 0.0;
        for item in self.current.items.iter().rev() {
            let (node, text, width) = match item {
                Item::Text { node, text, width } => (node, text, width),
                Item::Open(..) | Item::Close(_) | Item::Float(_) | Item::LowerFloat(..) => continue,
                _ => break,
            };
            let text = match (text, &node.node_type) {
                (Some(text), _) => text.clone(),
                (None, NodeType::Text(raw)) => collapsed_text(node, raw),
                (None, _) => break,
            };
            let kept = text.trim_end_matches(' ');
            if !kept.is_empty() {
                hanging += (width - measure_inline_text(node, kept)).max(0.0);
                break;
            }
            hanging += width;
        }
        hanging
    }

    fn atom(&mut self, node: &'a StyledNode) {
        let size = super::inline::inline_total_size(node, self.base);
        let w = size.width;
        if super::inline::splits_across_lines(node, w, self.base) {
            if self.has_content || !self.current.items.is_empty() {
                self.break_line();
            }
            let laid = self
                .beside_floats()
                .then(|| self.lay_out_own_line(node))
                .flatten();
            self.push(
                Item::Atom {
                    node,
                    wrap_at: self.width,
                    own_line: true,
                    laid,
                },
                self.width,
            );
            self.break_line();
            return;
        }
        // Beside floats its height decides which of them it meets. The
        // measured one is a guess (one line of content, no floats of its
        // own): it is laid out here, and moved to its place on the line.
        let laid =
            (super::inline::is_inline_block(node) && floats::any_below(self.line_y)).then(|| {
                let (x, y) = (self.left, self.line_y);
                (layout_inline_or_inline_block(node, x, y, self.base), x, y)
            });
        let height = laid
            .as_ref()
            .map_or(size.height, |(laid, ..)| outer_rect(laid).height);
        // What takes no width stays on a line that only a space overflows.
        let hanging = if w <= 0.0 {
            self.trailing_space_width()
        } else {
            0.0
        };
        if self.may_break() && !self.has_room(w - hanging, height) {
            self.break_line();
        }
        self.fit(height);
        while !self.no_wrap && self.current.width + w > self.width + FIT_EPSILON && self.move_down()
        {
        }
        self.push(
            Item::Atom {
                node,
                wrap_at: self.base,
                own_line: false,
                laid,
            },
            w,
        );
    }

    /// Lays out an inline that takes lines of its own, on the first line from
    /// here with room for its widest piece beside the floats down to its
    /// whole height.
    fn lay_out_own_line(&mut self, node: &StyledNode) -> Option<(LayoutBox, f32, f32)> {
        let needs = widest_piece(node, self.base).min(self.base);
        self.fit(0.0);
        if self.room() + FIT_EPSILON < needs {
            self.move_down_for(needs);
        }
        let lay_out = |left: f32, line_y: f32, width: f32| {
            let laid = layout_grid_item(node, left, line_y, width);
            (laid, left, line_y)
        };
        let at = (self.left, self.line_y, self.width);
        let laid = lay_out(at.0, at.1, at.2);
        self.fit(outer_rect(&laid.0).height);
        if self.room() + FIT_EPSILON < needs {
            self.move_down_for(needs);
        }
        if self.width == at.2 {
            return Some(laid);
        }
        floats::retrying(|| lay_out(self.left, self.line_y, self.width)).or(Some(laid))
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
            if let Some(text) = rows_of(node, &full) {
                return self.text_with_newlines(node, &text);
            }
            return self.unbreakable_text(node, full);
        }
        let line_height = super::inline::inline_line_height_px(node);
        let mut text: &str = &full;
        let mut whole = true;
        loop {
            let before = self.line_so_far();
            self.fit(line_height);
            if let Some(trimmed) = self.drop_collapsed_start(node, text) {
                text = trimmed;
                whole = false;
            }
            if text.is_empty() {
                self.after_wrapping_space |= self.trailing_space;
                return self.push_text(node, (!whole).then(String::new), 0.0);
            }
            let room = self.room();
            if let Some(w) = width_within(node, text, room + FIT_EPSILON) {
                return self.push_text(node, (!whole).then(|| text.to_string()), w);
            }
            let kept = text.trim_end_matches(' ');
            if kept.len() < text.len()
                && (kept.is_empty() || width_within(node, kept, room + FIT_EPSILON).is_some())
            {
                // Only the space it ends with is past the line's end: it
                // hangs there (CSS Text 3 §4.1.2). Asked here, not of the
                // shaper: in a box shrunk to its content the rest fits to
                // the last bit of a float.
                let w = measure_inline_text(node, text);
                return self.push_text(node, (!whole).then(|| text.to_string()), w);
            }
            if !self.has_content && room >= self.width - FIT_EPSILON {
                if !self.beside_floats() {
                    return self.wrap_from_line_start(node, text.to_string(), whole);
                }
                let Some(rest) = self.wrap_beside_floats(node, text, whole) else {
                    return;
                };
                text = rest;
                whole = false;
                continue;
            }
            // Mid-line: the words that fit the room left, then the rest
            // on fresh lines.
            let (head, rest) = first_line(node, text, room, self.base);
            let head_w = measure_inline_text(node, head);
            match (head, rest) {
                (head, rest) if !head.is_empty() && head_w <= room + FIT_EPSILON => {
                    let rest = rest.trim_start_matches(is_document_white_space);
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
                    self.break_line_before(before);
                }
                _ if self.move_down_for(head_w) => {}
                // A start-of-paragraph line shortened by `text-indent`.
                _ => return self.wrap_from_line_start(node, text.to_string(), whole),
            }
        }
    }

    /// `text` from an empty line: cosmic-text's own rows at the line width
    /// (`WordOrGlyph` — a word wider than the line breaks inside, as paint
    /// broke it before — but see `in_whole_words`), the last row left open for what follows.
    fn wrap_from_line_start(&mut self, node: &'a StyledNode, text: String, whole: bool) {
        let starts = wrap_starts(node, &text, self.room(), stay_whole(node));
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
            let part = if last {
                part
            } else {
                part.trim_end_matches(is_document_white_space)
            };
            let part = if row > 0 {
                part.trim_start_matches(is_document_white_space)
            } else {
                part
            };
            let w = measure_inline_text(node, part);
            self.push_text(node, Some(part.to_string()), w);
        }
    }

    /// `text`, too wide for one row, from an empty line with floats beside
    /// it or further down: each row at its own line's width. A word wider
    /// than the room moves the line down past floats; it breaks inside only
    /// where none narrows the line. Gives back what is left after (or of)
    /// such a word: it goes on from the current line.
    fn wrap_beside_floats<'t>(
        &mut self,
        node: &'a StyledNode,
        text: &'t str,
        whole: bool,
    ) -> Option<&'t str> {
        let line_height = super::inline::inline_line_height_px(node);
        let mut rest = text;
        'room: loop {
            self.fit(line_height);
            if !self.beside_floats() {
                let whole = whole && rest.len() == text.len();
                self.wrap_from_line_start(node, rest.to_string(), whole);
                return None;
            }
            let (left, width, room) = (self.left, self.width, self.room());
            // Rows of the text's next part: the lines further down may have
            // other widths, so not all of it. Its last row is only a row
            // when the text ends there.
            let (starts, end) = next_rows(node, rest, room, self.base);
            let ends_here = end == rest.len();
            for (row, range) in rows(&starts, end).enumerate() {
                let last = range.end == end;
                let from_here = &rest[range.start..];
                let from_here = if row > 0 {
                    from_here.trim_start_matches(is_document_white_space)
                } else {
                    from_here
                };
                let cut_short = last && !ends_here;
                if cut_short && row > 0 {
                    rest = from_here;
                    continue 'room;
                }
                let part = rest[range.clone()].trim_end_matches(is_document_white_space);
                let part = if row > 0 {
                    part.trim_start_matches(is_document_white_space)
                } else {
                    part
                };
                let w = width_within(node, part, self.base).unwrap_or(f32::INFINITY);
                if w > room + FIT_EPSILON {
                    if self.move_down_for(w) {
                        rest = from_here;
                        continue 'room;
                    }
                    let used = self.break_word(node, part, !cut_short);
                    return Some(&from_here[used..]);
                }
                if last {
                    // The line goes on: the space it ends with counts.
                    let part = &rest[range];
                    let part = if row > 0 {
                        part.trim_start_matches(is_document_white_space)
                    } else {
                        part
                    };
                    let w = measure_inline_text(node, part);
                    self.push_text(node, Some(part.to_string()), w);
                    return None;
                }
                self.push_text(node, Some(part.to_string()), w);
                self.break_line();
                self.fit(line_height);
                if (self.left, self.width) != (left, width) {
                    rest = rest[range.end..].trim_start_matches(is_document_white_space);
                    continue 'room;
                }
            }
            return None;
        }
    }

    /// Breaks `word`, wider than an empty line with no float beside it, into
    /// rows as wide as the line and leaves the last one open for what
    /// follows — or starts none for it when the word goes on after `word`
    /// (not `ends`). Stops where a row would have a float beside it. How
    /// much of `word` is on lines.
    fn break_word(&mut self, node: &'a StyledNode, word: &str, ends: bool) -> usize {
        let line_height = super::inline::inline_line_height_px(node);
        let starts = wrap_starts(node, word, self.room(), stay_whole(node));
        for (row, range) in rows(&starts, word.len()).enumerate() {
            if row > 0 {
                self.break_line();
                self.fit(line_height);
                if self.narrowed || (!ends && range.end == word.len()) {
                    return range.start;
                }
            }
            let part = &word[range];
            let w = measure_inline_text(node, part);
            self.push_text(node, Some(part.to_string()), w);
        }
        word.len()
    }

    /// Whether `text`, too wide for the current line, fits it all the same:
    /// a space it starts with may collapse away, and one it ends with hangs.
    fn fits_without_its_spaces(&self, node: &StyledNode, text: &str) -> bool {
        if !collapsible_text(node) || !(text.starts_with(' ') || text.ends_with(' ')) {
            return false;
        }
        let kept = self.drop_collapsed_start(node, text).unwrap_or(text);
        let kept = kept.trim_end_matches(' ');
        kept.is_empty() || measure_inline_text(node, kept) <= self.room() + FIT_EPSILON
    }

    /// `nowrap` / `pre*` text, or text without the font system: one box
    /// that wraps inside itself, as before 3g — except that a wrapped line
    /// still drops its leading white space.
    fn unbreakable_text(&mut self, node: &'a StyledNode, full: String) {
        let mut text = full;
        let mut whole = true;
        let before = self.line_so_far();
        self.fit(super::inline::inline_line_height_px(node));
        // What never wraps is as wide as it is, past the line's end too.
        let never_wraps = text_never_wraps(node);
        let mut w = if never_wraps {
            measure_inline_text(node, &text)
        } else {
            super::inline::inline_total_size(node, self.base).width
        };
        if self.may_break()
            && self.current.width + w > self.width + FIT_EPSILON
            && !self.fits_without_its_spaces(node, &text)
        {
            self.break_line_before(before);
            self.fit(super::inline::inline_line_height_px(node));
        }
        // Text that keeps its newlines but wraps: beside floats every row has
        // its own line.
        if !self.has_content && self.beside_floats() && wraps_with_newlines(node) {
            let text = rows_of(node, &text).unwrap_or(text);
            return self.text_with_newlines(node, &text);
        }
        // It breaks nowhere: beside floats it needs all its width.
        while self.narrowed
            && !self.no_wrap
            && self.current.width + measure_inline_text(node, text.trim_matches(' '))
                > self.width + FIT_EPSILON
            && self.move_down()
        {}
        if !never_wraps {
            w = w.min(self.width);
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
        let wrapped_line_start = !self.placed.is_empty() && !self.has_content;
        if (one_row || wrapped_line_start)
            && let Some(trimmed) = self.drop_collapsed_start(node, &text).map(str::to_string)
        {
            text = trimmed;
            whole = false;
            w = measure_inline_text(node, &text);
            if !never_wraps {
                w = w.min(self.width);
            }
        }
        // A text run starting the first line wraps at the room the indent
        // leaves it (its later rows too — one box, an approximation).
        let first = self.placed.is_empty() && self.current.items.is_empty();
        let wrap_at = if first && self.indent != 0.0 {
            (self.width - self.indent).max(0.0)
        } else {
            self.width
        };
        // A space it ends with has to be text of the line to hang there.
        if whole && !(one_row && text.ends_with(' ')) {
            self.push(
                Item::Atom {
                    node,
                    wrap_at,
                    own_line: false,
                    laid: None,
                },
                w,
            );
        } else {
            self.push_text(node, Some(text), w);
        }
    }

    /// `pre*` text among other content, or beside floats: a newline ends the
    /// line, and what follows the text goes on after its last row. Rows with
    /// nothing before them, nothing after them and no float beside them are
    /// one box, as text alone in its container is.
    fn text_with_newlines(&mut self, node: &'a StyledNode, text: &str) {
        let line_height = super::inline::inline_line_height_px(node);
        // The newline a text ends with starts no line for what isn't there.
        // Nothing goes on after the only text's last row either.
        let (text, ended) = match text.strip_suffix('\n') {
            Some(text) => (text, true),
            None => (text, self.only_text),
        };
        let mut rest = text;
        loop {
            self.fit(line_height);
            if !self.has_content && !self.beside_floats() {
                let last_row = (!ended).then(|| rest.rfind('\n'));
                match last_row {
                    None => {
                        self.rest_in_one_box(node, rest);
                        self.after_break = true;
                        return;
                    }
                    Some(Some(end)) => {
                        self.rest_in_one_box(node, &rest[..end]);
                        self.break_line();
                        rest = &rest[end + 1..];
                        continue;
                    }
                    Some(None) => {}
                }
            }
            let (row, more) = match rest.split_once('\n') {
                Some((row, more)) => (row, Some(more)),
                None => (rest, None),
            };
            self.row(node, row);
            match more {
                Some(more) => {
                    self.break_line();
                    rest = more;
                }
                None => {
                    self.after_break = ended;
                    return;
                }
            }
        }
    }

    /// One row of [`Self::text_with_newlines`], on the current line: under
    /// `pre` it breaks nowhere, else at its words. The line stays open.
    fn row(&mut self, node: &'a StyledNode, row: &str) {
        if row.is_empty() {
            // Nothing to paint, but a line one line-height tall.
            return self.rest_in_one_box(node, "");
        }
        let line_height = super::inline::inline_line_height_px(node);
        if text_never_wraps(node) {
            let before = self.line_so_far();
            let w = measure_inline_text(node, row);
            self.fit(line_height);
            if self.may_break() && self.room() + FIT_EPSILON < w {
                self.break_line_before(before);
                self.fit(line_height);
            }
            if !self.no_wrap && self.room() + FIT_EPSILON < w {
                self.move_down_for(w);
            }
            return self.push_text(node, Some(row.to_string()), w);
        }
        let mut row = row;
        while !row.is_empty() {
            let before = self.line_so_far();
            self.fit(line_height);
            let room = self.room();
            if let Some(w) = width_within(node, row, room + FIT_EPSILON) {
                return self.push_text(node, Some(row.to_string()), w);
            }
            if !self.has_content {
                match self.wrap_beside_floats(node, row, false) {
                    // After a word that was broken: the rest on new lines.
                    Some(rest) => row = rest,
                    None => return,
                }
                if self.has_content {
                    self.break_line();
                }
                continue;
            }
            let (head, rest) = first_line(node, row, room, self.base);
            let head_w = measure_inline_text(node, head);
            if !head.is_empty() && head_w <= room + FIT_EPSILON {
                self.push_text(node, Some(head.to_string()), head_w);
                self.break_line();
                row = rest;
            } else {
                self.break_line_before(before);
            }
        }
    }

    /// `text`, a part of `node`'s, as one box from an empty line.
    fn rest_in_one_box(&mut self, node: &'a StyledNode, text: &str) {
        let mut part = node.clone();
        part.node_type = NodeType::Text(text.to_string());
        let (x, y) = (self.left, self.line_y);
        let laid = layout_inline_or_inline_block(&part, x, y, self.room().max(0.0));
        let outer = outer_rect(&laid);
        self.fit(outer.height);
        self.push(
            Item::Atom {
                node,
                wrap_at: self.width,
                own_line: false,
                laid: Some((laid, x, y)),
            },
            outer.width,
        );
    }

    fn push_text(&mut self, node: &'a StyledNode, text: Option<String>, width: f32) {
        self.push(Item::Text { node, text, width }, width);
    }

    /// The boxes of all the lines, and where the last one ends.
    fn finish(mut self) -> (Vec<LayoutBox>, f32) {
        trim_line_end(&mut self.current);
        let last = std::mem::take(&mut self.current);
        self.place_line(last);
        (self.placed.boxes, self.line_y)
    }
}

/// Drops the collapsible spaces a line ends with (CSS Text 3 §4.1.2), so
/// a centred or right-aligned line lines up on its last letter — the
/// white space before an element's end counts too. Text a `nowrap` box
/// holds whole (an atom) keeps its own.
fn trim_line_end(line: &mut Line<'_>) {
    for item in line.items.iter_mut().rev() {
        let Item::Text { node, text, width } = item else {
            if matches!(
                item,
                Item::Open(..)
                    | Item::Close(_)
                    | Item::Break(_)
                    | Item::Float(_)
                    | Item::LowerFloat(..)
            ) {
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
        if current.is_empty() {
            // It collapsed to nothing: the line ends with what is before it.
            continue;
        }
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

/// The end of the character `at` bytes into `text`, or of `text`.
fn char_end(text: &str, at: usize) -> usize {
    (at..text.len())
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(text.len())
}

/// Byte ranges of the rows `starts` begins (see `render::wrap_line_starts`).
fn rows(starts: &[usize], len: usize) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    starts
        .iter()
        .enumerate()
        .map(move |(i, &start)| start..starts.get(i + 1).copied().unwrap_or(len))
}

/// The content width a flex item doesn't shrink below by itself (its
/// automatic minimum size, css-flexbox §4.5): its longest word. 0 when it
/// says how narrow it may be, or clips what overflows it.
pub(super) fn automatic_min_width(node: &StyledNode, containing_width: f32) -> f32 {
    let is = |name: &str, values: [&str; 2]| match node.value(name) {
        None => true,
        Some(crate::css::Value::Keyword(keyword)) => values.contains(&keyword.as_str()),
        Some(_) => false,
    };
    if !is("min-width", ["auto", "auto"])
        || !is("overflow", ["visible", "clip"])
        || !is("overflow-x", ["visible", "clip"])
        || !is("overflow-y", ["visible", "clip"])
    {
        return 0.0;
    }
    let width = content_width_value(node, "width", containing_width).unwrap_or(f32::INFINITY);
    longest_word_in(node).min(width)
}

/// The content width the longest word in `node` needs, a text or a box of
/// lines or blocks. (Of anything else, a table or a flex box, nothing is
/// asked.)
pub(super) fn longest_word_in(node: &StyledNode) -> f32 {
    let is_block = match node.value("display") {
        Some(crate::css::Value::Keyword(keyword)) => matches!(
            keyword.as_str(),
            "block" | "inline" | "inline-block" | "list-item" | "flow-root"
        ),
        _ => true,
    };
    if matches!(node.node_type, NodeType::Text(_)) {
        return longest_word(std::slice::from_ref(node), 0.0, 0.0);
    }
    if !is_block || super::inline::is_replaced(node) {
        return 0.0;
    }
    if super::inline::uses_inline_flow(node) {
        return longest_word(&node.children, 0.0, 0.0);
    }
    let blocks = node.children.iter().filter(|child| {
        !is_display_none(child)
            && !is_out_of_flow(child)
            && matches!(child.node_type, NodeType::Element(_))
            && !is_inline_node(child)
            && content_width_value(child, "width", 0.0).is_none()
    });
    let width = |child: &StyledNode| {
        let edges = ["margin", "border", "padding"].map(|name| edge_sizes(child, name, 0.0));
        longest_word_in(child) + edges.iter().map(|e| e.left + e.right).sum::<f32>()
    };
    blocks.map(width).fold(0.0, f32::max)
}

/// The longest word on the lines `children` make: what a flex or grid item
/// has room for at least. `before` and `after` are the
/// edges of the inline elements around them. Words that may break and texts
/// that don't wrap count for nothing.
pub(super) fn longest_word(children: &[StyledNode], before: f32, after: f32) -> f32 {
    let last = children.len().saturating_sub(1);
    let mut longest = 0.0_f32;
    for (index, child) in children.iter().enumerate() {
        let before = if index == 0 { before } else { 0.0 };
        let after = if index == last { after } else { 0.0 };
        if let NodeType::Text(raw) = &child.node_type {
            if super::words_may_break(child) || !breakable_text(child) {
                continue;
            }
            let text = collapsed_text(child, raw);
            let text = text.trim_matches(is_document_white_space);
            let starts = wrap_starts(child, text, 0.0, true);
            for row in rows(&starts, text.len()) {
                let word = text[row.clone()].trim_matches(is_document_white_space);
                let edges = if row.start == 0 { before } else { 0.0 }
                    + if row.end == text.len() { after } else { 0.0 };
                longest = longest.max(measure_inline_text(child, word) + edges);
            }
        } else if flows_through(child, 0.0) {
            let edges = ["margin", "border", "padding"].map(|name| edge_sizes(child, name, 0.0));
            let left = edges.iter().map(|edge| edge.left).sum::<f32>();
            let right = edges.iter().map(|edge| edge.right).sum::<f32>();
            longest = longest.max(longest_word(&child.children, before + left, after + right));
        }
    }
    longest
}

/// Whether a word of `node`'s wider than its line sticks out of it.
fn stay_whole(node: &StyledNode) -> bool {
    super::in_whole_words() && !super::words_may_break(node)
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

/// The rows the start of `text` has in `room` (words only) and where that
/// start ends: the end of `text`, or a few rows further on — the last of
/// them cut short. One row alone is a word wider than `base`.
fn next_rows(node: &StyledNode, text: &str, room: f32, base: f32) -> (Vec<usize>, usize) {
    let mut end = char_end(text, a_few_rows(node, room));
    loop {
        let part = &text[..end];
        let starts = wrap_starts(node, part, room.max(0.0), true);
        if starts.len() > 1 || end == text.len() || width_within(node, part, base).is_none() {
            return (starts, end);
        }
        end = char_end(text, end * 2);
    }
}

/// About how many bytes of text eight rows of `width` hold.
fn a_few_rows(node: &StyledNode, width: f32) -> usize {
    let per_row = width.max(0.0) / super::inline::inline_font_size(node).max(1.0) * 2.0;
    (per_row * 8.0) as usize + 32
}

/// `text`'s width when it is at most `limit`. A long text is measured only
/// as far as it takes to know.
fn width_within(node: &StyledNode, text: &str, limit: f32) -> Option<f32> {
    let mut end = char_end(text, a_few_rows(node, limit));
    while end < text.len() {
        if measure_inline_text(node, &text[..end]) > limit {
            return None;
        }
        end = char_end(text, end * 2);
    }
    Some(measure_inline_text(node, text)).filter(|&width| width <= limit)
}

/// The words of `text` that fit `room` (white space at the break trimmed —
/// it hangs) and the rest; all of it when the shaper keeps it on one row
/// (its trailing space hanging past `room`). The caller checks the first
/// part's width: a first word wider than `room` comes back too (as much of
/// it as is wider than `base`).
fn first_line<'t>(node: &StyledNode, text: &'t str, room: f32, base: f32) -> (&'t str, &'t str) {
    let (starts, end) = next_rows(node, text, room, base);
    let end = starts
        .get(1)
        .and_then(|&end| (end..=text.len()).find(|&i| text.is_char_boundary(i)))
        .unwrap_or(end);
    (
        text[..end].trim_end_matches(is_document_white_space),
        &text[end..],
    )
}

/// The floats a `<br>` clears: its `clear` value, or HTML's `clear`
/// attribute (`all` = both sides).
fn break_clears(node: &StyledNode) -> Option<(bool, bool)> {
    if node.value("clear").is_some() {
        return floats::clears(node);
    }
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    match element
        .attributes
        .get("clear")?
        .to_ascii_lowercase()
        .as_str()
    {
        "all" | "both" => Some((true, true)),
        "left" => Some((true, false)),
        "right" => Some((false, true)),
        _ => None,
    }
}

/// Inline content with continuation: the in-flow and floating children of
/// an inline formatting context packed into lines from `(content_x,
/// content_y)` down, `content_width` wide less the floats beside them.
/// Returns the boxes in document order (fragments of a node spanning lines
/// in line order) and the lines' total height. Out-of-flow children are the
/// caller's.
pub(super) fn layout_lines(
    children: &[StyledNode],
    content_x: f32,
    content_y: f32,
    content_width: f32,
    line_style: super::inline::LineStyle,
    indent: f32,
) -> (Vec<LayoutBox>, f32) {
    let mut packer = Packer {
        placed: PlacedLines {
            boxes: Vec::new(),
            count: 0,
            open: Vec::new(),
            content_x,
            base: content_width,
            align: line_style.align,
        },
        current: Line {
            items: Vec::new(),
            width: indent,
        },
        has_content: false,
        trailing_space: false,
        after_break: false,
        break_clears: None,
        base: content_width,
        line_y: content_y,
        left: content_x,
        width: content_width,
        narrowed: false,
        height: 0.0,
        waiting: false,
        indent,
        no_wrap: line_style.no_wrap,
        after_wrapping_space: false,
        only_text: pieces(children, 2) < 2,
    };
    packer.fit(0.0);
    for child in children {
        if !is_out_of_flow(child) {
            packer.piece(child);
        }
    }
    let (boxes, end) = packer.finish();
    (boxes, end - content_y)
}

/// The lines placed so far.
struct PlacedLines<'a> {
    boxes: Vec<LayoutBox>,
    count: usize,
    /// Elements still open at a line's end continue on the next.
    open: Vec<(&'a StyledNode, Edges)>,
    content_x: f32,
    base: f32,
    align: super::inline::InlineAlign,
}

impl<'a> PlacedLines<'a> {
    fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Places `line` at `line_y` in the `width` from `left`, and the floats
    /// that waited for its end below it; its height.
    fn add(&mut self, line: Line<'a>, left: f32, width: f32, line_y: f32, indent: f32) -> f32 {
        let offset = match self.align {
            super::inline::InlineAlign::Left => 0.0,
            super::inline::InlineAlign::Center => ((width - line.width) / 2.0).max(0.0),
            super::inline::InlineAlign::Right => (width - line.width).max(0.0),
        };
        let x = left + offset + if self.count == 0 { indent } else { 0.0 };
        self.count += 1;
        let mut placer = Placer {
            x,
            line_y,
            base: self.base,
            frames: Vec::new(),
            top: Vec::new(),
        };
        let mut lower: Vec<(Vec<usize>, FloatRoom)> = Vec::new();
        for &(node, edges) in &self.open {
            placer.open(node, edges, false);
        }
        for item in line.items {
            match item {
                Item::Open(node, edges) => {
                    placer.open(node, edges, true);
                    self.open.push((node, edges));
                }
                Item::Close(node) => {
                    placer.close(true);
                    debug_assert!(
                        self.open
                            .last()
                            .is_some_and(|(n, _)| std::ptr::eq(*n, node))
                    );
                    self.open.pop();
                }
                Item::Float(laid) => placer.add(laid, None),
                Item::LowerFloat(laid, room) => {
                    lower.push((placer.next_path(), room));
                    placer.add(laid, None);
                }
                Item::Atom {
                    node,
                    wrap_at,
                    own_line,
                    laid,
                } => {
                    let y = placer.y();
                    let child = match laid {
                        Some((mut laid, from_x, from_y)) => {
                            let (dx, dy) = (placer.x - from_x, y - from_y);
                            if dx != 0.0 || dy != 0.0 {
                                super::shift_layout_subtree(&mut laid, dx, dy);
                            }
                            laid
                        }
                        None if own_line => layout_grid_item(node, placer.x, y, wrap_at),
                        None => layout_inline_or_inline_block(node, placer.x, y, wrap_at),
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
                        // It fits its line, which a negative `text-indent`
                        // makes longer than the container.
                        None => {
                            let wrap_at = self.base.max(width + FIT_EPSILON);
                            layout_inline_or_inline_block(node, placer.x, y, wrap_at)
                        }
                        Some(text) => text_fragment(node, &text, placer.x, y, width),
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
            .map(|(child, _)| height_on_line(child))
            .fold(0.0, f32::max);
        let before = self.boxes.len();
        for (mut child, shift) in placer.top {
            if let Some(dy) = shift {
                super::shift_layout_subtree(&mut child, 0.0, dy);
            }
            self.boxes.push(child);
        }
        for (path, room) in lower {
            let (dx, dy) = room.take(line_y + line_height);
            let mut path = path.into_iter();
            let mut at = path.next().and_then(|i| self.boxes.get_mut(before + i));
            for i in path {
                at = at.and_then(|b| b.children.get_mut(i));
            }
            if let Some(float) = at {
                super::shift_layout_subtree(float, dx, dy);
            }
        }
        line_height
    }
}

/// What a box on a line adds to its height: a float beside it nothing.
fn height_on_line(layout_box: &LayoutBox) -> f32 {
    if super::box_styled_node(layout_box).is_some_and(has_float) {
        return 0.0;
    }
    outer_rect(layout_box).height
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
            height = height.max(height_on_line(child));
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

    /// Where the next box added will be once its frames are closed: its
    /// index among the line's top-level boxes, then in each element.
    fn next_path(&self) -> Vec<usize> {
        std::iter::once(self.top.len())
            .chain(self.frames.iter().map(|frame| frame.children.len()))
            .collect()
    }

    fn add(&mut self, child: LayoutBox, shift: Option<f32>) {
        match self.frames.last_mut() {
            Some(frame) => frame.children.push((child, shift)),
            None => self.top.push((child, shift)),
        }
    }
}
