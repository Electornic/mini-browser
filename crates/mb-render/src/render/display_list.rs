// LayoutBox -> DisplayCommand. Walks the layout tree, applies opacity /
// transform inheritance, and emits the per-stacking-context order Chrome's
// painter expects (non-positioned descendants first, then positioned
// descendants ordered by z-index).

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

use crate::{
    css::{Color, ColorStop, StopPosition, TransformOp, Unit, Value, media::MediaContext},
    dom::NodeType,
    image_source,
    layout::{
        BoxKey, ClipTable, Dimensions, LayoutBox, Rect, ScrollTable, compute_clips, font_families,
    },
    resource::LoadedImage,
    url::Url,
};

use super::{
    Affine, CornerRadii, DisplayCommand, GradientCommand, ImageCommand, ResolvedStop,
    RoundedBorderCommand, ShadowCommand, TextCommand,
    raster::{glyph_row, half_leading, scaled_wrap_width},
};

/// Side data the paint walk needs to resolve `background-image: url(...)`
/// references. The map is keyed by the *resolved* URL string (same scheme
/// `<img>` rendering already uses), so the walker re-resolves the raw CSS
/// string against `base_url` and looks up. `base_url == None` skips the
/// lookup entirely — useful for tests that don't care about background
/// images.
pub struct PaintContext<'a> {
    pub base_url: Option<&'a Url>,
    pub images: &'a HashMap<String, LoadedImage>,
    /// The page viewport: an `<img srcset>` with `w` candidates picks by
    /// it (`image_source::img_source`).
    pub viewport: MediaContext,
}

impl<'a> PaintContext<'a> {
    pub fn empty(images: &'a HashMap<String, LoadedImage>) -> Self {
        Self {
            base_url: None,
            images,
            viewport: MediaContext::default(),
        }
    }
}

pub fn build_display_list(layout_root: &LayoutBox, ctx: &PaintContext) -> Vec<DisplayCommand> {
    let clips = compute_clips(layout_root);
    build_display_list_with_clips(layout_root, ctx, &clips)
}

/// [`build_display_list`] with the frame's clip table already computed
/// (`DocumentView` keeps one table for paint, hit testing and the agent).
/// Each box's commands are wrapped in a `ClipGroup` of its effective clip;
/// consecutive boxes under the same clip share one group, and a box whose
/// clip is empty (sr-only text) emits nothing.
pub fn build_display_list_with_clips(
    layout_root: &LayoutBox,
    paint: &PaintContext,
    clips: &ClipTable,
) -> Vec<DisplayCommand> {
    let (scrolls, underlined) = (ScrollTable::default(), HashSet::new());
    build_display_list_with_hidden(layout_root, paint, clips, &scrolls, &underlined).0
}

/// [`build_display_list_with_clips`] plus, separately, the commands the
/// `visibility: hidden` boxes would have painted (compat round 4 step 1a).
/// Those are never drawn; the view measures them so the scrollable height
/// still counts hidden content, as Chrome's scroll overflow does.
///
/// `scrolls` (compat round 5 1c): what scrolls inside a scroll container
/// goes into a `ScrollGroup` of it (see [`wrap_box_commands`]), so the
/// frame can move it without repainting. An empty table = no groups.
///
/// `underlined`: the texts of links, whose line is painted with them — over and
/// under what they are over and under, and as see-through.
pub fn build_display_list_with_hidden(
    layout_root: &LayoutBox,
    paint: &PaintContext,
    clips: &ClipTable,
    scrolls: &ScrollTable,
    underlined: &HashSet<BoxKey>,
) -> (Vec<DisplayCommand>, Vec<DisplayCommand>) {
    let ctx = &Painter {
        paint,
        clips,
        scrolls,
        underlined,
        root: layout_root,
        table_rows: OnceCell::new(),
    };
    let mut commands = Vec::new();
    let mut hidden = Vec::new();
    // The root layout box is treated as the initial stacking context: every
    // positioned descendant ends up sorted into z-layers under it. The
    // initial inherited alpha is 1.0 — every non-1 opacity in the tree
    // multiplies into the alpha passed to descendants. The inherited
    // transform starts as identity and accumulates per `transform`
    // declaration on the way down.
    walk_paint_order(
        layout_root,
        1.0,
        Affine::IDENTITY,
        &mut |b, alpha, transform| {
            // Descendants paint by their own value (`visible` shows again).
            let sink = if is_visibility_hidden(b) {
                &mut hidden
            } else {
                &mut commands
            };
            paint_self(b, sink, alpha, transform, ctx)
        },
    );
    (commands, hidden)
}

/// The box's computed `visibility` hides it (step 1a).
pub fn is_visibility_hidden(layout_box: &LayoutBox) -> bool {
    layout_box
        .styled_node()
        .is_some_and(|node| node.visibility_hidden())
}

/// Every layout box in the order the painter paints it, each with the
/// transform its commands are painted under (its ancestors' and its own —
/// page coordinates). Last = topmost. The hit test reads this order to
/// find what a click lands on the way paint shows it (compat round 4: the
/// reach check today, the hit test itself from 1b-z) — one ordering rule,
/// `walk_paint_order`, for both.
pub fn paint_order(layout_root: &LayoutBox) -> Vec<(&LayoutBox, Affine)> {
    let mut boxes = Vec::new();
    walk_paint_order(
        layout_root,
        1.0,
        Affine::IDENTITY,
        &mut |b, _, transform| boxes.push((b, transform)),
    );
    boxes
}

/// What the paint walk reads besides the layout tree.
struct Painter<'a> {
    paint: &'a PaintContext<'a>,
    clips: &'a ClipTable,
    scrolls: &'a ScrollTable,
    underlined: &'a HashSet<BoxKey>,
    root: &'a LayoutBox,
    /// The boxes under `root` that are a table's rows and groups, found once
    /// one of them may have a background.
    table_rows: OnceCell<HashSet<*const LayoutBox>>,
}

impl Painter<'_> {
    /// Whether `layout_box` is a row or a group of rows of a table. (With the
    /// same `display` outside one it is a block.)
    fn is_table_row(&self, layout_box: &LayoutBox) -> bool {
        layout_box
            .styled_node()
            .is_some_and(crate::layout::is_row_or_group)
            && self
                .table_rows
                .get_or_init(|| crate::layout::rows_of_tables(self.root))
                .contains(&std::ptr::from_ref(layout_box))
    }
}

// Chrome UI and scrolling both reuse this helper to move already-built commands around.
pub fn translate(mut commands: Vec<DisplayCommand>, dx: f32, dy: f32) -> Vec<DisplayCommand> {
    for command in &mut commands {
        match command {
            DisplayCommand::SolidRect(_, rect) => {
                rect.x += dx;
                rect.y += dy;
            }
            DisplayCommand::RoundedRect(_, rect, _) => {
                rect.x += dx;
                rect.y += dy;
            }
            DisplayCommand::RoundedBorder(border) => {
                border.rect.x += dx;
                border.rect.y += dy;
            }
            DisplayCommand::Text(text) => {
                text.x += dx;
                text.y += dy;
            }
            DisplayCommand::Image(image) => {
                image.x += dx;
                image.y += dy;
                if let Some(tile) = image.tile.as_mut() {
                    tile.x += dx;
                    tile.y += dy;
                }
            }
            DisplayCommand::Svg(svg) => {
                svg.rect.x += dx;
                svg.rect.y += dy;
            }
            DisplayCommand::Canvas(canvas) => {
                canvas.rect.x += dx;
                canvas.rect.y += dy;
            }
            DisplayCommand::Gradient(gradient) => {
                gradient.rect.x += dx;
                gradient.rect.y += dy;
            }
            DisplayCommand::BoxShadow(shadow) => {
                shadow.rect.x += dx;
                shadow.rect.y += dy;
                if let Some((hole, _)) = &mut shadow.hole {
                    hole.x += dx;
                    hole.y += dy;
                }
            }
            DisplayCommand::TransformGroup(transform, _) => {
                // The inner primitives are in logical coords; shifting them
                // means composing a screen-space translate on the *left* of
                // the matrix so the result is `T(dx,dy) * matrix * logical`.
                *transform = Affine::translate(dx, dy).compose(*transform);
            }
            DisplayCommand::ClipGroup(clip, inner) => {
                clip.x += dx;
                clip.y += dy;
                *inner = translate(std::mem::take(inner), dx, dy);
            }
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                *inner = translate(std::mem::take(inner), dx, dy);
            }
            DisplayCommand::Frame(slot) => {
                slot.matrix = Affine::translate(dx, dy).compose(slot.matrix);
            }
        }
    }

    commands
}

/// Every [`DisplayCommand::Frame`] in `commands` replaced by the commands
/// `content` gives for its `<iframe>` — in the frame viewport's coordinates,
/// with the frame's own scroll applied — clipped to the box. `None` (not
/// loaded, refused) paints nothing — and neither does a rotated frame: a
/// rotated clip can't be a scissor (the rasterizer draws unclipped), and a
/// frame must never paint outside its box.
pub fn expand_frames(
    commands: Vec<DisplayCommand>,
    content: &dyn Fn(crate::dom::NodeId) -> Option<Vec<DisplayCommand>>,
) -> Vec<DisplayCommand> {
    expand_frames_under(commands, true, content)
}

