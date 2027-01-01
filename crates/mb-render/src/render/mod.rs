// Two-stage rendering pipeline:
//   1. `display_list` walks the LayoutBox tree and emits `DisplayCommand`s
//      (positioning, opacity composition, transform baking).
//   2. `raster` consumes the command list and paints pixels into a `Vec<u32>`.
//
// mod.rs holds the shared data types and the public re-exports; the algorithm
// halves live in sibling submodules so each stage can grow without crowding
// the other.

use crate::{
    css::{Color, GradientDirection, GradientKind},
    layout::Rect,
};
use std::collections::HashSet;

mod damage;
mod display_list;
mod mask;
pub(crate) mod raster;
mod scene;

pub use damage::{
    Damage, PixelRegion, cull_to, damage_between, painted_bounds, rasterize_region_into,
};
pub(crate) use display_list::font_weight_value;
pub use display_list::{
    PaintContext, build_display_list, build_display_list_with_clips,
    build_display_list_with_hidden, button_input_label, expand_frames, field_display_value,
    field_text_origin, is_visibility_hidden, paint_order, transform_for, translate,
};
pub use raster::{
    clear_measure_cache, measure_text_width, measure_text_wrap, measure_text_wrap_with_family,
    painted_font_size, rasterize, rasterize_into, wrap_line_starts,
};
pub use scene::FrameScene;

