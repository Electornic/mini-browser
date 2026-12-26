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
    /// Where the page is to go on the next layout. A script's later scroll
    /// (also one to where the box is already) takes the place of what it
    /// moves.
    pub due: Option<Due>,
}

/// A place the last layout couldn't give.
#[derive(Debug, Clone, PartialEq)]
pub enum Due {
    /// The current URL's fragment.
    Fragment,
    /// Where history went back to: the last layout is too short for it.
    Kept(KeptScroll),
}

/// Where the page (`None`: it has gone on since) and its scrolled
/// containers were.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptScroll {
    pub page: Option<f32>,
    pub boxes: BTreeMap<NodeId, (f32, f32)>,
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

    /// Back to `kept`, as far as the last layout goes.
    fn go_back_to(&mut self, kept: KeptScroll) {
        self.due = None;
        let page = kept.page.unwrap_or(self.page.1);
        self.scroll_page(page.into());
        let unscrolled = self.offsets.keys().map(|&id| (id, (0.0, 0.0)));
        let mut boxes: BTreeMap<_, _> = unscrolled.collect();
        boxes.extend(&kept.boxes);
        for (id, (x, y)) in boxes {
            self.scroll_box(id, x.into(), y.into());
        }
        let there = |(id, at)| self.offsets.get(id) == Some(at);
        if self.page.1 != page || !kept.boxes.iter().all(there) {
            self.due = Some(Due::Kept(kept));
        }
    }

    /// The page stays where a script puts it now.
    fn page_is_put(&mut self) {
        match &mut self.due {
            Some(Due::Fragment) => self.due = None,
            Some(Due::Kept(kept)) => kept.page = None,
            None => {}
        }
    }

    /// So does the container `node`.
    fn box_is_put(&mut self, node: NodeId) {
        if let Some(Due::Kept(kept)) = &mut self.due {
            kept.boxes.remove(&node);
        }
    }

    /// Scroll the page to `y`: seen at once, queued for the host.
    fn scroll_page(&mut self, y: f64) {
        if !y.is_finite() {
            return; // (only the other axis was named)
        }
        self.page_is_put();
        let new_y = axis(y, self.page.1, self.page_max.1);
        if new_y != self.page.1 {
            self.page.1 = new_y;
            self.writes.push(ScrollWrite::Page(new_y));
        }
    }

    /// Scroll the container `node` to (`x`, `y`), as [`Self::scroll_page`].
    fn scroll_box(&mut self, node: NodeId, x: f64, y: f64) {
        let Some(info) = self.boxes.get(&node).copied() else {
            return; // not a scroll container: stays at 0
        };
        self.box_is_put(node);
        let old = self.offsets.get(&node).copied().unwrap_or((0.0, 0.0));
        let new = (axis(x, old.0, info.max.0), axis(y, old.1, info.max.1));
        if new != old {
            self.offsets.insert(node, new);
            self.writes.push(ScrollWrite::Box(node, new));
        }
    }
}

/// A script's new offset on one axis: within the range. A non-finite one
/// keeps the old (Robustness 2).
fn axis(v: f64, old: f32, max: f32) -> f32 {
    if v.is_finite() {
        (v as f32).clamp(0.0, max.max(0.0))
    } else {
        old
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

/// What the history stack (`boot/history_boot.js`) keeps with an entry it
/// leaves, and returns to: the page's `scrollY`, then `id, x, y` of every
/// scrolled container.
pub(super) fn register_history_scroll(ctx: &Ctx<'_>, model: SharedScroll) -> Result<()> {
    let globals = ctx.globals();
    let m = model.clone();
    globals.set(
        "__mb_scroll_keep",
        Func::from(move || -> Vec<f64> {
            let model = m.borrow();
            let mut kept = vec![f64::from(model.page.1)];
            for (id, (x, y)) in &model.offsets {
                kept.extend([f64::from(id.raw()), f64::from(*x), f64::from(*y)]);
            }
            kept
        }),
    )?;
    globals.set(
        "__mb_scroll_return",
        Func::from(move |kept: Vec<f64>| {
            let Some((&page, boxes)) = kept.split_first() else {
                return;
            };
            let boxes = boxes.as_chunks::<3>().0.iter();
            let boxes = boxes
                .map(|&[id, x, y]| (NodeId::from_raw(id as u32), (x as f32, y as f32)))
                .collect();
            let page = Some(page as f32);
            model.borrow_mut().go_back_to(KeptScroll { page, boxes });
        }),
    )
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
            if page(id) {
                model.scroll_page(y);
            } else {
                model.scroll_box(NodeId::from_raw(id as u32), x, y);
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
            let node = NodeId::from_raw(id);
            // It says where all it scrolls in is to be. (`nearest` only
            // moves what doesn't show.)
            if block < 3 && model.due.is_some() {
                model.page_is_put();
                let dom = dom.borrow();
                let mut next = dom.get(node).and_then(|n| n.parent);
                while let Some(id) = next {
                    model.box_is_put(id);
                    next = dom.get(id).and_then(|n| n.parent);
                }
            }
            if model.writes.len() < 1_000 {
                model
                    .writes
                    .push(ScrollWrite::IntoView(node, block.min(3) as u8));
            }
        }),
    )?;
    ctx.eval::<(), _>(SCROLL_BOOT)
}

const SCROLL_BOOT: &str = include_str!("boot/scroll_boot.js");
