// Window glue: wraps winit's `EventLoop` and softbuffer's `Surface` behind the
// `WindowInput` snapshot the rest of the browser consumes. The closure passed to
// `run` returns a `Vec<u32>` of 0x00RRGGBB pixels; we copy it straight into the
// softbuffer presentation buffer (same layout as the legacy minifb backend).
//
// Input model: winit is event-driven, so we accumulate edge presses (Enter,
// PageUp, ...) and level state (mouse held, modifiers) onto `PendingInput`.
// On `RedrawRequested` we drain it into a `WindowInput` for that frame, which
// rebuilds `left_mouse_pressed` (the up→down edge) from the stored level.
// A tab shortcut, a press and a release start a new frame's input
// (`split_frame`): what came before the first two was for the tab in front
// then, and a click within one slow frame is still a press and a release.
// So does every key but those that write text: a frame has one order for its
// keys (Tab, text, Backspace, Enter), whatever theirs was. "kim", Tab and a
// password within one slow frame put the password after "kim".

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use softbuffer::{Context as SbContext, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

// `WindowInput` lives in `mb-render::input` so the engine and runtime can
// speak the shape without depending on winit. Local code paints / reads it
// through that name.
use mb_render::font_system::fonts_key;
use mb_render::input::{ImeEvent, TabKey, WindowInput};
use mb_render::layout::Rect;
use mb_render::render::{
    Damage, DisplayCommand, FrameScene, PixelRegion, cull_to, damage_between, painted_bounds,
    rasterize_region_into, scale_display_list, translate,
};

/// When the window wants its next frame without input — what the
/// per-frame closure returns. The shell sleeps (`ControlFlow::WaitUntil`)
/// until then instead of drawing frame after frame: a blinking caret needs
/// a frame per toggle, a 1 s interval one per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextFrame {
    /// Only on input (or a `WakeHandle` wake).
    Idle,
    /// After this long — `ZERO` = as soon as the frame rate allows
    /// (`requestAnimationFrame`, a pending wait).
    After(Duration),
}

impl From<bool> for NextFrame {
    /// `true` = another frame as soon as possible.
    fn from(again: bool) -> Self {
        if again {
            Self::After(Duration::ZERO)
        } else {
            Self::Idle
        }
    }
}

impl From<Option<Duration>> for NextFrame {
    /// `BrowserState::next_frame_delay`.
    fn from(delay: Option<Duration>) -> Self {
        delay.map_or(Self::Idle, Self::After)
    }
}

impl NextFrame {
    /// The sooner of two.
    pub fn min(self, other: Self) -> Self {
        match (self, other) {
            (Self::Idle, next) | (next, Self::Idle) => next,
            (Self::After(a), Self::After(b)) => Self::After(a.min(b)),
        }
    }
}

/// Scheduled frames (not input-driven ones) come no faster than this:
/// ~60 fps for `requestAnimationFrame` pages.
const MIN_FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// One frame's drawing surface. Sizes are in CSS px (logical): lay out and
/// build display lists against `width` × `height`, then hand the commands to
/// `present`, which scales them by the window's device pixel ratio and
/// paints the physical buffer. Mouse positions in `WindowInput` are logical
/// too. On a Retina display `scale` is 2: a 1280-px-wide window is 2560
/// physical pixels, and without this the page would lay out at 2560 CSS px
/// with half-size text.
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    /// Ms since the window opened, at this frame's start — the caret
    /// blink clock (`BrowserState::set_caret_clock`). Wall time: for what
    /// the window paints only, never for what an agent observes.
    pub clock_ms: u64,
    /// The OS appearance as winit reports it (`None` = unknown). The
    /// palette's theme is already set from it for this frame; an embedder
    /// with its own appearance setting (`mb-mcp --window`) overrides it.
    pub system_dark: Option<bool>,
    physical_width: usize,
    physical_height: usize,
    canvas: &'a mut Canvas,
    ime: Option<ImeSetting>,
    restart_ime: bool,
    close: bool,
    after_present: Vec<Box<dyn FnOnce()>>,
}

/// The input method as a frame asks for it (compat round 5 1e): on or off,
/// and the text cursor's rectangle in CSS px (the IME puts its candidate
/// window next to it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImeSetting {
    pub allowed: bool,
    /// `(x, y, width, height)`.
    pub cursor: Option<(f32, f32, f32, f32)>,
}

impl Frame<'_> {
    /// Run `work` once this frame is on screen — before the next one is
    /// built (compat round 8 1d: freeing the view a rebuild let go of,
    /// `BrowserState::take_retired_view`, without holding the frame).
    pub fn after_present(&mut self, work: impl FnOnce() + 'static) {
        self.after_present.push(Box::new(work));
    }

    /// Turn the input method on or off for the window and say where the
    /// text goes (compat round 5 1e, D8): on while something that takes
    /// typed text has focus — off for a password field, where Chrome turns
    /// it off too (the OS candidate window would show it in the clear).
    /// The shell applies it after the frame, only when it changed. Not
    /// called = off.
    pub fn set_ime(&mut self, allowed: bool, cursor: Option<(f32, f32, f32, f32)>) {
        self.ime = Some(ImeSetting { allowed, cursor });
    }

    /// What takes the text is another thing now (another tab, another
    /// field, another address in the bar), whatever
    /// `set_ime` says of it: an input method that is composing must not go
    /// on there. It is turned off and on again, and if it still hands over
    /// what it had composed, that is dropped — the text is already where it
    /// was typed.
    pub fn restart_ime(&mut self) {
        self.restart_ime = true;
    }

    /// Close the window after this frame.
    pub fn close_window(&mut self) {
        self.close = true;
    }

    /// Paint `commands` (CSS px) into the window. Only what changed since
    /// the last presented frame is rasterised — nothing at all for the
    /// same list (a timer that changed nothing), a small area for a caret
    /// toggle — and the window is presented only when pixels changed.
    pub fn present(&mut self, commands: &[DisplayCommand]) {
        self.canvas.paint(
            commands,
            self.physical_width,
            self.physical_height,
            self.scale,
        );
    }

    /// [`Self::present`] for a frame whose page part is kept apart
    /// (`BrowserState::display_scene`): a scroll moves the pixels already
    /// in the window and rasters only the band it uncovered (compat round
    /// 7 4a).
    pub fn present_scene(&mut self, scene: &FrameScene) {
        self.canvas
            .paint_scene(scene, self.physical_width, self.physical_height, self.scale);
    }
}

/// The last presented frame: its pixels (the window's buffer contents) and
/// the scene they came from, so the next frame can repaint only what
/// differs (`render::damage_between`) — or, when the page only scrolled,
/// move the pixels it has and raster the band the scroll uncovered (compat
/// round 7 4a). Public for the headless frame replay
/// (`examples/frame_replay.rs`), which paints the same way.
#[derive(Default)]
pub struct Canvas {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    scale: f32,
    /// The fonts the pixels were drawn with: the same text in others is
    /// the same scene.
    fonts: u64,
    /// `None` = the pixels are not a known frame: repaint everything.
    last: Option<FrameScene>,
    /// Pixels changed since the window was last presented.
    dirty: bool,
    /// What the last `paint` did — for the frame replay's report.
    report: PaintReport,
}

/// What one [`Canvas::paint_scene`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PaintReport {
    /// Device pixels rasterised (regions may overlap; a full raster is
    /// the whole surface).
    pub rastered: usize,
    /// The page's pixels were moved by this many device rows (a scroll
    /// blit); 0 = not moved.
    pub moved_rows: i64,
}

/// Device pixels added around a damaged area (edge rounding).
const DAMAGE_PAD: f32 = 2.0;

/// How a frame is brought onto the canvas.
#[derive(Debug, PartialEq)]
enum Repaint {
    /// The pixels stand (same scene, or changes only off screen).
    Nothing,
    Full,
    /// Move the page band's rows by `shift` device rows (`0` = no move),
    /// then raster these regions.
    Regions {
        shift: i64,
        regions: Vec<PixelRegion>,
    },
}

impl Canvas {
    /// Forget the last frame: the next one repaints and presents in full
    /// (the window's own contents may have been lost).
    fn invalidate(&mut self) {
        self.last = None;
    }

    /// What the last paint did.
    pub fn report(&self) -> PaintReport {
        self.report
    }

    /// Paint one flat list (no page part to move).
    pub fn paint(&mut self, commands: &[DisplayCommand], width: usize, height: usize, scale: f32) {
        self.paint_scene(
            &FrameScene::from_commands(commands.to_vec()),
            width,
            height,
            scale,
        );
    }

