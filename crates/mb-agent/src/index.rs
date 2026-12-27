// One pass over the DOM and the layout tree, building the lookups the role /
// name / text code needs: document order, `id` attribute → node,
// `<label for>` → label, and node → laid-out rect.
//
// BTreeMap rather than HashMap throughout: these maps are only lookups today,
// but keeping them ordered means nothing iteration-order-dependent can sneak
// into the observation later (determinism rule, AGENTS.md).

use std::collections::{BTreeMap, BTreeSet};

use mb_page::dom::{Document, ElementData, NodeId, NodeType};
use mb_page::layout::{BoxType, ClipTable, LayoutBox, Rect, ScrollTable};
use mb_page::render::{self, Affine};
use mb_page::view::ScrollState;

/// The frame's element scrolling (compat round 5 1c): the view's scroll
/// table and the offsets. `None` = nothing scrolled (the probe's frozen
/// geometry, unit tests).
pub type Scrolled<'a> = Option<(&'a ScrollTable, &'a ScrollState)>;

/// How far `node`'s boxes are moved by its scroll containers.
fn shift_of(scroll: Scrolled<'_>, node: NodeId) -> (f32, f32) {
    match scroll {
        Some((table, state)) => state.box_shift(table, node),
        None => (0.0, 0.0),
    }
}

fn moved(rect: Rect, (dx, dy): (f32, f32)) -> Rect {
    Rect {
        x: rect.x - dx,
        y: rect.y - dy,
        ..rect
    }
}

/// `node`'s clipped part of `rect` (already moved) with scrolling.
fn visible_part(clips: &ClipTable, scroll: Scrolled<'_>, node: NodeId, rect: Rect) -> Option<Rect> {
    match scroll {
        None => clips.visible_rect(node, rect),
        Some((table, state)) => match state.clip_of(table, clips, node) {
            None => Some(rect),
            Some(clip) => mb_page::layout::clip::intersect(rect, clip),
        },
    }
}

use crate::text::{collapse_whitespace, push_text_piece, push_text_piece_after};

pub(crate) struct DomIndex<'a> {
    pub(crate) document: &'a Document,
    /// Every live node, in document (pre-order DFS) order.
    pub(crate) order: Vec<NodeId>,
    /// `id` attribute → the first element with it, per tree (compat round
    /// 6 4a): an id names an element of its own tree — the document's
    /// (`None`) or one shadow root's.
    ids: BTreeMap<(Option<NodeId>, String), NodeId>,
    labels_for: BTreeMap<(Option<NodeId>, String), NodeId>,
    rects: BTreeMap<NodeId, Rect>,
    /// Nodes whose computed `visibility` hides them (compat round 4 1a).
    invisible: BTreeSet<NodeId>,
    /// Nodes inside an `inert` subtree (computed — N4).
    inert: BTreeSet<NodeId>,
    /// Nodes that are or sit under `aria-hidden="true"` (compat round 5
    /// 1d, D7) — inherited down the DOM; a descendant's
    /// `aria-hidden="false"` doesn't take it back (ARIA).
    aria_hidden: BTreeSet<NodeId>,
    /// `::before`/`::after` text a name reads (compat round 4 5c-1), from
    /// the styled nodes of the layout: (before, after), each already the
    /// alternative text when there is one and empty for icon-font glyphs.
    generated: BTreeMap<NodeId, (String, String)>,
    /// List items' marker text (compat round 6 3c, D6 A — `"1. "`,
    /// `"• "`): read before the item's text, never part of a name.
    markers: BTreeMap<NodeId, String>,
    click_listeners: BTreeSet<NodeId>,
    /// `display: contents` elements (no box of their own, 3a): whether any
    /// lifted box is visible / not inert.
    contents: BTreeMap<NodeId, (bool, bool)>,
}

