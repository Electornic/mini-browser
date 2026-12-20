use super::*;

// --- compat round 4 3a: `display: contents` ---------------------------

fn find_class<'a>(b: &'a LayoutBox, class: &str) -> Option<&'a LayoutBox> {
    let hit = box_styled_node(b).is_some_and(|n| {
        matches!(&n.node_type, crate::dom::NodeType::Element(e)
            if e.attributes.get("class").is_some_and(|c| c.split_whitespace().any(|w| w == class)))
    });
    if hit {
        return Some(b);
    }
    b.children.iter().find_map(|c| find_class(c, class))
}

fn any_box_displays(b: &LayoutBox, value: &str) -> bool {
    box_styled_node(b).is_some_and(
        |n| matches!(n.value("display"), Some(crate::css::Value::Keyword(k)) if k == value),
    ) || b.children.iter().any(|c| any_box_displays(c, value))
}

#[test]
fn display_contents_children_become_grid_items() {
    // Native taffy grid, then a legacy one (named lines keep it off
    // taffy — `grid_needs_legacy`): the wrapper has no box and its two
    // children fill the grid's two columns.
    for columns in ["100px 100px", "[a] 100px [b] 100px"] {
        let layout = page(
            r#"<div class="g"><div class="c"><div class="x">x</div><div class="y">y</div></div></div>"#,
            &format!(
                ".g {{ display: grid; grid-template-columns: {columns}; }} .c {{ display: contents; padding: 30px; }}"
            ),
            (800.0, 600.0),
        );
        assert!(find_class(&layout, "c").is_none(), "{columns}: no box");
        let (x, y) = (content(&layout, "x"), content(&layout, "y"));
        assert_eq!((x.x, x.width), (0.0, 100.0), "{columns}");
        assert_eq!((y.x, y.width, y.y), (100.0, 100.0, x.y), "{columns}");
    }
}

#[test]
fn display_contents_children_join_every_layout_path() {
    // Flex items, an inline run (the lifted text continues the line),
    // block flow and a table cell's content: no box anywhere is
    // `display: contents`, and the lifted children sit where their
    // parent's algorithm puts them.
    let layout = page(
        r#"<div class="f"><span class="c"><div class="a">a</div><div class="b">b</div></span></div>
               <p class="p">one <span class="c">two <b class="t">three</b></span> four</p>
               <div class="blk"><section class="c"><div class="d">d</div></section></div>
               <table><tr><td class="cell"><div class="c"><i class="e">e</i></div></td></tr></table>"#,
        ".f { display: flex; } .a, .b { width: 50px; } .c { display: contents; }",
        (800.0, 600.0),
    );
    assert!(!any_box_displays(&layout, "contents"));
    let (a, b) = (content(&layout, "a"), content(&layout, "b"));
    assert_eq!((a.x, b.x, a.y), (0.0, 50.0, b.y), "flex items side by side");
    assert_eq!(content(&layout, "t").y, content(&layout, "p").y, "one line");
    assert_eq!(content(&layout, "d").width, 800.0, "block child fills");
    assert!(content(&layout, "e").x >= content(&layout, "cell").x);
}

#[test]
fn display_contents_on_a_form_control_acts_as_none() {
    // HTML's unusual elements (`input`, `select`, `textarea`, `img`, …):
    // `contents` computes to `none`. A `<button>` is not one of them —
    // its children render without its box (Chrome too).
    let layout = page(
        r#"<div><input class="i" style="display:contents"><img class="m" style="display:contents" width="20" height="20"><select class="s" style="display:contents"></select>
               <button class="btn" style="display:contents"><span class="label">Go</span></button></div>"#,
        "",
        (800.0, 600.0),
    );
    for class in ["i", "m", "s"] {
        assert!(find_class(&layout, class).is_none(), "{class} acts as none");
    }
    assert!(find_class(&layout, "btn").is_none());
    assert!(
        content(&layout, "label").width > 0.0,
        "the button's child renders"
    );
}

#[test]
fn display_contents_on_the_root_acts_as_block() {
    let document = html::parse("<!DOCTYPE html><html><body><p>x</p></body></html>").unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse("html { display: contents; }").unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let layout = layout_tree_with_viewport(&styled, 800.0, Some(600.0));
    let root_node = box_styled_node(&layout).expect("the root keeps its box");
    assert_eq!(root_node.node_id, root);
    assert_eq!(layout.dimensions.content.width, 800.0);
}

