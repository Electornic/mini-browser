// The floats of a block formatting context (CSS 2.1 §9.4.1, §9.5).
//
// Until WPT `wpt-floats` a float was known only to the block that held it:
// that block grew to hold it, and lines and boxes beside it kept their full
// width, so they ran under or over the float. Here the floats belong to the
// **context** — the nearest box that starts one (the root, a float, an
// absolute box, `overflow` other than `visible`, `flow-root`, a table cell,
// a flex or grid item…) — and everything laid out in it sees them:
//
// - a float is placed as high as its flow position, below no room (§9.5.1);
// - a line is as wide as the room between the floats it is beside, and
//   moves down when not even its first word fits (`line_flow`);
// - a box that starts a context of its own sits beside the floats, or
//   below them when it doesn't fit (`block::layout_beside_floats`);
// - `clear` moves a box below the floats of any earlier box in the context;
// - only the context's own box grows to hold its floats (§10.6.7).
//
// The context is a pass-scoped thread-local, like the containing block's
// height: the box that starts one lays its content out inside
// [`with_context`]. Positions are the layout's own coordinates (relative
// offsets and later moves don't touch what the floats exclude).

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ops::Bound;

use crate::css::Value;
use crate::style::StyledNode;

/// Width comparisons tolerate float noise from summing shaped advances.
pub(super) const FIT_EPSILON: f32 = 0.01;

/// How deep re-layouts around floats may nest (see [`retrying`]).
const MAX_NESTED_RETRIES: u32 = 2;

/// The margin box of a placed float; never inside out (a negative margin
/// can leave a float that takes no room).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Area {
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) floats_right: bool,
}

impl Area {
    pub(super) fn shifted(self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            right: self.right + dx,
            top: self.top + dy,
            bottom: self.bottom + dy,
            ..self
        }
    }
}

struct Context {
    areas: Vec<Area>,
    /// `lowest[i]`: the lowest bottom of `areas[..=i]`.
    lowest: Vec<f32>,
    /// The lowest bottom of the left floats, and of the right ones.
    lowest_of: (f32, f32),
    /// The top of the last float: a later one is never above it (§9.5.1
    /// rule 5).
    top: f32,
    /// The highest place anything asked about since the last
    /// [`enter_child`]: floats that end above it had no say.
    asked: f32,
    rooms: Rooms,
}

impl Context {
    fn new() -> Self {
        Self {
            areas: Vec::new(),
            lowest: Vec::new(),
            lowest_of: (f32::NEG_INFINITY, f32::NEG_INFINITY),
            top: f32::NEG_INFINITY,
            asked: f32::INFINITY,
            rooms: Rooms::default(),
        }
    }

    fn push(&mut self, area: Area) {
        let before = self.lowest.last().copied().unwrap_or(f32::NEG_INFINITY);
        self.areas.push(area);
        self.lowest.push(before.max(area.bottom));
        let side = if area.floats_right {
            &mut self.lowest_of.1
        } else {
            &mut self.lowest_of.0
        };
        *side = side.max(area.bottom);
        self.top = self.top.max(area.top);
        // One that takes no room narrows nothing, wherever it is.
        if area.top < area.bottom && area.left < area.right {
            self.rooms.push(area);
        }
    }
}

/// The floats that take room, kept so that a question about one height
/// doesn't pass over every float of the context (a page can stack thousands
/// beside a tall one, or set thousands side by side).
#[derive(Default)]
struct Rooms {
    /// A tree: `levels[0]` holds one [`Span`] a float, each level above it
    /// the span of every two of the lower one, up to a single one.
    levels: Vec<Vec<Span>>,
    /// Where they end.
    edges: BTreeSet<Edge>,
}

/// How little of a box beside a float is none: Chrome's unit of a length. A
/// page's coordinates are sums: a float right above a box may end a few bits below
/// its top, and one right beside it start a few below, by the way it got there.
const SLIVER: f32 = 1.0 / 64.0;

/// What a run of floats takes at most.
#[derive(Debug, Clone, Copy)]
struct Span {
    top: f32,
    bottom: f32,
    /// How far right its left floats reach, and how far left its right ones.
    left_to: f32,
    right_from: f32,
}

impl Span {
    fn of(area: Area) -> Self {
        let (left_to, right_from) = if area.floats_right {
            (f32::NEG_INFINITY, area.left)
        } else {
            (area.right, f32::INFINITY)
        };
        Self {
            top: area.top,
            bottom: area.bottom,
            left_to,
            right_from,
        }
    }

    fn with(self, other: Self) -> Self {
        Self {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
            left_to: self.left_to.max(other.left_to),
            right_from: self.right_from.min(other.right_from),
        }
    }
}

/// A float's bottom, ordered.
#[derive(Debug, Clone, Copy)]
struct Edge(f32);

