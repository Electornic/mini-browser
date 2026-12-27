// CSS → taffy::Style converter and the `layout_via_taffy` dispatch entry.
// Em/rem are already resolved to px at style time (see `style.rs`), so we
// only see Px and Percent here. Calc()/min()/max() are not in the AST yet
// and fall through to defaults. Anything we don't understand keeps taffy's
// `Style::DEFAULT` value, which matches CSS initial values for the
// relevant property.
//
// Phase 4.3 final state (post 4.3.1–4.3.5): every element root routes
// through taffy. The dispatch is two-tier:
//   • NATIVE — block, flex (`Display::Flex`), and grid (`Display::Grid`)
//     containers are mapped to taffy nodes via `to_taffy_style` and
//     positioned by taffy directly. The walk-back reads `taffy::Layout`
//     fields back into our `LayoutBox`.
//   • BOUNDARY — inline-flow blocks, tables, floats / clear, out-of-flow
//     subtrees, percent vertical inset/padding, and grid-template-areas
//     containers become opaque taffy leaves (`new_leaf_with_context`
//     carrying a `NodeBoundary`). The measure callback runs the legacy
//     `block::layout_node` once per leaf at the width taffy provides;
//     walk-back splices the cached LayoutBox in after shifting it from
//     origin (0, 0) to the absolute position taffy assigned. The boundary
//     leaf's taffy style retains the node's margin so block-flow margin
//     collapse with native siblings still works.
//
// Legacy block / inline / flex / grid / table layout code remains live
// because the boundary measure callback still drives it for the shapes
// listed above — the legacy algorithms own the semantics taffy doesn't
// support natively.

use taffy::NodeId;
use taffy::geometry::{Line, MinMax, Rect as TaffyRect, Size};
use taffy::prelude::{
    Dimension, LengthPercentage, LengthPercentageAuto, TaffyGridLine, TaffyGridSpan, TaffyTree,
};
use taffy::style::{
    AlignContent, AlignItems, AlignSelf, AvailableSpace, BoxSizing, Display, FlexDirection,
    FlexWrap, GridAutoFlow, GridPlacement as TaffyGridPlacement, GridTemplateComponent,
    GridTemplateRepetition, JustifyContent, MaxTrackSizingFunction, MinTrackSizingFunction,
    Overflow, Position, RepetitionCount, Style, TrackSizingFunction,
};

use crate::css::{GridLine, TrackBreadth, TrackSize, Unit, Value};
use crate::dom::NodeType;
use crate::style::StyledNode;

use super::block::{
    MarginSet, first_child_top_margin, last_child_bottom_margin, layout_block_box, text_indent,
};
use super::inline::Tall;
use super::inline::{
    BlockChild, LineStyle, group_block_children, inline_block_shrink_to_fit_width,
    layout_inline_run, line_style_for, max_content_width_of_lines, uses_inline_flow,
};
use super::table::is_table_container;
use super::{
    BoxType, Dimensions, EdgeSizes, LayoutBox, Rect, aspect_ratio, container_box_type, edge_sizes,
    has_float, has_percent, intrinsic_height, intrinsic_width, is_display_none,
    is_layout_whitespace_text, is_out_of_flow, length_like, length_value, outer_rect,
    shift_layout_subtree, with_containing_block_height, with_intrinsic_probe,
};

use std::cell::RefCell;

pub fn to_taffy_style(node: &StyledNode) -> Style {
    let mut style = Style::DEFAULT;

    style.display = display_value(node);
    style.box_sizing = box_sizing_value(node);
    style.position = position_value(node);
    style.overflow = overflow_value(node);

    // CSS width/height take precedence over intrinsic size; fall back to the
    // intrinsic helpers (used by the legacy path) when no explicit CSS value is
    // present so img/input/textarea still get their attribute-driven defaults.
    // (Those are of what is in the box, whatever its `box-sizing`.)
    let around = match style.box_sizing {
        BoxSizing::BorderBox => edges_size(node),
        BoxSizing::ContentBox => Size::ZERO,
    };
    let width = intrinsic_width(node).map(|width| width + around.width);
    let height = intrinsic_height_opt(node).map(|height| height + around.height);
    style.size = Size {
        width: dimension_with_intrinsic(node.value("width"), width),
        height: dimension_with_intrinsic(node.value("height"), height),
    };
    style.min_size = Size {
        width: lpa_or_auto(node.value("min-width")),
        height: lpa_or_auto(node.value("min-height")),
    };
    style.max_size = Size {
        width: lpa_or_auto(node.value("max-width")),
        height: lpa_or_auto(node.value("max-height")),
    };
    apply_content_keyword_width(node, &mut style);

    style.margin = edge_lpa(node, "margin");
    style.padding = edge_lp(node, "padding");
    style.border = border_widths(node);
    style.inset = TaffyRect {
        left: lpa_or_auto(node.value("left")),
        right: lpa_or_auto(node.value("right")),
        top: lpa_or_auto(node.value("top")),
        bottom: lpa_or_auto(node.value("bottom")),
    };

    style.flex_direction = flex_direction_value(node);
    style.flex_wrap = flex_wrap_value(node);
    style.flex_grow = number_value(node.value("flex-grow")).unwrap_or(0.0);
    style.flex_shrink = number_value(node.value("flex-shrink")).unwrap_or(1.0);
    style.flex_basis = dimension(node.value("flex-basis"));

    style.align_items = align_items_value(node).unwrap_or(AlignItems::NORMAL);
    style.align_self = align_self_value(node);
    style.align_content = align_content_value(node).unwrap_or(AlignContent::NORMAL);
    style.justify_content = justify_content_value(node).unwrap_or(JustifyContent::NORMAL);

    style.gap = Size {
        width: lp(node.value("column-gap").or_else(|| node.value("gap"))),
        height: lp(node.value("row-gap").or_else(|| node.value("gap"))),
    };

    style.grid_auto_flow = grid_auto_flow_value(node);
    style.grid_template_columns = grid_template(node.value("grid-template-columns"));
    style.grid_template_rows = grid_template(node.value("grid-template-rows"));
    if let Some(Value::TrackList(list)) = node.value("grid-auto-columns")
        && list.calcs.is_empty()
    {
        style.grid_auto_columns = list.tracks.iter().map(track_to_taffy).collect();
    }
    style.grid_column = grid_line_pair(node.value("grid-column"));
    style.grid_row = grid_line_pair(node.value("grid-row"));

    style
}

fn display_value(node: &StyledNode) -> Display {
    match keyword(node.value("display")) {
        Some("flex") | Some("inline-flex") => Display::Flex,
        Some("grid") | Some("inline-grid") => Display::Grid,
        Some("none") => Display::None,
        Some("block") | Some("inline-block") | Some("list-item") | None => Display::Block,
        // table/table-* fall back to Block; Phase 4.3e wires real table layout.
        _ => Display::Block,
    }
}

fn box_sizing_value(node: &StyledNode) -> BoxSizing {
    match keyword(node.value("box-sizing")) {
        Some("border-box") => BoxSizing::BorderBox,
        _ => BoxSizing::ContentBox,
    }
}

fn position_value(node: &StyledNode) -> Position {
    match keyword(node.value("position")) {
        // Taffy has no `Fixed`; we keep doing the viewport-anchored
        // pass ourselves (`reposition_absolutes`).
        Some("absolute") | Some("fixed") => Position::Absolute,
        _ => Position::Relative,
    }
}

fn overflow_value(node: &StyledNode) -> Point<Overflow> {
    let x = overflow_axis(node.value("overflow-x").or_else(|| node.value("overflow")));
    let y = overflow_axis(node.value("overflow-y").or_else(|| node.value("overflow")));
    Point { x, y }
}

fn overflow_axis(value: Option<&Value>) -> Overflow {
    match keyword(value) {
        Some("hidden") => Overflow::Hidden,
        Some("scroll") | Some("auto") => Overflow::Scroll,
        _ => Overflow::Visible,
    }
}

// taffy 0.10 spells the overflow holder `Point` (x/y), reused here.
type Point<T> = taffy::geometry::Point<T>;

fn flex_direction_value(node: &StyledNode) -> FlexDirection {
    match keyword(node.value("flex-direction")) {
        Some("row-reverse") => FlexDirection::RowReverse,
        Some("column") => FlexDirection::Column,
        Some("column-reverse") => FlexDirection::ColumnReverse,
        _ => FlexDirection::Row,
    }
}

fn flex_wrap_value(node: &StyledNode) -> FlexWrap {
    match keyword(node.value("flex-wrap")) {
        Some("wrap") => FlexWrap::Wrap,
        Some("wrap-reverse") => FlexWrap::WrapReverse,
        _ => FlexWrap::NoWrap,
    }
}

/// Where in its columns `child` of the grid `node` goes, if it isn't stretched
/// over them. (Only said of an `<a>` that is a grid so far. On a `<div>` it has
/// to hold for each kind of item, and taffy reads it on a block, too.)
fn justify_self_value(node: &StyledNode, child: &StyledNode) -> Option<AlignItems> {
    if !super::grid::is_grid_container(node) || !super::inline::is_link_like_flex_box(node) {
        return None;
    }
    let says = |node: &StyledNode, name: &str| match keyword(node.value(name))? {
        "left" => Some(AlignItems::START),
        "right" => Some(AlignItems::END),
        place => parse_align_items(place),
    };
    says(child, "justify-self")
        .or_else(|| says(node, "justify-items"))
        .filter(|place| !place.is_stretch_or_normal())
}

fn align_items_value(node: &StyledNode) -> Option<AlignItems> {
    parse_align_items(keyword(node.value("align-items"))?)
}

fn align_self_value(node: &StyledNode) -> Option<AlignSelf> {
    parse_align_items(keyword(node.value("align-self"))?)
}

fn parse_align_items(kw: &str) -> Option<AlignItems> {
    match kw {
        "flex-start" => Some(AlignItems::FLEX_START),
        "flex-end" => Some(AlignItems::FLEX_END),
        "start" | "self-start" => Some(AlignItems::START),
        "end" | "self-end" => Some(AlignItems::END),
        "center" => Some(AlignItems::CENTER),
        "baseline" => Some(AlignItems::BASELINE),
        "stretch" => Some(AlignItems::STRETCH),
        // (On an item it isn't what its container says: that is `auto`.)
        "normal" => Some(AlignItems::NORMAL),
        _ => None,
    }
}

fn align_content_value(node: &StyledNode) -> Option<AlignContent> {
    match keyword(node.value("align-content"))? {
        "flex-start" => Some(AlignContent::FLEX_START),
        "flex-end" => Some(AlignContent::FLEX_END),
        "start" => Some(AlignContent::START),
        "end" => Some(AlignContent::END),
        "center" => Some(AlignContent::CENTER),
        "stretch" => Some(AlignContent::STRETCH),
        "space-between" => Some(AlignContent::SPACE_BETWEEN),
        "space-around" => Some(AlignContent::SPACE_AROUND),
        "space-evenly" => Some(AlignContent::SPACE_EVENLY),
        _ => None,
    }
}

fn justify_content_value(node: &StyledNode) -> Option<JustifyContent> {
    let is_column = super::flex::is_column_flex(node);
    // (What sticks out at the start can't be scrolled to yet.)
    let runs_back = matches!(
        flex_direction_value(node),
        FlexDirection::RowReverse | FlexDirection::ColumnReverse
    );
    let end = match runs_back && super::flex::scrolls(node) {
        true => JustifyContent::SAFE_END,
        false => JustifyContent::END,
    };
    match keyword(node.value("justify-content"))? {
        "flex-start" => Some(JustifyContent::FLEX_START),
        "flex-end" => Some(JustifyContent::FLEX_END),
        // (A column's main axis has no left or right: both are `start`.)
        "right" if !is_column => Some(end),
        "start" | "left" | "right" => Some(JustifyContent::START),
        "end" => Some(end),
        "center" => Some(JustifyContent::CENTER),
        "space-between" => Some(JustifyContent::SPACE_BETWEEN),
        "space-around" => Some(JustifyContent::SPACE_AROUND),
        "space-evenly" => Some(JustifyContent::SPACE_EVENLY),
        _ => None,
    }
}

fn grid_auto_flow_value(node: &StyledNode) -> GridAutoFlow {
    match keyword(node.value("grid-auto-flow")) {
        Some("column") => GridAutoFlow::Column,
        Some("row dense") => GridAutoFlow::RowDense,
        Some("column dense") => GridAutoFlow::ColumnDense,
        _ => GridAutoFlow::Row,
    }
}

// ---------- length / dimension helpers ----------

fn dimension(value: Option<&Value>) -> Dimension {
    match value {
        Some(Value::Length(v, Unit::Px)) => Dimension::length(*v),
        Some(Value::Length(v, Unit::Percent)) => Dimension::percent(*v / 100.0),
        Some(Value::Keyword(kw)) if kw == "auto" => Dimension::auto(),
        _ => Dimension::auto(),
    }
}

/// Room in `node`, as wide as what is in it, for what its items' own answers
/// are rounded up by, each to a 64th of a pixel (`measure_boundary`).
fn room_for_rounding(node: &StyledNode) -> f32 {
    match IN_GRID.get() || holds_a_grid(node) {
        true => 0.25,
        false => 0.0,
    }
}

/// [`room_for_rounding`] where a line in `node` would break for want of it: one
/// of a row that wraps, or of a text in a grid. (A picture is as wide as it is.)
fn room_for_lines(node: &StyledNode) -> f32 {
    fn has_text(node: &StyledNode) -> bool {
        matches!(node.node_type, NodeType::Text(_)) && !super::is_layout_whitespace_text(node)
            || super::min_content::control_min(node).is_some()
            || node.children.iter().any(has_text)
    }
    fn wraps(node: &StyledNode) -> bool {
        super::flex::is_flex_container(node) && super::flex::wraps(node)
            || super::grid::is_grid_container(node) && has_text(node)
            || node.children.iter().any(wraps)
    }
    match room_for_rounding(node) {
        room if room > 0.0 && wraps(node) => room,
        _ => 0.0,
    }
}

/// `width: max-content` / `fit-content`, which taffy reads as `auto`: the
/// box stays native (its subtree keeps everything taffy lays out — reverse
/// directions, `space-around`… — Codex review on PR #7) with the width the
/// legacy measure gives (`inline_block_shrink_to_fit_width`, as
/// `block::content_keyword_width` uses). `max-content` is that width;
/// `fit-content` is `auto` capped at it — a block's `auto` fills the
/// available space, so the cap makes it min(max-content, available).
/// Taffy's sizes are in the box-sizing box.
fn apply_content_keyword_width(node: &StyledNode, style: &mut Style) {
    if !super::has_content_keyword_width(node) {
        return;
    }
    let Some(Value::Keyword(keyword)) = node.value("width") else {
        return;
    };
    let mut width = {
        let _restore = RestoreForTaffy(FOR_TAFFY.replace(true));
        super::inline::inline_block_shrink_to_fit_width(node, super::MAX_CONTENT_WIDTH)
    };
    width += room_for_rounding(node);
    if matches!(style.box_sizing, taffy::BoxSizing::BorderBox) {
        let padding = super::edge_sizes(node, "padding", 0.0);
        let border = super::edge_sizes(node, "border", 0.0);
        width += padding.left + padding.right + border.left + border.right;
    }
    match keyword.as_str() {
        "max-content" => style.size.width = Dimension::length(width),
        _ => {
            style.size.width = Dimension::auto();
            let cap = match length_like(node, "max-width") {
                // A percentage maximum can't be folded into a px cap: give
                // the measured width as the preferred width and let taffy
                // resolve the author's maximum — min(max-content, the
                // maximum), which is fit-content because that maximum is
                // within the available space here (`max-width: 100%`, the
                // usual pairing; any other goes to the legacy path —
                // `keyword_width_needs_containing_width`).
                Some(author) if author.has_percent() => {
                    style.size.width = Dimension::length(width);
                    return;
                }
                Some(author) => author.resolve(0.0).min(width),
                None => width,
            };
            style.max_size.width = LengthPercentageAuto::length(cap);
        }
    }
}

thread_local! {
    /// Whether a width is measured for a box taffy lays out.
    static FOR_TAFFY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Puts [`FOR_TAFFY`] back, also after a panic.
struct RestoreForTaffy(bool);

impl Drop for RestoreForTaffy {
    fn drop(&mut self) {
        FOR_TAFFY.set(self.0);
    }
}

pub(super) fn measures_for_taffy() -> bool {
    FOR_TAFFY.get()
}

/// [`super::min_content::automatic_border_min`] with the columns taffy has.
#[inline(never)]
fn automatic_border_min(item: &StyledNode) -> Option<f32> {
    let _restore = RestoreForTaffy(FOR_TAFFY.replace(true));
    super::min_content::automatic_border_min(item)
}

/// [`automatic_border_min`] of `item` of the row or the grid `node`: a
/// `<video>` that says no width is as wide as its column in a grid.
#[inline(never)]
fn automatic_border_min_in(node: &StyledNode, item: &StyledNode) -> Option<f32> {
    let has_none = super::min_content::says_no_width(item);
    if has_none
        && is_row_flex(node)
        && (has_percent(item, "max-width") || has_negative_margins(item))
    {
        // ([`size_picture_of_a_share`] does.)
        return None;
    }
    let width = automatic_border_min(item)?;
    if is_row_flex(node) || !has_none {
        return Some(width);
    }
    Some(super::min_content::limited(item, 0.0) + edges_size(item).width)
}

/// How narrow a picture of a px `width` gets in a row by itself: that, or its
/// natural width where that is less. In the same box as the width it gave
/// taffy. `None`: something else says it.
#[inline(never)]
fn picture_min_width(child: &StyledNode) -> Option<f32> {
    let says = |name: &str| !matches!(child.value(name), None | Some(Value::Keyword(_)));
    let Some(Value::Length(width, Unit::Px)) = child.value("width") else {
        return None;
    };
    if !(super::inline::is_replaced(child) || super::min_content::is_player(child))
        || says("min-width")
        || says("max-width")
        || super::min_content::clips(child)
    {
        return None;
    }
    let extra = if is_native_block(child) {
        0.0
    } else {
        content_box_extra(child)
    };
    let own = super::content_width_value(child, "width", 0.0)?;
    let less = own - super::min_content::min_width_in_taffy(child);
    Some(width + extra - less.max(0.0))
}

/// Whether the box measured now is one of taffy's and `node`, in it, too.
/// (Not if something between them is the legacy layout's: that isn't known
/// here.)
pub(super) fn places(node: &StyledNode) -> bool {
    FOR_TAFFY.get() && is_native_block(node)
}

/// Whether `node` is a grid container or has one in it.
fn holds_a_grid(node: &StyledNode) -> bool {
    display_value(node) == Display::Grid || node.children.iter().any(holds_a_grid)
}

/// A keyword width whose taffy form needs the containing width, which the
/// tree build doesn't have — such a box stays on the legacy path
/// (`block::content_keyword_width` has that width; Codex review on PR #7):
/// - border-box with a percentage side padding: the measured content width
///   becomes a border box only once that padding is resolved;
/// - `fit-content` with a percentage `max-width` that may exceed the
///   available space (over 100%, a `calc`, or side margins — or, outside
///   border-box, side padding/border — between the two): the measured
///   width can't be given as a px cap next to it, and as the preferred
///   width it would lose fit-content's available-space bound.
fn keyword_width_needs_containing_width(node: &StyledNode) -> bool {
    if !super::has_content_keyword_width(node) {
        return false;
    }
    let border_box = super::properties::is_border_box(node);
    let percent_side = |name: &str| {
        ["-left", "-right"].iter().any(|side| {
            length_like(node, &format!("{name}{side}")).is_some_and(|l| l.has_percent())
        })
    };
    if border_box && percent_side("padding") {
        return true;
    }
    let fit_content = matches!(node.value("width"), Some(Value::Keyword(k)) if k != "max-content");
    if !fit_content || !length_like(node, "max-width").is_some_and(|max| max.has_percent()) {
        return false;
    }
    let within_parent =
        matches!(node.value("max-width"), Some(Value::Length(v, Unit::Percent)) if *v <= 100.0);
    let sides = |name: &str| {
        let edges = super::edge_sizes(node, name, 1000.0);
        edges.left + edges.right
    };
    let gap = sides("margin")
        + if border_box {
            0.0
        } else {
            sides("padding") + sides("border")
        };
    !within_parent || gap != 0.0
}

fn is_row_flex(node: &StyledNode) -> bool {
    super::flex::is_flex_container(node)
        && matches!(
            flex_direction_value(node),
            FlexDirection::Row | FlexDirection::RowReverse
        )
}

fn is_fit_content_width(node: &StyledNode) -> bool {
    super::has_content_keyword_width(node)
        && matches!(node.value("width"), Some(Value::Keyword(k)) if k != "max-content")
}

fn dimension_with_intrinsic(css: Option<&Value>, intrinsic: Option<f32>) -> Dimension {
    // CSS values always win; the intrinsic fallback only kicks in when CSS
    // would otherwise resolve to `auto`. Used so img/input/textarea pull
    // their attribute-derived size into the taffy Style.
    match css {
        Some(Value::Length(v, Unit::Px)) => Dimension::length(*v),
        Some(Value::Length(v, Unit::Percent)) => Dimension::percent(*v / 100.0),
        _ => match intrinsic {
            Some(v) => Dimension::length(v),
            None => Dimension::auto(),
        },
    }
}

/// Whether `node` is an `<input>` as wide as its label.
fn is_button_input(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element) if element.tag_name == "input")
        && intrinsic_width(node).is_some()
}

/// How much the padding and border of `node` add to its content box.
fn edges_size(node: &StyledNode) -> Size<f32> {
    let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
    Size {
        width: edges.iter().map(|edge| edge.left + edge.right).sum(),
        height: edges.iter().map(|edge| edge.top + edge.bottom).sum(),
    }
}