    pub fn paint_scene(&mut self, scene: &FrameScene, width: usize, height: usize, scale: f32) {
        self.report = PaintReport::default();
        let fonts = fonts_key();
        let same_surface = self.fonts == fonts
            && self.width == width
            && self.height == height
            && self.scale == scale
            && self.pixels.len() == width * height;
        // Out of here while it is painted: should that panic, the pixels are
        // not a known frame.
        let last = self.last.take();
        let plan = match &last {
            Some(last) if same_surface && last.document == scene.document => {
                plan_repaint(last, scene, width, height, scale)
            }
            _ => Repaint::Full,
        };
        match plan {
            Repaint::Nothing => {
                self.last = last
                    .filter(|last| last == scene)
                    .or_else(|| Some(scene.clone()));
                return;
            }
            Repaint::Full => {
                self.pixels.resize(width * height, 0);
                // What is outside the window is left out before its text is
                // shaped: a long page's costs hundreds of milliseconds, and
                // the shaped runs of a few such tabs push each other out of
                // the cache.
                let window = PixelRegion {
                    x0: 0,
                    y0: 0,
                    x1: width,
                    y1: height,
                };
                paint_region(scene, scale, width, height, &mut self.pixels, window);
                self.report.rastered = width * height;
            }
            Repaint::Regions { shift, regions } => {
                if shift != 0 {
                    let top = (scene.page_top * scale).round() as usize;
                    shift_rows(&mut self.pixels, width, top, height, shift);
                    self.report.moved_rows = shift;
                }
                for region in regions {
                    paint_region(scene, scale, width, height, &mut self.pixels, region);
                    self.report.rastered += region.area();
                }
            }
        }
        self.width = width;
        self.height = height;
        self.scale = scale;
        self.fonts = fonts;
        self.last = Some(scene.clone());
        self.dirty = true;
    }
}

/// Raster `scene` inside `region` only: the commands that can reach it
/// are cut out in CSS px first (page part in page coordinates), so a band
/// of a long page translates and scales a band's worth of commands.
fn paint_region(
    scene: &FrameScene,
    scale: f32,
    width: usize,
    height: usize,
    pixels: &mut [u32],
    region: PixelRegion,
) {
    let area = Rect {
        x: region.x0 as f32 / scale,
        y: region.y0 as f32 / scale,
        width: region.width() as f32 / scale,
        height: region.height() as f32 / scale,
    };
    let mut commands = translate(
        cull_to(
            &scene.page,
            Rect {
                y: area.y - scene.page_y,
                ..area
            },
        ),
        0.0,
        scene.page_y,
    );
    commands.extend(cull_to(&scene.overlay, area));
    let commands = scale_display_list(&commands, scale);
    rasterize_region_into(&commands, width, height, pixels, region);
}

/// Move rows `top..height` of a `width`-wide buffer by `shift` rows (down
/// when positive); the rows uncovered keep stale pixels for the caller to
/// raster.
fn shift_rows(pixels: &mut [u32], width: usize, top: usize, height: usize, shift: i64) {
    let rows = height - top;
    let by = shift.unsigned_abs() as usize;
    if by >= rows {
        return;
    }
    if shift > 0 {
        pixels.copy_within(top * width..(height - by) * width, (top + by) * width);
    } else {
        pixels.copy_within((top + by) * width..height * width, top * width);
    }
}

/// How to bring the canvas from `last` to `new` (same surface).
///
/// Without a scroll: the page parts and the overlays are diffed apart
/// (`damage_between` on each — any order-preserving pairing of equal
/// commands is sound, and the page part keeps its place in front of the
/// overlay), the page's damage moved to the window by `page_y`.
///
/// A scroll (`page_y` moved by a whole number of device rows) moves the
/// page band's pixels instead (compat round 7 4a) when that is sound:
/// - the overlay covers the band above the page area with opaque rects
///   on both frames (the chrome strip), so nothing under it shows and the
///   rows there are never moved;
/// - the page parts are diffed in page coordinates — the same commands
///   at the new offset pair up, what really changed (a pinned box that
///   stayed in the window while the page moved, a scroll container, a
///   hover) does not and is repainted at its old (moved) and new places;
/// - every overlay command over the page area is repainted at its old
///   (moved) place and its new one;
/// - the band the scroll uncovered (plus `DAMAGE_PAD`) is rastered.
///
/// Anything else — a resize, a fractional move, a move of a whole page
/// area or more, an overlay that isn't opaque over the chrome — is a full
/// raster, as is a plan whose regions add up to more than half the frame.
fn plan_repaint(
    last: &FrameScene,
    new: &FrameScene,
    width: usize,
    height: usize,
    scale: f32,
) -> Repaint {
    let mut areas: Vec<Rect> = Vec::new();
    // The page's damage moved to the window (cut at `page_floor`: above
    // it an opaque chrome hides the page), and the overlay's.
    let diffs = |areas: &mut Vec<Rect>, page_floor: f32| -> bool {
        for (damage, dy, floor) in [
            (
                damage_between(&last.page, &new.page),
                new.page_y,
                page_floor,
            ),
            (
                damage_between(&last.overlay, &new.overlay),
                0.0,
                f32::NEG_INFINITY,
            ),
        ] {
            match damage {
                Damage::None => {}
                Damage::Full => return false,
                Damage::Rect(rect) => {
                    let y = rect.y + dy;
                    let bottom = y + rect.height;
                    if bottom > floor {
                        let y = y.max(floor);
                        areas.push(Rect {
                            y,
                            height: bottom - y,
                            ..rect
                        });
                    }
                }
            }
        }
        true
    };
    let moved = new.page_y - last.page_y;
    let mut shift = 0i64;
    if moved == 0.0 {
        if !diffs(&mut areas, f32::NEG_INFINITY) {
            return Repaint::Full;
        }
        if areas.is_empty() {
            return Repaint::Nothing;
        }
    } else {
        let rows = moved * scale;
        let top = new.page_top * scale;
        let page_rows = height as f32 - top;
        if new.page_top != last.page_top
            || new.page_top <= 0.0
            || (rows - rows.round()).abs() > 1e-3
            || (top - top.round()).abs() > 1e-3
            || rows.abs() >= page_rows
            || !covers_opaquely(&last.overlay, width as f32 / scale, last.page_top)
            || !covers_opaquely(&new.overlay, width as f32 / scale, new.page_top)
        {
            return Repaint::Full;
        }
        shift = rows.round() as i64;
        let css_width = width as f32 / scale;
        // The uncovered band, in CSS px.
        let band_height = moved.abs() + 2.0 * DAMAGE_PAD / scale;
        let band_y = if moved > 0.0 {
            new.page_top
        } else {
            height as f32 / scale - band_height
        };
        areas.push(Rect {
            x: 0.0,
            y: band_y,
            width: css_width,
            height: band_height,
        });
        // Both overlays are opaque over the chrome band (checked above).
        if !diffs(&mut areas, new.page_top) {
            return Repaint::Full;
        }
        // Overlay commands over the page area: their pixels moved with the
        // page — repaint where they went and where they are now.
        // Only what the old one painted in the page band moved (rows above
        // it stay); the chrome strip never paints there.
        let top = new.page_top;
        for (scene, dy) in [(last, moved), (new, 0.0)] {
            let embedded = &scene.overlay[scene.chrome_len.min(scene.overlay.len())..];
            match area_below(embedded, top) {
                Err(()) => return Repaint::Full,
                Ok(None) => {}
                Ok(Some(rect)) => {
                    let y = rect.y.max(top) + dy;
                    let bottom = rect.y + rect.height + dy;
                    if bottom > top {
                        let y = y.max(top);
                        areas.push(Rect {
                            y,
                            height: bottom - y,
                            ..rect
                        });
                    }
                }
            }
        }
    }
    let mut regions = Vec::new();
    let mut total = 0;
    for rect in areas {
        let device = Rect {
            x: rect.x * scale,
            y: rect.y * scale,
            width: rect.width * scale,
            height: rect.height * scale,
        };
        if let Some(region) = PixelRegion::covering(device, DAMAGE_PAD, width, height) {
            total += region.area();
            regions.push(region);
        }
    }
    // A big change costs about a full repaint anyway.
    if total * 2 > width * height {
        return Repaint::Full;
    }
    if regions.is_empty() && shift == 0 {
        // Changes only off screen: the pixels stand.
        return Repaint::Nothing;
    }
    Repaint::Regions { shift, regions }
}

