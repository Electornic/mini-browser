use std::collections::BTreeMap;

mod change_log;
pub use change_log::Opaque;
mod controls;
mod iterators;
pub use iterators::Place;
mod shadow;
mod siblings;
pub use shadow::SlotMemo;

// Attributes live in a deterministic map so debug output and snapshot-like tests stay stable.
pub type AttrMap = BTreeMap<String, String>;

// Stable handle into a `Document` arena. NodeId is a thin u32 index — the
// `Document` owns all storage so cloning a NodeId is free and sending one to
// JS native code is safe (no lifetimes, no Rc traffic for the handle itself).
//
// Wrapped (rather than a bare integer) so the type system blocks accidental
// mixing with other indexed slot kinds (e.g. layout box indices) and so the
// debug printout names the role rather than just "u32".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u32);

impl NodeId {
    fn index(self) -> usize {
        self.0 as usize
    }

    /// Underlying slot number. Exposed for the JS bridge, which stores the
    /// raw u32 on Element wrapper objects so cross-method calls (e.g.
    /// `parent.appendChild(child)`) can recover the receiver's NodeId from
    /// any wrapper without a parallel handle table.
    pub fn raw(self) -> u32 {
        self.0
    }

    pub fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeType {
    Element(ElementData),
    Text(String),
    /// A comment (compat round 6 1a, D4): a real tree node — it shows in
    /// `childNodes`/`firstChild`/`nextSibling` and round-trips through
    /// `innerHTML` — that style, layout, painting, the agent's index, an
    /// element's `textContent`, `:empty`/`:nth-*` and `children` all skip.
    /// New passes over the tree must skip it too (match on `Element` /
    /// `Text`, never "not an element = text").
    Comment(String),
    /// A `DocumentFragment` (compat round 6 1b, D4 A): a parentless root
    /// that lives in the arena but never in [`Document::roots`] — so it is
    /// never styled, laid out or observed. Inserting one moves its children
    /// and leaves it empty ([`Document::insert_node`]). Also a `<template>`'s
    /// content ([`Document::template_content`]) and a host's shadow root
    /// ([`Document::shadow_root`]).
    DocumentFragment,
}

/// A host's shadow root (compat round 6 — minimal `attachShadow` in 1d,
/// rendered from 4a): a parentless fragment node, never in
/// [`Document::roots`]. The host renders its shadow tree, its light
/// children only through slots — the flat tree (`dom/shadow.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowRoot {
    pub root: NodeId,
    /// `mode: "open"` — `host.shadowRoot` hands it out.
    pub open: bool,
}

/// Why [`Document::attach_shadow`] refused (DOM `NotSupportedError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachShadowError {
    /// Not a live element, or one that can't host a shadow tree.
    NotAHost,
    /// The element already hosts one.
    AlreadyAHost,
}

impl std::fmt::Display for AttachShadowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            AttachShadowError::NotAHost => "This element does not support attachShadow",
            AttachShadowError::AlreadyAHost => {
                "Shadow root cannot be created on a host which already hosts a shadow tree."
            }
        })
    }
}

/// Elements DOM lets host a shadow root: the HTML list, plus valid custom
/// element names (HTML "valid custom element name").
pub fn can_host_shadow(tag_name: &str) -> bool {
    const HOSTS: [&str; 18] = [
        "article",
        "aside",
        "blockquote",
        "body",
        "div",
        "footer",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "main",
        "nav",
        "p",
        "section",
        "span",
    ];
    let name = tag_name.to_ascii_lowercase();
    HOSTS.contains(&name.as_str()) || is_valid_custom_element_name(&name)
}

/// HTML "valid custom element name", for lower-case names: starts with an
/// ASCII lower-case letter, has a hyphen, isn't a reserved SVG/MathML name.
fn is_valid_custom_element_name(name: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.contains('-')
        && !RESERVED.contains(&name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementData {
    pub tag_name: String,
    pub attributes: AttrMap,
    /// A script gave this `<input type=password>` another type
    /// ([`Self::is_secret`]). A copy of it has this too.
    pub was_password: bool,
}

impl ElementData {
    pub fn new(tag_name: impl Into<String>, attributes: AttrMap) -> Self {
        Self {
            tag_name: tag_name.into(),
            attributes,
            was_password: false,
        }
    }

    fn is_password(&self) -> bool {
        let is = |t: &String| t.trim().eq_ignore_ascii_case("password");
        self.tag_name == "input" && self.attributes.get("type").is_some_and(is)
    }

    /// What is in this field is a password: it is a password field, or was
    /// one before a "show password" button made it a plain one. The page
    /// shows the value then, and that is for the person's eyes alone.
    pub fn is_secret(&self) -> bool {
        self.was_password || self.is_password()
    }

    /// Call before a script changes or removes the attribute `name`.
    pub fn before_attribute(&mut self, name: &str) {
        if name == "type" && self.is_password() {
            self.was_password = true;
        }
    }
}

// One slot in the arena. Children are NodeIds rather than nested NodeData so
// the same physical storage backs every reference to a node — mutation in one
// place is visible everywhere without rewalking, and JS handles can stay valid
// across structural edits provided the underlying slot is still occupied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeData {
    pub node_type: NodeType,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// The deepest a node may sit in any tree — attached or detached — counting
/// the tree's root as 1. Every pass over the tree (style, layout, paint, the
/// agent's index) recurses per level, and a stack overflow is an **abort**:
/// `catch_unwind` can't save the session. Measured with nested `<div>`s,
/// the full pipeline plus the agent's observation overflowed at ~540 levels
/// in a debug build on an 8 MB stack (the browser's main thread) and ~980 in
/// release on a 2 MB thread (docs/compat-round3.md D1); 256 leaves ≥ 2×
/// headroom on both. Blink/WebKit's parser uses 512
/// (`kMaximumHTMLParserDOMTreeDepth`) and caps only the parser.
///
/// Two ways in, two behaviours: the HTML parser (documents, `innerHTML`)
/// **flattens** — content past the cap becomes siblings at the cap, like
/// Blink's parser (`html.rs`); the tree-mutation methods below **refuse**
/// with [`TreeError::TooDeep`] (the JS bridge throws), because silently
/// reparenting a node a script placed would break the script's own model
/// of the tree (`parentNode` not what it set), which frameworks rely on.
pub const MAX_DOM_DEPTH: usize = 256;

/// How deep a walk of the **flat tree** goes (compat round 6 4a): slots
/// can put a node deeper there than its DOM depth (a light child at depth
/// 3 slotted 250 levels down a shadow tree). Style, layout and the agent's
/// index stop descending past it — the rest is not rendered, as content
/// past the DOM cap is flattened.
pub const MAX_FLAT_DEPTH: usize = MAX_DOM_DEPTH + 32;

/// The most arena slots one document may use (compat round 6 D11) —
/// attached, detached, fragments and template contents alike. Counted as
/// slots, not live nodes: a NodeId is never reused, so freed slots still
/// take memory. The corpus's largest page uses a few thousand (round 6
/// step 0, `dom_nodes6`). The parser stops creating nodes at the cap (the
/// rest of the source is dropped); script entry points check
/// [`Document::node_room`] first and refuse (`mb-page` throws
/// `QuotaExceededError`).
pub const MAX_DOM_NODES: usize = 2_000_000;

/// Why a tree mutation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeError {
    /// A stale id, or the reference / old node isn't a child of the parent.
    NotAChild,
    /// The node is the parent or one of its ancestors (DOM
    /// `HierarchyRequestError`): inserting it would make a cycle, and every
    /// recursive pass would loop until the stack overflows.
    Cycle,
    /// The result would put some node deeper than [`MAX_DOM_DEPTH`].
    TooDeep,
    /// The parent is a Text or Comment node, which has no children (DOM
    /// `HierarchyRequestError`).
    NotAParent,
}

impl std::fmt::Display for TreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TreeError::NotAChild => "the reference node is not a child of this node",
            TreeError::Cycle => "HierarchyRequestError: the new child contains the parent",
            TreeError::TooDeep => "HierarchyRequestError: the tree would be nested too deep",
            TreeError::NotAParent => "HierarchyRequestError: this node cannot have children",
        })
    }
}

