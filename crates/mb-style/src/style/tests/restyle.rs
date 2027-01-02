//! A partial style pass (compat round 8 3단계) gives what a whole pass
//! gives — frame after frame of class changes — and runs whole where it
//! can't tell.

use crate::css::media::MediaContext;
use crate::dom::{Document, NodeId, NodeType};
use crate::style::{
    InteractionState, KeptStyle, Restyle, StyledNode, restyle_tree, style_tree_kept,
    style_tree_reading_viewport, target_move_restyles,
};

fn root_of(document: &Document) -> NodeId {
    *document.roots().last().unwrap()
}

fn by_id(document: &Document, id: &str) -> NodeId {
    let mut stack = document.roots().to_vec();
    while let Some(node) = stack.pop() {
        if let Some(element) = document.element_data(node)
            && element.attributes.get("id").map(String::as_str) == Some(id)
        {
            return node;
        }
        stack.extend(document.get(node).unwrap().children.iter().copied());
    }
    panic!("no #{id}");
}

fn set_class(document: &mut Document, node: NodeId, class: &str) {
    let element = document.element_data_mut(node).unwrap();
    let before = element.attributes.insert("class".into(), class.into());
    document.touch_attribute(node, "class", before.as_deref());
}

struct Page {
    document: Document,
    sheets: Vec<crate::css::Stylesheet>,
    media: MediaContext,
    kept: Option<KeptStyle>,
    /// What the next frame styles with.
    state: InteractionState,
}

impl Page {
    fn new(html: &str, css: &str) -> Self {
        let mut document = crate::html::parse(html).unwrap();
        let sheets = vec![crate::css::parse(css).unwrap()];
        let media = MediaContext::new(800.0, 600.0);
        let root = root_of(&document);
        let (_, _, kept) = style_tree_kept(
            &document,
            root,
            &sheets,
            InteractionState::default(),
            &media,
        );
        document.mark_changes();
        Page {
            document,
            sheets,
            media,
            kept: Some(kept),
            state: InteractionState::default(),
        }
    }

    /// Put the pointer over the element with this id (`None`: nowhere).
    fn hover(&mut self, id: Option<&str>) {
        self.state.hover = id.map(|id| by_id(&self.document, id));
    }

    /// Restyle after the changes so far; check against a whole pass.
    fn frame(&mut self) -> Restyle {
        let root = root_of(&self.document);
        let (styled, reads, kept, outcome) = restyle_tree(
            &self.document,
            root,
            &self.sheets,
            self.state,
            &self.media,
            self.kept.take().unwrap(),
        );
        let (whole, whole_reads) = style_tree_reading_viewport(
            &self.document,
            root,
            &self.sheets,
            self.state,
            &self.media,
        );
        assert_same(&styled, &whole, &format!("{outcome:?}"));
        assert_eq!(reads, whole_reads, "{outcome:?}");
        self.kept = Some(kept);
        self.document.mark_changes();
        outcome
    }

    fn class(&mut self, id: &str, class: &str) {
        let node = by_id(&self.document, id);
        set_class(&mut self.document, node, class);
    }

    /// Set (`Some`) or take off (`None`) an attribute.
    fn attr(&mut self, id: &str, name: &str, value: Option<&str>) {
        let node = by_id(&self.document, id);
        let element = self.document.element_data_mut(node).unwrap();
        let before = match value {
            Some(value) => element.attributes.insert(name.into(), value.into()),
            None => element.attributes.remove(name),
        };
        self.document.touch_attribute(node, name, before.as_deref());
    }
}

fn assert_same(a: &StyledNode, b: &StyledNode, outcome: &str) {
    if a != b {
        let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
        let at = a
            .lines()
            .zip(b.lines())
            .position(|(x, y)| x != y)
            .unwrap_or(0);
        let window = |s: &str| {
            s.lines()
                .skip(at.saturating_sub(8))
                .take(16)
                .collect::<Vec<_>>()
                .join("\n")
        };
        panic!(
            "partial pass ({outcome}) differs from a whole one at line {at}:\n{}\n---- whole ----\n{}",
            window(&a),
            window(&b)
        );
    }
}

const PAGE: &str = r##"<html><body class="b">
<header id="h" class="top"><span id="hs">title</span></header>
<ul id="toc">
  <li id="i0" class="item"><a href="#a" id="a0"><span>zero</span></a></li>
  <li id="i1" class="item"><a href="#b" id="a1"><span>one</span></a></li>
  <li id="i2" class="item"><a href="#c" id="a2"><span>two</span></a></li>
</ul>
<ol id="list"><li id="l0">a</li><li id="l1" class="x">b</li><li id="l2">c</li></ol>
<div id="box" class="box"><p id="p0">one <b id="b0">bold</b></p><p id="p1" class="q">two</p></div>
<svg id="s" width="10" height="10"><rect id="r" class="shape" width="5" height="5"></rect></svg>
</body></html>"##;

const CSS: &str = "
body { color: rgb(1, 2, 3); font-size: 16px }
body.scrolled header { box-shadow: 0 2px 4px black }
.top { --gap: 4px; padding: var(--gap) }
.top.wide { --gap: 9px }
.item.active > a { font-weight: bold; color: rgb(200, 0, 0) }
.item.active > a span { font-size: 1.5em }
.item + .item.active { margin-top: 3px }
.x ~ li { color: rgb(0, 0, 200) }
.hide { display: none }
.box.dark p { color: white; font-size: 20px }
.box.dark .q { height: 10vh }
:not(.quiet) > b { text-decoration: underline }
.box.quiet > b { text-decoration: none }
b.mark::before { content: 'x'; color: red }
.shape.on { fill: red }
li.big { font-size: 2em }
";

#[test]
fn toggled_classes_restyle_only_what_they_reach_and_match_a_whole_pass() {
    let mut page = Page::new(PAGE, CSS);
    // Nothing changed: nothing matched.
    assert_eq!(page.frame(), Restyle::Partial { restyled: 1 });
    let frames: &[&[(&str, &str)]] = &[
        &[("i1", "item active")],
        &[("i1", "item"), ("i2", "item active")],
        &[("b0", "mark")],
        &[("h", "top wide")],
        &[("box", "box dark")],
        &[("box", "box dark quiet")],
        &[("l0", "x")],
        &[("l1", "")],
        &[("l2", "hide")],
        &[("l2", "big")],
        &[("r", "shape on")],
        &[("p1", "q hide"), ("i0", "item hide")],
        &[("box", "box"), ("i0", "item"), ("h", "top")],
    ];
    for changes in frames {
        for (id, class) in *changes {
            page.class(id, class);
        }
        let outcome = page.frame();
        assert!(outcome.is_partial(), "{changes:?}: {outcome:?}");
    }
}

