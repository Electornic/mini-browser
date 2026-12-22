// Image rasteriser. Both `<img>` and `background-image: url(...)` route
// through here. The source pixels are staged into a tiny-skia tile
// pixmap once, then a `Pattern` shader handles the scaling / rotation /
// sprite slicing natively. Two shapes are emitted depending on the
// `ImageCommand` payload:
//   - stretch: fill the box from the full source, scaled to the dest
//   - sprite: render at native size with the source origin shifted by
//     (source_x, source_y) so the box reveals only that slice

use tiny_skia::{
    FilterQuality, Paint, Pattern, Pixmap, Rect as TsRect, SpreadMode, Transform as TsTransform,
};

use super::super::{Affine, CanvasCommand, ImageCommand};
use super::shapes::affine_to_ts;

pub(super) fn draw_image(pixmap: &mut Pixmap, image: &ImageCommand, transform: Affine) {
    if image.source_width == 0 || image.source_height == 0 {
        return;
    }
    if image.width <= 0.0 || image.height <= 0.0 {
        return;
    }
    // `opacity: 0` (a lazy loader's picture before its `load`): nothing.
    if image.opacity <= 0.0 {
        return;
    }
    if image.pixels.len() < image.source_width * image.source_height {
        return;
    }

    // Stage the source pixels into a tiny-skia tile pixmap once, then
    // rely on the Pattern shader to handle scaling + rotation natively.
    // Source pixels arrive as 0xTTRRGGBB — flattened on white, TT = 255 −
    // alpha (`LoadedImage::pixels`, compat round 7 3f) — so the
    // premultiplied colour tiny-skia wants is `RGB − TT`; an opaque pixel
    // (TT = 0) is staged exactly as before. A mask (`tint`) keeps only the
    // alpha and paints the tint colour through it.
    let sw = image.source_width as u32;
    let sh = image.source_height as u32;
    let Some(mut tile) = Pixmap::new(sw, sh) else {
        return;
    };
    {
        let dst = tile.data_mut();
        let tint = image.tint.map(|c| {
            let a = u32::from(c.a);
            [u32::from(c.r), u32::from(c.g), u32::from(c.b), a]
        });
        for (i, &pixel) in image
            .pixels
            .iter()
            .take(image.source_width * image.source_height)
            .enumerate()
        {
            let off = i * 4;
            let clear = pixel >> 24;
            let alpha = 255 - clear;
            if let Some([r, g, b, a]) = tint {
                let alpha = (alpha * a + 127) / 255;
                let premul = |c: u32| ((c * alpha + 127) / 255) as u8;
                dst[off] = premul(r);
                dst[off + 1] = premul(g);
                dst[off + 2] = premul(b);
                dst[off + 3] = alpha as u8;
            } else {
                let premul = |c: u32| c.saturating_sub(clear).min(alpha) as u8;
                dst[off] = premul((pixel >> 16) & 0xFF);
                dst[off + 1] = premul((pixel >> 8) & 0xFF);
                dst[off + 2] = premul(pixel & 0xFF);
                dst[off + 3] = alpha as u8;
            }
        }
    }

    // Pattern transform places the tile on the canvas. There are two
    // shapes we need to render:
    //
    // 1. `<img>` and un-positioned `background-image: url(...)` —
    //    stretch the source pixels to fill the box (scale_x/y derived
    //    from the dest:source ratio).
    // 2. Sprite slice via `background-position: -Npx -Mpx` — render at
    //    the source's native pixel size, with the source origin shifted
    //    by (source_x, source_y) so the box reveals only that slice.
    //
    // Phase 6.G's branching: when either source_x or source_y is
    // non-zero we know the page asked for the sprite shape; otherwise
    // the legacy stretch path runs and existing `<img>` / bg tests
    // continue to assert the same geometry.
    let is_sprite = image.source_x != 0.0 || image.source_y != 0.0;
    let pattern_transform = if let Some(tile) = image.tile {
        // 3. `background-size`: the source scaled to the tile rect, placed
        //    at the tile origin; the box rect below clips it.
        let scale_x = tile.width / image.source_width.max(1) as f32;
        let scale_y = tile.height / image.source_height.max(1) as f32;
        TsTransform::from_scale(scale_x, scale_y).post_translate(tile.x, tile.y)
    } else if is_sprite {
        TsTransform::from_translate(image.x - image.source_x, image.y - image.source_y)
    } else {
        let scale_x = image.width / image.source_width as f32;
        let scale_y = image.height / image.source_height as f32;
        TsTransform::from_scale(scale_x, scale_y).post_translate(image.x, image.y)
    };

    // A mask is an icon drawn at whatever size the page asked: smooth it
    // when scaled (images keep the crisp nearest-neighbour look they had).
    let filter = if image.tint.is_some() {
        FilterQuality::Bilinear
    } else {
        FilterQuality::Nearest
    };
    let spread = if image.repeat && image.tile.is_some() {
        SpreadMode::Repeat
    } else {
        SpreadMode::Pad
    };
    let paint = Paint {
        anti_alias: false,
        shader: Pattern::new(
            tile.as_ref(),
            spread,
            filter,
            image.opacity.min(1.0),
            pattern_transform,
        ),
        ..Default::default()
    };

    let Some(dest) = TsRect::from_xywh(image.x, image.y, image.width, image.height) else {
        return;
    };
    pixmap.fill_rect(dest, &paint, affine_to_ts(transform), None);
}

/// A `<canvas>`'s bitmap stretched to its box: pixel for pixel at its own
/// size, smoothed when scaled (`image-rendering: auto`).
pub(super) fn draw_canvas(pixmap: &mut Pixmap, canvas: &CanvasCommand, transform: Affine) {
    let Some(bitmap) = &canvas.bitmap else {
        return;
    };
    let rect = canvas.rect;
    let Some(dest) = TsRect::from_xywh(rect.x, rect.y, rect.width, rect.height) else {
        return;
    };
    let scale_x = rect.width / bitmap.width() as f32;
    let scale_y = rect.height / bitmap.height() as f32;
    let same_size = scale_x == 1.0 && scale_y == 1.0 && transform.a == 1.0 && transform.d == 1.0;
    let paint = Paint {
        anti_alias: false,
        shader: Pattern::new(
            bitmap.pixmap.as_ref(),
            SpreadMode::Pad,
            if same_size && transform.is_axis_aligned() {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            canvas.opacity.min(1.0),
            TsTransform::from_scale(scale_x, scale_y).post_translate(rect.x, rect.y),
        ),
        ..Default::default()
    };
    pixmap.fill_rect(dest, &paint, affine_to_ts(transform), None);
}
