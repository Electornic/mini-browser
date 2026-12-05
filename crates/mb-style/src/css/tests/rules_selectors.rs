use super::*;

#[test]
fn parses_descendant_selector_chain() {
    // Successful parse + a single comma-branch is the only contract
    // we still verify at this level — descendant matching itself is
    // covered in `style::tests::descendant_selector_matches_nested_target`.
    let stylesheet = parse(".outer .inner { color: red; }").unwrap();
    assert_eq!(stylesheet.rules[0].selectors.list().len(), 1);
}

#[test]
fn parses_hover_pseudo_class_attached_to_simple_selector() {
    // The selectors crate encodes specificity in three bit-packed fields
    // (ids in the high byte, classes/pseudos in the middle, elements in
    // the low). `.btn:hover` is one class + one pseudo-class — both
    // count as "class-like" — so its specificity is two class units.
    let stylesheet = parse(".btn:hover { color: red; }").unwrap();
    assert_eq!(stylesheet.rules.len(), 1);
    let class_unit = parse(".x { }").unwrap().rules[0].selectors.specificity();
    assert_eq!(stylesheet.rules[0].selectors.specificity(), 2 * class_unit);
}

#[test]
fn parses_focus_and_active_pseudo_classes() {
    let stylesheet = parse(
        r#"
                a:focus { color: red; }
                .btn:active { color: blue; }
            "#,
    )
    .unwrap();

    assert_eq!(stylesheet.rules.len(), 2);
    let element_unit = parse("a { }").unwrap().rules[0].selectors.specificity();
    let class_unit = parse(".x { }").unwrap().rules[0].selectors.specificity();
    // a:focus = 1 element + 1 pseudo-class.
    assert_eq!(
        stylesheet.rules[0].selectors.specificity(),
        element_unit + class_unit
    );
    // .btn:active = 1 class + 1 pseudo-class.
    assert_eq!(stylesheet.rules[1].selectors.specificity(), 2 * class_unit);
}

#[test]
fn parses_link_and_visited_pseudo_classes() {
    let stylesheet = parse(
        r#"
                a:link { color: red; }
                a:visited { color: blue; }
            "#,
    )
    .unwrap();

    assert_eq!(stylesheet.rules.len(), 2);
    // Same specificity (tag + pseudo); cascade tie-break is by source order
    // — that's what the style-layer `link_pseudo_*` tests exercise.
    let combined = stylesheet.rules[0].selectors.specificity();
    assert_eq!(stylesheet.rules[1].selectors.specificity(), combined);
    // Sanity: both selectors carry > 0 specificity.
    assert!(combined > 0);
}

#[test]
fn unknown_pseudo_class_drops_the_whole_rule() {
    // Previously our hand-rolled parser silently turned `:totally-fake`
    // into "no pseudo" so the rule still applied to bare `.btn`. The
    // selectors crate is stricter — an unsupported pseudo-class is a
    // parse error, which our top-level rule iteration tolerates by
    // dropping the rule. Net result: `.btn:totally-fake` produces zero
    // matched rules, which is the spec-correct behaviour.
    let stylesheet = parse(".btn:totally-fake { color: red; }").unwrap();
    assert_eq!(stylesheet.rules.len(), 0);
}

#[test]
fn parses_child_combinator_with_optional_surrounding_whitespace() {
    // Both forms must parse; matching semantics are covered in
    // `style::tests::child_selector_*`.
    assert!(parse(".outer > .inner { color: red; }").is_ok());
    assert!(parse(".outer>.inner { color: red; }").is_ok());
}

#[test]
fn parses_mixed_descendant_and_child_combinators() {
    let stylesheet = parse("nav ul > li { display: block; }").unwrap();
    assert_eq!(stylesheet.rules.len(), 1);
    assert_eq!(stylesheet.rules[0].selectors.list().len(), 1);
}

#[test]
fn descendant_chain_supports_three_levels() {
    let stylesheet = parse("nav ul li { display: block; }").unwrap();
    assert_eq!(stylesheet.rules.len(), 1);
    // Three tag selectors → 3 element units of specificity.
    let element_unit = parse("a { }").unwrap().rules[0].selectors.specificity();
    assert_eq!(
        stylesheet.rules[0].selectors.specificity(),
        3 * element_unit
    );
}
