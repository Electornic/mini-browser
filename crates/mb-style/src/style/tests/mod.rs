use crate::{
    css::{Color, Unit, Value},
    dom::{Document, NodeId},
    html, style,
};

mod bloom;
mod calc;
mod combinators_dynamic;
mod computed;
mod counters;
mod custom_properties;
mod effects;
mod important_root;
mod media_layers;
mod restyle;
mod selectors;
mod shadow;
mod supports_ua;
mod units_presentational;
mod units_tags;
mod values_of_the_element;
mod variables_report;

thread_local! {
    /// Set by `bloom::with_bloom_off`: the pass ignores its ancestor Bloom
    /// filter (`Cascade::bloom`).
    pub(super) static BLOOM_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn parse_html(source: &str) -> (Document, NodeId) {
    let document = html::parse(source).unwrap();
    let root = document.roots()[0];
    (document, root)
}

fn parse_css(source: &str) -> crate::css::Stylesheet {
    crate::css::parse(source).unwrap()
}

fn color_at(source_css: &str, width: f32) -> Option<Value> {
    let (document, root) = parse_html(r#"<div><p class="t">x</p></div>"#);
    let sheet = parse_css(source_css);
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[sheet],
        style::InteractionState::default(),
        &crate::css::media::MediaContext::new(width, 800.0),
    );
    styled.children[0].value("color").cloned()
}

fn rgb(r: u8, g: u8, b: u8) -> Option<Value> {
    Some(Value::Color(Color { r, g, b, a: 255 }))
}

fn color_with_sheets(sheets: &[&str], html: &str) -> Option<Value> {
    let (document, root) = parse_html(html);
    let sheets: Vec<_> = sheets.iter().map(|css| parse_css(css)).collect();
    let styled = style::style_tree(&document, root, &sheets);
    styled.children[0].value("color").cloned()
}

fn layered_color(css: &str) -> Option<Value> {
    color_with_sheets(&[css], r#"<div><p class="t">x</p></div>"#)
}

fn mark(value: Option<Value>) -> u8 {
    if value == rgb(0, 0, 1) {
        1
    } else if value == rgb(0, 0, 2) {
        2
    } else {
        0
    }
}

/// Style pass with a computed-value-time report (docs/compat-round3.md
/// 1단계 probe 변경), at the agent's default viewport.
fn report_for(html_source: &str, css_source: &str) -> style::StyleReport {
    let (document, root) = parse_html(html_source);
    let sheet = parse_css(css_source);
    let (_, report) = style::style_tree_with_report(
        &document,
        root,
        std::slice::from_ref(&sheet),
        style::InteractionState::default(),
        &crate::css::media::MediaContext::default(),
    );
    report
}

fn sheet_key(css_source: &str, property: &str) -> String {
    let sheet = parse_css(css_source);
    let decl = sheet
        .rules
        .iter()
        .flat_map(|rule| &rule.declarations)
        .find(|decl| decl.name == property)
        .expect("declaration kept");
    style::declaration_key(&decl.name, &decl.value)
}

/// A whole page (`<html>` root, step 1r) styled like the view does.
fn style_page(html_source: &str, css_source: &str) -> style::StyledNode {
    let document = html::parse(html_source).unwrap();
    let root = *document.roots().last().unwrap();
    style::style_tree(&document, root, &[parse_css(css_source)])
}

const PAGE: &str = r#"<!DOCTYPE html><html data-theme="dark"><head><title>t</title></head><body><div><p>x</p></div></body></html>"#;

fn styled_p(html_p: &str, css: &str) -> style::StyledNode {
    let page = format!("<!DOCTYPE html><html><body><div>{html_p}</div></body></html>");
    find_tag(&style_page(&page, css), "p").unwrap().clone()
}

fn px(v: f32) -> Value {
    Value::Length(v, Unit::Px)
}

fn red() -> Value {
    Value::Color(Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    })
}

fn find_tag<'a>(node: &'a style::StyledNode, tag: &str) -> Option<&'a style::StyledNode> {
    if matches!(&node.node_type, crate::dom::NodeType::Element(el) if el.tag_name == tag) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_tag(child, tag))
}
