// Event-listener registry + dispatcher. Lives entirely JS-side: the
// registry is closure-scoped, keyed by `nodeId` (elements), the strings
// 'window' / 'document', or — for any other EventTarget (`new
// EventTarget()`, a page subclass, the WebSocket stub) — the object itself
// in a WeakMap. One routine, `runPath`, walks a propagation path for every
// kind of dispatch: engine input events (`__mb_dispatch_chain`, Rust hands
// in the target-first ancestor chain), the lifecycle / history events
// (`__mb_dispatch_global`) and a page's own `target.dispatchEvent(event)`
// (compat round 4 step 2a — it used to be a stub returning true).
//
// Why JS-side: stashing `rquickjs::Persistent<Function>` Rust-side would
// re-introduce the multi-lifetime closure trap (Function<'js> + the
// surrounding `Ctx<'js>` for storing/restoring), and listener identity
// for dedup / removal still has to compare via `===` anyway. Keeping
// the registry in JS gets `===` semantics for free and leaves Rust to
// compute the ancestor chain (which needs the live `Document`).
//
// The path of a connected element ends `…, <html>, document, window`, as
// in a browser: a `document`-level click or keydown listener sees engine
// input too. `DOMContentLoaded` (document) bubbles to window.

use rquickjs::{Ctx, Result};

pub(super) fn register_events(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(EVENT_BOOT)
}

const EVENT_BOOT: &str = include_str!("boot/event_boot.js");
