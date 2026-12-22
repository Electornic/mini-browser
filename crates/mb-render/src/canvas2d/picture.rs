//! `drawImage`, `createPattern` and `putImageData`: pixels from elsewhere.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use tiny_skia::{FillRule, FilterQuality, Path, Pixmap, PixmapRef, Shader, SpreadMode};

use super::path::{CanvasPath, Matrix};
use super::{Canvas2d, CanvasBitmap, MAX_PATTERN_PIXELS};

/// A rectangle as canvas calls give one: x, y, width, height.
pub type Rect4 = [f64; 4];

/// What `drawImage` / `createPattern` take their pixels from.
#[derive(Debug, Clone)]
pub struct Source {
    pixels: SourcePixels,
    /// The size source rectangles are in (an `<img>`'s natural size, which
    /// its raster may not have).
    size: (f64, f64),
    /// Whether the page may read these pixels: drawing one that isn't taints
    /// the canvas.
    clean: bool,
}

#[derive(Debug, Clone)]
enum SourcePixels {
    /// A decoded picture (`LoadedImage::pixels`).
    Picture {
        pixels: Arc<Vec<u32>>,
        width: u32,
        height: u32,
    },
    Canvas(Arc<CanvasBitmap>),
}

impl Source {
    /// `pixels` as [`crate::resource::LoadedImage`] has them. `None` when it
    /// has no area.
    pub fn picture(
        pixels: Arc<Vec<u32>>,
        (width, height): (usize, usize),
        size: (f64, f64),
        clean: bool,
    ) -> Option<Self> {
        let raster = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
        let whole = width > 0 && height > 0 && pixels.len() >= width * height;
        (whole && size.0 > 0.0 && size.1 > 0.0).then_some(Self {
            pixels: SourcePixels::Picture {
                pixels,
                width: raster.0,
                height: raster.1,
            },
            size,
            clean,
        })
    }

    /// `width` × `height` clear pixels: a canvas nothing was drawn on.
    pub fn clear(width: u32, height: u32) -> Option<Self> {
        let clear = crate::resource::pack_pixel(0, 0, 0, 0);
        let size = (f64::from(width), f64::from(height));
        Self::picture(Arc::new(vec![clear]), (1, 1), size, true)
    }

    pub(super) fn canvas(bitmap: Arc<CanvasBitmap>, clean: bool) -> Self {
        Self {
            size: (f64::from(bitmap.width()), f64::from(bitmap.height())),
            pixels: SourcePixels::Canvas(bitmap),
            clean,
        }
    }

    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    fn raster(&self) -> (u32, u32) {
        match &self.pixels {
            SourcePixels::Picture { width, height, .. } => (*width, *height),
            SourcePixels::Canvas(bitmap) => (bitmap.width(), bitmap.height()),
        }
    }
}

/// Premultiplied pixels ready for the rasteriser.
#[derive(Debug, Clone)]
enum Staged {
    Own(Rc<Pixmap>),
    Canvas(Arc<CanvasBitmap>),
}

impl Staged {
    fn as_ref(&self) -> PixmapRef<'_> {
        match self {
            Staged::Own(pixmap) => (**pixmap).as_ref(),
            Staged::Canvas(bitmap) => bitmap.pixmap.as_ref(),
        }
    }

    fn address(&self) -> usize {
        match self {
            Staged::Own(pixmap) => Rc::as_ptr(pixmap) as usize,
            Staged::Canvas(bitmap) => Arc::as_ptr(bitmap) as usize,
        }
    }
}

/// The part of a source a call shows, halved until it is drawn at more than
/// half its size (bilinear sampling skips pixels below that).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cut {
    /// Raster pixels: left, top, width, height.
    area: [u32; 4],
    halvings: (u32, u32),
}

/// The most staged pixels kept between calls (64 MB).
const STAGED_PIXELS: usize = 16 * 1024 * 1024;

/// Pictures staged by earlier calls: a page draws the same sprite sheet many
/// times a frame.
#[derive(Debug, Default)]
pub(super) struct StagedPictures {
    /// The longest unused first.
    entries: VecDeque<(Arc<Vec<u32>>, Cut, Rc<Pixmap>)>,
    pixels: usize,
}

