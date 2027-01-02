// What a cross-frame layout cache takes from the last frame (compat round
// 9 2단계: C0 measures it, C1 takes it).
//
// A frame whose changes have no layout boundary above them lays the whole
// page out again (`view::partial`). Most of that time is the measure
// callback: the legacy layout of each taffy boundary leaf. A leaf whose
// styled subtree is the same as last frame's — no change inside it, none
// above it that the change walk stopped at — would lay out the same for
// the same inputs, so a cache keyed by the leaf could hand its old box
// back. Under `MB_PROFILE` the view says which nodes changed
// ([`with_changed`]) and `layout_via_taffy` prints how the measure time
// splits between such clean leaves and the rest.
//
// C1 (on by default since r9-13; `MB_LAYOUT_REUSE=0` turns it off): the leaf is mostly the whole page
// (`<body>`), so the reuse is one level in — a block container's in-flow
// child (`block::layout_block_flow`). Each frame records, for every such
// child it lays out, the inputs it had (its container's content width,
// the containing-block height) and where it sat then ([`Record`]). The
// next frame whose layout runs whole hands the old view's tree in
// ([`with_source`]); a child that holds no change and meets the same
// inputs takes its old box out of that tree — moved, not copied — and
// shifts it to where it goes now. Where the old box sits in the old view
// (`Record` coordinates are the ones of the layout that made it; boxes
// move afterwards — a taffy leaf into place, an absolute box against its
// containing block) is read from the old box itself, so the record holds
// only what doesn't move: sizes and offsets inside the box.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::floats::{self, Touched};
use super::{BoxKey, LayoutBox, box_styled_node, shift_layout_subtree};
use crate::dom::NodeType;
use crate::style::{NodeStyle, StyledNode};

/// Where the new styled tree differs from the old (`view::partial`'s
/// sites).
#[derive(Default)]
pub struct Changed {
    /// Every node at or above a site.
    pub chain: HashSet<BoxKey>,
    /// The sites below which the change walk did not look (own values or
    /// children changed): whatever is under them may differ too.
    pub blocking: HashSet<BoxKey>,
}

#[derive(Default)]
struct Leaf {
    clean: bool,
    nanos: u64,
    calls: u64,
    name: String,
}

std::thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
    static RECORDS: RefCell<Option<HashMap<BoxKey, Record>>> = const { RefCell::new(None) };
    static TAKEN: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static CLAMPED: Cell<bool> = const { Cell::new(false) };
    static MEASURING: Cell<bool> = const { Cell::new(false) };
    static AGAIN: Cell<bool> = const { Cell::new(false) };
    static WITH_HEIGHT: Cell<bool> = const { Cell::new(false) };
    static FORCED: Cell<Option<bool>> = const { Cell::new(None) };
    static CHANGED: RefCell<Option<Changed>> = const { RefCell::new(None) };
    static UNDER_BLOCKING: Cell<bool> = const { Cell::new(false) };
    static LEAVES: RefCell<Vec<Leaf>> = const { RefCell::new(Vec::new()) };
}

/// Run `work` with `flag` on or off, and set it back after it — also when it
/// panics: the thread goes on with other pages (a window's other tabs).
fn with_flag<R>(
    flag: &'static std::thread::LocalKey<Cell<bool>>,
    on: bool,
    work: impl FnOnce() -> R,
) -> R {
    struct Restore(&'static std::thread::LocalKey<Cell<bool>>, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            self.0.with(|flag| flag.set(self.1));
        }
    }
    let _restore = Restore(flag, flag.with(|flag| flag.replace(on)));
    work()
}

/// Run `layout` with `changed` known to the taffy bridge.
pub fn with_changed<R>(changed: Changed, layout: impl FnOnce() -> R) -> R {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            CHANGED.with(|c| *c.borrow_mut() = None);
            LEAVES.with(|l| l.borrow_mut().clear());
            UNDER_BLOCKING.with(|u| u.set(false));
        }
    }
    CHANGED.with(|c| *c.borrow_mut() = Some(changed));
    let _clear = Clear;
    layout()
}

fn active() -> bool {
    CHANGED.with(|c| c.borrow().is_some())
}

/// Whether the layout running is under a blocking site (a node whose own
/// values or children changed): nothing under it is the same as before.
pub(super) fn under() -> bool {
    UNDER_BLOCKING.with(Cell::get)
}

/// Run `layout` with "under a blocking site" set to `on` — a taffy leaf's
/// measure runs with the state its leaf was made in.
pub(super) fn with_under<R>(on: bool, layout: impl FnOnce() -> R) -> R {
    with_flag(&UNDER_BLOCKING, on, layout)
}

