// Window glue: wraps winit's `EventLoop` and softbuffer's `Surface` behind the
// `WindowInput` snapshot the rest of the browser consumes. The closure passed to
// `run` returns a `Vec<u32>` of 0x00RRGGBB pixels; we copy it straight into the
// softbuffer presentation buffer (same layout as the legacy minifb backend).
//
// Input model: winit is event-driven, so we accumulate edge presses (Enter,
// PageUp, ...) and level state (mouse held, modifiers) onto `PendingInput`.
// On `RedrawRequested` we drain it into a `WindowInput` for that frame, which
// rebuilds `left_mouse_pressed` (the up→down edge) from the stored level.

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
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

// `WindowInput` lives in `mb-render::input` so the engine and runtime can
// speak the shape without depending on winit. Local code paints / reads it
// through that name.
use mb_render::input::{ImeEvent, WindowInput};
use mb_render::layout::Rect;
use mb_render::render::{
    Damage, DisplayCommand, PixelRegion, damage_between, rasterize_into, rasterize_region_into,
    scale_display_list,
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
    /// Turn the input method on or off for the window and say where the
    /// text goes (compat round 5 1e, D8): on while something that takes
    /// typed text has focus — off for a password field, where Chrome turns
    /// it off too (the OS candidate window would show it in the clear).
    /// The shell applies it after the frame, only when it changed. Not
    /// called = off.
    pub fn set_ime(&mut self, allowed: bool, cursor: Option<(f32, f32, f32, f32)>) {
        self.ime = Some(ImeSetting { allowed, cursor });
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
}

/// The last presented frame: its pixels (the window's buffer contents) and
/// the display list they came from, so the next frame can repaint only
/// what differs (`render::damage_between`). Public for the headless frame
/// replay (`examples/frame_replay.rs`), which paints the same way.
#[derive(Default)]
pub struct Canvas {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    scale: f32,
    /// `None` = the pixels are not a known frame: repaint everything.
    last: Option<Vec<DisplayCommand>>,
    /// Pixels changed since the window was last presented.
    dirty: bool,
}

/// Device pixels added around a damaged area (edge rounding).
const DAMAGE_PAD: f32 = 2.0;

impl Canvas {
    /// Forget the last frame: the next one repaints and presents in full
    /// (the window's own contents may have been lost).
    fn invalidate(&mut self) {
        self.last = None;
    }

    pub fn paint(&mut self, commands: &[DisplayCommand], width: usize, height: usize, scale: f32) {
        let same_surface = self.width == width && self.height == height && self.scale == scale;
        let damage = match &self.last {
            Some(last) if same_surface => damage_between(last, commands),
            _ => Damage::Full,
        };
        let region = match damage {
            Damage::None => return,
            Damage::Full => None,
            Damage::Rect(rect) => {
                let device = Rect {
                    x: rect.x * scale,
                    y: rect.y * scale,
                    width: rect.width * scale,
                    height: rect.height * scale,
                };
                match PixelRegion::covering(device, DAMAGE_PAD, width, height) {
                    // Off screen: the pixels stand.
                    None => {
                        self.last = Some(commands.to_vec());
                        return;
                    }
                    // A big change costs about a full repaint anyway.
                    Some(region) if region.area() * 2 > width * height => None,
                    Some(region) => Some(region),
                }
            }
        };
        let scaled;
        let device_commands = if (scale - 1.0).abs() < f32::EPSILON {
            commands
        } else {
            scaled = scale_display_list(commands, scale);
            &scaled
        };
        match region {
            Some(region) => {
                rasterize_region_into(device_commands, width, height, &mut self.pixels, region)
            }
            None => {
                self.pixels.resize(width * height, 0);
                rasterize_into(device_commands, width, height, &mut self.pixels);
            }
        }
        self.width = width;
        self.height = height;
        self.scale = scale;
        self.last = Some(commands.to_vec());
        self.dirty = true;
    }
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
    run_with(title, initial_width, initial_height, true, build_scene)
}

/// `run`, choosing what Escape does: `escape_quits` closes the window (the
/// shell); otherwise it arrives as `WindowInput::escape_pressed` — for an
/// embedder whose window holds a session (mb-mcp's observation window
/// closes its own dialogs with it, and an Escape must not end the agent's
/// browser).
pub fn run_with<F>(
    title: &str,
    initial_width: usize,
    initial_height: usize,
    escape_quits: bool,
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
    last_left_down: bool,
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
    error: Option<anyhow::Error>,
    /// What the window's IME was last set to.
    ime_applied: Option<ImeSetting>,
    /// `MB_IME_TRACE=1`: every IME and key event to stderr (the GUI check
    /// of compat round 5 1e — does macOS also send a commit as key text?).
    ime_trace: bool,
}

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
    modifiers: ModifiersState,
    ime: Vec<ImeEvent>,
    /// The IME is composing (its last preedit wasn't empty): key text is
    /// the IME's then, not typing (D8).
    composing: bool,
}