/// Whether opaque full-width rects at the top level of `commands` cover
/// the window's band `0..top` (CSS px): the chrome strip, painted over the
/// page, hides whatever the page draws there.
fn covers_opaquely(commands: &[DisplayCommand], width: f32, top: f32) -> bool {
    let mut spans: Vec<(f32, f32)> = commands
        .iter()
        .filter_map(|command| match command {
            DisplayCommand::SolidRect(color, rect)
                if color.a == 255 && rect.x <= 0.0 && rect.x + rect.width >= width =>
            {
                Some((rect.y, rect.y + rect.height))
            }
            _ => None,
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = 0.0f32;
    for (y0, y1) in spans {
        if y0 > covered {
            break;
        }
        covered = covered.max(y1);
    }
    covered >= top
}

/// The union of what `commands` may paint below window row `top` (CSS
/// px); `Err` when a command's bounds are unknown.
fn area_below(commands: &[DisplayCommand], top: f32) -> Result<Option<Rect>, ()> {
    let mut area: Option<Rect> = None;
    for command in commands {
        let Some(bounds) = painted_bounds(command) else {
            return Err(());
        };
        if bounds.y + bounds.height <= top || bounds.width <= 0.0 || bounds.height <= 0.0 {
            continue;
        }
        area = Some(match area {
            None => bounds,
            Some(acc) => {
                let x = acc.x.min(bounds.x);
                let y = acc.y.min(bounds.y);
                Rect {
                    x,
                    y,
                    width: (acc.x + acc.width).max(bounds.x + bounds.width) - x,
                    height: (acc.y + acc.height).max(bounds.y + bounds.height) - y,
                }
            }
        });
    }
    Ok(area)
}

/// Cross-thread wake-up handle. Workers (currently just the navigation
/// loader) call `wake()` after they finish so the shell promptly
/// schedules a redraw — that's what lets `wants_continuous_redraw`
/// drop the `pending_navigation.is_some()` arm and idle at 0% CPU
/// while a fetch is in flight. `as_arc` packages the proxy into the
/// `Arc<dyn Fn() + Send + Sync>` shape `BrowserState` stores.
#[derive(Clone)]
pub struct WakeHandle {
    proxy: EventLoopProxy<()>,
}

impl WakeHandle {
    /// Package the proxy into the `Arc<dyn Fn() + Send + Sync>` shape
    /// `BrowserState` stores so it can hand the hook to worker
    /// threads. Send may fail if the event loop has already exited
    /// (e.g. user closed the window mid-fetch); the closure drops the
    /// error since there is nothing left to redraw.
    pub fn as_arc(&self) -> Arc<dyn Fn() + Send + Sync> {
        let proxy = self.proxy.clone();
        Arc::new(move || {
            let _ = proxy.send_event(());
        })
    }
}

/// The per-frame closure builds its scene at the frame's logical size and
/// paints it with `Frame::present`, then returns when the browser wants
/// its next frame without input (`NextFrame`): the shell sleeps until then
/// (`ControlFlow::WaitUntil`), or until real input with `Idle` — idle CPU
/// stays near 0% while a caret blinks or a timer ticks. The `wake` handle is the same on
/// every invocation; callers typically register it with their state
/// on the first frame so background workers can poke the shell when
/// they finish.
pub fn run<F>(
    title: &str,
    initial_width: usize,
    initial_height: usize,
    build_scene: F,
) -> Result<()>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    let (escape_quits, tabs, own_stderr) = (true, false, true);
    open_window(
        title,
        initial_width,
        initial_height,
        escape_quits,
        tabs,
        own_stderr,
        build_scene,
    )
}

/// `run` for a window with tabs: Escape is the page's, the tab
/// shortcuts come as `WindowInput::tab_key`, and input that arrives while a
/// slow frame is drawn keeps its order (`PendingInput::split_frame`) — also
/// a click that began and ended in it. (What comes up in that frame, right
/// where the person clicked, gets the click, unless the window sees to it:
/// `WindowInput::came`.) The other windows let such a click go.
/// `own_stderr`: only the person at the window reads it, so that `MB_IME_TRACE`
/// may print what they type.
pub fn run_tabs<F>(
    title: &str,
    initial_width: usize,
    initial_height: usize,
    own_stderr: bool,
    build_scene: F,
) -> Result<()>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    open_window(
        title,
        initial_width,
        initial_height,
        false,
        true,
        own_stderr,
        build_scene,
    )
}

fn open_window<F>(
    title: &str,
    initial_width: usize,
    initial_height: usize,
    escape_quits: bool,
    tabs: bool,
    own_stderr: bool,
    build_scene: F,
) -> Result<()>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    let event_loop = EventLoop::new().context("create event loop")?;
    // `Wait` lets winit block on the next real event when no animation
    // is pending. The shell explicitly schedules redraws via
    // `request_redraw` for input events (keyboard / mouse / scroll /
    // resize), for time-driven UI (caret blink, JS timers) when the
    // closure asks for one — see `App::about_to_wait` — and via the
    // `UserEvent` arm below when a background worker pokes the proxy.
    event_loop.set_control_flow(ControlFlow::Wait);
    let wake = WakeHandle {
        proxy: event_loop.create_proxy(),
    };
    let mut app = App::new(
        title.to_string(),
        initial_width as u32,
        initial_height as u32,
        build_scene,
        wake,
    );
    app.escape_quits = escape_quits;
    app.pending.ordered = tabs;
    app.ime_trace = own_stderr && std::env::var_os("MB_IME_TRACE").is_some();
    event_loop.run_app(&mut app).context("run event loop")?;
    if let Some(err) = app.error.take() {
        return Err(err);
    }
    Ok(())
}

struct App<F>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    title: String,
    initial_size: (u32, u32),
    build_scene: F,
    wake: WakeHandle,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    pending: PendingInput,
    /// What the last frame asked for, and when it started.
    next_frame: NextFrame,
    frame_started: Instant,
    /// The window opened: `Frame::clock_ms` counts from here.
    epoch: Instant,
    /// The last presented frame (partial repaints).
    canvas: Canvas,
    /// A redraw we asked for is pending. A `RedrawRequested` without one
    /// came from the OS (an expose): the window may have lost its
    /// contents, so that frame presents in full.
    redraw_requested: std::cell::Cell<bool>,
    escape_quits: bool,
    /// The last frame closed the window (`Frame::close_window`).
    closing: bool,
    error: Option<anyhow::Error>,
    /// What the window's IME was last set to.
    ime_applied: Option<ImeSetting>,
    /// `MB_IME_TRACE=1`: every IME and key event to stderr (the GUI check
    /// of compat round 5 1e — does macOS also send a commit as key text?).
    ime_trace: bool,
    /// What the IME was composing when it was restarted: not to be taken
    /// if it still commits it.
    stale_commit: Option<String>,
}

/// How far the pointer may move in a click of the middle button (CSS px).
const MIDDLE_SLOP: f32 = 5.0;

/// What came while a frame was drawn is handed over within this long after it.
/// (Nobody presses sooner what they see come up.)
const HANDED_OVER: Duration = Duration::from_millis(100);

#[derive(Default)]
struct PendingInput {
    typed: String,
    enter_pressed: bool,
    backspace_pressed: bool,
    focus_address_bar: bool,
    back_pressed: bool,
    forward_pressed: bool,
    scroll_y: f32,
    move_up: bool,
    move_down: bool,
    page_up_pressed: bool,
    page_down_pressed: bool,
    tab_pressed: bool,
    escape_pressed: bool,
    mouse_position: Option<(f32, f32)>,
    left_held: bool,
    /// Where the middle button went down (physical pixels).
    middle_down: Option<((f32, f32), Instant)>,
    middle_clicked: bool,
    modifiers: ModifiersState,
    ime: Vec<ImeEvent>,
    /// The IME is composing (its last preedit wasn't empty): key text is
    /// the IME's then, not typing (D8).
    composing: bool,
    /// The composing text itself.
    preedit: String,
    /// It was, by what the frames so far have taken.
    composing_taken: bool,
    tab_key: Option<TabKey>,
    /// The window has tabs (`run_tabs`): input keeps its order.
    ordered: bool,
    /// The button as the last frame's input had it.
    last_left_down: bool,
    /// Input that came before all this and has a frame of its own
    /// (`split_frame`).
    earlier: VecDeque<WindowInput>,
    /// What comes until the first came after the second, when the last frame
    /// began.
    late: Option<(Instant, Instant)>,
    /// `WindowInput::came`.
    came: Option<Instant>,
}

impl PendingInput {
    /// What comes next is not to share a frame with the input waiting for
    /// one: it may be for another tab, or undo it (a release its press).
    /// That input gets a frame of its own, before it.
    fn split_frame(&mut self, scale: f32) {
        if self.ordered && self.has_input() {
            let input = self.drain_for_frame(scale);
            self.earlier.push_back(input);
        }
    }

    /// A frame that began at `started` is on screen now, and nothing holds up what
    /// came meanwhile any more.
    fn frame_shown(&mut self, started: Instant) {
        let now = Instant::now();
        self.late = Some((now + (now - started).min(HANDED_OVER), started));
    }

    /// When what the window hands over now came.
    fn arrival(&self) -> Instant {
        let now = Instant::now();
        let late = self.late.filter(|(until, _)| now < *until);
        late.map_or(now, |(_, started)| started)
    }

    /// A press or a key comes.
    fn note_when(&mut self) {
        let arrival = self.arrival();
        self.came.get_or_insert(arrival);
    }

    /// The pointer goes elsewhere or the wheel turns: a press or release no
    /// frame has seen yet stays where it was, and before it.
    fn settle_button(&mut self, scale: f32) {
        if self.left_held != self.last_left_down || self.middle_clicked {
            self.split_frame(scale);
        }
    }

