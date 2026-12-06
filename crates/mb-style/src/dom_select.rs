// Bridge between our DOM arena and the `selectors` crate.
//
// `MatchingElement` is the lightweight wrapper the matching engine calls back
// into for tree traversal (`parent_element`, `prev_sibling_element`, …),
// attribute lookup (`has_id`, `has_class`, `attr_matches`), and runtime
// pseudo-class state (`:hover`, `:focus`, `:active`, `:link`, `:visited`).
//
// The wrapper is `Copy`-shaped so the matcher can clone it for every
// ancestor walk without per-call allocation; it borrows the live `Document`
// and a `MatchingState` that pins down "which engaged node is hovered /
// focused / active" once at the start of a styling pass.

use selectors::OpaqueElement;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::BloomFilter;
use selectors::context::MatchingContext;
use selectors::matching::ElementSelectorFlags;

use crate::css::{CssString, MiniBrowserSelectorImpl, NonTSPseudoClass};
use crate::dom::{Document, ElementData, NodeId, NodeType};

/// Pre-resolved engaged-element ids for a single styling pass. The cascade
/// resolves the user-supplied `InteractionState` paths into NodeIds once,
/// then hands `MatchingState` to every per-node matching call so the
/// pseudo-class predicates are O(ancestor_walk) rather than O(path_compare).
#[derive(Default, Copy, Clone, Debug)]
pub struct MatchingState {
    /// NodeId of the deepest hovered element (the cursor's leaf). `:hover`
    /// also matches every ancestor on the way down per CSS spec, so the
    /// pseudo-class check walks self → root looking for this id.
    pub hover: Option<NodeId>,
    /// NodeId of the focused element. `:focus` does not propagate to
    /// ancestors, so the pseudo-class check is identity-equality.
    pub focus: Option<NodeId>,
    /// NodeId of the deepest active element (mouse-pressed leaf). Same
    /// ancestor-propagation rule as `:hover`.
    pub active: Option<NodeId>,
    /// The last focus move came from the keyboard (Tab) — Chrome's
    /// `:focus-visible` heuristic; text entry shows it regardless.
    pub focus_visible: bool,
}

#[derive(Clone, Copy)]
pub struct MatchingElement<'a> {
    pub id: NodeId,
    pub doc: &'a Document,
    pub state: &'a MatchingState,
}

impl std::fmt::Debug for MatchingElement<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatchingElement")
            .field("id", &self.id)
            .finish()
    }
}

impl<'a> MatchingElement<'a> {
    /// `:focus-visible`: the focused element, focused from the keyboard —
    /// or text entry, which always shows it. The UA focus ring (compat
    /// round 5 4d) asks the same question.
    pub fn focus_visible(&self) -> bool {
        self.state.focus == Some(self.id)
            && self
                .doc
                .element_data(self.id)
                .is_some_and(|elem| self.state.focus_visible || is_text_entry(elem))
    }

    pub fn new(id: NodeId, doc: &'a Document, state: &'a MatchingState) -> Self {
        Self { id, doc, state }
    }

    fn with_id(&self, id: NodeId) -> Self {
        Self {
            id,
            doc: self.doc,
            state: self.state,
        }
    }

    fn parent_id(&self) -> Option<NodeId> {
        self.doc.get(self.id)?.parent
    }

    fn tag_name(&self) -> Option<&'a str> {
        match &self.doc.get(self.id)?.node_type {
            NodeType::Element(e) => Some(e.tag_name.as_str()),
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
        }
    }
}

impl<'a> selectors::Element for MatchingElement<'a> {
    type Impl = MiniBrowserSelectorImpl;

    fn opaque(&self) -> OpaqueElement {
        // The selectors crate uses opaque pointer identity for `:scope` and
        // similar features; we don't model those, but the trait still
        // requires a stable, comparable token. Hashing `(doc as *const, id)`
        // would be ideal but `OpaqueElement::new` takes any reference, so
        // we feed it a stable per-id-per-document address by indexing
        // into the document's nodes vec via the id's raw value as offset.
        // Falling back to a static address keeps the API requirement met
        // even when the slot has been tombstoned.
        match self.doc.get(self.id) {
            Some(node) => OpaqueElement::new(node),
            None => OpaqueElement::new(self.doc),
        }
    }

