use super::*;

#[test]
fn var_reference_falls_back_when_custom_property_is_missing() {
    // No `--accent` declaration anywhere in scope — the fallback wins.
    let (document, root) = parse_html(r#"<div>x</div>"#);
    let stylesheet = parse_css(r#"div { color: var(--accent, #00ff00); }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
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
fn var_reference_resolves_against_inherited_custom_property_from_ancestor() {
    // `--accent` is defined on the outer `<div>` and consumed inside
    // the nested `<span>` — proves custom properties inherit and the
    // var-resolve pass on the child sees the merged map.
    let (document, root) = parse_html(r#"<div class="root"><span>x</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .root { --accent: #ff0000; }
                span  { color: var(--accent); }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let span = &styled.children[0];
    assert_eq!(
        span.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn var_reference_local_definition_shadows_inherited_value() {
    // Child redefines `--accent`; its `color: var(--accent)` should
    // pick up the local value, not the ancestor's.
    let (document, root) = parse_html(r#"<div class="root"><span class="leaf">x</span></div>"#);
    let stylesheet = parse_css(
        r#"
                .root { --accent: #ff0000; }
                .leaf { --accent: #0000ff; color: var(--accent); }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let span = &styled.children[0];
    assert_eq!(
        span.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        }))
    );
}

#[test]
fn var_reference_through_chained_custom_properties() {
    // `--primary` resolves to another var; the resolve loop should
    // chase it to the concrete color.
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(
        r#"
                .card {
                    --base: #112233;
                    --primary: var(--base);
                    color: var(--primary);
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0x11,
            g: 0x22,
            b: 0x33,
            a: 255,
        }))
    );
}

#[test]
fn var_reference_cycle_collapses_to_initial_keyword() {
    // `--a` → `--b` → `--a` would loop forever without cycle protection.
    // The resolve pass should bail out at the first revisited name and
    // produce `Keyword("initial")` instead of recursing — which the
    // CSS-wide keyword pass then resolves to "no value" (step 1b).
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(
        r#"
                .card {
                    --a: var(--b);
                    --b: var(--a);
                    color: var(--a);
                }
            "#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(styled.value("color"), None);
}

#[test]
fn overflowing_length_literal_resolves_to_a_finite_px() {
    // `1e39` overflows f32, so cssparser hands us `inf`; `3e38px` is
    // finite but two of them already overflow when layout adds them.
    // Computed lengths saturate at Blink's LayoutUnit range instead.
    let (document, root) = parse_html(r#"<div class="card">x</div>"#);
    let stylesheet = parse_css(
        r#".card { padding-left: 1e39px; margin-top: -1e39px; width: 3e38px; height: 1e39%; flex-grow: 1e39; }"#,
    );

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let max = style::MAX_CSS_LENGTH;
    assert_eq!(
        styled.value("padding-left"),
        Some(&Value::Length(max, Unit::Px))
    );
    assert_eq!(
        styled.value("margin-top"),
        Some(&Value::Length(-max, Unit::Px))
    );
    assert_eq!(styled.value("width"), Some(&Value::Length(max, Unit::Px)));
    assert_eq!(
        styled.value("height"),
        Some(&Value::Length(max, Unit::Percent))
    );
    assert_eq!(styled.value("flex-grow"), Some(&Value::Number(max)));
}

#[test]
fn compounding_font_size_stays_finite() {
    // 1000% per level overflows f32 after ~40 levels (16 × 10^40), and
    // every em length below it with it.
    let mut source = String::new();
    for _ in 0..45 {
        source.push_str(r#"<div class="big">"#);
    }
    source.push_str(r#"<p class="em">x</p>"#);
    for _ in 0..45 {
        source.push_str("</div>");
    }
    let (document, root) = parse_html(&source);
    let stylesheet = parse_css(".big { font-size: 1000%; } .em { margin-left: 2em; }");

    let styled = style::style_tree(&document, root, &[stylesheet]);
    let deepest_p = find_tag(&styled, "p").expect("the <p> is styled");
    for name in ["font-size", "margin-left"] {
        match deepest_p.value(name) {
            Some(Value::Length(v, Unit::Px)) => {
                assert!(v.is_finite() && *v <= style::MAX_CSS_LENGTH, "{name} = {v}")
            }
            other => panic!("{name} = {other:?}"),
        }
    }
}

#[test]
fn style_report_counts_unresolved_var_as_iacvt() {
    let css = "p { color: var(--undefined); width: var(--w); } div { --w: 5px; }";
    let report = report_for("<div><p>x</p></div>", css);
    assert!(
        report.iacvt.contains(&sheet_key(css, "color")),
        "{report:?}"
    );
    // Resolved on the node that uses it: not IACVT.
    assert!(
        !report.iacvt.contains(&sheet_key(css, "width")),
        "{report:?}"
    );
    assert!(report.var_keyword_fallback.is_empty(), "{report:?}");
}

#[test]
fn style_report_counts_cyclic_var_as_iacvt() {
    let css = "p { --a: var(--b); --b: var(--a); margin-left: var(--a); }";
    let report = report_for("<div><p>x</p></div>", css);
    assert!(
        report.iacvt.contains(&sheet_key(css, "margin-left")),
        "{report:?}"
    );
}

#[test]
fn style_report_counts_substituted_keyword_the_property_rejects() {
    // `wide` is a single-token Keyword; `width` doesn't take it.
    let css = ":root { --w: wide; --c: red; } p { width: var(--w); color: var(--c); }";
    let report = report_for("<div><p>x</p></div>", css);
    assert!(
        report
            .var_keyword_fallback
            .contains(&sheet_key(css, "width")),
        "{report:?}"
    );
    assert!(
        !report
            .var_keyword_fallback
            .contains(&sheet_key(css, "color"))
    );
    assert!(report.iacvt.is_empty(), "{report:?}");
}

#[test]
fn style_report_keeps_the_text_a_failed_reparse_saw() {
    // The probe blames a computed-time failure on what was re-parsed,
    // not on `var()` (step 5 P): here a `calc()` from the custom
    // property (a length times a length — invalid in every engine).
    let css = "div { --w: calc(2px * 3px); } p { width: var(--w); color: var(--undefined); }";
    let report = report_for("<div><p>x</p></div>", css);
    let width = sheet_key(css, "width");
    assert!(report.iacvt.contains(&width), "{report:?}");
    assert_eq!(
        report.reparsed_text.get(&width).map(String::as_str),
        Some("calc(2px * 3px)")
    );
    // The substitution itself failed: nothing was re-parsed.
    let color = sheet_key(css, "color");
    assert!(report.iacvt.contains(&color), "{report:?}");
    assert!(!report.reparsed_text.contains_key(&color), "{report:?}");
}

#[test]
fn style_tree_without_report_matches_with_report() {
    let css = "p { color: var(--undefined); width: var(--w); } div { --w: 5px; }";
    let (document, root) = parse_html("<div><p>x</p></div>");
    let sheet = parse_css(css);
    let plain = style::style_tree(&document, root, std::slice::from_ref(&sheet));
    let (reported, _) = style::style_tree_with_report(
        &document,
        root,
        std::slice::from_ref(&sheet),
        style::InteractionState::default(),
        &crate::css::media::MediaContext::default(),
    );
    assert_eq!(plain, reported);
}
