// `document.createTreeWalker` / `document.createNodeIterator` and the
// `NodeFilter` constants (compat round 4 step 2a — daum's app walks text
// with a TreeWalker). DOM §6, JS-only over the node hooks: every step reads
// the current tree (live), `FILTER_REJECT` skips a TreeWalker's whole
// subtree while `FILTER_SKIP` skips just the node, `whatToShow` is a u32
// mask (`SHOW_ALL` = 0xFFFFFFFF).
//
// `document` itself can be the root: the walk then covers the top-level
// nodes. A NodeIterator whose node is taken out of the tree goes on from
// where that was: the document keeps its place (`mb-dom`
// `dom/iterators.rs`).

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId, Place};

/// A node for the script; the document is -1.
fn from_raw(raw: i64) -> Option<NodeId> {
    u32::try_from(raw).ok().map(NodeId::from_raw)
}

pub(super) fn register_traversal(ctx: &Ctx<'_>, dom: &Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let document = dom.clone();
    let add = move |root: i64| document.borrow_mut().add_iterator(from_raw(root));
    globals.set("__mb_iterator_add", Func::from(add))?;
    let document = dom.clone();
    let place = move |id: u32| -> Option<Vec<i64>> {
        let place = document.borrow().iterator_place(id)?;
        let node = place.node.map_or(-1, |node| node.raw().into());
        Some(vec![node, place.before.into()])
    };
    globals.set("__mb_iterator_place", Func::from(place))?;
    let document = dom.clone();
    let move_to = move |id: u32, node: i64, before: bool| {
        let node = from_raw(node);
        document
            .borrow_mut()
            .move_iterator(id, Place { node, before });
    };
    globals.set("__mb_iterator_move", Func::from(move_to))?;
    ctx.eval::<(), _>(TRAVERSAL_BOOT)
}

const TRAVERSAL_BOOT: &str = include_str!("boot/traversal_boot.js");
