// Element / Text / DOMTokenList wrapper hooks for the rquickjs bridge.
//
// Pattern (Phase 4.8b): all Rust callbacks are flat top-level globals
// keyed by raw `NodeId` u32s — `__mb_elem_<op>(id, ...)` — taking only
// primitive args (u32 / String / bool / Vec<u32>). That keeps every Rust
// closure to a single lifetime placeholder (the `Ctx<'js>` it sometimes
// needs for throwing), sidestepping the HRTB unification trap that bites
// closures with both `Ctx<'js>` and any other `Object<'js>` /
// `Value<'js>` argument.
//
// WRAPPER MODEL (SPA Tier 1 #5 — prototype inheritance, the keystone):
// The Element / Text / DocumentFragment wrappers are assembled JS-side by
// `__mb_make_element` / `__mb_make_text` / `__mb_make_node` /
// `__mb_make_fragment`. Each *instance* carries only a single
// non-enumerable own property — `_nodeId` (the raw u32). Every accessor
// and method lives ONCE on a shared prototype:
//   - element wrappers  = `Object.create(HTMLElement.prototype)`; members
//     installed on `HTMLElement.prototype`, each reading `this._nodeId`.
//   - text wrappers     = `Object.create(Text.prototype)`.
//   - fragment wrappers = `Object.create(DocumentFragment.prototype)`.
// The constructor ladder those prototypes hang off is laid down by
// `dom_globals.rs` (`EventTarget → Node → Element → HTMLElement`, etc.).
//
// Why prototype-based (vs the old per-instance `defineProperty`): it makes
// `el instanceof HTMLElement`, `Object.getPrototypeOf(el) ===
// HTMLElement.prototype`, and — crucially — framework/polyfill prototype
// patching (`Element.prototype.foo = fn`, walked via the inheritance
// chain) all behave the way real DOM consumers assume. The old model hung
// accessors on each instance, so a patch on `Element.prototype` was
// invisible to our wrappers and `instanceof` always failed. This is the
// single change that unblocks classic-bundle frameworks (Preact, etc.).
//
// The bootstrap registers `document` last so the document methods can
// reach the same factory; see `register_dom_bootstrap`.

use super::util::Text;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::{Ctx, Exception, Result, prelude::Func};

use super::ElementRect;
use super::mutation::{self, SharedObservers};
use crate::css::{self, Selector};
use crate::dom::{AttrMap, Document, MAX_DOM_DEPTH, NodeId, NodeType, TreeError};
use crate::dom_select::{MatchingElement, MatchingState};
use crate::html;