fn expand_frames_under(
    commands: Vec<DisplayCommand>,
    clippable: bool,
    content: &dyn Fn(crate::dom::NodeId) -> Option<Vec<DisplayCommand>>,
) -> Vec<DisplayCommand> {
    let inside = |inner: Vec<DisplayCommand>| expand_frames_under(inner, clippable, content);
    commands
        .into_iter()
        .filter_map(|command| {
            Some(match command {
                DisplayCommand::Frame(slot) => {
                    if !clippable || !slot.matrix.is_axis_aligned() {
                        return None;
                    }
                    let inner = content(slot.node).filter(|inner| !inner.is_empty())?;
                    DisplayCommand::ClipGroup(slot.rect(), place_frame(inner, slot.matrix))
                }
                DisplayCommand::ClipGroup(clip, inner) => {
                    DisplayCommand::ClipGroup(clip, inside(inner))
                }
                DisplayCommand::TransformGroup(matrix, inner) => {
                    let clippable = clippable && matrix.is_axis_aligned();
                    DisplayCommand::TransformGroup(
                        matrix,
                        expand_frames_under(inner, clippable, content),
                    )
                }
                DisplayCommand::ScrollGroup(node, inner) => {
                    DisplayCommand::ScrollGroup(node, inside(inner))
                }
                DisplayCommand::PinGroup(node, inner) => {
                    DisplayCommand::PinGroup(node, inside(inner))
                }
                other => other,
            })
        })
        .collect()
}

/// A frame's commands moved to where its box is. Moved only (nearly every
/// frame): baked in. Scaled or rotated: one group the rasterizer maps.
fn place_frame(commands: Vec<DisplayCommand>, matrix: Affine) -> Vec<DisplayCommand> {
    if (matrix.a, matrix.b, matrix.c, matrix.d) == (1.0, 0.0, 0.0, 1.0) {
        return translate(commands, matrix.e, matrix.f);
    }
    vec![DisplayCommand::TransformGroup(matrix, commands)]
}

/// The stacking walk: `visit(box, alpha, transform)` once per box, in
/// paint order (the box's own alpha and transform already applied). The
/// root is the initial stacking context.
fn walk_paint_order<'a>(
    layout_box: &'a LayoutBox,
    inherited_alpha: f32,
    inherited_transform: Affine,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    walk_layer(
        layout_box,
        inherited_alpha,
        inherited_transform,
        true,
        visit,
    );
}

/// One layer of a stacking context: a box and what paints with it. A
/// stacking context (`context`) also paints its positioned descendants,
/// sorted into z-layers. A positioned box with `z-index: auto` is no
/// context (CSS 2.1 appendix E, compat round 4 step 1b-z′): it paints
/// itself and its in-flow content in its parent's 0 layer, and its
/// positioned descendants were already hoisted into the parent context by
/// `collect_positioned_into`.
fn walk_layer<'a>(
    layout_box: &'a LayoutBox,
    inherited_alpha: f32,
    inherited_transform: Affine,
    context: bool,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    let effective_alpha = inherited_alpha * opacity_of(layout_box);
    let effective_transform = inherited_transform.compose(transform_for(layout_box));

    // 1. Paint this box's own bg/border/text.
    visit(layout_box, effective_alpha, effective_transform);
    if !context {
        walk_content(layout_box, effective_alpha, effective_transform, visit);
        return;
    }

    // Walk descendants and pluck out the positioned subtrees — each becomes
    // its own atomic z-layer. Non-positioned content is painted between the
    // negative and zero/positive z-layers, so we need both groups separately.
    // The alpha and transform stored alongside each entry are the *inherited*
    // values from the actual ancestor chain, before the positioned box's own
    // opacity / own transform are applied — walk_paint_order applies
    // those itself.
    let items = lays_out_items(layout_box);
    let mut positioned: Vec<Layer<'a>> = Vec::new();
    for child in painted_children(layout_box) {
        collect_positioned_into(
            child,
            items,
            &mut positioned,
            effective_alpha,
            effective_transform,
        );
    }
    // Stable sort preserves tree order among siblings sharing a z-index.
    positioned.sort_by_key(|layer| z_index_of(layer.layout_box));
    let zero = positioned.partition_point(|layer| z_index_of(layer.layout_box) < 0);
    let (negative, zero_and_up) = positioned.split_at(zero);

    // 2. Negative-z layers paint first → they sit BEHIND non-positioned content.
    for layer in negative {
        layer.walk(visit);
    }

    // 3. Non-positioned descendants. Positioned subtrees are skipped here
    //    because they already belong to a z-layer.
    walk_content(layout_box, effective_alpha, effective_transform, visit);

    // 4 & 5. Zero/auto layers in tree order, then positive-z (sorted asc).
    for layer in zero_and_up {
        layer.walk(visit);
    }
}

/// A box painted as a z-layer of its enclosing stacking context, with the
/// alpha and transform it inherits.
struct Layer<'a> {
    layout_box: &'a LayoutBox,
    alpha: f32,
    transform: Affine,
    /// It starts a stacking context of its own.
    context: bool,
}

impl<'a> Layer<'a> {
    fn walk(&self, visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine)) {
        walk_layer(
            self.layout_box,
            self.alpha,
            self.transform,
            self.context,
            visit,
        );
    }
}

/// The non-positioned content of a box that paints as one piece (a layer, a
/// float, an inline-block, a flex or grid item). In tree order, unless a
/// float is among it: then, as CSS 2.1 appendix E has it, the blocks'
/// backgrounds and borders first, the floats over them, the inline content
/// on top — a block after a float runs behind it (WPT `wpt-floats`).
fn walk_content<'a>(
    layout_box: &'a LayoutBox,
    alpha: f32,
    transform: Affine,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    if !lays_out_items(layout_box) && holds_float(layout_box) {
        for phase in [Phase::Blocks, Phase::Floats, Phase::Inline] {
            walk_phase(layout_box, phase, false, alpha, transform, visit);
        }
        return;
    }
    walk_in_tree_order(layout_box, alpha, transform, visit);
}

/// [`walk_content`] of a box with no float among its content.
fn walk_in_tree_order<'a>(
    layout_box: &'a LayoutBox,
    alpha: f32,
    transform: Affine,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    let items = lays_out_items(layout_box);
    for child in painted_children(layout_box) {
        // Stop at any positioned box — its painting belongs to its enclosing
        // stacking context, where z-order is decided.
        if is_layer(child, items) {
            continue;
        }
        if items || paints_as_one(child) {
            walk_as_one(child, alpha, transform, visit);
            continue;
        }
        let alpha = alpha * opacity_of(child);
        let transform = transform.compose(transform_for(child));
        visit(child, alpha, transform);
        walk_in_tree_order(child, alpha, transform, visit);
    }
}

/// A non-positioned box that paints as one piece, and its content.
fn walk_as_one<'a>(
    layout_box: &'a LayoutBox,
    inherited_alpha: f32,
    inherited_transform: Affine,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    let alpha = inherited_alpha * opacity_of(layout_box);
    let transform = inherited_transform.compose(transform_for(layout_box));
    visit(layout_box, alpha, transform);
    walk_content(layout_box, alpha, transform, visit);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Block-level boxes' own paint.
    Blocks,
    /// Floats, each as one piece.
    Floats,
    /// Inline-level boxes and text, inline-blocks as one piece.
    Inline,
}

/// The boxes of `phase` under `layout_box`, in tree order. `in_line`: it is
/// an inline box — whatever is in it paints with the inline content.
fn walk_phase<'a>(
    layout_box: &'a LayoutBox,
    phase: Phase,
    in_line: bool,
    alpha: f32,
    transform: Affine,
    visit: &mut dyn FnMut(&'a LayoutBox, f32, Affine),
) {
    let items = lays_out_items(layout_box);
    for child in painted_children(layout_box) {
        if is_layer(child, items) {
            continue;
        }
        let float = !items && is_float(child);
        if float || items || paints_as_one(child) {
            let its_phase = if float { Phase::Floats } else { Phase::Inline };
            if phase == its_phase {
                walk_as_one(child, alpha, transform, visit);
            }
            continue;
        }
        let alpha = alpha * opacity_of(child);
        let transform = transform.compose(transform_for(child));
        let in_line = in_line || is_inline_level(child);
        let its_phase = if in_line {
            Phase::Inline
        } else {
            Phase::Blocks
        };
        if phase == its_phase {
            visit(child, alpha, transform);
        }
        walk_phase(child, phase, in_line, alpha, transform, visit);
    }
}

/// The boxes painted in `layout_box`. What is typed in a `<textarea>` takes
/// the place of the text it came with.
fn painted_children(layout_box: &LayoutBox) -> &[LayoutBox] {
    let typed_in = layout_box.styled_node().is_some_and(|node| {
        matches!(&node.node_type, NodeType::Element(element)
            if element.tag_name == "textarea" && element.attributes.contains_key("value"))
    });
    if typed_in { &[] } else { &layout_box.children }
}

/// Whether a float is among the content `layout_box` paints
/// ([`walk_content`]).
fn holds_float(layout_box: &LayoutBox) -> bool {
    layout_box.children.iter().any(|child| {
        !is_layer(child, false)
            && (is_float(child)
                || (!paints_as_one(child) && !lays_out_items(child) && holds_float(child)))
    })
}

fn is_float(layout_box: &LayoutBox) -> bool {
    layout_box
        .styled_node()
        .is_some_and(crate::layout::is_floated)
}

fn is_inline_level(layout_box: &LayoutBox) -> bool {
    layout_box
        .styled_node()
        .is_some_and(crate::layout::is_inline_level)
}

/// A non-positioned box whose content paints with it, not with its
/// surroundings': a float, an inline-block (CSS 2.1 appendix E), and one
/// whose `opacity` or `transform` makes it a stacking context.
fn paints_as_one(layout_box: &LayoutBox) -> bool {
    layout_box.styled_node().is_some_and(|node| {
        crate::layout::is_floated(node) || crate::layout::is_atomic_inline(node)
    }) || opacity_of(layout_box) < 1.0
        || transform_for(layout_box) != Affine::IDENTITY
}

