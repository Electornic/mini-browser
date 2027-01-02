// `getComputedStyle` (compat round 4 step 2b — off-table API 2/6: microsoft's
// first error, korea-kr's later line). The values come from the engine's own
// style pass (`style::style_tree_with_state`, the cascade + inheritance the
// renderer uses), run on demand against the same sheets — the page's linked
// CSS and its live `<style>` text — and the page area `@media` sees. Like
// Chrome's forced style recalc, a read after a DOM change sees the change:
// the pass is cached by document revision, sheets and viewport, so a page
// that only reads pays for one pass.
//
// Kept simple on purpose:
// - interaction state (`:hover`/`:focus`) is not applied to the on-demand
//   pass;
// - `width`/`height` of a box are its used content size from the last
//   layout (one-frame lag, like `getBoundingClientRect`); without a box
//   they are `auto`;
// - a property the map doesn't hold reads as its initial value for a small
//   common set (`display`, `position`, `visibility`, …), else "";
// - value kinds without a serialiser here (transforms, gradients,
//   shadows, grid tracks) read as "";
// - pseudo-elements (`getComputedStyle(el, '::before')`) read "" — the
//   engine matches no pseudo-element;
// - a node outside the document (detached, or not under the styled root)
//   reads "" for everything, as in Chrome;
// - custom properties (`--x`) read "" (they are a scope chain, not in the
//   computed map — AGENTS.md).

use super::util::Text;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::ElementRect;
use super::platform::SharedViewport;
use crate::css::{self, Unit, Value};
use crate::dom::{Document, NodeId, NodeType};
use crate::style::{self, InteractionState, PropertyMap, StyledNode};

/// What the on-demand style pass needs besides the document.
#[derive(Default)]
pub(super) struct ComputedStyles {
    /// The install-time base sheet (`JsRuntime::set_page_css`) — first in
    /// the sheet list.
    page_css: String,
    links: super::links::SharedLinkSheets,
    /// The document-order sheet list (round 5 3c2 — `sheet_list.rs`, the
    /// view's list built the same way) and what it was built from.
    list: super::sheet_list::SheetList,
    sheets: Vec<css::Stylesheet>,
    cache: Option<Cached>,
    /// Whether some sheet declares `direction`, as of a document revision.
    directed: Option<(u64, bool)>,
}

struct Cached {
    revision: u64,
    viewport: css::media::MediaContext,
    styled: StyledNode,
    /// NodeId → child-index path from `styled`.
    index: HashMap<NodeId, Vec<usize>>,
}

pub(super) type SharedComputedStyles = Rc<RefCell<ComputedStyles>>;

impl ComputedStyles {
    pub(super) fn set_page_css(&mut self, text: String) {
        self.page_css = text;
        self.list.clear();
        self.cache = None;
        self.directed = None;
    }

    pub(super) fn set_link_sheets(&mut self, links: super::links::SharedLinkSheets) {
        self.links = links;
        self.list.clear();
        self.cache = None;
        self.directed = None;
    }

    /// `id`'s computed `color`; `None` outside the styled document.
    pub(super) fn color(
        &mut self,
        document: &Document,
        viewport: css::media::MediaContext,
        id: NodeId,
    ) -> Option<css::Color> {
        match self.values(document, viewport, id)?.get("color") {
            Some(Value::Color(color)) => Some(*color),
            _ => Some(css::Color::BLACK),
        }
    }

    /// The `font-size` of `id` and of its document's root element, px.
    /// `None` outside the document.
    pub(super) fn font_sizes(
        &mut self,
        document: &Document,
        viewport: css::media::MediaContext,
        id: NodeId,
    ) -> Option<(f32, f32)> {
        let mut size = |id| match self.values(document, viewport, id)?.get("font-size") {
            Some(&Value::Length(px, css::Unit::Px)) => Some(px),
            _ => None,
        };
        let own = size(id)?;
        let root = document.roots().last().copied().and_then(size);
        Some((own, root.unwrap_or(16.0)))
    }

