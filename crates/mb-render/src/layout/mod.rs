// Layout uses a single rectangular box model for both block and simple inline flow.
// Every node becomes a box with a content rect plus margin/padding/border around it.
//
// The algorithm split lives in sibling submodules (`block`, `inline`, `flex`,
// `grid`) and each owns its own paint-recursive entry. mod.rs keeps the box
// types, `layout_tree` (the public entry) and the cross-cutting helpers every
// algorithm needs (containing-block math, edge sizes, intrinsic sizes, …).

use std::{cell::OnceCell, collections::HashMap, sync::Arc};

use crate::{
    css::Value,
    dom::NodeType,
    style::{NodeStyle, StyledNode},
};

mod absolute;
mod block;
mod box_tree;
pub use box_tree::StyledRoot;
pub mod clip;
mod flex;
mod floats;
mod grid;
mod images;
pub use images::with_natural_image_sizes;
mod inline;
mod line_clamp;
mod line_flow;
mod min_content;
mod properties;
pub mod reuse;
mod table;
mod taffy_bridge;

use absolute::{ContainingBlock, reposition_absolutes};
use block::layout_node;
use flex::is_flex_container;
use grid::is_grid_container;
pub(super) use properties::{
    apply_relative_offset, aspect_ratio, attribute_length, clamp_height, clamp_width,
    containing_block_height, content_width_value, definite_height, edge_sizes, has_float,
    has_height_limits, has_percent, has_width_limits, in_intrinsic_probe, is_auto, is_display_none,
    is_float_left, is_float_right, is_layout_whitespace_text, is_out_of_flow, length_like,
    length_value, ratio_content_height, ratio_content_width, ratio_used_height,
    shift_layout_subtree, with_containing_block_height, with_intrinsic_probe, words_may_break,
};
use table::is_table_container;

pub use clip::{
    BoxKey, ClipTable, Frame, Inset, Link, Pin, PinKind, ScrollBox, ScrollMember, ScrollTable,
    StickyBox, compute_clips, compute_clips_and_scrolls,
};
pub use inline::inline_line_height_px as line_height_px;
pub(crate) use inline::is_splittable_inline;
pub(crate) use inline::{inline_line_height_px, text_line_count, text_never_wraps};
pub(crate) use min_content::has_all_its_px_width;

pub(crate) use properties::{font_families, relative_offset};

