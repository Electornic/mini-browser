// Where a partial layout could start (compat round 8 4단계 — diagnostics
// first). A rebuild that restyled a few boxes could lay out again only the
// subtree of a **layout boundary** above them — a box whose outer size
// can't depend on its content — and keep the old layout everywhere else.
// Before building that, this says, for a real rebuild, whether such a
// boundary exists above every changed box and whether the new layout
// really changed nothing outside those subtrees (what the partial layout's
// result check would find). `frame_replay` prints it on enwiki's table of
// contents frames.
//
// A boundary (docs/compat-round8.md 4단계; second rule, after enwiki's
// sidebar — a grid item sized by its track, as tall as its content — fell
// through the first's `px` width and height): a block, flex or grid box
// that clips its overflow both ways (so a flex or grid parent's automatic
// minimum is 0, not the content's), not floated, out of flow or inline,
// whose width is decided from outside it (`px`, or filling a block
// parent's or a grid's columns that ignore content, up to a parent decided
// the same way), with no min/max that reads content, and with no fixed
// descendant and no absolute descendant unless it is positioned itself
// (theirs is then its containing block). Its height may follow its
// content: the result check keeps a partial layout only when the box came
// out the same size — here, the boundary box not moving. Never the
// changed box itself: its own style moved. A paint-only restyle needs no
// boundary at all.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::*;
use crate::layout::BoxKey;

/// [`super::style_changes`]' finding on partial layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Boundaries {
    /// The nearest boundary above each changed box (old view).
    pub boundaries: BTreeSet<BoxKey>,
    /// Changed boxes with no boundary above them.
    pub unbounded: BTreeSet<BoxKey>,
    /// Boxes that moved, came or went outside every boundary's subtree —
    /// a boundary box moving included. Non-empty: the result check would
    /// have sent the frame to a whole layout.
    pub changed_outside: BTreeSet<BoxKey>,
    /// Boundaries that are not boundaries any more in the new view (a box
    /// inside became fixed, or absolute under an unpositioned one).
    pub broken: BTreeSet<BoxKey>,
    /// For each box of [`Boundaries::unbounded`], its nearest ancestors
    /// and the boundary rules each fails (compat round 9 0b).
    pub misses: BTreeMap<BoxKey, Vec<Miss>>,
}

impl Boundaries {
    /// A partial layout of [`Boundaries::boundaries`] would have given this
    /// frame's layout: every change is under a boundary and nothing moved
    /// outside them.
    pub fn would_hold(&self) -> bool {
        !self.boundaries.is_empty()
            && self.unbounded.is_empty()
            && self.changed_outside.is_empty()
            && self.broken.is_empty()
    }
}

/// Whether a size limit (`min-*`/`max-*`) can't depend on content: any
/// length, `%` or `calc()`, `none` or `auto` — not a content keyword.
fn limit_ignores_content(value: Option<&css::Value>) -> bool {
    match value {
        Some(css::Value::Keyword(k)) => {
            k.eq_ignore_ascii_case("none") || k.eq_ignore_ascii_case("auto")
        }
        _ => true,
    }
}

