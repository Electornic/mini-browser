// `crypto.getRandomValues` and `crypto.randomUUID` (compat round 4 step 2b —
// off-table API 4/6, korea-kr). No `subtle`.
//
// Security decision (2026-11-29): the bytes always come from the OS
// (`getrandom`), never from `Math.random` or the agent's seed. The agent
// runs with a fixed `JsOptions::random_seed` so that replays are
// deterministic; values a page derives from `crypto` — PKCE verifiers,
// nonces, CSRF tokens — must not be predictable from that seed. There is no
// deterministic mode: no recorded log predates `crypto` here, so replay
// doesn't need one. If the OS source fails the call throws
// `OperationError` — it never falls back to a weaker source.

use rquickjs::{Ctx, Result, prelude::Func};

/// Largest `getRandomValues` request (WebCrypto's quota).
const MAX_BYTES: u32 = 65_536;

pub(super) fn register_crypto(ctx: &Ctx<'_>) -> Result<()> {
    ctx.globals().set(
        "__mb_random_bytes",
        Func::from(|len: u32| -> Option<Vec<u8>> {
            let mut buf = vec![0u8; len.min(MAX_BYTES) as usize];
            getrandom::fill(&mut buf).ok().map(|()| buf)
        }),
    )?;
    ctx.eval::<(), _>(CRYPTO_BOOT)
}

const CRYPTO_BOOT: &str = include_str!("boot/crypto_boot.js");
