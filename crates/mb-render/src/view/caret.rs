use super::*;

/// Emits the blinking 1px caret that sits at the end of a focused
/// `<input>` or `<textarea>`'s value text. `visible` is the blink phase
/// (`BrowserState::caret_on` — the same one the address bar caret uses,
/// so both blinks stay in phase). Returns an empty Vec when no field is
/// focused or when the blink is in its "off" half; callers extend their
/// command list unconditionally and the empty case becomes a no-op paint.
///
/// `focused_node_id` is what links the styled-tree focus state to a
/// specific layout box — `BrowserState::focused_element()` hands this
/// NodeId over on each frame, so the caret follows DOM mutations
/// (renaming, moving the focused element) without going stale.
///
/// For a `<textarea>` the caret rides the *last* `\n`-delimited line:
/// y is offset by `font_size * (lines - 1)`, x is the measured width
/// of the trailing line. That mirrors how the value-text paint code
/// stacks lines top-to-bottom from the content origin.
pub fn caret_commands_for_focused_input(
    view: &DocumentView,
    focused_node_id: Option<NodeId>,
    visible: bool,
) -> Vec<render::DisplayCommand> {
    let Some(focused_id) = focused_node_id else {
        return Vec::new();
    };
    if !visible {
        return Vec::new();
    }
    match field_caret_local(view, focused_id) {
        Some(rect) => vec![bar_on_box(&view.transforms, focused_id, rect)],
        None => Vec::new(),
    }
}

/// A black bar `rect` (in `id`'s untransformed box coordinates) painted
/// where the box paints, through its matrix in the transform table (compat
/// round 7 1d): moved and scaled in place when the matrix keeps axes (as
/// the display list bakes those — `finalize_box_transform`), inside a
/// transform group under a rotation or skew.
fn bar_on_box(
    transforms: &TransformTable,
    id: NodeId,
    rect: layout::Rect,
) -> render::DisplayCommand {
    let matrix = transforms.matrix(id);
    if matrix.is_axis_aligned() {
        render::DisplayCommand::SolidRect(css::Color::BLACK, transformed_bounds(rect, matrix))
    } else {
        render::DisplayCommand::TransformGroup(
            matrix,
            vec![render::DisplayCommand::SolidRect(css::Color::BLACK, rect)],
        )
    }
}

/// A text field's painted value and where it is drawn: content box, the
/// text (bullets for a password — what the field paints), its font,
/// whether it is a `<textarea>`, and the value's origin
/// (`render::field_text_origin` — the same one the paint uses, compat
/// round 7 1d).
struct FieldText {
    value: String,
    font_size: f32,
    font_family: Option<String>,
    font_weight: u16,
    is_textarea: bool,
    origin: (f32, f32),
}

impl FieldText {
    fn width(&self, text: &str) -> f32 {
        let family = self.font_family.as_deref();
        render::measure_text_wrap_with_family(text, self.font_size, None, family, self.font_weight)
            .0
    }

    /// Where the end of `text`, a start of the value, lands: (x offset of the
    /// last line, y offset of that line). Single-line `<input>` keeps the
    /// caret at the end of the value on the glyph row; `<textarea>` rides the
    /// last `\n`-delimited line so a freshly-typed Enter parks the caret at
    /// the start of an empty next row.
    fn end(&self, text: &str) -> (f32, f32) {
        if self.is_textarea {
            let rows = text.split('\n').count();
            let last_line = text.rsplit('\n').next().unwrap_or("");
            (
                self.width(last_line),
                self.font_size * rows.saturating_sub(1) as f32,
            )
        } else {
            (self.width(text), 0.0)
        }
    }
}