use selectors::Element as _;
use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn register_element_hooks(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    layout_rects: Rc<RefCell<HashMap<NodeId, ElementRect>>>,
    details_toggles: super::activation::DetailsToggles,
    scroll: super::scroll::SharedScroll,
    quota: NodeQuota,
    mutations: SharedObservers,
    canvases: super::canvas::SharedCanvases,
) -> Result<()> {
    let globals = ctx.globals();

    // ---- Element accessors ---------------------------------------------

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_node_type",
        Func::from(move |id: u32| -> u32 {
            let document = dom_g.borrow();
            match document.get(NodeId::from_raw(id)).map(|n| &n.node_type) {
                Some(NodeType::Element(_)) => 1,
                Some(NodeType::Text(_)) => 3,
                Some(NodeType::Comment(_)) => 8,
                Some(NodeType::DocumentFragment) => 11,
                None => 0,
            }
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_tag_name",
        Func::from(move |id: u32| -> String {
            let document = dom_g.borrow();
            document
                .element_data(NodeId::from_raw(id))
                .map(|e| e.tag_name.to_ascii_uppercase())
                .unwrap_or_default()
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_text_content",
        Func::from(move |id: u32| -> String {
            let document = dom_g.borrow();
            // A stale slot (no node) reads as "" — `collect_text_content`
            // is None only then. (An older comment here described a
            // NUL-prefixed "stale" marker; nothing produces or reads one.)
            collect_text_content(&document, NodeId::from_raw(id)).unwrap_or_default()
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_text_content_alive",
        Func::from(move |id: u32| -> bool { dom_g.borrow().get(NodeId::from_raw(id)).is_some() }),
    )?;

    let dom_g = dom.clone();
    let quota_g = quota.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_set_text_content",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(text): Text| -> Result<()> {
                let nid = NodeId::from_raw(id);
                let mut document = dom_g.borrow_mut();
                if document.get(nid).is_none() {
                    return Err(stale_node(&ctx));
                }
                quota_g.check(
                    &ctx,
                    &document,
                    "textContent",
                    usize::from(!text.is_empty()),
                )?;
                let removed = document
                    .get(nid)
                    .map(|n| n.children.clone())
                    .unwrap_or_default();
                document
                    .replace_with_text(nid, text)
                    .map_err(|err| tree_error(&ctx, "textContent", err))?;
                let added = document
                    .get(nid)
                    .map(|n| n.children.clone())
                    .unwrap_or_default();
                mo.borrow_mut()
                    .queue_child_list(&document, nid, &added, &removed, None, None);
                drop(document);
                mutation::schedule(&ctx, &mo);
                Ok(())
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_value",
        Func::from(move |id: u32| -> String { dom_g.borrow().control_value(NodeId::from_raw(id)) }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_set_value",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(value): Text| -> Result<()> {
                let mut document = dom_g.borrow_mut();
                let id = NodeId::from_raw(id);
                match document.element_data_mut(id) {
                    // (The option that has it is chosen, or none.)
                    Some(elem) if elem.tag_name == "select" => {
                        let has_it = |&option: &NodeId| document.control_value(option) == value;
                        let option = document.select_options(id).find(has_it);
                        document.choose_option(id, option);
                        Ok(())
                    }
                    Some(elem) => {
                        let old = elem.attributes.insert("value".into(), value.clone());
                        touch_if_changed(&mut document, id, "value", old.as_deref(), &value);
                        Ok(())
                    }
                    None => Err(stale_node(&ctx)),
                }
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_inner_html",
        Func::from(move |id: u32| -> String {
            let document = dom_g.borrow();
            let nid = NodeId::from_raw(id);
            if document.get(nid).is_none() {
                return String::new();
            }
            let mut buf = String::new();
            serialize_children(&document, nid, &mut buf);
            buf
        }),
    )?;

    // `outerHTML` (compat round 7 4h): the element and its children, the
    // same serializer as `innerHTML`.
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_outer_html",
        Func::from(move |id: u32| -> String {
            let document = dom_g.borrow();
            let mut buf = String::new();
            serialize_node(&document, NodeId::from_raw(id), &mut buf);
            buf
        }),
    )?;

    // The old children are detached, not tombstoned (compat round 6 D11):
    // like `removeChild`, they stay live nodes a script may still hold
    // (Svelte/Lit keep references; MutationObserver `removedNodes`), with
    // their listeners. Memory is bounded by the node cap.
    let dom_g = dom.clone();
    let quota_g = quota.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_set_inner_html",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(html): Text| -> Result<()> {
                let nid = NodeId::from_raw(id);
                let mut document = dom_g.borrow_mut();
                if document.get(nid).is_none() {
                    return Err(stale_node(&ctx));
                }
                quota_g.check(&ctx, &document, "innerHTML", 1)?;
                // A `<template>`'s markup is its content fragment's (compat
                // round 6 1b).
                let context = html::fragment_context(&document, nid);
                let nid = document.ensure_template_content(nid).unwrap_or(nid);
                // Parse first, at the element's depth, so content past
                // MAX_DOM_DEPTH flattens like a document parse — and so a
                // refusal (element already at the cap) changes nothing.
                let depth = document.depth(nid);
                let parsed = html::parse_fragment_in(&html, &mut document, depth + 1, &context)
                    .map_err(|err| {
                        Exception::throw_syntax(
                            &ctx,
                            &format!(
                                "innerHTML: parse error at byte {}: {}",
                                err.position, err.message
                            ),
                        )
                    })?;
                if depth >= MAX_DOM_DEPTH && !html.trim().is_empty() {
                    for node in parsed {
                        document.tombstone_subtree(node);
                    }
                    return Err(tree_error(&ctx, "innerHTML", TreeError::TooDeep));
                }
                // The parser stopped at the node cap: refuse, as a whole.
                if document.node_room() == 0 {
                    for node in parsed {
                        document.tombstone_subtree(node);
                    }
                    return Err(quota_g.refuse(&ctx, "innerHTML"));
                }
                let old_kids: Vec<NodeId> = document
                    .get(nid)
                    .map(|n| n.children.clone())
                    .unwrap_or_default();
                for &kid in &old_kids {
                    document.detach(kid);
                }
                for &child in &parsed {
                    // Fits by construction (parsed at depth + 1); the check
                    // runs anyway.
                    document
                        .append_child(nid, child)
                        .map_err(|err| tree_error(&ctx, "innerHTML", err))?;
                }
                // One record: "replace all" (DOM).
                mo.borrow_mut()
                    .queue_child_list(&document, nid, &parsed, &old_kids, None, None);
                drop(document);
                mutation::schedule(&ctx, &mo);
                Ok(())
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_parent_element",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .get(NodeId::from_raw(id))
                .and_then(|n| n.parent)
                .filter(|pid| {
                    matches!(
                        document.get(*pid).map(|n| &n.node_type),
                        Some(NodeType::Element(_))
                    )
                })
                .map(|p| p.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_previous_element_sibling",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .previous_element_sibling(NodeId::from_raw(id))
                .map(|n| n.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_next_element_sibling",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .next_element_sibling(NodeId::from_raw(id))
                .map(|n| n.raw())
        }),
    )?;

    // ---- Node-level tree traversal (text + element, unfiltered) ---------
    // These back the WHATWG `Node` accessors (parentNode / childNodes /
    // firstChild / nextSibling / ...). Unlike the `*Element*` variants
    // above they do NOT skip text nodes — Preact/React differs walk the
    // raw node tree and rely on text nodes appearing. The JS wrappers map
    // the returned ids through `makeNode` so each comes back as the right
    // (Element or Text) wrapper.
    let dom_g = dom.clone();
    globals.set(
        "__mb_node_parent",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .get(NodeId::from_raw(id))
                .and_then(|n| n.parent)
                .map(|p| p.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_node_child_nodes",
        Func::from(move |id: u32| -> Vec<u32> {
            let document = dom_g.borrow();
            match document.get(NodeId::from_raw(id)) {
                Some(node) => node.children.iter().map(|c| c.raw()).collect(),
                None => Vec::new(),
            }
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_node_first_child",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .get(NodeId::from_raw(id))
                .and_then(|n| n.children.first().copied())
                .map(|c| c.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_node_last_child",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .get(NodeId::from_raw(id))
                .and_then(|n| n.children.last().copied())
                .map(|c| c.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_node_next_sibling",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document.next_sibling(NodeId::from_raw(id)).map(|n| n.raw())
        }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_node_prev_sibling",
        Func::from(move |id: u32| -> Option<u32> {
            let document = dom_g.borrow();
            document
                .previous_sibling(NodeId::from_raw(id))
                .map(|n| n.raw())
        }),
    )?;

    // ---- Attribute / class-list ----------------------------------------

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_get_attribute",
        Func::from(move |id: u32, Text(name): Text| -> Option<String> {
            let document = dom_g.borrow();
            document
                .element_data(NodeId::from_raw(id))
                .and_then(|e| e.attributes.get(&name).cloned())
        }),
    )?;

    // Two of each: the content attribute API (`setAttribute`, reflected
    // setters — MutationObserver records, compat round 6 2a) and the
    // `_state` pair for state this engine keeps in an attribute where
    // Chrome keeps IDL state (`checked`/`selected` — a click's toggle and
    // the property setters): no record.
    for (set_name, remove_name, recorded) in [
        (
            "__mb_elem_set_attribute",
            "__mb_elem_remove_attribute",
            true,
        ),
        (
            "__mb_elem_set_attribute_state",
            "__mb_elem_remove_attribute_state",
            false,
        ),
    ] {
        let dom_g = dom.clone();
        let toggles = details_toggles.clone();
        let mo = recorded.then(|| mutations.clone());
        let canvas_store = canvases.clone();
        globals.set(
            set_name,
            Func::from(
                move |ctx: Ctx<'_>, id: u32, Text(name): Text, Text(value): Text| -> Result<()> {
                    let nid = NodeId::from_raw(id);
                    let mut document = dom_g.borrow_mut();
                    let old = match document.element_data_mut(nid) {
                        Some(elem) => {
                            if name == "open" && elem.tag_name == "details" {
                                note_details_toggle(
                                    &toggles,
                                    id,
                                    elem.attributes.contains_key("open"),
                                    true,
                                );
                            }
                            elem.before_attribute(&name);
                            elem.attributes.insert(name.clone(), value.clone())
                        }
                        None => return Err(stale_node(&ctx)),
                    };
                    // The record is queued either way (DOM "change an
                    // attribute" runs for an equal value too); only an
                    // unchanged view is kept (compat round 8 1a).
                    touch_if_changed(&mut document, nid, &name, old.as_deref(), &value);
                    let resized = canvas_store
                        .borrow_mut()
                        .attribute_written(&document, nid, &name);
                    if let Some(mo) = &mo {
                        mo.borrow_mut().queue_attribute(&document, nid, &name, old);
                        drop(document);
                        mutation::schedule(&ctx, mo);
                    } else {
                        drop(document);
                    }
                    if resized {
                        super::canvas::reset_context(&ctx, id);
                    }
                    Ok(())
                },
            ),
        )?;

        // removeAttribute: differs only by removing the key. Missing key
        // is a silent no-op (per spec — no record either), but a stale
        // receiver still throws so the contract matches the other
        // element mutators.
        let dom_g = dom.clone();
        let toggles = details_toggles.clone();
        let mo = recorded.then(|| mutations.clone());
        let canvas_store = canvases.clone();
        globals.set(
            remove_name,
            Func::from(
                move |ctx: Ctx<'_>, id: u32, Text(name): Text| -> Result<()> {
                    let nid = NodeId::from_raw(id);
                    let mut document = dom_g.borrow_mut();
                    let old = match document.element_data_mut(nid) {
                        Some(elem) => {
                            if name == "open" && elem.tag_name == "details" {
                                note_details_toggle(
                                    &toggles,
                                    id,
                                    elem.attributes.contains_key("open"),
                                    false,
                                );
                            }
                            elem.before_attribute(&name);
                            elem.attributes.remove(&name)
                        }
                        None => return Err(stale_node(&ctx)),
                    };
                    if old.is_some() {
                        // Logged with the value it had (compat round 8 1b).
                        document.touch_attribute(nid, &name, old.as_deref());
                        let resized = canvas_store
                            .borrow_mut()
                            .attribute_written(&document, nid, &name);
                        if let Some(mo) = &mo {
                            mo.borrow_mut().queue_attribute(&document, nid, &name, old);
                            drop(document);
                            mutation::schedule(&ctx, mo);
                        } else {
                            drop(document);
                        }
                        if resized {
                            super::canvas::reset_context(&ctx, id);
                        }
                    }
                    Ok(())
                },
            ),
        )?;
    }

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_class_list_add",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, tokens: Vec<String>| -> Result<()> {
                for t in &tokens {
                    validate_class_token(&ctx, t)?;
                }
                let mut document = dom_g.borrow_mut();
                let elem = document
                    .element_data_mut(NodeId::from_raw(id))
                    .ok_or_else(|| stale_node(&ctx))?;
                let mut existing = parse_class_tokens(
                    elem.attributes
                        .get("class")
                        .map(String::as_str)
                        .unwrap_or(""),
                );
                for t in tokens {
                    if !existing.iter().any(|e| e == &t) {
                        existing.push(t);
                    }
                }
                let class = existing.join(" ");
                let old = elem.attributes.insert("class".into(), class.clone());
                touch_if_changed(
                    &mut document,
                    NodeId::from_raw(id),
                    "class",
                    old.as_deref(),
                    &class,
                );
                record_attribute(&ctx, &mo, document, id, "class", old);
                Ok(())
            },
        ),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_class_list_remove",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, tokens: Vec<String>| -> Result<()> {
                for t in &tokens {
                    validate_class_token(&ctx, t)?;
                }
                let mut document = dom_g.borrow_mut();
                let elem = document
                    .element_data_mut(NodeId::from_raw(id))
                    .ok_or_else(|| stale_node(&ctx))?;
                let mut existing = parse_class_tokens(
                    elem.attributes
                        .get("class")
                        .map(String::as_str)
                        .unwrap_or(""),
                );
                existing.retain(|t| !tokens.iter().any(|d| d == t));
                let class = existing.join(" ");
                let old = elem.attributes.insert("class".into(), class.clone());
                touch_if_changed(
                    &mut document,
                    NodeId::from_raw(id),
                    "class",
                    old.as_deref(),
                    &class,
                );
                record_attribute(&ctx, &mo, document, id, "class", old);
                Ok(())
            },
        ),
    )?;

    // toggle returns the post-call presence (bool).
    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_class_list_toggle",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(token): Text, force: Option<bool>| -> Result<bool> {
                validate_class_token(&ctx, &token)?;
                let mut document = dom_g.borrow_mut();
                let elem = document
                    .element_data_mut(NodeId::from_raw(id))
                    .ok_or_else(|| stale_node(&ctx))?;
                let mut tokens = parse_class_tokens(
                    elem.attributes
                        .get("class")
                        .map(String::as_str)
                        .unwrap_or(""),
                );
                let already = tokens.iter().any(|t| t == &token);
                let want = force.unwrap_or(!already);
                let changed = want != already;
                if want && !already {
                    tokens.push(token);
                } else if !want && already {
                    tokens.retain(|t| t != &token);
                }
                let class = tokens.join(" ");
                let old = elem.attributes.insert("class".into(), class.clone());
                touch_if_changed(
                    &mut document,
                    NodeId::from_raw(id),
                    "class",
                    old.as_deref(),
                    &class,
                );
                // DOMTokenList `toggle` runs the update steps only when
                // the token set changed.
                if changed {
                    record_attribute(&ctx, &mo, document, id, "class", old);
                }
                Ok(want)
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_class_list_contains",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(token): Text| -> Result<bool> {
                validate_class_token(&ctx, &token)?;
                let document = dom_g.borrow();
                let Some(elem) = document.element_data(NodeId::from_raw(id)) else {
                    return Ok(false);
                };
                let tokens = parse_class_tokens(
                    elem.attributes
                        .get("class")
                        .map(String::as_str)
                        .unwrap_or(""),
                );
                Ok(tokens.iter().any(|t| t == &token))
            },
        ),
    )?;

    // ---- Tree mutation -------------------------------------------------

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_append_child",
        Func::from(move |ctx: Ctx<'_>, parent: u32, child: u32| -> Result<()> {
            let mut document = dom_g.borrow_mut();
            let pid = NodeId::from_raw(parent);
            let cid = NodeId::from_raw(child);
            if document.get(pid).is_none() || document.get(cid).is_none() {
                return Err(stale_node(&ctx));
            }
            // Checks everything before moving anything, so a refused move
            // leaves `child` where it was; a fragment moves its children.
            insert_recorded(&mut document, &mo, pid, cid, None)
                .map_err(|err| tree_error(&ctx, "appendChild", err))?;
            drop(document);
            mutation::schedule(&ctx, &mo);
            Ok(())
        }),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_remove_child",
        Func::from(move |ctx: Ctx<'_>, parent: u32, child: u32| -> Result<()> {
            let mut document = dom_g.borrow_mut();
            let pid = NodeId::from_raw(parent);
            let cid = NodeId::from_raw(child);
            if document.get(pid).is_none() {
                return Err(stale_node(&ctx));
            }
            let (previous, next) = mutation::siblings(&document, cid);
            if !document.remove_child(pid, cid) {
                return Err(Exception::throw_type(
                    &ctx,
                    "removeChild: target is not a child of this node",
                ));
            }
            // Detached, alive: a script may insert it again (2a-keep).
            mo.borrow_mut()
                .queue_child_list(&document, pid, &[], &[cid], previous, next);
            drop(document);
            mutation::schedule(&ctx, &mo);
            Ok(())
        }),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_insert_before",
        Func::from(
            move |ctx: Ctx<'_>, parent: u32, new_id: u32, ref_id: Option<u32>| -> Result<()> {
                let mut document = dom_g.borrow_mut();
                let pid = NodeId::from_raw(parent);
                let nid = NodeId::from_raw(new_id);
                if document.get(pid).is_none() {
                    return Err(stale_node(&ctx));
                }
                if document.get(nid).is_none() {
                    return Err(stale_node(&ctx));
                }
                insert_recorded(&mut document, &mo, pid, nid, ref_id.map(NodeId::from_raw))
                    .map_err(|err| tree_error(&ctx, "insertBefore", err))?;
                drop(document);
                mutation::schedule(&ctx, &mo);
                Ok(())
            },
        ),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_replace_child",
        Func::from(
            move |ctx: Ctx<'_>, parent: u32, new_id: u32, old_id: u32| -> Result<()> {
                let mut document = dom_g.borrow_mut();
                let pid = NodeId::from_raw(parent);
                if document.get(pid).is_none() {
                    return Err(stale_node(&ctx));
                }
                replace_recorded(
                    &mut document,
                    &mo,
                    pid,
                    NodeId::from_raw(new_id),
                    NodeId::from_raw(old_id),
                )
                .map_err(|err| tree_error(&ctx, "replaceChild", err))?;
                drop(document);
                mutation::schedule(&ctx, &mo);
                Ok(())
            },
        ),
    )?;

    // Returns the cloned node's id (and its node type so the JS factory
    // picks the right wrapper). Matching the boa contract: stale receiver
    // throws.
    let dom_g = dom.clone();
    let quota_g = quota.clone();
    globals.set(
        "__mb_elem_clone_node",
        Func::from(move |ctx: Ctx<'_>, id: u32, deep: bool| -> Result<u32> {
            let mut document = dom_g.borrow_mut();
            let room = document.node_room();
            let need = document.clone_size(NodeId::from_raw(id), deep, room);
            quota_g.check(&ctx, &document, "cloneNode", need)?;
            match document.clone_node(NodeId::from_raw(id), deep) {
                Some(new_id) => Ok(new_id.raw()),
                None => Err(stale_node(&ctx)),
            }
        }),
    )?;

    // ---- Selector queries on Element -----------------------------------

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_matches",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(selector_text): Text| -> Result<bool> {
                let selector = parse_selector_or_throw(&ctx, &selector_text)?;
                let document = dom_g.borrow();
                let nid = NodeId::from_raw(id);
                if document.get(nid).is_none() {
                    return Ok(false);
                }
                let state = MatchingState::default();
                let mut caches = SelectorCaches::default();
                let mut match_ctx = asked_of(&document, nid, &mut caches);
                Ok(matches_static_selector(
                    &document,
                    nid,
                    &selector,
                    &state,
                    &mut match_ctx,
                ))
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_closest",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(selector_text): Text| -> Result<Option<u32>> {
                let selector = parse_selector_or_throw(&ctx, &selector_text)?;
                let document = dom_g.borrow();
                let nid = NodeId::from_raw(id);
                if document.get(nid).is_none() {
                    return Ok(None);
                }
                let state = MatchingState::default();
                let mut caches = SelectorCaches::default();
                let mut match_ctx = asked_of(&document, nid, &mut caches);
                let mut current = Some(nid);
                while let Some(cid) = current {
                    if matches_static_selector(&document, cid, &selector, &state, &mut match_ctx) {
                        return Ok(Some(cid.raw()));
                    }
                    current = document.get(cid).and_then(|n| n.parent);
                }
                Ok(None)
            },
        ),
    )?;

    // Element-scoped querySelector / querySelectorAll. Selectors are
    // matched against the live document (so descendant combinators work),
    // but only descendants of `id` are considered — matches CSSOM scoping.
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_query_selector",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(selector_text): Text| -> Result<Option<u32>> {
                let selector = parse_selector_or_throw(&ctx, &selector_text)?;
                let document = dom_g.borrow();
                let mut hits = Vec::new();
                collect_descendant_matches(
                    &document,
                    NodeId::from_raw(id),
                    &selector,
                    &mut hits,
                    true,
                );
                Ok(hits.first().map(|n| n.raw()))
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_query_selector_all",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(selector_text): Text| -> Result<Vec<u32>> {
                let selector = parse_selector_or_throw(&ctx, &selector_text)?;
                let document = dom_g.borrow();
                let mut hits = Vec::new();
                collect_descendant_matches(
                    &document,
                    NodeId::from_raw(id),
                    &selector,
                    &mut hits,
                    false,
                );
                Ok(hits.into_iter().map(|n| n.raw()).collect())
            },
        ),
    )?;

    // ---- inline style (CSSStyleDeclaration backing) --------------------
    // The inline `style` attribute string is the single source of truth.
    // The JS shim normalises camelCase -> kebab-case before calling these;
    // property names arrive already lowercased CSS-style.
    // `prop in el.style` / `Object.keys(el.style)` (compat round 6 1c, D7):
    // the properties the engine's table knows. Custom `--*` aren't
    // properties of the declaration object (as in Chrome).
    globals.set(
        "__mb_css_known_property",
        Func::from(|Text(prop): Text| -> bool {
            !prop.starts_with("--") && css::properties::lookup(&prop).is_some()
        }),
    )?;
    globals.set(
        "__mb_css_property_names",
        Func::from(|| -> Vec<String> { css::properties::names().map(str::to_string).collect() }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_style_get",
        Func::from(move |id: u32, Text(prop): Text| -> String {
            let document = dom_g.borrow();
            document
                .element_data(NodeId::from_raw(id))
                .and_then(|e| e.attributes.get("style"))
                .map(|s| style_get(s, &prop))
                .unwrap_or_default()
        }),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_style_set",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(prop): Text, Text(value): Text| -> Result<()> {
                let mut document = dom_g.borrow_mut();
                let elem = document
                    .element_data_mut(NodeId::from_raw(id))
                    .ok_or_else(|| stale_node(&ctx))?;
                let current = elem.attributes.get("style").cloned().unwrap_or_default();
                let updated = style_set(&current, &prop, &value);
                let old = elem.attributes.insert("style".into(), updated.clone());
                touch_if_changed(
                    &mut document,
                    NodeId::from_raw(id),
                    "style",
                    old.as_deref(),
                    &updated,
                );
                record_attribute(&ctx, &mo, document, id, "style", old);
                Ok(())
            },
        ),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_style_css_text",
        Func::from(move |id: u32| -> String {
            let document = dom_g.borrow();
            document
                .element_data(NodeId::from_raw(id))
                .and_then(|e| e.attributes.get("style").cloned())
                .unwrap_or_default()
        }),
    )?;

    let dom_g = dom.clone();
    let mo = mutations.clone();
    globals.set(
        "__mb_elem_set_style_css_text",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(text): Text| -> Result<()> {
                let mut document = dom_g.borrow_mut();
                let elem = document
                    .element_data_mut(NodeId::from_raw(id))
                    .ok_or_else(|| stale_node(&ctx))?;
                // Re-canonicalise through the parser so reads are stable.
                let canonical = serialize_style_decls(&parse_style_decls(&text));
                let old = elem.attributes.insert("style".into(), canonical.clone());
                touch_if_changed(
                    &mut document,
                    NodeId::from_raw(id),
                    "style",
                    old.as_deref(),
                    &canonical,
                );
                record_attribute(&ctx, &mo, document, id, "style", old);
                Ok(())
            },
        ),
    )?;

    // ---- Layout geometry (getBoundingClientRect & co.) -----------------
    // Returns [x, y, width, height, clientWidth, clientHeight,
    // borderWidth, borderHeight] for the element's last-laid-out box, or
    // null when it has no box yet. The first four are where the border box
    // paints (its transformed bounding box — compat round 7 1d), the last
    // two the layout's border-box size (`offsetWidth` / `offsetHeight`
    // ignore transforms)
    // (never laid out, display:none, or detached). The JS shim turns the
    // first four into a DOMRect-shaped object and the rest into the
    // offset*/client* integer getters. See `ElementRect` for the coordinate
    // contract (content-viewport relative, one-frame stale).
    // Rects are document coordinates; the page scroll and the element's
    // scroll containers' offsets are folded in here, at read time (compat
    // round 5 1c), so a scroll needs no new layout.
    let rects = layout_rects.clone();
    let scroll_lines = scroll.clone();
    globals.set(
        "__mb_elem_box_metrics",
        Func::from(move |id: u32| -> Option<Vec<f64>> {
            let scroll = scroll.borrow();
            rects.borrow().get(&NodeId::from_raw(id)).map(|r| {
                let (sx, sy) = match r.pin_link {
                    Some(link) => scroll.link_shifts.get(&link).copied().unwrap_or((0.0, 0.0)),
                    None => scroll.content_shift(r.container),
                };
                let painted = r.painted.unwrap_or(crate::layout::Rect {
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: r.height,
                });
                vec![
                    (painted.x - sx) as f64,
                    (painted.y - sy - scroll.page.1) as f64,
                    painted.width as f64,
                    painted.height as f64,
                    r.client_width as f64,
                    r.client_height as f64,
                    r.width as f64,
                    r.height as f64,
                ]
            })
        }),
    )?;

    // `offsetParent` / `offsetLeft` / `offsetTop` (compat round 7 3h —
    // kakaocorp's vue-slick places its track at `-slide.offsetLeft`), from
    // the same layout rects as `offsetWidth`, per CSSOM View: the offset
    // parent is the nearest positioned ancestor (or `td`/`th`/`table` for
    // a static element, or `body`); none for an element without a box, a
    // fixed one, or `body`/`html`. Offsets are the border edge minus the
    // offset parent's padding edge, transforms ignored, unscrolled. Like
    // Chrome, a static `body` parent measures from the document origin.
    // Returns [parent id or -1, left, top] or null without a box.
    let rects = layout_rects.clone();
    let dom_o = dom.clone();
    globals.set(
        "__mb_elem_offset",
        Func::from(move |id: u32| -> Option<Vec<f64>> {
            let document = dom_o.borrow();
            let rects = rects.borrow();
            offset_metrics(&document, &rects, NodeId::from_raw(id))
        }),
    )?;

    // Each line's box of an element or text laid out across lines (compat
    // round 7 3g) as flat [x, y, width, height, …], scroll folded in like
    // `__mb_elem_box_metrics`; null for a node with one box.
    let rects = layout_rects.clone();
    let scroll_g = scroll_lines;
    globals.set(
        "__mb_elem_client_rects",
        Func::from(move |id: u32| -> Option<Vec<f64>> {
            let scroll = scroll_g.borrow();
            let rects = rects.borrow();
            let r = rects.get(&NodeId::from_raw(id))?;
            if r.fragments.is_empty() {
                return None;
            }
            let (sx, sy) = match r.pin_link {
                Some(link) => scroll.link_shifts.get(&link).copied().unwrap_or((0.0, 0.0)),
                None => scroll.content_shift(r.container),
            };
            Some(
                r.fragments
                    .iter()
                    .flat_map(|f| {
                        [
                            (f.x - sx) as f64,
                            (f.y - sy - scroll.page.1) as f64,
                            f.width as f64,
                            f.height as f64,
                        ]
                    })
                    .collect(),
            )
        }),
    )?;

    // ResizeObserver's box (compat round 6 2b): [paddingLeft, paddingTop,
    // contentWidth, contentHeight, borderWidth, borderHeight] from the last
    // layout, or null without a box. Sizes only — no scroll folded in.
    let rects = layout_rects.clone();
    globals.set(
        "__mb_elem_content_box",
        Func::from(move |id: u32| -> Option<Vec<f64>> {
            rects.borrow().get(&NodeId::from_raw(id)).map(|r| {
                vec![
                    r.content_left as f64,
                    r.content_top as f64,
                    r.content_width as f64,
                    r.content_height as f64,
                    r.width as f64,
                    r.height as f64,
                ]
            })
        }),
    )?;

    // ---- Text node accessors -------------------------------------------

    let dom_g = dom.clone();
    globals.set(
        "__mb_text_content",
        Func::from(move |id: u32| -> Option<String> {
            let document = dom_g.borrow();
            document
                .character_data(NodeId::from_raw(id))
                .map(String::from)
        }),
    )?;

    let dom_g = dom.clone();
    let mo = mutations;
    globals.set(
        "__mb_text_set",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, Text(text): Text| -> Result<()> {
                let nid = NodeId::from_raw(id);
                let mut document = dom_g.borrow_mut();
                let old = document.character_data(nid).map(str::to_string);
                if !document.set_text(nid, text) {
                    return Err(stale_node(&ctx));
                }
                if let Some(old) = old {
                    mo.borrow_mut().queue_character_data(&document, nid, old);
                    drop(document);
                    mutation::schedule(&ctx, &mo);
                }
                Ok(())
            },
        ),
    )?;

    Ok(())
}

