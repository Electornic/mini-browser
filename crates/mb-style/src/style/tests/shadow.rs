// --- compat round 6 4a: shadow trees in the cascade ---------------------
//
// Fixtures use declarative shadow roots (`<template shadowrootmode>`).
// Marks read `background-color` (not inherited): 1 = #000001, 2 =
// #000002, 0 = anything else.

use std::collections::BTreeMap;

use super::*;
use crate::{dom::NodeType, style::StyledNode};

fn collect(node: &StyledNode, out: &mut BTreeMap<String, u8>) {
    if let NodeType::Element(e) = &node.node_type
        && let Some(id) = e.attributes.get("id")
    {
        out.insert(id.clone(), mark(node.value("background-color").cloned()));
    }
    for child in &node.children {
        collect(child, out);
    }
}

/// `id` → mark of every element in the styled (flat) tree, with the
/// ancestor Bloom filter on — and the same with it off.
fn marks(html: &str, css: &str) -> BTreeMap<String, u8> {
    let (document, root) = parse_html(html);
    let sheets = [parse_css(css)];
    let mut on = BTreeMap::new();
    collect(&style::style_tree(&document, root, &sheets), &mut on);
    BLOOM_OFF.with(|off| off.set(true));
    let mut off = BTreeMap::new();
    collect(&style::style_tree(&document, root, &sheets), &mut off);
    BLOOM_OFF.with(|off| off.set(false));
    assert_eq!(on, off, "the Bloom filter changes nothing");
    on
}

fn get(marks: &BTreeMap<String, u8>, id: &str) -> u8 {
    *marks
        .get(id)
        .unwrap_or_else(|| panic!("#{id} is not in the flat tree: {marks:?}"))
}

#[test]
fn host_and_host_function_match_the_host_from_inside() {
    let m = marks(
        "<div>\
           <x-a id=h1 class=dark><template shadowrootmode=open>\
             <style>:host { background-color: #000001 } :host(.dark) { background-color: #000002 }\
               p { background-color: #000001 } div { background-color: #000002 }</style>\
             <p id=in>x</p></template></x-a>\
           <x-a id=h2><template shadowrootmode=open>\
             <style>:host { background-color: #000001 } :host(.dark) { background-color: #000002 }</style>\
             </template></x-a>\
           <p id=out>y</p></div>",
        "",
    );
    assert_eq!(get(&m, "h1"), 2, ":host(.dark)");
    assert_eq!(get(&m, "h2"), 1, ":host");
    assert_eq!(get(&m, "in"), 1, "a shadow rule in its tree");
    assert_eq!(get(&m, "out"), 0, "a shadow rule never leaves its tree");
}

#[test]
fn a_shadow_sheet_sees_the_host_only_as_host() {
    // `div` in the shadow sheet doesn't match the (div) host — it is
    // featureless there; `:host > p` steps from the shadow child to it.
    let m = marks(
        "<div id=h><template shadowrootmode=open>\
           <style>div { background-color: #000001 } :host > p { background-color: #000002 }\
             :host p.deep { background-color: #000001 }</style>\
           <p id=child>x</p><section><p id=deep class=deep>y</p></section></template></div>",
        "",
    );
    assert_eq!(get(&m, "h"), 0);
    assert_eq!(get(&m, "child"), 2);
    assert_eq!(get(&m, "deep"), 1);
}

#[test]
fn document_rules_do_not_reach_into_a_shadow_tree() {
    let m = marks(
        "<div><x-b id=h><template shadowrootmode=open><p id=in>x</p></template></x-b><p id=out>y</p></div>",
        "p { background-color: #000001 } x-b p { background-color: #000001 }",
    );
    assert_eq!(get(&m, "in"), 0);
    assert_eq!(get(&m, "out"), 1);
}

#[test]
fn slotted_rules_match_assigned_nodes_and_the_outer_tree_wins_normal() {
    let html = "<div><x-s id=h><template shadowrootmode=open>\
          <style>::slotted(.s) { background-color: #000001 } ::slotted(*) { color: red }\
            ::slotted(.imp) { background-color: #000001 !important }</style>\
          <slot></slot></template>\
        <span id=a class=s>a</span><span id=b>b</span><span id=c class=\"s imp\">c</span></x-s></div>";
    let m = marks(html, "");
    assert_eq!(get(&m, "a"), 1, "::slotted(.s)");
    assert_eq!(get(&m, "b"), 0);
    // A normal document rule beats a normal `::slotted` one (outer
    // context), an important `::slotted` beats an important document one
    // (inner context) — whatever the specificity.
    let m = marks(
        html,
        ".s { background-color: #000002 } #c { background-color: #000002 !important }",
    );
    assert_eq!(get(&m, "a"), 2, "outer normal wins");
    assert_eq!(get(&m, "c"), 1, "inner !important wins");
}

