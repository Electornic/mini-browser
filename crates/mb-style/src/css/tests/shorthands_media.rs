use super::*;

#[test]
fn background_shorthand_with_url_and_repeat_keyword_expands_to_image_longhand() {
    // Phase 5.6: HN's `.votearrow { background: url(grayarrow.gif)
    // no-repeat; }` shape. Pre-5.6 the trailing `no-repeat` token
    // tripped the generic parse_value path so the entire declaration
    // got dropped, which in turn meant the resource fetcher and the
    // painter never saw the URL. The longhand expansion is what
    // lands the value where the rest of the pipeline expects it.
    let stylesheet = parse(r#".vote { background: url("grayarrow.gif") no-repeat; }"#).unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let image = decls
        .iter()
        .find(|d| d.name == "background-image")
        .expect("image longhand missing");
    assert_eq!(image.value, Value::ImageUrl("grayarrow.gif".to_string()),);
    // The trailing `no-repeat` keyword is silently discarded — the
    // toy renderer only paints non-tiled bg images today, so
    // splitting it into its own longhand would be dead plumbing
    // that future work would just delete.
    assert!(
        !decls.iter().any(|d| d.name == "background-repeat"),
        "no-repeat keyword should not synthesise a background-repeat longhand yet",
    );
}

#[test]
fn background_shorthand_with_color_and_url_emits_both_longhands() {
    // Order-insensitive: token role is decided by value shape (Color
    // vs ImageUrl), not position. A page that authors the URL first
    // would also work — important because real CSS authors mix the
    // order freely.
    let stylesheet = parse(r#".panel { background: #ff0000 url("foo.png") no-repeat; }"#).unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let color = decls
        .iter()
        .find(|d| d.name == "background-color")
        .expect("color longhand missing");
    let image = decls
        .iter()
        .find(|d| d.name == "background-image")
        .expect("image longhand missing");
    assert_eq!(
        color.value,
        Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }),
    );
    assert_eq!(image.value, Value::ImageUrl("foo.png".to_string()));
}

