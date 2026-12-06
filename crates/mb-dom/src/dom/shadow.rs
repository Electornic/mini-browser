//! Shadow trees, slots and the flat tree (compat round 6 4a).
//!
//! The arena keeps the DOM as written: a host's light children stay its
//! `children`, its shadow root is a parentless fragment reached through
//! [`Document::shadow_root`]. Rendering, matching and the agent's index
//! walk the **flat tree** instead ([`Document::flat_children`] /
//! [`Document::flat_parent`]): a host's flat children are its shadow
//! root's children, a `<slot>`'s are the nodes assigned to it (else its own
//! fallback children), and a light child no slot takes is not in the flat
//! tree at all.
//!
//! Slot assignment (DOM "find a slot" / "assign slottables", named mode
//! only): per host, the shadow tree's `<slot>`s in tree order — not
//! entering nested shadow trees, which have their own hosts — the first
//! one per `name` (`""` without one). An element child goes to the slot
//! named by its `slot` attribute (`""` without one), a text child to the
//! default slot; comments go nowhere. Memoised per [`Document::revision`]
//! (attribute writes bump it), computed for every host at once.

use std::borrow::Cow;
use std::collections::HashMap;

use super::{Document, NodeId, NodeType};

/// The assignment for one [`Document::revision`]. Interior mutability:
/// matching and the agent only have `&Document`. Not document state:
/// equal / cloned / defaulted as empty, like the language memo.
#[derive(Default)]
pub struct SlotMemo(std::cell::RefCell<Option<SlotMap>>);

struct SlotMap {
    revision: u64,
    /// Slottable → the slot it is assigned to.
    slot_of: HashMap<NodeId, NodeId>,
    /// Slot → its assigned nodes, in the host's child order. Only slots
    /// with at least one.
    assigned: HashMap<NodeId, Vec<NodeId>>,
}

impl Clone for SlotMemo {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for SlotMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for SlotMemo {}

impl std::fmt::Debug for SlotMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SlotMemo")
    }
}

impl Document {
    /// Whether any element hosts a shadow root — the fast path every
    /// flat-tree walk takes on a page without one.
    pub fn has_shadow_roots(&self) -> bool {
        !self.shadow_roots.is_empty()
    }

    /// The parent across a shadow boundary: the DOM parent, else — for a
    /// shadow root — its host (DOM "shadow-including" ancestry). What
    /// connectedness, depth and `lang` inheritance follow.
    pub fn shadow_including_parent(&self, id: NodeId) -> Option<NodeId> {
        self.get(id)?.parent.or_else(|| self.shadow_host(id))
    }

    /// The topmost shadow-including ancestor of `id` (itself when it has
    /// none); `None` for a stale id.
    pub fn shadow_including_root(&self, id: NodeId) -> Option<NodeId> {
        let mut root = self.tree_root(id)?;
        let mut steps = 0;
        while let Some(host) = self.shadow_host(root) {
            steps += 1;
            if steps > self.nodes.len() {
                break; // a cycle; can't happen through the checked methods
            }
            root = self.tree_root(host)?;
        }
        Some(root)
    }

    /// DOM `isConnected`: `id`'s shadow-including root is a document root.
    pub fn is_connected(&self, id: NodeId) -> bool {
        self.shadow_including_root(id)
            .is_some_and(|root| self.roots.contains(&root))
    }

    /// The shadow root `id` is in, if any: its tree root, when that is one.
    pub fn containing_shadow_root(&self, id: NodeId) -> Option<NodeId> {
        let root = self.tree_root(id)?;
        self.shadow_host(root).map(|_| root)
    }

    /// The slot `id` is assigned to (DOM `assignedSlot`, open or closed).
    pub fn assigned_slot(&self, id: NodeId) -> Option<NodeId> {
        if !self.has_shadow_roots() {
            return None;
        }
        self.with_slots(|map| map.slot_of.get(&id).copied())
    }

    /// The nodes assigned to `slot` (DOM `assignedNodes()`), in order.
    pub fn assigned_nodes(&self, slot: NodeId) -> Vec<NodeId> {
        if !self.has_shadow_roots() {
            return Vec::new();
        }
        self.with_slots(|map| map.assigned.get(&slot).cloned().unwrap_or_default())
    }

