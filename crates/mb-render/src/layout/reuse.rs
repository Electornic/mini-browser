// What a cross-frame layout cache could take from the last frame (compat
// round 9 2단계 C0 — a diagnostic; nothing is reused yet).
//
// A frame whose changes have no layout boundary above them lays the whole
// page out again (`view::partial`). Most of that time is the measure
// callback: the legacy layout of each taffy boundary leaf. A leaf whose
// styled subtree is the same as last frame's — no change inside it, none
// above it that the change walk stopped at — would lay out the same for
// the same inputs, so a cache keyed by the leaf could hand its old box
// back. Under `MB_PROFILE` the view says which nodes changed
// ([`with_changed`]) and `layout_via_taffy` prints how the measure time
// splits between such clean leaves and the rest.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use super::BoxKey;
use crate::dom::NodeType;
use crate::style::StyledNode;

/// Where the new styled tree differs from the old (`view::partial`'s
/// sites).
#[derive(Default)]
pub struct Changed {
    /// Every node at or above a site.
    pub chain: HashSet<BoxKey>,
    /// The sites below which the change walk did not look (own values or
    /// children changed): whatever is under them may differ too.
    pub blocking: HashSet<BoxKey>,
}

#[derive(Default)]
struct Leaf {
    clean: bool,
    nanos: u64,
    calls: u64,
    name: String,
}

std::thread_local! {
    static CHANGED: RefCell<Option<Changed>> = const { RefCell::new(None) };
    static UNDER_BLOCKING: Cell<bool> = const { Cell::new(false) };
    static LEAVES: RefCell<Vec<Leaf>> = const { RefCell::new(Vec::new()) };
}

/// Run `layout` with `changed` known to the taffy bridge.
pub fn with_changed<R>(changed: Changed, layout: impl FnOnce() -> R) -> R {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            CHANGED.with(|c| *c.borrow_mut() = None);
            LEAVES.with(|l| l.borrow_mut().clear());
            UNDER_BLOCKING.with(|u| u.set(false));
        }
    }
    CHANGED.with(|c| *c.borrow_mut() = Some(changed));
    let _clear = Clear;
    layout()
}

fn active() -> bool {
    CHANGED.with(|c| c.borrow().is_some())
}

/// Build `node`'s children with "under a blocking site" set when `node`
/// is one.
pub(super) fn below<R>(node: &StyledNode, build: impl FnOnce() -> R) -> R {
    let blocking = CHANGED.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|c| c.blocking.contains(&BoxKey::of(node)))
    });
    if !blocking {
        return build();
    }
    let before = UNDER_BLOCKING.with(|u| u.replace(true));
    let out = build();
    UNDER_BLOCKING.with(|u| u.set(before));
    out
}

/// A new boundary leaf holding `nodes`: its index for [`note`], `None`
/// when nothing is being watched.
pub(super) fn leaf<'a>(nodes: impl IntoIterator<Item = &'a StyledNode>) -> Option<usize> {
    if !active() {
        return None;
    }
    let nodes: Vec<&StyledNode> = nodes.into_iter().collect();
    let under = UNDER_BLOCKING.with(Cell::get);
    let clean = !under
        && CHANGED.with(|c| {
            let c = c.borrow();
            let c = c.as_ref().expect("active");
            nodes.iter().all(|n| !c.chain.contains(&BoxKey::of(n)))
        });
    let name = nodes.first().map_or_else(String::new, |n| name_of(n));
    let name = if nodes.len() > 1 {
        format!("{name} (+{} more)", nodes.len() - 1)
    } else {
        name
    };
    Some(LEAVES.with(|l| {
        let mut l = l.borrow_mut();
        l.push(Leaf {
            clean,
            name,
            ..Leaf::default()
        });
        l.len() - 1
    }))
}

/// One measure of leaf `index` took `nanos`.
pub(super) fn note(index: Option<usize>, nanos: u64) {
    let Some(index) = index else {
        return;
    };
    LEAVES.with(|l| {
        if let Some(leaf) = l.borrow_mut().get_mut(index) {
            leaf.nanos += nanos;
            leaf.calls += 1;
        }
    });
}

/// The profile line for the layout that just ran, `None` when nothing was
/// watched.
pub(super) fn report() -> Option<String> {
    if !active() {
        return None;
    }
    LEAVES.with(|l| {
        let l = l.borrow();
        let ms = |n: u64| n as f64 / 1_000_000.0;
        let (mut clean, mut dirty) = ((0, 0u64, 0u64), (0, 0u64, 0u64));
        for leaf in l.iter().filter(|leaf| leaf.calls > 0) {
            let side = if leaf.clean { &mut clean } else { &mut dirty };
            side.0 += 1;
            side.1 += leaf.nanos;
            side.2 += leaf.calls;
        }
        let largest = |want: bool| {
            l.iter()
                .filter(|leaf| leaf.clean == want && leaf.calls > 0)
                .max_by_key(|leaf| leaf.nanos)
                .map_or_else(String::new, |leaf| {
                    format!(" largest {} ({:.1}ms)", leaf.name, ms(leaf.nanos))
                })
        };
        Some(format!(
            "clean leaves {} ({:.1}ms, {} measures){} changed leaves {} ({:.1}ms, {} measures){}",
            clean.0,
            ms(clean.1),
            clean.2,
            largest(true),
            dirty.0,
            ms(dirty.1),
            dirty.2,
            largest(false),
        ))
    })
}

/// `tag#id.class` (two classes at most), `#text` for text.
fn name_of(node: &StyledNode) -> String {
    match &node.node_type {
        NodeType::Element(element) => {
            let mut name = element.tag_name.to_ascii_lowercase();
            if let Some(id) = element.attributes.get("id") {
                name.push('#');
                name.push_str(id);
            }
            if let Some(class) = element.attributes.get("class") {
                for class in class.split_whitespace().take(2) {
                    name.push('.');
                    name.push_str(class);
                }
            }
            name
        }
        NodeType::Text(_) => "#text".into(),
        _ => "#node".into(),
    }
}
