// Compat round 4 step 2a — the small lookup / manipulation surface classic
// scripts expect (docs/compat-round4.md "2단계"): live `getElementsBy*`
// on `document` and `Element`, `remove()` / `before` / `after` /
// `replaceWith` / `append` / `prepend` / `insertAdjacent*`,
// `getClientRects`, `document.createEvent`, `document.currentScript`,
// `document.implementation.createHTMLDocument`.
//
// Same shape as `element.rs`: flat `__mb_*` Rust hooks taking primitives,
// assembled into prototype members by a JS bootstrap. Every tree change
// goes through the existing element hooks (`appendChild` / `insertBefore`
// / `removeChild` — the round-3 R3 path with the cycle and depth checks);
// the one new Rust mutation entry is the fragment parse for
// `insertAdjacentHTML`, which parses at the context's depth like the
// `innerHTML` setter. The bootstrap binds the built-ins and hooks it uses
// once (compat round 3 K3/K4).

use super::util::Text;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Exception, Result, prelude::Func};

use super::element::{stale_node, tree_error};
use crate::dom::{Document, MAX_DOM_DEPTH, NodeId, NodeType, TreeError};
use crate::html;

/// What a live collection selects (`__mb_collect`'s `kind`).
const BY_TAG: u32 = 0;
const BY_CLASS: u32 = 1;
const BY_NAME: u32 = 2;
/// A form's listed controls (`form.elements` — compat round 7 1a): every
/// `button` / `fieldset` / `input` (not `image`) / `object` / `output` /
/// `select` / `textarea` in the document whose form owner is the root.
const BY_FORM: u32 = 3;
/// The root's own children: elements only, or all of them.
const CHILD_ELEMENTS: u32 = 4;
const CHILD_NODES: u32 = 5;
/// A `<select>`'s options, and its chosen ones.
const OPTIONS: u32 = 6;
const CHOSEN_OPTIONS: u32 = 7;

/// Hooks the event bootstrap captures (registered before `event.rs`).
pub(super) fn register_event_path_hooks(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();

    // An event's path from a node (`Document::event_path` — slots,
    // shadow roots, retargeting; compat round 6 4b): `n` invocation
    // targets target-first, then the `n` targets they see, then the
    // target the document and window see (-1: the path doesn't reach the
    // document — no document / window entries).
    globals.set(
        "__mb_event_path",
        Func::from(move |id: u32, composed: bool| -> Vec<i64> {
            let document = dom.borrow();
            let (path, doc_target) = document.event_path(NodeId::from_raw(id), composed);
            let mut out = Vec::with_capacity(path.len() * 2 + 1);
            out.extend(path.iter().map(|(node, _)| i64::from(node.raw())));
            out.extend(path.iter().map(|(_, seen)| i64::from(seen.raw())));
            out.push(doc_target.map_or(-1, |t| i64::from(t.raw())));
            out
        }),
    )?;

    Ok(())
}