fn intrinsic_height_opt(node: &StyledNode) -> Option<f32> {
    // The legacy `intrinsic_height` returns 0.0 for elements that have no
    // intrinsic height — collapse that to `None` so the bridge keeps Dimension
    // ::auto for plain blocks (otherwise every block would be height-clamped
    // to zero).
    let h = intrinsic_height(node);
    if h > 0.0 { Some(h) } else { None }
}

fn lpa_or_auto(value: Option<&Value>) -> LengthPercentageAuto {
    // For properties whose CSS initial value is `auto` (top/right/bottom/left).
    match value {
        Some(Value::Length(v, Unit::Px)) => LengthPercentageAuto::length(*v),
        Some(Value::Length(v, Unit::Percent)) => LengthPercentageAuto::percent(*v / 100.0),
        Some(Value::Keyword(kw)) if kw == "auto" => LengthPercentageAuto::auto(),
        _ => LengthPercentageAuto::auto(),
    }
}

fn lpa_or_zero(value: Option<&Value>) -> LengthPercentageAuto {
    // For properties whose CSS initial value is 0 (margin sides). The keyword
    // `auto` still maps through when explicitly authored.
    match value {
        Some(Value::Length(v, Unit::Px)) => LengthPercentageAuto::length(*v),
        Some(Value::Length(v, Unit::Percent)) => LengthPercentageAuto::percent(*v / 100.0),
        Some(Value::Keyword(kw)) if kw == "auto" => LengthPercentageAuto::auto(),
        _ => LengthPercentageAuto::length(0.0),
    }
}

fn lp(value: Option<&Value>) -> LengthPercentage {
    match value {
        Some(Value::Length(v, Unit::Px)) => LengthPercentage::length(*v),
        Some(Value::Length(v, Unit::Percent)) => LengthPercentage::percent(*v / 100.0),
        _ => LengthPercentage::length(0.0),
    }
}

fn edge_lpa(node: &StyledNode, prefix: &str) -> TaffyRect<LengthPercentageAuto> {
    // Sole caller is `margin`, whose initial value is 0 (auto only via author).
    TaffyRect {
        left: lpa_or_zero(node.value(&format!("{prefix}-left"))),
        right: lpa_or_zero(node.value(&format!("{prefix}-right"))),
        top: lpa_or_zero(node.value(&format!("{prefix}-top"))),
        bottom: lpa_or_zero(node.value(&format!("{prefix}-bottom"))),
    }
}

fn edge_lp(node: &StyledNode, prefix: &str) -> TaffyRect<LengthPercentage> {
    TaffyRect {
        left: lp(node.value(&format!("{prefix}-left"))),
        right: lp(node.value(&format!("{prefix}-right"))),
        top: lp(node.value(&format!("{prefix}-top"))),
        bottom: lp(node.value(&format!("{prefix}-bottom"))),
    }
}

fn border_widths(node: &StyledNode) -> TaffyRect<LengthPercentage> {
    // Our style pipeline stores the per-side border WIDTH under the shorthand
    // key (`border-left`), not under the longhand (`border-left-width`). The
    // legacy `edge_sizes(node, "border", base)` does the same, so match it.
    TaffyRect {
        left: lp(node.value("border-left")),
        right: lp(node.value("border-right")),
        top: lp(node.value("border-top")),
        bottom: lp(node.value("border-bottom")),
    }
}

fn keyword(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::Keyword(kw) => Some(kw.as_str()),
        _ => None,
    }
}

fn number_value(value: Option<&Value>) -> Option<f32> {
    match value? {
        Value::Number(n) => Some(*n),
        Value::Length(v, _) => Some(*v),
        _ => None,
    }
}

// ---------- grid helpers ----------

fn grid_template(value: Option<&Value>) -> Vec<GridTemplateComponent<String>> {
    let Some(Value::TrackList(list)) = value else {
        return Vec::new();
    };
    let mut components: Vec<GridTemplateComponent<String>> = list
        .tracks
        .iter()
        .map(|track| GridTemplateComponent::Single(track_to_taffy(track)))
        .collect();
    // `repeat(auto-fill | auto-fit, …)` (step 5b): taffy counts it.
    if let Some(auto) = &list.auto_repeat {
        let repeat = GridTemplateComponent::Repeat(GridTemplateRepetition {
            count: if auto.fit {
                RepetitionCount::AutoFit
            } else {
                RepetitionCount::AutoFill
            },
            tracks: auto.tracks.iter().map(track_to_taffy).collect(),
            line_names: Vec::new(),
        });
        components.insert(auto.at.min(components.len()), repeat);
    }
    components
}

/// A grid container the legacy grid must lay out (step 5b): one with
/// line names (items may be placed by them) or a track `calc()` that keeps
/// a `%` (taffy's `TaffyTree` resolves calc to 0 — 5s).
fn grid_needs_legacy(node: &StyledNode) -> bool {
    ["grid-template-columns", "grid-template-rows"]
        .iter()
        .any(|name| match node.value(name) {
            Some(Value::TrackList(list)) => !list.names.is_empty() || !list.calcs.is_empty(),
            _ => false,
        })
}

fn track_to_taffy(track: &TrackSize) -> TrackSizingFunction {
    match track {
        TrackSize::MinContent => MinMax {
            min: MinTrackSizingFunction::min_content(),
            max: MaxTrackSizingFunction::min_content(),
        },
        TrackSize::MaxContent => MinMax {
            min: MinTrackSizingFunction::max_content(),
            max: MaxTrackSizingFunction::max_content(),
        },
        TrackSize::MinMax(min, max) => MinMax {
            min: min_breadth_to_taffy(min),
            max: max_breadth_to_taffy(max),
        },
        TrackSize::Length(v, Unit::Px) => MinMax {
            min: MinTrackSizingFunction::length(*v),
            max: MaxTrackSizingFunction::length(*v),
        },
        TrackSize::Length(v, Unit::Percent) => MinMax {
            min: MinTrackSizingFunction::percent(*v / 100.0),
            max: MaxTrackSizingFunction::percent(*v / 100.0),
        },
        TrackSize::Length(v, _) => MinMax {
            min: MinTrackSizingFunction::length(*v),
            max: MaxTrackSizingFunction::length(*v),
        },
        TrackSize::Fraction(weight) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: MaxTrackSizingFunction::fr(*weight),
        },
        TrackSize::Auto => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: MaxTrackSizingFunction::auto(),
        },
        TrackSize::FitContent(limit) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: match limit {
                TrackBreadth::Length(v, Unit::Percent) => {
                    MaxTrackSizingFunction::fit_content_percent(*v / 100.0)
                }
                TrackBreadth::Length(v, _) => MaxTrackSizingFunction::fit_content_px(*v),
                _ => MaxTrackSizingFunction::auto(),
            },
        },
        // Never reaches taffy: such a grid is laid out by the legacy path.
        TrackSize::Calc(_) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: MaxTrackSizingFunction::auto(),
        },
    }
}

fn min_breadth_to_taffy(breadth: &TrackBreadth) -> MinTrackSizingFunction {
    match breadth {
        TrackBreadth::Length(v, Unit::Percent) => MinTrackSizingFunction::percent(*v / 100.0),
        TrackBreadth::Length(v, _) => MinTrackSizingFunction::length(*v),
        TrackBreadth::MinContent => MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MinTrackSizingFunction::max_content(),
        // `fr` never parses as a minimum; `auto` either way. A calc grid
        // never reaches taffy (`grid_needs_legacy`).
        TrackBreadth::Auto | TrackBreadth::Fraction(_) | TrackBreadth::Calc(_) => {
            MinTrackSizingFunction::auto()
        }
    }
}

fn max_breadth_to_taffy(breadth: &TrackBreadth) -> MaxTrackSizingFunction {
    match breadth {
        TrackBreadth::Length(v, Unit::Percent) => MaxTrackSizingFunction::percent(*v / 100.0),
        TrackBreadth::Length(v, _) => MaxTrackSizingFunction::length(*v),
        TrackBreadth::Fraction(weight) => MaxTrackSizingFunction::fr(*weight),
        TrackBreadth::MinContent => MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MaxTrackSizingFunction::max_content(),
        TrackBreadth::Auto | TrackBreadth::Calc(_) => MaxTrackSizingFunction::auto(),
    }
}

fn grid_line_pair(value: Option<&Value>) -> Line<TaffyGridPlacement<String>> {
    let Some(Value::GridPlacement(placement)) = value else {
        return Line {
            start: TaffyGridPlacement::Auto,
            end: TaffyGridPlacement::Auto,
        };
    };
    Line {
        start: grid_line_to_taffy(&placement.start),
        end: grid_line_to_taffy(&placement.end),
    }
}

fn grid_line_to_taffy(line: &GridLine) -> TaffyGridPlacement<String> {
    match line {
        GridLine::Auto => TaffyGridPlacement::Auto,
        // Negative lines count from the end — taffy's own convention
        // (step 5a). Clamped into its `i16` (an `as` cast would wrap).
        GridLine::Index(idx) => TaffyGridPlacement::from_line_index(
            (*idx).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ),
        GridLine::Span(n) => TaffyGridPlacement::from_span((*n).min(u32::from(u16::MAX)) as u16),
        // A grid with line names never reaches taffy (`grid_needs_legacy`),
        // and without names (or template areas — legacy too) a name finds
        // no line: auto-placement, as the legacy path does.
        GridLine::Named(..) => TaffyGridPlacement::Auto,
    }
}

// ---------- Dispatch: native taffy with measure-callback boundaries ----------
//
// `layout_via_taffy` walks the StyledNode tree, builds a parallel taffy
// tree, runs `compute_layout_with_measure`, then walks taffy + StyledNode
// together to reconstitute our `LayoutBox`. See the file-header comment
// for the native vs. boundary split.

struct NodeBoundary {
    content: BoundaryContent,
    cached: RefCell<Option<LayoutBox>>,
    /// The containing block width of the last definite measure — the
    /// basis of the leaf's own `%` width (step 5f).
    containing_width: std::cell::Cell<Option<f32>>,
    /// The height that a percentage height in it is of, where that is known.
    containing_height: std::cell::Cell<Option<f32>>,
    /// Whether what it is in says its height, not what is in there.
    in_known_height: bool,
    /// The leaf sits in a native block container's flow (not a flex or
    /// grid item, not the root): its top margin may collapse with its first
    /// in-flow child's, as the legacy layout does it (`layout_block_box`).
    in_flow: bool,
    /// It is a flex container's item.
    flex_item: std::cell::Cell<bool>,
    /// Of a row.
    row_item: std::cell::Cell<bool>,
    /// Of one that is as wide as its content says, up to the room it has.
    in_fitted_row: std::cell::Cell<bool>,
    /// It is an item of a column that isn't stretched: as wide as its content,
    /// up to the room there is.
    fits_in_column: std::cell::Cell<bool>,
    /// Whether its column gives it a height to go by (css-flexbox §9.8).
    in_tall_column: std::cell::Cell<Tall>,
    /// Whether a percentage of its height is `auto`: its column is as tall as
    /// what is in it.
    is_no_share: std::cell::Cell<bool>,
    /// Whether what is around it gets its width from how tall that is
    /// ([`Wants::Height`]).
    is_seen_share: std::cell::Cell<bool>,
    /// Whether taffy doesn't know its limits ([`leave_limits_to_the_leaf`]).
    limits_itself: std::cell::Cell<bool>,
    /// The px side padding and borders that taffy knows of and adds to its
    /// percentage `width` ([`add_edges_to_percent_width`]); 0 for most.
    edges_beside: std::cell::Cell<f32>,
    /// It is somewhere in a grid container's item.
    in_grid: bool,
    /// That child's collapsed top margin at the last layout — reported to
    /// taffy as the leaf's top margin set, which taffy joins with the
    /// leaf's own margin when it places it.
    child_top: std::cell::Cell<Option<MarginSet>>,
    /// The same for the last in-flow child's bottom margin.
    child_bottom: std::cell::Cell<Option<MarginSet>>,
    /// Its index in the reuse diagnostic (compat round 9 2단계 C0), when
    /// that is watching.
    reuse_leaf: Option<usize>,
    /// Made under a blocking site (`reuse::under`): its measures run so.
    under: bool,
}

enum BoundaryContent {
    /// A whole subtree the legacy block algorithm lays out.
    Node(StyledNode),
    /// An anonymous block: consecutive inline-level children of a block
    /// container that has block children too. Cached as an `AnonymousBlock`
    /// box whose children `walk` splices into the parent (flattened).
    InlineRun {
        children: Vec<StyledNode>,
        line_style: LineStyle,
        /// The container's `text-indent` when this run holds its first
        /// line (compat round 7 3b).
        indent: Option<crate::css::Value>,
    },
    /// A native leaf (an `<iframe>`, a button `<input>`) that is this big (content box)
    /// where neither CSS nor its container says: a percentage of nothing, or a
    /// flex item its line doesn't stretch; and its least width.
    Natural(Size<f32>, f32),
}

impl NodeBoundary {
    fn new(content: BoundaryContent, in_flow: bool) -> Self {
        let reuse_leaf = match &content {
            BoundaryContent::Node(node) => super::reuse::leaf([node]),
            BoundaryContent::InlineRun { children, .. } => super::reuse::leaf(children),
            BoundaryContent::Natural(..) => None,
        };
        Self {
            reuse_leaf,
            under: super::reuse::under(),
            content,
            cached: RefCell::new(None),
            containing_width: std::cell::Cell::new(None),
            containing_height: std::cell::Cell::new(super::containing_block_height()),
            in_known_height: super::containing_block_height().is_some(),
            in_flow,
            flex_item: std::cell::Cell::new(false),
            row_item: std::cell::Cell::new(false),
            in_fitted_row: std::cell::Cell::new(false),
            fits_in_column: std::cell::Cell::new(false),
            in_tall_column: std::cell::Cell::new(Tall::No),
            is_no_share: std::cell::Cell::new(false),
            is_seen_share: std::cell::Cell::new(false),
            limits_itself: std::cell::Cell::new(false),
            edges_beside: std::cell::Cell::new(0.0),
            in_grid: IN_GRID.get(),
            child_top: std::cell::Cell::new(None),
            child_bottom: std::cell::Cell::new(None),
        }
    }

    /// The width to lay the legacy subtree out against when taffy gives
    /// the leaf a definite border-box width `border_box`. Normally that
    /// width plus the leaf's margins; but a leaf whose own `width` is a
    /// percentage was *sized* by taffy from it already — the legacy layout
    /// would take the percentage again of its own width (26% of 400 → 104
    /// → 27, step 5f) — so it gets the containing block width instead. So
    /// does one with a percentage `max-width` or `min-width`.
    fn legacy_width(&self, border_box: f32, containing: Option<f32>) -> f32 {
        if let BoundaryContent::Node(node) = &self.content
            && (has_percent(node, "width") || has_percent_limits(node) || self.fits_in_column.get())
            && let Some(containing) = containing.or(self.containing_width.get())
        {
            return containing;
        }
        let base = containing.or(self.containing_width.get());
        border_box + self.horizontal_margins(base.unwrap_or(border_box))
    }

    /// The boundary's own left + right margin as the legacy layout will
    /// resolve it (`auto` → 0: an auto margin only absorbs leftover space,
    /// which taffy already gave away). An anonymous inline run has none.
    fn horizontal_margins(&self, percent_base: f32) -> f32 {
        match &self.content {
            BoundaryContent::Node(node) => {
                length_value(node, "margin-left", percent_base).unwrap_or(0.0)
                    + length_value(node, "margin-right", percent_base).unwrap_or(0.0)
            }
            BoundaryContent::InlineRun { .. } | BoundaryContent::Natural(..) => 0.0,
        }
    }

    /// [`NodeBoundary::layout`] when taffy has decided the leaf's size
    /// (`known` — its width, compat round 6 3d). Taffy sizes a leaf with its
    /// own `width` from that width (it sees no padding — it lives inside
    /// the legacy box); when taffy then grows, shrinks or clamps it, the
    /// legacy box changes its content width by the same amount — a `width:
    /// 100px; flex-grow: 1` item that taffy grew to 300 kept 100 (5차 4c).
    /// `containing` resolves a percentage `width`. Laid out again only when
    /// taffy changed the width.
    fn layout_known(
        &self,
        parent_width: f32,
        known: Option<f32>,
        containing: Option<f32>,
        is_answer: bool,
    ) -> LayoutBox {
        if let (Some(known), BoundaryContent::Node(node)) = (known, &self.content)
            && (is_answer
                || self.takes_its_width()
                || self.fits_in_column.get()
                || self.row_item.get()
                    && (self.is_max_content()
                        || super::min_content::ratio_border_box(node).is_some()))
        {
            let base = if is_answer || has_percent_limits(node) || self.fits_in_column.get() {
                parent_width
            } else {
                known
            };
            let edges = ["padding", "border"].map(|name| edge_sizes(node, name, base));
            let edges = edges.iter().map(|e| e.left + e.right).sum::<f32>();
            let mut content = (known - edges).max(0.0);
            if self.limits_itself.get() && !is_answer {
                content = super::clamp_width(node, content, parent_width);
            }
            let content = Some(content);
            let laid = layout_block_box(node, 0.0, &mut 0.0, parent_width, content, self.in_flow);
            self.note_child_margins(node, parent_width, &laid);
            return laid;
        }
        let laid = self.layout(parent_width);
        let (Some(known), BoundaryContent::Node(node)) = (known, &self.content) else {
            return laid;
        };
        let base = containing.or(self.containing_width.get());
        let Some(declared) = taffy_declared_width(node, base, self.edges_beside.get()) else {
            return laid;
        };
        let change = known - declared;
        if change.abs() < 0.01 {
            return laid;
        }
        let content =
            if super::table::is_table_container(node) || super::block::wants_its_width(node) {
                // Laid out it may have grown by itself, or a cell got narrower:
                // `known` has that in it.
                known - (border_box_width(&laid) - laid.dimensions.content.width)
            } else {
                laid.dimensions.content.width + change
            }
            .max(0.0);
        let mut cursor_y = 0.0;
        let laid = layout_block_box(
            node,
            0.0,
            &mut cursor_y,
            parent_width,
            Some(content),
            self.in_flow,
        );
        self.note_child_margins(node, parent_width, &laid);
        laid
    }

    /// A box as wide as it is laid out in, with a percentage margin beside it.
    /// Taffy took that of the containing block, the legacy layout would of
    /// the box and its margins: a box that doesn't fill its container came
    /// out wider than taffy placed it, or narrower than its text.
    fn has_percent_margins(&self) -> bool {
        self.fills(|node| {
            ["margin-left", "margin-right"]
                .iter()
                .any(|name| has_percent(node, name))
        })
    }

    /// Whether the leaf is as wide as taffy says and not as the legacy layout
    /// would make it: a percentage beside it or around its width is of the
    /// containing block, not of the room taffy gives it.
    fn takes_its_width(&self) -> bool {
        self.has_percent_margins() || self.fills(has_percent_limits)
    }

    /// The border box's width in `room` for an item that
    /// [fits its content](Self::fits_in_column): taffy asks the leaf, and the
    /// legacy layout fills the room there is.
    fn fitted_width(
        &self,
        room: f32,
        containing: Size<Option<f32>>,
        height: Option<f32>,
    ) -> Option<f32> {
        let BoundaryContent::Node(node) = &self.content else {
            return None;
        };
        if holds_a_player(node) {
            return Some(room);
        }
        // (How wide a share of a height makes it isn't known here.)
        if !self.fits_in_column.get()
            && !self.is_seen_share.get()
            && super::inline::is_wide_by_a_share(node)
        {
            return Some(room);
        }
        // (As the legacy layout has it: `legacy_width`.)
        let base = containing
            .width
            .unwrap_or_else(|| room + self.horizontal_margins(room));
        let edges = ["padding", "border"].map(|name| edge_sizes(node, name, base));
        let vertical = edges.iter().map(|e| e.top + e.bottom).sum::<f32>();
        let edges = edges.iter().map(|e| e.left + e.right).sum::<f32>();
        if self.fits_in_column.get()
            && has_percent(node, "height")
            && let Some(width) = with_containing_block_height(containing.height, || {
                super::ratio_content_width(node, base)
            })
        {
            return Some(super::clamp_width(node, width, base).max(0.0) + edges);
        }
        // (A percentage of its height is nothing to the leaf's own layout.)
        if let Some(height) = height
            && self.fits_in_column.get()
            && aspect_ratio(node).is_some()
            && let Some(width) = super::inline::width_at_its_height(
                node,
                base,
                // (Taffy doesn't know the limits of a leaf yet.)
                with_containing_block_height(containing.height, || {
                    super::clamp_height(node, height - vertical)
                }),
                // (That of a row or a grid is there in the end.)
                match self.in_tall_column.get() {
                    Tall::ForShares if containing.height.is_none() => Tall::No,
                    tall => tall,
                },
            )
        {
            return Some(width + edges);
        }
        // (What is in a player are its sources.)
        let is_player = super::min_content::is_player(node);
        let (widest, least) = if is_player {
            (super::min_content::own_width_of_a_picture(node), 0.0)
        } else {
            (
                shrink_to_fit_probe(node, containing.height) + room_for_lines(node),
                super::min_content::content_min(node),
            )
        };
        let content = match self.is_max_content() {
            true => widest,
            false => widest.min(room - edges).max(least),
        };
        if containing.width.is_none() && (has_percent(node, "width") || has_percent_limits(node)) {
            // How wide does its container get? A percentage of that is no
            // limit yet (css-sizing-3 §5.2.1).
            let px = |name| length_like(node, name).filter(|limit| !limit.has_percent());
            let extra = content_box_extra(node);
            let most =
                px("max-width").map_or(f32::INFINITY, |max| max.resolve(0.0) - edges + extra);
            let least = px("min-width").map_or(0.0, |min| min.resolve(0.0) - edges + extra);
            return Some(content.min(most).max(least).max(0.0) + edges);
        }
        Some(super::clamp_width(node, content, base).max(0.0) + edges)
    }