/// Run `measure`, a layout for a size alone: it takes no box from the last
/// frame, and the next one none that it made. `None` inside another one.
pub(super) fn unless_measuring<R>(measure: impl FnOnce() -> R) -> Option<R> {
    if MEASURING.with(Cell::get) {
        return None;
    }
    // (`CLAMPED`: neither takes nor records.)
    Some(with_flag(&MEASURING, true, || {
        with_flag(&CLAMPED, true, measure)
    }))
}

/// Run `layout`, that of a box again at the size it got in its container: it
/// takes no box from the last frame, and the next one none that it made. `None`
/// inside another one, or in a measure.
pub(super) fn unless_again<R>(layout: impl FnOnce() -> R) -> Option<R> {
    if MEASURING.with(Cell::get) || AGAIN.with(Cell::get) {
        return None;
    }
    Some(with_flag(&AGAIN, true, || {
        with_flag(&CLAMPED, true, layout)
    }))
}

/// [`unless_again`] for a box that got a height for what is in it to go by: that
/// may be laid out again in it, once. (More would double the time each level of a
/// page.)
pub(super) fn unless_nested<R>(layout: impl FnOnce() -> R) -> Option<R> {
    if MEASURING.with(Cell::get) || is_again() {
        return None;
    }
    Some(with_flag(&WITH_HEIGHT, true, || {
        with_flag(&CLAMPED, true, layout)
    }))
}

/// Whether either of these is running.
pub(super) fn is_again() -> bool {
    AGAIN.with(Cell::get) || WITH_HEIGHT.with(Cell::get)
}

/// Run `layout` (`node`'s children) with "under a clamp" set when `node`
/// clamps its lines: the clamp rewrites the boxes below it after they are
/// laid out, so the old ones are not what a layout makes.
pub(super) fn under_clamp<R>(clamps: bool, layout: impl FnOnce() -> R) -> R {
    if !clamps {
        return layout();
    }
    with_flag(&CLAMPED, true, layout)
}

/// Build `node`'s children with "under a blocking site" set when `node`
/// is one.
pub(super) fn below<R>(node: &StyledNode, build: impl FnOnce() -> R) -> R {
    let blocking = CHANGED.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|c| c.blocking.contains(&BoxKey::of(node)))
    });
    if !blocking {
        return build();
    }
    with_flag(&UNDER_BLOCKING, true, build)
}

/// A new boundary leaf holding `nodes`: its index for [`note`], `None`
/// when nothing is being watched.
pub(super) fn leaf<'a>(nodes: impl IntoIterator<Item = &'a StyledNode>) -> Option<usize> {
    if !active() {
        return None;
    }
    let nodes: Vec<&StyledNode> = nodes.into_iter().collect();
    let under = UNDER_BLOCKING.with(Cell::get);
    let clean = !under
        && CHANGED.with(|c| {
            let c = c.borrow();
            let c = c.as_ref().expect("active");
            nodes.iter().all(|n| !c.chain.contains(&BoxKey::of(n)))
        });
    let name = nodes.first().map_or_else(String::new, |n| name_of(n));
    let name = if nodes.len() > 1 {
        format!("{name} (+{} more)", nodes.len() - 1)
    } else {
        name
    };
    Some(LEAVES.with(|l| {
        let mut l = l.borrow_mut();
        l.push(Leaf {
            clean,
            name,
            ..Leaf::default()
        });
        l.len() - 1
    }))
}

/// One measure of leaf `index` took `nanos`.
pub(super) fn note(index: Option<usize>, nanos: u64) {
    let Some(index) = index else {
        return;
    };
    LEAVES.with(|l| {
        if let Some(leaf) = l.borrow_mut().get_mut(index) {
            leaf.nanos += nanos;
            leaf.calls += 1;
        }
    });
}

/// The profile line for the layout that just ran, `None` when nothing was
/// watched.
pub(super) fn report() -> Option<String> {
    if !active() {
        return None;
    }
    LEAVES.with(|l| {
        let l = l.borrow();
        let ms = |n: u64| n as f64 / 1_000_000.0;
        let (mut clean, mut dirty) = ((0, 0u64, 0u64), (0, 0u64, 0u64));
        for leaf in l.iter().filter(|leaf| leaf.calls > 0) {
            let side = if leaf.clean { &mut clean } else { &mut dirty };
            side.0 += 1;
            side.1 += leaf.nanos;
            side.2 += leaf.calls;
        }
        let largest = |want: bool| {
            l.iter()
                .filter(|leaf| leaf.clean == want && leaf.calls > 0)
                .max_by_key(|leaf| leaf.nanos)
                .map_or_else(String::new, |leaf| {
                    format!(" largest {} ({:.1}ms)", leaf.name, ms(leaf.nanos))
                })
        };
        Some(format!(
            "clean leaves {} ({:.1}ms, {} measures){} changed leaves {} ({:.1}ms, {} measures){}",
            clean.0,
            ms(clean.1),
            clean.2,
            largest(true),
            dirty.0,
            ms(dirty.1),
            dirty.2,
            largest(false),
        ))
    })
}