impl StagedPictures {
    fn stage(&mut self, source: &Source, cut: Cut) -> Option<Staged> {
        let (width, height) = source.raster();
        let whole = Cut {
            area: [0, 0, width, height],
            halvings: (0, 0),
        };
        match &source.pixels {
            SourcePixels::Canvas(bitmap) if cut == whole => Some(Staged::Canvas(bitmap.clone())),
            SourcePixels::Canvas(bitmap) => {
                cut_out(bitmap.pixmap.as_ref(), cut).map(|cut| Staged::Own(Rc::new(cut)))
            }
            SourcePixels::Picture { pixels, .. } => {
                let found = self
                    .entries
                    .iter()
                    .position(|(of, at, _)| *at == cut && Arc::ptr_eq(of, pixels));
                if let Some(entry) = found.and_then(|at| self.entries.remove(at)) {
                    let pixmap = entry.2.clone();
                    self.entries.push_back(entry);
                    return Some(Staged::Own(pixmap));
                }
                let pixmap = Rc::new(if cut == whole {
                    premultiplied(pixels, width, height)?
                } else {
                    let Staged::Own(all) = self.stage(source, whole)? else {
                        return None;
                    };
                    cut_out((*all).as_ref(), cut)?
                });
                self.keep(pixels.clone(), cut, pixmap.clone());
                Some(Staged::Own(pixmap))
            }
        }
    }

    fn keep(&mut self, of: Arc<Vec<u32>>, cut: Cut, pixmap: Rc<Pixmap>) {
        let count = |pixmap: &Pixmap| pixmap.width() as usize * pixmap.height() as usize;
        self.pixels += count(&pixmap);
        self.entries.push_back((of, cut, pixmap));
        while self.pixels > STAGED_PIXELS {
            let Some((_, _, old)) = self.entries.pop_front() else {
                break;
            };
            self.pixels -= count(&old);
        }
    }
}

/// `0xTTRRGGBB` (flattened on white, TT = 255 − alpha) as premultiplied RGBA
/// — what `raster::image` stages.
fn premultiplied(pixels: &[u32], width: u32, height: u32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    for (out, &pixel) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixels)
    {
        let clear = pixel >> 24;
        let alpha = 255 - clear;
        let plain = |shift: u32| ((pixel >> shift) & 0xFF).saturating_sub(clear).min(alpha) as u8;
        *out = [plain(16), plain(8), plain(0), alpha as u8];
    }
    Some(pixmap)
}

/// `cut` of `source`: each pixel the average of the block it stands for.
fn cut_out(source: PixmapRef<'_>, cut: Cut) -> Option<Pixmap> {
    let [left, top, width, height] = cut.area.map(|v| v as usize);
    let (block_x, block_y) = (1_usize << cut.halvings.0, 1_usize << cut.halvings.1);
    let mut out = Pixmap::new(
        width.div_ceil(block_x) as u32,
        height.div_ceil(block_y) as u32,
    )?;
    let stride = source.width() as usize * 4;
    let row = |y: usize| &source.data()[(top + y) * stride + left * 4..][..width * 4];
    let out_stride = out.width() as usize * 4;
    let mut sums = vec![[0_u64; 4]; out.width() as usize];
    for (y, out_row) in out.data_mut().chunks_exact_mut(out_stride).enumerate() {
        let from = y * block_y;
        let to = (from + block_y).min(height);
        if block_x == 1 && block_y == 1 {
            out_row.copy_from_slice(row(from));
            continue;
        }
        sums.fill([0; 4]);
        for y in from..to {
            for (block, sum) in row(y).chunks(block_x * 4).zip(&mut sums) {
                for pixel in block.as_chunks::<4>().0 {
                    for (sum, &c) in sum.iter_mut().zip(pixel) {
                        *sum += u64::from(c);
                    }
                }
            }
        }
        for (x, (pixel, sum)) in out_row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&sums)
            .enumerate()
        {
            let across = (width - x * block_x).min(block_x);
            let count = (across * (to - from)) as u64;
            *pixel = sum.map(|c| ((c + count / 2) / count) as u8);
        }
    }
    Some(out)
}

/// A picture placed on a canvas: `drawImage` after its arguments.
pub(super) struct Placed {
    staged: Staged,
    /// Staged pixels → user space.
    matrix: Matrix,
    /// Where it is drawn, in user space.
    area: Rect4,
    clean: bool,
}

