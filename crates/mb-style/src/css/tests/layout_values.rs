use super::*;

// ---- compat round 4 step 5a: layout values ----

#[test]
fn two_value_gap_sets_row_and_column() {
    let d = decls("gap: 40px 20px");
    assert_eq!(
        (d["row-gap"].clone(), d["column-gap"].clone()),
        (px(40.0), px(20.0))
    );
    let d = decls("gap: 0 8%");
    assert_eq!(d["row-gap"], px(0.0));
    assert_eq!(d["column-gap"], Value::Length(8.0, Unit::Percent));
    // One value sets both; `normal` is a value; `grid-gap` (and the
    // per-axis legacy names) are Chrome's aliases.
    let d = decls("gap: 12px");
    assert_eq!(
        (d["row-gap"].clone(), d["column-gap"].clone()),
        (px(12.0), px(12.0))
    );
    assert_eq!(decls("gap: normal 4px")["row-gap"], kw("normal"));
    let d = decls("grid-gap: 80px 16px");
    assert_eq!(
        (d["row-gap"].clone(), d["column-gap"].clone()),
        (px(80.0), px(16.0))
    );
    assert_eq!(decls("grid-column-gap: 5px")["column-gap"], px(5.0));
    assert!(!decls("gap: 1px").contains_key("gap"));
    // Invalid: negative, three values, a bare number.
    for bad in ["gap: -1px", "gap: 1px 2px 3px", "gap: 4"] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
}

#[test]
fn word_wrap_is_overflow_wrap() {
    let d = decls("overflow-wrap: anywhere; word-wrap: normal");
    assert_eq!(d["overflow-wrap"], kw("normal"));
    assert!(!d.contains_key("word-wrap"));
}

#[test]
fn two_value_overflow_sets_each_axis() {
    let d = decls("overflow: hidden auto");
    assert_eq!(
        (d["overflow-x"].clone(), d["overflow-y"].clone()),
        (kw("hidden"), kw("auto"))
    );
    let d = decls("overflow: clip");
    assert_eq!(
        (d["overflow-x"].clone(), d["overflow-y"].clone()),
        (kw("clip"), kw("clip"))
    );
    assert!(decls("overflow: hidden frob").is_empty());
    assert!(decls("overflow: auto auto auto").is_empty());
}

#[test]
fn flex_flow_sets_direction_and_wrap() {
    let d = decls("flex-flow: column wrap");
    assert_eq!(
        (d["flex-direction"].clone(), d["flex-wrap"].clone()),
        (kw("column"), kw("wrap"))
    );
    // Either order; an omitted one is its initial value.
    let d = decls("flex-flow: wrap");
    assert_eq!(
        (d["flex-direction"].clone(), d["flex-wrap"].clone()),
        (kw("row"), kw("wrap"))
    );
    let d = decls("flex-flow: nowrap row-reverse");
    assert_eq!(d["flex-direction"], kw("row-reverse"));
    for bad in [
        "flex-flow: row column",
        "flex-flow: wrap nowrap",
        "flex-flow: up",
    ] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
}

#[test]
fn aspect_ratio_parses_ratios_and_auto() {
    assert_eq!(
        decls("aspect-ratio: 16 / 9")["aspect-ratio"],
        Value::Number(16.0 / 9.0)
    );
    assert_eq!(
        decls("aspect-ratio: 16/9")["aspect-ratio"],
        Value::Number(16.0 / 9.0)
    );
    assert_eq!(
        decls("aspect-ratio: 1.5")["aspect-ratio"],
        Value::Number(1.5)
    );
    assert_eq!(decls("aspect-ratio: auto")["aspect-ratio"], kw("auto"));
    assert_eq!(
        decls("aspect-ratio: auto 2/1")["aspect-ratio"],
        Value::Number(2.0)
    );
    // A 0 side is degenerate: `auto` (css-sizing-4 §5.1).
    assert_eq!(decls("aspect-ratio: 0 / 1")["aspect-ratio"], kw("auto"));
    for bad in [
        "aspect-ratio: -1",
        "aspect-ratio: 1 / 2 / 3",
        "aspect-ratio: 1px",
    ] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
}

#[test]
fn grid_line_pairs_take_negative_lines_names_and_four_value_areas() {
    let placement = |body: &str, name: &str| match &decls(body)[name] {
        Value::GridPlacement(p) => (p.start.clone(), p.end.clone()),
        other => panic!("{body}: {other:?}"),
    };
    assert_eq!(
        placement("grid-row: 2/-1", "grid-row"),
        (GridLine::Index(2), GridLine::Index(-1))
    );
    assert_eq!(
        placement("grid-row: header/footnote", "grid-row"),
        (
            GridLine::Named("header".into(), 1),
            GridLine::Named("footnote".into(), 1)
        )
    );
    // A lone name copies to the end; `2 a` is the 2nd line named `a`.
    assert_eq!(
        placement("grid-column: feature-list", "grid-column"),
        (
            GridLine::Named("feature-list".into(), 1),
            GridLine::Named("feature-list".into(), 1)
        )
    );
    assert_eq!(
        placement("grid-column: 2 a / span 3", "grid-column").0,
        GridLine::Named("a".into(), 2)
    );
    // `grid-area`: row-start / column-start / row-end / column-end.
    let d = decls("grid-area: 1/2/auto/-1");
    assert_eq!(d["grid-area"], kw("auto"));
    assert_eq!(
        placement("grid-area: 1/2/auto/-1", "grid-row"),
        (GridLine::Index(1), GridLine::Auto)
    );
    assert_eq!(
        placement("grid-area: 1/2/auto/-1", "grid-column"),
        (GridLine::Index(2), GridLine::Index(-1))
    );
    // Omitted lines: `auto` after a number, a copy after a name.
    assert_eq!(
        placement("grid-area: 1/1", "grid-row"),
        (GridLine::Index(1), GridLine::Auto)
    );
    assert_eq!(
        placement("grid-area: labels/1/labels/-1", "grid-row"),
        (
            GridLine::Named("labels".into(), 1),
            GridLine::Named("labels".into(), 1)
        )
    );
    // One name is also the area.
    assert_eq!(decls("grid-area: main")["grid-area"], kw("main"));
    assert_eq!(
        placement("grid-area: main", "grid-column"),
        (
            GridLine::Named("main".into(), 1),
            GridLine::Named("main".into(), 1)
        )
    );
    // Invalid: line 0, `span 0`, five lines, `span` alone.
    for bad in [
        "grid-row: 0",
        "grid-column: span 0",
        "grid-area: 1/2/3/4/5",
        "grid-row: span",
        "grid-row: auto 1",
    ] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
}

#[test]
fn webkit_sticky_is_parsed_as_sticky() {
    // Compat round 6 3d: Chrome's alias (kakaocorp writes it first).
    let kw = |k: &str| Some(Value::Keyword(k.into()));
    assert_eq!(
        decls("position: -webkit-sticky").get("position").cloned(),
        kw("sticky")
    );
    assert_eq!(
        decls("position: -WEBKIT-STICKY").get("position").cloned(),
        kw("sticky")
    );
    assert_eq!(
        decls("position: -webkit-sticky; position: sticky")
            .get("position")
            .cloned(),
        kw("sticky")
    );
}
