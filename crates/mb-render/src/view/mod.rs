// Per-frame display-list builder plus the geometry helpers the UI loop needs
// to handle clicks, hovers, and scroll bounds. Pure functions — `BrowserState`
// calls in once per frame and gets back a `DocumentView` (paint commands +
// click rects + the layout root for hit testing). Chrome painting happens
// separately in `crate::chrome`; this module only knows about the page area.

use std::{collections::HashMap, sync::Arc};

use crate::{
    chrome::CHROME_HEIGHT,
    css, dom,
    dom::{NodeId, NodeType},
    input, layout, render, resource, style, url,
};
use mb_dom::profile;

mod boundary;
mod caret;
mod changes;
mod hit;
mod links;
mod partial;
mod place;
mod scroll;
mod transforms;
pub use boundary::{Boundaries, MISSES_KEPT, Miss, is_layout_boundary_style};
pub use caret::{
    caret_commands_for_focused_input, composition_underline_commands, field_caret_rect,
    link_decoration_commands,
};
pub use changes::{BuildTimes, StyleChanges, style_changes};
use hit::{box_key, hit_testable, node_id_for_layout_box};
pub use hit::{
    compute_hovered_dom_path, compute_hovered_hit, compute_hovered_hit_scrolled,
    hit_node_in_paint_order, point_in_clip, point_in_rect,
};
pub use links::collect_link_targets;
use links::collect_link_targets_into;
pub use partial::{PartialOutcome, Updated, rounding_gap, same_but_rounding, update_document_view};
pub use place::fragment_place;
pub use scroll::{
    ScrollAlign, ScrollPlan, ScrollState, apply_scroll, node_page_rect, scroll_plan,
    scroll_plan_from, scrolled_links,
};
pub use transforms::{TransformTable, transformed_bounds};

#[derive(Debug, Clone)]
pub struct LinkTarget {
    pub href: String,
    pub rect: layout::Rect,
    pub underline: bool,
    /// The box's effective overflow clip (`layout::ClipTable`, step 3);
    /// the underline paints inside it. `None` = unclipped.
    pub clip: Option<layout::Rect>,
    /// The box's node, so the frame can move the rect and clip with the
    /// scroll containers it sits in (compat round 5 1c — [`scrolled_links`]);
    /// a generated box's key names its part (compat round 5 4a).
    pub node: Option<layout::BoxKey>,
}

#[derive(Debug, Clone)]
pub struct DocumentView {
    // `commands` are what get painted, `links` are the separately tracked clickable regions.
    // `layout_root` is kept around so post-render hit-testing (e.g. computing :hover paths
    // from the mouse position) can walk the same boxes the painter saw.
    pub commands: Vec<render::DisplayCommand>,
    pub links: Vec<LinkTarget>,
    pub layout_root: layout::LayoutBox,
    /// The styled tree the boxes were laid out from, as prepared for layout
    /// ([`layout::prepare_owned`]). A box holds its node's own style, shared
    /// with this; what is in a node is here alone. The next partial layout
    /// compares its tree with this one (compat round 8 4b).
    pub styled: Option<style::StyledNode>,
    /// Each box's effective overflow clip (compat round 3 step 3) — the one
    /// table paint, hit testing and the agent's click target read.
    pub clips: layout::ClipTable,
    /// The scroll containers of the same walk (compat round 5 step 0 P2):
    /// each one's scrollport and scrollable overflow rectangle
    /// (`scroll_extent`), and which container each box scrolls in. Layout
    /// output, independent of any scroll offset — the frame's scroll state
    /// stays outside the cache (round 5 1c).
    pub scrolls: layout::ScrollTable,
    /// Each box's accumulated paint transform (compat round 7 1d) — what
    /// the caret, the IME rect and `getBoundingClientRect` map through.
    pub transforms: TransformTable,
    /// The layout resolved the root's percentage `height`/`min-height`/
    /// `max-height` against the viewport height (step 1p), or an `<img
    /// srcset>` pick read it (`sizes` with `vh` — `image_source`) — so,
    /// unlike the rest of the view, it changes with a height-only resize.
    pub reads_viewport_height: bool,
    /// The style pass resolved a `vh`/`vmin`/`vmax` length (step 5a): the
    /// styled tree itself changes with a height-only resize.
    pub style_reads_viewport_height: bool,
    /// The scrollable height (step 1q), like Chrome's `scrollHeight` minus
    /// its viewport floor: the furthest of the root's margin-box bottom, any
    /// box's border-box bottom and any painted content — content can
    /// overflow a root sized to the viewport (`html, body {height: 100%}`).
    /// The canvas fill doesn't count. The one source for the scroll limit and
    /// the agent's `page_height`.
    pub document_height: f32,
    /// How long each pass of the build took (compat round 8 0a — wall
    /// clock, diagnostics only).
    pub build_times: BuildTimes,
    /// The content height a stretched grid item came to laid out alone,
    /// for the boundaries a partial layout laid out (compat round 8 4b —
    /// `partial.rs`): what the next one compares against.
    pub stretched_heights: HashMap<layout::BoxKey, f32>,
    /// What each in-flow block child's layout had and made (compat round
    /// 9 2단계 C1 — `layout::reuse`), for the next frame to take boxes by;
    /// empty when `MB_LAYOUT_REUSE=0`.
    pub layout_records: layout::reuse::Records,
    /// The natural image sizes and the font set the layout ran with
    /// ([`ViewInputs::images_key`]): a next frame with others takes no box
    /// from this one.
    pub images_key: u64,
}

