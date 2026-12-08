// Browser-style `fetch(url, init?)` global (`boot/fetch_boot.js`):
// `fetch(url).then(r => r.text())` and `await fetch(url)` both work.
//
// The request runs on a worker (compat round 7 4c — `requests.rs`): the
// JS side starts it through `__mb_net_request` and resolves the promise
// it returned when the event loop hands the answer back, with a Response
// whose `.text()` / `.json()` read the body once (`bodyUsed`; `body` is
// `streams.rs`'s). A bad URL rejects at once; a network failure rejects
// with `TypeError("fetch: network error: …")`; an `AbortSignal` aborted
// while the request is out rejects with its reason.

use rquickjs::{Ctx, Result};

pub(super) fn register_fetch(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(FETCH_BOOT)?;
    Ok(())
}

const FETCH_BOOT: &str = include_str!("boot/fetch_boot.js");
