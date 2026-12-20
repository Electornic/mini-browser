//! CSS counters and list markers (compat round 6 3c, D6 A).
//!
//! One [`CounterState`] per style pass (on `Cascade`), walked with the
//! element tree in document order. Entering an element applies CSS Lists 3
//! §4.4 in the spec's order — `counter-reset`, then `counter-increment`
//! (with a list item's implicit `list-item` step), then `counter-set` —
//! then its `::before` reads and changes the counters, then the children,
//! then `::after`; leaving drops the counters its children made. A counter
//! made by an element is in scope for it, its descendants and its
//! following siblings and theirs: it stays on the stack until the parent
//! is left. `display: none` subtrees count nothing; `display: contents`
//! counts.
//!
//! The HTML list defaults are applied here rather than as UA declarations,
//! so computed maps don't change: `ol, ul, menu, dir { counter-reset:
//! list-item }` (with `start`/`reversed`) unless the author set a
//! `counter-reset`, `li[value]` as `counter-set: list-item <value>` unless
//! the author set a `counter-set`, and `list-style-type` (disc → circle →
//! square by list nesting, decimal for `ol`) unless an author value is in
//! force. A "list item" is an element whose `display` is `list-item`, or an
//! `<li>` with no `display` (the engine has no UA `li { display:
//! list-item }`; layout treats both as blocks).
//!
//! A list item's marker is text only — the observation reads it before the
//! item's text; nothing is drawn (D6: `::marker` boxes are round 7).

use crate::css::{ContentItem, CounterChange, Value};
use crate::dom::{Document, NodeId, NodeType};

use super::PropertyMap;

/// More counters than this alive at once (a page resetting thousands of
/// distinct names): new ones aren't made, and reads of them say 0.
const MAX_INSTANCES: usize = 1_000;

/// The counters of one style pass.
#[derive(Debug, Default)]
pub(crate) struct CounterState {
    /// Counters in scope, outermost first.
    instances: Vec<Instance>,
    /// The list style in force for each open element (the inherited
    /// `list-style-type`/`-image` with the UA's list defaults).
    lists: Vec<ListStyle>,
    /// How many open elements are `ol`/`ul`/`menu`/`dir` (`ul` nesting
    /// picks disc, circle or square).
    list_depth: usize,
    /// How deep inside a `display: none` element the walk is.
    hidden: usize,
    /// Elements whose `::before`/`::after` changed or read a counter, or
    /// read an attribute, this pass (compat round 8 3단계: a partial pass
    /// matches these again — their pseudo-elements' counters and
    /// attributes can't be replayed from what it keeps).
    pub(crate) pseudo_hosts: std::collections::HashSet<NodeId>,
    /// A pseudo-element changed or read a counter in this pass (not only
    /// an attribute) — what a pass the counters don't reach can't replay
    /// (compat round 9 1c).
    pub(crate) pseudo_counted: bool,
}

#[derive(Debug)]
struct Instance {
    name: String,
    value: i32,
    reversed: bool,
    /// The parent of the element (or the host of the pseudo-element) that
    /// made it: siblings replace each other's counters of a name, and it
    /// goes when that parent is left.
    parent: Option<NodeId>,
}

/// `list-style-type` and `list-style-image` in force — inherited apart.
#[derive(Debug, Clone, PartialEq)]
struct ListStyle {
    kind: MarkerKind,
    /// `list-style-image` is an image: the marker is a picture, no text.
    image: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum MarkerKind {
    None,
    /// A counter style name (`disc`, `decimal`, `lower-roman`, …).
    Named(String),
    /// A `<string>` marker.
    Text(String),
}

/// What [`CounterState::leave`] needs to undo an [`CounterState::enter`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entered {
    instances: usize,
    hidden: bool,
    element: bool,
    list: bool,
}

/// An element entering the walk: its computed values and what it is.
pub(crate) struct Entering<'a> {
    pub document: &'a Document,
    pub node_id: NodeId,
    pub values: &'a PropertyMap,
    pub display_none: bool,
}