// A view is `Send` (compat round 8 1d′): the window frees the one a
// rebuild let go of on another thread (`mb-shell`), so nothing in it may
// be an `Rc` — pictures' pixels and inline SVG are `Arc`.
const _: fn() = || {
    fn send<T: Send>() {}
    send::<DocumentView>();
};

// The deepest layout box under the mouse. `path` is the DOM-order index
// path used by the style pass for :hover/:focus rules; `node_id` is the
// back-reference into the arena used by Step 6 click dispatch. `node_id`
// is `None` only when the deepest hit is an anonymous block — none are
// produced today, so a None there reads as "no element under the cursor".
#[derive(Debug, Clone)]
pub struct HoverHit {
    pub path: Vec<usize>,
    pub node_id: Option<NodeId>,
}

pub fn build_document_view(
    parsed_document: &dom::Document,
    stylesheets: &[css::Stylesheet],
    viewport_width: usize,
    viewport_height: usize,
    current_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
    interaction: style::InteractionState,
) -> Result<DocumentView, String> {
    let inputs = ViewInputs {
        document: parsed_document,
        viewport_width,
        viewport_height,
        current_url,
        images,
    };
    let (styled, style_reads_viewport_height, mut times, lap) =
        inputs.style(stylesheets, interaction)?;
    Ok(inputs.lay_out_and_finish(styled, style_reads_viewport_height, &mut times, lap))
}

/// Whether a style pass is kept for the next one (compat round 8 3단계).
pub enum StyleKeep {
    /// No (an agent's frame, a test).
    No,
    /// Keep this one.
    Start,
    /// Start from the last one, and keep this one.
    From(Box<style::KeptStyle>),
}

/// A style pass's result.
pub(crate) struct Styled {
    pub(crate) tree: style::StyledNode,
    pub(crate) reads_viewport_height: bool,
    pub(crate) times: BuildTimes,
    pub(crate) lap: std::time::Instant,
    pub(crate) kept: Option<style::KeptStyle>,
    pub(crate) restyle: Option<style::Restyle>,
}

/// [`build_document_view`] with the style pass kept for the next frame
/// (`keep`, compat round 8 3단계): the view, what was kept, and how a pass
/// started from an earlier one went.
#[allow(clippy::too_many_arguments)]
pub fn build_document_view_keeping(
    parsed_document: &dom::Document,
    stylesheets: &[css::Stylesheet],
    viewport_width: usize,
    viewport_height: usize,
    current_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
    interaction: style::InteractionState,
    keep: StyleKeep,
) -> Result<
    (
        DocumentView,
        Option<style::KeptStyle>,
        Option<style::Restyle>,
    ),
    String,
> {
    let inputs = ViewInputs {
        document: parsed_document,
        viewport_width,
        viewport_height,
        current_url,
        images,
    };
    let Styled {
        tree,
        reads_viewport_height,
        mut times,
        lap,
        kept,
        restyle,
    } = inputs.style_keeping(stylesheets, interaction, keep)?;
    let view = inputs.lay_out_and_finish(tree, reads_viewport_height, &mut times, lap);
    Ok((view, kept, restyle))
}

