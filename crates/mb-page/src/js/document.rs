// `document` global for the rquickjs bridge. Like `element.rs`, the
// shape is "Rust hooks under `__mb_doc_*`, JS-side bootstrap assembles
// the wrapper". Hooks return raw NodeIds (`u32`) or `Option<u32>`; the
// JS bootstrap maps those through `__mb_make_element` (installed by
// `element::run_dom_bootstrap`) so the wrapper population is a single
// concern.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Exception, Result, prelude::Func};

use crate::css;
use crate::dom::{Document, NodeId, NodeType};

use super::element::{NodeQuota, fresh_attr_map, matches_static_selector};
use crate::dom_select::MatchingState;

use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};

pub(super) fn register_document(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    quota: NodeQuota,
    focused: Rc<Cell<Option<NodeId>>>,
) -> Result<()> {
    let globals = ctx.globals();

    // `document.activeElement` / `shadowRoot.activeElement` (compat round
    // 7 2e): the page focus `BrowserState` keeps (pushed through
    // `JsRuntime::set_focused_element`), retargeted to the asked scope.
    // `scope` -1 = the document. The boot takes and deletes it.
    let dom_g = dom.clone();
    globals.set(
        "__mb_active_element",
        Func::from(move |scope: i32| -> Option<u32> {
            let document = dom_g.borrow();
            let scope = u32::try_from(scope).ok().map(NodeId::from_raw);
            active_element(&document, focused.get(), scope).map(|n| n.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_get_element_by_id",
        Func::from(move |id: String| -> Option<u32> {
            let document = dom_g.borrow();
            find_by_id(&document, &id).map(|n| n.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_query_selector",
        Func::from(
            move |ctx: Ctx<'_>, selector_text: String| -> Result<Option<u32>> {
                let selector = css::parse_selector(&selector_text).map_err(|err| {
                    Exception::throw_syntax(
                        &ctx,
                        &format!(
                            "invalid selector `{selector_text}`: {} (at byte {})",
                            err.message, err.position
                        ),
                    )
                })?;
                let document = dom_g.borrow();
                Ok(find_first_match(&document, &selector).map(|n| n.raw()))
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_query_selector_all",
        Func::from(
            move |ctx: Ctx<'_>, selector_text: String| -> Result<Vec<u32>> {
                let selector = css::parse_selector(&selector_text).map_err(|err| {
                    Exception::throw_syntax(
                        &ctx,
                        &format!(
                            "invalid selector `{selector_text}`: {} (at byte {})",
                            err.message, err.position
                        ),
                    )
                })?;
                let document = dom_g.borrow();
                Ok(find_all_matches(&document, &selector)
                    .into_iter()
                    .map(|n| n.raw())
                    .collect())
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_get_elements_by_class_name",
        Func::from(move |raw: String| -> Vec<u32> {
            let tokens: Vec<String> = raw.split_whitespace().map(String::from).collect();
            if tokens.is_empty() {
                return Vec::new();
            }
            let document = dom_g.borrow();
            collect_by_class(&document, &tokens)
                .into_iter()
                .map(|n| n.raw())
                .collect()
        }),
    )?;

    // Node creation checks the per-document cap first (D11).
    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_doc_create_element",
        Func::from(move |ctx: Ctx<'_>, tag: String| -> Result<u32> {
            let lower = tag.to_ascii_lowercase();
            let mut document = dom_g.borrow_mut();
            quota_g.check(&ctx, &document, "createElement", 1)?;
            Ok(document.create_element(lower, fresh_attr_map()).raw())
        }),
    )?;

    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_doc_create_text_node",
        Func::from(move |ctx: Ctx<'_>, text: String| -> Result<u32> {
            let mut document = dom_g.borrow_mut();
            quota_g.check(&ctx, &document, "createTextNode", 1)?;
            Ok(document.create_text(text).raw())
        }),
    )?;

    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_doc_create_comment",
        Func::from(move |ctx: Ctx<'_>, data: String| -> Result<u32> {
            let mut document = dom_g.borrow_mut();
            quota_g.check(&ctx, &document, "createComment", 1)?;
            Ok(document.create_comment(data).raw())
        }),
    )?;

    // Compat round 6 1b: fragments are arena nodes (no parent, never a
    // root); a `<template>`'s content is one, made on first ask.
    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_doc_create_fragment",
        Func::from(move |ctx: Ctx<'_>| -> Result<u32> {
            let mut document = dom_g.borrow_mut();
            quota_g.check(&ctx, &document, "createDocumentFragment", 1)?;
            Ok(document.create_fragment().raw())
        }),
    )?;

    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_template_content",
        Func::from(move |ctx: Ctx<'_>, id: u32| -> Result<Option<u32>> {
            let mut document = dom_g.borrow_mut();
            let id = NodeId::from_raw(id);
            if document.template_content(id).is_none() {
                quota_g.check(&ctx, &document, "content", 1)?;
            }
            Ok(document.ensure_template_content(id).map(|n| n.raw()))
        }),
    )?;

    // Minimal `attachShadow` (compat round 6, pulled forward from step 4 —
    // user, 2026-12-06): the root is an unrendered fragment
    // (`dom::ShadowRoot`). A refusal throws a `NotSupportedError`.
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_attach_shadow",
        Func::from(move |ctx: Ctx<'_>, id: u32, open: bool| -> Result<u32> {
            let mut document = dom_g.borrow_mut();
            quota.check(&ctx, &document, "attachShadow", 1)?;
            match document.attach_shadow(NodeId::from_raw(id), open) {
                Ok(root) => Ok(root.raw()),
                Err(err) => {
                    let thrown = Exception::from_message(
                        ctx.clone(),
                        &format!("Failed to execute 'attachShadow' on 'Element': {err}"),
                    )
                    .and_then(|e| {
                        e.as_object().set("name", "NotSupportedError")?;
                        Ok(e)
                    });
                    Err(match thrown {
                        Ok(e) => e.throw(),
                        Err(e) => e,
                    })
                }
            }
        }),
    )?;

    // `host.shadowRoot`: the root — closed ones too (an approximation,
    // compat round 6 D5 가: a closed root acts as an open one except for
    // `mode`; AGENTS.md).
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_shadow_root",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .shadow_root(NodeId::from_raw(id))
                .map(|shadow| shadow.root.raw())
        }),
    )?;

    // `assignedSlot` (round 6 4b): the slot a node is assigned to.
    let dom_g = dom.clone();
    globals.set(
        "__mb_assigned_slot",
        Func::from(move |id: u32| -> Option<u32> {
            dom_g
                .borrow()
                .assigned_slot(NodeId::from_raw(id))
                .map(|n| n.raw())
        }),
    )?;

    // Whether a node's tree is a shadow tree (round 6 4b — flattening
    // only follows slots in shadow trees).
    let dom_g = dom.clone();
    globals.set(
        "__mb_in_shadow_tree",
        Func::from(move |id: u32| -> bool {
            dom_g
                .borrow()
                .containing_shadow_root(NodeId::from_raw(id))
                .is_some()
        }),
    )?;

    // `slot.assignedNodes()` (round 6 4b): the nodes assigned to a slot,
    // in order — not flattened (the boot flattens).
    let dom_g = dom.clone();
    globals.set(
        "__mb_assigned_nodes",
        Func::from(move |id: u32| -> Vec<u32> {
            let document = dom_g.borrow();
            document
                .assigned_nodes(NodeId::from_raw(id))
                .iter()
                .map(|n| n.raw())
                .collect()
        }),
    )?;

    // A shadow root's host, or `None` for any other node.
    let dom_g = dom.clone();
    globals.set(
        "__mb_shadow_host",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document.shadow_host(NodeId::from_raw(id)).map(|n| n.raw())
        }),
    )?;

    // A shadow root's mode: `true` = open.
    let dom_g = dom.clone();
    globals.set(
        "__mb_shadow_open",
        Func::from(move |id: u32| -> bool {
            let document = dom_g.borrow();
            let root = NodeId::from_raw(id);
            document
                .shadow_host(root)
                .and_then(|host| document.shadow_root(host))
                .is_some_and(|shadow| shadow.open)
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_body",
        Func::from(move || -> Option<u32> {
            let document = dom_g.borrow();
            document.body().map(|n| n.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_head",
        Func::from(move || -> Option<u32> {
            let document = dom_g.borrow();
            document.head().map(|n| n.raw())
        }),
    )?;

    // `document.documentElement` — the `<html>` root of a parsed page
    // (compat round 3 step 1r); `null` for a fragment-style document.
    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_document_element",
        Func::from(move || -> Option<u32> {
            let document = dom_g.borrow();
            document.document_element().map(|n| n.raw())
        }),
    )?;

    // The `document` object itself — assembled JS-side so its methods
    // delegate through the `__mb_make_*` factories the element bootstrap
    // installs. Run AFTER `run_dom_bootstrap` so the factories exist.
    ctx.eval::<(), _>(DOCUMENT_BOOT)?;

    Ok(())
}

const DOCUMENT_BOOT: &str = include_str!("boot/document_boot.js");

/// HTML's `activeElement` for `scope` (`None` = the document, else a
/// shadow root): the focused element retargeted into that tree — its
/// shadow host, the host's host, … until the element is in `scope`'s own
/// tree. For the document, nothing focused (or a focus no longer in the
/// document) is the body, else the document element; for a shadow root
/// it is `None`.
pub(super) fn active_element(
    document: &Document,
    focused: Option<NodeId>,
    scope: Option<NodeId>,
) -> Option<NodeId> {
    let focused = focused.filter(|&id| document.is_connected(id));
    let mut candidate = match (focused, scope) {
        (Some(id), _) => id,
        (None, None) => return document.body().or_else(|| document.document_element()),
        (None, Some(_)) => return None,
    };
    let mut steps = 0;
    loop {
        let root = document.containing_shadow_root(candidate);
        if root == scope {
            return Some(candidate);
        }
        let Some(root) = root else {
            // Reached the document tree without passing `scope`.
            return None;
        };
        // Each hop leaves one shadow tree; the DOM depth cap bounds them.
        steps += 1;
        if steps > crate::dom::MAX_DOM_DEPTH {
            return None;
        }
        candidate = document.shadow_host(root)?;
    }
}

// ---- Pure DOM walk helpers (lifted from boa version) ------------------

fn find_by_id(document: &Document, id: &str) -> Option<NodeId> {
    for &root in document.roots() {
        if let Some(found) = walk_for_id(document, root, id) {
            return Some(found);
        }
    }
    None
}

fn walk_for_id(document: &Document, node_id: NodeId, id: &str) -> Option<NodeId> {
    let node = document.get(node_id)?;
    if let NodeType::Element(elem) = &node.node_type
        && elem.attributes.get("id").is_some_and(|v| v == id)
    {
        return Some(node_id);
    }
    for child in &node.children {
        if let Some(found) = walk_for_id(document, *child, id) {
            return Some(found);
        }
    }
    None
}

fn collect_by_class(document: &Document, tokens: &[String]) -> Vec<NodeId> {
    let mut hits: Vec<NodeId> = Vec::new();
    for &root in document.roots() {
        walk_collect_by_class(document, root, tokens, &mut hits);
    }
    hits
}

fn walk_collect_by_class(
    document: &Document,
    node_id: NodeId,
    tokens: &[String],
    hits: &mut Vec<NodeId>,
) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type
        && let Some(class_attr) = elem.attributes.get("class")
    {
        let classes: Vec<&str> = class_attr.split_whitespace().collect();
        if tokens.iter().all(|t| classes.iter().any(|c| *c == t)) {
            hits.push(node_id);
        }
    }
    let children = node.children.clone();
    for child in children {
        walk_collect_by_class(document, child, tokens, hits);
    }
}

pub(crate) fn find_first_match(document: &Document, selector: &css::Selector) -> Option<NodeId> {
    let state = MatchingState::default();
    let mut caches = SelectorCaches::default();
    let mut ctx = MatchingContext::<crate::css::MiniBrowserSelectorImpl>::new(
        MatchingMode::Normal,
        None,
        &mut caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );
    for &root in document.roots() {
        if let Some(found) = walk_for_match(document, root, selector, &state, &mut ctx) {
            return Some(found);
        }
    }
    None
}

// Collect every element matching `selector`, in document order. Mirrors
// `find_first_match` but never short-circuits.
fn find_all_matches(document: &Document, selector: &css::Selector) -> Vec<NodeId> {
    let state = MatchingState::default();
    let mut caches = SelectorCaches::default();
    let mut ctx = MatchingContext::<crate::css::MiniBrowserSelectorImpl>::new(
        MatchingMode::Normal,
        None,
        &mut caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );
    let mut hits: Vec<NodeId> = Vec::new();
    for &root in document.roots() {
        walk_collect_matches(document, root, selector, &state, &mut ctx, &mut hits);
    }
    hits
}

fn walk_collect_matches(
    document: &Document,
    node_id: NodeId,
    selector: &css::Selector,
    state: &MatchingState,
    ctx: &mut MatchingContext<'_, crate::css::MiniBrowserSelectorImpl>,
    hits: &mut Vec<NodeId>,
) {
    if matches_static_selector(document, node_id, selector, state, ctx) {
        hits.push(node_id);
    }
    let children: Vec<NodeId> = match document.get(node_id) {
        Some(node) => node.children.clone(),
        None => return,
    };
    for child in &children {
        walk_collect_matches(document, *child, selector, state, ctx, hits);
    }
}

fn walk_for_match(
    document: &Document,
    node_id: NodeId,
    selector: &css::Selector,
    state: &MatchingState,
    ctx: &mut MatchingContext<'_, crate::css::MiniBrowserSelectorImpl>,
) -> Option<NodeId> {
    if matches_static_selector(document, node_id, selector, state, ctx) {
        return Some(node_id);
    }
    let children: Vec<NodeId> = {
        let node = document.get(node_id)?;
        node.children.clone()
    };
    for child in &children {
        if let Some(found) = walk_for_match(document, *child, selector, state, ctx) {
            return Some(found);
        }
    }
    None
}