fn paint_self(
    layout_box: &LayoutBox,
    commands: &mut Vec<DisplayCommand>,
    alpha: f32,
    transform: Affine,
    ctx: &Painter,
) {
    // Per-box paint order is shadow -> background-color -> background-image
    // (gradient) -> border -> text, matching CSS spec stacking within a
    // single element. The shadow is emitted first; it carries the border
    // box as a hole, so it never shows under the box itself.
    let start = commands.len();
    if let Some(command) = shadow_command(layout_box, alpha) {
        commands.push(command);
    }
    // A `url()` mask (compat round 7 3f) paints the background colour
    // through the image instead.
    match super::mask::mask_command(layout_box, alpha, ctx.paint) {
        Some(masked) => commands.extend(masked),
        None if ctx.is_table_row(layout_box) => row_background(layout_box, alpha, commands),
        None => commands.extend(background_command(layout_box, alpha)),
    }
    if let Some(command) = gradient_command(layout_box, alpha) {
        commands.push(command);
    }
    if let Some(command) = background_image_command(layout_box, alpha, ctx.paint) {
        commands.push(command);
    }
    commands.extend(border_commands(layout_box, alpha));
    if let Some(command) = img_command(layout_box, alpha, ctx.paint) {
        commands.push(command);
    }
    if let Some(command) = canvas_command(layout_box, alpha) {
        commands.push(command);
    }
    if let Some(command) = svg_command(layout_box, alpha) {
        commands.push(command);
    }
    if let Some(command) = frame_command(layout_box, alpha) {
        commands.push(command);
    }
    text_shadow_commands(layout_box, alpha, commands);
    if let Some(command) = text_command(layout_box, alpha) {
        commands.push(command);
    }
    if let Some(node) = layout_box.styled_node()
        && !ctx.underlined.is_empty()
        && ctx.underlined.contains(&BoxKey::of(node))
    {
        let color = apply_alpha(LINK_LINE, alpha);
        let line = link_line(layout_box.dimensions.content);
        commands.push(DisplayCommand::SolidRect(color, line));
    }
    // <input> / <textarea> draw their `value` attribute as text inside
    // the content box. Sits after `text_command` so an author-styled
    // element with both a child Text node and a `value` attribute
    // would emit both — but real <input> is void per HTML5 (the parser
    // enforces this), so in practice only this branch fires for
    // inputs. <textarea> emits one Text command per `\n`-delimited
    // line; the vector is empty when the value is empty.
    commands.extend(input_value_text_commands(layout_box, alpha));
    commands.extend(check_mark_commands(layout_box, alpha));
    // The outline last: it sits over the box's own paint (CSS 2.1 appendix
    // E lets it paint with the box; Chrome paints it after the box's
    // content, so a later sibling's background can cover it — here too).
    if let Some(command) = outline_command(layout_box, alpha) {
        commands.push(command);
    }
    // Push the inherited+own transform onto the commands this box just emitted.
    // The emitters work in logical (untransformed) coordinates; the affine
    // matrix is the only thing that maps logical → screen pixels.
    finalize_box_transform(commands, start, transform);
    if let Some(node) = layout_box.styled_node() {
        let key = crate::layout::BoxKey::of(node);
        wrap_box_commands(commands, start, key, ctx.clips, ctx.scrolls);
    }
}

/// The colour of a link's line.
const LINK_LINE: Color = Color {
    r: 0,
    g: 102,
    b: 204,
    a: 255,
};

/// The line under the text of a link, which is in `text`.
pub(crate) fn link_line(text: Rect) -> Rect {
    Rect {
        y: text.y + text.height.max(1.0) - 1.0,
        width: text.width.max(1.0),
        height: 1.0,
        ..text
    }
}

/// Put the commands the box of `node` just emitted (`commands[start..]`)
/// under its clip and, inside scroll containers, its scroll groups (compat
/// round 5 1c). Outside any container: its clip-table clip
/// ([`apply_box_clip`]). Inside container `c` (and its outer containers):
/// `ClipGroup(port of the outermost ∩ its clip) › ScrollGroup(outermost) ›
/// … › ClipGroup(port of c ∩ the clip between its parent and it) ›
/// ScrollGroup(c) › ClipGroup(the clip between c and the box) › commands`
/// — the ports stay put while the content moves; `view::ScrollState::
/// clip_of` reads the same pieces for the hit test. Consecutive boxes
/// sharing groups share them. A zero-area piece hides the box.
pub(crate) fn wrap_box_commands(
    commands: &mut Vec<DisplayCommand>,
    start: usize,
    node: crate::layout::BoxKey,
    clips: &ClipTable,
    scrolls: &ScrollTable,
) {
    if let Some(frame) = scrolls.frame(node) {
        wrap_in_links(commands, start, frame, clips, scrolls);
        return;
    }
    let Some(member) = scrolls.member(node) else {
        apply_box_clip(commands, start, clips.clip_of(node));
        return;
    };
    if start >= commands.len() {
        return;
    }
    let mut wrapped: Vec<DisplayCommand> = commands.drain(start..).collect();
    let visible = |r: Rect| r.width > 0.0 && r.height > 0.0;
    if let Some(local) = member.local_clip {
        if !visible(local) {
            return;
        }
        wrapped = vec![DisplayCommand::ClipGroup(local, wrapped)];
    }
    for id in scrolls.chain(member.container) {
        let Some(scroll_box) = scrolls.scroll_box(id) else {
            break;
        };
        wrapped = vec![DisplayCommand::ScrollGroup(id, wrapped)];
        let around = match scroll_box.parent {
            None => clips.clip_of(id),
            Some(_) => scroll_box.local_clip,
        };
        let entry = match around {
            None => Some(scroll_box.port),
            Some(clip) => crate::layout::clip::intersect(scroll_box.port, clip),
        };
        match entry {
            Some(entry) if visible(entry) => {
                wrapped = vec![DisplayCommand::ClipGroup(entry, wrapped)];
            }
            _ => return,
        }
    }
    for command in wrapped {
        push_merged(commands, command);
    }
}

/// [`wrap_box_commands`] for a box with a pin on its chain (compat round 5
/// 4b): the same nesting along its links, innermost first — a container
/// adds `ClipGroup(port ∩ the clip around it) › ScrollGroup(c)`, a pin
/// `ClipGroup(the clip around it) › PinGroup(p)` (a viewport-fixed pin has
/// no clip around it: it escapes every overflow clip). Each piece sits
/// inside the next link's group, so it moves with that link.
fn wrap_in_links(
    commands: &mut Vec<DisplayCommand>,
    start: usize,
    frame: crate::layout::Frame,
    clips: &ClipTable,
    scrolls: &ScrollTable,
) {
    if start >= commands.len() {
        return;
    }
    let mut wrapped: Vec<DisplayCommand> = commands.drain(start..).collect();
    let visible = |r: Rect| r.width > 0.0 && r.height > 0.0;
    if let Some(local) = frame.local_clip {
        if !visible(local) {
            return;
        }
        wrapped = vec![DisplayCommand::ClipGroup(local, wrapped)];
    }
    let mut next = Some(frame.link);
    let mut guard = 0;
    while let Some(link) = next {
        guard += 1;
        if guard > crate::dom::MAX_DOM_DEPTH {
            break;
        }
        let around = match link {
            crate::layout::Link::Scroll(id) => {
                let Some(scroll_box) = scrolls.scroll_box(id) else {
                    break;
                };
                wrapped = vec![DisplayCommand::ScrollGroup(id, wrapped)];
                let around = match scroll_box.outer {
                    None => clips.clip_of(id),
                    Some(_) => scroll_box.outer_clip,
                };
                match around {
                    None => Some(scroll_box.port),
                    Some(clip) => Some(
                        crate::layout::clip::intersect(scroll_box.port, clip).unwrap_or(Rect {
                            width: 0.0,
                            height: 0.0,
                            ..clip
                        }),
                    ),
                }
            }
            crate::layout::Link::Pin(id) => {
                let Some(pin) = scrolls.pin(id) else {
                    break;
                };
                wrapped = vec![DisplayCommand::PinGroup(id, wrapped)];
                pin.outer_clip
            }
        };
        if let Some(clip) = around {
            if !visible(clip) {
                return;
            }
            wrapped = vec![DisplayCommand::ClipGroup(clip, wrapped)];
        }
        next = scrolls.outer_of(link);
    }
    for command in wrapped {
        push_merged(commands, command);
    }
}

/// Append `command`, folding it into the last command when both are the
/// same clip / scroll group (recursively), so a run of boxes in one
/// container shares its groups.
fn push_merged(list: &mut Vec<DisplayCommand>, command: DisplayCommand) {
    let same = match (list.last(), &command) {
        (Some(DisplayCommand::ClipGroup(a, _)), DisplayCommand::ClipGroup(b, _)) => a == b,
        (Some(DisplayCommand::ScrollGroup(a, _)), DisplayCommand::ScrollGroup(b, _)) => a == b,
        (Some(DisplayCommand::PinGroup(a, _)), DisplayCommand::PinGroup(b, _)) => a == b,
        _ => false,
    };
    if !same {
        list.push(command);
        return;
    }
    let (DisplayCommand::ClipGroup(_, inner)
    | DisplayCommand::ScrollGroup(_, inner)
    | DisplayCommand::PinGroup(_, inner)) = command
    else {
        return;
    };
    let Some(
        DisplayCommand::ClipGroup(_, last)
        | DisplayCommand::ScrollGroup(_, last)
        | DisplayCommand::PinGroup(_, last),
    ) = list.last_mut()
    else {
        return;
    };
    for command in inner {
        push_merged(last, command);
    }
}

/// Put the commands a box just emitted (`commands[start..]`) under its
/// effective clip: nothing when unclipped, dropped when the clip is empty,
/// otherwise appended to the previous `ClipGroup` when it has the same rect
/// (consecutive boxes in one overflow container — keeps the group count
/// near the number of clip changes, not boxes), else a new group.
fn apply_box_clip(commands: &mut Vec<DisplayCommand>, start: usize, clip: Option<Rect>) {
    let Some(clip) = clip else {
        return;
    };
    if start >= commands.len() {
        return;
    }
    if clip.width <= 0.0 || clip.height <= 0.0 {
        commands.truncate(start);
        return;
    }
    let emitted: Vec<DisplayCommand> = commands.drain(start..).collect();
    if let Some(DisplayCommand::ClipGroup(previous, inner)) = commands.last_mut()
        && *previous == clip
    {
        inner.extend(emitted);
        return;
    }
    commands.push(DisplayCommand::ClipGroup(clip, emitted));
}

