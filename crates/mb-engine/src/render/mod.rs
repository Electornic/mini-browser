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

mod damage;
mod display_list;
mod raster;

pub use damage::{Damage, PixelRegion, damage_between, rasterize_region_into};
pub(crate) use display_list::wrap_box_commands;
pub use display_list::{
    PaintContext, build_display_list, build_display_list_with_clips,
    build_display_list_with_hidden, field_display_value, is_visibility_hidden, paint_order,
    transform_for, translate,
};
pub use raster::{
    clear_measure_cache, measure_text_width, measure_text_wrap, measure_text_wrap_with_family,
    rasterize, rasterize_into,
};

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

    /// Returns the matrix that undoes this one, or identity if the linear part
    /// is degenerate (zero determinant). The hit-test path uses this to map a
    /// screen-space cursor back into the layout-tree's logical coordinates so
    /// it can compare against the un-transformed `padding_box` rectangles.
    pub fn inverse(&self) -> Self {
        let det = self.a * self.d - self.b * self.c;
        if det == 0.0 {
            return Self::IDENTITY;
        }
        let inv_det = 1.0 / det;
        let a = self.d * inv_det;
        let b = -self.b * inv_det;
        let c = -self.c * inv_det;
        let d = self.a * inv_det;
        let e = -(a * self.e + c * self.f);
        let f = -(b * self.e + d * self.f);
        Self { a, b, c, d, e, f }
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowCommand {
    pub rect: Rect,
    pub blur_radius: f32,
    pub color: Color,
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
    pub y: f32,
    pub color: Color,
    pub font_size: f32,
    // Mid-line wrap budget. `Some(w)` asks the rasteriser to break the
    // shaped run at `w` pixels (so a long paragraph paints as multiple
    // lines stacked below `y`); `None` shapes the whole string as a single
    // unwrapped line — the right shape for chrome chrome / single-line
    // input values where the caller has already handled line splitting.
    pub wrap_width: Option<f32>,
    // Cascaded `font-family` value, lowercased. Only the generic keyword
    // "monospace" is acted on today (routes shaping through cosmic-text's
    // `Family::Monospace`); every other value is treated as the default
    // sans-serif, matching what the renderer would do without a family at
    // all. `None` means the cascade had no `font-family` for this run.
    pub font_family: Option<String>,
    // Cascaded `font-weight` resolved to the CSS numeric scale (1-1000).
    // 400 is the default (`normal`), 700 maps to `bold`. Values ≥ 600 ask
    // the rasteriser to pick a bold face from cosmic-text's matched
    // family. Only the keywords `normal`/`bold` and explicit numeric
    // values land here; relative `bolder`/`lighter` resolve to the parent
    // weight at cascade time.
    pub font_weight: u16,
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
    pub pixels: std::rc::Rc<Vec<u32>>,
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
            DisplayCommand::Gradient(gradient) => DisplayCommand::Gradient(GradientCommand {
                rect: rect(&gradient.rect),
                ..gradient.clone()
            }),
            DisplayCommand::BoxShadow(shadow) => DisplayCommand::BoxShadow(ShadowCommand {
                rect: rect(&shadow.rect),
                blur_radius: shadow.blur_radius * factor,
                color: shadow.color,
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
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// Every text command, grouped ones included (step 3: page text sits
    /// in `ClipGroup`s — a flat `iter()` misses it).
    fn text_commands(commands: &[DisplayCommand]) -> Vec<&TextCommand> {
        let mut out = Vec::new();
        super::walk_commands(commands, &mut |c| {
            if let DisplayCommand::Text(t) = c {
                out.push(t);
            }
        });
        out
    }

    use crate::{css, html, layout, render, style};

    use super::{
        Color, CornerRadii, DisplayCommand, ImageCommand, TextCommand, rasterize, translate,
    };

    fn display_list(html_source: &str, css_source: &str) -> Vec<DisplayCommand> {
        let document = html::parse(html_source).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(css_source).unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree(&styled, 400.0);
        let images = std::collections::HashMap::new();
        render::build_display_list(&layout, &render::PaintContext::empty(&images))
    }

    #[test]
    fn paints_background_image_from_url() {
        // `background-image: url(...)` resolves the raw CSS string against
        // the document's base URL and looks up an entry in the images map
        // keyed by the resolved URL. The emitted Image command is anchored
        // to the padding box (matching the bg-color path) and stretches the
        // source pixels to fill it. Layout pads aren't required to make the
        // assertion meaningful here — a 50×30 box keeps the math obvious.
        let document = html::parse(r#"<div id="card"></div>"#).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(
            r#"
                #card {
                    width: 50px;
                    height: 30px;
                    background-image: url("/bg.png");
                }
            "#,
        )
        .unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree(&styled, 400.0);

        let base = crate::url::Url::parse("http://example.com/page").unwrap();
        let resolved = base.resolve("/bg.png").unwrap();
        let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
            std::collections::HashMap::new();
        images.insert(
            resolved.to_string(),
            crate::resource::LoadedImage {
                url: resolved,
                width: 2,
                height: 2,
                pixels: vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF],
            },
        );
        let ctx = render::PaintContext {
            base_url: Some(&base),
            images: &images,
        };
        let commands = render::build_display_list(&layout, &ctx);

        let image = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::Image(image) => Some(image),
                _ => None,
            })
            .expect("background-image url(...) must emit an Image command");
        assert_eq!(image.x, 0.0);
        assert_eq!(image.y, 0.0);
        assert_eq!(image.width, 50.0);
        assert_eq!(image.height, 30.0);
        assert_eq!(image.source_width, 2);
        assert_eq!(image.source_height, 2);
    }

    #[test]
    fn paints_background_rect_from_padding_box() {
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 100px;
                    height: 40px;
                    padding-left: 5px;
                    padding-right: 7px;
                    padding-top: 3px;
                    padding-bottom: 9px;
                    background-color: #336699;
                }
            "#,
        );

        assert_eq!(
            commands,
            vec![DisplayCommand::SolidRect(
                Color {
                    r: 51,
                    g: 102,
                    b: 153,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 112.0,
                    height: 52.0,
                }
            )]
        );
    }

    #[test]
    fn paints_text_nodes_with_inherited_style() {
        let commands = display_list(
            r#"<p class="copy">Hello</p>"#,
            r#"
                .copy {
                    color: #0f0;
                    font-size: 18px;
                }
            "#,
        );

        assert_eq!(
            commands,
            vec![DisplayCommand::Text(TextCommand {
                text: "Hello".into(),
                x: 0.0,
                // Paint y = content_y (12, from <p> UA margin-top) + half-leading.
                // With Phase 6.B normal line-height = 1.2× the line box is 21.6
                // for an 18px font; half-leading = (21.6 - 18) / 2 = 1.8 → y = 13.8.
                y: 13.8,
                color: Color {
                    r: 0,
                    g: 255,
                    b: 0,
                    a: 255,
                },
                font_size: 18.0,
                // Paragraph text emits with the layout box's content width as
                // its wrap budget. "Hello" measures 67.5px under the toy
                // estimate (5 chars * 18 * 0.75) and never reaches the 400px
                // viewport cap, so the box settles at the shrink-to-fit
                // measured width and that becomes the wrap budget too.
                wrap_width: Some(67.5),
                font_family: None,
                font_weight: 400,
            })]
        );
    }

    #[test]
    fn code_inline_emits_text_with_monospace_family_keyword() {
        // Phase 5.5: a bare `<code>` arrives at the renderer with the UA
        // default `font-family: monospace`, which inherits down to the
        // text leaf. The text-leaf LayoutBox is what emits the
        // TextCommand, so the `font_family` field is what proves the
        // cascade reached the rasteriser — without it, raster's
        // `attrs_for_run` falls back to sans-serif and the glyph row
        // shapes with the wrong font even when Menlo is loaded.
        let commands = display_list(r#"<code>x</code>"#, "");
        let text = text_commands(&commands)
            .into_iter()
            .find(|text| text.text == "x")
            .expect("code element must paint its text leaf");
        assert_eq!(text.font_family.as_deref(), Some("monospace"));
    }

    #[test]
    fn bold_inline_emits_text_with_700_font_weight() {
        // Phase 6.C mirror of the monospace test: a UA-bold `<b>` run
        // must arrive at the rasteriser with `font_weight = 700` so
        // cosmic-text picks the bold face from the matched family. A
        // sibling plain-text run must stay at the 400 default to prove
        // inheritance only flows through the bolded subtree.
        let commands = display_list(r#"<p>plain<b>bold</b></p>"#, "");
        let mut bold_weight = None;
        let mut plain_weight = None;
        for cmd in &commands {
            if let DisplayCommand::Text(text) = cmd {
                match text.text.as_str() {
                    "bold" => bold_weight = Some(text.font_weight),
                    "plain" => plain_weight = Some(text.font_weight),
                    _ => {}
                }
            }
        }
        assert_eq!(bold_weight, Some(700));
        assert_eq!(plain_weight, Some(400));
    }

    #[test]
    fn inline_code_paints_author_background_and_padding() {
        // Phase 5.5 / 6.H: an author-styled inline `<code>` (background +
        // padding) must paint at its padding-box. The inline whitelist
        // (layout::inline) already gives `<code>` its own LayoutBox with
        // padding folded into the box dims, so this test is what catches
        // any future regression where inline elements stop running through
        // the paint_self/background_command path. Phase 6.H adds a UA
        // 3px border-radius, so the emitted command is a RoundedRect
        // rather than a SolidRect. The padding-box width is measured("x")
        // + 4px*2 ≈ 16.5px under the toy text estimate.
        let commands = display_list(
            r#"<p><code>x</code></p>"#,
            r#"
                code {
                    background-color: #ff0000;
                    padding-left: 4px;
                    padding-right: 4px;
                    padding-top: 2px;
                    padding-bottom: 2px;
                }
            "#,
        );

        let red_rect = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::RoundedRect(color, rect, _)
                    if *color
                        == (Color {
                            r: 255,
                            g: 0,
                            b: 0,
                            a: 255,
                        }) =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .expect(
                "inline <code>'s author background must paint as a RoundedRect (UA border-radius)",
            );
        // Padding-box height = content_height + top + bottom. Default font-size is
        // 16, content_height = 16 × 1.2 = 19.2 (Phase 6.B normal line-height),
        // plus 2+2 padding gives 23.2.
        assert_eq!(red_rect.height, 23.2);
        // Padding-box width = inline content width + 4 + 4 = at least 8px wider than 0.
        assert!(
            red_rect.width >= 8.0,
            "padding-box width must include 4px left+right padding (got {})",
            red_rect.width,
        );
    }

    #[test]
    fn hr_paints_one_pixel_gray_top_border() {
        // Phase 6.I: bare `<hr>` lands a 1px-tall gray rectangle
        // spanning the containing block's width via the UA `border-top`.
        // This catches a regression in either the cascade default or
        // the border paint path the same way the inline-code test
        // catches background-color regressions.
        let commands = display_list(r#"<hr>"#, "");
        let divider = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, rect)
                    if rect.height == 1.0
                        && *color
                            == (Color {
                                r: 204,
                                g: 204,
                                b: 204,
                                a: 255,
                            }) =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .expect("<hr> must paint a 1px gray top border");
        // The divider should span the viewport (400px in display_list's
        // helper). We just check it's wider than zero rather than pin
        // an exact width — a future layout tweak that switches the
        // containing block size shouldn't rip this test.
        assert!(
            divider.width > 0.0,
            "<hr>'s border must span a non-zero width (got {})",
            divider.width
        );
    }

    #[test]
    fn border_top_falls_back_to_currentcolor_when_no_border_color_set() {
        // Phase 6.I: a `<div style="border-top: 1px solid">` with no
        // explicit `border-color` should paint in the element's `color`
        // (the CSS spec's `currentColor` fallback). Before 6.I the paint
        // path bailed early when border-color was absent, leaving the
        // divider invisible.
        let commands = display_list(
            r#"<div></div>"#,
            // `border-top: 2px` alone resets the style to none (no border,
            // as in Chrome — step 1b); the style makes it paint.
            r#"div { color: red; border-top: 2px solid; height: 10px; }"#,
        );
        let red_top = commands.iter().find(|cmd| {
            matches!(
                cmd,
                DisplayCommand::SolidRect(color, rect)
                    if rect.height == 2.0
                        && *color == (Color { r: 255, g: 0, b: 0, a: 255 })
            )
        });
        assert!(
            red_top.is_some(),
            "border-top should paint in the element's `color` when border-color is unset",
        );
    }

    #[test]
    fn border_side_color_paints() {
        // Per-side colours (step 1b): `border-left-color` beats the
        // `border` shorthand's colour on that side only.
        let commands = display_list(
            r#"<div>x</div>"#,
            "div { border: 2px solid #00ff00; border-left-color: #0000ff; height: 10px; }",
        );
        let rect_of = |pred: &dyn Fn(&crate::layout::Rect) -> bool| {
            commands.iter().find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, rect) if pred(rect) => Some(*color),
                _ => None,
            })
        };
        let top = rect_of(&|r| r.height == 2.0 && r.width > 2.0).expect("top border");
        let left = rect_of(&|r| r.width == 2.0 && r.height > 2.0).expect("left border");
        assert_eq!((top.g, top.b), (255, 0));
        assert_eq!((left.g, left.b), (0, 255));
    }

    #[test]
    fn font_family_list_with_monospace_reaches_the_text_command() {
        let commands = display_list(
            r#"<p>x</p>"#,
            "p { font-family: Menlo, Consolas, monospace; }",
        );
        let text = text_commands(&commands)
            .into_iter()
            .find(|text| text.text == "x")
            .expect("text");
        assert_eq!(text.font_family.as_deref(), Some("monospace"));
        let commands = display_list(
            r#"<p>x</p>"#,
            r#"p { font-family: "Helvetica Neue", Arial; }"#,
        );
        assert!(
            text_commands(&commands)
                .iter()
                .any(|t| t.text == "x" && t.font_family.as_deref() != Some("monospace"))
        );
    }

    fn sprite_commands(css: &str) -> Vec<DisplayCommand> {
        let document = html::parse(r##"<a class="s"></a>"##).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(css).unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree(&styled, 400.0);
        let base = crate::url::Url::parse("http://example.com/").unwrap();
        let resolved = base.resolve("/s.png").unwrap();
        let mut images = std::collections::HashMap::new();
        // A 4×4 source.
        images.insert(
            resolved.to_string(),
            crate::resource::LoadedImage {
                url: resolved,
                width: 4,
                height: 4,
                pixels: vec![0; 16],
            },
        );
        render::build_display_list(
            &layout,
            &render::PaintContext {
                base_url: Some(&base),
                images: &images,
            },
        )
    }

    fn image_of(commands: &[DisplayCommand]) -> &ImageCommand {
        commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::Image(img) => Some(img),
                _ => None,
            })
            .expect("an Image command")
    }

    #[test]
    fn background_position_percentages_and_edge_offsets_place_the_tile() {
        // 5c-4: with a tile, `%` and far-edge offsets resolve against box −
        // tile: a 4px tile in a 10px box — `right 2px bottom` puts it at
        // (10 − 4 − 2, 10 − 4); `50% 25%` at (3, 1.5). Without a tile only
        // px count (the legacy sprite / stretch shapes).
        let base = ".s { display: inline-block; width: 10px; height: 10px; \
                    background-image: url(/s.png); background-size: 4px 4px; ";
        let place = |position: &str| {
            let commands = sprite_commands(&format!("{base} background-position: {position}; }}"));
            let img = image_of(&commands);
            let tile = img.tile.unwrap();
            (tile.x - img.x, tile.y - img.y)
        };
        assert_eq!(place("right 2px bottom"), (4.0, 6.0));
        assert_eq!(place("50% 25%"), (3.0, 1.5));
        assert_eq!(place("top left"), (0.0, 0.0));
        assert_eq!(place("center"), (3.0, 3.0));
        let commands = sprite_commands(
            ".s { display: inline-block; width: 10px; height: 10px; \
              background-image: url(/s.png); background-position: right 2px top 50%; }",
        );
        let img = image_of(&commands);
        assert_eq!((img.tile, img.source_x, img.source_y), (None, 0.0, 0.0));
    }

    #[test]
    fn background_size_scales_sprite() {
        // `background-size` places the scaled image (the tile) and the box
        // clips it; `background-position` offsets the tile (step 1b).
        let base =
            ".s { display: inline-block; width: 8px; height: 8px; background-image: url(/s.png); ";
        let commands = sprite_commands(&format!("{base} background-size: 8px 8px; }}"));
        let img = image_of(&commands);
        let tile = img.tile.expect("a sized background places a tile");
        assert_eq!(
            (tile.x - img.x, tile.y - img.y, tile.width, tile.height),
            (0.0, 0.0, 8.0, 8.0)
        );

        let commands = sprite_commands(&format!(
            "{base} background-size: 16px auto; background-position: -8px 0; }}"
        ));
        let tile = image_of(&commands).tile.unwrap();
        assert_eq!(
            (tile.x - image_of(&commands).x, tile.width, tile.height),
            (-8.0, 16.0, 16.0),
            "auto keeps the ratio"
        );

        let commands = sprite_commands(&format!("{base} background-size: contain; }}"));
        assert_eq!(image_of(&commands).tile.unwrap().width, 8.0);
        let commands = sprite_commands(&format!("{base} background-size: auto; }}"));
        assert_eq!(
            image_of(&commands).tile.unwrap().width,
            4.0,
            "auto auto = natural size"
        );

        // No `background-size`: the existing stretch / sprite paths.
        let commands = sprite_commands(&format!("{base} }}"));
        assert!(image_of(&commands).tile.is_none());
    }

    #[test]
    fn background_size_tile_rasterises_at_the_given_scale() {
        // 2×2 source, red top-left pixel, drawn into a 4×4 box at 4×4: the
        // red pixel covers the top-left 2×2 device pixels.
        let mut pixels = vec![0xFF_00_00_FF_u32; 4];
        pixels[0] = 0xFF_FF_00_00;
        let commands = vec![DisplayCommand::Image(ImageCommand {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
            source_width: 2,
            source_height: 2,
            pixels: std::rc::Rc::new(pixels),
            source_x: 0.0,
            source_y: 0.0,
            tile: Some(crate::layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            }),
        })];
        let buffer = render::rasterize(&commands, 4, 4);
        let red = |x: usize, y: usize| {
            (buffer[y * 4 + x] >> 16) & 0xFF == 0xFF && buffer[y * 4 + x] & 0xFF == 0
        };
        assert!(red(0, 0) && red(1, 1), "scaled red pixel");
        assert!(!red(2, 2) && !red(3, 0), "the rest is blue");
    }

    #[test]
    fn background_position_emits_image_with_source_offset() {
        // Phase 6.G: a sprite-style sliced background should arrive at
        // the rasteriser with `source_x`/`source_y` set so it switches
        // to native-pixel rendering with the source clipped to the box.
        // CSS `background-position: -10px -20px` flips sign in the
        // pipeline (positive `source_x`/`y` = clip from the left/top of
        // the source).
        let document = html::parse(r##"<a class="vote"></a>"##).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(
            r#"
                .vote {
                    display: inline-block;
                    width: 10px;
                    height: 10px;
                    background-image: url("/sprite.png");
                    background-position: -10px -20px;
                }
            "#,
        )
        .unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree(&styled, 400.0);

        let base = crate::url::Url::parse("http://example.com/").unwrap();
        let resolved = base.resolve("/sprite.png").unwrap();
        let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
            std::collections::HashMap::new();
        // 30×30 source: the box reveals a 10×10 slice starting at (10, 20).
        images.insert(
            resolved.to_string(),
            crate::resource::LoadedImage {
                url: resolved,
                width: 30,
                height: 30,
                pixels: vec![0; 900],
            },
        );
        let ctx = render::PaintContext {
            base_url: Some(&base),
            images: &images,
        };
        let commands = render::build_display_list(&layout, &ctx);

        let sprite = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::Image(img) => Some(img),
                _ => None,
            })
            .expect("sprite must paint as an Image command");
        assert_eq!(sprite.source_x, 10.0);
        assert_eq!(sprite.source_y, 20.0);
    }

    #[test]
    fn hn_votearrow_inline_block_paints_sprite_via_background_shorthand() {
        // Phase 5.6: end-to-end probe of the HN-style sprite. An
        // inline-block sized purely by author CSS, with the sprite
        // installed via the `background:` shorthand, must paint as an
        // Image command at the box's padding box. This catches future
        // regressions in any of three pieces — shorthand parsing,
        // image lookup, or padding-box geometry — under a single
        // assertion. Inline-block already takes width/height correctly
        // and the renderer already resolves `background-image`; the
        // pre-5.6 gap was that the shorthand silently dropped on the
        // trailing `no-repeat` token, so neither side ever saw the URL.
        let document = html::parse(r##"<a class="vote"></a>"##).unwrap();
        let root = document.roots()[0];
        let stylesheet = css::parse(
            r#"
                .vote {
                    display: inline-block;
                    width: 10px;
                    height: 10px;
                    background: url("/grayarrow.gif") no-repeat;
                }
            "#,
        )
        .unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree(&styled, 400.0);

        let base = crate::url::Url::parse("http://example.com/").unwrap();
        let resolved = base.resolve("/grayarrow.gif").unwrap();
        let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
            std::collections::HashMap::new();
        images.insert(
            resolved.to_string(),
            crate::resource::LoadedImage {
                url: resolved,
                width: 1,
                height: 1,
                pixels: vec![0x808080],
            },
        );
        let ctx = render::PaintContext {
            base_url: Some(&base),
            images: &images,
        };
        let commands = render::build_display_list(&layout, &ctx);

        let sprite = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::Image(img) => Some(img),
                _ => None,
            })
            .expect("sprite must paint as an Image command");
        assert_eq!(sprite.width, 10.0);
        assert_eq!(sprite.height, 10.0);
    }

    #[test]
    fn pre_paints_ua_default_background_panel() {
        // Phase 5.5: even with no author CSS, a `<pre>` should arrive at
        // the painter as a panel — the faint #f6f8fa background is what
        // separates a code block from surrounding prose. This test pins
        // the UA color so a future cascade tweak that drops the bg shows
        // up here instead of silently regressing the page's look.
        let commands = display_list(r#"<pre>x</pre>"#, "");
        let bg = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, rect)
                    if *color
                        == (Color {
                            r: 246,
                            g: 248,
                            b: 250,
                            a: 255,
                        }) =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .expect("<pre> UA-default background must paint as a SolidRect");
        // 8px top + 8px bottom padding wraps a one-line glyph row, so the
        // padding-box is taller than the glyph itself (>= 16 + 16).
        assert!(
            bg.height >= 32.0,
            "padding-box height must include 8px top+bottom padding (got {})",
            bg.height,
        );
    }

    #[test]
    fn input_emits_background_border_and_value_text() {
        // Step 6.1: an unstyled <input value="hi"> renders as background +
        // four border edges + a Text command for the value attribute. UA
        // defaults give it 200×16 content, 1px borders, 4×2 padding, so
        // the value text sits at the content origin (5, 3).
        let commands = display_list(r#"<input type="text" value="hi"/>"#, "");

        let solid_rects: Vec<_> = commands
            .iter()
            .filter(|cmd| matches!(cmd, DisplayCommand::SolidRect(_, _)))
            .collect();
        // Expect: 1 white background + 4 border edges (top/bottom/left/right).
        assert_eq!(solid_rects.len(), 5);

        // The value attribute drives a Text command. We don't pin the exact
        // coordinates because the underlying intrinsic-height math may
        // legitimately drift; what matters is that the *value string* is
        // what gets painted (not, e.g., the placeholder, not nothing).
        let value_text = text_commands(&commands)
            .into_iter()
            .find(|text| text.text == "hi")
            .expect("input must paint its value attribute as a Text command");
        assert_eq!(value_text.font_size, 16.0);
    }

    #[test]
    fn input_with_empty_value_skips_text_command() {
        // No value attribute → no Text command emitted (no placeholder
        // rendering yet). The bg + border still paint so the field is
        // visible as a clickable target.
        let commands = display_list(r#"<input type="text"/>"#, "");

        assert!(
            commands
                .iter()
                .all(|cmd| !matches!(cmd, DisplayCommand::Text(_))),
            "empty <input> should not emit any Text commands"
        );
        let solid_count = commands
            .iter()
            .filter(|cmd| matches!(cmd, DisplayCommand::SolidRect(_, _)))
            .count();
        assert_eq!(solid_count, 5, "bg + 4 borders still paint");
    }

    #[test]
    fn textarea_emits_one_text_command_per_newline_delimited_line() {
        // <textarea value="a\nb\nc"> should emit three Text commands —
        // one per line — stacked top-to-bottom from the content origin.
        // The y deltas equal the cascaded font-size (16px UA default),
        // and each command's text is the line in source order.
        let commands = display_list("<textarea value=\"a\nb\nc\"></textarea>", "");

        let texts: Vec<_> = text_commands(&commands).into_iter().collect();
        assert_eq!(
            texts.len(),
            3,
            "three lines should produce three Text commands"
        );
        assert_eq!(texts[0].text, "a");
        assert_eq!(texts[1].text, "b");
        assert_eq!(texts[2].text, "c");
        // Lines stack vertically by font-size; x stays pinned to the
        // content origin since soft wrapping is not implemented.
        assert_eq!(texts[1].y - texts[0].y, 16.0);
        assert_eq!(texts[2].y - texts[1].y, 16.0);
        assert_eq!(texts[0].x, texts[1].x);
        assert_eq!(texts[0].x, texts[2].x);
    }

    #[test]
    fn textarea_skips_empty_lines_in_paint_but_keeps_following_lines_offset() {
        // A blank middle line (`a\n\nb`) emits no Text command for the
        // empty entry — there's nothing to paint — but the following
        // line still sits two rows below the first because the caret
        // path counts blank rows separately.
        let commands = display_list("<textarea value=\"a\n\nb\"></textarea>", "");

        let texts: Vec<_> = text_commands(&commands).into_iter().collect();
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].text, "a");
        assert_eq!(texts[1].text, "b");
        // Two-row gap between the two visible lines (the empty middle
        // line still consumes a row even though it didn't paint).
        assert_eq!(texts[1].y - texts[0].y, 32.0);
    }

    fn texts(commands: &[DisplayCommand]) -> Vec<String> {
        text_commands(commands)
            .into_iter()
            .map(|t| t.text.clone())
            .collect()
    }

    #[test]
    fn scaling_a_display_list_scales_geometry_and_font_size() {
        let commands = vec![
            DisplayCommand::SolidRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 1.0,
                    y: 2.0,
                    width: 3.0,
                    height: 4.0,
                },
            ),
            DisplayCommand::Text(TextCommand {
                text: "hi".into(),
                x: 5.0,
                y: 6.0,
                color: Color::BLACK,
                font_size: 10.0,
                wrap_width: Some(100.0),
                font_family: None,
                font_weight: 400,
            }),
        ];
        let scaled = super::scale_display_list(&commands, 2.0);
        assert_eq!(
            scaled[0],
            DisplayCommand::SolidRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 2.0,
                    y: 4.0,
                    width: 6.0,
                    height: 8.0
                },
            )
        );
        let DisplayCommand::Text(t) = &scaled[1] else {
            panic!()
        };
        assert_eq!(
            (t.x, t.y, t.font_size, t.wrap_width),
            (10.0, 12.0, 20.0, Some(200.0))
        );
        assert_eq!(super::scale_display_list(&commands, 1.0), commands);
    }

    #[test]
    fn password_field_paints_bullets_not_the_value() {
        let commands = display_list(r#"<input type="password" value="hunter22">"#, "");
        assert_eq!(texts(&commands), vec!["••••••••".to_string()]);
    }

    #[test]
    fn checkbox_value_is_not_painted_as_text_and_check_mark_follows_checked() {
        let unchecked = display_list(r#"<input type="checkbox" value="on">"#, "");
        let checked = display_list(r#"<input type="checkbox" value="on" checked>"#, "");
        assert!(texts(&unchecked).is_empty());
        assert!(texts(&checked).is_empty());
        let rects = |cmds: &[DisplayCommand]| {
            cmds.iter()
                .filter(|c| matches!(c, DisplayCommand::SolidRect(_, _)))
                .count()
        };
        // Checked adds exactly one filled square on top of the box.
        assert_eq!(rects(&checked), rects(&unchecked) + 1);
    }

    #[test]
    fn paints_rect_before_descendant_text() {
        let commands = display_list(
            r#"<div id="card"><p>Hello</p></div>"#,
            r#"
                #card {
                    background-color: #111111;
                }

                p {
                    font-size: 20px;
                }
            "#,
        );

        assert!(matches!(commands[0], DisplayCommand::SolidRect(_, _)));
        assert!(matches!(commands[1], DisplayCommand::Text(_)));
    }

    #[test]
    fn absurd_font_size_text_is_skipped_by_the_rasterizer() {
        // `font-size` saturates at 3.3e7 px in the cascade, and a scale-only
        // transform is baked into the font size. With fonts installed swash
        // then rendered a 3e7 px glyph bitmap (minutes, gigabytes); the
        // no-font bitmap fallback overflowed `column * scale` (debug panic).
        // A glyph that size can't be seen on any surface we draw.
        let text_at = |x: f32, y: f32, font_size: f32| {
            DisplayCommand::Text(TextCommand {
                text: "Hi 안녕".into(),
                x,
                y,
                color: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                font_size,
                wrap_width: None,
                font_family: None,
                font_weight: 400,
            })
        };
        let text = |font_size: f32| text_at(0.0, 0.0, font_size);
        for font_size in [3.3e7, 2e31, f32::INFINITY, f32::NAN] {
            let pixels = rasterize(&[text(font_size)], 8, 8);
            assert!(
                pixels.iter().all(|p| *p == 0xFFFFFF),
                "font-size {font_size} painted"
            );
        }
        let normal = rasterize(&[text(16.0)], 32, 32);
        assert!(
            normal.iter().any(|p| *p != 0xFFFFFF),
            "ordinary text still paints"
        );
        // A far-away position (a `text-shadow: 1e30px …` offset) is just
        // off-canvas: the bitmap fallback used to overflow `i32` adding to it.
        for (x, y) in [(1e30, 0.0), (0.0, -1e30), (3.3e7, 3.3e7)] {
            let pixels = rasterize(&[text_at(x, y, 64.0)], 8, 8);
            assert!(
                pixels.iter().all(|p| *p == 0xFFFFFF),
                "text at ({x}, {y}) painted"
            );
        }
    }

    #[test]
    fn rasterizes_background_pixels() {
        let pixels = rasterize(
            &[DisplayCommand::SolidRect(
                Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 1.0,
                    y: 1.0,
                    width: 2.0,
                    height: 2.0,
                },
            )],
            4,
            4,
        );

        assert_eq!(pixels[5], 0xFF0000);
        assert_eq!(pixels[10], 0xFF0000);
        assert_eq!(pixels[0], 0xFFFFFF);
    }

    #[test]
    fn translates_display_commands() {
        let commands = translate(
            vec![
                DisplayCommand::SolidRect(
                    Color::BLACK,
                    crate::layout::Rect {
                        x: 1.0,
                        y: 2.0,
                        width: 3.0,
                        height: 4.0,
                    },
                ),
                DisplayCommand::Text(TextCommand {
                    text: "hello".into(),
                    x: 5.0,
                    y: 6.0,
                    color: Color::BLACK,
                    font_size: 8.0,
                    wrap_width: None,
                    font_family: None,
                    font_weight: 400,
                }),
                DisplayCommand::Image(ImageCommand {
                    x: 7.0,
                    y: 8.0,
                    width: 9.0,
                    height: 10.0,
                    source_width: 1,
                    source_height: 1,
                    pixels: std::rc::Rc::new(vec![0x112233]),
                    source_x: 0.0,
                    source_y: 0.0,
                    tile: None,
                }),
            ],
            10.0,
            20.0,
        );

        assert_eq!(
            commands[0],
            DisplayCommand::SolidRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 11.0,
                    y: 22.0,
                    width: 3.0,
                    height: 4.0,
                },
            )
        );
        assert_eq!(
            commands[1],
            DisplayCommand::Text(TextCommand {
                text: "hello".into(),
                x: 15.0,
                y: 26.0,
                color: Color::BLACK,
                font_size: 8.0,
                wrap_width: None,
                font_family: None,
                font_weight: 400,
            })
        );
        assert_eq!(
            commands[2],
            DisplayCommand::Image(ImageCommand {
                x: 17.0,
                y: 28.0,
                width: 9.0,
                height: 10.0,
                source_width: 1,
                source_height: 1,
                pixels: std::rc::Rc::new(vec![0x112233]),
                source_x: 0.0,
                source_y: 0.0,
                tile: None,
            })
        );
    }

    #[test]
    fn rasterizes_image_pixels() {
        let pixels = rasterize(
            &[DisplayCommand::Image(ImageCommand {
                x: 0.0,
                y: 0.0,
                width: 2.0,
                height: 2.0,
                source_width: 2,
                source_height: 2,
                pixels: std::rc::Rc::new(vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF]),
                source_x: 0.0,
                source_y: 0.0,
                tile: None,
            })],
            2,
            2,
        );

        assert_eq!(pixels, vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF]);
    }

    #[test]
    fn paints_borders_when_color_and_width_are_present() {
        let commands = display_list(
            r#"<div class="panel"></div>"#,
            r#"
                .panel {
                    width: 20px;
                    height: 10px;
                    border-left: 2px solid;
                    border-right: 2px solid;
                    border-top: 1px solid;
                    border-bottom: 3px solid;
                    border-color: #112233;
                }
            "#,
        );

        assert_eq!(
            commands,
            vec![
                DisplayCommand::SolidRect(
                    Color {
                        r: 17,
                        g: 34,
                        b: 51,
                        a: 255,
                    },
                    crate::layout::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 24.0,
                        height: 1.0,
                    },
                ),
                DisplayCommand::SolidRect(
                    Color {
                        r: 17,
                        g: 34,
                        b: 51,
                        a: 255,
                    },
                    crate::layout::Rect {
                        x: 0.0,
                        y: 11.0,
                        width: 24.0,
                        height: 3.0,
                    },
                ),
                DisplayCommand::SolidRect(
                    Color {
                        r: 17,
                        g: 34,
                        b: 51,
                        a: 255,
                    },
                    crate::layout::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 2.0,
                        height: 14.0,
                    },
                ),
                DisplayCommand::SolidRect(
                    Color {
                        r: 17,
                        g: 34,
                        b: 51,
                        a: 255,
                    },
                    crate::layout::Rect {
                        x: 22.0,
                        y: 0.0,
                        width: 2.0,
                        height: 14.0,
                    },
                ),
            ]
        );
    }

    #[test]
    fn css_border_radius_emits_rounded_rect_background() {
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 100px;
                    height: 40px;
                    background-color: #336699;
                    border-radius: 8px;
                }
            "#,
        );

        // First command is the background; non-zero border-radius selects RoundedRect.
        match &commands[0] {
            DisplayCommand::RoundedRect(_, _, radii) => {
                assert_eq!(radii.tl, 8.0);
                assert_eq!(radii.tr, 8.0);
                assert_eq!(radii.br, 8.0);
                assert_eq!(radii.bl, 8.0);
            }
            other => panic!("expected RoundedRect background, got {other:?}"),
        }
    }

    #[test]
    fn css_border_radius_four_value_shorthand_assigns_each_corner() {
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 100px;
                    height: 40px;
                    background-color: #336699;
                    border-radius: 1px 2px 3px 4px;
                }
            "#,
        );

        // 4-value shorthand maps to tl/tr/br/bl in source order.
        match &commands[0] {
            DisplayCommand::RoundedRect(_, _, radii) => {
                assert_eq!(radii.tl, 1.0);
                assert_eq!(radii.tr, 2.0);
                assert_eq!(radii.br, 3.0);
                assert_eq!(radii.bl, 4.0);
            }
            other => panic!("expected RoundedRect background, got {other:?}"),
        }
    }

    #[test]
    fn rounded_rect_with_zero_radius_matches_solid_rect() {
        let rect = crate::layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        };
        let color = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };

        let solid = rasterize(&[DisplayCommand::SolidRect(color, rect)], 4, 4);
        let rounded = rasterize(
            &[DisplayCommand::RoundedRect(
                color,
                rect,
                CornerRadii::default(),
            )],
            4,
            4,
        );

        assert_eq!(solid, rounded);
    }

    #[test]
    fn rounded_rect_uniform_radius_clips_all_four_corners() {
        let pixels = rasterize(
            &[DisplayCommand::RoundedRect(
                Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                CornerRadii::uniform(2.0),
            )],
            4,
            4,
        );

        // All four corner pixels lie outside the inscribed circle and stay white.
        assert_eq!(pixels[0], 0xFFFFFF, "(0,0) clipped by tl");
        assert_eq!(pixels[3], 0xFFFFFF, "(3,0) clipped by tr");
        assert_eq!(pixels[12], 0xFFFFFF, "(0,3) clipped by bl");
        assert_eq!(pixels[15], 0xFFFFFF, "(3,3) clipped by br");

        // Pixels just inside each corner stay filled.
        assert_eq!(pixels[5], 0xFF0000, "(1,1) inside tl arc");
        assert_eq!(pixels[10], 0xFF0000, "(2,2) inside br arc");
    }

    #[test]
    fn rounded_rect_per_corner_radii_only_clip_specified_corner() {
        let pixels = rasterize(
            &[DisplayCommand::RoundedRect(
                Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                CornerRadii {
                    tl: 2.0,
                    tr: 0.0,
                    br: 0.0,
                    bl: 0.0,
                },
            )],
            4,
            4,
        );

        // Only the top-left corner is rounded; the other three corners stay sharp.
        assert_eq!(pixels[0], 0xFFFFFF, "(0,0) clipped by tl");
        assert_eq!(pixels[3], 0xFF0000, "(3,0) tr is sharp");
        assert_eq!(pixels[12], 0xFF0000, "(0,3) bl is sharp");
        assert_eq!(pixels[15], 0xFF0000, "(3,3) br is sharp");
    }

    #[test]
    fn translate_moves_rounded_rect_position_only() {
        let commands = translate(
            vec![DisplayCommand::RoundedRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 1.0,
                    y: 2.0,
                    width: 10.0,
                    height: 6.0,
                },
                CornerRadii::uniform(3.0),
            )],
            4.0,
            5.0,
        );

        assert_eq!(
            commands[0],
            DisplayCommand::RoundedRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 5.0,
                    y: 7.0,
                    width: 10.0,
                    height: 6.0,
                },
                CornerRadii::uniform(3.0),
            )
        );
    }

    fn solid_rect_colors(commands: &[DisplayCommand]) -> Vec<Color> {
        commands
            .iter()
            .filter_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, _) => Some(*color),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn positioned_box_paints_after_in_flow_sibling_even_when_earlier_in_dom() {
        // .abs is a position:absolute box that comes BEFORE .flow in DOM order.
        // Without stacking-context handling it would paint first and end up
        // covered by .flow. With the new pass it gets pushed to the positioned
        // layer and paints AFTER .flow.
        let commands = display_list(
            r#"<div id="root"><div class="abs"></div><div class="flow"></div></div>"#,
            r#"
                #root { width: 200px; height: 100px; background-color: #ffffff; }
                .abs {
                    position: absolute;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #0000ff;
                }
            "#,
        );

        let colors = solid_rect_colors(&commands);
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let blue = Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        };
        let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
        let blue_idx = colors
            .iter()
            .position(|c| *c == blue)
            .expect("blue painted");

        assert!(
            blue_idx < red_idx,
            "in-flow blue ({blue_idx}) should paint before absolute red ({red_idx})"
        );
    }

    #[test]
    fn z_index_orders_positioned_siblings_ascending() {
        // Two absolutes; the one with z=1 should paint first, z=2 second.
        let commands = display_list(
            r#"<div id="root"><div class="back"></div><div class="front"></div></div>"#,
            r#"
                #root { width: 200px; height: 100px; }
                .back {
                    position: absolute;
                    z-index: 2;
                    width: 50px;
                    height: 50px;
                    background-color: #00ff00;
                }
                .front {
                    position: absolute;
                    z-index: 1;
                    width: 50px;
                    height: 50px;
                    background-color: #ff8800;
                }
            "#,
        );

        let colors = solid_rect_colors(&commands);
        let green = Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        };
        let orange = Color {
            r: 255,
            g: 136,
            b: 0,
            a: 255,
        };
        let green_idx = colors
            .iter()
            .position(|c| *c == green)
            .expect("green painted");
        let orange_idx = colors
            .iter()
            .position(|c| *c == orange)
            .expect("orange painted");

        // z=1 (orange) paints before z=2 (green). DOM order is reversed —
        // proves z-index drives ordering, not source order.
        assert!(
            orange_idx < green_idx,
            "z=1 ({orange_idx}) should paint before z=2 ({green_idx})"
        );
    }

    #[test]
    fn negative_z_index_paints_behind_in_flow_content() {
        // .behind has z=-1, so it sits underneath the in-flow .flow even
        // though the absolute would otherwise paint after.
        let commands = display_list(
            r#"<div id="root"><div class="behind"></div><div class="flow"></div></div>"#,
            r#"
                #root { width: 200px; height: 100px; }
                .behind {
                    position: absolute;
                    z-index: -1;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #0000ff;
                }
            "#,
        );

        let colors = solid_rect_colors(&commands);
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let blue = Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        };
        let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
        let blue_idx = colors
            .iter()
            .position(|c| *c == blue)
            .expect("blue painted");

        assert!(
            red_idx < blue_idx,
            "z=-1 red ({red_idx}) should paint before in-flow blue ({blue_idx})"
        );
    }

    #[test]
    fn nested_positioned_descendants_belong_to_their_own_stacking_context() {
        // .outer is absolute. .inner (also absolute) is its child. From the
        // root's perspective .outer is one atomic z-layer — its children
        // should paint within that atom, NOT escape to the root's layer order.
        let commands = display_list(
            r#"<div id="root"><div class="flow"></div><div class="outer"><div class="inner"></div></div></div>"#,
            r#"
                #root { width: 200px; height: 100px; }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #888888;
                }
                .outer {
                    position: absolute;
                    width: 100px;
                    height: 60px;
                    background-color: #ff0000;
                }
                .inner {
                    position: absolute;
                    width: 30px;
                    height: 30px;
                    background-color: #00ff00;
                }
            "#,
        );

        let colors = solid_rect_colors(&commands);
        let gray = Color {
            r: 136,
            g: 136,
            b: 136,
            a: 255,
        };
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let green = Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        };
        let gray_idx = colors
            .iter()
            .position(|c| *c == gray)
            .expect("gray painted");
        let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
        let green_idx = colors
            .iter()
            .position(|c| *c == green)
            .expect("green painted");

        // Order: in-flow gray, then absolute outer (red), then nested inner (green).
        assert!(gray_idx < red_idx, "in-flow before outer absolute");
        assert!(
            red_idx < green_idx,
            "outer paints before its inner descendant"
        );
    }

    #[test]
    fn text_glyph_is_offset_by_half_leading_inside_line_box() {
        // 40px line-height with 20px font-size leaves (40-20)/2 = 10px of
        // half-leading above the glyph. The text command y should land at
        // line_box_top + half_leading, which centers the glyph in the line.
        let commands = display_list(
            r#"<p>X</p>"#,
            r#"
                p {
                    font-size: 20px;
                    line-height: 40px;
                    margin-top: 0;
                    margin-bottom: 0;
                }
            "#,
        );

        let text = text_commands(&commands)
            .into_iter()
            .next()
            .expect("paragraph emits a Text command");

        // p has no margin/padding, so its content origin is (0, 0). The line
        // box top is at content_y = 0; glyph sits 10px below that.
        assert_eq!(text.y, 10.0);
        // font-size in the command stays 20 — line-height does not scale
        // glyph rendering, only the surrounding box.
        assert_eq!(text.font_size, 20.0);
    }

    fn first_solid_alpha_for(commands: &[DisplayCommand]) -> u8 {
        commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, _) => Some(color.a),
                _ => None,
            })
            .expect("at least one SolidRect")
    }

    #[test]
    fn opacity_attenuates_emitted_color_alpha() {
        // `opacity: 0.5` should multiply the background color's alpha by 0.5
        // when the SolidRect is emitted — 255 * 0.5 = 127.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
            "#,
        );

        assert_eq!(first_solid_alpha_for(&commands), 127);
    }

    #[test]
    fn nested_opacities_multiply() {
        // Inner `.b`'s alpha = parent 0.5 × own 0.5 = 0.25 → 255 × 0.25 = 63.
        let commands = display_list(
            r#"<div class="a"><div class="b"></div></div>"#,
            r#"
                .a {
                    width: 100px;
                    height: 100px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
                .b {
                    width: 50px;
                    height: 50px;
                    background-color: #0000ff;
                    opacity: 0.5;
                }
            "#,
        );

        let alphas: Vec<u8> = commands
            .iter()
            .filter_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, _) => Some(color.a),
                _ => None,
            })
            .collect();
        // Two rects: parent first (.a, alpha = 127), then child (.b, alpha = 63).
        assert_eq!(alphas[0], 127);
        assert_eq!(alphas[1], 63);
    }

    #[test]
    fn opacity_inherits_through_non_positioned_ancestor_into_positioned_descendant() {
        // The hard case: positioned descendants jump out of the normal paint
        // walk into a z-layer, so the alpha they inherit must come from the
        // collected ancestor chain — not from the stacking context root.
        // Final alpha for `.c` = 0.5 × 0.5 × 0.5 = 0.125 → 255 × 0.125 = 31.
        let commands = display_list(
            r#"<div class="a"><div class="b"><div class="c"></div></div></div>"#,
            r#"
                .a { width: 200px; height: 200px; opacity: 0.5; }
                .b { width: 100px; height: 100px; opacity: 0.5; }
                .c {
                    position: absolute;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
            "#,
        );

        // Find the red rect — that's `.c`'s background.
        let red_alpha = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(color, _) if color.r == 255 && color.g == 0 => {
                    Some(color.a)
                }
                _ => None,
            })
            .expect("red rect for .c");
        assert_eq!(red_alpha, 31);
    }

    #[test]
    fn linear_gradient_vertical_red_to_blue_interpolates_top_to_bottom() {
        // 1×4 strip with `linear-gradient(red, blue)` — top row should be
        // mostly red, bottom row mostly blue. Exact midpoints depend on
        // pixel-center sampling, so we just check the dominant channel.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 1px;
                    height: 4px;
                    background-image: linear-gradient(red, blue);
                }
            "#,
        );
        let pixels = render::rasterize(&commands, 1, 4);

        let top_r = (pixels[0] >> 16) & 0xFF;
        let top_b = pixels[0] & 0xFF;
        let bottom_r = (pixels[3] >> 16) & 0xFF;
        let bottom_b = pixels[3] & 0xFF;

        assert!(top_r > 200, "top should be mostly red, got r={top_r}");
        assert!(top_b < 50, "top should have little blue, got b={top_b}");
        assert!(
            bottom_r < 50,
            "bottom should have little red, got r={bottom_r}"
        );
        assert!(
            bottom_b > 200,
            "bottom should be mostly blue, got b={bottom_b}"
        );
    }

    #[test]
    fn linear_gradient_to_right_interpolates_left_to_right() {
        // Same gradient, rotated to the horizontal axis — direction wins.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 4px;
                    height: 1px;
                    background-image: linear-gradient(to right, red, blue);
                }
            "#,
        );
        let pixels = render::rasterize(&commands, 4, 1);

        let left_r = (pixels[0] >> 16) & 0xFF;
        let left_b = pixels[0] & 0xFF;
        let right_r = (pixels[3] >> 16) & 0xFF;
        let right_b = pixels[3] & 0xFF;

        assert!(left_r > 200, "left should be mostly red, got r={left_r}");
        assert!(
            right_b > 200,
            "right should be mostly blue, got b={right_b}"
        );
        assert!(left_b < 50);
        assert!(right_r < 50);
    }

    #[test]
    fn gradient_angles_and_corners_set_the_gradient_line() {
        // 5c-3: 90deg = to right, 180deg = to bottom; a corner direction
        // runs perpendicular to the other diagonal; the line is long
        // enough for the corners to sit at 0% and 100%.
        use super::GradientGeometry;
        use crate::css::{GradientDirection, GradientKind};
        let rect = crate::layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        };
        let line = |d| match GradientGeometry::of(&GradientKind::Linear(d), rect) {
            GradientGeometry::Linear { start, end } => (start, end),
            other => panic!("{other:?}"),
        };
        let close =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        let (s, e) = line(GradientDirection::Angle(90.0));
        assert!(
            close(s, (0.0, 50.0)) && close(e, (200.0, 50.0)),
            "{s:?} {e:?}"
        );
        let (s, e) = line(GradientDirection::Angle(180.0));
        assert!(
            close(s, (100.0, 0.0)) && close(e, (100.0, 100.0)),
            "{s:?} {e:?}"
        );
        // `to bottom right` of a 200×100 box: direction (100, 200)/|…|,
        // half length (200·dx + 100·dy)/2 = 200/√5·… — the far corner is
        // at 100%: its projection equals the end's.
        let (s, e) = line(GradientDirection::Corner {
            right: true,
            bottom: true,
        });
        let dir = ((e.0 - s.0), (e.1 - s.1));
        let project = |p: (f32, f32)| (p.0 - s.0) * dir.0 + (p.1 - s.1) * dir.1;
        assert!((project((200.0, 100.0)) - project(e)).abs() < 1e-2);
        assert!(project((0.0, 0.0)).abs() < 1e-2);
        // The other two corners sit on the 50% line.
        assert!((project((200.0, 0.0)) - project((0.0, 100.0))).abs() < 1e-2);
    }

    #[test]
    fn background_color_only_in_the_final_layer() {
        // 5c-3: `background: <gradient>, <color>` paints the gradient (the
        // top layer) over the final layer's colour; a colour in a non-final
        // layer makes the declaration invalid (the earlier one stays).
        let commands = display_list(
            r#"<div><div id="a"></div><div id="b"></div></div>"#,
            r#"
                #a, #b { width: 4px; height: 1px; background: lime; }
                #a { background: linear-gradient(90deg, red, red), blue; }
                #b { background: red, linear-gradient(blue, blue); }
            "#,
        );
        let colors: Vec<Color> = commands
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::SolidRect(color, _) => Some(*color),
                _ => None,
            })
            .collect();
        let blue = Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        };
        let lime = Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        };
        assert!(colors.contains(&blue), "{colors:?}");
        assert!(
            colors.contains(&lime),
            "#b keeps its earlier background: {colors:?}"
        );
        let gradients = commands
            .iter()
            .filter(|c| matches!(c, DisplayCommand::Gradient(_)))
            .count();
        assert_eq!(gradients, 1, "only #a has a gradient");
    }

    #[test]
    fn length_stops_divide_by_the_gradient_line() {
        // `red 0, red 2px, blue 2px` on a 4px row: the first half red, the
        // second blue (a px stop is a fraction of the line).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 4px; height: 1px; background-image: linear-gradient(90deg, red 0, red 2px, blue 2px); }",
        );
        let pixels = render::rasterize(&commands, 4, 1);
        let red = |p: u32| (p >> 16) & 0xFF;
        let blue = |p: u32| p & 0xFF;
        assert!(red(pixels[0]) > 200 && blue(pixels[3]) > 200, "{pixels:x?}");
    }

    #[test]
    fn linear_gradient_explicit_stop_positions_pin_color_at_those_points() {
        // With `red 0%, blue 25%, blue 100%`, every pixel from x=1 onward in
        // a 4px wide row should already be pure blue (the second stop pins it).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 4px;
                    height: 1px;
                    background-image: linear-gradient(to right, red 0%, blue 25%, blue 100%);
                }
            "#,
        );
        let pixels = render::rasterize(&commands, 4, 1);

        // Pixel index 1 sits at progress = 1.5/4 = 0.375 ≥ 0.25 → fully blue.
        assert_eq!(pixels[1], 0x000000FF);
        assert_eq!(pixels[2], 0x000000FF);
        assert_eq!(pixels[3], 0x000000FF);
    }

    #[test]
    fn text_shadow_emits_offset_text_command_before_main_text() {
        // `text-shadow: 2px 3px red` should produce two Text commands: the
        // shadow at (offset_x, offset_y) under the main glyph in red, and
        // the regular text on top with the inherited color.
        let commands = display_list(
            r#"<p>Hi</p>"#,
            r#"
                p {
                    font-size: 16px;
                    color: black;
                    text-shadow: 2px 3px red;
                    margin-top: 0;
                    margin-bottom: 0;
                }
            "#,
        );

        let texts: Vec<&TextCommand> = text_commands(&commands).into_iter().collect();
        assert_eq!(texts.len(), 2, "shadow + main = 2 text commands");

        let shadow = texts[0];
        let main = texts[1];

        // Shadow color = red.
        assert_eq!(shadow.color.r, 255);
        assert_eq!(shadow.color.g, 0);
        assert_eq!(shadow.color.b, 0);
        // Main color = black (inherited).
        assert_eq!(main.color.r, 0);
        assert_eq!(main.color.g, 0);
        assert_eq!(main.color.b, 0);

        // Shadow sits at +2,+3 relative to the main text.
        assert!((shadow.x - main.x - 2.0).abs() < f32::EPSILON);
        assert!((shadow.y - main.y - 3.0).abs() < f32::EPSILON);
        // Same glyph string and size.
        assert_eq!(shadow.text, main.text);
        assert_eq!(shadow.font_size, main.font_size);
    }

    #[test]
    fn text_without_text_shadow_emits_only_one_text_command() {
        // Sanity check: the shadow command shouldn't sneak in when no
        // text-shadow is declared on the element or any ancestor.
        let commands = display_list(
            r#"<p>Hi</p>"#,
            r#"
                p { font-size: 16px; }
            "#,
        );
        let text_count = commands
            .iter()
            .filter(|cmd| matches!(cmd, DisplayCommand::Text(_)))
            .count();
        assert_eq!(text_count, 1);
    }

    #[test]
    fn box_shadow_offset_paints_solid_outside_box_with_no_blur() {
        // 2×2 box at (0, 0) with `box-shadow: 2px 2px 0 0 red`. Shadow lands
        // at (2, 2)–(4, 4) with no blur, so pixels there should be solid red
        // and pixels inside the box itself stay covered by its own bg.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 2px;
                    height: 2px;
                    background-color: white;
                    box-shadow: 2px 2px 0 0 red;
                }
            "#,
        );
        let pixels = render::rasterize(&commands, 4, 4);

        // (3, 3): inside the shadow, fully red.
        assert_eq!(pixels[3 * 4 + 3], 0x00FF0000);
        // (0, 0): inside the box's own white background — shadow not visible there.
        assert_eq!(pixels[0], 0x00FFFFFF);
    }

    #[test]
    fn box_shadow_blur_softens_alpha_outside_rect() {
        // `box-shadow: 0 0 4px black` with no offset. Inside the rect the
        // box's own white bg paints over the shadow, so the test focuses on
        // pixels OUTSIDE: ones close to the edge get a soft darken from the
        // linear-ramp blur, ones beyond the blur radius are untouched.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 4px;
                    height: 4px;
                    background-color: white;
                    box-shadow: 0 0 4px black;
                }
            "#,
        );
        // 12×12 buffer leaves at least a 4px margin on every side of the box.
        let pixels = render::rasterize(&commands, 12, 12);

        // (5, 2): 1.5px past the right edge → coverage 1 - 1.5/4 = 0.625,
        // pixel reads roughly mid-gray.
        let near = pixels[2 * 12 + 5];
        let near_r = (near >> 16) & 0xFF;
        assert!(
            near_r < 200,
            "near-edge pixel should be visibly darkened, got r={near_r}"
        );

        // (8, 2): 4.5px past the right edge — beyond the blur radius, so
        // coverage clamps to 0 and the pixel stays full white.
        let far = pixels[2 * 12 + 8];
        assert_eq!(
            far, 0x00FFFFFF,
            "pixel beyond the blur radius should be untouched"
        );
    }

    #[test]
    fn radial_gradient_centers_inner_color_with_outer_at_corners() {
        // 5×5 box with `radial-gradient(red, blue)` (ellipse, farthest-corner).
        // Center pixel should be the inner stop (red); corner pixels should
        // sample close to the outer stop (blue) since their normalised
        // distance from the centre approaches 1.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 5px;
                    height: 5px;
                    background-image: radial-gradient(red, blue);
                }
            "#,
        );
        let pixels = render::rasterize(&commands, 5, 5);

        let center = pixels[2 * 5 + 2];
        let center_r = (center >> 16) & 0xFF;
        let center_b = center & 0xFF;
        assert!(
            center_r > 200,
            "center should be near red, got r={center_r}"
        );
        assert!(
            center_b < 50,
            "center should have little blue, got b={center_b}"
        );

        // Top-left corner: distance ≈ sqrt(2)/2·diag → progress ≈ 1 → blue.
        let corner = pixels[0];
        let corner_r = (corner >> 16) & 0xFF;
        let corner_b = corner & 0xFF;
        assert!(
            corner_b > 200,
            "corner should be near blue, got b={corner_b}"
        );
        assert!(
            corner_r < 50,
            "corner should have little red, got r={corner_r}"
        );
    }

    #[test]
    fn fill_rect_alpha_blends_with_existing_pixel() {
        // White buffer + 50% red → red channel stays 255, green/blue mix to ~127.
        let red_half = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        };
        let pixels = render::rasterize(
            &[DisplayCommand::SolidRect(
                red_half,
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
            )],
            1,
            1,
        );

        // Expected: r ≈ 255, g and b ≈ 127. Single u32 = 0xFF7F7F.
        assert_eq!(pixels[0], 0x00FF7F7F);
    }

    #[test]
    fn transform_translate_shifts_emitted_solid_rect() {
        // `transform: translate(5px, 10px)` should leave the box's logical
        // size alone but move the painted rect by (5, 10).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 20px;
                    height: 8px;
                    background-color: red;
                    transform: translate(5px, 10px);
                }
            "#,
        );

        let rect = match commands.as_slice() {
            [DisplayCommand::SolidRect(_, rect)] => *rect,
            other => panic!("expected one SolidRect, got {other:?}"),
        };
        // Logical box was at (0, 0) with width 20, height 8. The translate
        // shifts the origin only — width and height stay invariant for now.
        assert_eq!(rect.x, 5.0);
        assert_eq!(rect.y, 10.0);
        assert_eq!(rect.width, 20.0);
        assert_eq!(rect.height, 8.0);
    }

    #[test]
    fn transform_percent_translate_uses_the_border_box() {
        // `translate(-50%, -50%)` (the centering idiom) moves by half the
        // box's own border box, not by 50px (F2).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 40px; height: 20px; padding: 0 10px; background-color: red;
                     transform: translate(-50%, -50%); }",
        );
        let rect = match commands.as_slice() {
            [DisplayCommand::SolidRect(_, rect)] => *rect,
            other => panic!("expected one SolidRect, got {other:?}"),
        };
        assert_eq!((rect.x, rect.y), (-30.0, -10.0));
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 20px; height: 8px; background-color: red;
                     transform: matrix(1, 0, 0, 1, 5, 6); }",
        );
        let rect = match commands.as_slice() {
            [DisplayCommand::SolidRect(_, rect)] => *rect,
            other => panic!("expected one SolidRect, got {other:?}"),
        };
        assert_eq!((rect.x, rect.y), (5.0, 6.0));
    }

    #[test]
    fn transform_translate_inherits_to_descendant() {
        // The parent's translate should compose into the child's emitted
        // commands as well (paint-pass thread of `inherited_transform`).
        let commands = display_list(
            r#"<div id="outer"><div id="inner"></div></div>"#,
            r#"
                #outer { transform: translate(50px, 0); }
                #inner {
                    width: 10px;
                    height: 4px;
                    background-color: blue;
                }
            "#,
        );

        let inner_rect = commands
            .iter()
            .find_map(|cmd| match cmd {
                DisplayCommand::SolidRect(_, rect) if rect.width == 10.0 => Some(*rect),
                _ => None,
            })
            .expect("inner rect must be emitted");
        assert_eq!(inner_rect.x, 50.0);
        assert_eq!(inner_rect.y, 0.0);
    }

    #[test]
    fn transform_scale_grows_box_around_its_center() {
        // `scale(2)` doubles the rect dimensions and (because the default
        // origin is the box centre) the new origin is shifted by half the
        // growth along each axis. A 20x10 rect at (0, 0) → 40x20 at (-10, -5).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 20px;
                    height: 10px;
                    background-color: red;
                    transform: scale(2);
                }
            "#,
        );

        let rect = match commands.as_slice() {
            [DisplayCommand::SolidRect(_, rect)] => *rect,
            other => panic!("expected one SolidRect, got {other:?}"),
        };
        assert!((rect.width - 40.0).abs() < 1e-4);
        assert!((rect.height - 20.0).abs() < 1e-4);
        assert!((rect.x - -10.0).abs() < 1e-4);
        assert!((rect.y - -5.0).abs() < 1e-4);
    }

    #[test]
    fn transform_scale_combines_with_translate_in_source_order() {
        // `transform: translate(100px, 0) scale(2)` reads left-to-right as
        // "scale around the box centre, then translate". Composition follows
        // source order, so the post-scale rect is shifted by (100, 0).
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 10px;
                    height: 4px;
                    background-color: blue;
                    transform: translate(100px, 0) scale(2);
                }
            "#,
        );

        let rect = match commands.as_slice() {
            [DisplayCommand::SolidRect(_, rect)] => *rect,
            other => panic!("expected one SolidRect, got {other:?}"),
        };
        // Original 10x4 at (0,0). scale(2) around center → 20x8 at (-5,-2).
        // translate(100,0) → 20x8 at (95,-2).
        assert!((rect.width - 20.0).abs() < 1e-4);
        assert!((rect.height - 8.0).abs() < 1e-4);
        assert!((rect.x - 95.0).abs() < 1e-4);
        assert!((rect.y - -2.0).abs() < 1e-4);
    }

    #[test]
    fn affine_inverse_undoes_scale_and_compose() {
        // Round-trip a non-trivial translate+scale: after applying T then T^-1
        // the point should be unchanged. This is the operation behind hit-test
        // for scaled boxes.
        let t = super::Affine::translate(50.0, 10.0).compose(super::Affine::scale(2.0, 4.0));
        let (x, y) = t.compose(t.inverse()).apply_point(7.0, 3.0);
        assert!((x - 7.0).abs() < 1e-4);
        assert!((y - 3.0).abs() < 1e-4);
    }

    #[test]
    fn transform_rotate_wraps_emitted_commands_in_transform_group() {
        // Rotation breaks axis-aligned baking, so apply_transform must
        // route the box's primitives through a TransformGroup with the
        // cumulative matrix attached. The inner SolidRect should still be
        // in the box's logical coordinates.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 20px;
                    height: 10px;
                    background-color: red;
                    transform: rotate(45deg);
                }
            "#,
        );

        match commands.as_slice() {
            [DisplayCommand::TransformGroup(transform, inner)] => {
                assert!(
                    !transform.is_axis_aligned(),
                    "rotate must produce a non-axis-aligned matrix"
                );
                match inner.as_slice() {
                    [DisplayCommand::SolidRect(_, rect)] => {
                        // Logical rect — pre-transform — at the box's
                        // own (0, 0) with the declared 20x10 size.
                        assert_eq!(rect.x, 0.0);
                        assert_eq!(rect.y, 0.0);
                        assert_eq!(rect.width, 20.0);
                        assert_eq!(rect.height, 10.0);
                    }
                    other => panic!("expected one SolidRect inside group, got {other:?}"),
                }
            }
            other => panic!("expected one TransformGroup, got {other:?}"),
        }
    }

    #[test]
    fn transform_rotate_paints_pixel_at_post_rotation_position() {
        // 90deg rotates the box's right edge to the bottom. Centre of the
        // 10x4 logical box maps to roughly the same screen point (since
        // we rotate around the centre by default), so the centre pixel
        // should still be filled — but a corner pixel that was inside
        // the unrotated box must now miss.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            r#"
                #card {
                    width: 10px;
                    height: 4px;
                    background-color: red;
                    transform: rotate(90deg);
                }
            "#,
        );
        // Larger canvas so the rotated quad (which now extends to ~10px
        // tall and ~4px wide centred on (5, 2)) lands cleanly in-frame.
        let pixels = render::rasterize(&commands, 16, 16);
        // Logical centre is (5, 2); rotation around that point keeps the
        // centre pixel painted. We pick (5, 2) on the screen and assert
        // it's red.
        let centre = pixels[2 * 16 + 5];
        assert_eq!(centre & 0x00FFFFFF, 0x00FF0000);

        // Pre-rotation, screen pixel (8, 2) sat inside the 10x4 box
        // (close to its right edge). After rotating 90° around (5, 2)
        // that screen position now maps to logical (5, -1) — outside
        // the box — so it should NOT be painted red.
        let outside = pixels[2 * 16 + 8];
        assert_ne!(outside & 0x00FFFFFF, 0x00FF0000);
    }

    // ---- F3: rounded borders ----

    /// Pixel (x, y) of a `w`-wide raster, RGB only.
    fn rgb_at(pixels: &[u32], w: usize, x: usize, y: usize) -> u32 {
        pixels[y * w + x] & 0x00FF_FFFF
    }

    #[test]
    fn rounded_border_is_one_ring_not_square_strips() {
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 30px; height: 30px; border: 4px solid red; border-radius: 12px; }",
        );
        assert!(
            commands
                .iter()
                .all(|c| !matches!(c, DisplayCommand::SolidRect(..))),
            "square strips: {commands:?}"
        );
        assert_eq!(
            commands
                .iter()
                .filter(|c| matches!(c, DisplayCommand::RoundedBorder(_)))
                .count(),
            1
        );
        // No radius: the four strips as before.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 30px; height: 30px; border: 4px solid red; }",
        );
        assert_eq!(commands.len(), 4, "{commands:?}");
    }

    #[test]
    fn rounded_border_paints_a_ring_with_round_corners() {
        // 38×38 border box (30 + 2×4), radius 12, on a white page.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 30px; height: 30px; border: 4px solid red; border-radius: 12px; }",
        );
        let mut all = vec![DisplayCommand::SolidRect(
            Color {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
            layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
            },
        )];
        all.extend(commands);
        let pixels = render::rasterize(&all, 40, 40);
        let red = 0x00FF_0000;
        let white = 0x00FF_FFFF;
        assert_eq!(rgb_at(&pixels, 40, 0, 0), white, "outer corner cut off");
        assert_eq!(rgb_at(&pixels, 40, 19, 1), red, "top edge");
        assert_eq!(rgb_at(&pixels, 40, 1, 19), red, "left edge");
        assert_eq!(rgb_at(&pixels, 40, 36, 19), red, "right edge");
        assert_eq!(rgb_at(&pixels, 40, 19, 36), red, "bottom edge");
        assert_eq!(
            rgb_at(&pixels, 40, 19, 19),
            white,
            "the hole stays unpainted"
        );
        // Just inside the outer arc, past the straight edge: the ring
        // follows the curve (diagonal point at ~2px in from the corner).
        assert_eq!(rgb_at(&pixels, 40, 4, 4), red, "ring along the corner arc");
        // Inside the inner arc (radius 8 around (12, 12)): hole.
        assert_eq!(
            rgb_at(&pixels, 40, 9, 9),
            white,
            "inner corner is rounded too"
        );
    }

    #[test]
    fn rounded_border_keeps_per_side_colours() {
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 30px; height: 30px; border: 4px solid blue; border-top-color: red;
                     border-radius: 10px; }",
        );
        let pixels = render::rasterize(&commands, 40, 40);
        assert_eq!(rgb_at(&pixels, 40, 19, 1), 0x00FF_0000, "top is red");
        assert_eq!(rgb_at(&pixels, 40, 1, 19), 0x0000_00FF, "left is blue");
        assert_eq!(rgb_at(&pixels, 40, 19, 36), 0x0000_00FF, "bottom is blue");
    }

    #[test]
    fn rounded_border_wider_than_its_radius_has_square_inner_corners() {
        // Inner radius = max(0, 4 - 10): the hole is a plain rectangle.
        let commands = display_list(
            r#"<div id="card"></div>"#,
            "#card { width: 20px; height: 20px; border: 10px solid red; border-radius: 4px; }",
        );
        let pixels = render::rasterize(&commands, 40, 40);
        assert_ne!(
            rgb_at(&pixels, 40, 10, 10),
            0x00FF_0000,
            "inner corner pixel is in the hole"
        );
        assert_eq!(rgb_at(&pixels, 40, 9, 9), 0x00FF_0000);
    }

    #[test]
    fn affine_rotate_round_trips_a_point_through_inverse() {
        let theta = std::f32::consts::FRAC_PI_3; // 60°
        let t = super::Affine::rotate(theta);
        let (x, y) = t.compose(t.inverse()).apply_point(11.0, -4.0);
        assert!((x - 11.0).abs() < 1e-4);
        assert!((y + 4.0).abs() < 1e-4);
    }

    #[test]
    fn affine_inverse_undoes_translate() {
        // Round-trip: applying a translate then its inverse to a point must
        // return the original point. This is the operation hit-test relies on.
        let t = super::Affine::translate(7.0, -3.5);
        let (x, y) = t.compose(t.inverse()).apply_point(11.0, 22.0);
        assert!((x - 11.0).abs() < 1e-5);
        assert!((y - 22.0).abs() < 1e-5);

        // The inverse of a translate is just the negation of the offsets.
        let inv = t.inverse();
        let (x, y) = inv.apply_point(10.0, 10.0);
        assert!((x - 3.0).abs() < 1e-5);
        assert!((y - 13.5).abs() < 1e-5);
    }
}

