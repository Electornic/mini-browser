use super::*;

// ---- 1b: value parsers (docs/compat-round3.md 1단계) ----

#[test]
fn border_shorthand_expands_to_longhands() {
    let d = decls("border: 1px solid #ccc");
    for side in ["top", "right", "bottom", "left"] {
        assert_eq!(d[&format!("border-{side}")], px(1.0), "{side}");
        assert_eq!(d[&format!("border-{side}-style")], kw("solid"), "{side}");
        assert_eq!(
            d[&format!("border-{side}-color")],
            rgb(0xcc, 0xcc, 0xcc),
            "{side}"
        );
    }
    let d = decls("border-top: 2px dashed red");
    assert_eq!(d["border-top"], px(2.0));
    assert_eq!(d["border-top-style"], kw("dashed"));
    assert_eq!(d["border-top-color"], rgb(255, 0, 0));
    assert!(!d.contains_key("border-left"));
    // Any order; omitted parts reset to their initial values (medium /
    // none / currentcolor), as in Chrome.
    let d = decls("border-bottom: red solid");
    assert_eq!(d["border-bottom"], px(3.0));
    assert_eq!(d["border-bottom-style"], kw("solid"));
    let d = decls("border: 2px solid");
    assert_eq!(d["border-left-color"], kw("currentcolor"));
    let d = decls("border: none");
    assert_eq!(d["border-top-style"], kw("none"));
    let d = decls("border: 0");
    assert_eq!(d["border-top"], px(0.0));
    let d = decls("border-width: 1px 2px");
    assert_eq!(
        [
            &d["border-top"],
            &d["border-right"],
            &d["border-bottom"],
            &d["border-left"]
        ],
        [&px(1.0), &px(2.0), &px(1.0), &px(2.0)]
    );
    let d = decls("border-width: thin medium thick 0");
    assert_eq!(
        [
            &d["border-top"],
            &d["border-right"],
            &d["border-bottom"],
            &d["border-left"]
        ],
        [&px(1.0), &px(3.0), &px(5.0), &px(0.0)]
    );
    let d = decls("border-style: solid none");
    assert_eq!(
        (&d["border-top-style"], &d["border-left-style"]),
        (&kw("solid"), &kw("none"))
    );
    let d = decls("border-color: red blue");
    assert_eq!(
        (&d["border-top-color"], &d["border-right-color"]),
        (&rgb(255, 0, 0), &rgb(0, 0, 255))
    );
    // A real longhand width folds onto the existing key.
    let d = decls("border-left-width: 4px");
    assert_eq!(d["border-left"], px(4.0));
    // Junk drops the whole declaration.
    assert!(decls("border: 1px solid red blue").is_empty());
    assert!(decls("border: 1px 2px solid").is_empty());
}

