// Effective overflow clip per box (compat round 3 step 3, docs/compat-round3.md
// "3단계 — overflow 클리핑").
//
// One table, computed once after layout, that paint, hit testing, the agent's
// click target and the corpus probe all read — so the four can't disagree
// about what is clipped. Keyed by `NodeId`: an anonymous box takes the clip
// of its nearest node ancestor (the caller knows it from its walk).
//
// Rules (the design doc's, in one walk):
// - A box clips its descendants to its padding box when either `overflow`
//   axis isn't `visible` (`overflow-x: hidden` alone clips both axes — the
//   other computes to `auto`; only `clip` + `visible` clips one axis). The
//   root `<html>` and `<body>` don't clip (their overflow goes to the
//   viewport, which has no scroll model here), nor `display: inline` boxes.
// - `clip: rect()` (absolute/fixed only) and `clip-path: inset()` clip the
//   box itself and its descendants; `auto` edges are the border box's.
// - Two clips travel down: `flow` for in-flow descendants and `abs` for
//   `position: absolute` ones — the `flow` clip in force where the nearest
//   positioned ancestor was entered. A fixed box is never clipped by an
//   ancestor (its containing block is the viewport). An absolute/fixed box
//   starts its descendants' `flow` from its own clip, so an outer static
//   overflow box doesn't cut a dropdown's text while leaving its background.
// - "Positioned" = relative/absolute/fixed/sticky, exactly the boxes the
//   layout (`absolute::reposition_absolutes`) uses as containing blocks and
//   the painter lifts into z-layers. Chrome also makes `transform` boxes
//   containing blocks of absolute children; the layout doesn't, so neither
//   does this walk (the clip must follow where the box was actually
//   placed). For `position: fixed` it does (compat round 5 4b, D6): a
//   `transform` / `filter` / `contain` ancestor
//   (`establishes_fixed_containing_block`) holds its fixed descendants —
//   they take its clips like absolute boxes take a positioned ancestor's
//   — and only a fixed box with no such ancestor escapes every clip.
// - Coordinates: page space *after* axis-aligned transforms — what the
//   painter emits and the hit test compares against. A clip box's padding
//   box goes through the matrix in force at that box (its own transform
//   included), so a carousel track translated inside an `overflow: hidden`
//   viewport moves under a clip that stays put. A box under a rotation
//   doesn't add a clip (its clip would be a rotated quad): showing too much
//   is less bad than hiding what should show. Clips from above the rotation
//   still apply (in page space).
//
// The same walk records the scroll containers (compat round 5 step 0 P2,
// docs/compat-round5.md "P2"): `ScrollTable` — each container's scrollport
// and scrollable overflow rectangle (`scroll_extent`), and for each box
// the nearest container it scrolls in plus the clip between that
// container's port and the box (clips that move when the container
// scrolls). A scroll container is an overflow box whose `overflow` isn't
// `clip` (CSSOM View: `hidden` scrolls too — by script and the agent's
// click, not by a person's wheel). Same containing-block rules as the clip
// itself, so the two can't disagree. `view::scroll_plan` reads it.
//
// Pins (compat round 5 4b, D6): a viewport-`fixed` box and a `sticky` box
// with an inset move at frame time too — the fixed one against the page
// scroll, the sticky one by how far its scroller's view pushes it (cut to
// its containing block). The walk records each as a `Pin` and, for every
// box whose chain of moving ancestors ("links": scroll containers and
// pins, innermost first) has a pin on it, a `Frame` — its nearest link and
// the clip since that link. Boxes with no pin on their chain keep the
// container-only records (`members`), unchanged.

use std::collections::HashMap;

use crate::{
    css::{ClipEdge, ClipFunction, Unit, Value},
    dom::{NodeId, NodeType},
    render::{Affine, transform_for},
    style::{NodeStyle, PseudoPart},
};

use super::{BoxType, LayoutBox, Rect};

/// Which boxes a clip / scroll table entry is for (compat round 5 4a): an
/// element's (or text node's) own boxes, or one node of its `::before` /
/// `::after` box — those carry the host's `NodeId`. A plain `NodeId`
/// converts to the element's own key, so callers that look up an element
/// pass its id; the paint and hit walks pass [`BoxKey::of`] each box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoxKey {
    pub node: NodeId,
    pub part: Option<PseudoPart>,
}

impl BoxKey {
    /// The key of `node`'s boxes.
    pub fn of(node: &NodeStyle) -> Self {
        Self {
            node: node.node_id,
            part: node.pseudo,
        }
    }
}

impl From<NodeId> for BoxKey {
    fn from(node: NodeId) -> Self {
        Self { node, part: None }
    }
}

/// Each clipped box's effective clip rectangle, in page (layout) coordinates,
/// already intersected with every clipping ancestor's. A node that isn't in
/// the table paints unclipped. A zero-area entry (`clip: rect(0 0 0 0)`,
/// `width: 1px; height: 0; overflow: hidden`) hides its whole box.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipTable {
    clips: HashMap<BoxKey, Rect>,
}

impl ClipTable {
    /// The clip the boxes of `node` paint under; `None` = unclipped.
    pub fn clip_of(&self, node: impl Into<BoxKey>) -> Option<Rect> {
        self.clips.get(&node.into()).copied()
    }

    /// What is left of `rect` (a box of `node`) after its clip: `rect` itself
    /// when unclipped, `None` when nothing of it is visible.
    pub fn visible_rect(&self, node: impl Into<BoxKey>, rect: Rect) -> Option<Rect> {
        match self.clip_of(node) {
            None => Some(rect),
            Some(clip) => intersect(rect, clip),
        }
    }

    /// Number of clipped nodes.
    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
}