/// 2-D affine transform stored as the six matrix entries of
/// ```text
/// | a c e |
/// | b d f |
/// | 0 0 1 |
/// ```
/// `apply_point` premultiplies a column vector `(x, y, 1)`. `compose` matches
/// CSS semantics: `parent.compose(child).apply_point(p)` is the same as
/// `parent.apply_point(child.apply_point(p))`, so transforms inherit naturally
/// down the tree just like `inherited_alpha`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn translate(tx: f32, ty: f32) -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: tx,
            f: ty,
        }
    }

    pub fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `theta` is in radians (CSS deg/rad/turn/grad are normalised at parse time).
    pub fn rotate(theta: f32) -> Self {
        let (s, c) = theta.sin_cos();
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// True iff the matrix is a pure translate+scale (no rotation/shear).
    /// The fast paint+raster path relies on this — when it's false, the
    /// box's primitives have to flow through the slow inverse-pixel-sample
    /// path inside `TransformGroup`.
    pub fn is_axis_aligned(&self) -> bool {
        self.b == 0.0 && self.c == 0.0
    }

    /// Standard 3x3 matrix multiply, restricted to the affine submatrix.
    pub fn compose(&self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    pub fn apply_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// Strict equality is fine because every non-identity matrix in the system
    /// is built from explicit constructors — no floating-point drift sneaks in
    /// when the page declares no transform at all.
    pub fn is_identity(&self) -> bool {
        self.a == 1.0
            && self.b == 0.0
            && self.c == 0.0
            && self.d == 1.0
            && self.e == 0.0
            && self.f == 0.0
    }

    /// Returns the matrix that undoes this one, or `None` for one that leaves
    /// nothing to see (`scale(0)`: nothing is at any point). The hit-test path uses this to map a
    /// screen-space cursor back into the layout-tree's logical coordinates so
    /// it can compare against the un-transformed `padding_box` rectangles.
    pub fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det == 0.0 {
            return None;
        }
        let inv_det = 1.0 / det;
        let a = self.d * inv_det;
        let b = -self.b * inv_det;
        let c = -self.c * inv_det;
        let d = self.a * inv_det;
        let e = -(a * self.e + c * self.f);
        let f = -(b * self.e + d * self.f);
        Some(Self { a, b, c, d, e, f })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DisplayCommand {
    SolidRect(Color, Rect),
    RoundedRect(Color, Rect, CornerRadii),
    /// A border on a box with `border-radius` (follow-up F3): the ring
    /// between the rounded border box and the rounded padding box.
    RoundedBorder(RoundedBorderCommand),
    Text(TextCommand),
    Image(ImageCommand),
    /// An inline `<svg>` (compat round 7 3e), rasterized at draw time at
    /// the device size of its rect (cached — `raster::svg`).
    Svg(SvgCommand),
    /// A `<canvas>`'s bitmap, stretched to its content box.
    Canvas(CanvasCommand),
    /// Linear or radial gradient fill. Stops are pre-resolved to absolute
    /// positions in 0..1 along the gradient axis so the rasterizer doesn't
    /// have to redo the auto-position math.
    Gradient(GradientCommand),
    /// Outset box-shadow: a colored rectangle (already shifted by offset and
    /// inflated by spread) with a linear-ramp blur band around the edges.
    BoxShadow(ShadowCommand),
    /// A flat list of primitive commands rendered through the given affine
    /// matrix. The paint pass wraps a box's emitted primitives in this when
    /// the inherited+own matrix has rotation (b != 0 || c != 0), so that
    /// the rasterizer can scan-convert through the matrix instead of trying
    /// to bake rotation into axis-aligned rect coordinates. Translate+scale
    /// matrices skip the wrapper and bake into the rect directly to keep
    /// the fast rasterizer path on the common case.
    TransformGroup(Affine, Vec<DisplayCommand>),
    /// Paint the inner commands only inside `Rect` (page coordinates — the
    /// same space as the other commands' rects; a `TransformGroup` inside
    /// keeps its matrix, the clip is not transformed by it). Emitted by the
    /// paint walk for runs of consecutive commands whose boxes share an
    /// effective overflow clip (`layout::ClipTable`, compat round 3 step 3).
    /// Never empty and never zero-area: a box whose clip is empty emits
    /// nothing. Consumers that look for a command kind must descend into it
    /// — use [`walk_commands`], not a flat `iter()`.
    ClipGroup(Rect, Vec<DisplayCommand>),
    /// What scrolls inside scroll container `NodeId` (compat round 5 1c):
    /// the inner commands are in unscrolled page coordinates and move by
    /// that container's offset at frame time (`view::apply_scroll` — the
    /// offsets are frame input, outside the view cache). Always inside the
    /// `ClipGroup` of the container's port. A consumer that ignores scroll
    /// state (a test raster, a bottom measure) reads it as offset 0.
    ScrollGroup(crate::dom::NodeId, Vec<DisplayCommand>),
    /// A pinned box and what moves with it (compat round 5 4b, D6 —
    /// `position: fixed` / `sticky`): in place in paint order (no separate
    /// top layer — z-order stays the painter's), at the layout's own
    /// positions; `view::apply_scroll` moves it by the pin's move at frame
    /// time (`ScrollState::pin_shift`). Always inside the `ClipGroup` of
    /// the clip around the pin (if any). A consumer that ignores scroll
    /// state reads it as unmoved — like a `ScrollGroup` at offset 0.
    PinGroup(crate::dom::NodeId, Vec<DisplayCommand>),
    /// Where an `<iframe>`'s document goes (docs/iframe.md). The box only
    /// says where: the frame's own commands are laid in at frame time
    /// ([`expand_frames`]), outside the view cache — so a frame that loads
    /// or scrolls never restyles, relays out or repaints the page around it.
    /// A consumer that never expands it paints nothing there.
    Frame(FrameSlot),
}

/// An `<iframe>` box's content area, to be filled with its document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSlot {
    /// The `<iframe>` element.
    pub node: crate::dom::NodeId,
    /// The frame's viewport, CSS px (the content box — before `matrix`).
    pub width: f32,
    pub height: f32,
    /// The frame viewport's coordinates → the ones this command is in.
    pub matrix: Affine,
}

impl FrameSlot {
    /// The content area in the command's own coordinates (a rotated one's
    /// bounding box).
    pub fn rect(&self) -> Rect {
        crate::view::transformed_bounds(
            Rect {
                x: 0.0,
                y: 0.0,
                width: self.width,
                height: self.height,
            },
            self.matrix,
        )
    }
}

/// Visit every command of `commands` in paint order, descending into
/// `TransformGroup` and `ClipGroup` (the group itself is visited first).
/// The one way to look for a command kind in a display list — a flat
/// `iter()` with a `_ => None` arm silently misses grouped commands.
pub fn walk_commands<'a>(commands: &'a [DisplayCommand], f: &mut impl FnMut(&'a DisplayCommand)) {
    for command in commands {
        f(command);
        if let DisplayCommand::TransformGroup(_, inner)
        | DisplayCommand::ClipGroup(_, inner)
        | DisplayCommand::ScrollGroup(_, inner)
        | DisplayCommand::PinGroup(_, inner) = command
        {
            walk_commands(inner, f);
        }
    }
}

/// Paint every text that is one of `secrets` as bullets, as a password field
/// paints its value.
pub fn mask_text(commands: &mut [DisplayCommand], secrets: &HashSet<String>) {
    for command in commands {
        match command {
            DisplayCommand::Text(text) if secrets.contains(&text.text) => {
                text.text = "•".repeat(text.text.chars().count());
            }
            DisplayCommand::TransformGroup(_, inner)
            | DisplayCommand::ClipGroup(_, inner)
            | DisplayCommand::ScrollGroup(_, inner)
            | DisplayCommand::PinGroup(_, inner) => mask_text(inner, secrets),
            _ => {}
        }
    }
}

/// Every [`DisplayCommand::Frame`] of a page's (unscrolled) `commands` in
/// paint order — its matrix with the groups' around it, so to the page's
/// coordinates — and how much of it (width, height) can show on the page:
/// after its transforms and the clips around it. What a scroll container or
/// a pin holds moves at frame time, so of the clips outside one only their
/// size counts. Zero for what lies wholly above or left of the page, where
/// nothing scrolls to.
pub fn frame_slots(commands: &[DisplayCommand]) -> Vec<(FrameSlot, (f32, f32))> {
    let mut out = Vec::new();
    collect_frame_slots(commands, Reach::default(), &mut out);
    out
}

/// What the groups around a command leave of it.
#[derive(Clone, Copy)]
struct Reach {
    /// The clip in the page's coordinates, while it doesn't move.
    clip: Option<Rect>,
    /// The smallest port around it.
    most: (f32, f32),
    /// Inside a `TransformGroup`: its matrix.
    matrix: Affine,
    /// Inside a scroll container or a pin.
    moves: bool,
}

impl Default for Reach {
    fn default() -> Self {
        Self {
            clip: None,
            most: (f32::INFINITY, f32::INFINITY),
            matrix: Affine::IDENTITY,
            moves: false,
        }
    }
}

fn collect_frame_slots(
    commands: &[DisplayCommand],
    reach: Reach,
    out: &mut Vec<(FrameSlot, (f32, f32))>,
) {
    let overlap = |a: Rect, b: Rect| {
        let (x, y) = (a.x.max(b.x), a.y.max(b.y));
        Rect {
            x,
            y,
            width: ((a.x + a.width).min(b.x + b.width) - x).max(0.0),
            height: ((a.y + a.height).min(b.y + b.height) - y).max(0.0),
        }
    };
    for command in commands {
        match command {
            DisplayCommand::Frame(slot) => {
                let slot = FrameSlot {
                    matrix: reach.matrix.compose(slot.matrix),
                    ..*slot
                };
                let mut rect = slot.rect();
                if !reach.moves && (rect.x + rect.width <= 0.0 || rect.y + rect.height <= 0.0) {
                    rect.width = 0.0;
                }
                if let Some(clip) = reach.clip {
                    rect = overlap(rect, clip);
                }
                out.push((
                    slot,
                    (rect.width.min(reach.most.0), rect.height.min(reach.most.1)),
                ));
            }
            DisplayCommand::ClipGroup(clip, inner) => {
                let clip = reach.clip.map_or(*clip, |outer| overlap(outer, *clip));
                let clip = Some(clip);
                collect_frame_slots(inner, Reach { clip, ..reach }, out);
            }
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                let most = reach.clip.map_or(reach.most, |clip| {
                    (reach.most.0.min(clip.width), reach.most.1.min(clip.height))
                });
                let reach = Reach {
                    clip: None,
                    most,
                    moves: true,
                    ..reach
                };
                collect_frame_slots(inner, reach, out);
            }
            DisplayCommand::TransformGroup(matrix, inner) => {
                let matrix = reach.matrix.compose(*matrix);
                collect_frame_slots(inner, Reach { matrix, ..reach }, out);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowCommand {
    pub rect: Rect,
    pub blur_radius: f32,
    pub color: Color,
    /// The box's border box (with its corner radii): an outer shadow is
    /// clipped to outside it (CSS Backgrounds §7.1). None paints the whole
    /// shadow (test and synthetic commands).
    pub hole: Option<(Rect, CornerRadii)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradientCommand {
    pub rect: Rect,
    pub kind: GradientKind,
    pub stops: Vec<ResolvedStop>,
}

/// Where a gradient sits in its box (compat round 4 5c-3): for a linear
/// one the gradient line's start and end (CSS Images 3 §3.1.1 — the line
/// through the centre whose length makes the corners hit 0% and 100%), for
/// a radial one the centre and the ellipse's radii. Shared by the stop
/// resolver (a px stop is a fraction of the line) and the rasteriser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum GradientGeometry {
    Linear {
        start: (f32, f32),
        end: (f32, f32),
    },
    Radial {
        center: (f32, f32),
        radii: (f32, f32),
    },
}

impl GradientGeometry {
    pub(crate) fn of(kind: &GradientKind, rect: Rect) -> Self {
        let (w, h) = (rect.width, rect.height);
        let (cx, cy) = (rect.x + w * 0.5, rect.y + h * 0.5);
        match kind {
            GradientKind::Linear(direction) => {
                let (dx, dy) = match *direction {
                    GradientDirection::ToBottom => (0.0, 1.0),
                    GradientDirection::ToTop => (0.0, -1.0),
                    GradientDirection::ToRight => (1.0, 0.0),
                    GradientDirection::ToLeft => (-1.0, 0.0),
                    GradientDirection::Angle(degrees) => {
                        let radians = degrees.to_radians();
                        (radians.sin(), -radians.cos())
                    }
                    // Perpendicular to the diagonal between the other two
                    // corners, pointing into the named one.
                    GradientDirection::Corner { right, bottom } => {
                        let (sx, sy) = (
                            if right { 1.0 } else { -1.0 },
                            if bottom { 1.0 } else { -1.0 },
                        );
                        let (x, y) = (sx * h, sy * w);
                        let norm = (x * x + y * y).sqrt();
                        if norm > 0.0 {
                            (x / norm, y / norm)
                        } else {
                            (0.0, 1.0)
                        }
                    }
                };
                let half = ((w * dx).abs() + (h * dy).abs()) * 0.5;
                GradientGeometry::Linear {
                    start: (cx - dx * half, cy - dy * half),
                    end: (cx + dx * half, cy + dy * half),
                }
            }
            GradientKind::Radial { at } => {
                let center = (rect.x + at.x.0 * w + at.x.1, rect.y + at.y.0 * h + at.y.1);
                // To the farther side on each axis (a centred one: half the box).
                let rx = (center.0 - rect.x).abs().max((rect.x + w - center.0).abs());
                let ry = (center.1 - rect.y).abs().max((rect.y + h - center.1).abs());
                GradientGeometry::Radial {
                    center,
                    radii: (rx, ry),
                }
            }
        }
    }

    /// The length a px stop position is measured against.
    pub(crate) fn line_length(&self) -> f32 {
        match *self {
            GradientGeometry::Linear { start, end } => {
                ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt()
            }
            GradientGeometry::Radial { radii, .. } => radii.0.max(radii.1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedStop {
    pub position: f32,
    pub color: Color,
}

/// A rounded border ring (follow-up F3). The rasterizer fills the area
/// between the border box (`rect`, corners `radii`) and the padding box
/// inset by `widths`, each side in its colour (sides meet on the corner
/// diagonals, as in browsers). Every style paints as solid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundedBorderCommand {
    pub rect: Rect,
    pub radii: CornerRadii,
    /// top, right, bottom, left.
    pub widths: [f32; 4],
    /// top, right, bottom, left.
    pub colors: [Color; 4],
}

// Per-corner radii so tabs (top corners only) and pills (uniform) share one primitive.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CornerRadii {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl CornerRadii {
    pub fn uniform(radius: f32) -> Self {
        Self {
            tl: radius,
            tr: radius,
            br: radius,
            bl: radius,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextCommand {
    pub text: String,
    pub x: f32,
    // Top of the first glyph row, which is 1.2 font sizes tall whatever the
    // CSS line height; the glyphs are centred in it (`raster::half_leading`).
    pub y: f32,
    pub color: Color,
    pub font_size: f32,
    // Mid-line wrap budget. `Some(w)` asks the rasteriser to break the
    // shaped run at `w` pixels (so a long paragraph paints as multiple
    // lines stacked below `y`); `None` shapes the whole string as a single
    // unwrapped line — the right shape for chrome chrome / single-line
    // input values where the caller has already handled line splitting.
    pub wrap_width: Option<f32>,
    // The cascaded `font-family` list: names in lower case, one a line
    // (`font_names::family_list`), the first that is there counts. `None`:
    // the default sans-serif.
    pub font_family: Option<String>,
    // Cascaded `font-weight` resolved to the CSS numeric scale (1-1000).
    // 400 is the default (`normal`), 700 maps to `bold`. Values ≥ 600 ask
    // the rasteriser to pick a bold face from cosmic-text's matched
    // family. Only the keywords `normal`/`bold` and explicit numeric
    // values land here; relative `bolder`/`lighter` resolve to the parent
    // weight at cascade time.
    pub font_weight: u16,
    // CSS line height (px) between the lines of a wrapped run — the line
    // boxes layout reserved (compat round 7 3a, N1). `None` = 1.2 × the
    // font size (chrome, overlay and single-line UI text).
    pub line_height: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageCommand {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub source_width: usize,
    pub source_height: usize,
    // `Rc` so cache-hit clones of the surrounding `Vec<DisplayCommand>` only
    // bump a refcount rather than copying every decoded pixel. The source
    // `LoadedImage` still owns its own `Vec<u32>` — the wrap happens once
    // at display-list construction.
    pub pixels: std::sync::Arc<Vec<u32>>,
    // Source-pixel offset that lands at the box's top-left, used by
    // `background-position` to slice a sprite strip without scaling. When
    // both are zero the existing scale-to-fit path runs (current
    // behaviour for `<img>` / un-positioned backgrounds); when either is
    // non-zero the rasteriser switches to native-pixel rendering with
    // the source clipped to the box rect.
    pub source_x: f32,
    pub source_y: f32,
    /// Where the whole (scaled) image sits, in the same coordinates as
    /// `x`/`y` — `background-size` (step 1b). The box rect clips it. When
    /// set it replaces both legacy shapes above (stretch / sprite offset).
    pub tile: Option<crate::layout::Rect>,
    /// A `mask-image` (compat round 7 3f): paint this colour through the
    /// image's alpha instead of the image itself.
    pub tint: Option<Color>,
    /// Tile the image across the box (`mask-repeat: repeat`) instead of
    /// padding its edges — only with a `tile`.
    pub repeat: bool,
    /// The box's effective `opacity` (its own times its ancestors' — the
    /// paint walk's alpha), 0..=1. A mask carries it in its `tint` instead
    /// and keeps 1.
    pub opacity: f32,
}

/// An inline `<svg>`'s document drawn into `rect` (its content box).
#[derive(Debug, Clone, PartialEq)]
pub struct SvgCommand {
    pub rect: Rect,
    /// The CSS px size the document is laid out at — the box's, before any
    /// device scale (`scale_display_list` scales `rect` only).
    pub css_width: f32,
    pub css_height: f32,
    pub source: std::sync::Arc<crate::style::InlineSvg>,
    /// The box's opacity (ancestors' included).
    pub opacity: f32,
    /// Mirrored by a negative-scale transform baked into `rect`
    /// (`transform: scaleX(-1)` chevrons).
    pub flip_x: bool,
    pub flip_y: bool,
}

/// A `<canvas>` drawn into `rect` (its content box).
#[derive(Debug, Clone)]
pub struct CanvasCommand {
    pub node: crate::dom::NodeId,
    pub rect: Rect,
    /// The box's opacity (ancestors' included).
    pub opacity: f32,
    /// What it shows — put in when a frame is assembled
    /// (`canvas2d::fill_bitmaps`); `None` in the cached list, and for a
    /// canvas nothing was drawn on (transparent).
    pub bitmap: Option<std::sync::Arc<crate::canvas2d::CanvasBitmap>>,
}

/// Equal when they show the same bitmap: one is never written while a frame
/// holds it (`canvas` module comment), so the pixels needn't be compared.
impl PartialEq for CanvasCommand {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node
            && self.rect == other.rect
            && self.opacity == other.opacity
            && match (&self.bitmap, &other.bitmap) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Multiply every coordinate, size and font size in a display list by
/// `factor`. Used to paint a list laid out in CSS px onto a HiDPI surface
/// (device pixel ratio > 1): text is re-shaped at the larger size instead of
/// being stretched, so it stays crisp. Images positioned by a source offset
/// (sprite slices) still draw source pixels 1:1 — a known gap.
pub fn scale_display_list(commands: &[DisplayCommand], factor: f32) -> Vec<DisplayCommand> {
    if (factor - 1.0).abs() < f32::EPSILON {
        return commands.to_vec();
    }
    let rect = |r: &crate::layout::Rect| crate::layout::Rect {
        x: r.x * factor,
        y: r.y * factor,
        width: r.width * factor,
        height: r.height * factor,
    };
    commands
        .iter()
        .map(|command| match command {
            DisplayCommand::SolidRect(color, r) => DisplayCommand::SolidRect(*color, rect(r)),
            DisplayCommand::RoundedRect(color, r, radii) => DisplayCommand::RoundedRect(
                *color,
                rect(r),
                CornerRadii {
                    tl: radii.tl * factor,
                    tr: radii.tr * factor,
                    br: radii.br * factor,
                    bl: radii.bl * factor,
                },
            ),
            DisplayCommand::RoundedBorder(border) => {
                DisplayCommand::RoundedBorder(RoundedBorderCommand {
                    rect: rect(&border.rect),
                    radii: CornerRadii {
                        tl: border.radii.tl * factor,
                        tr: border.radii.tr * factor,
                        br: border.radii.br * factor,
                        bl: border.radii.bl * factor,
                    },
                    widths: border.widths.map(|w| w * factor),
                    colors: border.colors,
                })
            }
            DisplayCommand::Text(text) => DisplayCommand::Text(TextCommand {
                x: text.x * factor,
                y: text.y * factor,
                font_size: text.font_size * factor,
                wrap_width: text.wrap_width.map(|w| w * factor),
                line_height: text.line_height.map(|h| h * factor),
                ..text.clone()
            }),
            DisplayCommand::Image(image) => DisplayCommand::Image(ImageCommand {
                x: image.x * factor,
                y: image.y * factor,
                width: image.width * factor,
                height: image.height * factor,
                tile: image.tile.as_ref().map(rect),
                ..image.clone()
            }),
            DisplayCommand::Svg(svg) => DisplayCommand::Svg(SvgCommand {
                rect: rect(&svg.rect),
                ..svg.clone()
            }),
            DisplayCommand::Canvas(canvas) => DisplayCommand::Canvas(CanvasCommand {
                rect: rect(&canvas.rect),
                ..canvas.clone()
            }),
            DisplayCommand::Gradient(gradient) => DisplayCommand::Gradient(GradientCommand {
                rect: rect(&gradient.rect),
                ..gradient.clone()
            }),
            DisplayCommand::BoxShadow(shadow) => DisplayCommand::BoxShadow(ShadowCommand {
                rect: rect(&shadow.rect),
                blur_radius: shadow.blur_radius * factor,
                color: shadow.color,
                hole: shadow.hole.map(|(hole, radii)| {
                    (
                        rect(&hole),
                        CornerRadii {
                            tl: radii.tl * factor,
                            tr: radii.tr * factor,
                            br: radii.br * factor,
                            bl: radii.bl * factor,
                        },
                    )
                }),
            }),
            // Conjugate by the scale: the linear part is unchanged, the
            // translation is in (now scaled) pixel units.
            DisplayCommand::TransformGroup(affine, inner) => DisplayCommand::TransformGroup(
                Affine {
                    e: affine.e * factor,
                    f: affine.f * factor,
                    ..*affine
                },
                scale_display_list(inner, factor),
            ),
            DisplayCommand::ClipGroup(clip, inner) => {
                DisplayCommand::ClipGroup(rect(clip), scale_display_list(inner, factor))
            }
            DisplayCommand::ScrollGroup(container, inner) => {
                DisplayCommand::ScrollGroup(*container, scale_display_list(inner, factor))
            }
            DisplayCommand::PinGroup(pin, inner) => {
                DisplayCommand::PinGroup(*pin, scale_display_list(inner, factor))
            }
            DisplayCommand::Frame(slot) => DisplayCommand::Frame(FrameSlot {
                matrix: Affine::scale(factor, factor).compose(slot.matrix),
                ..*slot
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests;

/// Overflow clipping in paint and raster (compat round 3 step 3a).
#[cfg(test)]
mod clip_tests;

/// `<iframe>` boxes in paint (docs/iframe.md).
#[cfg(test)]
mod frame_tests;
