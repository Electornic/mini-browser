//! Steps from a node to the ones beside it.
//!
//! A node knows its parent, not its place there, and looking for it in the
//! parent's list at every step makes a walk over a long list (a table's rows
//! under `:nth-child`, `nextSibling` to the end) cost its square. The walk's
//! last place is remembered, and the next one is a few away.

use std::cell::Cell;

use super::{Document, NodeId, NodeType};

/// For a parent (a few share a cell) where the last step ended. A hint: what
/// is there is always compared. Not document state: equal / cloned /
/// defaulted as empty.
pub struct StepMemo([Cell<u32>; 64]);

/// How far from the last place to look before the whole list: a row, the
/// space after it, the row after that.
const NEAR: usize = 8;

impl Default for StepMemo {
    fn default() -> Self {
        Self([const { Cell::new(0) }; 64])
    }
}

impl Clone for StepMemo {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for StepMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for StepMemo {}

impl std::fmt::Debug for StepMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StepMemo")
    }
}

impl Document {
    /// The first node before `id` among its siblings that `is` one.
    fn step_back(&self, id: NodeId, is: impl Fn(NodeId) -> bool) -> Option<NodeId> {
        let (siblings, at, memo) = self.place(id)?;
        let to = siblings[..at].iter().rposition(|&other| is(other))?;
        memo.set(to as u32);
        Some(siblings[to])
    }

    fn step_on(&self, id: NodeId, is: impl Fn(NodeId) -> bool) -> Option<NodeId> {
        let (siblings, at, memo) = self.place(id)?;
        let to = at + 1 + siblings[at + 1..].iter().position(|&other| is(other))?;
        memo.set(to as u32);
        Some(siblings[to])
    }

    /// `id`'s parent's children, its place among them, and where to note
    /// where a step from there ended.
    fn place(&self, id: NodeId) -> Option<(&[NodeId], usize, &Cell<u32>)> {
        let parent = self.get(id)?.parent?;
        let siblings = self.get(parent)?.children.as_slice();
        let memo = &self.step_memo.0[parent.index() % 64];
        let last = memo.get() as usize;
        let near = last.saturating_sub(NEAR)..(last + NEAR).min(siblings.len());
        let close = siblings
            .get(near.clone())
            .and_then(|some| some.iter().position(|&s| s == id));
        let at = match close {
            Some(at) => near.start + at,
            None => siblings.iter().position(|&s| s == id)?,
        };
        memo.set(at as u32);
        Some((siblings, at, memo))
    }

    fn is_element(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|node| &node.node_type),
            Some(NodeType::Element(_))
        )
    }

    pub fn previous_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.step_back(id, |_| true)
    }

    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.step_on(id, |_| true)
    }

    /// The element before `id`, past text and comments.
    pub fn previous_element_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.step_back(id, |other| self.is_element(other))
    }

    pub fn next_element_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.step_on(id, |other| self.is_element(other))
    }
}

#[cfg(test)]
mod tests {
    use crate::dom::{AttrMap, Document, NodeId};

    fn list(document: &mut Document, rows: usize) -> (NodeId, Vec<NodeId>) {
        let table = document.create_element("table", AttrMap::new());
        let rows = (0..rows).map(|_| {
            let row = document.create_element("tr", AttrMap::new());
            let space = document.create_text("\n");
            document.append_child(table, row).unwrap();
            document.append_child(table, space).unwrap();
            row
        });
        (table, rows.collect())
    }

    #[test]
    fn steps_go_to_the_ones_beside_wherever_the_last_one_ended() {
        let mut document = Document::default();
        let (table, rows) = list(&mut document, 50);
        for (i, &row) in rows.iter().enumerate() {
            // From all over the place, and forward and back.
            for from in [row, rows[i * 7 % 50], rows[49 - i], row] {
                document.next_sibling(from);
            }
            assert_eq!(document.next_element_sibling(row), rows.get(i + 1).copied());
            let before = i.checked_sub(1).map(|i| rows[i]);
            assert_eq!(document.previous_element_sibling(row), before);
            let space = document.next_sibling(row).unwrap();
            assert_eq!(document.previous_sibling(space), Some(row));
        }
        // The list changed under the note.
        document.detach(rows[30]);
        assert_eq!(document.next_element_sibling(rows[29]), Some(rows[31]));
        assert_eq!(document.next_element_sibling(rows[30]), None);
        document.detach(table);
        assert_eq!(document.next_sibling(table), None);
    }

    #[test]
    fn walking_a_long_list_by_its_siblings_does_not_look_through_it_at_every_step() {
        let mut document = Document::default();
        let (_, rows) = list(&mut document, 100_000);
        let start = std::time::Instant::now();
        let steps = std::iter::successors(Some(rows[0]), |&at| document.next_sibling(at));
        assert_eq!(steps.count(), 200_000);
        let took = start.elapsed();
        assert!(took.as_secs() < 2, "{took:?}");
    }
}