    /// A box with no width of its own that is `such`. (A keyword that isn't
    /// read counts as `auto`: `min-content`, `max-content` of a grid.)
    fn fills(&self, such: impl Fn(&StyledNode) -> bool) -> bool {
        matches!(&self.content, BoundaryContent::Node(node)
            if matches!(node.value("width"), None | Some(Value::Keyword(_)))
                && !super::has_content_keyword_width(node)
                && intrinsic_width(node).is_none()
                && such(node)
                && super::ratio_content_width(node, 0.0).is_none())
    }

    /// The leaf's max-content `width`, measured with its percentage margins
    /// and padding as 0, with room for them. Taffy asks for it without a
    /// containing block to take them of, but lays the leaf out against one,
    /// and then they come out of its width: here they get their share of it,
    /// when that is small — a large one would blow up the track or the flex
    /// base (`percent_padding_does_not_inflate_intrinsic_track_sizes`).
    fn with_percent_edges(&self, width: f32) -> f32 {
        let BoundaryContent::Node(node) = &self.content else {
            return width;
        };
        if taffy_declared_width(node, Some(0.0), 0.0).is_some() {
            return width;
        }
        let share = |names: [&str; 2]| {
            names
                .iter()
                .filter_map(|name| length_like(node, name))
                .map(|edge| (edge.resolve(1.0) - edge.resolve(0.0)).max(0.0))
                .sum::<f32>()
        };
        let padding = share(["padding-left", "padding-right"]);
        let margin = share(["margin-left", "margin-right"]);
        if padding + margin > 0.25 {
            return width;
        }
        // A flex item has its margins beside it; any other box takes them
        // from the room its container made for it.
        let beside = self.flex_item.get();
        let margin = if beside { 0.0 } else { margin };
        width / (1.0 - padding) / (1.0 - margin)
    }

    /// Whether taffy measures it with no `height` around it, though that is
    /// known: it does so while it looks for how wide a column is that fits its
    /// content. (Of a grid's item the height is its row's.)
    fn forgets_height(&self, height: Option<f32>) -> bool {
        height.is_none()
            && (self.flex_item.get() || self.in_flow)
            && self.containing_height.get().is_some()
    }

    /// The leaf's max-content width, measured here.
    fn own_max_content(&self, containing_height: Option<f32>) -> f32 {
        let BoundaryContent::Node(node) = &self.content else {
            let BoundaryContent::InlineRun { children, .. } = &self.content else {
                return f32::INFINITY;
            };
            return with_containing_block_height(containing_height, || {
                max_content_width_of_lines(children, 0.0)
            });
        };
        let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
        let edges = edges.iter().map(|e| e.left + e.right).sum::<f32>();
        let width = shrink_to_fit_probe(node, containing_height);
        with_intrinsic_probe(true, || super::clamp_width(node, width, 0.0)) + edges
    }

    /// Whether the leaf says `width: max-content`.
    fn is_max_content(&self) -> bool {
        matches!(&self.content, BoundaryContent::Node(node)
            if super::has_content_keyword_width(node)
                && keyword(node.value("width")) == Some("max-content"))
    }

    /// The px `width` of a row's item. Taffy adds it itself where it counts,
    /// and asks how much narrower the item may get (css-flexbox §4.5). `None`
    /// where nothing here knows that: with an `aspect-ratio`, or a picture or
    /// a table in it, it keeps its width.
    fn own_width(&self) -> Option<f32> {
        match &self.content {
            BoundaryContent::Node(node)
                if self.row_item.get()
                    && !super::inline::is_replaced(node)
                    && aspect_ratio(node).is_none()
                    && super::min_content::content_min_is_known(node) =>
            {
                taffy_declared_width(node, None, 0.0)
            }
            _ => None,
        }
    }

    /// The border-box width the leaf's longest word needs: a flex or grid
    /// item that clips nothing doesn't shrink below it (css-flexbox §4.5).
    fn min_width(&self) -> f32 {
        let width = match &self.content {
            BoundaryContent::Node(node) => {
                if super::inline::is_replaced(node) {
                    return 0.0;
                }
                if super::min_content::gives_way(node) {
                    // (Taffy knows its limits.)
                    return self.with_percent_edges(0.0);
                }
                let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
                let edges = edges.iter().map(|e| e.left + e.right).sum::<f32>();
                super::min_content::content_min(node) + edges
            }
            BoundaryContent::InlineRun { children, .. } => {
                super::min_content::lines_min(children, 0.0, 0.0)
            }
            BoundaryContent::Natural(..) => 0.0,
        };
        self.with_percent_edges(width)
    }

    /// Whether [`min_width`](Self::min_width) is all the leaf needs.
    fn min_width_is_known(&self) -> bool {
        match &self.content {
            BoundaryContent::Node(node) => {
                !super::inline::is_replaced(node) && super::min_content::content_min_is_known(node)
            }
            BoundaryContent::InlineRun { children, .. } => {
                super::min_content::lines_min_is_known(children)
            }
            BoundaryContent::Natural(..) => false,
        }
    }

    /// Records the first and last in-flow children's collapsed margins of
    /// a legacy layout (see `child_top`).
    /// `parent_width` is the width the leaf was laid out against.
    fn note_child_margins(&self, node: &StyledNode, parent_width: f32, laid: &LayoutBox) {
        let width = laid.dimensions.content.width;
        self.child_top.set(
            self.in_flow
                .then(|| first_child_top_margin(node, parent_width, width))
                .flatten(),
        );
        self.child_bottom.set(
            self.in_flow
                .then(|| last_child_bottom_margin(node, parent_width, width))
                .flatten(),
        );
    }

    fn layout(&self, parent_width: f32) -> LayoutBox {
        match &self.content {
            BoundaryContent::Node(node) => {
                let mut cursor_y = 0.0;
                let laid =
                    layout_block_box(node, 0.0, &mut cursor_y, parent_width, None, self.in_flow);
                self.note_child_margins(node, parent_width, &laid);
                laid
            }
            // Measured from its size alone (`measure_boundary`), and read back
            // from taffy like any native box: it has nothing to lay out.
            BoundaryContent::Natural(size, _) => LayoutBox {
                box_type: BoxType::AnonymousBlock,
                dimensions: Dimensions {
                    content: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: size.width,
                        height: size.height,
                    },
                    ..Dimensions::default()
                },
                children: Vec::new(),
            },
            BoundaryContent::InlineRun {
                children,
                line_style,
                indent,
            } => {
                let indent = indent_px(indent, parent_width);
                let (boxes, height) =
                    layout_inline_run(children, 0.0, 0.0, parent_width, *line_style, indent);
                LayoutBox {
                    box_type: BoxType::AnonymousBlock,
                    dimensions: Dimensions {
                        content: Rect {
                            x: 0.0,
                            y: 0.0,
                            width: parent_width,
                            height,
                        },
                        ..Dimensions::default()
                    },
                    children: boxes,
                }
            }
        }
    }
}

/// `viewport_height` is the initial containing block's height — what the
/// root's `height: N%` resolves against (`html, body {height: 100%}`).
/// `None` leaves it indefinite (callers without a viewport height).
pub(super) fn layout_via_taffy(
    node: &StyledNode,
    viewport_width: f32,
    viewport_height: Option<f32>,
) -> Option<LayoutBox> {
    if !matches!(node.node_type, NodeType::Element(_)) {
        return None;
    }
    let mut tree: TaffyTree<NodeBoundary> = TaffyTree::new();
    // Taffy rounds final layouts to integer pixels by default; legacy code
    // ran in f32 throughout, so disable rounding to keep parity with the
    // existing test suite (and so flex-shrink distributions like 66.67,
    // 66.67, 66.67 don't drift to 67, 66, 67).
    tree.disable_rounding();
    // Reset the per-layout measure-callback accumulators before kicking
    // off taffy. The OnceLock-gated print at the end reports how many
    // times our `legacy_block_layout` boundary callback was invoked and
    // how long it spent, so we can separate taffy's own solver cost from
    // our text-shaping cost inside the measure path.
    MEASURE_CALLS.with(|c| c.set(0));
    MEASURE_NANOS.with(|n| n.set(0));
    let outer = HELD_BY_CONTAINER.take();
    let outer_fitted = FITTED.take();
    let root_id = mb_dom::profile::time_block("taffy::build_tree", || {
        build_taffy_node(&mut tree, node, false)
    });
    let mut held = HELD_BY_CONTAINER.replace(outer);
    let mut fitted = FITTED.replace(outer_fitted);
    let mut wanted = std::mem::take(&mut fitted.wanted);
    let root_id = root_id?;
    give_least_widths(&mut tree, &mut held, &fitted);
    // The document element establishes the initial block formatting
    // context: its margins never collapse with its children's (CSS 2.1
    // 8.3.1), so `<body>`'s margin stays inside `<html>` and the page height
    // includes it, as in Chrome. Taffy only stops the collapse at a scroll
    // container; the flag is layout-only (paint reads the CSS `overflow`).
    if matches!(&node.node_type, NodeType::Element(e) if e.tag_name.eq_ignore_ascii_case("html"))
        && let Ok(style) = tree.style(root_id)
    {
        let mut style = style.clone();
        style.overflow = Point {
            x: Overflow::Hidden,
            y: Overflow::Hidden,
        };
        let _ = tree.set_style(root_id, style);
    }
    // Wrapper for root `margin: auto` resolution against the viewport (taffy
    // does not auto-center the topmost node it lays out).
    // Its definite height is the initial containing block's (step 1p): the
    // root's percentage height resolves against it, and taffy hands it on to
    // boundary leaves as `parent_size.height`. The root's own box is still
    // its content height — the wrapper is never part of the layout tree.
    let wrapper_style = Style {
        display: Display::Block,
        size: Size {
            width: Dimension::length(viewport_width),
            height: viewport_height.map_or(Dimension::auto(), Dimension::length),
        },
        ..Style::DEFAULT
    };
    let wrapper_id = tree.new_with_children(wrapper_style, &[root_id]).ok()?;
    let compute = |tree: &mut TaffyTree<NodeBoundary>| {
        tree.compute_layout_with_measure(
            wrapper_id,
            Size {
                width: AvailableSpace::Definite(viewport_width),
                height: AvailableSpace::MaxContent,
            },
            |inputs, _id, mut ctx, style| {
                let mut output = taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, avail| {
                        // (Those are in the box measured here.)
                        let beside = ctx.as_deref().map_or(0.0, |it| it.edges_beside.get());
                        let avail = Size {
                            width: avail.width.map_definite_value(|width| width + beside),
                            ..avail
                        };
                        let parent = inputs.parent_size;
                        let mut size = measure_boundary(known, avail, parent, ctx.as_deref_mut());
                        size.width = (size.width - beside).max(0.0);
                        size
                    },
                );
                // A leaf whose first (last) child's top (bottom) margin
                // collapsed into its own (legacy `layout_block_box`): taffy
                // joins this set with the leaf's own margin, as for a
                // native block.
                let to_taffy = |set: MarginSet| {
                    let (positive, negative) = set.parts();
                    taffy::CollapsibleMarginSet::from_margin(positive)
                        .collapse_with_margin(negative)
                };
                if let Some(boundary) = ctx {
                    if let Some(child) = boundary.child_top.get() {
                        output.top_margin = to_taffy(child);
                    }
                    if let Some(child) = boundary.child_bottom.get() {
                        output.bottom_margin = to_taffy(child);
                    }
                }
                output
            },
        )
        .ok()
    };
    mb_dom::profile::time_block("taffy::compute_layout", || {
        compute(&mut tree)?;
        // (How wide a box is up to its room in px is known last.)
        let mut nodes = StyledNodes::of(root_id, node);
        // Those that fill a room that is known first: what is in them is held
        // to that.
        let fitted_above = |tree: &TaffyTree<NodeBoundary>, id| {
            std::iter::successors(tree.parent(id), |above| tree.parent(*above))
                .any(|above| fitted.containers.contains(&above))
        };
        let (rooms, rest) = std::mem::take(&mut wanted)
            .into_iter()
            .partition::<Vec<_>, _>(|(_, wants)| matches!(wants, Wants::Room));
        wanted = rest;
        let (mut inner_rooms, mut rooms) = rooms
            .into_iter()
            .partition::<Vec<_>, _>(|(id, _)| fitted_above(&tree, *id));
        while widen_to_content(&mut tree, &mut rooms, &[], &fitted, &mut nodes) {
            compute(&mut tree)?;
        }
        fitted.rooms = inner_rooms.iter().map(|(id, _)| *id).collect();
        let by_height: Vec<_> = wanted
            .iter()
            .filter_map(|(id, wants)| match wants {
                Wants::Height(least, is_tall) => Some((*id, *least, *is_tall)),
                _ => None,
            })
            .collect();
        loop {
            let changed = hold_by_container(&mut tree, &mut held, &mut fitted, Hold::Shares)
                || widen_to_content(&mut tree, &mut wanted, &held, &fitted, &mut nodes)
                || hold_by_container(&mut tree, &mut held, &mut fitted, Hold::Settled);
            if !changed {
                break;
            }
            compute(&mut tree)?;
        }
        // (One may need holding once what is around it says its width.)
        loop {
            let changed = hold_by_container(&mut tree, &mut held, &mut fitted, Hold::Shares)
                || hold_by_container(&mut tree, &mut held, &mut fitted, Hold::Settled)
                || fix_fitted_widths(&mut tree, &fitted, &inner_rooms)
                || widen_to_content(&mut tree, &mut inner_rooms, &[], &fitted, &mut nodes)
                || fix_fitted_widths(&mut tree, &fitted, &[])
                || hold_by_container(&mut tree, &mut held, &mut fitted, Hold::All);
            if !changed {
                break;
            }
            fitted.rooms = inner_rooms.iter().map(|(id, _)| *id).collect();
            compute(&mut tree)?;
        }
        if narrow_by_height(&mut tree, &by_height, &mut nodes) {
            compute(&mut tree)?;
        }
        Some(())
    })?;
    if mb_dom::profile::enabled() {
        let calls = MEASURE_CALLS.with(|c| c.get());
        let nanos = MEASURE_NANOS.with(|n| n.get());
        eprintln!(
            "[mb-profile] taffy::measure_callback: calls={calls} total={:.2}ms",
            nanos as f64 / 1_000_000.0
        );
        if let Some(line) = super::reuse::report() {
            eprintln!("[mb-profile] layout::reuse: {line}");
        }
        if let Some(line) = super::reuse::taken_line() {
            eprintln!("[mb-profile] layout::reuse_taken: {line}");
        }
    }
    // wrapper sits at (0, 0) and has zero padding/border, so the root's
    // border-box origin in viewport coords is just root.location.
    Some(mb_dom::profile::time_block("taffy::walk_result", || {
        walk(&tree, root_id, node, (0.0, 0.0))
    }))
}

// Per-layout measure-callback accumulators. thread_local because taffy
// itself is single-threaded for one `compute_layout` invocation; making
// them globals would conflate concurrent test runs.
std::thread_local! {
    static MEASURE_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static MEASURE_NANOS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// `containing_width` is taffy's parent size (the base for percentage
/// margins), when it knows it.
/// `containing` is the leaf's containing block as taffy knows it: the
/// width for margins, and the height — `Some` only when definite — that the
/// legacy layout resolves percentage heights against (step 1p).
fn measure_boundary(
    known: Size<Option<f32>>,
    avail: Size<AvailableSpace>,
    containing: Size<Option<f32>>,
    ctx: Option<&mut NodeBoundary>,
) -> Size<f32> {
    let containing_width = containing.width;
    let fits = containing_width.is_none()
        && known.width.is_none()
        && matches!(avail.width, AvailableSpace::Definite(_));
    let Some(boundary) = ctx else {
        return Size::ZERO;
    };
    let containing = Size {
        height: containing.height.filter(|_| !boundary.is_no_share.get()),
        ..containing
    };
    if let BoundaryContent::Natural(size, least) = &boundary.content {
        return Size {
            width: known.width.unwrap_or(match avail.width {
                AvailableSpace::MinContent => *least,
                _ => size.width,
            }),
            height: known.height.unwrap_or(size.height),
        };
    }
    // How wide does what is around the leaf get? As wide as its content, or its
    // lines. (A player of a percentage takes the room.)
    // (Its own height may be so much of the one around it.)
    let answer = with_containing_block_height(containing.height, || {
        match (&boundary.content, avail.width) {
            (
                BoundaryContent::InlineRun {
                    children, indent, ..
                },
                AvailableSpace::Definite(room),
            ) if fits => {
                // (As how wide a share of a height makes it isn't known here.)
                let takes_all = |child: &StyledNode| {
                    is_or_holds_a_player(child) || super::inline::is_wide_by_a_share(child)
                };
                Some(match children.iter().any(takes_all) {
                    true => room,
                    false => {
                        let indent = indent_px(indent, room);
                        let widest = max_content_width_of_lines(children, indent);
                        let least = super::min_content::lines_min(children, indent, 0.0);
                        widest.min(room).max(least)
                    }
                })
            }
            (BoundaryContent::Node(node), AvailableSpace::Definite(room))
                if fits
                    && (fills_a_block(boundary)
                        || has_percent(node, "width") && !super::inline::is_replaced(node)
                        || super::has_content_keyword_width(node) && has_percent_limits(node)) =>
            {
                boundary.fitted_width(room, containing, known.height)
            }
            _ => None,
        }
    });
    let _measure_start = std::time::Instant::now();
    let parent_width = match avail.width {
        // taffy gives a leaf the space for its BORDER box — the leaf's own
        // margins (set in `boundary_taffy_style`) are already subtracted.
        // The legacy layout below resolves and subtracts those margins
        // itself, so hand it the margin-box width; otherwise every boundary
        // leaf with side margins lost them twice (a `<body>` of inline
        // content was 768px in an 800px viewport; compat round 3 R2).
        AvailableSpace::Definite(w) => {
            if containing_width.is_some() {
                boundary.containing_width.set(containing_width);
            }
            // (How wide does it get in a box that fits its content? The width
            // of an earlier container says nothing about that.)
            if fits {
                boundary.containing_width.set(None);
            }
            // (A height that taffy made of what is in there is no percentage's
            // base.)
            if boundary.in_known_height && !boundary.forgets_height(containing.height) {
                boundary.containing_height.set(containing.height);
            }
            boundary.legacy_width(w, containing_width)
        }
        // Boundary leaves only see MaxContent / MinContent inside flex / grid
        // intrinsic-size probes, which the boundary path does not yet drive
        // (containers themselves still become boundaries in 4.3.1). Pick a
        // big-but-finite proxy for max-content and 0 for min-content so the
        // legacy block algorithm produces sensible widths in both extremes.
        AvailableSpace::MaxContent => MAX_CONTENT_PROXY,
        AvailableSpace::MinContent => 0.0,
    };
    let probe = !matches!(avail.width, AvailableSpace::Definite(_));
    // The leaf's own formatting context, whatever its box is: no float
    // reaches it from outside or leaves it (`floats_escape`).
    let (mut lb, _) = super::floats::with_context(|| {
        with_intrinsic_probe(probe, || {
            // A border-box width taffy already decided (a flex item it grew or
            // shrank) wins over the leaf's own `width` (compat round 6 3d).
            with_containing_block_height(containing.height, || {
                let known = match avail.width {
                    _ if answer.is_some() => answer,
                    AvailableSpace::Definite(width) if boundary.fits_in_column.get() => known
                        .width
                        .or_else(|| boundary.fitted_width(width, containing, known.height)),
                    AvailableSpace::Definite(width) if boundary.takes_its_width() => {
                        Some(known.width.unwrap_or(width))
                    }
                    _ => known.width.filter(|_| !probe),
                };
                super::reuse::with_under(boundary.under, || {
                    boundary.layout_known(parent_width, known, containing_width, answer.is_some())
                })
            })
        })
    });
    if !matches!(avail.width, AvailableSpace::Definite(_))
        && probe_sizes_to_lines(&boundary.content)
    {
        // Intrinsic-size probe: an anonymous block's — or an auto-width
        // element's whose children are all inline — min/max-content width
        // is its widest line, not the 0 / 1e6 proxy it was packed against.
        // Reporting the proxy made every such flex item's basis 1e6 px:
        // shrinking split the row evenly instead of by content, and with
        // `flex-shrink: 0` the item stayed 1e6 px wide (compat round 3
        // fuzzer). Other boundary shapes (tables, floats …) still report
        // what the legacy layout gave.
        // The lines' span, not their right edge: `text-align: center` /
        // `right` puts them in the middle / at the end of the proxy width.
        // Each float has a line of its own.
        let span = || {
            let (left, right) = lb
                .children
                .iter()
                .filter(|child| !is_out_of_flow_box(child))
                .map(outer_rect)
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), outer| {
                    (l.min(outer.x), r.max(outer.x + outer.width))
                });
            (right - left).max(0.0)
        };
        let max_content = matches!(avail.width, AvailableSpace::MaxContent);
        // A percentage height in a leaf is of the leaf's own, in a run of its
        // container's.
        let own_height =
            with_containing_block_height(containing.height, || match &boundary.content {
                BoundaryContent::Node(node) => super::definite_height(node),
                _ => containing.height,
            });
        // A line's max-content isn't the span: the probe's boxes keep the
        // white space that collapses away at its ends, and show no line that
        // ends inside an inline element. A flex or grid container has items,
        // no lines: its gaps count and the white space between them doesn't.
        let lines = |children: &[StyledNode], indent: f32| {
            with_containing_block_height(own_height, || {
                max_content_width_of_lines(children, indent)
            })
        };
        let width = match &boundary.content {
            BoundaryContent::Node(node) if max_content => match display_value(node) {
                Display::Flex | Display::Grid => shrink_to_fit_probe(node, containing.height),
                _ => lines(&node.children, text_indent(node, 0.0)),
            },
            BoundaryContent::InlineRun {
                children, indent, ..
            } if max_content => lines(children, indent_px(indent, 0.0)),
            _ => span(),
        };
        // Taffy adds what an item answers here to a container's width before
        // it clamps the item, where that is as wide as its content or the
        // item doesn't shrink. The others share the room of their row from
        // this width, whatever their limits: css-flexbox §9.2. (Not from a
        // `min-width` in any row.)
        let shares = |node| {
            boundary.row_item.get()
                && !boundary.in_fitted_row.get()
                && super::flex::flex_shrink(node) > 0.0
        };
        let width = match &boundary.content {
            BoundaryContent::Node(node) if max_content && !shares(node) => {
                let within = with_intrinsic_probe(true, || super::clamp_width(node, width, 0.0));
                if boundary.flex_item.get() {
                    within.min(width)
                } else {
                    within
                }
            }
            _ => width,
        };
        lb.dimensions.content.width = width;
    } else if matches!(avail.width, AvailableSpace::MaxContent)
        && lb.dimensions.content.width >= MAX_CONTENT_PROXY / 2.0
        && let BoundaryContent::Node(node) = &boundary.content
    {
        // Any other leaf whose width came back filled to the proxy (an
        // auto-width block, flex, grid or table container) would report the
        // proxy as its max-content size — a non-shrinking flex item was then
        // 1e6px wide, nested ones summed past 1e7 (layout fuzzer seed 26412,
        // step 5f). Its shrink-to-fit content width instead (the measure
        // floats use, 3d); a real size below half the proxy is kept.
        lb.dimensions.content.width = shrink_to_fit_probe(node, containing.height);
    }
    let outer = outer_rect(&lb);
    // Not `outer` less its margins: an `auto` one takes what is left of the
    // probe's 1e6, and that much rounds the width off.
    let border_box = border_box_width(&lb).max(0.0);
    let margin_h = lb.dimensions.margin.top + lb.dimensions.margin.bottom;
    // (Not one of a probe, though it may be as wide as the leaf gets: what is
    // in it stands where 0 or 1e6 px put it.)
    // (Nor one that didn't know the height that its percentages are of.)
    let is_last = !probe && answer.is_none() && !boundary.forgets_height(containing.height);
    *boundary.cached.borrow_mut() = is_last.then_some(lb);
    let spent = _measure_start.elapsed().as_nanos() as u64;
    MEASURE_CALLS.with(|c| c.set(c.get() + 1));
    MEASURE_NANOS.with(|n| n.set(n.get() + spent));
    super::reuse::note(boundary.reuse_leaf, spent);
    // Return the BORDER-box size; taffy applies the leaf's own margin (set in
    // `boundary_taffy_style`) on top so block-flow margin collapse with native
    // siblings still works.
    let mut width = answer.unwrap_or(border_box);
    if matches!(avail.width, AvailableSpace::MaxContent) {
        width = boundary.with_percent_edges(width);
    }
    if matches!(avail.width, AvailableSpace::MinContent) {
        width = match boundary.own_width() {
            // It gets no narrower than what it says it is.
            _ if boundary.is_max_content() => boundary.own_max_content(containing.height),
            Some(own) => boundary.min_width().min(own),
            // The probe has pictures at a width that a percentage limits.
            None if boundary.min_width_is_known() => boundary.min_width(),
            None => width.max(boundary.min_width()),
        };
    }
    // Its height and ratio say how wide it is, not what is in it.
    if probe
        && let BoundaryContent::Node(node) = &boundary.content
        && let Some(own) = super::min_content::ratio_border_box(node)
    {
        width = own;
    }
    if probe && boundary.in_grid {
        // Up to a 64th of a pixel: taffy grows a grid's columns from their
        // least width to their largest by the difference, and stops before
        // the last one when a sum of the two came out a rounding short.
        width = (width / super::GRID_STEP).ceil() * super::GRID_STEP;
    }
    Size {
        width,
        height: (outer.height - margin_h).max(0.0),
    }
}

