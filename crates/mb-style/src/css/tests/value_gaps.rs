use super::*;

// ---- F2: value parser gaps ----

#[test]
fn all_css_named_colors_parse() {
    let d = decls(
        "color: tan; background-color: RebeccaPurple; border-top-color: darkgrey;
             outline-color: lightgoldenrodyellow; caret-color: transparent",
    );
    assert_eq!(d["color"], rgba(0xd2, 0xb4, 0x8c, 255));
    assert_eq!(d["background-color"], rgba(0x66, 0x33, 0x99, 255));
    assert_eq!(d["border-top-color"], rgba(0xa9, 0xa9, 0xa9, 255));
    assert_eq!(d["outline-color"], rgba(0xfa, 0xfa, 0xd2, 255));
    assert_eq!(d["caret-color"], rgba(0, 0, 0, 0));
    // All 148 names (the CSS Color 4 list) and `transparent`.
    assert_eq!(super::super::color::NAMED_COLORS.len(), 148);
    assert!(
        super::super::color::NAMED_COLORS
            .iter()
            .all(|(name, _)| super::super::color::named_color(name).is_some())
    );
    assert_eq!(decls("color: currentColor")["color"], kw("currentcolor"));
}

#[test]
fn hex_colors_take_four_and_eight_digits() {
    let d = decls("color: #f008; background-color: #11223380; border-top-color: #ABCD");
    assert_eq!(d["color"], rgba(255, 0, 0, 0x88));
    assert_eq!(d["background-color"], rgba(0x11, 0x22, 0x33, 0x80));
    assert_eq!(d["border-top-color"], rgba(0xaa, 0xbb, 0xcc, 0xdd));
    for bad in ["#12345", "#1234567", "#ggg", "#123456789"] {
        assert!(
            !decls(&format!("color: {bad}")).contains_key("color"),
            "{bad}"
        );
    }
}

#[test]
fn chrome_webkit_aliases_use_the_standard_parser() {
    let d = decls(
        "-webkit-transform: rotate(90deg); -webkit-box-shadow: 0 1px 2px red;
             -webkit-border-radius: 4px; -webkit-flex: 1; -webkit-margin-start: 3px;
             -webkit-transition: opacity .2s; -webkit-box-sizing: border-box",
    );
    assert!(matches!(d["transform"], Value::TransformList(_)), "{d:?}");
    assert!(matches!(d["box-shadow"], Value::BoxShadow(_)), "{d:?}");
    assert_eq!(d["border-top-left-radius"], px(4.0));
    assert_eq!(d["flex-grow"], Value::Number(1.0));
    assert_eq!(d["margin-left"], px(3.0));
    assert_eq!(d["box-sizing"], kw("border-box"));
    assert!(d.contains_key("transition"));
    assert!(!d.keys().any(|k| k.starts_with("-webkit-")), "{d:?}");
    // Not a Chrome alias: no routing (and `-moz-` is never one).
    let d = decls("-webkit-display: grid; -moz-transform: rotate(1deg)");
    assert!(!d.contains_key("display"), "{d:?}");
    assert!(!d.contains_key("transform"), "{d:?}");
}