fn collect_positioned_into<'a>(
    layout_box: &'a LayoutBox,
    item: bool,
    out: &mut Vec<Layer<'a>>,
    inherited_alpha: f32,
    inherited_transform: Affine,
) {
    if is_layer(layout_box, item) {
        let context = creates_stacking_context(layout_box, item);
        // Stash the *inherited* alpha and *inherited* transform (before this
        // box's own opacity / own transform); the recipient walk_layer
        // applies the box's own contributions itself.
        out.push(Layer {
            layout_box,
            alpha: inherited_alpha,
            transform: inherited_transform,
            context,
        });
        if context {
            // Its positioned descendants live inside its own stacking
            // context and are handled when we paint it.
            return;
        }
        // `z-index: auto` (step 1b-z′): its positioned descendants stack
        // in this context, after it in tree order.
    }
    let effective_alpha = inherited_alpha * opacity_of(layout_box);
    let effective_transform = inherited_transform.compose(transform_for(layout_box));
    let items = lays_out_items(layout_box);
    for child in painted_children(layout_box) {
        collect_positioned_into(child, items, out, effective_alpha, effective_transform);
    }
}

pub fn transform_for(layout_box: &LayoutBox) -> Affine {
    // Compose every `transform: ...` op of *this* box into a single affine.
    // For commit 1 the only op is translate; the wrapping with the box centre
    // is a no-op for translates (they commute with the conjugating translates),
    // but it is exactly what scale/rotate need so it lands correctly here.
    let node = match layout_box.styled_node() {
        Some(node) => node,
        None => return Affine::IDENTITY,
    };
    let ops = match node.value("transform") {
        Some(Value::TransformList(ops)) => ops,
        _ => return Affine::IDENTITY,
    };
    if ops.is_empty() {
        return Affine::IDENTITY;
    }
    let border = layout_box.dimensions.border_box();
    let mut raw = Affine::IDENTITY;
    for op in ops {
        let m = match op {
            TransformOp::Translate { x, y } => Affine::translate(*x, *y),
            TransformOp::TranslatePercent { x, y } => {
                Affine::translate(x / 100.0 * border.width, y / 100.0 * border.height)
            }
            TransformOp::Scale { x, y } => Affine::scale(*x, *y),
            TransformOp::Rotate(theta) => Affine::rotate(*theta),
            TransformOp::Matrix([a, b, c, d, e, f]) => Affine {
                a: *a,
                b: *b,
                c: *c,
                d: *d,
                e: *e,
                f: *f,
            },
        };
        raw = raw.compose(m);
    }
    let cx = border.x + border.width * 0.5;
    let cy = border.y + border.height * 0.5;
    Affine::translate(cx, cy)
        .compose(raw)
        .compose(Affine::translate(-cx, -cy))
}

fn finalize_box_transform(commands: &mut Vec<DisplayCommand>, start: usize, transform: Affine) {
    // Skipping the work when there is nothing to do keeps the painted output
    // bit-identical for pages that do not use `transform`.
    if transform.is_identity() {
        return;
    }
    if transform.is_axis_aligned() {
        // Translate+scale: bake into rect/x/y/width/height in place. The
        // rasterizer's existing fast path then handles the result without
        // needing to know a transform was ever involved.
        bake_axis_aligned(&mut commands[start..], transform);
        return;
    }
    // Rotation/shear: pull this box's just-emitted primitives into a single
    // group so the rasterizer can scan-convert them through the matrix
    // (inverse-pixel-sample). The rect/x/y inside stay logical.
    let inner: Vec<DisplayCommand> = commands.drain(start..).collect();
    commands.push(DisplayCommand::TransformGroup(transform, inner));
}

fn bake_axis_aligned(commands: &mut [DisplayCommand], transform: Affine) {
    for command in commands {
        match command {
            DisplayCommand::SolidRect(_, rect) => transform_rect_in_place(rect, transform),
            DisplayCommand::RoundedRect(_, rect, radii) => {
                transform_rect_in_place(rect, transform);
                *radii = transformed_radii(*radii, transform);
            }
            DisplayCommand::RoundedBorder(border) => {
                transform_rect_in_place(&mut border.rect, transform);
                border.radii = transformed_radii(border.radii, transform);
                let (sx, sy) = (transform.a.abs(), transform.d.abs());
                let [top, right, bottom, left] = border.widths;
                let mut widths = [top * sy, right * sx, bottom * sy, left * sx];
                let mut colors = border.colors;
                if transform.a < 0.0 {
                    widths.swap(1, 3);
                    colors.swap(1, 3);
                }
                if transform.d < 0.0 {
                    widths.swap(0, 2);
                    colors.swap(0, 2);
                }
                (border.widths, border.colors) = (widths, colors);
            }
            DisplayCommand::Text(text) => {
                // Shaped at the larger of the two scales. What is left of the
                // matrix then (it flattens or mirrors the glyphs) is the
                // rasterizer's.
                let scale = transform.a.abs().max(transform.d.abs());
                text.font_size *= scale;
                text.wrap_width = text.wrap_width.map(|width| scaled_wrap_width(width, scale));
                text.line_height = text.line_height.map(|height| height * scale);
                // (A hair's breadth is not worth losing crisp glyphs for.)
                let keeps_shape = transform.a.min(transform.d) >= 0.99 * scale;
                if keeps_shape || scale == 0.0 {
                    (text.x, text.y) = transform.apply_point(text.x, text.y);
                    continue;
                }
                (text.x, text.y) = (text.x * scale, text.y * scale);
                let rest = Affine {
                    a: transform.a / scale,
                    d: transform.d / scale,
                    ..transform
                };
                *command = DisplayCommand::TransformGroup(rest, vec![command.clone()]);
            }
            // A mirrored picture (`scaleX(-1)`) can't be baked: a negative
            // width draws nothing. The rasterizer maps it instead.
            DisplayCommand::Image(_) | DisplayCommand::Canvas(_)
                if transform.a < 0.0 || transform.d < 0.0 =>
            {
                let image = command.clone();
                *command = DisplayCommand::TransformGroup(transform, vec![image]);
            }
            DisplayCommand::Image(image) => {
                let (x, y) = transform.apply_point(image.x, image.y);
                image.x = x;
                image.y = y;
                image.width *= transform.a;
                image.height *= transform.d;
                if let Some(tile) = image.tile.as_mut() {
                    let (x, y) = transform.apply_point(tile.x, tile.y);
                    tile.x = x;
                    tile.y = y;
                    tile.width *= transform.a;
                    tile.height *= transform.d;
                }
            }
            DisplayCommand::Svg(svg) => {
                transform_rect_in_place(&mut svg.rect, transform);
                svg.flip_x ^= transform.a < 0.0;
                svg.flip_y ^= transform.d < 0.0;
            }
            DisplayCommand::Canvas(canvas) => transform_rect_in_place(&mut canvas.rect, transform),
            DisplayCommand::Gradient(gradient) => {
                transform_rect_in_place(&mut gradient.rect, transform)
            }
            DisplayCommand::BoxShadow(shadow) => {
                transform_rect_in_place(&mut shadow.rect, transform);
                if let Some((hole, radii)) = &mut shadow.hole {
                    transform_rect_in_place(hole, transform);
                    *radii = transformed_radii(*radii, transform);
                }
                // Blur falloff travels with the box, so its pixel-space
                // size has to scale with the matrix too — otherwise a 4x
                // scaled card keeps a tiny shadow that no longer reads
                // as soft light.
                shadow.blur_radius *= scalar_scale(transform);
            }
            // Rotated children should not be present here because rotation
            // routes through the TransformGroup branch; ignore defensively.
            DisplayCommand::TransformGroup(_, _) => {}
            // Clips and scroll groups are applied after a box's transform
            // is baked (and are already in page space), so none reach here;
            // ignore defensively.
            DisplayCommand::ClipGroup(_, _)
            | DisplayCommand::ScrollGroup(_, _)
            | DisplayCommand::PinGroup(_, _) => {}
            DisplayCommand::Frame(slot) => slot.matrix = transform.compose(slot.matrix),
        }
    }
}

fn scalar_scale(transform: Affine) -> f32 {
    // The matrix is axis-aligned for translate+scale (b == c == 0), so the
    // average of the two diagonal entries (a mirrored axis has a negative one)
    // is the obvious "scalar" scale to apply to inherently 1-dimensional things
    // like radii and blur.
    (transform.a.abs() + transform.d.abs()) * 0.5
}

/// The corners of a box under `transform`, each where the box has it then.
fn transformed_radii(radii: CornerRadii, transform: Affine) -> CornerRadii {
    let scale = scalar_scale(transform);
    let CornerRadii { tl, tr, br, bl } = radii;
    let [tl, tr, br, bl] = [tl, tr, br, bl].map(|radius| radius * scale);
    let (tl, tr, br, bl) = if transform.a < 0.0 {
        (tr, tl, bl, br)
    } else {
        (tl, tr, br, bl)
    };
    let (tl, tr, br, bl) = if transform.d < 0.0 {
        (bl, br, tr, tl)
    } else {
        (tl, tr, br, bl)
    };
    CornerRadii { tl, tr, br, bl }
}

fn transform_rect_in_place(rect: &mut Rect, transform: Affine) {
    // Translate+scale transforms keep an axis-aligned rect axis-aligned,
    // so we apply the matrix to the origin and the diagonal scale entries
    // to the dimensions. When rotate lands the rect will need to widen
    // into a quad and the rasterizer will pick up polygon scan-conversion.
    let (x, y) = transform.apply_point(rect.x, rect.y);
    rect.x = x;
    rect.y = y;
    rect.width *= transform.a;
    rect.height *= transform.d;
    // Negative scale flips the rect across its origin; normalise so the
    // existing axis-aligned fillers (which assume positive width/height)
    // still hit the same screen pixels.
    if rect.width < 0.0 {
        rect.x += rect.width;
        rect.width = -rect.width;
    }
    if rect.height < 0.0 {
        rect.y += rect.height;
        rect.height = -rect.height;
    }
}

