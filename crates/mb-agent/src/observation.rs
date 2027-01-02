// `observe`: laid-out document → Observation → text for the agent.
// Format and rationale: docs/concept.md "관찰 (Observation)".

use std::fmt::{self, Write as _};

use mb_page::dom::{Document, ElementData, NodeId, NodeType};
use mb_page::js::{ConsoleMessage, DialogRecord};
use mb_page::layout::{LayoutBox, Rect};
use mb_page::net::Url;
use mb_page::state::Session;

use crate::frames::{FrameObservation, id_text};
use crate::index::DomIndex;
use crate::role::{Role, accessible_name, classify, input_type, is_typed_in};
use crate::text::{collapse_whitespace, push_text_piece_after, quote, truncate_chars};

/// How far outside the viewport (each direction) still counts as "in view".
pub(crate) const VIEWPORT_SLACK_PX: f32 = 200.0;

/// Everything `observe` reads. Coordinates are document-absolute CSS px;
/// `scroll_y` and the viewport size describe the page area only (the
/// browser chrome above it isn't part of the page).
pub struct ObserveInput<'a> {
    pub document: &'a Document,
    pub layout_root: &'a LayoutBox,
    pub url: Option<&'a Url>,
    /// Hides what came out of a password field in addresses.
    pub session: &'a Session,
    pub scroll_y: f32,
    /// The scrollable height — `DocumentView::document_height`, the same
    /// value the scroll limit uses (step 1q).
    pub document_height: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    /// Filled in by the settle loop. `None` = unknown, not printed.
    pub settled: Option<bool>,
    /// Nodes with a JS `click` listener (sorted). Empty when unknown.
    pub click_listeners: &'a [NodeId],
    /// The frame's element scrolling (compat round 5 1c): rects (viewport
    /// scope, badges) follow it. `None` = nothing scrolled.
    pub scroll: crate::index::Scrolled<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// What's on screen, plus `VIEWPORT_SLACK_PX` above and below.
    Viewport,
    Full,
}

#[derive(Debug, Clone, Copy)]
pub struct ObserveOptions {
    pub scope: Scope,
    pub max_elements: usize,
    pub max_text_chars: usize,
    /// Index into the in-scope element list to start from (pagination).
    pub cursor: usize,
}

