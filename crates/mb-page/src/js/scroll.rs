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

const SCROLL_BOOT: &str = r#"
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var getScroll = take('__mb_scroll_get');
    var setScroll = take('__mb_scroll_set');
    var scrollSize = take('__mb_scroll_size');
    var intoView = take('__mb_scroll_into_view');
    var boxMetrics = g.__mb_elem_box_metrics;
    var elemProto = g.HTMLElement.prototype;
    var defineProperty = Object.defineProperty;
    var doc = g.document;
    var NumberCtor = Number;
    var NaNValue = NaN;

    function num(v) {
        var n = NumberCtor(v);
        return n;
    }
    // `scrollTo(x, y)` / `scrollTo({left, top})`: the new offsets (NaN =
    // keep that axis).
    function target(args, base) {
        var x = NaNValue, y = NaNValue;
        if (args.length === 1 && args[0] !== null && typeof args[0] === 'object') {
            if (args[0].left !== undefined) x = num(args[0].left) + base[0];
            if (args[0].top !== undefined) y = num(args[0].top) + base[1];
        } else if (args.length >= 2) {
            x = num(args[0]) + base[0];
            y = num(args[1]) + base[1];
        }
        return [x, y];
    }
    function scrollFn(relative, idOf) {
        return function () {
            var id = idOf(this);
            var base = relative ? getScroll(id) : [0, 0];
            var t = target(arguments, base);
            setScroll(id, t[0], t[1]);
        };
    }
    var elemId = function (el) { return el._nodeId; };
    var pageId = function () { return -1; };

    function axisProp(name, index) {
        defineProperty(elemProto, name, {
            get: function () { return getScroll(this._nodeId)[index]; },
            set: function (v) {
                var n = num(v);
                if (index === 0) setScroll(this._nodeId, n, NaNValue);
                else setScroll(this._nodeId, NaNValue, n);
            },
            configurable: true, enumerable: true,
        });
    }
    axisProp('scrollLeft', 0);
    axisProp('scrollTop', 1);
    function sizeProp(name, index, fallback) {
        defineProperty(elemProto, name, {
            get: function () {
                var s = scrollSize(this._nodeId);
                if (s) return Math.round(s[index]);
                var m = boxMetrics(this._nodeId);
                return m ? Math.round(m[fallback]) : 0;
            },
            configurable: true, enumerable: true,
        });
    }
    // Not a scroll container: its client size (content overflow of a box
    // that doesn't scroll isn't measured — an approximation).
    sizeProp('scrollWidth', 0, 4);
    sizeProp('scrollHeight', 1, 5);
    // The root's client size is the viewport's (CSSOM View).
    defineProperty(elemProto, 'clientWidth', {
        get: function () {
            var s = scrollSize(this._nodeId);
            var m = boxMetrics(this._nodeId);
            if (s && s[4]) return Math.round(s[2]);
            return m ? Math.round(m[4]) : 0;
        },
        configurable: true, enumerable: true,
    });
    defineProperty(elemProto, 'clientHeight', {
        get: function () {
            var s = scrollSize(this._nodeId);
            var m = boxMetrics(this._nodeId);
            if (s && s[4]) return Math.round(s[3]);
            return m ? Math.round(m[5]) : 0;
        },
        configurable: true, enumerable: true,
    });
    elemProto.scrollTo = scrollFn(false, elemId);
    elemProto.scroll = elemProto.scrollTo;
    elemProto.scrollBy = scrollFn(true, elemId);
    var BLOCKS = { start: 0, center: 1, end: 2, nearest: 3 };
    elemProto.scrollIntoView = function (arg) {
        var block = 0;
        if (arg === false) block = 2;
        else if (arg !== null && typeof arg === 'object' && arg.block !== undefined) {
            var b = BLOCKS[String(arg.block)];
            if (b !== undefined) block = b;
        }
        intoView(this._nodeId, block);
    };
    // Chrome's spelling (WebKit): if needed, centred.
    elemProto.scrollIntoViewIfNeeded = function (center) {
        intoView(this._nodeId, center === false ? 3 : 1);
    };

    function pageGetter(index) {
        return { get: function () { return getScroll(-1)[index]; }, configurable: true, enumerable: true };
    }
    defineProperty(g, 'scrollX', pageGetter(0));
    defineProperty(g, 'scrollY', pageGetter(1));
    defineProperty(g, 'pageXOffset', pageGetter(0));
    defineProperty(g, 'pageYOffset', pageGetter(1));
    g.scrollTo = scrollFn(false, pageId);
    g.scroll = g.scrollTo;
    g.scrollBy = scrollFn(true, pageId);
    defineProperty(doc, 'scrollingElement', {
        get: function () { return doc.documentElement; },
        configurable: true, enumerable: true,
    });
})();
"#;