// JS-side bootstrap that builds `__mb_make_element`, `__mb_make_text`,
// and `__mb_make_node` factories. Run *after* both the element-side and
// document-side Rust hooks register so the wrappers can reach them.
pub(super) fn run_dom_bootstrap(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(DOM_BOOTSTRAP)
}

const DOM_BOOTSTRAP: &str = include_str!("boot/dom_bootstrap.js");

// ---- Helpers (pure DOM walks reused from boa version) -----------------

/// A refused tree mutation as a JS `TypeError` (we have no `DOMException`;
/// the message carries the DOM name, `HierarchyRequestError`, for cycles
/// and the depth cap). `NotAChild` keeps the per-method wording scripts and
/// tests already see.
pub(super) fn tree_error<'js>(ctx: &Ctx<'js>, op: &str, err: TreeError) -> rquickjs::Error {
    let message = match (op, err) {
        ("insertBefore", TreeError::NotAChild) => {
            "insertBefore: reference node is not a child of this node".to_string()
        }
        ("replaceChild", TreeError::NotAChild) => {
            "replaceChild: target node is not a child of this node".to_string()
        }
        _ => format!("{op}: {err}"),
    };
    Exception::throw_type(ctx, &message)
}

/// The per-document node cap ([`crate::dom::MAX_DOM_NODES`], compat round
/// 6 D11) as script entry points see it: a refused creation throws a
/// `QuotaExceededError`-shaped error, and the first refusal in a document
/// leaves one console line (later ones only throw).
#[derive(Clone)]
pub(super) struct NodeQuota {
    console: super::console::ConsoleBuffer,
    reported: Rc<std::cell::Cell<bool>>,
}

