// Can a click reach an element the way it would in Chrome? (compat round 4
// step 0, P2 — docs/compat-round4.md.)
//
// Two halves:
//   * The geometry the agent's click uses — where an element can be
//     clicked (`visible_rect`), where `click` scrolls to bring it into view
//     (`scroll_target` + the engine's own `clamped_scroll`), and the window
//     point it presses (`click_point`). `AgentBrowser::click` calls exactly
//     these, so the measurement and the action can't drift apart.
//   * `classify`: the frozen `obs_unreachable` categories for one observed
//     element — `hidden`, `clipped`, `offscreen_x`, `intercepted` (with its
//     cause), first match wins — plus the frozen ours/browser-too split
//     (P2b). The probe counts these per site; nothing in the browser's
//     behaviour reads them. Round 5 step 0 (P2, docs/compat-round5.md D9)
//     splits `clipped` in two: `scrollable` when scrolling its scroll
//     containers would show it (`scroll_plan` — a thin wrapper of the
//     engine's `view::scroll_plan`, which round 5 1c's click also uses),
//     else `clipped`. The frozen category name stays `clipped` for both.
//
// The classification measures Chrome's rules from the start, not ours:
// links are judged by the hit test like any other element (in Chrome a
// covered link doesn't navigate; here it still does until step 1b), and the
// pressed point is the in-view centre (step 1c), not today's box centre.

use std::collections::BTreeMap;

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::css::{Unit, Value};
use mb_page::dom::{Document, NodeId};
use mb_page::input::WindowInput;
use mb_page::layout::{BoxType, ClipTable, LayoutBox, Rect, ScrollTable};
use mb_page::render;
use mb_page::state::clamped_scroll;
use mb_page::style::StyledNode;
use mb_page::view::{self, DocumentView, ScrollAlign, ScrollPlan, ScrollState};

use crate::error::ClipHint;
use crate::index;

/// The page viewport in CSS px (the browser window minus the chrome).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

/// Where `id` can be clicked, in page coordinates: its boxes under their
/// transforms, cut to their overflow clips, unioned. `None` = no box;
/// `Some(Err(()))` = boxes exist but the clip hides all of them.
pub fn visible_rect(
    layout_root: &LayoutBox,
    id: NodeId,
    clips: &ClipTable,
) -> Option<Result<Rect, ()>> {
    index::find_visible_rect(layout_root, id, clips, None)
}

/// [`visible_rect`] with the frame's element scrolling (compat round 5
/// 1c): where `id` can be clicked now.
pub fn visible_rect_in(
    layout_root: &LayoutBox,
    id: NodeId,
    clips: &ClipTable,
    scrolls: &ScrollTable,
    state: &ScrollState,
) -> Option<Result<Rect, ()>> {
    index::find_visible_rect(layout_root, id, clips, Some((scrolls, state)))
}

/// How the agent's click scrolls `id` into view (compat round 5 1c;
/// `align`: `CentreIfNeeded`, or `Center` to bring it out from under
/// something): the
/// scroll containers' new `scrollTop`s (the shared plan, from the current
/// offsets), the page's offset after it, and where the element can then be
/// clicked. The click sends exactly this as one frame of scroll moves; the
/// probe's `②s` (`ReachContext::scrollable_reaches`) hit-tests exactly
/// this. `None` when no scrolling shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickScroll {
    pub steps: Vec<(NodeId, f32)>,
    /// The offsets with the steps applied.
    pub state: ScrollState,
    pub page: f32,
    pub visible: Rect,
}

#[allow(clippy::too_many_arguments)]
pub fn click_scroll(
    layout_root: &LayoutBox,
    scrolls: &ScrollTable,
    clips: &ClipTable,
    state: &ScrollState,
    id: NodeId,
    page_scroll: f32,
    viewport: Viewport,
    document_height: f32,
    align: ScrollAlign,
) -> Option<ClickScroll> {
    let (owner, rect) = index::find_page_rect(layout_root, id)?;
    let plan = view::scroll_plan_from(scrolls, clips, state, owner, rect, align);
    plan.visible?;
    let mut after = state.clone();
    for &(container, y) in &plan.steps {
        let x = after.offset(container).0;
        after.set(scrolls, container, (x, y));
    }
    // Pins (compat round 5 4b) sit where this page scroll puts them: a
    // fixed box at the same place in the viewport whatever the page
    // scroll, a sticky one pushed by it — so where the box is is read at
    // the page scroll before, and again at the one after.
    let at_page = |page: f32| after.with_page(page, Some((viewport.width, viewport.height)));
    let mut visible = if scrolls.has_pins() {
        visible_rect_in(layout_root, id, clips, scrolls, &at_page(page_scroll))?.ok()?
    } else {
        visible_rect_in(layout_root, id, clips, scrolls, &after)?.ok()?
    };
    let page = match align {
        ScrollAlign::Center => {
            let centre = visible.y + visible.height / 2.0 - viewport.height / 2.0;
            clamped_scroll(centre, window_height(viewport), document_height)
        }
        _ => scroll_for_click(visible, page_scroll, viewport, document_height),
    };
    if scrolls.has_pins() && page != page_scroll {
        visible = visible_rect_in(layout_root, id, clips, scrolls, &at_page(page))?.ok()?;
    }
    Some(ClickScroll {
        steps: plan.steps,
        state: after,
        page,
        visible,
    })
}

/// How scrolling `id`'s scroll containers brings it into view (compat
/// round 5 P2): the engine's [`view::scroll_plan`] for its box. `None`
/// without a box. The click doesn't scroll containers yet (round 5 1c);
/// the probe's `scrollable` verdict reads this.
pub fn scroll_plan(
    layout_root: &LayoutBox,
    scrolls: &ScrollTable,
    clips: &ClipTable,
    id: NodeId,
) -> Option<ScrollPlan> {
    let (owner, rect) = index::find_page_rect(layout_root, id)?;
    Some(view::scroll_plan(scrolls, clips, owner, rect))
}

/// The scroll offset `click` asks for to bring `rect` into view — its
/// centre at the viewport's centre — or `None` when the box already fits
/// in the viewport at `scroll`. The engine then clamps it
/// ([`clamped_scroll`]).
pub fn scroll_target(rect: Rect, scroll: f32, viewport_height: f32) -> Option<f32> {
    if rect.y >= scroll && rect.y + rect.height <= scroll + viewport_height {
        return None;
    }
    Some((rect.y + rect.height / 2.0 - viewport_height / 2.0).max(0.0))
}