/// What a view is built for, besides the sheets and the interaction state.
pub(crate) struct ViewInputs<'a> {
    pub(crate) document: &'a dom::Document,
    pub(crate) viewport_width: usize,
    pub(crate) viewport_height: usize,
    pub(crate) current_url: Option<&'a url::Url>,
    pub(crate) images: &'a HashMap<String, resource::LoadedImage>,
}

impl ViewInputs<'_> {
    /// `@media` sees the page viewport (CSS px, chrome excluded).
    pub(crate) fn media(&self) -> css::media::MediaContext {
        css::media::MediaContext::new(self.viewport_width as f32, self.viewport_height as f32)
    }

    /// The style pass: the styled tree, whether it read the viewport
    /// height, and the clock the next pass's time starts from.
    pub(crate) fn style(
        &self,
        stylesheets: &[css::Stylesheet],
        interaction: style::InteractionState,
    ) -> Result<(style::StyledNode, bool, BuildTimes, std::time::Instant), String> {
        let styled = self.style_keeping(stylesheets, interaction, StyleKeep::No)?;
        Ok((
            styled.tree,
            styled.reads_viewport_height,
            styled.times,
            styled.lap,
        ))
    }

    /// [`Self::style`], keeping the pass for the next or starting from the
    /// last one's (compat round 8 3단계) as `keep` says.
    pub(crate) fn style_keeping(
        &self,
        stylesheets: &[css::Stylesheet],
        interaction: style::InteractionState,
        keep: StyleKeep,
    ) -> Result<Styled, String> {
        // The HTML/CSS parse steps used to live here and run every frame;
        // they now happen once at navigate time (see
        // `BrowserState::install_document`) and this takes the cached
        // trees, so the per-frame pipeline is just: styled tree -> layout
        // tree -> display commands + clickable metadata.
        //
        // `.last()` over the roots mirrors the original Vec<Node> behavior
        // — when the parser emits multiple top-level siblings (e.g.
        // fragment-style HTML), the visible page is the trailing one,
        // which matches how a real browser treats stray content before
        // `<html>` as preamble.
        let root = self
            .document
            .roots()
            .last()
            .copied()
            .ok_or_else(|| "document did not produce a root node".to_string())?;
        let media = self.media();
        let started = std::time::Instant::now();
        let (tree, reads_viewport_height, kept, restyle) =
            profile::time_block("view::style_tree", || match keep {
                StyleKeep::No => {
                    let (tree, reads) = style::style_tree_reading_viewport(
                        self.document,
                        root,
                        stylesheets,
                        interaction,
                        &media,
                    );
                    (tree, reads, None, None)
                }
                StyleKeep::Start => {
                    let (tree, reads, kept) = style::style_tree_kept(
                        self.document,
                        root,
                        stylesheets,
                        interaction,
                        &media,
                    );
                    (tree, reads, Some(kept), None)
                }
                StyleKeep::From(kept) => {
                    let (tree, reads, kept, restyle) = style::restyle_tree(
                        self.document,
                        root,
                        stylesheets,
                        interaction,
                        &media,
                        *kept,
                    );
                    (tree, reads, Some(kept), Some(restyle))
                }
            });
        let lap = std::time::Instant::now();
        let times = BuildTimes {
            style_ms: ms_between(started, lap),
            ..BuildTimes::default()
        };
        Ok(Styled {
            tree,
            reads_viewport_height,
            times,
            lap,
            kept,
            restyle,
        })
    }

    /// Layout from the root, then [`Self::finish`].
    pub(crate) fn lay_out_and_finish(
        &self,
        styled: style::StyledNode,
        style_reads_viewport_height: bool,
        times: &mut BuildTimes,
        lap: std::time::Instant,
    ) -> DocumentView {
        self.lay_out_prepared_and_finish(
            layout::prepare_owned(styled),
            style_reads_viewport_height,
            times,
            lap,
        )
    }

    /// [`Self::lay_out_and_finish`] for a tree already prepared for layout
    /// (`layout::prepare_owned` — preparing twice is not the same).
    pub(crate) fn lay_out_prepared_and_finish(
        &self,
        styled: style::StyledNode,
        style_reads_viewport_height: bool,
        times: &mut BuildTimes,
        lap: std::time::Instant,
    ) -> DocumentView {
        // Only a percentage on the root can reach the initial containing
        // block's height; anything below it chains through the root. Read
        // before layout takes the styled tree (it fixes it up in place).
        let root_reads_viewport_height = root_reads_viewport_height(&styled);
        // An `<img srcset>` pick whose `sizes` reads the height (`vh`, a
        // height condition) makes the view height-dependent too.
        let ((layout, layout_images_read_height), records) =
            profile::time_block("view::layout_tree", || {
                layout::reuse::recording(|| {
                    self.with_layout_context(|| {
                        layout::layout_prepared_tree(
                            &styled,
                            self.viewport_width as f32,
                            Some(self.viewport_height as f32),
                        )
                    })
                })
            });
        let lap = split(lap, &mut times.layout_ms);
        let mut view = self.finish(
            layout,
            styled,
            root_reads_viewport_height || layout_images_read_height,
            style_reads_viewport_height,
            times,
            lap,
        );
        view.layout_records = records;
        view.images_key = self.images_key();
        view
    }

    /// The natural sizes of the pictures the layout reads and the font set
    /// it measures text with, as one number: two frames with the same one
    /// laid images and text out at the same sizes (compat round 9 2단계 C1;
    /// the fonts since r9-11, where korea-kr's icon font came in between
    /// two frames). 0 when the layout cache is off.
    pub(crate) fn images_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        if !layout::reuse::enabled() {
            return 0;
        }
        let mut sizes: Vec<_> = self
            .images
            .iter()
            .map(|(src, image)| {
                (
                    src.as_str(),
                    image.width,
                    image.height,
                    image.natural.map(|(w, h)| (w.to_bits(), h.to_bits())),
                )
            })
            .collect();
        sizes.sort();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        sizes.hash(&mut hasher);
        crate::font_system::fonts_key().hash(&mut hasher);
        hasher.finish() | 1
    }

    /// Runs a layout pass the way the view's layout runs: with the page's
    /// natural image sizes, noting whether an image pick read the viewport
    /// height.
    pub(crate) fn with_layout_context<T>(&self, run: impl FnOnce() -> T) -> (T, bool) {
        crate::image_source::track_viewport_height_reads(|| {
            layout::with_natural_image_sizes(self.images, self.current_url, self.media(), run)
        })
    }

    /// The tables, the display list and the link targets of a laid-out
    /// tree.
    pub(crate) fn finish(
        &self,
        layout: layout::LayoutBox,
        styled: style::StyledNode,
        layout_reads_viewport_height: bool,
        style_reads_viewport_height: bool,
        times: &mut BuildTimes,
        lap: std::time::Instant,
    ) -> DocumentView {
        let (viewport_width, viewport_height) = (self.viewport_width, self.viewport_height);
        let (clips, scrolls) = profile::time_block("view::compute_clips", || {
            layout::compute_clips_and_scrolls(&layout)
        });
        let transforms = profile::time_block("view::transforms", || TransformTable::build(&layout));
        let lap = split(lap, &mut times.tables_ms);
        let links = profile::time_block("view::collect_link_targets", || {
            let mut links = Vec::new();
            collect_link_targets_into(
                &layout,
                None,
                false,
                render::Affine::IDENTITY,
                &clips,
                Some(self.document),
                &mut links,
            );
            links
        });
        let lap = split(lap, &mut times.links_ms);
        let ((commands, scroll_height), paint_images_read_height) =
            crate::image_source::track_viewport_height_reads(|| {
                paint(
                    &layout,
                    Some(&styled),
                    (&clips, &scrolls),
                    &links,
                    (viewport_width, viewport_height),
                    self.current_url,
                    self.images,
                )
            });
        split(lap, &mut times.paint_ms);
        let reads_viewport_height = layout_reads_viewport_height || paint_images_read_height;
        DocumentView {
            commands,
            links,
            layout_root: layout,
            styled: Some(styled),
            clips,
            scrolls,
            transforms,
            reads_viewport_height,
            style_reads_viewport_height,
            document_height: scroll_height,
            build_times: *times,
            stretched_heights: HashMap::new(),
            layout_records: layout::reuse::Records::default(),
            images_key: 0,
        }
    }
}