impl NodeQuota {
    pub(super) fn new(console: super::console::ConsoleBuffer) -> Self {
        Self {
            console,
            reported: Rc::new(std::cell::Cell::new(false)),
        }
    }

    /// `Ok` when `need` more nodes fit in `document`.
    pub(super) fn check<'js>(
        &self,
        ctx: &Ctx<'js>,
        document: &Document,
        op: &str,
        need: usize,
    ) -> Result<()> {
        if need <= document.node_room() {
            return Ok(());
        }
        Err(self.refuse(ctx, op))
    }

    /// The error (and, the first time, the console line) for `op`.
    pub(super) fn refuse<'js>(&self, ctx: &Ctx<'js>, op: &str) -> rquickjs::Error {
        let message = format!(
            "{op}: the document has reached its limit of {} nodes",
            crate::dom::MAX_DOM_NODES
        );
        if !self.reported.replace(true) {
            super::console::push(&self.console, "warn", format!("[mb] {message}"));
        }
        let thrown = Exception::from_message(ctx.clone(), &message).and_then(|err| {
            err.as_object().set("name", "QuotaExceededError")?;
            Ok(err)
        });
        match thrown {
            Ok(err) => err.throw(),
            Err(err) => err,
        }
    }
}

/// The nodes `insert_node(parent, node, …)` would move and where `node`
/// came from, before the move: a fragment's children (the fragment loses
/// them — its own record), or `node` and its old parent with its
/// siblings there.
struct MoveSource {
    moved: Vec<NodeId>,
    fragment: Option<NodeId>,
    old_parent: Option<(NodeId, Option<NodeId>, Option<NodeId>)>,
}