impl<'a> DomIndex<'a> {
    /// `scroll`: rects follow element scrolling (compat round 5 1c — the
    /// observation's viewport scope and the window's badges).
    pub(crate) fn build(
        document: &'a Document,
        layout_root: &LayoutBox,
        click_listeners: &[NodeId],
        scroll: Scrolled<'_>,
    ) -> Self {
        let mut index = Self {
            document,
            order: Vec::new(),
            ids: BTreeMap::new(),
            labels_for: BTreeMap::new(),
            rects: BTreeMap::new(),
            invisible: BTreeSet::new(),
            inert: BTreeSet::new(),
            aria_hidden: BTreeSet::new(),
            generated: BTreeMap::new(),
            markers: BTreeMap::new(),
            click_listeners: click_listeners.iter().copied().collect(),
            contents: BTreeMap::new(),
        };
        for &root in document.roots() {
            index.visit(root, false, 1);
        }
        index.collect_rects(layout_root, scroll);
        // A `contents` element is hidden / inert when every box lifted out
        // of it is (its own `visibility` reaches them by inheritance).
        for (&id, &(visible, live)) in &index.contents {
            if !visible {
                index.invisible.insert(id);
            }
            if !live {
                index.inert.insert(id);
            }
        }
        index
    }

    /// Pre-order over the flat tree (compat round 6 4a): what renders, in
    /// the order it renders — a host's shadow tree, a slot's assigned
    /// nodes; down to `MAX_FLAT_DEPTH`.
    fn visit(&mut self, id: NodeId, under_aria_hidden: bool, depth: usize) {
        let document = self.document;
        let Some(node) = document.get(id) else {
            return;
        };
        self.order.push(id);
        let aria_hidden = under_aria_hidden || has_aria_hidden_true(self.document, id);
        if aria_hidden {
            self.aria_hidden.insert(id);
        }
        if let NodeType::Element(element) = &node.node_type {
            let tree = document.containing_shadow_root(id);
            if let Some(attr_id) = element.attributes.get("id") {
                self.ids.entry((tree, attr_id.clone())).or_insert(id);
            }
            if element.tag_name == "label"
                && let Some(target) = element.attributes.get("for")
            {
                self.labels_for.entry((tree, target.clone())).or_insert(id);
            }
        }
        if depth >= mb_page::dom::MAX_FLAT_DEPTH {
            return;
        }
        for &child in document.flat_children(id).iter() {
            self.visit(child, aria_hidden, depth + 1);
        }
    }

