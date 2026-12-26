// What the last frame did to get its view (compat round 8 0a·0d).
//
// Round 8 adds ways to get a view without building a whole one; each frame
// records which it took ([`ViewPath`]), why the cached view didn't do
// ([`MissCause`]), how long a whole build's passes took, and — when asked
// (`MB_VIEW_DIFF=1` or [`BrowserState::set_view_diagnostics`]) — what the
// new view changed against the one before ([`view::StyleChanges`]).
// `frame_replay` and `restyle_bench` read it; nothing on the frame path
// does.
//
// The sameness check (docs/compat-round8.md D5): a frame that took a fast
// path is built whole too, under `MB_INCREMENTAL_CHECK=1`, and the two are
// compared ([`BrowserState::check_view_against_whole`]). A fast path's
// mistake is "sometimes the page is drawn wrong", which nobody spots by
// eye; this finds it. The fast paths are a window's only (D3); a check run
// over the agent browser or the probe turns them on with
// `MB_INCREMENTAL=1`, and [`IncrementalStats`] counts the frames that took
// one — a check over no fast frame measured nothing.

use super::*;

/// How a frame got its view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ViewPath {
    /// The cached view, as it was.
    Reused,
    /// Only a typed value changed: the field repainted (compat round 7 4e).
    ValueRepaint,
    /// The document changed and changed back (compat round 8 1b), or only
    /// `:target` moved and no rule reads it there: the cached view, as it
    /// was.
    Reverted,
    /// Only the hover (or the press) moved, and no rule reads it on the
    /// elements it moved over (compat round 8 1c): the cached view.
    Pointer,
    /// Style from the root, layout of the boundaries above the changes
    /// only (compat round 8 4b), paint from the root.
    Partial,
    /// Style, layout and paint from the root.
    Whole,
}

impl ViewPath {
    pub fn name(self) -> &'static str {
        match self {
            ViewPath::Reused => "reused",
            ViewPath::ValueRepaint => "value",
            ViewPath::Reverted => "reverted",
            ViewPath::Pointer => "pointer",
            ViewPath::Partial => "partial",
            ViewPath::Whole => "whole",
        }
    }
}

/// Why the cached view couldn't be reused as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MissCause {
    /// No view yet (a new document, or after a failed build).
    NoView,
    /// The document changed (its revision moved).
    Document,
    /// Hover, focus or the press moved.
    Interaction,
    /// The viewport (width, `@media` results, `vh`).
    Viewport,
}

impl MissCause {
    pub fn name(self) -> &'static str {
        match self {
            MissCause::NoView => "no-view",
            MissCause::Document => "document",
            MissCause::Interaction => "interaction",
            MissCause::Viewport => "viewport",
        }
    }
}

/// Fast-path frames since the state was made (all documents), and how
/// their sameness checks went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IncrementalStats {
    /// Frames that got their view by a fast path (not reused, not whole).
    pub fast_frames: usize,
    /// Of those, checked against a whole build (`MB_INCREMENTAL_CHECK=1`).
    pub checked: usize,
    /// Of those, the ones that differed.
    pub differed: usize,
}

/// The last frame's view, as [`BrowserState::last_view_report`] gives it.
#[derive(Debug, Clone, Default)]
pub struct ViewReport {
    /// `None` before the first frame.
    pub path: Option<ViewPath>,
    pub cause: Option<MissCause>,
    /// A whole build's passes.
    pub times: Option<view::BuildTimes>,
    /// What a whole build changed against the view before it (diagnostics
    /// on, and there was a view before).
    pub changes: Option<view::StyleChanges>,
    /// The sameness check of a fast path (`MB_INCREMENTAL_CHECK=1`):
    /// `Err` says what differed.
    pub check: Option<Result<(), String>>,
    /// How a partial layout went, when the frame tried one (compat round 8
    /// 4b): laid out partly, or whole and why.
    pub partial: Option<view::PartialOutcome>,
    /// How a style pass started from the last one went (compat round 8
    /// 3단계): partly, or whole and why.
    pub restyle: Option<style::Restyle>,
    /// What first made the document's change log opaque since the last
    /// view, when a view was built (compat round 9 1a): the change a
    /// partial style pass couldn't read past — "not only attributes
    /// changed".
    pub log_opaque: Option<String>,
}

impl BrowserState {
    /// What the last frame did to get its view.
    pub fn last_view_report(&self) -> &ViewReport {
        &self.view_report
    }