// Arena-backed DOM. `nodes` is indexed by NodeId; `Option<NodeData>` reserves
// a tombstone for nodes that get removed later, so a stale handle whose slot
// has been freed observably resolves to `None` instead of pointing at a
// recycled element.
//
// `roots` mirrors the original `Vec<Node>` shape returned by the parser — the
// document is free to expose multiple top-level siblings (some test inputs
// have two), and consumers that only care about the first element walk
// `roots()[0]`. A parsed page (source spelt `<html`) has exactly one root,
// the `<html>` element ([`Document::document_element`]); find `<body>` /
// `<head>` with [`Document::body`] / [`Document::head`], not by index.
//
// `revision` is a monotonically increasing counter bumped by every mutation
// that affects style/layout output (structural edits, text/attribute writes).
// The per-frame `BrowserState::cached_view` snapshots this number alongside
// the built `DocumentView`; a static page hits the cache because revision
// stays constant frame-over-frame, while any DOM mutation forces a rebuild.
// External callers that mutate via `element_data_mut` / `get_mut` (the
// keystroke path and the JS bridge attribute setters) call `touch()` after
// the write to keep the counter honest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    nodes: Vec<Option<NodeData>>,
    roots: Vec<NodeId>,
    revision: u64,
    tree_revision: u64,
    /// Popovers in the showing state (compat round 4 step 4a′) — the one
    /// source `:popover-open` and the UA closed-popover rule read. Not an
    /// attribute: HTML keeps it as element state. Written only through
    /// [`Self::set_popover_open`] (which bumps the revision).
    popover_open: std::collections::BTreeSet<NodeId>,
    /// The target element (HTML "indicated part" of the URL's fragment —
    /// `:target`, compat round 4 step 4b). Set by the browser on load, on
    /// a same-document fragment navigation and on traversal — never by
    /// `pushState`. Written only through [`Self::set_target`].
    target: Option<NodeId>,
    /// The document's default language for `:lang()` when no ancestor
    /// says (compat round 4 step 4c): the `<meta http-equiv=
    /// content-language>` pragma, else the HTTP `Content-Language` —
    /// each only when it is one tag. Set by the browser at install.
    default_language: Option<String>,
    /// `:lang()`'s per-element language, memoised per revision (4c — the
    /// ancestor walk was apple's style-time cost). Not document state:
    /// equal / cloned / defaulted as empty.
    language_memo: LanguageMemo,
    /// Where the last steps among siblings ended (`siblings.rs`).
    step_memo: siblings::StepMemo,
    /// `<template>` element → its content `DocumentFragment` (compat round
    /// 6 1b — `ElementData` has no room for it). Filled by the parser and
    /// lazily by [`Self::ensure_template_content`]; follows tombstoning and
    /// deep clones.
    template_contents: BTreeMap<NodeId, NodeId>,
    /// The other way round: content fragment → its `<template>`.
    template_hosts: BTreeMap<NodeId, NodeId>,
    /// Host → its shadow root, and root → host ([`Self::attach_shadow`]).
    /// Follow tombstoning; never cloned (DOM `clonable` defaults to false).
    shadow_roots: BTreeMap<NodeId, ShadowRoot>,
    shadow_hosts: BTreeMap<NodeId, NodeId>,
    /// Slot assignment, memoised per revision (`shadow.rs`, 4a).
    slot_memo: SlotMemo,
    /// Custom elements in the "custom" state — upgraded or constructed by
    /// their definition (compat round 6 4b, `:defined`). Written only
    /// through [`Self::set_custom_defined`] (which bumps the revision).
    custom_defined: std::collections::BTreeSet<NodeId>,
    /// `<select>`s a script left with nothing chosen (`selectedIndex = -1`),
    /// each with the options it had (`controls.rs`).
    none_chosen: Vec<(NodeId, Vec<NodeId>)>,
    /// A lower node cap than [`MAX_DOM_NODES`] for this document — tests
    /// reach the cap without two million nodes. `None` = the cap.
    node_limit: Option<usize>,
    /// Attribute values at the last [`Self::mark_changes`] (compat round 8
    /// 1b — `dom/change_log.rs`). Bookkeeping: equal / cloned as any.
    change_log: change_log::ChangeLog,
    /// Where scripts' `NodeIterator`s are (`dom/iterators.rs`).
    iterators: iterators::Iterators,
}

/// HTML "valid custom element name", simplified as the JS registry's
/// (`custom_elements_boot.js` `validName`): starts with a–z, has a `-`, no
/// ASCII upper case or excluded punctuation, not one of the reserved SVG /
/// MathML names.
pub fn is_custom_element_name(name: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    if !name.starts_with(|c: char| c.is_ascii_lowercase())
        || !name.contains('-')
        || RESERVED.contains(&name)
    {
        return false;
    }
    name.chars().all(|c| {
        let c = c as u32;
        !(c < 0x2D
            || c == 0x2F
            || (0x3A..=0x40).contains(&c)
            || (0x41..=0x5A).contains(&c)
            || (0x5B..=0x5E).contains(&c)
            || c == 0x60
            || ((0x7B..=0xB6).contains(&c) && c != 0xB7))
    })
}

/// Element → its language (lower-cased; `None` = unknown), valid for one
/// [`Document::revision`]. Interior mutability: matching only has `&Document`.
#[derive(Default)]
pub struct LanguageMemo(std::cell::RefCell<LanguageMap>);

/// (revision, element → language).
type LanguageMap = (
    u64,
    std::collections::HashMap<NodeId, Option<std::rc::Rc<str>>>,
);

impl Clone for LanguageMemo {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for LanguageMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for LanguageMemo {}

impl std::fmt::Debug for LanguageMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LanguageMemo")
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// The `<html>` element when it is a root — every parsed source that
    /// spelt `<html` or opens with a doctype (real pages; compat round 3
    /// step 1r, WPT reftest runner). `None` for fragment-style documents
    /// (test fixtures, canned error pages), whose top-level siblings are
    /// the roots.
    pub fn document_element(&self) -> Option<NodeId> {
        self.roots
            .iter()
            .copied()
            .find(|&id| self.is_element_named(id, "html"))
    }

    /// `document.body`: the document element's first `<body>` child, or —
    /// without a document element — a `<body>` root.
    pub fn body(&self) -> Option<NodeId> {
        self.wrapper_child("body")
    }

    /// `document.head`, the same way as [`Document::body`].
    pub fn head(&self) -> Option<NodeId> {
        self.wrapper_child("head")
    }

    fn wrapper_child(&self, tag: &str) -> Option<NodeId> {
        let candidates: &[NodeId] = match self.document_element() {
            Some(html) => &self.get(html)?.children,
            None => &self.roots,
        };
        candidates
            .iter()
            .copied()
            .find(|&id| self.is_element_named(id, tag))
    }

    fn is_element_named(&self, id: NodeId, tag: &str) -> bool {
        self.element_data(id)
            .is_some_and(|element| element.tag_name.eq_ignore_ascii_case(tag))
    }

    /// Monotonic mutation counter. The view cache compares this against the
    /// revision the cached view was built at; a mismatch means the document
    /// changed and the cache must be rebuilt.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Manually bump the revision. Internal mutating methods call this on
    /// their own; external callers that go through `element_data_mut` or
    /// `get_mut` to write attributes / children must call this themselves
    /// after the write so the cache invariant survives.
    #[track_caller]
    pub fn touch(&mut self) {
        // A change the attribute log can't undo (compat round 8 1b) — and
        // where it came from (round 9 1a: hani's scroll frames ran whole
        // with only same-value writes in sight).
        self.change_log.opaque(std::panic::Location::caller());
        self.revision = self.revision.wrapping_add(1);
    }

    /// The language `:lang()` falls back to (see the field).
    pub fn default_language(&self) -> Option<&str> {
        self.default_language.as_deref()
    }