    // Layout coordinates are already document-absolute (scroll is applied
    // only at paint / hit-test time), so the border box is stored as-is.
    // A node that owns several boxes gets the union of them.
    /// A generated box (compat round 5 4a) isn't one of its host's boxes
    /// (`getBoundingClientRect` leaves it out too): skipped, with its
    /// children. The host's name still reads its text (`generated`).
    /// Gives back the union of the outermost floats with area in the box's
    /// tree, itself included: the rect of an element whose own box has none
    /// (see [`stand_ins`]).
    fn collect_rects(&mut self, layout_box: &LayoutBox, scroll: Scrolled<'_>) -> Option<Rect> {
        if styled_node(layout_box).is_some_and(|n| n.is_generated()) {
            return None;
        }
        let mut own = None;
        let styled = match &layout_box.box_type {
            BoxType::BlockNode(node)
            | BoxType::FlexNode(node)
            | BoxType::GridNode(node)
            | BoxType::TableNode(node) => Some(node),
            BoxType::AnonymousBlock => None,
        };
        if let Some(node) = styled.filter(|node| !node.is_around_a_text()) {
            let d = &layout_box.dimensions;
            let rect = Rect {
                x: d.content.x - d.padding.left - d.border.left,
                y: d.content.y - d.padding.top - d.border.top,
                width: d.border.left
                    + d.padding.left
                    + d.content.width
                    + d.padding.right
                    + d.border.right,
                height: d.border.top
                    + d.padding.top
                    + d.content.height
                    + d.padding.bottom
                    + d.border.bottom,
            };
            let rect = moved(rect, shift_of(scroll, node.node_id));
            own = Some((node, rect));
            self.rects
                .entry(node.node_id)
                .and_modify(|existing| *existing = union(*existing, rect))
                .or_insert(rect);
            if node.visibility_hidden() {
                self.invisible.insert(node.node_id);
            }
            if node.inert() {
                self.inert.insert(node.node_id);
            }
            if let Some(generated) = &node.generated {
                let text = |side: &Option<mb_page::style::GeneratedText>| {
                    side.as_ref().map(name_text).unwrap_or_default()
                };
                let (before, after) = (text(&generated.before), text(&generated.after));
                if !before.is_empty() || !after.is_empty() {
                    self.generated.insert(node.node_id, (before, after));
                }
                if let Some(marker) = &generated.marker {
                    self.markers.insert(node.node_id, marker.clone());
                }
            }
            // A `display: contents` element (3a) gets the union of the
            // boxes lifted out of it that have area (an empty one would
            // stretch the union to wherever it sits).
            for &ancestor in &node.contents_ancestors {
                if rect.width > 0.0 || rect.height > 0.0 {
                    self.rects
                        .entry(ancestor)
                        .and_modify(|existing| {
                            *existing = if existing.width > 0.0 || existing.height > 0.0 {
                                union(*existing, rect)
                            } else {
                                rect
                            }
                        })
                        .or_insert(rect);
                } else {
                    self.rects.entry(ancestor).or_insert(rect);
                }
                let seen = self.contents.entry(ancestor).or_insert((false, false));
                seen.0 |= !node.visibility_hidden();
                seen.1 |= !node.inert();
            }
        }
        let mut floats: Option<Rect> = None;
        for child in &layout_box.children {
            if let Some(rect) = self.collect_rects(child, scroll) {
                floats = Some(floats.map_or(rect, |f| union(f, rect)));
            }
        }
        let Some((node, rect)) = own else {
            return floats;
        };
        if has_area(rect) {
            return if mb_page::layout::is_floated(node) {
                Some(rect)
            } else {
                floats
            };
        }
        if let (Some(floats), Some(known)) = (floats, self.rects.get_mut(&node.node_id)) {
            *known = if has_area(*known) {
                union(*known, floats)
            } else {
                floats
            };
        }
        floats
    }