fn is_positioned_box(layout_box: &LayoutBox) -> bool {
    let node = match layout_box.styled_node() {
        Some(node) => node,
        None => return false,
    };
    matches!(
        node.value("position"),
        Some(Value::Keyword(keyword))
            if keyword == "relative" || keyword == "absolute" || keyword == "fixed" || keyword == "sticky"
    )
}

/// Its children are flex or grid items.
fn lays_out_items(layout_box: &LayoutBox) -> bool {
    layout_box
        .styled_node()
        .is_some_and(crate::layout::is_flex_or_grid_container)
}

/// The box is painted as a z-layer: positioned, or a flex or grid item with
/// an integer `z-index` — `z-index` works on items as if they were
/// `position: relative` (css-flexbox-1 §5.4, css-grid-1 “Z-axis Ordering”). apple's tile
/// buttons are `z-index: 3` items with no `position`, over a picture.
fn is_layer(layout_box: &LayoutBox, item: bool) -> bool {
    is_positioned_box(layout_box) || (item && has_integer_z_index(layout_box))
}

/// A layer ([`is_layer`]) that starts its own stacking context: an integer
/// `z-index`, or `opacity` < 1, or a `transform` — and every `fixed` /
/// `sticky` box (CSS Position 3 §6.1, compat round 5 4b). (`z-index: auto`
/// alone doesn't otherwise — step 1b-z′. Non-positioned boxes never do
/// here: their `opacity`/`transform` contexts aren't modelled.)
fn creates_stacking_context(layout_box: &LayoutBox, item: bool) -> bool {
    is_layer(layout_box, item)
        && (has_integer_z_index(layout_box)
            || opacity_of(layout_box) < 1.0
            || transform_for(layout_box) != Affine::IDENTITY
            || matches!(
                layout_box.styled_node().and_then(|n| n.value("position")),
                Some(Value::Keyword(k)) if k == "fixed" || k == "sticky"
            ))
}

fn has_integer_z_index(layout_box: &LayoutBox) -> bool {
    layout_box.styled_node().is_some_and(|node| {
        matches!(
            node.value("z-index"),
            Some(Value::Number(_) | Value::Length(..))
        )
    })
}

pub(crate) fn opacity_of(layout_box: &LayoutBox) -> f32 {
    // CSS `opacity` is a unitless number in [0, 1]; default 1 (fully opaque).
    // Real CSS would isolate the subtree as a compositing group; we cheat by
    // multiplying the factor into every emitted color along the descendant
    // chain — visually identical for solid fills, slightly off for overlapping
    // children that should composite together first.
    let node = match layout_box.styled_node() {
        Some(node) => node,
        None => return 1.0,
    };
    match node.value("opacity") {
        Some(Value::Number(value)) => value.clamp(0.0, 1.0),
        _ => 1.0,
    }
}

pub(super) fn apply_alpha(color: Color, factor: f32) -> Color {
    Color {
        r: color.r,
        g: color.g,
        b: color.b,
        a: ((color.a as f32) * factor).clamp(0.0, 255.0) as u8,
    }
}

fn z_index_of(layout_box: &LayoutBox) -> i32 {
    // `z-index: auto` sorts as 0 (the same layer, tree order); whether it
    // starts a stacking context is `creates_stacking_context`'s question.
    let node = match layout_box.styled_node() {
        Some(node) => node,
        None => return 0,
    };
    match node.value("z-index") {
        Some(Value::Number(value)) => *value as i32,
        Some(Value::Length(value, _)) => *value as i32,
        _ => 0,
    }
}

fn shadow_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let shadow = match node.value("box-shadow") {
        Some(Value::BoxShadow(shadow)) => *shadow,
        _ => return None,
    };
    // The shadow is anchored to the *border* box, then offset and inflated by
    // the spread. Negative spread shrinks; positive spread grows symmetrically.
    let border = layout_box.dimensions.border_box();
    let rect = Rect {
        x: border.x + shadow.offset_x - shadow.spread_radius,
        y: border.y + shadow.offset_y - shadow.spread_radius,
        width: (border.width + 2.0 * shadow.spread_radius).max(0.0),
        height: (border.height + 2.0 * shadow.spread_radius).max(0.0),
    };
    // An outer shadow shows only outside the border box: with a
    // transparent background the whole offset rect showed through — enwiki's
    // `0 1px` toolbar underline was a large grey slab (compat round 7 3c,
    // live-qa G3).
    Some(DisplayCommand::BoxShadow(ShadowCommand {
        rect,
        blur_radius: shadow.blur_radius,
        color: apply_alpha(shadow.color, alpha),
        hole: Some((border, border_radii(node))),
    }))
}

/// The background colour of a table's row or group of rows: in its cells, not
/// in the spacing between them.
fn row_background(layout_box: &LayoutBox, alpha: f32, commands: &mut Vec<DisplayCommand>) {
    let Some(DisplayCommand::SolidRect(color, _) | DisplayCommand::RoundedRect(color, ..)) =
        background_command(layout_box, alpha)
    else {
        return;
    };
    let mut strip: Option<Rect> = None;
    let mut boxes: Vec<&LayoutBox> = layout_box.children.iter().rev().collect();
    while let Some(row) = boxes.pop() {
        if row
            .styled_node()
            .is_some_and(crate::layout::is_row_or_group)
        {
            boxes.extend(row.children.iter().rev());
            continue;
        }
        let cell = row.dimensions.border_box();
        match &mut strip {
            // (Cells with nothing between them are one.)
            Some(strip)
                if strip.x + strip.width == cell.x
                    && (strip.y, strip.height) == (cell.y, cell.height) =>
            {
                strip.width += cell.width;
            }
            _ => commands.extend(
                strip
                    .replace(cell)
                    .map(|strip| DisplayCommand::SolidRect(color, strip)),
            ),
        }
    }
    commands.extend(strip.map(|strip| DisplayCommand::SolidRect(color, strip)));
}

fn background_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let color = match node.value("background-color") {
        Some(Value::Color(color)) => apply_alpha(*color, alpha),
        _ => return None,
    };

    let rect = layout_box.dimensions.padding_box();
    let radii = border_radii(node);
    if radii.tl == 0.0 && radii.tr == 0.0 && radii.br == 0.0 && radii.bl == 0.0 {
        Some(DisplayCommand::SolidRect(color, rect))
    } else {
        Some(DisplayCommand::RoundedRect(color, rect, radii))
    }
}

/// An inline `<svg>` box's document, drawn into its content box (compat
/// round 7 3e).
fn svg_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let source = node.svg.as_ref()?;
    let rect = layout_box.dimensions.content;
    if !(rect.width > 0.0 && rect.height > 0.0 && alpha > 0.0) {
        return None;
    }
    Some(DisplayCommand::Svg(crate::render::SvgCommand {
        rect,
        css_width: rect.width,
        css_height: rect.height,
        source: source.clone(),
        opacity: alpha.clamp(0.0, 1.0),
        flip_x: false,
        flip_y: false,
    }))
}

/// An `<iframe>`'s place for its document: its content box. A see-through
/// one (`opacity: 0` — a click-jacking cover, a not-yet-shown embed) gets
/// none, so its document is not even asked for. A half-transparent one
/// paints at full strength (approximation).
fn frame_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    if node.pseudo.is_some()
        || !matches!(&node.node_type, NodeType::Element(e) if e.tag_name == "iframe")
    {
        return None;
    }
    let content = layout_box.dimensions.content;
    let sized = |v: f32| v.is_finite() && v > 0.0;
    if !(sized(content.width) && sized(content.height) && alpha > 0.0) {
        return None;
    }
    Some(DisplayCommand::Frame(super::FrameSlot {
        node: node.node_id,
        width: content.width,
        height: content.height,
        matrix: Affine::translate(content.x, content.y),
    }))
}

/// A `<canvas>`'s bitmap, in its content box. Emitted for every canvas with
/// a box: what it shows is only known when a frame is assembled.
fn canvas_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    let rect = layout_box.dimensions.content;
    if element.tag_name != "canvas" || !(rect.width > 0.0 && rect.height > 0.0 && alpha > 0.0) {
        return None;
    }
    Some(DisplayCommand::Canvas(crate::render::CanvasCommand {
        node: node.node_id,
        rect,
        opacity: alpha.clamp(0.0, 1.0),
        bitmap: None,
    }))
}

/// An `<img>`'s picture, stretched to its content box. Part of the box's own
/// paint, so it takes the box's place in paint order, its `transform` and
/// its clip. (It used to be collected after the whole walk: every picture
/// lay on top of the page, over text with a higher `z-index` — apple's tile
/// headlines — and where it was before its `transform`.) It takes the box's
/// `opacity` like the rest of the box's paint (a lazy loader's `opacity: 0`
/// hides it until the image's `load` — `mb-page` `js/images.rs`).
fn img_command(layout_box: &LayoutBox, alpha: f32, ctx: &PaintContext) -> Option<DisplayCommand> {
    let NodeType::Element(element) = &layout_box.styled_node()?.node_type else {
        return None;
    };
    if element.tag_name != "img" {
        return None;
    }
    let source = image_source::img_source(&element.attributes, &ctx.viewport)?;
    // A `data:` picture is decoded here (the fetchers speak http(s) only);
    // the rest come from the page's image map, keyed as they were fetched.
    let pixels = match image_source::data_image(source.url) {
        Some(image) => image.pixels,
        None => {
            let key = image_source::image_key(source.url, ctx.base_url)?;
            let image = ctx.images.get(&key)?;
            image.pixels.clone()
        }
    };
    let content = layout_box.dimensions.content;
    Some(DisplayCommand::Image(ImageCommand {
        x: content.x,
        y: content.y,
        width: content.width,
        height: content.height,
        pixels,
        source_x: 0.0,
        source_y: 0.0,
        tile: None,
        tint: None,
        repeat: false,
        opacity: alpha.clamp(0.0, 1.0),
    }))
}