/// One scroll container (compat round 5 step 0 P2). Rectangles are in the
/// clip table's space: page coordinates under axis-aligned transforms, at
/// scroll offset 0 everywhere (the layout's own positions).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollBox {
    /// The scrollport: its padding box.
    pub port: Rect,
    /// The scrollable overflow rectangle (CSSOM View): the port grown to
    /// the border boxes of everything that scrolls in it (each cut to the
    /// clips between the port and it; a nested container counts with its
    /// own border box, not its content). Overflow past the top / left edge
    /// is cut at the port's edge — it can't be scrolled to.
    pub extent: Rect,
    /// A person's wheel scrolls it (`auto` / `scroll` / `overlay` on an
    /// axis); `hidden` only scrolls by script and the agent's click (D4).
    pub user_scrollable: bool,
    /// The container it scrolls inside, if any.
    pub parent: Option<NodeId>,
    /// The clip between `parent`'s port (or, without a parent, the page)
    /// and this box — what still cuts its port once it is scrolled into
    /// view. `None` = nothing.
    pub local_clip: Option<Rect>,
    /// The nearest link (scroll container or pin) the box itself moves
    /// with, and the clip since it (compat round 5 4b). Without pins:
    /// `parent` and `local_clip` again.
    pub outer: Option<Link>,
    pub outer_clip: Option<Rect>,
}

impl ScrollBox {
    /// How far the content can scroll down (`scrollHeight − clientHeight`).
    pub fn max_scroll_y(&self) -> f32 {
        (self.extent.height - self.port.height).max(0.0)
    }

    /// How far the content can scroll right (`scrollWidth − clientWidth`).
    pub fn max_scroll_x(&self) -> f32 {
        (self.extent.width - self.port.width).max(0.0)
    }
}

/// Where a box scrolls: its nearest scroll container and the clip between
/// that container's port and the box (it moves with the container). A
/// sticky box in between doesn't break the chain (compat round 5 4b — it
/// moves with the container, and more: `ScrollTable::frame`); a fixed one
/// does (its content scrolls in no outer container).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMember {
    pub container: NodeId,
    pub local_clip: Option<Rect>,
}

/// Something a box moves with at frame time (compat round 5 4b): a scroll
/// container's content, or a pinned (`fixed` / `sticky`) box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Link {
    Scroll(NodeId),
    Pin(NodeId),
}

/// A box pinned against a scroll (compat round 5 4b, D6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    pub kind: PinKind,
    /// The link the pin's place moves with (`None` = the page), and the
    /// clip between that link and the pin — what still cuts the pin as it
    /// moves (a fixed box: none).
    pub outer: Option<Link>,
    pub outer_clip: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PinKind {
    /// `position: fixed` against the viewport: stays put as the page
    /// scrolls.
    Fixed,
    Sticky(StickyBox),
}

/// What a sticky box needs at frame time. Rectangles are in the table's
/// space at rest (the layout's positions, axis-aligned transforms
/// applied) and move with the pin's `outer` link.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickyBox {
    pub border: Rect,
    pub margin: Rect,
    /// Its containing block's content box (a scroller's own content when
    /// the sticky sits right in it: the scrollable overflow rectangle) —
    /// the margin box never leaves it.
    pub bounds: Rect,
    /// `top`, `right`, `bottom`, `left` (`None` = `auto`).
    pub insets: [Option<Inset>; 4],
    /// Its nearest scroll container (`None` = the viewport).
    pub scroller: Option<NodeId>,
}

/// An inset: `px + fraction × the scrollport's size on that axis`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inset {
    pub px: f32,
    pub fraction: f32,
}

impl Inset {
    pub fn resolve(self, size: f32) -> f32 {
        self.px + self.fraction * size
    }
}

/// A box's nearest link and the clip since it, for a box with a pin on its
/// chain (compat round 5 4b).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub link: Link,
    pub local_clip: Option<Rect>,
}

/// Every scroll container under a layout root, and which container each
/// box scrolls in (boxes outside any container aren't listed — their clip
/// is the clip table's). From compat round 5 4b also every pin and, for
/// each box with a pin on its chain, its [`Frame`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScrollTable {
    boxes: HashMap<NodeId, ScrollBox>,
    members: HashMap<BoxKey, ScrollMember>,
    pins: HashMap<NodeId, Pin>,
    frames: HashMap<BoxKey, Frame>,
}

impl ScrollTable {
    /// The scroll container `node`, if it is one.
    pub fn scroll_box(&self, node: NodeId) -> Option<&ScrollBox> {
        self.boxes.get(&node)
    }

    /// The scrollable overflow rectangle of the scroll container `node`.
    pub fn scroll_extent(&self, node: NodeId) -> Option<Rect> {
        self.boxes.get(&node).map(|b| b.extent)
    }

    /// The nearest scroll container the boxes of `node` scroll in.
    pub fn member(&self, node: impl Into<BoxKey>) -> Option<ScrollMember> {
        self.members.get(&node.into()).copied()
    }

    /// Every scroll container (any order).
    pub fn containers(&self) -> impl Iterator<Item = (NodeId, &ScrollBox)> {
        self.boxes.iter().map(|(&id, b)| (id, b))
    }

    /// `node` and the scroll containers it scrolls in, innermost first —
    /// `node` itself first when it is a container. Empty when it scrolls
    /// in nothing and is no container.
    pub fn chain(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut next = if self.boxes.contains_key(&node) {
            Some(node)
        } else {
            self.member(node).map(|m| m.container)
        };
        while let Some(id) = next {
            // A malformed table can't loop: one tree walk makes it.
            if out.len() > crate::dom::MAX_DOM_DEPTH || out.contains(&id) {
                break;
            }
            out.push(id);
            next = self.boxes.get(&id).and_then(|b| b.parent);
        }
        out
    }

    /// The pin `node`, if it is one.
    pub fn pin(&self, node: NodeId) -> Option<&Pin> {
        self.pins.get(&node)
    }

    /// Every pin (any order).
    pub fn pins(&self) -> impl Iterator<Item = (NodeId, &Pin)> {
        self.pins.iter().map(|(&id, p)| (id, p))
    }

    pub fn has_pins(&self) -> bool {
        !self.pins.is_empty()
    }

    /// The nearest link of the boxes of `node` when a pin is on their
    /// chain (`None` for every other box — `member` describes those).
    pub fn frame(&self, node: impl Into<BoxKey>) -> Option<Frame> {
        if self.pins.is_empty() {
            return None;
        }
        self.frames.get(&node.into()).copied()
    }

