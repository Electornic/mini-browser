//! Inline `<svg>` as markup (compat round 7 3e).
//!
//! The style pass styles an `<svg>`'s descendants like any element (so page
//! CSS reaches `path`, `g`, `use` …), then turns the subtree into one SVG
//! document instead of putting it in the styled tree: the `<svg>` stays a
//! replaced box for layout, and paint hands the markup to the same resvg
//! rasterizer `<img src=*.svg>` uses (`mb_dom::resource::
//! rasterize_svg_markup`). What the cascade decided goes into each element's
//! `style` attribute — the CSS that matched it, `currentColor` resolved to
//! its `color` — and the element's own presentation attributes stay, so
//! resvg applies the usual precedence (CSS over attributes, inheritance
//! inside the document).
//!
//! `<use href="#id">` (and `url(#id)` paint / clip / mask references) to an
//! element outside this `<svg>` — a sprite sheet elsewhere in the page —
//! copies that element, as it is in the DOM, into a `<defs>` at the end.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use crate::css::{Color, Unit, Value};
use crate::dom::{Document, ElementData, NodeId, NodeType};

use super::{PropertyMap, StyledNode};

/// The serialized document of one inline `<svg>`, without its size: paint
/// adds `width`/`height` (the box's) with [`InlineSvg::markup`].
#[derive(Debug, PartialEq)]
pub struct InlineSvg {
    /// `<svg xmlns=… viewBox=… style=…` — the root's open tag, unclosed.
    head: String,
    /// `>` + the children + `</svg>`.
    body: String,
    /// Of `head` and `body`: what a raster cache keys on.
    pub hash: u64,
}

impl InlineSvg {
    /// The whole document for a `width` × `height` CSS px box — the root's
    /// `width`/`height` become the box size, so the `viewBox` (if any)
    /// scales into it with the root's `preserveAspectRatio`, and without one
    /// the content keeps its user units 1:1 (Chrome).
    pub fn markup(&self, width: f32, height: f32) -> String {
        let mut out = String::with_capacity(self.head.len() + self.body.len() + 40);
        out.push_str(&self.head);
        out.push_str(&format!(" width=\"{width}\" height=\"{height}\""));
        out.push_str(&self.body);
        out
    }
}

/// Properties the cascade computes for SVG painting — inherited
/// (`style::INHERITED_PROPERTIES` lists them too) except where noted at
/// the use. `color` feeds `currentColor` inside the document.
const PAINT_PROPERTIES: &[&str] = &[
    "color",
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "visibility",
];

/// The internal value that names the [`PAINT_PROPERTIES`] an element has both
/// as an attribute and from the page's CSS (`fill="red"` and `path { fill:
/// blue }`): the CSS wins, whatever its parent's value.
const DECLARED_PAINT: &str = "-internal-declared-paint";

/// [`DECLARED_PAINT`] of `element`, whose own values are `cascaded`.
pub(super) fn declared_paint(
    element: &ElementData,
    cascaded: &PropertyMap,
) -> Option<(String, Value)> {
    // (By its attributes: nearly every element has one or two, none of these.)
    let names: Vec<&str> = element
        .attributes
        .keys()
        .map(String::as_str)
        .filter(|name| PAINT_PROPERTIES.contains(name) && cascaded.contains_key(name))
        .collect();
    (!names.is_empty()).then(|| (DECLARED_PAINT.to_string(), Value::Keyword(names.join(" "))))
}

/// Elements left out: scripts and styles (the cascade already applied the
/// page's sheets, `<style>` inside the `<svg>` included), HTML islands and
/// metadata.
const SKIPPED: &[&str] = &[
    "script",
    "style",
    "foreignObject",
    "foreignobject",
    "title",
    "desc",
    "metadata",
];

/// Attributes that reference other elements by `url(#id)`.
const REFERENCING: &[&str] = &[
    "fill",
    "stroke",
    "clip-path",
    "mask",
    "filter",
    "marker-start",
    "marker-mid",
    "marker-end",
];

/// The most markup one inline `<svg>` may produce; past it the `<svg>`
/// paints nothing (an icon is a few hundred bytes, a chart tens of KB).
const MAX_MARKUP: usize = 2 << 20;

/// How deep the serialization descends below the `<svg>` (the resvg path
/// refuses deeper documents anyway).
const MAX_DEPTH: usize = 200;

/// How many outside elements `<use>`/`url(#…)` may pull in.
const MAX_REFERENCED: usize = 64;

/// Per style pass: the document's ids, built on the first outside
/// reference.
#[derive(Default)]
pub(crate) struct IdIndex(Option<HashMap<String, NodeId>>);

impl IdIndex {
    fn get(&mut self, document: &Document, id: &str) -> Option<NodeId> {
        let map = self.0.get_or_insert_with(|| index_ids(document));
        map.get(id).copied()
    }
}

fn index_ids(document: &Document) -> HashMap<String, NodeId> {
    let mut map = HashMap::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type
            && let Some(value) = element.attributes.get("id")
        {
            // First in tree order wins, like getElementById.
            map.entry(value.clone()).or_insert(id);
        }
        stack.extend(node.children.iter().rev().copied());
    }
    map
}