#[test]
fn transform_values_beyond_translate_and_scale() {
    use super::super::TransformOp::{Matrix, Rotate, Scale, Translate, TranslatePercent};
    let list = |v: &str| match decls(&format!("transform: {v}")).remove("transform") {
        Some(Value::TransformList(ops)) => Some(ops),
        _ => None,
    };
    assert_eq!(list("none"), Some(vec![]));
    assert_eq!(list("translateZ(0)"), Some(vec![]));
    assert_eq!(
        list("translate3d(1px, 2px, 3px)"),
        Some(vec![Translate { x: 1.0, y: 2.0 }])
    );
    assert_eq!(
        list("translate(-50%, 10px)"),
        Some(vec![
            TranslatePercent { x: -50.0, y: 0.0 },
            Translate { x: 0.0, y: 10.0 }
        ])
    );
    assert_eq!(
        list("translateY(-50%)"),
        Some(vec![TranslatePercent { x: 0.0, y: -50.0 }])
    );
    assert_eq!(
        list("TRANSLATEX(1px)"),
        Some(vec![Translate { x: 1.0, y: 0.0 }])
    );
    assert_eq!(list("scale(150%)"), Some(vec![Scale { x: 1.5, y: 1.5 }]));
    assert_eq!(
        list("scale3d(2, 3, 4)"),
        Some(vec![Scale { x: 2.0, y: 3.0 }])
    );
    assert_eq!(
        list("rotateZ(180deg)"),
        Some(vec![Rotate(std::f32::consts::PI)])
    );
    assert_eq!(
        list("matrix(1, 0, 0, 1, 5, 6)"),
        Some(vec![Matrix([1.0, 0.0, 0.0, 1.0, 5.0, 6.0])])
    );
    // Units the renderer can't place are invalid, not silently px.
    assert_eq!(list("translate(1em)"), None);
    assert_eq!(list("scale(2px)"), None);
    assert_eq!(list("none translate(1px)"), None);
    assert_eq!(list("matrix(1, 0, 0, 1, 5)"), None);
}

fn ordered(css: &str) -> Vec<(String, Value)> {
    super::super::parse_inline_style(css)
        .into_iter()
        .map(|d| (d.name, d.value))
        .collect()
}

#[test]
fn logical_longhands_map_to_physical_ones() {
    // Follow-up F1: horizontal-tb, ltr only.
    let got = ordered(
        "inline-size: 10px; block-size: 11px; min-inline-size: 1px; max-block-size: 2px;
             margin-inline-start: 3px; margin-block-end: 4px; padding-inline-end: 5px;
             padding-block-start: 6px; inset-inline-start: 7px; inset-block-end: 8px;
             border-start-end-radius: 9px",
    );
    let names: Vec<_> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "width",
            "height",
            "min-width",
            "max-height",
            "margin-left",
            "margin-bottom",
            "padding-right",
            "padding-top",
            "left",
            "bottom",
            "border-top-right-radius"
        ]
    );
    assert_eq!(got[0].1, length(10.0));
    assert_eq!(got[8].1, length(7.0));
    // Border sides take the side parsers.
    let got = ordered("border-inline-start: 2px solid red; border-block-end-width: 3px");
    let names: Vec<_> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"border-left"), "{names:?}");
    assert!(names.contains(&"border-left-style"), "{names:?}");
    assert!(names.contains(&"border-bottom"), "{names:?}");
    // CSS-wide keywords go to the physical longhand.
    assert_eq!(
        ordered("inline-size: inherit"),
        [("width".to_string(), Value::Keyword("inherit".into()))]
    );
}

#[test]
fn logical_pairs_split_into_start_and_end() {
    assert_eq!(
        ordered("margin-inline: 1px 2px"),
        [
            ("margin-left".into(), length(1.0)),
            ("margin-right".into(), length(2.0))
        ]
    );
    assert_eq!(
        ordered("padding-block: 3px"),
        [
            ("padding-top".into(), length(3.0)),
            ("padding-bottom".into(), length(3.0))
        ]
    );
    assert_eq!(
        ordered("inset-inline: auto 0"),
        [
            ("left".into(), Value::Keyword("auto".into())),
            ("right".into(), length(0.0))
        ]
    );
    assert_eq!(
        ordered("margin-block: auto"),
        [
            ("margin-top".into(), Value::Keyword("auto".into())),
            ("margin-bottom".into(), Value::Keyword("auto".into()))
        ]
    );
    let names: Vec<_> = ordered("border-inline: 2px solid red")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(names.contains(&"border-left".to_string()), "{names:?}");
    assert!(
        names.contains(&"border-right-color".to_string()),
        "{names:?}"
    );
    let names: Vec<_> = ordered("border-block-color: red blue")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["border-top-color", "border-bottom-color"]);
    // Three values, or junk: the declaration drops.
    assert!(ordered("margin-inline: 1px 2px 3px").is_empty());
    assert!(ordered("margin-inline:").is_empty());
}

