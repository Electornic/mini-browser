//! How narrow a flex or grid item may get: the min-content width of what is
//! in it (CSS Sizing 3 §5.1), its longest word most of the time. The
//! intrinsic-size probe lays an item out at no width at all, where its words
//! break — it says how tall that is, not how wide.
//!
//! What isn't known counts for nothing, so an answer may be too small (a
//! picture that says no size) but not too large.

use super::inline::{
    BlockChild, SizeKind, group_block_children, is_forced_break, is_inline_block, is_inline_node,
    is_replaced, is_splittable_inline, measure_inline_text, memoized_size,
    min_width_of_unwrapped_lines, text_never_wraps, uses_inline_flow,
};
use super::{
    Rect, clamp_width, collapsed_text, content_width_value, edge_sizes, has_float, has_percent,
    intrinsic_width, is_display_none, is_document_white_space, is_layout_whitespace_text,
    is_out_of_flow,
};
use crate::css::{Unit, Value};
use crate::dom::{ElementData, NodeType};
use crate::style::StyledNode;

/// The content width a flex item doesn't shrink below by itself (its
/// automatic minimum size, css-flexbox §4.5). 0 when it says how narrow it
/// may be, or clips what overflows it.
pub(super) fn automatic_min_width(node: &StyledNode, containing_width: f32) -> f32 {
    let natural = if !is_replaced(node) {
        None
    } else if !has_percent(node, "width") && content_width_value(node, "width", 0.0).is_some() {
        width_of_the_picture(node)
    } else {
        natural_width(node)
    };
    automatic_min_width_of(node, containing_width, natural)
}

/// [`automatic_min_width`] where a picture is `natural` wide when nothing
/// says a width.
pub(super) fn automatic_min_width_of(
    node: &StyledNode,
    containing_width: f32,
    natural: Option<f32>,
) -> f32 {
    let is = |name: &str, values: [&str; 2]| match node.value(name) {
        None => true,
        Some(Value::Keyword(keyword)) => values.contains(&keyword.as_str()),
        Some(_) => false,
    };
    // (The words that are no lengths aren't supported: they are at least as
    // wide as `auto`.)
    let says_length = !matches!(node.value("min-width"), None | Some(Value::Keyword(_)));
    if says_length
        || fills_its_room(node)
        || !["overflow", "overflow-x", "overflow-y"]
            .iter()
            .all(|name| is(name, ["visible", "clip"]))
    {
        return 0.0;
    }
    let declared = content_width_value(node, "width", containing_width);
    let width = if is_player(node) {
        let own = width_of_a_player(node);
        let by_itself = own.filter(|_| says_no_width(node)).unwrap_or(0.0);
        declared.map_or(by_itself, |width| {
            // (That share of a height is `auto` in most rows.)
            width.min(own.unwrap_or(PLAYER_WIDTH))
        })
    } else if is_replaced(node) && has_percent(node, "width") {
        // The percentage doesn't make it keep more than its own width.
        natural.unwrap_or(0.0).min(declared.unwrap_or(0.0))
    } else if is_replaced(node) {
        // (One drawn larger than it is may shrink back to that.)
        let width = declared
            .unwrap_or(f32::INFINITY)
            .min(natural.unwrap_or(f32::INFINITY));
        if width.is_finite() { width } else { 0.0 }
    } else {
        content_min(node).min(declared.unwrap_or(f32::INFINITY))
    };
    if containing_width > 0.0 {
        clamp_width(node, width, containing_width)
    } else {
        limited(node, width)
    }
}

/// The least border-box width of a form control in a row, which taffy sees as
/// a box with nothing in it. `None`: not a control, or it says its own.
pub(super) fn control_min_width(node: &StyledNode) -> Option<f32> {
    control_min(node)?;
    let padding = edge_sizes(node, "padding", 0.0);
    let border = edge_sizes(node, "border", 0.0);
    let content = automatic_min_width(node, 0.0);
    (content > 0.0).then_some(content + padding.left + padding.right + border.left + border.right)
}

/// The border-box width that a px `flex-basis` gives an item of a row that
/// doesn't shrink, or its automatic minimum if that is more. Taffy counts
/// less of it where it looks for the least width of the row.
pub(super) fn unshrinking_width(item: &StyledNode) -> Option<f32> {
    let says_basis = matches!(item.value("flex-basis"), Some(Value::Length(_, Unit::Px)));
    let least = matches!(
        item.value("min-width"),
        None | Some(Value::Keyword(_) | Value::Length(_, Unit::Px))
    );
    if !says_basis
        || !least
        || super::flex::flex_shrink(item) > 0.0
        || has_percent(item, "max-width")
        || is_replaced(item)
        || super::table::is_table_container(item)
        || control_min(item).is_some()
        || !content_min_is_known(item)
    {
        return None;
    }
    let (left, right) = edges(item);
    let least = left + automatic_min_width(item, 0.0) + right;
    let width = super::flex::row_item_max_content_contribution(item, least, 0.0);
    let margin = edge_sizes(item, "margin", 0.0);
    Some(width - margin.left - margin.right).filter(|width| *width > 0.0)
}