impl Ord for Edge {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl PartialOrd for Edge {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Edge {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Edge {}

impl Rooms {
    fn push(&mut self, area: Area) {
        self.edges.insert(Edge(area.bottom));
        let span = Span::of(area);
        let at = self.levels.first().map_or(0, Vec::len);
        let mut level = 0;
        loop {
            if level == self.levels.len() {
                // The level below just grew past one: this one spans both.
                let first = level
                    .checked_sub(1)
                    .map_or(span, |below| self.levels[below][0].with(span));
                self.levels.push(vec![first]);
                return;
            }
            let spans = &mut self.levels[level];
            match spans.get_mut(at >> level) {
                Some(run) => *run = run.with(span),
                None => spans.push(span),
            }
            if spans.len() == 1 {
                return;
            }
            level += 1;
        }
    }

    /// Narrows `room` by the floats beside `y` to `y + height`.
    fn narrow(&self, y: f32, height: f32, room: &mut Band) {
        if let Some(root) = self.levels.len().checked_sub(1) {
            self.narrow_by(root, 0, y, height, room);
        }
    }

    /// … by those under one span: only where one can still take more.
    fn narrow_by(&self, level: usize, at: usize, y: f32, height: f32, room: &mut Band) {
        let Some(span) = self.levels[level].get(at) else {
            return;
        };
        let beside =
            span.bottom > y + SLIVER && (span.top <= y + SLIVER || span.top + SLIVER < y + height);
        if !beside || (span.left_to <= room.left && span.right_from >= room.right) {
            return;
        }
        if level == 0 {
            room.left = room.left.max(span.left_to);
            room.right = room.right.min(span.right_from);
            return;
        }
        // The last floats first: they are the ones furthest in.
        self.narrow_by(level - 1, at * 2 + 1, y, height, room);
        self.narrow_by(level - 1, at * 2, y, height, room);
    }