#[test]
fn logical_properties_with_var_expand_to_physical_longhands() {
    let names: Vec<_> = ordered("margin-inline: var(--a) 2px; inline-size: var(--w)")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["margin-left", "margin-right", "width"]);
}

#[test]
fn media_rule_unfolds_inner_rules_into_top_level_stylesheet() {
    // Phase 6.F: `@media` blocks unfold into the top-level rule list;
    // since compat round 3 2.1 each rule also carries its block, which
    // the cascade evaluates against the viewport.
    let stylesheet = parse(
        r#"
                .foo { color: blue; }
                @media (min-width: 768px) {
                    .foo { color: red; }
                    .bar { display: flex; }
                }
                .baz { font-size: 14px; }
            "#,
    )
    .unwrap();

    assert_eq!(stylesheet.rules.len(), 4);
    // Final cascade order: .foo (mobile) then .foo (desktop), the
    // selectors-crate sort will pick the later one. Source-order
    // here verifies the @media block kept its inner rules.
    let names: Vec<_> = stylesheet
        .rules
        .iter()
        .flat_map(|r| r.declarations.iter().map(|d| d.name.as_str()))
        .collect();
    assert!(names.contains(&"display"), "@media inner rule lost");
}

#[test]
fn unknown_at_rules_are_skipped_without_error() {
    // `@charset` and `@font-face` aren't modeled; the parser must
    // walk past them and keep returning the surrounding qualified
    // rules. Pre-Phase 6.F this was the at-rule behaviour for
    // every variant, including @media — Phase 6.F only carves out
    // @media as a recognised at-rule.
    let stylesheet = parse(
        r#"
                @charset "utf-8";
                @font-face { font-family: "X"; src: url("x.woff"); }
                .foo { color: red; }
            "#,
    )
    .unwrap();

    assert_eq!(stylesheet.rules.len(), 1);
    assert_eq!(stylesheet.rules[0].declarations[0].name, "color");
}