/// Overflow clipping in paint and raster (compat round 3 step 3a).
#[cfg(test)]
mod clip_tests {
    use crate::{css, html, layout, layout::Rect, render, style};

    use super::{Color, CornerRadii, DisplayCommand, TextCommand, rasterize, walk_commands};

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    fn display_list(html_source: &str, css_source: &str) -> Vec<DisplayCommand> {
        let document = html::parse(html_source).unwrap();
        let root = *document.roots().last().unwrap();
        let stylesheet = css::parse(css_source).unwrap();
        let styled = style::style_tree(&document, root, &[stylesheet]);
        let layout = layout::layout_tree_with_viewport(&styled, 400.0, Some(300.0));
        let images = std::collections::HashMap::new();
        render::build_display_list(&layout, &render::PaintContext::empty(&images))
    }

    fn texts(commands: &[DisplayCommand]) -> Vec<String> {
        let mut out = Vec::new();
        walk_commands(commands, &mut |c| {
            if let DisplayCommand::Text(t) = c {
                out.push(t.text.clone());
            }
        });
        out
    }

    fn red(buffer: &[u32], width: usize, x: usize, y: usize) -> bool {
        buffer[y * width + x] == 0x00FF_0000
    }

    #[test]
    fn pua_glyph_without_font_paints_nothing() {
        // 4a: icon fonts put their glyphs in the private-use area. With no
        // font for one, the glyph is left blank (its advance stays) rather
        // than drawn as a placeholder box. Tests run on the bitmap font;
        // the shaped path drops a missing (`.notdef`) private-use glyph.
        let text = |s: &str| {
            DisplayCommand::Text(TextCommand {
                text: s.into(),
                x: 0.0,
                y: 0.0,
                color: RED,
                font_size: 8.0,
                wrap_width: None,
                font_family: None,
                font_weight: 400,
            })
        };
        let any_red = |b: &[u32]| (0..8).any(|y| (0..32).any(|x| red(b, 32, x, y)));
        assert!(any_red(&rasterize(&[text("H")], 32, 8)), "control");
        assert!(!any_red(&rasterize(&[text("\u{E900}\u{F0001}")], 32, 8)));
        assert!(crate::render::raster::text::skips_missing_glyph(
            0, '\u{E900}'
        ));
        assert!(
            !crate::render::raster::text::skips_missing_glyph(0, 'A'),
            "other tofu stays"
        );
        assert!(
            !crate::render::raster::text::skips_missing_glyph(7, '\u{E900}'),
            "a font has it"
        );
    }

