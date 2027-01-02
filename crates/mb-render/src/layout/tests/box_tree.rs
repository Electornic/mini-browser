// --- compat round 6 3a: the box tree is fixed up in place ---------------
//
// The in-place preparation must equal the round 5 copy (kept as
// `box_tree::reference`) node for node, and layout must not care whether
// it was lent the styled tree or given it.

use std::borrow::Cow;

use super::super::box_tree::{self, reference};
use super::*;

fn styled_page(body: &str, css_source: &str) -> style::StyledNode {
    let document =
        html::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>")).unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse(&format!("body {{ margin: 0; }} {css_source}")).unwrap();
    style::style_tree(&document, root, &[sheet])
}

fn assert_same_preparation(styled: &style::StyledNode, what: &str) {
    let expected = reference::prepare(styled).into_owned();
    let lent = box_tree::prepare(styled).into_owned();
    let owned = *box_tree::prepare(styled.clone());
    assert!(lent == expected, "{what}: lent tree differs from the copy");
    assert!(
        owned == expected,
        "{what}: owned tree differs from the copy"
    );
    let boxes_lent = layout_tree_with_viewport(styled, 800.0, Some(600.0));
    let boxes_owned = layout_tree_with_viewport(styled.clone(), 800.0, Some(600.0));
    assert!(boxes_lent == boxes_owned, "{what}: boxes differ");
}

const FIXTURES: &[(&str, &str, &str)] = &[
    (
        "nothing to fix",
        r#"<div class="a"><p>one <b>two</b></p><ul><li>x</li></ul></div>"#,
        ".a { padding: 4px; }",
    ),
    (
        "generated boxes",
        r#"<div class="a"><a class="l">link</a><span class="s">s</span></div>"#,
        ".l::before { content: '['; } .l::after { content: ']'; display: block; } .s::after { content: url(x.png); }",
    ),
    (
        "contents, nested and around generated content",
        r#"<div class="f"><span class="c"><div class="a">a</div><span class="c"><b class="g">b</b></span></span><img class="c"><input class="c"></div>"#,
        ".f { display: flex; } .c { display: contents; } .g::before { content: 'x'; display: contents; } .c::after { content: 'y'; }",
    ),
    (
        "contents root",
        r#"<p>x</p>"#,
        "html { display: contents; }",
    ),
    (
        "block in inline, through contents",
        r#"<span class="i">a<div>b</div></span><b><span class="c"><div>c</div></span></b><em><i><p>d</p></i></em>"#,
        ".c { display: contents; }",
    ),
    (
        "details",
        r#"<details><p>hidden</p><summary class="s">sum</summary><summary>second</summary></details><details open><summary>o</summary><p>shown</p></details><details><p>no summary</p></details>"#,
        ".s::before { content: '>'; }",
    ),
    (
        "text in a flex link",
        r#"<a class="f"> one<br>two <b>x</b> three<i class="f">four</i></a><div class="f"><a class="f">five</a></div>"#,
        ".f { display: flex; }",
    ),
    (
        "webkit box",
        r#"<div class="h"><span class="i">a</span><span class="j">b</span></div><div class="v"><p>one</p><p>two</p></div><span class="ih"><b>x</b></span><div class="lc">y</div><div class="c2"><div class="h">z</div></div>"#,
        ".h { display: -webkit-box; -webkit-box-pack: justify; -webkit-box-align: center; gap: 3px; justify-content: end; } .i { -webkit-box-flex: 2; } \
         .v { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 1; } .ih { display: -webkit-inline-box; -webkit-box-orient: block-axis; } \
         .lc { -webkit-line-clamp: 2; } .c2 { display: contents; }",
    ),
];

#[test]
fn in_place_preparation_equals_the_round5_copy() {
    for (what, body, css_source) in FIXTURES {
        assert_same_preparation(&styled_page(body, css_source), what);
    }
}

#[test]
fn a_lent_tree_with_nothing_to_fix_is_not_copied() {
    let styled = styled_page(r#"<div><p>one <b>two</b></p></div>"#, "p { margin: 3px; }");
    assert!(matches!(box_tree::prepare(&styled), Cow::Borrowed(_)));
    let generated = styled_page(r#"<p class="p">x</p>"#, ".p::before { content: '-'; }");
    assert!(matches!(box_tree::prepare(&generated), Cow::Owned(_)));
}

/// Random trees and sheets over every fix-up (a small LCG — the case
/// count is what matters, the seed is fixed).
#[test]
fn in_place_preparation_equals_the_round5_copy_on_random_pages() {
    const TAGS: &[&str] = &[
        "div", "span", "p", "b", "details", "summary", "img", "input", "button", "a", "ul", "li",
        "section",
    ];
    const RULES: &[&str] = &[
        "display: contents",
        "display: inline",
        "display: block",
        "display: none",
        "display: flex",
        "display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2",
        "display: -webkit-box; -webkit-box-orient: vertical",
        "display: -webkit-inline-box; -webkit-box-pack: center; -webkit-box-align: end",
        "display: -webkit-box; gap: 4px; justify-content: end; align-items: center",
        "-webkit-box-flex: 2; flex-basis: 10px",
        "-webkit-line-clamp: 3",
        "float: left",
        "position: absolute",
        "display: inline-block",
    ];
    const PSEUDO: &[&str] = &[
        "content: 'x'",
        "content: 'y'; display: block",
        "content: 'z'; display: contents",
        "content: url(a.png)",
        "content: none",
    ];
    let mut state: u64 = 0x005e_ed3a;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 33) as usize) % n
    };
    fn tree(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        for _ in 0..1 + next(3) {
            if depth == 0 || next(4) == 0 {
                out.push_str(["t", " ", "word "][next(3)]);
                continue;
            }
            let tag = TAGS[next(TAGS.len())];
            let open = if tag == "details" && next(2) == 0 {
                " open"
            } else {
                ""
            };
            out.push_str(&format!("<{tag} class=\"c{}\"{open}>", next(6)));
            if !matches!(tag, "img" | "input") {
                tree(next, depth - 1, out);
                out.push_str(&format!("</{tag}>"));
            }
        }
    }
    for case in 0..300 {
        let mut body = String::new();
        tree(&mut next, 5, &mut body);
        let mut sheet = String::new();
        for class in 0..6 {
            if next(3) != 0 {
                sheet.push_str(&format!(".c{class} {{ {} }} ", RULES[next(RULES.len())]));
            }
            if next(3) == 0 {
                let pseudo = ["before", "after"][next(2)];
                sheet.push_str(&format!(
                    ".c{class}::{pseudo} {{ {} }} ",
                    PSEUDO[next(PSEUDO.len())]
                ));
            }
        }
        let styled = styled_page(&body, &sheet);
        assert_same_preparation(&styled, &format!("case {case}: {body} / {sheet}"));
    }
}

#[test]
fn a_node_with_nothing_to_fix_stays_shared_with_the_styled_tree() {
    // (Each change copies the node's values: one for a name it hasn't got
    // would copy every node of every frame.)
    let styled = styled_root(
        "<div><p>plain <b>text</b></p><section><i>lifted</i></section></div>",
        "section { display: contents }",
    );
    let prepared = super::super::box_tree::prepare(&styled);
    let [p, lifted] = &prepared.children[..] else {
        panic!("{prepared:#?}");
    };
    let shared =
        |a: &style::StyledNode, b: &style::StyledNode| std::sync::Arc::ptr_eq(&a.own, &b.own);
    assert!(shared(p, &styled.children[0]));
    assert!(shared(&p.children[1], &styled.children[0].children[1]));
    assert!(!shared(lifted, &styled.children[1].children[0]));
}
