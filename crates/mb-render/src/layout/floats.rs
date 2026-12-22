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
    ends: Ends,
    /// The top of the last float: a later one is never above it (§9.5.1
    /// rule 5).
    top: f32,
    /// The highest place anything asked about since the last
    /// [`enter_child`]: floats that end above it had no say.
    asked: f32,
}

impl Context {
    fn new() -> Self {
        Self {
            areas: Vec::new(),
            lowest: Vec::new(),
            ends: Ends::default(),
            top: f32::NEG_INFINITY,
            asked: f32::INFINITY,
        }
    }

    fn push(&mut self, area: Area) {
        let before = self.lowest.last().copied().unwrap_or(f32::NEG_INFINITY);
        self.areas.push(area);
        self.lowest.push(before.max(area.bottom));
        self.ends.push(area.bottom);
        self.top = self.top.max(area.top);
    }

    /// The floats that end below `y`, the last one first.
    fn below(&self, y: f32) -> impl Iterator<Item = &Area> {
        let mut end = self.areas.len();
        std::iter::from_fn(move || {
            end = self.ends.last_below(end, y)?;
            self.areas.get(end)
        })
    }
}

/// The floats' bottoms, to find those that end below a height without
/// passing over the ones that don't: beside one tall float a page can stack
/// thousands that have all ended. `levels[0]` holds the bottoms, each level
/// above it the lower one of every two.
#[derive(Default)]
struct Ends {
    levels: Vec<Vec<f32>>,
}

impl Ends {
    fn push(&mut self, bottom: f32) {
        let at = self.levels.first().map_or(0, Vec::len);
        let mut level = 0;
        loop {
            if level == self.levels.len() {
                // The level below just grew past one: its first two.
                let first = level
                    .checked_sub(1)
                    .map_or(bottom, |below| self.levels[below][0].max(bottom));
                self.levels.push(vec![first]);
                return;
            }
            let ends = &mut self.levels[level];
            match ends.get_mut(at >> level) {
                Some(end) => *end = end.max(bottom),
                None => ends.push(bottom),
            }
            if ends.len() == 1 {
                return;
            }
            level += 1;
        }
    }

    /// The last of the first `end` floats that ends below `y`.
    fn last_below(&self, mut end: usize, y: f32) -> Option<usize> {
        let mut level = 0;
        while end > 0 {
            if end % 2 == 1 {
                let mut at = end - 1;
                if self.levels[level][at] > y {
                    while level > 0 {
                        level -= 1;
                        at *= 2;
                        if self.levels[level].get(at + 1).is_some_and(|&end| end > y) {
                            at += 1;
                        }
                    }
                    return Some(at);
                }
                end -= 1;
            }
            end /= 2;
            level += 1;
        }
        None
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
    ask(y, |context| {
        for area in context.below(y) {
            let beside = area.top <= y || area.top < y + height;
            if !beside || area.top >= area.bottom || area.left >= area.right {
                continue;
            }
            if area.floats_right {
                room.right = room.right.min(area.left);
            } else {
                room.left = room.left.max(area.right);
            }
        }
    });
    room
}

/// The next place below `y` where a float ends — where there may be more
/// room.
pub(super) fn next_edge(y: f32) -> Option<f32> {
    ask(y, |context| {
        context
            .below(y)
            .map(|area| area.bottom)
            .min_by(f32::total_cmp)
    })
    .flatten()
}

/// Whether any float ends below `y`.
pub(super) fn any_below(y: f32) -> bool {
    ask(y, |context| context.below(y).next().is_some()).unwrap_or(false)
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
    ask(y, |context| {
        context
            .below(y)
            .filter(|area| if area.floats_right { sides.1 } else { sides.0 })
            .map(|area| area.bottom)
            .max_by(f32::total_cmp)
    })
    .flatten()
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

type EscapeMemo = std::collections::HashMap<super::BoxKey, bool>;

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
    if node.children.is_empty()
        || !(super::block::in_parent_flow_context(node)
            || super::inline::is_splittable_inline(node))
    {
        return false;
    }
    let key = super::BoxKey::of(node);
    let known = ESCAPES.with(|memo| memo.borrow().as_ref().and_then(|m| m.get(&key).copied()));
    if let Some(known) = known {
        return known;
    }
    let escapes = node.children.iter().any(|child| {
        !super::is_display_none(child)
            && !super::is_out_of_flow(child)
            && (super::has_float(child) || escape(child))
    });
    ESCAPES.with(|memo| {
        if let Some(memo) = memo.borrow_mut().as_mut() {
            memo.insert(key, escapes);
        }
    });
    escapes
}

#[cfg(test)]
mod tests {
    use super::Ends;

    #[test]
    fn ends_finds_every_float_that_ends_below() {
        // A tall one first, then ones of every height.
        let bottoms: Vec<f32> = std::iter::once(500.0)
            .chain((0..70u32).map(|i| (i * 37 % 101) as f32))
            .collect();
        let mut ends = Ends::default();
        for (count, bottom) in bottoms.iter().enumerate() {
            ends.push(*bottom);
            for y in [-1.0, 0.0, 33.0, 80.0, 100.0, 499.0, 500.0] {
                let mut end = count + 1;
                let found: Vec<usize> = std::iter::from_fn(|| {
                    end = ends.last_below(end, y)?;
                    Some(end)
                })
                .collect();
                let every: Vec<usize> = (0..=count).rev().filter(|&i| bottoms[i] > y).collect();
                assert_eq!(found, every, "{} floats, below {y}", count + 1);
            }
        }
    }
}