pub(super) fn register_dom_api(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    current_script: Rc<Cell<Option<u32>>>,
    quota: super::element::NodeQuota,
) -> Result<()> {
    let globals = ctx.globals();

    // Live collections: the ids a collection holds right now, in tree
    // order. `root` = None is the document (top-level nodes included);
    // Some(id) is that element's descendants (the element excluded).
    let dom_g = dom.clone();
    globals.set(
        "__mb_collect",
        Func::from(
            move |kind: u32, root: Option<u32>, Text(arg): Text| -> Vec<u32> {
                let document = dom_g.borrow();
                collect(&document, kind, root.map(NodeId::from_raw), &arg)
                    .into_iter()
                    .map(NodeId::raw)
                    .collect()
            },
        ),
    )?;

    // Cache keys for the collections: a tag-name collection changes only
    // with the tree's shape; class / name collections with attributes too.
    let dom_g = dom.clone();
    globals.set(
        "__mb_tree_revision",
        Func::from(move || -> f64 { dom_g.borrow().tree_revision() as f64 }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_revision",
        Func::from(move || -> f64 { dom_g.borrow().revision() as f64 }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_roots",
        Func::from(move || -> Vec<u32> {
            dom_g.borrow().roots().iter().map(|n| n.raw()).collect()
        }),
    )?;

    // `insertAdjacentHTML`: parse `html` as children of `context` (the
    // element itself, or its parent for beforebegin/afterend), at its depth
    // like the `innerHTML` setter. Returns the detached top-level nodes;
    // the bootstrap inserts them through the checked hooks. `<script>`s in
    // the fragment are inert (only the document's own scripts ever run).
    let dom_g = dom.clone();
    globals.set(
        "__mb_parse_html_for",
        Func::from(
            move |ctx: Ctx<'_>, context: u32, Text(source): Text| -> Result<Vec<u32>> {
                let mut document = dom_g.borrow_mut();
                let cid = NodeId::from_raw(context);
                if document.get(cid).is_none() {
                    return Err(stale_node(&ctx));
                }
                quota.check(&ctx, &document, "insertAdjacentHTML", 1)?;
                let depth = document.depth(cid);
                let within = match html::fragment_context(&document, cid) {
                    html if html == "html" => "body".to_string(),
                    within => within,
                };
                let parsed = html::parse_fragment_in(&source, &mut document, depth + 1, &within)
                    .map_err(|err| {
                        Exception::throw_syntax(
                            &ctx,
                            &format!(
                                "insertAdjacentHTML: parse error at byte {}: {}",
                                err.position, err.message
                            ),
                        )
                    })?;
                if depth >= MAX_DOM_DEPTH && !source.trim().is_empty() {
                    for node in parsed {
                        document.tombstone_subtree(node);
                    }
                    return Err(tree_error(&ctx, "insertAdjacentHTML", TreeError::TooDeep));
                }
                // The parser stopped at the node cap (D11): refuse as a whole.
                if document.node_room() == 0 {
                    for node in parsed {
                        document.tombstone_subtree(node);
                    }
                    return Err(quota.refuse(&ctx, "insertAdjacentHTML"));
                }
                Ok(parsed.into_iter().map(NodeId::raw).collect())
            },
        ),
    )?;

    // `Element.attributes`: the attribute names, in the arena's order (a
    // BTreeMap — sorted, where Chrome keeps insertion order).
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_attribute_names",
        Func::from(move |id: u32| -> Vec<String> {
            dom_g
                .borrow()
                .element_data(NodeId::from_raw(id))
                .map(|e| e.attributes.keys().cloned().collect())
                .unwrap_or_default()
        }),
    )?;

    globals.set(
        "__mb_doc_current_script",
        Func::from(move || -> Option<u32> { current_script.get() }),
    )?;

    // `compareDocumentPosition` (round 5 2a): the bitmask for two nodes,
    // `-1` standing for the document.
    let dom_g = dom.clone();
    globals.set(
        "__mb_node_position",
        Func::from(move |reference: i64, other: i64| -> u32 {
            node_position(&dom_g.borrow(), reference, other)
        }),
    )?;
    // `isEqualNode` (hani layer 4 — off-table 4/6).
    let dom_g = dom.clone();
    globals.set(
        "__mb_node_equal",
        Func::from(move |a: u32, b: u32| -> bool {
            nodes_equal(&dom_g.borrow(), NodeId::from_raw(a), NodeId::from_raw(b))
        }),
    )?;

    super::select::register(ctx, &dom)?;
    ctx.eval::<(), _>(DOM_API_BOOT)?;
    Ok(())
}

const POSITION_DISCONNECTED: u32 = 0x01;
const POSITION_PRECEDING: u32 = 0x02;
const POSITION_FOLLOWING: u32 = 0x04;
const POSITION_CONTAINS: u32 = 0x08;
const POSITION_CONTAINED_BY: u32 = 0x10;
const POSITION_IMPLEMENTATION_SPECIFIC: u32 = 0x20;

/// The node and its ancestors, root last; a connected node's chain ends
/// with `None` — the document above the top-level nodes.
fn ancestor_chain(document: &Document, id: i64) -> Vec<Option<NodeId>> {
    if id < 0 {
        return vec![None];
    }
    let Ok(raw) = u32::try_from(id) else {
        return Vec::new();
    };
    let mut chain = Vec::new();
    let mut cur = Some(NodeId::from_raw(raw));
    while let Some(node) = cur {
        let Some(data) = document.get(node) else {
            break;
        };
        chain.push(Some(node));
        cur = data.parent;
    }
    if chain
        .last()
        .copied()
        .flatten()
        .is_some_and(|top| document.roots().contains(&top))
    {
        chain.push(None);
    }
    chain
}

/// DOM `compareDocumentPosition(other)` called on `reference` — the flags
/// describe where `other` is. Disconnected trees order by node id (the
/// spec only asks for a consistent answer).
fn node_position(document: &Document, reference: i64, other: i64) -> u32 {
    if reference == other {
        return 0;
    }
    let mine = ancestor_chain(document, reference);
    let theirs = ancestor_chain(document, other);
    if mine.is_empty() || theirs.is_empty() || mine.last() != theirs.last() {
        let order = if reference < other {
            POSITION_FOLLOWING
        } else {
            POSITION_PRECEDING
        };
        return POSITION_DISCONNECTED | POSITION_IMPLEMENTATION_SPECIFIC | order;
    }
    // Walk down from the shared top until the chains part.
    let (mut i, mut j) = (mine.len(), theirs.len());
    while i > 0 && j > 0 && mine[i - 1] == theirs[j - 1] {
        i -= 1;
        j -= 1;
    }
    if i == 0 {
        return POSITION_CONTAINED_BY | POSITION_FOLLOWING;
    }
    if j == 0 {
        return POSITION_CONTAINS | POSITION_PRECEDING;
    }
    // Siblings under the shared parent (`None` = among the top-level nodes).
    let siblings: &[NodeId] = match mine.get(i) {
        Some(Some(parent)) => document
            .get(*parent)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[]),
        _ => document.roots(),
    };
    let index = |node: Option<NodeId>| node.and_then(|n| siblings.iter().position(|&s| s == n));
    match (index(mine[i - 1]), index(theirs[j - 1])) {
        (Some(a), Some(b)) if b < a => POSITION_PRECEDING,
        _ => POSITION_FOLLOWING,
    }
}