#[test]
fn a_class_on_a_far_ancestor_restyles_only_what_its_selectors_name() {
    let mut page = Page::new(PAGE, CSS);
    let body = page.document.body().unwrap();
    set_class(&mut page.document, body, "b scrolled");
    match page.frame() {
        // The body's class reaches `header` below it — not the rest.
        Restyle::Partial { restyled } => assert!(restyled <= 4, "{restyled}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_profile_names_the_attributes_that_sent_a_pass_whole() {
    let mut page = Page::new(PAGE, CSS);
    page.attr("box", "lang", Some("ko"));
    page.attr("p0", "src", Some("a.png"));
    page.attr("p1", "src", Some("b.png"));
    page.attr("box", "title", Some("t"));
    let changes = page.document.attribute_changes().unwrap();
    let unplaced: Vec<_> = changes
        .iter()
        .filter(|(_, name, _)| name != "title")
        .collect();
    let line = super::super::restyle::unplaced_detail(&page.document, unplaced.into_iter());
    assert!(
        line.starts_with("whole on 3 attribute writes: `src` ×2 ("),
        "{line}"
    );
    assert!(line.contains("`lang` ×1 ("), "{line}");
}

#[test]
fn a_hover_read_by_attribute_tests_restyles_only_where_they_hold() {
    // yna (compat round 9 3단계): `[class*=btn-type][class*=tip0]:hover::after`
    // sent every hover on the page through a whole style pass.
    let html = r#"<html><body><div id="list"><p id="p1">one</p><p id="p2">two</p><p id="p3">three</p></div>
<a id="tip" class="btn-type2 tip01">tip</a><span id="after">after</span></body></html>"#;
    let css = "[class*=btn-type][class*=tip0]:hover::after { content: 'hint' } \
               [class*=btn-type]:hover + span { color: red }";
    let mut page = Page::new(html, css);
    for (to, most) in [
        (Some("p2"), 0),
        (Some("p1"), 0),
        (Some("tip"), 4),
        (Some("p3"), 4),
        (None, 0),
    ] {
        page.hover(to);
        match page.frame() {
            Restyle::Partial { restyled } => assert!(restyled <= most, "{to:?}: {restyled}"),
            other => panic!("{to:?}: {other:?}"),
        }
    }
}

#[test]
fn the_profile_names_the_selector_that_sent_a_hover_whole() {
    let sheets = [
        crate::css::parse(".a:hover { color: red }").unwrap(),
        crate::css::parse(
            "*:hover { color: red } li:hover, :hover > p { color: blue } [x]:hover {}",
        )
        .unwrap(),
        crate::css::parse(":active { color: red } .b :not(:hover) {}").unwrap(),
    ];
    let line = super::super::restyle::hover_everywhere_detail(&sheets);
    assert_eq!(
        line,
        "whole on a hover: `:hover`, `:hover > p`, `:active` and 1 more selector read it anywhere"
    );
}

#[test]
fn an_attribute_taken_off_and_put_back_is_no_change() {
    // yna's lazy images (compat round 9 1d): `src` and `srcset` go and
    // come back with the same value in the frame the body's class moves.
    let html = r#"<html><body id="body" class="b"><div class="x">
<picture><source id="so" srcset="a.webp"><img id="im" class="entered" src="a.png"></picture>
</div><p id="p">t</p></body></html>"#;
    let css = ".up .x { color: red } img[src$=png] { width: 10px } [srcset] { order: 2 }";
    let mut page = Page::new(html, css);
    page.attr("im", "src", None);
    page.attr("so", "srcset", None);
    page.attr("im", "src", Some("a.png"));
    page.attr("so", "srcset", Some("a.webp"));
    page.attr("body", "class", Some("b up"));
    assert!(page.frame().is_partial());
    // Put back on its own: nothing moved, the pass is partial too.
    page.attr("im", "src", None);
    page.attr("im", "src", Some("a.png"));
    assert!(page.frame().is_partial());
    // Another value still sends the pass whole.
    page.attr("im", "src", Some("b.jpg"));
    assert_eq!(
        page.frame(),
        Restyle::Whole("an attribute the pass may read otherwise changed")
    );
}

#[test]
fn another_address_on_a_link_restyles_only_what_reads_it() {
    let css = format!("{CSS} a:link {{ top: 1px }} a[href^='/w'] span {{ color: red }}");
    let mut page = Page::new(PAGE, &css);
    for (id, href, most) in [("a0", "/w1", 3), ("a0", "/w2", 3), ("a1", "/q", 3)] {
        page.attr(id, "href", Some(href));
        match page.frame() {
            Restyle::Partial { restyled } => assert!(restyled <= most, "{href}: {restyled}"),
            other => panic!("{href}: {other:?}"),
        }
    }
    // It stops or starts being a link, or never was one.
    for (id, href) in [
        ("a0", None),
        ("a0", Some("/w1")),
        ("b0", Some("/w1")),
        ("b0", Some("/")),
    ] {
        page.attr(id, "href", href);
        assert_eq!(
            page.frame(),
            Restyle::Whole("an attribute the pass may read otherwise changed"),
            "{id} {href:?}"
        );
    }
}

#[test]
fn what_it_cannot_tell_runs_whole() {
    let mut page = Page::new(PAGE, CSS);
    page.attr("box", "checked", Some(""));
    assert_eq!(page.frame(), Restyle::Whole("a state attribute changed"));
    page.attr("box", "lang", Some("ko"));
    assert_eq!(
        page.frame(),
        Restyle::Whole("an attribute the pass may read otherwise changed")
    );
    page.attr("box", "title", Some("t"));
    assert!(page.frame().is_partial());
    let mut page = Page::new(PAGE, "b:is([data-x] *) { color: red }");
    page.attr("p0", "data-x", Some(""));
    assert_eq!(
        page.frame(),
        Restyle::Whole("an attribute is read where its reach is unknown")
    );
    page.document.touch();
    assert_eq!(page.frame(), Restyle::Whole("not only attributes changed"));
    // A class on the root that moves its font size: whole.
    let mut page = Page::new(PAGE, "html.big { font-size: 30px } p { font-size: 2rem }");
    let root = root_of(&page.document);
    set_class(&mut page.document, root, "big");
    assert_eq!(page.frame(), Restyle::Whole("the root font size moved"));
}

#[test]
fn a_custom_property_that_moves_restyles_what_reads_it_below() {
    // The box's own values stay (custom properties leave the map); its
    // scope moves, and the paragraphs read it.
    let mut page = Page::new(
        PAGE,
        ".box.wide { --tone: rgb(1, 1, 1) } .box p { background-color: var(--tone, rgb(2, 2, 2)) }",
    );
    page.class("box", "box wide");
    assert!(page.frame().is_partial());
    page.class("box", "box");
    assert!(page.frame().is_partial());
}

#[test]
fn counters_an_inline_style_sets_still_count() {
    // No sheet sets a counter; the inline style does. An unrelated class
    // change elsewhere must not skip the `div` that steps the list.
    let mut page = Page::new(
        r#"<html><body><p id="p">x</p><ol><div style="counter-increment: list-item 5"></div><li id="a">a</li></ol></body></html>"#,
        ".on { color: red }",
    );
    page.class("p", "on");
    assert!(page.frame().is_partial());
    page.class("a", "on");
    assert!(page.frame().is_partial());
}

#[test]
fn inherited_content_with_an_inline_counter_is_matched_again() {
    // `content: inherit` can take an inline `style`'s `counter()`: the
    // second item's `::before` read a counter, so it is matched again.
    let mut page = Page::new(
        r#"<html><body><ol><li id="a">a</li><li style="content: counter(list-item)">b</li></ol></body></html>"#,
        "li::before { content: inherit } .gone { display: none }",
    );
    page.class("a", "gone");
    assert!(page.frame().is_partial());
    page.class("a", "");
    assert!(page.frame().is_partial());
}

#[test]
fn pseudo_elements_that_count_follow_the_counters_before_them() {
    // enwiki's shape: counters in sheets (`.hlist`, references), a class
    // change before them that moves what they count — and one far from
    // them that doesn't.
    let html = r#"<html><body><p id="far">far</p>
        <div class="hlist"><ul><li id="h0">a</li><li id="h1">b</li><li id="h2">c</li></ul></div>
        <ol class="refs"><li id="r0">x</li><li id="r1">y</li></ol>
        <h2 id="t0">one</h2><h2 id="t1">two</h2></body></html>"#;
    let css = "body { counter-reset: sec } h2 { counter-increment: sec }         h2::before { content: counter(sec) '. ' }         .hlist li::after { content: ' · ' counter(list-item) }         .refs li::before { content: '[' counters(list-item, '.') ']' }         .gone { display: none } .on { color: red } .skip { counter-increment: sec 2 }";
    let mut page = Page::new(html, css);
    for (id, class) in [
        ("far", "on"),
        ("h0", "gone"),
        ("r0", "gone"),
        ("t0", "skip"),
        ("h0", ""),
        ("t0", "gone"),
        ("far", ""),
    ] {
        page.class(id, class);
        assert!(page.frame().is_partial(), "{id} {class}");
    }
}

#[test]
fn generated_content_reading_the_class_through_a_custom_property_follows_it() {
    // No selector reads the class and the sheet's `content` is a `var()`:
    // only the resolved content shows that `::before` reads `attr(class)`.
    let mut page = Page::new(
        r#"<html><body><div id="d"><p id="p" class="old">x</p></div><p id="q" class="k">y</p></body></html>"#,
        "p { --label: attr(class) } p::before { content: var(--label) } div { --far: attr(class) } #q::after { content: var(--far, 'none') }",
    );
    for (id, class) in [("p", "new"), ("q", "kk"), ("d", "x"), ("p", "")] {
        page.class(id, class);
        assert!(page.frame().is_partial(), "{id} {class}");
    }
}

#[test]
fn alternative_text_reading_the_class_through_a_custom_property_follows_it() {
    let mut page = Page::new(
        r#"<html><body><p id="p" class="old">x</p></body></html>"#,
        "p { --label: 'icon' / attr(class) } p::before { content: var(--label) }",
    );
    for class in ["new", "", "last"] {
        page.class("p", class);
        assert!(page.frame().is_partial(), "{class}");
    }
}

#[test]
fn a_counter_written_deep_in_a_hidden_subtree_counts_once_it_shows() {
    let mut page = Page::new(
        r#"<html><body><div id="w" class="gone"><div><div><span id="inc">i</span></div></div></div><p id="r">r</p></body></html>"#,
        "body { counter-reset: n } .gone { display: none } #inc::before { content: ''; counter-increment: n } #r::after { content: counter(n) }",
    );
    for class in ["", "gone", ""] {
        page.class("w", class);
        assert!(page.frame().is_partial(), "{class}");
    }
}

#[test]
fn attributes_only_selectors_read_restyle_what_those_selectors_reach() {
    let css = "[aria-expanded=true] + .menu { display: block } .menu { display: none } \
        [data-open] .item { color: rgb(9, 9, 9) } [data-open] .item b { font-size: 2em } \
        li[role=tab] { padding: 1px } p[title]::after { content: attr(title) } \
        :not([aria-hidden]) > b { font-weight: bold }";
    let html = r#"<html><body><button id="btn" aria-expanded="false">b</button>
        <ul id="m" class="menu"><li id="li0" class="item"><b id="bb">x</b></li><li id="li1">y</li></ul>
        <p id="p">t</p><div id="d"><b>z</b></div></body></html>"#;
    let mut page = Page::new(html, css);
    for (id, name, value) in [
        ("btn", "aria-expanded", Some("true")),
        ("m", "data-open", Some("")),
        ("li1", "role", Some("tab")),
        ("p", "title", Some("hello")),
        ("p", "title", Some("bye")),
        ("d", "aria-hidden", Some("true")),
        ("btn", "aria-expanded", Some("false")),
        ("m", "data-open", None),
        ("d", "aria-hidden", None),
        ("p", "title", None),
        ("li0", "data-unused", Some("1")),
    ] {
        page.attr(id, name, value);
        assert!(page.frame().is_partial(), "{id} {name} {value:?}");
    }
}

#[test]
fn an_inline_style_that_moves_restyles_its_element_and_what_inherits() {
    let html =
        r#"<html><body><div id="d"><p id="p">a <b>b</b></p><i id="i">c</i></div></body></html>"#;
    let css = "b { color: var(--c, rgb(1, 1, 1)) } i { width: inherit } p::before { content: counter(n) } i { counter-increment: n }";
    let mut page = Page::new(html, css);
    for (id, style) in [
        ("p", Some("color: red; --c: rgb(0, 9, 0)")),
        ("d", Some("width: 40px")),
        ("i", Some("counter-increment: n 5")),
        ("d", Some("width: 50px; font-size: 30px")),
        ("p", None),
        ("i", None),
        ("d", Some("")),
    ] {
        page.attr(id, "style", style);
        assert!(page.frame().is_partial(), "{id} {style:?}");
    }
}

#[test]
fn the_class_text_moving_without_its_tokens_restyles_what_reads_it_whole() {
    let mut page = Page::new(
        r#"<html><body><p id="p" class="a b">x</p><b id="q">y</b></body></html>"#,
        r#"[class="a b"] { color: red } b[class] { color: blue } b::after { content: attr(class) }"#,
    );
    page.class("p", "b a");
    assert!(page.frame().is_partial());
    page.class("q", "");
    assert!(page.frame().is_partial());
    page.class("q", "  ");
    assert!(page.frame().is_partial());
}

#[test]
fn a_class_that_changes_only_its_case_is_a_change() {
    // Matching is case-sensitive outside quirks mode.
    let mut page = Page::new(
        r#"<!doctype html><html><body><p id="p" class="active">x</p></body></html>"#,
        ".active { display: none }",
    );
    page.class("p", "ACTIVE");
    assert!(page.frame().is_partial());
    page.class("p", "active");
    assert!(page.frame().is_partial());
}

#[test]
fn list_markers_follow_items_hidden_before_them() {
    // A hidden item counts nothing: the items after it renumber though
    // their own styles stay.
    let mut page = Page::new(
        r#"<html><body><ol><li id="a">a</li><li id="b">b</li><li id="c">c</li></ol></body></html>"#,
        ".gone { display: none }",
    );
    page.class("a", "gone");
    assert!(page.frame().is_partial());
    page.class("a", "");
    assert!(page.frame().is_partial());
}

/// The same page under sheets that read classes in more ways.
const CSS_WIDE: &str = "
[class~=active] { outline-width: 2px }
.toc .item.active span { letter-spacing: 1px }
.x + li span, .x ~ .big { color: rgb(9, 9, 9) }
:is(.dark, .quiet) p { line-height: 30px }
:where(.wide) span { --c: rgb(5, 5, 5); color: var(--c) }
.top span { border-color: inherit; border-top-style: inherit }
.top.on { border-top-style: solid; border-color: rgb(7, 7, 7) }
li:not(.x) > span { word-spacing: 3px }
.box > .q:first-child { opacity: 0.5 }
.hide > * { color: rgb(4, 4, 4) }
.scrolled .item { width: 10vmin }
html .item.big a { font-size: 1.2rem }
.box.wide { --tone: rgb(1, 1, 1) }
.box p { background-color: var(--tone, rgb(2, 2, 2)) }
";

fn fuzz(css: &str, mut seed: u64) {
    let ids = [
        "h", "hs", "toc", "i0", "i1", "i2", "a1", "l0", "l1", "l2", "box", "p0", "p1", "b0", "r",
    ];
    let classes = [
        "item", "active", "x", "hide", "box", "dark", "quiet", "mark", "big", "top", "wide", "on",
        "shape", "q", "scrolled", "toc",
    ];
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut page = Page::new(PAGE, css);
    let mut partial = 0;
    for _ in 0..120 {
        for _ in 0..1 + next(3) {
            if next(5) == 0 {
                let body = page.document.body().unwrap();
                let class = ["b", "b scrolled", "scrolled dark"][next(3)];
                set_class(&mut page.document, body, class);
                continue;
            }
            let id = ids[next(ids.len())];
            let class = (0..next(3))
                .map(|_| classes[next(classes.len())])
                .collect::<Vec<_>>()
                .join(" ");
            page.class(id, &class);
        }
        if page.frame().is_partial() {
            partial += 1;
        }
    }
    assert!(partial > 100, "{partial}");
}

/// Counters in the sheets, read and changed by pseudo-elements.
const CSS_COUNTERS: &str = "
body { counter-reset: n }
li { counter-increment: n }
li::before { content: counter(n) '. ' }
.x::after { content: ' ' counters(list-item, '.') }
.big { counter-increment: n 3 }
.mark::before { content: counter(n); counter-increment: n }
";

const CSS_ATTRIBUTES: &str = "
[data-on] > a { color: rgb(200, 0, 0) }
[data-on] span { font-size: 1.5em }
li[aria-current] + li { margin-top: 2px }
[aria-hidden=true] ~ li { color: rgb(0, 0, 200) }
[data-hide] { display: none }
[role=region] p { --tone: rgb(4, 4, 4); color: var(--tone) }
p[title]::after { content: ' ' attr(title) }
b[data-n]::before { content: attr(data-n) counter(c); counter-increment: c }
body { counter-reset: c }
";

#[test]
fn random_attribute_frames_match_a_whole_pass() {
    let ids = [
        "h", "toc", "i0", "i1", "i2", "a1", "l0", "l1", "box", "p0", "p1", "b0",
    ];
    let names = [
        "data-on",
        "aria-current",
        "aria-hidden",
        "data-hide",
        "role",
        "title",
        "data-n",
        "style",
    ];
    let values = [
        "",
        "true",
        "region",
        "x",
        "color: red",
        "--tone: rgb(9, 0, 0)",
        "font-size: 30px",
    ];
    let mut seed: u64 = 0x5eed_a77e;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut page = Page::new(PAGE, &format!("{CSS}{CSS_ATTRIBUTES}"));
    let mut partial = 0;
    for _ in 0..150 {
        for _ in 0..1 + next(3) {
            let id = ids[next(ids.len())];
            let name = names[next(names.len())];
            let value = (next(4) != 0).then(|| values[next(values.len())]);
            page.attr(id, name, value);
        }
        if page.frame().is_partial() {
            partial += 1;
        }
    }
    assert!(partial > 120, "{partial}");
}

#[test]
fn random_class_frames_match_a_whole_pass_with_counters() {
    for seed in [3, 0xc0ffee] {
        fuzz(&format!("{CSS}\n{CSS_COUNTERS}"), seed);
    }
}

#[test]
fn random_class_frames_match_a_whole_pass_under_wider_sheets() {
    for seed in [1, 0xfeed, 0xdead_beef, 77] {
        fuzz(&format!("{CSS}\n{CSS_WIDE}"), seed);
    }
}

#[test]
fn random_class_frames_match_a_whole_pass() {
    // A small deterministic fuzz: a few elements, a pool of classes the
    // sheet reads in every position, random flips frame after frame.
    let ids = [
        "h", "hs", "i0", "i1", "i2", "a1", "l0", "l1", "l2", "box", "p0", "p1", "b0", "r",
    ];
    let classes = [
        "item", "active", "x", "hide", "box", "dark", "quiet", "mark", "big", "top", "wide", "on",
        "shape", "q", "scrolled",
    ];
    let mut seed: u64 = 0x5eed;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut page = Page::new(PAGE, CSS);
    let mut partial = 0;
    for _ in 0..120 {
        for _ in 0..1 + next(3) {
            let id = ids[next(ids.len())];
            let class = (0..next(3))
                .map(|_| classes[next(classes.len())])
                .collect::<Vec<_>>()
                .join(" ");
            page.class(id, &class);
        }
        if page.frame().is_partial() {
            partial += 1;
        }
    }
    assert!(partial > 100, "{partial}");
}

#[test]
fn an_inline_svg_is_styled_again_each_time() {
    let mut page = Page::new(PAGE, CSS);
    page.class("r", "shape on");
    assert!(page.frame().is_partial());
    let root = root_of(&page.document);
    let _ = root;
    // The `<svg>` keeps no children: its markup carries them.
    let svg = by_id(&page.document, "s");
    assert!(matches!(
        page.document.get(svg).map(|n| &n.node_type),
        Some(NodeType::Element(_))
    ));
}

#[test]
fn a_deep_tree_styles_partly_and_wholly_in_a_small_stack() {
    // The pass recurses once per level (the parser keeps 256): a debug
    // build's frames for it stay small (`style_node`), on a thread with
    // less stack than a test thread's 2 MiB.
    std::thread::Builder::new()
        .stack_size(1536 * 1024)
        .spawn(|| {
            let depth = 250;
            let html = format!(
                r#"<html><body>{}<b id="deep">x</b>{}</body></html>"#,
                "<span>a ".repeat(depth),
                "</span>".repeat(depth)
            );
            let mut page = Page::new(&html, ".on { color: red }");
            page.class("deep", "on");
            assert!(page.frame().is_partial());
        })
        .unwrap()
        .join()
        .unwrap();
}

// ---- compat round 9 1b: a typed value no selector reads ------------------

const FIELD_PAGE: &str = r##"<html><body>
<form id="f" class="group"><input id="q" placeholder="search"><button id="x" class="clear">x</button></form>
<ol id="list"><li id="l0">a</li><li id="l1">b</li></ol>
<progress id="pr"></progress>
<p id="out">result</p>
</body></html>"##;

#[test]
fn a_typed_value_no_selector_reads_restyles_partly() {
    // daum's first key: the field's value with the box's class.
    let css = ".group.on { border: 1px solid } .clear { display: none } .group.on .clear { display: block }";
    let mut page = Page::new(FIELD_PAGE, css);
    page.attr("q", "value", Some("ㅇ"));
    page.class("f", "group on");
    match page.frame() {
        Restyle::Partial { restyled } => assert!(restyled <= 4, "{restyled}"),
        whole => panic!("{whole:?}"),
    }
    // The value alone, and written back as it was.
    page.attr("q", "value", Some("ㅇㅏ"));
    assert!(page.frame().is_partial());
    page.attr("q", "value", Some("ㅇㅏ"));
    assert!(page.frame().is_partial());
    // A textarea's too.
    let mut page = Page::new(
        "<html><body><textarea id=\"t\"></textarea></body></html>",
        "",
    );
    page.attr("t", "value", Some("hi"));
    assert!(page.frame().is_partial());
}

#[test]
fn a_value_a_selector_or_another_element_reads_runs_whole() {
    // Selectors that read a field's value.
    for css in [
        "input:placeholder-shown { color: red }",
        "input[value=\"\"] { color: red }",
        ":is(input:invalid) + button { color: red }",
        "input:dir(rtl) { color: red }",
    ] {
        let mut page = Page::new(FIELD_PAGE, css);
        page.attr("q", "value", Some("ㅇ"));
        assert_eq!(
            page.frame(),
            Restyle::Whole("a state attribute changed"),
            "{css}"
        );
    }
    // `value` elsewhere: a list item's counter, a progress bar's state.
    let mut page = Page::new(FIELD_PAGE, "li::marker { color: red }");
    page.attr("l0", "value", Some("5"));
    assert_eq!(page.frame(), Restyle::Whole("a state attribute changed"));
    let mut page = Page::new(FIELD_PAGE, "progress:indeterminate { color: red }");
    page.attr("pr", "value", Some("0.5"));
    assert_eq!(page.frame(), Restyle::Whole("a state attribute changed"));
}

#[test]
fn generated_content_reading_the_value_follows_it() {
    // `attr(value)` names the attribute: what reads it is matched again.
    let css = "#q::after { content: attr(value) } p::before { content: \"x\" }";
    let mut page = Page::new(FIELD_PAGE, css);
    page.attr("q", "value", Some("a"));
    assert!(page.frame().is_partial());
    page.attr("q", "value", Some("ab"));
    assert!(page.frame().is_partial());
}

/// yna's shape (compat round 9 1c): many lists, a class change far from
/// them, no pseudo-element counting.
fn many_lists(lists: usize) -> String {
    let mut html = String::from(r#"<html><body><header id="h" class="top">t</header><main>"#);
    for l in 0..lists {
        html.push_str(&format!(r#"<ul id="u{l}">"#));
        for i in 0..5 {
            html.push_str(&format!(
                r#"<li id="u{l}i{i}"><a href="\#"><span>n</span></a></li>"#
            ));
        }
        html.push_str("</ul>");
    }
    html.push_str(r#"<div id="far"><p id="fp">x</p></div></main></body></html>"#);
    html
}

const CSS_LISTS: &str = "
.top.fixed { position: fixed; top: 0 }
.on { color: rgb(200, 0, 0) }
.item { display: list-item }
.step { counter-increment: list-item 2 }
.num::before { content: counter(list-item) }
.gone { display: none }
li.on > a { font-weight: bold }
";

fn count_walked<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = crate::style::restyle::WALKED.with(|w| w.get());
    let out = f();
    (
        out,
        crate::style::restyle::WALKED.with(|w| w.get()) - before,
    )
}

#[test]
fn a_change_outside_every_list_leaves_the_lists_unwalked() {
    let mut page = Page::new(&many_lists(30), CSS_LISTS);
    page.class("h", "top fixed");
    let (outcome, walked) = count_walked(|| page.frame());
    assert!(outcome.is_partial(), "{outcome:?}");
    // The header and what's above it — none of the 30 lists' 330 nodes.
    assert!(walked < 10, "{walked}");
    page.class("fp", "on");
    let (outcome, walked) = count_walked(|| page.frame());
    assert!(outcome.is_partial(), "{outcome:?}");
    assert!(walked < 10, "{walked}");
    // A change inside a list walks the lists again, as before.
    page.class("u3i2", "on");
    let (outcome, walked) = count_walked(|| page.frame());
    assert!(outcome.is_partial(), "{outcome:?}");
    assert!(walked > 100, "{walked}");
}

#[test]
fn a_change_that_starts_counting_outside_the_lists_runs_whole() {
    for class in ["item", "step", "num"] {
        let mut page = Page::new(&many_lists(3), CSS_LISTS);
        page.class("fp", class);
        assert_eq!(
            page.frame(),
            Restyle::Whole("a pass the counters seemed not to reach met counters"),
            "{class}"
        );
        // Counting now, the next change outside the lists walks them.
        page.class("h", "top fixed");
        assert!(page.frame().is_partial(), "{class}");
    }
}

#[test]
fn hiding_a_list_or_what_holds_one_still_renumbers() {
    let mut page = Page::new(
        r#"<html><body><p id="p">x</p><div id="d"><ol><li>a</li><li>b</li></ol></div><ol><li id="z">c</li></ol></body></html>"#,
        CSS_LISTS,
    );
    for (id, class) in [
        ("d", "gone"),
        ("p", "on"),
        ("d", ""),
        ("z", "gone"),
        ("p", ""),
    ] {
        page.class(id, class);
        assert!(page.frame().is_partial(), "{id} {class}");
    }
}

#[test]
fn pseudo_elements_counting_anywhere_keep_the_lists_walked() {
    // A counter read in a pseudo-element far from the lists: no quiet pass.
    let mut page = Page::new(
        &many_lists(10).replace(r#"<p id="fp">"#, r#"<p id="fp" class="num">"#),
        CSS_LISTS,
    );
    page.class("h", "top fixed");
    let (outcome, walked) = count_walked(|| page.frame());
    assert!(outcome.is_partial(), "{outcome:?}");
    assert!(walked > 50, "{walked}");
}

#[test]
fn random_frames_around_many_lists_match_a_whole_pass() {
    let ids = ["h", "fp", "far", "u0", "u1i0", "u1i3", "u2", "u2i4"];
    let classes = ["top", "fixed", "on", "item", "step", "num", "gone"];
    let mut seed: u64 = 0x1157;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut page = Page::new(&many_lists(3), CSS_LISTS);
    let mut partial = 0;
    for _ in 0..150 {
        for _ in 0..1 + next(2) {
            let id = ids[next(ids.len())];
            let class = (0..next(3))
                .map(|_| classes[next(classes.len())])
                .collect::<Vec<_>>()
                .join(" ");
            page.class(id, &class);
        }
        if page.frame().is_partial() {
            partial += 1;
        }
    }
    assert!(partial > 60, "{partial}");
}

#[test]
fn a_change_inside_a_list_item_keeps_the_markers_it_walks_through() {
    // The span is in no list's walk set, but the item above it is walked:
    // its marker must stay "2. ", not come from a count that skipped the
    // first item.
    let mut page = Page::new(
        r#"<html><body><ol><li>a</li><li><span id="s">b</span></li></ol><ul><li><ol><li><b id="d">c</b></li></ol></li></ul></body></html>"#,
        ".on { color: red }",
    );
    for (id, class) in [("s", "on"), ("d", "on"), ("s", ""), ("d", "")] {
        page.class(id, class);
        assert!(page.frame().is_partial(), "{id} {class}");
    }
}

fn last_walk() -> String {
    crate::style::restyle::LAST_WALK.with(|w| w.borrow().clone())
}

#[test]
fn a_partial_walk_says_what_it_went_through() {
    // The profile line behind yna's ~120 ms walks (compat round 9 1c′).
    let mut page = Page::new(PAGE, CSS);
    page.class("b0", "mark");
    assert!(page.frame().is_partial());
    let walk = last_walk();
    // The inline <svg> is styled again whole; the change is outside lists.
    assert!(walk.contains("matched 1 "), "{walk}");
    assert!(walk.contains("svg 1 ("), "{walk}");
    assert!(walk.ends_with(" quiet"), "{walk}");
    // A change inside a list: not quiet, and it says why.
    page.class("l1", "big");
    assert!(page.frame().is_partial());
    let walk = last_walk();
    assert!(walk.contains("planned nodes on the lists' walk"), "{walk}");
}

#[test]
fn a_sticky_header_restyles_the_sibling_after_it_not_the_page() {
    // yna's shape (compat round 9 1c″): a class on the header on scroll,
    // and a rule for what comes after it — `.fixed + main` used to style
    // the whole page below the header again.
    let mut html = String::from(r#"<html><body><header id="h">t</header><main id="m">"#);
    for i in 0..40 {
        html.push_str(&format!(r#"<div><p>row {i}</p><span>x</span></div>"#));
    }
    html.push_str(r#"</main><footer id="f">f</footer></body></html>"#);
    let css = ".fixed { position: fixed } .fixed + main { padding-top: 40px; color: red } \
               .fixed ~ footer { margin-top: 2px } p { margin: 0 }";
    let mut page = Page::new(&html, css);
    for class in ["fixed", "", "fixed"] {
        page.class("h", class);
        let outcome = page.frame();
        assert!(outcome.is_partial(), "{class}: {outcome:?}");
        let walk = last_walk();
        assert!(walk.contains("whole subtrees 0 "), "{class}: {walk}");
    }
    // `main`'s colour moved, so what inherits it below was matched again
    // (the frame matches a whole pass, checked in `frame`).
}

#[test]
fn the_largest_whole_subtree_is_named_with_why() {
    let mut page = Page::new(PAGE, ".dark * { color: red }");
    page.class("box", "box dark");
    assert!(page.frame().is_partial());
    let walk = last_walk();
    assert!(
        walk.contains("largest div#box.box.dark (")
            && walk.contains("a change every descendant reads: `.dark *`"),
        "{walk}"
    );
}

#[test]
fn a_body_class_no_class_substring_selector_reads_leaves_the_page_alone() {
    // yna's shape (compat round 9 1c⁗): body classes move on scroll, and a
    // sheet reads `[class*=…]` deep in the page. The body's class text never
    // contains those strings, so nothing below it can change.
    let mut html = String::from(
        r#"<html><body id="b" class="page-main site-home-web"><div class="comp-box">"#,
    );
    for i in 0..30 {
        html.push_str(&format!(
            r#"<div id="c{i}" class="img-con-{i}"><span id="l{i}" class="label-box">x</span></div>"#
        ));
    }
    html.push_str("</div></body></html>");
    let css = ".comp-box [class*=img-con] [class*=label-box] { color: red } \
               .body-sticky .comp-box { margin-top: 3px } [class^=page] { padding: 1px }";
    let mut page = Page::new(&html, css);
    for class in [
        "page-main site-home-web body-down",
        "page-main site-home-web body-down body-sticky",
        "page-main site-home-web body-sticky body-up",
    ] {
        page.class("b", class);
        assert!(page.frame().is_partial(), "{class}");
        let walk = last_walk();
        assert!(walk.contains("whole subtrees 0 "), "{class}: {walk}");
    }
    // Where the answer moves, it restyles (checked against a whole pass).
    for (id, class) in [
        ("c3", "plain"),
        ("c3", "img-con-3"),
        ("l4", "x"),
        ("b", "pagex"),
    ] {
        page.class(id, class);
        assert!(page.frame().is_partial(), "{id} {class}");
    }
}

#[test]
fn random_class_frames_match_a_whole_pass_under_class_substring_selectors() {
    for seed in [5, 0xabc, 0x1234_5678] {
        fuzz(
            &format!(
                "{CSS}\n.toc [class*=tem] span {{ color: rgb(3, 3, 3) }} \
                 [class^=bo] p {{ font-size: 18px }} [class$=ive] > a {{ word-spacing: 2px }} \
                 [class~=dark] .q {{ opacity: 0.5 }} [class|=sh] {{ fill: blue }} \
                 [class*=AC i] {{ letter-spacing: 1px }}"
            ),
            seed,
        );
    }
}

#[test]
fn a_moved_target_restyles_only_what_reads_it() {
    let css = format!(
        "{CSS} li:target {{ color: rgb(9, 9, 9) }} li:target > a {{ font-weight: bold }} \
         #l0:target ~ li {{ font-size: 2em }} .q:target::after {{ content: 'here' }}"
    );
    let mut page = Page::new(PAGE, &css);
    let restyles = |page: &Page| target_move_restyles(&page.document, &page.sheets);
    assert!(!restyles(&page));
    for (id, reads) in [
        ("box", false),
        ("h", false),
        ("i1", true),
        ("i2", true),
        ("l0", true),
        ("p1", true),
        ("p0", true),
        ("box", false),
    ] {
        let node = by_id(&page.document, id);
        page.document.set_target(Some(node));
        assert_eq!(restyles(&page), reads, "{id}");
        match page.frame() {
            Restyle::Partial { restyled } => assert!(restyled <= 12, "{id}: {restyled}"),
            other => panic!("{id}: {other:?}"),
        }
    }
    // With a class in the same frame.
    let node = by_id(&page.document, "i0");
    page.document.set_target(Some(node));
    page.class("i0", "item active");
    assert!(page.frame().is_partial());
}

/// Focus and press, read in every position a reach can place.
const CSS_ENGAGED: &str = "
a:focus { color: rgb(0, 90, 0) }
a:focus > span { font-size: 1.3em }
:focus { letter-spacing: 1px }
.item:focus-within { --gap: 3px; padding: var(--gap) }
.item:focus-within + li a { font-weight: bold }
#toc:focus-within ~ .box p { color: rgb(3, 3, 3) }
input:focus-visible { outline-style: none }
input:focus ~ b { display: none }
:not(:focus) > b { word-spacing: 2px }
a:active { color: rgb(250, 160, 0) }
.item:active span { font-size: 2em }
li:active + li { margin-top: 4px }
.box:active { --tone: rgb(6, 6, 6) }
.box p { background-color: var(--tone, white) }
b:hover:active::before { content: 'x' }
";

fn engaged_page(css: &str) -> Page {
    let html = PAGE.replace(
        "</body>",
        "<form id=f><input id=in><b id=fb>x</b></form></body>",
    );
    Page::new(&html, css)
}

#[test]
fn a_press_and_the_focus_it_moves_restyle_only_what_reads_them() {
    let css = format!("{CSS} {CSS_ENGAGED}");
    let mut page = engaged_page(&css);
    let mut frame = |hover: &str, press: bool, focus: Option<&str>, keyboard: bool| {
        page.hover(Some(hover));
        page.state.active = page.state.hover.filter(|_| press);
        page.state.focus = focus.map(|id| by_id(&page.document, id));
        page.state.focus_visible = keyboard;
        match page.frame() {
            Restyle::Partial { restyled } => restyled,
            other => panic!("{hover} {press} {focus:?}: {other:?}"),
        }
    };
    // A link pressed and let go, then another; a field; the keyboard.
    for (hover, press, focus, keyboard) in [
        ("a0", false, None, false),
        ("a0", true, None, false),
        ("a0", false, Some("a0"), false),
        ("a2", true, Some("a0"), false),
        ("a2", false, Some("a2"), false),
        ("a2", false, Some("a2"), true),
        ("in", true, Some("a2"), true),
        ("in", false, Some("in"), false),
        ("p0", true, Some("in"), false),
        ("p0", false, None, false),
    ] {
        let restyled = frame(hover, press, focus, keyboard);
        assert!(restyled <= 25, "{hover} {press} {focus:?}: {restyled}");
    }
    // No rule reads any of it: the two ends of the focus, and what is in the
    // one that loses its ring.
    let mut page = engaged_page(CSS);
    page.state.focus = Some(by_id(&page.document, "a0"));
    page.state.focus_visible = true;
    page.frame();
    page.state.focus = Some(by_id(&page.document, "a1"));
    page.state.active = page.state.focus;
    assert_eq!(page.frame(), Restyle::Partial { restyled: 5 });
}

#[test]
fn a_focus_or_a_press_read_far_from_its_element_runs_whole() {
    let mut page = engaged_page(":is(.item:focus-within a) { color: red }");
    page.state.focus = Some(by_id(&page.document, "a0"));
    assert_eq!(
        page.frame(),
        Restyle::Whole("the focus moved where any rule may read it")
    );
    let mut page = engaged_page(":not(.item:active a) { color: red }");
    page.state.active = Some(by_id(&page.document, "a0"));
    assert_eq!(
        page.frame(),
        Restyle::Whole("the press moved where any rule may read it")
    );
    // ...but not what is read on the element itself: a wiki's `:not()`.
    let wiki = ".r:focus:not(.err .r:active) + i { color: red } a:not(.toc .q:active) { top: 1px }";
    let mut page = engaged_page(wiki);
    page.state.active = Some(by_id(&page.document, "a0"));
    assert!(page.frame().is_partial());
    // A bare one is read on what is pressed and what is around it.
    let mut page = engaged_page(":active { color: red } :focus-within { color: blue }");
    page.state.active = Some(by_id(&page.document, "a0"));
    page.state.focus = page.state.active;
    assert!(page.frame().is_partial());
    // A rule that reads only the hover says nothing of the press.
    let mut page = engaged_page("a:active { margin-top: 1px } body:hover * { color: red }");
    page.hover(Some("a0"));
    page.frame();
    page.state.active = page.state.hover;
    match page.frame() {
        Restyle::Partial { restyled } => assert!(restyled <= 8, "{restyled}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn random_focus_and_press_frames_match_a_whole_pass() {
    let ids = [
        "h", "toc", "i0", "a0", "i1", "a1", "a2", "l0", "l1", "box", "p0", "b0", "f", "in", "fb",
    ];
    let classes = ["item", "active", "box", "x", "quiet", "hide", "mark"];
    for (css, mut seed) in [
        (format!("{CSS} {CSS_ENGAGED}"), 0x5eed_f0c5_u64),
        (format!("{CSS} {CSS_WIDE} {CSS_ENGAGED}"), 0xfeed),
        (format!("{CSS} {CSS_COUNTERS} {CSS_ENGAGED}"), 0xc0ffee),
    ] {
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut page = engaged_page(&css);
        let mut partial = 0;
        for _ in 0..200 {
            let mut some =
                |page: &Page| (next(4) != 0).then(|| by_id(&page.document, ids[next(ids.len())]));
            let (hover, focus) = (some(&page), some(&page));
            match next(4) {
                0 => page.state.hover = hover,
                1 => page.state.focus = focus,
                2 => (page.state.hover, page.state.focus) = (hover, focus),
                _ => page.state.focus_visible ^= true,
            }
            page.state.active = page.state.hover.filter(|_| next(2) == 0);
            if next(3) == 0 {
                let class = classes[next(classes.len())];
                page.class(ids[next(ids.len())], class);
            }
            if page.frame().is_partial() {
                partial += 1;
            }
        }
        assert!(partial > 180, "{partial}");
    }
}

/// `:is()`, `:where()` and `:not()` with combinators in them, and addresses.
const CSS_ARGUMENTS: &str = "
.item:not(.toc .item:active) + li { border-top-width: 3px; color: rgb(1, 1, 1) }
a:is(.item > a:focus) { font-size: 1.4em }
.item:not(.active ~ .item:focus-within) > a { word-spacing: 3px }
.toc :where(li .item:active, .item + .item:active) span { letter-spacing: 2px }
.item:not(:is(.toc .item:active, .quiet)) a { color: rgb(7, 7, 7) }
input:not(.box input:focus-visible) + b { opacity: 0.4 }
li:not(#toc > .item.active) ~ li > a { font-weight: bold }
.box:is(body .box:active) p { margin-left: 4px }
.box:not(body > div .box:focus-within)::before { content: 'x' }
a:link { text-indent: 1px }
a[href^='/w'] { color: rgb(8, 8, 8) }
a[href$='1'] > span { font-size: 1.2em }
a[href*=q]::after { content: attr(href) }
.item:not(.toc a[href*='2'], .item:active) { left: 1px }
";

#[test]
fn random_frames_under_arguments_with_combinators_match_a_whole_pass() {
    let ids = [
        "h", "toc", "i0", "a0", "i1", "a1", "a2", "l0", "l1", "box", "p0", "b0", "f", "in", "fb",
    ];
    let classes = ["item", "active", "box", "x", "quiet", "hide", "mark", "toc"];
    for (css, mut seed) in [
        (format!("{CSS} {CSS_ARGUMENTS}"), 0x5eed_a265_u64),
        (format!("{CSS} {CSS_ENGAGED} {CSS_ARGUMENTS}"), 0xfeed),
        (format!("{CSS} {CSS_COUNTERS} {CSS_ARGUMENTS}"), 0xc0ffee),
    ] {
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut page = engaged_page(&css);
        let mut partial = 0;
        for _ in 0..200 {
            let mut some =
                |page: &Page| (next(4) != 0).then(|| by_id(&page.document, ids[next(ids.len())]));
            let (hover, focus) = (some(&page), some(&page));
            match next(4) {
                0 => page.state.hover = hover,
                1 => page.state.focus = focus,
                2 => (page.state.hover, page.state.focus) = (hover, focus),
                _ => page.state.focus_visible ^= true,
            }
            page.state.active = page.state.hover.filter(|_| next(2) == 0);
            if next(4) == 0 {
                let class = classes[next(classes.len())];
                page.class(ids[next(ids.len())], class);
            }
            if next(3) == 0 {
                let href = ["/w1", "/q2", "#s1", "", "/w2"][next(5)];
                let href = (next(8) != 0).then_some(href);
                page.attr(["a0", "a1", "a2"][next(3)], "href", href);
            }
            if page.frame().is_partial() {
                partial += 1;
            }
        }
        assert!(partial > 120, "{partial}");
    }
}

#[test]
fn the_root_font_size_substitutes_custom_properties_only_to_read_one() {
    // (A design system's hundreds on `:root`. #119 had every pass substitute
    // them all once more for the one number, a pass for one node too.)
    let tokens: String = (0..300)
        .map(|i| format!("--t{i}: calc({i}px + var(--base, 1px));"))
        .collect();
    for (size, for_it) in [
        ("", 0),
        ("font-size: 62.5%", 0),
        ("font-size: var(--t7)", 300),
    ] {
        let css = format!(":root {{ {tokens} {size} }} .on {{ width: 2rem; height: var(--t9) }}");
        let mut page = Page::new("<html><body><p id=\"p\">x</p></body></html>", &css);
        page.class("p", "on");
        let before = crate::style::variables::SUBSTITUTED.with(|n| n.get());
        let outcome = page.frame();
        assert!(outcome.is_partial(), "{size}: {outcome:?}");
        let substituted = crate::style::variables::SUBSTITUTED.with(|n| n.get()) - before;
        // The partial pass, then the whole one `frame` checks it against —
        // which does style the root.
        assert_eq!(substituted, for_it + (for_it + 300), "{size}");
    }
}

#[test]
fn what_a_partial_pass_keeps_is_shared_with_the_last_one() {
    let mut page = Page::new(
        "<html><body><div id=a><p>x</p></div><div id=b><p>y</p></div></body></html>",
        ".on { color: red }",
    );
    let root = root_of(&page.document);
    page.class("a", "on");
    let (before, _, kept) =
        style_tree_kept(&page.document, root, &page.sheets, page.state, &page.media);
    page.document.mark_changes();
    page.class("a", "");
    let (after, _, _, outcome) = restyle_tree(
        &page.document,
        root,
        &page.sheets,
        page.state,
        &page.media,
        kept,
    );
    assert!(outcome.is_partial(), "{outcome:?}");
    let shared = |div: usize| {
        let p = |tree: &StyledNode| tree.children[1].children[div].children[0].own.clone();
        std::sync::Arc::ptr_eq(&p(&before), &p(&after))
    };
    assert!(!shared(0), "its colour moved");
    assert!(shared(1));
}
