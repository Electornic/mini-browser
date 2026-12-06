// `customElements` (compat round 4 step 2c — yna's first error, daum's later
// line; docs/compat-round4.md "2c"). Autonomous custom elements. Since
// compat round 6 `attachShadow` makes a real, unrendered shadow root
// (`dom_bootstrap.js`) — never the element itself, which would let
// `shadowRoot.innerHTML =` overwrite the light DOM.
//
// - `define(name, ctor)` validates the name and the constructor, reads the
//   lifecycle callbacks and `observedAttributes` once, then upgrades the
//   connected elements of that name in document order **before it
//   returns**; `get`, `getName`, `whenDefined` (a promise), `upgrade(root)`.
// - `HTMLElement` becomes constructible: called through `super()` it finds
//   the definition by `new.target`. During an upgrade it hands back the
//   element being upgraded — the node's one wrapper, re-prototyped with
//   `Object.setPrototypeOf` (AGENTS.md "JS 래퍼는 노드마다 하나") — and
//   otherwise (`new XFoo()`, `document.createElement('x-foo')`) it makes a
//   fresh element of the defined name. `createElement` runs the
//   constructor synchronously.
// - Reactions ([CEReactions]) run as the DOM method that caused them
//   returns: the tree / attribute methods of the wrapper prototypes are
//   wrapped once, here, at bootstrap. An upgrade fires
//   `attributeChangedCallback` for each observed attribute present, then
//   `connectedCallback` if connected; later insertions / removals fire
//   `connectedCallback` / `disconnectedCallback`, attribute writes on an
//   observed name fire `attributeChangedCallback(name, old, new)`.
// - A constructor (or callback) that throws is reported to the console
//   (`__mb_report_error`); that element is left "failed" and the page goes
//   on.
//
// Kept out (noted in the step-2 memo): customized built-ins (`extends` is
// recorded but nothing upgrades through `is`); `adoptedCallback`; moving an
// already-connected custom element fires nothing (the DOM fires
// disconnected + connected). `:defined` reads the "custom" state the
// registry records in the document (`__mb_ce_defined`, compat round 6 4b).

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId, NodeType};

/// Elements whose name can be a custom element name (has a `-`), in
/// shadow-including tree order — `root`'s subtree, root included, and the
/// shadow trees of hosts in it (an element, then its shadow tree, then its
/// children — compat round 6 4b: `define` upgrades, and connecting a host
/// connects, the components inside its shadow root).
fn custom_candidates(document: &Document, roots: &[NodeId]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        match &node.node_type {
            NodeType::Element(element) => {
                if element.tag_name.contains('-') {
                    out.push(id.raw());
                }
                stack.extend(node.children.iter().rev().copied());
                if let Some(shadow) = document.shadow_root(id) {
                    stack.push(shadow.root);
                }
            }
            // A shadow root (pushed above) or a fragment root.
            NodeType::DocumentFragment => stack.extend(node.children.iter().rev().copied()),
            _ => {}
        }
    }
    out
}

/// Whether `id` is in the document: its shadow-including root is a root
/// (compat round 6 4a — a shadow tree of a connected host is connected).
fn connected(document: &Document, id: NodeId) -> bool {
    document.is_connected(id)
}

pub(super) fn register_custom_elements(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let d = dom.clone();
    globals.set(
        "__mb_ce_subtree",
        Func::from(move |id: u32| -> Vec<u32> {
            custom_candidates(&d.borrow(), &[NodeId::from_raw(id)])
        }),
    )?;
    let d = dom.clone();
    globals.set(
        "__mb_ce_document",
        Func::from(move || -> Vec<u32> {
            let document = d.borrow();
            let roots = document.roots().to_vec();
            custom_candidates(&document, &roots)
        }),
    )?;
    let d = dom.clone();
    globals.set(
        "__mb_ce_connected",
        Func::from(move |id: u32| -> bool { connected(&d.borrow(), NodeId::from_raw(id)) }),
    )?;
    // The element reached the "custom" state (`:defined`, round 6 4b).
    globals.set(
        "__mb_ce_defined",
        Func::from(move |id: u32| dom.borrow_mut().set_custom_defined(NodeId::from_raw(id))),
    )?;
    ctx.eval::<(), _>(CUSTOM_ELEMENTS_BOOT)
}

const CUSTOM_ELEMENTS_BOOT: &str = include_str!("boot/custom_elements_boot.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_dashed_elements_in_tree_order() {
        let d = crate::html::parse(
            "<html><body><x-a><p><x-b></x-b></p></x-a><x-c></x-c></body></html>",
        )
        .unwrap();
        let roots = d.roots().to_vec();
        let ids = custom_candidates(&d, &roots);
        let names: Vec<String> = ids
            .iter()
            .map(|id| {
                d.element_data(NodeId::from_raw(*id))
                    .unwrap()
                    .tag_name
                    .clone()
            })
            .collect();
        assert_eq!(names, ["x-a", "x-b", "x-c"]);
        assert!(connected(&d, NodeId::from_raw(ids[1])));
    }
}