/// Whether the legacy layout makes the leaf as wide as its container.
fn fills_a_block(boundary: &NodeBoundary) -> bool {
    boundary.fills(|leaf| {
        !super::table::is_table_container(leaf) && !super::block::wants_its_width(leaf)
    })
}

/// Whether a px margin makes `node` wider than its container. (Taffy fits a
/// row that wraps into that room, which a `max-width: 100%` leaves out.)
fn has_negative_margins(node: &StyledNode) -> bool {
    let margin = edge_sizes(node, "margin", 0.0);
    margin.left < 0.0 || margin.right < 0.0
}

/// An inline run's `text-indent` in a container `width` wide.
fn indent_px(indent: &Option<Value>, width: f32) -> f32 {
    indent
        .as_ref()
        .and_then(super::properties::length_like_of)
        .map_or(0.0, |length| length.resolve(width))
}

/// The width a boundary leaf is laid out at for taffy's max-content probe:
/// big but finite (0 stands in for min-content).
const MAX_CONTENT_PROXY: f32 = 1.0e6;

/// `node`'s max-content width as the legacy layouts measure it, in a container
/// `containing_height` tall. (The leaf's own layout knows no height for it
/// where it says none, so neither do the percentages in it.)
fn shrink_to_fit_probe(node: &StyledNode, containing_height: Option<f32>) -> f32 {
    let own = with_containing_block_height(containing_height, || super::definite_height(node));
    with_containing_block_height(own.and(containing_height), || {
        with_intrinsic_probe(true, || {
            inline_block_shrink_to_fit_width(node, MAX_CONTENT_PROXY)
        })
    })
}

/// Whether an intrinsic-size probe of this boundary should measure its laid
/// out lines instead of trusting the proxy width (see `measure_boundary`).
fn probe_sizes_to_lines(content: &BoundaryContent) -> bool {
    match content {
        BoundaryContent::InlineRun { .. } => true,
        BoundaryContent::Natural(..) => false,
        BoundaryContent::Node(node) => {
            // A `%` width is `auto` in the probe (5f), so lines decide.
            uses_inline_flow(node)
                && length_like(node, "width").is_none_or(|width| width.has_percent())
        }
    }
}

/// The taffy children of a native container, in document order. A block
/// container groups consecutive inline-level children into anonymous-block
/// runs (see [`group_block_children`]); flex and grid containers blockify
/// every child into its own item, so each stays `Single`. `build_taffy_node`
/// and `walk` must agree on this list — it pairs taffy ids with styled nodes.
fn native_child_slots(node: &StyledNode) -> Vec<BlockChild> {
    if matches!(display_value(node), Display::Flex | Display::Grid) {
        node.children
            .iter()
            .enumerate()
            .filter(|(_, child)| !is_display_none(child) && !is_layout_whitespace_text(child))
            .map(|(i, _)| BlockChild::Single(i))
            .collect()
    } else {
        group_block_children(&node.children)
    }
}

thread_local! {
    /// The items of rows with `width: 100%` or `max-width: 100%`, inner ones
    /// first, and the least width they were given. That is no more than the
    /// container is wide (css-flexbox §4.5), which only the layout knows
    /// ([`hold_by_container`]).
    static HELD_BY_CONTAINER: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
    /// What [`fix_fitted_widths`] looks at in the tree being built.
    static FITTED: RefCell<Fitted> = RefCell::default();
}

/// An item of [`HELD_BY_CONTAINER`]. `limits` is what it says of its width,
/// where it was made just as wide as its px `max-width`: a narrower container
/// holds it narrower than that.
struct Held {
    id: NodeId,
    least: f32,
    limits: Option<(Dimension, LengthPercentageAuto, Dimension, f32, f32)>,
    /// One of a column that is as wide as its content, up to the room there
    /// is: held where it came out wider than that.
    fits: bool,
    /// What it is at most as wide as: so many px and this share of its
    /// container (its `%` padding; a button's `%` width and the edges around).
    widest: Option<(f32, f32)>,
    /// The share of its container that it is at most (its `max-width`).
    share: Option<f32>,
    /// Whether it is yet to get that least width ([`give_least_widths`]).
    waits: bool,
}

impl Held {
    /// How wide its border box may be. `None` in no container.
    fn room(&self, tree: &TaffyTree<NodeBoundary>) -> Option<f32> {
        let container = container_width(tree, self.id)?;
        if !self.fits {
            let (px, share) = self.widest.unwrap_or((0.0, 1.0));
            return Some(px + share * container);
        }
        let edges = match tree.style(self.id).ok()?.box_sizing {
            BoxSizing::BorderBox => 0.0,
            BoxSizing::ContentBox => side_edges(tree.layout(self.id).ok()?),
        };
        let mut room = container - side_margins(tree, self.id);
        if let Some((px, share)) = self.widest {
            room = room.min(px + share * container + edges);
        }
        if let Some(share) = self.share {
            room = room.min(share * container + edges);
        }
        Some(room)
    }
}

/// Gives those of `held` that wait for it their least width. Taffy counts that
/// for how wide the row around is where it looks at what is in there, and it is
/// nothing there (CSS Sizing 3 §5.2.2): one in such a row stays without.
fn give_least_widths(tree: &mut TaffyTree<NodeBoundary>, held: &mut Vec<Held>, fitted: &Fitted) {
    let mut known = std::collections::HashMap::new();
    held.retain_mut(|item| {
        if !std::mem::take(&mut item.waits) {
            return true;
        }
        let row = tree.parent(item.id);
        if !row.is_some_and(|row| ignores_its_content(tree, row, fitted, &mut known)) {
            return false;
        }
        let Ok(mut style) = tree.style(item.id).cloned() else {
            return false;
        };
        // (Taffy adds the edges of a content box.)
        let outside = match (style.box_sizing, item.widest) {
            (BoxSizing::ContentBox, Some((px, _))) => px,
            _ => 0.0,
        };
        style.min_size.width = LengthPercentageAuto::length(item.least - outside);
        let has_limit = item.widest.is_some_and(|(_, share)| share.is_finite());
        tree.set_style(item.id, style).is_ok() && has_limit
    });
}

/// Whether how wide the box `id` is doesn't come from what is in it.
fn ignores_its_content(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    fitted: &Fitted,
    known: &mut std::collections::HashMap<NodeId, bool>,
) -> bool {
    let mut seen = Vec::new();
    let mut below = id;
    let answer = loop {
        if let Some(answer) = known.get(&below) {
            break *answer;
        }
        seen.push(below);
        let (Some(above), Ok(own)) = (tree.parent(below), tree.style(below)) else {
            break true;
        };
        let Ok(around) = tree.style(above) else {
            break false;
        };
        let says_width = !own.size.width.is_auto();
        let is_row = shares_its_width(tree, above);
        // (An item of a row says what it starts from and its least width.)
        let is_item = around.display == Display::Flex
            && !own.min_size.width.is_auto()
            && (says_width || !own.flex_basis.is_auto());
        if fitted.containers.contains(&below) && !says_width || is_row && !is_item {
            break false;
        }
        if !is_row && own.size.width.into_option().is_some() {
            break true;
        }
        below = above;
    };
    known.extend(seen.into_iter().map(|id| (id, answer)));
    answer
}

/// The side padding and borders of `layout`.
fn side_edges(layout: &taffy::Layout) -> f32 {
    layout.padding.horizontal_axis_sum() + layout.border.horizontal_axis_sum()
}

/// How wide the container of `id` is: the grid's columns that it is in, or
/// the content box around it.
fn container_width(tree: &TaffyTree<NodeBoundary>, id: NodeId) -> Option<f32> {
    let above = tree.parent(id)?;
    if let taffy::DetailedLayoutInfo::Grid(grid) = tree.detailed_layout_info(above) {
        let index = tree.children(above).ok()?.iter().position(|it| *it == id)?;
        return grid.item_grid_area(index).map(|(_, size)| size.width);
    }
    let (style, layout) = (tree.style(above).ok()?, tree.layout(above).ok()?);
    let missing = missing_edges(tree, above, style, layout);
    Some((layout.content_box_width() - missing).max(0.0))
}

/// What the side padding of `id` is more than its `layout` says: a percentage
/// is 0 there where taffy didn't know what of (in a grid's item beside an
/// `auto` margin).
fn missing_edges(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    style: &Style,
    layout: &taffy::Layout,
) -> f32 {
    let sides = [
        (style.padding.left.into_raw(), layout.padding.left),
        (style.padding.right.into_raw(), layout.padding.right),
    ];
    missing_shares(tree, id, sides)
}

/// What percentages of the container's width in `sides` of `id` are more than
/// the px beside them.
fn missing_shares(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    sides: [(taffy::CompactLength, f32); 2],
) -> f32 {
    let is_percent =
        |(raw, _): &(taffy::CompactLength, f32)| raw.tag() == taffy::CompactLength::PERCENT_TAG;
    if !sides.iter().any(is_percent) {
        return 0.0;
    }
    let width = container_width(tree, id).unwrap_or_default();
    let sides = sides.iter().filter(|it| is_percent(it));
    sides.map(|(raw, px)| raw.value() * width - px).sum()
}

/// The boxes of a taffy tree that [`fix_fitted_widths`] looks at.
#[derive(Default)]
struct Fitted {
    /// Those taffy lays out itself and makes as wide as their content.
    containers: std::collections::HashSet<NodeId>,
    /// Those that say a percentage of their container's width, or have one in
    /// them that taffy doesn't see, or wrap what is in them: how tall they are
    /// depends on it.
    percents: Vec<NodeId>,
    /// Those with a part that is so much of their width, and how wide they
    /// are where they have room for that ([`widen_to_content`]).
    wanted: Vec<(NodeId, Wants)>,
    /// Those that are yet to fill their room ([`Wants::Room`]).
    rooms: std::collections::HashSet<NodeId>,
}

/// How wide the border box of one of [`Fitted::wanted`] is where it has room.
/// (For a content box: its content.)
#[derive(Clone, Copy)]
enum Wants {
    Px(f32),
    /// What a column in a container of this height needs, measured once it is
    /// known to be narrower than its room; and [`room_for_lines`].
    Column(Option<f32>, f32),
    /// All the room there is, once the others have theirs ([`fill_the_room`]).
    Room,
    /// What something in it with a ratio and a percentage of its height needs,
    /// and no less than this. And whether it [`IS_TALL`].
    Height(f32, bool),
}

/// The styled nodes of a tree by what they are in it, each parent's children
/// found once.
struct StyledNodes<'a>(std::collections::HashMap<NodeId, Option<&'a StyledNode>>);

impl<'a> StyledNodes<'a> {
    fn of(root: NodeId, node: &'a StyledNode) -> Self {
        Self([(root, Some(node))].into())
    }

    fn get(&mut self, tree: &TaffyTree<NodeBoundary>, id: NodeId) -> Option<&'a StyledNode> {
        let mut path = Vec::new();
        let mut below = id;
        while !self.0.contains_key(&below) {
            below = tree.parent(below)?;
            path.push(below);
        }
        for above in path.into_iter().rev() {
            let node = self.0.get(&above).copied().flatten()?;
            let ids = tree.children(above).ok()?;
            for (id, slot) in ids.into_iter().zip(native_child_slots(node)) {
                let child = match slot {
                    BlockChild::Single(child) => node.children.get(child),
                    _ => None,
                };
                self.0.insert(id, child);
            }
        }
        self.0.get(&id).copied().flatten()
    }
}

/// The side margins of `id`, those that share out what is left not counted.
fn side_margins(tree: &TaffyTree<NodeBoundary>, id: NodeId) -> f32 {
    let (Ok(layout), Ok(style)) = (tree.layout(id), tree.style(id)) else {
        return 0.0;
    };
    let px = |says: LengthPercentageAuto, px: f32| if says.is_auto() { 0.0 } else { px };
    let sides = [
        (style.margin.left.into_raw(), layout.margin.left),
        (style.margin.right.into_raw(), layout.margin.right),
    ];
    px(style.margin.left, layout.margin.left)
        + px(style.margin.right, layout.margin.right)
        + missing_shares(tree, id, sides)
}

/// Whether taffy's `style` has a percentage of its container's width in it.
fn says_a_percentage(style: &Style) -> bool {
    let is_percent = |raw: taffy::CompactLength| raw.tag() == taffy::CompactLength::PERCENT_TAG;
    is_percent(style.size.width.into_raw())
        || is_percent(style.max_size.width.into_raw())
        || is_percent(style.min_size.width.into_raw())
        || is_percent(style.flex_basis.into_raw())
        || is_percent(style.margin.left.into_raw())
        || is_percent(style.margin.right.into_raw())
        || is_percent(style.padding.left.into_raw())
        || is_percent(style.padding.right.into_raw())
}

/// The style of the grid `id` with the columns that the layout gave it, in
/// px. `None` where that isn't the same grid.
fn with_px_columns(tree: &TaffyTree<NodeBoundary>, id: NodeId) -> Option<Style> {
    let taffy::DetailedLayoutInfo::Grid(grid) = tree.detailed_layout_info(id) else {
        return None;
    };
    let columns = &grid.columns;
    let explicit = usize::from(columns.explicit_tracks);
    if columns.negative_implicit_tracks > 0
        || !columns.collapsed_tracks.is_empty()
        || columns.positions.len() < explicit
    {
        return None;
    }
    let width = |at: &Line<f32>| (at.end - at.start).max(0.0);
    let (own, more) = columns.positions.split_at(explicit);
    let mut style = tree.style(id).ok()?.clone();
    let own = own.iter().map(width);
    style.grid_template_columns = own.map(taffy::prelude::length).collect();
    if !more.is_empty() {
        style.grid_auto_columns = more.iter().map(width).map(taffy::prelude::length).collect();
    }
    Some(style)
}

/// Whether one of `boxes` is around `id`.
fn is_inside(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    boxes: &std::collections::HashSet<NodeId>,
) -> bool {
    std::iter::successors(tree.parent(id), |above| tree.parent(*above))
        .any(|above| boxes.contains(&above))
}

fn is_grid(tree: &TaffyTree<NodeBoundary>, id: NodeId) -> bool {
    tree.style(id).is_ok_and(|it| it.display == Display::Grid)
}

/// How wide the content of `id` may get: a `fitted` box is as wide as its
/// content, up to its container and its own limits. (No item of a row gets
/// wider with what is in it.)
fn widest_content(tree: &TaffyTree<NodeBoundary>, id: NodeId, fitted: &Fitted) -> Option<f32> {
    let mut inside = Vec::new();
    let mut outer = id;
    let mut width = loop {
        let above = tree.parent(outer);
        match above.filter(|_| fitted.containers.contains(&outer)) {
            Some(above) if is_grid(tree, above) => {
                inside.push(outer);
                break container_width(tree, outer)?;
            }
            Some(above) if !shares_its_width(tree, above) => {
                inside.push(outer);
                outer = above;
            }
            _ => break tree.layout(outer).ok()?.content_box_width(),
        }
    };
    for id in inside.into_iter().rev() {
        let (style, layout) = (tree.style(id).ok()?, tree.layout(id).ok()?);
        // (A percentage is 0 where taffy didn't know what of.)
        let missing = |says: LengthPercentage, px: f32| match says.into_raw() {
            raw if raw.tag() == taffy::CompactLength::PERCENT_TAG => raw.value() * width - px,
            _ => 0.0,
        };
        let edges = side_edges(layout)
            + missing(style.padding.left, layout.padding.left)
            + missing(style.padding.right, layout.padding.right);
        let mut room = width - side_margins(tree, id) - edges;
        for limit in [style.size.width.into_raw(), style.max_size.width.into_raw()] {
            let limit = match limit.tag() {
                taffy::CompactLength::LENGTH_TAG => limit.value(),
                taffy::CompactLength::PERCENT_TAG => limit.value() * width,
                _ => continue,
            };
            room = room.min(match style.box_sizing {
                BoxSizing::BorderBox => limit - edges,
                BoxSizing::ContentBox => limit,
            });
        }
        width = room.max(0.0);
    }
    Some(width)
}