impl CounterState {
    /// Enter a node: an element's counter changes, list defaults and list
    /// style. Returns the undo mark and the element's marker text.
    pub(crate) fn enter(&mut self, entering: &Entering<'_>) -> (Entered, Option<String>) {
        let node = entering.document.get(entering.node_id);
        let Some(NodeType::Element(element)) = node.map(|n| &n.node_type) else {
            return (
                Entered {
                    instances: self.instances.len(),
                    hidden: false,
                    element: false,
                    list: false,
                },
                None,
            );
        };
        if self.hidden > 0 || entering.display_none {
            self.hidden += 1;
            return (
                Entered {
                    instances: self.instances.len(),
                    hidden: true,
                    element: false,
                    list: false,
                },
                None,
            );
        }
        let parent = node.and_then(|n| n.parent);
        let values = entering.values;
        let tag = element.tag_name.as_str();
        let list_container = matches!(tag, "ol" | "ul" | "menu" | "dir");
        let list_item = match values.get("display") {
            Some(Value::Keyword(display)) => display.eq_ignore_ascii_case("list-item"),
            None => tag == "li",
            Some(_) => false,
        };

        // counter-reset (the author's, else the list default).
        match values.get("counter-reset") {
            Some(Value::CounterChanges(changes)) => {
                for change in changes {
                    let value = if change.reversed && !change.explicit {
                        reversed_start(entering.document, entering.node_id, None)
                    } else {
                        change.value
                    };
                    self.instantiate(&change.name, value, change.reversed, parent);
                }
            }
            Some(_) => {}
            None if list_container => {
                let start = element
                    .attributes
                    .get("start")
                    .and_then(|s| s.trim().parse::<i32>().ok());
                if tag == "ol" && element.attributes.contains_key("reversed") {
                    let value = reversed_start(entering.document, entering.node_id, start);
                    self.instantiate("list-item", value, true, parent);
                } else {
                    let value = start.map_or(0, |s| s.saturating_sub(1));
                    self.instantiate("list-item", value, false, parent);
                }
            }
            None => {}
        }
        // counter-increment, with a list item's implicit `list-item` step
        // unless the author named `list-item` themselves.
        let increments = changes_of(values, "counter-increment");
        for change in increments {
            self.increment(&change.name, change.value, parent);
        }
        if list_item && !increments.iter().any(|c| c.name == "list-item") {
            let step = if self.innermost("list-item").is_some_and(|i| i.reversed) {
                -1
            } else {
                1
            };
            self.increment("list-item", step, parent);
        }
        // counter-set (the author's, else `li[value]`).
        match values.get("counter-set") {
            Some(Value::CounterChanges(changes)) => {
                for change in changes {
                    self.set(&change.name, change.value, parent);
                }
            }
            Some(_) => {}
            None if tag == "li" => {
                if let Some(value) = element
                    .attributes
                    .get("value")
                    .and_then(|v| v.trim().parse::<i32>().ok())
                {
                    self.set("list-item", value, parent);
                }
            }
            None => {}
        }

        let list = self.list_style(values, tag, list_container);
        let marker = list_item.then(|| self.marker_text(&list)).flatten();
        self.lists.push(list);
        if list_container {
            self.list_depth += 1;
        }
        (
            Entered {
                instances: self.instances.len(),
                hidden: false,
                element: true,
                list: list_container,
            },
            marker,
        )
    }

    /// Leave a node entered with [`CounterState::enter`]: drop the counters
    /// its children (and pseudo-elements) made.
    pub(crate) fn leave(&mut self, entered: Entered) {
        if entered.hidden {
            self.hidden -= 1;
            return;
        }
        if !entered.element {
            return;
        }
        self.instances.truncate(entered.instances);
        self.lists.pop();
        if entered.list {
            self.list_depth -= 1;
        }
    }

    /// A `::before`/`::after` box's own counter changes — it is a child of
    /// `host` (first or last).
    pub(crate) fn apply_pseudo(&mut self, values: &PropertyMap, host: NodeId) {
        // Noted even while hidden: showing the subtree again may keep this
        // host as it was, and its counter changes must still run.
        if ["counter-reset", "counter-increment", "counter-set"]
            .iter()
            .any(|name| values.contains_key(*name))
        {
            self.pseudo_hosts.insert(host);
            self.pseudo_counted = true;
        }
        if self.hidden > 0 {
            return;
        }
        let parent = Some(host);
        if let Some(Value::CounterChanges(changes)) = values.get("counter-reset") {
            for change in changes {
                self.instantiate(&change.name, change.value, change.reversed, parent);
            }
        }
        for change in changes_of(values, "counter-increment") {
            self.increment(&change.name, change.value, parent);
        }
        if let Some(Value::CounterChanges(changes)) = values.get("counter-set") {
            for change in changes {
                self.set(&change.name, change.value, parent);
            }
        }
    }