    /// Compute [`ViewReport::changes`] on every whole build (diagnostics —
    /// it walks both layout trees). Also on with `MB_VIEW_DIFF=1`.
    pub fn set_view_diagnostics(&mut self, on: bool) {
        self.view_diff = on;
    }

    /// Fast-path frames and their checks so far (see [`IncrementalStats`]).
    pub fn incremental_stats(&self) -> IncrementalStats {
        self.incremental_stats
    }

    /// Whether a frame may take a fast path: a window's
    /// (`progressive_load`), or anywhere under `MB_INCREMENTAL=1` (a
    /// sameness check run — D3).
    pub(super) fn fast_paths(&self) -> bool {
        self.progressive_load || env::var_os("MB_INCREMENTAL").is_some_and(|v| v != "0")
    }

    pub(super) fn view_diagnostics(&self) -> bool {
        self.view_diff || env::var_os("MB_VIEW_DIFF").is_some()
    }

    /// A short name for `node` for reports: `tag#id.class.class`.
    pub fn node_label(&self, node: NodeId) -> String {
        let document = self.parsed_document.borrow();
        let Some(element) = document.element_data(node) else {
            return match document.get(node).map(|n| &n.node_type) {
                Some(dom::NodeType::Text(_)) => "#text".into(),
                _ => format!("node {}", node.raw()),
            };
        };
        let mut label = element.tag_name.to_ascii_lowercase();
        if let Some(id) = element.attributes.get("id").filter(|id| !id.is_empty()) {
            label.push('#');
            label.push_str(id);
        }
        if let Some(class) = element.attributes.get("class") {
            for token in class.split_ascii_whitespace().take(2) {
                label.push('.');
                label.push_str(token);
            }
        }
        label
    }

    pub(super) fn note_view(
        &mut self,
        path: ViewPath,
        cause: Option<MissCause>,
        check: Option<Result<(), String>>,
    ) {
        if !matches!(path, ViewPath::Reused | ViewPath::Whole) {
            self.incremental_stats.fast_frames += 1;
        }
        if let Some(result) = &check {
            self.incremental_stats.checked += 1;
            self.incremental_stats.differed += usize::from(result.is_err());
        }
        self.view_report = ViewReport {
            path: Some(path),
            cause,
            times: None,
            changes: None,
            check,
            partial: None,
            restyle: None,
            log_opaque: None,
        };
    }

    /// A built view: whole, or partly laid out (`partial` says which).
    pub(super) fn note_full_view(
        &mut self,
        cause: MissCause,
        times: view::BuildTimes,
        changes: Option<view::StyleChanges>,
        partial: Option<view::PartialOutcome>,
        restyle: Option<style::Restyle>,
        check: Option<Result<(), String>>,
    ) {
        let path = if partial.is_some_and(view::PartialOutcome::is_partial)
            || restyle.is_some_and(style::Restyle::is_partial)
        {
            self.incremental_stats.fast_frames += 1;
            ViewPath::Partial
        } else {
            ViewPath::Whole
        };
        if let Some(result) = &check {
            self.incremental_stats.checked += 1;
            self.incremental_stats.differed += usize::from(result.is_err());
        }
        self.view_report = ViewReport {
            path: Some(path),
            cause: Some(cause),
            times: Some(times),
            changes,
            check,
            partial,
            restyle,
            log_opaque: None,
        };
    }

    /// The interaction state the style pass sees this frame.
    pub(super) fn interaction_state(&self, active: bool) -> style::InteractionState {
        interaction_of(
            self.hovered_node,
            self.focused_node_id(),
            self.focus_from_keyboard,
            active,
        )
    }

    /// Style, layout and paint from the root for these inputs — the sheet
    /// list refreshed first if the document changed since it last was (a
    /// no-op on a hover/focus-only miss).
    pub(super) fn build_whole_view(
        &mut self,
        revision: u64,
        viewport_width: usize,
        page_height: usize,
        interaction: style::InteractionState,
        keep: view::StyleKeep,
    ) -> Result<
        (
            DocumentView,
            Option<style::KeptStyle>,
            Option<style::Restyle>,
        ),
        String,
    > {
        self.refresh_stylesheets(revision);
        profile::time_block("frame::build_document_view", || {
            let document = self.parsed_document.borrow();
            view::build_document_view_keeping(
                &document,
                &self.parsed_stylesheets,
                viewport_width,
                page_height,
                self.current_url.as_ref(),
                &self.images,
                interaction,
                keep,
            )
        })
    }

