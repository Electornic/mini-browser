// Style sheets kept per `<link>` (compat round 5 step 3c —
// docs/compat-round5.md "3c").
//
// Linked CSS used to be joined into one `@media`-wrapped string at load
// time. Now every `<link rel=stylesheet>` keeps its own fetched text here,
// keyed by its node, and the external sheet is *composed* from the live
// tree whenever it changes: tree order, the link's current `media` (so
// `media=print` → `all` re-styles without a refetch — google's shape),
// skipped while it has `disabled` or stops being a stylesheet link or
// leaves the document. The document's own links are seeded at install
// from the navigation's pre-fetch (`JsRuntime::install_link_sheets`); links
// a page script connects (or whose `href` / `rel` it changes while
// connected) are fetched by the insertion wrapper (`insertion.rs`) and
// become active in a task, which fires `load` / `error`.
//
// Since 3c2 each active link is its own sheet in the document-order sheet
// list (`sheet_list.rs` — the view's `parsed_stylesheets` and
// `getComputedStyle`'s); the composed text here is what
// `BrowserState::stylesheet` keeps (the external CSS, for the compat
// probe). A sheet becoming active touches the document, so every
// revision-keyed cache sees it.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use super::insertion::Body;
use crate::async_runtime::Line;
use crate::dom::{Document, NodeId, NodeType};

/// Link fetches a page's scripts may start per document (compat round 5
/// 공통 규칙).
pub(crate) const MAX_DYNAMIC_LINKS: usize = 500;

/// One link's fetched sheet.
pub(crate) struct LinkSheet {
    /// The absolute URL it was fetched from (`link.sheet.href`).
    pub(crate) url: String,
    pub(crate) css: String,
    /// The generation it became active at (or was last rewritten) — the
    /// sheet list re-parses a link's sheet when this moves (3c2).
    pub(crate) serial: u64,
}

/// A dynamic link fetch waiting for its task.
pub(super) struct LinkTask {
    pub(super) node: NodeId,
    /// The `href` it is for.
    pub(super) href: String,
    pub(super) url: String,
    /// `None` = the fetch failed: `error`.
    pub(super) css: Body,
}

impl LinkTask {
    /// Whether its link still has the `href` it is for (it may have gone
    /// back to the one before, or have none now).
    pub(super) fn is_wanted(&self, document: &Document) -> bool {
        let attributes = document.element_data(self.node).map(|it| &it.attributes);
        attributes.is_some_and(|it| {
            is_stylesheet_rel(it.get("rel"))
                && it.get("href").is_some_and(|href| href.trim() == self.href)
        })
    }
}

#[derive(Default)]
pub(crate) struct LinkSheets {
    sheets: HashMap<u32, LinkSheet>,
    /// Bumped whenever `sheets` changes (part of the compose key).
    generation: u64,
    /// The document's own stylesheet links at install, tree order, and
    /// whether their sheet was fetched — their `load` / `error` fire once
    /// parsing ends.
    document_links: Vec<(u32, bool)>,
    tasks: VecDeque<LinkTask>,
    pub(super) line: Line,
    started: usize,
    cap_reported: bool,
    /// `<style>` sheets' CSSOM rule lists (compat round 7 2f —
    /// `cssom.rs`). Here because this is the per-document CSS state both
    /// style passes' sheet lists already read.
    pub(crate) cssom: super::cssom::CssomSheets,
}

pub(crate) type SharedLinkSheets = Rc<RefCell<LinkSheets>>;

/// What decides the composed text: the generation and every active
/// link's (node, `media`), tree order.
pub(crate) type ComposeKey = (u64, Vec<(u32, Option<String>)>);

impl LinkSheets {
    pub(crate) fn sheet(&self, node: NodeId) -> Option<&LinkSheet> {
        self.by_node(node.raw())
    }

    pub(crate) fn by_node(&self, node: u32) -> Option<&LinkSheet> {
        self.sheets.get(&node)
    }

    pub(crate) fn activate(&mut self, node: NodeId, url: String, css: String) {
        self.generation += 1;
        let serial = self.generation;
        self.sheets
            .insert(node.raw(), LinkSheet { url, css, serial });
    }