    pub(crate) fn element(&self, id: NodeId) -> Option<&'a ElementData> {
        self.document.element_data(id)
    }

    pub(crate) fn tag(&self, id: NodeId) -> Option<&'a str> {
        self.element(id).map(|e| e.tag_name.as_str())
    }

    pub(crate) fn attr(&self, id: NodeId, name: &str) -> Option<&'a str> {
        self.element(id)?.attributes.get(name).map(String::as_str)
    }

    pub(crate) fn has_attr(&self, id: NodeId, name: &str) -> bool {
        self.attr(id, name).is_some()
    }

    /// The flat-tree parent (4a): a slotted node's slot, a shadow tree's
    /// host — the accessibility tree's.
    pub(crate) fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.document.flat_parent(id)
    }

    /// The flat-tree children (4a).
    pub(crate) fn children(&self, id: NodeId) -> std::borrow::Cow<'a, [NodeId]> {
        self.document.flat_children(id)
    }

    /// A list item's marker text (compat round 6 3c).
    pub(crate) fn marker(&self, id: NodeId) -> Option<&str> {
        self.markers.get(&id).map(String::as_str)
    }

    pub(crate) fn rect(&self, id: NodeId) -> Option<Rect> {
        self.rects.get(&id).copied()
    }

    /// Computed `visibility: hidden`/`collapse` (its box exists and keeps
    /// its space, but nothing of it shows).
    /// `id` is or sits under `aria-hidden="true"` (compat round 5 1d).
    pub(crate) fn is_aria_hidden(&self, id: NodeId) -> bool {
        self.aria_hidden.contains(&id)
    }

    /// `id` itself carries `aria-hidden="true"` — where accname stops
    /// reading a name from content (its subtree is skipped).
    pub(crate) fn sets_aria_hidden(&self, id: NodeId) -> bool {
        has_aria_hidden_true(self.document, id)
    }

    pub(crate) fn is_invisible(&self, id: NodeId) -> bool {
        self.invisible.contains(&id)
    }

    /// Inside an `inert` subtree.
    pub(crate) fn is_inert(&self, id: NodeId) -> bool {
        self.inert.contains(&id)
    }

    /// Has a `click` listener registered from JS (addEventListener / on*).
    pub(crate) fn has_click_listener(&self, id: NodeId) -> bool {
        self.click_listeners.contains(&id)
    }

    /// The element with `id` `value` in `from`'s tree (4a: an IDREF
    /// never crosses a shadow boundary).
    pub(crate) fn by_id_attr(&self, from: NodeId, value: &str) -> Option<NodeId> {
        let tree = self.document.containing_shadow_root(from);
        self.ids.get(&(tree, value.to_string())).copied()
    }

    /// The `<label for>` naming `id_attr` in `from`'s tree.
    pub(crate) fn label_for(&self, from: NodeId, id_attr: &str) -> Option<NodeId> {
        let tree = self.document.containing_shadow_root(from);
        self.labels_for.get(&(tree, id_attr.to_string())).copied()
    }

    /// Nearest ancestor (excluding `id` itself) with the given tag.
    pub(crate) fn ancestor_with_tag(&self, id: NodeId, tag: &str) -> Option<NodeId> {
        let mut current = self.parent(id);
        while let Some(node) = current {
            if self.tag(node) == Some(tag) {
                return Some(node);
            }
            current = self.parent(node);
        }
        None
    }

    /// Whitespace-collapsed text of every descendant text node. `skip`
    /// prunes subtrees whose text shouldn't count (e.g. the `<input>` inside
    /// a `<label>`, or `<script>`) and text nodes (`visibility: hidden`
    /// text — it inherits the value, so a `visible` child still counts).
    pub(crate) fn text_content(&self, id: NodeId, skip: &dyn Fn(NodeId) -> bool) -> String {
        let mut raw = String::new();
        self.push_text(id, skip, &mut raw);
        collapse_whitespace(&raw)
    }

    fn push_text(&self, id: NodeId, skip: &dyn Fn(NodeId) -> bool, out: &mut String) {
        let Some(node) = self.document.get(id) else {
            return;
        };
        match &node.node_type {
            // Comments are never read (round 6 1a).
            NodeType::Comment(_) | NodeType::DocumentFragment => {}
            NodeType::Text(text) => {
                if !skip(id) {
                    push_text_piece_after(out, text, continues_text(self.document, id));
                }
            }
            NodeType::Element(element) => {
                // Never-rendered content has no text to a reader; Google
                // nests `<style>` in its buttons.
                if skip(id) || is_unrendered_text_container(&element.tag_name) {
                    return;
                }
                // accname 1.2 §2F: the element's `::before` and `::after`
                // text around its own (5c-1).
                let generated = self.generated.get(&id);
                if let Some((before, _)) = generated.filter(|(b, _)| !b.is_empty()) {
                    push_text_piece(out, before);
                }
                for &child in self.document.flat_children(id).iter() {
                    self.push_text(child, skip, out);
                }
                if let Some((_, after)) = generated.filter(|(_, a)| !a.is_empty()) {
                    push_text_piece(out, after);
                }
            }
        }
    }
}

/// What a name reads from one pseudo-element's `content` (5c-1): the
/// alternative text after `/` when there is one (CSS Content 3 — an empty
/// one reads nothing), else the text — but not icon-font glyphs: text made
/// only of private-use characters (and whitespace) reads nothing.
fn name_text(generated: &mb_page::style::GeneratedText) -> String {
    let text = generated.alt.as_deref().unwrap_or(&generated.text);
    let private_use =
        |c: char| matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD);
    if text.chars().all(|c| c.is_whitespace() || private_use(c)) {
        String::new()
    } else {
        text.to_string()
    }
}