/// Gives the outermost of `wanted` the width they want that came out narrower
/// than that and than their room: a box as wide as a part of it is narrower
/// again. `false` where none did.
fn widen_to_content(
    tree: &mut TaffyTree<NodeBoundary>,
    wanted: &mut Vec<(NodeId, Wants)>,
    held: &[Held],
    fitted: &Fitted,
    nodes: &mut StyledNodes,
) -> bool {
    let mut widened = Vec::new();
    // Those that are up to a share of their container, and how wide that is:
    // once the others are.
    let mut by_container = Vec::new();
    let mut filling = Vec::new();
    // (One in a box that gets narrower yet has less room than it seems.)
    let too_wide: std::collections::HashSet<_> = match wanted.is_empty() {
        true => return false,
        false => too_wide(tree, held).into_iter().collect(),
    };
    for (id, wants) in wanted.iter_mut() {
        let id = *id;
        if !too_wide.is_empty() && is_inside(tree, id, &too_wide) {
            continue;
        }
        let (Ok(own), Ok(mut style)) = (tree.layout(id), tree.style(id).cloned()) else {
            continue;
        };
        let Some(above) = tree.parent(id) else {
            continue;
        };
        let fills = matches!(wants, Wants::Room);
        let container = if fills || is_grid(tree, above) {
            container_width(tree, id)
        } else {
            widest_content(tree, above, fitted)
        };
        let Some(container) = container else {
            continue;
        };
        let edges = match style.box_sizing {
            BoxSizing::BorderBox => 0.0,
            BoxSizing::ContentBox => side_edges(own),
        };
        // (Percentage margins are nothing while its container looks for how
        // wide it is, css-sizing-3 §5.2.1.)
        let margins = [style.margin.left, style.margin.right].map(|it| it.into_raw());
        let is_percent = |it: &taffy::CompactLength| it.tag() == taffy::CompactLength::PERCENT_TAG;
        let share = margins.iter().filter(|it| is_percent(it));
        let share = share.map(|it| it.value()).sum::<f32>();
        let share = if fills { 0.0 } else { share };
        let margins = match share != 0.0 {
            true => side_margins(tree, id) - share * container_width(tree, id).unwrap_or_default(),
            false => side_margins(tree, id),
        };
        let beside = margins + edges;
        let max = style.max_size.width.into_raw();
        let is_column = matches!(wants, Wants::Column(..));
        let wants = match *wants {
            Wants::Px(wants) => wants,
            Wants::Room => container - beside,
            Wants::Height(least, is_tall) => {
                let Some(node) = nodes.get(tree, id) else {
                    continue;
                };
                let width = width_by_height(node, own, container, is_tall);
                // (All the room, where nothing says how tall it is.)
                let width =
                    width.map_or(container - beside, |width| width + side_edges(own) - edges);
                // (That has its limits in it.)
                if max.tag() == taffy::CompactLength::LENGTH_TAG && width > max.value() {
                    style.max_size.width = LengthPercentageAuto::length(width);
                }
                width.max(least)
            }
            Wants::Column(height, room) => {
                let Some(node) = nodes.get(tree, id) else {
                    continue;
                };
                let edges = side_edges(own) - edges;
                let mut widest = shrink_to_fit_probe(node, height) + edges + room;
                if max.tag() == taffy::CompactLength::LENGTH_TAG {
                    widest = widest.min(max.value());
                }
                *wants = Wants::Px(widest);
                widest
            }
        };
        // A column may have got its room for a picture that is so much of it. (How
        // wide a share of its height makes it isn't in what it wants.)
        let narrows = is_column
            && own.size.width - edges > wants + 0.5
            && nodes.get(tree, id).is_some_and(|node| {
                let mut children = node.children.iter();
                !children.any(super::inline::is_wide_by_a_share)
            });
        let mut width = wants.min(container - beside);
        let is_share = max.tag() == taffy::CompactLength::PERCENT_TAG || share != 0.0;
        let mut around = container;
        if fills {
            width = match max.tag() {
                taffy::CompactLength::LENGTH_TAG => width.min(max.value()),
                taffy::CompactLength::PERCENT_TAG => width.min(max.value() * container),
                _ => width,
            };
        } else if is_share {
            // (That counts what is in it without the limit.)
            around = container_width(tree, id)
                .unwrap_or_default()
                .max(container.min(wants + beside));
            width = width.min(around * (1.0 - share) - beside);
            if max.tag() == taffy::CompactLength::PERCENT_TAG {
                width = width.min(max.value() * around);
            }
        }
        // (Its style may have lost its limit to a minimum.)
        if let Some(node) = nodes.get(tree, id)
            && let Some(limit) = length_like(node, "max-width")
            && (fills || !limit.has_percent())
        {
            // (A leaf of a content box is a border box to taffy.)
            let beside = match style.box_sizing {
                BoxSizing::BorderBox => content_box_extra(node),
                BoxSizing::ContentBox => 0.0,
            };
            width = width.min(limit.resolve(container) + beside);
        }
        // (One that fills its room says so in any case: what is in it may be so
        // much of that.)
        if fills || narrows || own.size.width - edges + 0.5 < width {
            style.size.width = Dimension::length(width);
            if fills {
                filling.push((id, style));
            } else if is_share {
                by_container.push((id, style, above, around));
            } else {
                widened.push((id, style));
            }
        }
    }
    if widened.is_empty() {
        // (The widest one is the last to say how wide a container is.)
        by_container.sort_by(|a, b| a.3.total_cmp(&b.3));
        for (id, style, above, around) in by_container {
            // The container is no narrower for it.
            if fitted.containers.contains(&above)
                && !tree
                    .parent(above)
                    .is_none_or(|it| shares_its_width(tree, it))
                && !is_grid(tree, above)
                && let (Ok(layout), Ok(style)) = (tree.layout(above), tree.style(above))
                && style.size.width.is_auto()
            {
                let mut style = style.clone();
                style.size.width = Dimension::length(match style.box_sizing {
                    BoxSizing::BorderBox => around + side_edges(layout),
                    BoxSizing::ContentBox => around,
                });
                widened.push((above, style));
            }
            widened.push((id, style));
        }
    }
    if widened.is_empty() {
        widened = filling;
    }
    let ids: std::collections::HashSet<_> = widened.iter().map(|(id, _)| *id).collect();
    widened.retain(|(id, _)| !is_inside(tree, *id, &ids));
    let ids: std::collections::HashSet<_> = widened.iter().map(|(id, _)| *id).collect();
    wanted.retain(|(id, _)| !ids.contains(id));
    keep_shares(tree, widened.iter().map(|(id, _)| *id), fitted, false);
    let mut changed = false;
    for (id, style) in widened {
        changed |= tree.set_style(id, style).is_ok();
    }
    changed
}

/// Whether `id` is a row or a grid: how wide its items are is up to all of
/// them.
fn shares_its_width(tree: &TaffyTree<NodeBoundary>, id: NodeId) -> bool {
    tree.style(id).is_ok_and(|style| match style.display {
        Display::Flex => matches!(
            style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        ),
        other => other == Display::Grid,
    })
}

/// Says the widths in px that the layout gave the items of the rows, and the
/// columns of the grids, around `boxes`: they share their room by what is in
/// them, which is as wide as that already. So are the `fitted` ones among and
/// around those, which don't count the `%` margins in them. `keeps_all`: all
/// the fitted ones around `boxes`, which get narrower.
fn keep_shares(
    tree: &mut TaffyTree<NodeBoundary>,
    boxes: impl Iterator<Item = NodeId>,
    fitted: &Fitted,
    keeps_all: bool,
) {
    let mut seen = std::collections::HashSet::new();
    let mut shared = Vec::new();
    let mut from: Vec<NodeId> = boxes.collect();
    for mut below in from.iter().copied().filter(|_| !keeps_all) {
        while let Some(id) = tree.parent(below).filter(|id| seen.insert(*id)) {
            if shares_its_width(tree, id) {
                shared.push(id);
                break;
            }
            below = id;
        }
    }
    let mut kept = shared.clone();
    if !keeps_all {
        from.clone_from(&shared);
    }
    for mut below in from {
        while let Some(id) = tree.parent(below).filter(|id| seen.insert(*id)) {
            if shares_its_width(tree, id) {
                shared.push(id);
            }
            kept.push(id);
            below = id;
        }
    }
    let mut pinned = Vec::new();
    for id in shared {
        let Ok(container) = tree.style(id) else {
            continue;
        };
        if container.display == Display::Grid {
            pinned.extend(with_px_columns(tree, id).map(|style| (id, style)));
            continue;
        }
        let wraps = container.flex_wrap != FlexWrap::NoWrap;
        for item in tree.children(id).unwrap_or_default() {
            let (Ok(layout), Ok(mut style)) = (tree.layout(item), tree.style(item).cloned()) else {
                continue;
            };
            style.flex_basis = Dimension::length(width_of(&style, layout));
            if wraps {
                // A line that is just full doesn't wrap for a rounding. (Not
                // less for the item: what is in it may be just as full.)
                let margin = &mut style.margin;
                if !margin.right.is_auto() {
                    margin.right = LengthPercentageAuto::length(layout.margin.right - 0.002);
                } else if !margin.left.is_auto() {
                    margin.left = LengthPercentageAuto::length(layout.margin.left - 0.002);
                }
            }
            (style.flex_grow, style.flex_shrink) = (0.0, 0.0);
            pinned.push((item, style));
        }
    }
    for (id, style) in pinned {
        let _ = tree.set_style(id, style);
    }
    for id in kept.iter().filter(|id| fitted.containers.contains(id)) {
        let (Ok(layout), Ok(mut style)) = (tree.layout(*id), tree.style(*id).cloned()) else {
            continue;
        };
        style.size.width = Dimension::length(width_of(&style, layout));
        let _ = tree.set_style(*id, style);
    }
}

/// The content width of `node`, laid out as `own`, that a share of its height
/// makes ([`Wants::Height`]).
fn width_by_height(
    node: &StyledNode,
    own: &taffy::Layout,
    container: f32,
    is_tall: bool,
) -> Option<f32> {
    let tall = Tall::is(is_tall);
    let (padding, border) = (own.padding, own.border);
    let vertical = padding.top + padding.bottom + border.top + border.bottom;
    let height = own.size.height - vertical;
    with_containing_block_height(Some(height), || {
        super::inline::width_at_its_height(node, container, height, tall)
    })
}

/// Makes those that got their width from their height narrower where they are
/// lower now: something beside them got more lines. `false` where none is.
fn narrow_by_height(
    tree: &mut TaffyTree<NodeBoundary>,
    by_height: &[(NodeId, f32, bool)],
    nodes: &mut StyledNodes,
) -> bool {
    let mut changed = false;
    for &(id, least, is_tall) in by_height {
        let (Ok(own), Ok(mut style)) = (tree.layout(id), tree.style(id).cloned()) else {
            continue;
        };
        let (Some(node), Some(container)) = (nodes.get(tree, id), container_width(tree, id)) else {
            continue;
        };
        let width = width_by_height(node, own, container, is_tall);
        let edges = match style.box_sizing {
            BoxSizing::BorderBox => side_edges(own),
            BoxSizing::ContentBox => 0.0,
        };
        let width = width.map(|width| (width + edges).max(least));
        if let Some(width) = width.filter(|width| *width + 0.5 < width_of(&style, own)) {
            style.size.width = Dimension::length(width);
            changed |= tree.set_style(id, style).is_ok();
        }
    }
    changed
}

/// The width of `layout` as `style` says one.
fn width_of(style: &Style, layout: &taffy::Layout) -> f32 {
    match style.box_sizing {
        BoxSizing::BorderBox => layout.size.width,
        BoxSizing::ContentBox => layout.content_box_width(),
    }
}

/// Says the widths that the layout gave the `fitted` boxes, in px, where a
/// percentage is in them or something wraps, or they stick out. Taffy finds out how tall such a box is before it
/// knows how wide: a percentage is nothing then and a text that wraps in it
/// one line, so what follows the box would lie on it. `false` where none is.
fn fix_fitted_widths(
    tree: &mut TaffyTree<NodeBoundary>,
    fitted: &Fitted,
    rooms: &[(NodeId, Wants)],
) -> bool {
    let width_tag = |id: NodeId| {
        tree.style(id)
            .map(|style| style.size.width.into_raw().tag())
            .ok()
    };
    let has_px = |id: NodeId| width_tag(id) == Some(taffy::CompactLength::LENGTH_TAG);
    // (One that is so much of its container came out as much of what that was
    // before it had a width. It follows once that has one.)
    let is_share = |id: NodeId| width_tag(id) == Some(taffy::CompactLength::PERCENT_TAG);
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for id in &fitted.percents {
        let mut above = tree.parent(*id);
        while let Some(id) = above.filter(|id| !has_px(*id) && seen.insert(*id)) {
            if fitted.containers.contains(&id) && !is_share(id) {
                found.push(id);
            }
            above = tree.parent(id);
        }
    }
    // (So is one that is wider than its room: a text beside what made it so was
    // no wider than the room then.)
    let sticks_out = |id: NodeId| {
        let room = container_width(tree, id);
        let own = tree.layout(id).map_or(0.0, |own| own.size.width);
        room.is_some_and(|room| own > room + 0.5)
    };
    let wide = fitted.containers.iter().copied();
    let mut wide: Vec<NodeId> = wide
        .filter(|id| !has_px(*id) && !is_share(*id) && !seen.contains(id) && sticks_out(*id))
        .collect();
    // (One in another one may fit once that is as wide as it says.)
    let done: std::collections::HashSet<_> = found.iter().chain(&wide).copied().collect();
    wide.retain(|id| !is_inside(tree, *id, &done));
    wide.sort_unstable_by_key(|id| u64::from(*id));
    found.extend(wide);
    // One that is a share of one that gets its width now, or has a margin or a
    // padding that is, came out as wide as that was before, and so did what is in
    // it: its turn is the next.
    let is_part = |id: NodeId| tree.style(id).is_ok_and(says_a_percentage);
    if !rooms.is_empty() {
        // (So do those that fill a room, and what is in them: they get it next.)
        let rooms: std::collections::HashSet<_> = rooms.iter().map(|(id, _)| *id).collect();
        found.retain(|id| !rooms.contains(id) && !is_inside(tree, *id, &rooms));
    }
    let all: std::collections::HashSet<_> = found.iter().copied().collect();
    found.retain(|id| {
        let mut in_part = is_part(*id);
        !std::iter::successors(tree.parent(*id), |above| tree.parent(*above)).any(|above| {
            let waits = in_part && all.contains(&above);
            in_part |= is_part(above);
            waits || in_part && all.contains(&above)
        })
    });
    keep_shares(tree, found.iter().copied(), fitted, false);
    let mut changed = false;
    for id in found {
        let (Ok(layout), Ok(mut style)) = (tree.layout(id), tree.style(id).cloned()) else {
            continue;
        };
        let width = width_of(&style, layout);
        style.size.width = Dimension::length(width);
        changed |= tree.set_style(id, style).is_ok();
    }
    changed
}

/// Those of `held` that came out wider than their room.
fn too_wide(tree: &TaffyTree<NodeBoundary>, held: &[Held]) -> Vec<NodeId> {
    held.iter()
        .filter(|item| {
            item.room(tree).is_some_and(|room| {
                let room = room + 0.01;
                match item.fits {
                    false => item.least > room,
                    true => tree.layout(item.id).is_ok_and(|own| {
                        // (The least width of a content box leaves its edges
                        // out.)
                        let is_content_box = tree
                            .style(item.id)
                            .is_ok_and(|style| style.box_sizing == BoxSizing::ContentBox);
                        let edges = if is_content_box { side_edges(own) } else { 0.0 };
                        own.size.width > room && own.size.width > item.least + edges + 0.01
                    }),
                }
            })
        })
        .map(|item| item.id)
        .collect()
}

/// What of those that need less room [`hold_by_container`] holds.
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    /// Those that a percentage holds.
    Shares,
    /// Those too that get so many px, where what is around them has its width.
    Settled,
    All,
}

/// Gives the outermost of `held` that need more than their container is wide
/// just that. `false` where none does.
/// Those that say a percentage for that are added to those of `fitted`.
fn hold_by_container(
    tree: &mut TaffyTree<NodeBoundary>,
    held: &mut Vec<Held>,
    fitted: &mut Fitted,
    which: Hold,
) -> bool {
    use std::collections::{HashMap, HashSet};
    let mut too_wide = too_wide(tree, held);
    if which == Hold::Settled {
        // (Those in one that is yet to fill its room, or is so much of what its
        // container was before, have less than it seems.)
        let is_settled = |id: NodeId| {
            let is_share = tree.style(id).is_ok_and(|style| {
                style.size.width.into_raw().tag() == taffy::CompactLength::PERCENT_TAG
            });
            let own = tree.layout(id).map_or(0.0, |own| own.size.width);
            !fitted.rooms.contains(&id)
                && !(is_share && container_width(tree, id).is_some_and(|room| own > room + 0.5))
        };
        too_wide.retain(|id| {
            std::iter::successors(tree.parent(*id), |above| tree.parent(*above)).all(is_settled)
        });
    }
    let ids: HashSet<NodeId> = too_wide.iter().copied().collect();
    let mut items = HashMap::new();
    for item in held.iter() {
        items.entry(item.id).or_insert(item);
    }
    // What is beside one that gets narrower gets wider, and what is in that.
    let beside: HashSet<NodeId> = too_wide
        .iter()
        .filter(|id| items.get(id).is_some_and(|item| !item.fits))
        .filter_map(|id| tree.parent(*id))
        .collect();
    let mut seen = HashSet::new();
    let mut done = HashSet::new();
    let mut changed = false;
    // Those that get so many px: what is around them would get narrower with
    // them, though they have all its room.
    let mut in_px = Vec::new();
    for id in &too_wide {
        if !seen.insert(*id) {
            continue;
        }
        // What is in another one may fit once that is narrower.
        let mut above = std::iter::successors(tree.parent(*id), |above| tree.parent(*above));
        if above.any(|above| {
            ids.contains(&above) || tree.parent(above).is_some_and(|row| beside.contains(&row))
        }) {
            continue;
        }
        let item = items.get(id);
        let limits = item.and_then(|item| item.limits);
        let fits = item.filter(|item| item.fits).map(|item| item.least);
        let room = item.and_then(|item| item.room(tree)).unwrap_or_default();
        let has_px = tree.style(*id).is_ok_and(|style| {
            style.max_size.width.into_raw().tag() == taffy::CompactLength::LENGTH_TAG
        });
        let is_all = item.is_some_and(|item| item.widest.is_none() && item.share.is_none())
            && !has_px
            && side_margins(tree, *id) == 0.0;
        let edges = tree.layout(*id).map_or(0.0, side_edges);
        // (All of the room is no width of a content box that has edges.)
        let is_all = is_all
            && tree.style(*id).is_ok_and(|style| {
                let paddings = [style.padding.left, style.padding.right].map(|it| it.into_raw());
                let in_px =
                    |it: &taffy::CompactLength| it.tag() == taffy::CompactLength::LENGTH_TAG;
                style.box_sizing == BoxSizing::BorderBox
                    || edges == 0.0 && paddings.iter().all(in_px)
            });
        if let Ok(mut style) = tree.style(*id).cloned() {
            if let Some((width, max, basis, grow, shrink)) = limits {
                (style.size.width, style.max_size.width) = (width, max);
                (style.flex_basis, style.flex_grow, style.flex_shrink) = (basis, grow, shrink);
            }
            match fits {
                Some(least) => {
                    style.min_size.width = LengthPercentageAuto::length(least);
                    style.max_size.width = match style.box_sizing {
                        _ if is_all => LengthPercentageAuto::percent(1.0),
                        BoxSizing::BorderBox => LengthPercentageAuto::length(room.max(0.0)),
                        BoxSizing::ContentBox => {
                            LengthPercentageAuto::length((room - edges).max(0.0))
                        }
                    };
                }
                None => {
                    style.min_size.width = match item.and_then(|item| item.widest) {
                        // (Taffy adds the edges of a content box.)
                        Some((_, share)) if style.box_sizing == BoxSizing::ContentBox => {
                            LengthPercentageAuto::percent(share)
                        }
                        Some(_) => LengthPercentageAuto::length(room.max(0.0)),
                        None => LengthPercentageAuto::percent(1.0),
                    };
                }
            }
            let container = container_width(tree, *id).unwrap_or_default();
            let full = item.and_then(|item| item.widest);
            let by_container = full.is_none_or(|(px, share)| room + 0.01 < px + share * container);
            if fits.is_some() && !is_all && by_container {
                in_px.push((*id, style));
                continue;
            }
            if says_a_percentage(&style) {
                fitted.percents.push(*id);
            }
            changed |= tree.set_style(*id, style).is_ok();
        }
        done.insert(*id);
    }
    if changed || which == Hold::Shares {
        held.retain(|item| !done.contains(&item.id));
        return changed;
    }
    keep_shares(tree, in_px.iter().map(|(id, _)| *id), fitted, true);
    for (id, style) in in_px {
        done.insert(id);
        if says_a_percentage(&style) {
            fitted.percents.push(id);
        }
        changed |= tree.set_style(id, style).is_ok();
    }
    held.retain(|item| !done.contains(&item.id));
    changed
}

thread_local! {
    /// Whether [`build_taffy_node`] is in a grid container.
    static IN_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the node that [`build_taffy_node`] is at is as wide as its
    /// content, up to the room there is ([`fits_its_content`]).
    static IS_FITTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether one around that node is.
    static IN_FITTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether its container gives that node a height to go by, too
    /// ([`gets_its_height`]).
    static IS_TALL: std::cell::Cell<Tall> = const { std::cell::Cell::new(Tall::No) };
}

/// Puts [`IN_GRID`], [`IS_FITTED`], [`IS_TALL`] and [`IN_FITTED`] back, also where
/// the tree is given up.
struct RestoreInGrid(bool, bool, Tall, bool);

impl Drop for RestoreInGrid {
    fn drop(&mut self) {
        IN_GRID.set(self.0);
        IS_FITTED.set(self.1);
        IS_TALL.set(self.2);
        IN_FITTED.set(self.3);
    }
}

/// Whether `node` is a grid that says how tall its rows are.
fn says_its_rows(node: &StyledNode) -> bool {
    super::grid::is_grid_container(node) && says_a_length(node, "grid-template-rows")
}

/// Whether `child` is as tall as its container `node`, which has a height, makes
/// it, for what is in it to go by (css-flexbox §9.8, css-grid §6.2).
fn gets_its_height(node: &StyledNode, child: &StyledNode) -> bool {
    if super::flex::is_column_flex(node) {
        return true;
    }
    let align = align_self_value(child).or_else(|| align_items_value(node));
    (super::flex::is_flex_container(node) || super::grid::is_grid_container(node))
        && align.is_none_or(AlignItems::is_stretch_or_normal)
        && !says_a_length(child, "height")
        && ["margin-top", "margin-bottom"]
            .iter()
            .all(|name| keyword(child.value(name)) != Some("auto"))
}

/// Whether the box of `node` is taller than the `height` it says.
fn has_a_taller_box(node: &StyledNode) -> bool {
    let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 1.0));
    !super::properties::is_border_box(node) && edges.iter().any(|it| it.top + it.bottom > 0.0)
}

/// Whether an item of a column is as wide as that, whatever is in it (and its
/// margins, also negative ones, count).
fn is_stretched(column: &StyledNode, child: &StyledNode) -> bool {
    let align = align_self_value(child).or_else(|| align_items_value(column));
    let is_auto = |name: &str| keyword(child.value(name)) == Some("auto");
    align.is_none_or(AlignItems::is_stretch_or_normal)
        && !is_auto("margin-left")
        && !is_auto("margin-right")
}

fn says_a_px_width(node: &StyledNode) -> bool {
    length_like(node, "width").is_some_and(|width| !width.has_percent())
}

