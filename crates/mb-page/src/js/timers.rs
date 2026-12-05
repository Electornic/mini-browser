// setTimeout / setInterval / clearTimeout / clearInterval /
// requestAnimationFrame / cancelAnimationFrame, plus the synthetic clock
// that backs `Date.now()` and every timer deadline.
//
// Design (Phase 4.8c): the entire timer queue lives JS-side inside a
// closure-scoped IIFE. Rust owns only the clock and a tiny set of hooks
// (`__mb_clock_now`, `__mb_run_timers`, `__mb_run_raf`) that the
// scheduler calls from the main loop. Tests use `FixedClock` to drive
// time deterministically — same role boa's `boa_engine::context::time::
// FixedClock` played in the previous bridge.

use std::cell::Cell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

#[derive(Clone)]
pub(super) enum ClockSource {
    System,
    Fixed(Rc<Cell<u64>>),
}

impl ClockSource {
    pub(super) fn now_ms(&self) -> u64 {
        match self {
            Self::System => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            Self::Fixed(cell) => cell.get(),
        }
    }
}

/// Test-only synthetic clock. Replaces boa's `FixedClock` for the
/// rquickjs bridge — same `from_millis` / `advance` surface, so the
/// integration tests in 4.8e can drop in without behaviour drift.
/// `JsRuntime::new_with_fixed_clock(dom, clock.clone())` wires the
/// shared `Cell` into the engine; bumping the cell mutates what every
/// `Date.now()` and every pending timer's `deadline <= now` check
/// observes on the next drain.
#[derive(Clone)]
pub struct FixedClock {
    inner: Rc<Cell<u64>>,
}

impl FixedClock {
    pub fn from_millis(ms: u64) -> Self {
        Self {
            inner: Rc::new(Cell::new(ms)),
        }
    }

    pub fn advance(&self, ms: u64) {
        self.inner.set(self.inner.get() + ms);
    }

    pub fn millis(&self) -> u64 {
        self.inner.get()
    }

    pub(super) fn source(&self) -> ClockSource {
        ClockSource::Fixed(self.inner.clone())
    }
}

pub(super) fn register_timers(
    ctx: &Ctx<'_>,
    clock: ClockSource,
    pending: Rc<Cell<u32>>,
    pending_animation_frames: Rc<Cell<u32>>,
) -> Result<()> {
    let clock_now = clock.clone();
    ctx.globals().set(
        "__mb_clock_now",
        Func::from(move || -> f64 { clock_now.now_ms() as f64 }),
    )?;
    // JS-side queue mutations call `__mb_set_pending(queue.length +
    // rafQueue.length, rafQueue.length)` so the Rust side knows whether the runtime
    // still has time-driven callbacks to fire. `JsRuntime::
    // has_pending_work()` reads this; `wants_continuous_redraw`
    // uses it to keep scheduling frames while timers/rAFs are live.
    let pending_setter = pending.clone();
    ctx.globals().set(
        "__mb_set_pending",
        Func::from(move |count: u32, animation_frames: u32| {
            pending_setter.set(count);
            pending_animation_frames.set(animation_frames);
        }),
    )?;
    ctx.eval::<(), _>(TIMERS_BOOT)
}

const TIMERS_BOOT: &str = include_str!("boot/timers_boot.js");