    fn parent_element(&self) -> Option<Self> {
        // A fragment parent (a `<template>`'s content, a detached
        // DocumentFragment) isn't an element: `.x > .y` never steps into it.
        self.parent_id()
            .filter(|&p| self.doc.element_data(p).is_some())
            .map(|p| self.with_id(p))
    }

    /// Shadow trees (compat round 6 4a): matching walks the DOM — a
    /// shadow root's child steps to the host only through these two
    /// (featureless, so only `:host` matches it there).
    fn parent_node_is_shadow_root(&self) -> bool {
        self.parent_id()
            .is_some_and(|p| self.doc.shadow_host(p).is_some())
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        let root = self.doc.containing_shadow_root(self.id)?;
        self.doc.shadow_host(root).map(|host| self.with_id(host))
    }

    fn assigned_slot(&self) -> Option<Self> {
        self.doc
            .assigned_slot(self.id)
            .map(|slot| self.with_id(slot))
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let parent = self.parent_id()?;
        let siblings = &self.doc.get(parent)?.children;
        let pos = siblings.iter().position(|c| *c == self.id)?;
        // Walk backwards skipping non-element nodes (text). The selectors
        // crate uses this for adjacent (`+`) and general-sibling (`~`)
        // combinators; both want the previous *element*, not text.
        for &candidate in siblings[..pos].iter().rev() {
            if matches!(
                self.doc.get(candidate).map(|n| &n.node_type),
                Some(NodeType::Element(_))
            ) {
                return Some(self.with_id(candidate));
            }
        }
        None
    }

    fn next_sibling_element(&self) -> Option<Self> {
        let parent = self.parent_id()?;
        let siblings = &self.doc.get(parent)?.children;
        let pos = siblings.iter().position(|c| *c == self.id)?;
        for &candidate in siblings[pos + 1..].iter() {
            if matches!(
                self.doc.get(candidate).map(|n| &n.node_type),
                Some(NodeType::Element(_))
            ) {
                return Some(self.with_id(candidate));
            }
        }
        None
    }

    fn first_element_child(&self) -> Option<Self> {
        for &child in &self.doc.get(self.id)?.children {
            if matches!(
                self.doc.get(child).map(|n| &n.node_type),
                Some(NodeType::Element(_))
            ) {
                return Some(self.with_id(child));
            }
        }
        None
    }

    fn is_html_element_in_html_document(&self) -> bool {
        // Every element we model is HTML; quirks-mode case sensitivity
        // for class/id selectors flows through `MatchingContext` rather
        // than this flag, but the trait still wants an honest answer.
        true
    }

    fn has_local_name(&self, local_name: &str) -> bool {
        match self.tag_name() {
            Some(tag) => tag.eq_ignore_ascii_case(local_name),
            None => false,
        }
    }

    fn has_namespace(&self, ns: &str) -> bool {
        // Empty namespace == "no namespace", which is the only case we
        // model (HTML5 has only one default namespace).
        ns.is_empty()
    }