// Layout uses a single rectangular box model for both block and simple inline flow.
// Every node becomes a box with a content rect plus margin/padding/border around it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeSizes {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Dimensions {
    pub content: Rect,
    pub padding: EdgeSizes,
    pub border: EdgeSizes,
    pub margin: EdgeSizes,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBox {
    pub box_type: BoxType,
    pub dimensions: Dimensions,
    pub children: Vec<LayoutBox>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BoxType {
    BlockNode(Arc<NodeStyle>),
    // A flex container's outer box behaves like a block (its width/margin/padding
    // resolve the same way), but its children lay out along a main axis instead
    // of stacking vertically. The variant is distinct so render and hit-test
    // code can identify flex containers when needed; child placement happens in
    // `layout_flex_children`.
    FlexNode(Arc<NodeStyle>),
    // A grid container: outer box resolves like a block, but children get
    // placed into a 2D track grid resolved from `grid-template-columns` /
    // `grid-template-rows`. Auto-flow is row-major. Layout dispatch happens
    // in `layout_grid_children`.
    GridNode(Arc<NodeStyle>),
    // A table container (`display: table`): outer box behaves like a block
    // (the parent block flow stacks it normally), but its children are
    // placed by `layout_table_children` — rows get harvested from any
    // intermediate row groups (thead/tbody/tfoot), columns are sized from
    // cell intrinsic widths, and every cell in the same column shares an x
    // and width. Rows themselves are flattened into the children vector so
    // the renderer doesn't need a separate row box type.
    TableNode(Arc<NodeStyle>),
    AnonymousBlock,
}

/// The largest magnitude a layout coordinate or size can have (Blink's
/// `LayoutUnit` range, the same bound the cascade puts on lengths). See
/// [`saturate_layout`].
pub const MAX_LAYOUT_COORDINATE: f32 = mb_style::style::MAX_CSS_LENGTH;

/// `root` fixed up for layout ([`layout_tree_with_viewport`]'s first
/// step), kept: partial layout (compat round 8 4b) compares it with the
/// tree an earlier view was laid out from.
pub fn prepare_owned(root: StyledNode) -> StyledNode {
    *box_tree::prepare(root)
}

pub fn layout_tree(root: &StyledNode, viewport_width: f32) -> LayoutBox {
    layout_tree_with_viewport(root, viewport_width, None)
}

/// [`layout_tree`] with the viewport height as the initial containing
/// block's definite height, so the root's `height: N%` (and a chain of
/// them, `html, body {height: 100%}`) resolves as in Chrome (standards
/// mode; the quirks-mode body/html percentage quirk is not modelled).
/// `layout_tree` leaves it indefinite — the root's percentage is `auto`.
pub fn layout_tree_with_viewport(
    root: impl StyledRoot,
    viewport_width: f32,
    viewport_height: Option<f32>,
) -> LayoutBox {
    // Every layout path below sees the prepared box tree — `display:
    // contents` flattened (3a), inlines holding a block made blocks (3b):
    // one walk, one decision, no path can disagree. An owned tree is fixed
    // up in place (compat round 6 3a).
    let root = box_tree::prepare(root);
    layout_prepared_tree(&root, viewport_width, viewport_height)
}

/// [`layout_tree_with_viewport`] for a tree [`prepare_owned`] already
/// fixed up (or a subtree of one): preparing is not idempotent — a
/// `-webkit-box` made a block by the first pass would lose its line clamp
/// to a second (compat round 8 4b).
pub fn layout_prepared_tree(
    root: &StyledNode,
    viewport_width: f32,
    viewport_height: Option<f32>,
) -> LayoutBox {
    layout_prepared(root, viewport_width, viewport_height, false)
}

/// [`layout_prepared_tree`] through the legacy block paths only, as a
/// subtree is laid out under an ancestor taffy hands to them (a table
/// cell, a grid with template areas — compat round 8 4b): the same
/// algorithms as there, not taffy's.
pub fn layout_prepared_tree_legacy(root: &StyledNode, viewport_width: f32) -> LayoutBox {
    layout_prepared(root, viewport_width, None, true)
}

/// Whether `node` clamps its lines (`-webkit-line-clamp` on a vertical
/// `-webkit-box`): the clamp rewrites the text boxes of its block
/// descendants after they are laid out.
pub fn clamps_lines(node: &StyledNode) -> bool {
    line_clamp::line_clamp(node).is_some()
}

/// Whether taffy lays `node`'s box out itself (its descendants may be
/// leaves); otherwise the legacy paths lay out it and all below it.
pub fn lays_out_natively(node: &StyledNode) -> bool {
    taffy_bridge::is_native_block(node)
}

/// Runs `ask` with what [`lays_out_natively`] finds out about a subtree
/// kept for its ancestors — over one tree: the answers go by node.
pub fn asking_about_one_tree<R>(ask: impl FnOnce() -> R) -> R {
    floats::with_escape_memo(ask)
}

fn layout_prepared(
    root: &StyledNode,
    viewport_width: f32,
    viewport_height: Option<f32>,
    legacy: bool,
) -> LayoutBox {
    inline::with_inline_size_memo(|| {
        block::with_margin_memo(|| {
            flex::with_column_wrap_memo(|| {
                floats::with_escape_memo(|| {
                    with_containing_block_height(viewport_height, || {
                        layout_tree_pass(root, viewport_width, viewport_height, legacy)
                    })
                })
            })
        })
    })
}

fn layout_tree_pass(
    root: &StyledNode,
    viewport_width: f32,
    viewport_height: Option<f32>,
    legacy: bool,
) -> LayoutBox {
    // Element roots route through taffy (the bridge's measure-callback
    // boundary handles every shape taffy itself doesn't understand). Only
    // a non-element root (e.g. a stand-alone text node — never produced by
    // current callers) falls back to the legacy block path.
    let mut layout_box = mb_dom::profile::time_block("layout::via_taffy_or_legacy", || {
        let via_taffy = (!legacy)
            .then(|| taffy_bridge::layout_via_taffy(root, viewport_width, viewport_height))
            .flatten();
        match via_taffy {
            Some(layout) => layout,
            None => {
                let mut cursor_y = 0.0;
                layout_node(root, 0.0, &mut cursor_y, viewport_width)
            }
        }
    });
    // Pass 2: walk the tree and move every `position: absolute` subtree to
    // its final spot relative to its containing block. The initial
    // containing block is the viewport (CSS 2.1 §10.1) — its height when the
    // caller knows it (step 1p); otherwise the laid-out root's own outer
    // height stands in, as before.
    let initial_cb_height = viewport_height.unwrap_or_else(|| outer_rect(&layout_box).height);
    let initial_cb = ContainingBlock {
        x: 0.0,
        y: 0.0,
        width: viewport_width,
        height: initial_cb_height,
    };
    mb_dom::profile::time_block("layout::reposition_absolutes", || {
        reposition_absolutes(&mut layout_box, initial_cb, initial_cb, root);
    });
    saturate_layout(&mut layout_box);
    layout_box
}

/// Clamp every coordinate and size into ±[`MAX_LAYOUT_COORDINATE`], NaN → 0.
///
/// The cascade already bounds each length (`style::MAX_CSS_LENGTH`), but
/// legal CSS still compounds past f32 — `width: 1000%` nested 40 deep, taffy
/// adding saturated paddings — and `inf - inf` turns into NaN. Blink avoids
/// it by saturating every `LayoutUnit` operation; we saturate the result
/// once, so paint, hit testing, `document_height` (which sizes buffers) and
/// the agent's rects never see a non-finite number. Iterative: the tree can
/// be as deep as the parser lets it (docs/compat-round3.md D1).
fn saturate_layout(root: &mut LayoutBox) {
    fn clamp(v: &mut f32) {
        *v = if v.is_nan() {
            0.0
        } else {
            v.clamp(-MAX_LAYOUT_COORDINATE, MAX_LAYOUT_COORDINATE)
        };
    }
    let mut stack = vec![root];
    while let Some(layout_box) = stack.pop() {
        let d = &mut layout_box.dimensions;
        for v in [
            &mut d.content.x,
            &mut d.content.y,
            &mut d.content.width,
            &mut d.content.height,
        ] {
            clamp(v);
        }
        for edges in [&mut d.padding, &mut d.border, &mut d.margin] {
            for v in [
                &mut edges.left,
                &mut edges.right,
                &mut edges.top,
                &mut edges.bottom,
            ] {
                clamp(v);
            }
        }
        stack.extend(layout_box.children.iter_mut());
    }
}

/// Whether every coordinate and size of a subtree, moved by `dx`/`dy`,
/// stays well inside ±[`MAX_LAYOUT_COORDINATE`] — under half of it, so no
/// sum a whole layout makes on the way could have reached the clamp in
/// [`saturate_layout`]. A partial layout lays a boundary out from its own
/// origin and moves it into place; where this fails, the clamp could fall
/// elsewhere than a whole layout's and the view lays out whole instead.
pub(crate) fn far_from_the_coordinate_limit(root: &LayoutBox, dx: f32, dy: f32) -> bool {
    let fine = |v: f32| v.is_finite() && v.abs() < MAX_LAYOUT_COORDINATE / 2.0;
    let mut stack = vec![root];
    while let Some(layout_box) = stack.pop() {
        let d = &layout_box.dimensions;
        let edges = [&d.padding, &d.border, &d.margin];
        if ![
            d.content.x,
            d.content.y,
            d.content.x + dx,
            d.content.y + dy,
            d.content.width,
            d.content.height,
        ]
        .into_iter()
        .chain(
            edges
                .into_iter()
                .flat_map(|e| [e.left, e.right, e.top, e.bottom]),
        )
        .all(fine)
        {
            return false;
        }
        stack.extend(layout_box.children.iter());
    }
    true
}

/// The nodes of a styled tree by their boxes' keys. A box holds its node's own
/// style; who needs what is in the node too looks the node up here.
pub(crate) struct Nodes<'a> {
    root: &'a StyledNode,
    keeps: fn(&NodeStyle) -> bool,
    by_key: OnceCell<HashMap<BoxKey, &'a StyledNode>>,
}

