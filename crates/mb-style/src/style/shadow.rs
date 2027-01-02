//! Shadow trees in the cascade (compat round 6 4a).
//!
//! Each tree has its own style sheets: the document's (the pass's
//! `stylesheets`) and, per shadow root, the `<style>` elements inside it —
//! not `<link>`s and not `@import`s (an approximation: Lit and DSD pages
//! put their CSS in `<style>`), not nested shadow trees' and not template
//! contents'. The document sheet list never sees them (`sheet_list.rs`
//! walks from the document roots, and a shadow root is no node's child).
//!
//! An element matches rules from up to four kinds of tree scope
//! ([`match_scopes`]): its own tree's sheets; if it hosts a shadow root,
//! that root's sheets with the element featureless (only `:host` matches);
//! the sheets of each shadow tree whose slot it is assigned to, `::slotted`
//! rules only; and, for an element with a `part`, the sheets of the trees
//! outside its host, `::part` rules only (through `exportparts` further
//! out). The cascade then orders by context before layers (CSS Cascade 5
//! §6.1): a normal declaration from the outer tree wins, an `!important`
//! one from the inner tree.
//!
//! Identical shadow `<style>` texts are parsed once — a bounded per-thread
//! cache keyed by the root's texts, shared across passes — so a page with
//! a thousand instances of one component parses its CSS once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::css::{self, Stylesheet};
use crate::dom::{Document, NodeId, NodeType};

use super::Cascade;

/// One shadow root's sheets, parsed, with their layer ranks.
pub(crate) struct ParsedScope {
    pub sheets: Vec<Stylesheet>,
    pub layer_ranks: Vec<Vec<u32>>,
}

/// A shadow root's sheets for one pass: the parse plus its `@media`
/// results at the pass's viewport.
pub(crate) struct ShadowSheets {
    pub parsed: Rc<ParsedScope>,
    pub media: Vec<Vec<bool>>,
}

/// Which of a scope's selectors may match ([`match_scopes`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ScopeKind {
    /// Everything but `::slotted` / `::part` selectors.
    Normal,
    Slotted,
    Part,
}

/// One tree scope an element matches rules from.
pub(super) struct MatchScope {
    /// `None` = the document's sheets.
    pub sheets: Option<Rc<ShadowSheets>>,
    /// The `MatchingContext` shadow host: the host of the tree the sheets
    /// belong to (`:host`, `::slotted` and `::part` resolve against it).
    pub host: Option<NodeId>,
    /// Matching the host itself against its own shadow root's sheets.
    pub featureless: bool,
    pub kind: ScopeKind,
    /// Shadow-including depth of the sheets' tree: 0 for the document.
    pub depth: u32,
}

impl ScopeKind {
    pub(super) fn admits(
        self,
        selector: &selectors::parser::Selector<css::MiniBrowserSelectorImpl>,
    ) -> bool {
        match self {
            ScopeKind::Normal => !selector.is_slotted() && !selector.is_part(),
            ScopeKind::Slotted => selector.is_slotted(),
            ScopeKind::Part => selector.is_part(),
        }
    }
}

/// How many shadow trees deep `node_id`'s own tree is (0 = the document).
pub(super) fn own_tree_depth(document: &Document, node_id: NodeId) -> u32 {
    if !document.has_shadow_roots() {
        return 0;
    }
    tree_depth(document, document.containing_shadow_root(node_id))
}

/// How many shadow trees deep `root`'s tree is (0 for the document's).
fn tree_depth(document: &Document, tree_root: Option<NodeId>) -> u32 {
    let mut depth = 0;
    let mut root = tree_root;
    while let Some(r) = root {
        let Some(host) = document.shadow_host(r) else {
            break;
        };
        depth += 1;
        if depth as usize > crate::dom::MAX_DOM_DEPTH {
            break;
        }
        root = document.containing_shadow_root(host);
    }
    depth
}

/// The tree scopes `node_id` matches rules from, in context order (see the
/// module docs). On a page without shadow roots: the document's alone.
pub(super) fn match_scopes(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
) -> Vec<MatchScope> {
    let document_scope = |kind, depth| MatchScope {
        sheets: None,
        host: None,
        featureless: false,
        kind,
        depth,
    };
    if !document.has_shadow_roots() {
        return vec![document_scope(ScopeKind::Normal, 0)];
    }
    let mut scopes = Vec::new();
    let own_root = document.containing_shadow_root(node_id);
    let own_depth = tree_depth(document, own_root);
    // Its own tree.
    match own_root {
        None => scopes.push(document_scope(ScopeKind::Normal, 0)),
        Some(root) => {
            if let Some(sheets) = cascade.shadow_sheets(document, root) {
                scopes.push(MatchScope {
                    sheets: Some(sheets),
                    host: document.shadow_host(root),
                    featureless: false,
                    kind: ScopeKind::Normal,
                    depth: own_depth,
                });
            }
        }
    }
    // Its own shadow tree's `:host` rules.
    if let Some(shadow) = document.shadow_root(node_id)
        && let Some(sheets) = cascade.shadow_sheets(document, shadow.root)
    {
        scopes.push(MatchScope {
            sheets: Some(sheets),
            host: Some(node_id),
            featureless: true,
            kind: ScopeKind::Normal,
            depth: own_depth + 1,
        });
    }
    // `::slotted` from every slot it is (transitively) assigned to.
    let mut slot = document.assigned_slot(node_id);
    let mut hops = 0;
    while let Some(s) = slot {
        hops += 1;
        if hops > crate::dom::MAX_DOM_DEPTH {
            break;
        }
        if let Some(root) = document.containing_shadow_root(s)
            && let Some(sheets) = cascade.shadow_sheets(document, root)
        {
            scopes.push(MatchScope {
                sheets: Some(sheets),
                host: document.shadow_host(root),
                featureless: false,
                kind: ScopeKind::Slotted,
                depth: tree_depth(document, Some(root)),
            });
        }
        slot = document.assigned_slot(s);
    }
    // `::part` from the trees outside its host — past the first only
    // through hosts that export parts.
    let has_part = document
        .element_data(node_id)
        .is_some_and(|e| e.attributes.contains_key("part"));
    if has_part && let Some(mut root) = own_root {
        let mut depth = own_depth;
        let mut inner_host: Option<NodeId> = None;
        while let Some(host) = document.shadow_host(root) {
            // Past the host's own tree, a part shows only through the
            // inner host exporting it (`exportparts` forwards it as a part
            // of that host, one tree further out).
            if inner_host.is_some_and(|h| !exports_parts(document, h)) {
                break;
            }
            inner_host = Some(host);
            depth = depth.saturating_sub(1);
            let outer = document.containing_shadow_root(host);
            let sheets = outer.and_then(|r| cascade.shadow_sheets(document, r));
            if outer.is_none() || sheets.is_some() {
                scopes.push(MatchScope {
                    sheets,
                    host: outer.and_then(|r| document.shadow_host(r)),
                    featureless: false,
                    kind: ScopeKind::Part,
                    depth,
                });
            }
            match outer {
                Some(outer_root) => root = outer_root,
                None => break,
            }
        }
    }
    scopes
}

