//! `<canvas>` 2D drawing: the bitmap a page's `getContext('2d')` draws on.
//!
//! - [`canvas_size`]: the bitmap's size from the element's attributes — what
//!   layout, the bitmap and `canvas.width` agree on.
//! - [`CanvasStore`]: one document's canvases by node, and the pixel budget
//!   they share.
//! - [`Canvas2d`]: one canvas — its bitmap, drawing state (and `save()`
//!   stack) and current path. The script bridge (`mb-page` `js/canvas.rs`)
//!   checks arguments and calls it.
//! - [`path`]: path building in canvas space, hit testing. [`style`]:
//!   colours and gradients. [`paint`]: fills, strokes and compositing
//!   through `tiny-skia`. [`shadow`]: their shadows. [`text`]: shaping,
//!   measuring and drawing text.
//!
//! The bitmap reaches the screen as a frame input, outside the view cache:
//! the display list only holds a [`crate::render::CanvasCommand`] with the
//! node, and [`fill_bitmaps`] puts the current bitmap in when a frame is
//! assembled (as `view::apply_scroll` does for scroll offsets). Drawing
//! never moves the document revision, so a page that animates a canvas
//! doesn't restyle or lay out. The bitmap is shared (`Arc`) with the frames
//! that show it and copied on the first write after that: a frame's pixels
//! never change under it, and two frames differ exactly when their `Arc`s
//! do.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::css::Color;
use crate::dom::{Document, ElementData, NodeId};
use crate::render::DisplayCommand;

mod clip;
mod paint;
pub mod path;
pub mod picture;
pub mod shadow;
pub mod style;
#[cfg(test)]
mod tests;
pub mod text;

use clip::ClipMask;
pub use paint::CompositeOp;
use path::{CanvasPath, Matrix};
use picture::{Pattern, PatternPixels, Rect4, Source, StagedPictures, place};
use shadow::Shadow;
use style::Paint;
use text::{Lines, TextStyle};

/// The longest side a canvas can draw on. Past a limit the canvas keeps its
/// size and context but has no bitmap — what Chrome does past its own.
pub const MAX_CANVAS_SIDE: u32 = 16_384;
/// The most pixels one canvas can draw on (64 MB).
pub const MAX_CANVAS_PIXELS: u64 = 16_777_216;
/// The most pixels one document's canvases can hold together (192 MB).
pub const MAX_DOCUMENT_PIXELS: u64 = 3 * MAX_CANVAS_PIXELS;

/// The most pixels one document's clips can hold, a byte each: `save()` keeps
/// the clip it finds, so nested clips add up.
pub const MAX_CLIP_PIXELS: u64 = 8 * MAX_CANVAS_PIXELS;

/// The most pixels one document's patterns can hold (192 MB): each keeps the
/// ones its source had when it was made, whatever the source does later.
pub const MAX_PATTERN_PIXELS: u64 = MAX_DOCUMENT_PIXELS;

/// A `<canvas>`'s bitmap size: its `width` and `height` attributes by HTML's
/// "rules for parsing non-negative integers", 300×150 where one is missing
/// or isn't one.
pub fn canvas_size(element: &ElementData) -> (u32, u32) {
    let side = |name: &str, default: u32| {
        element
            .attributes
            .get(name)
            .and_then(|raw| leading_integer(raw))
            .unwrap_or(default)
    };
    (side("width", 300), side("height", 150))
}

fn leading_integer(raw: &str) -> Option<u32> {
    let text = raw.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let text = text.strip_prefix('+').unwrap_or(text);
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    // Past i32 is out of range for the reflected `unsigned long`.
    text[..end]
        .parse::<u32>()
        .ok()
        .filter(|&n| n <= i32::MAX as u32)
}

/// The pixels of a canvas: premultiplied RGBA.
#[derive(Clone)]
pub struct CanvasBitmap {
    pub(crate) pixmap: Pixmap,
}

impl CanvasBitmap {
    fn new(width: u32, height: u32) -> Option<Self> {
        Pixmap::new(width, height).map(|pixmap| Self { pixmap })
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// The pixel at (x, y) as `[r, g, b, a]`, not premultiplied.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let c = self.pixmap.pixel(x, y)?.demultiply();
        Some([c.red(), c.green(), c.blue(), c.alpha()])
    }
}

impl std::fmt::Debug for CanvasBitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CanvasBitmap({}x{})", self.width(), self.height())
    }
}

