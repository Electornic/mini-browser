// `<canvas>` for scripts: `getContext('2d')`, `Path2D`, `CanvasGradient`.
// The bitmap, the drawing state and the path live in `mb_render::canvas2d`
// (one `CanvasStore` per document); `boot/canvas_boot.js` has the page's
// side — argument conversion, exceptions, and the values the attributes
// read back. It calls the functions registered here, gathered on one
// object it takes and deletes.
//
// The two sides keep `save()` stacks in step: every setter that is accepted
// is told to both. A write of `width` / `height` (the property,
// `setAttribute`, `removeAttribute` — `element.rs`' hooks see all of them)
// resets the Rust side at once and calls [`reset_context`] for the other.
//
// Paths and gradients are objects of their own (`Path2D` outlives a
// canvas): handles the script side keeps privately, freed with it.
//
// Drawing never touches the document: the frame reads the bitmaps
// (`JsRuntime::fill_canvas_bitmaps`).

use super::util::Text;
use std::cell::RefCell;
use std::rc::Rc;

use base64::{Engine, prelude::BASE64_STANDARD};
use rquickjs::{
    ArrayBuffer, Class, Ctx, Function, JsLifetime, Object, Result,
    class::Trace,
    convert::List,
    prelude::{Func, Opt, Rest},
};

use super::JsRuntime;
use super::computed_style::SharedComputedStyles;
use super::console::{self, ConsoleBuffer};
use super::images::{Drawable, SharedImageLoads};
use super::platform::SharedViewport;
use crate::canvas2d::path::{Arc, CanvasPath, Matrix};
use crate::canvas2d::picture::{Pattern, Source};
use crate::canvas2d::style::{Gradient, GradientShape, Paint, parse_color, serialize_color};
use crate::canvas2d::text::{Font, Spacing};
use crate::canvas2d::{self, CanvasStore, CompositeOp, PaintSlot};
use crate::css::Color;
use crate::dom::{Document, NodeId};
use crate::net;
use crate::render::DisplayCommand;
use crate::state::policy;
use crate::style::font_size_px;
use mb_dom::resource::encode_jpeg;

pub(crate) type SharedCanvases = Rc<RefCell<CanvasStore>>;

/// A `Path2D`'s path.
#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct PathHandle {
    #[qjs(skip_trace)]
    path: RefCell<CanvasPath>,
}

/// A `CanvasGradient`.
#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct GradientHandle {
    #[qjs(skip_trace)]
    gradient: Rc<RefCell<Gradient>>,
}

/// A `CanvasPattern`.
#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct PatternHandle {
    #[qjs(skip_trace)]
    pattern: Rc<Pattern>,
}

fn new_path<'js>(ctx: Ctx<'js>, svg: Option<String>) -> Result<Class<'js, PathHandle>> {
    let path = svg.map(|d| CanvasPath::from_svg(&d)).unwrap_or_default();
    Class::instance(
        ctx,
        PathHandle {
            path: RefCell::new(path),
        },
    )
}

fn copy_path<'js>(ctx: Ctx<'js>, other: Class<'js, PathHandle>) -> Result<Class<'js, PathHandle>> {
    let path = other.borrow().path.clone();
    Class::instance(ctx, PathHandle { path })
}

/// `path.addPath(other, matrix)`.
fn add_path<'js>(path: Class<'js, PathHandle>, other: Class<'js, PathHandle>, matrix: Rest<f64>) {
    let Some(matrix) = matrix_of(&matrix) else {
        return;
    };
    // A copy: `path.addPath(path)`.
    let other = other.borrow().path.borrow().clone();
    path.borrow().path.borrow_mut().add(&other, &matrix);
}