    /// Whether the boxes of `node` sit in a box fixed to the window: the
    /// page's scroll doesn't move them.
    pub fn is_fixed(&self, node: impl Into<BoxKey>) -> bool {
        let mut next = self.frame(node).map(|frame| frame.link);
        // (A malformed table can't loop: one tree walk makes it.)
        for _ in 0..crate::dom::MAX_DOM_DEPTH {
            let Some(link) = next else { return false };
            if let Link::Pin(id) = link
                && self.pin(id).is_some_and(|pin| pin.kind == PinKind::Fixed)
            {
                return true;
            }
            next = self.outer_of(link);
        }
        false
    }

    /// The link `link` itself moves with (`None` = the page).
    pub fn outer_of(&self, link: Link) -> Option<Link> {
        match link {
            Link::Scroll(id) => self.boxes.get(&id).and_then(|b| b.outer),
            Link::Pin(id) => self.pins.get(&id).and_then(|p| p.outer),
        }
    }

    /// Number of scroll containers.
    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }
}

/// The effective clip of every box under `root`. Iterative (layout trees
/// are as deep as the DOM); one visit per box.
pub fn compute_clips(root: &LayoutBox) -> ClipTable {
    compute_clips_and_scrolls(root).0
}

/// [`compute_clips`] and the [`ScrollTable`] of the same walk.
pub fn compute_clips_and_scrolls(root: &LayoutBox) -> (ClipTable, ScrollTable) {
    let mut table = ClipTable::default();
    let mut scrolls = ScrollTable::default();
    // Bottom / right edges of what scrolls in each container, folded into
    // the extents at the end (a container is entered before its content).
    let mut reach: HashMap<NodeId, (f32, f32)> = HashMap::new();
    let mut sticky_in_scroller: Vec<(NodeId, NodeId)> = Vec::new();
    let mut stack = vec![(root, Context::default())];
    while let Some((layout_box, context)) = stack.pop() {
        let mut records = Records {
            table: &mut table,
            scrolls: &mut scrolls,
            reach: &mut reach,
            sticky_in_scroller: &mut sticky_in_scroller,
        };
        let inner = visit(layout_box, &context, &mut records);
        for child in layout_box.children.iter().rev() {
            stack.push((child, inner));
        }
    }
    for (id, (right, bottom)) in reach {
        if let Some(scroll_box) = scrolls.boxes.get_mut(&id) {
            let port = scroll_box.port;
            scroll_box.extent = Rect {
                x: port.x,
                y: port.y,
                width: (port.x + port.width).max(right) - port.x,
                height: (port.y + port.height).max(bottom) - port.y,
            };
        }
    }
    // A sticky box right inside its scroller is held by the scroller's
    // scrollable content, not its (port-sized) content box.
    for (pin, scroller) in sticky_in_scroller {
        let extent = scrolls.boxes.get(&scroller).map(|b| b.extent);
        if let (
            Some(extent),
            Some(Pin {
                kind: PinKind::Sticky(sticky),
                ..
            }),
        ) = (extent, scrolls.pins.get_mut(&pin))
        {
            sticky.bounds = extent;
        }
    }
    (table, scrolls)
}

/// What a box inherits from its ancestors.
#[derive(Clone, Copy)]
struct Context {
    /// Clip for in-flow (static/relative/sticky) boxes.
    flow: Option<Rect>,
    /// Clip for `position: absolute` boxes.
    abs: Option<Rect>,
    /// Clip for `position: fixed` boxes under a `transform` / `filter` /
    /// `contain` ancestor (`fixed_contained`); a fixed box without one
    /// escapes every clip (compat round 5 4b).
    fixed: Option<Rect>,
    fixed_contained: bool,
    /// The nearest scroll container of in-flow / absolute / contained fixed
    /// boxes, and the clip since its port (P2 — same containing-block rules
    /// as the clip).
    flow_scroll: Scroll,
    abs_scroll: Scroll,
    fixed_scroll: Scroll,
    /// The paint walk's inherited matrix (ancestors' transforms).
    matrix: Affine,
    /// The parent element's content box in table space (a sticky child's
    /// containing block), and the parent when it is a scroll container.
    parent_content: Option<Rect>,
    parent_scroller: Option<NodeId>,
    /// The parent is a table, or a row or a group in one: a row or a group
    /// here is the table's (elsewhere it is a block).
    in_table: bool,
}

#[derive(Clone, Copy, Default)]
struct Scroll {
    container: Option<NodeId>,
    local: Option<Rect>,
    /// The nearest link (container or pin) and the clip since it; whether
    /// a pin is on the chain (compat round 5 4b).
    link: Option<Link>,
    link_local: Option<Rect>,
    pinned: bool,
}

impl Scroll {
    /// Add a clip met on the way down.
    fn cut(&mut self, rect: Rect) {
        self.local = Some(meet(self.local, rect));
        self.link_local = Some(meet(self.link_local, rect));
    }
}

impl Default for Context {
    fn default() -> Self {
        Self {
            flow: None,
            abs: None,
            fixed: None,
            fixed_contained: false,
            flow_scroll: Scroll::default(),
            abs_scroll: Scroll::default(),
            fixed_scroll: Scroll::default(),
            matrix: Affine::IDENTITY,
            parent_content: None,
            parent_scroller: None,
            in_table: false,
        }
    }
}

/// Where [`visit`] writes.
struct Records<'a> {
    table: &'a mut ClipTable,
    scrolls: &'a mut ScrollTable,
    reach: &'a mut HashMap<NodeId, (f32, f32)>,
    sticky_in_scroller: &'a mut Vec<(NodeId, NodeId)>,
}