fn keyword(node: &style::NodeStyle, name: &str) -> Option<String> {
    match node.value(name) {
        Some(css::Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    }
}

/// `width` is `auto` or a `%`: the box fills (a share of) what its parent
/// gives it.
fn fills_its_container(node: &style::NodeStyle) -> bool {
    match node.value("width") {
        None => true,
        Some(css::Value::Keyword(k)) => k.eq_ignore_ascii_case("auto"),
        Some(css::Value::Length(_, css::Unit::Percent)) => true,
        _ => false,
    }
}

/// A grid track whose size can't depend on its items' content: a length,
/// `%` or `calc()`, or `minmax()` of a length minimum and a length or `fr`
/// maximum (`minmax(0, 1fr)`). A bare `fr` is `minmax(auto, fr)`: content.
fn track_ignores_content(track: &css::TrackSize) -> bool {
    use css::{TrackBreadth, TrackSize};
    match track {
        TrackSize::Length(..) | TrackSize::Calc(_) => true,
        TrackSize::MinMax(min, max) => {
            matches!(min, TrackBreadth::Length(..) | TrackBreadth::Calc(_))
                && matches!(
                    max,
                    TrackBreadth::Length(..) | TrackBreadth::Calc(_) | TrackBreadth::Fraction(_)
                )
        }
        _ => false,
    }
}

/// Every column of `grid` ignores its items' content — the implicit ones
/// too: those are `auto` (content-sized), so no item may make one. Items
/// fill rows (`grid-auto-flow` not `column`), `grid-template-areas` is no
/// wider than the template, and every item's `grid-column` stays inside it
/// (a line number or span within it, or an area of the template).
fn grid_columns_ignore_content(grid: &style::StyledNode) -> bool {
    let Some(css::Value::TrackList(list)) = grid.value("grid-template-columns") else {
        return false;
    };
    if !list.tracks.iter().all(track_ignores_content)
        || !list
            .auto_repeat
            .as_ref()
            .is_none_or(|auto| auto.tracks.iter().all(track_ignores_content))
    {
        return false;
    }
    if keyword(grid, "grid-auto-flow").is_some_and(|flow| flow.contains("column")) {
        return false;
    }
    // With `repeat(auto-fill/auto-fit, …)` the count depends on the width:
    // only items placed by the flow.
    let columns = list
        .auto_repeat
        .is_none()
        .then_some(list.tracks.len() as i64);
    let areas: Vec<&String> = match grid.value("grid-template-areas") {
        Some(css::Value::TemplateAreas(rows)) => {
            let widest = rows.iter().map(Vec::len).max().unwrap_or(0) as i64;
            if columns.is_none_or(|n| widest > n) {
                return false;
            }
            rows.iter().flatten().flatten().collect()
        }
        _ => Vec::new(),
    };
    // A start line inside the template has a column after it (1..=n, or
    // -n-1..=-2 from the end); an end line has one before it (2..=n+1, or
    // -n..=-1).
    let index_inside = |i: i32, start: bool| {
        let (i, n) = (i64::from(i), columns.unwrap_or(-1));
        if start {
            (1..=n).contains(&i) || (-(n + 1)..=-2).contains(&i)
        } else {
            (2..=n + 1).contains(&i) || (-n..=-1).contains(&i)
        }
    };
    let line_inside = |line: &css::GridLine, start: bool| match line {
        css::GridLine::Auto => true,
        css::GridLine::Index(i) => index_inside(*i, start),
        css::GridLine::Span(span) => columns.is_some_and(|n| i64::from(*span) <= n),
        css::GridLine::Named(name, 1) => {
            let area = name
                .strip_suffix("-start")
                .or_else(|| name.strip_suffix("-end"))
                .unwrap_or(name);
            areas.iter().any(|a| a.as_str() == area)
        }
        _ => false,
    };
    // A lone start line spans one column: it needs one after it.
    grid.children
        .iter()
        .all(|item| match item.value("grid-column") {
            None => true,
            Some(css::Value::GridPlacement(placement)) => {
                line_inside(&placement.start, true) && line_inside(&placement.end, false)
            }
            Some(_) => false,
        })
}

/// The styled tree that the boxes asked about are of, and what a planning pass
/// found of each grid's columns in it ([`grid_columns_ignore_content`] reads
/// every item): once per grid, however many boundaries sit in it.
pub(crate) struct Grids<'a> {
    nodes: &'a layout::Nodes<'a>,
    found: HashMap<BoxKey, bool>,
}

impl<'a> Grids<'a> {
    pub(crate) fn of(nodes: &'a layout::Nodes<'a>) -> Self {
        Grids {
            nodes,
            found: HashMap::new(),
        }
    }

    fn columns_ignore_content(&mut self, grid: &style::NodeStyle) -> bool {
        *self.found.entry(BoxKey::of(grid)).or_insert_with(|| {
            self.nodes
                .get(grid)
                .is_some_and(grid_columns_ignore_content)
        })
    }
}