/// The scroll offset the page is at when `click` presses `rect`: the
/// wheel scroll of [`scroll_target`], clamped by the engine's own rule.
pub fn scroll_for_click(rect: Rect, scroll: f32, viewport: Viewport, document_height: f32) -> f32 {
    match scroll_target(rect, scroll, viewport.height) {
        Some(target) => clamped_scroll(target, window_height(viewport), document_height),
        None => scroll,
    }
}

/// Today's click point (window coordinates, chrome included): the box
/// centre, with y pulled into the visible part of a box taller than the
/// viewport. x is the box centre even when that is outside the window.
pub fn click_point(rect: Rect, scroll: f32, viewport: Viewport) -> (f32, f32) {
    let top = rect.y.max(scroll);
    let bottom = (rect.y + rect.height).min(scroll + viewport.height);
    let doc_y = if bottom > top {
        (top + bottom) / 2.0
    } else {
        rect.y + rect.height / 2.0
    };
    (rect.x + rect.width / 2.0, doc_y - scroll + CHROME_HEIGHT)
}

/// WebDriver's in-view centre point (window coordinates): the centre of
/// `rect ∩ viewport` on both axes. `None` when the horizontal intersection
/// is empty. y falls back like [`click_point`] (vertical scrolling brings
/// the box in; there is no horizontal scrolling).
pub fn in_view_centre(rect: Rect, scroll: f32, viewport: Viewport) -> Option<(f32, f32)> {
    let left = rect.x.max(0.0);
    let right = (rect.x + rect.width).min(viewport.width);
    if right <= left {
        return None;
    }
    let (_, y) = click_point(rect, scroll, viewport);
    Some(((left + right) / 2.0, y))
}

/// The window point a click on `rect` presses (step 1c): the in-view
/// centre, or — only on the person path (`fill_as_person`), which isn't
/// refused when nothing of it is inside the viewport's width — the old
/// box-centre point.
pub fn press_point(rect: Rect, scroll: f32, viewport: Viewport) -> (f32, f32) {
    in_view_centre(rect, scroll, viewport).unwrap_or_else(|| click_point(rect, scroll, viewport))
}

/// Nothing of `rect` is inside the viewport's width `[0, width)` (step
/// 1c): `Some(true)` to the right, `Some(false)` to the left.
pub fn outside_viewport_x(rect: Rect, viewport: Viewport) -> Option<bool> {
    let left = rect.x.max(0.0);
    let right = (rect.x + rect.width).min(viewport.width);
    (right <= left).then_some(rect.x >= viewport.width)
}

/// What clips a clipped-away `id` (step 1c hints): its nearest DOM
/// ancestor whose `overflow` clips and whose padding box doesn't hold it.
/// Hidden overflow it lies sideways outside of = a carousel window; a
/// scrolling one = a scroll container it lies sideways outside of (round
/// 5 1c: vertical scrolling would have shown it otherwise); anything
/// else (sr-only `clip`, cut vertically) = `Other`. Layout coordinates, no
/// transforms — a hint, not a verdict (the verdict is the clip table's).
pub fn clip_hint(document: &Document, layout_root: &LayoutBox, id: NodeId) -> ClipHint {
    let mut boxes = BTreeMap::new();
    first_boxes(layout_root, &mut boxes);
    let Some(target) = boxes.get(&id) else {
        return ClipHint::Other;
    };
    let rect = border_box(target);
    for ancestor in ancestors_or_self(document, id).skip(1) {
        let Some((layout_box, node)) = boxes.get(&ancestor).and_then(|b| Some((*b, styled(b)?)))
        else {
            continue;
        };
        if matches!(document.element_data(ancestor), Some(e) if e.tag_name == "html" || e.tag_name == "body")
        {
            continue;
        }
        let keyword = |name: &str| match node.value(name) {
            Some(Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
            _ => None,
        };
        let axis = |name: &str| keyword(name).or_else(|| keyword("overflow"));
        let (x, y) = (axis("overflow-x"), axis("overflow-y"));
        let clips = |k: &Option<String>| {
            matches!(
                k.as_deref(),
                Some("hidden" | "clip" | "scroll" | "auto" | "overlay")
            )
        };
        if !clips(&x) && !clips(&y) {
            continue;
        }
        let pad = padding_box(layout_box);
        let inside_x = rect.x >= pad.x && rect.x + rect.width <= pad.x + pad.width;
        let inside_y = rect.y >= pad.y && rect.y + rect.height <= pad.y + pad.height;
        let cut_x = clips(&x) && !inside_x;
        let cut_y = clips(&y) && !inside_y;
        if !cut_x && !cut_y {
            continue;
        }
        let kind = if cut_x { &x } else { &y };
        let sideways_out = rect.x + rect.width <= pad.x || rect.x >= pad.x + pad.width;
        return match kind.as_deref() {
            Some("auto" | "scroll" | "overlay") => ClipHint::ScrollContainer,
            Some("hidden" | "clip") if cut_x && sideways_out => ClipHint::Carousel,
            _ => ClipHint::Other,
        };
    }
    ClipHint::Other
}

fn first_boxes<'a>(layout_box: &'a LayoutBox, out: &mut BTreeMap<NodeId, &'a LayoutBox>) {
    // A generated box (compat round 5 4a) is not its host's own box.
    if styled(layout_box).is_some_and(|n| n.is_generated()) {
        return;
    }
    if let Some(node) = styled(layout_box) {
        out.entry(node.node_id).or_insert(layout_box);
    }
    for child in &layout_box.children {
        first_boxes(child, out);
    }
}

fn padding_box(layout_box: &LayoutBox) -> Rect {
    let d = &layout_box.dimensions;
    Rect {
        x: d.content.x - d.padding.left,
        y: d.content.y - d.padding.top,
        width: d.content.width + d.padding.left + d.padding.right,
        height: d.content.height + d.padding.top + d.padding.bottom,
    }
}

fn border_box(layout_box: &LayoutBox) -> Rect {
    let d = &layout_box.dimensions;
    let p = padding_box(layout_box);
    Rect {
        x: p.x - d.border.left,
        y: p.y - d.border.top,
        width: p.width + d.border.left + d.border.right,
        height: p.height + d.border.top + d.border.bottom,
    }
}

/// Why the page offers `id` to nobody at all (compat round 4 step 1a):
/// nothing of it shows, or it sits in an `inert` subtree. The agent's
/// click and `type` refuse these before pressing anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Concealment {
    /// Computed `visibility: hidden`/`collapse` (D5).
    Hidden,
    /// Inside an `inert` subtree (N4).
    Inert,
}