/// Record `layout_box`'s own clip and return what its children inherit.
fn visit(layout_box: &LayoutBox, context: &Context, records: &mut Records<'_>) -> Context {
    let Records {
        table,
        scrolls,
        reach,
        sticky_in_scroller,
    } = records;
    let matrix = context.matrix.compose(transform_for(layout_box));
    let Some(node) = layout_box.styled_node() else {
        // Anonymous boxes are in-flow and clip nothing.
        return Context { matrix, ..*context };
    };
    let position = keyword(node, "position");
    let (mut own, mut scroll) = match position {
        Some("absolute") => (context.abs, context.abs_scroll),
        Some("fixed") if context.fixed_contained => (context.fixed, context.fixed_scroll),
        Some("fixed") => (None, Scroll::default()),
        _ => (context.flow, context.flow_scroll),
    };
    let axis_aligned = matrix.is_axis_aligned();
    let border = layout_box.dimensions.border_box();
    // A pin (element boxes only — a generated box carries its host's id):
    // what it and its content move with from here on.
    if node.pseudo.is_none() {
        let kind = match position {
            Some("fixed") if !context.fixed_contained => Some(PinKind::Fixed),
            Some("sticky") if axis_aligned => {
                sticky_box(layout_box, node, matrix, context, scroll.container)
            }
            _ => None,
        };
        if let Some(kind) = kind {
            scrolls.pins.insert(
                node.node_id,
                Pin {
                    kind,
                    outer: scroll.link,
                    outer_clip: scroll.link_local,
                },
            );
            if let (PinKind::Sticky(_), Some(parent)) = (kind, context.parent_scroller) {
                sticky_in_scroller.push((node.node_id, parent));
            }
            scroll.link = Some(Link::Pin(node.node_id));
            scroll.link_local = None;
            scroll.pinned = true;
        }
    }
    if axis_aligned
        && matches!(position, Some("absolute" | "fixed"))
        && let Some(rect) = clip_rect(node, border)
    {
        let rect = map_rect(matrix, rect);
        own = Some(meet(own, rect));
        scroll.cut(rect);
    }
    if axis_aligned && let Some(rect) = clip_path_inset(node, border) {
        let rect = map_rect(matrix, rect);
        own = Some(meet(own, rect));
        scroll.cut(rect);
    }
    let key = BoxKey::of(node);
    if let Some(rect) = own {
        table.clips.insert(key, rect);
    }
    if scroll.pinned
        && let Some(link) = scroll.link
    {
        scrolls.frames.insert(
            key,
            Frame {
                link,
                local_clip: scroll.link_local,
            },
        );
    }
    if let Some(container) = scroll.container {
        scrolls.members.insert(
            key,
            ScrollMember {
                container,
                local_clip: scroll.local,
            },
        );
        // What scrolls in the container makes its extent (a box under a
        // rotation has no axis-aligned rectangle to add — like its clip).
        if axis_aligned {
            let page = map_rect(matrix, border);
            let shown = match scroll.local {
                None => Some(page),
                Some(clip) => intersect(page, clip),
            };
            if let Some(shown) = shown {
                let edge = reach.entry(container).or_insert((f32::MIN, f32::MIN));
                edge.0 = edge.0.max(shown.x + shown.width);
                edge.1 = edge.1.max(shown.y + shown.height);
            }
        }
    }

    // Descendants: an out-of-flow box restarts the flow clip from its own.
    let mut inner = Context {
        flow: own,
        flow_scroll: scroll,
        matrix,
        parent_content: axis_aligned.then(|| map_rect(matrix, layout_box.dimensions.content)),
        parent_scroller: None,
        in_table: matches!(layout_box.box_type, BoxType::TableNode(_)),
        ..*context
    };
    let is_row = context.in_table && super::table::is_row_or_group(node);
    if is_row {
        // A cell or a row sticks within its table, and a row cuts nothing.
        inner.parent_content = context.parent_content;
        inner.parent_scroller = context.parent_scroller;
        inner.in_table = true;
    }
    if axis_aligned
        && !is_row
        && let Some((rect, scroller)) = overflow_clip(layout_box, node)
    {
        let rect = map_rect(matrix, rect);
        inner.flow = Some(meet(inner.flow, rect));
        // A generated box clips but isn't a scroll container: the scroll
        // tables (and every consumer of a container id — groups, JS,
        // the agent's plan) are by element.
        match scroller.filter(|_| node.pseudo.is_none()) {
            Some(user_scrollable) => {
                scrolls.boxes.insert(
                    node.node_id,
                    ScrollBox {
                        port: rect,
                        extent: rect,
                        user_scrollable,
                        parent: scroll.container,
                        local_clip: scroll.local,
                        outer: scroll.link,
                        outer_clip: scroll.link_local,
                    },
                );
                inner.flow_scroll = Scroll {
                    container: Some(node.node_id),
                    local: None,
                    link: Some(Link::Scroll(node.node_id)),
                    link_local: None,
                    pinned: scroll.pinned,
                };
                inner.parent_scroller = Some(node.node_id);
            }
            None => inner.flow_scroll.cut(rect),
        }
    }
    if matches!(position, Some("relative" | "absolute" | "fixed" | "sticky")) {
        inner.abs = inner.flow;
        inner.abs_scroll = inner.flow_scroll;
    }
    if node.pseudo.is_none() && super::establishes_fixed_containing_block(node) {
        inner.fixed = inner.flow;
        inner.fixed_scroll = inner.flow_scroll;
        inner.fixed_contained = true;
    }
    inner
}

/// The sticky geometry of `node`'s box, or `None` when every inset is
/// `auto` (it is then just a relatively positioned box at rest).
fn sticky_box(
    layout_box: &LayoutBox,
    node: &NodeStyle,
    matrix: Affine,
    context: &Context,
    scroller: Option<NodeId>,
) -> Option<PinKind> {
    let inset = |name: &str| {
        super::length_like(node, name).map(|length| {
            let px = length.resolve(0.0);
            Inset {
                px,
                fraction: (length.resolve(1000.0) - px) / 1000.0,
            }
        })
    };
    let insets = [inset("top"), inset("right"), inset("bottom"), inset("left")];
    if insets.iter().all(Option::is_none) {
        return None;
    }
    let border = map_rect(matrix, layout_box.dimensions.border_box());
    let margin = map_rect(matrix, layout_box.dimensions.margin_box());
    Some(PinKind::Sticky(StickyBox {
        border,
        margin,
        bounds: context.parent_content.unwrap_or(margin),
        insets,
        scroller,
    }))
}

