// Inline `<svg>` (compat round 7 3e). The style pass serialized the
// `<svg>` subtree; here it goes through the same resvg path as
// `<img src=*.svg>` (`mb_dom::resource::rasterize_svg_markup`) at the
// device-pixel size the box covers, and the result is drawn like an image —
// with its alpha, unlike `<img>`'s opaque pixels.
//
// Parsing and rendering an SVG costs far more than drawing its pixels, so
// rasters are cached per thread, keyed by the document's hash, the CSS size
// it was laid out at and the pixel size it was drawn at: a scroll or a
// repaint of the same page reuses them, a resize or zoom adds new ones.
// Failed documents are cached too (as nothing), so a bad one isn't parsed
// every frame. The cache drops its oldest entries past a byte budget.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use tiny_skia::{
    FilterQuality, IntSize, Paint, Pattern, Pixmap, Rect as TsRect, SpreadMode,
    Transform as TsTransform,
};

use super::super::{Affine, SvgCommand};
use super::shapes::affine_to_ts;

/// Pixel bytes the cache may hold (RGBA, 4 bytes a pixel).
const CACHE_BUDGET_BYTES: usize = 64 << 20;

type Key = (u64, u32, u32, u32, u32);

#[derive(Default)]
struct RasterCache {
    entries: HashMap<Key, Option<Rc<Pixmap>>>,
    order: VecDeque<Key>,
    bytes: usize,
}

impl RasterCache {
    fn get_or_render(
        &mut self,
        key: Key,
        render: impl FnOnce() -> Option<Pixmap>,
    ) -> Option<Rc<Pixmap>> {
        if let Some(hit) = self.entries.get(&key) {
            return hit.clone();
        }
        let raster = render().map(Rc::new);
        let size = raster.as_ref().map_or(0, |p| p.data().len());
        self.bytes += size;
        self.entries.insert(key, raster.clone());
        self.order.push_back(key);
        while self.bytes > CACHE_BUDGET_BYTES && self.order.len() > 1 {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(Some(pixmap)) = self.entries.remove(&old) {
                self.bytes -= pixmap.data().len();
            }
        }
        raster
    }
}

thread_local! {
    static CACHE: RefCell<RasterCache> = RefCell::new(RasterCache::default());
}

/// How many rasters the cache made on this thread — tests check a redraw
/// reuses them.
#[cfg(test)]
pub(crate) fn renders_so_far() -> usize {
    CACHE.with(|cache| cache.borrow().order.len())
}

pub(super) fn draw_svg(pixmap: &mut Pixmap, svg: &SvgCommand, transform: Affine) {
    let rect = svg.rect;
    if !(rect.width > 0.0 && rect.height > 0.0) || !(svg.css_width > 0.0 && svg.css_height > 0.0) {
        return;
    }
    // The device size of the box: its rect through the matrix's scale.
    let scale_x = (transform.a * transform.a + transform.b * transform.b).sqrt();
    let scale_y = (transform.c * transform.c + transform.d * transform.d).sqrt();
    let side = |v: f32| {
        let v = v.round();
        (v.is_finite() && v >= 1.0).then(|| v.min(u32::MAX as f32) as u32)
    };
    let (Some(width), Some(height)) = (side(rect.width * scale_x), side(rect.height * scale_y))
    else {
        return;
    };
    let key = (
        svg.source.hash,
        svg.css_width.to_bits(),
        svg.css_height.to_bits(),
        width,
        height,
    );
    let raster = CACHE.with(|cache| {
        cache.borrow_mut().get_or_render(key, || {
            let markup = svg.source.markup(svg.css_width, svg.css_height);
            let raster = mb_dom::resource::rasterize_svg_markup(&markup, width, height).ok()?;
            Pixmap::from_vec(raster.rgba, IntSize::from_wh(raster.width, raster.height)?)
        })
    });
    let Some(raster) = raster else {
        return;
    };
    // The raster may be smaller than asked (capped side): stretch it over
    // the rect, mirrored when a negative scale was baked into the rect.
    let mut sx = rect.width / raster.width() as f32;
    let mut sy = rect.height / raster.height() as f32;
    let mut tx = rect.x;
    let mut ty = rect.y;
    if svg.flip_x {
        sx = -sx;
        tx += rect.width;
    }
    if svg.flip_y {
        sy = -sy;
        ty += rect.height;
    }
    let pattern_transform = TsTransform::from_scale(sx, sy).post_translate(tx, ty);
    // Drawn 1:1 at an integer offset the nearest sample is exact; anything
    // else is resampled.
    let exact = transform.is_axis_aligned()
        && (raster.width() as f32 - rect.width * scale_x).abs() < 0.5
        && (raster.height() as f32 - rect.height * scale_y).abs() < 0.5;
    let quality = if exact {
        FilterQuality::Nearest
    } else {
        FilterQuality::Bilinear
    };
    let paint = Paint {
        anti_alias: false,
        shader: Pattern::new(
            Pixmap::as_ref(&raster),
            SpreadMode::Pad,
            quality,
            svg.opacity,
            pattern_transform,
        ),
        ..Default::default()
    };
    let Some(dest) = TsRect::from_xywh(rect.x, rect.y, rect.width, rect.height) else {
        return;
    };
    pixmap.fill_rect(dest, &paint, affine_to_ts(transform), None);
}
