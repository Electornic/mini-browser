// Compat round 5 step 2a — `performance` (docs/compat-round5.md "2단계"):
// google's timer callbacks call `window.performance.mark`. Times are on
// the engine clock (`__mb_clock_now` — the agent's virtual clock when it
// runs one), relative to the runtime's start, in whole milliseconds.
//
// The entry buffer is capped (round 5 robustness rule): past 10,000
// marks + measures the oldest go, with one console line per document.

use rquickjs::{Ctx, Result};

/// Must run after the timers (`__mb_clock_now`) are installed.
pub(super) fn register_performance(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(PERFORMANCE_BOOT)
}

const PERFORMANCE_BOOT: &str = include_str!("boot/performance_boot.js");