impl PendingInput {
    // Pointer positions arrive in physical pixels; the page works in CSS px.
    fn drain_for_frame(&mut self, last_left_down: bool, scale: f32) -> WindowInput {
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
            // Only set when Escape doesn't quit (`run_with`).
            escape_pressed: std::mem::take(&mut self.escape_pressed),
            // Everything the window delivers came from the person at it.
            from_agent: false,
            // The agent's exact scroll moves; a person scrolls by wheel.
            scroll_moves: Vec::new(),
            scroll_moves_generation: 0,
            ime: std::mem::take(&mut self.ime),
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
            last_left_down: false,
            // The first frame is unconditionally requested from `resumed`,
            // and that frame's closure reports back what to do next.
            next_frame: NextFrame::Idle,
            frame_started: Instant::now(),
            epoch: Instant::now(),
            canvas: Canvas::default(),
            redraw_requested: std::cell::Cell::new(false),
            escape_quits: true,
            error: None,
            ime_applied: None,
            ime_trace: std::env::var_os("MB_IME_TRACE").is_some(),
        }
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
                match ime {
                    Ime::Enabled => {}
                    Ime::Preedit(text, cursor) => {
                        self.pending.composing = !text.is_empty();
                        self.pending.ime.push(ImeEvent::Preedit(text, cursor));
                    }
                    Ime::Commit(text) => {
                        self.pending.composing = false;
                        self.pending.ime.push(ImeEvent::Commit(text));
                    }
                    Ime::Disabled => {
                        self.pending.composing = false;
                        self.pending.ime.push(ImeEvent::Disabled);
                    }
                }
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pending.mouse_position = Some((position.x as f32, position.y as f32));
                self.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                self.pending.mouse_position = None;
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.pending.left_held = state == ElementState::Pressed;
                self.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // PixelDelta arrives from precise input devices (trackpads).
                    // 20 px per "line" roughly matches what minifb returned.
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 20.0,
                };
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
        let cmd_or_ctrl = mods.super_key() || mods.control_key();
        let alt = mods.alt_key();
        let repeat = event.repeat;

        match &event.logical_key {
            Key::Named(NamedKey::Escape) if !repeat && self.escape_quits => {
                event_loop.exit();
                return;
            }
            Key::Named(NamedKey::Escape) if !repeat => self.pending.escape_pressed = true,
            Key::Named(NamedKey::Enter) if !repeat => self.pending.enter_pressed = true,
            // Backspace: minifb used `KeyRepeat::Yes`, so we accept repeats too.
            Key::Named(NamedKey::Backspace) => self.pending.backspace_pressed = true,
            Key::Named(NamedKey::ArrowUp) => self.pending.move_up = true,
            Key::Named(NamedKey::ArrowDown) => self.pending.move_down = true,
            Key::Named(NamedKey::ArrowLeft) if alt && !repeat => {
                self.pending.back_pressed = true;
            }
            Key::Named(NamedKey::ArrowRight) if alt && !repeat => {
                self.pending.forward_pressed = true;
            }
            Key::Named(NamedKey::Tab) if !repeat => self.pending.tab_pressed = true,
            Key::Named(NamedKey::PageUp) if !repeat => self.pending.page_up_pressed = true,
            Key::Named(NamedKey::PageDown) if !repeat => self.pending.page_down_pressed = true,
            Key::Character(c) if cmd_or_ctrl && !repeat => match c.as_str() {
                s if s.eq_ignore_ascii_case("l") => self.pending.focus_address_bar = true,
                "[" => self.pending.back_pressed = true,
                "]" => self.pending.forward_pressed = true,
                _ => {}
            },
            _ => {}
        }

        // Typed-char accumulation mirrors minifb's `InputCallback::add_char`:
        // only printable Unicode, and never while a chord modifier is engaged
        // — nor while the IME is composing (its keys are its own, D8).
        if !cmd_or_ctrl
            && !alt
            && !self.pending.composing
            && let Some(text) = event.text.as_ref()
        {
            for ch in text.chars() {
                if !ch.is_control() {
                    self.pending.typed.push(ch);
                }
            }
        }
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
        let input = self.pending.drain_for_frame(self.last_left_down, scale);
        self.last_left_down = input.left_mouse_held;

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
        };
        let next_frame = (self.build_scene)(&mut frame, &input, &self.wake);
        let ime = frame.ime.unwrap_or(ImeSetting {
            allowed: false,
            cursor: None,
        });
        if self.ime_applied != Some(ime) {
            if self.ime_applied.map(|a| a.allowed) != Some(ime.allowed) {
                window.set_ime_allowed(ime.allowed);
                if !ime.allowed {
                    self.pending.composing = false;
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
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_render::palette;
    use mb_render::render::rasterize;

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