/// `tag#id.class` (two classes at most), `#text` for text.
fn name_of(node: &StyledNode) -> String {
    if mb_dom::profile::details_hidden() {
        return "(not said)".into();
    }
    match &node.node_type {
        NodeType::Element(element) => {
            let mut name = element.tag_name.to_ascii_lowercase();
            if let Some(id) = element.attributes.get("id") {
                name.push('#');
                name.push_str(id);
            }
            if let Some(class) = element.attributes.get("class") {
                for class in class.split_whitespace().take(2) {
                    name.push('.');
                    name.push_str(class);
                }
            }
            name
        }
        NodeType::Text(_) => "#text".into(),
        _ => "#node".into(),
    }
}

/// Whether C1 runs: on unless `MB_LAYOUT_REUSE=0` (on by default since
/// the r9-13 real-site run — no mismatch, WPT and corpus the same).
pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    FORCED.with(Cell::get).unwrap_or_else(|| {
        *ON.get_or_init(|| on_for(std::env::var("MB_LAYOUT_REUSE").ok().as_deref()))
    })
}

/// [`enabled`] for a value of `MB_LAYOUT_REUSE` (`None`: unset): only `0`
/// turns the cache off.
pub(super) fn on_for(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

/// [`enabled`] set on this thread whatever the environment says (`None`:
/// the environment again) — for tests.
pub fn force(on: Option<bool>) {
    FORCED.with(|f| f.set(on));
}

/// How many boxes (and boxes in them) the last layout with a source on
/// this thread took from it.
pub fn last_taken() -> (u64, u64) {
    TAKEN.with(Cell::get)
}

/// What one in-flow block child's layout had and made, in the coordinates
/// of that layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// The container's content width (the child's `parent_width`).
    parent_width: f32,
    /// The containing-block height its children resolved against.
    cb_height: Option<f32>,
    /// The container's content x and the flow cursor before and after.
    parent_x: f32,
    start: f32,
    end: f32,
    /// The box's content rect as laid out.
    content: super::Rect,
    /// What it had to do with the formatting context's floats.
    floats: std::sync::Arc<Touched>,
    /// Laid out more than once in a frame with other inputs or sizes: the
    /// old box may be any of them.
    ambiguous: bool,
    /// How many times the box (or a box around it) was moved since it was
    /// laid out by a move that rounded one of its coordinates: each such
    /// move rounds it once more, so a box with [`MAX_MOVES`] of them is
    /// laid out again before it moves inexactly another time. A move that
    /// lands every coordinate exactly (most do: an `f32` keeps the bits of
    /// a shift no finer than the coordinates') doesn't count.
    moves: u8,
}

/// The rounding moves a taken box may have had before it rounds again:
/// each rounds a coordinate by at most half a unit in the last place, and
/// `view::same_but_rounding` allows a few (r9-11: kowiki's links 1 unit
/// off at y ≈ -99,964). r9-12 counted every move: yna's page-sized boxes
/// were laid out again every fourth frame.
const MAX_MOVES: u8 = 3;

/// Whether moving `root` and everything in it by (`dx`, `dy`) leaves
/// every coordinate exactly the sum (no rounding).
pub(super) fn moves_exactly(root: &LayoutBox, dx: f32, dy: f32) -> bool {
    let exact = |v: f32, d: f32| d == 0.0 || f64::from(v + d) == f64::from(v) + f64::from(d);
    let mut stack = vec![root];
    while let Some(b) = stack.pop() {
        let c = &b.dimensions.content;
        if !(exact(c.x, dx) && exact(c.y, dy)) {
            return false;
        }
        stack.extend(b.children.iter());
    }
    true
}

/// Whether nothing was taken out of `root` yet ([`take`] leaves an empty
/// anonymous box).
fn is_whole(root: &LayoutBox) -> bool {
    let mut stack = vec![root];
    while let Some(b) = stack.pop() {
        if matches!(b.box_type, super::BoxType::AnonymousBlock) && b.children.is_empty() {
            return false;
        }
        stack.extend(b.children.iter());
    }
    true
}