    fn white(buffer: &[u32], width: usize, x: usize, y: usize) -> bool {
        buffer[y * width + x] == 0x00FF_FFFF
    }

    #[test]
    fn overflow_hidden_clips_child_paint() {
        let commands = display_list(
            "<div id=c><div id=k></div></div>",
            "#c { width: 10px; height: 10px; overflow: hidden; } #k { width: 20px; height: 20px; background: red; }",
        );
        let buffer = rasterize(&commands, 24, 24);
        assert!(red(&buffer, 24, 5, 5), "inside the clip");
        assert!(white(&buffer, 24, 15, 15), "outside the clip");
        assert!(white(&buffer, 24, 15, 5) && white(&buffer, 24, 5, 15));
    }

    #[test]
    fn sr_only_text_paints_nothing() {
        let commands = display_list(
            "<div><a class=sr href='#m'>Skip to content</a><p>Visible</p></div>",
            ".sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }",
        );
        assert_eq!(texts(&commands), ["Visible"]);
    }

    #[test]
    fn positioned_z_layer_keeps_its_clip() {
        // The absolute child is painted in its own z-layer, outside the
        // overflow box's run of commands — it still finds its clip.
        let commands = display_list(
            "<div id=c><span id=a>Lifted</span></div>",
            "#c { position: relative; width: 10px; height: 10px; overflow: hidden; } #a { position: absolute; z-index: 5; left: 20px; width: 20px; height: 20px; background: red; }",
        );
        let buffer = rasterize(&commands, 48, 48);
        assert!(
            (0..48).all(|y| (0..48).all(|x| !red(&buffer, 48, x, y))),
            "the lifted box sits wholly outside the 10px clip"
        );
    }