    fn next_edge(&self, y: f32) -> Option<f32> {
        self.edges
            .range((Bound::Excluded(Edge(y + SLIVER)), Bound::Unbounded))
            .map(|edge| edge.0)
            .find(|&edge| edge > y)
    }
}

std::thread_local! {
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
    static RETRIES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Lays out the content of a box that starts a block formatting context.
/// Gives back the lowest float bottom in it, if it holds any.
pub(super) fn with_context<R>(layout: impl FnOnce() -> R) -> (R, Option<f32>) {
    struct Restore(Option<Context>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            CONTEXT.with(|c| *c.borrow_mut() = outer);
        }
    }
    let outer = CONTEXT.with(|c| c.borrow_mut().replace(Context::new()));
    let _restore = Restore(outer);
    let out = layout();
    let bottom = CONTEXT.with(|c| c.borrow().as_ref().and_then(|c| c.lowest.last().copied()));
    (out, bottom)
}

fn ask<R>(y: f32, answer: impl FnOnce(&Context) -> R) -> Option<R> {
    CONTEXT.with(|c| {
        let mut c = c.borrow_mut();
        let context = c.as_mut()?;
        context.asked = context.asked.min(y);
        Some(answer(context))
    })
}

/// The room between the floats at one height of a container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Band {
    pub(super) left: f32,
    pub(super) right: f32,
}

impl Band {
    pub(super) fn width(self) -> f32 {
        self.right - self.left
    }
}

/// The room from `y` down to `y + height` between `left` and `right` (a
/// container's content edges). A float that takes no room narrows nothing.
pub(super) fn band(y: f32, height: f32, left: f32, right: f32) -> Band {
    let mut room = Band { left, right };
    ask(y, |context| context.rooms.narrow(y, height, &mut room));
    room
}

/// The next place below `y` where a float ends — where there may be more
/// room.
pub(super) fn next_edge(y: f32) -> Option<f32> {
    ask(y, |context| context.rooms.next_edge(y)).flatten()
}

/// Whether any float takes room below `y`.
pub(super) fn any_below(y: f32) -> bool {
    next_edge(y).is_some()
}

/// Which floats `clear` moves a box below: (left, right).
pub(super) fn clears(node: &StyledNode) -> Option<(bool, bool)> {
    match node.value("clear") {
        Some(Value::Keyword(keyword)) => match keyword.as_str() {
            "left" | "inline-start" => Some((true, false)),
            "right" | "inline-end" => Some((false, true)),
            "both" => Some((true, true)),
            _ => None,
        },
        _ => None,
    }
}

/// Where a box at `y` that clears `sides` moves down to, when a float on
/// one of them ends below `y`.
pub(super) fn cleared(sides: (bool, bool), y: f32) -> Option<f32> {
    let lowest = ask(y, |context| {
        let (left, right) = context.lowest_of;
        let of = |cleared: bool, lowest: f32| if cleared { lowest } else { f32::NEG_INFINITY };
        of(sides.0, left).max(of(sides.1, right))
    })?;
    (lowest > y).then_some(lowest)
}

/// The highest a float whose flow position is `y` may go: not above an
/// earlier float.
pub(super) fn float_top(y: f32) -> f32 {
    ask(y, |context| y.max(context.top)).unwrap_or(y)
}

/// Where a float `width` wide goes in a container from `left` to `right`:
/// at `y` or below, the first place with room for it (§9.5.1). Its margin
/// box's left edge and top. With no float beside it, it stays, however wide.
pub(super) fn find_place(
    floats_right: bool,
    width: f32,
    y: f32,
    left: f32,
    right: f32,
) -> (f32, f32) {
    let mut y = y;
    loop {
        let room = band(y, 0.0, left, right);
        let alone = room.left <= left && room.right >= right;
        if alone || width <= room.width() + FIT_EPSILON {
            let x = if floats_right {
                room.right - width
            } else {
                room.left
            };
            return (x, y);
        }
        match next_edge(y) {
            Some(edge) => y = edge,
            None => return (room.left, y),
        }
    }
}

/// Adds a placed float: its margin box at (`x`, `y`).
pub(super) fn add(floats_right: bool, x: f32, y: f32, width: f32, height: f32) {
    CONTEXT.with(|c| {
        if let Some(context) = c.borrow_mut().as_mut() {
            context.push(Area {
                left: x,
                right: x + width.max(0.0),
                top: y,
                bottom: y + height.max(0.0),
                floats_right,
            });
        }
    });
}

// ---- What one in-flow child had to do with the floats --------------------
//
// The layout cache (`reuse.rs`) takes a child's old box when it would come
// out the same. With floats that also needs: no earlier float had a say in
// it, none has now, and the floats it leaves to the boxes after it are put
// back.

/// The context's state before an in-flow child.
pub(super) struct Before {
    floats: usize,
    asked: f32,
}

/// What a child's layout had to do with the floats, in its coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Touched {
    /// The highest place it asked about (infinite: nowhere).
    pub(super) asked: f32,
    /// The floats it left in the context.
    pub(super) left: Vec<Area>,
}

impl Touched {
    pub(super) fn shifted(&self, dx: f32, dy: f32) -> Self {
        Self {
            asked: self.asked + dy,
            left: self.left.iter().map(|area| area.shifted(dx, dy)).collect(),
        }
    }
}

pub(super) fn enter_child() -> Before {
    CONTEXT.with(|c| {
        let mut c = c.borrow_mut();
        let Some(context) = c.as_mut() else {
            return Before {
                floats: 0,
                asked: f32::INFINITY,
            };
        };
        Before {
            floats: context.areas.len(),
            asked: std::mem::replace(&mut context.asked, f32::INFINITY),
        }
    })
}

/// `None` when a float from before the child had a say in its layout.
pub(super) fn leave_child(before: Before) -> Option<Touched> {
    CONTEXT.with(|c| {
        let mut c = c.borrow_mut();
        let context = c.as_mut()?;
        let asked = context.asked;
        context.asked = asked.min(before.asked);
        let earlier = before
            .floats
            .checked_sub(1)
            .map_or(f32::NEG_INFINITY, |last| context.lowest[last]);
        (earlier <= asked).then(|| Touched {
            asked,
            left: context.areas[before.floats..].to_vec(),
        })
    })
}

/// Whether no float now in the context reaches down to `asked`.
pub(super) fn none_reaches(asked: f32) -> bool {
    CONTEXT.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|context| context.lowest.last().copied())
            .is_none_or(|lowest| lowest <= asked)
    })
}

/// A taken child's part in the context, moved by (`dx`, `dy`).
pub(super) fn put_back(touched: &Touched, dx: f32, dy: f32) {
    CONTEXT.with(|c| {
        if let Some(context) = c.borrow_mut().as_mut() {
            context.asked = context.asked.min(touched.asked + dy);
            for area in &touched.left {
                context.push(area.shifted(dx, dy));
            }
        }
    });
}

/// Lays a box out again because it didn't fit where it was tried, unless
/// such re-layouts already nest too deep (each level would multiply the
/// work of the ones in it).
pub(super) fn retrying<R>(layout: impl FnOnce() -> R) -> Option<R> {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            RETRIES.with(|r| r.set(r.get() - 1));
        }
    }
    if RETRIES.with(std::cell::Cell::get) >= MAX_NESTED_RETRIES {
        return None;
    }
    RETRIES.with(|r| r.set(r.get() + 1));
    let _leave = Leave;
    Some(layout())
}

// ---- Floats that leave their block ----------------------------------------
//
// taffy has no floats: a block holding one is a leaf the legacy paths lay
// out. When the block starts no context its floats reach the boxes after
// it, so its parent can't be taffy's either — up to the context's own box.

type EscapeMemo = std::collections::HashMap<super::BoxKey, (bool, bool)>;