/// The border-box width that a flex or grid item of taffy's doesn't shrink
/// below by itself, as this file has it. `None` where the item says it.
pub(super) fn automatic_border_min(item: &StyledNode) -> Option<f32> {
    if clips(item) || !matches!(item.value("min-width"), None | Some(Value::Keyword(_))) {
        return None;
    }
    // Its percentages are of a width that isn't known here, and hold it
    // narrower than that (css-flexbox §4.5). All of it is no limit.
    let part_of_it = |name: &str| {
        has_percent(item, name)
            && !matches!(item.value(name), Some(Value::Length(part, Unit::Percent)) if *part >= 100.0)
    };
    // (Taffy would take a `<select>` for as wide as its option.)
    let is_select = matches!(&item.node_type, NodeType::Element(e) if e.tag_name == "select");
    if !is_select && (part_of_it("width") || part_of_it("max-width")) {
        return None;
    }
    let content = if has_percent(item, "width") {
        limited(item, content_min(item))
    } else {
        min_width_in_taffy(item)
    };
    let inside = ["padding", "border"].map(|name| edge_sizes(item, name, 0.0));
    Some(
        content
            + inside
                .iter()
                .map(|edge| edge.left + edge.right)
                .sum::<f32>(),
    )
}

/// Whether a padding beside what is in `node` is a percentage, of a width that
/// isn't known here.
pub(super) fn pads_by_a_share(node: &StyledNode) -> bool {
    ["padding-left", "padding-right"]
        .iter()
        .any(|name| has_percent(node, name))
}

/// [`automatic_min_width`] in a row whose width isn't known. (An `<svg>` that
/// is a border box keeps the width it says where its padding is a percentage:
/// that would come out of the picture.)
pub(super) fn min_width_in_taffy(item: &StyledNode) -> f32 {
    let is_svg = matches!(&item.node_type, NodeType::Element(e) if e.tag_name == "svg");
    if is_svg && super::properties::is_border_box(item) && pads_by_a_share(item) {
        automatic_min_width_of(item, 0.0, natural_width(item))
    } else {
        automatic_min_width(item, 0.0)
    }
}

/// Whether an item of a row needs just its px `flex-basis`: it doesn't grow
/// from it, its content wants more, and nothing keeps it wider or narrower.
pub(super) fn needs_only_its_basis(item: &StyledNode) -> bool {
    let Some(basis) = super::flex::outer_px_basis(item, 0.0) else {
        return false;
    };
    let limit = content_width_value(item, "max-width", 0.0);
    let limit = limit.filter(|_| !has_percent(item, "max-width"));
    let limit = limit.unwrap_or(f32::INFINITY);
    let (left, right) = edges(item);
    super::flex::flex_grow(item) <= 0.0
        && automatic_min_width(item, 0.0) <= 0.0
        && left + limit + right > basis
        && left + content_min(item) + right > basis
}

/// The border-box `max-width` of an item of a row that doesn't shrink where
/// it is wider than that by itself: taffy takes its size before the limit
/// for the least it needs (css-flexbox §9.9.1 has it the other way round).
pub(super) fn capped_width(item: &StyledNode) -> Option<f32> {
    if super::flex::flex_shrink(item) > 0.0
        || !matches!(item.value("max-width"), Some(Value::Length(_, Unit::Px)))
        || ["width", "flex-basis", "min-width"]
            .iter()
            .any(|name| has_percent(item, name))
        || super::table::is_table_container(item)
    {
        return None;
    }
    let content = super::flex::outer_px_basis(item, 0.0).is_none().then(|| {
        content_width_value(item, "width", 0.0).unwrap_or_else(|| {
            if is_replaced(item) {
                natural_width(item).unwrap_or(0.0)
            } else {
                content_min(item)
            }
        })
    });
    let content = content.or_else(|| content_width_value(item, "flex-basis", 0.0))?;
    let limit = limited(item, content);
    let inside = ["padding", "border"].map(|name| edge_sizes(item, name, 0.0));
    let inside: f32 = inside.iter().map(|edge| edge.left + edge.right).sum();
    (limit < content).then_some(limit + inside)
}

/// A grid item's part in the least width of its column, with what is around
/// it: all of its px width if it says one (css-grid §6.6), nothing where a
/// percentage makes a picture narrower (it is of the column, not of
/// `containing_width`), else [`automatic_min_width`].
pub(super) fn automatic_outer_min(node: &StyledNode, containing_width: f32) -> f32 {
    let says_px = !has_percent(node, "width") && content_width_value(node, "width", 0.0).is_some();
    // (One of a ratio that clips what is in it holds nothing.)
    let is_of_its_own = says_max_content(node) || !clips(node) && width_of_its_own(node) > 0.0;
    if says_px || gives_way(node) || is_of_its_own {
        return outer_min(node);
    }
    let (left, right) = edges(node);
    // (A `<video>` that says no width is as wide as its column.)
    if says_no_width(node) {
        return (left + limited(node, 0.0) + right).max(0.0);
    }
    // (Its own `min-width` is that least width.)
    let least = limited(node, automatic_min_width(node, containing_width));
    (left + least + right).max(0.0)
}

/// A picture's width where nothing says one. (`None` with a percentage of a
/// height, which isn't known here: the width goes with it.)
pub(super) fn natural_width(node: &StyledNode) -> Option<f32> {
    let tall = ["height", "min-height", "max-height"];
    let known = !tall.iter().any(|name| has_percent(node, name));
    known
        .then(|| super::ratio_content_width(node, 0.0).or_else(|| intrinsic_width(node)))
        .flatten()
}

/// How wide a `<video>` is that hasn't said.
pub(super) const PLAYER_WIDTH: f32 = 300.0;