fn move_source(document: &Document, node: NodeId) -> MoveSource {
    if document.is_fragment(node) {
        return MoveSource {
            moved: document
                .get(node)
                .map(|n| n.children.clone())
                .unwrap_or_default(),
            fragment: Some(node),
            old_parent: None,
        };
    }
    let old_parent = document.get(node).and_then(|n| n.parent).map(|p| {
        let (previous, next) = mutation::siblings(document, node);
        (p, previous, next)
    });
    MoveSource {
        moved: vec![node],
        fragment: None,
        old_parent,
    }
}

/// The records a move queues before the insertion's own: the fragment's
/// children leaving, or the node leaving its old parent.
fn record_move_out(document: &Document, mo: &SharedObservers, source: &MoveSource) {
    if let Some(fragment) = source.fragment {
        mo.borrow_mut()
            .queue_child_list(document, fragment, &[], &source.moved, None, None);
    }
    if let Some((old_parent, previous, next)) = source.old_parent {
        mo.borrow_mut()
            .queue_child_list(document, old_parent, &[], &source.moved, previous, next);
    }
}

/// [`Document::insert_node`] with its MutationObserver records (compat
/// round 6 2a): the move out (old parent / fragment), then `parent`'s
/// record with the inserted nodes' siblings after the move.
fn insert_recorded(
    document: &mut Document,
    mo: &SharedObservers,
    parent: NodeId,
    node: NodeId,
    before: Option<NodeId>,
) -> std::result::Result<(), TreeError> {
    if mo.borrow().idle() {
        return document.insert_node(parent, node, before);
    }
    let source = move_source(document, node);
    document.insert_node(parent, node, before)?;
    // Inserting a node before itself changes nothing (and records nothing).
    if before == Some(node) || source.moved.is_empty() {
        return Ok(());
    }
    record_move_out(document, mo, &source);
    let previous = mutation::siblings(document, source.moved[0]).0;
    let next = mutation::siblings(document, *source.moved.last().unwrap_or(&node)).1;
    mo.borrow_mut()
        .queue_child_list(document, parent, &source.moved, &[], previous, next);
    Ok(())
}

