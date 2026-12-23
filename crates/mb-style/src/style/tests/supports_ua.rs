use super::*;

#[test]
fn supports_true_branch_applies() {
    let css = ".t { color: #000001 } @supports (display: grid) { .t { color: #000002 } }";
    assert_eq!(layered_color(css), rgb(0, 0, 2));
}

#[test]
fn supports_not_branch_skipped_when_supported() {
    let css = ".t { color: #000001 } @supports not (display: grid) { .t { color: #000009 } }
                   @supports (frobnicate: 1) { .t { color: #000009 } }";
    assert_eq!(layered_color(css), rgb(0, 0, 1));
}

#[test]
fn supports_unrendered_value_takes_the_fallback() {
    // We don't render `display: ruby`: the fallback branch applies.
    // (`position: sticky` was the example until compat round 5 4b.)
    let css = "@supports (display: ruby) { .t { color: #000009 } }
                   @supports not (display: ruby) { .t { color: #000002 } }";
    assert_eq!(layered_color(css), rgb(0, 0, 2));
}

#[test]
fn supports_nests_with_media_and_layers() {
    let css = "@layer a { @supports (display: grid) { .t.t { color: #000002 } } }
                   .t { color: #000001 }
                   @media print { @supports (display: grid) { .t { color: #000009 } } }
                   @supports (display: grid) { @media print { .t { color: #000009 } } }";
    assert_eq!(layered_color(css), rgb(0, 0, 1));
    // A layer first named inside a false `@supports` keeps its place
    // (the 2.2 approximation): `b` comes before `a`.
    let css = "@supports (frobnicate: 1) { @layer b { } }
                   @layer a { .t { color: #000001 } } @layer b { .t.t { color: #000002 } }";
    assert_eq!(layered_color(css), rgb(0, 0, 1));
}

#[test]
fn media_does_not_change_rule_order() {
    // A skipped block must not shift the source order the cascade
    // sorts by: the later matching rule still wins.
    let css = "@media (min-width: 1px) { .t { color: #000001 } }
                   @media (max-width: 1px) { .t { color: #000009 } }
                   .t { color: #000002 }";
    assert_eq!(color_at(css, 1280.0), rgb(0, 0, 2));
}

#[test]
fn applies_rule_specificity_in_tag_class_id_order() {
    let (document, root) = parse_html(r#"<div id="hero" class="card promo">Hello</div>"#);
    let stylesheet = parse_css(
        r#"
                div { color: #111111; display: block; }
                .promo { color: #222222; }
                #hero { color: #333333; }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);

    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 51,
            g: 51,
            b: 51,
            a: 255,
        }))
    );
    assert_eq!(
        styled.value("display"),
        Some(&Value::Keyword("block".into()))
    );
}

#[test]
fn ua_hides_hidden_attribute_hidden_inputs_and_templates() {
    // Naver's search form has 13 `<input type="hidden">` that painted as
    // a grid of empty boxes; GitHub's `<template>`s laid out their inert
    // content; `[hidden]` is the UA's `display: none` too.
    let (document, root) = parse_html(
        r#"<div><input type="hidden" name="a"><input type="HIDDEN" name="b"><input name="c"><p hidden>x</p><template><p>y</p></template></div>"#,
    );
    let styled = style::style_tree(&document, root, &[parse_css(".shown { display: block }")]);
    let displays: Vec<Option<&Value>> = styled
        .children
        .iter()
        .map(|child| child.value("display"))
        .collect();
    let none = Some(&Value::Keyword("none".into()));
    assert_eq!(displays[0], none, "type=hidden");
    assert_eq!(displays[1], none, "type=HIDDEN");
    assert_ne!(displays[2], none, "a text input stays");
    assert_eq!(displays[3], none, "[hidden]");
    assert_eq!(displays[4], none, "template");

    // Author CSS still wins over the UA default.
    let (document, root) = parse_html(r#"<div><p hidden class="shown">x</p></div>"#);
    let styled = style::style_tree(&document, root, &[parse_css(".shown { display: block }")]);
    assert_eq!(
        styled.children[0].value("display"),
        Some(&Value::Keyword("block".into()))
    );
}

#[test]
fn author_css_cannot_show_a_hidden_input() {
    // korea.kr: `input { display: inline-block }` gave a dozen hidden
    // inputs 200px boxes in the header. The UA rule is `!important`.
    let (document, root) = parse_html(
        r#"<div><input type="Hidden" style="display: block !important"><input name="q"></div>"#,
    );
    let css = "input { display: inline-block !important }";
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    let display = |i: usize| styled.children[i].value("display").cloned();
    assert_eq!(display(0), Some(Value::Keyword("none".into())));
    assert_eq!(display(1), Some(Value::Keyword("inline-block".into())));
}

#[test]
fn inherits_color_and_font_size_from_parent() {
    let (document, root) = parse_html(r#"<div id="app"><span>Text</span></div>"#);
    let stylesheet = parse_css(
        r#"
                #app {
                    color: #ff0000;
                    font-size: 18px;
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let child = &styled.children[0];

    assert_eq!(
        child.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
    assert_eq!(
        child.value("font-size"),
        Some(&Value::Length(18.0, Unit::Px))
    );
}

#[test]
fn text_nodes_inherit_parent_style() {
    let (document, root) = parse_html(r#"<p class="copy">Hello</p>"#);
    let stylesheet = parse_css(
        r#"
                .copy {
                    color: #0f0;
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let text = &styled.children[0];

    assert_eq!(
        text.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn applies_basic_user_agent_defaults() {
    let (document, root) =
        parse_html(r#"<body><h1>Title</h1><p>Copy</p><a href="/next">Next</a></body>"#);
    let styled = style::style_tree(&document, root, &[]);

    assert_eq!(
        styled.value("margin-top"),
        Some(&Value::Length(8.0, Unit::Px))
    );
    assert_eq!(
        styled.children[0].value("font-size"),
        Some(&Value::Length(32.0, Unit::Px))
    );
    assert_eq!(
        styled.children[1].value("margin-bottom"),
        Some(&Value::Length(12.0, Unit::Px))
    );
    assert_eq!(
        styled.children[2].value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 102,
            b: 204,
            a: 255,
        }))
    );
    // <a> also defaults to text-decoration: underline so the cascade matches
    // the underline the renderer paints; queries on specified style see it.
    assert_eq!(
        styled.children[2].value("text-decoration"),
        Some(&Value::Keyword("underline".into()))
    );
}

#[test]
fn anchor_text_decoration_default_does_not_inherit_to_children() {
    // text-decoration is not on the inherit list, so a <span> inside an <a>
    // does NOT pick up the underline default. (display_list still emits
    // underline commands for the link's text descendants — that's a render
    // concern, not a style cascade one.)
    let (document, root) = parse_html(r#"<a href="/x"><span>label</span></a>"#);
    let styled = style::style_tree(&document, root, &[]);

    assert_eq!(
        styled.value("text-decoration"),
        Some(&Value::Keyword("underline".into()))
    );
    assert_eq!(styled.children[0].value("text-decoration"), None);
}

#[test]
fn input_gets_widget_user_agent_defaults() {
    // <input> needs a visible silhouette without any author CSS, so the
    // UA default sketches it as a 200px-wide inline-block with white bg,
    // gray border, and small horizontal padding. This is what makes an
    // unstyled <input> render as a recognizable text field rather than
    // collapsing to a zero-sized text node.
    let (document, root) = parse_html(r#"<div><input type="text" value="hello"/></div>"#);
    let styled = style::style_tree(&document, root, &[]);
    let input = &styled.children[0];

    assert_eq!(
        input.value("display"),
        Some(&Value::Keyword("inline-block".into()))
    );
    assert_eq!(input.value("width"), Some(&Value::Length(200.0, Unit::Px)));
    assert_eq!(
        input.value("background-color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        }))
    );
    assert_eq!(
        input.value("border-color"),
        Some(&Value::Color(Color {
            r: 118,
            g: 118,
            b: 118,
            a: 255,
        }))
    );
    // 1px border on every side so border_commands actually paints.
    assert_eq!(
        input.value("border-top"),
        Some(&Value::Length(1.0, Unit::Px))
    );
    assert_eq!(
        input.value("padding-left"),
        Some(&Value::Length(4.0, Unit::Px))
    );
}

#[test]
fn controls_are_not_in_the_font_of_the_text_around_them() {
    let html = "<body><button>x</button><input><select></select><textarea></textarea></body>";
    let family = |css: &str| {
        let (document, root) = parse_html(html);
        let styled = style::style_tree(&document, root, &[parse_css(css)]);
        let families = styled.children.iter().map(|control| {
            let family = control.value("font-family");
            family.map(|family| match family {
                Value::Keyword(name) => name.clone(),
                Value::FontFamilies(names) => names.join(","),
                other => panic!("{other:?}"),
            })
        });
        families.map(Option::unwrap).collect::<Vec<_>>()
    };
    let own = ["system-ui", "system-ui", "system-ui", "monospace"];
    assert_eq!(family("body { font-family: Georgia }"), own);
    // What pages that want the same font write.
    let inherit = "body { font-family: Georgia } body * { font: inherit }";
    assert_eq!(family(inherit), ["Georgia"; 4]);
}

#[test]
fn input_user_agent_defaults_are_overridable_by_author_styles() {
    // UA defaults run before matched declarations, so an author rule that
    // declares `border-color` or `width` on an input still wins. Same
    // override mechanism `body { margin-top: ...}` already relies on.
    let (document, root) = parse_html(r#"<input type="text"/>"#);
    let stylesheet = parse_css(
        r#"
                input {
                    width: 320px;
                    border-color: #ff0000;
                }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(styled.value("width"), Some(&Value::Length(320.0, Unit::Px)));
    // `border-color` is a shorthand for the per-side colours (step 1b),
    // which the painter prefers over the UA's single `border-color`.
    assert_eq!(
        styled.value("border-top-color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn metadata_and_script_tags_default_to_display_none() {
    // <head>, <title>, <meta>, <link>, <script>, <style>, <noscript> are
    // non-rendered per HTML5; without this UA default a `<script>` body
    // shows up as raw text in the page, which dominates the visual noise
    // on real-world pages like the naver landing page.
    let (document, root) = parse_html(
        r#"<body><script>var x = 1;</script><style>p{color:red}</style><div>visible</div></body>"#,
    );
    let styled = style::style_tree(&document, root, &[]);

    let none = Value::Keyword("none".into());
    let script = &styled.children[0];
    let style_tag = &styled.children[1];
    let div = &styled.children[2];

    assert_eq!(script.value("display"), Some(&none));
    assert_eq!(style_tag.value("display"), Some(&none));
    // The visible sibling is unaffected.
    assert_ne!(div.value("display"), Some(&none));
}

#[test]
fn descendant_selector_matches_nested_target() {
    let (document, root) =
        parse_html(r#"<div class="outer"><section><span class="inner">hi</span></section></div>"#);
    let stylesheet = parse_css(".outer .inner { color: #ff0000; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0].children[0];

    // .outer .inner targets the <span>, even though a <section> sits between them.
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
