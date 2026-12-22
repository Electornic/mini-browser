//! Shadows: a shape's coverage, moved, blurred and tinted, under the shape.

use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

use super::Canvas2d;
use super::paint::Target;
use super::path::{Area, CanvasPath, Matrix, joined};
use super::picture::Piece;
use crate::css::Color;

/// `shadowColor`, `shadowBlur`, `shadowOffsetX` / `Y`. The offset and blur are
/// canvas pixels, whatever the transform.
#[derive(Debug, Clone, Copy)]
pub struct Shadow {
    pub color: Color,
    pub blur: f64,
    pub offset: (f64, f64),
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            color: Color {
                a: 0,
                ..Color::BLACK
            },
            blur: 0.0,
            offset: (0.0, 0.0),
        }
    }
}

/// The widest blur drawn (Skia's own bound).
const MAX_SIGMA: f64 = 532.0;

impl Shadow {
    fn shows(&self) -> bool {
        self.color.a > 0 && (self.blur > 0.0 || self.offset != (0.0, 0.0))
    }

    /// HTML: half of `shadowBlur`.
    fn sigma(&self) -> f64 {
        (self.blur / 2.0).min(MAX_SIGMA)
    }

    /// The part of the plane whose shapes darken `canvas`; `None` when
    /// nothing casts one.
    pub(super) fn source(&self, canvas: &Area) -> Option<Area> {
        let (x, y) = self.offset;
        self.shows().then(|| {
            let Area { low, high } = canvas.grown(self.sigma() * 3.0);
            Area {
                low: (low.0 - x, low.1 - y),
                high: (high.0 - x, high.1 - y),
            }
        })
    }
}