    #[test]
    fn consecutive_boxes_share_one_clip_group() {
        let commands = display_list(
            "<div id=c><p>one</p><p>two</p><p>three</p></div>",
            "#c { width: 100px; height: 30px; overflow: hidden; }",
        );
        let groups: Vec<usize> = commands
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::ClipGroup(_, inner) => Some(inner.len()),
                _ => None,
            })
            .collect();
        assert_eq!(groups.len(), 1, "{commands:?}");
        assert_eq!(texts(&commands), ["one", "two", "three"]);
    }

    #[test]
    fn body_overflow_hidden_does_not_clip_page() {
        let commands = display_list(
            "<html><head></head><body><p style='margin-top:1000px'>far below</p></body></html>",
            "html, body { height: 100%; overflow: hidden; }",
        );
        assert_eq!(texts(&commands), ["far below"]);
        assert!(
            !commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::ClipGroup(..))),
            "nothing is clipped"
        );
    }

    #[test]
    fn absolute_box_resets_flow_clip_for_its_text() {
        // Background and text of a dropdown that escapes a static overflow
        // box are both painted, unclipped.
        let commands = display_list(
            "<div style='position:relative'><div id=c><div id=d>menu item</div></div></div>",
            "#c { width: 100px; height: 10px; overflow: hidden; } #d { position: absolute; top: 40px; background: red; }",
        );
        assert_eq!(texts(&commands), ["menu item"]);
        assert!(
            !commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::ClipGroup(..)))
        );
    }

    fn clipped(clip: Rect, inner: DisplayCommand) -> DisplayCommand {
        DisplayCommand::ClipGroup(clip, vec![inner])
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn partially_clipped_text_is_scissored() {
        // Glyphs are blitted by byte loops that bypass tiny-skia's masks;
        // the scissor still stops them at the clip edge. (Tests run with
        // the 7x7 bitmap font: no shared FontSystem.)
        let text = DisplayCommand::Text(TextCommand {
            text: "HHHH".into(),
            x: 0.0,
            y: 0.0,
            color: RED,
            font_size: 8.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
        });
        let full = rasterize(std::slice::from_ref(&text), 32, 8);
        let cut = rasterize(&[clipped(rect(0.0, 0.0, 6.0, 8.0), text)], 32, 8);
        let any_red =
            |b: &[u32], x0: usize, x1: usize| (0..8).any(|y| (x0..x1).any(|x| red(b, 32, x, y)));
        assert!(any_red(&full, 6, 32), "the run is wider than the clip");
        assert!(any_red(&cut, 0, 6), "the first glyph shows");
        assert!(!any_red(&cut, 6, 32), "nothing past the clip edge");
    }

    #[test]
    fn clipped_rounded_rect_and_shadow_stop_at_the_clip() {
        let clip = rect(0.0, 0.0, 4.0, 8.0);
        for command in [
            DisplayCommand::RoundedRect(
                RED,
                rect(0.0, 0.0, 8.0, 8.0),
                CornerRadii {
                    tl: 1.0,
                    tr: 1.0,
                    br: 1.0,
                    bl: 1.0,
                },
            ),
            DisplayCommand::BoxShadow(super::ShadowCommand {
                rect: rect(0.0, 0.0, 8.0, 8.0),
                blur_radius: 0.0,
                color: RED,
            }),
        ] {
            let buffer = rasterize(&[clipped(clip, command.clone())], 8, 8);
            assert!(red(&buffer, 8, 2, 4), "{command:?} inside");
            assert!(white(&buffer, 8, 5, 4), "{command:?} outside");
        }
    }

    #[test]
    fn nested_clip_groups_intersect_and_empty_ones_paint_nothing() {
        let fill = DisplayCommand::SolidRect(RED, rect(0.0, 0.0, 8.0, 8.0));
        let nested = clipped(
            rect(0.0, 0.0, 6.0, 8.0),
            clipped(rect(2.0, 0.0, 6.0, 8.0), fill.clone()),
        );
        let buffer = rasterize(&[nested], 8, 8);
        assert!(white(&buffer, 8, 1, 4) && red(&buffer, 8, 3, 4) && white(&buffer, 8, 7, 4));
        let disjoint = clipped(
            rect(0.0, 0.0, 2.0, 8.0),
            clipped(rect(4.0, 0.0, 2.0, 8.0), fill),
        );
        let buffer = rasterize(&[disjoint], 8, 8);
        assert!(buffer.iter().all(|&p| p == 0x00FF_FFFF));
    }

    #[test]
    fn scale_and_translate_move_the_clip_with_the_content() {
        let list = vec![clipped(
            rect(1.0, 2.0, 3.0, 4.0),
            DisplayCommand::SolidRect(RED, rect(0.0, 0.0, 10.0, 10.0)),
        )];
        match super::scale_display_list(&list, 2.0).as_slice() {
            [DisplayCommand::ClipGroup(clip, _)] => assert_eq!(*clip, rect(2.0, 4.0, 6.0, 8.0)),
            other => panic!("{other:?}"),
        }
        match super::translate(list, 5.0, 7.0).as_slice() {
            [DisplayCommand::ClipGroup(clip, inner)] => {
                assert_eq!(*clip, rect(6.0, 9.0, 3.0, 4.0));
                assert_eq!(
                    inner[0],
                    DisplayCommand::SolidRect(RED, rect(5.0, 7.0, 10.0, 10.0))
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn walk_commands_descends_into_groups() {
        let text = |s: &str| {
            DisplayCommand::Text(TextCommand {
                text: s.into(),
                x: 0.0,
                y: 0.0,
                color: RED,
                font_size: 8.0,
                wrap_width: None,
                font_family: None,
                font_weight: 400,
            })
        };
        let list = vec![
            text("a"),
            clipped(rect(0.0, 0.0, 1.0, 1.0), text("b")),
            DisplayCommand::TransformGroup(super::Affine::rotate(0.5), vec![text("c")]),
        ];
        assert_eq!(texts(&list), ["a", "b", "c"]);
    }
}
