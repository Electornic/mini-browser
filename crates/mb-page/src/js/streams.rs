// Compat round 5 step 2c — a minimal `ReadableStream` (D10,
// docs/compat-round5.md "2c"): velog's Next app router builds
// `new ReadableStream({ start(c) { c.enqueue(…); c.close(); } })` and
// React's flight client reads it with `getReader().read()`.
//
// The surface is the default (non-byte) stream of the Streams spec:
// `new ReadableStream(source, strategy)` with `start` / `pull` / `cancel`,
// the controller's `enqueue` / `close` / `error` / `desiredSize`,
// `locked`, `cancel`, `getReader()` and the default reader's `read` /
// `releaseLock` / `cancel` / `closed`. Pull runs when the spec's
// "should call pull" says so. Not here (D10 — minimal): byte streams and
// BYOB readers, `tee`, `pipeTo` / `pipeThrough`, async iteration,
// `ReadableStream.from`, the queuing strategy's `size` (every chunk
// counts 1).
//
// `Response.body` (fetch's responses — `fetch.rs`): a stream of the whole
// body as one `Uint8Array` chunk, then closed. The engine's fetch hands
// JS the body as decoded text, so the bytes are its UTF-8 re-encoding
// (an approximation for non-UTF-8 bodies). Reading the stream marks the
// body used, so `text()` / `json()` reject after it and the other way
// round.
//
// Every built-in used is bound at bootstrap (AGENTS.md).

use rquickjs::{Ctx, Result};

/// Must run after `fetch.rs` (the response prototype) and `platform.rs`
/// (`TextEncoder`).
pub(super) fn register_streams(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(STREAMS_BOOT)
}

const STREAMS_BOOT: &str = include_str!("boot/streams_boot.js");
