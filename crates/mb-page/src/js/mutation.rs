// `MutationObserver` (compat round 6 2a, D3 A — docs/compat-round6.md
// "2단계"): the records the DOM standard's "queue a mutation record" makes,
// queued here by `NodeId` and wrapped into JS objects only at delivery.
//
// Where records come from: the script-facing mutation hooks in
// `element.rs` (tree changes — insert, remove, replace, `innerHTML`,
// `textContent`, a fragment's children moving out — and content attribute
// writes — `setAttribute`/`removeAttribute`, reflected setters, `classList`,
// the `style` attribute, `CharacterData.data`). **Not** `Document` itself:
// the engine writes state into attributes (a typed `value` in
// `state/editing.rs`/`state/ime.rs`, a click's `checked` through
// `__mb_elem_set_attribute_state`), and Chrome keeps those in IDL state —
// no record there. A new script entry point that changes the tree or an
// attribute must call the `queue_*` here (and then [`schedule`]).
//
// Why a separate `RefCell`: the hooks run while they hold
// `dom.borrow_mut()`; they only push plain data here (no JS). The one JS
// call — scheduling the delivery microtask — happens after the borrow is
// dropped ([`schedule`]), and the wrapping happens when the microtask runs
// (`boot/mutation_boot.js` → `__mb_mo_take`).
//
// Approximations (documented in docs/compat-round6.md 2a): no transient
// registrations (a node removed from an observed subtree stops being
// observed through it at once, not at the next delivery); the document
// (`observe(document, …)`) is a registration of its own — it sees
// mutations under its root elements with `subtree`, never `childList` of
// the document itself; namespaces are always null.
//
// Caps (D11): 100 deliveries per microtask checkpoint (past that the
// queued records are dropped, one console line per checkpoint) and
// 10,000 queued records per observer (oldest dropped, one console line
// per observer until its next delivery). The 100,000-job cap on a
// checkpoint itself is in `exec.rs`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use rquickjs::{Ctx, Exception, Function, Result, prelude::Func};

use super::console::{self, ConsoleBuffer};
use crate::dom::{Document, NodeId};

/// Deliveries (notify microtasks) one checkpoint may run (D11).
pub(super) const MAX_DELIVERIES_PER_CHECKPOINT: u32 = 100;
/// Records one observer may hold between deliveries (D11).
pub(super) const MAX_RECORDS_PER_OBSERVER: usize = 10_000;

/// The registration key `observe(document, …)` uses (not an arena id —
/// those count up from 0 and stop at `MAX_DOM_NODES`).
const DOCUMENT_KEY: u32 = u32::MAX;

pub(super) type SharedObservers = Rc<RefCell<MutationObservers>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Options {
    pub child_list: bool,
    pub attributes: bool,
    pub character_data: bool,
    pub subtree: bool,
    pub attribute_old_value: bool,
    pub character_data_old_value: bool,
    pub attribute_filter: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct Registration {
    observer: u32,
    options: Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    ChildList,
    Attributes,
    CharacterData,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::ChildList => "childList",
            Kind::Attributes => "attributes",
            Kind::CharacterData => "characterData",
        }
    }
}

#[derive(Debug, Clone)]
struct Record {
    kind: Kind,
    target: u32,
    added: Vec<u32>,
    removed: Vec<u32>,
    previous: Option<u32>,
    next: Option<u32>,
    attribute: Option<String>,
    old_value: Option<String>,
}

#[derive(Debug, Default)]
struct Queue {
    records: VecDeque<Record>,
    overflow_reported: bool,
}

/// Every observer's registrations and queued records for one runtime.
/// Ordered maps throughout (determinism — the delivery order is observer
/// creation order, as the spec's notify loop).
pub(super) struct MutationObservers {
    console: ConsoleBuffer,
    next_observer: u32,
    registrations: BTreeMap<u32, Vec<Registration>>,
    queues: BTreeMap<u32, Queue>,
    /// The "mutation observer microtask queued" flag.
    scheduled: bool,
    /// A record was queued since the last [`schedule`].
    wants_schedule: bool,
    deliveries: u32,
    cap_reported: bool,
}

impl MutationObservers {
    pub(super) fn new(console: ConsoleBuffer) -> Self {
        Self {
            console,
            next_observer: 0,
            registrations: BTreeMap::new(),
            queues: BTreeMap::new(),
            scheduled: false,
            wants_schedule: false,
            deliveries: 0,
            cap_reported: false,
        }
    }

