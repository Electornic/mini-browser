// A keystroke without a restyle (compat round 7 4e).
//
// Typing into a field writes its `value` and moves the document revision,
// and a new revision used to mean a whole new view: daum's search box
// spent ~95 ms a key restyling and laying out a page whose only change was
// painted text. The typing paths (`events.rs` keys, `ime.rs` composition)
// now note the edit ([`BrowserState::note_value_edit`]); when the next
// frame finds the cached view exactly one such run of edits behind — the
// same field, nothing else touched the document in between (a page
// `input` handler that changes the DOM moves the revision past the edit),
// the same viewport and interaction state — and no rule's selector reads a
// control's value (`Selector::reads_control_value`: `[value]`,
// `:placeholder-shown`, `:invalid`, `:dir()`), it gives the field's box the
// new value and rebuilds only the display list (`view::repaint_field_value`).
//
// A window only (`progressive_load`): the agent, the probe and tests keep
// building a whole view, so what they observe never depends on this —
// unless `MB_INCREMENTAL=1` turns the fast paths on for a sameness check
// (compat round 8 0d, `view_report.rs`).

use super::*;

/// The typed edits the cached view hasn't seen: `node`'s value moved the
/// revision from `from` to `to` and nothing else did.
#[derive(Debug, Clone, Copy)]
pub(super) struct ValueEdit {
    node: NodeId,
    from: u64,
    to: u64,
}

impl BrowserState {
    /// A typing path wrote `node`'s value; the revision was `before`.
    pub(super) fn note_value_edit(&mut self, node: NodeId, before: u64) {
        let to = self.parsed_document.borrow().revision();
        self.value_edit = match self.value_edit {
            Some(edit) if edit.node == node && edit.to == before => Some(ValueEdit { to, ..edit }),
            _ => Some(ValueEdit {
                node,
                from: before,
                to,
            }),
        };
    }

    /// The cached view, repainted for the noted edits — or `None` (build a
    /// whole view). `same_key` says whether the cached view matches this
    /// frame in everything but the revision.
    pub(super) fn repaint_value_edit(
        &mut self,
        revision: u64,
        viewport_width: usize,
        page_height: usize,
        same_key: impl Fn(&CachedView, &[css::Stylesheet]) -> bool,
    ) -> Option<Rc<DocumentView>> {
        let edit = self.value_edit.take()?;
        // Since the cached view, only this field's value changed — or other
        // attributes too, put back as they were (compat round 8 1b: a page
        // `input` handler that flips a class and flips it back). The log is
        // marked whenever the cached view is made.
        let only_the_value = edit.to == revision
            || self
                .parsed_document
                .borrow()
                .changes_reverted_except_attribute(edit.node, "value");
        if !self.fast_paths() || !only_the_value {
            return None;
        }
        let value = {
            let document = self.parsed_document.borrow();
            let element = document.element_data(edit.node)?;
            // A field that paints its value as text (not a button's label),
            // and doesn't take its direction from it.
            if render::button_input_label(element).is_some()
                || render::field_display_value(element).is_none()
                || element
                    .attributes
                    .get("dir")
                    .is_some_and(|d| d.trim().eq_ignore_ascii_case("auto"))
            {
                return None;
            }
            element.attributes.get("value").cloned()
        };
        if self.parsed_stylesheets.iter().any(|sheet| {
            sheet
                .rules
                .iter()
                .any(|r| r.selectors.reads_control_value())
        }) || style::shadow_sheets_read_control_value(&self.parsed_document.borrow())
        {
            return None;
        }
        let cached = self.cached_view.as_mut()?;
        let from_the_cached_view = cached.revision == edit.from || edit.to != revision;
        if !from_the_cached_view || !same_key(cached, &self.parsed_stylesheets) {
            return None;
        }
        let view = Rc::get_mut(&mut cached.view)?;
        let repainted = profile::time_block("frame::repaint_field_value", || {
            view::repaint_field_value(
                view,
                edit.node,
                value.as_deref(),
                viewport_width,
                page_height,
                self.current_url.as_ref(),
                &self.images,
            )
        });
        if !repainted {
            // The view may be half patched: drop it.
            self.cached_view = None;
            return None;
        }
        cached.revision = revision;
        // The kept style pass takes the value too: the log no longer will
        // (compat round 8 3단계).
        if let Some(kept) = cached.style.as_mut()
            && !kept.note_attribute(edit.node, "value", value.as_deref())
        {
            cached.style = None;
        }
        let view = Rc::clone(&cached.view);
        self.parsed_document.borrow_mut().mark_changes();
        self.value_repaints += 1;
        Some(view)
    }

    /// How many frames repainted a typed value instead of building a view.
    pub fn value_repaint_count(&self) -> usize {
        self.value_repaints
    }
}
