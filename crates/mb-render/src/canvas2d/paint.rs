//! Fills, strokes and compositing: canvas calls as `tiny-skia` ones.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use tiny_skia::{
    BlendMode, FillRule, FilterQuality, Mask, Path, Pixmap, PixmapPaint, Shader, Stroke,
    StrokeDash, Transform,
};

use super::clip::ClipMask;
use super::path::{Area, CanvasPath, stroke_outline};
use super::picture::{Ink, Piece, Placed};
use super::{Canvas2d, LineStyle, PaintSlot};

/// `globalCompositeOperation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompositeOp(BlendMode);

impl CompositeOp {
    pub fn parse(name: &str) -> Option<Self> {
        Some(Self(match name {
            "source-over" => BlendMode::SourceOver,
            "source-in" => BlendMode::SourceIn,
            "source-out" => BlendMode::SourceOut,
            "source-atop" => BlendMode::SourceAtop,
            "destination-over" => BlendMode::DestinationOver,
            "destination-in" => BlendMode::DestinationIn,
            "destination-out" => BlendMode::DestinationOut,
            "destination-atop" => BlendMode::DestinationAtop,
            "lighter" => BlendMode::Plus,
            "copy" => BlendMode::Source,
            "xor" => BlendMode::Xor,
            "multiply" => BlendMode::Multiply,
            "screen" => BlendMode::Screen,
            "overlay" => BlendMode::Overlay,
            "darken" => BlendMode::Darken,
            "lighten" => BlendMode::Lighten,
            "color-dodge" => BlendMode::ColorDodge,
            "color-burn" => BlendMode::ColorBurn,
            "hard-light" => BlendMode::HardLight,
            "soft-light" => BlendMode::SoftLight,
            "difference" => BlendMode::Difference,
            "exclusion" => BlendMode::Exclusion,
            "hue" => BlendMode::Hue,
            "saturation" => BlendMode::Saturation,
            "color" => BlendMode::Color,
            "luminosity" => BlendMode::Luminosity,
            "clear" => BlendMode::Clear,
            _ => return None,
        }))
    }

    /// `copy`: the shape is all that is left.
    pub(super) fn replaces_all(self) -> bool {
        self.0 == BlendMode::Source
    }

    /// Whether it changes pixels the shape doesn't cover (they are source
    /// too, a clear one): the whole clip region is composited then.
    fn reaches_past_shape(self) -> bool {
        matches!(
            self.0,
            BlendMode::Clear
                | BlendMode::Source
                | BlendMode::SourceIn
                | BlendMode::SourceOut
                | BlendMode::DestinationIn
                | BlendMode::DestinationAtop
        )
    }
}

impl CompositeOp {
    /// Whether it can leave a covered pixel clearer than it was.
    fn clears(self) -> bool {
        self.reaches_past_shape() || matches!(self.0, BlendMode::DestinationOut | BlendMode::Xor)
    }
}

/// Where a drawing call lands: the pixels, how they combine, and the clip.
pub(super) struct Target<'a> {
    pub(super) pixmap: &'a mut Pixmap,
    pub(super) blend: BlendMode,
    pub(super) clip: Option<&'a Mask>,
}

impl<'a> Target<'a> {
    /// Drawn over `pixmap`, all of it.
    pub(super) fn plain(pixmap: &'a mut Pixmap) -> Self {
        Self {
            pixmap,
            blend: BlendMode::SourceOver,
            clip: None,
        }
    }

    /// `path` in the pixmap's pixels.
    pub(super) fn fill(&mut self, path: &Path, rule: FillRule, ink: &Ink<'_>) {
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let within = match &ink.within {
            None => None,
            Some(band) => {
                let mask = band.outline(width, height).and_then(|band| {
                    let (rule, whole) = (FillRule::Winding, Transform::identity());
                    Some(match self.clip {
                        Some(clip) => {
                            let mut mask = clip.clone();
                            mask.intersect_path(&band, rule, true, whole);
                            mask
                        }
                        None => {
                            let mut mask = Mask::new(width, height)?;
                            mask.fill_path(&band, rule, true, whole);
                            mask
                        }
                    })
                });
                // None of it is in sight.
                let Some(mask) = mask else {
                    return;
                };
                Some(mask)
            }
        };
        let paint = tiny_skia::Paint {
            shader: ink.shader.clone(),
            blend_mode: self.blend,
            anti_alias: true,
            ..Default::default()
        };
        self.pixmap.fill_path(
            path,
            &paint,
            rule,
            Transform::identity(),
            within.as_ref().or(self.clip),
        );
    }
}