impl Record {
    fn same_layout(&self, other: &Record) -> bool {
        let rel = |r: &Record| {
            (
                r.start - r.content.y,
                r.end - r.content.y,
                r.parent_x - r.content.x,
            )
        };
        self.parent_width == other.parent_width
            && self.cb_height == other.cb_height
            && self.content.width == other.content.width
            && self.content.height == other.content.height
            && rel(self) == rel(other)
            && self.floats.shifted(-self.parent_x, -self.start)
                == other.floats.shifted(-other.parent_x, -other.start)
    }
}

/// The records of a view's layout, kept for the next frame.
#[derive(Debug, Clone, Default)]
pub struct Records(HashMap<BoxKey, Record>);

impl Records {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `newer`'s records over these (a partial layout: the boxes it laid
    /// out again come with new ones, the rest stand).
    pub fn updated_with(mut self, newer: Records) -> Records {
        self.0.extend(newer.0);
        self
    }
}

/// Run `layout`, collecting the records it makes (empty when C1 is off).
pub fn recording<R>(layout: impl FnOnce() -> R) -> (R, Records) {
    if !enabled() {
        return (layout(), Records::default());
    }
    struct Restore(Option<HashMap<BoxKey, Record>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            RECORDS.with(|r| *r.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(RECORDS.with(|r| r.borrow_mut().replace(HashMap::new())));
    let out = layout();
    let made = RECORDS.with(|r| r.borrow_mut().take());
    (out, Records(made.unwrap_or_default()))
}

/// What a whole layout may take boxes from: the old view's tree, its
/// records, and what changed since.
pub struct Source {
    root: LayoutBox,
    paths: HashMap<BoxKey, Option<Vec<usize>>>,
    records: Records,
}

impl Source {
    pub fn new(root: LayoutBox, records: Records) -> Self {
        let mut paths: HashMap<BoxKey, Option<Vec<usize>>> = HashMap::new();
        let mut stack: Vec<(&LayoutBox, Vec<usize>)> = vec![(&root, Vec::new())];
        while let Some((layout_box, path)) = stack.pop() {
            if let Some(node) = box_styled_node(layout_box) {
                paths
                    .entry(BoxKey::of(node))
                    .and_modify(|p| *p = None)
                    .or_insert_with(|| Some(path.clone()));
            }
            for (i, child) in layout_box.children.iter().enumerate() {
                let mut child_path = path.clone();
                child_path.push(i);
                stack.push((child, child_path));
            }
        }
        Source {
            root,
            paths,
            records,
        }
    }
}

/// Run `layout` (a whole layout, recording) with `source` to take boxes
/// from and `changed` to tell which hold no change. Gives back what of
/// the old tree is left, to free, and how many boxes (and boxes in them)
/// were taken.
pub fn with_source<R>(
    source: Source,
    changed: Changed,
    layout: impl FnOnce() -> R,
) -> (R, LayoutBox, (u64, u64)) {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            SOURCE.with(|s| *s.borrow_mut() = None);
        }
    }
    SOURCE.with(|s| *s.borrow_mut() = Some(source));
    let _clear = Clear;
    TAKEN.with(|t| t.set((0, 0)));
    let out = with_changed(changed, layout);
    let source = SOURCE.with(|s| s.borrow_mut().take()).expect("the source");
    (out, source.root, TAKEN.with(Cell::get))
}