fn is_unrendered_text_container(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "template" | "noscript")
}

/// Border-box rect of `id` in the current layout (document coordinates),
/// without building a whole index. Used right before acting on an element.
/// A `display: contents` element (no box) answers with its lifted boxes,
/// one whose box has no area with its [`stand_ins`].
pub(crate) fn find_rect(layout_box: &LayoutBox, id: NodeId) -> Option<Rect> {
    match find_own_rect(layout_box, id) {
        Some(own) if has_area(own) => Some(own),
        own => contents_rect(layout_box, id).or(own),
    }
}

fn has_area(rect: Rect) -> bool {
    rect.width > 0.0 && rect.height > 0.0
}

/// The boxes a person sees and presses for an element whose own box has no
/// area: the floats in it. A link with only a floated picture has an empty
/// box (CSS 2.1 §10.6.3 — only a formatting context holds its floats).
fn stand_ins(layout_box: &LayoutBox) -> impl Iterator<Item = &LayoutBox> {
    let mut stack: Vec<&LayoutBox> = layout_box.children.iter().rev().collect();
    std::iter::from_fn(move || {
        while let Some(b) = stack.pop() {
            if stands_in(b) {
                return Some(b);
            }
            stack.extend(b.children.iter().rev());
        }
        None
    })
}

fn stands_in(b: &LayoutBox) -> bool {
    styled_node(b).is_some_and(|n| !n.is_generated() && mb_page::layout::is_floated(n))
        && has_area(border_box(b))
}

fn find_own_rect(layout_box: &LayoutBox, id: NodeId) -> Option<Rect> {
    if styled_node(layout_box).is_some_and(|n| n.is_generated()) {
        return None;
    }
    let own = match &layout_box.box_type {
        BoxType::BlockNode(node)
        | BoxType::FlexNode(node)
        | BoxType::GridNode(node)
        | BoxType::TableNode(node)
            if node.node_id == id =>
        {
            let d = &layout_box.dimensions;
            Some(Rect {
                x: d.content.x - d.padding.left - d.border.left,
                y: d.content.y - d.padding.top - d.border.top,
                width: d.border.left
                    + d.padding.left
                    + d.content.width
                    + d.padding.right
                    + d.border.right,
                height: d.border.top
                    + d.padding.top
                    + d.content.height
                    + d.padding.bottom
                    + d.border.bottom,
            })
        }
        _ => None,
    };
    layout_box
        .children
        .iter()
        .filter_map(|child| find_own_rect(child, id))
        .fold(own, |acc, r| Some(acc.map_or(r, |a| union(a, r))))
}

/// A `display: contents` element's rect (3a): the union of the boxes with
/// area lifted out of it — or, for an element whose own box has none, of
/// its [`stand_ins`]. One walk.
fn contents_rect(layout_box: &LayoutBox, id: NodeId) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    let mut stack = vec![layout_box];
    while let Some(b) = stack.pop() {
        if styled_node(b).is_some_and(|n| n.is_generated()) {
            continue;
        }
        if styled_node(b).is_some_and(|n| n.contents_ancestors.contains(&id)) {
            let rect = border_box(b);
            if rect.width > 0.0 || rect.height > 0.0 {
                out = Some(out.map_or(rect, |o| union(o, rect)));
            }
        }
        if styled_node(b).is_some_and(|n| n.node_id == id) && !has_area(border_box(b)) {
            out = stand_ins(b).map(border_box).chain(out).reduce(union);
        }
        stack.extend(b.children.iter());
    }
    out
}