    /// No registration anywhere: every hook's fast path.
    pub(super) fn idle(&self) -> bool {
        self.registrations.is_empty()
    }

    /// A new microtask checkpoint (`exec.rs` — each drain of the job
    /// queue): the delivery count starts again.
    pub(super) fn begin_checkpoint(&mut self) {
        self.deliveries = 0;
        self.cap_reported = false;
    }

    fn create(&mut self) -> u32 {
        self.next_observer += 1;
        self.next_observer
    }

    /// `observe(target, options)` (options already validated in JS): a
    /// second call for the same target replaces that registration's
    /// options.
    fn observe(&mut self, observer: u32, target: u32, options: Options) {
        let list = self.registrations.entry(target).or_default();
        match list.iter_mut().find(|r| r.observer == observer) {
            Some(existing) => existing.options = options,
            None => list.push(Registration { observer, options }),
        }
    }

    fn disconnect(&mut self, observer: u32) {
        self.registrations.retain(|_, list| {
            list.retain(|r| r.observer != observer);
            !list.is_empty()
        });
        self.queues.remove(&observer);
    }

    fn take(&mut self, observer: u32) -> Vec<Record> {
        match self.queues.remove(&observer) {
            Some(queue) => queue.records.into(),
            None => Vec::new(),
        }
    }

    /// The notify microtask starts: clear the queued flag and count the
    /// delivery. `None` past the cap (the records are dropped).
    fn begin_delivery(&mut self) -> Option<Vec<u32>> {
        self.scheduled = false;
        self.deliveries += 1;
        if self.deliveries > MAX_DELIVERIES_PER_CHECKPOINT {
            self.queues.clear();
            if !self.cap_reported {
                self.cap_reported = true;
                console::push(
                    &self.console,
                    "warn",
                    format!(
                        "[mb] MutationObserver: more than {MAX_DELIVERIES_PER_CHECKPOINT} \
                         deliveries in one microtask checkpoint — the queued records were dropped"
                    ),
                );
            }
            return None;
        }
        Some(
            self.queues
                .iter()
                .filter(|(_, q)| !q.records.is_empty())
                .map(|(id, _)| *id)
                .collect(),
        )
    }

    /// The observers interested in a `kind` mutation of `target` (DOM
    /// "queue a mutation record" steps 1–4), each with whether it wants
    /// the old value. Walks the inclusive ancestors (no shadow crossing),
    /// then the document's registrations when the walk ended at one of
    /// the document's roots.
    fn interested(
        &self,
        document: &Document,
        target: NodeId,
        kind: Kind,
        attribute: Option<&str>,
    ) -> BTreeMap<u32, bool> {
        let mut out: BTreeMap<u32, bool> = BTreeMap::new();
        let mut consider = |regs: &[Registration], is_target: bool| {
            for reg in regs {
                let o = &reg.options;
                if !is_target && !o.subtree {
                    continue;
                }
                let (wanted, old) = match kind {
                    Kind::ChildList => (o.child_list, false),
                    Kind::Attributes => {
                        let filtered = match (&o.attribute_filter, attribute) {
                            (Some(filter), Some(name)) => !filter.iter().any(|f| f == name),
                            _ => false,
                        };
                        (o.attributes && !filtered, o.attribute_old_value)
                    }
                    Kind::CharacterData => (o.character_data, o.character_data_old_value),
                };
                if wanted {
                    let slot = out.entry(reg.observer).or_insert(false);
                    *slot |= old;
                }
            }
        };
        let mut node = Some(target);
        let mut top = target;
        let mut steps = 0;
        while let Some(id) = node {
            if let Some(regs) = self.registrations.get(&id.raw()) {
                consider(regs, id == target);
            }
            top = id;
            node = document.get(id).and_then(|n| n.parent);
            steps += 1;
            if steps > crate::dom::MAX_DOM_DEPTH * 2 {
                break;
            }
        }
        if let Some(regs) = self.registrations.get(&DOCUMENT_KEY)
            && document.roots().contains(&top)
        {
            consider(regs, false);
        }
        out
    }

