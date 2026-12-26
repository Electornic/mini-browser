use super::*;

/// The frame's element scroll offsets (compat round 5 1c — docs/compat-
/// round5.md "1c", D4): `(scrollLeft, scrollTop)` per scroll container,
/// in a `BTreeMap` so every walk is deterministic. Like the page's own
/// scroll (`BrowserState::scroll_offset`), it is frame input, **not** part
/// of the view cache: the display list keeps unscrolled coordinates with
/// each container's content in a `DisplayCommand::ScrollGroup`, and paint
/// ([`apply_scroll`]), the hit test, clips, links, the caret, JS geometry
/// and the agent's reach all read the offsets from here — scrolling never
/// restyles or relays out. A container absent from the map is at (0, 0).
///
/// From compat round 5 4b it also carries the page's own scroll and the
/// page area's size (`with_page`) — what pinned boxes (`position: fixed` /
/// `sticky`, `layout::Pin`) move against. Those two don't make the state
/// non-empty: [`Self::is_empty`] is about element offsets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScrollState {
    boxes: std::collections::BTreeMap<NodeId, (f32, f32)>,
    page: f32,
    pub(super) viewport: Option<(f32, f32)>,
}

impl ScrollState {
    /// No element offsets (the page's scroll may still be set).
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// These offsets with the page scrolled to `page` (`scrollY`) in a
    /// page area of `viewport` (width, height) — `None` when unknown (a
    /// sticky's `bottom` / `right` inset against the viewport then waits).
    pub fn with_page(&self, page: f32, viewport: Option<(f32, f32)>) -> Self {
        Self {
            boxes: self.boxes.clone(),
            page: if page.is_finite() { page } else { 0.0 },
            viewport,
        }
    }

    /// The page's `scrollY` these offsets were taken with.
    pub fn page(&self) -> f32 {
        self.page
    }

    /// Whether nothing moves at all: no element offsets, and no pins (a
    /// pin can move even at rest — a sticky pushed by its inset).
    fn is_still(&self, scrolls: &layout::ScrollTable) -> bool {
        self.is_empty() && !scrolls.has_pins()
    }

    pub fn clear(&mut self) {
        self.boxes.clear();
    }

    /// `(scrollLeft, scrollTop)` of container `node`.
    pub fn offset(&self, node: NodeId) -> (f32, f32) {
        self.boxes.get(&node).copied().unwrap_or((0.0, 0.0))
    }

