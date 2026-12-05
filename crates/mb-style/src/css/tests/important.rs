use super::*;

#[test]
fn important_declaration_is_kept_and_flagged() {
    let px = |v| Value::Length(v, Unit::Px);
    assert_eq!(
        flagged(".a{width:1px !important; height:2px}"),
        [
            ("width".to_string(), px(1.0), true),
            ("height".to_string(), px(2.0), false)
        ]
    );
    // Whitespace/comments between `!` and the word, any case.
    for css in [
        ".a{width:1px ! important}",
        ".a{width:1px!IMPORTANT}",
        ".a{width:1px !/**/important }",
    ] {
        assert_eq!(
            flagged(css),
            [("width".to_string(), px(1.0), true)],
            "{css}"
        );
    }
    let sheet = parse(".a{width:1px !important} .b{width:1px}").unwrap();
    assert!(sheet.rules[0].has_important);
    assert!(!sheet.rules[1].has_important);
}

#[test]
fn important_garbage_suffix_drops() {
    // Anything after `!important`, or a `!` that isn't `!important`
    // (the old-IE `!ie` hack), drops the declaration — as in Chrome.
    let decls = flagged(".a{color:red !important foo; width:1px !ie; top:1px !imp; height:2px}");
    assert_eq!(
        decls,
        [("height".to_string(), Value::Length(2.0, Unit::Px), false)]
    );
}

#[test]
fn custom_property_important_strips_flag() {
    let decls = flagged(":root{--x: 5px !important}");
    assert_eq!(
        decls,
        [(
            "--x".to_string(),
            Value::Unparsed {
                shorthand: None,
                raw: "5px".into()
            },
            true
        )]
    );
}

#[test]
fn shorthand_longhands_inherit_important() {
    for css in [
        ".a{margin:1px 2px !important}",
        ".a{padding:1px !important}",
        ".a{border-radius:3px !important}",
        ".a{flex:1 !important}",
        ".a{background:red !important}",
    ] {
        let decls = flagged(css);
        assert!(!decls.is_empty(), "{css}");
        assert!(
            decls.iter().all(|(_, _, important)| *important),
            "{css}: {decls:?}"
        );
    }
}

#[test]
fn important_inside_keyframes_is_ignored() {
    // @keyframes bodies aren't modelled; their `!important` (ignored by
    // spec) must not leak into normal rules.
    let sheet =
        parse("@keyframes k{from{color:red !important}to{color:blue}} .a{color:green}").unwrap();
    assert_eq!(sheet.rules.len(), 1);
    assert!(!sheet.rules[0].has_important);
}

#[test]
fn inline_style_important_is_flagged() {
    let decls = super::super::parse_inline_style("color: red !important; width: 1px");
    let flags: Vec<_> = decls
        .iter()
        .map(|d| (d.name.as_str(), d.important))
        .collect();
    assert_eq!(flags, [("color", true), ("width", false)]);
}

#[test]
fn unitless_zero_is_a_px_length_for_length_properties() {
    // CSS allows a bare `0` wherever a length goes; layout and taffy only
    // read `Length`, so `top: 0` as `Number(0)` was ignored (step 1q).
    let decls = flagged(
        ".a{top:0;left:0;width:0;min-height:0;gap:0;text-indent:0;margin-top:0;flex-basis:0;\
             line-height:0;z-index:0;opacity:0;flex-grow:0}",
    );
    let value = |name: &str| decls.iter().find(|d| d.0 == name).unwrap().1.clone();
    for name in [
        "top",
        "left",
        "width",
        "min-height",
        "row-gap",
        "column-gap",
        "text-indent",
        "margin-top",
        "flex-basis",
    ] {
        assert_eq!(value(name), Value::Length(0.0, Unit::Px), "{name}");
    }
    // Number-valued (and line-height, where a number is a multiplier).
    for name in ["line-height", "z-index", "opacity", "flex-grow"] {
        assert_eq!(value(name), Value::Number(0.0), "{name}");
    }
    // Only zero: a unitless non-zero length stays invalid-ish as before.
    assert_eq!(flagged(".a{top:5}")[0].1, Value::Number(5.0));
}