/// How wide the player `node` is by itself: its height, or a limit of that, and
/// its ratio say another width. `None` where that is so much of a height that
/// isn't known here.
pub(super) fn width_of_a_player(node: &StyledNode) -> Option<f32> {
    let has_share = ["height", "min-height", "max-height"]
        .iter()
        .any(|name| has_percent(node, name));
    if has_share && super::aspect_ratio(node).is_some() {
        return None;
    }
    super::ratio_content_width(node, 0.0)
        .or_else(|| super::properties::width_by_height_limits(node, PLAYER_WIDTH))
        .or(Some(PLAYER_WIDTH))
}

/// Whether `node` is replaced, but laid out as a box with nothing in it. (An
/// `<object>` with no `data`, or an empty one, is a box of what is in it.)
pub(super) fn is_player(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element) if match element.tag_name.as_str() {
        "object" => element.attributes.get("data").is_some_and(|data| !data.is_empty()),
        tag => matches!(tag, "video" | "embed"),
    })
}

/// Whether there is something in the player `node` for one that can't show it: a
/// text, a link.
pub(super) fn has_a_fallback(node: &StyledNode) -> bool {
    let is_empty = |child: &StyledNode| {
        super::is_layout_whitespace_text(child)
            || matches!(child.node_type, NodeType::Element(_)) && child.children.is_empty()
    };
    is_player(node) && !node.children.iter().all(is_empty)
}

/// The natural width of a picture or a `<video>`, 0 where it isn't known.
pub(super) fn own_width_of_a_picture(node: &StyledNode) -> f32 {
    if is_player(node) {
        return PLAYER_WIDTH;
    }
    natural_width(node).unwrap_or(0.0)
}

/// [`natural_width`] of a picture that says another width in CSS. That
/// overrides an `<img>`'s `width` attribute, so what counts is the picture
/// itself. `None` until it has loaded.
fn width_of_the_picture(node: &StyledNode) -> Option<f32> {
    let own = match &node.node_type {
        NodeType::Element(svg) if svg.tag_name == "svg" => {
            super::properties::svg_width_by_itself(node, svg)
        }
        _ => None,
    };
    let is_img = matches!(&node.node_type, NodeType::Element(e) if e.tag_name == "img");
    if !is_img {
        return natural_width(node).map(|width| own.unwrap_or(width));
    }
    let width = super::images::natural_size(node)?.0;
    natural_width(node)?;
    super::ratio_content_width(node, 0.0)
        .or_else(|| Some(super::transfer_height_limits(node, width)))
}

/// The min-content width of what is in `node`, whatever width it has.
pub(super) fn content_min(node: &StyledNode) -> f32 {
    memoized_size(node, 0.0, SizeKind::MinContent, || Rect {
        width: compute_content_min(node),
        ..Rect::default()
    })
    .width
}

/// Whether a flex item in the last layout has the px width it says and room
/// for its longest word to spare: then nothing in its row had to shrink, and
/// what is in it changes no width.
pub(crate) fn has_all_its_px_width(laid: &super::LayoutBox, node: &StyledNode) -> bool {
    let Some(own) = content_width_value(node, "width", 0.0) else {
        return false;
    };
    (laid.dimensions.content.width - own).abs() < 0.01
        && super::inline::with_inline_size_memo(|| content_min(node)) + 0.01 < own
}

/// Whether [`content_min`] of `node` is all of it: nothing in there counted
/// for less than it needs (see the top of this file).
pub(super) fn content_min_is_known(node: &StyledNode) -> bool {
    let known = memoized_size(node, 0.0, SizeKind::MinContentKnown, || Rect {
        width: f32::from(u8::from(compute_is_known(node))),
        ..Rect::default()
    });
    known.width > 0.0
}

/// [`content_min_is_known`] of the lines `children` make.
pub(super) fn lines_min_is_known(children: &[StyledNode]) -> bool {
    children.iter().all(child_is_known)
}

fn child_is_known(child: &StyledNode) -> bool {
    let has_width = |child| content_width_value(child, "width", 0.0).is_some();
    matches!(child.node_type, NodeType::Text(_))
        || is_display_none(child)
        || is_out_of_flow(child)
        || gives_way(child)
        || match is_replaced(child) {
            true => has_width(child) || natural_width(child).is_some(),
            false => {
                has_width(child) && !has_percent(child, "width") || content_min_is_known(child)
            }
        }
}

fn compute_is_known(node: &StyledNode) -> bool {
    let is_table = !node.children.is_empty()
        && matches!(node.value("display"), Some(Value::Keyword(keyword)) if matches!(keyword.as_str(), "table" | "inline-table"));
    let is_grid = super::grid::is_grid_container(node) && !super::grid::is_one_column_grid(node);
    // (A ratio makes a width of a height, which isn't known here.)
    super::aspect_ratio(node).is_none()
        && !is_table
        && !is_grid
        && lines_min_is_known(&node.children)
}

/// [`content_min_is_known`] of a grid item, where tables and grids in it
/// count too: [`content_min`] has the width that their columns need.
pub(super) fn item_min_is_known(item: &StyledNode) -> bool {
    let is_row = super::flex::is_flex_container(item) && !super::flex::is_column_flex(item);
    child_is_known(item)
        || !is_replaced(item)
            && no_width_of_an_unknown_height(item)
            && item.children.iter().all(|child| {
                // (One that its row stretches is as wide as that makes it,
                // where it says no width itself.)
                let is_stretched = is_row
                    && !is_replaced(child)
                    && super::aspect_ratio(child).is_some()
                    && !child_is_known(child)
                    && !says_length(child, "width")
                    && !says_length(child, "flex-basis")
                    && width_of_its_own(child) <= 0.0;
                !is_stretched && item_min_is_known(child)
            })
}

