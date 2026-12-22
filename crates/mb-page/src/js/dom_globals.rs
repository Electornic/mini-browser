// WHATWG-shaped constructor globals and their prototype chains.
//
// Polyfills, frameworks (React, Vue, jQuery), and ad-tech bundles routinely
// touch `Element.prototype.foo`, `HTMLDivElement.prototype.bar`,
// `Event.prototype.preventDefault`, etc. — they assume the standard
// constructor ladder is wired up on the global object even when the
// browser provides only stub semantics. Without these globals, bundle
// initialisation throws `ReferenceError: X is not defined` and the rest
// of the page never gets a chance to render.
//
// What this module does NOT do:
//   - Provide spec-correct constructor semantics (`new Element()` doesn't
//     actually create anything meaningful here). The constructors are
//     chain anchors, not factories.
//
// What this module DOES do:
//   - Stops `bare Element` / `bare Node` / etc. ReferenceErrors so
//     polyfill bundles can run to completion.
//   - Lays down the inheritance chain (`Text` → `CharacterData` → `Node`
//     → `EventTarget`, etc.) so any polyfill that walks the chain (e.g.
//     `Object.getPrototypeOf(Text.prototype) === CharacterData.prototype`)
//     observes the right relationships.
//   - Anchors the prototypes our wrappers actually inherit from: as of
//     SPA Tier 1 #5, `element.rs` builds wrappers via
//     `Object.create(HTMLElement.prototype)` / `Text.prototype` /
//     `DocumentFragment.prototype` and installs the real accessors on
//     those prototypes. So a polyfill that patches `Element.prototype.foo
//     = fn` IS now visible to our wrappers through the chain, and
//     `el instanceof HTMLElement` holds.
//   - Owns `Event` / `CustomEvent` too — they used to live in `event.rs`,
//     but they belong with the rest of the constructor zoo.

use rquickjs::{Ctx, Result};

pub(super) fn register_dom_globals(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(DOM_GLOBALS_BOOT)
}

const DOM_GLOBALS_BOOT: &str = include_str!("boot/dom_globals_boot.js");
const PROTOTYPE_LAYOUT_BOOT: &str = include_str!("boot/prototype_layout_boot.js");

/// Last of all the modules (10차 유튜브 고침): move the DOM members the
/// engine put on the element wrapper prototype up to `Element.prototype`
/// / `Node.prototype`, where polyfills look for them
/// (`boot/prototype_layout_boot.js`).
pub(super) fn register_prototype_layout(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(PROTOTYPE_LAYOUT_BOOT)
}