/// [`Concealment`] of `id` from its (first) layout box's computed style;
/// `None` when it shows or has no box.
pub fn concealment(layout_box: &LayoutBox, id: NodeId) -> Option<Concealment> {
    if let Some(node) = styled(layout_box)
        && node.node_id == id
    {
        return if node.visibility_hidden() {
            Some(Concealment::Hidden)
        } else if node.inert() {
            Some(Concealment::Inert)
        } else {
            None
        };
    }
    layout_box
        .children
        .iter()
        .find_map(|child| concealment(child, id))
}

fn window_height(viewport: Viewport) -> usize {
    (viewport.height + CHROME_HEIGHT).max(0.0) as usize
}

/// Why a click doesn't land where an agent (or a person) means it to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The click lands on the element (or its label).
    Reached,
    /// No box, or a zero-size one (the click refuses; not in the union).
    NoBox,
    /// `visibility: hidden/collapse` (nearest declaration up the tree), or
    /// `inert` on it or an ancestor.
    Hidden,
    /// Its overflow clip hides all of it (the click refuses), and no
    /// scrolling of its scroll containers shows it (round 5 P2).
    Clipped,
    /// Its overflow clip hides all of it today, but scrolling its scroll
    /// containers (`overflow: hidden` ones too — D4) shows a part whose
    /// in-view centre is in the viewport: reachable once the click scrolls
    /// them (round 5 1c). Geometry only — a cover over it afterwards is
    /// ②s's to find. Inside the frozen `clipped` category (P2, D9).
    Scrollable,
    /// Nothing of its visible box is inside the viewport's width.
    OffscreenX { browser_too: bool },
    /// Something else is hit at the in-view centre.
    Intercepted(Interception),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interception {
    pub cause: InterceptCause,
    /// What the hit test picked.
    pub by: Option<NodeId>,
    /// P2b browser-too by a cover: a fixed / sticky / absolute box over
    /// at least 30% of the viewport (the first frozen table).
    pub overlay: bool,
    /// P2b browser-too by a vertical author offset: the visible box lies
    /// wholly above the page top (added after `r4-p0`, user decision
    /// 2026-11-28).
    pub above_page: bool,
    /// Round 6 P3 (docs/compat-round6.md D8): the element's own computed
    /// `pointer-events` is `none` — Chrome's click goes through it too.
    /// (Computed, so inherited: an `auto` under a `none` ancestor is not
    /// this.) Not in the frozen [`Self::browser_too`].
    pub self_pointer_none: bool,
}

impl Interception {
    /// Chrome's click fails the same way (either browser-too row). Frozen
    /// (round 4 P2b, round 5 columns).
    pub fn browser_too(self) -> bool {
        self.overlay || self.above_page
    }

    /// Round 6 P3: [`Self::browser_too`] or the element itself is
    /// `pointer-events: none` (the `obs_u_intercepted6` columns).
    pub fn browser_too6(self) -> bool {
        self.browser_too() || self.self_pointer_none
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterceptCause {
    /// The hit box has `pointer-events: none` (nearest declaration):
    /// Chrome's click would go through it.
    PointerNoneOverlay,
    /// Hit-tested in paint order (z-index), the element is what's on top.
    ZOrder,
    Other,
}

impl Reach {
    /// The frozen category name (round 4 — `unreachable.txt`), `None` when
    /// reachable or not in the union. `scrollable` is part of `clipped`
    /// here; [`Reach::scrollable`] tells them apart.
    pub fn category(self) -> Option<&'static str> {
        match self {
            Self::Reached | Self::NoBox => None,
            Self::Hidden => Some("hidden"),
            Self::Clipped | Self::Scrollable => Some("clipped"),
            Self::OffscreenX { .. } => Some("offscreen_x"),
            Self::Intercepted(_) => Some("intercepted"),
        }
    }

    /// Round 5 P2: a frozen-`clipped` element that scrolling shows.
    pub fn scrollable(self) -> bool {
        self == Self::Scrollable
    }

    /// The P2b split: does Chrome fail the same way? (`hidden`/`clipped`
    /// are always ours — Chrome doesn't offer them as targets at all.)
    pub fn browser_too(self) -> bool {
        match self {
            Self::OffscreenX { browser_too } => browser_too,
            Self::Intercepted(i) => i.browser_too(),
            _ => false,
        }
    }

    /// Round 6 P3: [`Self::browser_too`] with [`Interception::browser_too6`].
    pub fn browser_too6(self) -> bool {
        match self {
            Self::Intercepted(i) => i.browser_too6(),
            other => other.browser_too(),
        }
    }
}

/// What one layout walk learns about each element's box, so classifying
/// many elements doesn't rewalk the tree for styles.
#[derive(Debug, Clone, Copy, Default)]
struct BoxFacts {
    /// Computed `visibility` is hidden / collapse. (Step 0 read the
    /// nearest declaration up the tree — the engine didn't inherit
    /// `visibility` then; the inherited computed value is the same answer,
    /// P1 → step 1a.)
    hidden: bool,
    /// Computed `pointer-events: none` (inherited since step 1b — the
    /// nearest declaration step 0 read gives the same answer).
    pointer_none: bool,
    /// `position` is fixed / sticky / absolute.
    overlay_position: bool,
    /// It or an ancestor is moved off the left by its author: a negative
    /// `translateX`, or `left`/`right`/`margin-left` at least a viewport
    /// width negative (P2b browser-too `offscreen_x`).
    author_offset: bool,
}

/// The page one classification runs against.
pub struct ReachContext<'a> {
    document: &'a Document,
    layout_root: &'a LayoutBox,
    clips: &'a ClipTable,
    scrolls: &'a ScrollTable,
    document_height: f32,
    viewport: Viewport,
    /// The page's scroll offset before the click scrolls.
    scroll: f32,
    facts: BTreeMap<NodeId, BoxFacts>,
}

impl<'a> ReachContext<'a> {
    /// The page of `view` (its layout, clip and scroll tables, document
    /// height), with the page scrolled to `scroll`.
    pub fn new(
        document: &'a Document,
        view: &'a DocumentView,
        viewport: Viewport,
        scroll: f32,
    ) -> Self {
        let layout_root = &view.layout_root;
        let mut facts = BTreeMap::new();
        collect_facts(layout_root, BoxFacts::default(), viewport.width, &mut facts);
        Self {
            document,
            layout_root,
            clips: &view.clips,
            scrolls: &view.scrolls,
            document_height: view.document_height,
            viewport,
            scroll,
            facts,
        }
    }