/// Whether `node` says a length for `name`, a percentage or not.
fn says_length(node: &StyledNode, name: &str) -> bool {
    !matches!(node.value(name), None | Some(Value::Keyword(_)))
}

/// Whether no ratio makes a width of a height that isn't known here: `node`
/// has none, or its height is a px one or its content's.
fn no_width_of_an_unknown_height(node: &StyledNode) -> bool {
    let says = |name: &str| !matches!(node.value(name), None | Some(Value::Keyword(_)));
    super::aspect_ratio(node).is_none()
        || !says("min-height")
            && !says("max-height")
            && (!says("height") || matches!(node.value("height"), Some(Value::Length(_, Unit::Px))))
}

/// The width of a text field of 20 characters, which the row it is in can't
/// go below: about Chrome's default one. (Ours starts wider, whatever its
/// `size` says, `style::defaults`.)
const FIELD_MIN: f32 = 150.0;

/// The min-content width of a form control that has no content to count: a
/// button's label and a `<select>`'s option, which don't wrap, or the width
/// the control has by itself.
pub(super) fn control_min(node: &StyledNode) -> Option<f32> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    match element.tag_name.to_ascii_lowercase().as_str() {
        // (A percentage makes them as narrow as they have to be, whatever
        // text is in them.)
        "select" if gives_way(node) => Some(0.0),
        "input" if gives_way(node) && intrinsic_width(node).is_some() => Some(0.0),
        "input" => Some(intrinsic_width(node).unwrap_or_else(|| own_field_width(node, element))),
        "textarea" => Some(own_field_width(node, element)),
        "select" => Some(super::inline::natural_width_of_children(node)),
        _ => None,
    }
}

/// (Nothing with a percentage: that makes it as narrow as it has to be.)
fn own_field_width(node: &StyledNode, element: &ElementData) -> f32 {
    if has_percent(node, "width") {
        return 0.0;
    }
    let own = || auto_field_width(node).unwrap_or(0.0);
    content_width_value(node, "width", 0.0)
        .map_or_else(own, |width| width.min(field_width(element)))
}

/// The width of a field that says none.
pub(super) fn auto_field_width(node: &StyledNode) -> Option<f32> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    let is = |name: &str| element.tag_name.eq_ignore_ascii_case(name);
    let is_field = is("textarea") || is("input") && intrinsic_width(node).is_none();
    let width = is_field.then(|| field_width(element))?;
    let kind = element.attributes.get("type").map(|kind| kind.trim());
    if kind.is_some_and(|kind| {
        ["checkbox", "radio"]
            .iter()
            .any(|it| kind.eq_ignore_ascii_case(it))
    }) {
        // That is all of the control: it has no padding or border around it.
        let around = ["border", "padding"].map(|name| edge_sizes(node, name, 0.0));
        let around = around
            .iter()
            .map(|edge| edge.left + edge.right)
            .sum::<f32>();
        return Some((width - around).max(0.0));
    }
    Some(width)
}

/// How wide an `<input>` or `<textarea>` is by itself, about as in Chrome.
fn field_width(element: &ElementData) -> f32 {
    let attribute = |name: &str| element.attributes.get(name).map(|value| value.trim());
    let characters = |name: &str| {
        let count = attribute(name).and_then(|count| count.parse::<u16>().ok());
        let count = count.filter(|count| *count > 0).unwrap_or(20);
        FIELD_MIN.min(f32::from(count) * FIELD_MIN / 20.0)
    };
    let kind = attribute("type").unwrap_or("").to_ascii_lowercase();
    match kind.as_str() {
        _ if element.tag_name.eq_ignore_ascii_case("textarea") => characters("cols"),
        "checkbox" | "radio" => 13.0,
        "date" | "month" | "week" => 110.0,
        "time" => 80.0,
        "color" => 44.0,
        "range" => 129.0,
        "image" => 0.0,
        "number" | "file" | "datetime-local" => FIELD_MIN,
        _ => characters("size"),
    }
}

/// [`outer_min_of`] of an item of a row: a field as wide as they are here by
/// default (`style::defaults`) gets narrower in it, to its own width. A px
/// `flex-basis` is the most of one that doesn't grow and the least of one
/// that doesn't shrink (css-flexbox §9.9.1; one by its content is its
/// min-content width here, §9.2 step 3C, even where it doesn't shrink: WPT
/// `css-flexbox/intrinsic-size/row-001`).
fn row_item_min(item: &StyledNode) -> f32 {
    let mut width = outer_min_of_item(item);
    if gives_way(item) {
        return width;
    }
    if let Some(basis) = super::flex::outer_px_basis(item, 0.0) {
        if super::flex::flex_grow(item) <= 0.0 {
            let (left, right) = edges(item);
            // (As in `outer_min_of_item`.)
            let gives = says_no_width(item) && has_percent(item, "max-width");
            let least = if gives {
                0.0
            } else {
                automatic_min_width(item, 0.0)
            };
            width = width.min(basis.max(left + least + right));
        }
        if super::flex::flex_shrink(item) <= 0.0 {
            width = width.max(basis);
        }
        return width;
    }
    field_at_its_own(item, width)
}

/// [`outer_min_of`] an item of a row that wraps: it can be alone on a line.
fn wrapped_item_min(item: &StyledNode) -> f32 {
    field_at_its_own(item, outer_min_of_item(item))
}