fn says_a_length(node: &StyledNode, name: &str) -> bool {
    !matches!(node.value(name), None | Some(Value::Keyword(_)))
}

/// Whether the width of a block in `node` is a percentage of `node`'s.
///
/// Not where that is a `<video>` or the like: what is in the block doesn't
/// say how wide those are.
fn holds_a_percent_width(node: &StyledNode) -> bool {
    has_a_percent_width_in(node) && !holds_a_player(node)
}

/// Whether a row in `node` has an item that grows from so many px: taffy takes
/// that for all that it needs, and not how wide what is in it is (css-flexbox
/// §9.9.1).
fn holds_a_low_item(node: &StyledNode) -> bool {
    let is_low = |item: &StyledNode| {
        super::flex::flex_grow(item) > 0.0
            && matches!(item.value("flex-basis"),
                Some(Value::Length(_, unit)) if *unit != Unit::Percent)
    };
    super::flex::is_flex_container(node) && is_row_flex(node) && node.children.iter().any(is_low)
        || node
            .children
            .iter()
            .any(|child| !says_a_px_width(child) && holds_a_low_item(child))
}

/// Whether an item of `column`, or what is in a column or a block in it, says
/// that it is so much of its width.
fn says_a_percent_width_in(column: &StyledNode) -> bool {
    column.children.iter().any(says_a_percent_width) && !holds_a_player(column)
}

fn says_a_percent_width(item: &StyledNode) -> bool {
    has_percent(item, "width")
        || !says_a_length(item, "width")
            && (super::flex::is_column_flex(item)
                || !matches!(display_value(item), Display::Flex | Display::Grid))
            && item.children.iter().any(says_a_percent_width)
}

/// Whether there is a `<video>` or the like in `node` that is so much of its
/// width, or up to so much where it says no other width.
fn holds_a_player(node: &StyledNode) -> bool {
    node.children.iter().any(is_or_holds_a_player)
}

fn is_or_holds_a_player(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element)
        if matches!(element.tag_name.as_str(), "video" | "object" | "embed"))
        && (has_percent(node, "width") || !says_a_length(node, "width") && has_percent_limits(node))
        || holds_a_player(node)
}

/// Whether how tall `node` is, or something in it, comes from how wide it is, by
/// a percentage or a ratio.
fn is_tall_by_its_width(node: &StyledNode) -> bool {
    const NAMES: [&str; 11] = [
        "width",
        "min-width",
        "max-width",
        "margin-left",
        "margin-right",
        "margin-top",
        "margin-bottom",
        "padding-left",
        "padding-right",
        "padding-top",
        "padding-bottom",
    ];
    NAMES.iter().any(|name| has_percent(node, name))
        || matches!(node.value("aspect-ratio"), Some(Value::Number(_)))
            && !says_a_length(node, "width")
        || has_float(node)
        || has_lines_of_boxes(node)
        || shares_its_room(node)
        || node.children.iter().any(is_tall_by_its_width)
}

/// Whether how many of its items are beside each other is up to its width.
fn has_lines_of_boxes(node: &StyledNode) -> bool {
    super::flex::is_flex_container(node) && super::flex::wraps(node)
        || super::grid::is_grid_container(node)
            && matches!(node.value("grid-template-columns"),
                Some(Value::TrackList(list)) if list.auto_repeat.is_some())
}

/// Whether the items of the row `node` get their widths of its own.
fn shares_its_room(node: &StyledNode) -> bool {
    super::flex::is_flex_container(node)
        && is_row_flex(node)
        && node
            .children
            .iter()
            .any(|item| super::flex::flex_grow(item) > 0.0)
}

/// [`is_tall_by_its_width`] of a box that taffy lays out, without what is in it
/// and what taffy's style says ([`says_a_percentage`]).
fn is_box_tall_by_its_width(node: &StyledNode) -> bool {
    let edges = [
        "margin-top",
        "margin-bottom",
        "padding-top",
        "padding-bottom",
    ];
    edges.iter().any(|name| has_percent(node, name))
        || matches!(node.value("aspect-ratio"), Some(Value::Number(_)))
            && !says_a_length(node, "width")
        || has_lines_of_boxes(node)
        || shares_its_room(node)
}

fn has_a_percent_width_in(node: &StyledNode) -> bool {
    node.children.iter().any(|child| {
        has_percent(child, "width")
            || has_percent_limits(child)
            || !says_a_length(child, "width") && has_a_percent_width_in(child)
    })
}

/// Whether taffy makes `child` as wide as its content, not as its container:
/// an item of a column or a grid that isn't stretched, or one that is as wide
/// as a container that is so itself (`is_fitted`).
fn fits_its_content(container: &StyledNode, child: &StyledNode, is_fitted: bool) -> bool {
    if super::has_content_keyword_width(child) {
        return true;
    }
    let is_grid = display_value(container) == Display::Grid;
    let inherits = is_fitted && !is_grid && !is_row_flex(container);
    // A width that it says itself is known where a percentage in it is.
    if let Some(width) = length_like(child, "width") {
        return inherits && width.has_percent();
    }
    let is_column = super::flex::is_column_flex(container);
    let stretches = |align: Option<AlignItems>| align.is_none_or(AlignItems::is_stretch_or_normal);
    let aligned = || !stretches(align_self_value(child).or_else(|| align_items_value(container)));
    let is_auto = |name: &str| keyword(child.value(name)) == Some("auto");
    // (A column that wraps looks for how wide its lines are first.)
    inherits
        || !super::fills_its_room(child)
            && (is_column && (super::flex::wraps(container) || aligned())
                || justify_self_value(container, child).is_some()
                || (is_column || is_grid) && (is_auto("margin-left") || is_auto("margin-right")))
}

/// Holds `child` of the column or the grid `node`, where taffy makes it as
/// wide as its content, to that and to the room there is: taffy doesn't
/// always. (Apart from
/// [`build_taffy_node`], which calls itself for each level of a page.)
#[inline(never)]
fn fit_item(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
    children_height: Option<f32>,
) -> Option<()> {
    let in_grid = display_value(node) == Display::Grid;
    if !(super::flex::is_column_flex(node) || in_grid)
        || super::flex::wraps(node)
        || !IS_FITTED.get()
        || is_stretched(node, child) && justify_self_value(node, child).is_none()
        || super::fills_its_room(child)
        || says_a_length(child, "width")
    {
        return Some(());
    }
    // (A row that fits its content is one with no width of its own here.)
    let is_fit_row = super::flex::is_flex_container(child)
        && is_row_flex(child)
        && keyword(child.value("width")) == Some("fit-content")
        && !says_a_length(child, "max-width")
        && !(super::flex::wraps(child) && has_negative_margins(child));
    if super::has_content_keyword_width(child) && !is_fit_row {
        // What a percentage in it leaves out of its width counts, too. (That is
        // its limit, unless it has a width: `max-content`.)
        let is_row = super::flex::is_flex_container(child) && is_row_flex(child);
        if is_native_block(child)
            && !is_row
            && (has_a_percent_width_in(child) || holds_a_low_item(child))
            && let Ok(style) = tree.style(id)
            && style.size.width.is_auto()
            && let max = style.max_size.width.into_raw()
            && max.tag() == taffy::CompactLength::LENGTH_TAG
        {
            let wants = Wants::Px(max.value());
            FITTED.with_borrow_mut(|fitted| fitted.wanted.push((id, wants)));
            // (Up to the room that turns out to be there.)
            if keyword(child.value("width")) != Some("max-content")
                && !has_percent(child, "min-width")
                && !has_negative_margins(child)
            {
                let edges = match style.box_sizing {
                    BoxSizing::BorderBox => edges_size(child).width,
                    BoxSizing::ContentBox => 0.0,
                };
                let item = Held {
                    id,
                    least: super::min_content::limited(
                        child,
                        super::min_content::content_min(child),
                    ) + edges,
                    limits: None,
                    fits: true,
                    widest: None,
                    share: None,
                    waits: false,
                };
                HELD_BY_CONTAINER.with(|held| held.borrow_mut().push(item));
            }
        }
        want_shares_of_its_height(tree, child, id);
        return Some(());
    }
    let is_row = !in_grid && super::flex::is_flex_container(child) && is_row_flex(child);
    // (Of the leaves only a row of texts and buttons.)
    if !is_native_block(child) && (!is_row || super::inline::is_inline_node(child)) {
        return Some(());
    }
    let Ok(mut style) = tree.style(id).cloned() else {
        return Some(());
    };
    let edges = match style.box_sizing {
        BoxSizing::BorderBox => edges_size(child).width,
        BoxSizing::ContentBox => 0.0,
    };
    let mut widest_held = None;
    if is_row
        && !(super::flex::wraps(child) && has_negative_margins(child))
        && !says_a_length(child, "min-width")
        && !says_a_length(child, "max-width")
    {
        // Taffy gives a row that doesn't wrap all its items need.
        let least = super::min_content::content_min(child) + edges;
        if holds_a_low_item(child) {
            let widest = shrink_to_fit_probe(child, children_height) + room_for_lines(child);
            let wants = Wants::Px(widest + edges);
            FITTED.with_borrow_mut(|fitted| fitted.wanted.push((id, wants)));
        }
        style.min_size.width = LengthPercentageAuto::length(least);
        style.max_size.width = LengthPercentageAuto::percent(1.0);
        tree.set_style(id, style).ok()?;
    } else if !is_native_block(child) {
        return Some(());
    } else if super::flex::is_column_flex(child)
        && (says_a_percent_width_in(child) || holds_a_low_item(child))
    {
        let wants = Wants::Column(children_height, room_for_lines(child));
        FITTED.with_borrow_mut(|fitted| fitted.wanted.push((id, wants)));
    } else if !matches!(display_value(child), Display::Flex | Display::Grid)
        && (holds_a_percent_width(child) || holds_a_low_item(child))
    {
        // It asks what is in a block how wide it gets in that room, and a
        // percentage takes all of it.
        let widest = shrink_to_fit_probe(child, children_height) + edges + room_for_lines(child);
        let padding = |basis| edge_sizes(child, "padding", basis);
        let share = padding(100.0).left + padding(100.0).right;
        let share = (share - padding(0.0).left - padding(0.0).right) / 100.0;
        if share > 0.0 && style.box_sizing == BoxSizing::BorderBox {
            // (Known once its container is laid out.)
            widest_held = Some((widest, share));
        } else {
            let by_container = has_percent(child, "max-width");
            let limit = length_like(child, "max-width").filter(|_| !by_container);
            let widest = limit.map_or(widest, |limit| widest.min(limit.resolve(0.0)));
            if by_container {
                widest_held = Some((widest, 0.0));
            } else {
                style.max_size.width = LengthPercentageAuto::length(widest);
                tree.set_style(id, style).ok()?;
            }
            let wants = Wants::Px(widest);
            FITTED.with_borrow_mut(|fitted| fitted.wanted.push((id, wants)));
        }
    }
    want_shares_of_its_height(tree, child, id);
    // (How wide its room is isn't known here.)
    let share = match child.value("max-width") {
        Some(Value::Length(share, Unit::Percent)) => Some(share / 100.0),
        _ => None,
    };
    if !has_percent(child, "min-width")
        && (share.is_some() && widest_held.is_some() || !has_percent(child, "max-width"))
        && !has_negative_margins(child)
    {
        let least = super::min_content::content_min(child);
        let item = Held {
            id,
            least: super::min_content::limited(child, least) + edges,
            limits: None,
            fits: true,
            widest: widest_held,
            share,
            waits: false,
        };
        HELD_BY_CONTAINER.with(|held| held.borrow_mut().push(item));
    }
    Some(())
}

/// Has `child`, an item that fits its content, get as wide as what is a share
/// of its height in it, once that is known.
fn want_shares_of_its_height(tree: &TaffyTree<NodeBoundary>, child: &StyledNode, id: NodeId) {
    if !is_native_block(child)
        || display_value(child) == Display::Grid
        || !super::inline::is_wide_by_shares(child)
    {
        return;
    }
    for inside in tree.children(id).into_iter().flatten() {
        if let Some(leaf) = tree.get_node_context(inside) {
            leaf.is_seen_share.set(true);
        }
    }
    let is_tall = IS_TALL.get() != Tall::No || says_a_length(child, "height");
    FITTED.with_borrow_mut(|fitted| {
        let known = fitted.wanted.last_mut().filter(|(it, _)| *it == id);
        match known {
            Some((_, wants)) => {
                if let Wants::Px(least) = *wants {
                    *wants = Wants::Height(least, is_tall);
                }
            }
            None => fitted.wanted.push((id, Wants::Height(0.0, is_tall))),
        }
    });
}

/// Whether a minimum of `child` would be all that it gets: how wide does a
/// grid with columns of so many percent want to be? Taffy takes them of its
/// minimum then, not as wide as what is in them (css-grid §7.2.1).
fn shares_its_minimum(child: &StyledNode) -> bool {
    super::grid::is_grid_container(child) && super::grid::has_percent_columns(child)
}

/// Whether a minimum in px does `child`, an item of `node`, no harm: not one
/// that [`shares_its_minimum`], unless it was told how wide it wants to be (in
/// a row that `is_fitted` to its items a basis or a percentage undoes that).
#[inline(never)]
fn keeps_a_minimum(node: &StyledNode, child: &StyledNode, style: &Style, is_fitted: bool) -> bool {
    let is_told =
        !is_fitted || style.flex_basis.is_auto() && style.size.width.into_option().is_some();
    is_row_flex(node) && is_told || !shares_its_minimum(child)
}

/// Lets `child`, a table cell in the block `node`, be no wider than that, as
/// `block::used_content_width` does. (Apart from [`build_taffy_node`], as
/// [`fit_item`].)
#[inline(never)]
fn size_cell(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
) -> Option<()> {
    if super::is_flex_or_grid_container(node) || !super::block::wants_its_width(child) {
        return Some(());
    }
    if has_percent(child, "max-width") || has_percent(child, "min-width") {
        return Some(());
    }
    let mut style = tree.style(id).cloned().ok()?;
    let mut outside = edges_outside(child, &style);
    let height = ["height", "min-height", "max-height"];
    if outside > 0.0 && !height.iter().any(|name| length_like(child, name).is_some()) {
        // (The limit is one of the border box.)
        style.size.width = Dimension::length(style.size.width.into_option()? + outside);
        style.box_sizing = taffy::BoxSizing::BorderBox;
        outside = 0.0;
    }
    let px = |name: &str| match child.value(name) {
        Some(Value::Length(px, Unit::Px)) => Some(*px + content_box_extra(child) - outside),
        _ => None,
    };
    // (Taffy takes one limit: the room there is. The cell's own goes into its
    // width.)
    let own = style.size.width.into_option()?;
    let own = own.min(px("max-width").unwrap_or(own));
    let least = super::min_content::content_min(child) + edges_size(child).width - outside;
    let least = least.min(own).max(px("min-width").unwrap_or(0.0));
    style.size.width = Dimension::length(own);
    style.min_size.width = LengthPercentageAuto::length(least);
    style.max_size.width = LengthPercentageAuto::percent(1.0);
    tree.set_style(id, style).ok()
}

/// Keeps a picture or a `<video>` that a percentage makes narrower that wide
/// in the row `node`, up to its natural width (css-flexbox §4.5): taffy sees a
/// box with nothing in it, which shrinks to nothing where it knows no ratio
/// either. (Apart from [`build_taffy_node`], as [`fit_item`].)
#[inline(never)]
fn size_picture_of_a_share(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
    is_fitted: bool,
) -> Option<()> {
    if !is_row_flex(node)
        || is_fitted && !super::min_content::says_no_width(child)
        || super::min_content::is_player_of_its_room(child)
        || !(super::inline::is_replaced(child) || super::min_content::is_player(child))
        || says_a_length(child, "min-width")
        || super::min_content::clips(child)
    {
        return Some(());
    }
    let mut style = tree.style(id).cloned().ok()?;
    let share = |raw: taffy::CompactLength| {
        (raw.tag() == taffy::CompactLength::PERCENT_TAG).then(|| raw.value())
    };
    let is_native = is_native_block(child);
    let max = style.max_size.width.into_raw();
    let shares = [style.size.width.into_raw(), max].map(share);
    // A `<video>` that says no width is one of its own width that grows.
    let says_width = says_a_length(child, "width");
    let is_player = super::min_content::says_no_width(child);
    // (Another one that is measured is as narrow as that already.)
    let is_measured = !is_native && !says_width;
    let own = match super::min_content::is_player(child) {
        true => super::min_content::width_of_a_player(child)
            .or((!is_player).then_some(super::min_content::PLAYER_WIDTH)),
        false => Some(super::min_content::own_width_of_a_picture(child)),
    };
    if style.aspect_ratio.is_some() && !is_player
        || own.is_none()
        || !is_player && (shares == [None; 2] || shares[0].is_none() && is_measured)
        // (A share of a padding isn't known here, and would come out of it.)
        || !is_native
            && says_width
            && shares[0].is_none()
            && super::properties::is_border_box(child)
            && super::min_content::pads_by_a_share(child)
    {
        return Some(());
    }
    let edges = edges_size(child).width;
    // What taffy adds to its widths, and what a percentage is without.
    let outside = edges_outside(child, &style);
    let beside = match is_native {
        true => outside,
        false => content_box_extra(child),
    };
    let mut width = match shares[0] {
        Some(_) => own.unwrap_or_default(),
        None => super::min_content::min_width_in_taffy(child),
    };
    width += edges - outside;
    if max.tag() == taffy::CompactLength::LENGTH_TAG {
        width = width.min(max.value());
    }
    let part = shares.into_iter().flatten().reduce(f32::min);
    // (Taffy counts the least width past negative margins, too.)
    let is_drawn_back = is_player && has_negative_margins(child);
    let waits = part.is_some() && shares[0].is_none() || is_drawn_back;
    if !waits {
        style.min_size.width = LengthPercentageAuto::length(width);
        tree.set_style(id, style).ok()?;
    }
    let Some(part) = part.or(is_drawn_back.then_some(f32::INFINITY)) else {
        return Some(());
    };
    let item = Held {
        id,
        least: width + outside,
        limits: None,
        fits: false,
        widest: Some((beside, part)),
        share: None,
        waits,
    };
    HELD_BY_CONTAINER.with(|held| held.borrow_mut().push(item));
    Some(())
}

/// Holds `child`, a button of the row `node` with a percentage for its width,
/// as wide as its longest word or that percentage (css-flexbox §4.5). Taffy
/// asks for the first where it doesn't say how wide the row is, and there the
/// button counts for nothing (CSS Sizing 3 §5.2.2). (Apart from
/// [`build_taffy_node`], as [`fit_item`].)
#[inline(never)]
fn size_button(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
) -> Option<()> {
    if !is_row_flex(node)
        || is_native_block(child)
        || !super::min_content::is_button(child)
        || !super::min_content::gives_way(child)
        || says_a_length(child, "min-width")
        || super::min_content::clips(child)
    {
        return Some(());
    }
    let content = super::min_content::content_min(child);
    let least = super::min_content::limited(child, content) + edges_size(child).width;
    let mut style = tree.style(id).cloned().ok()?;
    style.min_size.width = LengthPercentageAuto::length(least);
    tree.set_style(id, style).ok()?;
    let shares = ["width", "max-width"].map(|name| match child.value(name) {
        Some(Value::Length(share, Unit::Percent)) => share / 100.0,
        _ => 1.0,
    });
    let item = Held {
        id,
        least,
        limits: None,
        fits: false,
        widest: Some((content_box_extra(child), shares[0].min(shares[1]))),
        share: None,
        waits: false,
    };
    HELD_BY_CONTAINER.with(|held| held.borrow_mut().push(item));
    Some(())
}

/// Leaves `child`, a picture with a height that a percentage limits, its
/// natural width in the grid `node`: the row it is in is as tall as it, not as
/// the grid. (Apart from [`build_taffy_node`], as [`fit_item`].)
#[inline(never)]
fn size_picture_in_a_grid(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
) -> Option<()> {
    // (With no height of its own it gives way to the row.)
    let limited = length_like(child, "height").is_some_and(|height| !height.has_percent())
        && ["min-height", "max-height"]
            .iter()
            .any(|name| has_percent(child, name));
    if !limited
        || !super::grid::is_grid_container(node)
        || super::grid::has_rows_of_their_own(node)
        || !super::inline::is_replaced(child)
        || is_native_block(child)
        || length_like(child, "width").is_some()
    {
        return Some(());
    }
    let mut style = tree.style(id).cloned().ok()?;
    let width = intrinsic_width(child)? + edges_size(child).width;
    style.size.width = Dimension::length(width);
    tree.set_style(id, style).ok()
}

/// Says how wide `child`, a grid with columns of so many percent, wants to be
/// in the row `node`, and that it gets narrower in the one column of a grid.
/// (Apart from [`build_taffy_node`], as [`fit_item`].)
#[inline(never)]
fn size_grid_of_shares(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
    children_height: Option<f32>,
) -> Option<()> {
    if !is_native_block(child) || !shares_its_minimum(child) {
        return Some(());
    }
    let mut style = tree.style(id).cloned().ok()?;
    if super::grid::is_grid_container(node) && super::grid::has_one_column(node) {
        // Taffy counts what a percentage makes narrower for all its width.
        // (The column is as wide as the grid anyway.)
        style.overflow.x = Overflow::Hidden;
    } else if is_row_flex(node) && style.size.width.is_auto() {
        let edges = match style.box_sizing {
            BoxSizing::BorderBox => edges_size(child).width,
            BoxSizing::ContentBox => 0.0,
        };
        let width = shrink_to_fit_probe(child, children_height) + edges + room_for_lines(child);
        // (Taffy adds it to the row's before it clamps it.)
        let max = style.max_size.width.into_raw();
        style.size.width = Dimension::length(match max.tag() {
            taffy::CompactLength::LENGTH_TAG => width.min(max.value()),
            _ => width,
        });
    }
    tree.set_style(id, style).ok()
}