    /// `visibility` hidden by its nearest declaration (P1's
    /// `obs_hidden_visibility`).
    pub fn visibility_hidden(&self, id: NodeId) -> bool {
        self.facts.get(&id).is_some_and(|f| f.hidden)
    }

    /// `pointer-events: none` by its nearest declaration (`obs_pointer_none`).
    pub fn pointer_events_none(&self, id: NodeId) -> bool {
        self.facts.get(&id).is_some_and(|f| f.pointer_none)
    }

    /// `inert` on the element or an ancestor.
    pub fn inert(&self, id: NodeId) -> bool {
        self.ancestors_or_self(id).any(|n| {
            self.document
                .element_data(n)
                .is_some_and(|e| e.attributes.contains_key("inert"))
        })
    }

    /// Where a click on `id` happens: the page's scroll offset after
    /// `click` scrolls it into view (clamped like the engine does), and the
    /// in-view centre it would press. `None` without a visible box or with
    /// no horizontal overlap with the viewport.
    pub fn click_position(&self, id: NodeId) -> Option<(f32, (f32, f32))> {
        let visible = self.visible_at(id, self.scroll)?.ok()?;
        let scroll = scroll_for_click(visible, self.scroll, self.viewport, self.document_height);
        let visible = self.visible_after(id, scroll, visible);
        Some((scroll, in_view_centre(visible, scroll, self.viewport)?))
    }

    /// The scroll state of the frozen measurement at page scroll `page`:
    /// no element scrolled, but pins (compat round 5 4b — `fixed` /
    /// `sticky`) where that page scroll puts them, as the click sees them.
    fn page_state(&self, page: f32) -> ScrollState {
        ScrollState::default().with_page(page, Some((self.viewport.width, self.viewport.height)))
    }

    /// [`visible_rect`] at page scroll `page` (pins moved; without pins the
    /// frozen rectangle itself).
    fn visible_at(&self, id: NodeId, page: f32) -> Option<Result<Rect, ()>> {
        if self.scrolls.has_pins() {
            visible_rect_in(
                self.layout_root,
                id,
                self.clips,
                self.scrolls,
                &self.page_state(page),
            )
        } else {
            visible_rect(self.layout_root, id, self.clips)
        }
    }

    /// Where the box read at [`Self::scroll`] is once the page has scrolled
    /// to `page` (a pinned box moves with it).
    fn visible_after(&self, id: NodeId, page: f32, visible: Rect) -> Rect {
        if !self.scrolls.has_pins() || page == self.scroll {
            return visible;
        }
        match self.visible_at(id, page) {
            Some(Ok(moved)) => moved,
            _ => visible,
        }
    }

    /// The hit test at window `input` with the page scrolled to `page`.
    fn hit_at(&self, input: &WindowInput, page: f32) -> Option<NodeId> {
        if self.scrolls.has_pins() {
            view::compute_hovered_hit_scrolled(
                input,
                self.layout_root,
                self.clips,
                self.scrolls,
                &self.page_state(page),
                page,
            )
        } else {
            view::compute_hovered_hit(input, self.layout_root, self.clips, page)
        }
        .and_then(|hit| hit.node_id)
    }

    /// The frozen `obs_unreachable` category of element `id`.
    pub fn classify(&self, id: NodeId) -> Reach {
        if self.visibility_hidden(id) || self.inert(id) {
            return Reach::Hidden;
        }
        if !index::find_rect(self.layout_root, id).is_some_and(|r| r.width > 0.0 && r.height > 0.0)
        {
            return Reach::NoBox;
        }
        let visible = match self.visible_at(id, self.scroll) {
            Some(Ok(visible)) => visible,
            Some(Err(())) => return self.clipped_or_scrollable(id),
            None => return Reach::NoBox,
        };
        let scroll = scroll_for_click(visible, self.scroll, self.viewport, self.document_height);
        let visible = self.visible_after(id, scroll, visible);
        let Some(point) = in_view_centre(visible, scroll, self.viewport) else {
            let browser_too = self
                .ancestors_or_self(id)
                .any(|n| self.facts.get(&n).is_some_and(|f| f.author_offset));
            return Reach::OffscreenX { browser_too };
        };
        let input = WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        };
        let hit = self.hit_at(&input, scroll);
        if hit.is_some_and(|hit| self.reaches(hit, id)) {
            return Reach::Reached;
        }
        // (`hit_node_in_paint_order` is the same hit test — the z-order
        // cause is structurally 0; with pins the hit above stands for it.)
        let painted = if self.scrolls.has_pins() {
            hit
        } else {
            view::hit_node_in_paint_order(&input, self.layout_root, self.clips, scroll)
        };
        let cause = if hit.is_some_and(|hit| self.pointer_events_none(hit)) {
            InterceptCause::PointerNoneOverlay
        } else if painted.is_some_and(|painted| self.reaches(painted, id)) {
            InterceptCause::ZOrder
        } else {
            InterceptCause::Other
        };
        let overlay = cause != InterceptCause::ZOrder
            && hit.is_some_and(|hit| self.covering_overlay(hit, id, scroll));
        Reach::Intercepted(Interception {
            cause,
            by: hit,
            overlay,
            above_page: visible.y + visible.height <= 0.0,
            self_pointer_none: self.pointer_events_none(id),
        })
    }

    /// P2: a clipped-away `id` is `scrollable` when its scroll plan leaves
    /// a part whose in-view centre — after the page scrolls the way
    /// `click` would — is inside the viewport's width.
    fn clipped_or_scrollable(&self, id: NodeId) -> Reach {
        let shown = scroll_plan(self.layout_root, self.scrolls, self.clips, id)
            .and_then(|plan| plan.visible);
        let reachable = shown.is_some_and(|shown| {
            let scroll = scroll_for_click(shown, self.scroll, self.viewport, self.document_height);
            in_view_centre(shown, scroll, self.viewport).is_some()
        });
        if reachable {
            Reach::Scrollable
        } else {
            Reach::Clipped
        }
    }

    fn reaches(&self, hit: NodeId, target: NodeId) -> bool {
        hit_reaches(self.document, hit, target)
    }

    /// Round 5 `②s`: a `scrollable` element that the click's own scroll
    /// ([`click_scroll`]) and hit test reach — nothing on top at its
    /// in-view centre once its containers and the page are scrolled. Not
    /// pressed.
    pub fn scrollable_reaches(&self, id: NodeId) -> bool {
        let Some(scrolled) = click_scroll(
            self.layout_root,
            self.scrolls,
            self.clips,
            &ScrollState::default(),
            id,
            self.scroll,
            self.viewport,
            self.document_height,
            ScrollAlign::CentreIfNeeded,
        ) else {
            return false;
        };
        let Some(point) = in_view_centre(scrolled.visible, scrolled.page, self.viewport) else {
            return false;
        };
        let input = WindowInput {
            mouse_position: Some(point),
            ..WindowInput::default()
        };
        view::compute_hovered_hit_scrolled(
            &input,
            self.layout_root,
            self.clips,
            self.scrolls,
            &scrolled.state,
            scrolled.page,
        )
        .and_then(|hit| hit.node_id)
        .is_some_and(|hit| self.reaches(hit, id))
    }

    /// D9 ②′ rule 5b (round 5 stage 2, inserted measurement 1/2 — user
    /// decision 2026-12-05): a checkbox / radio the click still acts on
    /// through its label fallback (round 4 1c′ — `AgentBrowser::click`'s
    /// `label_candidates` / `label_press_point`). The labels are the
    /// click's own list (`observation::labels_of_checkable`); one counts
    /// when the click pressing it would land on it — the hit test and
    /// `hit_reaches` of [`Self::classify`], or the scrolled hit test of
    /// [`Self::scrollable_reaches`] for one its containers' scrolling
    /// shows. Never for an inert control: the click doesn't fall back
    /// there.
    pub fn reached_through_label(&self, id: NodeId) -> bool {
        if self.inert(id) {
            return false;
        }
        crate::observation::labels_of_checkable(self.document, self.layout_root, id)
            .into_iter()
            .any(|label| match self.classify(label) {
                Reach::Reached => true,
                Reach::Scrollable => self.scrollable_reaches(label),
                _ => false,
            })
    }

    /// P2b browser-too `intercepted`: between the hit and the element they
    /// share, a fixed / sticky / absolute box covers at least 30% of the
    /// viewport (cookie banners, modal backdrops — Chrome is covered too).
    fn covering_overlay(&self, hit: NodeId, target: NodeId, scroll: f32) -> bool {
        let target_line: Vec<NodeId> = self.ancestors_or_self(target).collect();
        let viewport = Rect {
            x: 0.0,
            y: scroll,
            width: self.viewport.width,
            height: self.viewport.height,
        };
        let floor = 0.3 * self.viewport.width * self.viewport.height;
        self.ancestors_or_self(hit)
            .take_while(|n| !target_line.contains(n))
            .filter(|n| self.facts.get(n).is_some_and(|f| f.overlay_position))
            .any(|n| {
                visible_rect(self.layout_root, n, self.clips)
                    .and_then(Result::ok)
                    .is_some_and(|r| intersection_area(r, viewport) >= floor)
            })
    }

    fn ancestors_or_self(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        ancestors_or_self(self.document, id)
    }
}