/// [`outer_min_of`] an item of a row: a `<video>` that says no width is as wide
/// as it is by itself there.
fn outer_min_of_item(item: &StyledNode) -> f32 {
    let width = outer_min_of(item, content_min);
    // (A percentage makes it as narrow as nothing here, as in [`gives_way`].)
    if !says_no_width(item) || has_percent(item, "max-width") {
        return width;
    }
    let (left, right) = edges(item);
    let own = width_of_a_player(item).unwrap_or(0.0);
    width.max(left + limited(item, own) + right)
}

/// Whether `node` is a [player](is_player) that says no width. (One [of its
/// room](is_player_of_its_room) does.)
pub(super) fn says_no_width(node: &StyledNode) -> bool {
    is_player_of_no_length(node) && !is_player_of_its_room(node)
}

/// Whether `node` is a [player](is_player) that says no length, but is as wide
/// as its room or no wider: that may be narrower than it is by itself.
pub(super) fn is_player_of_its_room(node: &StyledNode) -> bool {
    is_player_of_no_length(node)
        && (super::fills_its_room(node) || super::is_stretch(node, "max-width"))
}

fn is_player_of_no_length(node: &StyledNode) -> bool {
    is_player(node) && matches!(node.value("width"), None | Some(Value::Keyword(_)))
}

/// `width` of an item of a row, less what a field is wider here by default
/// (`style::defaults`) than by itself.
fn field_at_its_own(item: &StyledNode, width: f32) -> f32 {
    let by_default = matches!(item.value("width"), Some(Value::Length(200.0, Unit::Px)));
    if !by_default || gives_way(item) || super::flex::flex_shrink(item) <= 0.0 {
        return width;
    }
    let content = content_width_value(item, "width", 0.0).map(|width| limited(item, width));
    match (auto_field_width(item), content) {
        (Some(own), Some(content)) => width - (content - limited(item, own)).max(0.0),
        _ => width,
    }
}

fn compute_content_min(node: &StyledNode) -> f32 {
    if matches!(node.node_type, NodeType::Text(_)) {
        return lines_min(std::slice::from_ref(node), 0.0, 0.0);
    }
    if let Some(width) = control_min(node) {
        return width;
    }
    if super::table::is_table_container(node) && super::table::has_rows(node) {
        return super::table::table_min_width(node);
    }
    if super::flex::is_flex_container(node) {
        let items = node
            .children
            .iter()
            .filter(|child| {
                !is_display_none(child)
                    && !is_out_of_flow(child)
                    && !is_layout_whitespace_text(child)
            })
            .collect::<Vec<_>>();
        if super::flex::is_column_flex(node) {
            let widths = items.iter().map(|item| outer_min_of(item, content_min));
            return widths.fold(0.0, f32::max);
        }
        if super::flex::wraps(node) {
            let widths = items.iter().map(|item| wrapped_item_min(item));
            return widths.fold(0.0, f32::max);
        }
        let widths = items.iter().map(|item| row_item_min(item));
        let (width, count) = widths.fold((0.0, 0_usize), |(sum, n), item| (sum + item, n + 1));
        let gaps = super::flex::row_flex_gap(node, 0.0) * count.saturating_sub(1) as f32;
        return (width + gaps).max(0.0);
    }
    if super::grid::is_grid_container(node) {
        let items = super::taffy_bridge::places(node)
            .then(|| super::grid::items_in_taffy_columns(node))
            .flatten()
            .unwrap_or_else(|| super::grid::items_in_columns(node));
        let count = items.iter().map(|(range, _)| range.end).max();
        let columns = super::grid::Columns::of(node).at_least(count.unwrap_or(0));
        let gap = super::flex::gap_px(node, "column-gap", None);
        let automatic = |item: &StyledNode| automatic_outer_min(item, 0.0);
        let width = columns.min_width_for(&items, gap, outer_min, outer_max, automatic);
        return width + columns.gaps(gap);
    }
    // The first word is that far in.
    let mut indent = super::block::text_indent(node, 0.0).max(0.0);
    if uses_inline_flow(node) {
        // Only a `<br>` ends a line that doesn't wrap.
        if text_never_wraps(node) {
            return min_width_of_unwrapped_lines(&node.children, indent);
        }
        return lines_min(&node.children, indent, 0.0);
    }
    group_block_children(&node.children)
        .into_iter()
        .map(|group| match group {
            BlockChild::InlineRun(range) => {
                let indent = std::mem::take(&mut indent);
                if text_never_wraps(node) {
                    min_width_of_unwrapped_lines(&node.children[range], indent)
                } else {
                    lines_min(&node.children[range], indent, 0.0)
                }
            }
            BlockChild::Single(i) => outer_min_in_block(&node.children[i]),
        })
        .fold(0.0, f32::max)
}

/// The min-content width of what is in a `<button>` with `display: flex`, or an
/// `<a>` that has a `<br>` too. Those are laid out on a line (`is_inline_node`),
/// their children side by side whatever the direction, up to a `<br>`. `None` for
/// anything else.
pub(super) fn flex_on_a_line_min(node: &StyledNode) -> Option<f32> {
    if !super::flex::is_flex_container(node) || !is_inline_node(node) || is_inline_block(node) {
        return None;
    }
    let lines = node.children.split(is_forced_break);
    Some(
        lines
            .map(|line| line.iter().map(outer_min_on_line).sum())
            .fold(0.0, f32::max),
    )
}

/// `node`'s min-content width around its margins, as one box.
pub(super) fn outer_min(node: &StyledNode) -> f32 {
    outer_min_of(node, content_min).max(0.0)
}