    /// Every container that isn't at (0, 0), in `NodeId` order.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, (f32, f32))> + '_ {
        self.boxes.iter().map(|(&id, &o)| (id, o))
    }

    /// Scroll container `node` to `offset`, each axis clamped to its range
    /// (CSSOM View); a non-finite axis keeps its old value (Robustness 2).
    /// Returns whether the offset changed. Not a container: nothing.
    pub fn set(&mut self, scrolls: &layout::ScrollTable, node: NodeId, offset: (f32, f32)) -> bool {
        let Some(scroll_box) = scrolls.scroll_box(node) else {
            return false;
        };
        let old = self.offset(node);
        let axis = |v: f32, old: f32, max: f32| {
            if v.is_finite() {
                v.clamp(0.0, max)
            } else {
                old
            }
        };
        let new = (
            axis(offset.0, old.0, scroll_box.max_scroll_x()),
            axis(offset.1, old.1, scroll_box.max_scroll_y()),
        );
        if new == (0.0, 0.0) {
            self.boxes.remove(&node);
        } else {
            self.boxes.insert(node, new);
        }
        new != old
    }

    /// After a new layout: each offset clamped to its container's new
    /// range; a box that is gone or no longer a scroll container dropped.
    pub fn reconcile(&mut self, scrolls: &layout::ScrollTable) {
        let ids: Vec<NodeId> = self.boxes.keys().copied().collect();
        for id in ids {
            let offset = self.offset(id);
            self.boxes.remove(&id);
            self.set(scrolls, id, offset);
        }
    }

    /// How far the content scrolling in `container` is moved, all
    /// containers (and pins, compat round 5 4b) it sits in included
    /// (subtract from layout coordinates).
    pub fn content_shift(&self, scrolls: &layout::ScrollTable, container: NodeId) -> (f32, f32) {
        if self.is_still(scrolls) {
            return (0.0, 0.0);
        }
        self.link_shift(scrolls, layout::Link::Scroll(container))
    }

    /// How far the boxes of `node` are moved by the containers they scroll
    /// in and the pins they sit in (its own offset, if it is a container,
    /// moves only its content; a pin moves itself).
    pub fn box_shift(
        &self,
        scrolls: &layout::ScrollTable,
        node: impl Into<layout::BoxKey>,
    ) -> (f32, f32) {
        let node = node.into();
        if let Some(frame) = scrolls.frame(node) {
            return self.link_shift(scrolls, frame.link);
        }
        match scrolls.member(node) {
            Some(member) if !self.is_empty() => self.content_shift(scrolls, member.container),
            _ => (0.0, 0.0),
        }
    }

    /// How far what moves with `link` is moved: the link's own move plus
    /// every outer link's (compat round 5 4b).
    pub fn link_shift(&self, scrolls: &layout::ScrollTable, link: layout::Link) -> (f32, f32) {
        self.link_shift_in(scrolls, link, &mut ShiftMemo::new())
    }

    /// [`Self::link_shift`] with the totals already worked out this call.
    /// Each link is worked out once: a sticky's push reads the shift of
    /// the links outside it (its place and its scroller's view), so
    /// without the memo nested stickies would redo the outer chain at
    /// every level — twice — and a deep nest takes exponential time.
    fn link_shift_in(
        &self,
        scrolls: &layout::ScrollTable,
        link: layout::Link,
        memo: &mut ShiftMemo,
    ) -> (f32, f32) {
        if let Some(&total) = memo.get(&link) {
            return total;
        }
        // Innermost first, up to the first link already worked out.
        let mut chain = Vec::new();
        let mut base = (0.0, 0.0);
        let mut next = Some(link);
        while let Some(link) = next {
            if let Some(&total) = memo.get(&link) {
                base = total;
                break;
            }
            // A malformed table can't loop: one tree walk makes it.
            if chain.len() >= crate::dom::MAX_DOM_DEPTH {
                break;
            }
            chain.push(link);
            next = scrolls.outer_of(link);
        }
        let mut total = base;
        for &link in chain.iter().rev() {
            let (dx, dy) = match link {
                layout::Link::Scroll(id) => self.offset(id),
                layout::Link::Pin(id) => self.pin_shift_in(scrolls, id, memo),
            };
            total = (total.0 + dx, total.1 + dy);
            memo.insert(link, total);
        }
        total
    }

    /// How far pin `node` moves itself (subtract from layout coordinates):
    /// a fixed box back by the page's scroll; a sticky box by its push
    /// (CSS Position 3 §3.4) — toward its scroller's view less the insets,
    /// never past its containing block. Not a pin: nothing.
    pub fn pin_shift(&self, scrolls: &layout::ScrollTable, node: NodeId) -> (f32, f32) {
        self.pin_shift_in(scrolls, node, &mut ShiftMemo::new())
    }

    fn pin_shift_in(
        &self,
        scrolls: &layout::ScrollTable,
        node: NodeId,
        memo: &mut ShiftMemo,
    ) -> (f32, f32) {
        let Some(pin) = scrolls.pin(node) else {
            return (0.0, 0.0);
        };
        let sticky = match pin.kind {
            layout::PinKind::Fixed => return (0.0, -self.page),
            layout::PinKind::Sticky(sticky) => sticky,
        };
        // Where the sticky's place and its scroller's view are this frame.
        let outer = pin
            .outer
            .map_or((0.0, 0.0), |link| self.link_shift_in(scrolls, link, memo));
        let view = match sticky.scroller {
            Some(container) => {
                let Some(scroll_box) = scrolls.scroll_box(container) else {
                    return (0.0, 0.0);
                };
                let around = scroll_box
                    .outer
                    .map_or((0.0, 0.0), |link| self.link_shift_in(scrolls, link, memo));
                let port = moved(scroll_box.port, around);
                (port.x, port.y, Some((port.width, port.height)))
            }
            None => (0.0, self.page, self.viewport),
        };
        let border = moved(sticky.border, outer);
        let margin = moved(sticky.margin, outer);
        let bounds = moved(sticky.bounds, outer);
        let [top, right, bottom, left] = sticky.insets;
        let axis = |start: Option<layout::Inset>,
                    end: Option<layout::Inset>,
                    view_start: f32,
                    view_size: Option<f32>,
                    (b0, b1): (f32, f32),
                    (m0, m1): (f32, f32),
                    (c0, c1): (f32, f32)| {
            let mut push = 0.0f32;
            if let Some(inset) = start {
                let size = view_size.unwrap_or(0.0);
                let wanted = (view_start + inset.resolve(size) - b0).max(0.0);
                push = wanted.min((c1 - m1).max(0.0));
            }
            if push == 0.0
                && let (Some(inset), Some(size)) = (end, view_size)
            {
                let wanted = (b1 - (view_start + size - inset.resolve(size))).max(0.0);
                push = -wanted.min((m0 - c0).max(0.0));
            }
            if push.is_finite() { push } else { 0.0 }
        };
        let span = |r: layout::Rect, horizontal: bool| {
            if horizontal {
                (r.x, r.x + r.width)
            } else {
                (r.y, r.y + r.height)
            }
        };
        let dy = axis(
            top,
            bottom,
            view.1,
            view.2.map(|v| v.1),
            span(border, false),
            span(margin, false),
            span(bounds, false),
        );
        let dx = axis(
            left,
            right,
            view.0,
            view.2.map(|v| v.0),
            span(border, true),
            span(margin, true),
            span(bounds, true),
        );
        (-dx, -dy)
    }

    /// The clip the boxes of `node` are painted and hit-tested under with
    /// these offsets — the same pieces the paint walk wraps them in
    /// (`render::wrap_box_commands`): outside any container the clip
    /// table's clip; inside, the clip between its container and it (moved
    /// with the container) cut to the container's own entry clip.
    /// Nothing scrolled: the clip table's clip itself (the pieces meet to
    /// the same rectangle — the fuzzer checks it, [`Self::clip_from_pieces`]).
    pub fn clip_of(
        &self,
        scrolls: &layout::ScrollTable,
        clips: &layout::ClipTable,
        node: impl Into<layout::BoxKey>,
    ) -> Option<layout::Rect> {
        let node = node.into();
        if self.is_still(scrolls) {
            return clips.clip_of(node);
        }
        self.clip_from_pieces(scrolls, clips, node)
    }

    /// [`Self::clip_of`] always built from the paint walk's pieces.
    pub fn clip_from_pieces(
        &self,
        scrolls: &layout::ScrollTable,
        clips: &layout::ClipTable,
        node: impl Into<layout::BoxKey>,
    ) -> Option<layout::Rect> {
        let node = node.into();
        if let Some(frame) = scrolls.frame(node) {
            let shift = self.link_shift(scrolls, frame.link);
            let local = frame.local_clip.map(|c| moved(c, shift));
            return meet_clips(local, self.link_entry_clip(scrolls, clips, frame.link));
        }
        let Some(member) = scrolls.member(node) else {
            return clips.clip_of(node);
        };
        let shift = self.content_shift(scrolls, member.container);
        let local = member.local_clip.map(|c| moved(c, shift));
        let entry = self.entry_clip(scrolls, clips, member.container);
        meet_clips(local, entry)
    }

    /// The clip on what scrolls inside `container`: its port (moved by the
    /// containers it sits in) cut to everything around it.
    fn entry_clip(
        &self,
        scrolls: &layout::ScrollTable,
        clips: &layout::ClipTable,
        container: NodeId,
    ) -> Option<layout::Rect> {
        let chain = scrolls.chain(container);
        // Outermost first: the top container's port under its own clip.
        let mut clip: Option<layout::Rect> = None;
        for &id in chain.iter().rev() {
            let Some(scroll_box) = scrolls.scroll_box(id) else {
                break;
            };
            let piece = match scroll_box.parent {
                None => meet_clips(Some(scroll_box.port), clips.clip_of(id)),
                Some(parent) => {
                    let shift = self.content_shift(scrolls, parent);
                    meet_clips(Some(scroll_box.port), scroll_box.local_clip)
                        .map(|c| moved(c, shift))
                }
            };
            clip = meet_clips(clip, piece);
        }
        clip
    }

    /// The clip on what moves with `link` (compat round 5 4b): each link's
    /// piece, outermost first — a container's port under the clip around
    /// it, a pin's clip around it — each moved with the link outside it.
    fn link_entry_clip(
        &self,
        scrolls: &layout::ScrollTable,
        clips: &layout::ClipTable,
        link: layout::Link,
    ) -> Option<layout::Rect> {
        let mut memo = ShiftMemo::new();
        let mut chain = Vec::new();
        let mut next = Some(link);
        while let Some(link) = next {
            if chain.len() > crate::dom::MAX_DOM_DEPTH {
                break;
            }
            chain.push(link);
            next = scrolls.outer_of(link);
        }
        let mut clip: Option<layout::Rect> = None;
        for &link in chain.iter().rev() {
            let piece = match link {
                layout::Link::Scroll(id) => {
                    let Some(scroll_box) = scrolls.scroll_box(id) else {
                        break;
                    };
                    match scroll_box.outer {
                        None => meet_clips(Some(scroll_box.port), clips.clip_of(id)),
                        Some(outer) => {
                            let shift = self.link_shift_in(scrolls, outer, &mut memo);
                            meet_clips(Some(scroll_box.port), scroll_box.outer_clip)
                                .map(|c| moved(c, shift))
                        }
                    }
                }
                layout::Link::Pin(id) => {
                    let Some(pin) = scrolls.pin(id) else {
                        break;
                    };
                    let shift = pin.outer.map_or((0.0, 0.0), |outer| {
                        self.link_shift_in(scrolls, outer, &mut memo)
                    });
                    pin.outer_clip.map(|c| moved(c, shift))
                }
            };
            clip = meet_clips(clip, piece);
        }
        clip
    }
}