/// Whether the root's `height`/`min-height`/`max-height` is a percentage —
/// what resolves against the viewport height (step 1p).
pub(crate) fn root_reads_viewport_height(styled: &style::StyledNode) -> bool {
    ["height", "min-height", "max-height"]
        .iter()
        .any(|name| match styled.value(name) {
            Some(css::Value::Length(_, css::Unit::Percent)) => true,
            Some(css::Value::Calc(calc)) => calc.has_percent(),
            _ => false,
        })
}

fn ms_between(from: std::time::Instant, to: std::time::Instant) -> f64 {
    (to - from).as_secs_f64() * 1000.0
}

/// Puts the time since `lap` in `slot` and returns now.
fn split(lap: std::time::Instant, slot: &mut f64) -> std::time::Instant {
    let now = std::time::Instant::now();
    *slot = ms_between(lap, now);
    now
}

/// Repaint `view` after the only change since it was built was text field
/// `node`'s value (compat round 7 4e — a keystroke). A field's value is
/// painted text, never laid out (`field_display_value` /
/// `input_value_text_commands`; layout sizes a field from its style), so
/// the style and layout trees stand: the field's box gets the new value
/// and the display list is built again from the same boxes — about 3 ms
/// on daum against 65 for a full view. The caller decides that nothing a
/// selector reads changed (`Selector::reads_control_value`). `false` when no
/// box shows `node`.
pub fn repaint_field_value(
    view: &mut DocumentView,
    node: dom::NodeId,
    value: Option<&str>,
    viewport_width: usize,
    viewport_height: usize,
    current_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
) -> bool {
    // (In the tree too: a partial layout compares the next one with it.)
    if !set_field_value(view, node, value) {
        return false;
    }
    let (commands, scroll_height) = paint(
        &view.layout_root,
        view.styled.as_ref(),
        (&view.clips, &view.scrolls),
        &view.links,
        (viewport_width, viewport_height),
        current_url,
        images,
    );
    view.commands = commands;
    view.document_height = scroll_height;
    true
}

