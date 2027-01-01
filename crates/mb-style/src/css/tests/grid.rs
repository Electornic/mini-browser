use super::*;

#[test]
fn grid_column_parses_span_form() {
    let stylesheet = parse(".a { grid-column: 2 / span 4; }").unwrap();
    match &stylesheet.rules[0].declarations[0].value {
        Value::GridPlacement(p) => {
            assert_eq!(p.start, GridLine::Index(2));
            assert_eq!(p.end, GridLine::Span(4));
        }
        other => panic!("expected GridPlacement, got {other:?}"),
    }
}

#[test]
fn grid_row_single_index_defaults_end_to_auto() {
    let stylesheet = parse(".a { grid-row: 5; }").unwrap();
    match &stylesheet.rules[0].declarations[0].value {
        Value::GridPlacement(p) => {
            assert_eq!(p.start, GridLine::Index(5));
            assert_eq!(p.end, GridLine::Auto);
        }
        other => panic!("expected GridPlacement, got {other:?}"),
    }
}

#[test]
fn grid_template_areas_parses_quoted_rows_into_cell_map() {
    let stylesheet = parse(r#".g { grid-template-areas: "h h h" "s m m" "f f f"; }"#).unwrap();
    match &stylesheet.rules[0].declarations[0].value {
        Value::TemplateAreas(rows) => {
            assert_eq!(rows.len(), 3);
            assert_eq!(
                rows[0],
                vec![Some("h".into()), Some("h".into()), Some("h".into())]
            );
            assert_eq!(
                rows[1],
                vec![Some("s".into()), Some("m".into()), Some("m".into())]
            );
            assert_eq!(
                rows[2],
                vec![Some("f".into()), Some("f".into()), Some("f".into())]
            );
        }
        other => panic!("expected TemplateAreas, got {other:?}"),
    }
}

#[test]
fn grid_template_areas_recognizes_dot_as_empty_cell() {
    let stylesheet = parse(r#".g { grid-template-areas: "a . b"; }"#).unwrap();
    match &stylesheet.rules[0].declarations[0].value {
        Value::TemplateAreas(rows) => {
            assert_eq!(rows[0], vec![Some("a".into()), None, Some("b".into())]);
        }
        other => panic!("expected TemplateAreas, got {other:?}"),
    }
}

#[test]
fn flex_shorthand_one_number_emits_grow_with_default_shrink() {
    // `flex: <number>` = `<number> 1 0%` (step 1b: the basis was left
    // unset — auto — before).
    let stylesheet = parse(".a { flex: 2; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    assert_eq!(decls.len(), 3);
    assert_eq!(decls[0].name, "flex-grow");
    assert_eq!(decls[0].value, Value::Number(2.0));
    assert_eq!(decls[1].name, "flex-shrink");
    assert_eq!(decls[1].value, Value::Number(1.0));
    assert_eq!(decls[2].value, Value::Length(0.0, Unit::Percent));
}

#[test]
fn grid_template_columns_parses_lengths_and_fractions() {
    let stylesheet = parse(".g { grid-template-columns: 100px 1fr 2fr 50px; }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    let tracks = match value {
        Value::TrackList(tracks) => &tracks.tracks,
        other => panic!("expected TrackList, got {other:?}"),
    };
    assert_eq!(tracks.len(), 4);
    assert_eq!(tracks[0], TrackSize::Length(100.0, Unit::Px));
    assert_eq!(tracks[1], TrackSize::Fraction(1.0));
    assert_eq!(tracks[2], TrackSize::Fraction(2.0));
    assert_eq!(tracks[3], TrackSize::Length(50.0, Unit::Px));
}

#[test]
fn grid_track_list_parses_minmax_and_content_keywords() {
    use super::super::TrackBreadth as B;
    let sheet = parse(
        ".g { grid-template-columns: minmax(0,1fr) min-content max-content minmax(100px, 59.25rem) minmax(min-content, auto); }",
    )
    .unwrap();
    assert_eq!(
        decl(&sheet, "grid-template-columns"),
        Some(&Value::TrackList(std::sync::Arc::new(
            super::super::TrackList::plain(vec![
                TrackSize::MinMax(B::Length(0.0, Unit::Px), B::Fraction(1.0)),
                TrackSize::MinContent,
                TrackSize::MaxContent,
                TrackSize::MinMax(B::Length(100.0, Unit::Px), B::Length(59.25, Unit::Rem)),
                TrackSize::MinMax(B::MinContent, B::Auto),
            ])
        )))
    );
}

#[test]
fn grid_minmax_rejects_a_flexible_minimum_and_bad_arity() {
    // `fr` is not a valid minimum (css-grid-1 §7.2.3); the whole
    // declaration is invalid, like in a browser.
    for bad in [
        "minmax(1fr, 10px)",
        "minmax(10px)",
        "minmax(1px, 2px, 3px)",
        "minmax(5, 1fr)",
    ] {
        let sheet = parse(&format!(".g {{ grid-template-columns: {bad}; }}")).unwrap();
        assert_eq!(decl(&sheet, "grid-template-columns"), None, "{bad}");
    }
}

#[test]
fn grid_template_none_keywords_parse() {
    let sheet = parse(".g { grid-template-areas: none; grid-template-columns: none; }").unwrap();
    assert_eq!(
        decl(&sheet, "grid-template-areas"),
        Some(&Value::Keyword("none".into()))
    );
    assert_eq!(
        decl(&sheet, "grid-template-columns"),
        Some(&Value::Keyword("none".into()))
    );
}

#[test]
fn grid_template_shorthand_rows_slash_columns() {
    // Vector 2022 (Wikipedia): `grid-template: <rows> / <columns>`.
    // The shorthand also resets `grid-template-areas` to `none`.
    let sheet =
        parse(".g { grid-template: min-content 1fr min-content / 12.25rem minmax(0,1fr); }")
            .unwrap();
    assert_eq!(
        decl(&sheet, "grid-template-rows"),
        Some(&Value::TrackList(std::sync::Arc::new(
            super::super::TrackList::plain(vec![
                TrackSize::MinContent,
                TrackSize::Fraction(1.0),
                TrackSize::MinContent
            ])
        )))
    );
    assert_eq!(
        decl(&sheet, "grid-template-columns"),
        Some(&Value::TrackList(std::sync::Arc::new(
            super::super::TrackList::plain(vec![
                TrackSize::Length(12.25, Unit::Rem),
                TrackSize::MinMax(
                    super::super::TrackBreadth::Length(0.0, Unit::Px),
                    super::super::TrackBreadth::Fraction(1.0)
                ),
            ])
        )))
    );
    assert_eq!(
        decl(&sheet, "grid-template-areas"),
        Some(&Value::Keyword("none".into()))
    );
}

#[test]
fn grid_template_shorthand_areas_form() {
    // `[ <string> <track-size>? ]+ [ / <track-list> ]?`
    let sheet = parse(r#".g { grid-template: "a b" 40px 'c d' / 1fr 2fr; }"#).unwrap();
    assert_eq!(
        decl(&sheet, "grid-template-areas"),
        Some(&Value::TemplateAreas(
            vec![
                vec![Some("a".into()), Some("b".into())],
                vec![Some("c".into()), Some("d".into())],
            ]
            .into()
        ))
    );
    assert_eq!(
        decl(&sheet, "grid-template-rows"),
        Some(&Value::TrackList(std::sync::Arc::new(
            super::super::TrackList::plain(vec![
                TrackSize::Length(40.0, Unit::Px),
                TrackSize::Auto
            ])
        )))
    );
    assert_eq!(
        decl(&sheet, "grid-template-columns"),
        Some(&Value::TrackList(std::sync::Arc::new(
            super::super::TrackList::plain(vec![
                TrackSize::Fraction(1.0),
                TrackSize::Fraction(2.0)
            ])
        )))
    );
    // Without columns: rows only, columns reset to none.
    let sheet = parse(r#".g { grid-template: "a" "b"; }"#).unwrap();
    assert_eq!(
        decl(&sheet, "grid-template-columns"),
        Some(&Value::Keyword("none".into()))
    );
}

#[test]
fn grid_template_shorthand_rejects_garbage_whole() {
    for bad in [
        "/ 1fr",
        "1fr /",
        "1fr / 1fr / 1fr",
        "\"a\" 1fr 2fr",
        "1fr \"a\"",
    ] {
        let sheet = parse(&format!(".g {{ grid-template: {bad}; }}")).unwrap();
        assert!(sheet.rules[0].declarations.is_empty(), "{bad}");
    }
    let sheet = parse(".g { grid-template: none; }").unwrap();
    assert_eq!(sheet.rules[0].declarations.len(), 3);
}

#[test]
fn grid_template_columns_rejects_unitless_number() {
    let stylesheet = parse(".g { grid-template-columns: 5; }");
    if let Ok(stylesheet) = stylesheet {
        for rule in stylesheet.rules {
            for decl in rule.declarations {
                if decl.name == "grid-template-columns"
                    && let Value::TrackList(tracks) = decl.value
                {
                    assert!(tracks.tracks.is_empty(), "unitless number should not parse");
                }
            }
        }
    }
}

#[test]
fn flex_shorthand_three_values_emits_all_longhands() {
    let stylesheet = parse(".a { flex: 1 0 80px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    assert_eq!(decls.len(), 3);
    assert_eq!(
        (&decls[0].name, &decls[0].value),
        (&"flex-grow".to_string(), &Value::Number(1.0))
    );
    assert_eq!(
        (&decls[1].name, &decls[1].value),
        (&"flex-shrink".to_string(), &Value::Number(0.0))
    );
    assert_eq!(
        (&decls[2].name, &decls[2].value),
        (&"flex-basis".to_string(), &Value::Length(80.0, Unit::Px))
    );
}