    /// The language of element `id` for `:lang()` (lower-cased; `None` =
    /// unknown): the nearest `xml:lang`, then `lang` (self or ancestor —
    /// `lang=""` is unknown and stops the walk), else
    /// [`Self::default_language`]. Memoised until the next revision.
    pub fn language_of(&self, id: NodeId) -> Option<std::rc::Rc<str>> {
        let mut memo = self.language_memo.0.borrow_mut();
        if memo.0 != self.revision {
            memo.0 = self.revision;
            memo.1.clear();
        }
        let mut path = Vec::new();
        let mut cur = Some(id);
        let mut found: Option<Option<std::rc::Rc<str>>> = None;
        while let Some(at) = cur {
            if let Some(known) = memo.1.get(&at) {
                found = Some(known.clone());
                break;
            }
            path.push(at);
            if let Some(NodeType::Element(elem)) = self.get(at).map(|n| &n.node_type)
                && let Some(lang) = elem
                    .attributes
                    .get("xml:lang")
                    .or(elem.attributes.get("lang"))
            {
                let lang = lang.trim().to_ascii_lowercase();
                found = Some((!lang.is_empty()).then(|| std::rc::Rc::from(lang)));
                break;
            }
            // Across a shadow boundary too: a shadow tree inherits its
            // host's language (HTML "language", 4a).
            cur = self.shadow_including_parent(at);
        }
        let language = found.unwrap_or_else(|| {
            self.default_language
                .as_deref()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| !l.is_empty())
                .map(std::rc::Rc::from)
        });
        for at in path {
            memo.1.insert(at, language.clone());
        }
        language
    }

    #[track_caller]
    pub fn set_default_language(&mut self, language: Option<String>) {
        if self.default_language != language {
            self.default_language = language;
            self.touch();
        }
    }

    /// The element `:target` matches.
    pub fn target(&self) -> Option<NodeId> {
        self.target
    }

    /// Point `:target` at `id` (or nothing); bumps the revision when it
    /// changes (a state pseudo-class). Returns whether it changed.
    pub fn set_target(&mut self, id: Option<NodeId>) -> bool {
        if self.target == id {
            return false;
        }
        let before = std::mem::replace(&mut self.target, id);
        self.touch_target(before);
        true
    }

    /// Whether `id` is a popover in the showing state (`:popover-open`).
    pub fn is_popover_open(&self, id: NodeId) -> bool {
        self.popover_open.contains(&id)
    }

    /// Show or hide the popover `id`; bumps the revision when the state
    /// changes (a state pseudo-class — AGENTS.md "상태 의사 클래스").
    /// Returns whether it changed.
    #[track_caller]
    pub fn set_popover_open(&mut self, id: NodeId, open: bool) -> bool {
        let changed = if open {
            self.popover_open.insert(id)
        } else {
            self.popover_open.remove(&id)
        };
        if changed {
            self.touch();
        }
        changed
    }

    /// Record that the custom element `id` reached the "custom" state
    /// (HTML custom element state — the JS registry upgraded or
    /// constructed it). Bumps the revision the first time (`:defined`
    /// flips).
    #[track_caller]
    pub fn set_custom_defined(&mut self, id: NodeId) {
        if self.custom_defined.insert(id) {
            self.touch();
        }
    }

    /// HTML `:defined`: the element's custom element state is
    /// "uncustomized" (its name can't be a custom element's) or "custom"
    /// ([`Self::set_custom_defined`]). An element with a valid custom
    /// element name stays undefined until its definition upgrades it.
    pub fn is_defined(&self, id: NodeId) -> bool {
        let Some(element) = self.element_data(id) else {
            return true;
        };
        !is_custom_element_name(&element.tag_name) || self.custom_defined.contains(&id)
    }

    /// Like [`Self::revision`], but bumped only when the tree's shape changes
    /// (a node attached, detached or tombstoned) — not by attribute or text
    /// writes. Live `getElementsByTagName` collections (compat round 4 2a)
    /// key their cache on it, so a loop that sets attributes on every item
    /// of a `*` collection doesn't re-walk the tree per item.
    pub fn tree_revision(&self) -> u64 {
        self.tree_revision
    }

    #[track_caller]
    fn reshape(&mut self) {
        self.tree_revision = self.tree_revision.wrapping_add(1);
        self.touch();
    }

    /// [`Self::reshape`], for a change in the children of `parent`.
    #[track_caller]
    fn reshape_in(&mut self, parent: NodeId) {
        self.reshape();
        self.recheck_none_chosen(parent);
    }

    /// The change log's opacity, to put back after a change that touches
    /// none of `ids` in the rendered tree — a subtree built or taken apart
    /// before it is attached, a parse into fresh nodes (compat round 9 1a:
    /// hani builds markup apart on every scroll frame). `None` when one of
    /// them is rendered. The revisions still move.
    fn opacity_apart(&self, ids: &[NodeId]) -> Option<(bool, Option<Opaque>)> {
        // Already opaque: a touch changes nothing to put back.
        if self.change_log.is_opaque() {
            return None;
        }
        (!ids.iter().any(|&id| self.is_connected(id))).then(|| self.change_log.opacity())
    }

    fn settle_apart(&mut self, saved: Option<(bool, Option<Opaque>)>) {
        if let Some(saved) = saved {
            self.change_log.restore_opacity(saved);
        }
    }

    /// How many more nodes fit under [`MAX_DOM_NODES`] (or this
    /// document's lower limit).
    pub fn node_room(&self) -> usize {
        let limit = self
            .node_limit
            .map_or(MAX_DOM_NODES, |l| l.min(MAX_DOM_NODES));
        limit.saturating_sub(self.nodes.len())
    }

    /// Lower this document's node cap to `limit` slots (never above
    /// [`MAX_DOM_NODES`]) — for tests of the cap.
    pub fn set_node_limit(&mut self, limit: usize) {
        self.node_limit = Some(limit);
    }

    /// The nodes [`Self::clone_node`] would make for `id` — the subtree
    /// with template contents when `deep`, else 1 (0 for a stale id).
    /// Stops counting past `limit`.
    pub fn clone_size(&self, id: NodeId, deep: bool, limit: usize) -> usize {
        if self.get(id).is_none() {
            return 0;
        }
        if !deep {
            return 1;
        }
        let (mut count, mut stack) = (0, vec![id]);
        while let Some(at) = stack.pop() {
            count += 1;
            if count > limit {
                break;
            }
            if let Some(node) = self.get(at) {
                stack.extend(node.children.iter().copied());
            }
            if let Some(content) = self.template_content(at) {
                stack.push(content);
            }
        }
        count
    }

    /// Nodes not tombstoned. Walks the arena — for diagnostics, not hot paths.
    pub fn live_node_count(&self) -> usize {
        self.nodes.iter().filter(|slot| slot.is_some()).count()
    }

    /// Arena slots handed out so far (live or tombstoned). Ids are given
    /// out in order and never reused within a document, so the slots past
    /// an earlier count are exactly the nodes made since (`js/images.rs`
    /// finds new `<img>` elements this way).
    pub fn slot_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn get(&self, id: NodeId) -> Option<&NodeData> {
        self.nodes.get(id.index())?.as_ref()
    }

    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut NodeData> {
        self.nodes.get_mut(id.index())?.as_mut()
    }

    // Internal allocator. Builders below funnel through here so every newly
    // produced NodeId points at a fully-initialised slot.
    fn alloc(&mut self, data: NodeData) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Some(data));
        id
    }

    pub fn create_element(&mut self, tag_name: impl Into<String>, attributes: AttrMap) -> NodeId {
        self.alloc(NodeData {
            node_type: NodeType::Element(ElementData::new(tag_name, attributes)),
            parent: None,
            children: Vec::new(),
        })
    }

    pub fn create_text(&mut self, text: impl Into<String>) -> NodeId {
        self.alloc(NodeData {
            node_type: NodeType::Text(text.into()),
            parent: None,
            children: Vec::new(),
        })
    }

    pub fn create_fragment(&mut self) -> NodeId {
        self.alloc(NodeData {
            node_type: NodeType::DocumentFragment,
            parent: None,
            children: Vec::new(),
        })
    }

    pub fn create_comment(&mut self, data: impl Into<String>) -> NodeId {
        self.alloc(NodeData {
            node_type: NodeType::Comment(data.into()),
            parent: None,
            children: Vec::new(),
        })
    }

    /// Make `child` a top-level node of the document.
    #[track_caller]
    pub fn append_root(&mut self, child: NodeId) {
        self.roots.push(child);
        self.reshape();
    }

    /// Make the detached `child` a top-level node right after the
    /// top-level `after` (at the end when `after` isn't one) — what a
    /// top-level script of a snippet document writes (`document.write`).
    #[track_caller]
    pub fn insert_root_after(&mut self, after: NodeId, child: NodeId) {
        let at = self
            .roots
            .iter()
            .position(|r| *r == after)
            .map_or(self.roots.len(), |i| i + 1);
        self.roots.insert(at, child);
        self.reshape();
    }

    /// Wire `child` into `parent`'s children list and set the back-pointer.
    /// `child` must be detached (callers moving a node `detach` it first).
    /// Refused — nothing changes — when `child` is `parent` or one of its
    /// ancestors, or when `child`'s subtree would end up deeper than
    /// [`MAX_DOM_DEPTH`]. Panics on bogus ids — callers should only pass
    /// NodeIds the same arena just produced.
    #[track_caller]
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), TreeError> {
        self.check_insert(parent, child)?;
        self.attach_unchecked(parent, child);
        Ok(())
    }

    /// `append_child` without the cycle / depth check, for builders that
    /// guarantee both themselves: the HTML parser (fresh nodes, its own
    /// flattening at the cap) and `clone_node` (a copy is no taller than
    /// its source).
    #[track_caller]
    pub(crate) fn attach_unchecked(&mut self, parent: NodeId, child: NodeId) {
        let child_slot = self
            .get_mut(child)
            .expect("append_child: child id missing from arena");
        child_slot.parent = Some(parent);
        let apart = self.opacity_apart(&[parent]);
        let parent_slot = self
            .get_mut(parent)
            .expect("append_child: parent id missing from arena");
        parent_slot.children.push(child);
        self.reshape_in(parent);
        self.settle_apart(apart);
    }

    /// The parent, or from a shadow root or a `<template>`'s content its
    /// host (DOM "host-including" ancestry).
    fn host_including_parent(&self, id: NodeId) -> Option<NodeId> {
        self.shadow_including_parent(id)
            .or_else(|| self.template_hosts.get(&id).copied())
    }

    /// The depth of `id` in its tree (attached or detached): 1 for a root.
    /// Walks up — at most [`MAX_DOM_DEPTH`] steps while the cap holds —
    /// through a shadow root or a `<template>`'s content to its host too:
    /// what walks a tree down goes into those.
    pub fn depth(&self, id: NodeId) -> usize {
        let mut depth = 1;
        let mut current = self.host_including_parent(id);
        while let Some(node) = current {
            depth += 1;
            if depth > self.nodes.len() {
                break; // a cycle; can't happen through the checked methods
            }
            current = self.host_including_parent(node);
        }
        depth
    }

    /// The topmost ancestor of `id` (itself when parentless); `None` for a
    /// stale id.
    pub fn tree_root(&self, id: NodeId) -> Option<NodeId> {
        self.get(id)?;
        let mut root = id;
        let mut steps = 0;
        while let Some(up) = self.get(root).and_then(|n| n.parent) {
            steps += 1;
            if steps > self.nodes.len() {
                break; // a cycle; can't happen through the checked methods
            }
            root = up;
        }
        Some(root)
    }

    /// Whether `child` may become a child of `parent`: not a cycle, and
    /// `depth(parent) + height(child) <= MAX_DOM_DEPTH` — both counted
    /// from a shadow root or a `<template>`'s content on to its host, one
    /// level up. Moving a subtree moves every descendant, so the subtree's height counts, not just the
    /// node. Cost: the walk up from `parent` (≤ the cap) plus a walk of
    /// `child`'s subtree, cut off as soon as it is too tall — O(1) for the
    /// common leaf / new node.
    pub fn check_insert(&self, parent: NodeId, child: NodeId) -> Result<(), TreeError> {
        if self.get(parent).is_none() || self.get(child).is_none() {
            return Err(TreeError::NotAChild);
        }
        if !self.can_have_children(parent) {
            return Err(TreeError::NotAParent);
        }
        let mut parent_depth = 0;
        let mut current = Some(parent);
        while let Some(node) = current {
            if node == child {
                return Err(TreeError::Cycle);
            }
            parent_depth += 1;
            if parent_depth > self.nodes.len() {
                return Err(TreeError::Cycle);
            }
            current = self.host_including_parent(node);
        }
        // Room left below `parent`: `child` sits at parent_depth + 1.
        let room = MAX_DOM_DEPTH.saturating_sub(parent_depth);
        if self.subtree_taller_than(child, room) {
            return Err(TreeError::TooDeep);
        }
        Ok(())
    }

    /// Whether `id`'s subtree has more than `levels` levels (`id` alone is
    /// one) — shadow trees of hosts in it included — iteratively, stopping
    /// at the first node past the limit.
    fn subtree_taller_than(&self, id: NodeId, levels: usize) -> bool {
        let mut stack = vec![(id, 1usize)];
        while let Some((node, level)) = stack.pop() {
            if level > levels {
                return true;
            }
            if let Some(data) = self.get(node) {
                stack.extend(data.children.iter().map(|c| (*c, level + 1)));
            }
            // A host's shadow tree hangs one level below it (4a), and so does a
            // `<template>`'s content. (An empty one holds nothing that is too
            // deep.)
            if let Some(shadow) = self.shadow_roots.get(&node) {
                stack.push((shadow.root, level + 1));
            }
            let content = self.template_content(node);
            if let Some(content) = content.and_then(|content| self.get(content)) {
                stack.extend(content.children.iter().map(|c| (*c, level + 2)));
            }
        }
        false
    }

    pub fn element_data(&self, id: NodeId) -> Option<&ElementData> {
        match &self.get(id)?.node_type {
            NodeType::Element(e) => Some(e),
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
        }
    }

    /// Every element there is, in no order of the page's: detached ones and
    /// those in shadow roots too.
    pub fn elements(&self) -> impl Iterator<Item = &ElementData> {
        let nodes = self.nodes.iter().flatten();
        nodes.filter_map(|node| match &node.node_type {
            NodeType::Element(element) => Some(element),
            _ => None,
        })
    }

    pub fn element_data_mut(&mut self, id: NodeId) -> Option<&mut ElementData> {
        match &mut self.get_mut(id)?.node_type {
            NodeType::Element(e) => Some(e),
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
        }
    }

    /// A Text node's data (`None` for elements and comments).
    pub fn text(&self, id: NodeId) -> Option<&str> {
        match &self.get(id)?.node_type {
            NodeType::Text(s) => Some(s.as_str()),
            NodeType::Element(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
        }
    }

    /// A Text or Comment node's data — DOM `CharacterData.data`.
    pub fn character_data(&self, id: NodeId) -> Option<&str> {
        match &self.get(id)?.node_type {
            NodeType::Text(s) | NodeType::Comment(s) => Some(s.as_str()),
            NodeType::Element(_) | NodeType::DocumentFragment => None,
        }
    }

    pub fn is_fragment(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|n| &n.node_type),
            Some(NodeType::DocumentFragment)
        )
    }

    /// Whether `id` may have children: an element or a fragment.
    fn can_have_children(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|n| &n.node_type),
            Some(NodeType::Element(_) | NodeType::DocumentFragment)
        )
    }

    /// HTML "disabled" of a form control: its own attribute, an `<option>`'s
    /// `<optgroup disabled>`, or a `<fieldset disabled>` around the control —
    /// except in that one's first `<legend>` (the checkbox there is what
    /// turns the rest on). `false` for anything that is no control.
    pub fn is_disabled(&self, id: NodeId) -> bool {
        let tag_is = |id: NodeId, tags: &[&str]| {
            self.element_data(id)
                .is_some_and(|e| tags.iter().any(|tag| e.tag_name.eq_ignore_ascii_case(tag)))
        };
        let marked = |id: NodeId| {
            self.element_data(id)
                .is_some_and(|e| e.attributes.contains_key("disabled"))
        };
        let parent = |id: NodeId| self.get(id).and_then(|node| node.parent);
        if tag_is(id, &["option", "optgroup"]) {
            let group = parent(id).filter(|&p| tag_is(id, &["option"]) && tag_is(p, &["optgroup"]));
            return marked(id) || group.is_some_and(marked);
        }
        if !tag_is(id, &["button", "input", "select", "textarea", "fieldset"]) {
            return false;
        }
        if marked(id) {
            return true;
        }
        let mut child = id;
        while let Some(around) = parent(child) {
            if tag_is(around, &["fieldset"]) && marked(around) {
                // (Looked for only from a legend: a fieldset may have
                // thousands of controls.)
                let is_first = |legend: NodeId| {
                    let children = self.get(around).map_or(&[][..], |node| &node.children);
                    children.iter().find(|&&c| tag_is(c, &["legend"])) == Some(&legend)
                };
                if !tag_is(child, &["legend"]) || !is_first(child) {
                    return true;
                }
            }
            child = around;
        }
        false
    }

    /// A `<template>`'s content fragment, if it has one yet.
    /// `id` is some `<template>`'s content fragment (its nodes are inert —
    /// `js/images.rs` loads no image in one).
    pub fn is_template_content(&self, id: NodeId) -> bool {
        self.template_hosts.contains_key(&id)
    }

    pub fn template_content(&self, template: NodeId) -> Option<NodeId> {
        self.template_contents.get(&template).copied()
    }

    /// A `<template>` element's content fragment, made on first ask (a
    /// `createElement('template')` has none until then). `None` when `id`
    /// isn't a live `<template>` element.
    pub fn ensure_template_content(&mut self, id: NodeId) -> Option<NodeId> {
        if !self.is_element_named(id, "template") {
            return None;
        }
        if let Some(content) = self.template_content(id) {
            return Some(content);
        }
        let content = self.create_fragment();
        self.set_template_content(id, content);
        Some(content)
    }

    /// Make `content` (a fragment) `template`'s content — the parser.
    pub fn set_template_content(&mut self, template: NodeId, content: NodeId) {
        self.template_contents.insert(template, content);
        self.template_hosts.insert(content, template);
    }

    /// DOM `attachShadow`: give `host` a new, empty shadow root. From then
    /// on the host renders the shadow tree (the flat tree — `shadow.rs`).
    #[track_caller]
    pub fn attach_shadow(&mut self, host: NodeId, open: bool) -> Result<NodeId, AttachShadowError> {
        let hostable = self
            .element_data(host)
            .is_some_and(|element| can_host_shadow(&element.tag_name));
        if !hostable {
            return Err(AttachShadowError::NotAHost);
        }
        if self.shadow_roots.contains_key(&host) {
            return Err(AttachShadowError::AlreadyAHost);
        }
        let root = self.create_fragment();
        self.shadow_roots.insert(host, ShadowRoot { root, open });
        self.shadow_hosts.insert(root, host);
        // The host now renders its (empty) shadow tree instead of its
        // light children (4a).
        self.reshape();
        Ok(root)
    }

    /// `host`'s shadow root, open or closed.
    pub fn shadow_root(&self, host: NodeId) -> Option<ShadowRoot> {
        self.shadow_roots.get(&host).copied()
    }

    /// The host of shadow root `root`.
    pub fn shadow_host(&self, root: NodeId) -> Option<NodeId> {
        self.shadow_hosts.get(&root).copied()
    }

    pub fn is_comment(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|n| &n.node_type),
            Some(NodeType::Comment(_))
        )
    }

    /// Unhook `id` from its current location — either a parent's children list
    /// or the root list. Used as a precondition by `appendChild`-style moves
    /// so the same node can be reparented without ending up in two places.
    /// No-op for an already-detached node and for a stale handle.
    #[track_caller]
    pub fn detach(&mut self, id: NodeId) {
        let apart = self.opacity_apart(&[id]);
        self.detach_inner(id);
        self.settle_apart(apart);
    }

    #[track_caller]
    fn detach_inner(&mut self, id: NodeId) {
        self.leaves(id);
        let parent = self.get(id).and_then(|n| n.parent);
        match parent {
            Some(p) => {
                if let Some(parent_node) = self.get_mut(p) {
                    parent_node.children.retain(|c| *c != id);
                }
                if let Some(child) = self.get_mut(id) {
                    child.parent = None;
                }
                self.reshape_in(p);
            }
            None => {
                let len_before = self.roots.len();
                self.roots.retain(|r| *r != id);
                if self.roots.len() != len_before {
                    self.reshape();
                }
            }
        }
    }

    /// Remove `child` from `parent`'s children list iff it is actually a
    /// direct child. Returns `true` when the unhook happens; callers handle
    /// stale handles / wrong-parent calls by inspecting the bool.
    #[track_caller]
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let belongs = self
            .get(parent)
            .is_some_and(|p| p.children.contains(&child));
        if !belongs {
            return false;
        }
        self.leaves(child);
        let apart = self.opacity_apart(&[parent]);
        if let Some(parent_node) = self.get_mut(parent) {
            parent_node.children.retain(|c| *c != child);
        }
        if let Some(child_node) = self.get_mut(child) {
            child_node.parent = None;
        }
        self.reshape_in(parent);
        self.settle_apart(apart);
        true
    }

    /// Tombstone `id` and every descendant — slots become `None`, so any
    /// outstanding NodeId handles to the freed nodes will resolve to `None`
    /// on the next `get`. Children are cleared first so the post-condition
    /// is "the entire subtree rooted at `id` is unreachable from the arena".
    #[track_caller]
    pub fn tombstone_subtree(&mut self, id: NodeId) {
        let children: Vec<NodeId> = match self.get(id) {
            Some(node) => node.children.clone(),
            None => return,
        };
        for child in children {
            self.tombstone_subtree(child);
        }
        if let Some(template) = self.template_hosts.remove(&id) {
            self.template_contents.remove(&template);
        }
        if let Some(content) = self.template_contents.remove(&id) {
            self.tombstone_subtree(content);
        }
        self.custom_defined.remove(&id);
        if let Some(host) = self.shadow_hosts.remove(&id) {
            self.shadow_roots.remove(&host);
        }
        if let Some(shadow) = self.shadow_roots.remove(&id) {
            self.shadow_hosts.remove(&shadow.root);
            self.tombstone_subtree(shadow.root);
        }
        let apart = self.opacity_apart(&[id]);
        if let Some(slot) = self.nodes.get_mut(id.index()) {
            *slot = None;
            self.reshape();
        }
        self.settle_apart(apart);
    }

    /// Detach every child of `id` and replace them with a single text node
    /// carrying `text`, or with nothing for no text — the DOM `textContent =`
    /// setter. The old children
    /// stay alive, detached (compat round 4 2a-keep: jQuery collects
    /// `childNodes`, clears the holder this way, then inserts the nodes).
    ///
    /// Refused with [`TreeError::TooDeep`] — nothing changes — when `id`
    /// already sits at [`MAX_DOM_DEPTH`] (its new text child would be past
    /// it); `NotAChild` for a stale id.
    #[track_caller]
    pub fn replace_with_text(&mut self, id: NodeId, text: String) -> Result<(), TreeError> {
        let kids: Vec<NodeId> = match self.get(id) {
            Some(node) => node.children.clone(),
            None => return Err(TreeError::NotAChild),
        };
        // (No text is no node: jQuery takes the first child of what it
        // emptied so for the element it made.)
        if text.is_empty() && kids.is_empty() {
            return Ok(());
        }
        if !text.is_empty() && self.depth(id) >= MAX_DOM_DEPTH {
            return Err(TreeError::TooDeep);
        }
        self.children_leave(id);
        if let Some(node) = self.get_mut(id) {
            node.children.clear();
        }
        for child in kids {
            if let Some(node) = self.get_mut(child) {
                node.parent = None;
            }
        }
        self.reshape_in(id);
        if !text.is_empty() {
            let text_id = self.create_text(text);
            self.attach_unchecked(id, text_id);
        }
        Ok(())
    }

    /// Replace a Text or Comment node's data in place (`CharacterData`).
    /// Returns `false` for stale ids or when `id` points at an Element —
    /// the JS bridge uses the bool to distinguish "do nothing" from "throw".
    #[track_caller]
    pub fn set_text(&mut self, id: NodeId, text: String) -> bool {
        match self.get_mut(id).map(|n| &mut n.node_type) {
            Some(NodeType::Text(s) | NodeType::Comment(s)) => {
                // An equal value keeps the revision (compat round 8 1a).
                if *s != text {
                    *s = text;
                    let apart = self.opacity_apart(&[id]);
                    self.touch();
                    self.settle_apart(apart);
                }
                true
            }
            _ => false,
        }
    }

    /// Insert `new_child` directly before `ref_child` in `parent`'s children
    /// list. `NotAChild` when any id is stale or `ref_child` isn't a direct
    /// child of `parent`; `Cycle` / `TooDeep` as for [`Self::append_child`].
    /// `new_child` is detached from its current location first, so the same
    /// node can be moved (including reordered among existing siblings)
    /// without ending up in two places. Nothing changes on an error.
    #[track_caller]
    pub fn insert_before(
        &mut self,
        parent: NodeId,
        new_child: NodeId,
        ref_child: NodeId,
    ) -> Result<(), TreeError> {
        let belongs = self
            .get(parent)
            .is_some_and(|p| p.children.contains(&ref_child));
        if !belongs || self.get(new_child).is_none() {
            return Err(TreeError::NotAChild);
        }
        if new_child == ref_child {
            return Ok(()); // already in place (DOM: inserting before itself is a no-op move)
        }
        self.check_insert(parent, new_child)?;
        // Detach first; this can shift `ref_child`'s index when `new_child`
        // was already a sibling, so recompute the position afterwards.
        self.detach(new_child);
        let pos = self
            .get(parent)
            .and_then(|p| p.children.iter().position(|c| *c == ref_child))
            .expect("ref_child still present after detaching new_child");
        if let Some(child) = self.get_mut(new_child) {
            child.parent = Some(parent);
        }
        if let Some(p) = self.get_mut(parent) {
            p.children.insert(pos, new_child);
        }
        self.reshape_in(parent);
        Ok(())
    }

    /// DOM "pre-insert": put `node` into `parent` before `before` (`None` =
    /// append), moving it from wherever it is. A fragment moves its
    /// children instead, in order, and ends up empty. Nothing changes on an
    /// error: `NotAChild` (stale ids, `before` not a child of `parent`),
    /// `NotAParent`, `Cycle`, `TooDeep` — checked for every moved node first.
    #[track_caller]
    pub fn insert_node(
        &mut self,
        parent: NodeId,
        node: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), TreeError> {
        if let Some(before) = before
            && !self
                .get(parent)
                .is_some_and(|p| p.children.contains(&before))
        {
            return Err(TreeError::NotAChild);
        }
        let moved = self.nodes_to_move(parent, node)?;
        if before.is_some_and(|b| moved.contains(&b)) {
            return Ok(()); // inserting a node before itself — a no-op move
        }
        // An empty fragment inserts nothing: no revision, so the views and
        // the change log stand (compat round 9 1a — hani appends one on
        // every scroll frame, and each threw the whole style pass away).
        if moved.is_empty() {
            return Ok(());
        }
        // Nothing the document renders moves when neither the place nor a
        // node comes from or goes into it — a subtree built apart before
        // it is attached (compat round 9 1a: hani's scroll frames each
        // insert into one, and the change log went opaque every frame).
        // The revisions still move (live collections can be rooted there);
        // the log stays as it was.
        let rendered = self.is_connected(parent) || moved.iter().any(|&id| self.is_connected(id));
        let log = if rendered {
            None
        } else {
            self.opacity_apart(&[parent])
        };
        let first = (!self.change_log.is_opaque() && rendered).then(|| {
            let name = |id: NodeId| match self.get(id).map(|n| &n.node_type) {
                Some(NodeType::Element(e)) => e.tag_name.to_ascii_lowercase(),
                Some(NodeType::Text(_)) => "#text".to_string(),
                _ => "#node".to_string(),
            };
            (name(moved[0]), moved.len(), name(parent))
        });
        for id in moved {
            self.detach(id);
            let pos = before.and_then(|b| {
                self.get(parent)
                    .and_then(|p| p.children.iter().position(|c| *c == b))
            });
            if let Some(child) = self.get_mut(id) {
                child.parent = Some(parent);
            }
            if let Some(p) = self.get_mut(parent) {
                match pos {
                    Some(pos) => p.children.insert(pos, id),
                    None => p.children.push(id),
                }
            }
        }
        self.reshape_in(parent);
        if log.is_some() {
            self.settle_apart(log);
        } else if let Some((node, count, parent)) = first {
            self.change_log
                .name_insert(std::panic::Location::caller(), node, count, parent);
        }
        Ok(())
    }

    /// The nodes inserting `node` under `parent` moves — `node`, or a
    /// fragment's children — each checked with [`Self::check_insert`].
    fn nodes_to_move(&self, parent: NodeId, node: NodeId) -> Result<Vec<NodeId>, TreeError> {
        // The fragment itself first: `parent` inside it is a cycle.
        self.check_insert(parent, node).or_else(|err| match err {
            // A fragment's own height counts one level its children
            // don't take — they are checked one by one below.
            TreeError::TooDeep if self.is_fragment(node) => Ok(()),
            err => Err(err),
        })?;
        if !self.is_fragment(node) {
            return Ok(vec![node]);
        }
        let kids = self
            .get(node)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for &kid in &kids {
            self.check_insert(parent, kid)?;
        }
        Ok(kids)
    }

    /// Replace `old_child` with `new_child` in `parent`'s children list.
    /// On success `old_child` is detached and stays alive (2a-keep);
    /// `new_child` is detached from its current location first. `NotAChild` for stale ids
    /// or when `old_child` isn't a direct child of `parent`; `Cycle` /
    /// `TooDeep` as for [`Self::append_child`]. Nothing changes on an error.
    #[track_caller]
    pub fn replace_child(
        &mut self,
        parent: NodeId,
        new_child: NodeId,
        old_child: NodeId,
    ) -> Result<(), TreeError> {
        let belongs = self
            .get(parent)
            .is_some_and(|p| p.children.contains(&old_child));
        if !belongs || self.get(new_child).is_none() {
            return Err(TreeError::NotAChild);
        }
        if new_child == old_child {
            return Ok(());
        }
        if self.is_fragment(new_child) {
            // Its children go where `old_child` was; `old_child` leaves.
            self.insert_node(parent, new_child, Some(old_child))?;
            self.detach(old_child);
            return Ok(());
        }
        self.check_insert(parent, new_child)?;
        self.detach(new_child);
        self.leaves(old_child);
        // `new_child` detach may have shifted indices when it was already
        // a sibling of `old_child`; recompute against the post-detach list.
        let pos = self
            .get(parent)
            .and_then(|p| p.children.iter().position(|c| *c == old_child))
            .expect("old_child still present after detaching new_child");
        if let Some(child) = self.get_mut(new_child) {
            child.parent = Some(parent);
        }
        if let Some(p) = self.get_mut(parent) {
            p.children[pos] = new_child;
        }
        if let Some(old) = self.get_mut(old_child) {
            old.parent = None;
        }
        self.reshape_in(parent);
        Ok(())
    }

    /// Recursively clone `id`. The returned NodeId is detached: it has no
    /// parent and is not in `roots` — callers wire it in via `append_child`
    /// / `insert_before` / `append_root`. With `deep = false` the clone has
    /// an empty children list; with `deep = true` the entire subtree is
    /// duplicated, each descendant getting its own fresh slot.
    pub fn clone_node(&mut self, id: NodeId, deep: bool) -> Option<NodeId> {
        let (data, kids) = {
            let node = self.get(id)?;
            let data = NodeData {
                node_type: node.node_type.clone(),
                parent: None,
                children: Vec::new(),
            };
            let kids = if deep {
                node.children.clone()
            } else {
                Vec::new()
            };
            (data, kids)
        };
        let new_id = self.alloc(data);
        for child in kids {
            if let Some(child_clone) = self.clone_node(child, true) {
                // A copy is no taller than its (capped) source.
                self.attach_unchecked(new_id, child_clone);
            }
        }
        // HTML's cloning steps for `<template>`: a deep clone copies the
        // content too.
        if deep
            && let Some(content) = self.template_content(id)
            && let Some(content_clone) = self.clone_node(content, true)
        {
            self.set_template_content(new_id, content_clone);
        }
        Some(new_id)
    }

    /// Walk a `Vec<usize>` child-index path starting from a root. Returns
    /// `None` if any step indexes out of range — used by both the JS bridge
    /// and the legacy hover/focus path comparisons that store paths as the
    /// indices a child sits at within its parent's children list.
    pub fn resolve_path(&self, path: &[usize]) -> Option<NodeId> {
        let (first, rest) = path.split_first()?;
        let mut current = *self.roots.get(*first)?;
        for idx in rest {
            let node = self.get(current)?;
            current = *node.children.get(*idx)?;
        }
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(doc: &mut Document, tag: &str) -> NodeId {
        doc.create_element(tag, AttrMap::new())
    }

    fn kids(doc: &Document, id: NodeId) -> Vec<NodeId> {
        doc.get(id).unwrap().children.clone()
    }

    #[test]
    fn inserting_a_fragment_moves_its_children_in_order_and_empties_it() {
        // Compat round 6 1b: a fragment is an arena node, never a root.
        let mut doc = Document::new();
        let host = el(&mut doc, "div");
        let old = el(&mut doc, "hr");
        doc.append_child(host, old).unwrap();
        doc.append_root(host);
        let frag = doc.create_fragment();
        let (a, b) = (el(&mut doc, "i"), doc.create_text("t"));
        doc.insert_node(frag, a, None).unwrap();
        doc.insert_node(frag, b, None).unwrap();
        assert!(doc.is_fragment(frag) && doc.element_data(frag).is_none());
        assert_eq!(doc.roots(), &[host]);

        doc.insert_node(host, frag, Some(old)).unwrap();
        assert_eq!(kids(&doc, host), vec![a, b, old]);
        assert!(kids(&doc, frag).is_empty());
        assert_eq!(doc.get(a).unwrap().parent, Some(host));
        assert!(doc.get(frag).is_some(), "the emptied fragment stays usable");

        // replaceChild with a fragment: its children take `old`'s place.
        let c = el(&mut doc, "b");
        doc.insert_node(frag, c, None).unwrap();
        doc.replace_child(host, frag, old).unwrap();
        assert_eq!(kids(&doc, host), vec![a, b, c]);
        assert_eq!(doc.get(old).unwrap().parent, None);
    }

    #[test]
    fn a_refused_fragment_insert_changes_nothing() {
        let mut doc = Document::new();
        let frag = doc.create_fragment();
        let outer = el(&mut doc, "div");
        doc.insert_node(frag, outer, None).unwrap();
        let ok = el(&mut doc, "p");
        doc.insert_node(frag, ok, None).unwrap();
        // `outer` is inside the fragment: putting the fragment there is a cycle.
        assert_eq!(doc.insert_node(outer, frag, None), Err(TreeError::Cycle));
        assert_eq!(kids(&doc, frag), vec![outer, ok]);
        // Text and comments take no children.
        let text = doc.create_text("x");
        let lone = el(&mut doc, "i");
        assert_eq!(
            doc.insert_node(text, lone, None),
            Err(TreeError::NotAParent)
        );
        assert_eq!(doc.get(lone).unwrap().parent, None);
        // A reference node that isn't a child.
        assert_eq!(
            doc.insert_node(outer, lone, Some(ok)),
            Err(TreeError::NotAChild)
        );
        // Inserting a node before itself is a no-op move.
        assert_eq!(doc.insert_node(frag, ok, Some(ok)), Ok(()));
        assert_eq!(kids(&doc, frag), vec![outer, ok]);
    }

    #[test]
    fn template_content_follows_deep_clones_and_tombstoning() {
        let mut doc = Document::new();
        let template = el(&mut doc, "template");
        let content = doc.ensure_template_content(template).unwrap();
        assert_eq!(doc.ensure_template_content(template), Some(content));
        let div = el(&mut doc, "div");
        assert_eq!(doc.ensure_template_content(div), None);
        let row = el(&mut doc, "tr");
        doc.insert_node(content, row, None).unwrap();

        let deep = doc.clone_node(template, true).unwrap();
        let copied = doc.template_content(deep).unwrap();
        assert_ne!(copied, content);
        assert_eq!(kids(&doc, copied).len(), 1);
        assert_ne!(kids(&doc, copied)[0], row);
        let shallow = doc.clone_node(template, false).unwrap();
        assert_eq!(doc.template_content(shallow), None);
        // A fragment clones like any node.
        let frag_copy = doc.clone_node(content, true).unwrap();
        assert!(doc.is_fragment(frag_copy));

        doc.tombstone_subtree(template);
        assert!(doc.get(content).is_none() && doc.get(row).is_none());
        assert_eq!(doc.template_content(template), None);
    }

    #[test]
    fn attach_shadow_makes_one_unrendered_root_per_valid_host() {
        let mut doc = Document::new();
        let host = el(&mut doc, "x-card");
        let light = el(&mut doc, "span");
        doc.insert_node(host, light, None).unwrap();
        doc.append_root(host);
        let root = doc.attach_shadow(host, true).unwrap();
        assert!(doc.is_fragment(root));
        assert_eq!(doc.shadow_root(host), Some(ShadowRoot { root, open: true }));
        assert_eq!(doc.shadow_host(root), Some(host));
        // Not a child, not a root: the light DOM is what renders.
        assert_eq!(kids(&doc, host), vec![light]);
        assert!(!doc.roots().contains(&root));
        assert_eq!(
            doc.attach_shadow(host, false),
            Err(AttachShadowError::AlreadyAHost)
        );
        let closed_host = el(&mut doc, "div");
        let closed = doc.attach_shadow(closed_host, false).unwrap();
        assert_eq!(doc.shadow_root(closed_host).map(|s| s.open), Some(false));
        assert_ne!(closed, root);
        for bad in ["input", "img", "a", "font-face", "1-x", "x"] {
            let node = el(&mut doc, bad);
            assert_eq!(
                doc.attach_shadow(node, true),
                Err(AttachShadowError::NotAHost),
                "{bad}"
            );
        }
        let text = doc.create_text("t");
        assert_eq!(
            doc.attach_shadow(text, true),
            Err(AttachShadowError::NotAHost)
        );

        // A host (or its ancestor) can't go into its own shadow tree.
        let inner = el(&mut doc, "p");
        doc.insert_node(root, inner, None).unwrap();
        assert_eq!(doc.insert_node(inner, host, None), Err(TreeError::Cycle));
        assert_eq!(doc.insert_node(root, host, None), Err(TreeError::Cycle));
        let nested_host = el(&mut doc, "section");
        doc.insert_node(inner, nested_host, None).unwrap();
        let nested = doc.attach_shadow(nested_host, true).unwrap();
        assert_eq!(doc.insert_node(nested, host, None), Err(TreeError::Cycle));
        assert_eq!(doc.insert_node(nested, light, None), Ok(()));

        // A clone has no shadow root; tombstoning the host frees it.
        let copy = doc.clone_node(host, true).unwrap();
        assert_eq!(doc.shadow_root(copy), None);
        doc.tombstone_subtree(host);
        assert!(doc.get(root).is_none() && doc.get(inner).is_none());
        assert!(doc.get(nested).is_none());
        assert_eq!(doc.shadow_root(host), None);
        assert_eq!(doc.shadow_host(root), None);
    }

    #[test]
    fn clone_size_counts_what_a_clone_would_make() {
        let mut doc = Document::new();
        let template = el(&mut doc, "template");
        let content = doc.ensure_template_content(template).unwrap();
        let row = el(&mut doc, "tr");
        doc.insert_node(content, row, None).unwrap();
        let text = doc.create_text("x");
        doc.insert_node(row, text, None).unwrap();
        assert_eq!(doc.clone_size(template, false, 100), 1);
        assert_eq!(doc.clone_size(template, true, 100), 4);
        assert_eq!(doc.clone_size(template, true, 2), 3, "stops past the limit");
        doc.set_node_limit(doc.live_node_count() + 2);
        assert_eq!(doc.node_room(), 2);
        doc.set_node_limit(usize::MAX);
        assert_eq!(doc.node_room(), MAX_DOM_NODES - 4);
    }

    #[test]
    fn create_and_resolve_simple_tree() {
        let mut doc = Document::new();
        let mut attrs = AttrMap::new();
        attrs.insert("id".into(), "root".into());
        let root = doc.create_element("div", attrs);
        let text = doc.create_text("hi");
        doc.append_child(root, text).unwrap();
        doc.append_root(root);

        assert_eq!(doc.roots(), &[root]);
        let root_node = doc.get(root).unwrap();
        assert_eq!(root_node.children, vec![text]);
        assert!(matches!(&root_node.node_type, NodeType::Element(_)));

        let text_node = doc.get(text).unwrap();
        assert_eq!(text_node.parent, Some(root));
        assert_eq!(doc.text(text), Some("hi"));
    }

    #[test]
    fn detach_unhooks_from_parent_and_clears_back_pointer() {
        let mut doc = Document::new();
        let parent = doc.create_element("div", AttrMap::new());
        let child = doc.create_element("p", AttrMap::new());
        doc.append_child(parent, child).unwrap();
        doc.append_root(parent);

        doc.detach(child);

        assert!(doc.get(parent).unwrap().children.is_empty());
        assert_eq!(doc.get(child).unwrap().parent, None);
        // The slot itself is still alive — detach doesn't tombstone.
        assert!(doc.get(child).is_some());
    }

    #[test]
    fn detach_removes_from_roots_when_no_parent() {
        let mut doc = Document::new();
        let a = doc.create_element("a", AttrMap::new());
        let b = doc.create_element("b", AttrMap::new());
        doc.append_root(a);
        doc.append_root(b);
        doc.detach(a);
        assert_eq!(doc.roots(), &[b]);
    }

    #[test]
    fn remove_child_unhooks_only_when_child_belongs_to_parent() {
        let mut doc = Document::new();
        let parent = doc.create_element("div", AttrMap::new());
        let kid = doc.create_element("p", AttrMap::new());
        let stranger = doc.create_element("span", AttrMap::new());
        doc.append_child(parent, kid).unwrap();

        // Stranger isn't a child — caller should observe the failure rather
        // than silently corrupt the tree by clearing parent's `kid` pointer.
        assert!(!doc.remove_child(parent, stranger));
        assert_eq!(doc.get(parent).unwrap().children, vec![kid]);

        assert!(doc.remove_child(parent, kid));
        assert!(doc.get(parent).unwrap().children.is_empty());
        assert_eq!(doc.get(kid).unwrap().parent, None);
    }

    #[test]
    fn tombstone_subtree_invalidates_descendants() {
        let mut doc = Document::new();
        let outer = doc.create_element("section", AttrMap::new());
        let inner = doc.create_element("p", AttrMap::new());
        let leaf = doc.create_text("x");
        doc.append_child(inner, leaf).unwrap();
        doc.append_child(outer, inner).unwrap();
        doc.append_root(outer);

        doc.tombstone_subtree(outer);
        // Every freed slot now resolves to None — that's the contract callers
        // (the JS bridge in particular) rely on for "stale handle" detection.
        assert!(doc.get(outer).is_none());
        assert!(doc.get(inner).is_none());
        assert!(doc.get(leaf).is_none());
    }

    #[test]
    fn replace_with_text_detaches_descendants_and_appends_single_text_node() {
        let mut doc = Document::new();
        let host = doc.create_element("div", AttrMap::new());
        let stale_a = doc.create_element("p", AttrMap::new());
        let stale_b = doc.create_text("old");
        doc.append_child(stale_a, stale_b).unwrap();
        doc.append_child(host, stale_a).unwrap();
        doc.append_root(host);

        doc.replace_with_text(host, "fresh".to_string()).unwrap();

        // The old subtree is detached but alive (2a-keep), still whole.
        assert_eq!(doc.get(stale_a).unwrap().parent, None);
        assert_eq!(doc.get(stale_a).unwrap().children, vec![stale_b]);
        // host now has exactly one text child carrying the new content.
        let host_node = doc.get(host).unwrap();
        assert_eq!(host_node.children.len(), 1);
        assert_eq!(doc.text(host_node.children[0]), Some("fresh"));

        // No text is no node, and nothing in place of nothing is no change.
        doc.replace_with_text(host, String::new()).unwrap();
        assert!(doc.get(host).unwrap().children.is_empty());
        let before = doc.revision();
        doc.replace_with_text(host, String::new()).unwrap();
        assert_eq!(doc.revision(), before);
    }

    #[test]
    fn set_text_updates_text_node_in_place_and_rejects_elements() {
        let mut doc = Document::new();
        let text = doc.create_text("old");
        let elem = doc.create_element("div", AttrMap::new());

        assert!(doc.set_text(text, "new".to_string()));
        assert_eq!(doc.text(text), Some("new"));

        // Mutating an Element via set_text is a no-op + returns false so the
        // JS bridge can map that to a thrown TypeError instead of corrupting
        // the element into a text node.
        assert!(!doc.set_text(elem, "x".to_string()));
        assert!(matches!(
            doc.get(elem).unwrap().node_type,
            NodeType::Element(_)
        ));
    }

    #[test]
    fn insert_before_inserts_at_ref_child_position() {
        let mut doc = Document::new();
        let parent = doc.create_element("ul", AttrMap::new());
        let a = doc.create_element("li", AttrMap::new());
        let b = doc.create_element("li", AttrMap::new());
        let c = doc.create_element("li", AttrMap::new());
        let new_kid = doc.create_element("li", AttrMap::new());
        doc.append_child(parent, a).unwrap();
        doc.append_child(parent, b).unwrap();
        doc.append_child(parent, c).unwrap();

        assert!(doc.insert_before(parent, new_kid, b).is_ok());
        assert_eq!(doc.get(parent).unwrap().children, vec![a, new_kid, b, c]);
        assert_eq!(doc.get(new_kid).unwrap().parent, Some(parent));
    }

    #[test]
    fn insert_before_reorders_existing_sibling_correctly() {
        // The sibling case is the one most likely to mis-index: detaching
        // `c` shifts the position of `a` from 0 → 0 (unchanged here), but
        // a naive implementation that captured the position before detach
        // would crash if we'd moved a later sibling forward.
        let mut doc = Document::new();
        let parent = doc.create_element("ul", AttrMap::new());
        let a = doc.create_element("li", AttrMap::new());
        let b = doc.create_element("li", AttrMap::new());
        let c = doc.create_element("li", AttrMap::new());
        doc.append_child(parent, a).unwrap();
        doc.append_child(parent, b).unwrap();
        doc.append_child(parent, c).unwrap();

        // Move c to before a.
        assert!(doc.insert_before(parent, c, a).is_ok());
        assert_eq!(doc.get(parent).unwrap().children, vec![c, a, b]);
    }

    #[test]
    fn insert_before_returns_false_when_ref_is_not_a_child() {
        let mut doc = Document::new();
        let parent = doc.create_element("div", AttrMap::new());
        let kid = doc.create_element("p", AttrMap::new());
        let stranger = doc.create_element("span", AttrMap::new());
        let new_kid = doc.create_element("em", AttrMap::new());
        doc.append_child(parent, kid).unwrap();

        assert!(doc.insert_before(parent, new_kid, stranger).is_err());
        // The new node was NOT inserted (still detached).
        assert_eq!(doc.get(parent).unwrap().children, vec![kid]);
        assert_eq!(doc.get(new_kid).unwrap().parent, None);
    }

    #[test]
    fn replace_child_swaps_subtree_and_detaches_old() {
        let mut doc = Document::new();
        let parent = doc.create_element("section", AttrMap::new());
        let old = doc.create_element("p", AttrMap::new());
        let old_kid = doc.create_text("gone");
        doc.append_child(old, old_kid).unwrap();
        doc.append_child(parent, old).unwrap();
        let fresh = doc.create_element("p", AttrMap::new());

        assert!(doc.replace_child(parent, fresh, old).is_ok());
        assert_eq!(doc.get(parent).unwrap().children, vec![fresh]);
        assert_eq!(doc.get(fresh).unwrap().parent, Some(parent));
        // The old subtree is detached but alive (2a-keep).
        assert_eq!(doc.get(old).unwrap().parent, None);
        assert_eq!(doc.get(old).unwrap().children, vec![old_kid]);
    }

    #[test]
    fn clone_node_shallow_copies_only_the_node_itself() {
        let mut doc = Document::new();
        let mut attrs = AttrMap::new();
        attrs.insert("id".into(), "src".into());
        let src = doc.create_element("div", attrs);
        let kid = doc.create_text("hi");
        doc.append_child(src, kid).unwrap();

        let dup = doc.clone_node(src, false).unwrap();
        // Same tag + attributes, but no children and parent=None.
        let dup_data = doc.element_data(dup).unwrap();
        assert_eq!(dup_data.tag_name, "div");
        assert_eq!(
            dup_data.attributes.get("id").map(|s| s.as_str()),
            Some("src")
        );
        let dup_node = doc.get(dup).unwrap();
        assert!(dup_node.children.is_empty());
        assert_eq!(dup_node.parent, None);
        // Original is untouched.
        assert_eq!(doc.get(src).unwrap().children, vec![kid]);
    }

    #[test]
    fn clone_node_deep_duplicates_descendants_into_fresh_slots() {
        let mut doc = Document::new();
        let src = doc.create_element("ul", AttrMap::new());
        let li = doc.create_element("li", AttrMap::new());
        let txt = doc.create_text("one");
        doc.append_child(li, txt).unwrap();
        doc.append_child(src, li).unwrap();

        let dup = doc.clone_node(src, true).unwrap();
        // The new subtree mirrors the structure but uses fresh ids.
        let dup_kids = &doc.get(dup).unwrap().children;
        assert_eq!(dup_kids.len(), 1);
        let dup_li = dup_kids[0];
        assert_ne!(dup_li, li);
        let dup_txt_id = doc.get(dup_li).unwrap().children[0];
        assert_ne!(dup_txt_id, txt);
        assert_eq!(doc.text(dup_txt_id), Some("one"));
    }

    #[test]
    fn revision_starts_at_zero_and_bumps_on_structural_mutation() {
        // The view cache leans on this: a freshly-built Document has a
        // deterministic revision so the first frame after `install_document`
        // doesn't accidentally match a stale cache entry. Subsequent
        // structural edits each strictly advance the counter.
        let mut doc = Document::new();
        assert_eq!(doc.revision(), 0);

        let parent = doc.create_element("div", AttrMap::new());
        // create_* doesn't bump — newly-created nodes are unreachable
        // from `roots()` until they're attached, so they can't influence
        // any rendered output.
        assert_eq!(doc.revision(), 0);

        doc.append_root(parent);
        let after_root = doc.revision();
        assert!(after_root > 0);

        let child = doc.create_element("p", AttrMap::new());
        doc.append_child(parent, child).unwrap();
        assert!(doc.revision() > after_root);
    }

    #[test]
    fn revision_bumps_on_text_attribute_and_subtree_mutations() {
        // Each of the mutation entry points the JS bridge / keystroke path
        // routes through must visibly advance the revision so the per-frame
        // cache invalidates. Failures here would surface as ghost paint:
        // the page state changes in the arena but the user keeps seeing
        // last frame's commands.
        let mut doc = Document::new();
        let outer = doc.create_element("section", AttrMap::new());
        let inner_text = doc.create_text("hi");
        doc.append_child(outer, inner_text).unwrap();
        doc.append_root(outer);
        let baseline = doc.revision();

        // set_text on a text node bumps; on an Element the call returns
        // false and the revision must NOT move (no observable change).
        assert!(doc.set_text(inner_text, "yo".into()));
        let after_set_text = doc.revision();
        assert!(after_set_text > baseline);
        assert!(!doc.set_text(outer, "x".into()));
        assert_eq!(doc.revision(), after_set_text);
        // The same text again changes nothing (compat round 8 1a).
        assert!(doc.set_text(inner_text, "yo".into()));
        assert_eq!(doc.revision(), after_set_text);

        // Tombstone advances the counter once per freed slot — the
        // exact delta is an implementation detail, but it must strictly
        // increase from before-tombstone.
        doc.tombstone_subtree(outer);
        assert!(doc.revision() > after_set_text);
    }

    #[test]
    fn revision_holds_steady_when_attribute_write_does_not_call_touch() {
        // Documents the external-mutation contract: writing through
        // `element_data_mut` is invisible to the cache until the caller
        // explicitly calls `touch()`. The JS bridge setters and the
        // keystroke path both honour this; this test exists to lock in
        // the invariant so a future caller that forgets `touch()` at
        // least has something to fail.
        let mut doc = Document::new();
        let elem = doc.create_element("input", AttrMap::new());
        doc.append_root(elem);
        let baseline = doc.revision();

        // Attribute write through the raw `&mut ElementData` does not
        // bump the revision on its own.
        if let Some(data) = doc.element_data_mut(elem) {
            data.attributes.insert("value".into(), "abc".into());
        }
        assert_eq!(doc.revision(), baseline);

        // The caller's own `touch()` then bridges the change to the
        // revision counter.
        doc.touch();
        assert!(doc.revision() > baseline);
    }

    #[test]
    fn resolve_path_walks_child_indices() {
        let mut doc = Document::new();
        let outer = doc.create_element("section", AttrMap::new());
        let inner = doc.create_element("p", AttrMap::new());
        let leaf = doc.create_text("x");
        doc.append_child(inner, leaf).unwrap();
        doc.append_child(outer, inner).unwrap();
        doc.append_root(outer);

        // [0] = outer, [0,0] = inner, [0,0,0] = leaf
        assert_eq!(doc.resolve_path(&[0]), Some(outer));
        assert_eq!(doc.resolve_path(&[0, 0]), Some(inner));
        assert_eq!(doc.resolve_path(&[0, 0, 0]), Some(leaf));
        // Out-of-range indices produce None rather than panicking.
        assert_eq!(doc.resolve_path(&[0, 5]), None);
        assert_eq!(doc.resolve_path(&[]), None);
    }

    /// A chain `levels` deep under a fresh root; returns (root, deepest).
    fn chain(doc: &mut Document, levels: usize) -> (NodeId, NodeId) {
        let root = doc.create_element("div", AttrMap::new());
        let mut last = root;
        for _ in 1..levels {
            let next = doc.create_element("div", AttrMap::new());
            doc.append_child(last, next).unwrap();
            last = next;
        }
        (root, last)
    }

    #[test]
    fn script_mutations_past_the_depth_cap_are_refused() {
        // The parser flattens at MAX_DOM_DEPTH; a script's appendChild loop
        // must not get past it either — every recursive pass would overflow
        // the stack (an abort). Refused means nothing changed.
        let mut doc = Document::new();
        let (root, deepest) = chain(&mut doc, MAX_DOM_DEPTH);
        doc.append_root(root);
        assert_eq!(doc.depth(deepest), MAX_DOM_DEPTH);
        let extra = doc.create_element("b", AttrMap::new());
        assert_eq!(doc.append_child(deepest, extra), Err(TreeError::TooDeep));
        assert!(doc.get(deepest).unwrap().children.is_empty());
        assert_eq!(doc.get(extra).unwrap().parent, None);
        let sibling = doc.create_element("i", AttrMap::new());
        doc.append_child(deepest, sibling).unwrap_err();
        // textContent on a node at the cap would add a text child past it.
        assert_eq!(
            doc.replace_with_text(deepest, "x".into()),
            Err(TreeError::TooDeep)
        );

        // Moving a subtree moves its descendants: a 10-level detached chain
        // fits under depth 246 but not under 247.
        let (tall, _) = chain(&mut doc, 10);
        let mut at = deepest;
        for _ in 0..(MAX_DOM_DEPTH - 247) {
            at = doc.get(at).unwrap().parent.unwrap();
        }
        assert_eq!(doc.depth(at), 247);
        assert_eq!(doc.append_child(at, tall), Err(TreeError::TooDeep));
        let first = doc.get(at).unwrap().children[0];
        assert_eq!(doc.insert_before(at, tall, first), Err(TreeError::TooDeep));
        assert_eq!(doc.replace_child(at, tall, first), Err(TreeError::TooDeep));
        let parent_246 = doc.get(at).unwrap().parent.unwrap();
        doc.append_child(parent_246, tall).unwrap();
        assert_eq!(doc.depth(tall) + 9, MAX_DOM_DEPTH);
    }

    #[test]
    fn inserting_an_ancestor_into_its_descendant_is_refused() {
        // DOM HierarchyRequestError. Without it a script makes a cycle and
        // the next style pass recurses until the stack overflows.
        let mut doc = Document::new();
        let (root, deepest) = chain(&mut doc, 5);
        doc.append_root(root);
        let mid = doc.get(deepest).unwrap().parent.unwrap();
        assert_eq!(doc.append_child(deepest, root), Err(TreeError::Cycle));
        assert_eq!(doc.append_child(deepest, deepest), Err(TreeError::Cycle));
        let kid = doc.create_text("k");
        doc.append_child(deepest, kid).unwrap();
        assert_eq!(doc.insert_before(deepest, mid, kid), Err(TreeError::Cycle));
        assert_eq!(doc.replace_child(deepest, mid, kid), Err(TreeError::Cycle));
        assert_eq!(doc.depth(deepest), 5, "nothing moved");
    }

    #[test]
    fn insert_before_itself_and_replace_with_itself_are_no_ops_not_panics() {
        // Both used to detach the node, then `expect` to find it again as
        // the reference — a panic from `p.insertBefore(x, x)`.
        let mut doc = Document::new();
        let parent = doc.create_element("ul", AttrMap::new());
        let a = doc.create_element("li", AttrMap::new());
        let b = doc.create_element("li", AttrMap::new());
        doc.append_child(parent, a).unwrap();
        doc.append_child(parent, b).unwrap();
        assert!(doc.insert_before(parent, a, a).is_ok());
        assert!(doc.replace_child(parent, b, b).is_ok());
        assert_eq!(doc.get(parent).unwrap().children, vec![a, b]);
        assert!(doc.get(b).is_some(), "not tombstoned");
    }

    #[test]
    fn what_is_in_templates_counts_as_deep_and_holds_no_host_of_its_own() {
        // Code audit 2027-01: each `<template>`'s content counted from 1, so a
        // script could nest them without end. What walks a tree down goes into
        // them: cloning, freeing or serialising 15,000 ended the program.
        let mut doc = Document::new();
        let outer = doc.create_element("template", AttrMap::new());
        let (mut at, mut levels) = (outer, 1);
        loop {
            let content = doc.ensure_template_content(at).unwrap();
            let next = doc.create_element("template", AttrMap::new());
            match doc.append_child(content, next) {
                Ok(()) => (at, levels) = (next, levels + 1),
                Err(error) => break assert_eq!(error, TreeError::TooDeep),
            }
        }
        assert_eq!(levels, MAX_DOM_DEPTH / 2);
        // And what is in them counts where the whole goes.
        let div = doc.create_element("div", AttrMap::new());
        let holder = doc.create_element("div", AttrMap::new());
        doc.append_child(div, holder).unwrap();
        assert_eq!(doc.append_child(holder, outer), Err(TreeError::TooDeep));

        let template = doc.create_element("template", AttrMap::new());
        let content = doc.ensure_template_content(template).unwrap();
        let inner = doc.create_element("p", AttrMap::new());
        doc.append_child(content, inner).unwrap();
        assert_eq!(doc.append_child(inner, template), Err(TreeError::Cycle));
        assert_eq!(doc.append_child(content, template), Err(TreeError::Cycle));
        assert!(doc.is_template_content(content));
        doc.tombstone_subtree(template);
        assert!(!doc.is_template_content(content));
    }
}