std::thread_local! {
    static ESCAPES: RefCell<Option<EscapeMemo>> = const { RefCell::new(None) };
}

/// Runs one layout pass with [`escape`]'s answers kept (every ancestor
/// asks again; a nested pass gets its own).
pub(super) fn with_escape_memo<R>(pass: impl FnOnce() -> R) -> R {
    struct Restore(Option<EscapeMemo>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            ESCAPES.with(|memo| *memo.borrow_mut() = outer);
        }
    }
    let outer = ESCAPES.with(|memo| memo.borrow_mut().replace(EscapeMemo::new()));
    let _restore = Restore(outer);
    pass()
}

/// Whether a float inside `node`, an in-flow child of a block, belongs to a
/// formatting context outside it.
pub(super) fn escape(node: &StyledNode) -> bool {
    escaping_sides(node) != (false, false)
}

/// [`escape`] by the side the floats are on: (left, right).
pub(super) fn escaping_sides(node: &StyledNode) -> (bool, bool) {
    if node.children.is_empty()
        || !(super::block::in_parent_flow_context(node)
            || super::inline::is_splittable_inline(node))
    {
        return (false, false);
    }
    let key = super::BoxKey::of(node);
    let known = ESCAPES.with(|memo| memo.borrow().as_ref().and_then(|m| m.get(&key).copied()));
    if let Some(known) = known {
        return known;
    }
    let mut escapes = (false, false);
    for child in &node.children {
        if super::is_display_none(child) || super::is_out_of_flow(child) {
            continue;
        }
        let (left, right) = if super::has_float(child) {
            (super::is_float_left(child), super::is_float_right(child))
        } else {
            escaping_sides(child)
        };
        escapes = (escapes.0 || left, escapes.1 || right);
        if escapes == (true, true) {
            break;
        }
    }
    ESCAPES.with(|memo| {
        if let Some(memo) = memo.borrow_mut().as_mut() {
            memo.insert(key, escapes);
        }
    });
    escapes
}

#[cfg(test)]
mod tests {
    use super::{Area, Band, Context};

    /// A float that is a few bits too tall or too low for having been moved
    /// takes the same room.
    #[test]
    fn rounding_puts_no_float_beside_a_box_and_takes_none_away() {
        let room_at = |top: f32, bottom: f32, y: f32| {
            let mut context = Context::new();
            context.push(Area {
                left: 0.0,
                right: 12.0,
                top,
                bottom,
                floats_right: false,
            });
            let mut room = Band {
                left: 0.0,
                right: 300.0,
            };
            context.rooms.narrow(y, 0.0, &mut room);
            (room.left, context.rooms.next_edge(y).is_some())
        };
        // Right above the box.
        assert_eq!(room_at(27.2, 46.4, 46.4), (0.0, false));
        assert_eq!(room_at(27.2, 46.400005, 46.4), (0.0, false));
        // Right beside it.
        assert_eq!(room_at(104.0, 108.0, 104.0), (12.0, true));
        assert_eq!(room_at(104.00001, 108.0, 104.0), (12.0, true));
    }

    /// Every question, against a look at every float.
    #[test]
    fn rooms_answer_as_a_look_at_every_float_would() {
        let mut context = Context::new();
        let mut seed = 7u32;
        let mut next = |below: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((seed >> 16) % below) as f32
        };
        let mut top = 0.0;
        for count in 0..200 {
            top += next(3) * next(4);
            let (left, right) = (next(200), next(200));
            context.push(Area {
                left,
                // Some take no width, some no height, one is very tall.
                right: left + next(5) * 10.0,
                top,
                bottom: top + if count == 0 { 900.0 } else { next(6) * 15.0 },
                floats_right: right > 100.0,
            });
            for (y, height) in [(top - 40.0, 0.0), (top, 0.0), (top, 25.0), (-5.0, 5.0)] {
                let mut room = Band {
                    left: 0.0,
                    right: 300.0,
                };
                context.rooms.narrow(y, height, &mut room);
                let mut every = Band {
                    left: 0.0,
                    right: 300.0,
                };
                let mut edge: Option<f32> = None;
                let taking = |a: &&Area| a.left < a.right && a.top < a.bottom && a.bottom > y;
                for area in context.areas.iter().filter(taking) {
                    edge = Some(edge.map_or(area.bottom, |edge| edge.min(area.bottom)));
                    if area.top > y && area.top >= y + height {
                        continue;
                    }
                    if area.floats_right {
                        every.right = every.right.min(area.left);
                    } else {
                        every.left = every.left.max(area.right);
                    }
                }
                assert_eq!(room, every, "{count} floats, at {y}, {height} tall");
                assert_eq!(
                    context.rooms.next_edge(y),
                    edge,
                    "{count} floats, below {y}"
                );
            }
        }
    }
}
