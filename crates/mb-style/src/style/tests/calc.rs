use super::*;

// ---- step 5a: calc() and viewport units at style time ----

/// The `<p>` inside `<div>` styled at a 1000×500 viewport.
fn child_values(css: &str) -> (style::StyledNode, style::StyledNode) {
    let (document, root) = parse_html(r#"<div class="p"><p class="c">x</p></div>"#);
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[parse_css(css)],
        style::InteractionState::default(),
        &crate::css::media::MediaContext::new(1000.0, 500.0),
    );
    let child = styled.children[0].clone();
    (styled, child)
}

#[test]
fn font_size_calc_percent_uses_parent_font() {
    let (_, p) = child_values(".p { font-size: 20px } .c { font-size: calc(50% + 2px) }");
    assert_eq!(p.value("font-size"), Some(&Value::Length(12.0, Unit::Px)));
    let (_, p) = child_values(".p { font-size: 20px } .c { font-size: calc(1em + 1vw) }");
    assert_eq!(p.value("font-size"), Some(&Value::Length(30.0, Unit::Px)));
    let (_, p) = child_values(".p { font-size: 20px } .c { font-size: min(50%, 1rem) }");
    assert_eq!(p.value("font-size"), Some(&Value::Length(10.0, Unit::Px)));
}

#[test]
fn line_height_calc_resolves_at_style_time() {
    let (_, p) = child_values(".c { font-size: 10px; line-height: calc(1em + 4px) }");
    assert_eq!(p.value("line-height"), Some(&Value::Length(14.0, Unit::Px)));
    // A percentage of the element's own font size.
    let (_, p) = child_values(".c { font-size: 10px; line-height: calc(150% + 2px) }");
    assert_eq!(p.value("line-height"), Some(&Value::Length(17.0, Unit::Px)));
}

#[test]
fn line_height_unitless_calc_inherits_as_factor() {
    let (div, p) =
        child_values(".p { font-size: 10px; line-height: calc(1 + .5) } .c { font-size: 20px }");
    assert_eq!(div.value("line-height"), Some(&Value::Number(1.5)));
    assert_eq!(p.value("line-height"), Some(&Value::Number(1.5)));
}

#[test]
fn viewport_units_and_calc_resolve_at_style_time() {
    let (div, p) = child_values(
        ".p { width: 50vw; height: calc(100vh - 100px); min-height: 10vmin; max-width: 10vmax }
             .c { font-size: 10px; width: calc(100% - 2em); margin-left: clamp(1px, 1vw, 5px) }",
    );
    assert_eq!(div.value("width"), Some(&Value::Length(500.0, Unit::Px)));
    assert_eq!(div.value("height"), Some(&Value::Length(400.0, Unit::Px)));
    assert_eq!(
        div.value("min-height"),
        Some(&Value::Length(50.0, Unit::Px))
    );
    assert_eq!(
        div.value("max-width"),
        Some(&Value::Length(100.0, Unit::Px))
    );
    // `%` waits for layout; the em is folded.
    match p.value("width") {
        Some(Value::Calc(calc)) => {
            assert!(calc.has_percent());
            assert_eq!(calc.eval(200.0), 180.0);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(p.value("margin-left"), Some(&Value::Length(5.0, Unit::Px)));
}

#[test]
fn calc_of_var_times_minus_one() {
    let (_, p) = child_values(
        ".p { --a: 4px; --b: calc(var(--a) + 1rem) }
             .c { margin-top: calc(var(--a) * -1); padding-left: var(--b) }",
    );
    assert_eq!(p.value("margin-top"), Some(&Value::Length(-4.0, Unit::Px)));
    assert_eq!(
        p.value("padding-left"),
        Some(&Value::Length(20.0, Unit::Px))
    );
}

#[test]
fn style_pass_reports_viewport_height_use() {
    let (document, root) = parse_html(r#"<div class="p"><p class="c">x</p></div>"#);
    let reads = |css: &str| {
        style::style_tree_reading_viewport(
            &document,
            root,
            &[parse_css(css)],
            style::InteractionState::default(),
            &crate::css::media::MediaContext::new(1000.0, 500.0),
        )
        .1
    };
    assert!(!reads(".c { width: 50vw; height: calc(100% - 1em) }"));
    assert!(reads(".c { height: 100vh }"));
    assert!(reads(".c { width: calc(10vmin + 1px) }"));
    assert!(reads(".c { margin-top: min(1px, 10vmax) }"));
}

#[test]
fn a_track_list_on_every_element_is_shared_not_copied() {
    // `* { grid-template-columns: repeat(99999999, [a] 1px) }` is 1000
    // tracks and 1001 names on every node: copying it per node (and
    // per layout clone) took a fuzzer case from 25 to 450ms (step 5b).
    // px tracks need no rewrite, so every node shares the parsed list.
    let shared = |node: &style::StyledNode| match node.value("grid-template-columns") {
        Some(Value::TrackList(list)) => std::sync::Arc::clone(list),
        other => panic!("{other:?}"),
    };
    let (div, p) = child_values("* { grid-template-columns: repeat(99999999, [a] 1px) }");
    assert_eq!(shared(&p).tracks.len(), 1000);
    assert!(std::sync::Arc::ptr_eq(&shared(&div), &shared(&p)));
    // A list that does need units resolved gets its own copy.
    let (_, p) = child_values(".c { grid-template-columns: 1em 1fr }");
    assert_eq!(
        shared(&p).tracks[0],
        crate::css::TrackSize::Length(16.0, Unit::Px)
    );
}

#[test]
fn style_report_names_the_vars_a_failed_substitution_missed() {
    let css = "p { color: var(--nope); width: var(--cyc); --cyc: var(--cyc); \
                   margin-left: var(--nope2, 1px); box-shadow: var(--s) } div { --s: none }";
    let report = report_for("<div><p>x</p></div>", css);
    let missing = |prop: &str| report.missing_vars.get(&sheet_key(css, prop)).cloned();
    assert_eq!(missing("color"), Some(["--nope".to_string()].into()));
    // A cycle reads as missing here too; the probe tells them apart by
    // whether the page declares the name.
    assert_eq!(missing("width"), Some(["--cyc".to_string()].into()));
    // Resolved through its fallback: no failure, nothing recorded.
    assert_eq!(missing("margin-left"), None);
    // `--s: none` is a real `box-shadow` value, not a rejected keyword.
    assert!(report.var_keyword_fallback.is_empty(), "{report:?}");
    assert!(
        !report.iacvt.contains(&sheet_key(css, "box-shadow")),
        "{report:?}"
    );
}

#[test]
fn a_sum_that_does_not_fold_has_a_limit() {
    // Code audit 2027-01: each `min()` of a sum is one more level in the
    // value. 20,000 of them took minutes (each walked again as the next one
    // came) and reading the value overflowed the stack.
    let sum = |terms: usize| vec!["min(1px, 50%)"; terms].join(" + ");
    let (_, p) = child_values(&format!(
        ".c {{ width: 3px; width: calc({}) }}",
        sum(20_000)
    ));
    assert_eq!(p.value("width"), Some(&Value::Length(3.0, Unit::Px)));
    let (_, p) = child_values(&format!(".c {{ width: 3px; width: calc({}) }}", sum(20)));
    assert!(matches!(p.value("width"), Some(Value::Calc(_))), "{p:?}");
    // What folds into one sum has none.
    let long = vec!["1px"; 5_000].join(" + ");
    let (_, p) = child_values(&format!(".c {{ width: calc({long}) }}"));
    assert_eq!(p.value("width"), Some(&Value::Length(5_000.0, Unit::Px)));
}