/// [`outer_min`] of a block in a block. A table cell says how wide it wants to
/// be there, not how wide it has to be (`table::table_min_width`,
/// `block::used_content_width`).
fn outer_min_in_block(node: &StyledNode) -> f32 {
    let width = outer_min(node);
    if !super::block::wants_its_width(node) {
        return width;
    }
    let (left, right) = edges(node);
    width.min(left + limited(node, content_min(node)) + right)
}

/// `node`'s max-content width around its margins, as one box.
pub(super) fn outer_max(node: &StyledNode) -> f32 {
    let content = |node: &StyledNode| {
        super::inline::inline_block_shrink_to_fit_width(node, super::MAX_CONTENT_WIDTH)
    };
    outer_min_of(node, content).max(outer_min(node))
}

/// [`outer_min`] with its content measured by `content_min`, below 0 where
/// its negative margins are wider than the rest.
fn outer_min_of(node: &StyledNode, content_min: impl Fn(&StyledNode) -> f32) -> f32 {
    if is_display_none(node) || is_out_of_flow(node) || is_layout_whitespace_text(node) {
        return 0.0;
    }
    if gives_way(node) {
        // (Not below a px `min-width`, CSS Sizing 3 §5.2.2.)
        let least = limited(node, 0.0);
        let (left, right) = edges(node);
        return left + least + right;
    }
    let declared = content_width_value(node, "width", 0.0).filter(|_| !has_percent(node, "width"));
    let content = match declared {
        // A table grows past its own width.
        Some(width) if super::table::is_table_container(node) => width.max(content_min(node)),
        Some(width) => width,
        None if is_replaced(node) => natural_width(node).unwrap_or(0.0),
        None => match width_of_its_own(node) {
            // Its ratio says how wide it is, whatever it clips (CSS Sizing 4
            // §5.1.2).
            own if own > 0.0 && clips(node) => own,
            own => content_min(node).max(own),
        },
    };
    let content = limited(node, content);
    let (left, right) = edges(node);
    left + content + right
}

/// The border-box width that its ratio gives a box of a px height and no width
/// of its own: more where what is in it needs that and isn't clipped (CSS
/// Sizing 4 §5.1.2).
pub(super) fn ratio_border_box(node: &StyledNode) -> Option<f32> {
    let says_width = !matches!(node.value("width"), None | Some(Value::Keyword(_)));
    if says_width || says_max_content(node) || is_replaced(node) {
        return None;
    }
    let own = Some(width_of_its_own(node)).filter(|own| *own > 0.0)?;
    let least = if clips(node) {
        own
    } else {
        own.max(content_min(node))
    };
    let edges = ["padding", "border"].map(|name| edge_sizes(node, name, 0.0));
    let edges: f32 = edges.iter().map(|edge| edge.left + edge.right).sum();
    Some(limited(node, least) + edges)
}

fn says_max_content(node: &StyledNode) -> bool {
    matches!(node.value("width"), Some(Value::Keyword(keyword)) if keyword == "max-content")
}

/// Whether `node` cuts off what is wider than it (a scroll container).
pub(super) fn clips(node: &StyledNode) -> bool {
    ["overflow", "overflow-x", "overflow-y"].iter().any(|name| {
        matches!(node.value(name), Some(Value::Keyword(keyword)) if !matches!(keyword.as_str(), "visible" | "clip"))
    })
}

/// The content width of a box that is `max-content` wide, or as its ratio
/// makes it of its px height, however narrow what is in it gets. Else 0.
fn width_of_its_own(node: &StyledNode) -> f32 {
    if says_max_content(node) {
        return super::inline::inline_block_shrink_to_fit_width(node, super::MAX_CONTENT_WIDTH);
    }
    match node.value("height") {
        Some(Value::Length(_, Unit::Px)) => super::properties::ratio_content_width(node, 0.0),
        _ => None,
    }
    .unwrap_or(0.0)
}

/// [`outer_min`] of what is on a line. The width of a plain inline doesn't
/// apply there (CSS 2.1 §10.2), which an item of a flex box or a grid isn't.
fn outer_min_on_line(node: &StyledNode) -> f32 {
    let width = outer_min(node);
    // (A float is a block.)
    if is_out_of_flow(node) || has_float(node) {
        return width;
    }
    let says_px = !has_percent(node, "width") && content_width_value(node, "width", 0.0).is_some();
    if !says_px || !is_splittable_inline(node) || !is_inline_node(node) {
        return width;
    }
    let (left, right) = edges(node);
    width.max(left + limited(node, content_min(node)) + right)
}

/// Whether `node` is a picture or a form control that a percentage makes
/// narrower: it can be as narrow as nothing (CSS Sizing 3 §5.2.2). So can an
/// `<svg>` with a ratio alone, which is as wide as there is room.
pub(super) fn gives_way(node: &StyledNode) -> bool {
    let is_control = matches!(&node.node_type, NodeType::Element(element) if matches!(
        element.tag_name.to_ascii_lowercase().as_str(),
        "input" | "select" | "textarea" | "button" | "video" | "meter" | "progress"
    ));
    (is_replaced(node) || is_control)
        && (has_percent(node, "width") || has_percent(node, "max-width") || fills_its_room(node))
}

/// Whether `node` is an `<svg>` with a `viewBox` and no size.
fn fills_its_room(node: &StyledNode) -> bool {
    super::properties::svg_fill_ratio(node).is_some()
}

/// Whether `node` is a `<button>`, which has words in it.
pub(super) fn is_button(node: &StyledNode) -> bool {
    matches!(&node.node_type, NodeType::Element(element)
        if element.tag_name.eq_ignore_ascii_case("button"))
}