fn field_text(view: &DocumentView, node: NodeId) -> Option<FieldText> {
    let input_box = find_focused_text_field_box(&view.layout_root, node)?;
    let styled = match &input_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => node,
        layout::BoxType::AnonymousBlock => return None,
    };
    // Pull the cascaded font-size and current value off the styled node so
    // the caret position uses the SAME font size that paint_self used to
    // draw the value text — otherwise wide-glyph fonts would put the caret
    // in the wrong column. Same text the field paints (bullets for
    // passwords), so the caret lands after what's visible.
    let NodeType::Element(elem) = &styled.node_type else {
        return None;
    };
    let is_textarea = elem.tag_name == "textarea";
    let value = render::field_display_value(elem).unwrap_or_else(|| {
        // (Nothing typed yet: the text it came with.)
        let Some(tree) = view.styled.as_ref().filter(|_| is_textarea) else {
            return String::new();
        };
        let nodes = layout::Nodes::of(tree, |_| true);
        let texts = nodes.get(styled).into_iter().flat_map(|n| &n.children);
        texts
            .filter_map(|c| match &c.node_type {
                NodeType::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    });
    let font_size = match styled.value("font-size") {
        Some(css::Value::Length(v, css::Unit::Px)) => *v,
        _ => 16.0,
    };
    Some(FieldText {
        value,
        font_size,
        font_family: layout::font_families(styled),
        font_weight: render::font_weight_value(styled),
        is_textarea,
        origin: render::field_text_origin(input_box.dimensions.content, font_size, is_textarea),
    })
}

/// The caret on the field's own box, before its transforms: a 1px bar
/// after the value, on the value's glyph row.
fn field_caret_local(view: &DocumentView, node: NodeId) -> Option<layout::Rect> {
    let field = field_text(view, node)?;
    let (x, y) = field.end(&field.value);
    Some(layout::Rect {
        x: field.origin.0 + x,
        // One font size tall in the middle of the glyph row, and 1px more
        // above and below, as the chrome caret has.
        y: field.origin.1 + y + render::raster::em_box_inset(field.font_size) - 1.0,
        width: 1.0,
        height: field.font_size + 2.0,
    })
}

/// The caret of the text field `node` where it paints (page coordinates,
/// unscrolled; its bounding box under a rotation). Also where the input
/// method's candidate window goes (compat round 5 1e —
/// `BrowserState::ime_request`).
pub fn field_caret_rect(view: &DocumentView, node: NodeId) -> Option<layout::Rect> {
    field_caret_local(view, node).map(|rect| view.transforms.map_rect(node, rect))
}

/// The underline under a composition in progress (compat round 5 1e, D8):
/// the last `composing` bytes of the field's value, which the input method
/// is still composing, underlined in the text colour, under the value's
/// glyph row. Nothing for a password field (its value paints as bullets —
/// the composition is never shown, and the IME is off there anyway).
pub fn composition_underline_commands(
    view: &DocumentView,
    node: NodeId,
    composing: &str,
) -> Vec<render::DisplayCommand> {
    let Some(field) = field_text(view, node) else {
        return Vec::new();
    };
    let (value, origin) = (&field.value, field.origin);
    if composing.is_empty() || !value.ends_with(composing) {
        return Vec::new();
    }
    let before = &value[..value.len() - composing.len()];
    let (start, row) = field.end(before);
    let (end, end_row) = field.end(value);
    // A composition spanning a line break underlines its last line only.
    let start = if end_row > row { 0.0 } else { start };
    vec![bar_on_box(
        &view.transforms,
        node,
        layout::Rect {
            x: origin.0 + start,
            y: origin.1 + end_row + field.font_size + 1.0,
            width: (end - start).max(1.0),
            height: 1.0,
        },
    )]
}

// Depth-first search for the layout box that backs the focused
// `<input>` or `<textarea>`: the layout box's `node_id` is the canonical
// identity — DOM mutations between the focus event and the next paint can
// move the same NodeId to a different position in the tree (insertBefore,
// etc.) and the caret has to follow.
fn find_focused_text_field_box(
    box_node: &layout::LayoutBox,
    focused_id: NodeId,
) -> Option<&layout::LayoutBox> {
    let is_focused_field = match &box_node.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => {
            node.node_id == focused_id
                && matches!(
                    &node.node_type,
                    NodeType::Element(elem) if elem.tag_name == "input" || elem.tag_name == "textarea"
                )
        }
        layout::BoxType::AnonymousBlock => false,
    };
    if is_focused_field {
        return Some(box_node);
    }
    for child in &box_node.children {
        if let Some(found) = find_focused_text_field_box(child, focused_id) {
            return Some(found);
        }
    }
    None
}

pub fn link_decoration_commands(
    links: &[LinkTarget],
    hovered_href: Option<&str>,
) -> Vec<render::DisplayCommand> {
    // Link underlines are drawn as separate commands so hover state can change them cheaply.
    links
        .iter()
        .filter(|link| link.underline)
        // A clip that hides the link hides its underline too.
        .filter(|link| link.clip.is_none_or(|c| c.width > 0.0 && c.height > 0.0))
        .map(|link| {
            let color = if hovered_href == Some(link.href.as_str()) {
                css::Color {
                    r: 180,
                    g: 60,
                    b: 140,
                    a: 255,
                }
            } else {
                css::Color {
                    r: 0,
                    g: 102,
                    b: 204,
                    a: 255,
                }
            };

            let underline = render::DisplayCommand::SolidRect(
                color,
                layout::Rect {
                    x: link.rect.x,
                    y: link.rect.y + link.rect.height.max(1.0) - 1.0,
                    width: link.rect.width.max(1.0),
                    height: 1.0,
                },
            );
            match link.clip {
                Some(clip) => render::DisplayCommand::ClipGroup(clip, vec![underline]),
                None => underline,
            }
        })
        .collect()
}
