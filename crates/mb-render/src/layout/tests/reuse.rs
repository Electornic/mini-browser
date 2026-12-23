// The reuse diagnostic (compat round 9 2단계 C0): which boundary leaves of
// a whole layout hold no change, and what their measures took.

use super::super::BoxKey;
use super::super::reuse::{Changed, report, with_changed};
use super::{layout_tree_with_viewport, styled_root};
use crate::style::StyledNode;

fn find<'a>(node: &'a StyledNode, class: &str, chain: &mut Vec<&'a StyledNode>) -> bool {
    chain.push(node);
    let hit = matches!(&node.node_type, crate::dom::NodeType::Element(e)
        if e.attributes.get("class").is_some_and(|c| c.split_whitespace().any(|w| w == class)));
    if hit || node.children.iter().any(|child| find(child, class, chain)) {
        return true;
    }
    chain.pop();
    false
}

/// `class`'s element changed: it and everything above it.
fn changed_at(root: &StyledNode, class: &str) -> Changed {
    let mut chain = Vec::new();
    assert!(find(root, class, &mut chain), "no .{class}");
    Changed {
        chain: chain.iter().map(|node| BoxKey::of(node)).collect(),
        blocking: [BoxKey::of(chain.last().unwrap())].into_iter().collect(),
    }
}

const PAGE: &str = r#"<html><body><div class="a">one <b>bold</b></div><div class="b">two</div><div class="c">three</div></body></html>"#;

#[test]
fn leaves_outside_a_change_are_counted_clean() {
    let root = styled_root(PAGE, "body { margin: 0 }");
    let line = with_changed(changed_at(&root, "a"), || {
        layout_tree_with_viewport(&root, 800.0, Some(600.0));
        report().expect("watching")
    });
    assert!(line.starts_with("clean leaves 2 ("), "{line}");
    assert!(line.contains(" changed leaves 1 ("), "{line}");
    assert!(line.contains(" largest div.a ("), "{line}");
}

#[test]
fn leaves_under_a_changed_block_are_not_clean() {
    let root = styled_root(PAGE, "body { margin: 0 }");
    let mut changed = changed_at(&root, "a");
    // The body's own values changed: the walk did not look below it.
    let body = {
        let mut chain = Vec::new();
        find(&root, "a", &mut chain);
        BoxKey::of(chain[chain.len() - 2])
    };
    changed.blocking.insert(body);
    let line = with_changed(changed, || {
        layout_tree_with_viewport(&root, 800.0, Some(600.0));
        report().expect("watching")
    });
    assert!(line.starts_with("clean leaves 0 ("), "{line}");
    assert!(line.contains(" changed leaves 3 ("), "{line}");
}

#[test]
fn nothing_is_watched_outside_with_changed() {
    let root = styled_root(PAGE, "");
    layout_tree_with_viewport(&root, 800.0, Some(600.0));
    assert_eq!(report(), None);
}

#[test]
fn a_move_that_rounds_no_coordinate_is_exact() {
    use super::super::reuse::moves_exactly;
    use super::super::{Dimensions, LayoutBox, Rect};
    let at = |x: f32, y: f32, children: Vec<LayoutBox>| LayoutBox {
        box_type: super::super::BoxType::AnonymousBlock,
        dimensions: Dimensions {
            content: Rect {
                x,
                y,
                width: 10.0,
                height: 10.0,
            },
            ..Dimensions::default()
        },
        children,
    };
    let tree = at(8.0, 1200.25, vec![at(8.5, 1300.125, Vec::new())]);
    assert!(moves_exactly(&tree, 0.0, 48.0));
    assert!(moves_exactly(&tree, 0.0, -0.375));
    // 16,777,215 holds no half: the move rounds it.
    let far = at(8.0, 1200.25, vec![at(8.0, 16_777_215.0, Vec::new())]);
    assert!(!moves_exactly(&far, 0.0, 0.5));
    // 0.1 has bits no f32 near 1,300 keeps.
    assert!(!moves_exactly(&tree, 0.0, 0.1));
}

#[test]
fn the_layout_cache_is_on_unless_turned_off() {
    use super::super::reuse::on_for;
    assert!(on_for(None));
    assert!(on_for(Some("1")));
    assert!(on_for(Some("")));
    assert!(!on_for(Some("0")));
    assert!(!on_for(Some(" 0 ")));
}

#[test]
fn a_panic_leaves_nothing_behind_for_the_next_page() {
    use super::super::reuse;
    let root = styled_root(
        r#"<html><body><div class="a"><i style="position:absolute"></i><p>one</p><p>two</p></div></body></html>"#,
        "",
    );
    let lay_out = || layout_tree_with_viewport(&root, 800.0, Some(600.0));
    let made = || reuse::recording(lay_out).1.len();
    let before = made();
    let panics = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let source = reuse::Source::new(lay_out(), reuse::Records::default());
        reuse::with_source(source, changed_at(&root, "a"), || {
            reuse::recording(|| {
                reuse::under_clamp(true, || reuse::with_under(true, || panic!("in a layout")))
            })
        });
    }));
    assert!(panics.is_err());
    assert!(!reuse::under());
    assert_eq!((report(), reuse::taken_line()), (None, None));
    // Under a clamp nothing is recorded.
    assert_eq!((made(), before > 0), (before, true));
}