/// A click whose hit is `hit` acts on `target`: `hit` is the target or
/// inside it, or inside a `<label>` that labels it (label activation starts
/// from the hit node too). The agent's click refuses otherwise (step 1b).
pub fn hit_reaches(document: &Document, hit: NodeId, target: NodeId) -> bool {
    ancestors_or_self(document, hit).any(|n| {
        n == target
            || (document
                .element_data(n)
                .is_some_and(|e| e.tag_name == "label")
                && label_labels(document, n, target))
    })
}

/// `label` labels `target`: by `for` = its `id`, or (no `for`) by holding it.
pub fn label_labels(document: &Document, label: NodeId, target: NodeId) -> bool {
    match document
        .element_data(label)
        .and_then(|e| e.attributes.get("for"))
    {
        // An IDREF stays in its tree (4a).
        Some(for_id) => {
            document
                .element_data(target)
                .and_then(|e| e.attributes.get("id"))
                .is_some_and(|id| id == for_id)
                && document.containing_shadow_root(label) == document.containing_shadow_root(target)
        }
        None => ancestors_or_self(document, target).any(|n| n == label),
    }
}

/// Up the flat tree (compat round 6 4a): a slotted node's slot, a shadow
/// tree's host — a click on slotted text inside a shadow `<button>`
/// reaches the button.
fn ancestors_or_self(document: &Document, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(Some(id), |&n| document.flat_parent(n))
}

fn intersection_area(a: Rect, b: Rect) -> f32 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

fn collect_facts(
    layout_box: &LayoutBox,
    inherited: BoxFacts,
    viewport_width: f32,
    out: &mut BTreeMap<NodeId, BoxFacts>,
) {
    let facts = match styled(layout_box) {
        // A generated box (compat round 5 4a) is its host's, not its own.
        Some(node) if node.is_generated() => return,
        Some(node) => {
            // Text boxes too: they are what most clicks hit.
            let facts = own_facts(layout_box, node, inherited, viewport_width);
            out.entry(node.node_id).or_insert(facts);
            facts
        }
        None => inherited,
    };
    for child in &layout_box.children {
        collect_facts(child, facts, viewport_width, out);
    }
}

fn own_facts(
    layout_box: &LayoutBox,
    node: &StyledNode,
    inherited: BoxFacts,
    viewport_width: f32,
) -> BoxFacts {
    let keyword = |name: &str| match node.value(name) {
        Some(Value::Keyword(k)) => Some(k.as_str()),
        _ => None,
    };
    let hidden = node.visibility_hidden();
    let pointer_none = node.pointer_events_none();
    let far_left = |name: &str| matches!(node.value(name), Some(Value::Length(v, Unit::Px)) if *v <= -viewport_width);
    let author_offset = inherited.author_offset
        || render::transform_for(layout_box).e < 0.0
        || far_left("left")
        || far_left("right")
        || far_left("margin-left");
    BoxFacts {
        hidden,
        pointer_none,
        overlay_position: matches!(keyword("position"), Some("fixed" | "sticky" | "absolute")),
        author_offset,
    }
}