    fn queue(&mut self, document: &Document, record: Record) {
        let interested = self.interested(
            document,
            NodeId::from_raw(record.target),
            record.kind,
            record.attribute.as_deref(),
        );
        for (observer, wants_old) in interested {
            let mut record = record.clone();
            if !wants_old {
                record.old_value = None;
            }
            let queue = self.queues.entry(observer).or_default();
            if queue.records.len() >= MAX_RECORDS_PER_OBSERVER {
                queue.records.pop_front();
                if !queue.overflow_reported {
                    queue.overflow_reported = true;
                    console::push(
                        &self.console,
                        "warn",
                        format!(
                            "[mb] MutationObserver: more than {MAX_RECORDS_PER_OBSERVER} \
                             records queued for one observer — the oldest were dropped"
                        ),
                    );
                }
            }
            queue.records.push_back(record);
            self.wants_schedule = true;
        }
    }

    /// A `childList` record for `target` (skipped when both lists are
    /// empty, as the spec asserts).
    pub(super) fn queue_child_list(
        &mut self,
        document: &Document,
        target: NodeId,
        added: &[NodeId],
        removed: &[NodeId],
        previous: Option<NodeId>,
        next: Option<NodeId>,
    ) {
        if self.idle() || (added.is_empty() && removed.is_empty()) {
            return;
        }
        self.queue(
            document,
            Record {
                kind: Kind::ChildList,
                target: target.raw(),
                added: added.iter().map(|n| n.raw()).collect(),
                removed: removed.iter().map(|n| n.raw()).collect(),
                previous: previous.map(NodeId::raw),
                next: next.map(NodeId::raw),
                attribute: None,
                old_value: None,
            },
        );
    }

    /// An `attributes` record: `old` is the value before (`None` = the
    /// attribute was absent).
    pub(super) fn queue_attribute(
        &mut self,
        document: &Document,
        target: NodeId,
        name: &str,
        old: Option<String>,
    ) {
        if self.idle() {
            return;
        }
        self.queue(
            document,
            Record {
                kind: Kind::Attributes,
                target: target.raw(),
                added: Vec::new(),
                removed: Vec::new(),
                previous: None,
                next: None,
                attribute: Some(name.to_string()),
                old_value: old,
            },
        );
    }

    pub(super) fn queue_character_data(
        &mut self,
        document: &Document,
        target: NodeId,
        old: String,
    ) {
        if self.idle() {
            return;
        }
        self.queue(
            document,
            Record {
                kind: Kind::CharacterData,
                target: target.raw(),
                added: Vec::new(),
                removed: Vec::new(),
                previous: None,
                next: None,
                attribute: None,
                old_value: Some(old),
            },
        );
    }

    /// Whether a delivery microtask must be queued now (and mark it).
    fn needs_microtask(&mut self) -> bool {
        let wanted = std::mem::take(&mut self.wants_schedule);
        if wanted && !self.scheduled {
            self.scheduled = true;
            return true;
        }
        false
    }
}

/// After a hook released the DOM borrow: queue the delivery microtask if
/// a record was queued and none is pending ("queue a mutation observer
/// microtask").
pub(super) fn schedule(ctx: &Ctx<'_>, observers: &SharedObservers) {
    if !observers.borrow_mut().needs_microtask() {
        return;
    }
    if let Ok(queue) = ctx.globals().get::<_, Function<'_>>("__mb_mo_schedule") {
        let _ = crate::js::survey_hooks::keep_stop(ctx, queue.call::<_, ()>(()));
    }
}

/// A node's previous and next siblings (`None` past either end or for a
/// parentless node).
pub(super) fn siblings(document: &Document, id: NodeId) -> (Option<NodeId>, Option<NodeId>) {
    let Some(parent) = document.get(id).and_then(|n| n.parent) else {
        return (None, None);
    };
    let Some(kids) = document.get(parent).map(|p| &p.children) else {
        return (None, None);
    };
    let Some(pos) = kids.iter().position(|k| *k == id) else {
        return (None, None);
    };
    let previous = pos.checked_sub(1).map(|i| kids[i]);
    (previous, kids.get(pos + 1).copied())
}

/// The record list as JSON (`[[type, target, added, removed, previous,
/// next, attributeName, oldValue], …]`) — one string across the bridge,
/// parsed by the bootstrap's captured `JSON.parse`.
fn records_json(records: &[Record]) -> String {
    let mut out = String::from("[");
    for (i, r) in records.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        json_string(&mut out, r.kind.name());
        out.push_str(&format!(",{},", r.target));
        json_ids(&mut out, &r.added);
        out.push(',');
        json_ids(&mut out, &r.removed);
        out.push(',');
        json_opt_id(&mut out, r.previous);
        out.push(',');
        json_opt_id(&mut out, r.next);
        out.push(',');
        json_opt_string(&mut out, r.attribute.as_deref());
        out.push(',');
        json_opt_string(&mut out, r.old_value.as_deref());
        out.push(']');
    }
    out.push(']');
    out
}