/// `own` with the value `value` (`None` = no attribute).
fn with_field_value(own: &style::NodeStyle, value: Option<&str>) -> Option<Arc<style::NodeStyle>> {
    let mut own = own.clone();
    let dom::NodeType::Element(element) = &mut own.node_type else {
        return None;
    };
    match value {
        Some(value) => {
            element.attributes.insert("value".into(), value.to_string());
        }
        None => {
            element.attributes.remove("value");
        }
    }
    Some(Arc::new(own))
}

/// Give `node` in the view's styled tree, and every box of it, the value
/// `value`. `false` when no box is of it.
fn set_field_value(view: &mut DocumentView, node: dom::NodeId, value: Option<&str>) -> bool {
    let is_it = |own: &style::NodeStyle| own.node_id == node && own.pseudo.is_none();
    // The one the boxes and the tree share.
    let mut with_value = None;
    let mut found = false;
    let mut stack = vec![&mut view.layout_root];
    while let Some(layout_box) = stack.pop() {
        if let Some(own) = layout_box.styled_node_mut()
            && is_it(own)
        {
            if with_value.is_none() {
                with_value = with_field_value(own, value);
            }
            if let Some(with_value) = &with_value {
                *own = Arc::clone(with_value);
                found = true;
            }
        }
        stack.extend(&mut layout_box.children);
    }
    let Some(with_value) = with_value else {
        return false;
    };
    let mut stack: Vec<_> = view.styled.as_mut().into_iter().collect();
    while let Some(styled) = stack.pop() {
        if is_it(styled) {
            styled.own = Arc::clone(&with_value);
        }
        stack.extend(&mut styled.children);
    }
    found
}

