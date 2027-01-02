// Image rasteriser. Both `<img>` and `background-image: url(...)` route
// through here. A `Pattern` shader over the picture's own pixels handles the
// scaling / rotation / sprite slicing natively. Two shapes are emitted depending on the
// `ImageCommand` payload:
//   - stretch: fill the box from the full source, scaled to the dest
//   - sprite: render at native size with the source origin shifted by
//     (source_x, source_y) so the box reveals only that slice

use tiny_skia::{
    FilterQuality, Paint, Pattern, Pixmap, Rect as TsRect, SpreadMode, Transform as TsTransform,
};

use super::super::{Affine, CanvasCommand, ImageCommand};
use super::shapes::affine_to_ts;
use crate::css::Color;
use crate::resource::premultiplied;

pub(super) fn draw_image(pixmap: &mut Pixmap, image: &ImageCommand, transform: Affine) {
    if image.width <= 0.0 || image.height <= 0.0 {
        return;
    }
    // `opacity: 0` (a lazy loader's picture before its `load`): nothing.
    if image.opacity <= 0.0 {
        return;
    }

    // A mask (`tint`) is the tint colour through the picture's alpha.
    let tinted = image.tint.map(|tint| through_alpha(&image.pixels, tint));
    let tile = tinted.as_ref().unwrap_or(&image.pixels);
    let (source_width, source_height) = (tile.width() as f32, tile.height() as f32);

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
        let scale_x = tile.width / source_width;
        let scale_y = tile.height / source_height;
        TsTransform::from_scale(scale_x, scale_y).post_translate(tile.x, tile.y)
    } else if is_sprite {
        TsTransform::from_translate(image.x - image.source_x, image.y - image.source_y)
    } else {
        let scale_x = image.width / source_width;
        let scale_y = image.height / source_height;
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

/// `tint` where `picture` is, as opaque as it is there.
fn through_alpha(picture: &Pixmap, tint: Color) -> Pixmap {
    let mut out = picture.clone();
    for pixel in out.data_mut().as_chunks_mut::<4>().0 {
        let alpha = (u32::from(pixel[3]) * u32::from(tint.a) + 127) / 255;
        *pixel = premultiplied([tint.r, tint.g, tint.b, alpha as u8]);
    }
    out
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
