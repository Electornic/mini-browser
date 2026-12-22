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

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{
    ArrayBuffer, Class, Ctx, Function, JsLifetime, Object, Result,
    class::Trace,
    prelude::{Func, Rest},
};

use super::JsRuntime;
use super::computed_style::SharedComputedStyles;
use super::console::{self, ConsoleBuffer};
use super::platform::SharedViewport;
use crate::canvas2d::path::{Arc, CanvasPath, Matrix};
use crate::canvas2d::style::{Gradient, GradientShape, Paint, parse_color, serialize_color};
use crate::canvas2d::{self, CanvasStore, CompositeOp, PaintSlot};
use crate::css::Color;
use crate::dom::{Document, NodeId};
use crate::render::DisplayCommand;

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

pub(super) fn register_canvas(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    canvases: SharedCanvases,
    styles: SharedComputedStyles,
    viewport: SharedViewport,
    console: ConsoleBuffer,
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
                    _ => state.alpha = value as f32,
                }
            }
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "keyword",
        Func::from(move |id: u32, which: u32, value: String| {
            if let Some(canvas) = store.borrow_mut().get_mut(NodeId::from_raw(id)) {
                let state = &mut canvas.state;
                match which {
                    0 => state.line.set_cap(&value),
                    1 => state.line.set_join(&value),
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
    let color_of = Rc::new(move |id: u32, text: &str| -> Option<Color> {
        if !text.trim().eq_ignore_ascii_case("currentcolor") {
            return parse_color(text);
        }
        let own =
            styles
                .borrow_mut()
                .color(&document.borrow(), viewport.get(), NodeId::from_raw(id));
        Some(own.unwrap_or(Color::BLACK))
    });
    // A colour as it reads back, or nothing when it isn't one.
    let resolve = color_of.clone();
    api.set(
        "color",
        Func::from(move |id: u32, text: String| -> Option<String> {
            resolve(id, &text).map(serialize_color)
        }),
    )?;
    let store = canvases.clone();
    api.set(
        "paintColor",
        Func::from(move |id: u32, which: u32, text: String| -> Option<String> {
            let color = color_of(id, &text)?;
            store
                .borrow_mut()
                .get_mut(NodeId::from_raw(id))?
                .set_paint(slot(which), Paint::Color(color));
            Some(serialize_color(color))
        }),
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
            |gradient: Class<'_, GradientHandle>, offset: f64, color: String| -> bool {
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

    // ---- pixels ------------------------------------------------------------------
    let store = canvases.clone();
    api.set(
        "read",
        Func::from(returns_buffer(move |ctx, id, x, y, width, height| {
            let store = store.borrow();
            let canvas = store.get(NodeId::from_raw(id));
            let pixels = canvas.map_or_else(
                || vec![0; width as usize * height as usize * 4],
                |canvas| canvas.read_pixels(x as i64, y as i64, width as usize, height as usize),
            );
            ArrayBuffer::new(ctx, pixels)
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
        let node = NodeId::from_raw(id);
        let mut store = self.store.borrow_mut();
        store.make_room(&self.document.borrow(), node);
        if let Some(canvas) = store.surface(node) {
            call(canvas);
        } else if store.take_first_refusal() {
            let text = format!(
                "canvas is too large to draw on (at most {} pixels a side, {} in all and {} per page)",
                canvas2d::MAX_CANVAS_SIDE,
                canvas2d::MAX_CANVAS_PIXELS,
                canvas2d::MAX_DOCUMENT_PIXELS,
            );
            eprintln!("[console.warn] {text}");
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