#[test]
fn display_contents_records_the_lifted_element() {
    // Each lifted child names the box-less elements it came through,
    // innermost first (link targets and the agent read this).
    let document = html::parse(
        r#"<!DOCTYPE html><html><body><div class="o"><span class="i"><b>x</b></span></div></body></html>"#,
    )
    .unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse(".o, .i { display: contents; }").unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let layout = layout_tree_with_viewport(&styled, 800.0, None);
    fn find_tag<'a>(b: &'a LayoutBox, tag: &str) -> Option<&'a crate::style::StyledNode> {
        box_styled_node(b)
            .filter(
                |n| matches!(&n.node_type, crate::dom::NodeType::Element(e) if e.tag_name == tag),
            )
            .or_else(|| b.children.iter().find_map(|c| find_tag(c, tag)))
    }
    let bold = find_tag(&layout, "b").expect("b has a box");
    let by_class = |class: &str| {
        let mut stack = document.roots().to_vec();
        while let Some(id) = stack.pop() {
            if document
                .element_data(id)
                .and_then(|e| e.attributes.get("class"))
                .is_some_and(|c| c == class)
            {
                return id;
            }
            stack.extend(document.get(id).map_or(&[][..], |n| &n.children[..]));
        }
        panic!("no element with class {class}")
    };
    assert_eq!(bold.contents_ancestors, vec![by_class("i"), by_class("o")]);
}

#[test]
fn layout_code_iterates_children_only_through_flattened_children() {
    // 3a's single point: the layout entry flattens `display: contents`
    // once, so no path (block / inline / flex / grid / table / taffy)
    // can see an unflattened child list. Guard the wiring: the one
    // public entry routes through the flattening pass, and no other
    // layout file reads the `contents` keyword (a path that tested for
    // it would be a second, divergent flattening).
    let entry = include_str!("../mod.rs")
        .split("#[cfg(test)]")
        .next()
        .expect("source before the tests");
    let body = entry
        .split("pub fn layout_tree_with_viewport(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn layout_tree_pass(").next())
        .expect("layout_tree_with_viewport");
    assert!(body.contains("box_tree::prepare(root)"));
    assert!(body.contains("layout_prepared_tree(&root,"));
    // The other entry (compat round 8 4b) takes a tree `prepare_owned`
    // already flattened, or a subtree of one: it is the only caller of the
    // pass.
    assert!(entry.contains(
        "pub fn prepare_owned(root: StyledNode) -> StyledNode {\n    *box_tree::prepare(root)"
    ));
    let prepared = entry
        .split("pub fn layout_prepared_tree(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn layout_tree_pass(").next())
        .expect("layout_prepared_tree");
    assert!(prepared.contains("layout_prepared(root,"));
    // Both prepared entries go through the one private pass.
    let pass = entry
        .split("\nfn layout_prepared(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn layout_tree_pass(").next())
        .expect("layout_prepared");
    assert!(pass.contains("layout_tree_pass(root,"));
    assert_eq!(
        entry.matches("layout_tree_pass(").count(),
        2,
        "layout_tree_pass is called only from layout_prepared"
    );
    let sources = [
        ("block.rs", include_str!("../block.rs")),
        ("inline.rs", include_str!("../inline.rs")),
        ("flex.rs", include_str!("../flex.rs")),
        ("grid.rs", include_str!("../grid.rs")),
        ("table.rs", include_str!("../table.rs")),
        ("taffy_bridge.rs", include_str!("../taffy_bridge.rs")),
        ("properties.rs", include_str!("../properties.rs")),
        ("absolute.rs", include_str!("../absolute.rs")),
        ("line_clamp.rs", include_str!("../line_clamp.rs")),
        ("clip.rs", include_str!("../clip.rs")),
        // box_tree.rs is left out on purpose: it is the flattening pass, the
        // one file allowed to read the `contents` keyword.
    ];
    for (name, source) in sources {
        assert!(
            !source.contains("\"contents\""),
            "{name} reads `display: contents` itself — use layout::box_tree"
        );
    }
}

#[test]
fn inline_size_ignores_hidden_and_out_of_flow_children() {
    // 3c-1 (shape S2). kowiki: an empty `span` holding two `<style>`
    // elements came out 2 × the column wide (their CSS text measured as
    // words). apple: a hidden absolute flyout inside each nav item
    // inflated the items' flex basis, flex-shrink squeezed them all
    // below their content and each covered its neighbour.
    let layout = page(
        r#"<div class="col"><span class="e"><style>.x { color: red; } .y { color: blue; } .z { margin: 0; }</style><style>.w { padding: 0; }</style></span></div>
               <div class="f"><div class="it"><a class="l" href="x">Store</a><div class="fly">Flyout menu with many words in it that would not fit anywhere</div></div><div class="it2"><a href="x">Mac</a></div></div>"#,
        ".col { width: 300px; } .f { display: flex; width: 300px; }
             .fly { position: absolute; display: none; }",
        (800.0, 600.0),
    );
    assert_eq!(
        content(&layout, "e").width,
        0.0,
        "styles take no inline space"
    );
    let item = content(&layout, "it");
    let link = content(&layout, "l");
    assert!(item.width >= link.width, "{item:?} holds {link:?}");
    assert!(content(&layout, "it2").x >= item.x + link.width);
}