/// The most dashes one stroke is cut into; past it the line is solid (a
/// hair-fine pattern along a path that runs far off the canvas).
const MAX_DASHES: f64 = 50_000.0;

impl LineStyle {
    /// `length` is the path's, asked for only when there are dashes.
    pub(super) fn to_skia(&self, length: impl FnOnce() -> f64) -> Stroke {
        let period: f64 = self.dash.iter().sum();
        let dash = (period > 0.0 && length() <= MAX_DASHES * period)
            .then(|| {
                StrokeDash::new(
                    self.dash.iter().map(|&d| d as f32).collect(),
                    self.dash_offset as f32,
                )
            })
            .flatten();
        Stroke {
            width: self.width as f32,
            miter_limit: self.miter_limit as f32,
            line_cap: self.cap,
            line_join: self.join,
            dash,
        }
    }
}

impl Canvas2d {
    /// The bitmap to write to — its own copy when a frame still shows the
    /// last one. The caller went through `CanvasStore::surface`.
    pub(super) fn pixmap_mut(&mut self) -> Option<&mut Pixmap> {
        self.bitmap
            .as_mut()
            .map(|bitmap| &mut Arc::make_mut(bitmap).pixmap)
    }

    /// Run one drawing call through the state's compositing and clip.
    /// `parts`: how many times it draws — together they are one shape.
    pub(super) fn composite(&mut self, parts: usize, draw: impl Fn(&mut Target<'_>)) {
        self.composite_plain(parts, draw);
        // An opaque canvas has no alpha to lose: black shows instead, which
        // is what the premultiplied colour is over it.
        if self.opaque
            && self.state.op.clears()
            && let Some(pixmap) = self.pixmap_mut()
        {
            for [.., alpha] in pixmap.data_mut().as_chunks_mut::<4>().0 {
                *alpha = 255;
            }
        }
    }

    fn composite_plain(&mut self, parts: usize, draw: impl Fn(&mut Target<'_>)) {
        let op = self.state.op;
        let clip = self.state.clip.clone();
        let Ok(clip) = clip_mask(clip.as_deref()) else {
            return;
        };
        let Some(pixmap) = self.pixmap_mut() else {
            return;
        };
        // Where parts overlap, only `source-over` comes to the same drawn
        // one by one.
        let direct = parts <= 1 || op.0 == BlendMode::SourceOver;
        if direct && !op.reaches_past_shape() {
            draw(&mut Target {
                pixmap,
                blend: op.0,
                clip,
            });
            return;
        }
        let Some(mut layer) = Pixmap::new(pixmap.width(), pixmap.height()) else {
            return;
        };
        draw(&mut Target::plain(&mut layer));
        pixmap.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &PixmapPaint {
                opacity: 1.0,
                blend_mode: op.0,
                quality: FilterQuality::Nearest,
            },
            Transform::identity(),
            clip,
        );
    }

    /// `path` as the rasteriser takes it.
    fn outline(&self, path: &CanvasPath) -> Option<Path> {
        path.fitted(self.width, self.height).to_skia()
    }

    /// `path` (canvas pixels) filled with the fill style.
    pub fn fill(&mut self, path: &CanvasPath, even_odd: bool) {
        if self.state.matrix.inverse().is_none() {
            return;
        }
        self.paint_path(path, fill_rule(even_odd), PaintSlot::Fill, 1.0, &[]);
    }

    /// A line of text: its letters and its colour glyphs, as one shape (it
    /// is composited, and casts its shadow, once).
    pub(super) fn paint_text(&mut self, letters: &CanvasPath, slot: PaintSlot, glyphs: &[Placed]) {
        if self.state.matrix.inverse().is_none() {
            return;
        }
        match slot {
            PaintSlot::Fill => self.paint_path(letters, FillRule::Winding, slot, 1.0, glyphs),
            PaintSlot::Stroke => self.stroke_with(letters, glyphs),
        }
    }

    /// Fill `path` (canvas pixels) with one of the paints, `coverage` on top
    /// of its alpha; `glyphs` go with it.
    fn paint_path(
        &mut self,
        path: &CanvasPath,
        rule: FillRule,
        slot: PaintSlot,
        coverage: f32,
        glyphs: &[Placed],
    ) {
        let paint = match slot {
            PaintSlot::Fill => &self.state.fill,
            PaintSlot::Stroke => &self.state.stroke,
        }
        .clone();
        self.clean &= paint.clean();
        let ink = paint.ink(
            self.state.alpha * coverage,
            self.state.smooth,
            &self.state.matrix,
        );
        let letters = Piece {
            path: Cow::Borrowed(path),
            rule,
            ink,
        };
        let alpha = self.state.alpha * paint.strength();
        let pieces: Vec<_> = std::iter::once(letters)
            .chain(glyphs.iter().map(|glyph| self.piece(glyph, alpha)))
            .collect();
        self.fill_with(&pieces);
    }

    /// Fill `pieces` as one shape, its shadow first.
    pub(super) fn fill_with(&mut self, pieces: &[Piece<'_>]) {
        self.cast_shadow(pieces);
        let outlines: Vec<_> = pieces
            .iter()
            .filter_map(|piece| Some((self.outline(&piece.path)?, piece.rule, piece.ink.as_ref()?)))
            .collect();
        self.composite(outlines.len(), |target| {
            for (outline, rule, ink) in &outlines {
                target.fill(outline, *rule, ink);
            }
        });
    }

    /// `path` (canvas pixels) stroked with the stroke style. The pen is
    /// round in user space: a scaled context draws a scaled line.
    pub fn stroke(&mut self, path: &CanvasPath) {
        self.stroke_with(path, &[]);
    }

    fn stroke_with(&mut self, path: &CanvasPath, glyphs: &[Placed]) {
        // A line under a pixel wide is drawn a pixel wide and that much
        // fainter: its own edges would fall between the samples.
        let scale = tiny_skia::PathStroker::compute_resolution_scale(&self.state.matrix.to_skia());
        let pixels = self.state.line.width * f64::from(scale);
        let coverage = if pixels < 1.0 { pixels as f32 } else { 1.0 };
        let line = LineStyle {
            width: self.state.line.width / f64::from(coverage),
            ..self.state.line.clone()
        };
        let Some(outline) = self.stroke_path(path, &line) else {
            return;
        };
        self.paint_path(
            &outline.unwrap_or_default(),
            FillRule::Winding,
            PaintSlot::Stroke,
            coverage,
            glyphs,
        );
    }

    /// The outline `stroke` fills, in canvas pixels. Outer `None`: the
    /// transform can't be undone, so the call does nothing at all; inner
    /// `None`: there is nothing to stroke.
    fn stroke_path(&self, path: &CanvasPath, line: &LineStyle) -> Option<Option<CanvasPath>> {
        let m = self.state.matrix;
        let inverse = m.inverse()?;
        let canvas = Area {
            low: (0.0, 0.0),
            high: (f64::from(self.width), f64::from(self.height)),
        };
        let seen: Vec<_> = std::iter::once(canvas)
            .chain(self.state.shadow.source(&canvas))
            .collect();
        Some(stroke_outline(path, line, &m, &inverse, &seen))
    }

    /// `isPointInStroke`: `p` in canvas pixels.
    pub fn stroke_contains(&self, path: &CanvasPath, p: (f64, f64)) -> bool {
        self.stroke_path(path, &self.state.line)
            .flatten()
            .is_some_and(|outline| outline.contains(p, false))
    }

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if w == 0.0 || h == 0.0 {
            return;
        }
        let path = self.rect_path(x, y, w, h);
        self.fill(&path, false);
    }

    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if w == 0.0 && h == 0.0 {
            return;
        }
        let path = self.rect_path(x, y, w, h);
        self.stroke(&path);
    }

