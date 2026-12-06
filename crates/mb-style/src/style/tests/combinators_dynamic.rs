use super::*;

#[test]
fn descendant_selector_does_not_match_when_ancestor_is_missing() {
    let (document, root) = parse_html(r#"<div><span class="inner">hi</span></div>"#);
    let stylesheet = parse_css(".outer .inner { color: #ff0000; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0];

    // No `.outer` ancestor exists, so the rule must not apply.
    assert_eq!(inner.value("color"), None);
}

#[test]
fn child_selector_matches_only_immediate_parent() {
    // .outer > .inner should NOT match when a <section> sits between the two —
    // unlike descendant, the child combinator forbids skipping.
    let (document, root) =
        parse_html(r#"<div class="outer"><section><span class="inner">hi</span></section></div>"#);
    let stylesheet = parse_css(".outer > .inner { color: #ff0000; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0].children[0];

    assert_eq!(inner.value("color"), None);
}

#[test]
fn child_selector_matches_when_parent_is_direct() {
    let (document, root) = parse_html(r#"<div class="outer"><span class="inner">hi</span></div>"#);
    let stylesheet = parse_css(".outer > .inner { color: #ff0000; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0];

    assert_eq!(
        inner.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn mixed_descendant_and_child_combinators_compose_correctly() {
    // `nav ul > li` requires: target is <li>, its parent is <ul>, and somewhere up
    // the chain a <nav> ancestor exists.
    let (document, root) =
        parse_html(r#"<nav class="primary"><div><ul><li class="t">hi</li></ul></div></nav>"#);
    let stylesheet = parse_css("nav ul > li { color: #ff0000; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let li = &styled.children[0].children[0].children[0];

    assert_eq!(
        li.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn hover_pseudo_class_matches_when_hovered_path_targets_node() {
    // Build: <div><a class="btn">click</a></div>. The root has one child (the <a>),
    // so the <a>'s DOM path is [0]. Telling style_tree_with_hover that [0] is hovered
    // should activate the .btn:hover rule.
    let (document, root) = parse_html(r#"<div><a class="btn">click</a></div>"#);
    let stylesheet = parse_css(
        r#"
                .btn { color: #00ff00; }
                .btn:hover { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree_with_hover(&document, root, &[stylesheet], Some(&[0]));
    let link = &styled.children[0];

    assert_eq!(
        link.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn hover_pseudo_class_only_applies_to_the_hovered_node_not_siblings() {
    // Two .btn siblings; only the first ([0,0]) is "hovered". The second should keep
    // the non-hover color, proving the hovered_path identifies a single node.
    let (document, root) = parse_html(r#"<div><a class="btn">a</a><a class="btn">b</a></div>"#);
    let stylesheet = parse_css(
        r#"
                .btn { color: #00ff00; }
                .btn:hover { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree_with_hover(&document, root, &[stylesheet], Some(&[0]));
    let first = &styled.children[0];
    let second = &styled.children[1];

    assert_eq!(
        first.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
    assert_eq!(
        second.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn hover_on_ancestor_propagates_through_descendant_combinator() {
    // .outer:hover .inner — when the .outer ancestor is hovered, the descendant
    // .inner picks up the rule even though .inner itself isn't under the cursor.
    let (document, root) = parse_html(r#"<div class="outer"><span class="inner">x</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .inner { color: #00ff00; }
                .outer:hover .inner { color: #ff0000; }
            "#,
    );
    // Path [] is the root <div class="outer">.
    let styled = style::style_tree_with_hover(&document, root, &[stylesheet], Some(&[]));
    let inner = &styled.children[0];

    assert_eq!(
        inner.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn focus_pseudo_class_matches_only_the_focused_node_not_ancestors() {
    // <div><a class="btn">click</a></div>; mark the .btn at path [0] as focused.
    // The .btn rule must fire, but focus does NOT bubble: a hypothetical .root:focus
    // wouldn't match the outer <div>. We assert the positive case here; the negative
    // is covered by the "no engaged path" test.
    let (document, root) = parse_html(r#"<div><a class="btn">click</a></div>"#);
    let stylesheet = parse_css(
        r#"
                .btn { color: #00ff00; }
                .btn:focus { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[stylesheet],
        style::InteractionState {
            focus: style::node_at_path(&document, root, &[0]),
            ..Default::default()
        },
        &crate::css::media::MediaContext::default(),
    );
    let link = &styled.children[0];

    assert_eq!(
        link.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn focus_pseudo_class_does_not_propagate_to_ancestors() {
    // Hover the deepest text under .outer; .outer:focus should NOT match because
    // focus is anchored to the focused node alone, not its ancestor chain. We use
    // the focus path of the deeper text node and verify .outer keeps its non-focus color.
    let (document, root) = parse_html(r#"<div class="outer"><span class="inner">x</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .outer { color: #00ff00; }
                .outer:focus { color: #ff0000; }
            "#,
    );
    // Focus path [0, 0] = the text node inside .inner. .outer is the root.
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[stylesheet],
        style::InteractionState {
            focus: style::node_at_path(&document, root, &[0, 0]),
            ..Default::default()
        },
        &crate::css::media::MediaContext::default(),
    );

    // .outer keeps the green non-focus color even though the focused node is its
    // grand-descendant. The :hover equivalent would have matched here.
    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn active_pseudo_class_propagates_like_hover() {
    // .active matches both the deepest active node and its ancestors, mirroring
    // :hover semantics.
    let (document, root) = parse_html(r#"<div class="outer"><span class="inner">x</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .outer { color: #00ff00; }
                .outer:active { color: #ff0000; }
            "#,
    );
    // Active path [0, 0] = the text node; .outer (path []) is its ancestor.
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[stylesheet],
        style::InteractionState {
            active: style::node_at_path(&document, root, &[0, 0]),
            ..Default::default()
        },
        &crate::css::media::MediaContext::default(),
    );

    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn hover_propagates_from_deeply_hovered_descendant_to_ancestors() {
    // Deepest hovered node is the text inside .btn (path [0, 0]). The CSS spec says
    // every ancestor on the way down also enters :hover, so the .btn rule should
    // apply even though the cursor is over its text child.
    let (document, root) = parse_html(r#"<a class="btn">click</a>"#);
    let stylesheet = parse_css(
        r#"
                .btn { color: #00ff00; }
                .btn:hover { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree_with_hover(&document, root, &[stylesheet], Some(&[0]));

    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn hover_pseudo_class_does_not_match_when_no_hover_path_is_given() {
    // The legacy entry point — `style_tree` without hover info — defaults to "nothing
    // is hovered", so any :hover rule should silently fail to match. A bare-class
    // fallback confirms the surrounding cascade still works.
    let (document, root) = parse_html(r#"<a class="btn">click</a>"#);
    let stylesheet = parse_css(
        r#"
                .btn { color: #00ff00; }
                .btn:hover { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);

    // The non-hover rule wins because the hover rule never matches.
    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn descendant_selector_specificity_sums_across_chain() {
    // .outer .inner has specificity 10 + 10 = 20, beating the lone .inner rule (10)
    // even when the latter is listed later in the stylesheet.
    let (document, root) = parse_html(r#"<div class="outer"><span class="inner">hi</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .outer .inner { color: #ff0000; }
                .inner { color: #00ff00; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0];

    assert_eq!(
        inner.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn em_resolves_against_parent_font_size_for_font_size_itself() {
    let (document, root) = parse_html(r#"<div id="outer"><div id="inner"></div></div>"#);
    let stylesheet = parse_css(
        r#"
                #outer { font-size: 20px; }
                #inner { font-size: 1.5em; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0];

    // 1.5em on a 20px parent resolves to 30px and is stored as a Px length so children
    // see it during their own cascade.
    assert_eq!(
        inner.value("font-size"),
        Some(&Value::Length(30.0, Unit::Px))
    );
}
