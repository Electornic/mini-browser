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

    /// Every shadow root of the document, in no order.
    pub fn shadow_root_ids(&self) -> impl Iterator<Item = NodeId> {
        self.shadow_roots.values().map(|shadow| shadow.root)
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

    /// Every slot with assigned nodes → those nodes (for `slotchange`:
    /// the caller diffs two of these). Empty without shadow roots.
    pub fn slot_assignments(&self) -> HashMap<NodeId, Vec<NodeId>> {
        if !self.has_shadow_roots() {
            return HashMap::new();
        }
        self.with_slots(|map| map.assigned.clone())
    }

    /// An event's propagation path from `target` (DOM "dispatch" — the
    /// "get the parent" steps and retargeting, compat round 6 4b): each
    /// entry is `(invocation target, event.target there)`, target first.
    /// A slotted node's parent is its slot; a shadow root's is its host,
    /// except the root of `target`'s own tree when the event isn't
    /// `composed` (the path stops there). The second value is `target`
    /// retargeted against the entry — the outermost host whose tree the
    /// entry can see. The last item is the target the document and window
    /// see, `None` when the path doesn't end at a document root (a
    /// disconnected node, or an uncomposed event stopping at a shadow
    /// root). Bounded by [`super::MAX_FLAT_DEPTH`] twice over.
    pub fn event_path(
        &self,
        target: NodeId,
        composed: bool,
    ) -> (Vec<(NodeId, NodeId)>, Option<NodeId>) {
        let mut path = Vec::new();
        if self.get(target).is_none() {
            return (path, None);
        }
        if !self.has_shadow_roots() {
            let mut cur = Some(target);
            while let Some(id) = cur {
                path.push((id, target));
                cur = self.get(id).and_then(|n| n.parent);
            }
            let connected = path.last().is_some_and(|(top, _)| self.roots.contains(top));
            return (path, connected.then_some(target));
        }
        let target_root = self.containing_shadow_root(target);
        // The entry's tree's shadow root (`None` = the document's or a
        // detached tree), kept as the walk crosses trees; the retargeted
        // target depends only on it.
        let mut tree = target_root;
        let mut retargeted: HashMap<Option<NodeId>, NodeId> = HashMap::new();
        let mut cur = Some(target);
        let cap = super::MAX_FLAT_DEPTH * 2;
        while let Some(id) = cur {
            if path.len() >= cap {
                break;
            }
            let adjusted = *retargeted
                .entry(tree)
                .or_insert_with(|| self.retarget(target, tree));
            path.push((id, adjusted));
            cur = if let Some(slot) = self.assigned_slot(id) {
                tree = self.containing_shadow_root(slot);
                Some(slot)
            } else if let Some(host) = self.shadow_host(id) {
                if !composed && Some(id) == target_root {
                    None
                } else {
                    tree = self.containing_shadow_root(host);
                    Some(host)
                }
            } else {
                self.get(id).and_then(|n| n.parent)
            };
        }
        let connected = path.last().is_some_and(|(top, _)| self.roots.contains(top));
        (path, connected.then(|| self.retarget(target, None)))
    }

    /// DOM "retarget `a` against" a node in the tree whose shadow root is
    /// `tree` (`None`: the document's tree): climb hosts while `a`'s tree
    /// is a shadow tree that isn't `tree` or one of its shadow-including
    /// ancestors.
    fn retarget(&self, target: NodeId, tree: Option<NodeId>) -> NodeId {
        // `tree` and the shadow roots around it.
        let mut visible = Vec::new();
        let mut r = tree;
        while let Some(root) = r {
            if visible.len() > super::MAX_DOM_DEPTH {
                break;
            }
            visible.push(root);
            r = self
                .shadow_host(root)
                .and_then(|host| self.containing_shadow_root(host));
        }
        let mut a = target;
        for _ in 0..=super::MAX_DOM_DEPTH {
            let Some(root) = self.containing_shadow_root(a) else {
                return a;
            };
            if visible.contains(&root) {
                return a;
            }
            match self.shadow_host(root) {
                Some(host) => a = host,
                None => return a,
            }
        }
        a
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

#[cfg(test)]
mod tests {
    use super::super::{AttrMap, MAX_DOM_DEPTH, TreeError};
    use super::*;
    use crate::html;

    fn by_id(document: &Document, id: &str) -> NodeId {
        (0..document.nodes.len() as u32)
            .map(NodeId::from_raw)
            .find(|&n| {
                document
                    .element_data(n)
                    .is_some_and(|e| e.attributes.get("id").is_some_and(|v| v == id))
            })
            .unwrap_or_else(|| panic!("no #{id}"))
    }

    fn element(document: &mut Document, tag: &str, attrs: &[(&str, &str)]) -> NodeId {
        let attrs: AttrMap = attrs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        document.create_element(tag, attrs)
    }

    #[test]
    fn a_declarative_shadow_root_attaches_to_its_parent() {
        let document = html::parse(
            "<div id=h><template shadowrootmode=closed><p id=in>x</p></template><b id=light>y</b></div>",
        )
        .unwrap();
        let host = by_id(&document, "h");
        let shadow = document.shadow_root(host).expect("a root");
        assert!(!shadow.open);
        // The template is gone; the host's DOM children are its light ones.
        let kids = &document.get(host).unwrap().children;
        assert_eq!(kids, &[by_id(&document, "light")]);
        let inner = by_id(&document, "in");
        assert_eq!(document.containing_shadow_root(inner), Some(shadow.root));
        assert!(document.is_connected(inner));
        // No slot: the light child is not in the flat tree.
        assert_eq!(document.flat_children(host).as_ref(), &[inner]);
        assert_eq!(document.flat_parent(inner), Some(host));
        assert_eq!(document.flat_parent(by_id(&document, "light")), None);
    }

    #[test]
    fn only_the_first_declarative_root_counts_and_only_on_a_host() {
        let document = html::parse(
            "<div id=h><template shadowrootmode=open><i>1</i></template>\
             <template id=second shadowrootmode=open><i>2</i></template></div>\
             <button id=b><template id=t shadowrootmode=open><i>3</i></template></button>\
             <div id=bad><template id=t2 shadowrootmode=sideways></template></div>",
        )
        .unwrap();
        assert!(document.shadow_root(by_id(&document, "h")).is_some());
        // The second stays an ordinary (inert) template.
        assert!(
            document
                .template_content(by_id(&document, "second"))
                .is_some()
        );
        assert!(document.shadow_root(by_id(&document, "b")).is_none());
        assert!(document.template_content(by_id(&document, "t")).is_some());
        assert!(document.shadow_root(by_id(&document, "bad")).is_none());
    }

    #[test]
    fn inner_html_never_attaches_a_declarative_root() {
        let mut document = Document::new();
        let nodes = html::parse_fragment_at(
            "<div id=h><template shadowrootmode=open><p>x</p></template></div>",
            &mut document,
            2,
        )
        .unwrap();
        assert!(document.shadow_root(nodes[0]).is_none());
        assert!(!document.has_shadow_roots());
    }

    #[test]
    fn slots_take_children_by_name_then_the_default_and_follow_inserts() {
        let document = html::parse(
            "<div id=h><template shadowrootmode=open>\
               <slot id=named name=a></slot><slot id=dup name=a></slot><slot id=def></slot>\
             </template><span id=x slot=a>x</span>text<span id=y>y</span><span id=z slot=b>z</span></div>",
        )
        .unwrap();
        let mut document = document;
        let (named, dup, def) = (
            by_id(&document, "named"),
            by_id(&document, "dup"),
            by_id(&document, "def"),
        );
        let (x, y, z) = (
            by_id(&document, "x"),
            by_id(&document, "y"),
            by_id(&document, "z"),
        );
        assert_eq!(document.assigned_nodes(named), vec![x]);
        assert!(
            document.assigned_nodes(dup).is_empty(),
            "first slot per name"
        );
        let text = document.get(by_id(&document, "h")).unwrap().children[1];
        assert_eq!(document.assigned_nodes(def), vec![text, y]);
        assert_eq!(document.assigned_slot(z), None, "no slot named b");
        // A late insert, and a renamed slot attribute.
        let host = by_id(&document, "h");
        let late = element(&mut document, "span", &[("slot", "a")]);
        document.append_child(host, late).unwrap();
        assert_eq!(document.assigned_nodes(named), vec![x, late]);
        document
            .element_data_mut(z)
            .unwrap()
            .attributes
            .insert("slot".into(), "a".into());
        document.touch();
        assert_eq!(document.assigned_slot(z), Some(named));
        assert_eq!(document.flat_children(named).as_ref(), &[x, z, late]);
    }

    #[test]
    fn the_depth_cap_counts_through_the_host() {
        let mut document = Document::new();
        let mut parent = element(&mut document, "div", &[]);
        document.append_root(parent);
        // A host at depth MAX - 2: its root is one deeper, the root's child
        // one more — the cap; nothing fits below that.
        for _ in 0..MAX_DOM_DEPTH - 3 {
            let child = element(&mut document, "div", &[]);
            document.append_child(parent, child).unwrap();
            parent = child;
        }
        let host = parent;
        assert_eq!(document.depth(host), MAX_DOM_DEPTH - 2);
        let root = document.attach_shadow(host, true).unwrap();
        let leaf = element(&mut document, "div", &[]);
        document.append_child(root, leaf).unwrap();
        let below = element(&mut document, "div", &[]);
        assert_eq!(document.append_child(leaf, below), Err(TreeError::TooDeep));
        // And a host carrying a deep shadow tree can't move under a deep
        // parent.
        let mut other = Document::new();
        let top = element(&mut other, "div", &[]);
        other.append_root(top);
        let mut deep = top;
        for _ in 0..MAX_DOM_DEPTH - 2 {
            let child = element(&mut other, "div", &[]);
            other.append_child(deep, child).unwrap();
            deep = child;
        }
        let host = element(&mut other, "div", &[]);
        let root = other.attach_shadow(host, true).unwrap();
        let inside = element(&mut other, "div", &[]);
        other.append_child(root, inside).unwrap();
        assert_eq!(other.append_child(deep, host), Err(TreeError::TooDeep));
    }

    #[test]
    fn language_inherits_through_the_host() {
        let document = html::parse(
            "<div lang=ko id=h><template shadowrootmode=open><p id=in>x</p></template></div>",
        )
        .unwrap();
        assert_eq!(
            document.language_of(by_id(&document, "in")).as_deref(),
            Some("ko")
        );
    }

    #[test]
    fn event_paths_go_through_slots_and_retarget_at_each_boundary() {
        let document = html::parse(
            "<div id=outer><x-a id=host><template shadowrootmode=open>\
               <div id=wrap><slot id=slot></slot></div><button id=inner>b</button></template>\
             <span id=light>l</span></x-a></div>",
        )
        .unwrap();
        let id = |name| by_id(&document, name);
        let (outer, host, wrap, slot, inner, light) = (
            id("outer"),
            id("host"),
            id("wrap"),
            id("slot"),
            id("inner"),
            id("light"),
        );
        let root = document.shadow_root(host).unwrap().root;
        // From inside the shadow tree: the host and everything outside
        // see the host.
        let (path, doc_target) = document.event_path(inner, true);
        let nodes: Vec<_> = path.iter().map(|e| e.0).collect();
        assert_eq!(&nodes[..4], &[inner, root, host, outer]);
        assert_eq!(path[0].1, inner);
        assert_eq!(path[1].1, inner, "the shadow root still sees the button");
        assert_eq!(path[2].1, host);
        assert_eq!(path[3].1, host);
        assert_eq!(doc_target, Some(host));
        // Not composed: it stops at the shadow root, never connected.
        let (path, doc_target) = document.event_path(inner, false);
        assert_eq!(
            path.iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![inner, root]
        );
        assert_eq!(doc_target, None);
        // A slotted light node: through its slot and the shadow tree,
        // seen as itself everywhere (its tree is the document's).
        let (path, doc_target) = document.event_path(light, false);
        let nodes: Vec<_> = path.iter().map(|e| e.0).collect();
        assert_eq!(&nodes[..5], &[light, slot, wrap, root, host]);
        assert!(path.iter().all(|e| e.1 == light));
        assert_eq!(doc_target, Some(light));
    }
}