/// Whether `layout_box`'s width is decided from outside it — by `px`, or
/// by filling a parent whose width is decided from outside — so nothing
/// inside it can change it. `ancestors` ends with its parent.
fn width_from_outside(
    layout_box: &layout::LayoutBox,
    ancestors: &[&layout::LayoutBox],
    grids: &mut Grids<'_>,
) -> bool {
    let Some(node) = layout_box.styled_node() else {
        return false;
    };
    if !limit_ignores_content(node.value("min-width"))
        || !limit_ignores_content(node.value("max-width"))
    {
        return false;
    }
    if is_as_wide_as_its_text(node) {
        return false;
    }
    if matches!(
        node.value("width"),
        Some(css::Value::Length(_, css::Unit::Px))
    ) {
        return px_width_miss(layout_box, node, ancestors, grids.nodes).is_none();
    }
    let Some((parent, above)) = ancestors.split_last() else {
        // The root fills the viewport — unless its width is a content
        // keyword (`max-content`, `fit-content`, …).
        return !matches!(
            node.value("width"),
            Some(css::Value::Keyword(k)) if !k.eq_ignore_ascii_case("auto")
        );
    };
    if !fills_its_container(node)
        || keyword(node, "float").is_some_and(|f| f != "none")
        || matches!(
            keyword(node, "position").as_deref(),
            Some("absolute" | "fixed")
        )
        || matches!(
            keyword(node, "display").as_deref(),
            Some(
                "inline-block"
                    | "inline-flex"
                    | "inline-grid"
                    | "inline-table"
                    | "table"
                    | "inline"
            )
        )
    {
        return false;
    }
    match &parent.box_type {
        // A block in block flow fills its container's width.
        layout::BoxType::BlockNode(block) => {
            !is_on_a_line(block) && width_from_outside(parent, above, grids)
        }
        // A grid item stretches over its columns, whose sizes ignore content.
        layout::BoxType::GridNode(grid) => {
            grids.columns_ignore_content(grid)
                && stretches_over_its_columns(node, grid)
                && width_from_outside(parent, above, grids)
        }
        _ => false,
    }
}

/// Whether `node` is as wide as its columns of `grid`, or a percentage of them.
fn stretches_over_its_columns(node: &style::NodeStyle, grid: &style::NodeStyle) -> bool {
    let is_auto = |side: &str| {
        let value = node.value(side).or_else(|| node.value("margin"));
        matches!(value, Some(css::Value::Keyword(k)) if k.eq_ignore_ascii_case("auto"))
    };
    let is_share = matches!(
        node.value("width"),
        Some(css::Value::Length(..) | css::Value::Calc(_))
    );
    // (An `auto` margin takes the room beside an item as wide as its content.)
    (is_share || !is_auto("margin-left") && !is_auto("margin-right"))
        && ["justify-self", "place-self"].iter().all(|name| {
            keyword(node, name).is_none_or(|j| matches!(j.as_str(), "auto" | "normal" | "stretch"))
        })
        && ["justify-items", "place-items"].iter().all(|name| {
            keyword(grid, name)
                .is_none_or(|j| matches!(j.as_str(), "normal" | "stretch" | "legacy"))
        })
}

/// Whether `node`'s own style lets its box be a layout boundary: it clips
/// its overflow both ways (so a flex or grid parent's automatic minimum is
/// 0, not its content's), it is not floated or out of flow, not inline,
/// and its height limits don't read content. Its height may follow its
/// content: a partial layout keeps it only when its outer size came out
/// the same (the result check — here, the boundary box not moving).
pub fn is_layout_boundary_style(node: &style::NodeStyle) -> bool {
    let clips = |axis: &str| {
        let value = keyword(node, axis).or_else(|| keyword(node, "overflow"));
        // `clip` clips without making a formatting context: margins still
        // collapse through it (`block::in_parent_flow_context`).
        matches!(value.as_deref(), Some("hidden" | "auto" | "scroll"))
    };
    !matches!(node.node_type, dom::NodeType::Text(_))
        && limit_ignores_content(node.value("min-height"))
        && limit_ignores_content(node.value("max-height"))
        && !matches!(
            node.value("height"),
            Some(css::Value::Keyword(k)) if !k.eq_ignore_ascii_case("auto")
        )
        // A percentage height is `auto` against a parent of content height
        // and fixed against one of set height: which, the box can't tell.
        && !matches!(
            node.value("height"),
            Some(css::Value::Length(_, css::Unit::Percent))
        )
        && !matches!(node.value("height"), Some(css::Value::Calc(calc)) if calc.has_percent())
        && clips("overflow-x")
        && clips("overflow-y")
        && keyword(node, "float").is_none_or(|f| f == "none")
        && !matches!(
            keyword(node, "position").as_deref(),
            Some("absolute" | "fixed")
        )
        // Table parts are sized and laid out by their table (a cell grows
        // to its row after its content is laid out against its own height).
        && !keyword(node, "display").is_some_and(|d| {
            matches!(
                d.as_str(),
                "inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "none"
            ) || d.starts_with("table")
                || d.starts_with("inline-table")
        })
        // Any other `display` of a `<button>` or a `<b>` but `block`: on a line,
        // where it is laid out another way than by itself.
        && !layout::is_inline_level(node)
}