/// `a ∩ b` where `None` = unclipped; an empty intersection is a zero-size
/// clip at `b` (hides everything).
fn meet(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        None => b,
        Some(a) => intersect(a, b).unwrap_or(Rect {
            x: b.x,
            y: b.y,
            width: 0.0,
            height: 0.0,
        }),
    }
}

/// `rect` under an axis-aligned `matrix` (negative scale flips normalised).
fn map_rect(matrix: Affine, rect: Rect) -> Rect {
    if matrix.is_identity() {
        return rect;
    }
    let (x0, y0) = matrix.apply_point(rect.x, rect.y);
    let (x1, y1) = matrix.apply_point(rect.x + rect.width, rect.y + rect.height);
    Rect {
        x: x0.min(x1),
        y: y0.min(y1),
        width: (x1 - x0).abs(),
        height: (y1 - y0).abs(),
    }
}

/// Half-extent of an unclipped axis (a one-axis `overflow: clip`): far past
/// any layout coordinate (±`MAX_LAYOUT_COORDINATE`), small enough to keep
/// f32 sums exact to the pixel.
const UNBOUNDED: f32 = 1.0e8;

/// The padding-box clip `overflow` puts on `node`'s descendants, if any,
/// and whether that makes it a scroll container: `Some(user_scrollable)`
/// unless the clipping axes are `clip` (after the computed-value rule an
/// axis pair is either both in {`visible`, `clip`} or both scrollable).
fn overflow_clip(layout_box: &LayoutBox, node: &NodeStyle) -> Option<(Rect, Option<bool>)> {
    if let NodeType::Element(element) = &node.node_type
        && (element.tag_name.eq_ignore_ascii_case("html")
            || element.tag_name.eq_ignore_ascii_case("body"))
    {
        return None;
    }
    if is_inline_non_replaced(node) {
        return None;
    }
    let axis = |name: &str| keyword(node, name).or_else(|| keyword(node, "overflow"));
    let (x, y) = (axis("overflow-x"), axis("overflow-y"));
    let clips =
        |k: Option<&str>| matches!(k, Some("hidden" | "clip" | "scroll" | "auto" | "overlay"));
    let (clip_x, clip_y) = match (clips(x), clips(y)) {
        (false, false) => return None,
        // `visible` next to anything but `clip` computes to `auto`.
        (true, false) => (true, x != Some("clip")),
        (false, true) => (y != Some("clip"), true),
        (true, true) => (true, true),
    };
    let scrolls = |k: Option<&str>| matches!(k, Some("hidden" | "scroll" | "auto" | "overlay"));
    let user = |k: Option<&str>| matches!(k, Some("scroll" | "auto" | "overlay"));
    let scroller = (scrolls(x) || scrolls(y)).then(|| user(x) || user(y));
    let padding = layout_box.dimensions.padding_box();
    let rect = Rect {
        x: if clip_x { padding.x } else { -UNBOUNDED },
        y: if clip_y { padding.y } else { -UNBOUNDED },
        width: if clip_x {
            padding.width
        } else {
            2.0 * UNBOUNDED
        },
        height: if clip_y {
            padding.height
        } else {
            2.0 * UNBOUNDED
        },
    };
    Some((rect, scroller))
}

/// `clip: rect(top, right, bottom, left)` — offsets from the border box's
/// top-left; `auto` is that side's own edge. An edge in a unit the style
/// pass didn't resolve (only px reach here in practice) drops the clip —
/// not clipping is the safe side.
fn clip_rect(node: &NodeStyle, border: Rect) -> Option<Rect> {
    let Some(Value::ClipBox(clip)) = node.value("clip") else {
        return None;
    };
    if clip.function != ClipFunction::Rect {
        return None;
    }
    let edge = |edge: ClipEdge, auto: f32| match edge {
        ClipEdge::Auto => Some(auto),
        ClipEdge::Length(v, Unit::Px) => Some(v),
        ClipEdge::Length(..) => None,
    };
    let [top, right, bottom, left] = clip.edges;
    let top = edge(top, 0.0)?;
    let right = edge(right, border.width)?;
    let bottom = edge(bottom, border.height)?;
    let left = edge(left, 0.0)?;
    Some(Rect {
        x: border.x + left,
        y: border.y + top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    })
}

/// `clip-path: inset(top right bottom left)` on the border box (`%` of its
/// height for top/bottom, width for left/right). Other shapes are out of
/// scope (no clip).
fn clip_path_inset(node: &NodeStyle, border: Rect) -> Option<Rect> {
    let Some(Value::ClipBox(clip)) = node.value("clip-path") else {
        return None;
    };
    if clip.function != ClipFunction::Inset {
        return None;
    }
    let inset = |edge: ClipEdge, basis: f32| match edge {
        ClipEdge::Auto => Some(0.0),
        ClipEdge::Length(v, Unit::Px) => Some(v),
        ClipEdge::Length(v, Unit::Percent) => Some(v / 100.0 * basis),
        ClipEdge::Length(..) => None,
    };
    let [top, right, bottom, left] = clip.edges;
    let top = inset(top, border.height)?;
    let right = inset(right, border.width)?;
    let bottom = inset(bottom, border.height)?;
    let left = inset(left, border.width)?;
    Some(Rect {
        x: border.x + left,
        y: border.y + top,
        width: (border.width - left - right).max(0.0),
        height: (border.height - top - bottom).max(0.0),
    })
}

/// `overflow` doesn't apply to inline boxes. Inline-level here is the
/// layout's own test (`display` or, unset, the phrasing-tag list), minus
/// what it lays out as a block anyway: `inline-block`, replaced/form
/// controls, out-of-flow or floated boxes (blockified), and a phrasing tag
/// that is a table cell as wide as what is in it.
fn is_inline_non_replaced(node: &NodeStyle) -> bool {
    let is_cell = keyword(node, "display") == Some("table-cell")
        && matches!(node.value("width"), None | Some(Value::Keyword(_)));
    if is_cell
        || !super::inline::is_inline_node(node)
        || super::inline::is_inline_block(node)
        || matches!(keyword(node, "position"), Some("absolute" | "fixed"))
        || matches!(keyword(node, "float"), Some("left" | "right"))
    {
        return false;
    }
    match &node.node_type {
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => false,
        NodeType::Element(e) => !matches!(
            e.tag_name.as_str(),
            "img" | "canvas" | "svg" | "iframe" | "input" | "select" | "textarea" | "button"
        ),
        NodeType::Text(_) => true,
    }
}