#[test]
fn font_family_list_parses() {
    let d = decls(r#"font-family: "Helvetica Neue", Arial, sans-serif"#);
    assert_eq!(
        d["font-family"],
        Value::FontFamilies(vec![
            "Helvetica Neue".into(),
            "Arial".into(),
            "sans-serif".into()
        ])
    );
    let d = decls("font-family: Apple SD Gothic Neo, monospace");
    assert_eq!(
        d["font-family"],
        Value::FontFamilies(vec!["Apple SD Gothic Neo".into(), "monospace".into()])
    );
    assert!(decls("font-family: Arial,, serif").is_empty());
}

#[test]
fn box_shadow_list_keeps_first_layer() {
    let d = decls("box-shadow: 0 1px 2px red, 0 2px 4px rgba(0,0,0,.5)");
    match &d["box-shadow"] {
        Value::BoxShadow(BoxShadow {
            offset_y, color, ..
        }) => {
            assert_eq!((*offset_y, color.r), (1.0, 255));
        }
        other => panic!("{other:?}"),
    }
    // `inset` layers parse but aren't painted: the first outset one is.
    let d = decls("box-shadow: inset 0 1px red, 0 3px blue");
    assert!(matches!(&d["box-shadow"], Value::BoxShadow(s) if s.offset_y == 3.0));
    let d = decls("box-shadow: inset 0 1px red");
    assert_eq!(d["box-shadow"], kw("none"));
    assert_eq!(decls("box-shadow: none")["box-shadow"], kw("none"));
    assert!(decls("box-shadow: 0 1px red,").is_empty());
}

#[test]
fn transition_parses_without_drop() {
    for (name, value) in [
        (
            "transition",
            "opacity .2s ease, transform .3s cubic-bezier(.2,0,0,1)",
        ),
        ("animation", "spin 1s linear infinite"),
        ("transition-property", "opacity, transform"),
        ("animation-timing-function", "steps(4, end)"),
    ] {
        let d = decls(&format!("{name}: {value}"));
        assert!(d.contains_key(name), "{name}: {d:?}");
    }
}

#[test]
fn clip_rect_and_clip_path_inset_are_kept() {
    let rect = |top, right, bottom, left| {
        Value::ClipBox(ClipBox {
            function: ClipFunction::Rect,
            edges: [top, right, bottom, left],
        })
    };
    let l = |v| ClipEdge::Length(v, Unit::Px);
    assert_eq!(
        decls("clip: rect(0 0 0 0)")["clip"],
        rect(l(0.0), l(0.0), l(0.0), l(0.0))
    );
    assert_eq!(
        decls("clip: rect(1px, 1px, 1px, 1px)")["clip"],
        rect(l(1.0), l(1.0), l(1.0), l(1.0))
    );
    assert_eq!(
        decls("clip: rect(0, auto, 10px, auto)")["clip"],
        rect(l(0.0), ClipEdge::Auto, l(10.0), ClipEdge::Auto)
    );
    let inset = |v| ClipEdge::Length(v, Unit::Percent);
    assert_eq!(
        decls("clip-path: inset(50%)")["clip-path"],
        Value::ClipBox(ClipBox {
            function: ClipFunction::Inset,
            edges: [inset(50.0); 4]
        })
    );
    assert!(matches!(
        decls("clip-path: inset(0 0 0 0 round 4px)")["clip-path"],
        Value::ClipBox(_)
    ));
    assert_eq!(decls("clip: auto")["clip"], kw("auto"));
}

#[test]
fn light_dark_picks_first() {
    assert_eq!(
        decls("color: light-dark(#fff, #000)")["color"],
        rgb(255, 255, 255)
    );
    assert_eq!(
        decls("background-color: light-dark(red, blue)")["background-color"],
        rgb(255, 0, 0)
    );
    assert!(decls("color: light-dark(#fff)").is_empty());
}

#[test]
fn flex_shorthand_three_values_with_auto_basis() {
    let flex = |body: &str| {
        let d = decls(body);
        (
            d.get("flex-grow").cloned(),
            d.get("flex-shrink").cloned(),
            d.get("flex-basis").cloned(),
        )
    };
    let n = |v| Some(Value::Number(v));
    let pct = |v| Some(Value::Length(v, Unit::Percent));
    assert_eq!(flex("flex: 1 1 auto"), (n(1.0), n(1.0), Some(kw("auto"))));
    assert_eq!(flex("flex: 0 0 120px"), (n(0.0), n(0.0), Some(px(120.0))));
    assert_eq!(flex("flex: 1 1 0"), (n(1.0), n(1.0), Some(px(0.0))));
    assert_eq!(flex("flex: 1 1 0%"), (n(1.0), n(1.0), pct(0.0)));
    assert_eq!(
        flex("flex: 1"),
        (n(1.0), n(1.0), pct(0.0)),
        "<number> → basis 0%"
    );
    assert_eq!(flex("flex: 2 3"), (n(2.0), n(3.0), pct(0.0)));
    assert_eq!(flex("flex: 100px"), (n(1.0), n(1.0), Some(px(100.0))));
    assert_eq!(flex("flex: auto 2"), (n(2.0), n(1.0), Some(kw("auto"))));
    assert_eq!(flex("flex: none"), (n(0.0), n(0.0), Some(kw("auto"))));
    assert_eq!(flex("flex: auto"), (n(1.0), n(1.0), Some(kw("auto"))));
    // `initial` is a CSS-wide keyword: every longhand gets it and the
    // cascade resolves it to the initial `0 1 auto`.
    assert_eq!(
        flex("flex: initial"),
        (
            Some(kw("initial")),
            Some(kw("initial")),
            Some(kw("initial"))
        )
    );
    assert!(decls("flex: 1 2 3").is_empty());
}

#[test]
fn background_size_two_lengths_and_keywords() {
    let size = |body: &str| decls(body)["background-size"].clone();
    let l = |v| SizeAxis::Length(v, Unit::Px);
    assert_eq!(
        size("background-size: 224px 242px"),
        Value::BackgroundSize(BackgroundSize::Size(l(224.0), l(242.0)))
    );
    assert_eq!(
        size("background-size: cover"),
        Value::BackgroundSize(BackgroundSize::Cover)
    );
    assert_eq!(
        size("background-size: contain"),
        Value::BackgroundSize(BackgroundSize::Contain)
    );
    assert_eq!(
        size("background-size: auto"),
        Value::BackgroundSize(BackgroundSize::Size(SizeAxis::Auto, SizeAxis::Auto))
    );
    assert_eq!(
        size("background-size: 50%"),
        Value::BackgroundSize(BackgroundSize::Size(
            SizeAxis::Length(50.0, Unit::Percent),
            SizeAxis::Auto
        ))
    );
    assert_eq!(
        size("background-size: auto 0"),
        Value::BackgroundSize(BackgroundSize::Size(SizeAxis::Auto, l(0.0)))
    );
    // The shorthand's `<position> / <size>` and its position.
    let d = decls("background: url(s.png) no-repeat -10px -20px / 224px 242px");
    assert_eq!(
        d["background-size"],
        Value::BackgroundSize(BackgroundSize::Size(l(224.0), l(242.0)))
    );
    assert_eq!(
        (&d["background-position-x"], &d["background-position-y"]),
        (&px(-10.0), &px(-20.0))
    );
    assert!(matches!(d["background-image"], Value::ImageUrl(_)));
    assert!(decls("background-size: 1px 2px 3px").is_empty());
}

#[test]
fn inset_shorthand_expands_to_offsets() {
    let d = decls("inset: 0");
    for side in ["top", "right", "bottom", "left"] {
        assert_eq!(d[side], px(0.0), "{side}");
    }
    let d = decls("inset: 1px auto");
    assert_eq!(
        (&d["top"], &d["right"], &d["bottom"], &d["left"]),
        (&px(1.0), &kw("auto"), &px(1.0), &kw("auto"))
    );
}

#[test]
fn global_keywords_and_all_are_kept() {
    for value in ["inherit", "initial", "unset", "revert", "revert-layer"] {
        assert_eq!(decls(&format!("color: {value}"))["color"], kw(value));
        assert_eq!(
            decls(&format!("border: {value}"))["border-top"],
            kw(value),
            "shorthands take them too"
        );
        assert_eq!(decls(&format!("all: {value}"))["all"], kw(value));
    }
    assert!(decls("all: red").is_empty());
}

#[test]
fn negative_flex_factors_are_invalid_and_dropped() {
    // CSS Flexbox: "Negative numbers are invalid" for flex-grow and
    // flex-shrink, so Chrome drops the declaration (an earlier valid one
    // still applies). Kept, a negative shrink weight *grows* overflowing
    // items — the fuzzer saw 1.7e7 px from `flex-shrink: -1`.
    for css in [
        "a{flex-shrink:-1}",
        "a{flex-grow:-0.5}",
        "a{flex:-1}",
        "a{flex:1 -1}",
        "a{flex:1 -1 0px}",
    ] {
        let sheet = parse(css).expect("sheet parses");
        let decls: Vec<_> = sheet.rules.iter().flat_map(|r| &r.declarations).collect();
        assert!(decls.is_empty(), "{css:?}: {decls:?}");
    }
    let sheet = parse("a{flex-shrink:2; flex-shrink:-1; flex: 0 3}").unwrap();
    let decls = &sheet.rules[0].declarations;
    assert_eq!(decls[0].value, Value::Number(2.0));
    assert_eq!(
        decls.len(),
        4,
        "valid declarations stay (flex: grow, shrink, basis): {decls:?}"
    );
}

#[test]
fn non_ascii_hash_color_drops_the_declaration_not_a_panic() {
    // A `#` token's value is an identifier, so it may hold multibyte
    // characters. Three or six bytes of those used to index past the
    // char list or slice inside a character.
    for css in [
        "a{color:#\u{e9}1}",
        "a{color:#\u{d55c}\u{ae00}}",
        "a{color:#ab\u{20ac}}",
    ] {
        let sheet = parse(css).expect("sheet parses");
        let decls: Vec<_> = sheet.rules.iter().flat_map(|r| &r.declarations).collect();
        assert!(
            decls.iter().all(|d| !matches!(d.value, Value::Color(_))),
            "{css:?}: {decls:?}"
        );
    }
}

// The selector AST is now opaque (owned by the `selectors` crate),
// so parser tests assert the public surface (rule count + declarations
// + selector list length) rather than diving into specific selector
// components. Behavioural coverage of combinators / pseudo-classes /
// compound selectors lives in `style::tests`, where it can observe the
// cascade output the parsing actually drives.
#[test]
fn parses_multiple_rules_and_selectors() {
    let stylesheet = parse(
        r#"
                h1, .title {
                    color: #ff0000;
                    font-size: 24px;
                }

                #app {
                    display: block;
                }
            "#,
    )
    .unwrap();

    assert_eq!(stylesheet.rules.len(), 2);
    // First rule: a comma-separated list (`h1, .title`) parses into
    // two branches inside the `SelectorList`.
    assert_eq!(stylesheet.rules[0].selectors.list().len(), 2);
    assert_eq!(
        stylesheet.rules[0].declarations[0].value,
        Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        })
    );
    assert_eq!(
        stylesheet.rules[0].declarations[1].value,
        Value::Length(24.0, Unit::Px)
    );
    // Second rule: a lone `#app` is a single-branch list.
    assert_eq!(stylesheet.rules[1].selectors.list().len(), 1);
}