    /// Rewrite every active sheet's text (the compat probe's `:defined`
    /// what-if — `BrowserState::rewrite_link_sheets`).
    pub(crate) fn rewrite(&mut self, mut f: impl FnMut(&str) -> String) {
        self.generation += 1;
        let serial = self.generation;
        for sheet in self.sheets.values_mut() {
            sheet.css = f(&sheet.css);
            sheet.serial = serial;
        }
    }

    pub(crate) fn set_document_links(&mut self, links: Vec<(u32, bool)>) {
        self.document_links = links;
    }

    pub(crate) fn take_document_links(&mut self) -> Vec<(u32, bool)> {
        std::mem::take(&mut self.document_links)
    }

    /// A link has one fetch: a later one (its `href` changed) takes the place
    /// of the one before, whichever comes first.
    pub(super) fn push_task(&mut self, task: LinkTask) {
        self.tasks.retain(|before| before.node != task.node);
        self.tasks.push_back(task);
    }

    /// Forget the fetches their link no longer wants.
    pub(super) fn forget_unwanted(&mut self, document: &Document) {
        self.tasks.retain(|task| task.is_wanted(document));
    }

    /// The fetches so far, or, not to wait for any, those that are in.
    pub(super) fn take_tasks(&mut self, waits: bool) -> Vec<LinkTask> {
        let mut ready = Vec::new();
        for mut task in std::mem::take(&mut self.tasks) {
            if waits || task.css.arrived() {
                ready.push(task);
            } else {
                self.tasks.push_back(task);
            }
        }
        ready
    }

    pub(crate) fn has_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// Count one more page-started fetch; `Err(first)` once over the cap
    /// (`first` = this is the first refusal — report it once).
    pub(crate) fn start_fetch(&mut self) -> Result<(), bool> {
        if self.started >= MAX_DYNAMIC_LINKS {
            let first = !self.cap_reported;
            self.cap_reported = true;
            return Err(first);
        }
        self.started += 1;
        Ok(())
    }
}

/// `rel` names a style sheet — the same whole-value test the load-time
/// collector has always used (`resource::collect_stylesheet_links`).
pub(crate) fn is_stylesheet_rel(rel: Option<&String>) -> bool {
    rel.is_some_and(|value| value.eq_ignore_ascii_case("stylesheet"))
}

/// The connected stylesheet `<link>` elements, tree order.
pub(crate) fn stylesheet_links(document: &Document) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            if element.tag_name.eq_ignore_ascii_case("link")
                && is_stylesheet_rel(element.attributes.get("rel"))
            {
                out.push(id);
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    out
}

/// The key of the composed text for `document` now.
pub(crate) fn compose_key(document: &Document, sheets: &LinkSheets) -> ComposeKey {
    let mut active = Vec::new();
    for id in stylesheet_links(document) {
        if !sheets.sheets.contains_key(&id.raw()) {
            continue;
        }
        let Some(element) = document.element_data(id) else {
            continue;
        };
        if element.attributes.contains_key("disabled") {
            continue;
        }
        active.push((id.raw(), element.attributes.get("media").cloned()));
    }
    (sheets.generation, active)
}

/// The external sheet for `key`: each active link's CSS, wrapped in
/// `@media` by its `media` (`css::media::scope_sheet` — the same wrapping
/// the joined load-time string had), joined in tree order.
pub(crate) fn compose(key: &ComposeKey, sheets: &LinkSheets) -> String {
    let mut parts = Vec::with_capacity(key.1.len());
    for (node, media) in &key.1 {
        if let Some(sheet) = sheets.sheets.get(node) {
            parts.push(crate::css::media::scope_sheet(&sheet.css, media.as_deref()).into_owned());
        }
    }
    parts.join("\n")
}

/// `base` (the install-time sheet: a test's CSS, a text document's) then
/// the composed link sheets.
pub(crate) fn with_base(base: &str, links: &str) -> String {
    match (base.is_empty(), links.is_empty()) {
        (true, _) => links.to_string(),
        (false, true) => base.to_string(),
        (false, false) => format!("{base}\n{links}"),
    }
}