impl Canvas2d {
    /// Draw the shadow `pieces` cast together.
    pub(super) fn cast_shadow(&mut self, pieces: &[Piece<'_>]) {
        let shadow = self.state.shadow;
        // Under `copy` the shape replaces it.
        if !shadow.shows() || self.state.op.replaces_all() {
            return;
        }
        let inked = || {
            let inks = pieces.iter().map(|piece| (piece, piece.ink.as_ref()));
            inks.filter_map(|(piece, ink)| Some((piece, ink?)))
        };
        let Some(bounds) = inked()
            .filter_map(|(piece, _)| piece.path.bounds())
            .reduce(joined)
        else {
            return;
        };
        // A wide blur is worked out on fewer pixels: 4 or more to a sigma is
        // as smooth, and the cost stays that of the canvas.
        let sigma = shadow.sigma();
        let shrink = (sigma / 4.0).floor().max(1.0);
        let spread = (sigma * 3.0).ceil() + shrink;
        // The part of the moved shape that can darken the canvas, and the
        // room its blur takes.
        let span = |low: f64, high: f64, by: f64, size: u32| {
            let low = (low + by).max(-spread);
            let high = (high + by).min(f64::from(size) + spread);
            (low < high).then(|| {
                let from = (low - spread).floor();
                (from, ((high + spread - from) / shrink).ceil() as u32 + 1)
            })
        };
        let (Some((left, width)), Some((top, height))) = (
            span(bounds[0], bounds[2], shadow.offset.0, self.width),
            span(bounds[1], bounds[3], shadow.offset.1, self.height),
        ) else {
            return;
        };
        let Some(mut layer) = Pixmap::new(width, height) else {
            return;
        };
        let small = 1.0 / shrink;
        let onto = Matrix([
            small,
            0.0,
            0.0,
            small,
            (shadow.offset.0 - left) * small,
            (shadow.offset.1 - top) * small,
        ]);
        for (piece, ink) in inked() {
            let mut moved = CanvasPath::default();
            moved.add(&piece.path, &onto);
            if let Some(outline) = moved.fitted(width, height).to_skia() {
                Target::plain(&mut layer).fill(&outline, piece.rule, &ink.through(&onto));
            }
        }
        soften(&mut layer, sigma * small, shadow.color);
        let paint = |blend_mode| PixmapPaint {
            opacity: 1.0,
            blend_mode,
            quality: if shrink > 1.0 {
                FilterQuality::Bilinear
            } else {
                FilterQuality::Nearest
            },
        };
        let place = Transform::from_row(
            shrink as f32,
            0.0,
            0.0,
            shrink as f32,
            left as f32,
            top as f32,
        );
        self.composite(1, |target| {
            let paint = paint(target.blend);
            target
                .pixmap
                .draw_pixmap(0, 0, layer.as_ref(), &paint, place, target.clip);
        });
    }
}

/// Blur `layer`'s alpha and colour it.
fn soften(layer: &mut Pixmap, sigma: f64, color: Color) {
    let (width, height) = (layer.width() as usize, layer.height() as usize);
    // 8 more bits than a pixel has: a wide blur's steps would show.
    let mut alpha: Vec<u16> = layer
        .pixels()
        .iter()
        .map(|p| u16::from(p.alpha()) << 8)
        .collect();
    // Three boxes are a Gaussian within 3% (Filter Effects §feGaussianBlur).
    let size = (sigma * 3.0 * std::f64::consts::TAU.sqrt() / 4.0 + 0.5).floor() as usize;
    if size > 1 {
        // (cells before, cells after) of each pass: an even box is off by
        // half, so two lean each way and the third is one longer.
        let half = size / 2;
        let boxes = if size % 2 == 1 {
            [(half, half); 3]
        } else {
            [(half, half - 1), (half - 1, half), (half, half)]
        };
        let mut line = vec![0; width.max(height)];
        for reach in boxes {
            for row in alpha.chunks_exact_mut(width) {
                line[..width].copy_from_slice(row);
                average(&line[..width], reach, |x, v| row[x] = v);
            }
        }
        // Down the columns, a row of running sums at a time.
        for reach in boxes {
            alpha = average_rows(&alpha, width, height, reach);
        }
    }
    let [r, g, b, a] = [color.r, color.g, color.b, color.a].map(u32::from);
    for (pixel, alpha) in layer
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(alpha)
    {
        // 0..=255·256, by the colour's own alpha.
        let alpha = u32::from(alpha) * a;
        let full = 255 * 256;
        let part = |c: u32| ((u64::from(alpha) * u64::from(c) / 255 + full / 2) / full) as u8;
        *pixel = [part(r), part(g), part(b), part(255)];
    }
}

/// `line` averaged over `before` cells before each and `after` after it;
/// nothing past the ends.
fn average(line: &[u16], (before, after): (usize, usize), mut out: impl FnMut(usize, u16)) {
    let size = (before + after + 1) as u32;
    let mut sum: u32 = line.iter().take(after).map(|&v| u32::from(v)).sum();
    for x in 0..line.len() {
        sum += line.get(x + after).map_or(0, |&v| u32::from(v));
        out(x, ((sum + size / 2) / size) as u16);
        if x >= before {
            sum -= u32::from(line[x - before]);
        }
    }
}

/// [`average`] of every column.
fn average_rows(
    cells: &[u16],
    width: usize,
    height: usize,
    (before, after): (usize, usize),
) -> Vec<u16> {
    let size = (before + after + 1) as u32;
    let row = |y: usize| &cells[y * width..][..width];
    let mut sums = vec![0_u32; width];
    let add = |sums: &mut [u32], y: usize| {
        for (sum, &v) in sums.iter_mut().zip(row(y)) {
            *sum += u32::from(v);
        }
    };
    for y in 0..after.min(height) {
        add(&mut sums, y);
    }
    let mut out = Vec::with_capacity(cells.len());
    for y in 0..height {
        if y + after < height {
            add(&mut sums, y + after);
        }
        out.extend(sums.iter().map(|sum| ((sum + size / 2) / size) as u16));
        if y >= before {
            for (sum, &v) in sums.iter_mut().zip(row(y - before)) {
                *sum -= u32::from(v);
            }
        }
    }
    out
}
