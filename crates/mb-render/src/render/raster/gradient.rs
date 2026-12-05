// `Gradient` rasteriser. Both `linear-gradient` and `radial-gradient`
// route through tiny-skia's shader API: linear pins start/end to the
// box's main axis; radial uses a unit-circle gradient with
// `gradient_transform = scale(rx, ry).post_translate(cx, cy)` so an
// elliptical falloff matches the box aspect.

use tiny_skia::{
    Color as TsColor, GradientStop, LinearGradient, Paint, Pixmap, Point as TsPoint,
    RadialGradient, Rect as TsRect, SpreadMode, Transform as TsTransform,
};

use super::super::{Affine, GradientCommand, GradientGeometry};
use super::shapes::affine_to_ts;

pub(super) fn fill_gradient(pixmap: &mut Pixmap, gradient: &GradientCommand, transform: Affine) {
    if gradient.stops.len() < 2 {
        return;
    }
    let rect = gradient.rect;
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let Some(dest) = TsRect::from_xywh(rect.x, rect.y, rect.width, rect.height) else {
        return;
    };

    let stops: Vec<GradientStop> = gradient
        .stops
        .iter()
        .map(|s| {
            GradientStop::new(
                s.position,
                TsColor::from_rgba8(s.color.r, s.color.g, s.color.b, s.color.a),
            )
        })
        .collect();

    let shader = match GradientGeometry::of(&gradient.kind, rect) {
        GradientGeometry::Linear { start, end } => LinearGradient::new(
            TsPoint::from_xy(start.0, start.1),
            TsPoint::from_xy(end.0, end.1),
            stops,
            SpreadMode::Pad,
            TsTransform::identity(),
        ),
        GradientGeometry::Radial { center, radii } => {
            // A unit-circle radial at the local origin, scaled by the radii
            // and moved to the centre, is an ellipse aligned to the box.
            let gradient_transform = TsTransform::from_scale(radii.0.max(0.01), radii.1.max(0.01))
                .post_translate(center.0, center.1);
            RadialGradient::new(
                TsPoint::from_xy(0.0, 0.0),
                0.0,
                TsPoint::from_xy(0.0, 0.0),
                1.0,
                stops,
                SpreadMode::Pad,
                gradient_transform,
            )
        }
    };
    let Some(shader) = shader else {
        return;
    };

    let paint = Paint {
        anti_alias: false,
        shader,
        ..Default::default()
    };
    pixmap.fill_rect(dest, &paint, affine_to_ts(transform), None);
}
