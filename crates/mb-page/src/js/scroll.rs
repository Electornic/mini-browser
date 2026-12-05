// Scrolling as scripts see it (compat round 5 step 1c — docs/compat-
// round5.md D4 "JS"): `scrollTop` / `scrollLeft` (read and write, clamped
// to the range), `scrollHeight` / `scrollWidth`, `clientHeight` /
// `clientWidth` of the root, `scrollTo` / `scrollBy` / `scroll`,
// `scrollIntoView` (default `block: start`, a boolean argument), and on
// the page `window.scrollX/Y` / `pageXOffset/pageYOffset` / `scrollTo` /
// `scrollBy` / `scroll`, `document.scrollingElement`,
// `documentElement.scrollTop`.
//
// The scroll state lives in `BrowserState` (`view::ScrollState` + the
// page's `scroll_offset`). Scripts read a copy the host pushes every frame
// (`ScrollModel`, via `JsRuntime::set_scroll_model`) and write through it:
// a write updates the copy at once (a read right after sees it, clamped)
// and is queued; the host takes the queue after each call into JS
// (`JsRuntime::take_scroll_writes`) and applies it to the real state — the
// same "after the call returns" pattern as `location` (`sync_url_from_js`):
// a script can't reach `BrowserState` from inside a call. `scrollIntoView`
// needs layout, so it is only queued (a read in the same task sees the old
// offsets — an approximation). The `scroll` events are the host's: fired
// in the rendering step, before rAF, once per box whose offset changed.
//
// Geometry: `getBoundingClientRect` & co. read document coordinates and
// fold the page scroll and the element's scroll containers' offsets in at
// read time (`ElementRect::container`), so they follow scrolling without
// a new layout. A box with a pinned (`fixed` / `sticky`) box on its chain
// (compat round 5 4b) reads its link's shift from `link_shifts` instead.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId};

/// What scripts see of scrolling, pushed by the host each frame.
#[derive(Debug, Default)]
pub struct ScrollModel {
    /// The page's (x, y) scroll and its maximum.
    pub page: (f32, f32),
    pub page_max: (f32, f32),
    /// The page area (viewport) size and the document's scroll size.
    pub viewport: (f32, f32),
    pub document_size: (f32, f32),
    /// Each scroll container of the last layout.
    pub boxes: HashMap<NodeId, ScrollBoxModel>,
    /// The containers' offsets (absent = 0, 0).
    pub offsets: BTreeMap<NodeId, (f32, f32)>,
    /// Compat round 5 4b: this frame's shift of every link (container and
    /// pin) when the page has pins — what a box on a pinned chain moves by
    /// (`ElementRect::pin_link`). Pushed by the host each frame; a script's
    /// own scroll write shows in it from the next frame.
    pub link_shifts: HashMap<crate::layout::Link, (f32, f32)>,
    /// Writes since the host last took them.
    pub writes: Vec<ScrollWrite>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ScrollBoxModel {
    pub max: (f32, f32),
    /// `scrollWidth` / `scrollHeight` and `clientWidth` / `clientHeight`.
    pub scroll_size: (f32, f32),
    pub client_size: (f32, f32),
    /// The container it scrolls in.
    pub parent: Option<NodeId>,
}

/// A script's scroll, for the host to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollWrite {
    /// The page to this `scrollY` (x is not modelled — the page doesn't
    /// scroll sideways).
    Page(f32),
    /// A scroll container to (`scrollLeft`, `scrollTop`).
    Box(NodeId, (f32, f32)),
    /// `scrollIntoView`: the element, `block` (0 start, 1 center, 2 end,
    /// 3 nearest).
    IntoView(NodeId, u8),
}

pub type SharedScroll = Rc<RefCell<ScrollModel>>;