    /// A key that is no tab shortcut, and the `text` it writes.
    fn press_key(&mut self, key: &Key, text: &str, repeat: bool, scale: f32) {
        let cmd_or_ctrl = self.modifiers.super_key() || self.modifiers.control_key();
        let alt = self.modifiers.alt_key();
        let pressed: Option<fn(&mut Self) -> &mut bool> = match key {
            Key::Named(NamedKey::Escape) if !repeat => Some(|p| &mut p.escape_pressed),
            Key::Named(NamedKey::Enter) if !repeat => Some(|p| &mut p.enter_pressed),
            // Backspace: minifb used `KeyRepeat::Yes`, so we accept repeats too.
            Key::Named(NamedKey::Backspace) => Some(|p| &mut p.backspace_pressed),
            Key::Named(NamedKey::ArrowUp) => Some(|p| &mut p.move_up),
            Key::Named(NamedKey::ArrowDown) => Some(|p| &mut p.move_down),
            Key::Named(NamedKey::ArrowLeft) if alt && !repeat => Some(|p| &mut p.back_pressed),
            Key::Named(NamedKey::ArrowRight) if alt && !repeat => Some(|p| &mut p.forward_pressed),
            Key::Named(NamedKey::Tab) if !repeat => Some(|p| &mut p.tab_pressed),
            Key::Named(NamedKey::PageUp) if !repeat => Some(|p| &mut p.page_up_pressed),
            Key::Named(NamedKey::PageDown) if !repeat => Some(|p| &mut p.page_down_pressed),
            Key::Character(c) if cmd_or_ctrl && !repeat => match c.as_str() {
                s if s.eq_ignore_ascii_case("l") => Some(|p| &mut p.focus_address_bar),
                "[" => Some(|p| &mut p.back_pressed),
                "]" => Some(|p| &mut p.forward_pressed),
                _ => None,
            },
            _ => None,
        };
        if let Some(pressed) = pressed {
            // Held down on a slow page: no more of them than frames, or they go
            // on long after it is let go.
            if repeat && self.ordered && (*pressed(self) || !self.earlier.is_empty()) {
                return;
            }
            // (An Enter that ends a composition is the input method's, which
            // the frame sees by what came with it.)
            let ends_composition = key == &Key::Named(NamedKey::Enter) && !self.ime.is_empty();
            if !ends_composition || self.has_key() {
                self.split_frame(scale);
            }
            self.note_when();
            *pressed(self) = true;
            return;
        }

        // Typed-char accumulation mirrors minifb's `InputCallback::add_char`:
        // only printable Unicode, and never while a chord modifier is engaged
        // — nor while the IME is composing (its keys are its own, D8).
        let writes = !cmd_or_ctrl && !alt && !self.composing;
        if writes && text.chars().any(|ch| !ch.is_control()) && self.has_key() {
            self.split_frame(scale);
        }
        self.note_when();
        if writes {
            self.typed
                .extend(text.chars().filter(|ch| !ch.is_control()));
        }
    }

    /// The input method's: a frame has it before its keys and text.
    fn push_ime(&mut self, event: ImeEvent, scale: f32) {
        if !self.typed.is_empty() || self.has_key() {
            self.split_frame(scale);
        }
        self.ime.push(event);
    }

    /// The middle button: a click if it goes up about where it went down, for
    /// what showed then.
    fn press_middle(&mut self, down: bool, scale: f32) {
        let near = |a: (f32, f32), b: (f32, f32)| {
            (a.0 - b.0).abs() <= MIDDLE_SLOP * scale && (a.1 - b.1).abs() <= MIDDLE_SLOP * scale
        };
        if down {
            self.middle_down = self.mouse_position.map(|at| (at, self.arrival()));
        } else if let Some(((down, came), up)) = self.middle_down.take().zip(self.mouse_position)
            && near(down, up)
        {
            self.split_frame(scale);
            self.came.get_or_insert(came);
            self.middle_clicked = true;
        }
    }

    /// The key that makes a click open a link in a tab behind.
    fn command_held(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        }
    }

    /// The pointer is at `to` (physical pixels).
    fn move_pointer(&mut self, to: Option<(f32, f32)>, scale: f32) {
        if to != self.mouse_position {
            self.settle_button(scale);
        }
        self.mouse_position = to;
    }

    /// The next frame's input.
    fn next_input(&mut self, scale: f32) -> WindowInput {
        let earlier = self.earlier.pop_front();
        let input = earlier.unwrap_or_else(|| self.drain_for_frame(scale));
        if let Some(event) = input.ime.last() {
            self.composing_taken = matches!(event, ImeEvent::Preedit(t, _) if !t.is_empty());
        }
        input
    }

    /// The last frame took only a part of what had come: another is due.
    fn wants_frame(&self) -> bool {
        !self.earlier.is_empty() || self.has_input()
    }

    /// What was composing for the last frame is not to go on
    /// ([`Frame::restart_ime`]): what came of it since is dropped. Whether it
    /// still is composing, and has to be stopped.
    fn stop_composing(&mut self) -> bool {
        if !std::mem::take(&mut self.composing_taken) {
            return false;
        }
        let earlier = self.earlier.iter_mut().map(|input| &mut input.ime);
        let mut emptied = false;
        for events in earlier.chain([&mut self.ime]) {
            while let Some(event) = events.first() {
                match event {
                    ImeEvent::Preedit(text, _) if !text.is_empty() && emptied => return false,
                    ImeEvent::Preedit(text, _) => emptied = text.is_empty(),
                    // (An empty preedit comes before it.)
                    ImeEvent::Commit(_) | ImeEvent::Disabled => {
                        events.remove(0);
                        return false;
                    }
                }
                events.remove(0);
            }
        }
        self.composing
    }

    /// Something a frame must see is waiting: a key, a wheel step, or the
    /// button in another place than the last frame had it.
    fn has_input(&self) -> bool {
        !self.typed.is_empty()
            || !self.ime.is_empty()
            || self.tab_key.is_some()
            || self.left_held != self.last_left_down
            || self.middle_clicked
            || self.scroll_y != 0.0
            || self.has_key()
    }

    /// One of the keys that write no text.
    fn has_key(&self) -> bool {
        self.enter_pressed
            || self.backspace_pressed
            || self.focus_address_bar
            || self.back_pressed
            || self.forward_pressed
            || self.move_up
            || self.move_down
            || self.page_up_pressed
            || self.page_down_pressed
            || self.tab_pressed
            || self.escape_pressed
    }

    // Pointer positions arrive in physical pixels; the page works in CSS px.
    fn drain_for_frame(&mut self, scale: f32) -> WindowInput {
        let last_left_down = std::mem::replace(&mut self.last_left_down, self.left_held);
        WindowInput {
            typed: std::mem::take(&mut self.typed),
            enter_pressed: std::mem::take(&mut self.enter_pressed),
            backspace_pressed: std::mem::take(&mut self.backspace_pressed),
            focus_address_bar: std::mem::take(&mut self.focus_address_bar),
            back_pressed: std::mem::take(&mut self.back_pressed),
            forward_pressed: std::mem::take(&mut self.forward_pressed),
            scroll_y: std::mem::take(&mut self.scroll_y),
            move_up: std::mem::take(&mut self.move_up),
            move_down: std::mem::take(&mut self.move_down),
            page_up_pressed: std::mem::take(&mut self.page_up_pressed),
            page_down_pressed: std::mem::take(&mut self.page_down_pressed),
            mouse_position: self.mouse_position.map(|(x, y)| (x / scale, y / scale)),
            left_mouse_pressed: self.left_held && !last_left_down,
            left_mouse_held: self.left_held,
            tab_pressed: std::mem::take(&mut self.tab_pressed),
            // Only set when Escape doesn't quit (`run_tabs`).
            escape_pressed: std::mem::take(&mut self.escape_pressed),
            // Everything the window delivers came from the person at it.
            from_agent: false,
            // The agent's exact scroll moves; a person scrolls by wheel.
            scroll_moves: Vec::new(),
            scroll_moves_generation: 0,
            ime: std::mem::take(&mut self.ime),
            tab_key: self.tab_key.take(),
            command_held: self.command_held(),
            middle_clicked: std::mem::take(&mut self.middle_clicked),
            came: self.came.take(),
        }
    }
}

impl<F> App<F>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    fn new(title: String, w: u32, h: u32, build_scene: F, wake: WakeHandle) -> Self {
        Self {
            title,
            initial_size: (w, h),
            build_scene,
            wake,
            window: None,
            surface: None,
            pending: PendingInput::default(),
            // The first frame is unconditionally requested from `resumed`,
            // and that frame's closure reports back what to do next.
            next_frame: NextFrame::Idle,
            frame_started: Instant::now(),
            epoch: Instant::now(),
            canvas: Canvas::default(),
            redraw_requested: std::cell::Cell::new(false),
            escape_quits: true,
            closing: false,
            error: None,
            ime_applied: None,
            ime_trace: false,
            stale_commit: None,
        }
    }

    fn scale(&self) -> f32 {
        self.window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32)
    }

    fn split_frame(&mut self) {
        self.pending.split_frame(self.scale());
    }

    fn move_pointer(&mut self, to: Option<(f32, f32)>) {
        self.pending.move_pointer(to, self.scale());
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, err: anyhow::Error) {
        self.error = Some(err);
        event_loop.exit();
    }

    fn request_redraw(&self) {
        if let Some(window) = self.window.as_ref() {
            self.redraw_requested.set(true);
            window.request_redraw();
        }
    }
}