fn position(layout_box: &layout::LayoutBox) -> Option<String> {
    keyword(layout_box.styled_node()?, "position")
}

/// Whether no descendant of `layout_box` is placed against something
/// outside it: no fixed box, and no absolute box unless `layout_box` is
/// positioned (then it is theirs).
fn keeps_its_positioned_descendants(layout_box: &layout::LayoutBox) -> bool {
    let positioned = matches!(position(layout_box).as_deref(), Some("relative" | "sticky"));
    let mut stack: Vec<&layout::LayoutBox> = layout_box.children.iter().collect();
    while let Some(b) = stack.pop() {
        match position(b).as_deref() {
            Some("fixed") => return false,
            Some("absolute") if !positioned => return false,
            _ => {}
        }
        stack.extend(b.children.iter());
    }
    true
}

/// A flex item the flex lays out at its own size: `px` width and height,
/// no growing, no shrinking, its basis its size.
fn flex_keeps_its_size(node: &style::NodeStyle) -> bool {
    let px = |name: &str| matches!(node.value(name), Some(css::Value::Length(_, css::Unit::Px)));
    let number = |name: &str, default: f32| match node.value(name) {
        Some(css::Value::Number(n)) => *n,
        None => default,
        _ => f32::NAN,
    };
    px("width")
        && px("height")
        && number("flex-grow", 0.0) == 0.0
        && number("flex-shrink", 1.0) == 0.0
        && match node.value("flex-basis") {
            None => true,
            Some(css::Value::Keyword(k)) => k.eq_ignore_ascii_case("auto"),
            _ => false,
        }
}

pub(super) fn is_boundary(
    layout_box: &layout::LayoutBox,
    ancestors: &[&layout::LayoutBox],
    grids: &mut Grids<'_>,
) -> bool {
    matches!(
        layout_box.box_type,
        layout::BoxType::BlockNode(_) | layout::BoxType::FlexNode(_) | layout::BoxType::GridNode(_)
    )
        // Placed by block flow or a grid (or the root), or a flex item the
        // flex can't resize. Otherwise a flex item's outer size can be set
        // after its content was laid out against another (a column flex
        // shrinks it), and a table lays its cells out the same way: a
        // partial layout can't give its content that size.
        && ancestors.last().is_none_or(|parent| match parent.box_type {
            layout::BoxType::BlockNode(_) | layout::BoxType::GridNode(_) => true,
            layout::BoxType::FlexNode(_) => layout_box.styled_node().is_some_and(flex_keeps_its_size),
            _ => false,
        })
        && layout_box
            .styled_node()
            .is_some_and(is_layout_boundary_style)
        && width_from_outside(layout_box, ancestors, grids)
        && keeps_its_positioned_descendants(layout_box)
}

/// Whether `node` is an inline, which no `width` is for (CSS 2.1 §10.2): an
/// `<a>` or `<span>` that doesn't say so has no `display` value.
fn is_as_wide_as_its_text(node: &style::NodeStyle) -> bool {
    layout::is_splittable_inline(node) && !layout::is_out_of_flow(node)
}

/// Whether `block`, the node of a box that is laid out as a block, is on a line,
/// as wide as what is in it: a `<button>` that is a flex or grid box, a `<span>`
/// that is a cell. (Not an `inline-block` that says how many px it is wide.)
fn is_on_a_line(block: &style::NodeStyle) -> bool {
    let says_px = matches!(
        block.value("width"),
        Some(css::Value::Length(_, css::Unit::Px))
    );
    if says_px && layout::is_atomic_inline(block) {
        return false;
    }
    layout::is_flex_or_grid_container(block) || layout::is_inline_level(block)
}