impl<'a> Nodes<'a> {
    /// Of the nodes under `root` (the tree a layout was made of), those that
    /// `keeps` says yes to. The tree is walked when the first is asked for.
    pub(crate) fn of(root: &'a StyledNode, keeps: fn(&NodeStyle) -> bool) -> Self {
        Nodes {
            root,
            keeps,
            by_key: OnceCell::new(),
        }
    }

    pub(crate) fn root(&self) -> &'a StyledNode {
        self.root
    }

    /// The node that the box holding `own` is of.
    pub(crate) fn get(&self, own: &NodeStyle) -> Option<&'a StyledNode> {
        let by_key = self.by_key.get_or_init(|| {
            let mut by_key = HashMap::new();
            let mut stack = vec![self.root];
            while let Some(node) = stack.pop() {
                if (self.keeps)(node) {
                    by_key.insert(BoxKey::of(node), node);
                }
                stack.extend(&node.children);
            }
            by_key
        });
        let node = by_key.get(&BoxKey::of(own)).copied();
        debug_assert!(
            node.is_some_and(|node| node.specified_values == own.specified_values),
            "a box of another tree"
        );
        node
    }
}

pub(crate) fn box_styled_node(layout_box: &LayoutBox) -> Option<&NodeStyle> {
    match &layout_box.box_type {
        BoxType::BlockNode(node)
        | BoxType::FlexNode(node)
        | BoxType::GridNode(node)
        | BoxType::TableNode(node) => Some(node),
        BoxType::AnonymousBlock => None,
    }
}