#[test]
fn background_shorthand_with_color_only_emits_background_color() {
    // Plain `background: red` — used by pages that want a flat
    // panel without an image. The shorthand walker must handle this
    // without insisting on an image too, otherwise legacy pages
    // that wrote bg colors via the shorthand would lose them.
    // The shorthand also resets the image to `none` (step 1b).
    let stylesheet = parse(r#".panel { background: red; }"#).unwrap();
    let decls = &stylesheet.rules[0].declarations;
    assert_eq!(decls.len(), 2);
    assert_eq!(decls[0].name, "background-color");
    assert!(matches!(decls[0].value, Value::Color(_)));
    assert_eq!(decls[1].value, Value::Keyword("none".into()));
}

#[test]
fn parses_ch_length_unit() {
    // `65ch` is the canonical reading-width unit pages use for body
    // copy. The parser preserves the raw value + unit; cascade later
    // converts it to Px against the element's resolved font-size.
    let stylesheet = parse(".article { max-width: 65ch; }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(*value, Value::Length(65.0, Unit::Ch));
}

#[test]
fn parses_background_position_into_two_longhands() {
    // Phase 6.G: HN's vote arrow uses `background-position: 0 -10px`
    // to slice a vertical sprite strip. The parser splits the
    // 2-value form into the per-axis longhands `background-position-x`
    // / `-y` so the renderer can read them independently at paint
    // time without reparsing the shorthand.
    let stylesheet = parse(".vote { background-position: -10px -20px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let x = decls
        .iter()
        .find(|d| d.name == "background-position-x")
        .expect("x longhand");
    let y = decls
        .iter()
        .find(|d| d.name == "background-position-y")
        .expect("y longhand");
    assert_eq!(x.value, Value::Length(-10.0, Unit::Px));
    assert_eq!(y.value, Value::Length(-20.0, Unit::Px));
}

#[test]
fn background_position_omitted_y_is_center() {
    // Single-value form (only x): the other axis is `center` (5c-4 —
    // it used to fall back to 0; the tile-less painter still reads px
    // only, so an untiled sprite paints as before).
    let stylesheet = parse(".vote { background-position: 5px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let x = decls
        .iter()
        .find(|d| d.name == "background-position-x")
        .expect("x longhand");
    let y = decls
        .iter()
        .find(|d| d.name == "background-position-y")
        .expect("y longhand");
    assert_eq!(x.value, Value::Length(5.0, Unit::Px));
    assert_eq!(y.value, Value::Length(50.0, Unit::Percent));
}

#[test]
fn padding_shorthand_expands_to_four_longhands_clockwise() {
    // Phase 6.K: HN's orange header uses `<table style="padding:2px">`,
    // which never reached layout before because `padding` only landed
    // under the literal shorthand key. The cascade reads
    // `padding-{top|right|bottom|left}`, so the shorthand has to
    // expand at parse time.
    let stylesheet = parse(".hd { padding: 1px 2px 3px 4px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let by_name = |target: &str| {
        decls
            .iter()
            .find(|d| d.name == target)
            .unwrap_or_else(|| panic!("missing {target}"))
            .value
            .clone()
    };
    assert_eq!(by_name("padding-top"), Value::Length(1.0, Unit::Px));
    assert_eq!(by_name("padding-right"), Value::Length(2.0, Unit::Px));
    assert_eq!(by_name("padding-bottom"), Value::Length(3.0, Unit::Px));
    assert_eq!(by_name("padding-left"), Value::Length(4.0, Unit::Px));
}

#[test]
fn padding_single_value_expands_uniformly() {
    // The HN orange-header form: `padding:2px` (no spaces) — every
    // side ends up at the same length.
    let stylesheet = parse(".hd { padding: 2px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    for side in ["top", "right", "bottom", "left"] {
        let target = format!("padding-{side}");
        let decl = decls
            .iter()
            .find(|d| d.name == target)
            .unwrap_or_else(|| panic!("missing {target}"));
        assert_eq!(decl.value, Value::Length(2.0, Unit::Px));
    }
}

#[test]
fn margin_shorthand_accepts_auto_keyword_for_horizontal_centering() {
    // `margin: 0 auto` is the canonical centering trick; `auto` must
    // round-trip as a Keyword so layout's auto-margin path picks it
    // up, while the numeric sides stay as Length.
    let stylesheet = parse(".centered { margin: 0 auto; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;
    let by_name = |target: &str| {
        decls
            .iter()
            .find(|d| d.name == target)
            .unwrap_or_else(|| panic!("missing {target}"))
            .value
            .clone()
    };
    assert_eq!(by_name("margin-top"), Value::Length(0.0, Unit::Px));
    assert_eq!(by_name("margin-right"), Value::Keyword("auto".into()));
    assert_eq!(by_name("margin-bottom"), Value::Length(0.0, Unit::Px));
    assert_eq!(by_name("margin-left"), Value::Keyword("auto".into()));
}

#[test]
fn media_block_is_shared_by_its_rules_and_nested_blocks_chain() {
    let sheet =
        parse(".top{} @media screen { .a{} .b{} @media (min-width: 1px) { .c{} } .d{} } .e{}")
            .unwrap();
    let media: Vec<_> = sheet
        .rules
        .iter()
        .map(|rule| rule.media.as_ref().map(|block| block.index))
        .collect();
    assert_eq!(media, [None, Some(0), Some(0), Some(1), Some(0), None]);
    assert!(std::rc::Rc::ptr_eq(
        sheet.rules[1].media.as_ref().unwrap(),
        sheet.rules[2].media.as_ref().unwrap()
    ));
    assert_eq!(sheet.media.len(), 2);
    let parent = sheet.media[1].parent.as_ref().expect("nested block");
    assert!(std::rc::Rc::ptr_eq(parent, &sheet.media[0]));
}

#[test]
fn deeply_nested_media_blocks_are_bounded() {
    // 10,000 nested blocks must neither overflow the stack nor keep
    // rules past the cap; what follows the nest still parses.
    let depth = 10_000;
    let css = format!(
        "{}.deep{{color:red}}{} .after{{color:blue}}",
        "@media screen{".repeat(depth),
        "}".repeat(depth)
    );
    let sheet = parse(&css).unwrap();
    assert_eq!(sheet.media.len(), super::super::media::MAX_MEDIA_NESTING);
    assert_eq!(
        sheet.rules.len(),
        1,
        "only .after survives: {:?}",
        sheet.rules.len()
    );
    assert!(sheet.rules[0].media.is_none());
}

#[test]
fn layer_blocks_unfold_and_record_the_layer_tree() {
    let sheet = parse(
        "@layer reset, base.x;
             @layer base { .a{} @layer x { .b{} } @media screen { .c{} } }
             @layer { .d{} }
             .e{}",
    )
    .unwrap();
    let layers: Vec<_> = sheet
        .layers
        .iter()
        .map(|l| (l.name.as_deref(), l.parent))
        .collect();
    assert_eq!(
        layers,
        [
            (Some("reset"), None),
            (Some("base"), None),
            (Some("x"), Some(1)),
            (None, None)
        ]
    );
    let rule_layers: Vec<_> = sheet.rules.iter().map(|r| r.layer).collect();
    assert_eq!(rule_layers, [Some(1), Some(2), Some(1), Some(3), None]);
    assert!(sheet.rules[2].media.is_some(), "@media inside a layer");
}

#[test]
fn layer_ranks_are_post_order() {
    // docs/compat-round3.md 2.2: a.b=0, a (direct rules)=1, c=2.
    let sheet = parse("@layer a { @layer b { .x{} } .y{} } @layer c { .z{} }").unwrap();
    let ranks = super::super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
    let rule_ranks: Vec<_> = sheet
        .rules
        .iter()
        .map(|r| r.layer.map(|l| ranks[0][l as usize]))
        .collect();
    assert_eq!(rule_ranks, [Some(0), Some(1), Some(2)]);
}

#[test]
fn deeply_nested_media_in_a_style_rule_is_bounded() {
    let depth = 10_000;
    let css = format!(
        ".a{{{}color:red{}}} .after{{color:blue}}",
        "@media screen{".repeat(depth),
        "}".repeat(depth)
    );
    let sheet = parse(&css).unwrap();
    assert_eq!(sheet.media.len(), super::super::media::MAX_MEDIA_NESTING);
    assert!(sheet.rules.iter().all(|rule| rule.media.is_none()));
    assert_eq!(sheet.rules.len(), 2);
}

#[test]
fn media_in_a_rule_of_many_selectors_is_bounded() {
    let selectors: Vec<String> = (0..2_000).map(|n| format!(".c{n}")).collect();
    let css = format!(
        "{}{{{}}} .after{{@media screen{{color:blue}}}}",
        selectors.join(","),
        "top:0;@media screen{top:0}".repeat(2_000)
    );
    let sheet = parse(&css).unwrap();
    let entries: usize = sheet
        .rules
        .iter()
        .map(|it| it.selectors.0.slice().len())
        .sum();
    assert!(entries < 30_000, "{entries}");
    assert_eq!(sheet.rules.last().unwrap().declarations.len(), 1);
}

#[test]
fn deeply_nested_layer_blocks_are_bounded() {
    // Nested `@layer`/`@media` blocks share one depth cap; past it the
    // block's rules are dropped and what follows still parses.
    let depth = 10_000;
    for open in [
        "@layer{",
        "@layer a{",
        "@media screen{@layer{",
        "@supports (display:grid){",
        "@supports not (x:y){@layer{",
    ] {
        let css = format!(
            "{}.deep{{color:red}}{} .after{{color:blue}}",
            open.repeat(depth),
            "}".repeat(depth * open.matches('{').count())
        );
        let sheet = parse(&css).unwrap();
        assert_eq!(sheet.rules.len(), 1, "only .after survives ({open})");
        assert!(sheet.rules[0].layer.is_none());
        assert!(sheet.layers.len() <= super::super::media::MAX_MEDIA_NESTING);
        let ranks = super::super::layer::document_layer_ranks(&[sheet]);
        assert!(ranks[0].len() <= super::super::media::MAX_MEDIA_NESTING);
    }
}

#[test]
fn long_layer_names_and_many_layers_stay_bounded() {
    // A dotted name deeper than the nesting cap is invalid (block
    // dropped); 50,000 anonymous layers rank in linear time.
    let long = vec!["a"; 10_000].join(".");
    let sheet = parse(&format!("@layer {long} {{ .x{{}} }} @layer {long}; .y{{}}")).unwrap();
    assert_eq!(sheet.rules.len(), 1);
    assert!(sheet.layers.is_empty());
    let many = "@layer { .x{} }".repeat(50_000);
    let sheet = parse(&many).unwrap();
    let ranks = super::super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
    assert_eq!(ranks[0].len(), 50_000);
    assert_eq!(ranks[0][49_999], 49_999);
    // Deeply nested names in one chain rank without recursion.
    let chain: String = (0..super::super::media::MAX_MEDIA_NESTING)
        .map(|i| format!("@layer l{i};@layer l{i}{{"))
        .collect::<String>()
        + &"}".repeat(super::super::media::MAX_MEDIA_NESTING);
    let sheet = parse(&chain).unwrap();
    let ranks = super::super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
    assert_eq!(ranks[0].first(), Some(&(ranks[0].len() as u32 - 1)));
}
