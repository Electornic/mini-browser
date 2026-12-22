use super::*;

#[test]
fn ch_unit_scales_with_local_font_size_on_the_same_node() {
    // The element's own font-size is what `ch` resolves against, even
    // when it differs from the inherited / root size — same rule we
    // already enforce for em on non-font-size properties.
    let (document, root) = parse_html(r#"<article class="copy">x</article>"#);
    let stylesheet = parse_css(
        r#"
                .copy {
                    font-size: 20px;
                    max-width: 65ch;
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    // 65 * 20 * 0.5 = 650.
    assert_eq!(
        styled.value("max-width"),
        Some(&Value::Length(650.0, Unit::Px))
    );
}

#[test]
fn pt_unit_resolves_to_four_thirds_px_in_cascade() {
    // 1pt = 1/72in, CSS pins 1in = 96px → 4/3 px. A `padding: 12pt`
    // declaration should land at exactly 16px, the same value Chrome
    // reports in DevTools for the same input.
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(r#".card { padding-left: 12pt; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(
        styled.value("padding-left"),
        Some(&Value::Length(16.0, Unit::Px))
    );
}

#[test]
fn pt_font_size_scales_inherited_em_lengths() {
    // HN-style: body `font-size: 10pt` → 13.333px. A child whose own
    // declarations use em should resolve against that, not the 16px UA
    // default. This is the regression Phase 6.A is built to fix —
    // before pt parsed, `10pt` fell through to a Keyword and the body
    // stayed at 16px.
    let (document, root) = parse_html(r#"<body class="page"><span class="lead">x</span></body>"#);
    let stylesheet = parse_css(
        r#"
                .page { font-size: 10pt; }
                .lead { padding-left: 2em; }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    // body: 10pt → 40/3 ≈ 13.333px.
    match styled.value("font-size") {
        Some(Value::Length(v, Unit::Px)) => {
            assert!((v - 40.0 / 3.0).abs() < 1e-4, "got {v}");
        }
        other => panic!("unexpected font-size: {other:?}"),
    }
    // child padding-left: 2em against 13.333px → 80/3 ≈ 26.666px.
    let child = &styled.children[0];
    match child.value("padding-left") {
        Some(Value::Length(v, Unit::Px)) => {
            assert!((v - 80.0 / 3.0).abs() < 1e-4, "got {v}");
        }
        other => panic!("unexpected padding-left: {other:?}"),
    }
}

#[test]
fn bold_emphasis_tags_cascade_font_weight_and_inherit_to_text() {
    // Phase 6.C: <b>, <strong>, and <th> get a UA `font-weight: bold`
    // default. font-weight is now an inheritable property in the
    // cascade, so the text leaf inside the bolded element sees the
    // same Keyword("bold") and the rasteriser routes shaping through
    // cosmic-text's bold face.
    let (document, root) = parse_html(r#"<p>plain<b>bold</b></p>"#);
    let styled = style::style_tree(&document, root, &[]);

    let bold_span = &styled.children[1];
    assert_eq!(
        bold_span.value("font-weight"),
        Some(&Value::Keyword("bold".into()))
    );
    // The text node inside <b> must inherit the weight — without that
    // the rasteriser still picks the regular face for the actual
    // glyph row.
    let bold_text = &bold_span.children[0];
    assert_eq!(
        bold_text.value("font-weight"),
        Some(&Value::Keyword("bold".into()))
    );
    // And a sibling text node (direct child of <p>) must NOT pick up
    // the weight — inheritance only flows through the styled subtree.
    let plain_text = &styled.children[0];
    assert_eq!(plain_text.value("font-weight"), None);
}

#[test]
fn th_cascades_bold_weight_and_centered_text() {
    // <th> diverges from <td>: same display, but UA-bold + center
    // alignment so a header cell stands out without author CSS.
    let (document, root) = parse_html(r#"<table><tr><th>Hdr</th><td>Body</td></tr></table>"#);
    let styled = style::style_tree(&document, root, &[]);

    let row = &styled.children[0].children[0];
    let th_cell = &row.children[0];
    let td_cell = &row.children[1];

    assert_eq!(
        th_cell.value("font-weight"),
        Some(&Value::Keyword("bold".into()))
    );
    assert_eq!(
        th_cell.value("text-align"),
        Some(&Value::Keyword("center".into()))
    );
    // <td> stays at the cascade default — only <th> opts in.
    assert_eq!(td_cell.value("font-weight"), None);
}

#[test]
fn th_takes_an_alignment_set_on_the_table_over_its_centring() {
    // `table { text-align: left }` (wiki info boxes) aligns header cells
    // too; the page's own `<center>` stops at the table.
    for (table, th, expected) in [
        ("", "", "center"),
        ("text-align: start", "", "center"),
        ("text-align: left", "", "left"),
        ("text-align: right", "", "right"),
        ("text-align: left", "text-align: center", "center"),
        ("", "text-align: inherit", "start"),
    ] {
        let (document, root) = parse_html(&format!(
            r#"<center><table style="{table}"><tr><th style="{th}">Hdr</th></tr></table></center>"#
        ));
        let styled = style::style_tree(&document, root, &[]);
        fn find(node: &style::StyledNode) -> Option<&style::StyledNode> {
            if matches!(&node.node_type, crate::dom::NodeType::Element(e) if e.tag_name == "th") {
                return Some(node);
            }
            node.children.iter().find_map(find)
        }
        assert_eq!(
            find(&styled).expect("a th").value("text-align"),
            Some(&Value::Keyword(expected.into())),
            "table {table:?}, th {th:?}"
        );
    }
}

#[test]
fn sup_cascades_smaller_font_and_super_alignment() {
    // Phase 6.D: <sup> picks up `font-size: smaller` (0.83×) and
    // `vertical-align: super` from the UA stylesheet so footnote
    // markers (Haskell blog `<sup>1</sup>`) shrink + raise instead
    // of squatting at full size in the middle of the line.
    let (document, root) = parse_html(r#"<p class="copy">Body<sup>1</sup></p>"#);
    let stylesheet = parse_css(r#".copy { font-size: 18px; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let sup = &styled.children[1];

    match sup.value("font-size") {
        // 18 × 0.83 = 14.94. Float compare with a small tolerance to
        // keep the test stable if the ratio gets refined.
        Some(Value::Length(v, Unit::Px)) => {
            assert!((v - 18.0 * 0.83).abs() < 1e-3, "got {v}");
        }
        other => panic!("unexpected font-size: {other:?}"),
    }
    assert_eq!(
        sup.value("vertical-align"),
        Some(&Value::Keyword("super".into()))
    );
}

#[test]
fn sub_cascades_smaller_font_and_sub_alignment() {
    // Mirror of the sup test — `<sub>` gets the same shrink with the
    // opposite vertical-align, used by chemistry/equation pages.
    let (document, root) = parse_html(r#"<p class="copy">H<sub>2</sub>O</p>"#);
    let stylesheet = parse_css(r#".copy { font-size: 20px; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let sub = &styled.children[1];

    match sub.value("font-size") {
        Some(Value::Length(v, Unit::Px)) => {
            assert!((v - 20.0 * 0.83).abs() < 1e-3, "got {v}");
        }
        other => panic!("unexpected font-size: {other:?}"),
    }
    assert_eq!(
        sub.value("vertical-align"),
        Some(&Value::Keyword("sub".into()))
    );
}

#[test]
fn inline_style_attribute_overrides_matched_author_rules() {
    // Phase 6.E: per the CSS spec, the `style="..."` attribute beats
    // every selector match. HN's homepage cells use inline `style="width:
    // 60px"` (and friends) to control spacing; without inline-style
    // parsing that declaration was dropped on the floor and the cell
    // fell back to the author rule's width.
    let (document, root) =
        parse_html(r#"<div class="card" style="width: 60px; color: red">x</div>"#);
    let stylesheet = parse_css(r#".card { width: 100px; color: blue; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);

    // Inline width wins over the .card class rule.
    assert_eq!(styled.value("width"), Some(&Value::Length(60.0, Unit::Px)));
    // Inline color wins for the same reason.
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
fn inline_style_falls_back_when_attribute_is_missing() {
    // No `style` attribute → behaviour matches what the cascade
    // produced before Phase 6.E. A regression here would mean the
    // new code is doing something even on un-styled elements.
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(r#".card { color: green; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 128,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn standalone_inline_code_gets_ua_pill_background() {
    // Phase 6.H: a bare `<code>` outside `<pre>` should arrive at
    // the painter with the GitHub-style #f6f8fa background, small
    // em-scaled padding, and a 3px border-radius. Without this the
    // inline `<code>` runs render visually identical to body text
    // on unstyled pages — barely distinguishable from a regular
    // span.
    let (document, root) = parse_html(r#"<p>plain <code>x</code></p>"#);
    let styled = style::style_tree(&document, root, &[]);
    let code = &styled.children[1];

    assert_eq!(
        code.value("background-color"),
        Some(&Value::Color(Color {
            r: 246,
            g: 248,
            b: 250,
            a: 255,
        }))
    );
    // Padding is em-based and resolves to Px during the cascade —
    // 0.3em at the inherited 16px UA default lands at 4.8px.
    assert_eq!(
        code.value("padding-left"),
        Some(&Value::Length(4.8, Unit::Px))
    );
    assert_eq!(
        code.value("border-top-left-radius"),
        Some(&Value::Length(3.0, Unit::Px))
    );
}

#[test]
fn code_inside_pre_skips_pill_to_avoid_double_chrome() {
    // The `<pre>` panel already paints its own faint #f6f8fa
    // background; a nested `<code>` adding another pill would
    // double up and force redundant padding. UA suppresses the
    // pill in that case but still hands down the monospace family
    // (which the existing test already covers).
    let (document, root) = parse_html(r#"<pre><code>x = 1</code></pre>"#);
    let styled = style::style_tree(&document, root, &[]);
    // pre → code is the only child path here.
    let code = &styled.children[0];

    assert_eq!(code.value("padding-left"), None);
    assert_eq!(code.value("border-top-left-radius"), None);
    // Code still inherits the `<pre>`'s background-color through
    // the cascade, but the suppression is about the UA pill — the
    // test confirms we didn't add a *second* layer of chrome.
    // background-color comes through as the inherited pre value;
    // we just verify the pill markers (padding / radius) are absent.
}

#[test]
fn hr_gets_top_border_and_gray_color_ua_defaults() {
    // Phase 6.I: bare `<hr>` should arrive at the painter with a
    // 1px top border and the historical light-gray color, plus a
    // small vertical margin so adjacent paragraphs don't kiss the
    // line. HN's footer divider and the Haskell blog's section
    // breaks both rely on these defaults.
    let (document, root) = parse_html(r#"<hr>"#);
    let styled = style::style_tree(&document, root, &[]);

    assert_eq!(
        styled.value("border-top"),
        Some(&Value::Length(1.0, Unit::Px))
    );
    assert_eq!(
        styled.value("border-color"),
        Some(&Value::Color(Color {
            r: 204,
            g: 204,
            b: 204,
            a: 255,
        }))
    );
    assert_eq!(styled.value("height"), Some(&Value::Length(0.0, Unit::Px)));
}

#[test]
fn var_reference_resolves_against_custom_property_on_same_node() {
    // Both `--accent` and the consuming `color: var(--accent)` live on
    // the same rule, so the resolve pass finds it in the local map.
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(
        r#"
                .card {
                    --accent: #7e2882;
                    color: var(--accent);
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0x7e,
            g: 0x28,
            b: 0x82,
            a: 255,
        }))
    );
}