    /// `id`'s children in the flat tree: a host's shadow root's children,
    /// a slot's assigned nodes (else its own — the fallback content),
    /// anything else's own children.
    pub fn flat_children(&self, id: NodeId) -> Cow<'_, [NodeId]> {
        let Some(node) = self.get(id) else {
            return Cow::Borrowed(&[]);
        };
        if !self.has_shadow_roots() {
            return Cow::Borrowed(&node.children);
        }
        if let Some(shadow) = self.shadow_roots.get(&id) {
            return match self.get(shadow.root) {
                Some(root) => Cow::Borrowed(&root.children),
                None => Cow::Borrowed(&[]),
            };
        }
        if self.is_slot(id)
            && let Some(assigned) = self.with_slots(|map| map.assigned.get(&id).cloned())
        {
            return Cow::Owned(assigned);
        }
        Cow::Borrowed(&node.children)
    }

    /// `id`'s parent in the flat tree: its slot when assigned; a shadow
    /// root's child's is the host; a host's light child no slot takes has
    /// none (it isn't in the flat tree); else the DOM parent.
    pub fn flat_parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.get(id)?.parent;
        if !self.has_shadow_roots() {
            return parent;
        }
        if let Some(slot) = self.assigned_slot(id) {
            return Some(slot);
        }
        let parent = parent?;
        if let Some(host) = self.shadow_host(parent) {
            return Some(host);
        }
        if self.shadow_roots.contains_key(&parent) {
            return None;
        }
        Some(parent)
    }

    /// Whether `id` is in the flat tree of the document: walking flat
    /// parents reaches a document root. Bounded by the arena size.
    pub fn in_flat_tree(&self, id: NodeId) -> bool {
        let mut current = id;
        let mut steps = 0;
        loop {
            match self.flat_parent(current) {
                Some(parent) => current = parent,
                None => return self.roots.contains(&current),
            }
            steps += 1;
            if steps > self.nodes.len() {
                return false;
            }
        }
    }

    fn is_slot(&self, id: NodeId) -> bool {
        self.element_data(id)
            .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("slot"))
    }

    fn with_slots<R>(&self, f: impl FnOnce(&SlotMap) -> R) -> R {
        let mut memo = self.slot_memo.0.borrow_mut();
        if memo.as_ref().is_none_or(|m| m.revision != self.revision) {
            *memo = Some(self.assign_slots());
        }
        f(memo.as_ref().expect("filled above"))
    }

    fn assign_slots(&self) -> SlotMap {
        let mut map = SlotMap {
            revision: self.revision,
            slot_of: HashMap::new(),
            assigned: HashMap::new(),
        };
        for (&host, shadow) in &self.shadow_roots {
            // The first slot per name, in the shadow tree's order.
            let mut slots: HashMap<String, NodeId> = HashMap::new();
            let mut stack: Vec<NodeId> = match self.get(shadow.root) {
                Some(root) => root.children.iter().rev().copied().collect(),
                None => continue,
            };
            while let Some(id) = stack.pop() {
                let Some(node) = self.get(id) else { continue };
                if let NodeType::Element(element) = &node.node_type {
                    if element.tag_name.eq_ignore_ascii_case("slot") {
                        let name = element.attributes.get("name").cloned().unwrap_or_default();
                        slots.entry(name).or_insert(id);
                    }
                    stack.extend(node.children.iter().rev().copied());
                }
            }
            if slots.is_empty() {
                continue;
            }
            let Some(host_node) = self.get(host) else {
                continue;
            };
            for &child in &host_node.children {
                let name = match self.get(child).map(|n| &n.node_type) {
                    Some(NodeType::Element(element)) => {
                        element.attributes.get("slot").cloned().unwrap_or_default()
                    }
                    Some(NodeType::Text(_)) => String::new(),
                    _ => continue,
                };
                if let Some(&slot) = slots.get(&name) {
                    map.slot_of.insert(child, slot);
                    map.assigned.entry(slot).or_default().push(child);
                }
            }
        }
        map
    }
}