/// `content` within `node`'s `min-width` and `max-width`. One that is a
/// percentage is of the width this helps to find, and limits nothing
/// (CSS Sizing 3 §5.2.1).
pub(super) fn limited(node: &StyledNode, content: f32) -> f32 {
    super::properties::with_intrinsic_probe(true, || clamp_width(node, content, 0.0))
}

/// The px margins, borders and padding on `node`'s sides.
fn edges(node: &StyledNode) -> (f32, f32) {
    ["margin", "border", "padding"]
        .map(|name| edge_sizes(node, name, 0.0))
        .iter()
        .fold((0.0, 0.0), |(left, right), edge| {
            (left + edge.left, right + edge.right)
        })
}

/// How narrow `node` gets on a line that doesn't wrap: a picture of a
/// percentage, a box or an inline that wraps again. `None` for what the line
/// goes on inside, and for what is as wide as it is measured.
pub(super) fn least_on_an_unwrapped_line(node: &StyledNode) -> Option<f32> {
    if matches!(node.node_type, NodeType::Text(_)) {
        return None;
    }
    if !has_float(node) && super::line_flow::flows_through(node, 0.0) {
        let (left, right) = edges(node);
        return (!text_never_wraps(node)).then(|| lines_min(&node.children, left, right));
    }
    if let Some(content) = flex_on_a_line_min(node) {
        return Some(outer_min_of(node, |_| content));
    }
    // (A `<button>` that is a grid is laid out on a line too.)
    let is_a_line = is_inline_node(node) && !is_inline_block(node);
    if super::grid::is_grid_container(node) && is_a_line {
        return None;
    }
    let least = outer_min_on_line(node);
    if !is_splittable_inline(node) || !is_a_line {
        return Some(least);
    }
    // Laid out as one box, which keeps the spaces of its texts.
    let around = if text_never_wraps(node) {
        let (left, right) = edges(node);
        left + super::inline::min_width_in_one_box(&node.children) + right
    } else {
        lines_min(std::slice::from_ref(node), 0.0, 0.0)
    };
    Some(least.max(around))
}

/// The longest unbreakable thing on the lines `children` make. `before` and
/// `after` are the edges of the inline elements around them.
pub(super) fn lines_min(children: &[StyledNode], before: f32, after: f32) -> f32 {
    // White space at the ends collapses away: the edges are next to what is
    // left.
    let on_a_line = |child: &StyledNode| {
        !is_display_none(child) && !is_out_of_flow(child) && !is_layout_whitespace_text(child)
    };
    let first = children.iter().position(on_a_line);
    let last = children.iter().rposition(on_a_line);
    let mut longest = 0.0_f32;
    for (index, child) in children.iter().enumerate() {
        if !on_a_line(child) {
            continue;
        }
        let before = if Some(index) == first { before } else { 0.0 };
        let after = if Some(index) == last { after } else { 0.0 };
        let width = if let NodeType::Text(raw) = &child.node_type {
            text_min(child, raw, before, after)
        } else if has_float(child) {
            outer_min_on_line(child)
        } else if let Some(content) = flex_on_a_line_min(child) {
            before + outer_min_of(child, |_| content).max(0.0) + after
        } else if super::line_flow::flows_through(child, 0.0) {
            if text_never_wraps(child) {
                before + min_width_of_unwrapped_lines(std::slice::from_ref(child), 0.0) + after
            } else {
                let (left, right) = edges(child);
                lines_min(&child.children, before + left, after + right)
            }
        } else if is_splittable_inline(child) && is_inline_node(child) {
            // Laid out as one box, which keeps the spaces of its texts.
            let spaces = child.children.iter().map(|text| match &text.node_type {
                NodeType::Text(raw) => {
                    let text_width = |t: &str| measure_inline_text(text, t);
                    let collapsed = collapsed_text(text, raw);
                    text_width(&collapsed) - text_width(collapsed.trim_matches(' '))
                }
                _ => 0.0,
            });
            let spaces = spaces.sum::<f32>();
            before + outer_min_on_line(child) + spaces + after
        } else {
            before + outer_min_on_line(child) + after
        };
        longest = longest.max(width);
    }
    longest
}