#[test]
fn inline_size_ignores_an_absolute_child() {
    // The flyout is laid out (not `display: none`) but out of flow: it
    // adds nothing to the shrink-to-fit width of the flex item.
    let layout = page(
        r#"<div class="f"><div class="it"><a class="l" href="x">Store</a><div class="fly">Flyout menu with many words in it that would not fit anywhere at all</div></div><div class="it2">Mac</div></div>"#,
        ".f { display: flex; width: 300px; } .it { position: relative; } .fly { position: absolute; top: 40px; }",
        (800.0, 600.0),
    );
    let item = content(&layout, "it");
    assert!(item.width <= content(&layout, "l").width + 1.0, "{item:?}");
    assert!(content(&layout, "it2").x >= item.x + item.width);
}

#[test]
fn column_flex_stretch_lays_children_out_at_the_stretched_width() {
    // A stretched column item's children use its final width. The
    // legacy path grew only the item's box after a shrink-to-fit
    // layout (korea-kr's slider banner: in-flow content only
    // whitespace, so its absolute slides and controls were laid out
    // 10px wide). Both paths: native taffy, and legacy (`LEGACY`).
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col">{extra}<div class="banner"> <div class="slide"></div> </div></div>"#
            ),
            ".col { display: flex; flex-direction: column; width: 324px; }
                 .banner { position: relative; height: 100px; }
                 .slide { position: absolute; left: 0; top: 0; width: 100%; height: 50px; }",
            (800.0, 600.0),
        );
        assert_eq!(content(&layout, "banner").width, 324.0, "{extra:?}");
        assert_eq!(content(&layout, "slide").width, 324.0, "{extra:?}");
    }
}

#[test]
fn inline_wrapping_a_block_takes_the_container_width() {
    // 3b (shape S1). bbc: a card `<a>` holding a block in a 300px
    // column came out 973px (the inline was one atom, its content's
    // widths summed). apple: a `span` holding two `<p>` laid them side
    // by side (2,947px). Chrome splits the inline around the block: the
    // block gets the container's width, and the inline's box is the
    // union of its fragments — the column's width.
    let layout = page(
        r#"<div class="col">before <a class="card" href="x"><div class="pic">a picture that is wide</div><span class="t">title</span></a> after
               <span class="fn"><p class="p1">first footnote paragraph</p> <p class="p2">second footnote paragraph</p></span>
               <span class="outer"><b class="inner"><div class="deep">deep</div></b></span>
               <span class="ib" style="display:inline-block"><div class="ibk">atom</div></span></div>"#,
        ".col { width: 300px; } .pic { height: 10px; }",
        (800.0, 600.0),
    );
    let col = content(&layout, "col");
    let card = content(&layout, "card");
    assert_eq!((card.x, card.width), (col.x, 300.0), "{card:?}");
    assert_eq!(content(&layout, "pic").width, 300.0);
    assert!(card.y > col.y, "after the line `before`");
    let (p1, p2) = (content(&layout, "p1"), content(&layout, "p2"));
    assert_eq!((p1.x, p2.x), (col.x, col.x), "stacked, not side by side");
    assert!(p2.y > p1.y);
    assert_eq!(content(&layout, "fn").width, 300.0);
    // A chain of inlines around a block: both become block boxes.
    assert_eq!(content(&layout, "outer").width, 300.0);
    assert_eq!(content(&layout, "deep").width, 300.0);
    // An inline-block is an atom — it keeps shrink-to-fit sizing.
    assert!(content(&layout, "ib").width < 300.0);
}

#[test]
fn inline_wider_than_its_line_wraps_inside_it() {
    // 3c-2 (shape S3). enwiki's references: `li > span.reference-text >
    // cite > (text, a, i, a…)` was one unbreakable atom 2,338px wide in
    // a 706px column, the `doi`/`ISBN` links off to the right. 3c-2 gave
    // the too-wide inline lines of its own; since compat round 7 3g it
    // continues the line after `^` and breaks into one fragment per line,
    // like Chrome — every link within the column either way.
    let piece = r#"<a class="l" href="x">a link with words</a> some plain text in between, "#;
    let layout = page(
        &format!(
            r#"<ol class="refs"><li class="li"><span class="back">^</span> <span class="ref"><cite class="cite">{}</cite></span></li></ol>"#,
            piece.repeat(12)
        ),
        ".refs { width: 300px; margin: 0; padding: 0; }",
        (800.0, 600.0),
    );
    let li = content(&layout, "li");
    fn boxes(b: &LayoutBox, class: &str, out: &mut Vec<super::super::Rect>) {
        if box_styled_node(b).is_some_and(|n| {
            matches!(&n.node_type,
            crate::dom::NodeType::Element(e) if e.attributes.get("class").is_some_and(|c| c == class))
        }) {
            out.push(b.dimensions.content);
        }
        for c in &b.children {
            boxes(c, class, out);
        }
    }
    let mut fragments = Vec::new();
    boxes(&layout, "ref", &mut fragments);
    assert!(fragments.len() > 1, "one per line: {fragments:?}");
    let back = content(&layout, "back");
    assert_eq!(fragments[0].y, back.y, "continues the `^` line");
    assert!(fragments[0].x > back.x);
    for fragment in &fragments {
        assert!(
            fragment.x + fragment.width <= li.x + li.width + 0.5,
            "{fragment:?} in {li:?}"
        );
    }
    let mut found = Vec::new();
    boxes(&layout, "l", &mut found);
    assert_eq!(found.len(), 12);
    for link in found {
        assert!(
            link.x + link.width <= li.x + li.width + 0.5,
            "{link:?} past the column"
        );
    }
}