fn new_gradient<'js>(ctx: Ctx<'js>, kind: u32, v: Rest<f64>) -> Result<Class<'js, GradientHandle>> {
    let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
    let shape = match kind {
        0 => GradientShape::Linear {
            from: (at(0), at(1)),
            to: (at(2), at(3)),
        },
        1 => GradientShape::Radial {
            from: (at(0), at(1), at(2)),
            to: (at(3), at(4), at(5)),
        },
        _ => GradientShape::Conic {
            angle: at(0),
            center: (at(1), at(2)),
        },
    };
    Class::instance(
        ctx,
        GradientHandle {
            gradient: Rc::new(RefCell::new(Gradient::new(shape))),
        },
    )
}

fn matrix_of(v: &[f64]) -> Option<Matrix> {
    <[f64; 6]>::try_from(v).ok().map(Matrix)
}

/// One path-building call. `op` numbers are `canvas_boot.js`' `PATH_*`.
fn build_path(path: &mut CanvasPath, m: &Matrix, op: u32, v: &[f64]) {
    let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
    let point = |i: usize| (at(i), at(i + 1));
    match op {
        0 => path.close(),
        1 => path.move_to(m, point(0)),
        2 => path.line_to(m, point(0)),
        3 => path.quad_to(m, point(0), point(2)),
        4 => path.cubic_to(m, point(0), point(2), point(4)),
        5 => path.arc_to(m, point(0), point(2), at(4)),
        6 => path.rect(m, point(0), point(2)),
        7 => path.arc(
            m,
            Arc {
                center: point(0),
                radii: point(2),
                rotation: at(4),
                from: at(5),
                to: at(6),
                counterclockwise: at(7) != 0.0,
            },
        ),
        _ => path.round_rect(
            m,
            point(0),
            point(2),
            [point(4), point(6), point(8), point(10)],
        ),
    }
}

fn slot(which: u32) -> PaintSlot {
    if which == 0 {
        PaintSlot::Fill
    } else {
        PaintSlot::Stroke
    }
}