/// Serialize `svg` (an `<svg>` styled with its descendants in `children`)
/// with `parent` the computed values of its HTML parent. `None` when the
/// document would be too large.
pub(super) fn serialize(
    svg: &StyledNode,
    parent: Option<&PropertyMap>,
    document: &Document,
    ids: &mut IdIndex,
) -> Option<InlineSvg> {
    let NodeType::Element(element) = &svg.node_type else {
        return None;
    };
    let mut writer = Writer {
        out: String::new(),
        own_ids: BTreeSet::new(),
        wanted: Vec::new(),
    };
    // The root: its namespaces, `viewBox` and `preserveAspectRatio`; its
    // size comes from the box at paint time, and its own `opacity`,
    // `transform`, `style` and position are the box's (already painted by
    // the box walk).
    writer.out.push_str(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
    );
    for name in ["viewBox", "preserveAspectRatio"] {
        if let Some(value) = element.attributes.get(name) {
            writer.attribute(name, value);
        }
    }
    // Presentation attributes the root carries (`fill="currentColor"`).
    for (name, value) in &element.attributes {
        if is_presentation_attribute(name) {
            writer.attribute(name, value);
        }
    }
    let mut style = String::new();
    for &name in PAINT_PROPERTIES {
        let Some(value) = svg.specified_values.get(name) else {
            continue;
        };
        // An inherited value the root didn't set itself loses to the
        // root's own presentation attribute (CSS: the attribute is a
        // declaration, inheritance only fills what nothing declared).
        let inherited = parent.and_then(|p| p.get(name)) == Some(value);
        if inherited && name != "color" && element.attributes.contains_key(name) {
            continue;
        }
        push_declaration(&mut style, name, value);
    }
    if !style.is_empty() {
        writer.wants(&style);
        writer.attribute("style", &style);
    }
    let head = std::mem::take(&mut writer.out);
    writer.out.push('>');
    for child in &svg.children {
        writer.node(child, &svg.specified_values, 1);
        if writer.out.len() > MAX_MARKUP {
            return None;
        }
    }
    writer.referenced(document, ids);
    writer.out.push_str("</svg>");
    if head.len() + writer.out.len() > MAX_MARKUP {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    head.hash(&mut hasher);
    writer.out.hash(&mut hasher);
    Some(InlineSvg {
        head,
        body: writer.out,
        hash: hasher.finish(),
    })
}

struct Writer {
    out: String,
    /// Ids already in the document.
    own_ids: BTreeSet<String>,
    /// `#id` references met, in order.
    wanted: Vec<String>,
}

impl Writer {
    fn attribute(&mut self, name: &str, value: &str) {
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        escape_into(&mut self.out, value, true);
        self.out.push('"');
    }

    /// A styled descendant: its tag, its attributes, a `style` with what
    /// the cascade decided where that differs from its parent's.
    fn node(&mut self, node: &StyledNode, parent: &PropertyMap, depth: usize) {
        match &node.node_type {
            NodeType::Text(text) => escape_into(&mut self.out, text, false),
            NodeType::Element(element) => {
                let tag = element.tag_name.as_str();
                if depth > MAX_DEPTH || SKIPPED.contains(&tag) || !is_xml_name(tag) {
                    return;
                }
                self.out.push('<');
                self.out.push_str(tag);
                let mut original_style = None;
                for (name, value) in &element.attributes {
                    self.element_attribute(tag, name, value, &mut original_style);
                }
                let values = &node.specified_values;
                let mut style = original_style.map(str::to_string).unwrap_or_default();
                let declared = match values.get(DECLARED_PAINT) {
                    Some(Value::Keyword(names)) => names.as_str(),
                    _ => "",
                };
                for &name in PAINT_PROPERTIES {
                    // As the parent's, unless the attribute of that name would
                    // win over what the page's CSS says.
                    if let Some(value) = values.get(name)
                        && (parent.get(name) != Some(value)
                            || declared.split(' ').any(|own| own == name))
                    {
                        push_declaration(&mut style, name, value);
                    }
                }
                // Not inherited: only what the element got itself.
                if let Some(value @ Value::Number(n)) = values.get("opacity")
                    && *n != 1.0
                {
                    push_declaration(&mut style, "opacity", value);
                }
                if matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none") {
                    push_declaration(&mut style, "display", &Value::Keyword("none".into()));
                }
                if !style.is_empty() {
                    self.wants(&style);
                    self.attribute("style", &style);
                }
                if node.children.is_empty() {
                    self.out.push_str("/>");
                    return;
                }
                self.out.push('>');
                for child in &node.children {
                    self.node(child, values, depth + 1);
                }
                self.out.push_str("</");
                self.out.push_str(tag);
                self.out.push('>');
            }
            NodeType::Comment(_) | NodeType::DocumentFragment => {}
        }
    }

    fn element_attribute<'a>(
        &mut self,
        tag: &str,
        name: &str,
        value: &'a str,
        style: &mut Option<&'a str>,
    ) {
        if name == "style" {
            *style = Some(value);
            return;
        }
        if name == "xmlns" || !is_xml_name(name) {
            return;
        }
        if name == "id" {
            self.own_ids.insert(value.to_string());
        }
        // The HTML parser keeps only local names: `xlink:href` is `href`.
        if name == "href" {
            if tag == "use"
                && let Some(id) = value.trim().strip_prefix('#')
            {
                self.wanted.push(id.to_string());
            }
            self.attribute("xlink:href", value);
            return;
        }
        if REFERENCING.contains(&name) {
            self.wants(value);
        }
        self.attribute(name, value);
    }

    /// The elements that `css`, a value or a whole `style`, references.
    fn wants(&mut self, css: &str) {
        for (at, _) in css.match_indices("url(") {
            if let Some(id) = url_reference(&css[at..]) {
                self.wanted.push(id.to_string());
            }
        }
    }

    /// Outside elements the document references, copied raw into a
    /// trailing `<defs>` (their own references followed too, bounded).
    fn referenced(&mut self, document: &Document, ids: &mut IdIndex) {
        let mut copied = 0;
        let mut opened = false;
        let mut next = 0;
        while next < self.wanted.len() && copied < MAX_REFERENCED {
            let id = self.wanted[next].clone();
            next += 1;
            if self.own_ids.contains(&id) {
                continue;
            }
            let Some(node) = ids.get(document, &id) else {
                continue;
            };
            if !opened {
                self.out.push_str("<defs>");
                opened = true;
            }
            self.own_ids.insert(id);
            self.raw(document, node, 1);
            copied += 1;
            if self.out.len() > MAX_MARKUP {
                break;
            }
        }
        if opened {
            self.out.push_str("</defs>");
        }
    }

    /// An element straight from the DOM (no cascade — it may sit in a
    /// `display: none` sprite sheet).
    fn raw(&mut self, document: &Document, id: NodeId, depth: usize) {
        let Some(node) = document.get(id) else {
            return;
        };
        match &node.node_type {
            NodeType::Text(text) => escape_into(&mut self.out, text, false),
            NodeType::Element(element) => {
                let tag = element.tag_name.as_str();
                if depth > MAX_DEPTH || SKIPPED.contains(&tag) || !is_xml_name(tag) {
                    return;
                }
                self.out.push('<');
                self.out.push_str(tag);
                let mut style = None;
                for (name, value) in &element.attributes {
                    self.element_attribute(tag, name, value, &mut style);
                }
                if let Some(style) = style {
                    self.wants(style);
                    self.attribute("style", style);
                }
                self.out.push('>');
                for &child in &node.children {
                    self.raw(document, child, depth + 1);
                    if self.out.len() > MAX_MARKUP {
                        break;
                    }
                }
                self.out.push_str("</");
                self.out.push_str(tag);
                self.out.push('>');
            }
            NodeType::Comment(_) | NodeType::DocumentFragment => {}
        }
    }
}