#[test]
fn part_rules_match_from_outside_and_beat_inner_rules_and_layers() {
    let html = "<div><x-c id=h><template shadowrootmode=open>\
          <style>span { background-color: #000001 }</style>\
          <span id=p part=label>x</span><span id=q>y</span>\
          <span id=r part=label style=\"background-color: #000001\">z</span></template></x-c></div>";
    let m = marks(
        html,
        "x-c::part(label) { background-color: #000002 } span { background-color: #000002 }",
    );
    assert_eq!(get(&m, "p"), 2, "::part from the document");
    assert_eq!(get(&m, "q"), 1, "no part: only its own tree's rule");
    // Context comes before the style attribute and before layers.
    assert_eq!(
        get(&m, "r"),
        2,
        "outer ::part beats the inner style attribute"
    );
    let m = marks(
        html,
        "@layer a { x-c::part(label) { background-color: #000002 } }",
    );
    assert_eq!(
        get(&m, "p"),
        2,
        "a layered outer rule still beats the unlayered inner one"
    );
}

#[test]
fn host_rules_lose_to_document_rules_unless_important() {
    let html = "<div><x-d id=h><template shadowrootmode=open>\
        <style>:host { background-color: #000001 } :host { border-top-color: red !important }</style>\
        </template></x-d><x-d id=g><template shadowrootmode=open>\
        <style>:host { background-color: #000001 !important }</style></template></x-d></div>";
    let m = marks(
        html,
        "@layer l { x-d { background-color: #000002 } } x-d { background-color: #000002 !important }",
    );
    assert_eq!(
        get(&m, "h"),
        2,
        "the document's rule — layered — beats :host"
    );
    assert_eq!(
        get(&m, "g"),
        1,
        ":host !important beats the document's !important"
    );
}

#[test]
fn part_crosses_a_second_boundary_only_through_exportparts() {
    let inner = "<template shadowrootmode=open><span id=PID part=label>x</span></template>";
    let html = |exports: &str| {
        format!(
            "<div><x-outer id=o><template shadowrootmode=open>\
               <x-inner {exports}>{}</x-inner></template></x-outer></div>",
            inner.replace("PID", "deep")
        )
    };
    let css = "x-outer::part(outer-label) { background-color: #000001 }";
    assert_eq!(get(&marks(&html(""), css), "deep"), 0);
    assert_eq!(
        get(
            &marks(&html("exportparts=\"label: outer-label\""), css),
            "deep"
        ),
        1
    );
}

#[test]
fn unassigned_light_children_are_not_rendered_and_slots_have_no_box() {
    let (document, root) = parse_html(
        "<div><x-e id=h><template shadowrootmode=open><b id=s1><slot name=one></slot></b>\
           <slot id=fallback name=none><i id=fb>fallback</i></slot></template>\
           <span id=in slot=one>a</span><span id=out slot=two>b</span></x-e></div>",
    );
    let styled = style::style_tree(&document, root, &[]);
    let mut m = BTreeMap::new();
    collect(&styled, &mut m);
    assert!(m.contains_key("in") && !m.contains_key("out"), "{m:?}");
    assert!(
        m.contains_key("fb"),
        "an empty slot shows its fallback: {m:?}"
    );
    fn display_of(node: &StyledNode, id: &str) -> Option<Value> {
        if let NodeType::Element(e) = &node.node_type
            && e.attributes.get("id").is_some_and(|v| v == id)
        {
            return node.value("display").cloned();
        }
        node.children.iter().find_map(|c| display_of(c, id))
    }
    assert_eq!(
        display_of(&styled, "fallback"),
        Some(Value::Keyword("contents".into()))
    );
}

#[test]
fn identical_shadow_styles_are_parsed_once() {
    let one = "<x-f><template shadowrootmode=open><style>p { background-color: #000001 }</style>\
               <p>x</p></template></x-f>";
    let html = format!("<div>{}</div>", one.repeat(50));
    let (document, root) = parse_html(&html);
    let before = super::super::shadow::parsed_count();
    style::style_tree(&document, root, &[]);
    style::style_tree(&document, root, &[]);
    assert!(super::super::shadow::parsed_count() <= before + 1);
}
