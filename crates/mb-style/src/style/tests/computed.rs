use super::*;

#[test]
fn before_and_after_content_resolve_through_their_own_cascade() {
    // 5c-1: `::before`/`::after` rules match in pseudo-element mode only
    // — they don't style the element itself — and their `content`
    // follows specificity and `!important`; `display: none` drops it.
    let (document, root) = parse_html(
        r#"<div><a class="x" id="y" title="T">a</a><b class="x">b</b><i class="x">i</i></div>"#,
    );
    let sheet = parse_css(
        ".x::before { content: \"one\"; color: red } #y::before { content: attr(title) } \
             .x::after { content: \"late\" !important } a.x::after { content: \"early\" } \
             b::before { display: none } i:hover::before { content: \"hover\" }",
    );
    let styled = style::style_tree(&document, root, &[sheet]);
    let generated = |i: usize| styled.children[i].generated.as_deref().cloned();
    let a = generated(0).expect("a has generated content");
    assert_eq!(a.before.unwrap().text, "T");
    assert_eq!(a.after.unwrap().text, "late");
    let b = generated(1).expect("b has an ::after");
    assert_eq!(
        (b.before, b.after.map(|t| t.text)),
        (None, Some("late".into()))
    );
    assert_eq!(
        generated(2).and_then(|g| g.before).map(|t| t.text),
        Some("one".into())
    );
    // The pseudo-element's declarations never reach the element.
    assert_ne!(
        styled.children[0].value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255
        }))
    );
}

#[test]
fn shorthand_var_reparse_resets_the_longhands_it_omits() {
    // Compat round 4 step 5b: `background: var(--x)` with a colour-only
    // value is valid — the position and size it doesn't name are
    // `initial`, not invalid at computed-value time (it used to fill
    // the probe's IACVT count: apple's `rgba(245, 245, 247, .8)`).
    let (document, root) = parse_html(r#"<div><p class="a">x</p></div>"#);
    let sheet = parse_css(
        ".a { background-position: 1px 2px; --x: rgba(245, 245, 247, .8); background: var(--x) }",
    );
    let (styled, report) = style::style_tree_with_report(
        &document,
        root,
        &[sheet],
        style::InteractionState::default(),
        &crate::css::media::MediaContext::new(800.0, 600.0),
    );
    let p = &styled.children[0];
    assert_eq!(
        p.value("background-color"),
        Some(&Value::Color(Color {
            r: 245,
            g: 245,
            b: 247,
            a: 204
        }))
    );
    assert_eq!(p.value("background-position-x"), None, "reset to initial");
    assert!(report.iacvt.is_empty(), "{:?}", report.iacvt);
}

#[test]
fn overflow_visible_on_one_axis_computes_to_auto() {
    // CSS Overflow 3 §3.1 (compat round 4 step 5a): next to a scrolling
    // axis, `visible` computes to `auto` and `clip` to `hidden` — even
    // when the axes come from different declarations. Two clipping
    // axes, or two visible ones, stay as written.
    let (document, root) = parse_html(
        r#"<div><p class="a">x</p><p class="b">x</p><p class="c">x</p><p class="d">x</p></div>"#,
    );
    let sheet = parse_css(
        ".a { overflow-x: hidden } .b { overflow: clip scroll } \
             .c { overflow: hidden visible } .d { overflow: clip visible }",
    );
    let styled = style::style_tree(&document, root, &[sheet]);
    let axes = |i: usize| {
        let node = &styled.children[i];
        let kw = |name: &str| match node.value(name) {
            Some(Value::Keyword(k)) => k.clone(),
            other => format!("{other:?}"),
        };
        (kw("overflow-x"), kw("overflow-y"))
    };
    let pair = |x: &str, y: &str| (x.to_string(), y.to_string());
    assert_eq!(axes(0), pair("hidden", "auto"));
    assert_eq!(axes(1), pair("hidden", "scroll"));
    assert_eq!(axes(2), pair("hidden", "auto"));
    assert_eq!(axes(3), pair("clip", "visible"));
}

#[test]
fn visibility_inherits_and_a_visible_descendant_turns_it_back_on() {
    // Compat round 4 step 1a: `visibility` is inherited (CSS 2.1
    // §11.2); a `visible` descendant of a hidden box is shown.
    let (document, root) = parse_html(
        r#"<div class="menu"><p>hidden text</p><p class="on">shown <b>bold</b></p></div>"#,
    );
    let sheet = parse_css(".menu { visibility: hidden } .on { visibility: visible }");
    let styled = style::style_tree(&document, root, &[sheet]);
    assert!(styled.visibility_hidden());
    let hidden_p = &styled.children[0];
    assert!(hidden_p.visibility_hidden());
    assert!(
        hidden_p.children[0].visibility_hidden(),
        "the text leaf too"
    );
    let shown = &styled.children[1];
    assert!(!shown.visibility_hidden());
    assert!(!shown.children[1].children[0].visibility_hidden());
    // `collapse` hides like `hidden`.
    let (document, root) = parse_html("<div><p>x</p></div>");
    let sheet = parse_css("div { visibility: collapse }");
    let styled = style::style_tree(&document, root, &[sheet]);
    assert!(styled.children[0].visibility_hidden());
}

#[test]
fn pointer_events_inherits_and_an_auto_descendant_takes_clicks_again() {
    // Compat round 4 step 1b: `pointer-events` is inherited; HTML only
    // knows `auto`/`none` — the SVG values read as `auto`.
    let (document, root) =
        parse_html(r#"<div class="deco"><p>x</p><p class="on">y</p><p class="svg">z</p></div>"#);
    let sheet = parse_css(
        ".deco { pointer-events: NONE } .on { pointer-events: auto } .svg { pointer-events: visiblePainted }",
    );
    let styled = style::style_tree(&document, root, &[sheet]);
    assert!(styled.pointer_events_none());
    assert!(styled.children[0].pointer_events_none());
    assert!(
        styled.children[0].children[0].pointer_events_none(),
        "text leaf"
    );
    assert!(!styled.children[1].pointer_events_none());
    assert!(!styled.children[2].pointer_events_none());
}

#[test]
fn inert_flag_follows_the_attribute_down_and_cannot_be_authored() {
    // `inert` (HTML §6.3) is a computed flag like Blink's
    // `ComputedStyle::IsInert`: the attribute's subtree, text included.
    let (document, root) =
        parse_html(r#"<div><section inert><p>x</p></section><p class="t">y</p></div>"#);
    let sheet = parse_css(".t { -internal-inert: inert } section { all: initial }");
    let styled = style::style_tree(&document, root, &[sheet]);
    assert!(!styled.inert());
    let section = &styled.children[0];
    assert!(section.inert(), "`all: initial` doesn't undo the attribute");
    assert!(section.children[0].inert());
    assert!(section.children[0].children[0].inert(), "the text leaf too");
    assert!(!styled.children[1].inert(), "a page can't declare it");
}

#[test]
fn media_rule_applies_only_when_matching() {
    let css = ".t { color: #000001 }
                   @media (max-width: 600px) { .t { color: #000002 } }
                   @media print { .t { color: #000003 } }";
    assert_eq!(color_at(css, 1280.0), rgb(0, 0, 1));
    assert_eq!(color_at(css, 500.0), rgb(0, 0, 2));
}