/// The longest word of a text — all of it when it doesn't wrap, the widest
/// letter when its words may break anywhere. (`overflow-wrap: break-word`
/// breaks them too, but not for this: CSS Text 3 §5.5.)
fn text_min(node: &StyledNode, raw: &str, before: f32, after: f32) -> f32 {
    let is = |name: &str, values: &[&str]| matches!(node.value(name), Some(Value::Keyword(keyword)) if values.contains(&keyword.as_str()));
    let breaks_anywhere =
        is("overflow-wrap", &["anywhere"]) || is("word-break", &["break-all", "break-word"]);
    // Without fonts (unit tests) nothing knows a word.
    if crate::font_system::shared_font_system().is_none() {
        return 0.0;
    }
    // (A text that doesn't wrap has no use for those.)
    let words_only = !breaks_anywhere;
    let mut seen = std::collections::HashSet::new();
    let text = collapsed_text(node, raw);
    let mut longest = 0.0_f32;
    let keeps_spaces = text_never_wraps(node) && !super::line_flow::collapsible_text(node);
    for line in text.split('\n') {
        let words = line.trim_matches(is_document_white_space);
        if words.is_empty() {
            continue;
        }
        if keeps_spaces {
            // `pre`: the line as written, its indentation with it.
            longest = longest.max(before + measure_inline_text(node, line) + after);
            continue;
        }
        let mut measure = |part: &str, before: f32, after: f32| {
            let starts = if text_never_wraps(node) {
                vec![0]
            } else {
                super::line_flow::wrap_starts(node, part, 0.0, words_only)
            };
            for row in super::line_flow::rows(&starts, part.len()) {
                let word = part[row.clone()].trim_matches(is_document_white_space);
                let edges = if row.start == 0 { before } else { 0.0 }
                    + if row.end == part.len() { after } else { 0.0 };
                if words_only || edges != 0.0 || seen.insert(word.to_string()) {
                    longest = longest.max(measure_inline_text(node, word) + edges);
                }
            }
            longest
        };
        if text_never_wraps(node) {
            measure(words, before, after);
        } else if words_only {
            // A long text has thousands of words, and only the longest counts:
            // the ones that may be that, from the longest on.
            let mut rest = parts_at_spaces(words);
            let last = rest.pop().unwrap_or_default();
            let first = rest.first().copied();
            if let Some(first) = first {
                measure(first, before, 0.0);
                measure(last, 0.0, after);
            } else {
                measure(last, before, after);
            }
            let size = super::inline::inline_font_size(node);
            // A page's own fonts can have letters of any width: there each one of
            // the text says its own. (Only those: asking for a letter can bring
            // the file it is in.)
            let own_fonts = crate::font_system::fonts_key() != 0;
            let mut letters = std::collections::HashMap::new();
            let mut at_most = |word: &str| {
                let ems = widest_in_ems(word);
                if !own_fonts || ems.is_infinite() {
                    return size * ems;
                }
                let mut buffer = [0; 4];
                word.chars()
                    .map(|c| {
                        let measured = || measure_inline_text(node, c.encode_utf8(&mut buffer));
                        *letters.entry(c).or_insert_with(measured) + 0.1
                    })
                    .sum()
            };
            let look = |c: char| if own_fonts { c } else { like_the_others(c) };
            let mut looks = std::collections::HashSet::new();
            let mut rest: Vec<(f32, &str)> = rest
                .into_iter()
                .skip(1)
                .flat_map(between_syllables)
                .filter(|word| looks.insert(word.chars().map(look).collect::<String>()))
                .map(|word| (at_most(word), word))
                .collect();
            rest.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut longest = 0.0;
            for (at_most, word) in rest {
                if at_most <= longest {
                    break;
                }
                longest = measure(word, 0.0, 0.0);
            }
        } else {
            let mut from = 0;
            while from < words.len() {
                let part = some_letters(&words[from..]);
                let end = from + part.len();
                let before = if from == 0 { before } else { 0.0 };
                let after = if end == words.len() { after } else { 0.0 };
                measure(part, before, after);
                from = end;
            }
        }
    }
    longest
}

/// `text` between its spaces, but not where a line may stay in one piece over
/// them: UAX #14 keeps `— —` together, and `) 〜` (LB13–LB17). Those are signs
/// before signs outside ASCII; the shaper says of the piece.
fn parts_at_spaces(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut last = None;
    for (at, c) in text.char_indices() {
        if is_document_white_space(c) {
            continue;
        }
        let spaces = last.map_or(at, |(end, _)| end)..at;
        let may_stay = last.is_some_and(|(_, last): (usize, char)| !last.is_alphanumeric())
            && !c.is_ascii()
            && like_the_others(c) == c;
        if !spaces.is_empty() && !may_stay {
            parts.push(&text[from..spaces.start]);
            from = at;
        }
        last = Some((at + c.len_utf8(), c));
    }
    parts.push(&text[from..]);
    parts
}

/// The start of `text`, one that breaks anywhere, up to a letter some hundred
/// bytes in. The shaper keeps the rows of its last text around and goes through
/// them all for the next: a row for each letter of a long text made measuring
/// them quadratic.
fn some_letters(text: &str) -> &str {
    let mut letters = text.char_indices().filter(|(_, c)| c.is_alphanumeric());
    let end = letters.find(|(at, _)| *at >= 200);
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

/// The parts of `word` between two Hangul syllables or two Chinese characters:
/// a line may end at any of those.
fn between_syllables(word: &str) -> impl Iterator<Item = &str> {
    let mut rest = word;
    std::iter::from_fn(move || {
        let mut before = None;
        let end = rest.char_indices().find(|&(_, c)| {
            let is_one = like_the_others(c) != c || matches!(c, '가' | '一');
            before.replace(is_one) == Some(true) && is_one
        });
        let (part, after) = rest.split_at(end.map_or(rest.len(), |(at, _)| at));
        rest = after;
        (!part.is_empty()).then_some(part)
    })
}

/// One Hangul syllable, or Chinese character, for all: they are as wide as each
/// other.
fn like_the_others(c: char) -> char {
    match c {
        '\u{ac00}'..='\u{d7a3}' => '가',
        '\u{4e00}'..='\u{9fff}' => '一',
        _ => c,
    }
}

/// How many ems `word` takes at most in the machine's fonts.
fn widest_in_ems(word: &str) -> f32 {
    let ems = |c: char| match c {
        'i' | 'j' | 'l' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.7,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 1.3,
        'a'..='z' => 0.8,
        ' '..='~' => 1.0,
        '\u{3131}'..='\u{318e}' | '\u{ac00}'..='\u{d7a3}' | '\u{4e00}'..='\u{9fff}' => 1.2,
        '\u{3041}'..='\u{30ff}' => 1.2,
        _ => f32::INFINITY,
    };
    word.chars().map(ems).sum()
}