/// [`Document::replace_child`] with its records: the move out, then one
/// record on `parent` (added = the new node or the fragment's children,
/// removed = `old`).
fn replace_recorded(
    document: &mut Document,
    mo: &SharedObservers,
    parent: NodeId,
    new: NodeId,
    old: NodeId,
) -> std::result::Result<(), TreeError> {
    if mo.borrow().idle() {
        return document.replace_child(parent, new, old);
    }
    let source = move_source(document, new);
    let (old_previous, old_next) = mutation::siblings(document, old);
    document.replace_child(parent, new, old)?;
    if new == old {
        return Ok(());
    }
    record_move_out(document, mo, &source);
    let (previous, next) = match (source.moved.first(), source.moved.last()) {
        (Some(&first), Some(&last)) => (
            mutation::siblings(document, first).0,
            mutation::siblings(document, last).1,
        ),
        _ => (
            old_previous.filter(|p| *p != new),
            old_next.filter(|n| *n != new),
        ),
    };
    mo.borrow_mut()
        .queue_child_list(document, parent, &source.moved, &[old], previous, next);
    Ok(())
}

/// Queue an `attributes` record for `id` and schedule its delivery —
/// after the write, releasing the DOM borrow first.
/// Move the document revision only when an attribute write changed the
/// value (compat round 8 1a): pages write values that are already there
/// (daum's search box sets the same `style`, `class` and `value` dozens of
/// times a keystroke; a `classList.toggle(x, true)` in a `scroll` handler
/// runs every frame), and a revision that moves for nothing throws the
/// whole view away. Chrome doesn't restyle for an equal value either.
///
/// The write is logged with the value it replaced (compat round 8 1b), so
/// a later write that puts it back leaves a view that is still right.
fn touch_if_changed(
    document: &mut Document,
    node: NodeId,
    name: &str,
    old: Option<&str>,
    new: &str,
) {
    if old != Some(new) {
        document.touch_attribute(node, name, old);
    }
}