impl ScrollModel {
    /// How far the boxes scrolling in `container` are moved (its offset and
    /// every outer container's).
    pub fn content_shift(&self, container: Option<NodeId>) -> (f32, f32) {
        let mut shift = (0.0, 0.0);
        let mut next = container;
        let mut guard = 0;
        while let Some(id) = next {
            guard += 1;
            if guard > crate::dom::MAX_DOM_DEPTH {
                break;
            }
            let (x, y) = self.offsets.get(&id).copied().unwrap_or((0.0, 0.0));
            shift = (shift.0 + x, shift.1 + y);
            next = self.boxes.get(&id).and_then(|b| b.parent);
        }
        shift
    }
}

/// `<html>` — the scrolling element (standards mode).
fn is_root_element(document: &Document, id: NodeId) -> bool {
    document
        .get(id)
        .is_some_and(|n| n.parent.is_none() && document.roots().contains(&id))
        && document
            .element_data(id)
            .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("html"))
}

pub(super) fn register_scroll(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    model: SharedScroll,
) -> Result<()> {
    let globals = ctx.globals();
    // `id` < 0 or the root element = the page.
    let page_of = {
        let dom = dom.clone();
        move |id: i64| id < 0 || is_root_element(&dom.borrow(), NodeId::from_raw(id as u32))
    };

    let (m, page) = (model.clone(), page_of.clone());
    globals.set(
        "__mb_scroll_get",
        Func::from(move |id: i64| -> Vec<f64> {
            let model = m.borrow();
            let (x, y) = if page(id) {
                model.page
            } else {
                model
                    .offsets
                    .get(&NodeId::from_raw(id as u32))
                    .copied()
                    .unwrap_or((0.0, 0.0))
            };
            vec![f64::from(x), f64::from(y)]
        }),
    )?;

    let (m, page) = (model.clone(), page_of.clone());
    globals.set(
        "__mb_scroll_set",
        Func::from(move |id: i64, x: f64, y: f64| {
            let mut model = m.borrow_mut();
            // A non-finite axis keeps its value (Robustness 2).
            let axis = |v: f64, old: f32, max: f32| {
                if v.is_finite() {
                    (v as f32).clamp(0.0, max.max(0.0))
                } else {
                    old
                }
            };
            if page(id) {
                let new_y = axis(y, model.page.1, model.page_max.1);
                if new_y != model.page.1 {
                    model.page.1 = new_y;
                    model.writes.push(ScrollWrite::Page(new_y));
                }
                return;
            }
            let node = NodeId::from_raw(id as u32);
            let Some(info) = model.boxes.get(&node).copied() else {
                return; // not a scroll container: stays at 0
            };
            let old = model.offsets.get(&node).copied().unwrap_or((0.0, 0.0));
            let new = (axis(x, old.0, info.max.0), axis(y, old.1, info.max.1));
            if new != old {
                model.offsets.insert(node, new);
                model.writes.push(ScrollWrite::Box(node, new));
            }
        }),
    )?;

    let (m, page) = (model.clone(), page_of);
    globals.set(
        "__mb_scroll_size",
        Func::from(move |id: i64| -> Option<Vec<f64>> {
            let model = m.borrow();
            let (scroll, client) = if page(id) {
                (
                    (
                        model.document_size.0.max(model.viewport.0),
                        model.document_size.1.max(model.viewport.1),
                    ),
                    model.viewport,
                )
            } else {
                let info = model.boxes.get(&NodeId::from_raw(id as u32))?;
                (info.scroll_size, info.client_size)
            };
            Some(vec![
                f64::from(scroll.0),
                f64::from(scroll.1),
                f64::from(client.0),
                f64::from(client.1),
                if page(id) { 1.0 } else { 0.0 },
            ])
        }),
    )?;

    let m = model;
    globals.set(
        "__mb_scroll_into_view",
        Func::from(move |id: u32, block: u32| {
            let mut model = m.borrow_mut();
            if model.writes.len() < 1_000 {
                model.writes.push(ScrollWrite::IntoView(
                    NodeId::from_raw(id),
                    block.min(3) as u8,
                ));
            }
        }),
    )?;
    let _ = dom;
    ctx.eval::<(), _>(SCROLL_BOOT)
}

const SCROLL_BOOT: &str = include_str!("boot/scroll_boot.js");