fn background_image_command(
    layout_box: &LayoutBox,
    alpha: f32,
    ctx: &PaintContext,
) -> Option<DisplayCommand> {
    // `background-image: url(...)` parallels `<img>` rendering but anchored
    // to the padding box rather than the content box, matching CSS spec
    // behaviour for backgrounds. Resolution mirrors the `<img>` path so a
    // page can reference the same asset from either spot interchangeably.
    let node = layout_box.styled_node()?;
    let raw = match node.value("background-image") {
        Some(Value::ImageUrl(url)) => url,
        _ => return None,
    };
    let key = image_source::image_key(raw, ctx.base_url)?;
    let image = ctx.images.get(&key)?;
    let rect = layout_box.dimensions.padding_box();
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    // CSS `background-position` lets a page slice a sprite strip without
    // scaling: a negative position tells the painter "the image origin
    // sits N pixels above/left of the box, so the visible portion starts
    // N pixels into the source." Convert that into the rasteriser's
    // `source_x`/`source_y` (positive = clip from the left/top of the
    // source). Keywords / percent values that don't yet round-trip to a
    // length default to 0, which keeps unstyled backgrounds at the
    // existing scale-to-fit behaviour.
    let source_x = -read_position_axis(node, "background-position-x");
    let source_y = -read_position_axis(node, "background-position-y");
    // `background-size` (step 1b): place the scaled image explicitly; the
    // position offsets the tile. Without it the legacy shapes stay (stretch
    // to the box, or a native-size sprite slice) — unchanged rendering for
    // pages that never set a size.
    let mut tile = match node.value("background-size") {
        Some(Value::BackgroundSize(size)) => background_tile_size(
            *size,
            rect.width,
            rect.height,
            image.width as f32,
            image.height as f32,
        )
        .map(|(width, height)| Rect {
            x: rect.x - source_x,
            y: rect.y - source_y,
            width,
            height,
        }),
        _ => None,
    };
    // With a tile the painted size is known, so a percentage (or a calc
    // with one — `right 20px` = `calc(100% - 20px)`) resolves against the
    // free space, box − tile (CSS Backgrounds 3 §3.6; compat round 4 5c-4).
    // The tile-less legacy shapes keep px only: a percentage there would
    // shift a sprite slice or a stretched image.
    let mut source = (source_x, source_y);
    if let Some(tile) = tile.as_mut() {
        let offset = |name: &str, free: f32| match crate::layout::length_like(node, name) {
            Some(length) => length.resolve(free),
            None => 0.0,
        };
        let x = offset("background-position-x", rect.width - tile.width);
        let y = offset("background-position-y", rect.height - tile.height);
        tile.x = rect.x + x;
        tile.y = rect.y + y;
        source = (-x, -y);
    }
    let (source_x, source_y) = source;
    Some(DisplayCommand::Image(ImageCommand {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        pixels: image.pixels.clone(),
        source_x,
        source_y,
        tile,
        tint: None,
        repeat: false,
        opacity: alpha.clamp(0.0, 1.0),
    }))
}

/// The painted image size for `background-size` in a `box_w × box_h`
/// background area (CSS Backgrounds 3 §3.9). `None` for a degenerate image.
pub(super) fn background_tile_size(
    size: crate::css::BackgroundSize,
    box_w: f32,
    box_h: f32,
    image_w: f32,
    image_h: f32,
) -> Option<(f32, f32)> {
    use crate::css::{BackgroundSize, SizeAxis};
    if image_w <= 0.0 || image_h <= 0.0 {
        return None;
    }
    let ratio = image_w / image_h;
    let axis = |axis: SizeAxis, base: f32| match axis {
        SizeAxis::Length(v, Unit::Percent) => Some(v / 100.0 * base),
        SizeAxis::Length(v, _) => Some(v),
        SizeAxis::Auto => None,
    };
    let (w, h) = match size {
        BackgroundSize::Cover | BackgroundSize::Contain => {
            let scale_w = box_w / image_w;
            let scale_h = box_h / image_h;
            let scale = if matches!(size, BackgroundSize::Cover) {
                scale_w.max(scale_h)
            } else {
                scale_w.min(scale_h)
            };
            (image_w * scale, image_h * scale)
        }
        BackgroundSize::Size(width, height) => match (axis(width, box_w), axis(height, box_h)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w / ratio),
            (None, Some(h)) => (h * ratio, h),
            (None, None) => (image_w, image_h),
        },
    };
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

fn read_position_axis(node: &crate::style::NodeStyle, name: &str) -> f32 {
    match node.value(name) {
        Some(Value::Length(v, Unit::Px)) => *v,
        _ => 0.0,
    }
}

fn gradient_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let gradient = match node.value("background-image") {
        Some(Value::Gradient(gradient)) => gradient,
        _ => return None,
    };
    let rect = layout_box.dimensions.padding_box();
    let line = super::GradientGeometry::of(&gradient.kind, rect).line_length();
    let stops = resolve_gradient_stops(&gradient.stops, alpha, line);
    if stops.len() < 2 {
        return None;
    }
    Some(DisplayCommand::Gradient(GradientCommand {
        rect,
        kind: gradient.kind,
        stops,
    }))
}

/// `line`: the gradient line's length in px, what a length stop divides by.
fn resolve_gradient_stops(stops: &[ColorStop], alpha: f32, line: f32) -> Vec<ResolvedStop> {
    // CSS auto-position rules (simplified):
    //   1. First stop without a position pins to 0.0; last pins to 1.0.
    //   2. Any unpositioned stop between two positioned ones is filled in by
    //      even distribution along the gap.
    //   3. After the pass, positions are clamped to be monotonically
    //      non-decreasing so a malformed gradient never produces NaN math.
    let n = stops.len();
    if n == 0 {
        return Vec::new();
    }
    let mut positions: Vec<Option<f32>> = stops
        .iter()
        .map(|stop| {
            stop.position.map(|position| match position {
                StopPosition::Fraction(f) => f,
                StopPosition::Px(px) if line > 0.0 => px / line,
                StopPosition::Px(_) => 0.0,
                StopPosition::Both { fraction, px } if line > 0.0 => fraction + px / line,
                StopPosition::Both { fraction, .. } => fraction,
            })
        })
        .collect();
    if positions[0].is_none() {
        positions[0] = Some(0.0);
    }
    if positions[n - 1].is_none() {
        positions[n - 1] = Some(1.0);
    }
    let mut last_known = 0;
    for i in 1..n {
        if positions[i].is_some() {
            // Distribute every still-unknown stop in (last_known, i) evenly.
            // Both unwraps hold: index 0 was filled above and `last_known`
            // only ever moves to an `i` whose position is Some.
            let start = positions[last_known].unwrap();
            let end = positions[i].unwrap();
            let span = i - last_known;
            for offset in 1..span {
                if positions[last_known + offset].is_none() {
                    let t = offset as f32 / span as f32;
                    positions[last_known + offset] = Some(start + (end - start) * t);
                }
            }
            last_known = i;
        }
    }
    let mut last = 0.0;
    let mut out = Vec::with_capacity(n);
    for (i, position) in positions.iter().enumerate() {
        let mut p = position.unwrap_or(last);
        if p < last {
            p = last;
        }
        last = p;
        out.push(ResolvedStop {
            position: p,
            color: apply_alpha(stops[i].color, alpha),
        });
    }
    out
}

fn border_radii(node: &crate::style::NodeStyle) -> CornerRadii {
    // The shorthand `border-radius` is expanded into four corner properties at parse time,
    // so painting just reads each corner independently.
    CornerRadii {
        tl: corner_radius(node, "border-top-left-radius"),
        tr: corner_radius(node, "border-top-right-radius"),
        br: corner_radius(node, "border-bottom-right-radius"),
        bl: corner_radius(node, "border-bottom-left-radius"),
    }
}

fn corner_radius(node: &crate::style::NodeStyle, name: &str) -> f32 {
    match node.value(name) {
        Some(Value::Length(value, Unit::Px)) => *value,
        _ => 0.0,
    }
}

fn text_shadow_commands(layout_box: &LayoutBox, alpha: f32, commands: &mut Vec<DisplayCommand>) {
    // Only the actual text-bearing layout box paints a shadow — Element
    // boxes never carry text on their own, so they short-circuit here.
    let Some(node) = layout_box.styled_node() else {
        return;
    };
    let text = match &node.node_type {
        NodeType::Text(text) => crate::layout::collapsed_text(node, text),
        NodeType::Element(_) | NodeType::Comment(_) | NodeType::DocumentFragment => return,
    };
    let Some(Value::TextShadow(shadows)) = node.value("text-shadow") else {
        return;
    };

    let lines = text_lines(layout_box, node, &text);

    // The shadow is just a second Text command at the offset position with
    // the shadow color. blur_radius is parsed but ignored for now — proper
    // glyph blur would need a per-glyph rasterize-then-blur pass. It
    // mirrors the visible text's lines (wrap, leading, spacing). The first
    // shadow is the topmost (CSS Text Decoration 3 §4).
    let shadows = shadows.iter().rev().map(|shadow| {
        DisplayCommand::Text(TextCommand {
            text: text.clone(),
            x: layout_box.dimensions.content.x + shadow.offset_x,
            y: layout_box.dimensions.content.y + lines.leading + shadow.offset_y,
            color: apply_alpha(shadow.color, alpha),
            font_size: lines.font_size,
            wrap_width: lines.wrap_width,
            font_family: font_families(node),
            font_weight: font_weight_value(node),
            line_height: Some(lines.line_height),
        })
    });
    commands.extend(shadows);
}

/// How a text box's glyph rows sit in the line boxes layout gave it.
struct TextLines {
    font_size: f32,
    /// From the content box's top to the first row's glyph box.
    leading: f32,
    /// `None` = one unwrapped row (`white-space: nowrap` / `pre`).
    wrap_width: Option<f32>,
    line_height: f32,
}

