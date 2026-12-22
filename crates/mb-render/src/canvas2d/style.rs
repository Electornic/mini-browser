//! Canvas colours and gradients (`fillStyle`, `strokeStyle`).

use std::cell::RefCell;
use std::rc::Rc;

use tiny_skia::{
    GradientStop, LinearGradient, Point, RadialGradient, Shader, SpreadMode, SweepGradient,
    Transform,
};

use super::path::Matrix;
use super::picture::{Ink, Pattern};
use crate::css::{self, Color, Value};

/// What a fill or stroke paints with.
#[derive(Debug, Clone)]
pub enum Paint {
    Color(Color),
    /// Shared with the page's `CanvasGradient`: a stop added after the
    /// style was set counts.
    Gradient(Rc<RefCell<Gradient>>),
    Pattern(Rc<Pattern>),
}

impl Paint {
    /// What it draws with under the context's transform `m`, `alpha`
    /// (`globalAlpha`) applied. `None` paints nothing.
    pub(super) fn ink(&self, alpha: f32, smooth: bool, m: &Matrix) -> Option<Ink<'_>> {
        let mut shader = match self {
            Paint::Color(color) => Shader::SolidColor(to_skia(*color)),
            Paint::Gradient(gradient) => gradient.borrow().shader()?,
            Paint::Pattern(pattern) => return pattern.ink(alpha, smooth, m),
        };
        if alpha < 1.0 {
            shader.apply_opacity(alpha);
        }
        shader.transform(m.to_skia());
        Some(Ink {
            shader,
            within: None,
        })
    }

    /// How strongly it paints a colour glyph, whose colours are its own.
    pub(super) fn strength(&self) -> f32 {
        match self {
            Paint::Color(color) => f32::from(color.a) / 255.0,
            _ => 1.0,
        }
    }

    /// Whether filling with it leaves the canvas readable.
    pub(super) fn clean(&self) -> bool {
        !matches!(self, Paint::Pattern(pattern) if !pattern.clean)
    }
}

fn to_skia(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(color.r, color.g, color.b, color.a)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientShape {
    Linear {
        from: (f64, f64),
        to: (f64, f64),
    },
    Radial {
        from: (f64, f64, f64),
        to: (f64, f64, f64),
    },
    /// From `angle` (radians) clockwise around the centre.
    Conic {
        angle: f64,
        center: (f64, f64),
    },
}

#[derive(Debug, Clone)]
pub struct Gradient {
    shape: GradientShape,
    /// In offset order; equal offsets in the order they were added.
    stops: Vec<(f32, Color)>,
}

impl Gradient {
    pub fn new(shape: GradientShape) -> Self {
        Self {
            shape,
            stops: Vec::new(),
        }
    }

    pub fn add_stop(&mut self, offset: f32, color: Color) {
        let at = self.stops.partition_point(|(o, _)| *o <= offset);
        self.stops.insert(at, (offset, color));
    }

    fn shader(&self) -> Option<Shader<'static>> {
        let stops: Vec<GradientStop> = self
            .stops
            .iter()
            .map(|&(offset, color)| GradientStop::new(offset, to_skia(color)))
            .collect();
        let point = |x: f64, y: f64| Point::from_xy(x as f32, y as f32);
        match self.shape {
            GradientShape::Linear { from, to } => {
                // HTML: a line of no length paints nothing.
                if from == to {
                    return None;
                }
                LinearGradient::new(
                    point(from.0, from.1),
                    point(to.0, to.1),
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                )
            }
            GradientShape::Radial { from, to } => {
                if from == to {
                    return None;
                }
                RadialGradient::new(
                    point(from.0, from.1),
                    from.2 as f32,
                    point(to.0, to.1),
                    to.2 as f32,
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                )
            }
            GradientShape::Conic { angle, center } => {
                let degrees = angle.to_degrees().rem_euclid(360.0) as f32;
                SweepGradient::new(
                    point(center.0, center.1),
                    0.0,
                    360.0,
                    stops,
                    SpreadMode::Pad,
                    Transform::from_rotate_at(degrees, center.0 as f32, center.1 as f32),
                )
            }
        }
    }
}

/// A canvas colour as CSS reads it. `None` when it isn't one — the setter
/// then keeps what it had. `currentcolor` is black here (a gradient stop has
/// no element; the caller looks up a style's).
pub fn parse_color(text: &str) -> Option<Color> {
    let text = text.trim();
    // One value, not a way to write more declarations.
    if text.is_empty() || text.contains([';', '!', '{', '}']) {
        return None;
    }
    if text.eq_ignore_ascii_case("currentcolor") {
        return Some(Color::BLACK);
    }
    match css::parse_inline_style(&format!("color: {text}")).as_slice() {
        [declaration] => match declaration.value {
            Value::Color(color) => Some(color),
            _ => None,
        },
        _ => None,
    }
}

/// HTML's "serialization of a color" as `fillStyle` reads back: `#rrggbb`
/// when opaque, else `rgba(…)` with the shortest alpha that gives the same
/// byte.
pub fn serialize_color(color: Color) -> String {
    let Color { r, g, b, a } = color;
    if a == 255 {
        return format!("#{r:02x}{g:02x}{b:02x}");
    }
    let alpha = f64::from(a) / 255.0;
    let short = (alpha * 100.0).round() / 100.0;
    let alpha = if (short * 255.0).round() == f64::from(a) {
        short
    } else {
        (alpha * 1000.0).round() / 1000.0
    };
    format!("rgba({r}, {g}, {b}, {alpha})")
}