/// Why what is in `layout_box` can change its width all the same, though
/// `node` says how many px it is wide.
fn px_width_miss(
    layout_box: &layout::LayoutBox,
    node: &style::NodeStyle,
    ancestors: &[&layout::LayoutBox],
    nodes: &layout::Nodes<'_>,
) -> Option<&'static str> {
    // Columns hold their longest words, and a flex item shrinks to its own at
    // most.
    if matches!(
        keyword(node, "display").as_deref(),
        Some("table" | "inline-table" | "table-cell")
    ) {
        return Some("a table's or cell's px width gives way to its words");
    }
    match ancestors.last().map(|parent| &parent.box_type) {
        Some(layout::BoxType::FlexNode(flex))
            if may_shrink(node, flex)
                && !(nodes.get(node))
                    .is_some_and(|node| layout::has_all_its_px_width(layout_box, node)) =>
        {
            Some("a flex item's px width shrinks to its words")
        }
        _ => None,
    }
}

/// Whether an item with a px width in the `flex` container may shrink, until
/// its longest word stops it.
fn may_shrink(node: &style::NodeStyle, flex: &style::NodeStyle) -> bool {
    let is_row = !keyword(flex, "flex-direction").is_some_and(|d| d.starts_with("column"));
    let rigid = matches!(
        node.value("flex-shrink"),
        Some(css::Value::Number(n) | css::Value::Length(n, _)) if *n == 0.0
    );
    is_row && !rigid
}

/// Why `width_from_outside` says no, or `None` when it says yes — the
/// same checks in the same order (compat round 9 0b diagnostics).
fn width_miss(
    layout_box: &layout::LayoutBox,
    ancestors: &[&layout::LayoutBox],
    grids: &mut Grids<'_>,
) -> Option<&'static str> {
    let Some(node) = layout_box.styled_node() else {
        return Some("no styled node");
    };
    if !limit_ignores_content(node.value("min-width"))
        || !limit_ignores_content(node.value("max-width"))
    {
        return Some("min/max-width reads content");
    }
    if is_as_wide_as_its_text(node) {
        return Some("an inline is as wide as its text");
    }
    if matches!(
        node.value("width"),
        Some(css::Value::Length(_, css::Unit::Px))
    ) {
        return px_width_miss(layout_box, node, ancestors, grids.nodes);
    }
    let Some((parent, above)) = ancestors.split_last() else {
        return matches!(
            node.value("width"),
            Some(css::Value::Keyword(k)) if !k.eq_ignore_ascii_case("auto")
        )
        .then_some("root width is a content keyword");
    };
    if !fills_its_container(node) {
        return Some("width is neither px nor auto/%");
    }
    if keyword(node, "float").is_some_and(|f| f != "none") {
        return Some("floated");
    }
    if matches!(
        keyword(node, "position").as_deref(),
        Some("absolute" | "fixed")
    ) {
        return Some("absolute or fixed");
    }
    if matches!(
        keyword(node, "display").as_deref(),
        Some("inline-block" | "inline-flex" | "inline-grid" | "inline-table" | "table" | "inline")
    ) {
        return Some("inline-level or table (shrink-to-fit width)");
    }
    match &parent.box_type {
        layout::BoxType::BlockNode(block) if is_on_a_line(block) => {
            Some("its parent is as wide as what is in it")
        }
        layout::BoxType::BlockNode(_) => (!width_from_outside(parent, above, grids))
            .then_some("its parent's width is not from outside"),
        layout::BoxType::GridNode(grid) => {
            if !grids.columns_ignore_content(grid) {
                Some("its grid's columns read content")
            } else if !stretches_over_its_columns(node, grid) {
                Some("not stretched over its grid columns")
            } else if !width_from_outside(parent, above, grids) {
                Some("its parent's width is not from outside")
            } else {
                None
            }
        }
        _ => Some("its width comes from a flex, table or inline parent"),
    }
}