/// `in_flow`: `node` is a child of a native block container (a block-flow
/// box, not a flex or grid item or the root).
fn build_taffy_node(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    in_flow: bool,
) -> Option<NodeId> {
    if is_native_block(node) {
        let block_flow = !matches!(display_value(node), Display::Flex | Display::Grid);
        let style = to_taffy_style(node);
        // What is in these is no child of theirs: a page, a label.
        // (A field of a percentage is as wide as one that says no width where
        // its container is as wide as what is in it, CSS Sizing 3 §5.2.1.)
        let is_auto = has_percent(node, "width")
            || matches!(node.value("width"), Some(Value::Keyword(_)))
                && keyword(node.value("width")) != Some("max-content");
        let field = is_auto
            .then(|| super::min_content::auto_field_width(node))
            .flatten()
            .or_else(|| {
                // (So is a player, with its sources in it.)
                (super::min_content::is_player(node) && (is_auto || node.value("width").is_none()))
                    .then(|| super::min_content::own_width_of_a_picture(node))
            });
        if super::inline::is_frame(node) || is_button_input(node) || field.is_some() {
            let natural = Size {
                width: field.or(intrinsic_width(node)).unwrap_or(0.0),
                height: intrinsic_height(node),
            };
            // (A page keeps its width beside a text, as a picture does.)
            let gives_way = !super::inline::is_frame(node) && super::min_content::gives_way(node);
            let least = if gives_way { 0.0 } else { natural.width };
            let leaf = NodeBoundary::new(BoundaryContent::Natural(natural, least), in_flow);
            return tree.new_leaf_with_context(style, leaf).ok();
        }
        // Build-time reads under this node (a keyword-width child's
        // measure, an image's ratio width) resolve percentage heights
        // against this node's definite height, as layout does — not the
        // viewport's (Codex review on PR #7).
        let children_height = super::definite_height(node);
        let in_grid = IN_GRID.get();
        IN_GRID.set(in_grid || display_value(node) == Display::Grid);
        let is_fitted = IS_FITTED.get();
        let in_fitted = IN_FITTED.get();
        let _restore = RestoreInGrid(in_grid, is_fitted, IS_TALL.get(), in_fitted);
        let tall = match children_height {
            Some(_) => Tall::Yes,
            None => IS_TALL.get(),
        };
        let in_auto_columns = if super::grid::is_grid_container(node) {
            super::grid::items_in_auto_columns(node)
        } else {
            Default::default()
        };
        let mut children = Vec::new();
        for (index, slot) in native_child_slots(node).into_iter().enumerate() {
            let id = match slot {
                BlockChild::Single(i) => {
                    let child = &node.children[i];
                    IS_FITTED.set(fits_its_content(node, child, is_fitted));
                    IN_FITTED.set(IS_FITTED.get() || in_fitted && !says_a_px_width(child));
                    IS_TALL.set(match tall {
                        _ if !gets_its_height(node, child) => Tall::No,
                        // (Of a row that wraps it is a line's height.)
                        _ if is_row_flex(node) && super::flex::wraps(node) => Tall::ForShares,
                        _ if says_its_rows(node) => Tall::Yes,
                        // (What is stretched in a row or a grid has a height in
                        // the end, css-flexbox §9.4, step 11.)
                        Tall::No if !super::flex::is_column_flex(node) => Tall::ForShares,
                        tall => tall,
                    });
                    let id = with_containing_block_height(children_height, || {
                        super::reuse::below(node, || build_taffy_node(tree, child, block_flow))
                    })?;
                    let is_fitted_child = IS_FITTED.get() && is_native_block(child);
                    let is_as_tall_as_wide = (IS_FITTED.get()
                        || in_fitted && !says_a_px_width(child))
                        && match is_native_block(child) {
                            true => is_box_tall_by_its_width(child),
                            false => is_tall_by_its_width(child),
                        };
                    fit_item(tree, node, child, id, children_height)?;
                    // What a percentage makes narrower holds no column wide.
                    if super::grid::is_grid_container(node)
                        && (super::inline::is_replaced(child) || is_button_input(child))
                        && super::min_content::gives_way(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.item_is_replaced = true;
                        tree.set_style(id, style).ok()?;
                    }
                    if let Some(place) = justify_self_value(node, child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.justify_self = Some(place);
                        tree.set_style(id, style).ok()?;
                        if let Some(boundary) = tree.get_node_context(id) {
                            let fills = with_containing_block_height(children_height, || {
                                fills_a_block(boundary)
                            });
                            let fits = fills && !super::fills_its_room(child);
                            boundary.fits_in_column.set(fits);
                        }
                    }
                    if display_value(node) == Display::Flex
                        && let Some(boundary) = tree.get_node_context(id)
                    {
                        boundary.flex_item.set(true);
                        boundary.row_item.set(is_row_flex(node));
                        boundary.in_fitted_row.set(is_fitted);
                        let is_column = super::flex::is_column_flex(node);
                        let fits = is_column
                            && !super::fills_its_room(child)
                            && (super::flex::wraps(node) || !is_stretched(node, child));
                        let fills = with_containing_block_height(children_height, || {
                            fills_a_block(boundary)
                        });
                        let is_table = super::table::is_table_container(child)
                            && matches!(child.value("width"), None | Some(Value::Keyword(_)));
                        boundary.fits_in_column.set(fits && (fills || is_table));
                        boundary.in_tall_column.set(tall);
                        let is_share = is_column && super::inline::is_wide_by_a_share(child);
                        let is_no_share = is_share && fits && tall == Tall::No;
                        boundary
                            .is_no_share
                            .set(is_no_share && !super::inline::is_replaced(child));
                        // (Else it starts as tall as what is in it, and the next
                        // one with it.)
                        // (A picture may be no share: its own size counts, too.)
                        if is_column
                            && fits
                            && tall != Tall::No
                            && aspect_ratio(child).is_some()
                            && !super::inline::is_replaced(child)
                            && !says_a_length(child, "max-height")
                            && !has_a_taller_box(child)
                            && matches!(child.value("flex-basis"), None | Some(Value::Keyword(_)))
                            && let Some(Value::Length(share, Unit::Percent)) = child.value("height")
                            && let Ok(mut style) = tree.style(id).cloned()
                        {
                            style.flex_basis = Dimension::percent(share / 100.0);
                            if matches!(child.value("min-height"), None | Some(Value::Keyword(_))) {
                                style.min_size.height =
                                    LengthPercentageAuto::percent(share / 100.0);
                            }
                            tree.set_style(id, style).ok()?;
                        }
                        if is_column && (fills || fits && super::has_content_keyword_width(child)) {
                            leave_limits_to_the_leaf(tree, child, id, fits);
                        }
                    }
                    if super::fills_its_room(child) {
                        fill_the_room(tree, node, child, id);
                    }
                    size_grid_of_shares(tree, node, child, id, children_height)?;
                    // Taffy finds the least width of an item by laying out
                    // what is in it, and gets it wrong where that wraps: it
                    // fills the lines of a row up to its `max-width`, counts
                    // all of an item that has one, puts the items of a column
                    // side by side.
                    if is_native_block(child)
                        && !super::inline::is_frame(child)
                        && (is_row_flex(node)
                            || in_auto_columns.contains(&std::ptr::from_ref(child)))
                        && let Some(width) = automatic_border_min_in(node, child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let mut width = width - edges_outside(child, &style);
                        if IN_GRID.get() {
                            // (As `measure_boundary` rounds what is beside it.)
                            width = (width / super::GRID_STEP).ceil() * super::GRID_STEP;
                        }
                        if keeps_a_minimum(node, child, &style, is_fitted) {
                            style.min_size.width = LengthPercentageAuto::length(width);
                        }
                        let by_container = is_row_flex(node)
                            && (has_percent(child, "width") || has_percent(child, "max-width"));
                        let mut limits = None;
                        // (Taffy fills the lines of a row that has a
                        // `max-width` up to this, padding and all. One that
                        // is as wide as both needs none. A `fit-content` of
                        // a player isn't its `max-width`.)
                        if matches!(child.value("max-width"), Some(Value::Length(_, Unit::Px)))
                            && style.max_size.width.into_raw().value() <= width + 0.01
                            && !(super::min_content::is_player(child)
                                && is_fit_content_width(child))
                        {
                            limits = Some((
                                style.size.width,
                                style.max_size.width,
                                style.flex_basis,
                                style.flex_grow,
                                style.flex_shrink,
                            ));
                            style.size.width = Dimension::length(width);
                            style.max_size.width = LengthPercentageAuto::auto();
                            style.flex_basis = Dimension::auto();
                            (style.flex_grow, style.flex_shrink) = (0.0, 0.0);
                        }
                        if by_container {
                            let least = width;
                            let item = Held {
                                id,
                                least,
                                limits,
                                fits: false,
                                widest: None,
                                share: None,
                                waits: false,
                            };
                            HELD_BY_CONTAINER.with(|held| held.borrow_mut().push(item));
                        }
                        tree.set_style(id, style).ok()?;
                    }
                    // It takes the basis of an item that clips for all it
                    // needs, and what is in another past its px basis.
                    if is_row_flex(node)
                        && is_native_block(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let clips = overflow_value(child);
                        let clips = clips.x != Overflow::Visible || clips.y != Overflow::Visible;
                        let by_basis = super::min_content::needs_only_its_basis(child);
                        if clips != by_basis {
                            let x = [Overflow::Visible, Overflow::Hidden][usize::from(by_basis)];
                            style.overflow = Point { x, y: x };
                            let says =
                                !matches!(child.value("min-width"), None | Some(Value::Keyword(_)));
                            if clips && !says {
                                style.min_size.width = LengthPercentageAuto::length(0.0);
                            }
                            tree.set_style(id, style).ok()?;
                        }
                    }
                    size_picture_in_a_grid(tree, node, child, id)?;
                    size_cell(tree, node, child, id)?;
                    size_button(tree, node, child, id)?;
                    size_picture_of_a_share(tree, node, child, id, is_fitted_child)?;
                    // One that clips what is in it shrinks below its longest
                    // word (css-flexbox §4.5, css-grid §6.6). A table never
                    // does (CSS 2.1 §17.5.2.2).
                    if !block_flow
                        && !is_native_block(child)
                        && !super::table::is_table_container(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let clips = overflow_value(child);
                        // In a row that only makes taffy take the basis of
                        // the item for all it needs, which is right where it
                        // says so (and not past its `max-width`).
                        // (A `max-content` one holds its column as wide as
                        // that, clipped or not: css-grid §6.6.)
                        let keeps = super::has_content_keyword_width(child)
                            && keyword(child.value("width")) == Some("max-content")
                            && display_value(node) == Display::Grid;
                        if !is_row_flex(node) && !keeps {
                            // (Across only: down it would make the rows of a
                            // grid less tall than what is in them.)
                            style.overflow.x = clips.x;
                        } else if super::min_content::needs_only_its_basis(child) {
                            style.overflow.x = Overflow::Hidden;
                        }
                        // Its padding, which taffy doesn't see, stays.
                        let edges = ["padding", "border"]
                            .map(|name| edge_sizes(child, name, 0.0))
                            .iter()
                            .map(|edge| edge.left + edge.right)
                            .sum();
                        let less = match child.value("min-width") {
                            Some(Value::Length(min, Unit::Px)) => {
                                min + content_box_extra(child) < edges
                            }
                            Some(Value::Length(..)) => false,
                            _ => clips.x != Overflow::Visible || clips.y != Overflow::Visible,
                        };
                        if less && !keeps {
                            style.min_size.width = LengthPercentageAuto::length(edges);
                        }
                        tree.set_style(id, style).ok()?;
                    }
                    // A px `flex-basis` is of the content box, as a px width
                    // is (`boundary_taffy_style`).
                    if is_row_flex(node)
                        && !is_native_block(child)
                        && let Some(Value::Length(basis, Unit::Px)) = child.value("flex-basis")
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.flex_basis = Dimension::length(basis + content_box_extra(child));
                        tree.set_style(id, style).ok()?;
                    }
                    // A `fit-content` row flex item: its `max-width` cap
                    // (`apply_content_keyword_width`) would stop
                    // `flex-grow`; `auto` already sizes a row item from its
                    // max-content (Codex review on PR #7).
                    if is_row_flex(node)
                        && is_fit_content_width(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.max_size.width = lpa_or_auto(child.value("max-width"));
                        tree.set_style(id, style).ok()?;
                    }
                    // A picture doesn't shrink below its own `width` by
                    // itself (css-flexbox §4.5). Taffy sees a box with
                    // nothing in it.
                    if is_row_flex(node)
                        && let Some(width) = picture_min_width(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.min_size.width = LengthPercentageAuto::length(width);
                        tree.set_style(id, style).ok()?;
                    }
                    if is_row_flex(node)
                        && let Some(width) = super::min_content::control_min_width(child)
                            .or_else(|| super::min_content::unshrinking_width(child))
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let width = width - edges_outside(child, &style);
                        style.min_size.width = LengthPercentageAuto::length(width);
                        tree.set_style(id, style).ok()?;
                    }
                    if is_row_flex(node)
                        && let Some(width) = super::min_content::capped_width(child)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let width = width - edges_outside(child, &style);
                        style.flex_basis = Dimension::length(width);
                        if style.size.width.into_option().is_some() {
                            style.size.width = Dimension::length(width);
                        }
                        tree.set_style(id, style).ok()?;
                    }
                    if is_row_flex(node) && !is_native_block(child) {
                        add_edges_to_percent_width(tree, child, id);
                    }
                    // An `<iframe>` flex item with no size of its own is
                    // stretched and grown like a box; its 300×150 is only
                    // its content size (`BoundaryContent::Natural`). (A
                    // grid item keeps it: `normal` doesn't stretch a
                    // replaced element.)
                    if super::inline::is_frame(child)
                        && is_native_block(child)
                        && super::flex::is_flex_container(node)
                        && let Ok(mut style) = tree.style(id).cloned()
                    {
                        let is_plain = is_stretched(node, child) && !super::flex::wraps(node);
                        if !super::fills_its_room(child) || is_plain {
                            style.size.width = dimension(child.value("width"));
                        }
                        style.size.height = dimension(child.value("height"));
                        tree.set_style(id, style).ok()?;
                    }
                    // A block `<svg>` with only a ratio fills the block's
                    // width (compat round 7 3e — `svg_fill_size`); as a
                    // flex or grid item it keeps its 300×150.
                    if let Some(ratio) = super::properties::svg_fill_ratio(child).filter(|_| {
                        !super::flex::is_flex_container(node)
                            && !super::grid::is_grid_container(node)
                    }) && let Ok(mut style) = tree.style(id).cloned()
                    {
                        style.size = Size {
                            width: Dimension::auto(),
                            height: Dimension::auto(),
                        };
                        style.aspect_ratio = Some(ratio);
                        tree.set_style(id, style).ok()?;
                    }
                    FITTED.with_borrow_mut(|fitted| {
                        if is_fitted_child {
                            fitted.containers.insert(id);
                        }
                        if is_as_tall_as_wide
                            || tree.style(id).is_ok_and(|style| {
                                says_a_percentage(style) || style.flex_wrap != FlexWrap::NoWrap
                            })
                        {
                            fitted.percents.push(id);
                        }
                    });
                    id
                }
                BlockChild::InlineRun(range) => {
                    let is_as_tall_as_wide = is_fitted
                        && node.children[range.clone()]
                            .iter()
                            .any(is_tall_by_its_width);
                    let id = tree
                        .new_leaf_with_context(
                            Style {
                                display: Display::Block,
                                ..Style::DEFAULT
                            },
                            super::reuse::below(node, || {
                                NodeBoundary::new(
                                    BoundaryContent::InlineRun {
                                        children: node.children[range].to_vec(),
                                        line_style: line_style_for(node),
                                        indent: (index == 0)
                                            .then(|| node.value("text-indent").cloned())
                                            .flatten(),
                                    },
                                    false,
                                )
                            }),
                        )
                        .ok()?;
                    if is_as_tall_as_wide {
                        FITTED.with_borrow_mut(|fitted| fitted.percents.push(id));
                    }
                    id
                }
            };
            children.push(id);
        }
        tree.new_with_children(style, &children).ok()
    } else {
        let style = boundary_taffy_style(node);
        tree.new_leaf_with_context(
            style,
            NodeBoundary::new(BoundaryContent::Node(node.clone()), in_flow),
        )
        .ok()
    }
}

/// Gives taffy the px side padding and borders of a row's item of a content
/// box whose `width` is a percentage, or a picture's `max-width`: it is that
/// much wider, and as a border box the next item would lie over it.
#[inline(never)]
fn add_edges_to_percent_width(tree: &mut TaffyTree<NodeBoundary>, item: &StyledNode, id: NodeId) {
    let beside = content_box_extra(item);
    let is_share = |name: &str| matches!(item.value(name), Some(Value::Length(_, Unit::Percent)));
    if beside <= 0.0
        || !(is_share("width") || super::inline::is_replaced(item) && is_share("max-width"))
        || super::table::is_table_container(item)
    {
        return;
    }
    let (Ok(mut style), Some(boundary)) = (tree.style(id).cloned(), tree.get_node_context(id))
    else {
        return;
    };
    boundary.edges_beside.set(beside);
    style.box_sizing = BoxSizing::ContentBox;
    style.padding.left = LengthPercentage::length(beside);
    // (The px ones have them already.)
    let without = |width: &mut LengthPercentageAuto| {
        if width.into_raw().tag() == taffy::CompactLength::LENGTH_TAG {
            let px = width.into_raw().value();
            *width = LengthPercentageAuto::length((px - beside).max(0.0));
        }
    };
    without(&mut style.min_size.width);
    without(&mut style.max_size.width);
    if let Some(px) = style.size.width.into_option() {
        style.size.width = Dimension::length((px - beside).max(0.0));
    }
    if let Some(Value::Length(basis, Unit::Px)) = item.value("flex-basis") {
        style.flex_basis = Dimension::length(*basis);
    }
    let _ = tree.set_style(id, style);
}

/// Takes the limits off taffy's style of a content box in a column where its
/// edges or they are a percentage: taffy has them as its border box's, and cuts
/// the edges out of its text. The leaf keeps to them itself. (`fits`: it isn't
/// stretched.)
#[inline(never)]
fn leave_limits_to_the_leaf(
    tree: &mut TaffyTree<NodeBoundary>,
    item: &StyledNode,
    id: NodeId,
    fits: bool,
) {
    let is_content_box = keyword(item.value("box-sizing")) != Some("border-box");
    let is_padded = |name: &&str| has_percent(item, name);
    let in_px = fits && is_content_box && ["padding-left", "padding-right"].iter().any(is_padded);
    // (A button is a border box in browsers, whatever it says here.)
    if super::min_content::is_button(item)
        || !in_px && (content_box_extra(item) <= 0.0 || !has_percent_limits(item))
    {
        return;
    }
    if let Some(boundary) = tree.get_node_context(id) {
        boundary.limits_itself.set(true);
    }
    let Ok(mut style) = tree.style(id).cloned() else {
        return;
    };
    for (name, width) in [
        ("min-width", &mut style.min_size.width),
        ("max-width", &mut style.max_size.width),
    ] {
        if in_px || has_percent(item, name) {
            *width = LengthPercentageAuto::auto();
        }
    }
    let _ = tree.set_style(id, style);
}

/// Makes the item `child` of the column or grid `node` as wide as its room:
/// taffy has no `width: stretch`.
#[inline(never)]
fn fill_the_room(
    tree: &mut TaffyTree<NodeBoundary>,
    node: &StyledNode,
    child: &StyledNode,
    id: NodeId,
) {
    let is_grid = display_value(node) == Display::Grid;
    if !is_grid && !super::flex::is_column_flex(node) {
        return;
    }
    if !is_grid && !super::flex::wraps(node) && is_stretched(node, child) {
        return;
    }
    let Ok(mut style) = tree.style(id).cloned() else {
        return;
    };
    let sides = [style.margin.left, style.margin.right];
    let has_margins = sides
        .iter()
        .any(|it| !it.is_auto() && it.into_raw().value() != 0.0);
    let is_border_box = keyword(child.value("box-sizing")) == Some("border-box");
    let is_padded = ["padding-left", "padding-right"]
        .iter()
        .any(|name| has_percent(child, name));
    if super::fills_at_least(child) {
        // (No less than that, but no narrower than what is in it.)
        let edges = match style.box_sizing {
            BoxSizing::BorderBox => edges_size(child).width,
            BoxSizing::ContentBox => 0.0,
        };
        style.min_size.width =
            LengthPercentageAuto::length(super::min_content::content_min(child) + edges);
        let _ = tree.set_style(id, style.clone());
    }
    if has_margins || !is_border_box && is_padded || content_box_extra(child) > 0.0 {
        FITTED.with_borrow_mut(|fitted| fitted.wanted.push((id, Wants::Room)));
        return;
    }
    style.size.width = Dimension::percent(1.0);
    let _ = tree.set_style(id, style);
}

/// How wide a leaf that says no width is by itself, in the box a width is of.
/// A picture is as wide as its height makes it, a percentage of a known one
/// too (CSS 2.1 §10.3.2), and has its edges around that.
fn own_leaf_width(node: &StyledNode) -> Option<f32> {
    if !super::inline::is_replaced(node) {
        return intrinsic_width(node);
    }
    length_like(node, "height")
        .and_then(|_| super::ratio_content_width(node, 0.0))
        .or_else(|| intrinsic_width(node))
        .map(|width| width + edges_size(node).width - content_box_extra(node))
}