fn record_attribute(
    ctx: &Ctx<'_>,
    mo: &SharedObservers,
    document: std::cell::RefMut<'_, Document>,
    id: u32,
    name: &str,
    old: Option<String>,
) {
    if mo.borrow().idle() {
        return;
    }
    mo.borrow_mut()
        .queue_attribute(&document, NodeId::from_raw(id), name, old);
    drop(document);
    mutation::schedule(ctx, mo);
}

pub(super) fn stale_node<'js>(ctx: &Ctx<'js>) -> rquickjs::Error {
    Exception::throw_type(ctx, "operation on detached or removed node")
}

fn parse_selector_or_throw<'js>(ctx: &Ctx<'js>, text: &str) -> Result<Selector> {
    css::parse_selector(text).map_err(|err| {
        Exception::throw_syntax(
            ctx,
            &format!(
                "invalid selector `{text}`: {} (at byte {})",
                err.message, err.position
            ),
        )
    })
}

fn validate_class_token<'js>(ctx: &Ctx<'js>, token: &str) -> Result<()> {
    if token.is_empty() {
        return Err(Exception::throw_syntax(
            ctx,
            "classList: token must not be empty",
        ));
    }
    if token.chars().any(|c| c.is_ascii_whitespace()) {
        return Err(Exception::throw_syntax(
            ctx,
            "classList: token must not contain whitespace",
        ));
    }
    Ok(())
}

fn parse_class_tokens(value: &str) -> Vec<String> {
    value.split_whitespace().map(String::from).collect()
}

/// For selectors a script asks element `id` about: that is what `:scope` is.
/// (Asked of a fragment it is nothing, as no element is the fragment.)
fn asked_of<'a>(
    document: &Document,
    id: NodeId,
    caches: &'a mut SelectorCaches,
) -> MatchingContext<'a, crate::css::MiniBrowserSelectorImpl> {
    let mut ctx = of_document(caches);
    ctx.scope_element =
        Some(MatchingElement::new(id, document, &MatchingState::default()).opaque());
    ctx
}

/// For selectors a script asks the document about: `:scope` is the root.
pub(super) fn of_document(
    caches: &mut SelectorCaches,
) -> MatchingContext<'_, crate::css::MiniBrowserSelectorImpl> {
    MatchingContext::new(
        MatchingMode::Normal,
        None,
        caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    )
}

// Walk descendants of `root` (excluding `root` itself), collecting matches
// in document order. `first_only` short-circuits after the first hit.
fn collect_descendant_matches(
    document: &Document,
    root: NodeId,
    selector: &Selector,
    hits: &mut Vec<NodeId>,
    first_only: bool,
) {
    let kids: Vec<NodeId> = match document.get(root) {
        Some(node) => node.children.clone(),
        None => return,
    };
    let state = MatchingState::default();
    let mut caches = SelectorCaches::default();
    let mut match_ctx = asked_of(document, root, &mut caches);
    for kid in kids {
        walk_descendant_matches(
            document,
            kid,
            selector,
            &state,
            &mut match_ctx,
            hits,
            first_only,
        );
        if first_only && !hits.is_empty() {
            return;
        }
    }
}

fn walk_descendant_matches(
    document: &Document,
    node_id: NodeId,
    selector: &Selector,
    state: &MatchingState,
    ctx: &mut MatchingContext<'_, crate::css::MiniBrowserSelectorImpl>,
    hits: &mut Vec<NodeId>,
    first_only: bool,
) {
    if matches_static_selector(document, node_id, selector, state, ctx) {
        hits.push(node_id);
        if first_only {
            return;
        }
    }
    let children: Vec<NodeId> = match document.get(node_id) {
        Some(node) => node.children.clone(),
        None => return,
    };
    for child in &children {
        walk_descendant_matches(document, *child, selector, state, ctx, hits, first_only);
        if first_only && !hits.is_empty() {
            return;
        }
    }
}

// ---- inline-style parsing (shared by the style hooks) -----------------

// Parse an inline `style` attribute into ordered (property, value) pairs.
// Property names are lowercased; empty / malformed chunks are dropped.
fn parse_style_decls(s: &str) -> Vec<(String, String)> {
    css::declaration_texts(s)
        .into_iter()
        .filter_map(|chunk| {
            let chunk = chunk.trim();
            if chunk.is_empty() {
                return None;
            }
            let (k, v) = chunk.split_once(':')?;
            let k = property_name(k.trim());
            let v = v.trim().to_string();
            // (A custom property may be empty: `var()` tells it from none.)
            if k.is_empty() || v.is_empty() && !k.starts_with("--") {
                return None;
            }
            Some((k, v))
        })
        .collect()
}

/// The name of a property in one case, but for a custom one's: that is as it
/// is written.
fn property_name(name: &str) -> String {
    match name.starts_with("--") {
        true => name.to_string(),
        false => name.to_ascii_lowercase(),
    }
}