/// The old box for in-flow block child `child` of a container laid out at
/// `parent_x` with content width `parent_width`, moved to `cursor` (which
/// it advances), when it holds no change and meets the inputs it had.
pub(super) fn take(
    child: &StyledNode,
    parent_x: f32,
    cursor: &mut f32,
    parent_width: f32,
) -> Option<LayoutBox> {
    if CLAMPED.with(Cell::get) || super::in_intrinsic_probe() || under() {
        return None;
    }
    let key = BoxKey::of(child);
    let clean = CHANGED.with(|c| c.borrow().as_ref().is_some_and(|c| !c.chain.contains(&key)));
    if !clean {
        return None;
    }
    let cb_height = super::containing_block_height();
    SOURCE.with(|s| {
        let mut s = s.borrow_mut();
        let source = s.as_mut()?;
        let record = source.records.0.get(&key)?.clone();
        if record.ambiguous || record.parent_width != parent_width || record.cb_height != cb_height
        {
            return None;
        }
        // No float before it had a say in its layout, and none has now.
        let (float_dx, float_dy) = (parent_x - record.parent_x, *cursor - record.start);
        if !floats::none_reaches(record.floats.asked + float_dy) {
            return None;
        }
        let path = source.paths.get(&key)?.as_ref()?;
        let mut slot = &mut source.root;
        for &step in path {
            slot = slot.children.get_mut(step)?;
        }
        if box_styled_node(slot).map(BoxKey::of) != Some(key)
            || slot.dimensions.content.width != record.content.width
            || slot.dimensions.content.height != record.content.height
        {
            return None;
        }
        // Where the box sits now against where its layout put it, then
        // where it goes.
        let moved_x = slot.dimensions.content.x - record.content.x;
        let moved_y = slot.dimensions.content.y - record.content.y;
        let dx = parent_x - (record.parent_x + moved_x);
        let dy = *cursor - (record.start + moved_y);
        let moves = dx != 0.0 || dy != 0.0;
        // Only a move that rounds counts (`Record::moves`).
        let rounds = moves && !moves_exactly(slot, dx, dy);
        if rounds && record.moves >= MAX_MOVES {
            return None;
        }
        // A box near the coordinate limit may have been clamped apart from
        // its children (`saturate_layout`): moving it would not undo that
        // (Codex review on PR #45).
        if !super::far_from_the_coordinate_limit(slot, dx, dy) {
            return None;
        }
        // A box laid out at two widths this frame may have lost a child to
        // the first of the two.
        if !is_whole(slot) {
            return None;
        }
        let mut taken = std::mem::replace(
            slot,
            LayoutBox {
                box_type: super::BoxType::AnonymousBlock,
                dimensions: super::Dimensions::default(),
                children: Vec::new(),
            },
        );
        if moves {
            shift_layout_subtree(&mut taken, dx, dy);
        }
        *cursor += record.end - record.start;
        floats::put_back(&record.floats, float_dx, float_dy);
        // The records inside it stand for the next frame (their boxes
        // moved with it, which their own old boxes will show).
        let mut boxes = 0u64;
        RECORDS.with(|r| {
            let mut r = r.borrow_mut();
            let mut stack = vec![&taken];
            while let Some(b) = stack.pop() {
                boxes += 1;
                if let (Some(made), Some(node)) = (r.as_mut(), box_styled_node(b))
                    && let Some(old) = source.records.0.get(&BoxKey::of(node))
                {
                    let mut kept = old.clone();
                    if rounds {
                        kept.moves = kept.moves.saturating_add(1);
                    }
                    note_record(made, BoxKey::of(node), kept);
                }
                stack.extend(b.children.iter());
            }
        });
        TAKEN.with(|t| {
            let (n, inside) = t.get();
            t.set((n + 1, inside + boxes));
        });
        Some(taken)
    })
}

/// A fresh layout of in-flow block child `child`: what it had and made.
/// When an earlier float had a say in it (`touched` is `None`) it would
/// come out another way elsewhere: the box can't be taken.
pub(super) fn record(
    child: &StyledNode,
    parent_x: f32,
    start: f32,
    end: f32,
    parent_width: f32,
    laid: &LayoutBox,
    touched: Option<Touched>,
) {
    if CLAMPED.with(Cell::get) || super::in_intrinsic_probe() {
        return;
    }
    RECORDS.with(|r| {
        if let Some(made) = r.borrow_mut().as_mut() {
            note_record(
                made,
                BoxKey::of(child),
                Record {
                    parent_width,
                    cb_height: super::containing_block_height(),
                    parent_x,
                    start,
                    end,
                    content: laid.dimensions.content,
                    ambiguous: touched.is_none(),
                    floats: std::sync::Arc::new(touched.unwrap_or_default()),
                    moves: 0,
                },
            );
        }
    });
}

/// The box laid out for `node` this frame was changed afterwards by
/// something its record doesn't hold: the next frame doesn't take it.
pub(super) fn spoil(node: &NodeStyle) {
    RECORDS.with(|r| {
        if let Some(record) = r
            .borrow_mut()
            .as_mut()
            .and_then(|made| made.get_mut(&BoxKey::of(node)))
        {
            record.ambiguous = true;
        }
    });
}

fn note_record(made: &mut HashMap<BoxKey, Record>, key: BoxKey, record: Record) {
    made.entry(key)
        .and_modify(|old| {
            if record.ambiguous || !old.same_layout(&record) {
                old.ambiguous = true;
            }
        })
        .or_insert(record);
}

/// Whether the source can be taken from at all — for the profile line.
pub(super) fn taken_line() -> Option<String> {
    SOURCE.with(|s| s.borrow().is_some()).then(|| {
        let (n, inside) = TAKEN.with(Cell::get);
        format!("took {n} boxes ({inside} boxes in them) from the last frame")
    })
}