/// `rect` with its size made positive (the picture isn't mirrored: HTML).
fn upright([x, y, w, h]: Rect4) -> Rect4 {
    [x + w.min(0.0), y + h.min(0.0), w.abs(), h.abs()]
}

/// Work out `drawImage(source, from…, to…)` for a canvas whose transform is
/// `m`. `None` draws nothing.
pub(super) fn place(
    pictures: &mut StagedPictures,
    source: &Source,
    from: Rect4,
    to: Rect4,
    m: &Matrix,
    smooth: bool,
) -> Option<Placed> {
    let (raster_w, raster_h) = source.raster();
    // The source rectangle in raster pixels.
    let [x, y, w, h] = upright(from);
    let unit = (
        f64::from(raster_w) / source.size.0,
        f64::from(raster_h) / source.size.1,
    );
    let from = [x * unit.0, y * unit.1, w * unit.0, h * unit.1];
    let to = upright(to);
    let positive = |r: &Rect4| r[2] > 0.0 && r[3] > 0.0;
    if !positive(&from) || !positive(&to) {
        return None;
    }
    // Raster pixels → user space.
    let scale = (to[2] / from[2], to[3] / from[3]);
    let place = Matrix([
        scale.0,
        0.0,
        0.0,
        scale.1,
        to[0] - from[0] * scale.0,
        to[1] - from[1] * scale.1,
    ]);
    // Only what the source has: the rest of the destination stays as it is.
    let left = from[0].max(0.0);
    let top = from[1].max(0.0);
    let right = (from[0] + from[2]).min(f64::from(raster_w));
    let bottom = (from[1] + from[3]).min(f64::from(raster_h));
    if left >= right || top >= bottom {
        return None;
    }
    let (x, y) = place.apply((left, top));
    let area = [x, y, (right - left) * scale.0, (bottom - top) * scale.1];
    // Neighbours outside the source rectangle don't bleed into its edge.
    let whole_px = [left.floor(), top.floor()].map(|v| v as u32);
    let span = |from: u32, to: f64| (to.ceil() as u32).saturating_sub(from).max(1);
    let [a, b, c, d, ..] = m.0;
    let halve = |on_canvas: f64, size: u32| {
        if !smooth || !on_canvas.is_finite() {
            return 0;
        }
        let mut halvings = 0;
        while on_canvas * f64::from(2_u32 << halvings) <= 1.0 && size >> halvings > 1 {
            halvings += 1;
        }
        halvings
    };
    let size = (span(whole_px[0], right), span(whole_px[1], bottom));
    let cut = Cut {
        area: [whole_px[0], whole_px[1], size.0, size.1],
        halvings: (
            halve(a.hypot(b) * scale.0, size.0),
            halve(c.hypot(d) * scale.1, size.1),
        ),
    };
    let matrix = place.then(Matrix([
        f64::from(1_u32 << cut.halvings.0),
        0.0,
        0.0,
        f64::from(1_u32 << cut.halvings.1),
        f64::from(cut.area[0]),
        f64::from(cut.area[1]),
    ]));
    Some(Placed {
        staged: pictures.stage(source, cut)?,
        matrix,
        area,
        clean: source.clean,
    })
}

fn quality(smooth: bool) -> FilterQuality {
    if smooth {
        FilterQuality::Bilinear
    } else {
        FilterQuality::Nearest
    }
}

/// A `CanvasPattern`: the pixels its source had when it was made.
#[derive(Debug)]
pub struct Pattern {
    staged: Staged,
    /// Staged pixels → the pattern's own units.
    unit: (f64, f64),
    size: (f64, f64),
    repeat: (bool, bool),
    /// `setTransform`.
    pub matrix: Cell<Matrix>,
    pub(super) clean: bool,
    held: Rc<RefCell<PatternPixels>>,
}

/// The pixels a document's patterns hold, each bitmap once however many
/// share it.
#[derive(Debug, Default)]
pub(super) struct PatternPixels {
    /// By address (a bitmap that is held doesn't move): pixels, patterns.
    bitmaps: HashMap<usize, (u64, usize)>,
    pixels: u64,
}