    /// `content` with its `counter()`/`counters()` turned into text, read
    /// from a pseudo-element of `host` (a host whose content reads counters
    /// or an attribute, in `items` or the alternative text `alt`, maybe
    /// through a `var()` no sheet shows — is noted
    /// in `pseudo_hosts`). A counter not in scope is made (on
    /// the pseudo-element, value 0) as CSS Lists 3 says.
    pub(crate) fn resolve_content(
        &mut self,
        items: &[ContentItem],
        alt: Option<&[ContentItem]>,
        host: NodeId,
    ) -> Vec<ContentItem> {
        if items.iter().chain(alt.into_iter().flatten()).any(|item| {
            matches!(
                item,
                ContentItem::Counter { .. } | ContentItem::Counters { .. } | ContentItem::Attr(_)
            )
        }) {
            self.pseudo_hosts.insert(host);
        }
        if items.iter().chain(alt.into_iter().flatten()).any(|item| {
            matches!(
                item,
                ContentItem::Counter { .. } | ContentItem::Counters { .. }
            )
        }) {
            self.pseudo_counted = true;
        }
        items
            .iter()
            .map(|item| match item {
                ContentItem::Counter { name, style } => {
                    if self.innermost(name).is_none() {
                        self.instantiate(name, 0, false, Some(host));
                    }
                    let value = self.innermost(name).map_or(0, |i| i.value);
                    ContentItem::Text(format_counter(value, style))
                }
                ContentItem::Counters {
                    name,
                    separator,
                    style,
                } => {
                    if self.innermost(name).is_none() {
                        self.instantiate(name, 0, false, Some(host));
                    }
                    let text = self
                        .instances
                        .iter()
                        .filter(|i| i.name == *name)
                        .map(|i| format_counter(i.value, style))
                        .collect::<Vec<_>>()
                        .join(separator);
                    ContentItem::Text(text)
                }
                other => other.clone(),
            })
            .collect()
    }

    fn innermost(&self, name: &str) -> Option<&Instance> {
        self.instances.iter().rev().find(|i| i.name == name)
    }

    /// CSS Lists 3 "instantiate a counter": a counter of the name made by
    /// this element or a previous sibling is replaced, not nested.
    fn instantiate(&mut self, name: &str, value: i32, reversed: bool, parent: Option<NodeId>) {
        if let Some(index) = self.instances.iter().rposition(|i| i.name == name)
            && self.instances[index].parent == parent
        {
            self.instances.remove(index);
        }
        if self.instances.len() >= MAX_INSTANCES {
            return;
        }
        self.instances.push(Instance {
            name: name.to_string(),
            value,
            reversed,
            parent,
        });
    }

    fn increment(&mut self, name: &str, by: i32, parent: Option<NodeId>) {
        if self.innermost(name).is_none() {
            self.instantiate(name, 0, false, parent);
        }
        if let Some(instance) = self.instances.iter_mut().rev().find(|i| i.name == name) {
            instance.value = instance.value.saturating_add(by);
        }
    }

    fn set(&mut self, name: &str, value: i32, parent: Option<NodeId>) {
        if self.innermost(name).is_none() {
            self.instantiate(name, 0, false, parent);
        }
        if let Some(instance) = self.instances.iter_mut().rev().find(|i| i.name == name) {
            instance.value = value;
        }
    }

    /// The list style in force on an element: its own `list-style-type`
    /// and `list-style-image` when set, else the UA list default on a list
    /// container (type only), else the parent's.
    fn list_style(&self, values: &PropertyMap, tag: &str, list_container: bool) -> ListStyle {
        let inherited = self.lists.last().cloned().unwrap_or(ListStyle {
            kind: MarkerKind::Named("disc".into()),
            image: false,
        });
        let image = match values.get("list-style-image") {
            Some(Value::ImageUrl(_) | Value::Gradient(_)) => true,
            Some(Value::Keyword(k)) if k.eq_ignore_ascii_case("none") => false,
            _ => inherited.image,
        };
        let own = match values.get("list-style-type") {
            Some(Value::Keyword(k)) if k == "none" => Some(MarkerKind::None),
            Some(Value::Keyword(k)) => Some(MarkerKind::Named(k.clone())),
            Some(Value::Content(content)) => match content.items.as_slice() {
                [ContentItem::Text(text)] => Some(MarkerKind::Text(text.clone())),
                _ => None,
            },
            _ => None,
        };
        let kind = own.unwrap_or_else(|| match tag {
            "ol" => MarkerKind::Named("decimal".into()),
            _ if list_container => MarkerKind::Named(
                match self.list_depth {
                    0 => "disc",
                    1 => "circle",
                    _ => "square",
                }
                .into(),
            ),
            _ => inherited.kind,
        });
        ListStyle { kind, image }
    }