#[test]
fn parses_pt_length_unit() {
    // `10pt` is HN's body font-size; before Phase 6.A the parser fell
    // through to `Keyword("10pt")` and the cascade defaulted body to 16px,
    // making text look 25% small. Now it round-trips as Length(_, Pt) so
    // the cascade can scale it to 13.33px (10 × 4/3).
    let stylesheet = parse(".body { font-size: 10pt; }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(*value, Value::Length(10.0, Unit::Pt));
}

#[test]
fn parses_custom_property_declaration() {
    // A custom property is a token sequence, kept as source text (step
    // 1c) — what it means depends on where it is substituted.
    let stylesheet = parse(":root { --accent: #ff0000; }").unwrap();
    let decl = &stylesheet.rules[0].declarations[0];
    assert_eq!(decl.name, "--accent");
    assert_eq!(decl.value, unparsed(None, "#ff0000"));
}

fn unparsed(shorthand: Option<&str>, raw: &str) -> Value {
    Value::Unparsed {
        shorthand: shorthand.map(String::from),
        raw: raw.into(),
    }
}

#[test]
fn parses_var_reference_with_no_fallback() {
    // Step 1c: any `var(` keeps the value unparsed until the cascade.
    let stylesheet = parse(".a { color: var(--accent); }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(value, &unparsed(None, "var(--accent)"));
}

#[test]
fn parses_var_reference_with_color_fallback() {
    let stylesheet = parse(".a { color: var(--accent, #00ff00); }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(value, &unparsed(None, "var(--accent, #00ff00)"));
}

#[test]
fn custom_property_keeps_raw_tokens() {
    let d = decls("--x: 255,255,255; --y: 0 5px 2px rgba(0,0,0,.2); --e:; --z: red !important");
    assert_eq!(d["--x"], unparsed(None, "255,255,255"));
    assert_eq!(d["--y"], unparsed(None, "0 5px 2px rgba(0,0,0,.2)"));
    assert_eq!(
        d["--e"],
        unparsed(None, ""),
        "an empty custom property is valid"
    );
    assert_eq!(
        d["--z"],
        unparsed(None, "red"),
        "the !important flag is not part of the value"
    );
    let flags = flagged(".a{--z: red !important}");
    assert!(flags[0].2);
}

#[test]
fn var_values_stay_unparsed_and_shorthands_expand_per_longhand() {
    let d = decls("color: rgb(var(--x)); padding: 5px var(--p); border-top-width: var(--w)");
    assert_eq!(d["color"], unparsed(None, "rgb(var(--x))"));
    for side in ["top", "right", "bottom", "left"] {
        assert_eq!(
            d[&format!("padding-{side}")],
            unparsed(Some("padding"), "5px var(--p)")
        );
    }
    // A name the engine stores under another key re-parses through it.
    assert_eq!(
        d["border-top"],
        unparsed(Some("border-top-width"), "var(--w)")
    );
    // `var(` anywhere, even nested in a function or a fallback.
    let d = decls("width: calc(var(--a) + 1px)");
    assert_eq!(d["width"], unparsed(None, "calc(var(--a) + 1px)"));
    // A broken `var()` (not a custom name) drops the declaration.
    assert!(decls("color: var(accent)").is_empty());
}

#[test]
fn calc_declarations_parse_where_lengths_go() {
    let d = decls(
        "width: calc(100% - 16px); margin: 0 calc(50% - 10px); \
             border-width: max(1px, .0625rem); flex: 1 1 min(50%, 200px); \
             height: 100vh; line-height: calc(1 + .5); padding-top: calc(2 * 8px); \
             inset: calc(10% + 1px) 0",
    );
    let is_calc = |name: &str| matches!(d.get(name), Some(Value::Calc(_)));
    for name in [
        "width",
        "margin-right",
        "margin-left",
        "border-top",
        "flex-basis",
        "top",
    ] {
        assert!(is_calc(name), "{name}: {:?}", d.get(name));
    }
    assert_eq!(d.get("margin-top"), Some(&px(0.0)));
    assert_eq!(d.get("height"), Some(&Value::Length(100.0, Unit::Vh)));
    assert_eq!(d.get("line-height"), Some(&Value::Number(1.5)));
    assert_eq!(d.get("padding-top"), Some(&px(16.0)));
    assert_eq!(d.get("left"), Some(&px(0.0)));
}

#[test]
fn calc_is_dropped_where_no_length_goes() {
    let d = decls("color: calc(1px + 1%); display: min(1px, 1%); width: calc(1px * 2px)");
    assert!(d.is_empty(), "{d:?}");
    // A shadow reads its lengths as px: viewport units stay invalid.
    assert!(decls("box-shadow: 0 0 1vw red").is_empty());
}

#[test]
fn logical_pairs_take_functions() {
    // A two-value logical shorthand splits at top-level components; a
    // function is one component (it was cut at `calc(` — step 5a).
    let d = decls(
        "padding-inline: calc(1px + 2px) min(1px, 1%); margin-block: calc(-1 * 4px); \
             padding-block: max(1rem, calc(50vw - 720px + 1rem))",
    );
    assert_eq!(d.get("padding-left"), Some(&px(3.0)));
    assert!(
        matches!(d.get("padding-right"), Some(Value::Calc(_))),
        "{d:?}"
    );
    assert_eq!(d.get("margin-top"), Some(&px(-4.0)));
    assert_eq!(d.get("margin-bottom"), Some(&px(-4.0)));
    assert!(
        matches!(d.get("padding-top"), Some(Value::Calc(_))),
        "{d:?}"
    );
    assert_eq!(d.get("padding-top"), d.get("padding-bottom"));
}