fn boundary_taffy_style(node: &StyledNode) -> Style {
    // Boundary leaves participate in the parent's block flow but expose no
    // internal structure to taffy — `size: auto` (the default) lets the
    // measure callback determine the BORDER-box dimensions. The node's
    // margin is preserved so taffy's block algorithm can still collapse it
    // against native sibling margins; padding/border live inside the cached
    // LayoutBox and must NOT be forwarded to taffy or they would be
    // double-counted.
    //
    // `width` / `min-width` / `max-width` ARE forwarded so taffy can clamp
    // the available space the measure callback receives. Without this, a
    // boundary block with `max-width: 65ch` would be sized at the full
    // parent width because the legacy block algorithm doesn't read max-width
    // — the cap only takes effect when taffy applies it before measure runs.
    let mut style = Style::DEFAULT;
    style.display = Display::Block;
    style.margin = edge_lpa(node, "margin");
    style.size = Size {
        width: dimension_with_intrinsic(node.value("width"), own_leaf_width(node)),
        height: Dimension::auto(),
    };
    style.min_size = Size {
        width: lpa_or_auto(node.value("min-width")),
        height: LengthPercentageAuto::auto(),
    };
    style.max_size = Size {
        width: lpa_or_auto(node.value("max-width")),
        height: LengthPercentageAuto::auto(),
    };
    // Taffy reads these widths as the leaf's border box (it sees no
    // padding — that lives inside the legacy box). A content-box one adds
    // its px padding and borders — else a flex row reserved 100 for a
    // 120px-wide padded picture, or let two padded columns that shrank lie
    // over each other.
    let extra = content_box_extra(node);
    if extra > 0.0 {
        let px = |name: &str| match node.value(name) {
            Some(Value::Length(v, Unit::Px)) => Some(*v + extra),
            _ => None,
        };
        let width = match node.value("width") {
            Some(Value::Length(_, Unit::Px)) => px("width"),
            Some(Value::Length(_, Unit::Percent)) => None,
            _ => own_leaf_width(node).map(|width| width + extra),
        };
        if let Some(width) = width {
            style.size.width = Dimension::length(width);
        }
        if let Some(min) = px("min-width") {
            style.min_size.width = LengthPercentageAuto::length(min);
        }
        if let Some(max) = px("max-width") {
            style.max_size.width = LengthPercentageAuto::length(max);
        }
    }
    if super::table::is_table_container(node)
        && ["width", "min-width"]
            .iter()
            .any(|name| length_like(node, name).is_some())
        && !has_percent(node, "min-width")
    {
        // It grows past its own width where its columns need more: what
        // follows it has to know.
        let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
        let edges = edges.iter().map(|e| e.left + e.right).sum::<f32>();
        let px = |name: &str| match length_like(node, name) {
            Some(length) if !length.has_percent() => length.resolve(0.0),
            _ => 0.0,
        };
        let own = px("min-width") + extra;
        let mut columns = super::min_content::content_min(node) + edges;
        if !super::min_content::lines_min_is_known(&node.children) {
            // Nor does it shrink where they may need more.
            columns = columns.max(px("width"));
        }
        if columns > own {
            style.min_size.width = LengthPercentageAuto::length(columns);
        }
    }
    // Item-level properties a flex / grid parent reads. They were missing,
    // so a boundary item (anything holding inline content) never grew and
    // ignored its grid placement — hidden until 0c F11 because its
    // max-content basis used to be the 1e6 probe width (compat round 3 R2).
    // A block-flow parent ignores them.
    style.flex_grow = number_value(node.value("flex-grow")).unwrap_or(0.0);
    style.flex_shrink = number_value(node.value("flex-shrink")).unwrap_or(1.0);
    style.flex_basis = dimension(node.value("flex-basis"));
    style.align_self = align_self_value(node);
    style.grid_column = grid_line_pair(node.value("grid-column"));
    style.grid_row = grid_line_pair(node.value("grid-row"));
    style
}

pub(super) fn is_native_block(node: &StyledNode) -> bool {
    // Self-checks: features that disqualify THIS node from being a native
    // taffy block container (we'd lay it out via legacy as a single boundary
    // leaf instead).
    if !matches!(node.node_type, NodeType::Element(_)) {
        return false;
    }
    // 4.3.2 / 4.3.3: flex AND grid containers are now native — taffy maps
    // `display: flex` / `display: grid` (plus inline variants) and consumes
    // the flex-* / align-* / justify-* / gap fields and the grid-template /
    // grid-row / grid-column placement fields that the bridge already
    // populates. Children that aren't natively supportable (inline-flow,
    // floats, etc.) fall through to the boundary measure-callback path and
    // taffy treats their measured size as the item's contribution to the
    // flex / grid track sizing.
    // 4.3.4: tables intentionally stay on the boundary path. taffy 0.10
    // has no `display: table*` support and CSS table sizing (column-equal,
    // colspan, rowgroups, anonymous box generation for orphan cells) is
    // sufficiently different from CSS Grid that a faithful mapping would
    // re-implement most of `layout/table.rs` inside the bridge. Keeping
    // tables as boundary leaves lets the legacy `layout_table_children`
    // own the semantics, which is correct rather than expedient.
    if is_table_container(node)
        || uses_inline_flow(node)
        || is_out_of_flow(node)
        || has_float(node)
        || has_clear(node)
        || has_percent_inset_or_padding(node)
        || uses_grid_template_areas(node)
        || has_calc_box_property(node)
        || grid_needs_legacy(node)
        // `aspect-ratio` (step 5a): taffy has the ratio but not its
        // automatic minimum (content taller than the ratio grows the box),
        // so the legacy path sizes such a box.
        || aspect_ratio(node).is_some()
        // `-webkit-line-clamp` (compat round 5 4c): the clamp is applied
        // where the legacy block paths size a box.
        || super::line_clamp::line_clamp(node).is_some()
        || keyword_width_needs_containing_width(node)
        // (What is in it says nothing about its width.)
        || super::min_content::has_a_fallback(node)
    {
        return false;
    }
    // Child-level check: taffy's block algorithm doesn't honor CSS floats /
    // clear or treat absolute/fixed children as out of flow. If any of our
    // children carry those, we must drop down to a boundary leaf so the
    // legacy code can apply the right semantics for the entire subtree.
    // Inline-flow / flex / grid / table CHILDREN are fine — they each become
    // their own boundary leaf, and taffy stacks those opaque rectangles in
    // a perfectly ordinary block flow on our behalf.
    // A child with a calc box property (step 5a, below) is placed by its
    // parent's algorithm — the legacy one, so the parent goes too.
    // So is a block child whose floats reach the boxes after it (WPT
    // `wpt-floats`); a flex or grid item keeps its own.
    let block_flow = !matches!(display_value(node), Display::Flex | Display::Grid);
    !node.children.iter().any(|c| {
        has_float(c)
            || has_clear(c)
            || is_out_of_flow(c)
            || has_calc_box_property(c)
            || (block_flow && (super::floats::escape(c) || has_flat_lines(c)))
    })
}

/// Lines of no height (`line-height: 0`): taffy sees an empty box and lets
/// margins through it, but line boxes keep them apart (CSS 2.1 §8.3.1).
fn has_flat_lines(node: &StyledNode) -> bool {
    super::inline::inline_line_height_px(node) <= 0.0 && uses_inline_flow(node)
}

/// Step 5a, option (b) of the 5s spike (docs/compat-round3.md): taffy's
/// `TaffyTree` resolves `calc()` to 0, so a box whose size, margin,
/// padding, inset, flex basis or gap is still a `Calc` after the style
/// pass (it has a `%` — anything else is px by then) is laid out by the
/// legacy path, which resolves it against the right basis. The bridge
/// never builds a `Dimension::calc`.
fn has_calc_box_property(node: &StyledNode) -> bool {
    const BOX: &[&str] = &[
        "width",
        "height",
        "min-width",
        "min-height",
        "max-width",
        "max-height",
        "margin-top",
        "margin-right",
        "margin-bottom",
        "margin-left",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
        "top",
        "right",
        "bottom",
        "left",
        "flex-basis",
        "gap",
        "row-gap",
        "column-gap",
    ];
    BOX.iter()
        .any(|name| matches!(node.value(name), Some(Value::Calc(_))))
}

fn has_clear(node: &StyledNode) -> bool {
    matches!(
        node.value("clear"),
        Some(Value::Keyword(k)) if k == "left" || k == "right" || k == "both"
    )
}

fn uses_grid_template_areas(node: &StyledNode) -> bool {
    // taffy 0.10's grid algorithm has no `grid-template-areas` support, so a
    // container that uses named-area placement falls back to the legacy grid
    // pass via the boundary path. Items reference areas via `grid-area: <name>`,
    // which our css crate stores as a keyword on the item — but the container
    // is the real source of the name table, so detecting it on the container
    // alone is sufficient.
    matches!(
        node.value("grid-template-areas"),
        Some(Value::TemplateAreas(_))
    )
}

fn has_percent_inset_or_padding(node: &StyledNode) -> bool {
    let percent = |key: &str| matches!(node.value(key), Some(Value::Length(_, Unit::Percent)));
    // Percent vertical padding/inset stay on the legacy path (a boundary
    // leaf): legacy resolves padding % against the width (as the spec says)
    // and, since step 3c, relative `top`/`bottom` % against the definite
    // containing-block height (`auto` when indefinite) — moving these nodes
    // to taffy would change which layout path places them, not the answer.
    percent("padding-top") || percent("padding-bottom") || percent("top") || percent("bottom")
}

fn walk(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    node: &StyledNode,
    parent_border_origin: (f32, f32),
) -> LayoutBox {
    let layout = tree.layout(id).expect("layout was just computed");
    let (x, margin_left) = start_in_container(tree, id, layout);
    let abs_border_x = parent_border_origin.0 + x;
    let abs_border_y = parent_border_origin.1 + layout.location.y;

    if is_native_block(node) {
        let content_x = abs_border_x + layout.border.left + layout.padding.left;
        let content_y = abs_border_y + layout.border.top + layout.padding.top;
        let content_width = (layout.size.width
            - layout.border.left
            - layout.border.right
            - layout.padding.left
            - layout.padding.right)
            .max(0.0);
        let content_height = (layout.size.height
            - layout.border.top
            - layout.border.bottom
            - layout.padding.top
            - layout.padding.bottom)
            .max(0.0);

        let dimensions = Dimensions {
            content: Rect {
                x: content_x,
                y: content_y,
                width: content_width,
                height: content_height,
            },
            padding: edge_from_taffy(&layout.padding),
            border: edge_from_taffy(&layout.border),
            margin: EdgeSizes {
                left: margin_left,
                ..edge_from_taffy(&layout.margin)
            },
        };

        let child_ids = tree.children(id).unwrap_or_default();
        let mut child_layouts = Vec::with_capacity(child_ids.len());
        let next_origin = (abs_border_x, abs_border_y);
        for (slot, child_id) in native_child_slots(node).into_iter().zip(child_ids) {
            match slot {
                BlockChild::Single(i) => {
                    child_layouts.push(walk(tree, child_id, &node.children[i], next_origin));
                }
                BlockChild::InlineRun(_) => {
                    let run = boundary_box(tree, child_id, next_origin);
                    child_layouts.extend(run.children);
                }
            }
        }

        LayoutBox {
            box_type: container_box_type(node),
            dimensions,
            children: child_layouts,
        }
    } else {
        boundary_box(tree, id, parent_border_origin)
    }
}

/// Where a box starts in its container, and its left margin there. Taffy
/// makes an `auto` margin negative in a column that is narrower than the box,
/// which would hide its start for good: it is 0 (css-flexbox §9.6, step 13).
fn start_in_container(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    layout: &taffy::Layout,
) -> (f32, f32) {
    let (x, margin) = (layout.location.x, layout.margin.left);
    let is_auto = || tree.style(id).is_ok_and(|it| it.margin.left.is_auto());
    if margin < 0.0 && is_auto() {
        (x - margin, 0.0)
    } else {
        (x, margin)
    }
}

/// A boundary leaf's cached LayoutBox, moved into place. The cache sits at
/// outer (0, 0); shift its outer-left to (abs_border_x - margin.left),
/// outer-top similarly, so the border-box lands where taffy put the leaf.
fn boundary_box(
    tree: &TaffyTree<NodeBoundary>,
    id: NodeId,
    parent_border_origin: (f32, f32),
) -> LayoutBox {
    let layout = tree.layout(id).expect("layout was just computed");
    let (x, start_margin) = start_in_container(tree, id, layout);
    let ctx = tree
        .get_node_context(id)
        .expect("boundary leaves carry a NodeBoundary context");
    // The cache holds the legacy layout from the *last* measure call, which
    // is not necessarily at taffy's final size: taffy may finish from its
    // own cache after an intrinsic-size probe (a flex item that grew from
    // its max-content basis kept its text width — compat round 3 R2). Lay
    // out again at the final border-box width (+ the leaf's own margins,
    // as in `measure_boundary`) when the cache is missing or doesn't match.
    let final_width = layout.size.width;
    let cached = ctx.cached.borrow_mut().take();
    let mut cached = match cached {
        Some(lb) if (border_box_width(&lb) - final_width).abs() < 0.01 => lb,
        _ => super::reuse::with_under(ctx.under, || {
            // (A percentage is of the container as it came out, not as wide
            // as it was when the leaf was measured last.)
            if let Some(parent) = tree.parent(id)
                && !tree
                    .style(parent)
                    .is_ok_and(|it| it.display == Display::Grid)
                && let Ok(parent) = tree.layout(parent)
            {
                ctx.containing_width.set(Some(parent.content_box_width()));
            }
            with_containing_block_height(ctx.containing_height.get(), || {
                ctx.layout_known(
                    ctx.legacy_width(final_width, None),
                    Some(final_width),
                    None,
                    false,
                )
            })
        }),
    };
    // A box as wide as taffy has it goes where taffy put its border box: the
    // margin the legacy layout gave it may be of another width (a percentage
    // or `auto`). Any other sits in the room taffy made with taffy's margin.
    let same_width = (border_box_width(&cached) - final_width).abs() < 0.01;
    let margin_left = if same_width || ctx.has_percent_margins() {
        cached.dimensions.margin.left
    } else {
        start_margin
    };
    let abs_outer_x = parent_border_origin.0 + x - margin_left;
    // Vertically by the cached box's own top margin: with a first child's
    // margin collapsed into it (`layout_block_box`) that is larger than the
    // CSS margin taffy reports.
    let abs_outer_y = parent_border_origin.1 + layout.location.y - cached.dimensions.margin.top;
    shift_layout_subtree(&mut cached, abs_outer_x, abs_outer_y);
    cached
}

/// The horizontal padding + borders (px parts) a content-box leaf's taffy
/// widths add to name its border box; 0 otherwise. See
/// `boundary_taffy_style`.
fn content_box_extra(node: &StyledNode) -> f32 {
    if matches!(keyword(node.value("box-sizing")), Some("border-box")) {
        return 0.0;
    }
    let padding = super::edge_sizes(node, "padding", 0.0);
    let border = super::edge_sizes(node, "border", 0.0);
    padding.left + padding.right + border.left + border.right
}

/// The padding and border that the widths in taffy's `style` of `node` leave
/// out: that of a content box taffy lays out itself.
fn edges_outside(node: &StyledNode, style: &Style) -> f32 {
    if !is_native_block(node) || !matches!(style.box_sizing, taffy::BoxSizing::ContentBox) {
        return 0.0;
    }
    let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
    edges.iter().map(|edge| edge.left + edge.right).sum()
}

/// Whether a percentage of its container keeps `node` narrower or wider.
fn has_percent_limits(node: &StyledNode) -> bool {
    has_percent(node, "max-width") || has_percent(node, "min-width")
}

/// The width taffy gives a boundary leaf before any flex or grid sizing:
/// its `width` (as [`boundary_taffy_style`] forwards it) clamped by
/// `max-width` then `min-width`. `None` = no length `width`, or a
/// percentage with no base. Taffy adds `beside` to a percentage.
fn taffy_declared_width(node: &StyledNode, base: Option<f32>, beside: f32) -> Option<f32> {
    let extra = content_box_extra(node);
    let resolve = |name: &str| {
        let length = length_like(node, name)?;
        if length.has_percent() {
            base.map(|base| length.resolve(base) + beside)
        } else {
            // In the same box as `boundary_taffy_style` gives taffy, which
            // takes a percentage for the border box where it is no item of a
            // row.
            Some(length.resolve(0.0) + extra)
        }
    };
    // A replaced element with no `width` is sized by its natural width,
    // which `boundary_taffy_style` hands taffy as the leaf's width — so a
    // flex row that shrinks or grows it is reconciled the same way.
    let mut width = resolve("width").or_else(|| {
        super::inline::is_replaced(node)
            .then(|| own_leaf_width(node).map(|width| width + extra))
            .flatten()
    })?;
    if let Some(max) = resolve("max-width") {
        width = width.min(max);
    }
    if let Some(min) = resolve("min-width") {
        width = width.max(min);
    }
    Some(width)
}

/// An absolute box: it asks for no room where it is.
fn is_out_of_flow_box(lb: &LayoutBox) -> bool {
    super::box_styled_node(lb).is_some_and(super::is_out_of_flow)
}

fn border_box_width(lb: &LayoutBox) -> f32 {
    let d = &lb.dimensions;
    d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right
}

fn edge_from_taffy(rect: &TaffyRect<f32>) -> EdgeSizes {
    EdgeSizes {
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::layout_via_taffy;
    use crate::{css, html, layout::layout_tree, style};

    fn styled_root(html_source: &str, css_source: &str) -> style::StyledNode {
        let document = html::parse(html_source).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(css_source).unwrap();
        style::style_tree(&document, root, &[stylesheet])
    }

    #[test]
    fn taffy_matches_legacy_for_leaf_block() {
        // Single empty <div> with explicit width/height/margin/padding/border.
        // The taffy bridge should produce the same content rect and edge
        // sizes as the legacy block algorithm.
        let styled = styled_root(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 120px;
                    height: 60px;
                    margin: 8px;
                    padding: 6px;
                    border: 2px solid black;
                }
            "#,
        );

        let legacy = layout_tree(&styled, 800.0);
        let bridged =
            layout_via_taffy(&styled, 800.0, None).expect("leaf block must be supported in 4.3b");

        assert_eq!(legacy.dimensions.content, bridged.dimensions.content);
        assert_eq!(legacy.dimensions.padding, bridged.dimensions.padding);
        assert_eq!(legacy.dimensions.border, bridged.dimensions.border);
        assert_eq!(legacy.dimensions.margin, bridged.dimensions.margin);
    }

    #[test]
    fn taffy_routes_inline_flow_subtree_through_boundary() {
        // 4.3.1: a block parent with an inline-flow `<p>` child stays native
        // at the parent level; the `<p>` becomes a boundary leaf measured by
        // the legacy block algorithm. The bridged output must match legacy.
        let styled = styled_root(
            r#"<div id="root"><p>One</p></div>"#,
            r#"#root { width: 300px; } p { font-size: 16px; }"#,
        );
        let legacy = layout_tree(&styled, 800.0);
        let bridged = layout_via_taffy(&styled, 800.0, None)
            .expect("element root always routes through taffy after 4.3.1");
        assert_eq!(legacy.dimensions.content, bridged.dimensions.content);
        assert_eq!(legacy.children.len(), bridged.children.len());
        assert_eq!(
            legacy.children[0].dimensions.content,
            bridged.children[0].dimensions.content
        );
    }

    #[test]
    fn taffy_routes_table_through_boundary() {
        // 4.3.4: tables are deliberately a boundary case — verify the
        // bridge produces output identical to the legacy table layout for a
        // simple 2x2 table with explicit cell content widths.
        let styled = styled_root(
            r#"<table id="t">
                <tr><td class="c"></td><td class="c"></td></tr>
                <tr><td class="c"></td><td class="c"></td></tr>
            </table>"#,
            r#"
                #t { display: table; width: 200px; }
                tr { display: table-row; }
                td.c { display: table-cell; width: 100px; height: 30px; }
            "#,
        );
        let legacy = layout_tree(&styled, 800.0);
        let bridged = layout_via_taffy(&styled, 800.0, None)
            .expect("element root always routes through taffy");
        assert_eq!(legacy.dimensions.content, bridged.dimensions.content);
        assert_eq!(legacy.children.len(), bridged.children.len());
    }

    #[test]
    fn taffy_handles_relative_position_with_px_offsets() {
        // 4.3e: position:relative with non-percent inset now routes through
        // taffy. taffy positions the box statically and shifts by inset —
        // same end result as the legacy post-pass.
        let styled = styled_root(
            r#"<div id="root"><div class="box"></div></div>"#,
            r#"
                #root { width: 200px; }
                .box { position: relative; left: 30px; top: 12px; height: 10px; }
            "#,
        );
        let legacy = layout_tree(&styled, 800.0);
        let bridged = layout_via_taffy(&styled, 800.0, None)
            .expect("relative + px inset must be supported in 4.3e");
        assert_eq!(
            legacy.children[0].dimensions.content,
            bridged.children[0].dimensions.content
        );
    }

    #[test]
    fn taffy_handles_nested_block_subtree() {
        // 4.3d: empty nested blocks (no text) route through taffy and
        // produce identical geometry to the legacy block algorithm.
        let styled = styled_root(
            r#"<div id="outer"><div class="inner"></div><div class="inner"></div></div>"#,
            r#"
                #outer { width: 200px; padding: 10px; }
                .inner { height: 30px; margin: 5px 0; border: 1px solid black; }
            "#,
        );
        let legacy = layout_tree(&styled, 800.0);
        let bridged = layout_via_taffy(&styled, 800.0, None)
            .expect("nested block subtree must be supported in 4.3d");

        assert_eq!(legacy.dimensions.content, bridged.dimensions.content);
        assert_eq!(legacy.children.len(), bridged.children.len());
        for (a, b) in legacy.children.iter().zip(bridged.children.iter()) {
            assert_eq!(a.dimensions.content, b.dimensions.content);
            assert_eq!(a.dimensions.margin, b.dimensions.margin);
            assert_eq!(a.dimensions.border, b.dimensions.border);
        }
    }
}