/// DOM `isEqualNode`: the same kind, tag, attributes (as a set — the map
/// is ordered) and text, with children equal pairwise. A work list, not
/// recursion, so a deep tree can't overflow the stack.
fn nodes_equal(document: &Document, a: NodeId, b: NodeId) -> bool {
    let mut pending = vec![(a, b)];
    while let Some((x, y)) = pending.pop() {
        if x == y {
            continue;
        }
        let (Some(nx), Some(ny)) = (document.get(x), document.get(y)) else {
            return false;
        };
        if nx.node_type != ny.node_type || nx.children.len() != ny.children.len() {
            return false;
        }
        pending.extend(nx.children.iter().copied().zip(ny.children.iter().copied()));
    }
    true
}

fn collect(document: &Document, kind: u32, root: Option<NodeId>, arg: &str) -> Vec<NodeId> {
    if kind == BY_FORM {
        return root.map_or_else(Vec::new, |form| form_controls(document, form));
    }
    if kind == OPTIONS {
        return root.map_or_else(Vec::new, |select| document.select_options(select).collect());
    }
    if kind == CHOSEN_OPTIONS {
        return root.map_or_else(Vec::new, |select| document.chosen_options(select));
    }
    if kind == CHILD_ELEMENTS || kind == CHILD_NODES {
        let node = root.and_then(|root| document.get(root));
        let children = node.map_or(&[][..], |node| &node.children).iter().copied();
        return children
            .filter(|&id| kind == CHILD_NODES || document.element_data(id).is_some())
            .collect();
    }
    let classes: Vec<&str> = arg.split_ascii_whitespace().collect();
    if kind == BY_CLASS && classes.is_empty() {
        return Vec::new();
    }
    let matches = |id: NodeId| -> bool {
        let Some(element) = document.element_data(id) else {
            return false;
        };
        match kind {
            // HTML names compare ASCII case-insensitively; `*` is every element.
            BY_TAG => arg == "*" || element.tag_name.eq_ignore_ascii_case(arg),
            BY_CLASS => element.attributes.get("class").is_some_and(|value| {
                let own: Vec<&str> = value.split_ascii_whitespace().collect();
                classes.iter().all(|c| own.contains(c))
            }),
            BY_NAME => element.attributes.get("name").is_some_and(|v| v == arg),
            _ => false,
        }
    };
    // Pre-order, iteratively (trees are ≤ MAX_DOM_DEPTH deep anyway).
    let mut stack: Vec<NodeId> = match root {
        Some(id) => match document.get(id) {
            Some(node) => node.children.iter().rev().copied().collect(),
            None => return Vec::new(),
        },
        None => document.roots().iter().rev().copied().collect(),
    };
    let mut hits = Vec::new();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if matches!(node.node_type, NodeType::Element(_)) {
            if matches(id) {
                hits.push(id);
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    hits
}

/// `form.elements` in tree order — the whole document, since a `form=`
/// attribute can tie a control outside the form to it.
fn form_controls(document: &Document, form: NodeId) -> Vec<NodeId> {
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    let mut hits = Vec::new();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(e) = &node.node_type {
            let listed = match e.tag_name.as_str() {
                "button" | "fieldset" | "object" | "output" | "select" | "textarea" => true,
                "input" => !e
                    .attributes
                    .get("type")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("image")),
                _ => false,
            };
            if listed && super::activation::form_owner(document, id) == Some(form) {
                hits.push(id);
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    hits
}

const DOM_API_BOOT: &str = include_str!("boot/dom_api_boot.js");

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(html_src: &str) -> Document {
        crate::html::parse(html_src).unwrap()
    }

    fn tags(document: &Document, ids: &[NodeId]) -> Vec<String> {
        ids.iter()
            .map(|id| document.element_data(*id).unwrap().tag_name.clone())
            .collect()
    }

    #[test]
    fn collect_by_tag_excludes_the_root_element_and_keeps_tree_order() {
        let d = doc("<html><body><div id=a><p><span></span></p><DIV></DIV></div></body></html>");
        let all = collect(&d, BY_TAG, None, "div");
        assert_eq!(all.len(), 2);
        let outer = all[0];
        let inner = collect(&d, BY_TAG, Some(outer), "*");
        assert_eq!(tags(&d, &inner), ["p", "span", "div"]);
    }

    #[test]
    fn collect_by_class_needs_every_token() {
        let d = doc("<div><i class='a b'></i><i class='a'></i><i class='b a c'></i></div>");
        assert_eq!(collect(&d, BY_CLASS, None, " a  b ").len(), 2);
        assert!(collect(&d, BY_CLASS, None, "   ").is_empty());
    }
}