/// The display list of a laid-out tree — boxes, images, the canvas fill —
/// and the scrollable height it measures.
fn paint(
    layout: &layout::LayoutBox,
    styled: Option<&style::StyledNode>,
    (clips, scrolls): (&layout::ClipTable, &layout::ScrollTable),
    links: &[LinkTarget],
    (viewport_width, viewport_height): (usize, usize),
    current_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
) -> (Vec<render::DisplayCommand>, f32) {
    let paint_ctx = render::PaintContext {
        base_url: current_url,
        images,
        viewport: css::media::MediaContext::new(viewport_width as f32, viewport_height as f32),
    };
    let (mut commands, hidden_commands) = profile::time_block("view::build_display_list", || {
        let lines = links.iter().filter(|link| link.underline);
        let lines = lines.filter_map(|link| link.node).collect();
        render::build_display_list_with_hidden(layout, &paint_ctx, clips, scrolls, &lines)
    });
    // Measured before the canvas fill goes in (it spans the viewport).
    // `visibility: hidden` content still scrolls (step 1a).
    let scroll_height = commands
        .iter()
        .chain(&hidden_commands)
        .filter(|command| {
            !matches!(command, render::DisplayCommand::PinGroup(node, _)
                if is_fixed_to_the_window(*node, scrolls))
        })
        .map(command_bottom)
        .fold(margin_box_bottom(layout), f32::max)
        .max(layout_overflow_bottom(layout, clips, scrolls));
    if let Some(color) = styled.and_then(canvas_background) {
        // Cover the viewport and the whole document, under everything.
        let height = (viewport_height as f32).max(scroll_height);
        let canvas = layout::Rect {
            x: 0.0,
            y: 0.0,
            width: viewport_width as f32,
            height,
        };
        commands.insert(0, render::DisplayCommand::SolidRect(color, canvas));
    }
    (commands, scroll_height)
}

/// The canvas colour (CSS Backgrounds 3 §2.11.2): the root `<html>`'s
/// `background-color`, or — when that is transparent — the `<body>`'s.
/// Only a colour propagates; a root background *image* still paints in its
/// own box only (not modelled). The box itself keeps painting its colour on
/// top — same colour, so only a translucent one shows twice.
fn canvas_background(html: &style::StyledNode) -> Option<css::Color> {
    let opaque_color = |node: &style::NodeStyle| match node.value("background-color") {
        Some(css::Value::Color(color)) if color.a > 0 => Some(*color),
        _ => None,
    };
    if !matches!(&html.node_type, NodeType::Element(e) if e.tag_name.eq_ignore_ascii_case("html")) {
        return None;
    }
    opaque_color(html).or_else(|| {
        let body = html.children.iter().find(
            |child| matches!(&child.node_type, NodeType::Element(e) if e.tag_name.eq_ignore_ascii_case("body")),
        )?;
        opaque_color(body)
    })
}

/// The lowest border-box bottom in the layout tree — Chrome's scrollable
/// overflow counts boxes, not just what they paint (an empty 3,000px box
/// still scrolls). A box counts only as far as its overflow clip lets it
/// (compat round 3 step 3 — content cut by `overflow: hidden` doesn't
/// scroll), and not at all when the clip hides it. Iterative: layout trees
/// are as deep as the DOM. What is fixed to the window scrolls nothing into
/// view.
fn layout_overflow_bottom(
    root: &layout::LayoutBox,
    clips: &layout::ClipTable,
    scrolls: &layout::ScrollTable,
) -> f32 {
    let mut bottom = 0.0_f32;
    let mut stack = vec![root];
    while let Some(layout_box) = stack.pop() {
        if layout::box_styled_node(layout_box)
            .is_some_and(|node| is_fixed_to_the_window(node.node_id, scrolls))
        {
            continue;
        }
        let d = &layout_box.dimensions;
        let border = layout::Rect {
            x: d.content.x - d.padding.left - d.border.left,
            y: d.content.y - d.padding.top - d.border.top,
            width: d.content.width
                + d.padding.left
                + d.padding.right
                + d.border.left
                + d.border.right,
            height: d.content.height
                + d.padding.top
                + d.padding.bottom
                + d.border.top
                + d.border.bottom,
        };
        let visible = match box_key(layout_box) {
            Some(key) => clips.visible_rect(key, border),
            None => Some(border),
        };
        if let Some(visible) = visible {
            bottom = bottom.max(visible.y + visible.height);
        }
        stack.extend(layout_box.children.iter());
    }
    bottom
}

/// Whether `node` is `position: fixed` with no box around it that holds it (a
/// `transform`).
fn is_fixed_to_the_window(node: dom::NodeId, scrolls: &layout::ScrollTable) -> bool {
    scrolls
        .pin(node)
        .is_some_and(|pin| pin.kind == layout::PinKind::Fixed)
}

