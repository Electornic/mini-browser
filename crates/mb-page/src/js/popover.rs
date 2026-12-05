// `<dialog>` and popover methods (compat round 4 step 4a′ — inserted part
// 1/2 of step 4; docs/compat-round4.md "4a′"). 4a's UA rules hide a closed
// dialog / popover, so these are what open them again:
//
// - `HTMLDialogElement`: `show()`, `showModal()`, `close(returnValue?)`,
//   `returnValue`. The `open` attribute is the state (as in HTML) — `open`
//   itself is the reflected boolean `element.rs` already has. `close` fires
//   a non-bubbling `close` event in a later task. No top layer, no
//   inert-outside for a modal, no Escape (known gaps, the step-4 memo).
//   Dialog wrappers get `HTMLDialogElement.prototype` (`element.rs`
//   `protoFor`), which chains to `HTMLElement.prototype`.
// - Popovers (every HTML element): `popover` (reflected, enumerated),
//   `showPopover()`, `hidePopover()`, `togglePopover(force?)`, with
//   `beforetoggle` (cancelable when opening) and a later `toggle`. The
//   showing state is `Document::popover_open` — the one source
//   `:popover-open` and the UA closed-popover rule read; the setter bumps
//   the revision. `popover=auto` light dismiss is not modelled.
// - `__mb_popover_invoke(id, action)`: the declarative `popovertarget`
//   button's default action, called by the activation steps
//   (`js/activation.rs`, compat round 5 1a).
//
// Builtins are bound at bootstrap (AGENTS.md "부트스트랩 JS 심은 페이지가
// 바꿀 수 있는 것을 읽지 않는다"). These are missing members of existing
// elements, not off-table APIs. None of them is wrapped by the custom
// element reactions: a dialog can't be an autonomous custom element and the
// popover state is not an attribute.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId};

pub(super) fn register_popover(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let dom_g = dom.clone();
    globals.set(
        "__mb_popover_is_open",
        Func::from(move |id: u32| -> bool { dom_g.borrow().is_popover_open(NodeId::from_raw(id)) }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_popover_connected",
        Func::from(move |id: u32| -> bool {
            let document = dom_g.borrow();
            let mut at = Some(NodeId::from_raw(id));
            while let Some(cur) = at {
                let Some(node) = document.get(cur) else {
                    return false;
                };
                if node.parent.is_none() {
                    return document.roots().contains(&cur);
                }
                at = node.parent;
            }
            false
        }),
    )?;
    let dom_g = dom;
    globals.set(
        "__mb_popover_set_open",
        Func::from(move |id: u32, open: bool| -> bool {
            dom_g
                .borrow_mut()
                .set_popover_open(NodeId::from_raw(id), open)
        }),
    )?;
    ctx.eval::<(), _>(POPOVER_BOOT)
}

const POPOVER_BOOT: &str = include_str!("boot/popover_boot.js");