fn keyword<'a>(node: &'a NodeStyle, name: &str) -> Option<&'a str> {
    match node.value(name) {
        Some(Value::Keyword(k)) => Some(k.as_str()),
        _ => None,
    }
}

/// `a ∩ b`, or `None` when they share no area (touching edges included).
pub fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > left && bottom > top).then_some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{css, html, style};

    /// Lay out `body` (inside `<html><body>`) with `css` at 400×300 and
    /// return the clip table plus the layout tree.
    fn clips(css_source: &str, body: &str) -> (ClipTable, LayoutBox) {
        let source = format!("<html><head></head><body>{body}</body></html>");
        let document = html::parse(&source).unwrap();
        let root = *document.roots().last().unwrap();
        let sheet = css::parse(css_source).unwrap();
        let styled = style::style_tree(&document, root, &[sheet]);
        let layout = crate::layout::layout_tree_with_viewport(&styled, 400.0, Some(300.0));
        (compute_clips(&layout), layout)
    }

    /// The first box of the element with `id`.
    fn find<'a>(layout: &'a LayoutBox, id: &str) -> &'a LayoutBox {
        fn walk<'a>(b: &'a LayoutBox, id: &str) -> Option<&'a LayoutBox> {
            if let Some(node) = b.styled_node()
                && let NodeType::Element(e) = &node.node_type
                && e.attributes.get("id").map(String::as_str) == Some(id)
            {
                return Some(b);
            }
            b.children.iter().find_map(|c| walk(c, id))
        }
        walk(layout, id).unwrap_or_else(|| panic!("no box #{id}"))
    }

    fn clip_of(table: &ClipTable, layout: &LayoutBox, id: &str) -> Option<Rect> {
        table.clip_of(find(layout, id).styled_node().unwrap().node_id)
    }

    /// The clip of the first text box under `#id`.
    fn text_clip_of(table: &ClipTable, layout: &LayoutBox, id: &str) -> Option<Rect> {
        fn text(b: &LayoutBox) -> Option<&NodeStyle> {
            match b.styled_node() {
                Some(n) if matches!(n.node_type, NodeType::Text(_)) => Some(n),
                _ => b.children.iter().find_map(text),
            }
        }
        table.clip_of(text(find(layout, id)).expect("a text box").node_id)
    }

    const BOX: &str = "#c { width: 100px; height: 50px; overflow: hidden; }";

    #[test]
    fn overflow_hidden_clips_descendants_to_padding_box_not_itself() {
        let (table, layout) = clips(
            "body { margin: 0 } #c { width: 100px; height: 50px; padding: 5px; overflow: hidden; border: 2px solid; }",
            "<div id=c><div id=k style='height:200px'>x</div></div>",
        );
        assert_eq!(
            clip_of(&table, &layout, "c"),
            None,
            "a box doesn't clip itself"
        );
        assert_eq!(
            clip_of(&table, &layout, "k"),
            Some(Rect {
                x: 2.0,
                y: 2.0,
                width: 110.0,
                height: 60.0
            })
        );
    }

    /// A phrasing tag clips as a cell that is as wide as what is in it, and as a
    /// flex or grid box.
    #[test]
    fn a_phrasing_tag_that_is_a_cell_clips() {
        for (display, clips_it) in [
            ("table-cell", true),
            ("table-cell; width: 20px", false),
            ("flex", true),
            ("grid", true),
            ("inline", false),
        ] {
            let (table, layout) = clips(
                &format!("#c {{ display: {display}; overflow: hidden }}"),
                "<div><strong id=c><a id=k>x</a></strong></div>",
            );
            assert_eq!(
                clip_of(&table, &layout, "k").is_some(),
                clips_it,
                "{display}"
            );
        }
    }

    #[test]
    fn two_value_overflow_hidden_auto_clips_both_axes() {
        // `overflow: hidden auto` (compat round 4 step 5a): both axes clip
        // (`auto` scrolls — it clips too). `overflow: hidden visible` also
        // clips both: `visible` next to `hidden` computes to `auto`.
        for value in ["hidden auto", "hidden visible"] {
            let (table, layout) = clips(
                &format!(
                    "body {{ margin: 0 }} #c {{ width: 100px; height: 50px; overflow: {value}; }}"
                ),
                "<div id=c><div id=k style='height:200px; width:300px'>x</div></div>",
            );
            assert_eq!(
                clip_of(&table, &layout, "k"),
                Some(Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 50.0
                }),
                "{value}"
            );
        }
    }

    #[test]
    fn static_overflow_parent_does_not_clip_absolute_child() {
        // The absolute child's containing block is outside the overflow box.
        let (table, layout) = clips(
            BOX,
            "<div id=c><span id=a style='position:absolute;top:0;left:0'>x</span></div>",
        );
        assert_eq!(clip_of(&table, &layout, "a"), None);
        assert_eq!(text_clip_of(&table, &layout, "a"), None);
    }

    #[test]
    fn relative_wrapper_lets_overflow_clip_absolute_grandchild() {
        // A tree-wrapping painter would get this wrong: the absolute span is
        // painted in a z-layer, but its containing block (the relative div)
        // is inside the overflow box.
        let (table, layout) = clips(
            BOX,
            "<div id=c><div style='position:relative'><span id=a style='position:absolute'>x</span></div></div>",
        );
        let c = find(&layout, "c").dimensions.padding_box();
        assert_eq!(clip_of(&table, &layout, "a"), Some(c));
        assert_eq!(text_clip_of(&table, &layout, "a"), Some(c));
    }

    #[test]
    fn positioned_overflow_box_clips_its_absolute_children() {
        let (table, layout) = clips(
            "#c { position: relative; width: 100px; height: 50px; overflow: hidden; }",
            "<div id=c><span id=a style='position:absolute;left:150px'>x</span></div>",
        );
        let c = find(&layout, "c").dimensions.padding_box();
        assert_eq!(clip_of(&table, &layout, "a"), Some(c));
    }

    #[test]
    fn a_row_cuts_what_is_in_it_only_outside_a_table() {
        let css = "#r { display: table-row; width: 20px; height: 20px; overflow: hidden }
            #a { width: 100px; height: 100px }";
        let (table, layout) = clips(css, "<div id=r><p id=a>x</p></div>");
        let row = find(&layout, "r").dimensions.padding_box();
        assert_eq!(clip_of(&table, &layout, "a"), Some(row));
        let (table, layout) = clips(
            css,
            "<table><tr id=r><td id=t><p id=a>x</p></td></tr></table>",
        );
        assert_eq!(clip_of(&table, &layout, "a"), None);
    }

    #[test]
    fn fixed_child_escapes_overflow_clip() {
        let (table, layout) = clips(
            "#c { position: relative; width: 100px; height: 50px; overflow: hidden; }",
            "<div id=c><div id=f style='position:fixed;top:0'>x</div></div>",
        );
        assert_eq!(clip_of(&table, &layout, "f"), None);
        assert_eq!(text_clip_of(&table, &layout, "f"), None);
    }

    #[test]
    fn transformed_box_is_not_a_containing_block_here() {
        // Chrome: a transform makes the box the containing block of its
        // absolute children (so its overflow would clip them). Our layout
        // doesn't place them that way, so the clip doesn't follow either.
        let (table, layout) = clips(
            "#c { width: 100px; height: 50px; overflow: hidden; transform: translateX(1px); }",
            "<div id=c><div id=a style='position:absolute;top:0'>x</div></div>",
        );
        assert_eq!(clip_of(&table, &layout, "a"), None);
    }

    #[test]
    fn absolute_box_resets_flow_clip_for_its_text() {
        // A dropdown: absolute inside a static overflow box whose containing
        // block is outside it. Its background and its text must agree —
        // both unclipped (before the reset, the text inherited the static
        // box's flow clip and vanished while the background showed).
        let (table, layout) = clips(
            "#c { width: 100px; height: 10px; overflow: hidden; } #d { position: absolute; top: 40px; background: red; }",
            "<div style='position:relative'><div id=c><div id=d>menu item</div></div></div>",
        );
        assert_eq!(clip_of(&table, &layout, "d"), None);
        assert_eq!(text_clip_of(&table, &layout, "d"), None);
    }

    #[test]
    fn nested_clips_intersect() {
        let (table, layout) = clips(
            "body { margin: 0 } #o { width: 100px; height: 100px; overflow: hidden; } #i { margin-left: 50px; width: 100px; height: 30px; overflow: hidden; }",
            "<div id=o><div id=i><div id=k>x</div></div></div>",
        );
        assert_eq!(
            clip_of(&table, &layout, "k"),
            Some(Rect {
                x: 50.0,
                y: 0.0,
                width: 50.0,
                height: 30.0
            })
        );
    }

    #[test]
    fn overflow_x_hidden_clips_both_axes() {
        // `overflow-y: visible` next to `hidden` computes to `auto`.
        let (table, layout) = clips(
            "#c { width: 100px; height: 50px; overflow-x: hidden; }",
            "<div id=c><div id=k>x</div></div>",
        );
        assert_eq!(
            clip_of(&table, &layout, "k"),
            Some(find(&layout, "c").dimensions.padding_box())
        );
    }

    #[test]
    fn overflow_x_clip_with_visible_y_clips_one_axis() {
        let (table, layout) = clips(
            "#c { width: 100px; height: 50px; overflow-x: clip; overflow-y: visible; }",
            "<div id=c><div id=k>x</div></div>",
        );
        let clip = clip_of(&table, &layout, "k").unwrap();
        let c = find(&layout, "c").dimensions.padding_box();
        assert_eq!((clip.x, clip.width), (c.x, c.width));
        assert!(clip.height > 1.0e6, "y is unclipped: {clip:?}");
    }

    #[test]
    fn inline_overflow_hidden_does_not_clip() {
        let (table, layout) = clips(
            "#c { overflow: hidden; width: 1px; height: 1px; }",
            "<p><span id=c>long inline text</span></p>",
        );
        assert_eq!(text_clip_of(&table, &layout, "c"), None);
    }

    #[test]
    fn body_overflow_hidden_does_not_clip_page() {
        let (table, layout) = clips(
            "html, body { height: 100%; overflow: hidden; }",
            "<div id=k style='margin-top:1000px'>far below</div>",
        );
        assert_eq!(clip_of(&table, &layout, "k"), None);
        assert!(table.is_empty());
    }

    #[test]
    fn sr_only_clip_rect_is_zero_area_for_the_box_and_its_text() {
        let (table, layout) = clips(
            ".sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }",
            "<a id=s class=sr href='#m'>Skip to content</a>",
        );
        for clip in [
            clip_of(&table, &layout, "s").unwrap(),
            text_clip_of(&table, &layout, "s").unwrap(),
        ] {
            assert_eq!(clip.width * clip.height, 0.0, "{clip:?}");
        }
    }

    #[test]
    fn clip_rect_on_static_box_is_ignored() {
        let (table, layout) = clips(
            "#c { clip: rect(0 0 0 0); }",
            "<div id=c>still visible</div>",
        );
        assert_eq!(text_clip_of(&table, &layout, "c"), None);
    }

    #[test]
    fn clip_rect_auto_edges_are_the_border_box() {
        let (table, layout) = clips(
            "#c { position: absolute; top: 0; left: 0; width: 100px; height: 50px; clip: rect(10px, auto, auto, 20px); }",
            "<div id=c>x</div>",
        );
        let b = find(&layout, "c").dimensions.border_box();
        assert_eq!(
            clip_of(&table, &layout, "c"),
            Some(Rect {
                x: b.x + 20.0,
                y: b.y + 10.0,
                width: b.width - 20.0,
                height: b.height - 10.0
            })
        );
    }

    #[test]
    fn clip_path_inset_50_hides_subtree() {
        let (table, layout) = clips(
            "#c { width: 100px; height: 50px; clip-path: inset(50%); }",
            "<div id=c><div id=k>x</div></div>",
        );
        for clip in [clip_of(&table, &layout, "c"), clip_of(&table, &layout, "k")] {
            let clip = clip.unwrap();
            assert_eq!(clip.width * clip.height, 0.0, "{clip:?}");
        }
    }

    #[test]
    fn translated_carousel_track_keeps_the_viewport_clip() {
        // The track moves; the window's clip stays where the window is.
        let (table, layout) = clips(
            "body { margin: 0 } #w { width: 100px; height: 40px; overflow: hidden; } #t { width: 300px; transform: translateX(-100px); }",
            "<div id=w><div id=t><div id=k>slide</div></div></div>",
        );
        assert_eq!(
            clip_of(&table, &layout, "k"),
            Some(Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 40.0
            })
        );
    }

    #[test]
    fn scaled_overflow_box_clips_in_page_space() {
        let (table, layout) = clips(
            "body { margin: 0 } #c { width: 100px; height: 40px; overflow: hidden; transform: scale(2); }",
            "<div id=c><div id=k>x</div></div>",
        );
        // Scaled about the centre (50, 20): 200×80 at (-50, -20).
        assert_eq!(
            clip_of(&table, &layout, "k"),
            Some(Rect {
                x: -50.0,
                y: -20.0,
                width: 200.0,
                height: 80.0
            })
        );
    }

    #[test]
    fn rotated_ancestor_skips_clip() {
        // A clip under a rotation would be a rotated quad: not applied (the
        // content overflows rather than vanishing).
        let (table, layout) = clips(
            "#r { transform: rotate(10deg); } #c { width: 100px; height: 40px; overflow: hidden; }",
            "<div id=r><div id=c><div id=k>x</div></div></div>",
        );
        assert_eq!(clip_of(&table, &layout, "k"), None);
    }

    #[test]
    fn scroll_extent_is_stored_per_scroll_container() {
        // Compat round 5 P2: a scrolling sidebar holding a 500px list and a
        // nested `overflow: hidden` box; an `overflow: clip` box is no scroll
        // container; a static overflow box doesn't hold its absolute child.
        let (_, scrolls, layout) = clips_and_scrolls(
            "body { margin: 0 } \
             #side { width: 100px; height: 200px; padding: 10px; overflow: auto; } \
             #list { height: 500px; } \
             #inner { height: 50px; overflow: hidden; } \
             #tall { height: 300px; margin-top: -40px; } \
             #cut { height: 20px; overflow: clip; } \
             #esc { position: absolute; top: 900px; }",
            "<div id=side><div id=list>items</div><div id=inner><div id=tall>x</div></div>\
             <div id=cut><div id=k style='height:90px'>y</div></div><span id=esc>far</span></div>",
        );
        let id = |name: &str| find(&layout, name).styled_node().unwrap().node_id;
        let side = scrolls.scroll_box(id("side")).expect("auto scrolls");
        assert_eq!(side.port, rect(0.0, 0.0, 120.0, 220.0));
        assert!(side.user_scrollable && side.parent.is_none());
        // Content: list 500 + inner 50 + cut 20 from y 10 — bottom 580. The
        // absolute span's containing block is outside: it doesn't count.
        assert_eq!(side.extent, rect(0.0, 0.0, 120.0, 580.0));
        assert_eq!(scrolls.scroll_extent(id("side")), Some(side.extent));
        assert_eq!(side.max_scroll_y(), 360.0);
        let inner = scrolls.scroll_box(id("inner")).expect("hidden scrolls too");
        assert!(!inner.user_scrollable, "a wheel doesn't scroll hidden");
        assert_eq!(inner.parent, Some(id("side")));
        // `#tall` starts 40px above the port: cut at the top edge.
        assert_eq!(inner.extent.y, inner.port.y);
        assert_eq!(inner.extent.height, 260.0);
        assert!(
            scrolls.scroll_box(id("cut")).is_none(),
            "clip doesn't scroll"
        );
        assert_eq!(scrolls.len(), 2);
        // Members: the box scrolls in its nearest container; the clip
        // between the port and it (the `clip` box) travels with it.
        let k = scrolls.member(id("k")).unwrap();
        assert_eq!(k.container, id("side"));
        assert_eq!(
            k.local_clip,
            Some(find(&layout, "cut").dimensions.padding_box())
        );
        assert_eq!(scrolls.member(id("tall")).unwrap().container, id("inner"));
        assert!(scrolls.member(id("esc")).is_none());
        assert!(scrolls.member(id("side")).is_none());
    }

    /// [`clips`] plus the scroll table.
    fn clips_and_scrolls(css_source: &str, body: &str) -> (ClipTable, ScrollTable, LayoutBox) {
        let source = format!("<html><head></head><body>{body}</body></html>");
        let document = html::parse(&source).unwrap();
        let root = *document.roots().last().unwrap();
        let sheet = css::parse(css_source).unwrap();
        let styled = style::style_tree(&document, root, &[sheet]);
        let layout = crate::layout::layout_tree_with_viewport(&styled, 400.0, Some(300.0));
        let (clips, scrolls) = compute_clips_and_scrolls(&layout);
        (clips, scrolls, layout)
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn intersect_overlapping_disjoint_and_touching_rects() {
        assert_eq!(
            intersect(rect(0.0, 0.0, 10.0, 10.0), rect(5.0, 5.0, 10.0, 10.0)),
            Some(rect(5.0, 5.0, 5.0, 5.0))
        );
        assert_eq!(
            intersect(rect(0.0, 0.0, 10.0, 10.0), rect(20.0, 0.0, 5.0, 5.0)),
            None
        );
        // Sharing an edge is no area.
        assert_eq!(
            intersect(rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 0.0, 5.0, 5.0)),
            None
        );
        // A zero-area clip hides everything.
        assert_eq!(
            intersect(rect(0.0, 0.0, 10.0, 10.0), rect(2.0, 2.0, 0.0, 0.0)),
            None
        );
    }
}
