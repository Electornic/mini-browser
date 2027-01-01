use super::*;

// ---- F4: selector rule index ----

/// The indexed cascade and the flat one (every selector tried on every
/// node — the cascade before F4) must agree exactly.
fn assert_index_matches_flat(html: &str, css: &str) {
    let document = html::parse(html).unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = parse_css(css);
    let flat = sheet.clone().with_flat_index();
    assert_ne!(sheet.index, flat.index, "the real index buckets something");
    let indexed = style::style_tree(&document, root, std::slice::from_ref(&sheet));
    let reference = style::style_tree(&document, root, &[flat]);
    assert_eq!(indexed, reference, "{css}");
}

#[test]
fn rule_index_matches_the_flat_cascade() {
    let html = r##"<!DOCTYPE html><html><body>
            <div id="x" class="a  b	c"><p class="b">t <span id="X" class="B">u</span></p>
            <svg class="a"><foreignObject class="f"></foreignObject></svg>
            <a id="two words" class="c" title="t" href="#">l</a></div></body></html>"##;
    let css = "
            #x { color: #000001 } #X { color: #000002 } #two { color: #000003 }
            .a { margin-top: 1px } .b { margin-top: 2px } .B { margin-top: 3px }
            div.c { padding-top: 1px } DIV { padding-left: 2px } p .b, span#X { padding-right: 3px }
            * { line-height: 2 } [title] { width: 7px } a:not(.q) { height: 4px }
            :not(.a) > span { font-size: 9px } .a.b.c { opacity: 0.5 }
            foreignobject { width: 1px } .f { height: 2px }
            p, .nope, #nope { border-top-width: 5px }
            .b { color: #000004 !important } @layer l { .c { color: #000005 !important } }
            @media print { .a { color: #000009 } }";
    assert_index_matches_flat(html, css);
}

#[test]
fn rule_index_keeps_source_order_and_specificity_ties() {
    // Same specificity in different buckets: source order still decides.
    let html = r#"<div><p id="i" class="k">x</p></div>"#;
    for css in [
        ".k { color: #000001 } p { color: #000002 } * { color: #000003 }",
        "p.k { color: #000001 } #i { color: #000002 } .k { color: #000003 }",
        "* { color: #000003 } .k, p, #i { color: #000001 }",
    ] {
        assert_index_matches_flat(html, css);
    }
}

// ---- compat round 3 step 4a: `:is()`/`:where()` and pseudo-elements ----

#[test]
fn is_and_where_match() {
    let html = r#"<div id="x" class="a"><p class="t">x</p></div>"#;
    assert_eq!(
        color_with_sheets(&[":is(.b, .a) p { color: #000001 }"], html),
        rgb(0, 0, 1)
    );
    assert_eq!(
        color_with_sheets(&[":where(#x) p { color: #000001 }"], html),
        rgb(0, 0, 1)
    );
    // `:where()` adds nothing: `:where(#x) p` ties with `p`, so the
    // later one wins either way round.
    assert_eq!(
        color_with_sheets(
            &[":where(#x) p { color: #000001 } p { color: #000002 }"],
            html
        ),
        rgb(0, 0, 2)
    );
    assert_eq!(
        color_with_sheets(
            &["p { color: #000002 } :where(#x) p { color: #000001 }"],
            html
        ),
        rgb(0, 0, 1)
    );
    // `:is()` takes its most specific argument: `:is(#x, .q) p` beats `p.t`.
    assert_eq!(
        color_with_sheets(
            &[":is(#x, .q) p { color: #000001 } p.t { color: #000002 }"],
            html
        ),
        rgb(0, 0, 1)
    );
    assert_eq!(
        color_with_sheets(&["p:is(.nope, .other) { color: #000009 }"], html),
        None
    );
}

#[test]
fn is_forgiving_keeps_valid_arguments() {
    let html = r#"<div class="a"><p class="t">x</p></div>"#;
    assert_eq!(
        color_with_sheets(&[":is(.a, :unknown) p { color: #000001 }"], html),
        rgb(0, 0, 1)
    );
    // Every argument invalid: kept, matches nothing (and the comma
    // sibling still works).
    assert_eq!(
        color_with_sheets(&[":where(:frob, ::before) p, .q { color: #000009 }"], html),
        None
    );
    assert_eq!(
        color_with_sheets(&[":where(:frob) p, .t { color: #000002 }"], html),
        rgb(0, 0, 2)
    );
}

#[test]
fn webkit_pseudo_with_hover_keeps_rule() {
    let css = "::-webkit-scrollbar-thumb:hover, .t { color: #000001 }
                   input::-webkit-search-cancel-button, .t { background-color: #000002 }";
    let (document, root) = parse_html(r#"<div><p class="t">x</p></div>"#);
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    let t = &styled.children[0];
    assert_eq!(t.value("color").cloned(), rgb(0, 0, 1));
    assert_eq!(t.value("background-color").cloned(), rgb(0, 0, 2));
}

#[test]
fn unsupported_pseudo_still_drops_rule() {
    // `:has()` stays out of step 4: the whole rule, comma siblings
    // included, is dropped (as before).
    assert_eq!(layered_color(".t:has(span), .t { color: #000009 }"), None);
    let (_, report) = crate::css::parse_with_report(".t:has(span), .t { color: red }");
    assert_eq!(report.dropped_rules.len(), 1);
}

#[test]
fn pseudo_element_in_list_keeps_sibling_selectors() {
    for pseudo in [
        "a::before",
        "a::after",
        "a:before",
        "a:after",
        "input::placeholder",
        "li::marker",
        "::selection",
        "p::first-line",
        "p:first-letter",
        "dialog::backdrop",
        "input::file-selector-button",
        "::-webkit-scrollbar",
    ] {
        let css = format!("{pseudo}, .t {{ color: #ff0000 }}");
        assert_eq!(layered_color(&css), rgb(255, 0, 0), "{css}");
    }
}

#[test]
fn pseudo_element_never_matches_element() {
    for css in [
        ".t::before { color: #000009 }",
        "p::after { color: #000009 }",
        "*::-webkit-scrollbar { color: #000009 }",
        ".t::first-line { color: #000009 }",
        "::selection { color: #000009 }",
    ] {
        assert_eq!(layered_color(css), None, "{css}");
    }
    let sheet = parse_css(".t::before { color: red }");
    assert_eq!(sheet.rules.len(), 1, "kept, not dropped");
}

#[test]
fn moz_pseudo_element_still_drops_rule() {
    // Chrome drops these too (browser-too): only `-webkit-` is legacy-valid.
    assert_eq!(
        layered_color("a::-moz-selection, .t { color: #000009 }"),
        None
    );
    let (_, report) = crate::css::parse_with_report("a::-moz-focus-inner, .t { color: red }");
    assert_eq!(
        report.dropped_rules[0].reason,
        crate::css::DropReason::ForeignSelector
    );
}

#[test]
fn deeply_nested_is_drops_the_rule_without_overflowing() {
    // Untrusted input: the selector parser recurses per `:is(`.
    let deep = format!(
        "{}.t{} {{ color: #000009 }}",
        ":is(".repeat(20_000),
        ")".repeat(20_000)
    );
    assert_eq!(layered_color(&deep), None);
    let shallow = format!(
        "{}.t{} {{ color: #000001 }}",
        ":is(".repeat(8),
        ")".repeat(8)
    );
    assert_eq!(layered_color(&shallow), rgb(0, 0, 1));
    assert!(
        crate::css::parse_selector(&format!(
            "{}a{}",
            ":where(".repeat(20_000),
            ")".repeat(20_000)
        ))
        .is_err()
    );
}

#[test]
fn combinators_stacked_through_selector_arguments_are_capped() {
    // Each `:is()`/`:where()`/`:not()` argument with a combinator inside
    // another combinator multiplies the ancestor walks (DOM depth to
    // the power of the levels — 4 levels took 20 s on a 200-deep chain).
    // Two levels are allowed (`:is(.a .b) .c`, real sites use it);
    // three drop the selector like any invalid one.
    let html = r#"<div class="a"><p class="b"><span class="t">x</span></p></div>"#;
    let color = |css: &str| {
        let (document, root) = parse_html(html);
        let styled = style::style_tree(&document, root, &[parse_css(css)]);
        styled.children[0].children[0].value("color").cloned()
    };
    assert_eq!(color(":is(.a .b) .t { color: #000001 }"), rgb(0, 0, 1));
    assert_eq!(color(".a :is(.b > .t) { color: #000001 }"), rgb(0, 0, 1));
    assert_eq!(color(":not(.q .r) .t { color: #000001 }"), rgb(0, 0, 1));
    assert_eq!(color(":is(:is(.a) .b) .t { color: #000001 }"), rgb(0, 0, 1));
    // Nesting without combinators costs nothing extra.
    assert_eq!(
        color(":is(:where(:is(:not(.q)))).t { color: #000001 }"),
        rgb(0, 0, 1)
    );
    assert_eq!(color(":is(:is(.a .b) .q) .t { color: #000009 }"), None);
    assert_eq!(color(":not(:not(.a ~ .b) .q) .t { color: #000009 }"), None);
    // Checked after parsing, so even inside a forgiving list the whole
    // rule goes (only pathological input gets here).
    assert_eq!(
        color(":is(.a, :is(:is(.a .b) .q) .z) .t, .t { color: #000009 }"),
        None
    );
    assert!(crate::css::parse_selector(":is(:is(i b) b) b").is_err());
}

#[test]
fn rule_index_matches_the_flat_cascade_with_is_where_and_pseudo_elements() {
    let html = r##"<!DOCTYPE html><html><body>
            <div id="x" class="a b"><p class="t">t <span class="u">u</span></p>
            <input class="i"></div></body></html>"##;
    let css = "
            :is(.a, .zz) p { color: #000001 } .t:is(p, .zz) { margin-top: 1px }
            :where(#x) .u { color: #000002 } p:where(.t) { padding-top: 3px }
            :is(#x) > p { padding-left: 4px } :is(.t, :frob) span { width: 5px }
            a::before, .u { height: 6px } p::after { height: 9px } .i::placeholder { color: #000009 }
            ::-webkit-scrollbar-thumb:hover, .i { opacity: 0.5 } :where(*) { line-height: 2 }
            :is(span) { font-size: 11px } :is(.a .t, #nope) { border-top-width: 2px }";
    assert_index_matches_flat(html, css);
}

// ---- compat round 3 step 4b: state pseudo-classes ----

/// For every element child of the root, in order: 1 if its `color` is
/// `#000001`, 2 if `#000002`, else 0 (form controls have a UA colour).
/// `focus` names the focused node by child-index path from the root
/// (`style::node_at_path`), with its `focus_visible` flag.
fn child_marks(html: &str, css: &str, focus: (Option<&[usize]>, bool)) -> Vec<u8> {
    let (document, root) = parse_html(html);
    let state = style::InteractionState {
        focus: focus
            .0
            .and_then(|p| style::node_at_path(&document, root, p)),
        focus_visible: focus.1,
        ..Default::default()
    };
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[parse_css(css)],
        state,
        &crate::css::media::MediaContext::default(),
    );
    styled
        .children
        .iter()
        .filter(|c| matches!(c.node_type, crate::dom::NodeType::Element(_)))
        .map(|c| mark(c.value("color").cloned()))
        .collect()
}

/// `mark` of the `color` of every element with an `id`, by id.
fn marks_by_id(html: &str, css: &str) -> std::collections::BTreeMap<String, u8> {
    let (document, root) = parse_html(html);
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    fn walk(node: &style::StyledNode, out: &mut std::collections::BTreeMap<String, u8>) {
        if let crate::dom::NodeType::Element(e) = &node.node_type
            && let Some(id) = e.attributes.get("id")
        {
            out.insert(id.clone(), mark(node.value("color").cloned()));
        }
        node.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = std::collections::BTreeMap::new();
    walk(&styled, &mut out);
    out
}

// ---- compat round 4 step 4c -------------------------------------------

/// `marks_by_id` with the document's default language set.
fn marks_with_language(
    html: &str,
    css: &str,
    language: Option<&str>,
) -> std::collections::BTreeMap<String, u8> {
    let (mut document, root) = parse_html(html);
    document.set_default_language(language.map(str::to_string));
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    let mut out = std::collections::BTreeMap::new();
    let mut stack = vec![&styled];
    while let Some(node) = stack.pop() {
        if let crate::dom::NodeType::Element(e) = &node.node_type
            && let Some(id) = e.attributes.get("id")
        {
            out.insert(id.clone(), mark(node.value("color").cloned()));
        }
        stack.extend(node.children.iter());
    }
    out
}

fn marks_of(marks: &std::collections::BTreeMap<String, u8>) -> String {
    marks
        .iter()
        .map(|(k, v)| format!("{k}{v}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn lang_matches_by_subtag_boundary_through_ancestors() {
    let marks = marks_by_id(
        r#"<div><div lang="en-US"><p id="a">x</p></div><div lang="eng"><p id="b">x</p></div><div lang="EN"><section><p id="c">x</p></section></div><div lang="fr"><p id="d">x</p></div><div lang="zh-Hant-TW"><p id="e">x</p></div><p id="f">x</p></div>"#,
        "p { color: #000000 } p:lang(en) { color: #000001 } p:lang(DE, \"zh-hant\") { color: #000002 }",
    );
    assert_eq!(marks_of(&marks), "a1 b0 c1 d0 e2 f0");
}

#[test]
fn empty_lang_breaks_inheritance() {
    // `lang=""` is "unknown" — not the ancestor's, not the document's.
    let marks = marks_with_language(
        r#"<div><div lang="en"><section lang=""><p id="a">x</p></section><p id="b">x</p></div><p id="c">x</p></div>"#,
        "p { color: #000000 } p:lang(en) { color: #000001 }",
        Some("en"),
    );
    assert_eq!(marks_of(&marks), "a0 b1 c1");
}

#[test]
fn xml_lang_beats_lang() {
    let marks = marks_by_id(
        r#"<div><div lang="fr" xml:lang="en"><p id="a">x</p></div><div xml:lang="en"><p lang="fr" id="b">x</p></div></div>"#,
        "p { color: #000000 } p:lang(en) { color: #000001 } p:lang(fr) { color: #000002 }",
    );
    assert_eq!(marks_of(&marks), "a1 b2");
}

#[test]
fn dir_auto_uses_the_first_strong_character() {
    let marks = marks_by_id(
        r#"<div><div dir="rtl"><p id="a">x</p><p dir="auto" id="b">123 abc</p></div><p dir="auto" id="c">!! שלום abc</p><bdi id="d">مرحبا</bdi><p id="e">x</p><div dir="auto" id="f"><span dir="ltr">abc</span>שלום</div><input dir="auto" id="g" value="שלום"><p dir="bogus" id="h">x</p></div>"#,
        ":dir(rtl) { color: #000001 } :dir(ltr) { color: #000002 } :dir(sideways) { color: #000000 }",
    );
    assert_eq!(marks_of(&marks), "a1 b2 c1 d1 e2 f1 g1 h2");
}

#[test]
fn read_write_excludes_checkboxes() {
    let marks = marks_by_id(
        r#"<div><input id="a"><input type="checkbox" id="b"><input readonly id="c"><textarea id="d"></textarea><select id="e"></select><div contenteditable id="f"><p id="g">x</p><p contenteditable="false" id="j">x</p></div><input disabled id="h"><button id="i">x</button><input type="date" id="k"></div>"#,
        ":read-write { color: #000001 } :read-only { color: #000002 }",
    );
    assert_eq!(marks_of(&marks), "a1 b2 c2 d1 e2 f1 g1 h2 i2 j2 k1");
}

#[test]
fn indeterminate_invalid_and_never_matching_pseudo_classes() {
    // `:indeterminate`: a radio group with nothing checked, a
    // `<progress>` without `value` (checkboxes: no IDL yet). `:invalid`:
    // only `required` with an empty value. The always-false ones are
    // valid, so the rule's other selectors stay.
    let marks = marks_by_id(
        r#"<div><form><input type="radio" name="g" id="a"><input type="radio" name="g" id="b"></form><form><input type="radio" name="g" id="c"><input type="radio" name="g" id="d" checked></form><input type="radio" id="e"><progress id="f"></progress><progress value="1" id="g"></progress><input type="checkbox" id="h"></div>"#,
        ":indeterminate { color: #000001 }",
    );
    assert_eq!(marks_of(&marks), "a1 b1 c0 d0 e1 f1 g0 h0");
    let marks = marks_by_id(
        r#"<div><input required id="a"><input required value="x" id="b"><input required disabled id="c"><input required type="checkbox" id="d"><input required type="checkbox" checked id="e"><textarea required id="f"></textarea><textarea required id="g">x</textarea><input id="h"></div>"#,
        ":invalid { color: #000001 }",
    );
    assert_eq!(marks_of(&marks), "a1 b0 c0 d1 e0 f1 g0 h0");
    let marks = marks_by_id(
        r#"<div><input id="a"><dialog open id="b">x</dialog><p id="n">x</p></div>"#,
        "input:-webkit-autofill, input:autofill, :modal, p:window-inactive, #n { color: #000001 }",
    );
    assert_eq!(marks_of(&marks), "a0 b0 n1");
}

#[test]
fn checked_matches_checkbox_attribute() {
    let marks = child_marks(
        r#"<div><input type="checkbox" checked><input type="checkbox"><input type="radio" checked><input type="text" checked><p checked></p><input type="CHECKBOX" checked></div>"#,
        ":checked { color: #000001 }",
        (None, false),
    );
    assert_eq!(marks, [1, 0, 1, 0, 0, 1]);
    // The checkbox hack: `:checked ~ .menu`.
    let marks = child_marks(
        r#"<div><input type="checkbox" id="t" checked><label for="t">Menu</label><ul class="menu"></ul></div>"#,
        ".menu { color: #000002 } #t:checked ~ .menu { color: #000001 }",
        (None, false),
    );
    assert_eq!(marks[2], 1);
}

#[test]
fn select_without_selected_checks_first_option() {
    let css = "option:checked { color: #000001 }";
    let marks = |html: &str| -> Vec<u8> { marks_by_id(html, css).into_values().collect() };
    // No `selected`: the first option is the selected one.
    assert_eq!(
        marks(r#"<div><select><option id="a">a</option><option id="b">b</option></select></div>"#),
        [1, 0]
    );
    // Inside an optgroup too.
    assert_eq!(
        marks(
            r#"<div><select><optgroup><option id="a">a</option></optgroup><option id="b">b</option></select></div>"#
        ),
        [1, 0]
    );
    // `selected` wins.
    assert_eq!(
        marks(
            r#"<div><select><option id="a">a</option><option id="b" selected>b</option></select></div>"#
        ),
        [0, 1]
    );
    // A multi-select has no default selection.
    assert_eq!(
        marks(
            r#"<div><select multiple><option id="a">a</option><option id="b">b</option></select></div>"#
        ),
        [0, 0]
    );
}

#[test]
fn disabled_and_enabled_on_controls() {
    let marks = child_marks(
        r##"<div><button disabled></button><button></button><input disabled><textarea></textarea><select disabled></select><p disabled></p><a href="#"></a><fieldset disabled></fieldset></div>"##,
        ":disabled { color: #000001 } :enabled { color: #000002 }",
        (None, false),
    );
    // `<p>` and `<a>` are not form controls: neither.
    assert_eq!(marks, [1, 2, 1, 2, 1, 0, 0, 1]);
}

#[test]
fn fieldset_disabled_disables_descendants() {
    let marks = marks_by_id(
        r#"<div><fieldset disabled><p><input id="a"></p><button id="b"></button><fieldset><select id="c"></select></fieldset></fieldset><input id="d"></div>"#,
        ":disabled { color: #000001 } :enabled { color: #000002 }",
    );
    assert_eq!(marks["a"], 1);
    assert_eq!(marks["b"], 1);
    assert_eq!(marks["c"], 1, "nested fieldset inherits");
    assert_eq!(marks["d"], 2, "outside the fieldset");
}

#[test]
fn focus_within_matches_ancestors() {
    // Focus the link at [1, 0]: its section and the root div have it
    // within; the sibling paragraph doesn't. (`background-color`:
    // not inherited.)
    let html = r##"<div class="r"><p class="s">x</p><section class="t"><a href="#">l</a></section></div>"##;
    let css = ":focus-within { background-color: #000001 }";
    let bg = |focus: Option<&[usize]>| {
        let (document, root) = parse_html(html);
        let state = style::InteractionState {
            focus: focus.and_then(|p| style::node_at_path(&document, root, p)),
            ..Default::default()
        };
        let styled = style::style_tree_with_state(
            &document,
            root,
            &[parse_css(css)],
            state,
            &crate::css::media::MediaContext::default(),
        );
        let of = |n: &style::StyledNode| mark(n.value("background-color").cloned());
        [
            of(&styled),
            of(&styled.children[0]),
            of(&styled.children[1]),
            of(&styled.children[1].children[0]),
        ]
    };
    let focused = bg(Some(&[1, 0]));
    assert_eq!(focused, [1, 0, 1, 1], "root, p, section, the focused link");
    assert_eq!(bg(None), [0, 0, 0, 0], "nothing focused");
}

#[test]
fn focus_visible_follows_the_keyboard_flag_except_for_text_entry() {
    let html = r#"<div><button>b</button><input><input type="checkbox"><textarea></textarea><div contenteditable></div><div contenteditable="false"></div></div>"#;
    let css = ":focus-visible { color: #000001 }";
    let marks = |index: usize, keyboard: bool| {
        let path = [index];
        child_marks(html, css, (Some(&path), keyboard))
    };
    // Focus moved by the pointer: only text entry shows a ring.
    let pointer: Vec<u8> = (0..6).map(|i| marks(i, false)[i]).collect();
    assert_eq!(
        pointer,
        [0, 1, 0, 1, 1, 0],
        "button, input, checkbox, textarea, editable, editable=false"
    );
    // From the keyboard: always — and only on the focused element.
    let keyboard: Vec<u8> = (0..6).map(|i| marks(i, true)[i]).collect();
    assert_eq!(keyboard, [1; 6]);
    assert_eq!(marks(0, true), [1, 0, 0, 0, 0, 0]);
}

#[test]
fn currentcolor_resolves_to_the_color_property() {
    let (document, root) =
        parse_html(r#"<div class="p"><p class="t">x</p><p class="u">y</p></div>"#);
    let sheet = parse_css(
        ".p { color: #000001 }
             .t { color: #000002; background-color: currentcolor; border-top-color: currentColor }
             .u { color: currentcolor; outline-color: currentcolor }",
    );
    let styled = style::style_tree(&document, root, &[sheet]);
    let t = &styled.children[0];
    assert_eq!(t.value("background-color").cloned(), rgb(0, 0, 2));
    assert_eq!(t.value("border-top-color").cloned(), rgb(0, 0, 2));
    // `color: currentcolor` is the parent's colour.
    let u = &styled.children[1];
    assert_eq!(u.value("color").cloned(), rgb(0, 0, 1));
    assert_eq!(u.value("outline-color").cloned(), rgb(0, 0, 1));
}

#[test]
fn comments_are_invisible_to_structural_pseudo_classes() {
    // Compat round 6 1a: `:empty` and the child-indexed pseudo-classes
    // count elements (and, for `:empty`, text) — never comments.
    let marks = marks_by_id(
        r#"<div><p id="a"><!--x--></p><ul><!--c--><li id="b">x</li><!--c--><li id="c">x</li><!--c--></ul></div>"#,
        "p, li { color: #000000 } p:empty { color: #000001 } li:first-child { color: #000002 } \
         li:nth-child(2):last-child { color: #000001 }",
    );
    assert_eq!(marks_of(&marks), "a1 b2 c1");
}

/// Striped tables. Each row's place used to be counted from the first, and
/// each step of the count looked for the row among all of them.
#[test]
fn a_long_striped_table_is_styled_row_by_row() {
    const ROWS: usize = 2_000;
    let rows = "<tr><td>a</td><td>b</td></tr>\n".repeat(ROWS);
    let start = std::time::Instant::now();
    let styled = style_page(
        &format!("<html><body><table><tbody>{rows}</tbody></table></body></html>"),
        "tr { color: #000001 } tr:nth-child(even) { color: #000002 } \
         tr:nth-last-child(3) { color: #000003 } tr:nth-of-type(5) { color: #000004 } \
         td:nth-child(2) { color: #000005 }",
    );
    let took = start.elapsed();
    let body = find_tag(&styled, "tbody").unwrap();
    let rows: Vec<&style::StyledNode> = body
        .children
        .iter()
        .filter(|n| !n.children.is_empty())
        .collect();
    assert_eq!(rows.len(), ROWS);
    for (i, row) in rows.iter().enumerate() {
        let expected = match i + 1 {
            n if n == ROWS - 2 => 3,
            5 => 4,
            n => 1 + (n + 1) as u8 % 2,
        };
        assert_eq!(
            row.value("color").cloned(),
            rgb(0, 0, expected),
            "row {}",
            i + 1
        );
        assert_eq!(row.children[1].value("color").cloned(), rgb(0, 0, 5));
    }
    assert!(took.as_secs() < 5, "{took:?}");
}