/// The SVG presentation attributes the root may carry that reach its
/// children by inheritance (the paint ones).
fn is_presentation_attribute(name: &str) -> bool {
    PAINT_PROPERTIES.contains(&name) || name == "clip-rule"
}

/// `url(#id)` → `id`.
fn url_reference(value: &str) -> Option<&str> {
    let inner = value.trim().strip_prefix("url(")?.split(')').next()?;
    let inner = inner.trim().trim_matches(|c| c == '"' || c == '\'');
    inner.strip_prefix('#')
}

/// An XML name roxmltree accepts without a namespace prefix: HTML lets
/// attribute names like `@click` or `x-on:click` through.
fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn escape_into(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            // XML 1.0 allows only these control characters.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
}

fn push_declaration(style: &mut String, name: &str, value: &Value) {
    let Some(text) = css_text(value) else {
        return;
    };
    if !style.is_empty() && !style.ends_with(';') {
        style.push(';');
    }
    style.push_str(name);
    style.push(':');
    style.push_str(&text);
}

/// A computed value as CSS text resvg reads; `None` for shapes it has no
/// use for.
fn css_text(value: &Value) -> Option<String> {
    Some(match value {
        Value::Color(Color { r, g, b, a }) => {
            if *a == 255 {
                format!("#{r:02x}{g:02x}{b:02x}")
            } else {
                format!("rgba({r},{g},{b},{})", f32::from(*a) / 255.0)
            }
        }
        Value::Number(n) if n.is_finite() => format!("{n}"),
        Value::Length(v, Unit::Px) if v.is_finite() => format!("{v}"),
        Value::Length(v, Unit::Percent) if v.is_finite() => format!("{v}%"),
        Value::Keyword(k) if k == "currentcolor" => "currentColor".to_string(),
        Value::Keyword(k) if is_xml_name(k) => k.clone(),
        Value::ImageUrl(url) => {
            let mut out = String::from("url(");
            out.push_str(&url.replace(')', ""));
            out.push(')');
            out
        }
        _ => return None,
    })
}