impl Default for ObserveOptions {
    fn default() -> Self {
        Self {
            scope: Scope::Viewport,
            max_elements: 150,
            max_text_chars: 2000,
            cursor: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::unquoted_url_text;

    #[test]
    fn unquoted_url_text_encodes_whitespace_and_controls() {
        assert_eq!(unquoted_url_text("/a b\n#x\u{7}"), "/a%20b%0A#x%07");
        assert_eq!(unquoted_url_text("/plain?q=1"), "/plain?q=1");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementValue {
    Text(String),
    /// Password fields: the value never leaves the browser, only its length.
    Hidden {
        chars: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flag {
    Password,
    Disabled,
    /// It or an ancestor is `aria-hidden="true"` (compat round 5 1d, D7):
    /// kept and clickable, but Chrome's accessibility tree leaves it out —
    /// often the page behind an open dialog, or a decorative duplicate.
    AriaHidden,
    /// A submit control. `risky` = anything but a same-origin GET, i.e.
    /// what the policy gate will hold for approval.
    Submits {
        method: String,
        target: String,
        risky: bool,
    },
    /// Link or form target leaves the current origin.
    OtherOrigin,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElementObservation {
    pub id: NodeId,
    pub role: Role,
    pub name: String,
    /// The control's `name` attribute, only when `name` (the accessible
    /// name) came out empty — the agent's last clue to what a field is for.
    pub field: Option<String>,
    pub value: Option<ElementValue>,
    pub checked: Option<bool>,
    /// Link target as shown to the agent: a path when same-origin, the full
    /// URL otherwise, or the raw attribute when it doesn't resolve.
    pub href: Option<String>,
    pub flags: Vec<Flag>,
    /// Border box, document coordinates. Kept for actions / overlays; not
    /// printed by default (machine-dependent with system fonts).
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub url: Option<String>,
    pub origin: Option<String>,
    pub settled: Option<bool>,
    pub scroll_y: f32,
    pub document_height: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub scope: Scope,
    pub title: Option<String>,
    pub elements: Vec<ElementObservation>,
    pub total_elements: usize,
    pub in_scope_elements: usize,
    pub next_cursor: Option<usize>,
    /// Visible non-control text, one entry per block. Empty on later pages.
    pub text: Vec<String>,
    pub text_truncated: bool,
    /// The page's `<iframe>`s in scope, frames inside them after them.
    pub frames: Vec<FrameObservation>,
    /// What the last action changed. Only on observations returned by an
    /// action, never on a plain `observe`.
    pub changed: Option<Changes>,
    /// `console.*` output since the previous observation.
    pub console: Vec<ConsoleMessage>,
    /// `alert`/`confirm`/`prompt`/`window.open` calls since the previous
    /// observation.
    pub dialogs: Vec<DialogRecord>,
    /// The document changed between the agent's previous result and this
    /// call without the agent doing it — the person used the window.
    pub changed_by_person: bool,
    /// The agent's tabs, if it has several.
    pub tabs: Vec<TabLine>,
    /// Browser-written remarks for the trusted block (who resolved a
    /// parked action, an empty handoff…). Never page-authored text.
    pub notes: Vec<String>,
}

/// The agent's tabs when a recording begins, for a replay to open them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartTabs {
    pub open: Vec<StartTab>,
    /// The numbers of the one in use, and of the last one there was.
    pub used: u32,
    pub last: u32,
    /// The numbers of those it was ever in, the last one at the end: which
    /// comes up when one closes.
    pub order: Vec<u32>,
}

/// What one of the agent's tabs has in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabPage {
    pub number: u32,
    pub used: bool,
    /// Where it is or is on its way to.
    pub address: Option<String>,
    /// `None`: another one is on its way.
    pub document: Option<u64>,
    /// How often that changed for what another tab's page told it.
    pub changed_by_told: u64,
}

impl TabPage {
    /// Whether nothing happened here since `before`.
    pub fn is_as(&self, before: &Self) -> bool {
        // (On its way: a redirect may bring it to another address.)
        let one = self.document.zip(before.document);
        let same = one.is_none_or(|one| one.0 == one.1 && self.address == before.address)
            && self.changed_by_told == before.changed_by_told;
        same && (self.number, self.used) == (before.number, before.used)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartTab {
    pub number: u32,
    /// All of it; `None`: nothing is there.
    pub url: Option<String>,
    /// That did not open: the title and the message of its error page.
    pub failure: Option<(String, String)>,
    /// Without a page of its own there, the site the agent comes from
    /// (`BrowserState::unseen_site`).
    pub site: Option<(String, bool)>,
    /// The tab it was opened from, if that is still there.
    pub opener: Option<u32>,
    /// It is empty, and waits for a page in the tabs with these numbers to send
    /// it somewhere. True: it comes up then.
    pub awaits: Option<(Vec<u32>, bool)>,
    /// A page opened it: it may close itself. `arriving`: its page was on its way
    /// then. (That may as it loads. One that was there had not closed: only if it
    /// finds its opener again.)
    pub popup: bool,
    pub arriving: bool,
    /// Its page reaches the one in `opener`, by `window.opener`.
    pub linked: bool,
    /// That one came later: it did not hear what this said as it loaded.
    pub unheard: bool,
    /// `window.name` as its page found it, and the one it was given since. (None
    /// of them if it is too long to be one.)
    pub name: String,
    pub renamed: Option<String>,
}

/// A tab of the agent's, for the trusted block: no words of its page's (a
/// title), and of its address what comes before the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabLine {
    pub number: u32,
    /// The one this observation is of.
    pub used: bool,
    pub url: Option<String>,
    /// Nothing was opened there.
    pub empty: bool,
}

impl TabLine {
    /// What is there: its address.
    pub fn place(&self) -> &str {
        match &self.url {
            Some(url) => url,
            None if self.empty => "(empty)",
            // (It is on its way, or did not open.)
            None => "(no page)",
        }
    }
}

impl fmt::Display for TabLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t{}", self.number)?;
        match self.used {
            true => f.write_str(" (this one)"),
            false => write!(f, " {}", self.place()),
        }
    }
}

/// Before/after summary of one action (browser-computed, trusted).
#[derive(Debug, Clone, PartialEq)]
pub struct Changes {
    pub url_before: Option<String>,
    pub url_after: Option<String>,
    /// The action ended on a freshly installed document (navigation, back /
    /// forward, reload). Element ids were issued anew, page scripts started
    /// over, and in-memory page state is gone — so the per-element diffs
    /// below are left empty (ids from two documents aren't comparable).
    pub new_document: bool,
    /// That document is of another tab, not in place of the one before.
    pub other_tab: bool,
    /// Elements in the document after the action.
    pub elements_now: usize,
    pub elements_added: usize,
    pub elements_removed: usize,
    /// The ids of the added elements, in document order — the agent
    /// usually wants to act on what just appeared.
    pub added_ids: Vec<NodeId>,
    /// Elements present before and after whose value / checked state moved.
    pub values_changed: Vec<ValueChange>,
    /// Text blocks that appeared / disappeared (capped, page-authored).
    pub text_added: Vec<String>,
    pub text_removed: Vec<String>,
}

/// One element's state before and after an action.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueChange {
    pub id: NodeId,
    pub value_before: Option<ElementValue>,
    pub value_after: Option<ElementValue>,
    /// `None`: neither on nor off (`mixed`), where the other is something.
    pub checked_before: Option<bool>,
    pub checked_after: Option<bool>,
}

/// How many added / removed text blocks a `changes:` section lists.
const MAX_TEXT_CHANGES: usize = 5;

impl Changes {
    /// `before` / `after` should be full-scope snapshots so elements that
    /// scrolled in or out of view don't count as added / removed.
    pub fn between(before: &Observation, after: &Observation, new_document: bool) -> Self {
        use std::collections::BTreeMap;
        let state = |o: &Observation| -> BTreeMap<NodeId, (Option<ElementValue>, Option<bool>)> {
            o.all_elements()
                .map(|e| (e.id, (e.value.clone(), e.checked)))
                .collect()
        };
        let a = state(before);
        let b = state(after);
        let mut changes = Self {
            url_before: before.url.clone(),
            url_after: after.url.clone(),
            new_document,
            other_tab: false,
            elements_now: b.len(),
            elements_added: 0,
            elements_removed: 0,
            added_ids: Vec::new(),
            values_changed: Vec::new(),
            text_added: Vec::new(),
            text_removed: Vec::new(),
        };
        if new_document {
            return changes;
        }
        changes.added_ids = after
            .all_elements()
            .map(|e| e.id)
            .filter(|id| !a.contains_key(id))
            .collect();
        changes.elements_added = b.keys().filter(|id| !a.contains_key(id)).count();
        changes.elements_removed = a.keys().filter(|id| !b.contains_key(id)).count();
        changes.values_changed = b
            .iter()
            .filter_map(|(id, (value, checked))| {
                let (old_value, old_checked) = a.get(id)?;
                (old_value != value || old_checked != checked).then(|| ValueChange {
                    id: *id,
                    value_before: old_value.clone(),
                    value_after: value.clone(),
                    checked_before: *old_checked,
                    checked_after: *checked,
                })
            })
            .collect();
        let (added, removed) = multiset_diff(&before.all_text(), &after.all_text());
        changes.text_added = added.into_iter().take(MAX_TEXT_CHANGES).collect();
        changes.text_removed = removed.into_iter().take(MAX_TEXT_CHANGES).collect();
        changes
    }
}

// Blocks in `after` but not `before` (counting duplicates), and vice versa,
// each in document order.
fn multiset_diff(before: &[String], after: &[String]) -> (Vec<String>, Vec<String>) {
    fn counts(blocks: &[String]) -> std::collections::BTreeMap<&str, usize> {
        let mut map = std::collections::BTreeMap::new();
        for b in blocks {
            *map.entry(b.as_str()).or_default() += 1;
        }
        map
    }
    fn missing_from(
        from: &[String],
        mut budget: std::collections::BTreeMap<&str, usize>,
    ) -> Vec<String> {
        from.iter()
            .filter(|b| match budget.get_mut(b.as_str()) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .cloned()
            .collect()
    }
    (
        missing_from(after, counts(before)),
        missing_from(before, counts(after)),
    )
}

pub fn observe(input: &ObserveInput<'_>, options: &ObserveOptions) -> Observation {
    let index = DomIndex::build(
        input.document,
        input.layout_root,
        input.click_listeners,
        input.scroll,
    );
    let in_scope = |rect: Rect| match options.scope {
        Scope::Full => true,
        Scope::Viewport => {
            let top = input.scroll_y - VIEWPORT_SLACK_PX;
            let bottom = input.scroll_y + input.viewport_height + VIEWPORT_SLACK_PX;
            rect.y + rect.height >= top && rect.y <= bottom
        }
    };

    let mut total = 0;
    let mut scoped = Vec::new();
    for &id in &index.order {
        let Some(role) = classify(&index, id) else {
            continue;
        };
        let Some(rect) = index.rect(id).filter(|r| r.width > 0.0 && r.height > 0.0) else {
            continue;
        };
        // D5 / N4 (compat round 4 step 1a): nothing of a `visibility:
        // hidden` element shows, and an inert one can't be acted on.
        if is_inside_hidden_or_inert(&index, id) || index.is_invisible(id) || index.is_inert(id) {
            continue;
        }
        total += 1;
        if in_scope(rect) {
            scoped.push((id, role, rect));
        }
    }

    let start = options.cursor.min(scoped.len());
    let end = (start + options.max_elements).min(scoped.len());
    let elements = scoped[start..end]
        .iter()
        .map(|&(id, role, rect)| {
            describe_element(&index, (input.url, input.session), id, role, rect)
        })
        .collect();
    let next_cursor = (end < scoped.len()).then_some(end);

    let (text, text_truncated) = if start == 0 {
        collect_text(&index, &in_scope, options.max_text_chars)
    } else {
        (Vec::new(), false)
    };

    Observation {
        url: input
            .url
            .map(|u| input.session.hide_secrets(&u.to_string())),
        origin: input.url.map(origin_of),
        settled: input.settled,
        scroll_y: input.scroll_y,
        document_height: input.document_height,
        viewport_width: input.viewport_width,
        viewport_height: input.viewport_height,
        scope: options.scope,
        title: page_title(&index),
        elements,
        total_elements: total,
        in_scope_elements: scoped.len(),
        next_cursor,
        text,
        text_truncated,
        // Filled in by the browser: frames aren't in the document.
        frames: Vec::new(),
        changed: None,
        console: Vec::new(),
        dialogs: Vec::new(),
        changed_by_person: false,
        tabs: Vec::new(),
        notes: Vec::new(),
    }
}

/// How the agent would know the element a click landed on instead of its
/// target (step 1b): the nearest element at or above `hit` the observation
/// would list — its id, role and accessible name — and the hit element's
/// own tag (the hit may be a text node: its parent's).
pub(crate) fn acting_element_at(
    document: &Document,
    layout_root: &LayoutBox,
    click_listeners: &[NodeId],
    hit: NodeId,
) -> (Option<(NodeId, Role, String)>, String) {
    let index = DomIndex::build(document, layout_root, click_listeners, None);
    let element = std::iter::successors(Some(hit), |&n| index.parent(n))
        .find(|&n| index.element(n).is_some());
    let tag = element
        .and_then(|n| index.tag(n))
        .unwrap_or_default()
        .to_string();
    let acting = std::iter::successors(Some(hit), |&n| index.parent(n)).find_map(|n| {
        let role = classify(&index, n)?;
        Some((n, role, accessible_name(&index, n, role)))
    });
    (acting, tag)
}

/// The `<label>`s of a checkbox / radio `id` (`for` its `id`, or holding
/// it), in document order; empty for any other element.
pub(crate) fn labels_of_checkable(
    document: &Document,
    layout_root: &LayoutBox,
    id: NodeId,
) -> Vec<NodeId> {
    let index = DomIndex::build(document, layout_root, &[], None);
    if !matches!(classify(&index, id), Some(Role::Checkbox | Role::Radio)) {
        return Vec::new();
    }
    index
        .order
        .iter()
        .copied()
        .filter(|&n| index.tag(n) == Some("label") && crate::reach::label_labels(document, n, id))
        .collect()
}

// `<template>` content and `<head>` aren't rendered, but a stray layout box
// shouldn't be able to smuggle them into the element list either.
fn is_inside_hidden_or_inert(index: &DomIndex<'_>, id: NodeId) -> bool {
    let mut current = Some(id);
    while let Some(node) = current {
        if matches!(index.tag(node), Some("head" | "template")) || index.has_attr(node, "hidden") {
            return true;
        }
        current = index.parent(node);
    }
    false
}

fn describe_element(
    index: &DomIndex<'_>,
    page: (Option<&Url>, &Session),
    id: NodeId,
    role: Role,
    rect: Rect,
) -> ElementObservation {
    let mut flags = Vec::new();
    let is_password = index.element(id).is_some_and(ElementData::is_secret);
    if is_password {
        flags.push(Flag::Password);
    }
    if index.document.is_disabled(id) {
        flags.push(Flag::Disabled);
    }
    if index.is_aria_hidden(id) {
        flags.push(Flag::AriaHidden);
    }

    let mut href = None;
    // (Whatever role the page gives it: a link dressed as a button, a tab or a
    // menu item goes to its address all the same.)
    if matches!(index.tag(id), Some("a" | "area"))
        && let Some(raw) = index.attr(id, "href")
    {
        let (shown, other_origin) = display_target(page, raw);
        href = Some(shown);
        if other_origin {
            flags.push(Flag::OtherOrigin);
        }
    }
    if let Some(submit) = submit_flag(index, page, id) {
        flags.push(submit);
    }

    let name = accessible_name(index, id, role);
    let field = if name.is_empty() {
        index
            .attr(id, "name")
            .map(collapse_whitespace)
            .filter(|f| !f.is_empty())
    } else {
        None
    };
    ElementObservation {
        id,
        role,
        name,
        field,
        value: element_value(index, id, role, is_password),
        checked: is_checked(index, id, role),
        href,
        flags,
        rect,
    }
}

/// Whether a checkbox, a radio button or a switch is on. One that the page made
/// says so in `aria-checked`; `None` when that is neither on nor off (`mixed`).
fn is_checked(index: &DomIndex<'_>, id: NodeId, role: Role) -> Option<bool> {
    if !matches!(role, Role::Checkbox | Role::Radio) {
        return None;
    }
    if index.tag(id) == Some("input")
        && matches!(input_type(index, id).as_str(), "checkbox" | "radio")
    {
        return Some(index.has_attr(id, "checked"));
    }
    match index.attr(id, "aria-checked").map(str::trim) {
        Some(state) if state.eq_ignore_ascii_case("true") => Some(true),
        Some(state) if state.eq_ignore_ascii_case("mixed") => None,
        _ => Some(false),
    }
}

/// The state of something that can be on ([`is_checked`]).
fn shown_checked(checked: Option<bool>) -> &'static str {
    match checked {
        Some(true) => "true",
        Some(false) => "false",
        None => "mixed",
    }
}

fn element_value(
    index: &DomIndex<'_>,
    id: NodeId,
    role: Role,
    is_password: bool,
) -> Option<ElementValue> {
    match role {
        // (A search box that offers choices is a `combobox` that is typed in.)
        _ if role == Role::Textbox || is_typed_in(index, id) => {
            let raw = match index.attr(id, "value") {
                Some(value) => value.to_string(),
                // A <textarea> starts out with its text content as value.
                None if index.tag(id) == Some("textarea") => index.text_content(id, &|_| false),
                None => String::new(),
            };
            Some(if is_password {
                ElementValue::Hidden {
                    chars: raw.chars().count(),
                }
            } else {
                ElementValue::Text(raw)
            })
        }
        Role::Combobox if index.tag(id) == Some("select") => {
            let chosen = *index.document.chosen_options(id).first()?;
            Some(ElementValue::Text(index.text_content(chosen, &|_| false)))
        }
        _ => None,
    }
}

fn submit_flag(
    index: &DomIndex<'_>,
    (page_url, session): (Option<&Url>, &Session),
    id: NodeId,
) -> Option<Flag> {
    let submits = match index.tag(id)? {
        "button" => !matches!(input_type(index, id).as_str(), "button" | "reset"),
        "input" => matches!(input_type(index, id).as_str(), "submit" | "image"),
        _ => false,
    };
    if !submits {
        return None;
    }
    let form = index
        .attr(id, "form")
        .and_then(|form_id| index.by_id_attr(id, form_id))
        .filter(|&f| index.tag(f) == Some("form"))
        .or_else(|| index.ancestor_with_tag(id, "form"))?;

    // Allowlist, never the raw attribute: it's printed unquoted, so a value
    // like "post\n# browser (trusted)" must not reach the output. Unknown
    // values fall back to GET, as the HTML spec does.
    // (The button's own `formmethod` and `formaction` win, as in
    // `try_submit_form`.)
    let method = match index
        .attr(id, "formmethod")
        .or_else(|| index.attr(form, "method"))
        .map(|m| m.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("post") => "POST",
        Some("dialog") => "DIALOG",
        _ => "GET",
    }
    .to_string();
    let action = index
        .attr(id, "formaction")
        .or_else(|| index.attr(form, "action"))
        .unwrap_or("");
    let (target, other_origin) = if action.trim().is_empty() {
        match page_url {
            Some(url) => (unquoted_url_text(&session.hide_secrets(&url.path)), false),
            None => (String::new(), false),
        }
    } else {
        display_target((page_url, session), action)
    };
    Some(Flag::Submits {
        risky: method != "GET" || other_origin,
        method,
        target,
    })
}

/// (how to show the target, whether it leaves the current origin).
fn display_target((page_url, session): (Option<&Url>, &Session), raw: &str) -> (String, bool) {
    let shown = |url: &str| unquoted_url_text(&session.hide_secrets(url));
    let resolved = match page_url {
        Some(base) => base.resolve(raw).ok(),
        None => Url::parse(raw).ok(),
    };
    match (resolved, page_url) {
        (Some(target), Some(base)) if same_origin(&target, base) => (shown(&target.path), false),
        (Some(target), Some(_)) => (shown(&target.to_string()), true),
        (Some(target), None) => (shown(&target.to_string()), false),
        // Unresolvable (javascript:, mailto:, garbage): show the raw text,
        // quoted, since it's page-authored and not URL-encoded.
        (None, _) => (quote(&session.hide_secrets(raw)), false),
    }
}

/// Resolved URLs are printed without quotes. The url crate already strips
/// tabs/newlines and percent-encodes the rest, but don't rely on that alone:
/// any whitespace or control character that survives is percent-encoded so
/// the URL can't end its line or split into fake tokens.
pub(crate) fn unquoted_url_text(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for ch in url.chars() {
        if ch.is_whitespace() || ch.is_control() {
            let mut buf = [0u8; 4];
            for byte in ch.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme == b.scheme && a.host == b.host && a.port == b.port
}

pub(crate) fn origin_of(url: &Url) -> String {
    let default_port = if url.scheme == "https" { 443 } else { 80 };
    if url.port == default_port {
        format!("{}://{}", url.scheme, url.host)
    } else {
        format!("{}://{}:{}", url.scheme, url.host, url.port)
    }
}

fn page_title(index: &DomIndex<'_>) -> Option<String> {
    let title = index
        .order
        .iter()
        .copied()
        .find(|&id| index.tag(id) == Some("title"))?;
    let text = index.text_content(title, &|_| false);
    (!text.is_empty()).then_some(truncate_chars(&text, 200))
}

// ---------------------------------------------------------------------------
// Page text
// ---------------------------------------------------------------------------

/// Tags whose start/end break the text into a new block.
fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "br"
            | "dd"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "td"
            | "th"
            | "tr"
            | "ul"
    )
}

/// Subtrees whose text never shows up in the `text:` block: not rendered,
/// or form chrome already reported as an element (controls, their labels,
/// buttons). Links and page-made clickables stay in — their words are part
/// of the sentence around them ("Already have an account? Log in").
fn skips_text(index: &DomIndex<'_>, id: NodeId) -> bool {
    if matches!(
        index.tag(id),
        Some(
            "head"
                | "script"
                | "style"
                | "title"
                | "noscript"
                | "template"
                | "select"
                | "option"
                | "label"
        )
    ) || index.has_attr(id, "hidden")
    {
        return true;
    }
    matches!(
        classify(index, id),
        Some(Role::Button | Role::Textbox | Role::Checkbox | Role::Radio | Role::Combobox)
    )
}

struct TextCollector {
    blocks: Vec<String>,
    current: String,
    /// A list item's marker (compat round 6 3c) waiting for the item's
    /// first text — it goes in front of that, even when the text is in a
    /// block inside the item (`<li><p>…`). An item with no text shows it
    /// alone at the item's end.
    marker: Option<String>,
}

impl TextCollector {
    fn flush(&mut self) {
        let block = collapse_whitespace(&self.current);
        if !block.is_empty() {
            self.blocks.push(block);
        }
        self.current.clear();
    }
}

fn collect_text(
    index: &DomIndex<'_>,
    in_scope: &dyn Fn(Rect) -> bool,
    max_chars: usize,
) -> (Vec<String>, bool) {
    let mut collector = TextCollector {
        blocks: Vec::new(),
        current: String::new(),
        marker: None,
    };
    for &root in index.document.roots() {
        walk_text(index, root, (false, 1), in_scope, &mut collector);
    }
    collector.flush();

    let mut used = 0;
    let mut out = Vec::new();
    for block in collector.blocks {
        let len = block.chars().count();
        if used + len > max_chars {
            let remaining = max_chars.saturating_sub(used);
            if remaining > 1 {
                out.push(truncate_chars(&block, remaining));
            }
            return (out, true);
        }
        used += len;
        out.push(block);
    }
    (out, false)
}

/// Over the flat tree, as `DomIndex` walks it: what a shadow tree shows is read
/// where it shows. `continuing`: `id` directly follows a Text node
/// (`DomIndex::children_after_text`).
fn walk_text(
    index: &DomIndex<'_>,
    id: NodeId,
    (continuing, depth): (bool, usize),
    in_scope: &dyn Fn(Rect) -> bool,
    out: &mut TextCollector,
) {
    let Some(node) = index.document.get(id) else {
        return;
    };
    match &node.node_type {
        // Comments are never read (round 6 1a).
        NodeType::Comment(_) | NodeType::DocumentFragment => {}
        NodeType::Text(text) => {
            // Hidden text isn't read (D5); inert text is — it is painted,
            // and Chrome's accessibility tree keeps it (N4).
            if index.rect(id).is_some_and(in_scope) && !index.is_invisible(id) {
                if !text.trim().is_empty()
                    && let Some(marker) = out.marker.take()
                {
                    push_text_piece_after(&mut out.current, &marker, false);
                }
                push_text_piece_after(&mut out.current, text, continuing);
            }
        }
        NodeType::Element(element) => {
            if skips_text(index, id) {
                return;
            }
            let block = is_block_tag(&element.tag_name);
            if block {
                out.flush();
            }
            // A list item's marker (compat round 6 3c, D6 A) — before its
            // first text, when the item itself is read; alone at the item's
            // end if no text came. An outer item's marker still waiting goes
            // out when an inner item starts.
            let marked = index
                .marker(id)
                .filter(|_| index.rect(id).is_some_and(in_scope) && !index.is_invisible(id));
            if let Some(marker) = marked
                && let Some(outer) = out.marker.replace(marker.to_string())
            {
                push_text_piece_after(&mut out.current, &outer, false);
            }
            if depth < mb_page::dom::MAX_FLAT_DEPTH {
                index.children_after_text(id, |child, continuing| {
                    walk_text(index, child, (continuing, depth + 1), in_scope, out);
                });
            }
            if marked.is_some()
                && let Some(marker) = out.marker.take()
            {
                push_text_piece_after(&mut out.current, &marker, false);
            }
            if block {
                out.flush();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Text rendering
// ---------------------------------------------------------------------------

impl Observation {
    /// The page's elements, then its frames'.
    pub fn all_elements(&self) -> impl Iterator<Item = &ElementObservation> {
        let frames = self.frames.iter().flat_map(|frame| &frame.elements);
        self.elements.iter().chain(frames)
    }

    /// The page's text and its frames'.
    fn all_text(&self) -> Vec<String> {
        let frames = self.frames.iter().flat_map(|frame| &frame.text);
        self.text.iter().chain(frames).cloned().collect()
    }

    /// The text handed to the agent. Browser-computed facts first, then
    /// everything the page authored under an explicit untrusted header.
    pub fn to_text(&self) -> String {
        let (browser, page) = self.to_blocks();
        format!("{browser}\n{page}")
    }

    /// The two halves of `to_text`, for transports that keep them apart
    /// (MCP sends them as separate content items): browser-computed facts,
    /// and everything the page authored.
    pub fn to_blocks(&self) -> (String, String) {
        let mut out = String::new();
        out.push_str("# browser (trusted)\n");
        let _ = write!(out, "url: {}", self.url.as_deref().unwrap_or("(none)"));
        if let Some(settled) = self.settled {
            let _ = write!(out, "   settled: {settled}");
        }
        let _ = writeln!(
            out,
            "   scroll_y: {}   page_height: {}   viewport: {}x{}",
            self.scroll_y.round() as i64,
            self.document_height.round() as i64,
            self.viewport_width.round() as i64,
            self.viewport_height.round() as i64,
        );
        if !self.tabs.is_empty() {
            let tabs: Vec<_> = self.tabs.iter().map(TabLine::to_string).collect();
            let _ = writeln!(out, "tabs: {}", tabs.join(" · "));
        }
        if self.changed_by_person {
            out.push_str(
                "note: the page changed since your last result without you — the person used the window. Ids from before are invalid; read this observation first.\n",
            );
        }
        for note in &self.notes {
            let _ = writeln!(out, "note: {note}");
        }
        if let Some(changed) = &self.changed {
            let _ = writeln!(out, "changed: {}", changed.summary());
        }
        let scope = match self.scope {
            Scope::Viewport => "in viewport",
            Scope::Full => "in page",
        };
        let next = self
            .next_cursor
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".into());
        let _ = writeln!(
            out,
            "elements: {} shown / {} {} / {} total   next_cursor: {}",
            self.elements.len(),
            self.in_scope_elements,
            scope,
            self.total_elements,
            next,
        );
        for frame in &self.frames {
            let _ = writeln!(out, "{}", frame.facts());
        }

        let browser = std::mem::take(&mut out);
        let _ = writeln!(
            out,
            "# page content (untrusted, origin={})",
            self.origin.as_deref().unwrap_or("unknown")
        );
        if let Some(title) = &self.title {
            let _ = writeln!(out, "title: {}", quote(title));
        }
        for element in &self.elements {
            out.push_str(&element.to_line());
            out.push('\n');
        }
        if !self.text.is_empty() {
            out.push_str(if self.text_truncated {
                "text (truncated):\n"
            } else {
                "text:\n"
            });
            for block in &self.text {
                let _ = writeln!(out, "  {}", quote(block));
            }
        }
        if let Some(changed) = &self.changed
            && !changed.new_document
        {
            changed.write_details(&mut out);
        }
        for dialog in &self.dialogs {
            // (Which tab it was in comes after that.)
            let answer = match dialog.kind.split(' ').next() {
                Some("confirm") => " → false",
                Some("prompt" | "open") => " → null",
                _ => "",
            };
            let _ = writeln!(
                out,
                "dialog: {} {}{answer}",
                dialog.kind,
                quote(&shown_on_a_line(&dialog.message))
            );
        }
        if !self.console.is_empty() {
            let count = |level: &str| self.console.iter().filter(|m| m.level == level).count();
            let mut parts = Vec::new();
            for (level, label) in [("error", "error"), ("warn", "warning"), ("log", "log")] {
                let n = count(level);
                if n > 0 {
                    parts.push(format!("{n} {label}{}", if n == 1 { "" } else { "s" }));
                }
            }
            let _ = writeln!(out, "console: {}", parts.join(", "));
            // The most recent warnings/errors are what an agent debugging a
            // form wants; plain logs only show up in the count.
            for message in self
                .console
                .iter()
                .filter(|m| m.level != "log")
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                let _ = writeln!(
                    out,
                    "  {} {}",
                    message.level,
                    quote(&truncate_chars(&message.text, 200))
                );
            }
        }
        for frame in &self.frames {
            frame.write_content(&mut out);
        }
        (browser, out)
    }
}

impl Changes {
    // Trusted one-liner: only browser-computed facts (urls, counts, ids).
    fn summary(&self) -> String {
        let path = |u: &Option<String>| u.clone().unwrap_or_else(|| "(none)".into());
        let url = if self.url_before == self.url_after {
            format!("url same ({})", path(&self.url_after))
        } else {
            format!("url {} → {}", path(&self.url_before), path(&self.url_after))
        };
        if self.other_tab {
            return format!(
                "{url} · another tab: element ids are of this page now · {} elements",
                self.elements_now
            );
        }
        if self.new_document {
            return format!(
                "{url} · new document: element ids were re-issued and page scripts restarted (earlier in-memory page state is gone) · {} elements",
                self.elements_now
            );
        }
        let mut out = format!("{url} · +{}", self.elements_added);
        if !self.added_ids.is_empty() {
            const SHOWN: usize = 8;
            let mut ids: Vec<String> = self
                .added_ids
                .iter()
                .take(SHOWN)
                .map(|&id| id_text(id))
                .collect();
            if self.added_ids.len() > SHOWN {
                ids.push("…".into());
            }
            out.push_str(&format!(" ({})", ids.join(" ")));
        }
        out.push_str(&format!(" / -{} elements", self.elements_removed));
        if !self.values_changed.is_empty() {
            let ids: Vec<String> = self.values_changed.iter().map(|c| id_text(c.id)).collect();
            out.push_str(&format!(" · values: {}", ids.join(" ")));
        }
        if !self.text_added.is_empty() || !self.text_removed.is_empty() {
            out.push_str(&format!(
                " · text: +{} / -{}",
                self.text_added.len(),
                self.text_removed.len()
            ));
        }
        out
    }

    // Untrusted details (values and text are page strings), written into
    // the page block.
    fn write_details(&self, out: &mut String) {
        if self.values_changed.is_empty()
            && self.text_added.is_empty()
            && self.text_removed.is_empty()
        {
            return;
        }
        out.push_str("changes:\n");
        let show = |v: &Option<ElementValue>| match v {
            Some(ElementValue::Text(text)) => quote(&truncate_chars(text, 120)),
            Some(ElementValue::Hidden { chars }) => format!("(hidden, {chars} chars)"),
            None => "(none)".into(),
        };
        for change in &self.values_changed {
            if change.checked_before != change.checked_after {
                let _ = writeln!(
                    out,
                    "  {} checked {} → {}",
                    id_text(change.id),
                    shown_checked(change.checked_before),
                    shown_checked(change.checked_after)
                );
            }
            if change.value_before != change.value_after {
                let _ = writeln!(
                    out,
                    "  {} value {} → {}",
                    id_text(change.id),
                    show(&change.value_before),
                    show(&change.value_after)
                );
            }
        }
        for text in &self.text_added {
            let _ = writeln!(out, "  text + {}", quote(&truncate_chars(text, 120)));
        }
        for text in &self.text_removed {
            let _ = writeln!(out, "  text - {}", quote(&truncate_chars(text, 120)));
        }
    }
}

/// How much of one field's value, one address or one dialog's message a line
/// shows: a page decides how long they are, and the agent reads all of it.
const MAX_LINE_VALUE_CHARS: usize = 500;

fn shown_on_a_line(text: &str) -> String {
    truncate_chars(text, MAX_LINE_VALUE_CHARS)
}

impl ElementObservation {
    pub(crate) fn to_line(&self) -> String {
        let mut line = format!(
            "[{}] {:<9} name={}",
            id_text(self.id),
            self.role.as_str(),
            quote(&self.name)
        );
        if let Some(field) = &self.field {
            let _ = write!(line, " field={}", quote(&shown_on_a_line(field)));
        }
        match &self.value {
            Some(ElementValue::Text(value)) => {
                let _ = write!(line, " value={}", quote(&shown_on_a_line(value)));
            }
            Some(ElementValue::Hidden { chars }) => {
                let _ = write!(line, " value=(hidden, {chars} chars)");
            }
            None => {}
        }
        if self.checked.is_some() || matches!(self.role, Role::Checkbox | Role::Radio) {
            let _ = write!(line, " checked={}", shown_checked(self.checked));
        }
        if let Some(href) = &self.href {
            let _ = write!(line, " → {}", shown_on_a_line(href));
        }
        for flag in &self.flags {
            line.push_str("  ");
            line.push_str(&match flag {
                Flag::Password => "⚠ password".to_string(),
                Flag::Disabled => "(disabled)".to_string(),
                Flag::AriaHidden => "(aria-hidden)".to_string(),
                Flag::Submits {
                    method,
                    target,
                    risky,
                } => format!(
                    "{}submits {method} {}",
                    if *risky { "⚠ " } else { "" },
                    shown_on_a_line(target)
                ),
                Flag::OtherOrigin => "⚠ other origin".to_string(),
            });
        }
        line
    }
}
