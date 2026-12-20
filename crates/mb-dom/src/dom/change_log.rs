// What changed since a mark (compat round 8 1b).
//
// The revision says only that something changed. Pages often change an
// attribute and change it back before the next frame — daum's search group
// goes `add` → `add on` → `add` within one keystroke — and the view built
// before the round trip is still right. The log keeps, for each attribute
// written since [`Document::mark_changes`], the value it had at the mark;
// any other change (a node attached or removed, text, a state the document
// keeps — anything that bumps the revision through plain `touch()`) makes
// the log "opaque": it can no longer tell. [`Document::changes_reverted`]
// is then the question the view cache asks.

use super::{Document, NodeId};

/// More attributes than this since the mark: stop keeping track (opaque).
const MAX_ENTRIES: usize = 64;

/// Attribute values at the mark, for the attributes written since.
#[derive(Default, Clone)]
pub struct ChangeLog {
    /// (element, attribute name, value at the mark — `None` = absent).
    attributes: Vec<(NodeId, String, Option<String>)>,
    /// Something changed that the log can't undo.
    opaque: bool,
}

impl PartialEq for ChangeLog {
    // Bookkeeping, not document state (like the memos).
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for ChangeLog {}

impl std::fmt::Debug for ChangeLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ChangeLog({} attributes{})",
            self.attributes.len(),
            if self.opaque { ", opaque" } else { "" }
        )
    }
}

impl ChangeLog {
    pub(super) fn opaque(&mut self) {
        self.opaque = true;
    }

    fn note(&mut self, node: NodeId, name: &str, before: Option<&str>) {
        if self.opaque
            || self
                .attributes
                .iter()
                .any(|(n, a, _)| *n == node && a == name)
        {
            return;
        }
        if self.attributes.len() >= MAX_ENTRIES {
            self.opaque = true;
            self.attributes.clear();
            return;
        }
        self.attributes
            .push((node, name.to_string(), before.map(str::to_string)));
    }
}

impl Document {
    /// Bump the revision for an attribute write on `node` whose value was
    /// `before` (`None` = absent) — the bridge's setters call this instead
    /// of [`Self::touch`], so a write that a later one undoes can be seen
    /// as undone ([`Self::changes_reverted`]).
    pub fn touch_attribute(&mut self, node: NodeId, name: &str, before: Option<&str>) {
        self.change_log.note(node, name, before);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Start a new log: the caller holds a view of the document as it is
    /// now (compat round 8 1b).
    pub fn mark_changes(&mut self) {
        self.change_log = ChangeLog::default();
    }

    /// Whether everything changed since [`Self::mark_changes`] is back as
    /// it was: only attributes were written, and each holds its value at
    /// the mark again. `false` when anything else changed — unknown is not
    /// reverted. `true` also when nothing changed.
    pub fn changes_reverted(&self) -> bool {
        self.changes_reverted_except(None)
    }

    /// Every attribute written since [`Self::mark_changes`] — (element,
    /// name, value at the mark) — or `None` when something else changed
    /// too and the log can't tell what (compat round 8 3단계: a style pass
    /// that only classes moved can redo just what they reach).
    pub fn attribute_changes(&self) -> Option<&[(NodeId, String, Option<String>)]> {
        (!self.change_log.opaque).then_some(self.change_log.attributes.as_slice())
    }

    /// [`Self::changes_reverted`], not counting attribute `name` of `node`
    /// (a typed value the caller repaints itself — compat round 7 4e).
    pub fn changes_reverted_except_attribute(&self, node: NodeId, name: &str) -> bool {
        self.changes_reverted_except(Some((node, name)))
    }

    fn changes_reverted_except(&self, except: Option<(NodeId, &str)>) -> bool {
        let log = &self.change_log;
        !log.opaque
            && log.attributes.iter().all(|(node, name, before)| {
                except.is_some_and(|(n, a)| n == *node && a == name)
                    || self
                        .element_data(*node)
                        .is_some_and(|e| e.attributes.get(name) == before.as_ref())
            })
    }
}

#[cfg(test)]
mod tests {
    use crate::dom::{AttrMap, Document};

    fn doc_with_div() -> (Document, crate::dom::NodeId) {
        let mut doc = Document::new();
        let mut attrs = AttrMap::new();
        attrs.insert("class".into(), "a".into());
        let div = doc.create_element("div", attrs);
        doc.append_root(div);
        doc.mark_changes();
        (doc, div)
    }

    fn set(doc: &mut Document, node: crate::dom::NodeId, name: &str, value: Option<&str>) {
        let element = doc.element_data_mut(node).unwrap();
        let old = match value {
            Some(v) => element.attributes.insert(name.into(), v.into()),
            None => element.attributes.remove(name),
        };
        doc.touch_attribute(node, name, old.as_deref());
    }

    #[test]
    fn attributes_put_back_are_reverted() {
        let (mut doc, div) = doc_with_div();
        assert!(doc.changes_reverted());
        set(&mut doc, div, "class", Some("a on"));
        set(&mut doc, div, "title", Some("t"));
        assert!(!doc.changes_reverted());
        set(&mut doc, div, "class", Some("a"));
        set(&mut doc, div, "title", None);
        assert!(doc.changes_reverted());
    }

    #[test]
    fn any_other_change_is_never_reverted() {
        let (mut doc, div) = doc_with_div();
        set(&mut doc, div, "class", Some("b"));
        doc.touch();
        set(&mut doc, div, "class", Some("a"));
        assert!(!doc.changes_reverted());
        // A new mark starts over.
        doc.mark_changes();
        assert!(doc.changes_reverted());
    }

    #[test]
    fn one_attribute_can_be_left_out() {
        let (mut doc, div) = doc_with_div();
        set(&mut doc, div, "value", Some("typed"));
        set(&mut doc, div, "class", Some("on"));
        set(&mut doc, div, "class", Some("a"));
        assert!(!doc.changes_reverted());
        assert!(doc.changes_reverted_except_attribute(div, "value"));
    }
}