fn serialize_style_decls(decls: &[(String, String)]) -> String {
    decls
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn style_get(style_attr: &str, prop: &str) -> String {
    let prop = property_name(prop);
    parse_style_decls(style_attr)
        .into_iter()
        .find(|(k, _)| *k == prop)
        .map(|(_, v)| v)
        .unwrap_or_default()
}

// Upsert `prop` = `value`, or delete it when `value` is empty, then
// reserialize. Insertion order is preserved for stable round-trips, as long
// as no later declaration is for the same property: a shorthand and what it
// is short for are. Those that `prop` is all of go with it.
fn style_set(style_attr: &str, prop: &str, value: &str) -> String {
    let prop = property_name(prop);
    let value = value.trim();
    let mut decls = parse_style_decls(style_attr);
    // (One value and no more declarations after it.)
    if css::declaration_texts(value).len() > 1 {
        return serialize_style_decls(&decls);
    }
    let name = prop.as_str();
    let all = css::longhands_of(&name);
    // (A wrong value changes nothing; for a shorthand that is more than one.)
    if all.len() > 1 && !value.is_empty() && !css::is_shorthand_value(name, value) {
        return serialize_style_decls(&decls);
    }
    let covered = |name: &str| {
        css::longhands_of(&name)
            .iter()
            .all(|name| all.contains(name))
    };
    let shares = |name: &str| {
        css::longhands_of(&name)
            .iter()
            .any(|name| all.contains(name))
    };
    let at = decls.iter().position(|(k, _)| *k == prop);
    match at.filter(|at| !decls.iter().skip(at + 1).any(|(k, _)| shares(k))) {
        Some(at) if !value.is_empty() => decls[at].1 = value.to_string(),
        _ => {
            decls.retain(|(k, _)| !covered(k));
            if !value.is_empty() {
                decls.push((prop, value.to_string()));
            }
        }
    }
    serialize_style_decls(&decls)
}

/// `id`'s children as HTML — a `<template>`'s are its content's (HTML
/// "serialising HTML fragments").
fn serialize_children(document: &Document, id: NodeId, buf: &mut String) {
    let id = document.template_content(id).unwrap_or(id);
    let Some(node) = document.get(id) else {
        return;
    };
    for child in &node.children {
        serialize_node(document, *child, buf);
    }
}

fn serialize_node(document: &Document, id: NodeId, buf: &mut String) {
    let Some(node) = document.get(id) else {
        return;
    };
    match &node.node_type {
        NodeType::DocumentFragment => serialize_children(document, id, buf),
        NodeType::Text(text) if is_raw_text(document, node.parent) => buf.push_str(text),
        NodeType::Text(text) => escape_html_text(text, buf),
        // HTML "serialising HTML fragments": comment data is written as-is.
        NodeType::Comment(data) => {
            buf.push_str("<!--");
            buf.push_str(data);
            buf.push_str("-->");
        }
        NodeType::Element(elem) => {
            buf.push('<');
            buf.push_str(&elem.tag_name);
            for (name, value) in &elem.attributes {
                buf.push(' ');
                buf.push_str(name);
                buf.push_str("=\"");
                escape_html_attr(value, buf);
                buf.push('"');
            }
            buf.push('>');
            if html::is_void_element(&elem.tag_name) {
                return;
            }
            serialize_children(document, id, buf);
            buf.push_str("</");
            buf.push_str(&elem.tag_name);
            buf.push('>');
        }
    }
}

/// What the parser reads back as it is written (HTML "serialising HTML
/// fragments"): `el.innerHTML` of a `<style>` is its CSS.
fn is_raw_text(document: &Document, parent: Option<NodeId>) -> bool {
    let raw = [
        "style", "script", "xmp", "iframe", "noembed", "noframes", "noscript",
    ];
    parent
        .and_then(|parent| document.element_data(parent))
        .is_some_and(|e| raw.contains(&e.tag_name.as_str()))
}

fn escape_html_text(text: &str, buf: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => buf.push_str("&amp;"),
            '<' => buf.push_str("&lt;"),
            '>' => buf.push_str("&gt;"),
            _ => buf.push(ch),
        }
    }
}

fn escape_html_attr(value: &str, buf: &mut String) {
    for ch in value.chars() {
        match ch {
            '&' => buf.push_str("&amp;"),
            '"' => buf.push_str("&quot;"),
            _ => buf.push(ch),
        }
    }
}

fn collect_text_content(document: &Document, node_id: NodeId) -> Option<String> {
    document.get(node_id)?;
    let mut buf = String::new();
    walk_text(document, node_id, &mut buf);
    Some(buf)
}

fn walk_text(document: &Document, node_id: NodeId, buf: &mut String) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    match &node.node_type {
        NodeType::Text(text) => buf.push_str(text),
        // An element's `textContent` is its Text descendants only.
        NodeType::Comment(_) => {}
        NodeType::Element(_) | NodeType::DocumentFragment => {
            for child in &node.children {
                walk_text(document, *child, buf);
            }
        }
    }
}

pub(super) fn matches_static_selector(
    document: &Document,
    node_id: NodeId,
    selector: &Selector,
    state: &MatchingState,
    ctx: &mut MatchingContext<'_, crate::css::MiniBrowserSelectorImpl>,
) -> bool {
    if !matches!(
        document.get(node_id).map(|n| &n.node_type),
        Some(NodeType::Element(_))
    ) {
        return false;
    }
    let element = MatchingElement::new(node_id, document, state);
    selector
        .list()
        .slice()
        .iter()
        .any(|sel| selectors::matching::matches_selector(sel, 0, None, element, ctx))
}

// Shared with `document.rs` for `document.createElement` — keeps the
// AttrMap default in one place.
pub(super) fn fresh_attr_map() -> AttrMap {
    AttrMap::new()
}

/// A `<details>`' `open` attribute is about to go from `was_open` to
/// `now_open` (compat round 5 1a): queue its `toggle` unless one is
/// already pending (several changes in one task are one event, with the
/// first old state — HTML "queue a details toggle event task").
fn note_details_toggle(
    toggles: &super::activation::DetailsToggles,
    id: u32,
    was_open: bool,
    now_open: bool,
) {
    if was_open == now_open {
        return;
    }
    let mut toggles = toggles.borrow_mut();
    if !toggles.iter().any(|&(pending, _)| pending == id) {
        toggles.push((id, was_open));
    }
}

/// `[offsetParent id or -1, offsetLeft, offsetTop]` for `id` (compat round
/// 7 3h — see `__mb_elem_offset`); `None` without a box.
fn offset_metrics(
    document: &Document,
    rects: &HashMap<NodeId, ElementRect>,
    id: NodeId,
) -> Option<Vec<f64>> {
    let rect = rects.get(&id)?;
    let tag_of = |node: NodeId| {
        document
            .element_data(node)
            .map(|e| e.tag_name.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let own_tag = tag_of(id);
    let no_parent =
        rect.position == super::BoxPosition::Fixed || own_tag == "body" || own_tag == "html";
    let mut parent = None;
    if !no_parent {
        let mut cursor = document.get(id).and_then(|n| n.parent);
        while let Some(node) = cursor {
            if matches!(
                document.get(node).map(|n| &n.node_type),
                Some(NodeType::Element(_))
            ) {
                let tag = tag_of(node);
                let positioned = rects
                    .get(&node)
                    .is_some_and(|r| r.position != super::BoxPosition::Static);
                if positioned
                    || tag == "body"
                    || (rect.position == super::BoxPosition::Static
                        && matches!(tag.as_str(), "td" | "th" | "table"))
                {
                    parent = Some(node);
                    break;
                }
            }
            cursor = document.get(node).and_then(|n| n.parent);
        }
    }
    let (mut left, mut top) = (rect.x, rect.y);
    if let Some(p) = parent {
        let static_body = tag_of(p) == "body"
            && rects
                .get(&p)
                .is_none_or(|r| r.position == super::BoxPosition::Static);
        if !static_body && let Some(pr) = rects.get(&p) {
            left -= pr.x + pr.border_left;
            top -= pr.y + pr.border_top;
        }
    }
    Some(vec![
        parent.map_or(-1.0, |p| p.raw() as f64),
        left as f64,
        top as f64,
    ])
}