/// Compat round 7 3a. A wrapped text box is one command for all its rows,
/// `line-height` apart from the box's top. A single row sits in the middle
/// of its box: its line, or a flex or grid item that holds bare text. Such an
/// item is a glyph row tall (`intrinsic_height`) unless stretched, or shrunk:
/// then the row stays at its top. No wrapping where `white-space` forbids it:
/// the width and row count layout measured unwrapped are what paint draws.
fn text_lines(layout_box: &LayoutBox, node: &crate::style::NodeStyle, text: &str) -> TextLines {
    let font_size = font_size(node);
    let content = layout_box.dimensions.content;
    let line_height = crate::layout::inline_line_height_px(node);
    let wrap_width = (!crate::layout::text_never_wraps(node)).then_some(content.width);
    let rows = crate::layout::text_line_count(node, text, wrap_width);
    let row_box = if rows > 1 && content.height > line_height * 1.5 {
        line_height
    } else {
        content.height.max(glyph_row(font_size).min(line_height))
    };
    TextLines {
        font_size,
        leading: half_leading(row_box, font_size),
        wrap_width,
        line_height,
    }
}

fn text_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    let text = match &node.node_type {
        // CSS whitespace processing: collapse multi-space / newline runs
        // to a single space when white-space is normal/nowrap. The DOM
        // text node itself stays untouched — only the painted glyph row
        // sees the collapsed form, matching what real browsers do at
        // layout time.
        NodeType::Text(text) => crate::layout::collapsed_text(node, text),
        NodeType::Element(_) | NodeType::Comment(_) | NodeType::DocumentFragment => return None,
    };

    // CSS half-leading: when line-height > font-size, the extra space splits
    // evenly above and below the glyph so the text sits centered inside its
    // line box. This is what makes `line-height: 2` look balanced rather than
    // pushing the glyph to the top of an oversized box. Inline layout
    // reserved `content.height` for the wrapped paragraph (Phase 4.4c); the
    // same wrap budget at paint time puts the glyphs on the lines layout
    // planned for (`text_lines`).
    let lines = text_lines(layout_box, node, &text);

    Some(DisplayCommand::Text(TextCommand {
        text,
        x: layout_box.dimensions.content.x,
        y: layout_box.dimensions.content.y + lines.leading,
        color: apply_alpha(text_color(node), alpha),
        font_size: lines.font_size,
        wrap_width: lines.wrap_width,
        font_family: font_families(node),
        font_weight: font_weight_value(node),
        line_height: Some(lines.line_height),
    }))
}

// Emits the `value` attribute of an <input> / <textarea> element as
// Text commands sitting inside the field's content box. This is what
// gives an unfocused field its readable text — the value attribute IS
// the visible text in the toy browser (the "value 속성 = 표시 텍스트"
// decision from the Step 4 design notes). Returns an empty vector for
// non-field elements and for fields whose value is empty (placeholder
// rendering is deferred).
//
// For `<input>` we keep the original single-line layout: half-leading
// vertically centers the glyph row inside a tall padded box. For
// `<textarea>` we split the value on `\n` and emit one Text command per
// line, stacked top-to-bottom from the content origin. Author content
// with a long unwrapped line still over-runs the right edge — soft
// wrapping at the box width is a follow-up.
/// Where a text field's value starts painting in its content box `content`
/// (compat round 7 1d): a single-line `<input>`'s glyph row is centred
/// (half-leading), a `<textarea>`'s rows stack from the top. The one origin
/// the value paint, the caret and the composition underline share — the
/// caret used the content box's top, 18px above naver's centred value.
pub fn field_text_origin(content: Rect, glyph_size: f32, is_textarea: bool) -> (f32, f32) {
    if is_textarea {
        (content.x, content.y)
    } else {
        (
            content.x,
            content.y + half_leading(content.height, glyph_size),
        )
    }
}

/// The label a button-type `<input>` (`submit` / `reset` / `button`) shows
/// (compat round 7 1b): its `value` — kept as written, spaces and all
/// (`white-space: pre`) — else the default label (`Submit` / `Reset`,
/// nothing for `button`). `None` for every other element.
pub fn button_input_label(element: &crate::dom::ElementData) -> Option<String> {
    if element.tag_name != "input" {
        return None;
    }
    let input_type = element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let default = match input_type.as_str() {
        "submit" => "Submit",
        "reset" => "Reset",
        "button" => "",
        _ => return None,
    };
    Some(
        element
            .attributes
            .get("value")
            .cloned()
            .unwrap_or_else(|| default.to_string()),
    )
}

/// What a text field shows for its `value`: the value itself, or one bullet
/// per character for `type=password` (the value must never be painted).
/// `None` for inputs that don't display their value as text (checkbox,
/// radio, hidden, submit-style buttons paint differently or not at all).
pub fn field_display_value(element: &crate::dom::ElementData) -> Option<String> {
    let value = element.attributes.get("value")?;
    if element.tag_name == "textarea" {
        return Some(value.clone());
    }
    if element.tag_name != "input" {
        return None;
    }
    let input_type = element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match input_type.as_str() {
        "password" => Some("•".repeat(value.chars().count())),
        "checkbox" | "radio" | "hidden" | "submit" | "button" | "reset" | "image" => None,
        _ => Some(value.clone()),
    }
}

/// Checked checkbox / radio. Checkbox: the box filled with an accent
/// colour and a white tick (two rotated strokes). Radio: a round dot.
fn check_mark_commands(layout_box: &LayoutBox, alpha: f32) -> Vec<DisplayCommand> {
    let Some(node) = layout_box.styled_node() else {
        return Vec::new();
    };
    let NodeType::Element(element) = &node.node_type else {
        return Vec::new();
    };
    if element.tag_name != "input" || !element.attributes.contains_key("checked") {
        return Vec::new();
    }
    let input_type = element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let content = layout_box.dimensions.content;
    let accent = apply_alpha(
        Color {
            r: 37,
            g: 99,
            b: 235,
            a: 255,
        },
        alpha,
    );
    match input_type.as_str() {
        "checkbox" => {
            let white = apply_alpha(Color::WHITE, alpha);
            let (w, h) = (content.width, content.height);
            let thickness = (w.min(h) * 0.16).max(1.5);
            // Tick: down-right from the left, then up-right to the top.
            let stroke = |x0: f32, y0: f32, x1: f32, y1: f32| {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let length = (dx * dx + dy * dy).sqrt();
                DisplayCommand::TransformGroup(
                    Affine::translate(content.x + x0, content.y + y0)
                        .compose(Affine::rotate(dy.atan2(dx))),
                    vec![DisplayCommand::SolidRect(
                        white,
                        Rect {
                            x: 0.0,
                            y: -thickness / 2.0,
                            width: length,
                            height: thickness,
                        },
                    )],
                )
            };
            vec![
                DisplayCommand::SolidRect(accent, content),
                stroke(0.20 * w, 0.52 * h, 0.42 * w, 0.74 * h),
                stroke(0.40 * w, 0.74 * h, 0.80 * w, 0.28 * h),
            ]
        }
        "radio" => {
            let inset = (content.width.min(content.height) * 0.25).max(1.0);
            let dot = Rect {
                x: content.x + inset,
                y: content.y + inset,
                width: (content.width - inset * 2.0).max(1.0),
                height: (content.height - inset * 2.0).max(1.0),
            };
            let r = dot.width.min(dot.height) / 2.0;
            vec![DisplayCommand::RoundedRect(
                accent,
                dot,
                CornerRadii {
                    tl: r,
                    tr: r,
                    br: r,
                    bl: r,
                },
            )]
        }
        _ => Vec::new(),
    }
}

fn input_value_text_commands(layout_box: &LayoutBox, alpha: f32) -> Vec<DisplayCommand> {
    let Some(node) = layout_box.styled_node() else {
        return Vec::new();
    };
    let element = match &node.node_type {
        NodeType::Element(element) => element,
        NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => return Vec::new(),
    };
    let is_textarea = match element.tag_name.as_str() {
        "input" => false,
        "textarea" => true,
        _ => return Vec::new(),
    };
    if let Some(label) = button_input_label(element) {
        return button_label_commands(layout_box, node, &label, alpha);
    }
    let Some(value) = field_display_value(element) else {
        return Vec::new();
    };
    let value = &value;
    if value.is_empty() {
        return Vec::new();
    }

    let glyph_size = font_size(node);
    let color = apply_alpha(text_color(node), alpha);
    let content = layout_box.dimensions.content;

    let family = font_families(node);
    let weight = font_weight_value(node);

    let (origin_x, origin_y) = field_text_origin(content, glyph_size, is_textarea);
    if !is_textarea {
        return vec![DisplayCommand::Text(TextCommand {
            text: value.clone(),
            x: origin_x,
            y: origin_y,
            color,
            font_size: glyph_size,
            // Single-line `<input>` does not wrap — over-long values just
            // overflow the field box, matching the toy browser's existing
            // behaviour. Soft wrapping is the textarea path's job.
            wrap_width: None,
            font_family: family,
            font_weight: weight,
            line_height: None,
        })];
    }

    // `split('\n')` keeps trailing empty entries — important so a
    // value ending in `\n` reserves a blank caret row. Empty lines are
    // dropped from the paint list (no glyphs to draw) but the caret
    // path counts them through `value.split('\n').count()` so they
    // still occupy a row visually.
    value
        .split('\n')
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .map(|(row, line)| {
            DisplayCommand::Text(TextCommand {
                text: line.to_string(),
                x: origin_x,
                y: origin_y + glyph_size * row as f32,
                color,
                font_size: glyph_size,
                // The caller already split on `\n`; each piece prints as
                // its own row without further wrapping.
                wrap_width: None,
                font_family: family.clone(),
                font_weight: weight,
                line_height: None,
            })
        })
        .collect()
}

