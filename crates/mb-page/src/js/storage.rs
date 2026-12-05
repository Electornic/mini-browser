// `localStorage` and `sessionStorage` shims. Both stores live for the
// lifetime of the JsRuntime — every navigation rebuilds the runtime, so
// neither survives a reload. That matches the contract scripts care
// about within a single page (read what you wrote earlier in the same
// script) without committing to a disk-backed store.
//
// The whole implementation runs JS-side: there's no Rust state to
// share, no HRTB closure traps to dodge, just a plain factory closure
// kept in the global scope. Spec subset matches the boa version:
// length / getItem / setItem / removeItem / clear / key.

use rquickjs::{Ctx, Result};

pub(super) fn register_storage(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(STORAGE_BOOT)
}

const STORAGE_BOOT: &str = include_str!("boot/storage_boot.js");
