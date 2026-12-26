// A pointer move without a restyle (compat round 8 1c).
//
// The view cache keys on the hovered node and the press (`CachedView`), so
// every new element under the pointer used to mean a whole new view — the
// synthetic enwiki table of contents (`restyle_bench toc`) spent 134 of
// its 160 rebuilds while scrolling on that alone. A hover change can only
// restyle an element of the old or the new hovered chain (the hovered
// node and its flat-tree ancestors — what `:hover`, and `:active` while
// the button is down, match), and only through a rule whose compound with
// `:hover`/`:active` that element could match. Each sheet files those
// compounds by id, class or tag at parse time (`css::hover_reach`); when
// no chain element has any of them, nothing can look different and the
// cached view stands.
//
// Conservative where it can't see: a sheet with a bare `:hover` (or any
// compound it can't key) reaches everywhere; a document with shadow roots
// always rebuilds (their sheets are not in `parsed_stylesheets`); a focus
// move, or a change in its cause (`:focus-visible`), always rebuilds — the
// UA focus ring comes from the cascade itself, not from a sheet
// (`style/cascade.rs`).
//
// A window only (D3, `fast_paths`), like the other fast paths; checked
// against a whole build under `MB_INCREMENTAL_CHECK=1` (`view_report.rs`).

use super::*;

impl BrowserState {
    /// Whether what changed in the document since the cached view changes
    /// nothing in it: attributes that are back as they were, and `:target`
    /// moving between elements no rule reads it on.
    pub(super) fn document_looks_the_same(&self) -> bool {
        let document = self.parsed_document.borrow();
        document.attributes_reverted()
            && !style::target_move_restyles(&document, &self.parsed_stylesheets)
    }

    /// Whether moving the hover from `old` to `new` — and the press with
    /// it, which follows the same chain — can change any element's style.
    pub(super) fn hover_change_restyles(&self, old: Option<NodeId>, new: Option<NodeId>) -> bool {
        let document = self.parsed_document.borrow();
        // First: a shadow tree's sheets are not in `parsed_stylesheets`,
        // so the document's own reach says nothing about them.
        if document.has_shadow_roots() {
            return true;
        }
        let sheets = &self.parsed_stylesheets;
        if sheets
            .iter()
            .all(|sheet| sheet.index.hover_reach().is_empty())
        {
            return false;
        }
        let reached = |node: NodeId| {
            let Some(element) = document.element_data(node) else {
                return false;
            };
            sheets.iter().any(|sheet| {
                sheet
                    .index
                    .hover_reach()
                    .may_reach(&element.tag_name, &element.attributes)
            })
        };
        [old, new].into_iter().flatten().any(|leaf| {
            let mut node = Some(leaf);
            while let Some(at) = node {
                if reached(at) {
                    return true;
                }
                node = document.flat_parent(at);
            }
            false
        })
    }
}
