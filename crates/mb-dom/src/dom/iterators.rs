//! Where a script's `NodeIterator`s are (DOM §6.1): a node that is taken out
//! of the tree with the one an iterator is at moves the iterator, and the
//! place it moves to can only be told before the node is out.

use super::{Document, NodeId};

/// How many are kept in place, the ones used last. Nobody says when a script
/// is done with one, and every removal asks them all.
const MAX_KEPT: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    /// `None`: the document itself, above its roots.
    pub node: Option<NodeId>,
    /// Whether the iterator is before the node, or past it.
    pub before: bool,
}

#[derive(Clone, Debug)]
struct Kept {
    id: u32,
    root: Option<NodeId>,
    place: Place,
}

#[derive(Default, Clone, Debug)]
pub(super) struct Iterators {
    kept: Vec<Kept>,
    last: u32,
}

impl PartialEq for Iterators {
    // Bookkeeping, not document state (like the memos).
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Iterators {}

impl Document {
    /// Keep the place of a new iterator over what is in `root`.
    pub fn add_iterator(&mut self, root: Option<NodeId>) -> u32 {
        let Iterators { kept, last } = &mut self.iterators;
        *last = last.wrapping_add(1);
        if kept.len() == MAX_KEPT {
            kept.remove(0);
        }
        let place = Place {
            node: root,
            before: true,
        };
        kept.push(Kept {
            id: *last,
            root,
            place,
        });
        *last
    }

    /// Where the iterator is now. `None`: it is not kept any more.
    pub fn iterator_place(&self, id: u32) -> Option<Place> {
        let mut kept = self.iterators.kept.iter();
        kept.find(|it| it.id == id).map(|it| it.place)
    }

    pub fn move_iterator(&mut self, id: u32, place: Place) {
        let kept = &mut self.iterators.kept;
        if let Some(at) = kept.iter().position(|it| it.id == id) {
            let it = kept.remove(at);
            kept.push(Kept { place, ..it });
        }
    }

    /// Called before `node` leaves its place, with what is in it.
    pub(super) fn leaves(&mut self, node: NodeId) {
        for at in 0..self.iterators.kept.len() {
            let Kept { root, place, .. } = self.iterators.kept[at];
            let holds = |inner: Option<NodeId>| {
                inner.is_some_and(|inner| self.is_inclusive_ancestor(node, inner))
            };
            if !holds(place.node) || holds(root) {
                continue;
            }
            let next = place.before.then(|| self.after_subtree(node, root));
            let place = match next.flatten() {
                Some(next) => Place {
                    node: Some(next),
                    before: true,
                },
                None => Place {
                    node: self.just_before(node),
                    before: false,
                },
            };
            self.iterators.kept[at].place = place;
        }
    }

    /// Called before all that is in `node` leaves it, as if its children went
    /// one by one.
    pub(super) fn children_leave(&mut self, node: NodeId) {
        for at in 0..self.iterators.kept.len() {
            let Kept { root, place, .. } = self.iterators.kept[at];
            let holds = |inner: Option<NodeId>| {
                inner.is_some_and(|inner| inner != node && self.is_inclusive_ancestor(node, inner))
            };
            if !holds(place.node) || holds(root) {
                continue;
            }
            let next = place.before.then(|| self.after_subtree(node, root));
            self.iterators.kept[at].place = match next.flatten() {
                Some(next) => Place {
                    node: Some(next),
                    before: true,
                },
                None => Place {
                    node: Some(node),
                    before: false,
                },
            };
        }
    }

    fn is_inclusive_ancestor(&self, node: NodeId, inner: NodeId) -> bool {
        let mut at = Some(inner);
        while let Some(id) = at {
            if id == node {
                return true;
            }
            at = self.get(id).and_then(|data| data.parent);
        }
        false
    }

    /// Those `node` is among, and its place there.
    fn among(&self, node: NodeId) -> Option<(&[NodeId], usize)> {
        let siblings = match self.get(node)?.parent {
            Some(parent) => &self.get(parent)?.children,
            None => &self.roots,
        };
        let at = siblings.iter().position(|id| *id == node)?;
        Some((siblings, at))
    }

    /// The first node in tree order after `node` and all in it.
    fn after_subtree(&self, node: NodeId, root: Option<NodeId>) -> Option<NodeId> {
        let mut at = node;
        while Some(at) != root {
            let (siblings, place) = self.among(at)?;
            if let Some(next) = siblings.get(place + 1) {
                return Some(*next);
            }
            at = self.get(at)?.parent?;
        }
        None
    }

    /// The last node in tree order before `node`.
    fn just_before(&self, node: NodeId) -> Option<NodeId> {
        let (siblings, place) = self.among(node)?;
        let Some(mut at) = place.checked_sub(1).and_then(|k| siblings.get(k)).copied() else {
            return self.get(node)?.parent;
        };
        while let Some(last) = self.get(at).and_then(|data| data.children.last()) {
            at = *last;
        }
        Some(at)
    }
}