    /// Clears to transparent, whatever the paint, alpha and compositing
    /// say; the clip holds.
    pub fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if w == 0.0 || h == 0.0 || self.state.matrix.inverse().is_none() {
            return;
        }
        let Some(path) = self.outline(&self.rect_path(x, y, w, h)) else {
            return;
        };
        let clip = self.state.clip.clone();
        let Ok(clip) = clip_mask(clip.as_deref()) else {
            return;
        };
        // An opaque canvas clears to its black.
        let blend = if self.opaque {
            BlendMode::SourceOver
        } else {
            BlendMode::Clear
        };
        let Some(pixmap) = self.pixmap_mut() else {
            return;
        };
        Target {
            pixmap,
            blend,
            clip,
        }
        .fill(
            &path,
            FillRule::Winding,
            &Ink {
                shader: Shader::SolidColor(tiny_skia::Color::BLACK),
                within: None,
            },
        );
    }

    /// The pixels of a rectangle as RGBA bytes, not premultiplied; clear
    /// outside the bitmap (`getImageData`).
    pub fn read_pixels(&self, x: i64, y: i64, width: usize, height: usize) -> Vec<u8> {
        let mut out = vec![0; width * height * 4];
        let Some(bitmap) = &self.bitmap else {
            return out;
        };
        let pixmap = &bitmap.pixmap;
        let stride = pixmap.width() as usize * 4;
        // The part of a row that is on the bitmap: (from, to) in `out`.
        let span = |at: i64, len: usize, limit: u32| {
            let from = at.saturating_neg().clamp(0, len as i64);
            let to = i64::from(limit).saturating_sub(at).clamp(from, len as i64);
            (from as usize, to as usize)
        };
        let (from, to) = span(x, width, pixmap.width());
        let (top, bottom) = span(y, height, pixmap.height());
        if from == to {
            return out;
        }
        for row in top..bottom {
            let at = (y + row as i64) as usize * stride + (x + from as i64) as usize * 4;
            let source = &pixmap.data()[at..at + (to - from) * 4];
            let row_out = &mut out[(row * width + from) * 4..(row * width + to) * 4];
            for (out, c) in row_out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(source.as_chunks::<4>().0)
            {
                *out = unpremultiplied(*c);
            }
        }
        out
    }

    fn rect_path(&self, x: f64, y: f64, w: f64, h: f64) -> CanvasPath {
        let mut path = CanvasPath::default();
        path.rect(&self.state.matrix, (x, y), (w, h));
        path
    }

    /// Intersect the clip with `path` (canvas pixels).
    pub fn clip(&mut self, path: &CanvasPath, even_odd: bool) {
        if !self.drawable() {
            return;
        }
        let outline = self.outline(path);
        let clip = ClipMask::intersected(
            self.state.clip.take(),
            outline.as_ref(),
            fill_rule(even_odd),
            self.size(),
            &self.clip_pixels,
        );
        self.state.clip = Some(Rc::new(clip));
    }
}

/// Premultiplied RGBA back to plain, rounded.
fn unpremultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    match a {
        0 => [0; 4],
        255 => [r, g, b, a],
        _ => {
            let alpha = u32::from(a);
            let plain = |c: u8| ((u32::from(c) * 255 + alpha / 2) / alpha).min(255) as u8;
            [plain(r), plain(g), plain(b), a]
        }
    }
}

/// The mask a clip draws through (`None` = no clip); `Err` when it lets
/// nothing through.
fn clip_mask(clip: Option<&ClipMask>) -> Result<Option<&Mask>, ()> {
    clip.map(|clip| clip.mask().ok_or(())).transpose()
}

fn fill_rule(even_odd: bool) -> FillRule {
    if even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::Winding
    }
}
