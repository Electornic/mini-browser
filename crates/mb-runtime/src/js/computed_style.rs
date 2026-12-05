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
    /// The install-time base sheet (`JsRuntime::set_page_css`); the
    /// per-link sheets (round 5 3c) are composed after it.
    page_css: String,
    links: super::links::SharedLinkSheets,
    /// The link compose key `sheets[0]` was built for.
    link_key: Option<super::links::ComposeKey>,
    /// `[linked, inline <style>]`, the view's order; `None` until first use.
    sheets: Option<Vec<css::Stylesheet>>,
    /// The `<style>` text `sheets[1]` was parsed from.
    inline_text: String,
    cache: Option<Cached>,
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
        self.sheets = None;
        self.link_key = None;
        self.cache = None;
    }

    pub(super) fn set_link_sheets(&mut self, links: super::links::SharedLinkSheets) {
        self.links = links;
        self.sheets = None;
        self.link_key = None;
        self.cache = None;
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
        let inline_text = crate::state::collect_inline_style_css(document);
        let sheets = self
            .sheets
            .get_or_insert_with(|| vec![css::Stylesheet::default(), css::Stylesheet::default()]);
        let key = super::links::compose_key(document, &self.links.borrow());
        if self.link_key.as_ref() != Some(&key) {
            let linked = super::links::compose(&key, &self.links.borrow());
            let text = super::links::with_base(&self.page_css, &linked);
            sheets[0] = css::parse(&text).unwrap_or_default();
            self.link_key = Some(key);
        }
        if inline_text != self.inline_text {
            sheets[1] = css::parse(&inline_text).unwrap_or_default();
            self.inline_text = inline_text;
        }
        let styled = style::style_tree_with_state(
            document,
            root,
            sheets,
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

/// HTML phrasing elements laid out inline when `display` isn't set (the
/// engine's `layout::inline::is_inline_node` list), with Chrome's
/// `inline-block` for form controls.
fn default_display(tag: &str) -> &'static str {
    match tag {
        "button" | "input" | "select" | "textarea" | "meter" | "progress" => "inline-block",
        "li" => "list-item",
        "a" | "abbr" | "b" | "bdi" | "bdo" | "big" | "br" | "cite" | "code" | "del" | "dfn"
        | "em" | "font" | "i" | "img" | "ins" | "kbd" | "label" | "mark" | "nobr" | "q" | "s"
        | "samp" | "small" | "span" | "strong" | "sub" | "sup" | "svg" | "time" | "tt" | "u"
        | "var" | "wbr" => "inline",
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
    name.to_string()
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
    rect: Option<ElementRect>,
    name: &str,
) -> String {
    let name = name.trim().to_ascii_lowercase();
    if name.starts_with("--") || name.starts_with("-internal-") {
        return String::new();
    }
    // Resolved value of the box size: the used content size.
    if (name == "width" || name == "height")
        && let Some(r) = rect
        && !matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none")
    {
        let used = if name == "width" {
            r.client_width - edge(values, "padding-left") - edge(values, "padding-right")
        } else {
            r.client_height - edge(values, "padding-top") - edge(values, "padding-bottom")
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
        Func::from(move |id: u32, name: String| -> String {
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
            let rect = rects.borrow().get(&nid).copied();
            property(values, &document, nid, rect, &name)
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

const COMPUTED_BOOT: &str = r#"
(function () {
    var ProxyCtor = Proxy;
    var create = Object.create;
    var defineProperty = Object.defineProperty;
    var reflectGet = Reflect.get;
    var reflectHas = Reflect.has;
    var StringCtor = String;
    var apply = Reflect.apply;
    var replace = String.prototype.replace;
    var ErrorCtor = Error, TypeErrorCtor = TypeError;
    var valueHook = globalThis.__mb_computed_value;
    var namesHook = globalThis.__mb_computed_names;
    delete globalThis.__mb_computed_value;
    delete globalThis.__mb_computed_names;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function kebab(name) {
        if (name === 'cssFloat') return 'float';
        var out = apply(replace, name, [/^(webkit|moz|ms|o)([A-Z])/, function (_, p, c) {
            return '-' + p + '-' + c.toLowerCase();
        }]);
        return apply(replace, out, [/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }]);
    }
    function isIndex(key) {
        if (typeof key !== 'string' || key === '') return false;
        var n = +key;
        return n >>> 0 === n && StringCtor(n) === key;
    }

    // A read-only, live CSSStyleDeclaration: every read asks the engine.
    function CSSStyleDeclaration() { throw new TypeErrorCtor('Illegal constructor'); }
    var declProto = CSSStyleDeclaration.prototype;
    declProto.getPropertyValue = function (name) {
        return this.__id === null ? '' : valueHook(this.__id, StringCtor(name));
    };
    declProto.getPropertyPriority = function () { return ''; };
    declProto.item = function (i) {
        var names = this.__id === null ? [] : namesHook(this.__id);
        var n = names[(+i) >>> 0];
        return n === undefined ? '' : n;
    };
    declProto.setProperty = function () {
        throw domError('NoModificationAllowedError', 'computed styles are read-only');
    };
    declProto.removeProperty = declProto.setProperty;
    defineProperty(declProto, 'length', {
        get: function () { return this.__id === null ? 0 : namesHook(this.__id).length; },
        configurable: true,
    });
    defineProperty(declProto, 'cssText', { get: function () { return ''; }, configurable: true });
    if (typeof globalThis.CSSStyleDeclaration !== 'function') {
        globalThis.CSSStyleDeclaration = CSSStyleDeclaration;
    }

    globalThis.getComputedStyle = function (element, pseudo) {
        if (!element || typeof element._nodeId !== 'number') {
            throw new TypeErrorCtor("getComputedStyle: parameter 1 is not of type 'Element'");
        }
        var target = create(declProto);
        // A pseudo-element: the engine matches none, so every value is "".
        var p = (pseudo === undefined || pseudo === null) ? '' : StringCtor(pseudo);
        defineProperty(target, '__id', { value: p === '' ? element._nodeId : null });
        return new ProxyCtor(target, {
            get: function (t, key, receiver) {
                if (typeof key !== 'string' || reflectHas(t, key)) return reflectGet(t, key, receiver);
                if (isIndex(key)) return t.item(+key);
                if (t.__id === null) return '';
                return valueHook(t.__id, key.indexOf('-') >= 0 ? key : kebab(key));
            },
            set: function () { return true; },
        });
    };
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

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