/// Every rule of [`is_layout_boundary_style`] that `node` fails, in order.
fn style_misses(node: &style::NodeStyle, out: &mut Vec<&'static str>) {
    let clips = |axis: &str| {
        let value = keyword(node, axis).or_else(|| keyword(node, "overflow"));
        matches!(value.as_deref(), Some("hidden" | "auto" | "scroll"))
    };
    if matches!(node.node_type, dom::NodeType::Text(_)) {
        out.push("a text box");
        return;
    }
    if !limit_ignores_content(node.value("min-height"))
        || !limit_ignores_content(node.value("max-height"))
    {
        out.push("min/max-height reads content");
    }
    if matches!(
        node.value("height"),
        Some(css::Value::Keyword(k)) if !k.eq_ignore_ascii_case("auto")
    ) {
        out.push("height is a content keyword");
    }
    if matches!(
        node.value("height"),
        Some(css::Value::Length(_, css::Unit::Percent))
    ) || matches!(node.value("height"), Some(css::Value::Calc(calc)) if calc.has_percent())
    {
        out.push("a percentage height");
    }
    if !(clips("overflow-x") && clips("overflow-y")) {
        out.push("overflow not clipped both ways");
    }
    if keyword(node, "float").is_some_and(|f| f != "none") {
        out.push("floated");
    }
    if matches!(
        keyword(node, "position").as_deref(),
        Some("absolute" | "fixed")
    ) {
        out.push("absolute or fixed");
    }
    if keyword(node, "display").is_some_and(|d| {
        matches!(
            d.as_str(),
            "inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "none"
        ) || d.starts_with("table")
            || d.starts_with("inline-table")
    }) {
        out.push("inline, contents or a table part");
    } else if layout::is_inline_level(node) {
        out.push("on a line");
    }
}

/// Every rule of [`is_boundary`] that `layout_box` fails, in the order
/// `is_boundary` checks them — empty exactly when it is one (compat round
/// 9 0b: why daum's changes find no boundary). A diagnostic: `is_boundary`
/// stays the one the partial layout uses.
pub fn boundary_misses(
    layout_box: &layout::LayoutBox,
    ancestors: &[&layout::LayoutBox],
    grids: &mut Grids<'_>,
) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !matches!(
        layout_box.box_type,
        layout::BoxType::BlockNode(_) | layout::BoxType::FlexNode(_) | layout::BoxType::GridNode(_)
    ) {
        out.push("not a block, flex or grid box");
    }
    if let Some(parent) = ancestors.last() {
        match parent.box_type {
            layout::BoxType::BlockNode(_) | layout::BoxType::GridNode(_) => {}
            layout::BoxType::FlexNode(_) => {
                if !layout_box.styled_node().is_some_and(flex_keeps_its_size) {
                    out.push("a flex item the flex can resize");
                }
            }
            _ => out.push("placed by a table or inline parent"),
        }
    }
    match layout_box.styled_node() {
        Some(node) => style_misses(node, &mut out),
        None => out.push("no styled node"),
    }
    if let Some(why) = width_miss(layout_box, ancestors, grids) {
        out.push(why);
    }
    if !keeps_its_positioned_descendants(layout_box) {
        out.push("a fixed or unheld absolute box inside");
    }
    let mut seen = BTreeSet::new();
    out.retain(|why| seen.insert(*why));
    out
}

/// An ancestor of a box with no boundary above it, and the rules it fails
/// (compat round 9 0b).
#[derive(Debug, Clone, PartialEq)]
pub struct Miss {
    pub key: BoxKey,
    pub why: Vec<&'static str>,
}

/// How many of a changed box's ancestors [`Boundaries::misses`] keeps,
/// nearest first.
pub const MISSES_KEPT: usize = 8;