fn styled_node(b: &LayoutBox) -> Option<&mb_page::style::StyledNode> {
    match &b.box_type {
        BoxType::BlockNode(node)
        | BoxType::FlexNode(node)
        | BoxType::GridNode(node)
        | BoxType::TableNode(node) => Some(node),
        BoxType::AnonymousBlock => None,
    }
}

/// `aria-hidden="true"` (ASCII case-insensitive, trimmed) on `id` itself.
fn has_aria_hidden_true(document: &Document, id: NodeId) -> bool {
    document
        .element_data(id)
        .and_then(|e| e.attributes.get("aria-hidden"))
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
}

/// Where `id` can be clicked: each of its boxes' border box mapped through
/// the paint transforms (page coordinates, the space the hit test and the
/// clip table use), cut to the box's overflow clip, unioned — or, for an
/// inline with a box per line (compat round 7 3g), its first visible line. `None` = no
/// box; `Some(Err(()))` = boxes exist but the clip hides all of them.
/// Under a rotation the box's bounding box stands in (the hit test maps
/// the point back exactly; the bounding-box centre is inside for the
/// convex shapes boxes are).
///
/// `scroll` (compat round 5 1c): each box moved by its scroll containers'
/// offsets and cut to the clip the frame gives it.
pub(crate) fn find_visible_rect(
    layout_box: &LayoutBox,
    id: NodeId,
    clips: &ClipTable,
    scroll: Scrolled<'_>,
) -> Option<Result<Rect, ()>> {
    let mut found = false;
    // None of its boxes has area (see `stand_ins`).
    let mut empty = true;
    let mut fragments = 0;
    let mut visible: Option<Rect> = None;
    let mut first_line: Option<Rect> = None;
    let mut stack = vec![(layout_box, Affine::IDENTITY)];
    while let Some((b, inherited)) = stack.pop() {
        if styled_node(b).is_some_and(|n| n.is_generated()) {
            continue;
        }
        let matrix = inherited.compose(render::transform_for(b));
        if let BoxType::BlockNode(node)
        | BoxType::FlexNode(node)
        | BoxType::GridNode(node)
        | BoxType::TableNode(node) = &b.box_type
            && node.node_id == id
        {
            found = true;
            fragments += 1;
            empty &= !has_area(border_box(b));
            let page = moved(page_rect(border_box(b), matrix), shift_of(scroll, id));
            if let Some(part) = visible_part(clips, scroll, id, page) {
                if first_line.is_none() && part.width > 0.0 && part.height > 0.0 {
                    first_line = Some(part);
                }
                visible = Some(visible.map_or(part, |v| union(v, part)));
            }
        }
        for child in b.children.iter().rev() {
            stack.push((child, matrix));
        }
    }
    if found {
        // A node with a box per line (compat round 7 3g — an inline laid
        // out across lines) is pressed on its first visible line, as
        // WebDriver presses the first client rect: the union's centre can
        // sit on other text between the lines.
        if fragments > 1 && !empty {
            return Some(first_line.or(visible).ok_or(()));
        }
        if !empty {
            return Some(visible.ok_or(()));
        }
        return contents_click_rect(layout_box, id, clips, scroll).or(Some(visible.ok_or(())));
    }
    contents_click_rect(layout_box, id, clips, scroll)
}