fn styled(layout_box: &LayoutBox) -> Option<&StyledNode> {
    match &layout_box.box_type {
        BoxType::BlockNode(node)
        | BoxType::FlexNode(node)
        | BoxType::GridNode(node)
        | BoxType::TableNode(node) => Some(node),
        BoxType::AnonymousBlock => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mb_page::view::{DocumentView, build_document_view};
    use mb_page::{css, html, style};

    use super::*;

    const VIEWPORT: Viewport = Viewport {
        width: 400.0,
        height: 300.0,
    };

    struct Page {
        document: Document,
        view: DocumentView,
    }

    impl Page {
        fn new(html_source: &str, css_source: &str) -> Self {
            let document = html::parse(html_source).unwrap();
            let sheet = css::parse(css_source).unwrap();
            let view = build_document_view(
                &document,
                std::slice::from_ref(&sheet),
                VIEWPORT.width as usize,
                VIEWPORT.height as usize,
                None,
                &HashMap::new(),
                style::InteractionState::default(),
            )
            .unwrap();
            Self { document, view }
        }

        fn context(&self) -> ReachContext<'_> {
            ReachContext::new(&self.document, &self.view, VIEWPORT, 0.0)
        }

        fn by_id(&self, id_attr: &str) -> NodeId {
            let mut stack = self.document.roots().to_vec();
            while let Some(n) = stack.pop() {
                if self
                    .document
                    .element_data(n)
                    .and_then(|e| e.attributes.get("id"))
                    .is_some_and(|v| v == id_attr)
                {
                    return n;
                }
                stack.extend(
                    self.document
                        .get(n)
                        .map(|d| d.children.clone())
                        .unwrap_or_default(),
                );
            }
            panic!("no #{id_attr}")
        }

        fn reach(&self, id_attr: &str) -> Reach {
            self.context().classify(self.by_id(id_attr))
        }
    }

    const OVERLAY: &str =
        "#cover { position: fixed; left: 0; top: 0; width: 400px; height: 300px; }";

    #[test]
    fn hidden_wins_over_clipped() {
        // The menu is both `visibility: hidden` (on its ancestor — the old
        // engine doesn't inherit it, so the nearest declaration counts) and
        // clipped away by a zero-height overflow box.
        let page = Page::new(
            "<html><body><div id=menu><div id=box><a id=item href=/x>Item</a></div></div><a id=shown href=/y>Shown</a></body></html>",
            "#menu { visibility: hidden; } #box { height: 0; overflow: hidden; }",
        );
        assert_eq!(page.reach("item"), Reach::Hidden);
        assert_eq!(page.reach("shown"), Reach::Reached);
        // A `visible` closer to the element turns it back on.
        let page = Page::new(
            "<html><body><div id=menu><a id=item href=/x>Item</a></div></body></html>",
            "#menu { visibility: hidden; } #item { visibility: visible; }",
        );
        assert_eq!(page.reach("item"), Reach::Reached);
        // Clipped alone stays clipped.
        let page = Page::new(
            "<html><body><div id=box><a id=item href=/x>Item</a></div></body></html>",
            "#box { height: 0; overflow: hidden; }",
        );
        assert_eq!(page.reach("item"), Reach::Clipped);
    }

    #[test]
    fn inert_subtree_is_hidden() {
        let page = Page::new(
            "<html><body><div inert><button id=b>Go</button></div></body></html>",
            "",
        );
        assert_eq!(page.reach("b"), Reach::Hidden);
    }

    #[test]
    fn offscreen_x_is_an_empty_horizontal_intersection_not_an_off_screen_centre() {
        // A 5,117px-wide box: its centre is far right of the window, but
        // part of it is on screen — reachable at the in-view centre.
        let page = Page::new(
            "<html><body><div id=wide>Wide</div><div id=right>Right</div><a id=skip href=#main>Skip</a></body></html>",
            "body { margin: 0; } #wide { width: 5117px; height: 20px; } \
             #right { margin-left: 600px; width: 100px; height: 20px; } \
             #skip { position: absolute; left: -9999px; top: 0; }",
        );
        assert_eq!(page.reach("wide"), Reach::Reached);
        // Pushed past the right edge by layout: ours.
        assert_eq!(
            page.reach("right"),
            Reach::OffscreenX { browser_too: false }
        );
        // A skip link parked at -9999px: Chrome can't show it either.
        assert_eq!(page.reach("skip"), Reach::OffscreenX { browser_too: true });
        let wide = page.by_id("wide");
        let rect = visible_rect(&page.view.layout_root, wide, &page.view.clips)
            .unwrap()
            .unwrap();
        assert_eq!(
            in_view_centre(rect, 0.0, VIEWPORT).map(|p| p.0),
            Some(200.0)
        );
        assert!(
            click_point(rect, 0.0, VIEWPORT).0 > 2000.0,
            "today: box centre"
        );
    }

    #[test]
    fn link_across_lines_is_pressed_on_its_first_line() {
        // Compat round 7 3g: the link continues the line after `pre` and
        // its bold part wraps — a box per line. The union of the two
        // boxes is centred on `post` (second line); WebDriver presses the
        // first client rect, so do we.
        let page = Page::new(
            "<html><body><p id=p><span id=pre>xxxxxxxxxxxx</span><a id=l href=/x>y<b>z</b></a><span id=post>qqqqqq</span></p></body></html>",
            "body { margin: 0; } p { margin: 0; width: 160px; font-size: 16px; } b { font-size: 32px; }",
        );
        assert_eq!(page.reach("l"), Reach::Reached);
        let link = page.by_id("l");
        let rect = visible_rect(&page.view.layout_root, link, &page.view.clips)
            .unwrap()
            .unwrap();
        // 12 toy glyphs of 12px, then the link's `y` on the first line.
        assert_eq!((rect.x, rect.y, rect.width), (144.0, 0.0, 12.0));
    }

    #[test]
    fn link_under_an_overlay_is_intercepted_like_chrome() {
        // Today the link still navigates (geometric LinkTarget match), but
        // in Chrome the click lands on the cover: measured by Chrome's rule.
        let page = Page::new(
            "<html><body><a id=link href=/x>Link</a><div id=cover></div></body></html>",
            OVERLAY,
        );
        let Reach::Intercepted(i) = page.reach("link") else {
            panic!("{:?}", page.reach("link"))
        };
        assert_eq!(i.cause, InterceptCause::Other);
        assert_eq!(i.by, Some(page.by_id("cover")));
        assert!(i.overlay, "a fixed cover over the viewport: Chrome too");
    }

    #[test]
    fn skip_link_above_the_page_top_is_browser_too() {
        // Parked above the page (`top: -100px`): the click point has no box
        // under it. Chrome can't show it either — browser-too since the
        // P2b vertical row (user decision 2026-11-28); not an overlay.
        let page = Page::new(
            "<html><body><a id=skip href=#main>Skip</a><a id=partly href=#x>Partly</a><p>text</p></body></html>",
            "body { margin: 0; } \
             #skip { position: absolute; left: 0; top: -100px; } \
             #partly { position: absolute; left: 100px; top: -5px; height: 20px; }",
        );
        let Reach::Intercepted(i) = page.reach("skip") else {
            panic!("{:?}", page.reach("skip"))
        };
        assert_eq!((i.cause, i.by), (InterceptCause::Other, None));
        assert!(i.above_page && !i.overlay);
        assert!(page.reach("skip").browser_too());
        // Partly above the top: the visible part is clicked.
        assert_eq!(page.reach("partly"), Reach::Reached);
    }

    #[test]
    fn button_under_an_overlay_is_intercepted() {
        // A small static box drawn over the button by layout order: ours.
        let page = Page::new(
            "<html><body><button id=b>Go</button><div id=over></div></body></html>",
            "#b { width: 100px; height: 30px; } #over { margin-top: -30px; width: 100px; height: 30px; position: relative; }",
        );
        let Reach::Intercepted(i) = page.reach("b") else {
            panic!("{:?}", page.reach("b"))
        };
        assert_eq!(i.cause, InterceptCause::Other);
        assert!(!i.browser_too());
        // The same cover with `pointer-events: none` lets the click through
        // as in Chrome (step 0 counted it as `PointerNoneOverlay`; since 1b
        // the hit test itself passes through, so that cause stays 0).
        let page = Page::new(
            "<html><body><button id=b>Go</button><div id=over></div></body></html>",
            "#b { width: 100px; height: 30px; } #over { margin-top: -30px; width: 100px; height: 30px; position: relative; pointer-events: none; }",
        );
        assert_eq!(page.reach("b"), Reach::Reached);
    }

    #[test]
    fn own_pointer_events_none_is_browser_too_in_round_6_only() {
        // Round 6 P3: a keyboard-only toggle that is itself
        // `pointer-events: none` (5차 apple 11): the click goes through it
        // to the box under it — Chrome too. The frozen split keeps it ours.
        let page = Page::new(
            "<html><body><div id=under></div><button id=b>Go</button></body></html>",
            "#under { width: 100px; height: 30px; } \
             #b { position: absolute; left: 0; top: 0; width: 100px; height: 30px; pointer-events: none; }",
        );
        let Reach::Intercepted(i) = page.reach("b") else {
            panic!("{:?}", page.reach("b"))
        };
        assert!(i.self_pointer_none);
        assert!(!i.browser_too() && i.browser_too6());
        assert!(!page.reach("b").browser_too() && page.reach("b").browser_too6());
        // Computed, so inherited: `auto` under a `none` ancestor takes
        // clicks again — covered by a static box it is ours in both.
        let page = Page::new(
            "<html><body><div id=wrap><button id=b>Go</button></div><div id=over></div></body></html>",
            "#wrap { pointer-events: none; } \
             #b { pointer-events: auto; width: 100px; height: 30px; } \
             #over { margin-top: -30px; width: 100px; height: 30px; position: relative; }",
        );
        let Reach::Intercepted(i) = page.reach("b") else {
            panic!("{:?}", page.reach("b"))
        };
        assert!(!i.self_pointer_none);
        assert!(!i.browser_too6());
    }

    #[test]
    fn z_order_interception_is_classified_separately() {
        // The button paints on top (z-index) but comes first in the
        // document. Step 0's DFS hit test picked the later box (`ZOrder`);
        // since 1b-z the hit test walks paint order, so it is reached and
        // that cause stays 0.
        let page = Page::new(
            "<html><body><button id=b>Go</button><div id=later></div></body></html>",
            "#b { position: absolute; left: 0; top: 0; width: 100px; height: 30px; z-index: 2; } \
             #later { position: relative; width: 100px; height: 30px; }",
        );
        assert_eq!(page.reach("b"), Reach::Reached);
    }

    #[test]
    fn label_ancestor_of_the_hit_counts_as_the_target() {
        // Checkbox hack: the box is covered by its own label (and one in
        // another place labels it by `for`) — clicking the label is
        // clicking the checkbox.
        let page = Page::new(
            "<html><body><label id=wrap><input type=checkbox id=c><span id=face>Menu</span></label>\
             <input type=checkbox id=d><label for=d id=lab>Other</label></body></html>",
            "#face { position: absolute; left: 0; top: 0; width: 60px; height: 30px; } \
             #d { position: absolute; left: 100px; top: 0; } \
             #lab { position: absolute; left: 90px; top: 0; width: 60px; height: 30px; }",
        );
        assert_eq!(page.reach("c"), Reach::Reached);
        assert_eq!(page.reach("d"), Reach::Reached);
        // A label for something else is an interception.
        let page = Page::new(
            "<html><body><input type=checkbox id=d><input id=e><label for=e id=lab>Other</label></body></html>",
            "#d { position: absolute; left: 100px; top: 0; } \
             #lab { position: absolute; left: 90px; top: 0; width: 60px; height: 30px; }",
        );
        assert!(
            matches!(page.reach("d"), Reach::Intercepted(_)),
            "{:?}",
            page.reach("d")
        );
    }

    // Round 5 P2: `clipped` split by whether scrolling the scroll
    // containers (hidden ones too — D4) would show the element.
    const SIDEBAR: &str = "body { margin: 0; } #box { width: 200px; height: 100px; } \
                           #pad { height: 300px; } #t { display: block; height: 20px; }";

    fn sidebar(overflow: &str) -> Page {
        Page::new(
            "<html><body><div id=box><div id=pad></div><a id=t href=/x>Far</a></div></body></html>",
            &format!("{SIDEBAR} #box {{ overflow: {overflow}; }}"),
        )
    }

    #[test]
    fn link_low_in_a_scroll_container_is_scrollable() {
        let page = sidebar("auto");
        assert_eq!(page.reach("t"), Reach::Scrollable);
        assert_eq!(page.reach("t").category(), Some("clipped"), "frozen name");
        assert!(!page.reach("t").browser_too());
    }

    #[test]
    fn link_low_in_an_overflow_hidden_box_is_scrollable() {
        // D4: `hidden` is a scroll container (script and the agent's click
        // scroll it; a person's wheel doesn't).
        assert_eq!(sidebar("hidden").reach("t"), Reach::Scrollable);
    }

    #[test]
    fn link_under_overflow_clip_stays_clipped() {
        assert_eq!(sidebar("clip").reach("t"), Reach::Clipped);
    }

    #[test]
    fn link_past_the_scroll_range_stays_clipped() {
        // Pulled above the port by a negative margin: overflow past the
        // top edge can't be scrolled to.
        let page = Page::new(
            "<html><body><div id=box><a id=t href=/x>Up</a><div id=pad></div></div></body></html>",
            "body { margin: 0; } #box { margin-top: 100px; height: 100px; overflow: auto; } \
             #t { display: block; height: 20px; margin-top: -60px; } #pad { height: 300px; }",
        );
        assert_eq!(page.reach("t"), Reach::Clipped);
    }

    #[test]
    fn scroll_container_hidden_by_an_outer_clip_stays_clipped() {
        let page = Page::new(
            "<html><body><div id=outer><div id=box><a id=t href=/x>In</a></div></div></body></html>",
            "body { margin: 0; } #outer { height: 0; overflow: clip; } \
             #box { height: 100px; overflow: auto; } #t { display: block; height: 20px; }",
        );
        assert_eq!(page.reach("t"), Reach::Clipped);
    }

    #[test]
    fn link_in_two_nested_scroll_containers_is_scrollable() {
        let page = Page::new(
            "<html><body><div id=outer><div id=pad1></div><div id=inner><div id=pad2></div>\
             <a id=t href=/x>Deep</a></div></div></body></html>",
            "body { margin: 0; } #outer { height: 100px; overflow: auto; } #pad1 { height: 200px; } \
             #inner { height: 100px; overflow: auto; } #pad2 { height: 200px; } \
             #t { display: block; height: 20px; }",
        );
        assert_eq!(page.reach("t"), Reach::Scrollable);
    }

    #[test]
    fn scroll_plan_is_shared_by_view_and_reach() {
        // The probe's plan is the engine's own (1c's click calls the same
        // `view::scroll_plan`): inner container first, then the outer one,
        // each centring what is left of the link in its port.
        let page = Page::new(
            "<html><body><div id=outer><div id=pad1></div><div id=inner><div id=pad2></div>\
             <a id=t href=/x>Deep</a></div></div></body></html>",
            "body { margin: 0; } #outer { height: 100px; overflow: auto; } #pad1 { height: 200px; } \
             #inner { height: 100px; overflow: auto; } #pad2 { height: 200px; } \
             #t { display: block; height: 20px; }",
        );
        let t = page.by_id("t");
        let plan = scroll_plan(
            &page.view.layout_root,
            &page.view.scrolls,
            &page.view.clips,
            t,
        )
        .unwrap();
        let rect = index::find_rect(&page.view.layout_root, t).unwrap();
        assert_eq!(
            plan,
            view::scroll_plan(&page.view.scrolls, &page.view.clips, t, rect)
        );
        // Link at y 400 in the inner port [200, 300) (scroll range 120):
        // centre wants 150, clamped to 120 → link at 280..300. Then the
        // outer port [0, 100) (range 200): 290 − 50 = 240 → clamped 200.
        assert_eq!(
            plan.steps,
            vec![(page.by_id("inner"), 120.0), (page.by_id("outer"), 200.0)]
        );
        let shown = plan.visible.unwrap();
        assert_eq!((shown.y, shown.height), (80.0, 20.0));
        // Outside any container: no steps, its own box.
        let outer = page.by_id("outer");
        let plan = scroll_plan(
            &page.view.layout_root,
            &page.view.scrolls,
            &page.view.clips,
            outer,
        )
        .unwrap();
        assert!(plan.steps.is_empty());
        assert!(plan.visible.is_some());
    }

    #[test]
    fn reach_uses_the_clamped_scroll_position_click_would_use() {
        // The button sits near the bottom of the page: `click` asks to
        // centre it (420), the engine clamps to the last page-full (300).
        // The hit is tested at 300, exactly where the click would happen.
        let page = Page::new(
            "<html><body><div id=spacer></div><div id=b>Go</div><div id=foot></div></body></html>",
            "body { margin: 0; } #spacer { height: 560px; } #b { height: 20px; } \
             #foot { height: 20px; }",
        );
        let b = page.by_id("b");
        let rect = visible_rect(&page.view.layout_root, b, &page.view.clips)
            .unwrap()
            .unwrap();
        assert_eq!(page.view.document_height, 600.0);
        assert_eq!(scroll_target(rect, 0.0, VIEWPORT.height), Some(420.0));
        let (scroll, point) = page.context().click_position(b).unwrap();
        assert_eq!(scroll, 300.0);
        assert_eq!(
            scroll,
            clamped_scroll(420.0, window_height(VIEWPORT), 600.0)
        );
        // The button's middle (doc y 570) at that scroll, in window terms.
        assert_eq!(point.1, 570.0 - 300.0 + CHROME_HEIGHT);
        assert_eq!(page.reach("b"), Reach::Reached);
    }

    #[test]
    fn radio_reached_through_its_label_counts_as_reached() {
        // hani's chip tabs (round 5 stage 2, D9 ②′ rule 5b): the radios
        // are `.sr-only` — absolute over the whole tab bar, `z-index: -1`,
        // `pointer-events: none` — so the hit at their centre is the bar
        // itself. The click presses the `<label for>` instead (round 4
        // 1c′); a radio with no label stays intercepted.
        let page = Page::new(
            "<html><body><div id=wrap>\
               <div><input type=radio id=r1 name=t class=sr><label for=r1 id=l1>One</label></div>\
               <div><input type=radio id=r2 name=t class=sr></div>\
             </div><div inert><input type=radio id=r3 class=sr2><label for=r3>Three</label></div>\
             </body></html>",
            "#wrap { position: relative; width: 300px; height: 40px; } \
             .sr { position: absolute; top: 0; left: 0; right: 0; bottom: 0; z-index: -1; \
                   width: 100%; height: 100%; opacity: 0; pointer-events: none; } \
             label { display: inline-block; width: 50px; height: 20px; }",
        );
        let ctx = page.context();
        for id in ["r1", "r2"] {
            assert!(
                matches!(ctx.classify(page.by_id(id)), Reach::Intercepted(_)),
                "{id} is intercepted by the bar: {:?}",
                ctx.classify(page.by_id(id))
            );
        }
        assert_eq!(ctx.classify(page.by_id("l1")), Reach::Reached);
        assert!(ctx.reached_through_label(page.by_id("r1")));
        assert!(!ctx.reached_through_label(page.by_id("r2")));
        // The click doesn't fall back for an inert control.
        assert!(!ctx.reached_through_label(page.by_id("r3")));
    }
}