pub(super) fn box_position_keyword(layout_box: &LayoutBox) -> Option<&str> {
    match box_styled_node(layout_box).and_then(|node| node.value("position"))? {
        Value::Keyword(keyword) => Some(keyword.as_str()),
        _ => None,
    }
}

/// Positioned boxes (compat round 5 4b adds `sticky`): containing blocks
/// for absolute descendants — the same set as the clip walk's and the
/// painter's z-layers.
pub(super) fn box_is_positioned(layout_box: &LayoutBox) -> bool {
    matches!(
        box_position_keyword(layout_box),
        Some("relative" | "absolute" | "fixed" | "sticky")
    )
}

/// Whether `node` is the containing block of its `position: fixed`
/// descendants instead of the viewport (CSS Transforms 1 §2·Filter Effects
/// 1 §6·Containment 2 §3 — compat round 5 4b, D6): a non-empty
/// `transform`, a `filter` other than `none`, or `contain` with `layout` /
/// `paint` (`strict` / `content` included). The clip walk uses the same
/// test (`clip.rs`) so a fixed box is clipped where it is placed.
pub(crate) fn establishes_fixed_containing_block(node: &NodeStyle) -> bool {
    let keyword = |name: &str| match node.value(name) {
        Some(Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    };
    if matches!(node.value("transform"), Some(Value::TransformList(ops)) if !ops.is_empty()) {
        return true;
    }
    if keyword("filter").is_some_and(|f| !f.trim().is_empty() && f.trim() != "none") {
        return true;
    }
    keyword("contain").is_some_and(|c| {
        c.split_whitespace()
            .any(|w| matches!(w, "layout" | "paint" | "strict" | "content"))
    })
}

pub(super) fn box_is_absolute(layout_box: &LayoutBox) -> bool {
    matches!(box_position_keyword(layout_box), Some("absolute"))
}

pub(super) fn box_is_fixed(layout_box: &LayoutBox) -> bool {
    matches!(box_position_keyword(layout_box), Some("fixed"))
}

pub(super) fn outer_rect(layout_box: &LayoutBox) -> Rect {
    let d = &layout_box.dimensions;
    Rect {
        x: d.content.x - d.padding.left - d.border.left - d.margin.left,
        y: d.content.y - d.padding.top - d.border.top - d.margin.top,
        width: d.margin.left
            + d.border.left
            + d.padding.left
            + d.content.width
            + d.padding.right
            + d.border.right
            + d.margin.right,
        height: d.margin.top
            + d.border.top
            + d.padding.top
            + d.content.height
            + d.padding.bottom
            + d.border.bottom
            + d.margin.bottom,
    }
}

pub(super) fn container_box_type(node: &StyledNode) -> BoxType {
    if is_flex_container(node) {
        BoxType::FlexNode(Arc::clone(&node.own))
    } else if is_grid_container(node) {
        BoxType::GridNode(Arc::clone(&node.own))
    } else if is_table_container(node) {
        BoxType::TableNode(Arc::clone(&node.own))
    } else {
        BoxType::BlockNode(Arc::clone(&node.own))
    }
}

pub(super) fn child_height(node: &StyledNode, content_y: f32, child_cursor_y: f32) -> f32 {
    if matches!(node.node_type, NodeType::Text(_)) {
        0.0
    } else {
        child_cursor_y - content_y
    }
}

/// Apply CSS whitespace processing to a raw text-node string. With the
/// default `white-space: normal` (or `nowrap`), runs of any whitespace
/// (space, tab, newline, CR) collapse to a single ASCII space — which
/// is what turns source markup like `<p>Hello\n  world</p>` into the
/// expected single-spaced output. `pre`, `pre-wrap`, and `pre-line`
/// keep the input verbatim (the spec says `pre-line` collapses non-
/// newline whitespace, but our renderer doesn't honor newlines yet, so
/// the looser fallback gives the same visible result).
///
/// Layout and render both call this on their text reads so widths and
/// painted glyphs stay aligned. The original buffer in the DOM stays
/// untouched, so JS observers (textContent, innerHTML) keep seeing the
/// authored source.
/// White space that CSS collapses (CSS Text 3 §4.1): space, tab and the
/// line breaks — not every Unicode space. A no-break space (`&nbsp;`) is a
/// letter as far as collapsing goes: it keeps its width, never merges with
/// its neighbours and never goes away at a line's start or end.
pub(crate) fn is_document_white_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

pub fn collapsed_text(node: &NodeStyle, raw: &str) -> String {
    let preserve = matches!(
        node.value("white-space"),
        Some(crate::css::Value::Keyword(kw)) if kw == "pre" || kw == "pre-wrap" || kw == "pre-line"
    );
    if preserve {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut prev_was_space = false;
    for ch in raw.chars() {
        if is_document_white_space(ch) {
            if !prev_was_space {
                out.push(' ');
                prev_was_space = true;
            }
        } else {
            out.push(ch);
            prev_was_space = false;
        }
    }
    out
}

/// The available width a max-content measure runs against: big but
/// finite (the taffy bridge's max-content proxy is the same).
pub(super) const MAX_CONTENT_WIDTH: f32 = 1.0e6;

/// What the bridge rounds the widths up to that taffy makes a grid's columns
/// of: a column may be this much wider than what it holds.
const GRID_STEP: f32 = 1.0 / 64.0;

/// `width` is `max-content` or `fit-content` on a box the legacy path
/// sizes by them (`block::content_keyword_width`): not a replaced element,
/// a grid or a table, whose intrinsic widths the generic measure doesn't
/// always give (an `<a>` that is a grid is as wide as on a line).
/// `min-content` isn't modelled.
pub(super) fn has_content_keyword_width(node: &StyledNode) -> bool {
    matches!(
        node.value("width"),
        Some(Value::Keyword(k)) if matches!(k.as_str(), "max-content" | "fit-content" | "-moz-fit-content")
    ) && !inline::is_replaced(node)
        && (!is_grid_container(node) || inline::is_link_like_flex_box(node))
        && !is_table_container(node)
}

/// Whether the property `name` of `node` is all of the room there is.
fn is_stretch(node: &StyledNode, name: &str) -> bool {
    matches!(node.value(name), Some(Value::Keyword(k)) if matches!(
        k.as_str(),
        "stretch" | "-webkit-fill-available" | "-moz-available" | "fill-available"
    ))
}

/// `width: stretch`: as wide as the room there is, wherever that aligns it.
/// (In a block `auto` is that already. The last two are what a page writes for
/// other browsers, after the one it means.)
pub(super) fn fills_its_room(node: &StyledNode) -> bool {
    let fills = |name| is_stretch(node, name);
    fills("width")
        || fills("min-width")
            && matches!(node.value("width"), None | Some(Value::Keyword(_)))
            && !has_content_keyword_width(node)
}

/// Whether `node` [fills](fills_its_room) a room `width` wide and is no wider
/// than that: a `min-width: stretch` is no limit to what doesn't fit.
fn fills_its_room_in(node: &StyledNode, width: f32) -> bool {
    fills_its_room(node) && (!fills_at_least(node) || min_content::outer_min(node) <= width + 0.01)
}

/// Whether it is only its `min-width` that [fills](fills_its_room) the room.
fn fills_at_least(node: &StyledNode) -> bool {
    matches!(node.value("width"), None | Some(Value::Keyword(_)))
        && !matches!(node.value("width"), Some(Value::Keyword(k)) if k != "auto")
}

/// A flex or grid container: its in-flow children are items.
pub(crate) fn is_flex_or_grid_container(node: &NodeStyle) -> bool {
    is_flex_container(node) || is_grid_container(node)
}

/// An `<iframe>` with no size: 300×150 and no ratio (CSS 2.1 §10.3.2 /
/// §10.6.2). Its document has no say in it.
const FRAME_SIZE: (f32, f32) = (300.0, 150.0);

/// A float (an absolute box's `float` computes to `none`).
pub fn is_floated(node: &NodeStyle) -> bool {
    has_float(node) && !is_out_of_flow(node)
}

pub(crate) fn is_inline_level(node: &NodeStyle) -> bool {
    inline::is_inline_node(node)
}

pub(crate) fn is_atomic_inline(node: &NodeStyle) -> bool {
    inline::is_inline_block(node)
}

pub(super) fn intrinsic_width(node: &StyledNode) -> Option<f32> {
    match &node.node_type {
        // Images need a visible box even when no author CSS width is provided.
        // An image's natural width (its loaded picture) when it has no
        // `width` attribute; 200 while there is neither.
        NodeType::Element(element) if element.tag_name == "img" => {
            // With a definite height the width follows the ratio — taffy
            // reads this as the leaf's width (`boundary_taffy_style`).
            // Only a px height here: this is also read while the taffy
            // tree is built, before the parent's height is the containing
            // block's — a percentage then resolves against the wrong one.
            // A width in CSS, here a percentage most of the time, overrides
            // the attribute.
            let says_width = !matches!(node.value("width"), None | Some(Value::Keyword(_)));
            let attribute = attribute_length(element, "width");
            let own = attribute.filter(|_| !says_width);
            if own.is_none()
                && length_like(node, "height").is_some_and(|height| !height.has_percent())
                && let Some(width) = ratio_content_width(node, 0.0)
            {
                return Some(width);
            }
            let from_height = || {
                let height = attribute_length(element, "height")?;
                node.value("height").is_none().then_some(())?;
                Some(height * aspect_ratio(node)?)
            };
            let width = own
                .or_else(from_height)
                .or_else(|| images::natural_size(node).map(|(width, _)| width))
                .or(attribute.filter(|width| *width > 0.0))
                .unwrap_or(200.0);
            Some(transfer_height_limits(node, width))
        }
        // A `<canvas>` is its bitmap's size (its attributes, else 300×150),
        // moved by its height and height limits through the ratio as a
        // picture is.
        NodeType::Element(element) if element.tag_name == "canvas" => {
            if length_like(node, "height").is_some_and(|height| !height.has_percent())
                && let Some(width) = ratio_content_width(node, 0.0)
            {
                return Some(width);
            }
            let (width, _) = crate::canvas2d::canvas_size(element);
            Some(transfer_height_limits(node, width as f32))
        }
        NodeType::Element(element) if element.tag_name == "svg" => {
            Some(properties::svg_intrinsic_size(node, element).0)
        }
        NodeType::Element(element) if element.tag_name == "iframe" => Some(FRAME_SIZE.0),
        // A button-type `<input>` is as wide as its label (compat round 7
        // 1b — it had the 200px text-field width and painted no label).
        NodeType::Element(element) if element.tag_name == "input" => {
            crate::render::button_input_label(element).map(|label| {
                let size = length_value(node, "font-size", 0.0).unwrap_or(16.0);
                let family = font_families(node);
                let weight = inline::inline_font_weight(node);
                let family = family.as_deref();
                crate::render::measure_text_wrap_with_family(&label, size, None, family, weight).0
            })
        }
        _ => None,
    }
}

/// A replaced box's width at its natural size, moved by its height limits
/// through its ratio (CSS 2.1 §10.4's table, the height rows): with no
/// `height`, a `max-height: 100px` on a 200×200 picture makes it 100 wide,
/// not 200 wide and 100 tall. The width limits are the caller's
/// (`clamp_width`, which knows the containing block); the height then
/// follows the ratio.
fn transfer_height_limits(node: &StyledNode, width: f32) -> f32 {
    let Some(ratio) = aspect_ratio(node) else {
        return width;
    };
    if properties::height_value(node, "height").is_some() {
        return width;
    }
    let height = width / ratio;
    let limited = clamp_height(node, height);
    if (limited - height).abs() < 0.01 {
        width
    } else {
        limited * ratio
    }
}

pub(super) fn intrinsic_height(node: &StyledNode) -> f32 {
    match &node.node_type {
        // Comments never reach the styled tree (style_tree_inner skips them).
        NodeType::Comment(_) | NodeType::DocumentFragment => 0.0,
        // Bare text in a flex or grid container: its glyph row, or its line
        // when that is lower. Not the whole line: what stands in the way is in
        // docs/gotchas/layout.md. (Several rows: `intrinsic_height_at`.)
        NodeType::Text(_) => crate::render::raster::glyph_row(inline::inline_font_size(node))
            .min(inline_line_height_px(node)),
        // Images also get a default height so the renderer has an area to paint into.
        NodeType::Element(element) if element.tag_name == "img" => {
            attribute_length(element, "height")
                .or_else(|| images::natural_size(node).map(|(_, height)| height))
                .unwrap_or(150.0)
        }
        NodeType::Element(element) if element.tag_name == "canvas" => {
            crate::canvas2d::canvas_size(element).1 as f32
        }
        NodeType::Element(element) if element.tag_name == "svg" => {
            properties::svg_intrinsic_size(node, element).1
        }
        NodeType::Element(element) if element.tag_name == "iframe" => FRAME_SIZE.1,
        // <input> is an atomic widget with no children, so its content height
        // has to come from somewhere — use the font-size so a single-line
        // text field is exactly tall enough for one glyph row. Authoring
        // `height: …` still overrides because explicit height takes
        // precedence over intrinsic in `layout_inline_block_node`.
        NodeType::Element(element) if element.tag_name == "input" => {
            length_value(node, "font-size", 0.0).unwrap_or(16.0)
        }
        // <textarea> is the same atomic widget as <input> but tall:
        // one font-size row per `rows` attribute (default 2, matching
        // the HTML spec's textarea reflection default). The value text
        // wraps purely on `\n` characters — author content with long
        // unwrapped lines still over-runs the right edge for now,
        // which is the same trade-off the rest of the toy makes for
        // single-line `<input>`.
        NodeType::Element(element) if element.tag_name == "textarea" => {
            let font_size = length_value(node, "font-size", 0.0).unwrap_or(16.0);
            let rows = element
                .attributes
                .get("rows")
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|n| *n > 0)
                .unwrap_or(2);
            font_size * rows as f32
        }
        NodeType::Element(_) => 0.0,
    }
}

#[cfg(test)]
mod tests;