    /// Whether text in `id` runs right to left: what the nearest element with
    /// a `direction` or a `dir` says. The style pass doesn't inherit
    /// `direction`, and is only run for it on a page that uses it.
    pub(super) fn is_rtl(
        &mut self,
        document: &Document,
        viewport: css::media::MediaContext,
        id: NodeId,
    ) -> bool {
        let in_sheets = self.sheets_set_direction(document);
        let mut at = Some(id);
        while let Some(id) = at {
            let attribute = |name: &str| document.element_data(id)?.attributes.get(name);
            let styled = in_sheets || attribute("style").is_some_and(|s| s.contains("direction"));
            let value = styled
                .then(|| self.values(document, viewport, id)?.get("direction"))
                .flatten();
            let direction = match value {
                Some(Value::Keyword(keyword)) => Some(keyword.to_ascii_lowercase()),
                _ => attribute("dir").map(|dir| dir.trim().to_ascii_lowercase()),
            };
            match direction.as_deref() {
                Some("rtl") => return true,
                Some("ltr") => return false,
                Some("auto") => return crate::dom_select::direction(document, id),
                _ => at = document.flat_parent(id),
            }
        }
        false
    }

    fn sheets_set_direction(&mut self, document: &Document) -> bool {
        let revision = document.revision();
        if self.directed.is_none_or(|(at, _)| at != revision) {
            self.refresh_sheets(document);
            let directed = match self.directed {
                Some((_, directed)) => directed,
                None => {
                    let rules = self.sheets.iter().flat_map(|sheet| &sheet.rules);
                    rules
                        .flat_map(|rule| &rule.declarations)
                        .any(|declaration| declaration.name == "direction")
                }
            };
            self.directed = Some((revision, directed));
        }
        self.directed.is_some_and(|(_, directed)| directed)
    }

    fn refresh_sheets(&mut self, document: &Document) {
        let changed = self.list.refresh(
            &mut self.sheets,
            &self.page_css,
            document,
            &self.links.borrow(),
        );
        if changed {
            self.directed = None;
        }
    }

    fn values<'a>(
        &'a mut self,
        document: &Document,
        viewport: css::media::MediaContext,
        id: NodeId,
    ) -> Option<&'a PropertyMap> {
        let revision = document.revision();
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|c| c.revision == revision && c.viewport == viewport);
        if !fresh {
            self.cache = self.restyle(document, viewport, revision);
        }
        let cached = self.cache.as_ref()?;
        let path = cached.index.get(&id)?;
        let mut node = &cached.styled;
        for &i in path {
            node = node.children.get(i)?;
        }
        Some(&node.specified_values)
    }

    fn restyle(
        &mut self,
        document: &Document,
        viewport: css::media::MediaContext,
        revision: u64,
    ) -> Option<Cached> {
        // The view styles the last root (`view::build_document_view`).
        let root = *document.roots().last()?;
        self.refresh_sheets(document);
        let styled = style::style_tree_with_state(
            document,
            root,
            &self.sheets,
            InteractionState::default(),
            &viewport,
        );
        let mut index = HashMap::new();
        let mut stack: Vec<(&StyledNode, Vec<usize>)> = vec![(&styled, Vec::new())];
        while let Some((node, path)) = stack.pop() {
            for (i, child) in node.children.iter().enumerate() {
                let mut p = path.clone();
                p.push(i);
                stack.push((child, p));
            }
            index.insert(node.node_id, path);
        }
        Some(Cached {
            revision,
            viewport,
            styled,
            index,
        })
    }
}

fn px(n: f32) -> String {
    let rounded = (n * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}px", rounded as i64)
    } else {
        format!("{rounded}px")
    }
}