/// How a line is drawn (`lineWidth` and the rest).
#[derive(Debug, Clone, PartialEq)]
pub struct LineStyle {
    pub width: f64,
    pub cap: tiny_skia::LineCap,
    pub join: tiny_skia::LineJoin,
    pub miter_limit: f64,
    /// `setLineDash`, already even in length.
    pub dash: Vec<f64>,
    pub dash_offset: f64,
}

impl Default for LineStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: tiny_skia::LineCap::Butt,
            join: tiny_skia::LineJoin::Miter,
            miter_limit: 10.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

impl LineStyle {
    /// `lineCap` (the caller checked the keyword).
    pub fn set_cap(&mut self, name: &str) {
        self.cap = match name {
            "round" => tiny_skia::LineCap::Round,
            "square" => tiny_skia::LineCap::Square,
            _ => tiny_skia::LineCap::Butt,
        };
    }

    /// `lineJoin`.
    pub fn set_join(&mut self, name: &str) {
        self.join = match name {
            "round" => tiny_skia::LineJoin::Round,
            "bevel" => tiny_skia::LineJoin::Bevel,
            _ => tiny_skia::LineJoin::Miter,
        };
    }
}

/// The part of a context `save()` keeps.
#[derive(Debug, Clone)]
pub struct DrawState {
    pub matrix: Matrix,
    pub fill: Paint,
    pub stroke: Paint,
    pub line: LineStyle,
    pub alpha: f32,
    pub op: CompositeOp,
    /// `imageSmoothingEnabled`.
    pub smooth: bool,
    pub shadow: Shadow,
    pub text: TextStyle,
    /// What `clip()` left: coverage per canvas pixel. `None` = everything.
    clip: Option<Rc<ClipMask>>,
}

impl Default for DrawState {
    fn default() -> Self {
        Self {
            matrix: Matrix::IDENTITY,
            fill: Paint::Color(Color::BLACK),
            stroke: Paint::Color(Color::BLACK),
            line: LineStyle::default(),
            alpha: 1.0,
            op: CompositeOp::default(),
            smooth: true,
            shadow: Shadow::default(),
            text: TextStyle::default(),
            clip: None,
        }
    }
}

/// Which of a context's two paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintSlot {
    Fill,
    Stroke,
}

/// One canvas with a 2D context.
#[derive(Debug)]
pub struct Canvas2d {
    width: u32,
    height: u32,
    /// Made by the first drawing call; `None` shows (and reads) as clear.
    bitmap: Option<Arc<CanvasBitmap>>,
    pub state: DrawState,
    stack: Vec<DrawState>,
    /// The current path (not part of `save()`), in canvas pixels.
    pub path: CanvasPath,
    /// `getContext('2d', { alpha: false })`: black where nothing is drawn.
    opaque: bool,
    /// Clip pixels held by the document's canvases (shared by all of them).
    clip_pixels: Rc<Cell<u64>>,
    /// When it was last drawn on or from, by the store's count.
    used: u64,
    /// HTML's origin-clean flag: nothing another origin's was drawn, so the
    /// page may read the pixels.
    clean: bool,
}