/// For each box of `unbounded` in `root`, its nearest [`MISSES_KEPT`]
/// ancestors (and the box itself first when it is in `hosts` — a box that
/// could have been its own boundary) with the rules each fails.
fn misses_above<'a>(
    root: &layout::LayoutBox,
    unbounded: &BTreeSet<BoxKey>,
    hosts: &BTreeSet<BoxKey>,
    nodes: &'a layout::Nodes<'a>,
) -> BTreeMap<BoxKey, Vec<Miss>> {
    let mut out: BTreeMap<BoxKey, Vec<Miss>> = BTreeMap::new();
    if unbounded.is_empty() {
        return out;
    }
    let mut grids = Grids::of(nodes);
    // Siblings changed under one container share its ancestors: each box's
    // misses (its subtree scan for positioned boxes included) once a pass.
    let mut memo: HashMap<*const layout::LayoutBox, Vec<&'static str>> = HashMap::new();
    let mut misses_of =
        |b: &layout::LayoutBox, ancestors: &[&layout::LayoutBox], grids: &mut Grids<'_>| {
            memo.entry(b as *const _)
                .or_insert_with(|| boundary_misses(b, ancestors, grids))
                .clone()
        };
    let mut chain: Vec<&layout::LayoutBox> = Vec::new();
    let mut stack: Vec<(&layout::LayoutBox, usize)> = vec![(root, 0)];
    while let Some((b, depth)) = stack.pop() {
        chain.truncate(depth);
        if let Some(key) = b.styled_node().map(BoxKey::of)
            && unbounded.contains(&key)
            && !out.contains_key(&key)
        {
            let mut misses = Vec::new();
            if hosts.contains(&key) {
                misses.push(Miss {
                    key,
                    why: misses_of(b, &chain, &mut grids),
                });
            }
            for i in (0..chain.len()).rev() {
                if misses.len() >= MISSES_KEPT {
                    break;
                }
                let Some(at) = chain[i].styled_node().map(BoxKey::of) else {
                    continue;
                };
                misses.push(Miss {
                    key: at,
                    why: misses_of(chain[i], &chain[..i], &mut grids),
                });
            }
            out.insert(key, misses);
        }
        chain.push(b);
        for child in b.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    out
}

/// The nearest boundary above each box of `changed` in `root` — or at it,
/// for the boxes of `hosts` (a box whose own style stayed, where a new box
/// came in).
fn boundaries_above<'a>(
    root: &layout::LayoutBox,
    changed: &BTreeSet<BoxKey>,
    hosts: &BTreeSet<BoxKey>,
    nodes: &'a layout::Nodes<'a>,
) -> BTreeMap<BoxKey, Option<BoxKey>> {
    // Iterative walk with the ancestor chain (the tree can be very deep).
    let mut above: BTreeMap<BoxKey, Option<BoxKey>> = BTreeMap::new();
    let mut memo: BTreeMap<*const layout::LayoutBox, bool> = BTreeMap::new();
    let mut grids = Grids::of(nodes);
    let mut chain: Vec<&layout::LayoutBox> = Vec::new();
    let mut stack: Vec<(&layout::LayoutBox, usize)> = vec![(root, 0)];
    while let Some((b, depth)) = stack.pop() {
        chain.truncate(depth);
        if let Some(key) = b.styled_node().map(BoxKey::of)
            && changed.contains(&key)
            && !above.contains_key(&key)
        {
            let mut boundary_at =
                |candidate: &layout::LayoutBox, ancestors: &[&layout::LayoutBox]| {
                    *memo
                        .entry(candidate as *const _)
                        .or_insert_with(|| is_boundary(candidate, ancestors, &mut grids))
                };
            let nearest = if hosts.contains(&key) && boundary_at(b, &chain) {
                Some(b)
            } else {
                (0..chain.len())
                    .rev()
                    .find(|&i| boundary_at(chain[i], &chain[..i]))
                    .map(|i| chain[i])
            };
            above.insert(key, nearest.and_then(|b| b.styled_node()).map(BoxKey::of));
        }
        chain.push(b);
        for child in b.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    above
}

/// The keys of the boxes under (not at) the boxes of `boundaries`.
fn keys_under(root: &layout::LayoutBox, boundaries: &BTreeSet<BoxKey>) -> BTreeSet<BoxKey> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<(&layout::LayoutBox, bool)> = vec![(root, false)];
    while let Some((b, under)) = stack.pop() {
        let key = b.styled_node().map(BoxKey::of);
        if under && let Some(key) = key {
            out.insert(key);
        }
        let next = under || key.is_some_and(|k| boundaries.contains(&k));
        for child in &b.children {
            stack.push((child, next));
        }
    }
    out
}