/// The box of `id` the way [`find_visible_rect`] sees it but before any
/// clip (compat round 5 P2 — what a scroll plan moves): its boxes under
/// their transforms, unioned, with the node that owns them (`id` itself;
/// for a `display: contents` element its first lifted box with area, for one
/// whose box has none its first stand-in). `None` without a box.
pub(crate) fn find_page_rect(layout_box: &LayoutBox, id: NodeId) -> Option<(NodeId, Rect)> {
    let mut found: Option<Rect> = None;
    let mut first_lifted: Option<(NodeId, Rect)> = None;
    let mut stack = vec![(layout_box, Affine::IDENTITY, false)];
    while let Some((b, inherited, mut inside)) = stack.pop() {
        if styled_node(b).is_some_and(|n| n.is_generated()) {
            continue;
        }
        let matrix = inherited.compose(render::transform_for(b));
        if let Some(node) = styled_node(b) {
            if node.node_id == id {
                let page = page_rect(border_box(b), matrix);
                found = Some(found.map_or(page, |f| union(f, page)));
                inside = !has_area(border_box(b));
            } else if first_lifted.is_none()
                && (node.contents_ancestors.contains(&id) || (inside && stands_in(b)))
            {
                let border = border_box(b);
                if border.width > 0.0 && border.height > 0.0 {
                    first_lifted = Some((node.node_id, page_rect(border, matrix)));
                }
            }
        }
        for child in b.children.iter().rev() {
            stack.push((child, matrix, inside));
        }
    }
    match found {
        Some(rect) if has_area(rect) => Some((id, rect)),
        _ => first_lifted.or(found.map(|rect| (id, rect))),
    }
}

/// Where a `display: contents` element is clicked (3a): its **first**
/// lifted box with area, not the union (whose centre can fall between the
/// children) — and one whose own box has no area its first stand-in. The
/// first such box that shows through its clip; `Err` when
/// every one is clipped away, `None` when none has area.
fn contents_click_rect(
    layout_box: &LayoutBox,
    id: NodeId,
    clips: &ClipTable,
    scroll: Scrolled<'_>,
) -> Option<Result<Rect, ()>> {
    let mut found = false;
    let mut stack = vec![(layout_box, Affine::IDENTITY, false)];
    while let Some((b, inherited, inside)) = stack.pop() {
        let matrix = inherited.compose(render::transform_for(b));
        if let Some(node) = styled_node(b)
            && (node.contents_ancestors.contains(&id) || (inside && stands_in(b)))
        {
            let border = border_box(b);
            if border.width > 0.0 && border.height > 0.0 {
                found = true;
                let page = moved(page_rect(border, matrix), shift_of(scroll, node.node_id));
                if let Some(part) = visible_part(clips, scroll, node.node_id, page) {
                    return Some(Ok(part));
                }
            }
        }
        let inside = inside || styled_node(b).is_some_and(|n| n.node_id == id);
        for child in b.children.iter().rev() {
            stack.push((child, matrix, inside));
        }
    }
    found.then_some(Err(()))
}

fn border_box(b: &LayoutBox) -> Rect {
    let d = &b.dimensions;
    Rect {
        x: d.content.x - d.padding.left - d.border.left,
        y: d.content.y - d.padding.top - d.border.top,
        width: d.border.left + d.padding.left + d.content.width + d.padding.right + d.border.right,
        height: d.border.top
            + d.padding.top
            + d.content.height
            + d.padding.bottom
            + d.border.bottom,
    }
}

/// The axis-aligned bounding box of `rect` under `matrix`.
fn page_rect(rect: Rect, matrix: Affine) -> Rect {
    // The rule the engine's box transform table maps the caret, the IME
    // rect and `getBoundingClientRect` with (compat round 7 1d).
    mb_page::view::transformed_bounds(rect, matrix)
}

fn union(a: Rect, b: Rect) -> Rect {
    let left = a.x.min(b.x);
    let top = a.y.min(b.y);
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Whether Text node `id` directly follows another Text node of the same
/// parent, with only comments between (see `text::push_text_piece_after`).
pub(crate) fn continues_text(document: &Document, id: NodeId) -> bool {
    let Some(parent) = document.get(id).and_then(|n| n.parent) else {
        return false;
    };
    let Some(siblings) = document.get(parent).map(|p| &p.children) else {
        return false;
    };
    let Some(at) = siblings.iter().position(|&c| c == id) else {
        return false;
    };
    siblings[..at]
        .iter()
        .rev()
        .find(|&&c| !document.is_comment(c))
        .is_some_and(|&c| document.text(c).is_some())
}