fn number(n: f32) -> String {
    let rounded = (n * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// A computed value as CSSOM text; "" for kinds without a serialiser.
fn serialize(value: &Value) -> String {
    match value {
        Value::Keyword(k) => k.clone(),
        Value::Number(n) => number(*n),
        Value::Color(c) if c.a == 255 => format!("rgb({}, {}, {})", c.r, c.g, c.b),
        Value::Color(c) => {
            let a = (c.a as f32 / 255.0 * 1000.0).round() / 1000.0;
            format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, number(a))
        }
        Value::Length(n, Unit::Px) => px(*n),
        Value::Length(n, Unit::Percent) => format!("{}%", number(*n)),
        // The style pass resolves font- and viewport-relative units to px;
        // anything left is reported in its own unit.
        Value::Length(n, unit) => format!("{}{}", number(*n), format!("{unit:?}").to_lowercase()),
        _ => String::new(),
    }
}

/// A transform list as one affine `[a, b, c, d, e, f]` (source order,
/// left to right, as paint composes it — `display_list::transform_for`
/// without the origin, which a computed value leaves out).
fn compose_transform(ops: &[css::TransformOp], (w, h): (f32, f32)) -> [f32; 6] {
    use css::TransformOp;
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for op in ops {
        let n = match *op {
            TransformOp::Translate { x, y } => [1.0, 0.0, 0.0, 1.0, x, y],
            TransformOp::TranslatePercent { x, y } => {
                [1.0, 0.0, 0.0, 1.0, x / 100.0 * w, y / 100.0 * h]
            }
            TransformOp::Scale { x, y } => [x, 0.0, 0.0, y, 0.0, 0.0],
            TransformOp::Rotate(theta) => {
                let (s, c) = theta.sin_cos();
                [c, s, -s, c, 0.0, 0.0]
            }
            TransformOp::Matrix(k) => k,
        };
        m = [
            m[0] * n[0] + m[2] * n[1],
            m[1] * n[0] + m[3] * n[1],
            m[0] * n[2] + m[2] * n[3],
            m[1] * n[2] + m[3] * n[3],
            m[0] * n[4] + m[2] * n[5] + m[4],
            m[1] * n[4] + m[3] * n[5] + m[5],
        ];
    }
    m
}

/// A matrix entry the way Chrome prints it: up to six significant
/// digits, no trailing zeros, no `-0`.
fn matrix_number(v: f32) -> String {
    let v = v as f64;
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let digits = (5 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let mut text = format!("{v:.digits$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if text == "-0" { "0".into() } else { text }
}

/// HTML phrasing elements laid out inline when `display` isn't set (the
/// engine's `layout::inline::is_inline_node` list), with Chrome's
/// `inline-block` for form controls.
fn default_display(tag: &str) -> &'static str {
    match tag {
        "button" | "input" | "select" | "textarea" | "meter" | "progress" => "inline-block",
        "li" => "list-item",
        "a" | "abbr" | "b" | "bdi" | "bdo" | "big" | "br" | "canvas" | "cite" | "code" | "del"
        | "dfn" | "em" | "font" | "i" | "img" | "ins" | "kbd" | "label" | "mark" | "nobr" | "q"
        | "s" | "samp" | "small" | "span" | "strong" | "sub" | "sup" | "svg" | "time" | "tt"
        | "u" | "var" | "wbr" => "inline",
        _ => "block",
    }
}

/// Initial values for properties the computed map leaves out.
fn initial(name: &str) -> Option<&'static str> {
    Some(match name {
        "position" => "static",
        "visibility" => "visible",
        "float"
        | "clear"
        | "transform"
        | "max-width"
        | "max-height"
        | "text-transform"
        | "text-decoration-line"
        | "box-shadow"
        | "text-shadow"
        | "background-image" => "none",
        "opacity" | "flex-shrink" => "1",
        "flex-grow" | "order" => "0",
        "z-index" | "cursor" | "pointer-events" | "overflow-anchor" | "flex-basis" | "top"
        | "right" | "bottom" | "left" => "auto",
        "overflow" | "overflow-x" | "overflow-y" => "visible",
        "color" => "rgb(0, 0, 0)",
        "background-color" => "rgba(0, 0, 0, 0)",
        "font-size" => "16px",
        "font-weight" => "400",
        "font-style" => "normal",
        "line-height" | "white-space" | "letter-spacing" | "word-spacing" => "normal",
        "text-align" => "start",
        "box-sizing" => "content-box",
        "direction" => "ltr",
        "flex-direction" => "row",
        "flex-wrap" => "nowrap",
        "min-width" | "min-height" => "0px",
        "margin-top"
        | "margin-right"
        | "margin-bottom"
        | "margin-left"
        | "padding-top"
        | "padding-right"
        | "padding-bottom"
        | "padding-left"
        | "border-top-width"
        | "border-right-width"
        | "border-bottom-width"
        | "border-left-width" => "0px",
        "border-top-style" | "border-right-style" | "border-bottom-style" | "border-left-style" => {
            "none"
        }
        _ => return None,
    })
}

/// The engine's own key for a CSSOM longhand (borders keep the width under
/// `border-{side}` — AGENTS.md "테두리 키").
fn engine_key(name: &str) -> String {
    for side in ["top", "right", "bottom", "left"] {
        if name == format!("border-{side}-width") {
            return format!("border-{side}");
        }
    }
    css::properties::unprefixed(name).to_string()
}

fn edge(values: &PropertyMap, name: &str) -> f32 {
    match values.get(name) {
        Some(Value::Length(n, Unit::Px)) => *n,
        _ => 0.0,
    }
}

/// One property of `id`'s computed style; "" when there is none.
fn property(
    values: &PropertyMap,
    document: &Document,
    id: NodeId,
    rect: Option<&ElementRect>,
    name: &str,
) -> String {
    let name = name.trim().to_ascii_lowercase();
    if name.starts_with("--") || name.starts_with("-internal-") {
        return String::new();
    }
    // Resolved value of the box size: the used size of the box that
    // `box-sizing` names.
    if (name == "width" || name == "height")
        && let Some(r) = rect
        && !matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none")
    {
        let (inside, sides) = if name == "width" {
            (r.client_width, ["left", "right"])
        } else {
            (r.client_height, ["top", "bottom"])
        };
        let edges = |kind: &str| -> f32 {
            let sides = sides.iter();
            sides
                .map(|side| edge(values, &format!("{kind}-{side}")))
                .sum()
        };
        let used = match values.get("box-sizing") {
            Some(Value::Keyword(k)) if k == "border-box" => inside + edges("border"),
            _ => inside - edges("padding"),
        };
        return px(used.max(0.0));
    }
    // `overflow` is a shorthand since compat round 4 step 5a: the map holds
    // its two axes. One keyword when they agree, else `x y` (CSSOM).
    if name == "overflow" {
        let x = property(values, document, id, rect, "overflow-x");
        let y = property(values, document, id, rect, "overflow-y");
        return if x == y { x } else { format!("{x} {y}") };
    }
    // Resolved value of `transform` (compat round 7 3h — apple's gallery
    // feeds it to `new DOMMatrix(…)`): `none`, or the composed matrix as
    // `matrix(a, b, c, d, e, f)` like Chrome, percentages against the
    // border box of the last layout (0 without one). The engine is 2D:
    // a z part (`translate3d(…, z)`) is dropped, so never `matrix3d`.
    if name == "transform" {
        return match values.get("transform") {
            Some(Value::TransformList(ops)) if !ops.is_empty() => {
                let size = rect.map_or((0.0, 0.0), |r| (r.width, r.height));
                let m = compose_transform(ops, size);
                let parts: Vec<String> = m.iter().map(|v| matrix_number(*v)).collect();
                format!("matrix({})", parts.join(", "))
            }
            _ => "none".into(),
        };
    }
    if let Some(value) = values.get(&engine_key(&name)) {
        return serialize(value);
    }
    if name == "display" {
        let tag = document
            .element_data(id)
            .map(|e| e.tag_name.to_ascii_lowercase())
            .unwrap_or_default();
        return default_display(&tag).into();
    }
    if name == "width" || name == "height" {
        // A canvas not laid out yet (a chart library sizing one it just
        // made) is its bitmap's size, as Chrome's layout-on-read says.
        if let Some(element) = document.element_data(id)
            && element.tag_name == "canvas"
            && !matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none")
        {
            let (width, height) = crate::canvas2d::canvas_size(element);
            return px(if name == "width" { width } else { height } as f32);
        }
        return "auto".into();
    }
    initial(&name).map(str::to_string).unwrap_or_default()
}

/// The property names a computed declaration lists (`length` / `item`):
/// what the map holds plus the initial-value set, sorted.
fn names(values: &PropertyMap) -> Vec<String> {
    const COMMON: &[&str] = &[
        "display",
        "position",
        "visibility",
        "float",
        "opacity",
        "z-index",
        "overflow-x",
        "overflow-y",
        "color",
        "background-color",
        "font-size",
        "font-weight",
        "line-height",
        "text-align",
        "box-sizing",
        "width",
        "height",
        "margin-top",
        "margin-right",
        "margin-bottom",
        "margin-left",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
        "top",
        "right",
        "bottom",
        "left",
        "transform",
        "cursor",
        "pointer-events",
    ];
    let mut out: Vec<String> = values
        .keys()
        .filter(|k| !k.starts_with("-internal-") && !k.starts_with("--"))
        .map(|k| {
            for side in ["top", "right", "bottom", "left"] {
                if *k == format!("border-{side}") {
                    return format!("border-{side}-width");
                }
            }
            k.clone()
        })
        .chain(COMMON.iter().map(|s| s.to_string()))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(super) fn register_computed_style(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    styles: SharedComputedStyles,
    viewport: SharedViewport,
    rects: Rc<RefCell<HashMap<NodeId, ElementRect>>>,
) -> Result<()> {
    let globals = ctx.globals();
    let (dom_g, styles_g, vp_g) = (dom.clone(), styles.clone(), viewport.clone());
    globals.set(
        "__mb_computed_value",
        Func::from(move |id: u32, Text(name): Text| -> String {
            let document = dom_g.borrow();
            let nid = NodeId::from_raw(id);
            if !matches!(
                document.get(nid).map(|n| &n.node_type),
                Some(NodeType::Element(_))
            ) {
                return String::new();
            }
            let mut styles = styles_g.borrow_mut();
            let Some(values) = styles.values(&document, vp_g.get(), nid) else {
                return String::new();
            };
            let rects = rects.borrow();
            property(values, &document, nid, rects.get(&nid), &name)
        }),
    )?;
    globals.set(
        "__mb_computed_names",
        Func::from(move |id: u32| -> Vec<String> {
            let document = dom.borrow();
            let nid = NodeId::from_raw(id);
            let mut styles = styles.borrow_mut();
            styles
                .values(&document, viewport.get(), nid)
                .map(names)
                .unwrap_or_default()
        }),
    )?;
    ctx.eval::<(), _>(COMPUTED_BOOT)
}

const COMPUTED_BOOT: &str = include_str!("boot/computed_boot.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_resolves_to_a_matrix_like_chrome() {
        use css::TransformOp;
        let ops = [
            TransformOp::TranslatePercent { x: -50.0, y: 0.0 },
            TransformOp::Translate { x: 10.0, y: 20.0 },
            TransformOp::Scale { x: 2.0, y: 2.0 },
        ];
        let m = compose_transform(&ops, (200.0, 50.0));
        let text: Vec<String> = m.iter().map(|v| matrix_number(*v)).collect();
        assert_eq!(text.join(", "), "2, 0, 0, 2, -90, 20");
        let r = compose_transform(
            &[TransformOp::Rotate(std::f32::consts::FRAC_PI_4)],
            (0.0, 0.0),
        );
        let text: Vec<String> = r.iter().map(|v| matrix_number(*v)).collect();
        assert_eq!(
            text.join(", "),
            "0.707107, 0.707107, -0.707107, 0.707107, 0, 0"
        );
        assert_eq!(matrix_number(-0.0), "0");
        assert_eq!(matrix_number(1234.5), "1234.5");
    }

    #[test]
    fn serialises_the_value_kinds_pages_branch_on() {
        assert_eq!(serialize(&Value::Keyword("flex".into())), "flex");
        assert_eq!(serialize(&Value::Length(12.5, Unit::Px)), "12.5px");
        assert_eq!(serialize(&Value::Length(50.0, Unit::Percent)), "50%");
        assert_eq!(serialize(&Value::Number(0.5)), "0.5");
        let red = css::Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert_eq!(serialize(&Value::Color(red)), "rgb(255, 0, 0)");
        let clear = css::Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        };
        assert_eq!(serialize(&Value::Color(clear)), "rgba(0, 0, 0, 0)");
    }
}
