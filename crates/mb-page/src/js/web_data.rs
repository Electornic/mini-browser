// Web data objects (compat round 7 stage 2 — docs/compat-round7.md "2단계"):
// `Blob` / `File`. naver's body modules statically import a logger that
// touches these while it is evaluated — without them the module graph
// failed and the page body never ran (docs/live-qa-2026-12-06.md §1).
//
// Pure JS over the bootstrap's own `TextEncoder` / `TextDecoder`, so it
// registers after `platform.rs`.

use rquickjs::{Ctx, Result};

pub(super) fn register_web_data(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(WEB_DATA_BOOT)?;
    Ok(())
}

const WEB_DATA_BOOT: &str = include_str!("boot/web_data_boot.js");
