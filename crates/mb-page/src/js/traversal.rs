// `document.createTreeWalker` / `document.createNodeIterator` and the
// `NodeFilter` constants (compat round 4 step 2a — daum's app walks text
// with a TreeWalker). DOM §6, JS-only over the node hooks: every step reads
// the current tree (live), `FILTER_REJECT` skips a TreeWalker's whole
// subtree while `FILTER_SKIP` skips just the node, `whatToShow` is a u32
// mask (`SHOW_ALL` = 0xFFFFFFFF).
//
// `document` itself can be the root: the walk then covers the top-level
// nodes. Not done: a NodeIterator's "pre-removing steps" (moving the
// reference node when it is removed) — removed nodes are tombstoned here,
// so an iterator whose reference node was removed stops.

use rquickjs::{Ctx, Result};

pub(super) fn register_traversal(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(TRAVERSAL_BOOT)
}

const TRAVERSAL_BOOT: &str = include_str!("boot/traversal_boot.js");