fn margin_box_bottom(layout_box: &layout::LayoutBox) -> f32 {
    let d = &layout_box.dimensions;
    d.content.y + d.content.height + d.padding.bottom + d.border.bottom + d.margin.bottom
}

pub fn document_height(commands: &[render::DisplayCommand]) -> f32 {
    commands.iter().fold(0.0, |max_bottom, command| {
        let bottom = command_bottom(command);
        max_bottom.max(bottom)
    })
}

fn command_bottom(command: &render::DisplayCommand) -> f32 {
    match command {
        render::DisplayCommand::SolidRect(_, rect) => rect.y + rect.height,
        render::DisplayCommand::RoundedRect(_, rect, _) => rect.y + rect.height,
        render::DisplayCommand::RoundedBorder(border) => border.rect.y + border.rect.height,
        render::DisplayCommand::Text(text) => text.y + text.font_size,
        render::DisplayCommand::Image(image) => image.y + image.height,
        render::DisplayCommand::Svg(svg) => svg.rect.y + svg.rect.height,
        render::DisplayCommand::Canvas(canvas) => canvas.rect.y + canvas.rect.height,
        render::DisplayCommand::Gradient(gradient) => gradient.rect.y + gradient.rect.height,
        render::DisplayCommand::BoxShadow(shadow) => shadow.rect.y + shadow.rect.height,
        render::DisplayCommand::Frame(slot) => {
            let rect = slot.rect();
            rect.y + rect.height
        }
        render::DisplayCommand::ClipGroup(clip, inner) => inner
            .iter()
            .map(command_bottom)
            .fold(0.0_f32, f32::max)
            .min(clip.y + clip.height),
        // At offset 0 (the layout's own positions) — always inside its
        // port's clip group, which bounds it.
        render::DisplayCommand::ScrollGroup(_, inner)
        | render::DisplayCommand::PinGroup(_, inner) => {
            inner.iter().map(command_bottom).fold(0.0_f32, f32::max)
        }
        render::DisplayCommand::TransformGroup(transform, inner) => {
            // Logical bottom is the max-y of inner commands; map every
            // inner command's logical bbox through the matrix and take the
            // worst y of the four projected corners. Anything bigger is a
            // false positive here, but better that than under-reporting and
            // clipping a rotated element off the bottom of the document.
            inner
                .iter()
                .map(|cmd| projected_command_bottom(cmd, *transform))
                .fold(0.0_f32, f32::max)
        }
    }
}

fn projected_command_bottom(command: &render::DisplayCommand, transform: render::Affine) -> f32 {
    let bounds = match command {
        render::DisplayCommand::SolidRect(_, rect) => *rect,
        render::DisplayCommand::RoundedRect(_, rect, _) => *rect,
        render::DisplayCommand::RoundedBorder(border) => border.rect,
        render::DisplayCommand::Text(text) => layout::Rect {
            x: text.x,
            y: text.y,
            // Bitmap-rasterised text doesn't know its own width here; for
            // overflow purposes the font_size box is a safe upper bound.
            width: text.font_size,
            height: text.font_size,
        },
        render::DisplayCommand::Image(image) => layout::Rect {
            x: image.x,
            y: image.y,
            width: image.width,
            height: image.height,
        },
        render::DisplayCommand::Gradient(gradient) => gradient.rect,
        render::DisplayCommand::Svg(svg) => svg.rect,
        render::DisplayCommand::Canvas(canvas) => canvas.rect,
        render::DisplayCommand::BoxShadow(shadow) => shadow.rect,
        render::DisplayCommand::Frame(slot) => slot.rect(),
        // Inner groups should never appear in practice; treat as 0.
        render::DisplayCommand::TransformGroup(_, _)
        | render::DisplayCommand::ClipGroup(_, _)
        | render::DisplayCommand::ScrollGroup(_, _)
        | render::DisplayCommand::PinGroup(_, _) => {
            return 0.0;
        }
    };
    let corners = [
        transform.apply_point(bounds.x, bounds.y),
        transform.apply_point(bounds.x + bounds.width, bounds.y),
        transform.apply_point(bounds.x + bounds.width, bounds.y + bounds.height),
        transform.apply_point(bounds.x, bounds.y + bounds.height),
    ];
    corners
        .iter()
        .map(|(_, y)| *y)
        .fold(f32::NEG_INFINITY, f32::max)
}

#[cfg(test)]
mod tests;