    /// The view for these inputs built from `old` (the cached view, taken
    /// out of the cache): a partial layout where the changes allow it
    /// (`view::update_document_view`), else whole. Also gives back what of
    /// `old` is let go of.
    pub(super) fn update_view(
        &mut self,
        old: DocumentView,
        keep: view::StyleKeep,
        revision: u64,
        viewport_width: usize,
        page_height: usize,
        interaction: style::InteractionState,
    ) -> Result<view::Updated, String> {
        self.refresh_stylesheets(revision);
        profile::time_block("frame::update_document_view", || {
            let document = self.parsed_document.borrow();
            view::update_document_view(
                old,
                keep,
                &document,
                &self.parsed_stylesheets,
                viewport_width,
                page_height,
                self.current_url.as_ref(),
                &self.images,
                interaction,
            )
        })
    }

    /// Under `MB_INCREMENTAL_CHECK=1`: [`Self::check_view_against_whole`]
    /// for a view a fast path produced, the difference printed.
    pub(super) fn incremental_check(&mut self) -> Option<Result<(), String>> {
        env::var_os("MB_INCREMENTAL_CHECK")?;
        let result = self.check_view_against_whole();
        if let Err(difference) = &result {
            eprintln!("[mb-incremental] fast view differs from a whole build: {difference}");
        }
        Some(result)
    }

    /// Whether the cached view is what a whole build for the inputs it was
    /// made for would give — its revision's document, its viewport, and its
    /// hover, focus and press (a frame moves `:hover` after building its
    /// view, so the live state may already be the next frame's): the same
    /// display list, scrollable height and link targets. `Err` names the
    /// first difference. For tests of the fast paths (docs/compat-round8.md
    /// D5); `Ok` when there is no view.
    pub fn check_view_against_whole(&mut self) -> Result<(), String> {
        let Some(cached) = self.cached_view.as_ref() else {
            return Ok(());
        };
        let view = Rc::clone(&cached.view);
        let (revision, width, page_height) =
            (cached.revision, cached.viewport_width, cached.page_height);
        let interaction = interaction_of(
            cached.hover,
            cached.focus,
            cached.focus_from_keyboard,
            cached.active,
        );
        if self.parsed_document.borrow().revision() != revision {
            // The document moved on since; nothing to compare against.
            return Ok(());
        }
        let (whole, _, _) = self.build_whole_view(
            revision,
            width,
            page_height,
            interaction,
            view::StyleKeep::No,
        )?;
        compare_views(&view, &whole)
    }
}

fn interaction_of(
    hover: Option<NodeId>,
    focus: Option<NodeId>,
    focus_visible: bool,
    active: bool,
) -> style::InteractionState {
    style::InteractionState {
        hover,
        focus,
        // :active lights up only while the mouse is held over the same
        // node :hover already named.
        active: if active { hover } else { None },
        focus_visible,
    }
}

/// The first difference between a fast view and a whole one, if any.
fn compare_views(fast: &DocumentView, whole: &DocumentView) -> Result<(), String> {
    // A partial layout's coordinates can differ from a whole build's in
    // the last bits (`view::same_but_rounding`); anything else is a
    // difference.
    // What the last-bits allowance let through is printed (compat round 9
    // 2단계 C1): "the same" and "the same but for rounding" read apart.
    let note = |what: &str, gap: Option<(f64, f64)>| {
        if let Some((gap, at)) = gap {
            eprintln!(
                "[mb-incremental] {what} the same but for the last bits: up to {gap} at {at}"
            );
        }
    };
    if fast.commands != whole.commands {
        match view::rounding_gap(&fast.commands, &whole.commands) {
            Ok(gap) => note("display list", gap),
            Err(at) => {
                return Err(format!(
                    "display list: {} commands against {}, first difference: {at}",
                    fast.commands.len(),
                    whole.commands.len(),
                ));
            }
        }
    }
    if (fast.document_height - whole.document_height).abs() > 0.001 {
        return Err(format!(
            "document height {} against {}",
            fast.document_height, whole.document_height
        ));
    }
    let links = |v: &DocumentView| {
        v.links
            .iter()
            .map(|l| (l.href.clone(), l.rect, l.clip, l.node))
            .collect::<Vec<_>>()
    };
    match view::rounding_gap(&links(fast), &links(whole)) {
        Ok(gap) => note("link targets", gap),
        Err(at) => {
            return Err(format!(
                "link targets: {} against {}: {at}",
                fast.links.len(),
                whole.links.len()
            ));
        }
    }
    Ok(())
}