/// A button-type `<input>`'s label (compat round 7 1b): one row, never
/// wrapped or collapsed (`white-space: pre`), centred both ways in the
/// content box — left-aligned when it is wider than the box.
fn button_label_commands(
    layout_box: &LayoutBox,
    node: &crate::style::NodeStyle,
    label: &str,
    alpha: f32,
) -> Vec<DisplayCommand> {
    if label.is_empty() {
        return Vec::new();
    }
    let glyph_size = font_size(node);
    let content = layout_box.dimensions.content;
    let family = font_families(node);
    let weight = font_weight_value(node);
    let (width, _) = crate::render::measure_text_wrap_with_family(
        label,
        glyph_size,
        None,
        family.as_deref(),
        weight,
    );
    vec![DisplayCommand::Text(TextCommand {
        text: label.to_string(),
        x: content.x + ((content.width - width) / 2.0).max(0.0),
        y: content.y + half_leading(content.height, glyph_size),
        color: apply_alpha(text_color(node), alpha),
        font_size: glyph_size,
        wrap_width: None,
        font_family: family,
        font_weight: weight,
        line_height: None,
    })]
}

/// The colour of `outline-style: auto` — a fixed blue ring, close to
/// Chrome's focus ring (compat round 5 4d).
const FOCUS_RING_COLOR: Color = Color {
    r: 0,
    g: 95,
    b: 204,
    a: 255,
};

/// `outline` (compat round 5 4d): a ring `outline-width` wide,
/// `outline-offset` outside the border box, its corners the border radii
/// grown by offset + width (square corners stay square), as one
/// `RoundedBorder`. Every style paints solid (`dashed`, `double`, … are
/// approximated); `auto` is a 2px ring in [`FOCUS_RING_COLOR`] whatever
/// the width and colour say. Paint only: layout, hit test and scroll
/// extent ignore it (the document height reads painted bottoms, so a ring
/// at the very bottom adds its few pixels — as a `box-shadow` does).
fn outline_command(layout_box: &LayoutBox, alpha: f32) -> Option<DisplayCommand> {
    let node = layout_box.styled_node()?;
    if !matches!(node.node_type, crate::dom::NodeType::Element(_)) {
        return None;
    }
    let style = match node.value("outline-style") {
        Some(Value::Keyword(style)) => style.to_ascii_lowercase(),
        _ => return None,
    };
    let (width, color) = match style.as_str() {
        "none" | "hidden" => return None,
        "auto" => (2.0, FOCUS_RING_COLOR),
        _ => {
            let width = match node.value("outline-width") {
                Some(Value::Length(v, Unit::Px)) => *v,
                Some(Value::Keyword(k)) => match k.to_ascii_lowercase().as_str() {
                    "thin" => 1.0,
                    "thick" => 5.0,
                    _ => 3.0,
                },
                None => 3.0,
                _ => return None,
            };
            let color = match node.value("outline-color") {
                Some(Value::Color(color)) => *color,
                _ => text_color(node),
            };
            (width, color)
        }
    };
    if !(width.is_finite() && width > 0.0) || color.a == 0 {
        return None;
    }
    let offset = match node.value("outline-offset") {
        Some(Value::Length(v, Unit::Px)) if v.is_finite() => *v,
        _ => 0.0,
    };
    let grow = offset + width;
    let border_box = layout_box.dimensions.border_box();
    let rect = Rect {
        x: border_box.x - grow,
        y: border_box.y - grow,
        width: border_box.width + 2.0 * grow,
        height: border_box.height + 2.0 * grow,
    };
    let finite = [rect.x, rect.y, rect.width, rect.height]
        .iter()
        .all(|v| v.is_finite());
    if !(finite && rect.width > 0.0 && rect.height > 0.0) {
        return None;
    }
    let corner = |r: f32| if r > 0.0 { (r + grow).max(0.0) } else { 0.0 };
    let radii = border_radii(node);
    let color = apply_alpha(color, alpha);
    Some(DisplayCommand::RoundedBorder(RoundedBorderCommand {
        rect,
        radii: CornerRadii {
            tl: corner(radii.tl),
            tr: corner(radii.tr),
            br: corner(radii.br),
            bl: corner(radii.bl),
        },
        widths: [width; 4],
        colors: [color; 4],
    }))
}

fn border_commands(layout_box: &LayoutBox, alpha: f32) -> Vec<DisplayCommand> {
    let node = match layout_box.styled_node() {
        Some(node) => node,
        None => return Vec::new(),
    };
    // CSS spec: when `border-color` is unset, the border paints in the
    // element's `color` (effectively `currentColor`). Falling back here
    // means a `<hr>` or `<div style="border-top: 1px solid">` paints
    // even without an explicit border-color, matching what every real
    // browser does.
    // Per side (step 1b): `border-{side}-color` from the author's border
    // shorthands/longhands wins; `currentcolor` (what the `border`
    // shorthand resets the colour to) is the text colour; otherwise the
    // single UA `border-color`, else the text colour.
    let side_color = |side: &str| {
        let color = match node.value(&format!("border-{side}-color")) {
            Some(Value::Color(color)) => *color,
            Some(Value::Keyword(_)) => text_color(node),
            _ => match node.value("border-color") {
                Some(Value::Color(color)) => *color,
                _ => text_color(node),
            },
        };
        apply_alpha(color, alpha)
    };
    let border = layout_box.dimensions.border;
    if border.left == 0.0 && border.right == 0.0 && border.top == 0.0 && border.bottom == 0.0 {
        return Vec::new();
    }

    let border_box = layout_box.dimensions.border_box();
    // Rounded corners (follow-up F3): one ring with the corners cut, not
    // four square strips over the rounded background.
    let radii = border_radii(node);
    if radii.tl > 0.0 || radii.tr > 0.0 || radii.br > 0.0 || radii.bl > 0.0 {
        return vec![DisplayCommand::RoundedBorder(RoundedBorderCommand {
            rect: border_box,
            radii,
            widths: [border.top, border.right, border.bottom, border.left],
            colors: [
                side_color("top"),
                side_color("right"),
                side_color("bottom"),
                side_color("left"),
            ],
        })];
    }
    let mut commands = Vec::new();

    if border.top > 0.0 {
        commands.push(DisplayCommand::SolidRect(
            side_color("top"),
            Rect {
                x: border_box.x,
                y: border_box.y,
                width: border_box.width,
                height: border.top,
            },
        ));
    }

    if border.bottom > 0.0 {
        commands.push(DisplayCommand::SolidRect(
            side_color("bottom"),
            Rect {
                x: border_box.x,
                y: border_box.y + border_box.height - border.bottom,
                width: border_box.width,
                height: border.bottom,
            },
        ));
    }

    if border.left > 0.0 {
        commands.push(DisplayCommand::SolidRect(
            side_color("left"),
            Rect {
                x: border_box.x,
                y: border_box.y,
                width: border.left,
                height: border_box.height,
            },
        ));
    }

    if border.right > 0.0 {
        commands.push(DisplayCommand::SolidRect(
            side_color("right"),
            Rect {
                x: border_box.x + border_box.width - border.right,
                y: border_box.y,
                width: border.right,
                height: border_box.height,
            },
        ));
    }

    commands
}

fn text_color(node: &crate::style::NodeStyle) -> Color {
    match node.value("color") {
        Some(Value::Color(color)) => *color,
        _ => Color::BLACK,
    }
}

fn font_size(node: &crate::style::NodeStyle) -> f32 {
    match node.value("font-size") {
        Some(Value::Length(value, Unit::Px)) => *value,
        _ => 16.0,
    }
}

/// Resolve the cascaded `font-weight` to the CSS numeric scale (1-1000).
/// `bold` and `normal` keywords map to 700 / 400; explicit numeric values
/// pass through clamped. Anything else (missing declaration, unparsed
/// value, relative keywords like `bolder`/`lighter` we don't yet handle)
/// falls back to 400, which is what cosmic-text uses for the default
/// face.
pub(crate) fn font_weight_value(node: &crate::style::NodeStyle) -> u16 {
    match node.value("font-weight") {
        Some(Value::Keyword(keyword)) => match keyword.to_ascii_lowercase().as_str() {
            "bold" => 700,
            "normal" => 400,
            _ => 400,
        },
        Some(Value::Number(n)) => (n.round() as i32).clamp(1, 1000) as u16,
        _ => 400,
    }
}

impl LayoutBox {
    pub(crate) fn styled_node(&self) -> Option<&crate::style::NodeStyle> {
        match &self.box_type {
            crate::layout::BoxType::BlockNode(node)
            | crate::layout::BoxType::FlexNode(node)
            | crate::layout::BoxType::GridNode(node)
            | crate::layout::BoxType::TableNode(node) => Some(node),
            crate::layout::BoxType::AnonymousBlock => None,
        }
    }

    pub(crate) fn styled_node_mut(
        &mut self,
    ) -> Option<&mut std::sync::Arc<crate::style::NodeStyle>> {
        match &mut self.box_type {
            crate::layout::BoxType::BlockNode(node)
            | crate::layout::BoxType::FlexNode(node)
            | crate::layout::BoxType::GridNode(node)
            | crate::layout::BoxType::TableNode(node) => Some(node),
            crate::layout::BoxType::AnonymousBlock => None,
        }
    }
}

impl Dimensions {
    pub(crate) fn padding_box(&self) -> Rect {
        Rect {
            x: self.content.x - self.padding.left,
            y: self.content.y - self.padding.top,
            width: self.content.width + self.padding.left + self.padding.right,
            height: self.content.height + self.padding.top + self.padding.bottom,
        }
    }

    pub(crate) fn border_box(&self) -> Rect {
        let padding_box = self.padding_box();
        Rect {
            x: padding_box.x - self.border.left,
            y: padding_box.y - self.border.top,
            width: padding_box.width + self.border.left + self.border.right,
            height: padding_box.height + self.border.top + self.border.bottom,
        }
    }

    pub(crate) fn margin_box(&self) -> Rect {
        let border_box = self.border_box();
        Rect {
            x: border_box.x - self.margin.left,
            y: border_box.y - self.margin.top,
            width: border_box.width + self.margin.left + self.margin.right,
            height: border_box.height + self.margin.top + self.margin.bottom,
        }
    }
}
