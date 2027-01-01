use super::*;

pub fn point_in_rect(x: f32, y: f32, rect: layout::Rect) -> bool {
    x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
}

// Thin convenience wrapper that drops the NodeId. Used by hover tests
// that compare against the path slice; the production caller
// (`BrowserState::display_list`) reaches for `compute_hovered_hit`
// directly so it can also feed the deepest hit's NodeId into click
// dispatch.
pub fn compute_hovered_dom_path(
    input: &input::WindowInput,
    layout_root: &layout::LayoutBox,
    scroll_offset: f32,
) -> Option<Vec<usize>> {
    compute_hovered_hit(
        input,
        layout_root,
        &layout::ClipTable::default(),
        scroll_offset,
    )
    .map(|hit| hit.path)
}

/// The topmost box under the pointer, the way paint stacks boxes (compat
/// round 4 step 1b-z): the painter's own order (`render::paint_order` —
/// z-index and positioned layers), last match wins. A box whose overflow
/// clip (`clips`, the frame's `DocumentView::clips`) excludes the point is
/// not a hit — but its descendants are still tested (an absolute child can
/// sit under a different clip). Boxes the hit test passes through:
/// `visibility: hidden`, `pointer-events: none` (own record only — a
/// `visible`/`auto` child still takes clicks) and inert subtrees. Human
/// clicks, link navigation (1b-link) and the agent's synthetic clicks all
/// come through here.
pub fn compute_hovered_hit(
    input: &input::WindowInput,
    layout_root: &layout::LayoutBox,
    clips: &layout::ClipTable,
    scroll_offset: f32,
) -> Option<HoverHit> {
    compute_hovered_hit_scrolled(
        input,
        layout_root,
        clips,
        &layout::ScrollTable::default(),
        &ScrollState::default(),
        scroll_offset,
    )
}

/// [`compute_hovered_hit`] with element scrolling (compat round 5 1c):
/// each box is tested where the frame paints it — moved by its scroll
/// containers' offsets (one more link of its transform chain), under the
/// clip [`ScrollState::clip_of`] gives it. The frame, the agent's
/// interception check and the probe's `②s` all come through here.
pub fn compute_hovered_hit_scrolled(
    input: &input::WindowInput,
    layout_root: &layout::LayoutBox,
    clips: &layout::ClipTable,
    scrolls: &layout::ScrollTable,
    state: &ScrollState,
    scroll_offset: f32,
) -> Option<HoverHit> {
    // Hover is only meaningful when the pointer is over the page area (i.e. below the
    // chrome). Anywhere else — chrome, off-window — leaves the styled tree in its
    // "nothing hovered" state.
    let (mouse_x, mouse_y) = input.mouse_position?;
    if mouse_y < CHROME_HEIGHT {
        return None;
    }
    let doc_y = mouse_y - CHROME_HEIGHT + scroll_offset;
    // Pins move against the page scroll this hit test is for.
    let paged;
    let state = if scrolls.has_pins() && state.page() != scroll_offset {
        paged = state.with_page(scroll_offset, state.viewport);
        &paged
    } else {
        state
    };
    let hit = topmost_box_at(layout_root, mouse_x, doc_y, clips, scrolls, state)?;
    // The layout child-index path to the box (the fallback path for a hit
    // without a NodeId — callers rebuild DOM paths from the NodeId).
    let mut path = Vec::new();
    layout_path_to(layout_root, hit, &mut path);
    Some(HoverHit {
        path,
        node_id: node_id_for_layout_box(hit),
    })
}

/// The node [`compute_hovered_hit`] picks. Kept as its own entry for the
/// reach check (compat round 4 P2), which before step 1b-z compared it with
/// the old document-order hit to tell a z-order miss apart; the two are the
/// same function now.
pub fn hit_node_in_paint_order(
    input: &input::WindowInput,
    layout_root: &layout::LayoutBox,
    clips: &layout::ClipTable,
    scroll_offset: f32,
) -> Option<NodeId> {
    compute_hovered_hit(input, layout_root, clips, scroll_offset)?.node_id
}

/// The last box in paint order whose padding box (under its transform)
/// holds page point (`x`, `doc_y`) inside its clip — the one on top.
fn topmost_box_at<'a>(
    layout_root: &'a layout::LayoutBox,
    x: f32,
    doc_y: f32,
    clips: &layout::ClipTable,
    scrolls: &layout::ScrollTable,
    state: &ScrollState,
) -> Option<&'a layout::LayoutBox> {
    let mut best = None;
    for (layout_box, transform) in render::paint_order(layout_root) {
        if !hit_testable(layout_box) {
            continue;
        }
        let node = box_key(layout_box);
        // The scroll move is the outermost link of the box's chain: the
        // page point goes back through it before the box's own transform.
        let (dx, dy) = node.map_or((0.0, 0.0), |id| state.box_shift(scrolls, id));
        let Some(inverse) = transform.inverse() else {
            continue;
        };
        let (logical_x, logical_y) = inverse.apply_point(x + dx, doc_y + dy);
        let clip = node.and_then(|id| state.clip_of(scrolls, clips, id));
        if point_in_rect(logical_x, logical_y, padding_box(layout_box))
            && point_in_clip(x, doc_y, clip)
        {
            best = Some(layout_box);
        }
    }
    best
}

/// Child indices from `layout_box` down to `target` (by identity).
fn layout_path_to(
    layout_box: &layout::LayoutBox,
    target: &layout::LayoutBox,
    path: &mut Vec<usize>,
) -> bool {
    if std::ptr::eq(layout_box, target) {
        return true;
    }
    for (index, child) in layout_box.children.iter().enumerate() {
        path.push(index);
        if layout_path_to(child, target, path) {
            return true;
        }
        path.pop();
    }
    false
}

/// Whether page point (`x`, `y`) is inside `clip` (`None` = unclipped; a
/// zero-area clip contains nothing).
pub fn point_in_clip(x: f32, y: f32, clip: Option<layout::Rect>) -> bool {
    clip.is_none_or(|c| c.width > 0.0 && c.height > 0.0 && point_in_rect(x, y, c))
}

/// Whether the hit test may stop at this box (steps 1a/1b): not
/// `visibility: hidden` and not `pointer-events: none` (its descendants are
/// still tested — a `visible`/`auto` child takes clicks) and not inert (the
/// whole subtree is, by inheritance).
pub(super) fn hit_testable(layout_box: &layout::LayoutBox) -> bool {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => {
            !node.visibility_hidden() && !node.pointer_events_none() && !node.inert()
        }
        layout::BoxType::AnonymousBlock => true,
    }
}

/// The clip / scroll table key of a box (its node and generated part).
pub(super) fn box_key(layout_box: &layout::LayoutBox) -> Option<layout::BoxKey> {
    layout_box.styled_node().map(layout::BoxKey::of)
}

pub(super) fn node_id_for_layout_box(layout_box: &layout::LayoutBox) -> Option<NodeId> {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => Some(node.node_id),
        layout::BoxType::AnonymousBlock => None,
    }
}

fn padding_box(layout_box: &layout::LayoutBox) -> layout::Rect {
    let dims = &layout_box.dimensions;
    let content = dims.content;
    let pad = dims.padding;
    layout::Rect {
        x: content.x - pad.left,
        y: content.y - pad.top,
        width: content.width + pad.left + pad.right,
        height: content.height + pad.top + pad.bottom,
    }
}