impl<F> ApplicationHandler for App<F>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(LogicalSize::new(self.initial_size.0, self.initial_size.1));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => return self.fail(event_loop, anyhow::Error::new(e).context("create window")),
        };
        let context = match SbContext::new(window.clone()) {
            Ok(c) => c,
            Err(e) => return self.fail(event_loop, anyhow!("softbuffer context: {e}")),
        };
        let surface = match Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(e) => return self.fail(event_loop, anyhow!("softbuffer surface: {e}")),
        };
        self.window = Some(window);
        self.surface = Some(surface);
        self.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // Every input branch that updates `pending` also schedules a
        // redraw — without this the shell sits on `ControlFlow::Wait`
        // forever and the user's keystroke / click never reaches a
        // frame. `ModifiersChanged` is the lone exception: it just
        // tracks the chord state for the next keyboard event and has
        // no visible effect on its own.
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(mods) => {
                // (A click no frame has seen yet had the keys it had.)
                self.pending.settle_button(self.scale());
                self.pending.modifiers = mods.state();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if self.ime_trace {
                    // Key text only while IME is allowed (a non-password text
                    // field has focus): a password field's keys must not reach
                    // any log (AGENTS.md — password values are never kept).
                    let typing_allowed = self.ime_applied.is_some_and(|a| a.allowed);
                    if typing_allowed {
                        eprintln!(
                            "[ime] key {:?} text={:?} state={:?} composing={}",
                            event.logical_key, event.text, event.state, self.pending.composing
                        );
                    } else {
                        eprintln!(
                            "[ime] key <redacted> state={:?} composing={}",
                            event.state, self.pending.composing
                        );
                    }
                }
                self.handle_keyboard(event_loop, event);
                self.request_redraw();
            }
            WindowEvent::Ime(ime) => {
                if self.ime_trace {
                    if self.ime_applied.is_some_and(|a| a.allowed) {
                        eprintln!("[ime] {ime:?}");
                    } else {
                        eprintln!("[ime] <redacted> (IME not allowed here)");
                    }
                }
                let scale = self.scale();
                let has_text = matches!(&ime, Ime::Preedit(t, _) | Ime::Commit(t) if !t.is_empty());
                match ime {
                    Ime::Enabled => {}
                    Ime::Preedit(text, cursor) => {
                        self.pending.composing = !text.is_empty();
                        // (An empty one comes before every commit.)
                        if self.pending.composing {
                            self.stale_commit = None;
                        }
                        self.pending.preedit.clone_from(&text);
                        self.pending
                            .push_ime(ImeEvent::Preedit(text, cursor), scale);
                    }
                    Ime::Commit(text) => {
                        self.pending.composing = false;
                        if self.stale_commit.take().as_ref() != Some(&text) {
                            self.pending.push_ime(ImeEvent::Commit(text), scale);
                        }
                    }
                    Ime::Disabled => {
                        self.pending.composing = false;
                        self.pending.push_ime(ImeEvent::Disabled, scale);
                    }
                }
                if has_text {
                    self.pending.note_when();
                }
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.move_pointer(Some((position.x as f32, position.y as f32)));
                self.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                self.move_pointer(None);
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                // A press may be on a tab, after keys for the page; a
                // release, after a press no frame has seen yet.
                self.split_frame();
                self.pending.note_when();
                self.pending.left_held = state == ElementState::Pressed;
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Middle,
                ..
            } => {
                let down = state == ElementState::Pressed;
                self.pending.press_middle(down, self.scale());
                self.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // PixelDelta arrives from precise input devices (trackpads).
                    // 20 px per "line" roughly matches what minifb returned.
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 20.0,
                };
                self.pending.settle_button(self.scale());
                self.pending.scroll_y += dy;
                self.request_redraw();
            }
            // The OS appearance changed: repaint the chrome in it.
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::ThemeChanged(_) => {
                self.request_redraw();
            }
            // Visible again: the contents may be gone (not on macOS, where
            // the layer keeps them — a full repaint is cheap insurance).
            WindowEvent::Occluded(false) => {
                self.canvas.invalidate();
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.redraw() {
                    self.fail(event_loop, err);
                }
                if self.closing {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: ()) {
        // A background worker (currently just the navigation loader)
        // pinged the proxy from off-thread because something it owns
        // is now ready to be picked up by the next frame. We don't
        // care which worker — just schedule one redraw so the closure
        // runs and drains whatever channel it owns.
        self.request_redraw();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Sleep until the last frame's `NextFrame` is due — the next caret
        // toggle, JS timer deadline, or (rAF) the next frame slot — and on
        // `Idle` until an actual input event (or a worker `user_event`
        // wake). Spinning instead re-rendered the page every frame.
        let flow = match self.next_frame {
            NextFrame::Idle => ControlFlow::Wait,
            NextFrame::After(delay) => {
                let due = self.frame_started + delay.max(MIN_FRAME_INTERVAL);
                if Instant::now() >= due {
                    if !self.redraw_requested.get() {
                        self.request_redraw();
                    }
                    ControlFlow::Wait
                } else {
                    ControlFlow::WaitUntil(due)
                }
            }
        };
        event_loop.set_control_flow(flow);
    }
}