impl Canvas2d {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            bitmap: None,
            state: DrawState::default(),
            stack: Vec::new(),
            path: CanvasPath::default(),
            opaque: false,
            clip_pixels: Rc::default(),
            used: 0,
            clean: true,
        }
    }

    /// Whether the page may read the pixels.
    pub fn is_clean(&self) -> bool {
        self.clean
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn bitmap(&self) -> Option<&Arc<CanvasBitmap>> {
        self.bitmap.as_ref()
    }

    pub fn save(&mut self) {
        self.stack.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.stack.pop() {
            self.state = state;
        }
    }

    pub fn set_paint(&mut self, slot: PaintSlot, paint: Paint) {
        match slot {
            PaintSlot::Fill => self.state.fill = paint,
            PaintSlot::Stroke => self.state.stroke = paint,
        }
    }

    fn holds_clips(&self) -> bool {
        let mut states = self.stack.iter().chain([&self.state]);
        states.any(|state| state.clip.as_ref().is_some_and(|clip| clip.holds_pixels()))
    }

    /// Whether drawing can mark anything: a size with pixels, inside the
    /// limits.
    fn drawable(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= MAX_CANVAS_SIDE
            && self.height <= MAX_CANVAS_SIDE
            && self.pixel_count() <= MAX_CANVAS_PIXELS
    }

    fn pixel_count(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// The canvases of one document that have a context.
#[derive(Debug, Default)]
pub struct CanvasStore {
    canvases: HashMap<NodeId, Canvas2d>,
    /// Pixels of the bitmaps made so far (≤ [`MAX_DOCUMENT_PIXELS`]).
    pixels: u64,
    /// A drawing call was refused for a limit, and whether that was said.
    refused: bool,
    refusal_told: bool,
    clip_pixels: Rc<Cell<u64>>,
    uses: u64,
    pictures: StagedPictures,
    patterns: Rc<RefCell<PatternPixels>>,
    lines: Lines,
}

impl CanvasStore {
    /// A canvas got its context.
    pub fn open(&mut self, node: NodeId, (width, height): (u32, u32), opaque: bool) {
        let clip_pixels = &self.clip_pixels;
        self.canvases.entry(node).or_insert_with(|| Canvas2d {
            opaque,
            clip_pixels: clip_pixels.clone(),
            ..Canvas2d::new(width, height)
        });
        if opaque {
            // It shows (black) before anything is drawn.
            self.surface(node);
        }
    }

    /// The canvas's `width` or `height` was written — to the same value too
    /// (HTML: the bitmap clears and the context goes back to its start).
    /// `false` when it has no context.
    pub fn resize(&mut self, node: NodeId, (width, height): (u32, u32)) -> bool {
        let Some(canvas) = self.canvases.get_mut(&node) else {
            return false;
        };
        if canvas.bitmap.is_some() {
            self.pixels -= canvas.pixel_count();
        }
        let opaque = canvas.opaque;
        *canvas = Canvas2d {
            opaque,
            clip_pixels: self.clip_pixels.clone(),
            ..Canvas2d::new(width, height)
        };
        if opaque {
            self.surface(node);
        }
        true
    }

    /// An attribute of `node` was written or removed. `true` when that
    /// reset a canvas ([`Self::resize`]).
    pub fn attribute_written(&mut self, document: &Document, node: NodeId, name: &str) -> bool {
        if self.canvases.is_empty() || !matches!(name, "width" | "height") {
            return false;
        }
        document
            .element_data(node)
            .filter(|element| element.tag_name == "canvas")
            .is_some_and(|element| self.resize(node, canvas_size(element)))
    }

    pub fn get(&self, node: NodeId) -> Option<&Canvas2d> {
        self.canvases.get(&node)
    }

    pub fn get_mut(&mut self, node: NodeId) -> Option<&mut Canvas2d> {
        self.canvases.get_mut(&node)
    }

    /// The canvas ready to be drawn on, its bitmap made; `None` when it can
    /// have none (no pixels, or past a limit).
    pub fn surface(&mut self, node: NodeId) -> Option<&mut Canvas2d> {
        let canvas = self.canvases.get_mut(&node)?;
        self.uses += 1;
        canvas.used = self.uses;
        if canvas.bitmap.is_none() {
            if canvas.width == 0 || canvas.height == 0 {
                return None;
            }
            let pixels = canvas.pixel_count();
            if !canvas.drawable() || pixels + self.pixels > MAX_DOCUMENT_PIXELS {
                self.refused = true;
                return None;
            }
            let mut bitmap = CanvasBitmap::new(canvas.width, canvas.height)?;
            if canvas.opaque {
                bitmap.pixmap.fill(tiny_skia::Color::BLACK);
            }
            canvas.bitmap = Some(Arc::new(bitmap));
            self.pixels += pixels;
        }
        Some(canvas)
    }

    /// Make room for `node`'s bitmap by dropping those of canvases outside the
    /// document, the longest unused first. Removed nodes live as long as the
    /// document (`docs/gotchas/js.md`), so scratch canvases a page made and
    /// forgot would otherwise hold the budget for good. One that is used
    /// again after this starts clear.
    pub fn make_room(&mut self, document: &Document, node: NodeId) {
        let Some(canvas) = self.canvases.get(&node) else {
            return;
        };
        let need = canvas.pixel_count();
        if canvas.bitmap.is_some() || !canvas.drawable() || self.has_room(need) {
            return;
        }
        let mut idle: Vec<(u64, NodeId)> = self
            .canvases
            .iter()
            .filter(|&(&id, c)| c.bitmap.is_some() && !document.is_connected(id))
            .map(|(&id, c)| (c.used, id))
            .collect();
        idle.sort_unstable_by_key(|&(used, _)| used);
        for (_, id) in idle {
            if self.has_room(need) {
                break;
            }
            if let Some(canvas) = self.canvases.get_mut(&id) {
                canvas.bitmap = None;
                self.pixels -= canvas.pixel_count();
            }
        }
    }

    /// Make room for a new clip of `node`'s, as [`Self::make_room`] does for
    /// its bitmap: canvases outside the document that were made, clipped and
    /// forgotten hold theirs for good. Nothing is drawn through a clip that
    /// went this way, up to the `restore()` that takes it back.
    pub fn make_clip_room(&mut self, document: &Document, node: NodeId) {
        let Some(need) = self.canvases.get(&node).map(Canvas2d::pixel_count) else {
            return;
        };
        let clip_pixels = self.clip_pixels.clone();
        let has_room = || clip_pixels.get() + need <= MAX_CLIP_PIXELS;
        if has_room() {
            return;
        }
        let mut idle: Vec<(u64, &mut Canvas2d)> = self
            .canvases
            .iter_mut()
            .filter(|(id, canvas)| {
                **id != node && canvas.holds_clips() && !document.is_connected(**id)
            })
            .map(|(_, canvas)| (canvas.used, canvas))
            .collect();
        idle.sort_unstable_by_key(|(used, _)| *used);
        for (_, canvas) in idle {
            if has_room() {
                break;
            }
            for state in canvas.stack.iter_mut().chain([&mut canvas.state]) {
                ClipMask::shut(&mut state.clip);
            }
        }
    }

    fn has_room(&self, pixels: u64) -> bool {
        self.pixels + pixels <= MAX_DOCUMENT_PIXELS
    }

    /// The canvas's pixels as a source for another (or itself). `None` when it
    /// has no bitmap.
    pub fn source(&mut self, node: NodeId) -> Option<Source> {
        self.uses += 1;
        let canvas = self.canvases.get_mut(&node)?;
        canvas.used = self.uses;
        Some(Source::canvas(canvas.bitmap.clone()?, canvas.clean))
    }

    /// `drawImage`: `from` in the source's own units, `to` in user space.
    pub fn draw_image(&mut self, node: NodeId, source: &Source, from: Rect4, to: Rect4) {
        let Some(state) = self.canvases.get(&node).map(|canvas| &canvas.state) else {
            return;
        };
        let placed = place(
            &mut self.pictures,
            source,
            from,
            to,
            &state.matrix,
            state.smooth,
        );
        if let (Some(placed), Some(canvas)) = (placed, self.surface(node)) {
            canvas.draw_placed(&placed);
        }
    }

    /// `createPattern`; `repeat` across and down. `None` past
    /// [`MAX_PATTERN_PIXELS`]: it paints nothing.
    pub fn pattern(&mut self, source: &Source, repeat: (bool, bool)) -> Option<Pattern> {
        let pattern = Pattern::new(&mut self.pictures, source, repeat, &self.patterns);
        self.refused |= pattern.is_none();
        pattern
    }

    /// `true` once, after the first drawing call a limit refused.
    pub fn take_first_refusal(&mut self) -> bool {
        self.refused && !std::mem::replace(&mut self.refusal_told, true)
    }

    /// Whether any canvas has something to show.
    pub fn has_bitmaps(&self) -> bool {
        self.pixels > 0
    }

    /// What `node` shows now.
    pub fn bitmap(&self, node: NodeId) -> Option<Arc<CanvasBitmap>> {
        self.canvases.get(&node)?.bitmap.clone()
    }
}

/// Put each canvas's current bitmap into a frame's commands (see the module
/// comment).
pub fn fill_bitmaps(commands: &mut [DisplayCommand], store: &CanvasStore) {
    if !store.has_bitmaps() {
        return;
    }
    for command in commands {
        match command {
            DisplayCommand::Canvas(canvas) => canvas.bitmap = store.bitmap(canvas.node),
            DisplayCommand::TransformGroup(_, inner)
            | DisplayCommand::ClipGroup(_, inner)
            | DisplayCommand::ScrollGroup(_, inner)
            | DisplayCommand::PinGroup(_, inner) => fill_bitmaps(inner, store),
            _ => {}
        }
    }
}