fn exports_parts(document: &Document, host: NodeId) -> bool {
    document
        .element_data(host)
        .is_some_and(|e| e.attributes.contains_key("exportparts"))
}

/// The CSS texts of `root`'s `<style>` elements in tree order (each
/// wrapped by its `media`), not entering nested shadow trees.
fn style_texts(document: &Document, root: NodeId) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = match document.get(root) {
        Some(node) => node.children.iter().rev().copied().collect(),
        None => return out,
    };
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        let NodeType::Element(element) = &node.node_type else {
            continue;
        };
        if element.tag_name.eq_ignore_ascii_case("style") {
            // As the document list does: the direct Text children.
            let mut text = String::new();
            for child in &node.children {
                if let Some(NodeType::Text(chunk)) = document.get(*child).map(|n| &n.node_type) {
                    text.push_str(chunk);
                }
            }
            if !text.trim().is_empty() {
                let media = element.attributes.get("media").map(String::as_str);
                out.push(css::media::scope_sheet(&text, media).into_owned());
            }
            continue;
        }
        stack.extend(node.children.iter().rev().copied());
    }
    out
}

/// Distinct shadow style texts kept parsed per thread; past this many the
/// cache starts over (a page churning through generated CSS can't grow it
/// without bound).
const PARSED_CAP: usize = 256;

thread_local! {
    static PARSED: RefCell<HashMap<Vec<String>, Rc<ParsedScope>>> =
        RefCell::new(HashMap::new());
}

#[cfg(test)]
thread_local! {
    static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many shadow scopes this thread has parsed (cache misses).
#[cfg(test)]
pub(super) fn parsed_count() -> usize {
    PARSES.with(std::cell::Cell::get)
}

fn parse_scope(texts: Vec<String>) -> Rc<ParsedScope> {
    if let Some(hit) = PARSED.with(|cache| cache.borrow().get(&texts).cloned()) {
        return hit;
    }
    #[cfg(test)]
    PARSES.with(|n| n.set(n.get() + 1));
    let sheets: Vec<Stylesheet> = texts
        .iter()
        .map(|text| css::parse(text).unwrap_or_default())
        .collect();
    let layer_ranks = css::layer::document_layer_ranks(&sheets);
    let parsed = Rc::new(ParsedScope {
        sheets,
        layer_ranks,
    });
    PARSED.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= PARSED_CAP {
            cache.clear();
        }
        cache.insert(texts, Rc::clone(&parsed));
    });
    parsed
}

/// Whether a sheet of some shadow tree matches on what a field holds
/// (`Selector::reads_control_value`).
pub fn shadow_sheets_read_control_value(document: &Document) -> bool {
    document.shadow_root_ids().any(|root| {
        let texts = style_texts(document, root);
        !texts.is_empty()
            && parse_scope(texts)
                .sheets
                .iter()
                .flat_map(|sheet| &sheet.rules)
                .any(|rule| rule.selectors.reads_control_value())
    })
}

impl Cascade<'_> {
    /// `root`'s sheets for this pass (`None` when it has no `<style>`),
    /// built once per pass and root.
    pub(super) fn shadow_sheets(
        &self,
        document: &Document,
        root: NodeId,
    ) -> Option<Rc<ShadowSheets>> {
        if let Some(known) = self.shadow_scopes.borrow().get(&root) {
            return known.clone();
        }
        let texts = style_texts(document, root);
        let sheets = (!texts.is_empty()).then(|| {
            let parsed = parse_scope(texts);
            let media = parsed
                .sheets
                .iter()
                .map(|sheet| css::media::evaluate_blocks(&sheet.media, self.media_context))
                .collect();
            Rc::new(ShadowSheets { parsed, media })
        });
        self.shadow_scopes.borrow_mut().insert(root, sheets.clone());
        sheets
    }

    /// A scope's sheets, `@media` results and layer ranks.
    pub(super) fn scope_sheets<'s>(
        &'s self,
        scope: &'s MatchScope,
    ) -> (&'s [Stylesheet], &'s [Vec<bool>], &'s [Vec<u32>]) {
        match &scope.sheets {
            None => (self.stylesheets, self.media, self.layer_ranks),
            Some(shadow) => (
                &shadow.parsed.sheets,
                &shadow.media,
                &shadow.parsed.layer_ranks,
            ),
        }
    }
}