/// For each box of `keys` in `root`, the nearest ancestor with a key that
/// `old_keys` has (where a box that came in a rebuild hangs in the old
/// view).
fn nearest_old_ancestors(
    root: &layout::LayoutBox,
    keys: &BTreeSet<BoxKey>,
    old_keys: &BTreeSet<BoxKey>,
) -> BTreeSet<BoxKey> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<(&layout::LayoutBox, Option<BoxKey>)> = vec![(root, None)];
    while let Some((b, old_ancestor)) = stack.pop() {
        let key = b.styled_node().map(BoxKey::of);
        if let Some(key) = key
            && keys.contains(&key)
            && let Some(ancestor) = old_ancestor
        {
            out.insert(ancestor);
        }
        let next = key.filter(|k| old_keys.contains(k)).or(old_ancestor);
        for child in &b.children {
            stack.push((child, next));
        }
    }
    out
}

pub(super) fn boundaries(
    (old, old_styled): (&layout::LayoutBox, &style::StyledNode),
    (new, new_styled): (&layout::LayoutBox, &style::StyledNode),
    changes: &StyleChanges,
    old_keys: &BTreeSet<BoxKey>,
) -> Boundaries {
    // Restyled (in a property layout reads — a paint-only restyle needs no
    // boundary) and gone boxes are in the old view, and their boundary is
    // above them; a box that came hangs under its nearest old ancestor,
    // which may be the boundary itself unless its own style changed too.
    let mut changed: BTreeSet<BoxKey> = changes
        .restyled
        .iter()
        .filter(|(_, names)| {
            names
                .iter()
                .any(|name| style::property_effect(name) != style::PropertyEffect::Paint)
        })
        .map(|(key, _)| *key)
        .collect();
    changed.extend(changes.disappeared.iter().copied());
    let hosts: BTreeSet<BoxKey> = nearest_old_ancestors(new, &changes.appeared, old_keys)
        .into_iter()
        .filter(|key| !changed.contains(key))
        .collect();
    changed.extend(hosts.iter().copied());
    let mut report = Boundaries::default();
    if changed.is_empty() {
        return report;
    }
    let old_nodes = layout::Nodes::of(old_styled, |_| true);
    let new_nodes = layout::Nodes::of(new_styled, |_| true);
    let above = boundaries_above(old, &changed, &hosts, &old_nodes);
    for key in &changed {
        match above.get(key).copied().flatten() {
            Some(boundary) => {
                report.boundaries.insert(boundary);
            }
            None => {
                report.unbounded.insert(*key);
            }
        }
    }
    report.misses = misses_above(old, &report.unbounded, &hosts, &old_nodes);
    // A boundary still has to be one in the new view: a box inside that
    // became fixed (or absolute under an unpositioned one) is placed
    // against something outside it.
    let mut grids = Grids::of(&new_nodes);
    let mut chain: Vec<&layout::LayoutBox> = Vec::new();
    let mut stack: Vec<(&layout::LayoutBox, usize)> = vec![(new, 0)];
    while let Some((b, depth)) = stack.pop() {
        chain.truncate(depth);
        if let Some(key) = b.styled_node().map(BoxKey::of)
            && report.boundaries.contains(&key)
            && !is_boundary(b, &chain, &mut grids)
        {
            report.broken.insert(key);
        }
        chain.push(b);
        for child in b.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    // What the chosen boundaries' subtrees hold, in each view: a box that
    // moved has to be inside in both (one moved out of a scroller into a
    // box outside it is placed where a partial layout won't reach), one
    // that came inside in the new view, one that went in the old.
    let inside_old = keys_under(old, &report.boundaries);
    let inside_new = keys_under(new, &report.boundaries);
    for key in &changes.moved {
        if !(inside_old.contains(key) && inside_new.contains(key)) {
            report.changed_outside.insert(*key);
        }
    }
    for key in &changes.appeared {
        if !inside_new.contains(key) {
            report.changed_outside.insert(*key);
        }
    }
    for key in &changes.disappeared {
        if !inside_old.contains(key) {
            report.changed_outside.insert(*key);
        }
    }
    report
}
