// --- compat round 6 3b: the ancestor Bloom filter changes no result ------

use super::*;
use crate::{dom::NodeType, style::StyledNode};

fn with_bloom_off<T>(f: impl FnOnce() -> T) -> T {
    BLOOM_OFF.with(|off| off.set(true));
    let out = f();
    BLOOM_OFF.with(|off| off.set(false));
    out
}

/// Style `root` with the filter and without; both must agree.
fn styled_both(
    document: &Document,
    root: NodeId,
    sheets: &[crate::css::Stylesheet],
) -> (StyledNode, StyledNode) {
    let on = style::style_tree(document, root, sheets);
    let off = with_bloom_off(|| style::style_tree(document, root, sheets));
    (on, off)
}

fn find_class<'a>(node: &'a StyledNode, class: &str) -> Option<&'a StyledNode> {
    let hit = matches!(&node.node_type, NodeType::Element(e)
        if e.attributes.get("class").is_some_and(|c| c.split_ascii_whitespace().any(|w| w == class)));
    if hit {
        return Some(node);
    }
    node.children.iter().find_map(|c| find_class(c, class))
}

fn element_ids(document: &Document, root: NodeId, out: &mut Vec<NodeId>) {
    let Some(node) = document.get(root) else {
        return;
    };
    if matches!(node.node_type, NodeType::Element(_)) {
        out.push(root);
    }
    for &child in &node.children {
        element_ids(document, child, out);
    }
}

#[test]
fn a_pass_from_inside_the_tree_sees_the_ancestors_above_its_root() {
    // The trap: a pass whose root is not a document root starts with its
    // root's ancestors in the filter — else `.page p` (and `.page p::before`)
    // would be rejected on the `<p>` itself.
    let (document, root) =
        parse_html(r#"<div class="page"><section id="s"><p class="t">x</p></section></div>"#);
    let sheet = parse_css(
        ".page p { order: 3; } #s > .t { z-index: 4; } .page .t::before { content: 'b'; } .nope p { order: 9; }",
    );
    let mut elements = Vec::new();
    element_ids(&document, root, &mut elements);
    let p = *elements.last().unwrap();
    let (on, off) = styled_both(&document, p, std::slice::from_ref(&sheet));
    assert_eq!(on, off);
    assert_eq!(on.value("order"), Some(&Value::Number(3.0)));
    assert_eq!(on.value("z-index"), Some(&Value::Number(4.0)));
    let before = on.generated.as_ref().and_then(|g| g.before.as_ref());
    assert_eq!(before.map(|b| b.text.as_str()), Some("b"));
}

#[test]
fn class_attributes_split_on_ascii_whitespace_only() {
    // A no-break space is part of the class name (HTML's "split on ASCII
    // whitespace"); tab and newline separate.
    let (document, root) =
        parse_html("<div><p class=\"a\u{a0}b\">nbsp</p><p class=\"c\td\ne\">tabs</p></div>");
    let sheet = parse_css(
        ".a { order: 1; } .b { order: 2; } .a\\a0 b { z-index: 5; } .c.d.e { order: 7; } .a p, .b p { orphans: 3; }",
    );
    let (on, off) = styled_both(&document, root, std::slice::from_ref(&sheet));
    assert_eq!(on, off);
    let nbsp = &on.children[0];
    assert_eq!(nbsp.value("order"), None, "neither .a nor .b");
    assert_eq!(
        nbsp.value("z-index"),
        Some(&Value::Number(5.0)),
        "the whole name"
    );
    assert_eq!(on.children[1].value("order"), Some(&Value::Number(7.0)));
}

/// Random documents and sheets over descendant / child / sibling
/// combinators, `:not` / `:is`, ids, classes (several, and a no-break
/// space) and `::before`/`::after`: the styled tree is the same with the
/// filter and without — from the document root and from every element
/// inside it (a partial pass).
#[test]
fn the_bloom_filter_changes_no_style_on_random_pages() {
    const TAGS: &[&str] = &["div", "p", "span", "a", "ul", "li", "section"];
    const CLASSES: &[&str] = &["c0", "c1", "c2", "c0 c1", "c2 c3", "c1\u{a0}c2", "c3"];
    const PROPS: &[&str] = &[
        "order",
        "z-index",
        "flex-grow",
        "flex-shrink",
        "orphans",
        "widows",
        "column-count",
        "tab-size",
    ];
    let mut state: u64 = 0x3b3b_3b3b;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 33) as usize) % n
    };
    fn tree(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        for _ in 0..1 + next(3) {
            if depth == 0 || next(5) == 0 {
                out.push('t');
                continue;
            }
            let tag = TAGS[next(TAGS.len())];
            out.push_str(&format!("<{tag}"));
            if next(2) == 0 {
                out.push_str(&format!(" class=\"{}\"", CLASSES[next(CLASSES.len())]));
            }
            if next(4) == 0 {
                out.push_str(&format!(" id=\"i{}\"", next(3)));
            }
            out.push('>');
            tree(next, depth - 1, out);
            out.push_str(&format!("</{tag}>"));
        }
    }
    fn compound(next: &mut dyn FnMut(usize) -> usize) -> String {
        let mut s = match next(4) {
            0 => "*".to_string(),
            1 => String::new(),
            _ => TAGS[next(TAGS.len())].to_string(),
        };
        match next(5) {
            0 | 1 => s.push_str(&format!(".c{}", next(4))),
            2 => s.push_str(&format!("#i{}", next(3))),
            3 => s.push_str(&format!(":not(.c{} *)", next(4))),
            _ => s.push_str(&format!(":is(.c{} {})", next(4), TAGS[next(TAGS.len())])),
        }
        s
    }
    let mut checked = 0;
    for case in 0..150 {
        let mut body = String::new();
        tree(&mut next, 6, &mut body);
        let mut css = String::new();
        for rule in 0..8 {
            let mut selector = compound(&mut next);
            for _ in 0..next(4) {
                let combinator = [" ", " > ", " + ", " ~ ", " "][next(5)];
                selector = format!("{}{combinator}{selector}", compound(&mut next));
            }
            if next(4) == 0 {
                let pseudo = ["before", "after"][next(2)];
                css.push_str(&format!("{selector}::{pseudo} {{ content: 'r{rule}'; }} "));
            } else {
                css.push_str(&format!(
                    "{selector} {{ {}: {}; }} ",
                    PROPS[rule % PROPS.len()],
                    rule + 1
                ));
            }
        }
        let (document, root) = parse_html(&format!("<div class=\"top\">{body}</div>"));
        let sheet = parse_css(&css);
        let sheets = std::slice::from_ref(&sheet);
        let mut roots = vec![root];
        element_ids(&document, root, &mut roots);
        for &from in &roots {
            let (on, off) = styled_both(&document, from, sheets);
            assert!(on == off, "case {case} from {from:?}: {body} / {css}");
            checked += 1;
        }
    }
    assert!(checked > 1000, "{checked} passes");
    // Some rule matched somewhere through an ancestor (the cases exercise
    // the filter, not just the subject compound).
    let (document, root) = parse_html(r#"<div class="c1"><p><span class="c0">x</span></p></div>"#);
    let sheet = parse_css(".c1 p .c0 { order: 2; }");
    let (on, _) = styled_both(&document, root, std::slice::from_ref(&sheet));
    assert_eq!(
        find_class(&on, "c0").and_then(|n| n.value("order")),
        Some(&Value::Number(2.0))
    );
}