/// The script side of a canvas whose size was written: its context starts
/// over.
pub(super) fn reset_context(ctx: &Ctx<'_>, id: u32) {
    if let Ok(reset) = ctx
        .globals()
        .get::<_, Function<'_>>("__mb_canvas_context_reset")
    {
        let _ = reset.call::<_, ()>((id,));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_canvas(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    canvases: SharedCanvases,
    styles: SharedComputedStyles,
    viewport: SharedViewport,
    console: ConsoleBuffer,
    images: SharedImageLoads,
    location_url: Rc<RefCell<String>>,
) -> Result<()> {
    let api = Object::new(ctx.clone())?;

    // ---- the context ----------------------------------------------------
    let store = canvases.clone();
    let document = dom.clone();
    api.set(
        "open",
        Func::from(move |id: u32, opaque: bool| {
            let node = NodeId::from_raw(id);
            let size = document
                .borrow()
                .element_data(node)
                .map(canvas2d::canvas_size);
            if let Some(size) = size {
                store.borrow_mut().open(node, size, opaque);
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "reset",
        Func::from(move |id: u32| {
            let node = NodeId::from_raw(id);
            let mut store = store.borrow_mut();
            if let Some(size) = store.get(node).map(canvas2d::Canvas2d::size) {
                store.resize(node, size);
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "save",
        Func::from(move |id: u32| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                canvas.save();
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "restore",
        Func::from(move |id: u32| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                canvas.restore();
            }
        }),
    )?;

    // ---- state ------------------------------------------------------------
    let store = canvases.clone();
    api.set(
        "number",
        Func::from(move |id: u32, which: u32, value: f64| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                let state = &mut canvas.state;
                match which {
                    0 => state.line.width = value,
                    1 => state.line.miter_limit = value,
                    2 => state.line.dash_offset = value,
                    4 => state.smooth = value != 0.0,
                    5 => state.shadow.blur = value,
                    6 => state.shadow.offset.0 = value,
                    7 => state.shadow.offset.1 = value,
                    _ => state.alpha = value as f32,
                }
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "keyword",
        Func::from(move |id: u32, which: u32, Text(value): Text| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                let state = &mut canvas.state;
                match which {
                    0 => state.line.set_cap(&value),
                    1 => state.line.set_join(&value),
                    3 => state.text.set_align(&value),
                    4 => state.text.set_baseline(&value),
                    5 => state.text.set_direction(&value),
                    _ => {
                        if let Some(op) = CompositeOp::parse(&value) {
                            state.op = op;
                        }
                    }
                }
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "dash",
        Func::from(move |id: u32, segments: Vec<f64>| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                canvas.state.line.dash = segments;
            }
        }),
    )?;
    // `currentcolor` is the element's own `color` when the style is set
    // (HTML), black outside the document.
    let document = dom.clone();
    let view = viewport.clone();
    let font_styles = styles.clone();
    let direction_styles = styles.clone();
    let color_of = Rc::new(move |id: u32, text: &str| -> Option<Color> {
        if !text.trim().eq_ignore_ascii_case("currentcolor") {
            return parse_color(text);
        }
        let own = styles
            .borrow_mut()
            .color(&document.borrow(), view.get(), NodeId::from_raw(id));
        Some(own.unwrap_or(Color::BLACK))
    });
    // Each says the colour as it reads back, or nothing when it isn't one.
    let store = canvases.clone();
    let resolve = color_of.clone();
    api.set(
        "shadowColor",
        Func::from(move |id: u32, Text(text): Text| -> Option<String> {
            let color = resolve(id, &text)?;
            let mut store = store.borrow_mut();
            store.get_mut(NodeId::from_raw(id))?.state.shadow.color = color;
            Some(serialize_color(color))
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "paintColor",
        Func::from(
            move |id: u32, which: u32, Text(text): Text| -> Option<String> {
                let color = color_of(id, &text)?;
                store
                    .borrow_mut()
                    .get_mut(NodeId::from_raw(id))?
                    .set_paint(slot(which), Paint::Color(color));
                Some(serialize_color(color))
            },
        ),
    )?;
    let store = canvases.clone();
    api.set(
        "paintGradient",
        Func::from(
            move |id: u32, which: u32, gradient: Class<'_, GradientHandle>| {
                if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                    let gradient = gradient.borrow().gradient.clone();
                    canvas.set_paint(slot(which), Paint::Gradient(gradient));
                }
            },
        ),
    )?;
    api.set("gradient", Func::from(new_gradient))?;
    api.set(
        "gradientStop",
        Func::from(
            |gradient: Class<'_, GradientHandle>, offset: f64, Text(color): Text| -> bool {
                let Some(color) = parse_color(&color) else {
                    return false;
                };
                gradient
                    .borrow()
                    .gradient
                    .borrow_mut()
                    .add_stop(offset as f32, color);
                true
            },
        ),
    )?;

    // ---- text ----------------------------------------------------------------
    let store = canvases.clone();
    let document = dom.clone();
    let view = viewport.clone();
    api.set(
        "font",
        Func::from(move |id: u32, Text(text): Text| -> Option<String> {
            let node = NodeId::from_raw(id);
            let media = view.get();
            let (font, shown) = Font::parse(&text, |size| {
                let mut styles = font_styles.borrow_mut();
                // Outside the document: of the default font.
                let (own, root) = styles
                    .font_sizes(&document.borrow(), media, node)
                    .unwrap_or((10.0, 16.0));
                font_size_px(size, own, root, &media)
            })?;
            store.borrow_mut().get_mut(node)?.state.text.font = Rc::new(font);
            Some(shown)
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "spacing",
        Func::from(move |id: u32, word: bool, px: f64, em: f64| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                let text = &mut canvas.state.text;
                let spacing = Spacing {
                    px: px as f32,
                    em: em as f32,
                };
                if word {
                    text.word_spacing = spacing;
                } else {
                    text.letter_spacing = spacing;
                }
            }
        }),
    )?;
    // Right to left by `direction: inherit`, for a canvas that has it.
    let document = dom.clone();
    let view = viewport.clone();
    let inherited_rtl = Rc::new(move |store: &CanvasStore, node: NodeId| -> bool {
        store
            .get(node)
            .is_some_and(|canvas| canvas.state.text.inherits_direction())
            && direction_styles
                .borrow_mut()
                .is_rtl(&document.borrow(), view.get(), node)
    });
    let store = canvases.clone();
    let inherited = inherited_rtl.clone();
    api.set(
        "measure",
        Func::from(move |id: u32, Text(text): Text| -> Vec<f64> {
            let node = NodeId::from_raw(id);
            let mut store = store.borrow_mut();
            let rtl = inherited(&store, node);
            let Some(m) = store.measure_text(node, &text, rtl) else {
                return vec![0.0; 12];
            };
            let mut out = vec![m.width];
            out.extend(
                m.ink
                    .into_iter()
                    .chain(m.font)
                    .chain(m.em)
                    .chain(m.baselines),
            );
            out
        }),
    )?;

    // ---- transform ----------------------------------------------------------
    let store = canvases.clone();
    api.set(
        "setMatrix",
        Func::from(move |id: u32, v: Rest<f64>| {
            if let Some(matrix) = matrix_of(&v)
                && let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id))
            {
                canvas.state.matrix = matrix;
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "transform",
        Func::from(move |id: u32, v: Rest<f64>| {
            if let Some(matrix) = matrix_of(&v)
                && let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id))
            {
                canvas.state.matrix = canvas.state.matrix.then(matrix);
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "matrix",
        Func::from(move |id: u32| -> Vec<f64> {
            store
                .borrow()
                .get(NodeId::from_raw(id))
                .map_or(Matrix::IDENTITY, |canvas| canvas.state.matrix)
                .0
                .to_vec()
        }),
    )?;

    // ---- paths ----------------------------------------------------------------
    api.set("newPath", Func::from(new_path))?;
    api.set("copyPath", Func::from(copy_path))?;
    api.set("addPath", Func::from(add_path))?;
    api.set(
        "pathStep",
        Func::from(|path: Class<'_, PathHandle>, op: u32, v: Rest<f64>| {
            build_path(
                &mut path.borrow().path.borrow_mut(),
                &Matrix::IDENTITY,
                op,
                &v,
            );
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "begin",
        Func::from(move |id: u32| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                canvas.path.clear();
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "step",
        Func::from(move |id: u32, op: u32, v: Rest<f64>| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                let matrix = canvas.state.matrix;
                build_path(&mut canvas.path, &matrix, op, &v);
            }
        }),
    )?;

    // ---- drawing ----------------------------------------------------------------
    let surfaces = Surfaces {
        document: dom.clone(),
        store: canvases.clone(),
        console,
    };
    let on = surfaces.clone();
    api.set(
        "rect",
        Func::from(move |id: u32, op: u32, x: f64, y: f64, w: f64, h: f64| {
            on.draw(id, |canvas| match op {
                0 => canvas.fill_rect(x, y, w, h),
                1 => canvas.stroke_rect(x, y, w, h),
                _ => canvas.clear_rect(x, y, w, h),
            });
        }),
    )?;
    let on = surfaces.clone();
    api.set(
        "draw",
        Func::from(
            move |id: u32, op: u32, path: Option<Class<'_, PathHandle>>, even_odd: bool| {
                if op >= 2 {
                    on.make_clip_room(id);
                }
                on.draw(id, |canvas| {
                    with_path(canvas, path.as_ref(), |canvas, path| match op {
                        0 => canvas.fill(path, even_odd),
                        1 => canvas.stroke(path),
                        _ => canvas.clip(path, even_odd),
                    });
                });
            },
        ),
    )?;
    let on = surfaces.clone();
    api.set(
        "text",
        Func::from(
            move |id: u32, which: u32, Text(text): Text, x: f64, y: f64, max: Opt<f64>| {
                on.ready(id, |store, node| {
                    let rtl = inherited_rtl(store, node);
                    store.draw_text(node, slot(which), &text, (x, y), max.0, rtl);
                });
            },
        ),
    )?;
    let store = canvases.clone();
    api.set(
        "hit",
        Func::from(
            move |id: u32,
                  stroke: bool,
                  path: Option<Class<'_, PathHandle>>,
                  x: f64,
                  y: f64,
                  even_odd: bool|
                  -> bool {
                let mut store = store.borrow_mut();
                let Some(canvas) = store.get_mut(NodeId::from_raw(id)) else {
                    return false;
                };
                let mut hit = false;
                with_path(canvas, path.as_ref(), |canvas, path| {
                    hit = if stroke {
                        canvas.stroke_contains(path, (x, y))
                    } else {
                        path.contains((x, y), even_odd)
                    };
                });
                hit
            },
        ),
    )?;

    // ---- pictures ------------------------------------------------------------
    let sources = Sources {
        document: dom.clone(),
        store: canvases.clone(),
        images,
        viewport,
        location_url,
    };
    let of = sources.clone();
    api.set(
        "source",
        Func::from(move |id: u32| -> List<(u32, f64, f64)> {
            List(match of.get(id) {
                Found::NotASource => (0, 0.0, 0.0),
                Found::NotYet => (1, 0.0, 0.0),
                Found::Broken => (2, 0.0, 0.0),
                Found::Empty => (3, 0.0, 0.0),
                Found::Ready(source) => (4, source.size().0, source.size().1),
            })
        }),
    )?;
    let of = sources.clone();
    let on = surfaces.clone();
    api.set(
        "image",
        Func::from(move |id: u32, source: u32, v: Rest<f64>| {
            let Ok([sx, sy, sw, sh, dx, dy, dw, dh]) = <[f64; 8]>::try_from(v.0) else {
                return;
            };
            if let Found::Ready(source) = of.get(source) {
                on.ready(id, |store, node| {
                    store.draw_image(node, &source, [sx, sy, sw, sh], [dx, dy, dw, dh]);
                });
            }
        }),
    )?;
    let of = sources;
    let refusals = surfaces.clone();
    api.set(
        "pattern",
        Func::from(makes_pattern(move |ctx, source, across, down| {
            let Found::Ready(source) = of.get(source) else {
                return Ok(None);
            };
            let pattern = refusals.pattern(&source, (across, down));
            pattern
                .map(|pattern| {
                    Class::instance(
                        ctx,
                        PatternHandle {
                            pattern: Rc::new(pattern),
                        },
                    )
                })
                .transpose()
        })),
    )?;
    api.set(
        "patternMatrix",
        Func::from(|pattern: Class<'_, PatternHandle>, v: Rest<f64>| {
            if let Some(matrix) = matrix_of(&v) {
                pattern.borrow().pattern.matrix.set(matrix);
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "paintPattern",
        Func::from(
            move |id: u32, which: u32, pattern: Class<'_, PatternHandle>| {
                if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                    let pattern = pattern.borrow().pattern.clone();
                    canvas.set_paint(slot(which), Paint::Pattern(pattern));
                }
            },
        ),
    )?;

    // ---- pixels ------------------------------------------------------------------
    let store = canvases.clone();
    api.set(
        "read",
        Func::from(returns_buffer(move |ctx, id, x, y, width, height| {
            let store = store.borrow();
            let canvas = store
                .get(NodeId::from_raw(id))
                .filter(|canvas| canvas.is_clean());
            let pixels = canvas.map_or_else(
                || vec![0; width as usize * height as usize * 4],
                |canvas| canvas.read_pixels(x as i64, y as i64, width as usize, height as usize),
            );
            ArrayBuffer::new(ctx, pixels)
        })),
    )?;

    let store = canvases.clone();
    api.set(
        "clean",
        Func::from(move |id: u32| -> bool {
            store
                .borrow()
                .get(NodeId::from_raw(id))
                .is_none_or(canvas2d::Canvas2d::is_clean)
        }),
    )?;
    // `data`'s bytes from `from`, `width` pixels a row; `v`: the column and
    // row they go to, then the dirty rectangle.
    let on = surfaces;
    api.set(
        "put",
        Func::from(
            move |id: u32,
                  data: ArrayBuffer<'_>,
                  from: usize,
                  length: usize,
                  width: usize,
                  v: Rest<f64>| {
                // SAFETY: no script runs while the slice is alive —
                // `put_pixels` only copies out of it.
                let bytes = unsafe { data.as_bytes() };
                let Some(bytes) = bytes.and_then(|b| b.get(from..from + length)) else {
                    return;
                };
                let Ok([x, y, dirty @ ..]) = <[f64; 6]>::try_from(v.0) else {
                    return;
                };
                on.draw(id, |canvas| {
                    let at = (x as i32, y as i32);
                    canvas.put_pixels(bytes, width, at, dirty.map(|v| v as i32));
                });
            },
        ),
    )?;
    let store = canvases.clone();
    let document = dom.clone();
    let encoded = Rc::new(move |id: u32, jpeg: bool, quality: f64| {
        let node = NodeId::from_raw(id);
        let store = store.borrow();
        // One with no context yet is as clear as one never drawn on.
        let blank;
        let canvas = match store.get(node) {
            Some(canvas) => canvas,
            None => {
                let (width, height) = canvas2d::canvas_size(document.borrow().element_data(node)?);
                blank = canvas2d::Canvas2d::new(width, height);
                &blank
            }
        };
        // The script side has thrown; no other way in gets the pixels.
        if !canvas.is_clean() {
            return None;
        }
        if jpeg {
            let (width, height) = canvas.size();
            let quality = (quality * 100.0).round().clamp(1.0, 100.0) as u8;
            encode_jpeg(&canvas.to_rgb()?, width, height, quality)
        } else {
            canvas.to_png()
        }
    });
    let encode = encoded.clone();
    api.set(
        "dataUrl",
        Func::from(move |id: u32, jpeg: bool, quality: f64| -> String {
            let Some(file) = encode(id, jpeg, quality) else {
                return "data:,".into();
            };
            let mime = if jpeg { "image/jpeg" } else { "image/png" };
            format!("data:{mime};base64,{}", BASE64_STANDARD.encode(file))
        }),
    )?;
    api.set(
        "file",
        Func::from(returns_file(move |ctx, id, jpeg, quality| {
            encoded(id, jpeg, quality)
                .map(|file| ArrayBuffer::new(ctx, file))
                .transpose()
        })),
    )?;

    ctx.globals().set("__mb_canvas", api)?;
    ctx.eval::<(), _>(CANVAS_BOOT)
}

/// Names the one lifetime a closure's context and result share (inference
/// gives them two).
fn returns_buffer<F>(f: F) -> F
where
    F: for<'js> Fn(Ctx<'js>, u32, f64, f64, u32, u32) -> Result<ArrayBuffer<'js>>,
{
    f
}

fn returns_file<F>(f: F) -> F
where
    F: for<'js> Fn(Ctx<'js>, u32, bool, f64) -> Result<Option<ArrayBuffer<'js>>>,
{
    f
}

fn makes_pattern<F>(f: F) -> F
where
    F: for<'js> Fn(Ctx<'js>, u32, bool, bool) -> Result<Option<Class<'js, PatternHandle>>>,
{
    f
}

/// Where `drawImage` and `createPattern` find their pixels.
#[derive(Clone)]
struct Sources {
    document: Rc<RefCell<Document>>,
    store: SharedCanvases,
    images: SharedImageLoads,
    viewport: SharedViewport,
    location_url: Rc<RefCell<String>>,
}

/// An element asked for its pixels.
enum Found {
    /// Not an element that has any.
    NotASource,
    /// Nothing to draw yet (a picture still loading, a `<video>`).
    NotYet,
    Broken,
    /// A canvas with no pixels.
    Empty,
    Ready(Source),
}

impl Sources {
    fn get(&self, id: u32) -> Found {
        let node = NodeId::from_raw(id);
        let document = self.document.borrow();
        let Some(element) = document.element_data(node) else {
            return Found::NotASource;
        };
        match element.tag_name.as_str() {
            "img" => {
                let page = net::Url::parse(&self.location_url.borrow()).ok();
                let mut images = self.images.borrow_mut();
                images.update(&document, page.as_ref(), &self.viewport.get(), id);
                let origin = page.as_ref().map(policy::origin_of);
                let cors = element.attributes.contains_key("crossorigin");
                match images.drawable(id, origin.as_deref(), cors) {
                    Drawable::NotYet => Found::NotYet,
                    Drawable::Broken => Found::Broken,
                    Drawable::Ready(source) => Found::Ready(source),
                }
            }
            "canvas" => {
                let (width, height) = canvas2d::canvas_size(element);
                if width == 0 || height == 0 {
                    return Found::Empty;
                }
                self.store
                    .borrow_mut()
                    .source(node)
                    .or_else(|| Source::clear(width, height))
                    .map_or(Found::NotYet, Found::Ready)
            }
            "video" | "image" => Found::NotYet,
            _ => Found::NotASource,
        }
    }
}

/// What a drawing call needs.
#[derive(Clone)]
struct Surfaces {
    document: Rc<RefCell<Document>>,
    store: SharedCanvases,
    console: ConsoleBuffer,
}

impl Surfaces {
    /// Run a drawing call on canvas `id` if it can be drawn on, and say once
    /// per document when a limit refused one.
    fn draw(&self, id: u32, call: impl FnOnce(&mut canvas2d::Canvas2d)) {
        self.ready(id, |store, node| {
            if let Some(canvas) = store.surface(node) {
                call(canvas);
            }
        });
    }

    /// [`Self::draw`] for a call that needs the store too.
    fn ready(&self, id: u32, call: impl FnOnce(&mut CanvasStore, NodeId)) {
        let node = NodeId::from_raw(id);
        let mut store = self.store.borrow_mut();
        store.make_room(&self.document.borrow(), node);
        if store.surface(node).is_some() {
            call(&mut store, node);
        } else {
            self.tell(&mut store);
        }
    }

    fn make_clip_room(&self, id: u32) {
        let mut store = self.store.borrow_mut();
        store.make_clip_room(&self.document.borrow(), NodeId::from_raw(id));
    }

    /// `createPattern`; `None` paints nothing.
    fn pattern(&self, source: &Source, repeat: (bool, bool)) -> Option<Pattern> {
        let mut store = self.store.borrow_mut();
        let pattern = store.pattern(source, repeat);
        self.tell(&mut store);
        pattern
    }

    /// The warning, the first time a limit refused something.
    fn tell(&self, store: &mut CanvasStore) {
        if store.take_first_refusal() {
            let text = format!(
                "canvas is too large to draw on (at most {} pixels a side, {} in all and {} per page)",
                canvas2d::MAX_CANVAS_SIDE,
                canvas2d::MAX_CANVAS_PIXELS,
                canvas2d::MAX_DOCUMENT_PIXELS,
            );
            page_log!("[console.warn] {text}");
            console::push(&self.console, "warn", text);
        }
    }
}

/// The path a drawing call names: a `Path2D` through the current transform,
/// or the context's own.
fn with_path(
    canvas: &mut canvas2d::Canvas2d,
    path: Option<&Class<'_, PathHandle>>,
    call: impl FnOnce(&mut canvas2d::Canvas2d, &CanvasPath),
) {
    match path {
        Some(handle) => {
            let mut mapped = CanvasPath::default();
            mapped.add(&handle.borrow().path.borrow(), &canvas.state.matrix);
            call(canvas, &mapped);
        }
        None => {
            let path = std::mem::take(&mut canvas.path);
            call(canvas, &path);
            canvas.path = path;
        }
    }
}

impl JsRuntime {
    /// Put the document's canvas bitmaps into a frame's commands.
    pub(crate) fn fill_canvas_bitmaps(&self, commands: &mut [DisplayCommand]) {
        canvas2d::fill_bitmaps(commands, &self.canvases.borrow());
    }
}

const CANVAS_BOOT: &str = include_str!("boot/canvas_boot.js");