    fn marker_text(&self, list: &ListStyle) -> Option<String> {
        if list.image {
            return None;
        }
        match &list.kind {
            MarkerKind::None => None,
            MarkerKind::Text(text) => (!text.is_empty()).then(|| text.clone()),
            MarkerKind::Named(name) => {
                if let Some(symbol) = symbol(name) {
                    return Some(format!("{symbol} "));
                }
                let value = self.innermost("list-item").map_or(0, |i| i.value);
                Some(format!("{}. ", format_counter(value, name)))
            }
        }
    }
}

fn changes_of<'a>(values: &'a PropertyMap, name: &str) -> &'a [CounterChange] {
    match values.get(name) {
        Some(Value::CounterChanges(changes)) => changes,
        _ => &[],
    }
}

/// A reversed list's first value plus one (each item steps down first):
/// `start + 1`, or the number of its `<li>` children plus one.
fn reversed_start(document: &Document, list: NodeId, start: Option<i32>) -> i32 {
    if let Some(start) = start {
        return start.saturating_add(1);
    }
    let items = document.get(list).map_or(0, |node| {
        node.children
            .iter()
            .filter(|&&child| {
                matches!(document.get(child).map(|n| &n.node_type),
                    Some(NodeType::Element(e)) if e.tag_name == "li")
            })
            .count()
    });
    i32::try_from(items).unwrap_or(i32::MAX).saturating_add(1)
}

/// The glyph of a symbolic counter style.
fn symbol(style: &str) -> Option<&'static str> {
    match style {
        "disc" => Some("\u{2022}"),
        "circle" => Some("\u{25E6}"),
        "square" => Some("\u{25AA}"),
        _ => None,
    }
}

/// A counter value in a counter style (CSS Counter Styles 3's predefined
/// styles this engine knows; any other name — `@counter-style` included —
/// is `decimal`). Out-of-range values fall back to `decimal`, as the
/// styles' ranges say.
pub(crate) fn format_counter(value: i32, style: &str) -> String {
    if let Some(symbol) = symbol(style) {
        return symbol.to_string();
    }
    match style {
        "none" => String::new(),
        "decimal-leading-zero" if (-9..=9).contains(&value) => {
            if value < 0 {
                format!("-0{}", -value)
            } else {
                format!("0{value}")
            }
        }
        "lower-alpha" | "lower-latin" if value >= 1 => alphabetic(value, &LATIN_LOWER),
        "upper-alpha" | "upper-latin" if value >= 1 => alphabetic(value, &LATIN_UPPER),
        "lower-greek" if value >= 1 => alphabetic(value, &GREEK_LOWER),
        "lower-roman" if (1..=3999).contains(&value) => roman(value).to_ascii_lowercase(),
        "upper-roman" if (1..=3999).contains(&value) => roman(value),
        _ => value.to_string(),
    }
}

const LATIN_LOWER: [char; 26] = [
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z',
];
const LATIN_UPPER: [char; 26] = [
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S',
    'T', 'U', 'V', 'W', 'X', 'Y', 'Z',
];
const GREEK_LOWER: [char; 24] = [
    'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ', 'τ',
    'υ', 'φ', 'χ', 'ψ', 'ω',
];

/// The `alphabetic` system: 1 = a, 26 = z, 27 = aa.
fn alphabetic(value: i32, symbols: &[char]) -> String {
    let base = symbols.len() as i64;
    let mut n = i64::from(value);
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(symbols[(n % base) as usize]);
        n /= base;
    }
    out.iter().rev().collect()
}

fn roman(value: i32) -> String {
    const TABLE: [(i32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut n = value;
    let mut out = String::new();
    for (amount, numeral) in TABLE {
        while n >= amount {
            out.push_str(numeral);
            n -= amount;
        }
    }
    out
}