#[test]
fn block_flow_absolute_is_shrink_to_fit() {
    // 3단계 S7. enwiki's table-of-contents toggle: an icon button,
    // `position: absolute; left: -11px`, in a block-flow `li`. It filled
    // the `li` (162px) and, painted above, covered the link text beside
    // it. CSS 2.1 §10.3.7: `width: auto` without both insets is
    // shrink-to-fit. Both insets still fill (the containing block minus
    // them — the in-flow parent here); an explicit width wins.
    let layout = page(
        r#"<ul class="toc"><li class="item"><a class="link" href="x">Browser market</a><button class="toggle"><span class="icon"></span><span class="sr">Toggle Browser market subsection</span></button></li></ul>
               <div class="box"><div class="both">both insets</div><div class="fixed">explicit</div><div class="right">right only</div><p class="after">after</p></div>"#,
        ".toc { width: 176px; margin: 0; padding: 0; list-style: none; }
             .item { position: relative; padding-left: 12px; }
             .link { display: block; }
             .toggle { display: block; position: absolute; left: -11px; top: 1px; min-width: 22px; padding: 0; border: 1px solid; }
             .icon { display: inline-block; width: 20px; height: 20px; }
             .sr { display: block; position: absolute; width: 1px; height: 1px; overflow: hidden; margin: -1px; }
             .box { position: relative; width: 400px; }
             .both { position: absolute; left: 0; right: 0; }
             .fixed { position: absolute; width: 50px; }
             .right { position: absolute; right: 0; } .after { margin: 0; }",
        (800.0, 600.0),
    );
    let toggle = content(&layout, "toggle");
    assert!(
        toggle.width <= 22.0,
        "shrink-to-fit, not the li: {toggle:?}"
    );
    assert!(
        toggle.x + toggle.width < content(&layout, "link").x + 12.0,
        "beside the link text"
    );
    assert_eq!(content(&layout, "both").width, 400.0);
    assert_eq!(content(&layout, "fixed").width, 50.0);
    let right = content(&layout, "right");
    assert!(right.width < 200.0, "{right:?}");
    assert_eq!(
        right.x + right.width,
        content(&layout, "box").x + 400.0,
        "pinned right"
    );
    assert_eq!(
        content(&layout, "after").y,
        content(&layout, "box").y,
        "out of flow"
    );
}

#[test]
fn row_flex_item_children_use_its_flexed_width() {
    // 3단계 S6. Legacy row flex laid each item out at its base size and
    // then only resized the item's box: korea-kr's 848px column kept
    // 1,240px articles (their right-pinned "more" links landed on the
    // next column), github's `width: 100%` menu stayed wider than its
    // shrunk parent. Now a row item is laid out once at its flexed
    // width. Both paths: native taffy and legacy (`LEGACY`).
    let words = "word ".repeat(60);
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="row">{extra}<div class="shrunk"><div class="article">{words}</div></div><div class="side">side</div></div>
                       <div class="row2"><div class="grown"><div class="menu">menu</div></div><div class="fixed">fixed</div></div>"#
            ),
            ".row, .row2 { display: flex; width: 400px; }
                 .side { width: 150px; flex-shrink: 0; }
                 .article, .menu { width: 100%; }
                 .grown { flex-grow: 1; } .fixed { width: 100px; }",
            (800.0, 600.0),
        );
        let shrunk = content(&layout, "shrunk");
        assert_eq!(shrunk.width, 250.0, "{extra:?}");
        assert_eq!(content(&layout, "article").width, 250.0, "{extra:?}");
        assert_eq!(content(&layout, "side").x, shrunk.x + 250.0, "{extra:?}");
        assert_eq!(content(&layout, "grown").width, 300.0, "{extra:?}");
        assert_eq!(content(&layout, "menu").width, 300.0, "{extra:?}");
    }
}