    fn is_same_type(&self, other: &Self) -> bool {
        match (self.tag_name(), other.tag_name()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }

    fn attr_matches(
        &self,
        ns: &NamespaceConstraint<&CssString>,
        local_name: &CssString,
        operation: &AttrSelectorOperation<&CssString>,
    ) -> bool {
        // We don't model namespaces, so any namespace constraint other
        // than "no namespace" / "any namespace" misses.
        match ns {
            NamespaceConstraint::Any => {}
            NamespaceConstraint::Specific(url) if url.as_str().is_empty() => {}
            NamespaceConstraint::Specific(_) => return false,
        }
        let Some(elem) = self.doc.element_data(self.id) else {
            return false;
        };
        let Some(value) = elem.attributes.get(local_name.as_str()) else {
            return false;
        };
        operation.eval_str(value)
    }

    fn match_non_ts_pseudo_class(
        &self,
        pc: &NonTSPseudoClass,
        _context: &mut MatchingContext<Self::Impl>,
    ) -> bool {
        let Some(elem) = self.doc.element_data(self.id) else {
            return false;
        };
        match pc {
            NonTSPseudoClass::Hover => {
                Self::ancestor_chain_engaged(self.doc, self.state.hover, self.id)
            }
            NonTSPseudoClass::Active => {
                Self::ancestor_chain_engaged(self.doc, self.state.active, self.id)
            }
            // Focus is tied to the focused element itself — no propagation.
            NonTSPseudoClass::Focus => self.state.focus == Some(self.id),
            NonTSPseudoClass::FocusVisible => self.focus_visible(),
            // Self or an ancestor of the focused element. Nothing focused
            // (the usual case) is one comparison.
            NonTSPseudoClass::FocusWithin => {
                Self::ancestor_chain_engaged(self.doc, self.state.focus, self.id)
            }
            NonTSPseudoClass::Checked => self.is_checked(elem),
            NonTSPseudoClass::Disabled => is_form_control(elem) && self.is_disabled(elem),
            NonTSPseudoClass::Enabled => is_form_control(elem) && !self.is_disabled(elem),
            // Without a visited set we treat every `<a href>` as unvisited
            // (the fresh-eyes default), which mirrors what the previous
            // hand-rolled matcher exposed.
            NonTSPseudoClass::Link => {
                elem.tag_name.eq_ignore_ascii_case("a") && elem.attributes.contains_key("href")
            }
            NonTSPseudoClass::Visited => false,
            // The showing state `showPopover()` / `popovertarget` set
            // (4a′); the UA hides the rest (`is_hidden_by_ua`).
            NonTSPseudoClass::Target => self.doc.target() == Some(self.id),
            NonTSPseudoClass::Lang(ranges) => self
                .doc
                .language_of(self.id)
                .is_some_and(|lang| ranges.iter().any(|r| lang_matches(&lang, r))),
            NonTSPseudoClass::Dir(rtl) => direction(self.doc, self.id) == *rtl,
            NonTSPseudoClass::DirOther => false,
            NonTSPseudoClass::PlaceholderShown => {
                takes_placeholder(elem)
                    && elem
                        .attributes
                        .get("placeholder")
                        .is_some_and(|p| !p.replace(['\r', '\n'], "").is_empty())
                    && self.current_value(elem).is_empty()
            }
            NonTSPseudoClass::ReadWrite => self.is_read_write(elem),
            NonTSPseudoClass::ReadOnly => !self.is_read_write(elem),
            NonTSPseudoClass::Indeterminate => self.is_indeterminate(elem),
            NonTSPseudoClass::Invalid => self.is_invalid(elem),
            NonTSPseudoClass::NeverMatches(_) => false,
            // Always true for round 4 — decision N5 나 (docs/compat-round4.md
            // "N5", 2026-11-29). The spec makes an undefined custom element
            // not `:defined`, but without ES modules (D3) the module-defined
            // ones (github, mdn) would stay undefined — and hidden by
            // `:not(:defined){visibility:hidden}` — forever, while Chrome
            // runs the modules and shows them. Revisit when modules land:
            // then switch to the spec (custom elements: the 2c registry's
            // state). Test: `defined_is_always_true_in_round_4`.
            NonTSPseudoClass::Defined => true,
            NonTSPseudoClass::PopoverOpen => {
                elem.attributes.contains_key("popover") && self.doc.is_popover_open(self.id)
            }
        }
    }

    fn match_pseudo_element(
        &self,
        _pe: &<Self::Impl as selectors::SelectorImpl>::PseudoElement,
        _context: &mut MatchingContext<Self::Impl>,
    ) -> bool {
        // Pseudo-elements parse (compat round 3 step 4) but we generate no
        // boxes for them: a selector ending in one matches no element —
        // `a::before, .x` still styles `.x`, `querySelector('a::before')`
        // is null, as in a browser.
        false
    }

    fn apply_selector_flags(&self, _flags: ElementSelectorFlags) {
        // Flags drive Servo's invalidation tracking; we restyle from
        // scratch each frame, so we ignore them.
    }

    fn is_link(&self) -> bool {
        let Some(elem) = self.doc.element_data(self.id) else {
            return false;
        };
        elem.tag_name.eq_ignore_ascii_case("a") && elem.attributes.contains_key("href")
    }

    fn is_html_slot_element(&self) -> bool {
        self.tag_name()
            .is_some_and(|t| t.eq_ignore_ascii_case("slot"))
    }

    fn has_id(&self, id: &CssString, case_sensitivity: CaseSensitivity) -> bool {
        let Some(elem) = self.doc.element_data(self.id) else {
            return false;
        };
        match elem.attributes.get("id") {
            Some(value) => case_sensitivity.eq(value.as_bytes(), id.as_str().as_bytes()),
            None => false,
        }
    }

    fn has_class(&self, name: &CssString, case_sensitivity: CaseSensitivity) -> bool {
        let Some(elem) = self.doc.element_data(self.id) else {
            return false;
        };
        match elem.attributes.get("class") {
            // HTML splits a class attribute on ASCII whitespace only — a
            // no-break space is part of a class name (compat round 6 3b).
            Some(value) => value
                .split_ascii_whitespace()
                .any(|cls| case_sensitivity.eq(cls.as_bytes(), name.as_str().as_bytes())),
            None => false,
        }
    }

    fn has_custom_state(&self, _name: &CssString) -> bool {
        false
    }

    /// `exportparts` (CSS Shadow Parts): the inner part name this host
    /// exports as `name` — `inner: outer` pairs, a bare `inner` exporting
    /// itself.
    fn imported_part(&self, name: &CssString) -> Option<CssString> {
        let exports = self
            .doc
            .element_data(self.id)?
            .attributes
            .get("exportparts")?;
        exports.split(',').find_map(|pair| {
            let mut sides = pair.split(':').map(str::trim);
            let inner = sides.next().filter(|s| !s.is_empty())?;
            let outer = sides.next().unwrap_or(inner);
            (outer == name.as_str()).then(|| CssString::from(inner))
        })
    }

    fn is_part(&self, name: &CssString) -> bool {
        self.doc
            .element_data(self.id)
            .and_then(|e| e.attributes.get("part"))
            .is_some_and(|parts| parts.split_ascii_whitespace().any(|p| p == name.as_str()))
    }

    fn is_empty(&self) -> bool {
        let Some(node) = self.doc.get(self.id) else {
            return true;
        };
        node.children
            .iter()
            .all(|child| match self.doc.get(*child).map(|n| &n.node_type) {
                Some(NodeType::Element(_)) => false,
                Some(NodeType::Text(s)) => s.is_empty(),
                // `:empty` ignores comments (Selectors 4).
                Some(NodeType::Comment(_) | NodeType::DocumentFragment) | None => true,
            })
    }

    fn is_root(&self) -> bool {
        // The arena exposes a roots list; a node is the document root when
        // it has no parent and is the very first root entry — the `<html>`
        // element of a parsed page (its single root), or a fragment's first
        // top-level node.
        self.doc.get(self.id).is_some_and(|n| n.parent.is_none())
            && self.doc.roots().first() == Some(&self.id)
    }

    fn add_element_unique_hashes(&self, _filter: &mut BloomFilter) -> bool {
        // Only `:has()`'s relative-selector filter calls this. The cascade's
        // ancestor Bloom filter is filled by the style walk itself
        // (`style::cascade::element_hashes`), not through this; contributing
        // nothing makes the `:has()` filter fall back to plain matching.
        false
    }
}

/// Elements `:disabled`/`:enabled` apply to (the HTML form controls).
fn is_form_control(elem: &ElementData) -> bool {
    [
        "button", "input", "select", "textarea", "optgroup", "option", "fieldset",
    ]
    .iter()
    .any(|tag| elem.tag_name.eq_ignore_ascii_case(tag))
}

/// Focused, these always match `:focus-visible` in Chrome (a keyboard is
/// how you use them): text-like inputs, `<textarea>`, contenteditable.
/// A `<textarea>`'s text (its default value): the text children.
fn child_text(doc: &Document, id: NodeId) -> String {
    doc.get(id).map_or_else(String::new, |node| {
        node.children.iter().filter_map(|&c| doc.text(c)).collect()
    })
}

fn input_type(elem: &ElementData) -> Option<String> {
    elem.tag_name.eq_ignore_ascii_case("input").then(|| {
        elem.attributes
            .get("type")
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "text".into())
    })
}

