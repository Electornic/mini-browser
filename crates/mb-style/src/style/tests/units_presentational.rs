use super::*;

#[test]
fn em_on_other_properties_uses_own_resolved_font_size() {
    let (document, root) = parse_html(r#"<div id="outer"><div id="inner"></div></div>"#);
    let stylesheet = parse_css(
        r#"
                #outer { font-size: 20px; }
                #inner { font-size: 1.5em; padding-left: 2em; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let inner = &styled.children[0];

    // padding 2em uses inner's resolved font-size (30px), not the parent's: 60px.
    assert_eq!(
        inner.value("padding-left"),
        Some(&Value::Length(60.0, Unit::Px))
    );
}

#[test]
fn rem_resolves_against_root_font_size_regardless_of_depth() {
    let (document, root) =
        parse_html(r#"<div id="root"><div class="middle"><div class="leaf"></div></div></div>"#);
    let stylesheet = parse_css(
        r#"
                #root { font-size: 24px; }
                .middle { font-size: 12px; }
                .leaf { padding-left: 0.5rem; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let leaf = &styled.children[0].children[0];

    // 0.5rem references the root font-size (24px), independent of the .middle ancestor.
    assert_eq!(
        leaf.value("padding-left"),
        Some(&Value::Length(12.0, Unit::Px))
    );
}

#[test]
fn the_roots_own_font_size_is_resolved_once() {
    // (rem in it is the initial 16px; what it comes to is every other rem.)
    let (document, root) =
        parse_html(r#"<html><head></head><body><p class="leaf"></p></body></html>"#);
    for (css, size) in [
        ("html { font-size: 1.25rem }", 20.0),
        ("html { font-size: calc(1rem + 2px) }", 18.0),
        ("html { font-size: 62.5% }", 10.0),
        ("html { --fs: 62.5%; font-size: var(--fs) }", 10.0),
        (
            "html { --fs: 2rem; font: 1em/1 serif; font-size: var(--fs) }",
            32.0,
        ),
        ("html { font-size: var(--none, 50%) }", 8.0),
    ] {
        let sheet = parse_css(&format!(
            "{css} .leaf {{ padding-left: 2rem }} html {{ padding-left: 1rem }}"
        ));
        let styled = style::style_tree(&document, root, &[sheet]);
        let leaf = &styled.children[1].children[0];
        for (node, property, px) in [
            (&styled, "font-size", size),
            (&styled, "padding-left", size),
            (leaf, "font-size", size),
            (leaf, "padding-left", size * 2.0),
        ] {
            assert_eq!(
                node.value(property),
                Some(&Value::Length(px, Unit::Px)),
                "{css}: {property}"
            );
        }
    }
}

#[test]
fn percent_on_non_font_properties_stays_unresolved_until_layout() {
    let (document, root) = parse_html(r#"<div class="card"></div>"#);
    let stylesheet = parse_css(".card { width: 50%; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);

    // Percent on width is held back for the layout layer to resolve against the
    // containing block's content width.
    assert_eq!(
        styled.value("width"),
        Some(&Value::Length(50.0, Unit::Percent))
    );
}

#[test]
fn pre_gets_monospace_white_space_padding_and_background_ua_defaults() {
    // Phase 5.5: a bare `<pre>` should arrive at the renderer with the
    // four UA defaults that turn it into a recognizable code block —
    // monospace family, `white-space: pre` so newlines survive,
    // padding so the text doesn't kiss the edge, and a faint
    // background so the block reads as a panel even with no author
    // CSS. Without these, a code-heavy page (Haskell Blog) renders
    // its code blocks as one-line proportional prose.
    let (document, root) = parse_html(r#"<pre>x</pre>"#);
    let styled = style::style_tree(&document, root, &[]);

    assert_eq!(
        styled.value("white-space"),
        Some(&Value::Keyword("pre".into()))
    );
    assert_eq!(
        styled.value("font-family"),
        Some(&Value::Keyword("monospace".into()))
    );
    assert_eq!(
        styled.value("padding-left"),
        Some(&Value::Length(10.0, Unit::Px))
    );
    assert_eq!(
        styled.value("padding-top"),
        Some(&Value::Length(8.0, Unit::Px))
    );
    assert_eq!(
        styled.value("background-color"),
        Some(&Value::Color(Color {
            r: 246,
            g: 248,
            b: 250,
            a: 255,
        }))
    );
}

#[test]
fn code_kbd_samp_tt_get_monospace_font_family_ua_default() {
    // Phase 5.5: the four phrasing tags whose UA stylesheet maps to
    // `font-family: monospace`. The renderer routes shaping through
    // cosmic-text's Family::Monospace whenever the cascaded keyword is
    // `monospace`, so without this default an unstyled `<code>` would
    // shape with the proportional fallback even though the tag's
    // semantic meaning is "verbatim source text".
    for tag in ["code", "kbd", "samp", "tt"] {
        let (document, root) = parse_html(&format!("<{tag}>x</{tag}>"));
        let styled = style::style_tree(&document, root, &[]);
        assert_eq!(
            styled.value("font-family"),
            Some(&Value::Keyword("monospace".into())),
            "{tag} should default to font-family: monospace",
        );
    }
}

#[test]
fn pre_font_family_inherits_to_text_and_nested_code_child() {
    // The renderer reads `font-family` off each text-bearing leaf, so
    // the UA default on `<pre>` only matters if it inherits down.
    // This locks in the contract for both the immediate text child
    // and a `<pre><code>...` nesting (the canonical code-block
    // markup) — both must see `monospace` on the leaf the painter
    // actually shapes.
    let (document, root) = parse_html(r#"<pre><code>x</code></pre>"#);
    let styled = style::style_tree(&document, root, &[]);
    let code = &styled.children[0];
    let text = &code.children[0];

    assert_eq!(
        code.value("font-family"),
        Some(&Value::Keyword("monospace".into()))
    );
    assert_eq!(
        text.value("font-family"),
        Some(&Value::Keyword("monospace".into()))
    );
}

#[test]
fn white_space_inherits_from_parent_to_text_child() {
    // The text-collapse helper reads `white-space` off the *text*
    // node's specified style. Without inheritance, a parent <pre>
    // declaring `white-space: pre` wouldn't reach the text child
    // and the renderer would still collapse newlines.
    let (document, root) = parse_html(r#"<pre>line one</pre>"#);
    let stylesheet = parse_css("pre { white-space: pre; }");
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let text_child = &styled.children[0];

    assert_eq!(
        text_child.value("white-space"),
        Some(&Value::Keyword("pre".into()))
    );
}

#[test]
fn presentational_bgcolor_attribute_maps_to_background_color() {
    // Legacy `<body bgcolor="...">` style: bgcolor takes named, hex, and
    // bare-hex (no `#`) values. The cascade picks each up so the painted
    // background matches what HTML 4 / Wikipedia infoboxes intended.
    let (document, body) = parse_html(r##"<body bgcolor="#ffeeaa"></body>"##);
    let styled = style::style_tree(&document, body, &[]);
    assert_eq!(
        styled.value("background-color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 238,
            b: 170,
            a: 255,
        }))
    );

    let (document, body) = parse_html(r#"<body bgcolor="white"></body>"#);
    let styled = style::style_tree(&document, body, &[]);
    assert_eq!(
        styled.value("background-color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        }))
    );

    let (document, body) = parse_html(r#"<body bgcolor="ff0000"></body>"#);
    let styled = style::style_tree(&document, body, &[]);
    assert_eq!(
        styled.value("background-color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn presentational_width_height_map_to_length_or_percent() {
    // `<img width="200" height="100">` and `<table width="50%">` are the
    // two shapes that real pages still use today. Bare digits become
    // px lengths; trailing `%` produces a percent length so layout
    // resolves it against the containing block.
    let (document, img) = parse_html(r#"<img src="x.png" width="200" height="100"/>"#);
    let styled = style::style_tree(&document, img, &[]);
    assert_eq!(styled.value("width"), Some(&Value::Length(200.0, Unit::Px)));
    assert_eq!(
        styled.value("height"),
        Some(&Value::Length(100.0, Unit::Px))
    );

    let (document, table) = parse_html(r#"<table width="50%"></table>"#);
    let styled = style::style_tree(&document, table, &[]);
    assert_eq!(
        styled.value("width"),
        Some(&Value::Length(50.0, Unit::Percent))
    );
}

#[test]
fn presentational_align_maps_to_text_align_or_float_per_tag() {
    // On block-level / table-section tags `align="center"` becomes
    // text-align; on floatable embeds (img/table) only `left`/`right`
    // map to CSS float, since there's no clean "float center" in CSS.
    let (document, p) = parse_html(r#"<p align="center">hi</p>"#);
    let styled = style::style_tree(&document, p, &[]);
    assert_eq!(
        styled.value("text-align"),
        Some(&Value::Keyword("center".into()))
    );

    let (document, img) = parse_html(r#"<img src="x.png" align="right"/>"#);
    let styled = style::style_tree(&document, img, &[]);
    assert_eq!(styled.value("float"), Some(&Value::Keyword("right".into())));

    // align="center" on an <img> isn't translated — modern equivalent
    // is `margin: auto`, which our layout doesn't honor for floats.
    let (document, img) = parse_html(r#"<img src="x.png" align="center"/>"#);
    let styled = style::style_tree(&document, img, &[]);
    assert_eq!(styled.value("float"), None);
    assert_eq!(styled.value("text-align"), None);
}

#[test]
fn presentational_border_attribute_emits_uniform_border_with_solid_style() {
    // `<table border="1">` is the canonical "give me a visible grid"
    // shorthand. Real browsers expand it to a 1px solid border on
    // every side; we match that so an unstyled markup table at least
    // shows its outer border (cell borders need full table layout).
    let (document, table) = parse_html(r#"<table border="2"></table>"#);
    let styled = style::style_tree(&document, table, &[]);
    assert_eq!(
        styled.value("border-top"),
        Some(&Value::Length(2.0, Unit::Px))
    );
    assert_eq!(
        styled.value("border-right"),
        Some(&Value::Length(2.0, Unit::Px))
    );
    assert_eq!(
        styled.value("border-bottom"),
        Some(&Value::Length(2.0, Unit::Px))
    );
    assert_eq!(
        styled.value("border-left"),
        Some(&Value::Length(2.0, Unit::Px))
    );
    assert_eq!(
        styled.value("border-style"),
        Some(&Value::Keyword("solid".into()))
    );

    // border="0" is the "drop the link border on an image" idiom; emit
    // explicit zero lengths but skip the solid keyword (a 0-width
    // border has no visible style).
    let (document, img) = parse_html(r#"<img src="x.png" border="0"/>"#);
    let styled = style::style_tree(&document, img, &[]);
    assert_eq!(
        styled.value("border-top"),
        Some(&Value::Length(0.0, Unit::Px))
    );
    assert_eq!(styled.value("border-style"), None);
}

#[test]
fn presentational_hints_lose_to_author_css_but_beat_ua_defaults() {
    // The HTML spec gives presentational hints lower weight than every
    // selector match, so an explicit `body { background: ... }` rule
    // wins over `<body bgcolor="...">`. They still beat plain UA
    // defaults because there isn't one for background-color on body.
    let (document, body) = parse_html(r##"<body bgcolor="#ff0000"></body>"##);
    let stylesheet = parse_css("body { background-color: #00ff00; }");
    let styled = style::style_tree(&document, body, &[stylesheet]);
    assert_eq!(
        styled.value("background-color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn author_styles_override_user_agent_defaults() {
    let (document, root) = parse_html(r#"<body><a href="/next">Next</a></body>"#);
    let stylesheet = parse_css(
        r#"
                body { margin-top: 20px; }
                a { color: #ff0000; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);

    assert_eq!(
        styled.value("margin-top"),
        Some(&Value::Length(20.0, Unit::Px))
    );
    assert_eq!(
        styled.children[0].value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn link_pseudo_matches_anchors_with_href_so_link_color_wins_over_visited() {
    // Real HN ships `a:link { color: black } a:visited { color: gray }`.
    // Without `:link`/`:visited` matching, both rules collapse to bare
    // `a` and source order makes the visited rule win — every link
    // (including unvisited story titles) renders gray. The fix:
    // `:link` matches every `<a href>` (we have no visited set), and
    // `:visited` never matches, so the `a:link` rule's value is the
    // one that survives the cascade.
    let (document, root) = parse_html(r#"<a href="/next">Next</a>"#);
    let stylesheet = parse_css(
        r#"
                a:link { color: #000000; }
                a:visited { color: #828282; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);

    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        }))
    );
}

#[test]
fn link_pseudo_does_not_match_anchors_missing_href() {
    // CSS spec: `:link` only matches anchors that are hyperlinks
    // (i.e. carry an href). A bare `<a>name="…">` style fragment
    // should fall through, so the author's red `a:link` rule does
    // not apply — the anchor keeps the UA default `<a>` colour
    // (~#0066CC) instead of becoming red.
    let (document, root) = parse_html(r#"<a>Just a label</a>"#);
    let stylesheet = parse_css(r#"a:link { color: #ff0000; }"#);
    let styled = style::style_tree(&document, root, &[stylesheet]);

    assert_eq!(
        styled.value("color"),
        Some(&Value::Color(Color {
            r: 0,
            g: 102,
            b: 204,
            a: 255,
        })),
        "anchor without href must keep the UA-default link colour, not the author's :link rule"
    );
}

#[test]
fn center_element_injects_auto_margins_on_block_children() {
    // HN still wraps its main table in `<body><center><table>…</table></center>`
    // and relies on the legacy quirks-mode behaviour where `<center>` makes
    // every block child auto-center. We approximate that with an
    // `margin-left/right: auto` injection on direct children of a
    // `<center>` parent — the existing block layout already centers
    // explicit-width boxes when both margins are auto.
    let (document, root) = parse_html(r#"<center><table><tr><td>x</td></tr></table></center>"#);
    let stylesheet = parse_css(r#""#);
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let table = &styled.children[0];

    assert_eq!(
        table.value("margin-left"),
        Some(&Value::Keyword("auto".into())),
        "table inside <center> must get margin-left: auto"
    );
    assert_eq!(
        table.value("margin-right"),
        Some(&Value::Keyword("auto".into())),
        "table inside <center> must get margin-right: auto"
    );
}

#[test]
fn center_element_respects_author_supplied_margins() {
    // The auto-margin injection only fires when the cascade hasn't
    // already supplied a horizontal margin, so author CSS that pins
    // the table to one side wins as expected.
    let (document, root) =
        parse_html(r#"<center><table id="hnmain"><tr><td>x</td></tr></table></center>"#);
    let stylesheet = parse_css(r#"#hnmain { margin-left: 10px; margin-right: 20px; }"#);
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let table = &styled.children[0];

    assert_eq!(
        table.value("margin-left"),
        Some(&Value::Length(10.0, Unit::Px))
    );
    assert_eq!(
        table.value("margin-right"),
        Some(&Value::Length(20.0, Unit::Px))
    );
}

#[test]
fn table_blocks_text_align_inheritance_from_center_ancestor() {
    // HN wraps its main table in `<center>`, which sets
    // `text-align: center`. CSS technically inherits text-align,
    // but real browsers stop the inheritance at the table boundary
    // — otherwise every cell's content would be centred. The UA
    // default `table { text-align: start }` is what blocks the
    // inheritance: it puts an explicit value on the table so the
    // cells beneath it inherit "start" instead of the ancestor's
    // "center".
    let (document, root) = parse_html(r#"<center><table><tr><td>cell</td></tr></table></center>"#);
    let stylesheet = parse_css(r#""#);
    let styled = style::style_tree(&document, root, &[stylesheet]);
    // Walk: <center> → <table> → <tr> → <td>.
    let table = &styled.children[0];
    let tr = &table.children[0];
    let td = &tr.children[0];

    assert_eq!(
        table.value("text-align"),
        Some(&Value::Keyword("start".into())),
        "table itself must reset text-align"
    );
    assert_eq!(
        td.value("text-align"),
        Some(&Value::Keyword("start".into())),
        "cell must inherit the table's reset, not the <center> ancestor"
    );
}

#[test]
fn descendant_link_selector_wins_over_bare_anchor_link() {
    // The HN cascade also relies on `.subtext a:link { color: gray }`
    // overriding the bare `a:link { color: black }` for anchors that
    // sit inside `.subtext`. The descendant selector has higher
    // specificity (one class + one tag) than the bare tag selector,
    // so its colour wins regardless of source order.
    let (document, root) = parse_html(r#"<div class="subtext"><a href="/x">child</a></div>"#);
    let stylesheet = parse_css(
        r#"
                a:link { color: #000000; }
                .subtext a:link { color: #828282; }
            "#,
    );
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let anchor = &styled.children[0];

    assert_eq!(
        anchor.value("color"),
        Some(&Value::Color(Color {
            r: 130,
            g: 130,
            b: 130,
            a: 255,
        }))
    );
}

#[test]
fn ch_unit_resolves_to_half_font_size_in_px_at_default_root() {
    // Default UA font-size is 16px and our `ch` approximation is
    // `0.5 * font-size`, so `65ch` should land at 65 * 16 * 0.5 = 520px.
    let (document, root) = parse_html(r#"<article class="copy">x</article>"#);
    let stylesheet = parse_css(r#".copy { max-width: 65ch; }"#);

    let styled = style::style_tree(&document, root, &[stylesheet]);
    assert_eq!(
        styled.value("max-width"),
        Some(&Value::Length(520.0, Unit::Px))
    );
}