/// Link totals worked out within one shift query ([`ScrollState::link_shift`]).
type ShiftMemo = std::collections::HashMap<layout::Link, (f32, f32)>;

fn moved(rect: layout::Rect, (dx, dy): (f32, f32)) -> layout::Rect {
    layout::Rect {
        x: rect.x - dx,
        y: rect.y - dy,
        ..rect
    }
}

/// `a ∩ b` with `None` = unclipped; an empty intersection is a zero-size
/// clip (hides everything), like the clip table's own `meet`.
fn meet_clips(a: Option<layout::Rect>, b: Option<layout::Rect>) -> Option<layout::Rect> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some(layout::clip::intersect(a, b).unwrap_or(layout::Rect {
            x: b.x,
            y: b.y,
            width: 0.0,
            height: 0.0,
        })),
    }
}

/// Paint the frame's scroll offsets into a display list (compat round 5
/// 1c): every `ScrollGroup(container, …)` is replaced by its commands
/// moved by that container's offset (nested groups add up). The cached
/// list itself is never changed.
///
/// A `PinGroup(pin, …)` (compat round 5 4b) moves by the pin's own move
/// ([`ScrollState::pin_shift`] — a fixed box back by the page's scroll,
/// which the frame's page translation then cancels), read from `scrolls`
/// with `state`'s page scroll.
pub fn apply_scroll(
    commands: &[render::DisplayCommand],
    state: &ScrollState,
    scrolls: &layout::ScrollTable,
) -> Vec<render::DisplayCommand> {
    let mut out = Vec::with_capacity(commands.len());
    for command in commands {
        match command {
            render::DisplayCommand::ScrollGroup(container, inner) => {
                let (dx, dy) = state.offset(*container);
                let inner = apply_scroll(inner, state, scrolls);
                if dx == 0.0 && dy == 0.0 {
                    out.extend(inner);
                } else {
                    out.extend(render::translate(inner, -dx, -dy));
                }
            }
            render::DisplayCommand::PinGroup(pin, inner) => {
                let (dx, dy) = state.pin_shift(scrolls, *pin);
                let inner = apply_scroll(inner, state, scrolls);
                if dx == 0.0 && dy == 0.0 {
                    out.extend(inner);
                } else {
                    out.extend(render::translate(inner, -dx, -dy));
                }
            }
            render::DisplayCommand::ClipGroup(clip, inner) => {
                out.push(render::DisplayCommand::ClipGroup(
                    *clip,
                    apply_scroll(inner, state, scrolls),
                ));
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// How a click scrolls a box into view inside its scroll containers
/// (compat round 5 step 0 P2 — docs/compat-round5.md D4·D9): the offsets
/// to give each ancestor scroll container, innermost first, and what shows
/// of the box once they are applied.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollPlan {
    /// `(container, scrollTop)`, innermost container first. Vertical only
    /// (D4 — no horizontal scrolling); a container the box already fits in
    /// isn't listed. Offsets are page px from the layout's own position.
    pub steps: Vec<(NodeId, f32)>,
    /// The part of the box left visible by every clip once the steps are
    /// applied, in page coordinates before the page scrolls (the page's own
    /// scroll is the caller's — the engine's `clamped_scroll`). `None` =
    /// no amount of container scrolling shows it (`clipped`).
    pub visible: Option<layout::Rect>,
}

/// The one scroll plan (P2): the probe's `scrollable` verdict
/// (`mb_agent::reach`) and — from round 5 1c — the agent's click use it,
/// so the measurement and the action can't drift apart. `rect` is the
/// box of `node` in page coordinates (its transforms applied, no clip).
///
/// Container by container, innermost out (CSSOM View's `scrollIntoView`
/// walk, centred like Puppeteer / Playwright and the engine's page
/// scroll): what is left of the box after the clips between the container
/// and it is scrolled to the port's centre (clamped to the scroll range)
/// unless it already fits, then cut to the port. `overflow: hidden`
/// containers scroll too (D4 decision). Today every offset starts at 0 —
/// the frame's scroll state arrives with 1c.
pub fn scroll_plan(
    scrolls: &layout::ScrollTable,
    clips: &layout::ClipTable,
    node: NodeId,
    rect: layout::Rect,
) -> ScrollPlan {
    scroll_plan_from(
        scrolls,
        clips,
        &ScrollState::default(),
        node,
        rect,
        ScrollAlign::CentreIfNeeded,
    )
}

/// Where a box should sit in each scroll container it is brought into
/// view in (`block` of CSSOM View's `scrollIntoView`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlign {
    /// The click's rule (and the page's): leave it when it already fits,
    /// else centre it — Puppeteer / Playwright.
    CentreIfNeeded,
    Start,
    Center,
    End,
    /// Leave it when it fits, else the nearer edge.
    Nearest,
}

/// [`scroll_plan`] from the frame's offsets (compat round 5 1c): a
/// container's step is its new `scrollTop`, listed only when it changes;
/// `scrollLeft` stays (vertical only — D4). With no offsets and
/// `CentreIfNeeded` this is exactly [`scroll_plan`].
pub fn scroll_plan_from(
    scrolls: &layout::ScrollTable,
    clips: &layout::ClipTable,
    state: &ScrollState,
    node: NodeId,
    rect: layout::Rect,
    align: ScrollAlign,
) -> ScrollPlan {
    let Some(member) = scrolls.member(node) else {
        return ScrollPlan {
            steps: Vec::new(),
            visible: clips.visible_rect(node, rect),
        };
    };
    let mut steps = Vec::new();
    let mut visible = cut(Some(rect), member.local_clip);
    let mut container = Some(member.container);
    // Containers nest at most as deep as the DOM; the bound only guards a
    // malformed table (a cycle can't come out of one tree walk).
    let mut guard = 0;
    while let (Some(id), Some(shown)) = (container, visible) {
        let Some(scroll_box) = scrolls.scroll_box(id) else {
            break;
        };
        guard += 1;
        if guard > crate::dom::MAX_DOM_DEPTH {
            break;
        }
        let port = scroll_box.port;
        let (offset_x, current) = state.offset(id);
        let max = scroll_box.max_scroll_y();
        let now_top = shown.y - current;
        let fits = now_top >= port.y && now_top + shown.height <= port.y + port.height;
        let start = (shown.y - port.y).clamp(0.0, max);
        let end = (shown.y + shown.height - (port.y + port.height)).clamp(0.0, max);
        let centre = (shown.y + shown.height / 2.0 - (port.y + port.height / 2.0)).clamp(0.0, max);
        let offset = match align {
            ScrollAlign::CentreIfNeeded | ScrollAlign::Nearest if fits => current,
            ScrollAlign::CentreIfNeeded | ScrollAlign::Center => centre,
            ScrollAlign::Start => start,
            ScrollAlign::End => end,
            ScrollAlign::Nearest if now_top < port.y => start,
            ScrollAlign::Nearest => end,
        };
        if offset != current {
            steps.push((id, offset));
        }
        let moved = layout::Rect {
            x: shown.x - offset_x,
            y: shown.y - offset,
            ..shown
        };
        visible = cut(layout::clip::intersect(moved, port), scroll_box.local_clip);
        container = scroll_box.parent;
    }
    ScrollPlan { steps, visible }
}

fn cut(rect: Option<layout::Rect>, clip: Option<layout::Rect>) -> Option<layout::Rect> {
    match (rect, clip) {
        (Some(rect), Some(clip)) => layout::clip::intersect(rect, clip),
        (rect, None) => rect,
        (None, _) => None,
    }
}

/// The union of `node`'s boxes in page coordinates — each border box
/// under its paint transform (axis-aligned bounds), no clip, no scroll —
/// for `scrollIntoView` (compat round 5 1c). `None` without a box.
pub fn node_page_rect(layout_root: &layout::LayoutBox, node: NodeId) -> Option<layout::Rect> {
    let mut out = None;
    for_each_page_rect(layout_root, |id, rect| {
        if id == node {
            out = Some(out.map_or(rect, |o| union(o, rect)));
        }
    });
    out
}

fn for_each_page_rect(layout_root: &layout::LayoutBox, mut see: impl FnMut(NodeId, layout::Rect)) {
    for (layout_box, transform) in render::paint_order(layout_root) {
        // Not a generated box (compat round 5 4a — its host's id, not its
        // host's geometry).
        let Some(id) = node_id_for_layout_box(layout_box) else {
            continue;
        };
        if layout_box.styled_node().is_some_and(|n| n.is_generated()) {
            continue;
        }
        let b = layout_box.dimensions.border_box();
        let corners = [
            transform.apply_point(b.x, b.y),
            transform.apply_point(b.x + b.width, b.y),
            transform.apply_point(b.x, b.y + b.height),
            transform.apply_point(b.x + b.width, b.y + b.height),
        ];
        let (x0, x1, y0, y1) = corners.iter().fold(
            (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
            |(a, b, c, d), &(x, y)| (a.min(x), b.max(x), c.min(y), d.max(y)),
        );
        let rect = layout::Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        };
        see(id, rect);
    }
}

fn union(a: layout::Rect, b: layout::Rect) -> layout::Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    layout::Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

/// Where the element a `#fragment` names is: the box to scroll to, and the
/// node whose box it is (or moves with). `None` when it isn't rendered.
///
/// An empty anchor (`<a name="x"></a>`) has no box, or one without height at
/// the foot of its line. Its place is what comes next beside it, else its
/// line, else the end of what comes before.
pub fn fragment_place(
    layout_root: &layout::LayoutBox,
    node: NodeId,
) -> Option<(NodeId, layout::Rect)> {
    let path = styled_path(layout_root.styled_node()?, node)?;
    if path.iter().any(|n| layout::is_display_none(n)) {
        return None;
    }
    let mut rects: std::collections::HashMap<NodeId, layout::Rect> = Default::default();
    for_each_page_rect(layout_root, |id, rect| {
        rects
            .entry(id)
            .and_modify(|seen| *seen = union(*seen, rect))
            .or_insert(rect);
    });
    let (&target, around) = path.split_last()?;
    let own = rects.get(&target.node_id).copied();
    if let Some(own) = own
        && (own.height > 0.0 || !layout::is_inline_level(target))
    {
        return Some((target.node_id, with_area(own)));
    }
    // In document order, no further than the box that holds it.
    let mut inside = target;
    let next = first_box(target.children.iter(), &rects);
    let mut found = next.map(|n| (n.node_id, rects[&n.node_id]));
    let mut before = None;
    for &parent in around.iter().rev() {
        let at = parent
            .children
            .iter()
            .position(|c| std::ptr::eq(c, inside))?;
        let (ahead, behind) = (&parent.children[..at], &parent.children[at + 1..]);
        found = found
            .or_else(|| first_box(behind.iter(), &rects).map(|n| (n.node_id, rects[&n.node_id])));
        before = before.or_else(|| {
            let last = ahead.iter().rev().find(|n| has_place(n, &rects))?;
            let rect = rects[&last.node_id];
            let foot = layout::Rect {
                y: rect.y + rect.height,
                height: 0.0,
                ..rect
            };
            // (Text and the like: on its line.)
            let inline = layout::is_inline_level(last);
            Some((last.node_id, if inline { rect } else { foot }))
        });
        inside = parent;
        if rects.contains_key(&parent.node_id) {
            break;
        }
    }
    found
        .or(before)
        .or(own.map(|own| (target.node_id, own)))
        .or_else(|| Some((inside.node_id, *rects.get(&inside.node_id)?)))
        .map(|(id, rect)| (id, with_area(rect)))
}

/// A box without area is cut away by the first clip.
fn with_area(rect: layout::Rect) -> layout::Rect {
    layout::Rect {
        width: rect.width.max(1.0),
        height: rect.height.max(1.0),
        ..rect
    }
}

/// From `root` to `node`. (No recursion: page trees can be deep.)
fn styled_path(root: &style::StyledNode, node: NodeId) -> Option<Vec<&style::StyledNode>> {
    let mut path: Vec<&style::StyledNode> = Vec::new();
    let mut stack = vec![(root, 0)];
    while let Some((at, depth)) = stack.pop() {
        path.truncate(depth);
        path.push(at);
        // (A `display: contents` element: the first of what it holds.)
        let is_it = at.node_id == node || at.contents_ancestors.contains(&node);
        if is_it && !at.is_generated() {
            return Some(path);
        }
        stack.extend(at.children.iter().rev().map(|child| (child, depth + 1)));
    }
    None
}

fn has_place(
    node: &style::StyledNode,
    rects: &std::collections::HashMap<NodeId, layout::Rect>,
) -> bool {
    !node.is_generated()
        && !layout::is_out_of_flow(node)
        && rects.get(&node.node_id).is_some_and(|r| r.height > 0.0)
}

/// The first in-flow box of `nodes` and what they hold, in document order.
fn first_box<'a>(
    nodes: impl DoubleEndedIterator<Item = &'a style::StyledNode>,
    rects: &std::collections::HashMap<NodeId, layout::Rect>,
) -> Option<&'a style::StyledNode> {
    let mut stack: Vec<_> = nodes.rev().collect();
    while let Some(node) = stack.pop() {
        if has_place(node, rects) {
            return Some(node);
        }
        if !layout::is_out_of_flow(node) {
            stack.extend(node.children.iter().rev());
        }
    }
    None
}

/// The frame's link targets with element scrolling applied (compat round
/// 5 1c): each rect moved by its scroll containers' offsets and its clip
/// re-derived ([`ScrollState::clip_of`]). Borrowed unchanged when nothing
/// is scrolled.
pub fn scrolled_links<'a>(
    links: &'a [LinkTarget],
    scrolls: &layout::ScrollTable,
    clips: &layout::ClipTable,
    state: &ScrollState,
) -> std::borrow::Cow<'a, [LinkTarget]> {
    if state.is_still(scrolls) {
        return std::borrow::Cow::Borrowed(links);
    }
    std::borrow::Cow::Owned(
        links
            .iter()
            .map(|link| match link.node {
                Some(node) if scrolls.member(node).is_some() || scrolls.frame(node).is_some() => {
                    LinkTarget {
                        rect: moved(link.rect, state.box_shift(scrolls, node)),
                        clip: state.clip_of(scrolls, clips, node),
                        ..link.clone()
                    }
                }
                _ => link.clone(),
            })
            .collect(),
    )
}