impl PatternPixels {
    /// `false`, holding nothing, when there is no room.
    fn hold(&mut self, staged: &Staged) -> bool {
        let pixmap = staged.as_ref();
        let size = u64::from(pixmap.width()) * u64::from(pixmap.height());
        let held = self.bitmaps.entry(staged.address()).or_insert((size, 0));
        if held.1 == 0 {
            if self.pixels + size > MAX_PATTERN_PIXELS {
                self.bitmaps.remove(&staged.address());
                return false;
            }
            self.pixels += size;
        }
        held.1 += 1;
        true
    }

    fn release(&mut self, staged: &Staged) {
        if let Some(held) = self.bitmaps.get_mut(&staged.address()) {
            held.1 -= 1;
            if held.1 == 0 {
                self.pixels -= held.0;
                self.bitmaps.remove(&staged.address());
            }
        }
    }
}

impl Drop for Pattern {
    fn drop(&mut self) {
        self.held.borrow_mut().release(&self.staged);
    }
}

/// What a fill draws with: a shader in canvas pixels, and the only part of
/// the plane it reaches (a pattern that doesn't repeat both ways).
pub(super) struct Ink<'a> {
    pub(super) shader: Shader<'a>,
    pub(super) within: Option<Band>,
}

impl<'a> Ink<'a> {
    /// The same ink on pixels `onto` takes the canvas's to.
    pub(super) fn through(&self, onto: &Matrix) -> Self {
        let mut shader = self.shader.clone();
        shader.transform(onto.to_skia());
        let within = self.within.map(|band| Band {
            matrix: onto.then(band.matrix),
            ..band
        });
        Ink { shader, within }
    }
}

/// A path in canvas pixels and what fills it (`None`: nothing, which still
/// clears under `copy` and the like).
pub(super) struct Piece<'a> {
    pub(super) path: Cow<'a, CanvasPath>,
    pub(super) rule: FillRule,
    pub(super) ink: Option<Ink<'a>>,
}

/// Where a pattern is: one tile, or a row or column of them without end.
/// Kept as that — how much of it is in sight depends on the pixels it is
/// drawn on (a shadow's are not the canvas's).
#[derive(Debug, Clone, Copy)]
pub(super) struct Band {
    /// Pattern units → pixels.
    matrix: Matrix,
    size: (f64, f64),
    repeat: (bool, bool),
}

impl Band {
    /// Its part of `width` × `height` pixels.
    pub(super) fn outline(&self, width: u32, height: u32) -> Option<Path> {
        let inverse = self.matrix.inverse()?;
        // Along an axis it repeats on, as far as the pixels reach.
        let (w, h) = (f64::from(width), f64::from(height));
        let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|p| inverse.apply(p));
        let reach = |along: fn(&(f64, f64)) -> f64, repeats: bool, size: f64| {
            if !repeats {
                return (0.0, size);
            }
            let ends = corners.iter().map(along);
            let low = ends.clone().fold(f64::INFINITY, f64::min);
            (low, ends.fold(f64::NEG_INFINITY, f64::max) - low)
        };
        let (x, w) = reach(|p| p.0, self.repeat.0, self.size.0);
        let (y, h) = reach(|p| p.1, self.repeat.1, self.size.1);
        let mut band = CanvasPath::default();
        band.rect(&self.matrix, (x, y), (w, h));
        band.fitted(width, height).to_skia()
    }
}

impl Pattern {
    pub(super) fn new(
        pictures: &mut StagedPictures,
        source: &Source,
        repeat: (bool, bool),
        held: &Rc<RefCell<PatternPixels>>,
    ) -> Option<Self> {
        let (width, height) = source.raster();
        let cut = Cut {
            area: [0, 0, width, height],
            halvings: (0, 0),
        };
        let staged = pictures.stage(source, cut)?;
        if !held.borrow_mut().hold(&staged) {
            return None;
        }
        Some(Self {
            staged,
            unit: (
                source.size.0 / f64::from(width),
                source.size.1 / f64::from(height),
            ),
            size: source.size,
            repeat,
            matrix: Cell::new(Matrix::IDENTITY),
            clean: source.clean,
            held: held.clone(),
        })
    }

