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
    /// What `:target` matched at the mark, once it was moved since.
    target: Option<Option<NodeId>>,
    /// Something changed that the log can't undo.
    opaque: bool,
    /// The first such change since the mark (compat round 9 1a).
    why: Option<Opaque>,
}

/// What first made a [`ChangeLog`] opaque since the mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opaque {
    /// A plain [`Document::touch`] — a node attached or removed, text, a
    /// state the document keeps — called from here (the caller of the
    /// document's method that touched).
    Touch(&'static std::panic::Location<'static>),
    /// More than [`MAX_ENTRIES`] attributes written; this one was the
    /// first that didn't fit.
    Overflow { node: NodeId, name: String },
    /// A node (or a fragment's `count` children, the first `node`) put into
    /// the rendered tree under `parent` (tag names), called from `at`.
    Insert {
        at: &'static std::panic::Location<'static>,
        node: String,
        count: usize,
        parent: String,
    },
}

impl std::fmt::Display for Opaque {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Opaque::Touch(at) => write!(f, "touch at {}:{}", at.file(), at.line()),
            Opaque::Insert {
                at,
                node,
                count,
                parent,
            } => write!(
                f,
                "insert at {}:{}: {node}{} into {parent}",
                at.file(),
                at.line(),
                if *count > 1 {
                    format!(" (+{} more)", count - 1)
                } else {
                    String::new()
                }
            ),
            Opaque::Overflow { node, name } => write!(
                f,
                "over {MAX_ENTRIES} attributes ({name} on node {})",
                node.raw()
            ),
        }
    }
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
    pub(super) fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Whether it is opaque and why — what a change apart from the
    /// rendered tree puts back after its touch (it writes no attribute).
    pub(super) fn opacity(&self) -> (bool, Option<Opaque>) {
        (self.opaque, self.why.clone())
    }

    pub(super) fn restore_opacity(&mut self, (opaque, why): (bool, Option<Opaque>)) {
        self.opaque = opaque;
        self.why = why;
    }

    /// The first opacity was an insert into the rendered tree: say what.
    pub(super) fn name_insert(
        &mut self,
        at: &'static std::panic::Location<'static>,
        node: String,
        count: usize,
        parent: String,
    ) {
        self.why = Some(Opaque::Insert {
            at,
            node,
            count,
            parent,
        });
    }

    pub(super) fn opaque(&mut self, at: &'static std::panic::Location<'static>) {
        self.opaque = true;
        self.why.get_or_insert(Opaque::Touch(at));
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
            self.why.get_or_insert(Opaque::Overflow {
                node,
                name: name.to_string(),
            });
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

    /// Bump the revision for `:target` moving from `before`.
    pub(super) fn touch_target(&mut self, before: Option<NodeId>) {
        self.change_log.target.get_or_insert(before);
        self.revision = self.revision.wrapping_add(1);
    }

    /// What `:target` matched at the last [`Self::mark_changes`], if it
    /// matches something else (or nothing) now. No style pass may start from
    /// the last one, and no view be kept, without asking.
    pub fn target_moved_from(&self) -> Option<Option<NodeId>> {
        self.change_log
            .target
            .filter(|before| *before != self.target)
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
        self.target_moved_from().is_none() && self.attributes_reverted()
    }

    /// [`Self::changes_reverted`] but for `:target`
    /// ([`Self::target_moved_from`]).
    pub fn attributes_reverted(&self) -> bool {
        self.attributes_reverted_except(None)
    }

    /// Every attribute written since [`Self::mark_changes`] — (element,
    /// name, value at the mark) — or `None` when something else changed
    /// too (`:target` aside: [`Self::target_moved_from`]) and the log can't tell what (compat round 8 3단계: a style pass
    /// that only classes moved can redo just what they reach).
    pub fn attribute_changes(&self) -> Option<&[(NodeId, String, Option<String>)]> {
        (!self.change_log.opaque).then_some(self.change_log.attributes.as_slice())
    }

    /// What first made the log opaque since [`Self::mark_changes`] —
    /// `None` while it can still tell (diagnostics, compat round 9 1a:
    /// `frame_replay` prints it beside a whole style pass).
    pub fn opaque_reason(&self) -> Option<&Opaque> {
        self.change_log.why.as_ref()
    }

    /// [`Self::changes_reverted`], not counting attribute `name` of `node`
    /// (a typed value the caller repaints itself — compat round 7 4e).
    pub fn changes_reverted_except_attribute(&self, node: NodeId, name: &str) -> bool {
        self.target_moved_from().is_none() && self.attributes_reverted_except(Some((node, name)))
    }

    fn attributes_reverted_except(&self, except: Option<(NodeId, &str)>) -> bool {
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
    use crate::dom::{AttrMap, Document, Opaque};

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
    fn the_first_change_it_cannot_undo_is_named() {
        let (mut doc, div) = doc_with_div();
        assert_eq!(doc.opaque_reason(), None);
        set(&mut doc, div, "class", Some("b"));
        assert_eq!(doc.opaque_reason(), None);
        let text = doc.create_text("t");
        doc.append_child(div, text).unwrap();
        let line = line!() - 1;
        doc.touch();
        // The first one stands: the append, here.
        match doc.opaque_reason() {
            Some(Opaque::Touch(at)) => {
                assert!(at.file().ends_with("change_log.rs"), "{}", at.file());
                assert_eq!(at.line(), line);
            }
            other => panic!("{other:?}"),
        }
        doc.mark_changes();
        assert_eq!(doc.opaque_reason(), None);
        // Too many attributes: the first that didn't fit.
        for i in 0..70 {
            set(&mut doc, div, &format!("data-{i}"), Some("x"));
        }
        assert_eq!(
            doc.opaque_reason(),
            Some(&Opaque::Overflow {
                node: div,
                name: "data-64".into()
            })
        );
        assert!(
            doc.opaque_reason()
                .unwrap()
                .to_string()
                .starts_with("over 64 attributes (data-64")
        );
    }

    #[test]
    fn an_empty_fragment_inserted_changes_nothing() {
        // hani appends an empty fragment on every scroll frame (round 9 1a).
        let (mut doc, div) = doc_with_div();
        let revision = doc.revision();
        let fragment = doc.create_fragment();
        doc.insert_node(div, fragment, None).unwrap();
        assert_eq!(doc.revision(), revision);
        assert!(doc.changes_reverted());
        assert_eq!(doc.opaque_reason(), None);
        // One with a child inserts it.
        let text = doc.create_text("t");
        doc.append_child(fragment, text).unwrap();
        doc.mark_changes();
        doc.insert_node(div, fragment, None).unwrap();
        assert_ne!(doc.revision(), revision);
        assert!(doc.opaque_reason().is_some());
        assert_eq!(doc.get(div).unwrap().children, vec![text]);
    }

    #[test]
    fn inserting_apart_from_the_document_leaves_the_log_alone() {
        // hani builds a subtree apart on each scroll frame (round 9 1a).
        let (mut doc, div) = doc_with_div();
        set(&mut doc, div, "class", Some("b"));
        let apart = doc.create_element("ul", AttrMap::new());
        let item = doc.create_element("li", AttrMap::new());
        let revision = doc.revision();
        doc.insert_node(apart, item, None).unwrap();
        // The revision moves; the log still reads only the class.
        assert_ne!(doc.revision(), revision);
        assert_eq!(doc.opaque_reason(), None);
        assert_eq!(doc.attribute_changes().map(<[_]>::len), Some(1));
        // Attaching the subtree is a change it can't undo, and says what.
        doc.insert_node(div, apart, None).unwrap();
        let line = line!() - 1;
        match doc.opaque_reason() {
            Some(why @ Opaque::Insert { at, .. }) => {
                assert_eq!(at.line(), line);
                assert!(why.to_string().ends_with(": ul into div"), "{why}");
            }
            other => panic!("{other:?}"),
        }
        // Moving a rendered node out into a subtree apart is a change too.
        doc.mark_changes();
        let other = doc.create_element("ol", AttrMap::new());
        doc.insert_node(other, item, None).unwrap();
        assert!(matches!(doc.opaque_reason(), Some(Opaque::Insert { .. })));
    }

    #[test]
    fn markup_built_and_cleared_apart_leaves_the_log_alone() {
        // hani parses markup into nodes the document doesn't render on
        // every scroll frame (round 9 1a: the parser's attach, then a
        // scratch element's children cleared and its text set).
        let (mut doc, div) = doc_with_div();
        set(&mut doc, div, "class", Some("b"));
        let scratch = doc.create_element("div", AttrMap::new());
        let parsed = crate::html::parse_fragment(r#"<p>a <b>b</b></p>c"#, &mut doc).unwrap();
        for &node in &parsed {
            doc.append_child(scratch, node).unwrap();
        }
        let text = parsed[1];
        assert!(doc.set_text(text, "d".into()));
        doc.detach(parsed[0]);
        assert!(doc.remove_child(scratch, text));
        doc.tombstone_subtree(parsed[0]);
        assert_eq!(doc.opaque_reason(), None);
        assert_eq!(doc.attribute_changes().map(<[_]>::len), Some(1));
        // The same on rendered nodes: a change it can't undo.
        let shown = crate::html::parse_fragment("<i>x</i>", &mut doc).unwrap()[0];
        assert_eq!(doc.opaque_reason(), None);
        doc.append_child(div, shown).unwrap();
        assert!(doc.opaque_reason().is_some());
        doc.mark_changes();
        doc.detach(shown);
        assert!(doc.opaque_reason().is_some());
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

    #[test]
    fn a_moved_target_is_told_apart_from_the_attributes() {
        let (mut doc, div) = doc_with_div();
        let revision = doc.revision();
        assert!(doc.set_target(Some(div)));
        assert!(!doc.set_target(Some(div)));
        assert_ne!(doc.revision(), revision);
        assert_eq!(doc.target_moved_from(), Some(None));
        assert_eq!(doc.attribute_changes().map(<[_]>::len), Some(0));
        assert!(doc.attributes_reverted());
        assert!(!doc.changes_reverted());
        assert!(!doc.changes_reverted_except_attribute(div, "value"));
        // Back where it was at the mark.
        doc.set_target(None);
        assert_eq!(doc.target_moved_from(), None);
        assert!(doc.changes_reverted());
        doc.set_target(Some(div));
        doc.mark_changes();
        assert_eq!(doc.target_moved_from(), None);
        doc.set_target(None);
        assert_eq!(doc.target_moved_from(), Some(Some(div)));
    }
}