/// `<input>` types whose value is text the user types (HTML's
/// `readonly` / `placeholder` "applies" set, minus the date family for
/// placeholder).
const TEXT_INPUTS: [&str; 7] = [
    "text", "search", "url", "tel", "email", "password", "number",
];
const DATE_INPUTS: [&str; 5] = ["date", "month", "week", "time", "datetime-local"];

/// `placeholder` applies: `<textarea>` and the text-like `<input>`s.
fn takes_placeholder(elem: &ElementData) -> bool {
    elem.tag_name.eq_ignore_ascii_case("textarea")
        || input_type(elem).is_some_and(|t| TEXT_INPUTS.contains(&t.as_str()))
}

/// `contenteditable` as a state: `Some(true)` for ""/`true`/
/// `plaintext-only`, `Some(false)` for `false`, `None` = inherit.
fn content_editable(elem: &ElementData) -> Option<bool> {
    let value = elem
        .attributes
        .get("contenteditable")?
        .trim()
        .to_ascii_lowercase();
    match value.as_str() {
        "" | "true" | "plaintext-only" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Language-range match (selectors-4 `:lang()`, implicit wildcard): equal,
/// or a prefix ending at a subtag boundary (`en` matches `en-US`, not
/// `eng`); `*` matches any language. Both already lower-cased.
fn lang_matches(lang: &str, range: &str) -> bool {
    if range == "*" {
        return !lang.is_empty();
    }
    if range.is_empty() || lang.is_empty() {
        return false;
    }
    lang == range || (lang.starts_with(range) && lang.as_bytes().get(range.len()) == Some(&b'-'))
}

/// A strongly right-to-left character (Hebrew, Arabic, Syriac, Thaana,
/// N'Ko, … and their presentation forms) — the `dir=auto` scan.
fn is_strong_rtl(c: char) -> bool {
    matches!(c as u32,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// The first strong direction in `text`: `Some(true)` = rtl.
fn first_strong(text: &str) -> Option<bool> {
    text.chars().find_map(|c| {
        if is_strong_rtl(c) {
            Some(true)
        } else if c.is_alphabetic() {
            Some(false)
        } else {
            None
        }
    })
}

fn dir_attr(elem: &ElementData) -> Option<String> {
    elem.attributes
        .get("dir")
        .map(|d| d.trim().to_ascii_lowercase())
}

/// HTML "directionality" — `true` = rtl. `dir=ltr|rtl` wins; `dir=auto`
/// (and a `<bdi>` without a valid `dir`) takes the first strong character
/// (an `<input>`/`<textarea>`'s value; otherwise descendant text, skipping
/// `<bdi>`, `<script>`, `<style>`, `<textarea>` and elements with their own
/// valid `dir`), ltr when none; anything else inherits; the root is ltr.
fn direction(doc: &Document, id: NodeId) -> bool {
    let mut cur = Some(id);
    while let Some(at) = cur {
        let Some(elem) = doc.element_data(at) else {
            cur = doc.get(at).and_then(|n| n.parent);
            continue;
        };
        let dir = dir_attr(elem);
        match dir.as_deref() {
            Some("rtl") => return true,
            Some("ltr") => return false,
            Some("auto") => return auto_direction(doc, at, elem),
            _ if elem.tag_name.eq_ignore_ascii_case("bdi") => {
                return auto_direction(doc, at, elem);
            }
            _ => {}
        }
        cur = doc.get(at).and_then(|n| n.parent);
    }
    false
}

fn auto_direction(doc: &Document, id: NodeId, elem: &ElementData) -> bool {
    if elem.tag_name.eq_ignore_ascii_case("input") || elem.tag_name.eq_ignore_ascii_case("textarea")
    {
        let value = match elem.attributes.get("value") {
            Some(v) => v.clone(),
            None if elem.tag_name.eq_ignore_ascii_case("textarea") => child_text(doc, id),
            None => String::new(),
        };
        return first_strong(&value).unwrap_or(false);
    }
    let mut stack: Vec<NodeId> = doc
        .get(id)
        .map(|n| n.children.iter().rev().copied().collect())
        .unwrap_or_default();
    while let Some(at) = stack.pop() {
        let Some(node) = doc.get(at) else { continue };
        match &node.node_type {
            NodeType::Text(text) => {
                if let Some(rtl) = first_strong(text) {
                    return rtl;
                }
            }
            NodeType::Element(child) => {
                let skip = ["bdi", "script", "style", "textarea"]
                    .iter()
                    .any(|t| child.tag_name.eq_ignore_ascii_case(t))
                    || matches!(dir_attr(child).as_deref(), Some("ltr" | "rtl" | "auto"));
                if !skip {
                    stack.extend(node.children.iter().rev().copied());
                }
            }
            NodeType::Comment(_) | NodeType::DocumentFragment => {}
        }
    }
    false
}

fn is_text_entry(elem: &ElementData) -> bool {
    if elem.tag_name.eq_ignore_ascii_case("textarea") {
        return true;
    }
    if elem.tag_name.eq_ignore_ascii_case("input") {
        let kind = elem
            .attributes
            .get("type")
            .map(|t| t.trim().to_ascii_lowercase())
            .unwrap_or_default();
        return ![
            "checkbox", "radio", "button", "submit", "reset", "image", "file", "color", "range",
            "hidden",
        ]
        .contains(&kind.as_str());
    }
    elem.attributes
        .get("contenteditable")
        .is_some_and(|v| !v.trim().eq_ignore_ascii_case("false"))
}

impl MatchingElement<'_> {
    /// `:checked` — the state is the attribute: a checkbox or radio with
    /// `checked`, an `<option>` with `selected`, or the first option of a
    /// single-select `<select>` none of whose options is `selected` (the
    /// browser's default selection).
    fn is_checked(&self, elem: &ElementData) -> bool {
        if elem.tag_name.eq_ignore_ascii_case("input") {
            let checkable = elem.attributes.get("type").is_some_and(|t| {
                let t = t.trim();
                t.eq_ignore_ascii_case("checkbox") || t.eq_ignore_ascii_case("radio")
            });
            return checkable && elem.attributes.contains_key("checked");
        }
        if !elem.tag_name.eq_ignore_ascii_case("option") {
            return false;
        }
        if elem.attributes.contains_key("selected") {
            return true;
        }
        let Some(select) = self.enclosing_select() else {
            return false;
        };
        if self
            .doc
            .element_data(select)
            .is_some_and(|s| s.attributes.contains_key("multiple"))
        {
            return false;
        }
        let mut options = Vec::new();
        self.collect_options(select, 0, &mut options);
        !options.iter().any(|&o| {
            self.doc
                .element_data(o)
                .is_some_and(|e| e.attributes.contains_key("selected"))
        }) && options.first() == Some(&self.id)
    }

    /// The `<select>` an option belongs to: its parent, or its
    /// `<optgroup>` parent's parent.
    fn enclosing_select(&self) -> Option<NodeId> {
        let is = |id: NodeId, tag: &str| {
            self.doc
                .element_data(id)
                .is_some_and(|e| e.tag_name.eq_ignore_ascii_case(tag))
        };
        let parent = self.parent_id()?;
        if is(parent, "select") {
            return Some(parent);
        }
        let grandparent = self.doc.get(parent)?.parent?;
        (is(parent, "optgroup") && is(grandparent, "select")).then_some(grandparent)
    }

    /// The select's options in tree order (direct and in optgroups).
    fn collect_options(&self, id: NodeId, depth: usize, out: &mut Vec<NodeId>) {
        let Some(node) = self.doc.get(id) else { return };
        for &child in &node.children {
            let Some(e) = self.doc.element_data(child) else {
                continue;
            };
            if e.tag_name.eq_ignore_ascii_case("option") {
                out.push(child);
            } else if depth == 0 && e.tag_name.eq_ignore_ascii_case("optgroup") {
                self.collect_options(child, 1, out);
            }
        }
    }

    /// `disabled` on the control, or inside a `<fieldset disabled>` (the
    /// spec's exception for the fieldset's first `<legend>` is not
    /// modelled).
    fn is_disabled(&self, elem: &ElementData) -> bool {
        if elem.attributes.contains_key("disabled") {
            return true;
        }
        let mut cur = self.parent_id();
        while let Some(id) = cur {
            if self.doc.element_data(id).is_some_and(|e| {
                e.tag_name.eq_ignore_ascii_case("fieldset") && e.attributes.contains_key("disabled")
            }) {
                return true;
            }
            cur = self.doc.get(id).and_then(|n| n.parent);
        }
        false
    }

    /// A control's current value (this engine keeps it in `value`); a
    /// `<textarea>` without one shows its text.
    fn current_value(&self, elem: &ElementData) -> String {
        match elem.attributes.get("value") {
            Some(v) => v.clone(),
            None if elem.tag_name.eq_ignore_ascii_case("textarea") => child_text(self.doc, self.id),
            None => String::new(),
        }
    }

    /// `:read-write`: a mutable text control (`readonly` applies, neither
    /// `readonly` nor disabled) or an editable element (`contenteditable`,
    /// inherited until `false`).
    fn is_read_write(&self, elem: &ElementData) -> bool {
        let control = elem.tag_name.eq_ignore_ascii_case("textarea")
            || input_type(elem).is_some_and(|t| {
                TEXT_INPUTS.contains(&t.as_str()) || DATE_INPUTS.contains(&t.as_str())
            });
        if control {
            return !elem.attributes.contains_key("readonly") && !self.is_disabled(elem);
        }
        let mut cur = Some(self.id);
        while let Some(id) = cur {
            if let Some(editable) = self.doc.element_data(id).and_then(content_editable) {
                return editable;
            }
            cur = self.doc.get(id).and_then(|n| n.parent);
        }
        false
    }

    /// The radio group of `elem` (same `name`, same form owner — the
    /// nearest `<form>` ancestor), `elem` included; a radio without a name
    /// is alone.
    fn radio_group_checked(&self, elem: &ElementData) -> bool {
        let Some(name) = elem.attributes.get("name").filter(|n| !n.is_empty()) else {
            return elem.attributes.contains_key("checked");
        };
        let form_of = |id: NodeId| {
            let mut cur = self.doc.get(id).and_then(|n| n.parent);
            while let Some(at) = cur {
                if self
                    .doc
                    .element_data(at)
                    .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("form"))
                {
                    return Some(at);
                }
                cur = self.doc.get(at).and_then(|n| n.parent);
            }
            None
        };
        let form = form_of(self.id);
        let mut root = self.id;
        while let Some(parent) = self.doc.get(root).and_then(|n| n.parent) {
            root = parent;
        }
        let mut stack = vec![form.unwrap_or(root)];
        while let Some(at) = stack.pop() {
            let Some(node) = self.doc.get(at) else {
                continue;
            };
            if let NodeType::Element(e) = &node.node_type {
                if input_type(e).as_deref() == Some("radio")
                    && e.attributes.get("name") == Some(name)
                    && e.attributes.contains_key("checked")
                    && form_of(at) == form
                {
                    return true;
                }
                stack.extend(node.children.iter().copied());
            }
        }
        false
    }

    /// `:indeterminate`: a radio whose group has nothing checked, a
    /// `<progress>` without `value`. Checkboxes: never — no
    /// `indeterminate` IDL yet.
    fn is_indeterminate(&self, elem: &ElementData) -> bool {
        match input_type(elem).as_deref() {
            Some("radio") => !self.radio_group_checked(elem),
            Some(_) => false,
            None => {
                elem.tag_name.eq_ignore_ascii_case("progress")
                    && !elem.attributes.contains_key("value")
            }
        }
    }

    /// `:invalid`, only the `required` constraint: an empty text control,
    /// an unchecked checkbox, a radio group with nothing checked — among
    /// candidates for validation (not disabled, not `readonly`).
    fn is_invalid(&self, elem: &ElementData) -> bool {
        if !elem.attributes.contains_key("required") || self.is_disabled(elem) {
            return false;
        }
        let textarea = elem.tag_name.eq_ignore_ascii_case("textarea");
        let kind = input_type(elem);
        let text = textarea
            || kind.as_deref().is_some_and(|t| {
                TEXT_INPUTS.contains(&t) || DATE_INPUTS.contains(&t) || t == "file"
            });
        if text {
            return !elem.attributes.contains_key("readonly")
                && self.current_value(elem).is_empty();
        }
        match kind.as_deref() {
            Some("checkbox") => !elem.attributes.contains_key("checked"),
            Some("radio") => !self.radio_group_checked(elem),
            _ => false,
        }
    }

    /// Mirrors `is_engaged` but as a free helper so it doesn't borrow `self`.
    fn ancestor_chain_engaged(doc: &Document, target: Option<NodeId>, candidate: NodeId) -> bool {
        let Some(target) = target else { return false };
        let mut cur = target;
        loop {
            if cur == candidate {
                return true;
            }
            // The flat tree (4a): a slotted node's slot, a shadow tree's
            // host — what `:hover` / `:focus-within` / `:active` follow.
            match doc.flat_parent(cur) {
                Some(p) => cur = p,
                None => return false,
            }
        }
    }
}