impl<F> App<F>
where
    F: FnMut(&mut Frame<'_>, &WindowInput, &WakeHandle) -> NextFrame,
{
    fn handle_keyboard(&mut self, event_loop: &ActiveEventLoop, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let mods = self.pending.modifiers;
        let repeat = event.repeat;

        if self.pending.ordered
            && let Some(key) = tab_key(&event.logical_key, event.physical_key, mods)
        {
            // Held down: Ctrl+Tab walks on, one tab a frame, and no
            // further once it is let go. Anything else is one press.
            let walks = matches!(key, TabKey::Next | TabKey::Previous);
            let waiting = self.pending.tab_key.is_some() || !self.pending.earlier.is_empty();
            if !repeat || (walks && !waiting) {
                self.split_frame();
                self.pending.tab_key = Some(key);
            }
            return;
        }

        if self.escape_quits && !repeat && event.logical_key == Key::Named(NamedKey::Escape) {
            event_loop.exit();
            return;
        }
        let scale = self.scale();
        let text = event.text.as_deref().unwrap_or_default();
        self.pending
            .press_key(&event.logical_key, text, repeat, scale);
    }

    fn redraw(&mut self) -> Result<()> {
        // Whatever the last frame asked for is answered by this one (a
        // skipped frame — minimised — must not leave a due request behind
        // for `about_to_wait` to spin on).
        self.next_frame = NextFrame::Idle;
        self.frame_started = Instant::now();
        if !self.redraw_requested.replace(false) {
            self.canvas.invalidate();
        }
        let window = self.window.as_ref().ok_or_else(|| anyhow!("no window"))?;
        let surface = self.surface.as_mut().ok_or_else(|| anyhow!("no surface"))?;
        let size = window.inner_size();
        let (Some(width_nz), Some(height_nz)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            // Window minimised or zero-sized: skip this frame.
            return Ok(());
        };
        surface
            .resize(width_nz, height_nz)
            .map_err(|e| anyhow!("softbuffer resize: {e}"))?;

        let scale = window.scale_factor() as f32;
        let system_dark = window
            .theme()
            .map(|theme| theme == winit::window::Theme::Dark);
        mb_render::palette::set_theme(mb_render::palette::Theme::from_system(system_dark));
        let input = self.pending.next_input(scale);

        let mut frame = Frame {
            width: ((size.width as f32) / scale).floor().max(1.0) as usize,
            height: ((size.height as f32) / scale).floor().max(1.0) as usize,
            scale,
            clock_ms: self.epoch.elapsed().as_millis() as u64,
            system_dark,
            physical_width: size.width as usize,
            physical_height: size.height as usize,
            canvas: &mut self.canvas,
            ime: None,
            restart_ime: false,
            close: false,
            after_present: Vec::new(),
        };
        let next_frame = (self.build_scene)(&mut frame, &input, &self.wake);
        let after_present = std::mem::take(&mut frame.after_present);
        self.closing |= frame.close;
        let restart_ime = frame.restart_ime;
        let ime = frame.ime.unwrap_or(ImeSetting {
            allowed: false,
            cursor: None,
        });
        if restart_ime && self.pending.stop_composing() {
            window.set_ime_allowed(false);
            self.pending.composing = false;
            self.stale_commit = Some(std::mem::take(&mut self.pending.preedit));
            self.ime_applied = None;
        }
        if self.ime_applied != Some(ime) {
            if self.ime_applied.map(|a| a.allowed) != Some(ime.allowed) {
                window.set_ime_allowed(ime.allowed);
                if !ime.allowed {
                    self.pending.composing = false;
                    self.pending.composing_taken = false;
                }
                if self.ime_trace {
                    eprintln!("[ime] allowed={}", ime.allowed);
                }
            }
            if let Some((x, y, w, h)) = ime.cursor {
                window.set_ime_cursor_area(LogicalPosition::new(x, y), LogicalSize::new(w, h));
            }
            self.ime_applied = Some(ime);
        }
        self.next_frame = next_frame;
        // Present only when pixels changed. The canvas holds the whole
        // frame (`buffer_mut` contents aren't kept between presents on
        // every platform), so a partial repaint still hands over a full
        // buffer.
        if self.canvas.dirty {
            let mut buffer = surface
                .buffer_mut()
                .map_err(|e| anyhow!("softbuffer buffer: {e}"))?;
            let len = buffer.len().min(self.canvas.pixels.len());
            buffer[..len].copy_from_slice(&self.canvas.pixels[..len]);
            buffer
                .present()
                .map_err(|e| anyhow!("softbuffer present: {e}"))?;
            self.canvas.dirty = false;
        }
        for work in after_present {
            work();
        }
        self.pending.frame_shown(self.frame_started);
        if self.pending.wants_frame() {
            self.request_redraw();
        }
        Ok(())
    }
}

/// The tab shortcut a key press is, if it is one: Cmd on a Mac and Ctrl
/// elsewhere with T, W or a digit; Ctrl+Tab everywhere.
fn tab_key(key: &Key, physical: PhysicalKey, mods: ModifiersState) -> Option<TabKey> {
    let (cmd, ctrl, shift) = (mods.super_key(), mods.control_key(), mods.shift_key());
    if mods.alt_key() {
        return None;
    }
    if matches!(key, Key::Named(NamedKey::Tab)) {
        return (ctrl && !cmd).then_some(if shift {
            TabKey::Previous
        } else {
            TabKey::Next
        });
    }
    // (Not either of them: Ctrl+W deletes a word on a Mac.)
    let chord = if cfg!(target_os = "macos") {
        cmd && !ctrl
    } else {
        ctrl && !cmd
    };
    if !chord || shift {
        return None;
    }
    let Key::Character(typed) = key else {
        return None;
    };
    let typed = typed.chars().next().filter(char::is_ascii);
    // The letter's key when the keyboard is in another script: with Korean
    // on, T can come as "ㅅ".
    let typed = typed.or(match physical {
        PhysicalKey::Code(KeyCode::KeyT) => Some('t'),
        PhysicalKey::Code(KeyCode::KeyW) => Some('w'),
        _ => None,
    })?;
    match typed.to_ascii_lowercase() {
        't' => Some(TabKey::New),
        'w' => Some(TabKey::Close),
        '9' => Some(TabKey::Last),
        digit @ '1'..='8' => Some(TabKey::Nth(digit as usize - '0' as usize)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_render::palette;
    use mb_render::render::rasterize;

    #[test]
    fn tab_shortcuts() {
        let code = |code| PhysicalKey::Code(code);
        let letter = |text: &str| Key::Character(text.into());
        let main = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        let other = main ^ (ModifiersState::SUPER | ModifiersState::CONTROL);
        let shift = ModifiersState::SHIFT;
        let t = |text: &str, mods| tab_key(&letter(text), code(KeyCode::KeyT), mods);
        assert_eq!(t("t", main), Some(TabKey::New));
        // Caps lock; Korean on.
        assert_eq!(t("T", main), Some(TabKey::New));
        assert_eq!(t("ㅅ", main), Some(TabKey::New));
        // Another layout's letter on that key is that letter.
        assert_eq!(t("y", main), None);
        for mods in [
            ModifiersState::empty(),
            other,
            main | other,
            main | shift,
            main | ModifiersState::ALT,
        ] {
            assert_eq!(t("t", mods), None, "{mods:?}");
        }
        let w = code(KeyCode::KeyW);
        assert_eq!(tab_key(&letter("w"), w, main), Some(TabKey::Close));
        let digit = |text: &str| tab_key(&letter(text), code(KeyCode::Digit1), main);
        assert_eq!(digit("1"), Some(TabKey::Nth(1)));
        assert_eq!(digit("8"), Some(TabKey::Nth(8)));
        assert_eq!(digit("9"), Some(TabKey::Last));
        assert_eq!(digit("0"), None);
        let tab = |mods| tab_key(&Key::Named(NamedKey::Tab), code(KeyCode::Tab), mods);
        let ctrl = ModifiersState::CONTROL;
        assert_eq!(tab(ctrl), Some(TabKey::Next));
        assert_eq!(tab(ctrl | shift), Some(TabKey::Previous));
        // Plain Tab walks the page.
        assert_eq!(tab(ModifiersState::empty()), None);
        assert_eq!(tab(shift), None);
    }

    #[test]
    fn a_composition_that_is_not_to_go_on_takes_what_came_of_it_along() {
        let preedit = |text: &str| ImeEvent::Preedit(text.into(), None);
        let commit = |text: &str| ImeEvent::Commit(text.into());
        // What came while the frame that took `하` was drawn; whether the
        // input method is still at it; what the next frame gets.
        type Case = (Vec<Vec<ImeEvent>>, bool, Vec<ImeEvent>);
        let cases: Vec<Case> = vec![
            (vec![], true, vec![]),
            (vec![vec![preedit("한")]], true, vec![]),
            (vec![vec![preedit("한")], vec![preedit("하")]], true, vec![]),
            (vec![vec![preedit(""), commit("하")]], false, vec![]),
            (
                vec![
                    vec![preedit("한")],
                    vec![preedit(""), commit("한"), preedit("ㄱ")],
                ],
                false,
                vec![preedit("ㄱ")],
            ),
            (
                vec![vec![preedit(""), preedit("ㄱ")]],
                false,
                vec![preedit("ㄱ")],
            ),
        ];
        for (later, composing, left) in cases {
            let mut pending = PendingInput {
                ordered: true,
                ime: vec![preedit("하")],
                composing: true,
                ..PendingInput::default()
            };
            pending.next_input(1.0);
            for events in &later {
                pending.split_frame(1.0);
                for event in events {
                    pending.composing = matches!(event, ImeEvent::Preedit(t, _) if !t.is_empty());
                    pending.ime.push(event.clone());
                }
            }
            assert_eq!(pending.stop_composing(), composing, "{later:?}");
            let rest = pending.earlier.iter().flat_map(|input| &input.ime);
            assert!(rest.chain(&pending.ime).eq(&left), "{later:?}");
        }
        // Not composing for that frame: what came since is another.
        let mut pending = PendingInput::default();
        pending.next_input(1.0);
        pending.ime.push(preedit("ㄱ"));
        pending.composing = true;
        assert!(!pending.stop_composing());
        assert_eq!(pending.ime.len(), 1);
    }

    #[test]
    fn input_that_came_in_one_slow_frame_keeps_its_order() {
        let mut pending = PendingInput {
            ordered: true,
            ..PendingInput::default()
        };
        let at = |x: f32| Some((x, 2.0));
        // Typed, pressed at 1, let go at 2, a new tab, typed there, the
        // pointer now at 9.
        pending.typed.push('a');
        pending.move_pointer(at(2.0), 2.0);
        pending.split_frame(2.0);
        pending.left_held = true;
        pending.move_pointer(at(3.0), 2.0);
        pending.move_pointer(at(4.0), 2.0);
        pending.split_frame(2.0);
        pending.left_held = false;
        pending.move_pointer(at(6.0), 2.0);
        pending.split_frame(2.0);
        pending.tab_key = Some(TabKey::New);
        pending.typed.push('b');
        pending.move_pointer(at(18.0), 2.0);
        let mut seen = Vec::new();
        loop {
            let input = pending.next_input(2.0);
            let button = (input.left_mouse_pressed, input.left_mouse_held);
            let x = input.mouse_position.unwrap().0;
            seen.push((input.typed, button, input.tab_key, x));
            if !pending.wants_frame() {
                break;
            }
        }
        let up = (false, false);
        let expected = [
            ("a", up, None, 1.0),
            ("", (true, true), None, 1.0),
            ("", up, None, 2.0),
            ("b", up, Some(TabKey::New), 9.0),
        ];
        let expected = expected.map(|(text, button, key, x)| (text.to_string(), button, key, x));
        assert_eq!(seen, expected);
        // Moving the pointer needs no frame of its own.
        pending.move_pointer(at(3.0), 2.0);
        pending.move_pointer(at(4.0), 2.0);
        assert!(!pending.has_input() && pending.earlier.is_empty());
    }

    #[test]
    fn keys_that_came_in_one_slow_frame_keep_their_order() {
        let mut pending = PendingInput {
            ordered: true,
            ..PendingInput::default()
        };
        let named = |pending: &mut PendingInput, key, repeat| {
            pending.press_key(&Key::Named(key), "", repeat, 1.0);
        };
        let write = |pending: &mut PendingInput, text: &str| {
            for ch in text.chars().map(String::from) {
                pending.press_key(&Key::Character(ch.as_str().into()), &ch, false, 1.0);
            }
        };
        let frames = |pending: &mut PendingInput| {
            let mut seen = Vec::new();
            loop {
                let input = pending.next_input(1.0);
                let keys = [
                    (input.tab_pressed, "<tab>"),
                    (input.backspace_pressed, "<back>"),
                    (input.enter_pressed, "<enter>"),
                ];
                let ime = input.ime.iter().map(|event| match event {
                    ImeEvent::Preedit(text, _) => format!("({text})"),
                    ImeEvent::Commit(text) => format!("[{text}]"),
                    ImeEvent::Disabled => "off".into(),
                });
                let keys = keys.into_iter().filter(|(on, _)| *on).map(|(_, key)| key);
                let typed = input.typed.clone();
                seen.push(
                    ime.chain([typed])
                        .chain(keys.map(String::from))
                        .collect::<String>(),
                );
                if !pending.wants_frame() {
                    return seen;
                }
            }
        };
        write(&mut pending, "kim");
        named(&mut pending, NamedKey::Tab, false);
        write(&mut pending, "hunterr");
        named(&mut pending, NamedKey::Backspace, false);
        named(&mut pending, NamedKey::Backspace, false);
        write(&mut pending, "2");
        named(&mut pending, NamedKey::Enter, false);
        assert_eq!(
            frames(&mut pending),
            [
                "kim", "<tab>", "hunterr", "<back>", "<back>", "2", "<enter>"
            ]
        );

        // One that is held down makes no queue of frames.
        write(&mut pending, "a");
        for repeat in [false, true, true, true] {
            named(&mut pending, NamedKey::Backspace, repeat);
        }
        assert_eq!(frames(&mut pending), ["a", "<back>"]);

        // The input method's text takes its place among them; only the Enter
        // that came with the end of a composition stays with it.
        let commit = |text: &str| ImeEvent::Commit(text.into());
        write(&mut pending, "a");
        pending.push_ime(ImeEvent::Preedit("가".into(), None), 1.0);
        pending.push_ime(commit("가"), 1.0);
        named(&mut pending, NamedKey::Tab, false);
        pending.push_ime(commit("나"), 1.0);
        named(&mut pending, NamedKey::Enter, false);
        pending.push_ime(commit("다"), 1.0);
        assert_eq!(
            frames(&mut pending),
            ["a", "(가)[가]", "<tab>", "[나]<enter>", "[다]"]
        );
    }

    #[test]
    fn a_click_keeps_the_key_it_was_made_with() {
        let mut pending = PendingInput {
            ordered: true,
            ..PendingInput::default()
        };
        let command = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        pending.move_pointer(Some((1.0, 2.0)), 1.0);
        pending.modifiers = command;
        for held in [true, false] {
            pending.split_frame(1.0);
            pending.left_held = held;
        }
        // The key goes up before a frame has seen the release.
        pending.settle_button(1.0);
        pending.modifiers = ModifiersState::empty();
        let clicks = std::array::from_fn(|_| {
            let input = pending.next_input(1.0);
            (input.left_mouse_held, input.command_held)
        });
        assert_eq!(clicks, [(true, true), (false, true), (false, false)]);
        // The middle button clicks where it went down, and nowhere else.
        for (to, clicked) in [(4.0, true), (40.0, false)] {
            pending.move_pointer(Some((1.0, 2.0)), 1.0);
            pending.press_middle(true, 1.0);
            pending.move_pointer(Some((to, 2.0)), 1.0);
            pending.press_middle(false, 1.0);
            pending.move_pointer(Some((90.0, 2.0)), 1.0);
            let input = pending.next_input(1.0);
            assert_eq!(input.middle_clicked, clicked);
            assert_eq!(input.mouse_position == Some((to, 2.0)), clicked);
        }
    }

    #[test]
    fn a_press_says_when_it_came() {
        let mut pending = PendingInput {
            ordered: true,
            ..PendingInput::default()
        };
        let started = Instant::now() - Duration::from_secs(1);
        pending.frame_shown(started);
        pending.note_when();
        pending.left_held = true;
        // One pressed for what that frame shows. A key after it, in the same
        // frame, makes it no younger.
        pending.late = None;
        pending.split_frame(1.0);
        let shown = Instant::now();
        pending.note_when();
        pending.left_held = false;
        pending.note_when();
        pending.typed.push('a');
        assert_eq!(pending.next_input(1.0).came, Some(started));
        assert!(pending.next_input(1.0).came.unwrap() >= shown);
        assert_eq!(pending.next_input(1.0).came, None);
        // The middle button clicks as it goes up, for what it went down on.
        pending.move_pointer(Some((1.0, 2.0)), 1.0);
        pending.press_middle(true, 1.0);
        let down = Instant::now();
        pending.press_middle(false, 1.0);
        let click = pending.next_input(1.0);
        assert!(click.middle_clicked && click.came.unwrap() <= down);
    }

    #[test]
    fn a_window_without_tabs_lets_a_click_within_one_frame_go() {
        // What the person clicked may be under an answer card by now.
        let mut pending = PendingInput::default();
        pending.move_pointer(Some((1.0, 2.0)), 1.0);
        for held in [true, false] {
            pending.split_frame(1.0);
            pending.left_held = held;
            pending.move_pointer(Some((3.0, 2.0)), 1.0);
        }
        assert!(pending.earlier.is_empty());
        assert!(!pending.next_input(1.0).left_mouse_pressed);
    }

    #[test]
    fn another_tabs_page_is_painted_not_moved_from_this_one() {
        // Two pages that share most of what they show, scrolled to different
        // places: going from one to the other is no scroll of either.
        let scene = |tone: u8, page_y: f32| FrameScene {
            document: 0,
            page: vec![
                solid(220, 0.0, 0.0, 64.0, 200.0),
                solid(90, 8.0, 20.0, 40.0, 20.0),
                solid(tone, 8.0, 60.0, 40.0, 20.0),
                solid(90, 8.0, 100.0, 40.0, 20.0),
            ],
            page_y,
            page_top: 16.0,
            overlay: vec![solid(220, 0.0, 0.0, 64.0, 16.0)],
            chrome_len: 1,
        };
        let mut canvas = Canvas::default();
        for (tone, page_y) in [(0, 16.0), (90, -14.0), (0, -34.0), (0, 16.0), (90, 16.0)] {
            let shown = scene(tone, page_y);
            canvas.paint_scene(&shown, 64, 48, 1.0);
            assert_eq!(canvas.pixels, rasterize(&shown.flatten(), 64, 48));
        }
    }

    #[test]
    fn another_document_is_painted_though_it_looks_the_same() {
        // A field's text says which fonts it needs when it is painted
        // (docs/font-family.md 6a), and a reloaded page has asked for none.
        let mut browser = mb_page::state::start_state(None, Default::default());
        let mut entry = browser.snapshot();
        entry.document_html = "<body><input value=a></body>".into();
        let mut canvas = Canvas::default();
        for _ in 0..2 {
            browser.commit_navigation(entry.clone());
            for rastered in [64 * 200, 0] {
                let scene = browser.display_scene(64, 200, &WindowInput::default());
                canvas.paint_scene(&scene, 64, 200, 1.0);
                assert_eq!(canvas.report().rastered, rastered);
            }
        }
    }

    fn solid(tone: u8, x: f32, y: f32, width: f32, height: f32) -> DisplayCommand {
        let color = match tone {
            0 => palette::ink(),
            90 => palette::agent(),
            _ => palette::person_tint(),
        };
        DisplayCommand::SolidRect(
            color,
            Rect {
                x,
                y,
                width,
                height,
            },
        )
    }

    fn page(caret: bool) -> Vec<DisplayCommand> {
        let mut commands = vec![
            solid(220, 0.0, 0.0, 64.0, 48.0),
            solid(90, 8.0, 20.0, 40.0, 20.0),
        ];
        if caret {
            commands.push(solid(0, 30.0, 4.0, 1.0, 10.0));
        }
        commands
    }

    #[test]
    fn an_unchanged_frame_is_neither_rasterised_nor_presented() {
        // A 1 s interval that changes nothing, or a hover that moved
        // nothing: no raster, no present.
        let mut canvas = Canvas::default();
        canvas.paint(&page(true), 64, 48, 1.0);
        assert!(canvas.dirty);
        canvas.dirty = false; // presented
        canvas.pixels.fill(0x123456); // would show if it were repainted
        canvas.paint(&page(true), 64, 48, 1.0);
        assert!(!canvas.dirty);
        assert!(canvas.pixels.iter().all(|&p| p == 0x123456));
    }

    #[test]
    fn the_same_scene_in_other_fonts_is_repainted() {
        let mut canvas = Canvas::default();
        canvas.paint(&page(true), 64, 48, 1.0);
        canvas.pixels.fill(0x123456);
        canvas.fonts = canvas.fonts.wrapping_add(1);
        canvas.paint(&page(true), 64, 48, 1.0);
        assert_eq!(canvas.pixels, rasterize(&page(true), 64, 48));
    }

    #[test]
    fn a_caret_toggle_repaints_only_its_area_with_full_frame_pixels() {
        let mut canvas = Canvas::default();
        canvas.paint(&page(true), 64, 48, 1.0);
        canvas.dirty = false;
        // Mark a pixel far from the caret: a full repaint would clear it.
        canvas.pixels[47 * 64 + 63] = 0x123456;
        canvas.paint(&page(false), 64, 48, 1.0);
        assert!(canvas.dirty);
        assert_eq!(canvas.pixels[47 * 64 + 63], 0x123456);
        let mut want = rasterize(&page(false), 64, 48);
        want[47 * 64 + 63] = 0x123456;
        assert_eq!(canvas.pixels, want);
    }

    #[test]
    fn a_resize_or_lost_contents_repaint_everything() {
        let mut canvas = Canvas::default();
        canvas.paint(&page(true), 64, 48, 1.0);
        canvas.dirty = false;
        canvas.pixels.fill(0x123456);
        canvas.invalidate();
        canvas.paint(&page(true), 64, 48, 1.0);
        assert!(canvas.dirty);
        assert_eq!(canvas.pixels, rasterize(&page(true), 64, 48));
        // Retina: the same list at scale 2 is a new frame.
        canvas.dirty = false;
        canvas.paint(&page(true), 128, 96, 2.0);
        assert!(canvas.dirty);
        assert_eq!(canvas.pixels.len(), 128 * 96);
    }

    // ----- scroll blit (compat round 7 4a) -----------------------------

    const W: usize = 64;
    const H: usize = 80;
    /// The page area starts below a 16-px chrome strip.
    const TOP: f32 = 16.0;

    fn colored(rgba: [u8; 4], x: f32, y: f32, width: f32, height: f32) -> DisplayCommand {
        let [r, g, b, a] = rgba;
        DisplayCommand::SolidRect(
            mb_page::css::Color { r, g, b, a },
            Rect {
                x,
                y,
                width,
                height,
            },
        )
    }

    /// A long page: stripes of every colour, a few with text.
    fn long_page() -> Vec<DisplayCommand> {
        let mut commands = vec![colored([250, 250, 250, 255], 0.0, 0.0, W as f32, 400.0)];
        for i in 0..40 {
            let y = i as f32 * 10.0;
            commands.push(colored(
                [(i * 6) as u8, 90, (255 - i * 6) as u8, 255],
                4.0 + (i % 5) as f32,
                y,
                30.0,
                6.0,
            ));
            if i % 3 == 0 {
                commands.push(DisplayCommand::Text(mb_render::render::TextCommand {
                    text: format!("row {i}"),
                    x: 36.0,
                    y,
                    color: mb_page::css::Color::BLACK,
                    font_size: 8.0,
                    wrap_width: None,
                    font_family: None,
                    font_weight: 400,
                    line_height: None,
                }));
            }
        }
        commands
    }

    fn chrome(alpha: u8) -> Vec<DisplayCommand> {
        vec![
            colored([230, 232, 236, alpha], 0.0, 0.0, W as f32, TOP),
            colored([20, 20, 20, 255], 4.0, 4.0, 20.0, 8.0),
        ]
    }

    fn scene(page: Vec<DisplayCommand>, scroll: f32, overlay: Vec<DisplayCommand>) -> FrameScene {
        FrameScene {
            document: 0,
            page,
            page_y: TOP - scroll,
            page_top: TOP,
            chrome_len: 2,
            overlay,
        }
    }

    /// Paint `frames` in turn at `scale`; after each, the canvas must hold
    /// exactly what a fresh full raster of that frame gives. Returns each
    /// paint's report.
    fn paint_all(frames: &[FrameScene], scale: f32) -> Vec<PaintReport> {
        let (w, h) = ((W as f32 * scale) as usize, (H as f32 * scale) as usize);
        let mut canvas = Canvas::default();
        let mut reports = Vec::new();
        for (i, frame) in frames.iter().enumerate() {
            canvas.paint_scene(frame, w, h, scale);
            let want = rasterize(&scale_display_list(&frame.flatten(), scale), w, h);
            assert!(
                canvas.pixels == want,
                "frame {i} at scale {scale} differs from a full raster"
            );
            reports.push(canvas.report());
        }
        reports
    }

    #[test]
    fn a_scroll_moves_the_pixels_and_rasters_only_the_uncovered_band() {
        for scale in [1.0, 2.0] {
            let frames: Vec<_> = [0.0, 7.0, 19.0, 12.0, 0.0]
                .iter()
                .map(|&scroll| scene(long_page(), scroll, chrome(255)))
                .collect();
            let reports = paint_all(&frames, scale);
            let full = (W as f32 * scale * H as f32 * scale) as usize;
            for (report, moved) in reports[1..].iter().zip([-7.0, -12.0, 7.0, 12.0]) {
                assert_eq!(report.moved_rows, (moved * scale) as i64);
                // The band plus its padding, not the frame.
                assert!(report.rastered * 3 < full, "{report:?}");
            }
        }
    }

    #[test]
    fn a_pinned_box_is_repainted_where_it_was_and_where_it_is() {
        // A `position: fixed` bar stays at the page area's top while the
        // page scrolls: in page coordinates it moves with the scroll.
        let page = |scroll: f32| {
            let mut commands = long_page();
            commands.push(colored(
                [200, 30, 30, 255],
                0.0,
                scroll + 4.0,
                W as f32,
                8.0,
            ));
            commands
        };
        // Small steps: the band and the bar's two places stay under half
        // of this small frame (more is a full raster — also right).
        let frames: Vec<_> = [0.0, 9.0, 17.0, 12.0]
            .iter()
            .map(|&scroll| scene(page(scroll), scroll, chrome(255)))
            .collect();
        let reports = paint_all(&frames, 2.0);
        assert!(reports[1..].iter().all(|r| r.moved_rows != 0));
    }

    #[test]
    fn an_overlay_over_the_page_and_a_changed_scroller_do_not_smear() {
        // An embedder's badge over the page area (window coordinates — it
        // stays put while the page moves), and a scroll container whose
        // content moved in the same frame.
        let page = |scroll: f32, inner: f32| {
            let mut commands = long_page();
            commands.push(DisplayCommand::ClipGroup(
                Rect {
                    x: 40.0,
                    y: 60.0,
                    width: 20.0,
                    height: 30.0,
                },
                vec![colored([10, 200, 10, 255], 40.0, 60.0 - inner, 20.0, 12.0)],
            ));
            let _ = scroll;
            commands
        };
        let overlay = |x: f32| {
            let mut commands = chrome(255);
            commands.push(colored([0, 0, 255, 180], x, 50.0, 10.0, 10.0));
            commands
        };
        let frames = vec![
            scene(page(0.0, 0.0), 0.0, overlay(10.0)),
            scene(page(6.0, 5.0), 6.0, overlay(10.0)),
            scene(page(14.0, 9.0), 14.0, overlay(30.0)),
        ];
        let reports = paint_all(&frames, 2.0);
        assert!(reports[1..].iter().all(|r| r.moved_rows != 0));
    }

    #[test]
    fn an_unsafe_scroll_falls_back_to_a_full_raster() {
        let full = |reports: &[PaintReport], scale: f32| {
            let all = (W as f32 * scale * H as f32 * scale) as usize;
            reports[1..]
                .iter()
                .all(|r| r.moved_rows == 0 && r.rastered == all)
        };
        // A fractional device-row move.
        let frames = [
            scene(long_page(), 0.0, chrome(255)),
            scene(long_page(), 2.5, chrome(255)),
        ];
        assert!(full(&paint_all(&frames, 1.0), 1.0));
        // A chrome that lets the page show through.
        let frames = [
            scene(long_page(), 0.0, chrome(200)),
            scene(long_page(), 5.0, chrome(200)),
        ];
        assert!(full(&paint_all(&frames, 2.0), 2.0));
        // A move of a whole page area or more.
        let frames = [
            scene(long_page(), 0.0, chrome(255)),
            scene(long_page(), H as f32, chrome(255)),
        ];
        assert!(full(&paint_all(&frames, 1.0), 1.0));
        // The page area moved (a different `page_top`).
        let mut moved_top = scene(long_page(), 4.0, chrome(255));
        moved_top.page_top = TOP + 4.0;
        let frames = [scene(long_page(), 0.0, chrome(255)), moved_top];
        assert!(full(&paint_all(&frames, 1.0), 1.0));
    }

    #[test]
    fn next_frame_from_a_delay() {
        assert_eq!(NextFrame::from(None), NextFrame::Idle);
        let soon = NextFrame::After(Duration::from_millis(5));
        let later = NextFrame::After(Duration::from_millis(500));
        assert_eq!(later.min(soon), soon);
        assert_eq!(NextFrame::Idle.min(later), later);
        assert_eq!(NextFrame::from(true), NextFrame::After(Duration::ZERO));
    }
}
