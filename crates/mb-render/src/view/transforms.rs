use super::*;

/// Each box's paint transform, accumulated from the root (compat round 7
/// 1d): the matrix paint applies to the box's own commands — its
/// ancestors' `transform`s and its own, composed the way the display list
/// nests them (`render::transform_for`). Only boxes whose matrix isn't the
/// identity are kept; an element's first box (document order) stands for
/// it. Page coordinates, before any scroll.
///
/// The one table everything that places something on a box after paint
/// reads: the caret, the composition underline, the input method's
/// candidate rect, and `getBoundingClientRect` (the layout-rect map the
/// host pushes to scripts). Before it they used the layout box, so a field
/// inside naver's `translate(-50%)` search area got its caret 353px right
/// of the painted text. The agent's click target walks the same rule
/// (`mb-agent` `index.rs` `find_visible_rect`, which needs every box of an
/// element, so it keeps its own walk) and maps rects with
/// [`transformed_bounds`].
#[derive(Debug, Clone, Default)]
pub struct TransformTable {
    boxes: HashMap<NodeId, render::Affine>,
}

impl TransformTable {
    pub fn build(layout_root: &layout::LayoutBox) -> Self {
        let mut boxes = HashMap::new();
        let mut stack = vec![(layout_root, render::Affine::IDENTITY)];
        while let Some((b, inherited)) = stack.pop() {
            let node = match &b.box_type {
                layout::BoxType::BlockNode(node)
                | layout::BoxType::FlexNode(node)
                | layout::BoxType::GridNode(node)
                | layout::BoxType::TableNode(node) => Some(node),
                layout::BoxType::AnonymousBlock => None,
            };
            // A `::before` / `::after` box carries its host's id but isn't
            // the host's box (as `getBoundingClientRect` leaves it out).
            if node.is_some_and(|n| n.is_generated()) {
                continue;
            }
            let matrix = inherited.compose(render::transform_for(b));
            if let Some(node) = node
                && !matrix.is_identity()
            {
                boxes.entry(node.node_id).or_insert(matrix);
            }
            for child in b.children.iter().rev() {
                stack.push((child, matrix));
            }
        }
        Self { boxes }
    }

    /// `id`'s matrix (the identity when it has none).
    pub fn matrix(&self, id: NodeId) -> render::Affine {
        self.boxes
            .get(&id)
            .copied()
            .unwrap_or(render::Affine::IDENTITY)
    }

    /// `rect` (on `id`'s box, untransformed page coordinates) where it
    /// paints — its bounding box under a rotation.
    pub fn map_rect(&self, id: NodeId, rect: layout::Rect) -> layout::Rect {
        transformed_bounds(rect, self.matrix(id))
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }
}

/// The bounding box of `rect` under `matrix` (`rect` itself for the
/// identity).
pub fn transformed_bounds(rect: layout::Rect, matrix: render::Affine) -> layout::Rect {
    if matrix.is_identity() {
        return rect;
    }
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.width, rect.y),
        (rect.x, rect.y + rect.height),
        (rect.x + rect.width, rect.y + rect.height),
    ]
    .map(|(x, y)| matrix.apply_point(x, y));
    let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
    let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max_x = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let max_y = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::NEG_INFINITY, f32::max);
    layout::Rect {
        x: min_x,
        y: min_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}