fn json_ids(out: &mut String, ids: &[u32]) {
    out.push('[');
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&id.to_string());
    }
    out.push(']');
}

fn json_opt_id(out: &mut String, id: Option<u32>) {
    match id {
        Some(id) => out.push_str(&id.to_string()),
        None => out.push_str("null"),
    }
}

fn json_opt_string(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => json_string(out, s),
        None => out.push_str("null"),
    }
}

fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

const MUTATION_BOOT: &str = include_str!("boot/mutation_boot.js");

pub(super) fn register_mutation_observer(ctx: &Ctx<'_>, observers: SharedObservers) -> Result<()> {
    let globals = ctx.globals();

    let mo = observers.clone();
    globals.set(
        "__mb_mo_create",
        Func::from(move || -> u32 { mo.borrow_mut().create() }),
    )?;

    // (observer, target — `-1` for the document, options as flags +
    // filter). Flags: childList 1, attributes 2, characterData 4,
    // subtree 8, attributeOldValue 16, characterDataOldValue 32.
    let mo = observers.clone();
    globals.set(
        "__mb_mo_observe",
        Func::from(
            move |ctx: Ctx<'_>,
                  observer: u32,
                  target: i64,
                  flags: u32,
                  filter: Option<Vec<String>>|
                  -> Result<()> {
                let key = match u32::try_from(target) {
                    Ok(id) if id != DOCUMENT_KEY => id,
                    _ if target == -1 => DOCUMENT_KEY,
                    _ => return Err(Exception::throw_type(&ctx, "observe: not a node")),
                };
                let options = Options {
                    child_list: flags & 1 != 0,
                    attributes: flags & 2 != 0,
                    character_data: flags & 4 != 0,
                    subtree: flags & 8 != 0,
                    attribute_old_value: flags & 16 != 0,
                    character_data_old_value: flags & 32 != 0,
                    attribute_filter: filter,
                };
                mo.borrow_mut().observe(observer, key, options);
                Ok(())
            },
        ),
    )?;

    let mo = observers.clone();
    globals.set(
        "__mb_mo_disconnect",
        Func::from(move |observer: u32| mo.borrow_mut().disconnect(observer)),
    )?;

    let mo = observers.clone();
    globals.set(
        "__mb_mo_take",
        Func::from(move |observer: u32| -> String {
            let records = mo.borrow_mut().take(observer);
            records_json(&records)
        }),
    )?;

    // The notify microtask: the observers to call (creation order), or
    // `null` past the delivery cap.
    let mo = observers;
    globals.set(
        "__mb_mo_begin",
        Func::from(move || -> Option<Vec<u32>> { mo.borrow_mut().begin_delivery() }),
    )?;

    ctx.eval::<(), _>(MUTATION_BOOT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observers() -> MutationObservers {
        MutationObservers::new(Rc::new(RefCell::new(Vec::new())))
    }

    #[test]
    fn records_json_escapes_strings_and_writes_nulls() {
        let json = records_json(&[Record {
            kind: Kind::Attributes,
            target: 7,
            added: vec![],
            removed: vec![1, 2],
            previous: None,
            next: Some(3),
            attribute: Some("data-x".into()),
            old_value: Some("a\"b\\\n\u{1}".into()),
        }]);
        assert_eq!(
            json,
            r#"[["attributes",7,[],[1,2],null,3,"data-x","a\"b\\\n\u0001"]]"#
        );
    }

    #[test]
    fn per_observer_queue_drops_the_oldest_past_the_cap() {
        let mut document = Document::new();
        let el = document.create_element("div", Default::default());
        let mut mo = observers();
        let id = mo.create();
        mo.observe(
            id,
            el.raw(),
            Options {
                attributes: true,
                ..Options::default()
            },
        );
        for i in 0..MAX_RECORDS_PER_OBSERVER + 5 {
            mo.queue_attribute(&document, el, "n", Some(i.to_string()));
        }
        let records = mo.take(id);
        assert_eq!(records.len(), MAX_RECORDS_PER_OBSERVER);
        assert_eq!(mo.console.borrow().len(), 1);
    }
}