    /// `None` paints nothing.
    pub(super) fn ink(&self, alpha: f32, smooth: bool, m: &Matrix) -> Option<Ink<'_>> {
        let m = m.then(self.matrix.get());
        m.inverse()?;
        let within = (self.repeat != (true, true)).then_some(Band {
            matrix: m,
            size: self.size,
            repeat: self.repeat,
        });
        let matrix = m.then(Matrix([self.unit.0, 0.0, 0.0, self.unit.1, 0.0, 0.0]));
        let spread = if self.repeat == (false, false) {
            SpreadMode::Pad
        } else {
            SpreadMode::Repeat
        };
        Some(Ink {
            shader: tiny_skia::Pattern::new(
                self.staged.as_ref(),
                spread,
                quality(smooth),
                alpha,
                matrix.to_skia(),
            ),
            within,
        })
    }
}

impl Canvas2d {
    pub(super) fn draw_placed(&mut self, placed: &Placed) {
        if self.state.matrix.inverse().is_none() {
            return;
        }
        self.clean &= placed.clean;
        let piece = self.piece(placed, self.state.alpha);
        self.fill_with(&[piece]);
    }

    /// `placed` as a rectangle filled with the picture.
    pub(super) fn piece<'a>(&self, placed: &'a Placed, alpha: f32) -> Piece<'a> {
        let m = self.state.matrix;
        let mut area = CanvasPath::default();
        let [x, y, w, h] = placed.area;
        area.rect(&m, (x, y), (w, h));
        let shader = tiny_skia::Pattern::new(
            placed.staged.as_ref(),
            SpreadMode::Pad,
            quality(self.state.smooth),
            alpha,
            m.then(placed.matrix).to_skia(),
        );
        Piece {
            path: Cow::Owned(area),
            rule: FillRule::Winding,
            ink: Some(Ink {
                shader,
                within: None,
            }),
        }
    }

    /// `putImageData`: RGBA bytes, not premultiplied, `width` a row, with
    /// their top left at `at`; only `dirty` of them (x, y, width, height in
    /// the data). Straight onto the bitmap: no clip, alpha or compositing.
    pub fn put_pixels(&mut self, data: &[u8], width: usize, at: (i32, i32), dirty: [i32; 4]) {
        let at = (i64::from(at.0), i64::from(at.1));
        let dirty = dirty.map(i64::from);
        if width == 0 {
            return;
        }
        let height = data.len() / 4 / width;
        let (canvas_w, canvas_h) = (i64::from(self.width), i64::from(self.height));
        let opaque = self.opaque;
        // The span of the data along one axis that is dirty and lands on the
        // canvas.
        let span = |from: i64, len: i64, size: usize, at: i64, limit: i64| {
            let (from, to) = (from.min(from + len), from.max(from + len));
            let from = from.max(0).max(-at);
            let to = to.min(size as i64).min(limit - at);
            (from < to).then_some(from..to)
        };
        let (Some(xs), Some(ys)) = (
            span(dirty[0], dirty[2], width, at.0, canvas_w),
            span(dirty[1], dirty[3], height, at.1, canvas_h),
        ) else {
            return;
        };
        let Some(pixmap) = self.pixmap_mut() else {
            return;
        };
        let count = (xs.end - xs.start) as usize;
        for y in ys {
            let from = (y as usize * width + xs.start as usize) * 4;
            let to = ((y + at.1) * canvas_w + xs.start + at.0) as usize * 4;
            let row = &data[from..from + count * 4];
            let out = &mut pixmap.data_mut()[to..to + count * 4];
            for (out, &[r, g, b, a]) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                let alpha = u32::from(a);
                let premul = |c: u8| ((u32::from(c) * alpha + 127) / 255) as u8;
                *out = [
                    premul(r),
                    premul(g),
                    premul(b),
                    if opaque { 255 } else { a },
                ];
            }
        }
    }

    /// The bitmap as a PNG file (`toDataURL`).
    pub fn to_png(&self) -> Option<Vec<u8>> {
        match &self.bitmap {
            Some(bitmap) => bitmap.pixmap.encode_png().ok(),
            None if self.drawable() => Pixmap::new(self.width, self.height)?.encode_png().ok(),
            None => None,
        }
    }

    /// The bitmap as RGB bytes on black — for a format with no transparency.
    pub fn to_rgb(&self) -> Option<Vec<u8>> {
        if !self.drawable() {
            return None;
        }
        Some(match &self.bitmap {
            // Premultiplied is what is left over black.
            Some(bitmap) => bitmap
                .pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[r, g, b, _]| [r, g, b])
                .collect(),
            None => vec![0; self.width as usize * self.height as usize * 3],
        })
    }
}
