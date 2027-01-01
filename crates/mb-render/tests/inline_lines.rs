//! Inline continuation (compat round 7 3g), with real shaping — line
//! breaking needs the shared font system, so these live in their own test
//! binary (see `shaped_text.rs`).
//!
//! Until 3g a text node after a link dropped whole to the next line when it
//! didn't fit the room left, and the inline after a multi-line text started
//! a new line at x = 0. Chrome fills the line and continues on the last one.

use mb_dom::html;
use mb_render::layout::{self, BoxType, LayoutBox, Rect};
use mb_render::{chrome::CHROME_HEIGHT, input::WindowInput, render, view};
use mb_style::{css, style};

fn fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| mb_render::font_system::install_fonts(&[]));
}

const BASE_CSS: &str = "body { margin: 0; } p { margin: 0; font-size: 16px; }";
/// `line-height: normal` at 16px.
const LINE: f32 = 19.2;

fn lay_out(body: &str, css_source: &str) -> LayoutBox {
    fonts();
    let document = html::parse(&format!("<html><body>{body}</body></html>")).unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse(&format!("{BASE_CSS} {css_source}")).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    layout::layout_tree(&styled, 800.0)
}

fn element_id(b: &LayoutBox) -> Option<&str> {
    let (BoxType::BlockNode(node) | BoxType::FlexNode(node) | BoxType::GridNode(node)) =
        &b.box_type
    else {
        return None;
    };
    match &node.node_type {
        mb_dom::dom::NodeType::Element(e) => e.attributes.get("id").map(String::as_str),
        _ => None,
    }
}

/// Every box of the element with `id` (one per line it spans), in order.
fn boxes<'a>(b: &'a LayoutBox, id: &str, out: &mut Vec<&'a LayoutBox>) {
    if element_id(b) == Some(id) {
        out.push(b);
    }
    for child in &b.children {
        boxes(child, id, out);
    }
}

fn rects(layout: &LayoutBox, id: &str) -> Vec<Rect> {
    let mut found = Vec::new();
    boxes(layout, id, &mut found);
    found.iter().map(|b| b.dimensions.content).collect()
}

/// The width of `text` in the font of these pages, which is another one on
/// another machine.
fn width_of(text: &str) -> f32 {
    fonts();
    render::measure_text_wrap(text, 16.0, None).0
}

/// Every text box under `b` in document order: (text, rect).
fn text_boxes(b: &LayoutBox, out: &mut Vec<(String, Rect)>) {
    if let BoxType::BlockNode(node) = &b.box_type
        && let mb_dom::dom::NodeType::Text(text) = &node.node_type
        && !text.trim().is_empty()
    {
        out.push((text.clone(), b.dimensions.content));
    }
    for child in &b.children {
        text_boxes(child, out);
    }
}

fn texts(layout: &LayoutBox) -> Vec<(String, Rect)> {
    let mut out = Vec::new();
    text_boxes(layout, &mut out);
    out
}

fn right(r: Rect) -> f32 {
    r.x + r.width
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// No line after the first starts with a space; the fragments read in
/// order and never overlap.
fn assert_lines_read_in_order(layout: &LayoutBox) {
    let all = texts(layout);
    for (text, rect) in &all {
        if rect.y > 0.0 && rect.x == 0.0 {
            assert!(!text.starts_with(' '), "line starts with a space: {text:?}");
        }
    }
    for pair in all.windows(2) {
        let ((ta, a), (tb, b)) = (&pair[0], &pair[1]);
        if close(a.y, b.y) {
            assert!(
                b.x >= right(*a) - 0.01,
                "{ta:?} {a:?} overlaps {tb:?} {b:?}"
            );
        } else {
            assert!(b.y > a.y, "{tb:?} {b:?} above {ta:?} {a:?}");
        }
    }
}

/// The repro from the live smoke after 3-1 (synthetic): `#l2` sits on the
/// second line after "fifteen", the text after `#l1` continues the first.
#[test]
fn text_after_a_link_fills_the_line_and_the_next_link_continues() {
    let layout = lay_out(
        r##"<p id=p style="width:400px">One two three four five six <a id="l1" href="#">link</a> seven eight nine ten eleven twelve thirteen fourteen fifteen <a id="l2" href="#">end</a></p>"##,
        "",
    );
    let l1 = rects(&layout, "l1");
    let l2 = rects(&layout, "l2");
    assert_eq!((l1.len(), l2.len()), (1, 1));
    let (l1, l2) = (l1[0], l2[0]);
    assert_eq!(l1.y, 0.0, "{l1:?}");
    // Before 3g: x = 0 on the third line (y = 38.4).
    assert!(close(l2.y, LINE), "second line: {l2:?}");
    assert!(l2.x > 100.0, "after fifteen: {l2:?}");

    let all = texts(&layout);
    let seven: Vec<&(String, Rect)> = all
        .iter()
        .filter(|(t, _)| t.contains("seven") || t.contains("fifteen"))
        .collect();
    assert_eq!(seven.len(), 2, "one box per line: {seven:?}");
    let (first, rest) = (seven[0].1, seven[1].1);
    assert_eq!(first.y, 0.0);
    assert!(
        close(first.x, right(l1)),
        "continues after the link: {first:?}"
    );
    assert!(right(first) <= 400.01, "{first:?}");
    assert_eq!(rest.x, 0.0);
    assert!(close(rest.y, LINE));
    assert!(
        close(l2.x, right(rest)),
        "end of the last row: {rest:?} {l2:?}"
    );
    assert_lines_read_in_order(&layout);
    let p = rects(&layout, "p")[0];
    assert!(close(p.height, 2.0 * LINE), "two lines: {p:?}");
}

/// A link whose words run past the line end has a box per line; links
/// (underline / click rects) and the hit test find both.
#[test]
fn link_across_two_lines_has_a_box_and_a_hit_per_line() {
    let layout = lay_out(
        r#"<p id=p style="width:300px">Some words before the link here <a id=l href="/x">a link whose words run past the end of the line</a> and after.</p>"#,
        "",
    );
    let fragments = {
        let mut found = Vec::new();
        boxes(&layout, "l", &mut found);
        found
    };
    assert_eq!(fragments.len(), 2, "one per line");
    let (a, b) = (
        fragments[0].dimensions.content,
        fragments[1].dimensions.content,
    );
    assert_eq!(a.y, 0.0);
    assert!(a.x > 0.0 && right(a) <= 300.01, "{a:?}");
    assert_eq!(b.x, 0.0);
    assert!(close(b.y, LINE), "{b:?}");

    // Link rects: one per text fragment inside the link.
    let links: Vec<Rect> =
        view::collect_link_targets(&layout, None, false, render::Affine::IDENTITY)
            .into_iter()
            .filter(|t| t.href == "/x")
            .map(|t| t.rect)
            .collect();
    assert!(links.iter().any(|r| r.y == 0.0 && r.x >= a.x), "{links:?}");
    assert!(
        links.iter().any(|r| close(r.y, LINE) && r.x == 0.0),
        "{links:?}"
    );

    // The hit test at either fragment's centre lands in the link's text.
    let link_text = |fragment: &LayoutBox| match &fragment.children[0].box_type {
        BoxType::BlockNode(node) => node.node_id,
        _ => panic!("text box"),
    };
    let hit = |x: f32, y: f32| {
        let input = WindowInput {
            mouse_position: Some((x, y + CHROME_HEIGHT)),
            ..WindowInput::default()
        };
        view::compute_hovered_hit(&input, &layout, &layout::ClipTable::default(), 0.0)
            .and_then(|h| h.node_id)
    };
    let text_id = link_text(fragments[0]);
    assert_eq!(link_text(fragments[1]), text_id, "the same text node");
    for r in [a, b] {
        assert_eq!(
            hit(r.x + r.width / 2.0, r.y + r.height / 2.0),
            Some(text_id)
        );
    }
    // Not the link: the words before it on the first line, and the words
    // after it on the second.
    assert_ne!(hit(5.0, LINE / 2.0), Some(text_id));
    assert_ne!(hit(right(b) + 5.0, LINE * 1.5), Some(text_id));
    assert_lines_read_in_order(&layout);
}

/// `text-indent` (3b) moves the first line; the text continuing after an
/// inline on that line still wraps at the container's edge.
#[test]
fn text_indent_and_continuation() {
    let layout = lay_out(
        r#"<p id=p style="width:300px; text-indent: 40px">Indented words <b id=b>bold</b> then a long run of plain words that wraps onto the next line</p>"#,
        "",
    );
    let all = texts(&layout);
    assert!(all[0].0.starts_with("Indented"));
    assert_eq!(all[0].1.x, 40.0);
    let b = rects(&layout, "b");
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].y, 0.0);
    let then: Vec<Rect> = all
        .iter()
        .filter(|(t, _)| t.contains("then") || t.contains("next line"))
        .map(|(_, r)| *r)
        .collect();
    assert!(then.len() >= 2, "{then:?}");
    assert!(
        close(then[0].x, right(b[0])) && then[0].y == 0.0,
        "{then:?}"
    );
    assert!(right(then[0]) <= 300.01, "{then:?}");
    assert_eq!((then[1].x, then[1].y), (0.0, LINE), "{then:?}");
    assert_lines_read_in_order(&layout);
}

/// A `nowrap` piece that doesn't fit the room left moves to the next line
/// whole (no break inside it); the words before it fill the line.
#[test]
fn nowrap_piece_mid_line_moves_whole() {
    let layout = lay_out(
        r#"<p id=p style="width:300px">The words before the piece fill up much <span id=n style="white-space:nowrap">a nowrap piece of text</span> and words after it</p>"#,
        "",
    );
    let n = rects(&layout, "n");
    assert_eq!(n.len(), 1, "never split: {n:?}");
    let all = texts(&layout);
    let before: Vec<Rect> = all
        .iter()
        .filter(|(t, _)| t.contains("before") || t.contains("much"))
        .map(|(_, r)| *r)
        .collect();
    let last_before = *before.last().unwrap();
    if n[0].y == 0.0 {
        panic!("the test text must not fit: {n:?} after {last_before:?}");
    }
    assert!(right(last_before) + n[0].width > 300.0, "it didn't fit");
    assert_eq!(n[0].x, 0.0, "starts the next line: {n:?}");
    let piece: Vec<&(String, Rect)> = all.iter().filter(|(t, _)| t.contains("nowrap")).collect();
    assert_eq!(piece.len(), 1);
    assert_eq!(piece[0].0, "a nowrap piece of text");
    assert_lines_read_in_order(&layout);
}

/// A paragraph of plain words, bold runs and links (one nested in bold):
/// every line but the last is filled — the next line's first word would
/// not have fit — and the pieces read in order without overlapping.
#[test]
fn mixed_bold_and_link_paragraph_fills_its_lines() {
    let width = 260.0;
    let layout = lay_out(
        r#"<p id=p style="width:260px">Alpha <b>bravo charlie</b> delta <a href="/e">echo foxtrot golf</a> hotel <b>india <a href="/j">juliet kilo</a> lima</b> mike november oscar papa quebec romeo.</p>"#,
        "",
    );
    assert_lines_read_in_order(&layout);
    let all = texts(&layout);
    let mut lines: Vec<(f32, f32, String)> = Vec::new(); // (y, right, first word)
    for (text, rect) in &all {
        match lines.last_mut() {
            Some(line) if close(line.0, rect.y) => line.1 = right(*rect),
            _ => lines.push((
                rect.y,
                right(*rect),
                text.split_whitespace().next().unwrap_or("").to_string(),
            )),
        }
    }
    assert!(lines.len() >= 3, "{lines:?}");
    for pair in lines.windows(2) {
        let gap = width - pair[0].1;
        // Bold words measure a little wider than regular: 20% slack.
        let next = render::measure_text_width(&format!(" {}", pair[1].2), 16.0) * 1.2;
        assert!(
            gap < next,
            "line {pair:?} left {gap}px, the next word needs {next}"
        );
    }
}

/// The x of the first text box reading `word`.
fn text_x(layout: &LayoutBox, word: &str) -> f32 {
    texts(layout)
        .into_iter()
        .find(|(text, _)| text.contains(word))
        .unwrap_or_else(|| panic!("no text {word:?}"))
        .1
        .x
}

/// CSS Text 3 §4.1.2: collapsible spaces at the start of a line go away —
/// on the first line too, and inside an element that starts it (WPT
/// `block-in-inline-insert-*`: the reference's `<span>⏎ <span>One` drew a
/// space before "One", the test none).
#[test]
fn white_space_at_a_line_start_collapses_away() {
    for body in [
        "<p>\n   One</p>",
        "<p> <b>One</b></p>",
        "<p><span>\n <span>One</span></span></p>",
        "<p><span style=\"border-left:2px solid\"> One</span></p>",
    ] {
        let layout = lay_out(body, "");
        let start = if body.contains("border") { 2.0 } else { 0.0 };
        assert!(close(text_x(&layout, "One"), start), "{body:?}");
    }
}

/// A space ending one element's text and a space starting the next
/// collapse into one — the run crosses the element boundary (§4.1.1).
#[test]
fn white_space_collapses_across_element_boundaries() {
    let single = lay_out("<p>One <span>Two</span></p>", "");
    for body in [
        "<p>One <span> Two</span></p>",
        "<p><b>One </b> <span> Two</span></p>",
    ] {
        let layout = lay_out(body, "b { font-weight: normal; }");
        assert!(
            close(text_x(&layout, "Two"), text_x(&single, "Two")),
            "{body:?}"
        );
    }
}

/// The spaces a line ends with go too, so a centred line centres on its
/// letters (WPT `anonymous-box-generation-001`).
#[test]
fn white_space_at_a_line_end_does_not_shift_centred_text() {
    let css = "p { width: 300px; text-align: center; }";
    let bare = lay_out("<p>Filler Text</p>", css);
    let spaced = lay_out("<p>\n  Filler Text\n  </p>", css);
    assert!(close(text_x(&spaced, "Filler"), text_x(&bare, "Filler")));
}

/// `&nbsp;` is not collapsible white space: two keep two widths, and one
/// at a line's start stays.
#[test]
fn no_break_spaces_keep_their_width() {
    let layout = lay_out(
        "<p><span id=one>\u{a0}x</span></p><p><span id=two>\u{a0}\u{a0}x</span></p>",
        "",
    );
    let one = rects(&layout, "one")[0];
    let two = rects(&layout, "two")[0];
    let nbsp = render::measure_text_width("\u{a0}", 16.0);
    assert!(nbsp > 0.0);
    assert!(close(two.width - one.width, nbsp), "{one:?} {two:?}");
}

/// A row's ends lose their spaces, not their no-break spaces, wherever the
/// text wraps: beside a float, below it, after other content.
#[test]
fn a_wrapped_row_keeps_its_no_break_spaces() {
    let words = "\u{a0}word\u{a0} ".repeat(60);
    let layout = lay_out(
        &format!("<div id=f></div><p>{words}<b>bold</b> {words}</p>"),
        "#f { float: left; width: 300px; height: 30px; } p { width: 500px; }",
    );
    let lines = texts(&layout);
    assert!(lines.len() > 8, "{lines:?}");
    let kept: usize = lines
        .iter()
        .map(|(text, _)| text.matches('\u{a0}').count())
        .sum();
    assert_eq!(kept, 240, "{lines:?}");
}

#[test]
fn a_paragraph_fills_the_lines_beside_a_float_and_goes_on_below_it() {
    let words = "word ".repeat(80);
    let layout = lay_out(
        &format!("<div id=f></div><p id=p>{words}<a href=x id=a>the end</a></p>"),
        "#f { float: left; width: 300px; height: 30px; } p { width: 500px; }",
    );
    let lines = texts(&layout);
    assert!(lines.len() > 4, "{lines:?}");
    for (index, (text, rect)) in lines.iter().enumerate() {
        // Two lines start above 30px.
        let beside = rect.y < 30.0;
        assert_eq!(beside, index < 2, "{lines:?}");
        assert!(rect.x >= if beside { 300.0 } else { 0.0 }, "{lines:?}");
        assert!(right(*rect) <= 500.5, "{text}: {rect:?}");
    }
    assert_eq!(lines[1].1.y, LINE);
    // The first line below it starts at the left edge and is a full one.
    assert_eq!((lines[2].1.x, lines[2].1.y), (0.0, 2.0 * LINE));
    assert!(lines[2].1.width > 400.0, "{lines:?}");
    // Nothing is lost on the way.
    let all: Vec<String> = lines
        .iter()
        .flat_map(|(t, _)| t.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .collect();
    assert_eq!(all.len(), 82);
}

/// A float 100px wide and high beside the lines from 60px down.
const LOWER_FLOAT: &str = "<div style=\"float:right;width:0;height:60px\"></div>\
     <div style=\"float:right;clear:right;width:100px;height:100px\"></div>";

/// A word no line holds breaks into rows; the text after it still goes
/// round the floats further down.
#[test]
fn text_after_a_word_wider_than_any_line_still_avoids_floats() {
    for first in ["word", &"W".repeat(40), &"W".repeat(4000)] {
        let layout = lay_out(
            &format!(
                "<div>{LOWER_FLOAT}<p>{first}{}</p></div>",
                " word".repeat(60)
            ),
            "div { width: 200px; }",
        );
        let lines = texts(&layout);
        let mut words = 0;
        for (text, rect) in &lines {
            words += text.matches("word").count();
            if rect.y + LINE > 60.5 && rect.y < 160.0 {
                assert!(right(*rect) <= 100.5, "{text:?} {rect:?}");
            }
        }
        assert_eq!(words, 60 + usize::from(first == "word"));
        let letters: usize = lines.iter().map(|(t, _)| t.matches('W').count()).sum();
        assert_eq!(letters, first.matches('W').count());
        for pair in lines.windows(2) {
            assert!(pair[0].1.y <= pair[1].1.y, "{pair:?}");
        }
    }
}

/// Text that keeps its newlines takes a line per row beside floats, and is
/// one box again below them.
#[test]
fn pre_wrapped_text_wraps_beside_a_float() {
    let words = "word ".repeat(20);
    for white_space in ["pre-wrap", "pre-line"] {
        let layout = lay_out(
            &format!(
                "<div id=f></div><p id=p>{words}\n\n  end{}</p>",
                "\nrow".repeat(9)
            ),
            &format!(
                "#f {{ float: left; width: 100px; height: 100px; }} \
                 p {{ width: 400px; white-space: {white_space}; }}"
            ),
        );
        let lines = texts(&layout);
        assert_eq!((lines[0].1.x, lines[0].1.y), (100.0, 0.0), "{white_space}");
        assert!(right(lines[0].1) <= 400.5);
        // The words, an empty row, the others: one below the other.
        let rows = lines.iter().filter(|(t, _)| t.contains("word")).count();
        let end = lines.iter().find(|(t, _)| t.contains("end")).expect("end");
        assert!(
            close(end.1.y, (rows as f32 + 1.0) * LINE),
            "{white_space} {lines:?}"
        );
        assert_eq!(end.0.starts_with(' '), white_space != "pre-line");
        assert!(
            lines
                .iter()
                .all(|(_, r)| r.x == if r.y < 100.0 { 100.0 } else { 0.0 })
        );
        let height = rects(&layout, "p")[0].height;
        assert!(
            close(height, (rows as f32 + 11.0) * LINE),
            "{white_space} {height}"
        );
    }
}

#[test]
fn a_word_wider_than_the_room_beside_a_float_goes_below_it() {
    let layout = lay_out(
        "<div id=f></div><p id=p>Donaudampfschiffahrt is long</p>",
        "#f { float: left; width: 100px; height: 30px; } p { width: 200px; }",
    );
    let lines = texts(&layout);
    assert_eq!((lines[0].1.x, lines[0].1.y), (0.0, 30.0), "{lines:?}");
}

#[test]
fn the_last_row_beside_a_float_keeps_its_space_for_what_follows() {
    fonts();
    // Room for the last row whatever the font, and not for the first two
    // words on one.
    let room = render::measure_text_width("bbbbbbbbbb cc dd", 16.0) + 4.0;
    let layout = lay_out(
        "<div id=f></div><p id=p>aaaaaaaaaa bbbbbbbbbb cc <b id=b>dd</b></p>",
        &format!(
            "#f {{ float: left; width: 100px; height: 200px; }} \
             p {{ width: {}px; }} b {{ font-weight: normal; }}",
            100.0 + room
        ),
    );
    let lines = texts(&layout);
    let last = lines.iter().rfind(|(t, _)| t.contains("cc")).unwrap();
    let bold = rects(&layout, "b")[0];
    assert_eq!(last.1.y, bold.y, "{lines:?}");
    assert!(last.0.ends_with(' '), "{lines:?}");
    assert_eq!(right(last.1), bold.x, "{lines:?}");
}

#[test]
fn taller_text_that_goes_to_the_next_line_does_not_move_the_line_it_left() {
    // The lower float starts at 25: the first line ends above it, the
    // taller text would reach it.
    let layout = lay_out(
        "<div id=r></div><div id=l></div><p id=p>ab<span id=t>Donaudampfschiffahrt</span></p>",
        "#r { float: right; width: 50px; height: 25px; } \
         #l { float: left; clear: right; width: 60px; height: 40px; } \
         #p { width: 200px; } #t { line-height: 60px; } body { width: 200px; }",
    );
    let lines = texts(&layout);
    assert_eq!((lines[0].1.x, lines[0].1.y), (0.0, 0.0), "{lines:?}");
    assert!(lines[1].1.y >= LINE, "{lines:?}");
}

#[test]
fn a_space_past_a_full_line_hangs_and_makes_no_line() {
    let layout = lay_out(
        "<div id=d><b id=a></b> <b id=b></b> </div>",
        "#d { width: 200px; } b { display: inline-block; width: 200px; height: 20px; }",
    );
    assert_eq!(rects(&layout, "b")[0].y, 20.0);
    assert_eq!(rects(&layout, "d")[0].height, 40.0);
}

#[test]
fn a_box_as_wide_as_its_float_and_its_text_keeps_them_on_one_line() {
    // Measured: a floated `<span>` as wide as its `min-width`, and widths
    // summed one way to size the box and another to fill its line.
    for size in 10..30 {
        let layout = lay_out(
            "<div id=row><a id=a><span id=f>ab</span> <span id=t>Title of a post</span><b id=n>12</b></a></div>",
            &format!(
                "#row {{ display: flex; margin-left: 90.3px; }} \
                 #a {{ display: inline-block; float: left; white-space: nowrap; overflow: hidden; \
                       font-size: {}px; line-height: 20px; }} \
                 #f {{ float: left; min-width: 60px; margin-right: 5px; }} \
                 #n {{ display: inline-block; }}",
                f64::from(size) * 1.083
            ),
        );
        let (a, f, t, n) = (
            rects(&layout, "a")[0],
            rects(&layout, "f")[0],
            rects(&layout, "t")[0],
            rects(&layout, "n")[0],
        );
        assert_eq!(a.height, 20.0, "{size}: {a:?}");
        assert!(f.width >= 60.0, "{size}: {f:?}");
        assert!(t.x >= right(f) + 4.9 && t.y == a.y, "{size}: {t:?}");
        assert!(right(n) <= right(a) + 0.1 && n.y == a.y, "{size}: {n:?}");
        let layout = lay_out(
            "<div id=row><a id=a>&nbsp;<span id=t>Title of a post</span><b id=n>12</b></a></div>",
            &format!(
                "#a {{ display: inline-block; font-size: {}px; line-height: 20px; }} \
                 #t {{ float: left; }} #n {{ display: inline-block; }}",
                f64::from(size) * 1.083
            ),
        );
        let n = rects(&layout, "n")[0];
        assert_eq!(n.y, 0.0, "{size}: {n:?}");
    }
}

#[test]
fn a_container_that_does_not_wrap_keeps_everything_on_its_line() {
    // A title cut by its box: the label floats, the text runs out beside it
    // — not below it, nor does the white space after it make a line.
    let layout = lay_out(
        "<div id=row><a id=a>\n <span id=f>ab</span>\n <span id=t>A title much too long for its box</span>\n </a></div>",
        "#row { display: flex; } \
         #a { display: inline-block; float: left; white-space: nowrap; overflow: hidden; \
              max-width: 150px; line-height: 20px; } \
         #f { display: flex; float: left; min-width: 40px; margin-right: 5px; }",
    );
    let (a, t) = (rects(&layout, "a")[0], rects(&layout, "t")[0]);
    assert_eq!((a.width, a.height), (150.0, 20.0), "{a:?}");
    assert_eq!((t.x, t.y), (45.0, 0.0), "{t:?}");
    // Boxes and spans too; a line still ends at a space that wraps.
    let css = "#d { width: 100px; white-space: nowrap; line-height: 20px; } \
               b { display: inline-block; width: 60px; } #n { white-space: normal; }";
    for (space, y) in [(" ", 0.0), ("<span id=n> </span>", 20.0)] {
        let layout = lay_out(
            &format!(
                "<div id=d><b id=a>a</b>{space}<b id=b>b</b>{space}<span id=c>cccccc</span></div>"
            ),
            css,
        );
        assert_eq!(rects(&layout, "b")[0].y, y, "{space:?}");
        assert_eq!(rects(&layout, "c")[0].y, 2.0 * y, "{space:?}");
    }
    // Whether the container wraps is its own say, not its pieces'.
    let layout = lay_out(
        "<div id=d style='white-space: normal'><i>aaaaaa</i><i id=c>bbbbbb</i></div>",
        "#d { width: 60px; line-height: 20px; } i { white-space: nowrap; }",
    );
    assert_eq!(rects(&layout, "c")[0].y, 20.0);
}

/// Where every text under `b` is, painted or not: (text, x, line from the top).
fn rows_from(layout: &LayoutBox, top: f32) -> Vec<(String, f32, i32)> {
    texts(layout)
        .into_iter()
        .map(|(text, r)| (text, r.x, ((r.y - top) / LINE).round() as i32))
        .collect()
}

/// A syntax-highlighted `<pre>`: each newline the text keeps ends the line,
/// however much room is left, and the next thing starts at the left edge.
/// Until now a text with a newline in it was one box, and what followed was
/// placed to its right (docs.rs's 34-line listing was 8 lines high).
#[test]
fn a_newline_in_preserved_text_ends_the_line() {
    let css = "pre { margin: 0; padding: 0; font-size: 16px; white-space: pre; }";
    let layout = lay_out(
        "<pre id=\"p\"><code><span>use</span> std::io;\n\n<span>fn</span> main() {\n    \
         <span>let</span> x = <span>1</span>;\n    a();\n    b();\n}\n</code></pre>",
        css,
    );
    let pre = rects(&layout, "p")[0];
    assert!(close(pre.height, LINE * 7.0), "{pre:?}");
    let rows = rows_from(&layout, pre.y);
    let lines: Vec<(&str, i32)> = rows.iter().map(|(t, _, l)| (t.as_str(), *l)).collect();
    assert_eq!(
        lines,
        [
            ("use", 0),
            (" std::io;", 0),
            ("fn", 2),
            (" main() {", 2),
            ("let", 3),
            (" x = ", 3),
            ("1", 3),
            (";", 3),
            // Rows with nothing beside them stay one box.
            ("    a();\n    b();\n}", 4),
        ]
    );
    assert!(close(rows[2].1, pre.x), "{rows:?}");
    // The indentation after a newline is kept.
    let four_spaces = 4.0 * (rows[5].1 - rows[4].1) / 3.0;
    assert!(close(rows[4].1, pre.x + four_spaces), "{rows:?}");

    // The same lines when the newline is inside a span, or is all there is
    // between two; text alone stays one box.
    let height = |body: &str| {
        let layout = lay_out(&format!("<pre id=\"p\">{body}</pre>"), css);
        let lines = (rects(&layout, "p")[0].height / LINE).round() as i32;
        (lines, texts(&layout).len())
    };
    assert_eq!(height("<i>/* a\n  b */</i> c\n<i>d\n</i>"), (3, 4));
    assert_eq!(height("<i>a</i>\n<i>b</i>\n\n<i>c</i>"), (4, 3));
    assert_eq!(height("<i>a</i><br><i>b</i>\n<br>c"), (4, 3));
    assert_eq!(height("a\nb\nc\n"), (3, 1));
    assert_eq!(height("<code>a\nb\nc\n</code>"), (3, 1));
}

/// `pre-wrap` and `pre-line` keep newlines and wrap besides; `pre-line`
/// drops the spaces around them.
#[test]
fn wrapping_text_with_newlines_goes_on_after_its_last_row() {
    let body = "<b>ab</b> one two three four \n  five <i>z</i>";
    // Room for `ab one two` and half the next word, whatever the font.
    let one_line = lay_out(&format!("<p style=\"white-space: pre\">{body}</p>"), "");
    let start = right(texts(&one_line)[0].1);
    let word = |text: &str| {
        let layout = lay_out(&format!("<p><span id=\"w\">{text}</span></p>"), "");
        rects(&layout, "w")[0].width
    };
    let width = start + word("x one two three") - word("x") - word("three") / 2.0;
    for (white_space, indented) in [("pre-wrap", true), ("pre-line", false)] {
        let layout = lay_out(
            &format!(
                "<p id=\"p\" style=\"width: {width}px; white-space: {white_space}\">{body}</p>"
            ),
            "",
        );
        let p = rects(&layout, "p")[0];
        assert!(close(p.height, LINE * 3.0), "{white_space}: {p:?}");
        let rows = rows_from(&layout, p.y);
        let lines: Vec<(&str, i32)> = rows.iter().map(|(t, _, l)| (t.trim(), *l)).collect();
        assert_eq!(
            lines,
            [
                ("ab", 0),
                ("one two", 0),
                ("three four", 1),
                ("five", 2),
                ("z", 2)
            ],
            "{white_space}"
        );
        assert_eq!(rows[3].0.starts_with(' '), indented, "{white_space}");
        assert!(rows[4].1 > rows[3].1, "{white_space}: {rows:?}");
    }
}

/// So does a `pre-line` text alone in its box — still one box.
#[test]
fn the_only_text_of_a_pre_line_box_drops_the_spaces_around_its_newlines() {
    let layout = lay_out(
        "<p style=\"white-space: pre-line\">one \n  two\n three\n</p>",
        "",
    );
    let rows = rows_from(&layout, 0.0);
    assert_eq!(rows, [("one\ntwo\nthree".to_string(), 0.0, 0)]);
    assert!(close(texts(&layout)[0].1.height, LINE * 3.0), "{rows:?}");
}

/// The width such content asks for is its widest line's, not all of it on
/// one line.
#[test]
fn content_with_newlines_is_as_wide_as_its_widest_line() {
    let css = "pre { margin: 0; padding: 0; font-size: 16px; white-space: pre; }";
    let width = |style: &str, body: &str| {
        let layout = lay_out(
            &format!(
                "<div style=\"display: flex\"><pre id=\"p\" style=\"{style}\">{body}</pre></div>"
            ),
            css,
        );
        rects(&layout, "p")[0].width
    };
    let widest = width("", "ab cd");
    for style in ["", "display: inline-block", "position: absolute"] {
        let w = width(style, "<code><b>ab</b> cd\n<b>e</b> f\n</code>");
        assert!(close(w, widest), "{style:?}: {w} for {widest}");
    }
}

/// Beside a float each row is a line of its own.
#[test]
fn preserved_rows_beside_a_float_start_at_its_edge() {
    let layout = lay_out(
        "<pre id=\"p\"><i style=\"float: left; width: 80px; height: 30px\"></i>\
         <b>ab</b> cd\n<b>e</b> f\ngg\nhh\n</pre>",
        "pre { margin: 0; padding: 0; font-size: 16px; white-space: pre; width: 200px; }",
    );
    let p = rects(&layout, "p")[0];
    assert!(close(p.height, LINE * 4.0), "{p:?}");
    let rows = rows_from(&layout, p.y);
    let starts: Vec<(&str, f32)> = rows.iter().map(|(t, x, _)| (t.as_str(), x - p.x)).collect();
    assert_eq!((starts[0], starts[2]), (("ab", 80.0), ("e", 80.0)));
    assert_eq!(starts[4], ("gg\nhh", 0.0));
}

/// The spaces at the ends of a line collapse away before a box is shrunk to
/// its content (CSS Text 3 §4.1.2), whatever shrinks it.
#[test]
fn a_box_shrunk_to_its_content_leaves_out_the_spaces_at_its_lines_ends() {
    let contents = [
        (" foo bar ", "foo bar"),
        ("\n <u>foo</u> <b> bar </b>\n ", "<u>foo</u> <b>bar</b>"),
        ("foo <b> bar </b> baz", "foo <b>bar </b>baz"),
        (" foo <br> longer <br> ", "foo<br>longer<br>"),
        (" <s> foo bar </s> ", "<s>foo bar</s>"),
        (" <i> foo </i> <i> bar </i> ", "<i>foo</i> <i>bar</i>"),
        (" <img> ", "<img>"),
    ];
    let boxes = [
        "<div id=t style=\"position: absolute\">@</div>",
        "<div id=t style=\"float: left\">@</div>",
        "<p>a<span id=t style=\"display: inline-block\">@</span></p>",
        "<p>a<span id=t style=\"display: inline-block; white-space: nowrap\">@</span></p>",
        "<div id=t style=\"width: fit-content\">@</div>",
        "<div style=\"display: flex\"><div id=t>@</div></div>",
        "<div style=\"display: flex\"><span id=t>@</span></div>",
        "<p>a<span style=\"display: inline-flex\"><span id=t>@</span></span></p>",
        "<div style=\"display: grid; grid-template-columns: auto 1fr\"><div id=t>@</div><p>x</p></div>",
        "<table><tr><td id=t>@</td><td>x</td></tr></table>",
    ];
    let css = "s { white-space: nowrap; } i { display: inline-block; } \
               img { width: 50px; height: 20px; }";
    for around in boxes {
        for (spaced, bare) in contents {
            let [spaced_box, bare_box] = [spaced, bare].map(|content| {
                let layout = lay_out(&around.replace('@', content), css);
                rects(&layout, "t")[0]
            });
            assert!(
                close(spaced_box.width, bare_box.width) && spaced_box.height == bare_box.height,
                "{around} {spaced:?}: {spaced_box:?} for {bare_box:?}"
            );
        }
    }
}

/// A flex or grid container's text is an item, with a line to itself.
#[test]
fn a_text_right_in_a_flex_or_grid_box_starts_and_ends_with_its_letters() {
    for display in ["flex", "inline-flex", "grid", "inline-grid"] {
        let lay = |text: &str| {
            let layout = lay_out(
                &format!("<p>a</p><div><div id=t>{text}<b>x</b></div></div>"),
                &format!(
                    "#t {{ display: {display}; grid-template-columns: auto auto; justify-content: start; }}"
                ),
            );
            texts(&layout)
        };
        let (spaced, bare) = (lay("\n foo bar "), lay("foo bar"));
        assert_eq!(spaced[1].0, "foo bar", "{display}");
        assert_eq!(spaced, bare, "{display}");
    }
    // Preserved spaces stay.
    let layout = lay_out("<pre id=t> foo </pre>", "#t { display: flex; }");
    assert_eq!(texts(&layout)[0].0, " foo ");
}

#[test]
fn text_that_does_not_wrap_fits_its_line_without_the_space_it_ends_with() {
    let width = |text: &str| {
        let layout = lay_out(&format!("<s id=t>{text}</s>"), "s { white-space: nowrap; }");
        rects(&layout, "t")[0].width
    };
    let layout = lay_out(
        "<div id=d><s>foo </s><s id=t>bar </s></div>",
        &format!(
            "s {{ white-space: nowrap; }} #d {{ width: {}px; text-align: right; }}",
            width("foo&nbsp;") + width("bar") + 0.1
        ),
    );
    let (d, t) = (rects(&layout, "d")[0], rects(&layout, "t")[0]);
    assert_eq!(d.height, LINE, "{d:?}");
    // …which hangs: the line ends with its last letter.
    assert!(
        right(t) <= right(d) + 0.01 && right(t) > right(d) - 0.2,
        "{t:?} in {d:?}"
    );
}

/// `max-width: 80%` is of the container, once: the box was laid out at 80% of
/// that again, its word broken there, and what follows was placed for one row.
#[test]
fn a_percentage_limit_on_a_width_counts_once() {
    let long = "one two three four five six seven eight nine ten eleven twelve";
    for (outer, item, text, width) in [
        ("display: flex", "max-width: 80%", "Documentation", None),
        ("display: flex", "max-width: 90%", " Settings ", None),
        (
            "display: flex",
            "max-width: 75%; padding: 0 12px",
            "Welcome",
            None,
        ),
        (
            "display: grid",
            "max-width: 80%",
            "Documentation",
            Some(384.0),
        ),
        ("display: flex", "max-width: 50%", long, Some(240.0)),
        (
            "display: flex",
            "width: 300px; max-width: 50%",
            long,
            Some(240.0),
        ),
        ("display: flex", "min-width: 50%", "Hi", Some(240.0)),
        ("display: block", "max-width: 80%", long, Some(384.0)),
        (
            "display: block",
            "max-width: 80%; margin: 0 auto",
            long,
            Some(384.0),
        ),
    ] {
        let html = format!(
            "<div style=\"width: 480px; {outer}\"><div id=t style=\"{item}\">{text}</div></div><p id=n>next</p>"
        );
        let layout = lay_out(&html, "p { margin: 0; }");
        let (t, n) = (rects(&layout, "t")[0], rects(&layout, "n")[0]);
        let rows = painted_rows(&layout, "t") as f32;
        assert!(close(n.y, rows * LINE), "{html}: {rows} rows, {n:?}");
        match width {
            Some(width) => assert!(close(t.width, width), "{html}: {t:?}"),
            None => assert_eq!(rows, 1.0, "{html}: {t:?}"),
        }
    }
    for display in ["block", "inline-block"] {
        let html = format!(
            "<div style=\"width: 480px\"><img id=t width=300 height=30 style=\"display: {display}; max-width: 50%\"></div>"
        );
        let layout = lay_out(&html, "");
        assert!(close(rects(&layout, "t")[0].width, 240.0), "{html}");
    }
}

/// What an item adds to a flex row that shrinks to fit is no more than its
/// `max-width`, and it is no narrower than `width: max-content` makes it.
#[test]
fn an_item_adds_its_limited_width_to_its_row() {
    let long = "one two three four five six seven eight nine ten eleven twelve";
    for (outer, item, x) in [
        ("align-items: center", "max-width: 200px", 100.0),
        (
            "align-items: flex-end",
            "max-width: 184px; padding: 0 8px",
            200.0,
        ),
        ("align-items: flex-start", "max-width: 200px", 0.0),
    ] {
        let html = format!(
            "<div style=\"width: 400px; display: flex; flex-direction: column; {outer}\"><div id=t style=\"display: flex\"><p style=\"margin: 0; {item}\">{long}</p></div></div>"
        );
        let t = rects(&lay_out(&html, ""), "t")[0];
        assert!(close(t.x, x) && close(t.width, 200.0), "{html}: {t:?}");
    }
    for item in [
        "Order number <b>1234</b>",
        "<b>Order number</b> <i>Buy</i>",
        "Total <!-- -->3<!-- --> items",
    ] {
        let lay = |item: String| {
            let html = format!(
                "<div style=\"display: flex; width: 300px\"><p id=t style=\"margin: 0; width: max-content\">{item}</p><p id=u>{long}</p></div>"
            );
            let layout = lay_out(&html, "p { margin: 0; }");
            (rects(&layout, "t")[0], rects(&layout, "u")[0])
        };
        let (spaced, bare) = (lay(format!(" {item} ")), lay(item.to_string()));
        assert_eq!(spaced, bare, "{item}");
        assert!(close(spaced.1.x, right(spaced.0)), "{item}: {spaced:?}");
        assert_eq!(spaced.0.height, LINE, "{item}: {spaced:?}");
    }
}

/// An `auto` margin beside a `max-width` took what was left of the 1e6 the box
/// was measured in, and rounded its width to less than its text.
#[test]
fn an_auto_margin_leaves_a_limited_box_as_wide_as_its_text() {
    for (index, text) in [
        "12:30 PM",
        "Save changes",
        "Sign up now",
        "Contact us now",
        "About us",
        "Log in",
        "New post by Kim",
        "3 of 12 results",
        "Order number 1234",
        "Terms of use",
        "See all",
        "More about this",
    ]
    .into_iter()
    .enumerate()
    {
        for item in [
            "max-width: 300px; margin-left: auto",
            "max-width: 600px; margin: 0 auto",
            "display: flex; max-width: 1200px; margin: 0 auto",
            "width: fit-content; margin: 0 auto",
        ] {
            // Each at another width of what is beside it.
            let html = format!(
                "<div style=\"display: flex; width: 1280px\"><b style=\"width: {index}px\"></b> <div id=t style=\"{item}\"> {text} </div></div>"
            );
            assert_eq!(painted_rows(&lay_out(&html, ""), "t"), 1, "{html}");
        }
    }
}

/// A box shrunk to its content leaves a percentage in it out: what is narrower
/// for it, or moved in, has its word stick out by that much.
#[test]
fn a_percentage_in_a_shrunk_box_breaks_no_word() {
    for word in ["Settings", "99+", "Documentation", "Menu"] {
        for style in [
            "width: 90%",
            "width: 80%",
            "max-width: 95%",
            "max-width: 80%",
            "padding: 0 2%",
            "margin: 0 1%",
        ] {
            let item = format!("<p id=t style=\"margin: 0; {style}\"> {word} </p>");
            for html in [
                format!("<div style=\"display: flex\"> <div> {item} </div> <b>x</b> </div>"),
                format!(
                    "<div style=\"display: grid; grid-template-columns: auto auto 1fr\"> <div> {item} </div> <b>x</b> </div>"
                ),
                format!("<table><tr><td> {item} </td><td> x </td></tr></table>"),
            ] {
                for before in ["", "<i style=\"position: absolute\">z</i>"] {
                    let html = format!("{before}{html}");
                    assert_eq!(painted_rows(&lay_out(&html, ""), "t"), 1, "{html}");
                }
            }
        }
    }
}

/// An absolute box is no narrower than its longest word, however little its
/// container leaves it (CSS 2.1 §10.3.7).
#[test]
fn an_absolute_box_holds_its_longest_word() {
    let css = "ul { margin: 0; padding: 0; } .r { position: relative; } .a { position: absolute; top: 100%; }";
    for html in [
        "<div style=\"display: flex\"><p class=r style=\"padding: 8px\"><img width=20 height=20><b id=t class=a style=\"right: -4px; padding: 2px 6px\"> 99+ </b></p></div>",
        "<div><p class=r style=\"display: inline-block\"><img width=20 height=20><b id=t class=a style=\"right: 0\"> New </b></p></div>",
        "<ul style=\"display: flex\"><li class=r style=\"padding: 0 16px\"><a>Products</a><p id=t class=a style=\"left: 0; padding: 8px 16px\"> Analytics </p></li></ul>",
        "<ul style=\"display: flex\"><li class=r><a>Shop</a><p id=t class=a style=\"left: 0\"> Shoes </p></li></ul>",
        "<ul><li class=r style=\"float: left\"><a>Shop</a><p id=t class=a style=\"left: 0\"> Shoes </p></li></ul>",
    ] {
        for before in ["", "<i style=\"position: absolute\">z</i>"] {
            let layout = lay_out(&format!("{before}{html}"), css);
            let (t, text) = (rects(&layout, "t")[0], texts_of(&layout, "t"));
            assert_eq!(painted_rows(&layout, "t"), 1, "{html}: {text:?}");
            assert!(text[0].1.width <= t.width + 0.01, "{html}: {t:?} {text:?}");
        }
    }
    // Unless it says how wide it may be.
    let html = "<p class=r>a<b id=t class=a style=\"max-width: 40px\">Internationalization</b></p>";
    assert_eq!(rects(&lay_out(html, css), "t")[0].width, 40.0);
}

/// A grid whose items fill it is as wide as what is in them, not as the room
/// it was measured in: the column beside it keeps its lines.
#[test]
fn a_grid_of_inlines_leaves_the_column_beside_it_its_room() {
    for columns in ["none", "auto 1fr", "1fr 1fr", "1fr"] {
        let layout = lay_out(
            "<div style=\"display: flex\"><div id=t style=\"display: flex; flex-direction: column\"><b>Order number 1234</b><i>Shipped on Monday</i></div><div id=u><i>1</i><i>Paid</i></div></div>",
            &format!("#u {{ display: grid; grid-template-columns: {columns}; }}"),
        );
        let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
        assert_eq!(t.height, 2.0 * LINE, "{columns}: {t:?}");
        assert!(u.width > 20.0 && u.width < 100.0, "{columns}: {u:?}");
    }
}

/// The height an element around such a box is measured at counted its text
/// at the box's width with the spaces: two rows.
#[test]
fn an_inline_around_a_shrunk_box_is_one_line_tall() {
    let layout = lay_out(
        "<p><sup id=t><span style=\"display: inline-block\"> foo bar </span></sup></p>",
        "sup { font-size: 16px; }",
    );
    assert_eq!(rects(&layout, "t")[0].height, LINE);
}

/// How many rows the texts under the element with `id` are painted on: a box
/// narrower than its text has more of them than layout has lines.
fn painted_rows(layout: &LayoutBox, id: &str) -> u32 {
    fn rows(b: &LayoutBox) -> u32 {
        let own = match &b.box_type {
            BoxType::BlockNode(node) => match &node.node_type {
                mb_dom::dom::NodeType::Text(raw) if !raw.trim().is_empty() => {
                    let wraps = !matches!(node.value("white-space"),
                        Some(css::Value::Keyword(keyword)) if keyword == "nowrap");
                    let width = wraps.then_some(b.dimensions.content.width);
                    let text = layout::collapsed_text(node, raw);
                    render::measure_text_wrap_with_family(&text, 16.0, width, None, 400).1
                }
                _ => 0,
            },
            _ => 0,
        };
        own + b.children.iter().map(rows).sum::<u32>()
    }
    let mut found = Vec::new();
    boxes(layout, id, &mut found);
    found.into_iter().map(rows).sum()
}

/// `content` in a box of `style` shrunk to it, and in one with all the room
/// it wants: the box, and the rows its texts are painted on.
fn shrunk_and_wide(style: &str, content: &str) -> ((Rect, u32), (Rect, u32)) {
    let layout = lay_out(
        &format!(
            "<div id=t style=\"{style}\">{content}</div>\
             <div id=w style=\"display: flow-root; width: 700px; clear: both\">{content}</div>"
        ),
        ".n { white-space: nowrap; } .f { float: left; } .r { float: right; } \
         .i { display: inline-block; } \
         .a { position: absolute; } .p { padding: 0 3px; } .h { width: 50%; } \
         .m { margin: 0 -4px 0 -3px; } \
         .x { display: inline-flex; gap: 5.3px; text-indent: 0; } sup { font-size: 16px; } img { width: 30px; height: 10px; }",
    );
    let of = |id| (rects(&layout, id)[0], painted_rows(&layout, id));
    (of("t"), of("w"))
}

#[test]
fn a_box_shrunk_to_its_content_has_room_for_all_of_it() {
    for content in [
        // A second space that collapses away after `nowrap` text.
        "<a class=n><b>N</b> <u>menu </u> </a>",
        // An inline laid out as one box keeps its spaces, a `<br>` in it
        // or not; what follows is beside it.
        "<u> foo bar <br> subtitle here <u class=a>z</u></u>",
        "x <sup> y <br> z </sup>tail",
        // A float takes the place of a space before it, in the same element
        // or not.
        "notice <a><u class=r>more</u></a>",
        // Its negative margins take none from the text.
        "<u class=f style=\"width: 50px; margin-right: -100px\">a</u>hello world",
        // A percentage is no size of an inline.
        "<u class=h> foo bar </u>",
        "x <u style=\"height: 100%\"> foo bar </u>",
        // Nor is a length of one with lines of its own.
        "<u style=\"width: 30px\">one<br>much longer line</u>",
        // Negative margins make the box narrower, not what is in it.
        " <u class=i style=\"margin-right: -4px\">Read more</u> ",
        " <u class=i style=\"margin-left: -4px\">Read more</u> ",
        " <sup style=\"margin-left: -4px\">Read more</sup> ",
        "x <u style=\"margin-right: -4px\">Read <b>more</b> </u> ",
        "x <u style=\"margin-right: -4px\"><u class=i>more</u></u> ",
        // Edges after a `<br>` are of its line.
        "<b style=\"margin-right: -4px\">Hi<br></b> Read more ",
        "<br><u class=p>foo</u> x ",
        "<br><u class=p><br></u>foo x",
        "foo<br><u class=p></u> <u class=p>Read more</u> ",
        // The width sums to another last bit than the line does.
        "<sup>메뉴</sup>메뉴 ",
    ] {
        for style in [
            "position: absolute",
            "float: left",
            "white-space: nowrap; float: left",
        ] {
            let ((shrunk, rows), (wide, wide_rows)) = shrunk_and_wide(style, content);
            assert!(
                close(shrunk.height, wide.height),
                "{style} {content}: {shrunk:?}"
            );
            assert_eq!(rows, wide_rows, "{style} {content}: {shrunk:?}");
            let flex = lay_out(
                &format!("<div style=\"display: flex\"><div id=t>{content}</div></div>"),
                ".n { white-space: nowrap; } .f { float: left; } .r { float: right; } \
                 .i { display: inline-block; } .p { padding: 0 3px; } .a { position: absolute; } .h { width: 50%; } sup { font-size: 16px; }",
            );
            assert!(close(rects(&flex, "t")[0].height, wide.height), "{content}");
            assert_eq!(painted_rows(&flex, "t"), wide_rows, "{content}");
        }
    }
}

/// An indent takes room on the first line. A negative one gives none back
/// (Chrome's box is narrower by it): the boxes on the line and the lines
/// below it have the container's width.
#[test]
fn a_box_shrunk_to_its_content_counts_its_text_indent() {
    let ((bare, _), _) = shrunk_and_wide("position: absolute", "menu one");
    for indent in [5.0_f32, -10.0, -999.0] {
        for text in [
            "menu one",
            " menu one ",
            "<u>menu</u> one",
            "<sup>menu one</sup>",
            "<u class=i>menu one</u>",
            "<a><b class=a></b>menu one</a>",
        ] {
            let style = format!("position: absolute; text-indent: {indent}px");
            // An inline-block takes its own first line's indent too.
            let own = if text.contains("class=i") {
                indent.max(0.0)
            } else {
                0.0
            };
            let ((shrunk, rows), (_, wide_rows)) = shrunk_and_wide(&style, text);
            let width = bare.width + indent.max(0.0) + own;
            assert!(close(shrunk.width, width), "{style} {text:?}: {shrunk:?}");
            assert_eq!(shrunk.height, LINE, "{style} {text:?}");
            assert_eq!(rows, wide_rows, "{style} {text:?}");
        }
    }
    // Past a box with nothing in it the first line is still to come.
    let after_empty = lay_out(
        "<div style=\"float: left\"><div id=t style=\"text-indent: 5px\"><div></div> Menu </div></div>",
        "",
    );
    assert_eq!(painted_rows(&after_empty, "t"), 1);
    assert_eq!(rects(&after_empty, "t")[0].height, LINE);
    let width = |html: &str| {
        let css = ".a { position: absolute; } .f { float: left; } img { height: 10px; }";
        rects(&lay_out(html, css), "t")[0].width
    };
    let button = width("<button id=t>OK go</button>");
    assert_eq!(
        width("<p style=\"text-indent: -20px\"><button id=t>OK go</button> x</p>"),
        button
    );
    // What isn't text has the container for its room, not the longer line.
    let layout = lay_out(
        "<div style=\"text-indent: -999px\"><img id=t style=\"width: 50%\"></div>",
        "",
    );
    assert_eq!(rects(&layout, "t")[0].width, 400.0);
    assert_eq!(
        width(
            "<p style=\"text-indent: -999px\"><a><b class=a>z</b>\
             <img id=t style=\"width: 100%\"></a></p>"
        ),
        800.0
    );
}

/// The room of a box with negative margins has them once, and one in it asks
/// for no less than its content.
#[test]
fn negative_margins_leave_a_box_as_wide_as_its_room() {
    let of = |html: &str| {
        let layout = lay_out(
            html,
            ".f { float: left; } .i { display: inline-block; } .a { position: absolute; } \
             p { width: 300px; margin: 0; } sup { font-size: 16px; }",
        );
        (rects(&layout, "t")[0], painted_rows(&layout, "t"))
    };
    let long = "The quick brown fox jumps over the lazy dog and runs away from here";
    for style in ["float: left", "width: fit-content"] {
        let html = format!(
            "<p><b id=t style=\"display: block; {style}; margin-right: -50px\">{long}</b></p>"
        );
        assert_eq!(of(&html).0.width, 350.0, "{style}");
    }
    for html in [
        // Two boxes shrunk one around the other.
        "<div class=f><div class=f id=t> <sup style=\"margin-right: -4px\">menu</sup> </div></div>",
        "<div class=f style=\"text-indent: -9px\"><div class=f id=t> <a><i class=a></i>menu one</a> </div></div>",
        "<div class=f id=t> <a style=\"margin-left: -4px\"><span class=i>Menu</span></a> </div>",
        "<div class=f id=t> <a style=\"margin-right: -4px\">Read more<i></i></a> </div>",
        "<div class=f id=t> <a>Read more</a><b style=\"margin-left: -4px\"></b> </div>",
        "<span id=t style=\"display: inline-flex\"><b style=\"margin-left: -4px\"> Read more </b></span>",
        "<div class=f id=t style=\"display: flex\"><b style=\"margin-right: -4px\"> Read more </b></div>",
        "<span id=t style=\"display: inline-grid\"><b style=\"margin-left: -4px\"> Read more </b></span>",
    ] {
        let (rect, rows) = of(html);
        assert_eq!((rect.height, rows), (LINE, 1), "{html}: {rect:?}");
    }
    let (rect, _) = of(
        "<div class=f id=t> <a style=\"margin-right: -4px\">Cart <span class=f>3</span></a> </div>",
    );
    assert_eq!(rect.height, LINE, "{rect:?}");
}

/// What follows a text that never wraps, or a float in an inline laid out as
/// one box, starts where it ends.
#[test]
fn what_follows_never_covers_what_is_before_it() {
    let css = ".f { float: left; } .a { position: absolute; } .n { white-space: nowrap; } p { margin: 0; }";
    for (html, ends) in [
        (
            "<p class=\"n f\" style=\"text-indent: -2em\"><u id=s>foo bar baz </u><b id=t>x</b></p>",
            0.0,
        ),
        (
            "<p class=\"n f\"><u id=s>foo bar baz </u><b id=t style=\"margin-left: -20px\">x</b></p>",
            -20.0,
        ),
        (
            "<p class=n style=\"width: 40px\"><u id=s>foo bar baz </u><b id=t>x</b></p>",
            0.0,
        ),
        (
            "<p><a><i class=a></i><span class=f id=s> foo bar </span></a><u id=t>text</u></p>",
            0.0,
        ),
    ] {
        let layout = lay_out(html, css);
        let (s, t) = (rects(&layout, "s")[0], rects(&layout, "t")[0]);
        assert!(close(right(s) + ends, t.x), "{html}: {s:?} {t:?}");
    }
}

/// The measure and the line boxes agree on any mix: nothing goes to a line
/// more than it would with room to spare.
#[test]
fn random_content_takes_no_line_more_in_a_box_shrunk_to_it() {
    struct Random(u64);
    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }
    fn content(random: &mut Random, depth: usize) -> String {
        let mut out = String::new();
        for _ in 0..1 + random.below(4) {
            match random.below(if depth > 2 { 6 } else { 15 }) {
                0..=2 => out += " ",
                3 | 4 => out += ["foo", "ab c", "메뉴", " x "][random.below(4)],
                5 => out += "<img>",
                kind => {
                    let class = ["", "n", "p", "f", "r", "i", "h", "m", "x"][kind - 6];
                    let tag = if random.below(8) == 0 { "sup" } else { "u" };
                    let inside = content(random, depth + 1);
                    out += &format!("<{tag} class=\"{class}\">{inside}</{tag}>");
                }
            }
        }
        out
    }
    let mut random = Random(88_172_645_463_325_252);
    for index in 0..800 {
        let content = content(&mut random, 0);
        let style = [
            "position: absolute",
            "float: left",
            "text-indent: 7px; float: left",
            "text-indent: -5px; float: left",
        ][index % 4];
        let ((shrunk, rows), (wide, wide_rows)) = shrunk_and_wide(style, &content);
        if shrunk.width > wide.width {
            continue; // Neither has room for a line of it.
        }
        assert!(
            shrunk.height <= wide.height + 0.5 && rows <= wide_rows,
            "{style} {content}: {shrunk:?} on {rows} rows for {wide:?} on {wide_rows}"
        );
    }
}

/// A flex or grid container whose items are all inline is still no line of
/// text: its gaps count, the white space between its items doesn't.
#[test]
fn a_flex_box_in_a_flex_box_is_as_wide_as_its_items_and_gaps() {
    let width = |outer: &str, style: &str, content: &str| {
        let layout = lay_out(
            &format!(
                "<div style=\"display: {outer}\"><div id=t style=\"{style}\">{content}</div><b>z</b></div>"
            ),
            "img { width: 24px; height: 10px; }",
        );
        let row = rects(&layout, "t")[0];
        assert_eq!(
            painted_rows(&layout, "t"),
            content.matches("</u>").count() as u32
        );
        (row.width, row.height)
    };
    let (home, _) = width("flex", "display: flex", "<u>Home</u>");
    let (about, _) = width("flex", "display: flex", "<u>About</u>");
    for outer in [
        "flex",
        "inline-flex",
        "grid; grid-template-columns: auto 1fr",
    ] {
        for between in ["", "\n  "] {
            let two = format!("<u>Home</u>{between}<u>About</u>");
            for (style, content, wants) in [
                ("display: flex; gap: 8px", two.clone(), home + 8.0 + about),
                (
                    "display: inline-flex; gap: 8px",
                    two.clone(),
                    home + 8.0 + about,
                ),
                ("display: flex", two.clone(), home + about),
                (
                    "display: flex; flex-direction: column",
                    two.clone(),
                    about.max(home),
                ),
                (
                    "display: flex; gap: 8px",
                    format!("<img>{between}<u>About</u>"),
                    24.0 + 8.0 + about,
                ),
                (
                    "display: flex",
                    format!("<u style=\"min-width: 100px\">Home</u>{between}<u>About</u>"),
                    100.0 + about,
                ),
            ] {
                let (width, height) = width(outer, style, &content);
                assert!(
                    (width - wants).abs() < 0.03,
                    "{outer} {style} {content}: {width}, not {wants}"
                );
                let lines = if style.contains("column") { 2.0 } else { 1.0 };
                assert_eq!(height, lines * LINE, "{outer} {style} {content}");
            }
        }
    }
}

/// Widths that sum to a little less than the text's leave it on its line,
/// in what layout counts and what paint draws.
#[test]
fn a_text_in_a_flex_box_stays_on_one_line_at_any_size() {
    for size in 0..40 {
        for gap in 0..8 {
            let style = format!(
                "display: inline-flex; gap: {}px; font-size: {}px",
                4.0 + gap as f32 * 0.7,
                12.0 + size as f32 * 0.35,
            );
            for content in [
                "<i></i> Menu ",
                "<i></i> 고객센터 <u>더 보기</u>",
                "<i></i><sup> Menu</sup>",
            ] {
                let layout = lay_out(
                    &format!("<a id=t style=\"{style}\">{content}</a>"),
                    "i { display: inline-block; width: 16px; height: 16px; } sup { font-size: 1em; }",
                );
                let mut texts = Vec::new();
                boxes(&layout, "t", &mut texts);
                assert_rows(texts[0], &format!("{style} {content}"));
            }
        }
    }
}

/// Every text in `b` is painted on one row.
fn assert_rows(b: &LayoutBox, what: &str) {
    if let BoxType::BlockNode(node) = &b.box_type
        && let mb_dom::dom::NodeType::Text(raw) = &node.node_type
    {
        let Some(css::Value::Length(size, _)) = node.value("font-size") else {
            panic!("{what}: no font size");
        };
        let text = layout::collapsed_text(node, raw);
        let width = Some(b.dimensions.content.width);
        let rows = render::measure_text_wrap_with_family(&text, *size, width, None, 400).1;
        assert_eq!(rows, 1, "{what}: {text:?} in {width:?}");
    }
    for child in &b.children {
        assert_rows(child, what);
    }
}

/// An inline laid out as one box keeps the space it starts with, so its
/// lines are counted with it.
#[test]
fn an_inline_in_one_box_is_as_tall_as_the_rows_painted() {
    for width in (100..300).step_by(3) {
        let layout = lay_out(
            &format!(
                "<div id=t style=\"width: {width}px\"><a><b style=\"position: absolute\"></b> The \
                 quick brown fox jumps over the lazy dog and runs away from here to there</a></div>"
            ),
            "",
        );
        let rows = painted_rows(&layout, "t");
        let height = rects(&layout, "t")[0].height;
        assert!(
            close(height, rows as f32 * LINE),
            "{width}: {height} for {rows} rows"
        );
    }
}

/// The texts of the element with `id` with their boxes, the ones that are
/// only white space left out.
fn texts_of(layout: &LayoutBox, id: &str) -> Vec<(String, Rect)> {
    let mut found = Vec::new();
    boxes(layout, id, &mut found);
    let mut texts = Vec::new();
    for b in found {
        text_boxes(b, &mut texts);
    }
    texts
}

/// Text nodes side by side in a flex or grid container are one run of text:
/// only its ends lose their spaces. React writes a comment between them.
#[test]
fn texts_side_by_side_in_a_flex_box_keep_the_spaces_between_them() {
    for style in [
        "display: flex",
        "display: inline-flex",
        "float: left; display: flex",
    ] {
        for (content, wants) in [
            ("Total <!-- -->3<!-- --> items", "Total 3 items"),
            (" Total<!-- --> <!-- -->3 <!-- --> items ", "Total 3 items"),
            ("foo <i style=\"display: none\"></i> bar", "foo bar"),
            ("foo<!-- -->bar", "foobar"),
            ("a <!-- -->b<b> c </b> d <!-- -->e", "a bcd e"),
        ] {
            let layout = lay_out(&format!("<div id=t style=\"{style}\">{content}</div>"), "");
            let texts = texts_of(&layout, "t");
            let shown: String = texts.iter().map(|(text, _)| text.as_str()).collect();
            assert_eq!(shown.replace(" c ", "c"), wants, "{style} {content}");
            for pair in texts.windows(2) {
                assert!(
                    close(right(pair[0].1), pair[1].1.x),
                    "{style} {content}: {texts:?}"
                );
            }
        }
        let grid = lay_out(
            "<div id=t style=\"display: grid\"> foo <b>bar</b> baz </div>",
            "",
        );
        let shown: Vec<_> = texts_of(&grid, "t")
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert_eq!(shown, ["foo", "bar", "baz"]);
    }
}

/// The measure counts a percentage padding or margin of a flex item for
/// nothing: its text has room for itself all the same.
#[test]
fn percentage_edges_of_a_flex_item_take_no_room_from_its_text() {
    let ((text, _), _) = shrunk_and_wide("position: absolute", "About us");
    for (edges, left) in [
        ("padding: 0 1%", 0.0),
        ("margin: 0 1%", 8.0),
        ("padding: 0 1%; margin: 0 2%", 16.0),
    ] {
        for content in [" About us ", "About us", "<a> About us </a>"] {
            for container in ["flex", "grid; grid-template-columns: auto auto 1fr"] {
                let layout = lay_out(
                    &format!(
                        "<div id=o style=\"display: {container}\"> <div id=t style=\"{edges}\">{content}</div> <b>z</b></div>"
                    ),
                    "",
                );
                let t = rects(&layout, "t")[0];
                let what = format!("{container} {edges} {content}: {t:?}");
                assert!((t.width - text.width).abs() < 0.02, "{what}");
                assert_eq!(t.height, LINE, "{what}");
                assert!(
                    container != "flex" || (t.x - left).abs() < 2.0,
                    "beside its margin: {what}"
                );
                assert_eq!(rects(&layout, "o")[0].height, LINE, "{what}");
            }
        }
    }
    // An item that fills its container starts at its margin, one with a
    // width from its content keeps that.
    for (html, x, width) in [
        (
            "<div style=\"display: flex; flex-direction: column\"><p id=t style=\"margin: 0 10%\">Hi</p></div>",
            80.0,
            640.0,
        ),
        (
            "<div style=\"display: flex\"><p id=t style=\"margin: 0 0 0 20%; flex: 1\">Hi</p></div>",
            160.0,
            640.0,
        ),
        (
            "<div style=\"display: grid\"><p id=t style=\"margin: 0 10%\">Hi</p></div>",
            80.0,
            640.0,
        ),
    ] {
        let t = rects(&lay_out(html, ""), "t")[0];
        assert!(close(t.x, x) && close(t.width, width), "{html}: {t:?}");
    }
    for html in [
        "<div style=\"display: flex; flex-direction: column\"><p id=t style=\"padding: 0 5%; width: fit-content\">Tag</p></div>",
        "<div style=\"display: grid\"><p id=t style=\"padding: 0 5%; width: max-content\">Tag</p></div>",
    ] {
        let ((tag, _), _) = shrunk_and_wide("position: absolute", "Tag");
        let t = rects(&lay_out(html, ""), "t")[0];
        assert!(t.width < tag.width * 1.2, "{html}: {t:?}");
    }
    // In a box that shrinks to it a percentage is of the width it finds
    // (CSS Sizing 3 §5.2.1): a word sticks out rather than break inside.
    for html in [
        "<ul><li class=f id=t><a style=\"display: block; padding: 0 5%\"> Menu </a></li></ul>",
        "<button id=t><span style=\"padding: 0 5%\"> Menu </span></button>",
        "<a id=t style=\"display: inline-block; text-indent: 5%\"> Menu </a>",
        "<div class=f id=t><p style=\"max-width: 95%\"> Menu </p></div>",
        "<ul><li class=f id=t><a class=f style=\"padding: 0 5%\"> Menu </a></li></ul>",
        "<div id=t style=\"position: absolute\"> <a style=\"padding: 0 5%\"> Menu </a> </div>",
        "<div id=t style=\"position: absolute\"> <p style=\"padding: 0 5%\"> Menu </p> </div>",
        "<div id=t style=\"width: fit-content\"> <p style=\"padding: 0 2%\"> Contact </p> </div>",
        "<div class=f id=t> <div style=\"display: flex; padding: 0 5%\"> Contact </div> </div>",
        "<div class=f id=t> <div style=\"display: grid; padding: 0 5%\"> Contact </div> </div>",
    ] {
        let layout = lay_out(html, ".f { float: left; } p { margin: 0; }");
        assert_eq!(texts_of(&layout, "t").len(), 1, "{html}");
        assert_eq!(painted_rows(&layout, "t"), 1, "{html}");
    }
}

/// A flex or grid item doesn't shrink below its longest word (css-flexbox
/// §4.5), unless its words may break or what overflows it is clipped.
#[test]
fn a_flex_item_does_not_shrink_below_its_longest_word() {
    let rest = "<i id=i>some more text that is much longer than the box it is in</i>";
    for display in ["flex", "grid; grid-template-columns: auto auto"] {
        for (label, word) in [
            (" Label: ", "Label:"),
            ("<b> Label: </b>", "<b>Label:</b>"),
            (
                "<b><a class=p>Label:</a> it</b>",
                "<a class=p><b>Label:</b></a>",
            ),
        ] {
            let css = ".p { padding: 0 3px; }";
            let ((word, _), _) = shrunk_and_wide("position: absolute", word);
            let html =
                format!("<div style=\"display: {display}; width: 300px\">{label}{rest}</div>");
            let layout = lay_out(&html, css);
            let second = rects(&layout, "i")[0].x;
            assert!(second + 0.01 >= word.width, "{display} {label}: {second}");
        }
    }
    // Whatever its words are in: another flex box, a float, a box of its own,
    // an inline laid out as one, a text that doesn't wrap.
    let long = "<p>A rather long product title that wraps on and on</p>";
    for item in [
        "<a id=t style=\"display: inline-flex; padding: 4px 8px\"> Buy </a>",
        "<div><a id=t style=\"float: left; padding: 4px 8px\"> Buy </a></div>",
        "<div> <a id=t style=\"display: inline-block; padding: 4px 8px\"> Buy </a> </div>",
        "<div id=t><div style=\"display: flex; gap: 6px\"><b>Buy</b><b>it</b></div></div>",
        "<span id=t> <a style=\"position: relative\"> <i class=a></i> Buy </a> </span>",
        "<b id=t style=\"white-space: nowrap\"> Buy it now </b>",
        "<b id=t style=\"overflow-wrap: break-word\"> Label: </b>",
        "<img id=t style=\"width: 48px; height: 10px\">",
    ] {
        for outer in ["width: 300px", "float: left; width: 180px"] {
            let css = "p { margin: 0; } .a { position: absolute; }";
            let lay = |items: String| {
                let html = format!(
                    "<div style=\"{outer}\"><div style=\"display: flex; align-items: flex-start\">{items}</div></div>"
                );
                rects(&lay_out(&html, css), "t")[0]
            };
            let (alone, squeezed) = (lay(item.to_string()), lay(format!("{item} {long}")));
            let what = format!("{outer} {item}: {alone:?} {squeezed:?}");
            assert!(squeezed.width + 0.01 >= alone.width, "{what}");
            assert!(
                close(squeezed.height, alone.height) || item.starts_with("<img"),
                "{what}"
            );
        }
    }
    // A `pre` text is one unbreakable line, its indentation part of it.
    for display in ["flex", "grid; grid-template-columns: auto 1fr"] {
        let html = format!(
            "<div style=\"display: {display}; width: 300px; white-space: pre\">        return config.releaseDate;<b id=u style=\"flex: 1\"> // set in the settings page</b></div>"
        );
        for layout in both_ways(&html, "") {
            let end = right(texts(&layout)[0].1);
            let next = rects(&layout, "u")[0].x;
            assert!(
                next + 0.01 >= end && next > 180.0,
                "{display}: {end} {next}"
            );
        }
    }
    // Nor does a text that doesn't wrap break where words may.
    for breaks in ["word-break: break-all", "overflow-wrap: anywhere"] {
        let html = format!(
            "<div style=\"display: flex; width: 300px; {breaks}\"><b style=\"display: inline-flex; white-space: nowrap\">Free delivery</b><p id=u style=\"margin: 0\">The quick brown fox jumps over the lazy dog</p><i style=\"white-space: nowrap\">1,234,000 won</i></div>"
        );
        for layout in both_ways(&html, "") {
            let end = right(texts(&layout)[0].1);
            let next = rects(&layout, "u")[0].x;
            assert!(next + 0.01 >= end, "{breaks}: {end} {next}");
        }
    }
    // Its own `width` is no reason to stay wider than that.
    for outer in ["width: 300px", "float: left; width: 300px"] {
        let html = format!(
            "<div style=\"{outer}\"><div style=\"display: flex\"> <div id=t style=\"width: 200px\"> Label </div> <div id=u style=\"flex: 1\"> Internationalization </div> </div></div>"
        );
        let layout = lay_out(&html, "");
        let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
        assert!(
            t.width < 200.0 && close(right(u), 300.0),
            "{outer}: {t:?} {u:?}"
        );
        assert_eq!(u.height, LINE, "{outer}: {u:?}");
    }
    // Nor is one whose content nothing here can say the least width of.
    for (item, width) in [
        ("<div style=\"width: 240px\"><img></div>", 200.0),
        (
            "<div style=\"width: 240px\"><canvas width=240 height=10></canvas></div>",
            240.0,
        ),
        (
            "<table style=\"width: 240px\"><tr><td>Name</td><td><select><option>Documentation</select></td></tr></table>",
            150.0,
        ),
        (
            "<table style=\"width: 240px\"><tr><td>Name</td><td>Documentation</td></tr></table>",
            135.0,
        ),
        (
            "<div style=\"width: 240px\"><i style=\"display: block; width: 90px\">a</i></div>",
            90.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 300px\">{item}<div id=u>{long}</div></div>"
        );
        let layout = lay_out(&html, "table { border-spacing: 0; } td { padding: 0; }");
        let u = rects(&layout, "u")[0];
        assert!(
            u.x + 0.01 >= width && (width > 200.0 || u.x < 240.0),
            "{item}: {u:?}"
        );
    }
    // A percentage doesn't make a picture keep more than its own width: it
    // leaves the text beside it its room.
    for outer in ["", "float: left; "] {
        for (img, narrowest, widest) in [
            (
                "<img id=t width=100 height=40 style=\"width: 100%\">",
                100.0,
                320.0,
            ),
            (
                "<svg id=t width=100 height=40 style=\"width: 100%\"></svg>",
                100.0,
                320.0,
            ),
            (
                "<img id=t width=900 height=40 style=\"width: 100%\">",
                400.0,
                400.0,
            ),
            (
                "<img id=t width=900 height=40 style=\"width: 30%\">",
                120.0,
                120.0,
            ),
        ] {
            let html = format!(
                "<div style=\"{outer}display: flex; width: 400px\">{img}<div id=u>{long}</div></div>"
            );
            let layout = lay_out(&html, "");
            let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
            let between = t.width + 0.01 >= narrowest && t.width <= widest + 0.01;
            assert!(between, "{html}: {t:?}");
            assert!(widest == 400.0 || close(right(u), 400.0), "{html}: {u:?}");
        }
    }
    // A picture in it, with no width of its own, is as wide in there.
    for style in ["display: flex", "display: inline-flex", ""] {
        let html = format!(
            "<div style=\"display: flex; width: 600px\"><a id=t style=\"{style}\"><img id=i style=\"height: 40px\"> JUN</a><div id=u>{long}{long}{long}</div></div>"
        );
        let layout = lay_out(&html, "p { margin: 0; }");
        let (i, u) = (rects(&layout, "i")[0], rects(&layout, "u")[0]);
        assert!(right(i) <= u.x + 0.01, "{style}: {i:?} {u:?}");
    }
    // The room one takes for its longest word, none of the others gives.
    for outer in ["", "float: left; "] {
        for (other, least) in [
            ("<span id=t>Contact</span>", 50.0),
            ("<img id=t style=\"width: 80px; height: 20px\">", 80.0),
            ("<canvas id=t width=80 height=20></canvas>", 80.0),
        ] {
            let html = format!(
                "<div style=\"{outer}width: 200px\"><div style=\"display: flex\"><a style=\"flex: 1\">Internationalization</a>{other}</div></div>"
            );
            let t = rects(&lay_out(&html, ""), "t")[0];
            assert!(
                t.width >= least && t.height < 21.0,
                "{outer} {other}: {t:?}"
            );
        }
    }
    // The texts React leaves side by side are items of their own.
    for text in [
        "Total <!-- -->3<!-- --> items",
        "Total<br>Settings",
        "Show <b>12</b> comments",
    ] {
        for item in ["div", "button", "span"] {
            let html = format!(
                "<div style=\"display: flex; width: 300px\"><{item} id=t style=\"display: flex; gap: 4px\">{text}</{item}><p id=u>{long}</p></div>"
            );
            let layout = lay_out(&html, "p { margin: 0; }");
            let own = ["Total", "3", "items", "Settings", "Show", "12", "comments"];
            let rows = texts(&layout);
            let end = rows.iter().filter(|(text, _)| own.contains(&text.trim()));
            let end = end.map(|(_, r)| right(*r)).fold(0.0, f32::max);
            let next = rects(&layout, "u")[0].x;
            assert!(end <= next + 0.01, "{html}: {end} {next}");
        }
    }
    // The lines a `<br>` ends are apart in a link laid out on a line, and
    // white space beside an element's edges is nothing between them and its
    // first word.
    for (item, alone) in [
        (
            "<a style=\"display: flex\">Total<br>Settings</a>",
            "Settings",
        ),
        (
            "<a style=\"display: flex\"> Total <br> Settings </a>",
            "Settings",
        ),
        (
            "<a style=\"padding: 4px 20px\"> <span>Documentation</span> </a>",
            "<a style=\"padding: 4px 20px\">Documentation</a>",
        ),
    ] {
        let width = |item: &str, rest: &str| {
            let html = format!(
                "<div style=\"display: flex; width: 300px\"><div id=t>{item}</div>{rest}</div>"
            );
            let css = "p { margin: 0; } .a { position: absolute; }";
            rects(&lay_out(&html, css), "t")[0].width
        };
        let (alone, squeezed) = (width(alone, ""), width(item, long));
        assert!(close(alone, squeezed), "{item}: {alone} {squeezed}");
    }
    // What is out of the flow asks for no room.
    let menu = "<a id=t style=\"position: relative\">Cart<span style=\"position: absolute\">Internationalization</span></a>";
    for outer in ["width: 300px", "float: left; width: 300px"] {
        let html = format!(
            "<div style=\"{outer}\"><div style=\"display: flex\">{menu} {long}</div></div>"
        );
        let t = rects(&lay_out(&html, "p { margin: 0; }"), "t")[0];
        assert!(t.width < 60.0, "{outer}: {t:?}");
    }
    let widths = |style: &str| {
        let html = format!(
            "<div style=\"display: flex; width: 60px\"><p id=t style=\"margin: 0; {style}\">Internationalization</p></div>"
        );
        rects(&lay_out(&html, ""), "t")[0].width
    };
    assert!(widths("") > 100.0);
    for style in ["overflow: hidden", "min-width: 0", "word-break: break-all"] {
        assert!(close(widths(style), 60.0), "{style}: {}", widths(style));
    }
}

/// A word wider than its line sticks out of it (`overflow-wrap: normal`)
/// but where its author lets it break — however the box got its width.
#[test]
fn a_word_breaks_only_where_its_author_lets_it() {
    let word = "Internationalization";
    let lines = |html: &str| {
        let lines = texts(&lay_out(html, "p { margin: 0; }"));
        lines
            .iter()
            .filter(|(text, _)| word.contains(&**text))
            .count()
    };
    let long = "<p>We build tools that help teams ship better software every single day, and the quick brown fox jumps over the lazy dog of the big river city and runs away.</p>";
    for html in [
        format!("<div style=\"width: 90px\"> {word} </div>"),
        format!("<div style=\"width: 90px\">x{word}<p style=\"float: left\"> {word} </p></div>"),
        format!(
            "<div style=\"width: 90px\"><div style=\"display: flex\"> <a>{word}</a> <b>#</b> </div></div>"
        ),
        format!(
            "<ul style=\"display: flex\"> <li> <div style=\"padding: 0 2%\"> <a style=\"display: block\"> {word} </a> </div> </li> <li> Help </li> </ul>"
        ),
        format!(
            "<div style=\"width: fit-content\"><div style=\"margin: 0 2%\"> {word} </div></div>"
        ),
        format!(
            "<div style=\"display: flex\"> <img width=32 height=32> <div> <p>Kim</p> <div style=\"display: inline-block; max-width: 75%; padding: 8px 12px\"> {word} </div> </div> </div>"
        ),
        format!(
            "<div style=\"display: flex\"> <div style=\"overflow: hidden\"> {word} </div> {long} </div>"
        ),
    ] {
        for before in ["", "<i style=\"position: absolute; top: 500px\">#</i>"] {
            let html = format!("{before}{html}");
            assert_eq!(lines(&html), 1, "{html}");
        }
    }
    for style in [
        "overflow-wrap: break-word",
        "overflow-wrap: anywhere",
        "word-wrap: break-word",
        "word-break: break-all",
        "word-break: break-word",
    ] {
        let html = format!("<div style=\"width: 90px; {style}\"> {word} </div>");
        assert!(lines(&html) > 1, "{html}");
    }
    for field in ["textarea", "div contenteditable"] {
        let html = format!("<{field} style=\"width: 90px\">{word}</{}>", &field[..3]);
        let html = html.replace("</tex>", "</textarea>");
        assert!(lines(&html) > 1, "what is typed stays in its box: {html}");
    }
}

/// Columns hold the longest words that are in them, so none covers the next
/// one: a table grows past its room or its own width, unless that sizes them.
#[test]
fn columns_hold_their_longest_words() {
    let row = "<tr><td id=a>Internationalization</td><td id=b>Documentation</td></tr>";
    let grid = "<a>Internationalization</a><a>Documentation</a>";
    let absolute = "<i style=\"position: absolute; top: 500px\">z</i>";
    for before in ["", absolute] {
        for (html, held) in [
            (format!("<table>{row}</table>"), true),
            (format!("<table style=\"width: 100px\">{row}</table>"), true),
            (
                format!("<table style=\"table-layout: fixed; width: 100%\">{row}</table>"),
                false,
            ),
            (
                format!(
                    "<div style=\"display: grid; grid-template-columns: 1fr 1fr\">{grid}</div>"
                ),
                true,
            ),
            (
                format!(
                    "<div style=\"display: grid; grid-template-columns: repeat(2, minmax(0, 1fr))\">{grid}</div>"
                ),
                false,
            ),
        ] {
            let html = format!("{before}<div style=\"width: 200px\">{html}</div>");
            let texts = texts(&lay_out(&html, ""));
            let at = |word: &str| texts.iter().find(|(text, _)| text == word).unwrap().1;
            let (first, second) = (at("Internationalization"), at("Documentation"));
            assert_eq!(right(first) <= second.x + 0.02, held, "{html}");
        }
        // A cell holds the words of a table in it.
        let html = format!(
            "{before}<table style=\"width: 100px\"><tr><td><table>{row}</table></td><td>Menu</td></tr></table>"
        );
        let texts = texts(&lay_out(&html, ""));
        let at = |word: &str| texts.iter().find(|(text, _)| text == word).unwrap().1;
        assert!(right(at("Documentation")) < at("Menu").x, "{html}");
        // It keeps the place its `auto` margins give it.
        for (margin, left) in [("0 auto", 0.5), ("0 0 0 auto", 1.0), ("0 0 0 20px", 0.0)] {
            let html =
                format!("{before}<table style=\"width: 100px; margin: {margin}\">{row}</table>");
            let layout = lay_out(&html, "");
            let (first, last) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            // With the 2px around its cells.
            let (x, width) = (first.x - 2.0, right(last) - first.x + 4.0);
            assert!(width > 210.0, "{html}: {width}");
            let want = if left > 0.0 {
                (800.0 - width) * left
            } else {
                20.0
            };
            assert!((x - want).abs() < 0.02, "{html}: {x} {width}");
        }
    }
}

/// What limits a cell, or a box in it, limits what its column needs; what a
/// percentage makes narrower needs nothing. A box beside a table keeps its
/// room.
#[test]
fn a_limit_in_a_cell_limits_its_column() {
    let long = "lorem ipsum dolor ".repeat(20);
    let clip = "overflow: hidden; white-space: nowrap";
    let cells = [
        (
            format!("<td id=c style=\"max-width: 200px; {clip}\">{long}</td>"),
            200.0,
        ),
        (
            format!("<td id=c><div style=\"max-width: 200px; {clip}\">{long}</div></td>"),
            200.0,
        ),
        (
            format!(
                "<td id=c><div style=\"display: flex; max-width: 200px\"><b>x</b><div style=\"min-width: 0; {clip}\">{long}</div></div></td>"
            ),
            200.0,
        ),
        (
            format!(
                "<td id=c><ul style=\"display: flex; overflow-x: auto; max-width: 300px; margin: 0; padding: 0\">{}</ul></td>",
                "<li>word</li>".repeat(60)
            ),
            300.0,
        ),
    ];
    let table =
        |cell: &str| format!("<table><tr><td>Name</td>{cell}<td id=d>12:30</td></tr></table>");
    for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
        for (cell, width) in &cells {
            for (open, end) in [
                ("", ""),
                (
                    "<div style=\"display: flex\"><div id=side style=\"width: 240px\">Side bar</div><div style=\"flex: 1\">",
                    "</div></div>",
                ),
            ] {
                let html = format!("{before}{open}{}{end}", table(cell));
                let layout = lay_out(&html, "");
                let (c, d) = (rects(&layout, "c")[0], rects(&layout, "d")[0]);
                assert!((c.width - width).abs() < 1.0, "{c:?} {html}");
                assert!((d.x - right(c)).abs() < 3.0, "{d:?} {html}");
                assert!(
                    rects(&layout, "side")
                        .iter()
                        .all(|side| close(side.width, 240.0))
                );
            }
        }
        for picture in [
            "<img width=1500 height=20 style=\"max-width: 100%\">",
            "<input style=\"width: 2000px; max-width: 100%\">",
        ] {
            for inside in [
                format!("<p>{picture}</p>"),
                table(&format!("<td>{picture}</td>")),
            ] {
                let html = format!(
                    "{before}<div style=\"display: flex\"><div id=side style=\"width: 240px\">Side bar</div><div id=main style=\"flex: 1\">{inside}</div></div>"
                );
                let layout = lay_out(&html, "p { margin: 0; }");
                let (side, main) = (rects(&layout, "side")[0], rects(&layout, "main")[0]);
                assert!(close(side.width, 240.0), "{side:?} {html}");
                assert!(close(main.width, 560.0), "{main:?} {html}");
            }
        }
    }
}

/// A box around a picture or a button is as wide as that is: a picture's
/// height, in px or of the box's own height, says its width.
#[test]
fn a_box_is_as_wide_as_the_picture_or_button_in_it() {
    let picture = |style: &str| {
        [
            format!("<img width=400 height=100 style=\"width: auto; {style}\">"),
            format!("<canvas width=400 height=100 style=\"{style}\"></canvas>"),
        ]
    };
    for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
        for (container, height) in [
            ("display: flex", ""),
            ("display: flex; align-items: center; height: 64px", ""),
            ("display: flex; justify-content: space-between", ""),
            ("display: grid; grid-template-columns: auto 1fr", ""),
            ("display: flex; width: 240px", ""),
            ("display: flex", "height: 32px"),
            (
                "display: flex; align-items: center; height: 64px",
                "height: 50%",
            ),
            (
                "display: grid; grid-template-columns: auto 1fr",
                "height: 32px",
            ),
        ] {
            let styles: &[&str] = if height.is_empty() {
                &["height: 32px", "height: 2em", "max-height: 32px"]
            } else {
                &["height: 100%", "max-height: 100%"]
            };
            for picture in styles.iter().flat_map(|style| picture(style)) {
                let html = format!(
                    "{before}<div style=\"{container}\"><a id=a style=\"{height}\">{picture}</a><nav>Docs and more</nav></div>"
                );
                let a = rects(&lay_out(&html, ""), "a")[0];
                assert!((a.width - 128.0).abs() < 0.1, "{a:?} {html}");
            }
        }
        // A button's label doesn't wrap: its box keeps the room.
        for (container, item) in [
            ("display: flex", ""),
            ("display: grid; grid-template-columns: 1fr 1fr", ""),
            (
                "display: grid; grid-template-columns: 1fr auto",
                "display: flex",
            ),
        ] {
            let html = format!(
                "{before}<div style=\"width: 200px; {container}\"><p>Get the latest news from our team in your mailbox</p><div id=a style=\"{item}\"><input id=i type=submit value=\"Subscribe now\"></div></div>"
            );
            let layout = lay_out(&html, "");
            let (a, i) = (rects(&layout, "a")[0], rects(&layout, "i")[0]);
            assert!(
                i.width > 90.0 && right(a) + 0.01 >= right(i) && right(i) < 200.1,
                "{a:?} {i:?} {html}"
            );
        }
    }
}

/// A picture that a percentage limits is as wide as its column, not a column
/// as wide as the picture.
#[test]
fn pictures_in_a_grid_share_its_width() {
    for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
        for style in [
            "max-width: 100%; height: auto",
            "width: 100%",
            "width: 100%; height: 180px; object-fit: cover",
        ] {
            for (columns, widths) in [
                ("repeat(3, 1fr)", vec![260.0; 3]),
                ("1fr 1fr", vec![395.0; 2]),
                ("3fr 1fr", vec![592.5, 197.5]),
            ] {
                let pictures: String = (0..widths.len())
                    .map(|i| format!("<img id=p{i} width=2000 height=1000 style=\"{style}\">"))
                    .collect();
                let html = format!(
                    "{before}<div style=\"display: grid; gap: 10px; grid-template-columns: {columns}\">{pictures}</div>"
                );
                let layout = lay_out(&html, "");
                for (i, width) in widths.iter().enumerate() {
                    let at = rects(&layout, &format!("p{i}"))[0];
                    assert!((at.width - width).abs() < 0.1, "{at:?} {html}");
                }
            }
        }
    }
}

/// `auto` columns give way to what the others need, down to their longest
/// words, the same in both layouts; with room they are as wide as their
/// content.
#[test]
fn auto_columns_give_way_to_the_others() {
    let labels = ["Shipping address", "Notification preferences", "Name"];
    let values = ["someone@example.com", "Internationalization", "On"];
    for columns in ["auto 1fr auto", "auto minmax(auto, 1fr) auto"] {
        for width in [250, 340, 390, 700] {
            for label in labels {
                for value in values {
                    let html = |before: &str| {
                        format!(
                            "{before}<div style=\"width: {width}px; display: grid; gap: 12px; grid-template-columns: {columns}\"><p id=a>{label}</p><p id=b>{value}</p><p id=c>Change</p></div>"
                        )
                    };
                    let columns = |before: &str| {
                        let layout = lay_out(&html(before), "p { margin: 0; }");
                        ["a", "b", "c"].map(|id| rects(&layout, id)[0])
                    };
                    let [a, b, c] = columns("");
                    let legacy = columns("<i style=\"position: absolute; top: 500px\">z</i>");
                    for (at, legacy) in [a, b, c].iter().zip(&legacy) {
                        assert!(
                            (at.x - legacy.x).abs() < 0.1 && (at.width - legacy.width).abs() < 0.1,
                            "{at:?} {legacy:?} {}",
                            html("")
                        );
                    }
                    if width >= 390 {
                        assert!(right(c) < width as f32 + 0.1, "{c:?} {}", html(""));
                    }
                }
            }
        }
    }
}

/// Grids in grids are laid out once each, however little room there is: twice
/// would be 2³⁰ times for the innermost here.
#[test]
fn grids_in_grids_with_little_room_are_laid_out_once() {
    let depth = 30;
    let html = format!(
        "<i style=\"position: absolute; top: 500px\">z</i><div style=\"width: 200px\">{}<p id=a>Internationalization of it</p>{}</div>",
        "<div style=\"display: grid; grid-template-columns: auto auto\">".repeat(depth),
        "<p>next to it</p></div>".repeat(depth)
    );
    assert_eq!(rects(&lay_out(&html, "p { margin: 0; }"), "a").len(), 1);
}

/// A picture in a row takes its width of the row's height, and keeps it where
/// there is too little room.
#[test]
fn a_picture_keeps_the_width_its_row_gives_it() {
    let links = "<a>Products</a><a>Documentation</a><a>Pricing</a><a>Contact us</a>";
    for (style, align) in [
        ("", "stretch"),
        ("height: 100%", "center"),
        ("max-height: 100%; height: 64px", "center"),
    ] {
        for width in [800, 600, 390] {
            let html = format!(
                "<div style=\"display: flex; align-items: {align}; width: {width}px; height: 64px; gap: 16px\"><canvas id=p width=400 height=100 style=\"{style}\"></canvas>{links}</div>"
            );
            let p = rects(&lay_out(&html, ""), "p")[0];
            assert!(
                close(p.width, 256.0) && close(p.height, 64.0),
                "{p:?} {html}"
            );
        }
    }
}

/// A table wider than the width it says is as wide as its columns, once, and
/// the white space around a cell's text is in none of them.
#[test]
fn a_table_grows_by_what_its_columns_lack() {
    let cells = |space: &str| {
        [
            "Order number",
            "Customer name",
            "Shipping address",
            "In transit",
        ]
        .map(|text| format!("<td>{space}{text}{space}</td>"))
        .concat()
    };
    let css = "td { white-space: nowrap; padding: 4px 8px; }";
    for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
        let row_end = |outer: &str, space: &str| {
            let html = format!(
                "{before}<div style=\"{outer}\"><table style=\"width: 100%\"><tr>{}<td id=z>x</td></tr></table></div>",
                cells(space)
            );
            right(rects(&lay_out(&html, css), "z")[0])
        };
        let narrow = row_end("width: 100px", "");
        assert!(narrow > 400.0 && narrow < 560.0, "{narrow}");
        for width in [100, 200, 350] {
            for space in ["", "\n    "] {
                let end = row_end(&format!("width: {width}px"), space);
                assert!(
                    (end - narrow).abs() < 0.1,
                    "{width} {space:?}: {end} {narrow}"
                );
            }
        }
    }
    // One that a row makes wider too: what is next to it starts at its end.
    let html = "<div style=\"display: flex\"><table style=\"width: 100px; flex: 1\"><tr><td>Internationalization</td><td id=z>Internationalization</td></tr></table><p id=p>After</p></div>";
    let layout = lay_out(html, "td { padding: 0; }");
    let (z, p) = (rects(&layout, "z")[0], rects(&layout, "p")[0]);
    assert!(
        right(z) <= p.x + 0.01 && p.x - right(z) < 5.0,
        "{z:?} {p:?}"
    );
}

/// Every column holds what is in it, whatever sizes it: a cell's own width,
/// cells over several columns, a table or a grid in a cell.
#[test]
fn no_cell_runs_over_the_next() {
    let fox = "The quick brown fox jumps over the lazy dog";
    for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
        for cells in [
            "<td width=60><a>Description</a></td><td><a>A description of it</a></td>".to_string(),
            "<td><table style=\"width: 60px\"><tr><td><a>International</a></td></tr></table></td><td><a>next</a></td>".to_string(),
            "<td colspan=2><a>Internationalization</a></td><td><a>Documentation and Troubleshooting</a></td><td><a>Configuration for this</a></td>".to_string(),
            format!("<th colspan=2><a>Settings</a></th><td style=\"white-space: nowrap\"><a>{fox} {fox}</a></td>"),
            format!(
                "<td><div style=\"display: grid; grid-template-columns: 1fr 1fr; gap: 8px\"><a>Internationalization</a><a>Documentation</a></div></td><td><a>{fox}</a></td>"
            ),
            format!(
                "<td><div style=\"display: flex; gap: 8px\"><div style=\"flex: 0 0 120px\">Thumb</div><div>Internationalization</div></div></td><td><a>{fox}</a></td>"
            ),
            format!(
                "<td><div style=\"display: grid; grid-template-columns: max-content 1fr; gap: 8px\"><a>Order number</a><a>Shipped today</a></div></td><td><a>{fox}</a></td>"
            ),
            format!(
                "<td><div style=\"display: grid; grid-template-columns: min-content 1fr; gap: 8px\"><a>Order number</a><a>Shipped today</a></div></td><td><a>{fox}</a></td>"
            ),
            format!(
                "<td><div style=\"display: grid; grid-template-columns: minmax(min-content, max-content) 1fr; gap: 8px\"><a>Order number</a><a>Shipped today</a></div></td><td><a>{fox}</a></td>"
            ),
            format!(
                "<td><div style=\"display: grid; grid-template-columns: 50% 50%\"><a>Order number</a><a>Shipped today</a></div></td><td><a>{fox}</a></td>"
            ),
        ] {
            for width in [320, 390, 700] {
                let html = format!(
                    "{before}<div style=\"width: {width}px\"><table><tr>{cells}</tr></table></div>"
                );
                let texts = texts(&lay_out(&html, ""));
                for (i, (text, at)) in texts.iter().enumerate() {
                    for (other, next) in &texts[i + 1..] {
                        let apart = right(*at) <= next.x + 0.02
                            || right(*next) <= at.x + 0.02
                            || at.y + at.height <= next.y + 0.02
                            || next.y + next.height <= at.y + 0.02;
                        assert!(apart, "{text} {at:?} {other} {next:?} {html}");
                    }
                }
            }
        }
        // The same in a row of a column of its own, and not wider for it.
        for item in ["flex: 0 0 80px", "flex: 1 0 80px"] {
            let html = format!(
                "{before}<div style=\"width: 300px; display: flex; gap: 8px\"><div id=a style=\"flex: 1\"><div style=\"display: flex; gap: 8px\"><b style=\"flex: 1\">Documentation</b><b id=b style=\"{item}\">Leave it</b></div></div><div id=c style=\"flex: 1\">{fox}</div></div>"
            );
            let layout = lay_out(&html, "");
            let (badge, next) = (rects(&layout, "b")[0], rects(&layout, "c")[0]);
            assert!(
                close(right(badge) + 8.0, next.x),
                "{badge:?} {next:?} {html}"
            );
        }
        // A `min-content` column makes a box shrunk to its grid as narrow.
        let html = format!(
            "{before}<div id=a style=\"float: left\"><div style=\"display: grid; grid-template-columns: auto min-content; gap: 8px\"><b>Total</b><span id=b>Including all taxes and shipping</span></div></div>"
        );
        let layout = lay_out(&html, "");
        let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
        assert!(close(right(a), right(b)) && a.width < 140.0, "{a:?} {b:?}");
        // Columns of a grid that are no narrower than their content either.
        let html = format!(
            "{before}<div style=\"width: 390px; display: grid; grid-template-columns: fit-content(100px) 1fr; gap: 8px\"><div id=a>Internationalization of things</div><div id=b>Compatibility of this</div></div>"
        );
        let layout = lay_out(&html, "");
        let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
        assert!(
            a.width > 110.0 && b.x + 0.01 >= right(a) + 8.0,
            "{a:?} {b:?}"
        );
        // A wrapping row breaks before the item its words push out.
        let html = format!(
            "{before}<div style=\"display: flex; flex-wrap: wrap; width: 130px; gap: 8px\"><div id=a style=\"flex: 1\">Documentation</div><button id=b>Price</button></div>"
        );
        let layout = lay_out(&html, "");
        assert!(
            rects(&layout, "b")[0].y > rects(&layout, "a")[0].y + 10.0,
            "{html}"
        );
        // A box shrunk to its content has its word in it.
        let html =
            format!("{before}<div style=\"width: 80px\"><button id=a>Documentation</button></div>");
        let layout = lay_out(&html, "");
        assert!(rects(&layout, "a")[0].width > 100.0, "{html}");
    }
}

/// A table in a box shrunk to it has just the room its words need, and one
/// that grows past its own width takes what follows it along.
#[test]
fn a_table_next_to_something_keeps_its_words_to_itself() {
    let words = [
        "Name",
        "Settings",
        "Price",
        "Documentation",
        "Quantity",
        "2026-12-23",
        "OK",
        "Description of the item",
        "In stock",
        "Internationalization",
        "Total amount",
    ];
    for i in 0..60 {
        let cell = |k: usize| {
            format!(
                "<td><a>{}</a></td>",
                words[(i * 7 + k * (i % 4 + 2)) % words.len()]
            )
        };
        let row = |k: usize| format!("<tr>{}{}{}</tr>", cell(k), cell(k + 1), cell(k + 2));
        let rows = format!("{}{}", row(0), row(3));
        for (open, close) in [
            (
                "<div style=\"display: flex; width: 300px\"><div><table>",
                "</table></div><a>Side note here</a></div>",
            ),
            (
                "<table style=\"width: 300px\"><tr><td><table>",
                "</table></td><td><a>Side note here</a></td></tr></table>",
            ),
            (
                "<div style=\"display: flex\"><table style=\"width: 160px\">",
                "</table><a>Compatibility</a></div>",
            ),
            (
                "<div style=\"display: grid; grid-template-columns: auto 1fr\"><table style=\"width: 40%\">",
                "</table><a>Compatibility</a></div>",
            ),
        ] {
            for before in ["", "<i style=\"position: absolute; top: 500px\">z</i>"] {
                let html = format!("{before}<div style=\"width: 390px\">{open}{rows}{close}</div>");
                let texts = texts(&lay_out(&html, ""));
                for (i, (text, at)) in texts.iter().enumerate() {
                    for (other, next) in &texts[i + 1..] {
                        let apart = right(*at) <= next.x + 0.05
                            || right(*next) <= at.x + 0.05
                            || at.y + at.height <= next.y + 0.02
                            || next.y + next.height <= at.y + 0.02;
                        assert!(apart, "{text} {at:?} {other} {next:?} {html}");
                    }
                }
            }
        }
    }
    let html = "<table style=\"width: 100px; margin: 0 auto\"><tr><td id=a>Internationalization</td><td id=b>Documentation</td></tr></table>";
    let layout = lay_out(html, "");
    let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
    assert!((a.x - (800.0 - right(b))).abs() < 0.05, "{a:?} {b:?}");
}

/// A menu as wide as its content stays on a line in a grid, whose items
/// answer with rounded widths.
#[test]
fn a_menu_as_wide_as_its_items_stays_on_a_line_in_a_grid() {
    let words = [
        "FAQ",
        "Sale",
        "Log in",
        "Sign up",
        "About us",
        "News",
        "Blog",
        "로그인",
        "더 보기",
    ];
    for size in ["13px", "14.4px", "15px", "1.1rem"] {
        for i in 0..40 {
            let items: String = (0..5)
                .map(|k| format!("<li>{}</li>", words[(i + k * (i % 7 + 1)) % words.len()]))
                .collect();
            for html in [
                format!(
                    "<div style=\"display: grid; grid-template-columns: 240px 1fr\"><nav>Menu</nav><main><ul style=\"display: flex; gap: 8px; width: fit-content; font-size: {size}\">{items}</ul></main></div>"
                ),
                format!(
                    "<div style=\"display: grid\"><div style=\"width: max-content; font-size: {size}\"><ul style=\"display: flex\">{items}</ul></div></div>"
                ),
                format!(
                    "<div style=\"width: fit-content; font-size: {size}\"><ul style=\"display: grid; grid-template-columns: repeat(5, auto)\">{items}</ul></div>"
                ),
            ] {
                let texts = texts(&lay_out(
                    &html,
                    "ul { margin: 0; padding: 0; list-style: none; }",
                ));
                let count = texts.iter().filter(|(text, _)| text != "Menu").count();
                assert_eq!(count, 5, "{html}");
            }
        }
    }
}

/// `auto` columns with room for all hold each text on a line, at any size of
/// it: sums of widths that are no round numbers don't stop them short.
#[test]
fn auto_columns_with_room_keep_their_texts_on_a_line() {
    let words = [
        "Settings", "quick", "brown", "Price", "lazy", "this", "Menu",
    ];
    let mut wrapped = Vec::new();
    for size in [12.8, 13.6, 14.4, 15.2, 17.6] {
        for i in 0..40 {
            let text = |from: usize, count: usize| {
                (0..count)
                    .map(|k| words[(from * 3 + k * (i % 5 + 1)) % words.len()])
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let (a, b) = (text(i, 1 + i % 4), text(i + 1, 1 + i / 4 % 4));
            for (style, before, after) in [
                ("", "", ""),
                ("", "<div style=\"display: flex\">", "</div>"),
                ("padding: 0 .3em", "", ""),
            ] {
                let html = format!(
                    "{before}<div style=\"display: grid; grid-template-columns: auto auto; gap: .5em; justify-content: start; font-size: {size}px\"> <div id=a style=\"{style}\"> {a} </div> <div id=b> {b} </div> </div>{after}"
                );
                let layout = lay_out(&html, "");
                if texts_of(&layout, "a").len() + texts_of(&layout, "b").len() > 2 {
                    wrapped.push(html);
                }
            }
        }
    }
    assert!(
        wrapped.is_empty(),
        "{}: {:?}",
        wrapped.len(),
        &wrapped[..3.min(wrapped.len())]
    );
}

/// A grid is measured with its items side by side: the gaps between them
/// count, and a block's negative margins come off once at any depth.
#[test]
fn gaps_and_negative_margins_of_a_shrunk_box_count_once() {
    // A grid in a shrunk box is as wide as it is placed.
    for outer in [
        "position: absolute; display: flex",
        "float: left; display: flex",
        "display: inline-flex; gap: 16px",
    ] {
        for columns in [
            "auto auto",
            "repeat(2, 1fr)",
            "repeat(3, 1fr)",
            "50px auto auto",
        ] {
            for (before, after) in [("", ""), ("<div style=\"display: flex\">", "</div>")] {
                let html = format!(
                    "<div id=t style=\"{outer}\">{before}<h4 id=h style=\"margin: 0\">Total price</h4><div style=\"display: grid; grid-template-columns: {columns}; gap: 8px 16px\"><span>Docs</span><span>Announcements</span></div>{after}</div>"
                );
                let h = rects(&lay_out(&html, ""), "h")[0];
                assert_eq!(h.height, LINE, "{html}");
            }
        }
    }
    for style in ["position: absolute; display: grid", "display: inline-grid"] {
        for columns in ["auto 1fr", "auto auto", "40px auto", "auto auto auto"] {
            let html = format!(
                "<div id=t style=\"{style}; grid-template-columns: {columns}; gap: 8px\"> <img style=\"width: 16px; height: 16px\"> <a id=a> Settings </a> </div>"
            );
            let layout = lay_out(&html, "");
            let (t, a) = (rects(&layout, "t")[0], rects(&layout, "a")[0]);
            assert_eq!(t.height, LINE, "{style} {columns}: {t:?}");
            assert!(
                right(a) <= right(t) + 0.01,
                "{style} {columns}: {t:?} {a:?}"
            );
        }
    }
    // `fr` columns are as wide as the widest of them asks for.
    for style in [
        "float: left; display: grid",
        "display: inline-grid",
        "position: absolute; display: grid",
    ] {
        for columns in ["1fr 1fr", "repeat(2, minmax(0, 1fr))", "2fr 1fr"] {
            for limit in ["", "; width: 120px"] {
                let html = format!(
                    "<div style=\"{style}; grid-template-columns: {columns}{limit}\"> <a id=a> Documentation </a> <a id=b> Blog </a> </div>"
                );
                let texts = texts(&lay_out(&html, ""));
                let blog = texts
                    .iter()
                    .find(|(text, _)| text.contains("Blog"))
                    .unwrap()
                    .1;
                let first = texts.iter().filter(|(text, _)| !text.contains("Blog"));
                for (text, at) in first.clone() {
                    let covers = right(*at) > blog.x + 0.01 && limit.is_empty();
                    assert!(!covers, "{style} {columns} {limit}: {text} {at:?} {blog:?}");
                }
                assert_eq!(first.count(), 1, "{style} {columns} {limit}");
            }
        }
    }
    let block = "<div style=\"margin: 0 -5px\"> Menu About us </div>";
    let once = lay_out(
        &format!("<div id=t style=\"float: left\">{block}</div>"),
        "",
    );
    for inner in ["display: inline-block", "float: left", "display: block"] {
        let html = format!(
            "<div style=\"float: left\"> <div id=t style=\"{inner}\"> {block} </div> </div>"
        );
        let (one, two) = (rects(&once, "t")[0], rects(&lay_out(&html, ""), "t")[0]);
        assert!(close(one.width, two.width), "{inner}: {one:?} {two:?}");
        assert_eq!(two.height, LINE, "{inner}");
    }
}

/// A block in an inline laid out as one box has line boxes of its own.
#[test]
fn a_block_in_an_inline_box_is_as_tall_as_its_lines() {
    for outer in [
        "<a><i class=a>x</i>",
        "<a style=\"transform: translateX(0)\">",
    ] {
        for inner in [
            "display: inline-block",
            "float: left",
            "display: inline-flex",
            "display: inline-grid",
        ] {
            let html = format!(
                "<div id=t style=\"overflow: hidden\">{outer}<span style=\"{inner}\"><h3> Title text </h3></span></a></div>"
            );
            let layout = lay_out(
                &html,
                ".a { position: absolute; } h3 { margin: 0; font-size: 16px; }",
            );
            assert_eq!(rects(&layout, "t")[0].height, LINE, "{outer} {inner}");
        }
    }
}

#[test]
fn blocks_in_an_inline_box_lie_one_below_another() {
    let css = ".a { position: absolute; } b, i { display: block; } p { margin: 10px 0; }";
    for style in ["float: left", "display: inline-block"] {
        for (inner, height) in [
            ("<b>Title</b><i>Some text</i>", 2.0 * LINE),
            ("Title <i>Some text</i> More", 3.0 * LINE),
            ("<p>Title</p><p>Some text</p>", 2.0 * LINE + 30.0),
            (
                "<b style=\"float: left; height: 50px\">x</b><i>Some text</i>",
                50.0,
            ),
        ] {
            let html = format!(
                "<div id=t style=\"overflow: hidden\"><a><span style=\"{style}\">{inner}</span><i class=a>N</i></a></div>"
            );
            let t = rects(&lay_out(&html, css), "t")[0];
            assert!(close(t.height, height), "{style} {inner}: {t:?}");
        }
    }
    let html = "<div id=t style=\"overflow: hidden\"><a><span style=\"display: inline-flex; flex-direction: column; gap: 5px\"><b>Title</b><b>Some text</b></span><i class=a>N</i></a></div>";
    let t = rects(&lay_out(html, css), "t")[0];
    assert!(close(t.height, 2.0 * LINE + 5.0), "{t:?}");
}

#[test]
fn a_block_in_an_inline_box_wraps_as_it_is_measured() {
    let text = " The quick brown fox jumps over the lazy dog and runs away from here to there ";
    for link in ["display: flex", "display: grid"] {
        for block in ["div", "p", "h4 style=\"margin: 0\""] {
            for width in (100..=300).step_by(4) {
                let html = format!(
                    "<div style=\"width: {width}px\"><div><a id=a style=\"{link}\"><{block}>{text}</{block}></a></div><div id=n>next</div></div>"
                );
                let layout = lay_out(&html, "");
                let next = rects(&layout, "n")[0].y;
                let rows = texts(&layout);
                let last = rows.iter().filter(|(text, _)| text != "next");
                let end = last.map(|(_, r)| r.y + r.height).fold(0.0, f32::max);
                assert!(close(next, end), "{link} {block} {width}: {next} {end}");
            }
        }
    }
}

#[test]
fn a_link_that_is_a_flex_box_is_as_wide_as_it_is_placed() {
    let menus = [
        "display: flex",
        "display: flow-root",
        "position: absolute",
        "display: inline-block",
    ];
    for menu in menus {
        for item in ["", "float: left", "display: inline-block"] {
            for link in [
                "display: flex",
                "display: grid",
                "display: flex; flex-direction: column",
            ] {
                let entry = |id: &str, text: &str| {
                    format!(
                        "<li style=\"{item}\"><a style=\"{link}\"><img id={id} style=\"width: 24px; height: 10px\"><span> {text} </span></a></li>"
                    )
                };
                let html = format!(
                    "<ul style=\"margin: 0; padding: 0; {menu}\">{}{}</ul>",
                    entry("a", "About us"),
                    entry("b", "Contact us")
                );
                let layout = lay_out(&html, "");
                let (about, second) = (texts(&layout)[0].1, rects(&layout, "b")[0]);
                assert_eq!(about.height, LINE, "{html}");
                assert!(
                    right(about) <= second.x + 0.01 || second.y + 0.01 >= about.height,
                    "{html}: {about:?} {second:?}"
                );
            }
        }
    }
}

#[test]
fn a_box_two_boxes_in_is_measured_once() {
    // A negative margin is room for the content at each level.
    for margin in ["margin-left: -1px", "margin-right: -8px"] {
        for link in ["float: left", "display: inline-block"] {
            for list in ["", "display: flex"] {
                let html = format!(
                    "<div style=\"float: left\"><ul style=\"margin: 0; padding: 0; {list}\"><li style=\"float: left\"><a id=a style=\"{link}; {margin}\"> Next page </a></li></ul></div>"
                );
                assert_eq!(rects(&lay_out(&html, ""), "a")[0].height, LINE, "{html}");
            }
        }
    }
}

#[test]
fn a_narrow_menu_is_as_tall_as_its_rows() {
    for menu in ["", "white-space: nowrap", "min-width: 120px"] {
        for link in [
            "",
            "display: flex",
            "display: block",
            "display: inline-block; padding: 0 8px",
            "position: relative",
        ] {
            for text in [
                "Contact us now",
                " Contact us now ",
                "Internationalization",
                "<i class=a>x</i>Internationalization",
                " <div>Internationalization</div> ",
            ] {
                let html = format!(
                    "<ul><li style=\"float: left; position: relative\"><a>Menu</a><ul style=\"position: absolute; {menu}\"><li id=t><a style=\"{link}\">{text}</a></li></ul></li></ul>"
                );
                let css =
                    "ul { margin: 0; padding: 0; list-style: none; } .a { position: absolute; }";
                let layout = lay_out(&html, css);
                // (The badge is painted on the first row.)
                let rows = painted_rows(&layout, "t") - u32::from(text.starts_with("<i"));
                let height = rects(&layout, "t")[0].height;
                assert!(close(height, rows as f32 * LINE), "{html}: {height} {rows}");
                assert!(
                    rows == 1 || text.contains("us now") && menu != "white-space: nowrap",
                    "{html}"
                );
            }
        }
    }
    let html = "<span style=\"position: relative; display: inline-block\">12<span id=t style=\"position: absolute; white-space: nowrap; left: 100%\">Tooltip text here</span></span>";
    assert_eq!(rects(&lay_out(html, ""), "t")[0].height, LINE);
    // An inline box with a negative margin wraps where it is placed.
    for width in (120..320).step_by(9) {
        let html = format!(
            "<div style=\"width: {width}px\"><a style=\"position: relative\"><i style=\"position: absolute\">x</i><span id=t style=\"display: inline-flex; margin-left: -20px\">The quick brown fox jumps over the lazy dog and runs away from here to there</span></a><p id=n>next</p></div>"
        );
        let layout = lay_out(&html, "");
        let rows = painted_rows(&layout, "t") as f32;
        assert!(rects(&layout, "n")[0].y + 0.01 >= rows * LINE, "{html}");
    }
}

#[test]
fn columns_keep_their_shares_where_the_words_fit() {
    let css = "table { border-spacing: 0; width: 100%; } td { padding: 0; }";
    let columns = |width: u32, cells: &str| {
        let html = format!("<div style=\"width: {width}px\"><table><tr>{cells}</tr></table></div>");
        let layout = lay_out(&html, css);
        ["a", "b", "c"].map(|id| rects(&layout, id).first().map_or(0.0, |r| r.x))
    };
    let [_, b, _] = columns(
        800,
        "<td style=\"width: 25%\"><p id=a>Compatibility</p></td><td style=\"width: 75%\"><p id=b>Works with everything that is out there</p></td>",
    );
    assert!(close(b, 200.0), "{b}");
    let [_, b, c] = columns(
        800,
        "<td style=\"width: 20%\"><p id=a>Compatibility</p></td><td style=\"width: 60%\"><p id=b>Documentation</p></td><td style=\"width: 20%\"><p id=c>a b</p></td>",
    );
    assert!(close(b, 160.0) && close(c, 640.0), "{b} {c}");
    // Only the one its word doesn't fit in is wider than its share.
    let [_, b, _] = columns(
        300,
        "<td style=\"width: 25%\"><p id=a>Compatibility</p></td><td style=\"width: 75%\"><p id=b>Works with it</p></td>",
    );
    assert!(b > 75.0 && b < 120.0, "{b}");
    // A wide cell over all of them asks for nothing they don't have, and one
    // over two of them for no more than is missing.
    let long = "The quick brown fox jumps over the lazy dog and runs away from here";
    for wide in [
        "<b style=\"white-space: nowrap\">42 points by someone 3 hours ago</b>",
        "<img style=\"width: 280px; height: 10px\">",
    ] {
        let [_, b, _] = columns(
            300,
            &format!(
                "<td><p id=a>1.</p></td><td><p id=b>{long}</p></td></tr><tr><td colspan=2>{wide}</td>"
            ),
        );
        assert!((b - width_of("1.")).abs() < 1.0, "{wide}: {b}");
    }
    let [_, b, c] = columns(
        300,
        &format!(
            "<td><p id=a>1.</p></td><td><p id=b>Blog</p></td><td><p id=c>{long}</p></td></tr><tr><td colspan=2>Documentation</td><td>x</td>"
        ),
    );
    let wants = width_of("Documentation");
    assert!(b + 1.0 > width_of("1."), "{b}");
    assert!((c - wants).abs() < 1.0, "{c} {wants}");
    // One of two such cells takes nothing the other needs: the table grows.
    let html = "<div style=\"width: 320px\"><table><tr><td colspan=2><img style=\"width: 300px; height: 40px\"></td><td colspan=2><p id=a>Compatibility and more words here</p></td></tr></table></div>";
    let layout = lay_out(html, css);
    let a = rects(&layout, "a")[0];
    let word = texts(&layout)[0].1;
    assert!(
        a.x >= 300.0 && a.width + 0.02 >= word.width,
        "{a:?} {word:?}"
    );
    // A cell over two columns has its word on one line, too.
    let html = "<div style=\"width: 280px\"><table><tr><td>Documentation and setup guide</td><td colspan=2>Contact us</td></tr></table></div>";
    let rows = texts(&lay_out(html, css));
    assert!(
        rows.iter().any(|(text, _)| text.trim() == "Contact"),
        "{rows:?}"
    );
}

#[test]
fn a_table_has_room_for_what_does_not_break_in_its_cells() {
    // The columns of a table in a shrunk box, and the spacing around them.
    for style in ["float: left", "position: absolute", "display: flex"] {
        for cells in [
            "<td><a style=\"display: inline-block\"> Menu </a></td>",
            "<td>1</td><td><a style=\"display: inline-block\"> Total price </a></td>",
            "<td><a style=\"float: left\">it is</a></td><td><a style=\"float: left\">Total price</a></td>",
        ] {
            let html = format!("<div style=\"{style}\"><table><tr>{cells}</tr></table></div>");
            let layout = lay_out(&html, "table { border-spacing: 2px; }");
            for (text, r) in texts(&layout) {
                assert_eq!(r.height, LINE, "{html}: {text}");
            }
        }
    }
    // A column keeps its longest word where there is room for the others'.
    for (first, second) in [
        ("1", "some longer text that will need to wrap in most boxes"),
        (
            "some longer text that will need to wrap in most boxes",
            " Menu ",
        ),
        (
            "<a style=\"display: inline-block\"> Menu </a>",
            "Documentation and on",
        ),
    ] {
        let html = format!(
            "<table style=\"width: 200px\"><tr><td>{first}</td><td>{second}</td></tr></table>"
        );
        let layout = lay_out(&html, "");
        for (text, r) in texts(&layout) {
            assert!(!["M", "Me", "Men"].contains(&text.trim()), "{html}");
            assert!(
                text.trim() != "1" || r.x + r.width < texts(&layout)[1].1.x,
                "{html}"
            );
        }
    }
    // With a flex box in one and no room for them all, neither's words break.
    let html = "<table style=\"width: 200px\"><tr><td><div style=\"display: flex; gap: 8px\"><img style=\"width: 32px; height: 32px\"><span>Documentation</span></div></td><td>some longer text</td></tr></table>";
    let rows: Vec<_> = texts(&lay_out(html, ""))
        .into_iter()
        .map(|t| t.0.trim().to_string())
        .collect();
    assert_eq!(rows, ["Documentation", "some", "longer", "text"]);
    // The first word of a cell is its `text-indent` in.
    let html = "<table style=\"width: 120px; text-indent: 10px\"><tr><td>Menu</td><td>some more text here and there</td></tr></table>";
    let rows = texts(&lay_out(html, ""));
    assert_eq!(rows[0].0, "Menu", "{rows:?}");
    // A flex box in a cell: its items don't get narrower than their words.
    for cell in ["", "width: 80px"] {
        for display in ["flex", "inline-flex"] {
            let html = format!(
                "<table style=\"width: 300px\"><tr><td style=\"{cell}\"><div style=\"display: {display}; gap: 8px\"><img style=\"width: 32px; height: 32px\"><span id=s>Documentation</span></div></td><td><b id=n>Contact us now, or at any time that suits you best and so on</b></td></tr></table>"
            );
            let layout = lay_out(&html, "");
            let (s, n) = (rects(&layout, "s")[0], rects(&layout, "n")[0]);
            assert!(right(s) <= n.x + 0.01, "{cell} {display}: {s:?} {n:?}");
            assert_eq!(texts(&layout)[0].1.height, LINE);
        }
    }
}

#[test]
fn nothing_wide_after_a_space_that_hangs_makes_no_line() {
    let css = "p { margin: 0; } .a { position: absolute; }";
    let ((text, _), _) = shrunk_and_wide("position: absolute", "<b>Note:</b> see below");
    for extra in [0.0, 1.0, 3.0, 5.0] {
        let width = text.width + extra;
        for (after, height) in [
            ("<a name=x></a> ", LINE),
            ("<i></i> next words", 2.0 * LINE),
        ] {
            let html =
                format!("<p id=t style=\"width: {width}px\"><b>Note:</b> see below {after}</p>");
            let layout = lay_out(&html, css);
            assert_eq!(rects(&layout, "t")[0].height, height, "{width} {after}");
            if let Some((last, at)) = texts_of(&layout, "t").last().filter(|_| height > LINE) {
                assert_eq!((last.as_str(), at.x), ("next words", 0.0), "{width}");
            }
        }
    }
    // A height of its own holds for an inline with a `<br>` in it.
    let layout = lay_out("<p id=t><a style=\"height: 20px\">foo<br> </a></p>", css);
    assert_eq!(rects(&layout, "t")[0].height, 20.0);
}

/// A cell that is laid out at two widths may take the paragraph out of the
/// last frame's box at the first: at the second it doesn't take that box,
/// which has a hole there now.
#[test]
fn a_box_that_lost_a_child_is_not_taken() {
    use mb_render::view::{self, StyleKeep};
    fonts();
    let sheet = [css::parse("p { height: 10px; margin: 0; }").unwrap()];
    let images = std::collections::HashMap::new();
    let page = |text: &str| {
        html::parse(&format!(
            "<html><body><table style=\"width: 390px\"><tr><td colspan=2><div style=\"overflow: hidden; display: flex\">{text}<div style=\"width: 30%\"><div style=\"width: 60px\"><p></p></div></div></div></td><td>Documentation Configuration</td></tr></table></body></html>"
        ))
        .unwrap()
    };
    let whole = |text: &str| {
        let state = style::InteractionState::default();
        view::build_document_view(&page(text), &sheet, 400, 300, None, &images, state).unwrap()
    };
    fn rects_of(b: &LayoutBox, out: &mut Vec<Rect>) {
        out.push(b.dimensions.content);
        b.children.iter().for_each(|child| rects_of(child, out));
    }
    let after = "https://example.com/a/b/c/d";
    let state = style::InteractionState::default();
    let updated = view::update_document_view(
        whole("Internationalization"),
        StyleKeep::No,
        &page(after),
        &sheet,
        400,
        300,
        None,
        &images,
        state,
    )
    .unwrap();
    let (mut got, mut fresh) = (Vec::new(), Vec::new());
    rects_of(&updated.view.layout_root, &mut got);
    rects_of(&whole(after).layout_root, &mut fresh);
    assert_eq!(got, fresh);
}

/// `body` laid out by the layout of ours.
fn legacy(body: &str, css: &str) -> LayoutBox {
    let html = format!("{body}<i style=\"position: absolute; top: 900px\">z</i>");
    lay_out(&html, css)
}

/// `body` laid out by taffy and by the layout of ours.
fn both_ways(body: &str, css: &str) -> [LayoutBox; 2] {
    [lay_out(body, css), legacy(body, css)]
}

#[test]
fn a_form_control_keeps_its_width_in_a_full_row() {
    let css = ".f { display: flex; gap: 8px; } nav { width: 300px; flex-shrink: 0; }";
    // A text field is as wide as its characters, 20 where it doesn't say, or
    // as it says. (42 is all the room there is.)
    for (control, width) in [
        ("<input type=checkbox id=a>", 13.0),
        ("<input id=a>", 150.0),
        ("<input id=a value=abc style=\"flex: 1\">", 150.0),
        ("<input type=range id=a>", 129.0),
        ("<input type=date id=a>", 110.0),
        ("<input type=color id=a>", 44.0),
        ("<input id=a size=4>", 42.0),
        ("<input id=a size=10>", 75.0),
        ("<input id=a size=60>", 150.0),
        ("<textarea id=a cols=10></textarea>", 75.0),
        ("<textarea id=a></textarea>", 150.0),
        ("<textarea id=a>abc</textarea>", 150.0),
        ("<input id=a style=\"width: 80px\">", 80.0),
        ("<input id=a style=\"max-width: 100px\">", 100.0),
        ("<input id=a style=\"min-width: 0\">", 42.0),
        ("<input id=a style=\"width: 100%\">", 42.0),
        ("<input id=a style=\"overflow: hidden\">", 42.0),
    ] {
        let html = format!("<div class=f style=\"width: 360px\"><nav>x</nav>{control}</div>");
        for layout in both_ways(&html, css) {
            let a = rects(&layout, "a")[0];
            assert!(close(a.width, width), "{control}: {a:?}");
        }
    }
    // A button and a select keep their words on one line, and no control is
    // over its label.
    let html = "<div class=f style=\"width: 200px\"><input type=checkbox id=a><span id=s style=\"white-space: nowrap\">Free shipping only</span><input type=submit value=\"Go now\" id=b><select id=c><option>Newest first</option></select></div>";
    for layout in both_ways(html, css) {
        let [a, s, b, c] = ["a", "s", "b", "c"].map(|id| rects(&layout, id)[0]);
        assert!(right(a) <= s.x && right(s) <= b.x && right(b) <= c.x);
        for (text, r) in texts(&layout) {
            assert!(r.height <= LINE + 0.01, "{text}: {r:?}");
        }
    }
}

#[test]
fn padded_columns_that_shrink_are_beside_each_other() {
    let css = ".f { display: flex; gap: 8px; } .p { width: 200px; padding: 0 10px; }";
    let html = "<div class=f style=\"width: 200px\"><div class=p id=a>Go now it</div><div class=p id=b>Go now it</div></div>";
    for layout in both_ways(html, css) {
        let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
        assert!(close(a.width, 76.0) && close(b.x, 114.0), "{a:?} {b:?}");
    }
    // A px `flex-basis` is of the content box, too.
    let html = html.replace("class=p", "style=\"flex: 0 0 60px; padding: 0 10px\"");
    for layout in both_ways(&html, css) {
        let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
        assert!(close(a.width, 60.0) && close(b.x, 98.0), "{a:?} {b:?}");
    }
    // And a percentage is of the containing block, with nothing taken off.
    for (style, width) in [
        ("width: 50%", 100.0),
        ("width: 150px; max-width: 100%", 150.0),
        ("width: 300px; max-width: 100%", 200.0),
        ("width: 100%; max-width: 190px", 190.0),
    ] {
        let html = format!(
            "<div style=\"width: 200px\"><div id=a style=\"{style}; padding: 0 20px\">Go now it</div></div>"
        );
        for layout in both_ways(&html, "") {
            let a = rects(&layout, "a")[0];
            assert!(close(a.width, width), "{style}: {a:?}");
        }
    }
}

#[test]
fn columns_up_to_their_content_give_way_like_auto_ones() {
    // The word of the other column is in it, the text of this one wraps.
    for (columns, long, word) in [
        ("1fr auto", "b", "a"),
        ("1fr minmax(80px, auto)", "b", "a"),
        ("minmax(0, max-content) 1fr", "a", "b"),
        ("fit-content(200px) 1fr", "a", "b"),
    ] {
        let css = format!(".g {{ display: grid; grid-template-columns: {columns}; gap: 12px; }}");
        let text = |id: &str| {
            if id == long {
                "Shipping and returns policy text"
            } else {
                "Internationalization"
            }
        };
        let html = format!(
            "<div class=g style=\"width: 320px\"><b id=a>{}</b><b id=b>{}</b></div>",
            text("a"),
            text("b")
        );
        for layout in both_ways(&html, &css) {
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(close(right(a) + 12.0, b.x), "{columns}: {a:?} {b:?}");
            assert!(right(b) <= 320.01, "{columns}: {b:?}");
            let of_word = texts_of(&layout, word);
            assert_eq!(of_word.len(), 1, "{columns}");
            assert!(of_word[0].1.width <= rects(&layout, word)[0].width + 0.02);
        }
    }
    // A control in such a column is under the text before it, not outside.
    let css = ".g { display: grid; grid-template-columns: 1fr auto; gap: 12px; }";
    let html = "<div class=g style=\"width: 320px\"><b>Documentation</b><span>Sort by <select><option>Newest first</option></select> <button id=a>Go</button></span></div>";
    for layout in both_ways(html, css) {
        let a = rects(&layout, "a")[0];
        assert!(right(a) <= 320.0, "{a:?}");
    }
}

/// A plain inline has no width, whatever it says (CSS 2.1 §10.2).
#[test]
fn a_word_wider_than_its_inline_says_is_not_over_the_next() {
    let table = "<table><tr><td><span style=\"width: 90px\">Manufacturer</span></td><td>Samsung</td></tr></table>";
    let item = "<li><a style=\"width: 80px\">Announcements</a></li><li><a style=\"width: 80px\">Documentation</a></li>";
    let menu = format!("<ul style=\"display: flex; padding: 0\">{item}</ul>");
    let floats = format!("<ul class=f>{item}</ul>");
    for html in [table, &menu, &floats] {
        for layout in both_ways(html, ".f li { float: left; }") {
            let (first, next) = (texts(&layout)[0].1, texts(&layout)[1].1);
            assert_eq!(first.height, LINE, "{html}");
            assert!(right(first) <= next.x + 0.02, "{html}: {first:?} {next:?}");
        }
    }
}

/// A menu that wraps does so in a column too, whatever its `max-width`.
#[test]
fn a_wrapping_row_with_a_limit_needs_one_item() {
    let items: String = [
        "Overview",
        "Photography",
        "Specifications",
        "Reviews",
        "Shipping",
    ]
    .map(|item| format!("<li style=\"padding: 2px 8px\">{item}</li>"))
    .concat();
    let menu = format!(
        "<ul id=a style=\"display: flex; flex-wrap: wrap; gap: 6px; max-width: 1200px; margin: 0 auto; padding: 0; list-style: none\">{items}</ul>"
    );
    for html in [
        format!(
            "<div style=\"width: 300px; display: grid; grid-template-columns: 1fr\">{menu}</div>"
        ),
        format!("<div style=\"width: 300px; display: flex\">{menu}</div>"),
        format!(
            "<div style=\"width: 400px; display: flex\"><div style=\"flex: 0 0 100px\">Side</div><div style=\"flex: 1\"><div>{menu}</div></div></div>"
        ),
    ] {
        for layout in both_ways(&html, "") {
            assert!(rects(&layout, "a")[0].width <= 300.01, "{html}");
        }
    }
}

/// A column that says how wide it is stays so with such a row in it
/// (css-flexbox §4.5, css-grid §6.6).
#[test]
fn a_column_of_its_own_width_holds_a_wrapping_row_with_a_limit() {
    let cards = "<div style=\"display: flex; flex-wrap: wrap; max-width: 1200px\"><div style=\"flex: 1 1 140px; max-width: 260px\"><div style=\"white-space: nowrap; overflow: hidden\">A rather long product name number one, and then some more of it</div></div></div>";
    for (row, item, width) in [
        (
            "display: flex; flex-wrap: wrap",
            "flex: 0 0 50%; max-width: 50%",
            200.0,
        ),
        ("display: flex", "width: 50%", 200.0),
        (
            "display: grid; grid-template-columns: repeat(2, minmax(0, 1fr))",
            "",
            200.0,
        ),
        ("display: grid; grid-template-columns: 120px 1fr", "", 120.0),
    ] {
        let html = format!(
            "<div style=\"width: 400px; {row}\"><div id=a style=\"{item}\"><p>Text</p>{cards}</div><div id=b style=\"{item}\">Other</div></div>"
        );
        for layout in both_ways(&html, "") {
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(close(a.width, width) && close(b.x, a.x + width), "{html}");
        }
    }
}

/// An item shares the room of its row from the width of its content, not from
/// its `max-width` (css-flexbox §9.2), and takes no more than that where the
/// row is as wide as its content.
#[test]
fn a_picture_with_a_limit_keeps_its_width_beside_long_text() {
    let picture = "<div id=a style=\"max-width: 140px\"><canvas width=2000 height=100 style=\"width: 100%\"></canvas></div>";
    let text = "The quick brown fox jumps over the lazy dog near the river. ".repeat(3);
    let html = format!(
        "<div style=\"width: 400px; display: flex; gap: 12px\">{picture}<p id=b>{text}</p></div><i>end</i>"
    );
    let layout = lay_out(&html, "");
    assert!(close(rects(&layout, "a")[0].width, 140.0));
    let row = format!("<div id=r style=\"display: flex\">{picture}<p id=b>Name</p></div>");
    for around in [
        "display: flex; flex-direction: column; align-items: center",
        "display: flex; justify-content: center",
    ] {
        let stiff = row.replace("max-width", "flex-shrink: 0; max-width");
        for html in [row.clone(), stiff, format!("<div>{row}</div>")] {
            let html = format!("<div style=\"width: 400px; {around}\">{html}</div>");
            for layout in both_ways(&html, "") {
                let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
                let row = rects(&layout, "r")[0];
                assert!(close(a.width, 140.0), "{html}");
                assert!(close(row.width, 140.0 + b.width), "{html}");
            }
        }
    }
}

/// The row in a box with its own width is not as wide as its content, wherever
/// that box is: its items are as wide as without what is around it.
#[test]
fn a_centred_box_of_its_own_width_lays_its_rows_out_as_any_other() {
    let row = "<div style=\"width: 320px\"><div style=\"display: flex; gap: 12px\"><div id=a style=\"max-width: 140px\">Acme Corporation International Holdings</div><div id=b><div>Order received and being prepared for delivery to your address</div><div>now</div></div></div></div>";
    let alone = rects(&lay_out(row, ""), "a")[0].width;
    for (shell, main) in [
        (
            "display: flex; flex-direction: column; align-items: center",
            "width: 100%",
        ),
        ("display: flex; flex-direction: column", "margin: 0 auto"),
        ("display: grid", "margin: 0 auto"),
    ] {
        let html = format!("<div style=\"{shell}\"><div style=\"{main}\">{row}</div></div>");
        let layout = lay_out(&html, "");
        assert!(close(rects(&layout, "a")[0].width, alone), "{html}");
    }
}

/// A column that wraps is as wide as its rows with their items within their
/// limits (css-flexbox §9.4).
#[test]
fn a_wrapping_column_counts_its_rows_within_their_limits() {
    let rows = "<div style=\"display: flex\"><div style=\"max-width: 100px; white-space: nowrap; overflow: hidden\">Acme Corporation International Holdings</div><div>3%</div></div>".repeat(3);
    let html = format!(
        "<div style=\"width: 400px\"><div style=\"display: flex; flex-flow: column wrap; height: 60px\">{rows}<div id=a>Last</div></div></div>"
    );
    let x = |html: &str| rects(&lay_out(html, ""), "a")[0].x;
    assert!(close(x(&html), x(&html.replace("max-width", "width"))));
}

/// What is as wide as its text on one line, or as its height says, keeps its
/// column that wide (css-flexbox §4.5).
#[test]
fn a_column_holds_what_does_not_get_narrower() {
    let tags = "<div style=\"display: flex; flex-wrap: wrap; max-width: 400px\"><div>Tag</div><div>New</div></div>";
    for wide in [
        "<h3 id=w style=\"width: max-content\">Winter sale starts today</h3>",
        "<div id=w style=\"height: 120px; aspect-ratio: 16/9\"></div>",
    ] {
        for around in [
            "display: flex",
            "display: grid; grid-template-columns: 1fr 1fr",
        ] {
            let html = format!(
                "<div style=\"width: 300px; {around}\"><div id=a style=\"flex: 1\">{wide}{tags}</div><p id=b style=\"flex: 1\">Some words</p></div>"
            );
            let layout = lay_out(&html, "");
            let (w, b) = (rects(&layout, "w")[0], rects(&layout, "b")[0]);
            assert!(w.width > 160.0 && right(w) <= b.x + 0.01, "{html}");
        }
    }
}

/// The least width of a box that wraps is that of its widest item, within the
/// limits of the item (css-flexbox §9.9.1), whatever has room beside it.
#[test]
fn a_column_needs_the_widest_item_of_what_wraps_in_it() {
    let links = [
        "Overview",
        "Order history",
        "Payment methods",
        "Notifications",
    ]
    .map(|link| format!("<li><a>{link}</a></li>"))
    .concat();
    let list = |more: &str| {
        format!(
            "<ul style=\"display: flex; flex-flow: column wrap; margin: 0; padding: 0; {more}\">{links}</ul>"
        )
    };
    let label = "<div style=\"display: flex; flex-wrap: wrap\"><div style=\"max-width: 120px; white-space: nowrap; overflow: hidden\">Free shipping worldwide and then some more words</div><b>Edit</b></div>";
    let button = "<div style=\"display: flex; flex-direction: column\"><p>Lamp</p><button style=\"width: 100%; white-space: nowrap\">Add to the shopping cart now</button></div>";
    for content in [&list(""), &list("height: 60px"), label, button] {
        for around in [
            "display: flex",
            "display: grid; grid-template-columns: 1fr 1fr",
        ] {
            let html = format!(
                "<div style=\"width: 340px; {around}\"><div id=a style=\"flex: 1\">{content}</div><p style=\"flex: 1\">Some words</p></div>"
            );
            for layout in both_ways(&html, "") {
                assert!(close(rects(&layout, "a")[0].width, 170.0), "{html}");
            }
        }
    }
}

/// A line ends before a wide opening bracket, after a Latin letter too (UAX
/// #14 LB30).
#[test]
fn a_line_ends_before_a_wide_bracket() {
    for (text, bracket) in [
        ("iPhone15ProMax（256GB）", '（'),
        ("Twenty「TwentyFive」", '「'),
    ] {
        let narrow = text.replace(bracket, "(");
        let html = format!("<div style=\"width: 130px\">{text}</div>");
        for layout in both_ways(&html, "") {
            let rows = texts(&layout);
            assert!(
                rows.iter().any(|(row, _)| row.starts_with(bracket)),
                "{rows:?}"
            );
        }
        let html = format!("<div style=\"width: 130px\">{narrow}</div>");
        for layout in both_ways(&html, "") {
            assert!(!texts(&layout).iter().any(|(row, _)| row.starts_with('(')));
        }
    }
}

/// Thai, Lao, Khmer and Burmese have no spaces between words: a row ends at
/// any syllable of theirs, never before a mark or a letter under another.
#[test]
fn text_without_spaces_between_words_wraps_at_its_syllables() {
    for text in [
        "มนุษย์ทั้งหลายเกิดมามีอิสระและเสมอภาคกันในเกียรติศักดิ์สิทธิ์",
        "ມະນຸດທຸກຄົນເກີດມາມີກຽດສັກສີ",
        "មនុស្សទាំងអស់កើតមកមានសេរីភាពនិងភាពស្មើៗគ្នា",
        "လူတိုင်းသည်တူညီလွတ်လပ်သောဂုဏ်သိက္ခာဖြင့်",
    ] {
        let html = format!(
            "<div style=\"width: 320px; display: grid; grid-template-columns: 1fr 1fr\"><div id=a>{text}</div><div id=b>Second</div></div>"
        );
        for layout in both_ways(&html, "") {
            assert!(close(rects(&layout, "a")[0].width, 160.0), "{text}");
            let rows = texts(&layout);
            let rows: Vec<_> = rows.iter().filter(|(_, r)| r.x < 160.0).collect();
            assert!(rows.len() > 1, "{text}");
            for (row, rect) in rows {
                assert!(right(*rect) <= 160.01, "{row}");
                let first = row.chars().next().unwrap();
                // Nor with a letter that ends a syllable or isn't said.
                for end in ["ธิ์", "ក៍", "ស់", "ង့်", "ည့်", "င်း"]
                {
                    assert!(!row.starts_with(end), "{row}");
                }
                assert!(
                    !matches!(first, '\u{e30}'..='\u{e3a}' | '\u{e45}'..='\u{e4e}' | '\u{eb0}'..='\u{ebc}' | '\u{ec8}'..='\u{ecd}' | '\u{17b4}'..='\u{17d3}' | '\u{102b}'..='\u{103e}'),
                    "{row}"
                );
            }
        }
    }
}

/// A field in a row that wraps needs its own width, not the one it has here
/// by default.
#[test]
fn a_wrapping_row_needs_a_field_at_its_own_width() {
    let form = "<form style=\"display: flex; flex-wrap: wrap\"><input style=\"flex: 1; min-width: 60px\"><button>Go</button></form>";
    let html = format!(
        "<div style=\"width: 340px; display: grid; grid-template-columns: 1fr 1fr\"><div id=a>{form}</div><div id=b>{form}</div></div>"
    );
    for layout in both_ways(&html, "") {
        for id in ["a", "b"] {
            assert!(close(rects(&layout, id)[0].width, 170.0));
        }
    }
}

/// What a row needs of an item that says how wide it is, or gets, is that
/// (css-flexbox §9.9.1), however long its text.
#[test]
fn a_row_counts_an_item_within_its_limits() {
    let cut = "overflow: hidden; white-space: nowrap; text-overflow: ellipsis";
    let title = "A rather long product name number one";
    for tag in ["div", "span"] {
        for says in [
            format!("max-width: 100px; {cut}"),
            format!("width: 100px; {cut}"),
            format!("flex: 0 0 100px; {cut}"),
            format!("flex: 0 1 100px; {cut}"),
            "flex: none; max-width: 100px; white-space: nowrap".to_string(),
            "flex: 0 0 200px; max-width: 100px; white-space: nowrap; min-width: 0".to_string(),
        ] {
            let row = format!(
                "<div style=\"display: flex; gap: 8px\"><{tag} id=a style=\"{says}\">{title}</{tag}><{tag}>New</{tag}></div>"
            );
            let columns = format!(
                "<div style=\"width: 390px; display: grid; grid-template-columns: 1fr 1fr; gap: 10px\"><div>{row}</div><div id=b>Shipped</div></div>"
            );
            let items = format!(
                "<div style=\"width: 390px; display: flex; gap: 10px\"><div style=\"flex: 1\">{row}</div><div id=b style=\"flex: 1\">Shipped</div></div>"
            );
            for html in [columns, items] {
                for layout in both_ways(&html, "") {
                    assert!(close(rects(&layout, "a")[0].width, 100.0), "{html}");
                    assert!(close(rects(&layout, "b")[0].x, 200.0), "{html}");
                }
            }
        }
    }
    // Boxes in the item, not just text.
    let row = format!(
        "<div style=\"display: flex; gap: 8px\"><div style=\"flex: 0 1 100px; min-width: 0\"><div style=\"{cut}\">{title}</div><div>Sold out</div></div><p>New</p></div>"
    );
    let html = format!(
        "<div style=\"width: 390px; display: flex; gap: 10px\"><div style=\"flex: 1\">{row}</div><div id=b style=\"flex: 1\">it</div></div>"
    );
    for layout in both_ways(&html, "") {
        assert!(close(rects(&layout, "b")[0].x, 200.0));
    }
    // A percentage limits nothing here; the px one beside it does.
    for item in [
        "<button id=a style=\"min-width: 160px; max-width: 100%\">Buy</button>",
        "<a id=a style=\"display: inline-block; min-width: 160px; max-width: 100%\">Buy</a>",
        "<div style=\"display: flex\"><p id=a style=\"flex: 0 0 160px; max-width: 100%\">Buy</p></div>",
    ] {
        let html = format!(
            "<div style=\"width: 300px; display: flex\"><div style=\"flex: 1\">{item}</div><div id=b style=\"flex: 2\">{title}</div></div>"
        );
        let plain = html.replace("; max-width: 100%", "");
        for (layout, plain) in both_ways(&html, "").iter().zip(&both_ways(&plain, "")) {
            assert!(close(rects(layout, "a")[0].width, 160.0), "{html}");
            let (next, wants) = (rects(layout, "b")[0].x, rects(plain, "b")[0].x);
            assert!(
                close(next, wants) && next >= 160.0,
                "{html}: {next} {wants}"
            );
        }
    }
    // A picture too, and a cell with such a row in it.
    let row = "<div style=\"display: flex; gap: 8px\"><img src=x width=400 height=200 style=\"max-width: 80px; height: auto; flex-shrink: 0\"><div>Shipped</div></div>";
    let html = format!(
        "<div style=\"width: 390px; display: flex; gap: 10px\"><div style=\"flex: 1\">{row}</div><div id=b style=\"flex: 1\">it</div></div>"
    );
    for layout in both_ways(&html, "") {
        assert!(close(rects(&layout, "b")[0].x, 200.0));
    }
    let html = format!(
        "<table style=\"width: 390px\"><tr><td><div style=\"display: flex; gap: 8px\"><span style=\"width: 120px; {cut}\">{title}</span><b>12 USD</b></div></td><td id=b>Free shipping on all orders over 50 dollars</td></tr></table>"
    );
    for layout in both_ways(&html, "") {
        assert!(rects(&layout, "b")[0].width > 150.0);
    }
}

#[test]
fn a_clamped_word_wider_than_its_box_is_cut_in_it() {
    let clamp = |lines: u32| {
        format!(
            "p {{ margin: 0; width: 140px; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: {lines}; overflow: hidden; }}"
        )
    };
    let word = "kubernetes_deployment_configuration.yaml";
    for text in [
        format!("See {word} for details of it"),
        format!("See <a>{word}</a> for details of it"),
    ] {
        let layout = lay_out(&format!("<p id=t>{text}</p>"), &clamp(2));
        assert_eq!(rects(&layout, "t")[0].height, 2.0 * LINE);
        let rows = texts_of(&layout, "t");
        let (cut, at) = rows
            .iter()
            .find(|(text, _)| text.contains('…'))
            .unwrap_or_else(|| panic!("{rows:?}"));
        assert!(cut.starts_with("kubernetes_") && at.y == LINE, "{rows:?}");
        assert!(right(*at) <= 140.01, "{rows:?}");
    }
    // Words that fit are cut where they were.
    let html = "<p id=t>We build tools that help teams ship better software every day</p>";
    let rows = texts_of(&lay_out(html, &clamp(2)), "t");
    assert!(
        rows.iter()
            .any(|(text, r)| text.ends_with('…') && right(*r) <= 140.01)
    );
}

#[test]
fn a_select_clips_an_option_wider_than_it() {
    let layout = lay_out(
        "<select id=a style=\"width: 70px\"><option>September</option></select>",
        "",
    );
    assert_eq!(texts(&layout).len(), 1);
    let images = std::collections::HashMap::new();
    let commands = render::build_display_list(&layout, &render::PaintContext::empty(&images));
    let edge = right(rects(&layout, "a")[0]) + 8.0;
    let mut clips = Vec::new();
    render::walk_commands(&commands, &mut |command| {
        if let render::DisplayCommand::ClipGroup(clip, _) = command {
            clips.push(right(*clip));
        }
    });
    assert!(clips.iter().any(|clip| *clip <= edge), "{clips:?}");
}

/// What a row can make narrower is so in the box around the row, too.
#[test]
fn a_box_is_no_wider_for_the_fields_in_its_row() {
    let css = "* { box-sizing: border-box; } p { margin: 0; }";
    let six = "<input size=1 maxlength=1>".repeat(6);
    let code = format!(
        "<div style=\"display: flex; justify-content: center\"><form id=f style=\"padding: 24px\"><div style=\"display: flex; gap: 8px\">{six}</div><button>Verify</button></form></div>"
    );
    let dates = "<div style=\"display: flex; justify-content: center\"><form id=f style=\"padding: 24px\"><div style=\"display: flex; gap: 8px\"><input type=date><input type=date></div></form></div>";
    let phone = "<div style=\"display: flex\"><label style=\"width: 70px\">Phone</label><div id=f style=\"flex: 1; display: flex\"><input type=tel size=4><input type=tel size=4><input type=tel size=4></div></div>";
    let cart = "<div style=\"display: grid; grid-template-columns: 80px 1fr auto\"><i>x</i><div style=\"display: flex\"><button>-</button><input size=2><button>+</button></div><b id=f>$129.00</b></div>";
    for html in [&code, dates, phone, cart] {
        let html = format!("<div style=\"width: 360px\">{html}</div>");
        for layout in both_ways(&html, css) {
            let f = rects(&layout, "f")[0];
            assert!(f.x >= 0.0 && right(f) <= 360.01, "{html}: {f:?}");
        }
    }
}

#[test]
fn a_field_of_automatic_width_has_its_own() {
    let css = "* { box-sizing: border-box; } p { margin: 0; } input { width: auto; }";
    // A checkbox is no text field.
    let html = "<div style=\"width: 360px; display: flex; gap: 8px\"><input type=checkbox id=a><p id=b>I agree to the terms of service and the privacy policy</p></div>";
    for layout in both_ways(html, css) {
        // (Its border is in the 13.)
        assert!(close(rects(&layout, "a")[0].width, 11.0));
        assert!(rects(&layout, "b")[0].x < 30.0);
    }
    // The padding text fields have doesn't make it wider.
    let html = "<label><input type=checkbox id=a style=\"padding: 12px 20px\">Remember me</label>";
    for layout in both_ways(html, css) {
        assert_eq!(rects(&layout, "a")[0].width, 0.0);
    }
    // A text field has it in the width of the row, and is not over the rest.
    let html = "<div style=\"width: 360px; display: flex; justify-content: flex-end\"><form style=\"display: flex; gap: 8px\"><input id=a type=text><button id=b>Search</button></form></div>";
    for layout in both_ways(html, css) {
        let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
        assert!(close(a.width, 150.0) && right(a) <= b.x, "{a:?} {b:?}");
        assert!(right(b) <= 360.01, "{b:?}");
    }
}

#[test]
fn a_basis_is_of_the_border_box_where_the_width_is() {
    let css = "* { box-sizing: border-box; } .b { display: flex; gap: 8px; } .b > * { flex: 0 0 100px; padding: 8px 12px; border: 1px solid; }";
    let html = "<div style=\"width: 390px; display: flex; justify-content: flex-end\"><div class=b id=b><button id=a>Cancel</button><button id=c>Save</button></div></div>";
    for layout in both_ways(html, css) {
        let [a, b, c] = ["a", "b", "c"].map(|id| rects(&layout, id)[0]);
        assert!(close(b.width, 208.0), "{b:?}");
        assert!(close(a.width, 74.0) && close(c.width, 74.0), "{a:?} {c:?}");
        assert!(right(c) + 13.0 <= 390.01, "{c:?}");
    }
    // In a column it isn't shorter than its content for that.
    let html = "<div style=\"width: 160px; display: flex; flex-direction: column\"><a id=a style=\"flex: 0 0 40px; padding: 10px 16px\">Account settings</a><a style=\"flex: 0 0 40px; padding: 10px 16px\">Billing</a></div>";
    for layout in both_ways(html, css) {
        let all = texts(&layout);
        assert!(
            all.windows(2)
                .all(|two| two[0].1.y + LINE <= two[1].1.y + 0.01),
            "{all:?}"
        );
    }
}

#[test]
fn a_min_width_of_words_keeps_the_longest_word() {
    let html = "<nav style=\"width: 390px\"><a>Overview</a><a>Specifications</a><a>Customer reviews</a><a>Questions</a><a>Related items</a></nav>";
    for min in ["max-content", "min-content", "fit-content"] {
        let css = format!("nav {{ display: flex; }} a {{ min-width: {min}; padding: 10px 16px; }}");
        for layout in both_ways(html, &css) {
            for pair in texts(&layout).windows(2) {
                let (first, next) = (pair[0].1, pair[1].1);
                assert!(
                    first.y < next.y || right(first) <= next.x,
                    "{min}: {pair:?}"
                );
            }
        }
    }
}

#[test]
fn a_shrunk_grid_has_all_its_columns_and_gaps() {
    // Each item has a column of its own.
    let html = "<div style=\"width: 800px\"><div style=\"width: fit-content\"><nav style=\"display: grid; grid-auto-flow: column; gap: 6px\"><div>Sign in</div><div>Two words here</div><div>Three</div></nav></div></div>";
    for (text, r) in texts(&lay_out(html, "")) {
        assert!(r.height <= LINE + 0.01, "{text}: {r:?}");
    }
    // A column is as wide as the widest in it, not as a row of them all.
    let nine = "<button>1</button>".repeat(9);
    let list = "<span>Order no.</span><b>20261223</b><span>Status</span><b>Shipped</b>";
    for (columns, items, gap) in [
        ("repeat(3, 60px)", &nine[..], 8.0),
        ("auto auto", list, 12.0),
    ] {
        let html = format!(
            "<div style=\"width: 800px; display: flex; justify-content: center\"><div id=g style=\"display: grid; grid-template-columns: {columns}; gap: {gap}px\">{items}</div></div>"
        );
        for layout in both_ways(&html, "") {
            let (g, all) = (rects(&layout, "g")[0], texts(&layout));
            let width = match columns {
                "auto auto" => all[0].1.width + gap + all[1].1.width,
                _ => 3.0 * 60.0 + 2.0 * gap,
            };
            assert!((g.width - width).abs() < 0.1, "{columns}: {g:?} {width}");
        }
    }
    // One over both columns takes nothing from the second where it fits.
    let html = "<div style=\"width: 800px; display: flex; justify-content: center\"><div id=g style=\"display: grid; grid-template-columns: auto auto; gap: 8px\"><b style=\"grid-column: span 2\">Internationalization</b><a>Two words here</a><a>Leave it here</a></div></div>";
    for layout in both_ways(html, "") {
        let (g, all) = (rects(&layout, "g")[0], texts(&layout));
        let width = all[1].1.width + 8.0 + all[2].1.width;
        assert!((g.width - width).abs() < 0.1, "{g:?} {width}");
        assert!(all.iter().all(|(_, r)| r.height <= LINE + 0.01), "{all:?}");
    }
    // Such an item is laid out in all the width of its columns.
    for columns in ["1fr auto", "auto 1fr", "200px auto"] {
        let html = format!(
            "<div style=\"width: 390px\"><div style=\"display: grid; grid-template-columns: {columns}\"><p style=\"grid-column: 1/-1; text-align: center\">Summary</p><span>Subtotal</span><b>$20.00</b></div></div>"
        );
        for layout in both_ways(&html, "") {
            let title = texts(&layout)[0].1;
            // (Two such columns take what is in them, where none is flexible.)
            let least = if columns == "200px auto" { 60.0 } else { 150.0 };
            assert!(title.x > least, "{columns}: {title:?}");
        }
    }
    // A column whose width has a limit in px has that much.
    let words = "<b>Weekly newsletter for developers</b>";
    for (columns, items, width) in [
        ("120px", words, 120.0),
        ("fit-content(120px)", words, 120.0),
        ("minmax(50px, 200px)", "<a>Docs</a>", 200.0),
    ] {
        let html = format!(
            "<div style=\"width: 800px; display: flex\"><div id=g style=\"display: grid; grid-template-columns: {columns}\">{items}</div></div>"
        );
        for layout in both_ways(&html, "") {
            let g = rects(&layout, "g")[0];
            assert!((g.width - width).abs() < 0.1, "{columns}: {g:?}");
        }
    }
    // On a float too the items of one row are side by side.
    let html = "<div id=g style=\"float: right; display: grid; grid-auto-flow: column; gap: 8px\"><a>Sign in</a><a>Sign up</a></div>";
    let layout = lay_out(html, "");
    let (g, all) = (rects(&layout, "g")[0], texts(&layout));
    assert!(
        all[0].1.y == all[1].1.y && close(right(all[1].1), right(g)),
        "{all:?}"
    );
    // The last column is empty, the gap before it is there.
    let html = "<div style=\"width: 360px; display: flex; justify-content: space-between\"><b>L</b><div id=g style=\"display: grid; grid-template-columns: auto auto; gap: 6px\"><a>Sign in to it</a></div></div>";
    for layout in both_ways(html, "") {
        let (g, text) = (rects(&layout, "g")[0], texts(&layout)[1].1);
        assert!(close(g.width, text.width + 6.0), "{g:?} {text:?}");
        assert!(text.height <= LINE + 0.01, "{text:?}");
    }
}

#[test]
fn a_table_in_a_row_keeps_its_least_width() {
    let row = "<tr><td>Name of thing</td><td>Status</td><td>Internationalization</td></tr>";
    let half = format!(
        "<div style=\"width: 1000px; display: flex; gap: 10px\"><table style=\"width: 400px; min-width: 50%\">{row}</table><div id=n style=\"flex: 1\">Side</div></div>"
    );
    assert!(close(rects(&lay_out(&half, ""), "n")[0].x, 510.0));
    let bordered = format!(
        "<div style=\"width: 320px; display: flex; gap: 10px\"><div>Side</div><table style=\"width: 300px; min-width: 60px; border: 1px solid\">{row}</table><div id=n>After</div></div>"
    );
    let layout = lay_out(&bordered, "");
    let word = texts(&layout)
        .into_iter()
        .find(|(text, _)| text.contains("Internat"));
    assert!(right(word.unwrap().1) <= rects(&layout, "n")[0].x);
    // Neither `overflow` nor `min-width` lets it be narrower.
    for style in [
        "width: 100%; overflow: hidden",
        "width: 100%; min-width: 0; border: 1px solid",
        "overflow: hidden",
        "min-width: 0",
    ] {
        for around in [
            "display: flex",
            "display: grid; grid-template-columns: 1fr 100px",
        ] {
            let html = format!(
                "<div style=\"width: 250px; {around}\"><table style=\"{style}\">{row}</table><div id=n style=\"flex: none; width: 100px\">After</div></div>"
            );
            let layout = lay_out(&html, "");
            let all = texts(&layout);
            let word = all.iter().find(|(text, _)| text.contains("Internat"));
            let next = rects(&layout, "n")[0].x;
            assert!(right(word.unwrap().1) <= next, "{style} {around}: {all:?}");
        }
    }
}

#[test]
fn a_grid_column_has_room_for_what_its_items_say() {
    // An item's `min-width` is the least of its column.
    let cards = "<div id=a style=\"min-width: 140px\"><h4>Keyboard</h4></div><div id=b style=\"min-width: 140px\"><h4>Mouse</h4></div><div id=c style=\"min-width: 140px\"><h4>Screen</h4></div>";
    let html = format!(
        "<div style=\"width: 300px; display: grid; grid-auto-flow: column; gap: 12px\">{cards}</div>"
    );
    for layout in both_ways(&html, "") {
        let x = ["a", "b", "c"].map(|id| rects(&layout, id)[0].x);
        assert!(
            close(x[1] - x[0], 152.0) && close(x[2] - x[1], 152.0),
            "{x:?}"
        );
    }
    // A column takes no more than its px maximum.
    let html = "<div style=\"width: 1000px; display: grid; grid-template-columns: 1fr minmax(auto, 400px) 1fr\"><div id=a style=\"grid-column: 2\"><h4>Title</h4><pre style=\"overflow-x: auto\">let value = compute(it); let value = compute(it); let value = compute(it); let value = compute(it);</pre></div></div>";
    for layout in both_ways(html, "") {
        let a = rects(&layout, "a")[0];
        assert!(close(a.width, 400.0) && close(a.x, 300.0), "{a:?}");
    }
    // One over all of them leaves a column its px maximum.
    for (columns, width) in [("minmax(200px, 300px) auto", 300.0), ("300px auto", 300.0)] {
        let html = format!(
            "<div style=\"width: 900px; display: grid; grid-template-columns: {columns}\"><p style=\"grid-column: 1/-1\">This page lists every setting of the account, the notifications it sends and the devices that are signed in, and says how long each one is kept.</p><div id=a>Profile</div><div>Email</div></div>"
        );
        for layout in both_ways(&html, "") {
            let a = rects(&layout, "a")[0];
            assert!(close(a.width, width), "{columns}: {a:?}");
        }
    }
    // What a `fit-content()` column doesn't take of its width, another does.
    let html = "<div style=\"width: 900px; display: grid; grid-template-columns: auto fit-content(120px)\"><h4 style=\"grid-column: 1/-1\">The complete guide to the layout algorithms of the web platform</h4><p>Short text</p><div>Related links and other things to read next week</div></div>";
    for layout in both_ways(html, "") {
        let title = texts(&layout)[0].1;
        assert!(title.height <= LINE + 0.01, "{title:?}");
    }
    // A box as wide as a grid counts the columns it makes by itself.
    let items = "<div>Total orders</div><div>1,234 this week</div><div>New customers</div><div>56 this week</div>";
    let placed = "<div>Name</div><div style=\"grid-column: 2\">Email address here</div>";
    for (style, items, columns) in [
        (
            "grid-auto-flow: column; grid-template-rows: auto auto",
            items,
            2,
        ),
        (
            "grid-auto-flow: column; grid-auto-columns: max-content",
            items,
            4,
        ),
        ("grid-template-columns: auto", placed, 2),
        (
            "grid-auto-flow: column; grid-template-rows: auto auto; grid-template-columns: auto auto",
            items,
            2,
        ),
        ("", placed, 2),
        ("", items, 1),
    ] {
        let html = format!(
            "<div id=w style=\"width: fit-content\"><div style=\"display: grid; gap: 8px; {style}\">{items}</div></div>"
        );
        let layout = lay_out(&html, "");
        let all = texts(&layout);
        assert!(all.iter().all(|(_, r)| r.height <= LINE + 0.01), "{all:?}");
        let mut starts: Vec<f32> = all.iter().map(|(_, r)| r.x).collect();
        starts.sort_by(f32::total_cmp);
        starts.dedup();
        assert_eq!(starts.len(), columns, "{style}: {all:?}");
        let end = all.iter().map(|(_, r)| right(*r)).fold(0.0, f32::max);
        assert!(
            (right(rects(&layout, "w")[0]) - end).abs() < 0.6,
            "{style}: {all:?}"
        );
    }
    // (The legacy layout stacks the ones in two rows: as wide as the widest.)
    let links = "<a>Products</a><a>Documentation</a><a>Pricing</a>";
    for (style, is_a_row) in [
        ("grid-template-rows: auto auto", false),
        ("grid-auto-columns: max-content", true),
    ] {
        let html = format!(
            "<div style=\"display: flex\"><p style=\"flex: 1\">Text</p><div id=g style=\"display: grid; grid-auto-flow: column; {style}\">{links}</div></div>"
        );
        for layout in both_ways(&html, "") {
            let texts = texts(&layout);
            let widths = texts[1..4].iter().map(|(_, r)| r.width);
            let width = if is_a_row {
                widths.sum::<f32>()
            } else {
                widths.fold(0.0, f32::max)
            };
            let g = rects(&layout, "g")[0];
            assert!((g.width - width).abs() < 0.3, "{style}: {g:?} {width}");
        }
    }
    // One over some of the `fr` columns fits them, whatever the others hold.
    let html = "<div style=\"width: 760px; display: flex\"><div id=g style=\"display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px\"><a style=\"grid-column: span 2\">Getting started with the platform</a><a>Docs</a></div></div>";
    for layout in both_ways(html, "") {
        let (g, all) = (rects(&layout, "g")[0], texts(&layout));
        assert!(all[0].1.height <= LINE + 0.01, "{all:?}");
        let share = (all[0].1.width - 8.0) / 2.0;
        assert!(close(g.width, share * 3.0 + 16.0), "{g:?} {all:?}");
    }
    // The columns are as wide as `grid-auto-columns` says, more than there is room.
    let html = format!(
        "<div style=\"width: 300px; display: grid; grid-auto-flow: column; grid-auto-columns: 200px\">{cards}</div>"
    );
    for layout in both_ways(&html, "") {
        assert!(close(rects(&layout, "b")[0].width, 200.0));
    }
}

#[test]
fn a_row_s_items_keep_their_padding_and_share_from_their_content() {
    for min in ["auto", "0", "10px"] {
        let html = format!(
            "<div style=\"width: 320px; display: flex; gap: 8px\"><div id=a style=\"min-width: {min}; box-sizing: border-box; overflow: hidden; white-space: nowrap; padding: 8px 12px\">Long title of the file being viewed</div><div id=b style=\"flex: none; width: 310px\">Download</div></div>"
        );
        for layout in both_ways(&html, "") {
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(
                close(a.width, 0.0) && close(b.x, 32.0),
                "{min}: {a:?} {b:?}"
            );
        }
    }
    // The free room is shared from the content, `min-width` only limits it.
    let html = "<div style=\"width: 390px; display: flex\"><div id=a style=\"flex: 1 1 auto; min-width: 100px\">OK</div><div id=b style=\"flex: 1 1 auto; min-width: 100px\">Save all changes</div></div>";
    let layout = lay_out(html, "");
    let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
    let all = texts(&layout);
    let text = all[1].1.width - all[0].1.width;
    assert!(close(b.width - a.width, text), "{a:?} {b:?} {text}");
}

#[test]
fn a_date_or_phone_number_breaks_after_its_hyphens() {
    let rows = |html: &str, css: &str| {
        both_ways(html, css).map(|layout| {
            let all = texts(&layout).into_iter().map(|(text, _)| text);
            all.filter(|text| text != "z").collect::<Vec<_>>()
        })
    };
    let four = "<div>2026-12-23</div>".repeat(4);
    let html = format!("<div style=\"width: 240px; display: flex\">{four}</div>");
    for layout in both_ways(&html, "div div { width: 25% }") {
        let all = texts(&layout);
        let ends = |at: usize| (at / 2) as f32 * 60.0 + 60.0;
        for (at, (text, rect)) in all.iter().filter(|(text, _)| text != "z").enumerate() {
            assert_eq!(text, ["2026-", "12-23"][at % 2]);
            assert!(right(*rect) <= ends(at), "{all:?}");
        }
    }
    let phone = "<b style=\"display: block; width: 90px\">02-1234-5678</b>";
    for rows in rows(phone, "") {
        assert_eq!(rows, ["02-1234-", "5678"]);
    }
    // A minus sign stays with its number.
    let minus = "<p style=\"width: 1px\">at -5 (-10%) x--7</p>";
    for rows in rows(minus, "") {
        assert_eq!(rows, ["at", "-5", "(-10%)", "x--7"]);
    }
    // No row ends in a box as wide as the text.
    for text in ["2026-12-23", "Tel. 010-1111-7777", "A-1 A-4 A-7"] {
        let html = format!("<div style=\"display: flex\"><b id=b>{text}</b><i>x</i></div>");
        for rows in rows(&html, "") {
            assert_eq!(rows, [text, "x"]);
        }
    }
    // Text that keeps its newlines is painted in the rows it was given.
    let html = "<pre id=b style=\"width: 90px; white-space: pre-wrap\">02-1234-5678</pre>";
    for layout in both_ways(html, "") {
        assert!(close(rects(&layout, "b")[0].height, 2.0 * LINE));
    }
    let measure = mb_render::render::measure_text_wrap;
    let (row, rows) = measure("02-1234-5678", 16.0, Some(90.0));
    assert_eq!(rows, 2);
    // (A font may have another hyphen between digits.)
    assert!((row - width_of("02-1234-")).abs() < 1.0, "{row}");
}

#[test]
fn a_text_beside_an_item_is_as_tall_as_its_rows() {
    let row = |label: &str, value: &str| {
        format!(
            "<div style=\"display: flex; justify-content: space-between\">{label}<span>{value}</span></div>"
        )
    };
    let html = format!(
        "<div style=\"width: 260px\">{}{}{}</div>",
        row("Estimated shipping and handling fee", "$1,234.00"),
        row("Total before tax and import charges", "$12,345.00"),
        row("Tax", "$0")
    );
    for layout in both_ways(&html, "") {
        let y = |word: &str| {
            let mut all = texts(&layout).into_iter();
            all.find(|(text, _)| text.starts_with(word)).unwrap().1.y
        };
        assert!(close(y("Total") - y("Estimated"), 2.0 * LINE));
        assert!(close(y("Tax") - y("Total"), 2.0 * LINE));
    }
    // One row is a glyph row, whatever the line's height.
    let html = "<div style=\"line-height: 2; display: flex\">Tax<i></i></div>";
    for layout in both_ways(html, "") {
        assert!(close(texts(&layout)[0].1.height, LINE));
    }
    // A kept newline ends its row; it is no row of its own.
    for (keeps, text, rows) in [
        ("pre-wrap", "Hello\n", 1.0),
        ("pre-wrap", "One\nTwo\n", 2.0),
        ("pre-wrap", "One\n\nTwo", 3.0),
        ("pre-line", "Hello  \n    ", 1.0),
        ("pre-line", "One\n  Two\n  ", 2.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; white-space: {keeps}\">{text}</div><p style=\"margin: 0\">After</p>"
        );
        for layout in both_ways(&html, "") {
            let mut all = texts(&layout).into_iter();
            let after = all.find(|(text, _)| text == "After").unwrap().1.y;
            assert!(close(after, rows * LINE), "{text:?}: {after}");
        }
    }
}

/// A cell of `width: 30%` takes that much of the table and leaves the rest to
/// the others, whatever in them gives way (`img { max-width: 100% }`).
#[test]
fn a_column_of_a_percentage_leaves_the_rest_to_the_others() {
    let widths = |table: &str, cells: &str| {
        let html = format!("<table style=\"width: 800px\" {table}><tr>{cells}</tr></table>");
        let layout = lay_out(&html, "table { border-spacing: 0; } td { padding: 0; }");
        ["a", "b", "c"]
            .iter()
            .filter_map(|id| rects(&layout, id).first().map(|r| r.width.round()))
            .collect::<Vec<_>>()
    };
    let image = "<img width=500 height=300 style=\"max-width: 100%; height: auto\">";
    let button = "<button style=\"max-width: 100%\">OK</button>";
    let name = "<td id=a style=\"width: 30%\">Name</td>";
    for inside in [image, button, "some words", ""] {
        let cells = format!("{name}<td id=b>{inside}</td>");
        assert_eq!(widths("", &cells), [240.0, 560.0], "{inside}");
        let cells = format!("{name}<td id=b style=\"width: 100px\">px</td><td id=c>{inside}</td>");
        assert_eq!(widths("", &cells), [240.0, 100.0, 460.0], "{inside}");
    }
    // The image is as wide as it is, or as its column.
    for (percent, width) in [("25%", 500.0), ("50%", 400.0)] {
        let html = format!(
            "<table style=\"width: 800px\"><tr><td style=\"width: {percent}\">Name</td><td><b id=i style=\"display: block\">{image}</b></td></tr></table>"
        );
        let layout = lay_out(&html, "table { border-spacing: 0; } td { padding: 0; }");
        let height = rects(&layout, "i")[0].height;
        assert!(close(height, width * 0.6), "{percent}: {height}");
    }
    // What two columns ask for together, no more than the whole, and none
    // narrower than its longest word.
    let over_two = format!(
        "<td colspan=2 style=\"width: 50%\">Title</td><td>{image}</td></tr><tr><td id=a>1</td><td id=b>1</td><td id=c>1</td>"
    );
    assert_eq!(widths("", &over_two), [200.0, 200.0, 400.0]);
    let whole = "<td id=a style=\"width: 100%\">Name</td><td id=b>Documentation on it</td>";
    let [a, b] = widths("", whole)[..] else {
        panic!()
    };
    assert!(a + b == 800.0 && (80.0..160.0).contains(&b), "{a} {b}");
}

/// A text that may break anywhere is still as wide as a letter of it.
#[test]
fn a_text_that_breaks_anywhere_keeps_the_width_of_a_letter() {
    for breaks in ["word-break: break-all", "overflow-wrap: anywhere"] {
        for (text, widest) in [("Total", "T"), ("mill", "m")] {
            let least = width_of(widest) - 1.0;
            let html = format!(
                "<div style=\"display: flex; width: 200px; {breaks}\"><b id=t style=\"font-weight: 400\">{text}</b><i id=u style=\"white-space: nowrap\">Delivered on 2026-12-23, thank you very much</i></div>"
            );
            for layout in both_ways(&html, "") {
                let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
                assert!((least..least + 3.0).contains(&t.width), "{breaks}: {t:?}");
                assert!(close(u.x, right(t)), "{breaks}: {t:?} {u:?}");
            }
        }
    }
}

/// A share that isn't a plain percentage, one narrower than what is in it,
/// and a table that is only as wide as its content.
#[test]
fn a_column_of_a_percentage_has_room_for_its_content() {
    let css = "table { border-spacing: 0; } td { padding: 0; }";
    let widths = |html: &str, width: f32| {
        let html = format!("<div style=\"width: {width}px\">{html}</div>");
        let layout = lay_out(&html, css);
        ["a", "b"].map(|id| rects(&layout, id)[0])
    };
    let long = "The quick brown fox jumps over the lazy dog and on ".repeat(3);
    for (share, width) in [
        ("min(200px, 40%)", 144.0),
        ("clamp(80px, 30%, 100px)", 100.0),
        ("calc(100% - 200px)", 160.0),
        ("calc(300px - 50%)", 120.0),
    ] {
        let html = format!(
            "<table style=\"width: 100%\"><tr><td id=a style=\"width: {share}\">Name of it</td><td id=b>{long}</td></tr></table>"
        );
        let [a, b] = widths(&html, 360.0);
        assert!(close(a.width, width), "{share}: {a:?}");
        assert!(close(right(b), 360.0), "{share}: {b:?}");
    }
    // What is left over goes by what they ask for, not by what they hold.
    let html = "<table style=\"width: 100%\"><tr><td id=a style=\"width: 1%; white-space: nowrap\">Order number</td><td id=b style=\"width: 20%\">Name</td></tr></table>";
    let [a, b] = widths(html, 800.0);
    assert!(a.width < 160.0 && close(right(b), 800.0), "{a:?} {b:?}");
    // Columns that all ask for a share have it, whatever is in them.
    let html = "<table style=\"width: 100%\"><tr><td id=a style=\"width: 50%\">This is the longer description of the item, a sentence of it</td><td id=b style=\"width: 50%\">Short</td></tr></table>";
    let [a, b] = widths(html, 700.0);
    assert!(
        close(a.width, 350.0) && close(b.width, 350.0),
        "{a:?} {b:?}"
    );
    // Nor does it matter whether the share is a small one.
    let html = "<table style=\"width: 100%\"><tr><td id=a style=\"width: 1%\">No</td><td id=b>Title</td></tr></table>";
    let [a, _] = widths(html, 1200.0);
    assert!(a.width < 40.0, "{a:?}");
    // A box wider than the table makes nothing in it wrap.
    let html = "<div style=\"float: left\"><h4 style=\"margin: 0\">Thank you for the order that you made</h4><table><tr><td id=a style=\"width: 20%\">Order number</td><td id=b style=\"white-space: nowrap\">2026-12-24 12:30</td></tr></table></div>";
    let [a, _] = widths(html, 600.0);
    assert_eq!(a.height, LINE, "{a:?}");
    // Nor do px that are too few for what is in their own cell.
    for px in [
        "<td style=\"width: 60px; white-space: nowrap\">2026-12-24 12:30</td>",
        "<td style=\"width: 40px\">Delivered</td>",
    ] {
        for share in ["", "width: 20%"] {
            let table = format!(
                "<table><tr><td id=a style=\"{share}\">Order number</td>{px}<td id=b>Seoul office</td></tr></table>"
            );
            for html in [
                format!("<div style=\"float: left\">{table}</div>"),
                format!("<table><tr><td>{table}</td><td>x</td></tr></table>"),
            ] {
                let [a, b] = widths(&html, 600.0);
                assert_eq!((a.height, b.height), (LINE, LINE), "{html}");
            }
        }
    }
    // Shrunk to its content, nothing in it wraps.
    for (first, second) in [
        (
            "Order number",
            "<i style=\"white-space: nowrap\">Delivered on 2026-12-24</i>",
        ),
        ("Order number", "<img width=100 height=9>"),
        ("Order number of it", "x"),
    ] {
        let table = |style: &str| {
            format!(
                "<table style=\"{style}\"><tbody><tr><td id=a style=\"width: 20%\">{first}</td><td id=b>{second}</td></tr><tr><td>1</td><td>some more words</td></tr></tbody></table>"
            )
        };
        for html in [
            table("float: left"),
            format!("<div style=\"float: left\">{}</div>", table("width: 100%")),
            format!(
                "<div style=\"display: flex\"><div>{}</div></div>",
                table("width: 100%")
            ),
            format!("<div style=\"position: absolute\">{}</div>", table("")),
            format!("<div style=\"display: flex\">{}</div>", table("")),
            format!("<div style=\"float: left\">{}</div>", table("")),
            format!("<div style=\"display: inline-block\">{}</div>", table("")),
        ] {
            let [a, b] = widths(&html, 600.0);
            assert_eq!(a.height, LINE, "{html}: {a:?}");
            assert!(right(b) < 500.0, "{html}: {b:?}");
        }
    }
}

/// On a line that doesn't wrap, what gets narrower by itself still does: a
/// picture of a percentage, and a box or an inline that wraps again.
#[test]
fn what_gives_way_in_a_box_that_does_not_wrap_does() {
    let picture = "<img width=400 height=40 style=\"max-width: 100%\">";
    let long = "Long title of the product that needs more than a line of room here";
    let block = format!(
        "<i style=\"display: inline-block; height: 80px\"></i><span style=\"display: inline-block; white-space: normal\">{long}</span>"
    );
    let inline = format!("A <span style=\"white-space: normal\">{long}</span>");
    for inside in [
        picture,
        &format!("<b>{picture}</b>"),
        &format!("{picture}<br>x"),
        &block,
        &inline,
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 360px\"><a id=t style=\"white-space: nowrap\">{inside}</a><button id=u>Menu</button></div>"
        );
        for layout in both_ways(&html, "") {
            let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
            assert!(t.width > 200.0 && right(u) <= 360.5, "{html}: {t:?} {u:?}");
        }
        let html = format!(
            "<div style=\"width: 300px\"><div id=t style=\"float: left; white-space: nowrap\">{inside}</div></div>"
        );
        let t = rects(&lay_out(&html, ""), "t")[0];
        assert!(t.width <= 300.5, "{html}: {t:?}");
    }
    // The rest of the line keeps its width.
    let html = format!(
        "<div style=\"width: 100px\"><div id=t style=\"float: left; white-space: nowrap\">The quick brown fox {picture}</div></div>"
    );
    let t = rects(&lay_out(&html, ""), "t")[0];
    let words = width_of("The quick brown fox");
    assert!((words..words + 10.0).contains(&t.width), "{t:?}");
}

/// Each line of a box that doesn't wrap counts by itself, wherever its `<br>`
/// is, and as a whole beside blocks and what is out of the flow too.
#[test]
fn each_line_of_a_box_that_does_not_wrap_counts() {
    let css = "img { max-width: 100%; } #t { white-space: nowrap; } p { margin: 0; }";
    let price = "12,000 won (sold out)";
    let flex = "<a style=\"display: flex; flex-direction: column\"><b>icon</b><span>Shopping cart</span></a>";
    for (inside, least, most) in [
        (
            format!("<a><img width=100 height=60><br>{price}</a>"),
            130.0,
            190.0,
        ),
        (
            format!("<a>{price}<br><b><img width=100 height=60></b></a>"),
            130.0,
            190.0,
        ),
        (
            format!("<a><img width=400 height=60><br>{price}</a>"),
            130.0,
            250.0,
        ),
        (
            "<b>John Smith</b> <span>2 hours ago</span><div>Seoul</div>".to_string(),
            150.0,
            210.0,
        ),
        (
            "<a>Shop</a> <span>new</span> <b>and more</b><ul style=\"position: absolute\"></ul>"
                .to_string(),
            100.0,
            170.0,
        ),
        // An `<a>` that is a flex column has its items one below another.
        (flex.to_string(), 80.0, 125.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 320px\"><div id=t>{inside}</div><p id=u>Some longer comment text from the person that wraps on many lines here</p></div>"
        );
        for layout in both_ways(&html, css) {
            let (t, u) = (rects(&layout, "t")[0], rects(&layout, "u")[0]);
            assert!((least..most).contains(&t.width), "{html}: {t:?}");
            assert!(close(u.x, right(t)), "{html}: {t:?} {u:?}");
        }
    }
}

/// With nothing in it that gets narrower, a box that doesn't wrap never does:
/// an inline that is laid out as one box keeps the spaces of its texts.
#[test]
fn a_box_that_does_not_wrap_is_as_wide_as_its_lines() {
    let css = "sup { font-size: 10px; } .out { position: absolute; width: 1px; height: 1px; overflow: hidden; }";
    let hidden = "<i class=out>post</i>";
    for inside in [
        format!("<a>Edit {hidden}</a> <a>Share {hidden}</a> <a>Copy {hidden}</a> <a>Delete</a>"),
        "Main hall<sup> 1) </sup>and garden<sup> 2) </sup>area".to_string(),
        format!(
            "<a style=\"position: relative; margin-right: 10px\">Inbox {hidden}</a><a>Cart</a>"
        ),
        format!("<a><b>Edit </b>{hidden}<span> now</span></a>on"),
        format!(
            "<span style=\"display: inline-block; padding: 2px\"><b>Go {hidden}</b></span><button>Now</button>"
        ),
        format!("<a>One <br>or the other {hidden}</a>two"),
    ] {
        let width = |outer: &str| {
            let html = format!(
                "<div style=\"{outer}\"><div id=t style=\"white-space: nowrap\">{inside}</div><p style=\"margin: 0\">The quick brown fox jumps over the lazy dog</p></div>"
            );
            both_ways(&html, css).map(|layout| rects(&layout, "t")[0].width)
        };
        let room = width("display: flex; width: 2000px");
        let none = width("display: flex; width: 60px");
        assert!(room[0] > 60.0, "{inside}: {room:?}");
        for (room, none) in room.into_iter().zip(none) {
            assert!(close(room, none), "{inside}: {room} {none}");
        }
    }
}

/// What is stacked in a cell that doesn't wrap isn't on one line, so it
/// doesn't add up in the least width of the table.
#[test]
fn a_cell_that_does_not_wrap_stacks_what_is_stacked_in_it() {
    let css = "table { border-spacing: 0; } td { padding: 8px; white-space: nowrap; } .u { display: flex; flex-direction: column; } .g { display: grid; grid-template-columns: auto auto; } .w { display: flex; flex-wrap: wrap; }";
    let pair = "<b>Kim Chulsoo</b><small>chulsoo.kim@example.com</small>";
    for inside in [
        format!("<div class=u>{pair}</div>"),
        format!("<div style=\"display: flex; gap: 8px\"><img width=32 height=32><div class=u>{pair}</div></div>"),
        format!("<div class=g>{pair}{pair}</div>"),
        "<div class=w><button>Edit it now</button><button>Delete it for good</button><button>Share it</button></div>".to_string(),
    ] {
        let table = format!("<table style=\"width: 100%\"><tr><td>{inside}</td><td id=t>2026-12-25</td></tr></table>");
        let grid = format!("<div style=\"display: grid; width: 700px; grid-template-columns: 1fr 200px\"><div>{table}</div><p id=t2 style=\"margin: 0\">Side</p></div>");
        for layout in both_ways(&format!("<div style=\"width: 480px\">{table}</div>"), css) {
            let end = right(rects(&layout, "t")[0]);
            assert!(end <= 480.5, "{inside}: {end}");
        }
        for layout in both_ways(&grid, css) {
            let side = rects(&layout, "t2")[0];
            assert!(close(side.x, 500.0), "{inside}: {side:?}");
        }
    }
}

/// The room a table has left goes to the columns without a width; those with
/// one keep it, or grow together where there are no others.
#[test]
fn a_column_of_a_width_keeps_it_in_a_wider_table() {
    let css = "table { border-spacing: 0; width: 100%; } td { padding: 0; }";
    let board = "<table><tr><td style=\"width: 50px\">No</td><td>Subject</td><td style=\"width: 80px\">Date</td></tr><tr><td>2</td><td>Please read this before posting</td><td>2026-12-25</td></tr></table>";
    let shares = board.replace("50px", "10%").replace("80px", "15%");
    for inside in [board, &shares, "Short", ""] {
        let html = format!(
            "<div style=\"width: 1000px\"><table><tr><td id=a style=\"width: 180px\">Free board</td><td id=gap style=\"width: 20px\"></td><td id=b>{inside}</td></tr></table></div>"
        );
        let layout = lay_out(&html, css);
        let widths = ["a", "gap", "b"].map(|id| rects(&layout, id)[0].width.round());
        assert_eq!(widths, [180.0, 20.0, 800.0], "{inside}");
    }
    let html = "<div style=\"width: 900px\"><table><tr><td id=a style=\"width: 200px\">a</td><td id=b style=\"width: 100px\">b</td></tr></table></div>";
    let layout = lay_out(html, css);
    let widths = ["a", "b"].map(|id| rects(&layout, id)[0].width.round());
    assert_eq!(widths, [600.0, 300.0]);
}

/// Shares beside gap columns, and what a cell over several columns asks for.
#[test]
fn shares_and_spanning_cells_leave_the_other_columns_theirs() {
    let css = "table { border-spacing: 0; width: 100%; } td { padding: 0; }";
    let long =
        "The company was founded in 1998 and makes small parts for bicycles and cars in Korea";
    let widths = |width: f32, rows: &str| {
        let html = format!("<div style=\"width: {width}px\"><table>{rows}</table></div>");
        let layout = lay_out(&html, css);
        let of = |id: &str| rects(&layout, id).first().map(|r| r.width.round());
        ["a", "b", "c", "d", "e"]
            .iter()
            .filter_map(|id| of(id))
            .collect::<Vec<_>>()
    };
    let cell = |id: &str, width: &str, inside: &str| {
        format!("<td id={id} style=\"width: {width}\">{inside}</td>")
    };
    // A share takes nothing from another one, whatever is between them.
    let gap = |inside: &str| cell("b", "20px", inside);
    let two = |a: &str, c: &str| cell("a", a, long) + &gap("") + &cell("c", c, "Call us");
    assert_eq!(
        widths(1000.0, &format!("<tr>{}</tr>", two("50%", "50%"))),
        [490.0, 20.0, 490.0]
    );
    assert_eq!(
        widths(1000.0, &format!("<tr>{}</tr>", two("30%", "70%"))),
        [294.0, 20.0, 686.0]
    );
    let halves = cell("a", "50%", long) + &cell("b", "50%", "Call us");
    assert_eq!(
        widths(
            1000.0,
            &format!("<tr><td colspan=3>x</td></tr><tr>{halves}</tr>")
        ),
        [500.0, 500.0]
    );
    // The width of a cell over several columns is not the least they have.
    for width in ["500px", "760px"] {
        let rows = format!(
            "<tr><td colspan=2 id=e style=\"width: {width}\">Title</td></tr><tr><td id=a>a</td><td id=b>b</td></tr>"
        );
        let all = widths(360.0, &rows);
        assert_eq!((all[0] + all[1], all[2]), (360.0, 360.0), "{width}");
    }
    // Its share is split by what is in the columns.
    let rows = "<tr><td colspan=2 style=\"width: 100%\">My home page</td></tr><tr><td id=a>Menu</td><td id=b><img width=600 height=20></td></tr>";
    let all = widths(1000.0, rows);
    assert!(all[0] < 100.0 && all[0] + all[1] == 1000.0, "{all:?}");
}

/// A grid column as wide as its content gives way where there is a table or
/// a grid of more columns in it, too.
#[test]
fn a_grid_column_around_a_table_gives_way() {
    let css =
        "p, h3 { margin: 0; font-size: 16px; } table { border-spacing: 0; } td { padding: 4px; }";
    let text = "<div><h3>Specifications</h3><p>Everything you need to know about this product before you buy it.</p></div>";
    let rows = [
        (
            "Material",
            "Recycled aluminium and glass with a matte finish",
        ),
        ("Weight", "1.2 kg including the charging case and cable"),
    ];
    let table = rows
        .map(|(name, value)| format!("<tr><td>{name}</td><td>{value}</td></tr>"))
        .concat();
    let list = rows
        .map(|(name, value)| format!("<b>{name}</b><p>{value}</p>"))
        .concat();
    for inside in [
        format!("<table>{table}</table>"),
        format!(
            "<div style=\"display: grid; grid-template-columns: auto 1fr; gap: 8px\">{list}</div>"
        ),
    ] {
        for columns in ["1fr auto", "auto 1fr", "1fr min-content"] {
            for width in [360.0, 600.0, 1000.0] {
                let item = format!("<div id=t>{inside}</div>");
                let items = if columns == "auto 1fr" {
                    item + text
                } else {
                    text.to_string() + &item
                };
                let html = format!(
                    "<div style=\"display: grid; width: {width}px; grid-template-columns: {columns}; gap: 16px\">{items}</div>"
                );
                let [taffy, legacy] = both_ways(&html, css).map(|layout| {
                    let edges = texts(&layout).into_iter().map(|(_, r)| right(r));
                    (rects(&layout, "t")[0], edges.fold(0.0, f32::max))
                });
                for (item, end) in [taffy, legacy] {
                    assert!(
                        right(item) <= width + 0.5 && end <= width + 0.5,
                        "{html}: {item:?} {end}"
                    );
                }
            }
        }
    }
}

/// A percentage makes a control as narrow as it has to be, however long the
/// text in it is, and a picture in a grid of taffy's.
#[test]
fn what_a_percentage_holds_pushes_nothing_out() {
    let css = "* { box-sizing: border-box; } h3 { margin: 0; font-size: 16px; }";
    let option = "<option>United Kingdom of Great Britain and Northern Ireland</option>";
    let label = "Send this message to the support team right now";
    let select = |style: &str| format!("<select id=a style=\"{style}\">{option}</select>");
    let button =
        |style: &str| format!("<input type=submit id=a value=\"{label}\" style=\"{style}\">");
    let picture = |style: &str| format!("<img id=a width=200 height=200 style=\"{style}\">");
    let next =
        "<div id=b><button style=\"white-space: nowrap\">Add to shopping cart</button></div>";
    let grid = |columns: &str, items: &str| {
        format!(
            "<div style=\"display: grid; width: 320px; gap: 8px; grid-template-columns: {columns}\">{items}</div>"
        )
    };
    let row = |items: &str| {
        format!(
            "<div style=\"display: flex; width: 320px; gap: 8px\">{items}<button id=b>Search</button></div>"
        )
    };
    let mut pages = Vec::new();
    for style in ["width: 100%", "max-width: 100%"] {
        for control in [select(style), button(style)] {
            pages.push(grid("auto 1fr", &format!("<div>Country</div>{control}")));
            pages.push(grid("1fr", &format!("<div>Country</div>{control}")));
            pages.push(row(&format!("<label>Country</label>{control}")));
        }
        pages.push(grid("auto 1fr", &(picture(style) + next)));
        pages.push(grid("1fr 1fr", &(picture(style) + next)));
    }
    for html in pages {
        for layout in both_ways(&html, css) {
            for id in ["a", "b"] {
                for at in rects(&layout, id) {
                    assert!(right(at) <= 320.5, "{html}: {id} {at:?}");
                }
            }
        }
    }
}

/// The padding and border of a control are around its text, whatever its
/// `box-sizing`, and a button keeps the width of its label where there is
/// room.
#[test]
fn a_control_is_as_big_as_its_text_and_edges() {
    let css = "* { box-sizing: border-box; } #a { padding: 5px 9px; border: 1px solid; }";
    for control in [
        "<input type=submit id=a value=Go>",
        "<input type=submit id=a value=Go style=\"max-width: 100%\">",
        "<input id=a>",
        "<textarea id=a></textarea>",
    ] {
        for row in [
            "display: grid; grid-template-columns: 1fr 1fr; align-items: start",
            "display: grid; grid-template-columns: auto 1fr; align-items: start",
            "display: flex; align-items: start",
        ] {
            let html = format!("<div style=\"{row}\">{control}<p>x</p></div>");
            let [taffy, legacy] = both_ways(&html, css).map(|layout| rects(&layout, "a")[0]);
            let size = |at: Rect| (at.width.round(), at.height.round());
            assert_eq!(size(taffy), size(legacy), "{html}");
            assert!(taffy.height >= 16.0, "{html}: {taffy:?}");
        }
    }
    let html = "<div style=\"display: grid; grid-template-columns: auto 1fr\"><input type=submit id=a value=\"Send this message\" style=\"width: 100%\"><p>x</p></div>";
    let layout = lay_out(html, css);
    assert!(rects(&layout, "a")[0].width > 100.0);
}

/// What a `min-width` takes of a row is no room for the words of the others.
#[test]
fn a_min_width_leaves_the_words_beside_it_whole() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    for (width, word, beside) in [
        (
            320.0,
            "Internationalization",
            "<input id=b style=\"flex: 1; min-width: 250px\">",
        ),
        (
            320.0,
            "Documentation",
            "<div id=b style=\"flex: 1; min-width: 80%\">Find anything</div>",
        ),
        (
            768.0,
            "Categories",
            "<div id=b style=\"flex: 1; min-width: 720px\">Main</div>",
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; gap: 8px; width: {width}px\"><b>{word}</b>{beside}</div>"
        );
        for layout in both_ways(&html, css) {
            let (_, at) = texts(&layout)
                .into_iter()
                .find(|(text, _)| text == word)
                .unwrap_or_else(|| panic!("{html}: broken"));
            assert!(right(at) <= rects(&layout, "b")[0].x, "{html}: {at:?}");
        }
    }
}

/// A `max-content` item holds its grid column as wide as that; one that
/// clips gives way in a row, box and all.
#[test]
fn a_max_content_item_is_as_wide_as_its_room_says() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    let grid = |columns: &str, items: &str| {
        format!(
            "<div style=\"display: grid; width: 320px; gap: 12px; grid-template-columns: {columns}\">{items}</div>"
        )
    };
    let long = "<div id=a style=\"width: max-content; overflow: hidden; white-space: nowrap\">Wireless noise cancelling headphones</div>";
    let next = "<p id=b style=\"white-space: nowrap\">In stock today</p>";
    for (html, whole) in [
        (
            grid(
                "auto 1fr",
                "<label id=a style=\"width: max-content\">Email address</label><input id=b style=\"width: 220px\">",
            ),
            true,
        ),
        (
            grid(
                "auto 1fr",
                "<div id=a style=\"width: max-content\">Email address</div><div id=b style=\"width: 250px\">x</div>",
            ),
            true,
        ),
        (grid("auto auto", &format!("{long}{next}")), true),
        (
            format!("<div style=\"display: flex; width: 320px; gap: 12px\">{long}{next}</div>"),
            false,
        ),
    ] {
        for layout in both_ways(&html, css) {
            let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
            assert!(right(a) <= b.x, "{html}: {a:?} {b:?}");
            assert!(a.height < 30.0, "{html}: {a:?}");
            let text = texts(&layout)[0].1;
            assert!(!whole || text.width <= a.width + 0.5, "{html}: {a:?}");
        }
    }
}

/// A `display: table` box with no row in it is as wide as what is in it.
#[test]
fn a_table_without_rows_keeps_its_words() {
    let word = "Internationalization";
    for inside in [
        format!("<span style=\"display: table-cell\">{word}</span>"),
        format!("<button>{word}</button>"),
    ] {
        let html = format!(
            "<i style=\"position: absolute; top: 900px\">z</i><div style=\"display: flex; gap: 8px; width: 280px\"><div style=\"display: table\">{inside}</div><p id=b>Free delivery today for you and your friends</p></div>"
        );
        let layout = lay_out(&html, "p { margin: 0; }");
        let all = texts(&layout);
        let (_, at) = all.iter().find(|(text, _)| text == word).expect(word);
        assert!(right(*at) <= rects(&layout, "b")[0].x, "{html}: {at:?}");
    }
}

/// Nor does the option of a `<select>` hold a column that it is a part of.
#[test]
fn an_option_holds_no_column_past_a_percentage() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    for style in ["width: 50%", "max-width: 50%"] {
        for first in ["", "<div style=\"min-width: 0\">Home</div>"] {
            let columns = if first.is_empty() {
                "1fr auto"
            } else {
                "auto 1fr auto"
            };
            let html = format!(
                "<div style=\"display: grid; width: 320px; gap: 8px; grid-template-columns: {columns}\">{first}<select id=a style=\"{style}\"><option>Internationalization</option></select><p id=b style=\"width: 200px\">x</p></div>"
            );
            for layout in both_ways(&html, css) {
                let at = rects(&layout, "b")[0];
                assert!(right(at) <= 320.5, "{html}: {at:?}");
            }
        }
    }
}

/// A box of a ratio that clips is as wide as its height says, whatever is in
/// it, and holds no column of a grid it is in.
#[test]
fn a_clipped_box_of_a_ratio_holds_nothing_wide() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    for inside in [
        "<img width=300 height=200>",
        "<span>Internationalization and localization</span>",
    ] {
        let thumb = |id: &str| {
            format!(
                "<div id={id} style=\"height: 80px; aspect-ratio: 1; overflow: hidden\">{inside}</div>"
            )
        };
        let html = format!(
            "<div style=\"display: grid; width: 375px; gap: 12px; grid-template-columns: repeat(3, 1fr)\">{}{}{}</div>",
            thumb("a"),
            thumb("b"),
            thumb("c")
        );
        for layout in both_ways(&html, css) {
            let at = rects(&layout, "c")[0];
            assert!((at.x - 258.0).abs() < 1.0, "{html}: {at:?}");
        }
        let html = format!(
            "<i style=\"position: absolute; top: 900px\">z</i><div style=\"display: flex; width: 375px; gap: 12px\"><a style=\"display: block\">{}</a><div id=b>Wireless headphones with noise cancelling</div></div>",
            thumb("a")
        );
        let b = rects(&lay_out(&html, css), "b")[0];
        assert!(b.x < 180.0 && right(b) <= 375.5, "{html}: {b:?}");
    }
}

/// A box of a ratio is as wide as its height says beside a text too, and what
/// comes after it in the row is not on it.
#[test]
fn a_box_of_a_ratio_is_beside_the_text_after_it() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    let picture = "<img width=400 height=400 style=\"width: 100%; height: 100%\">";
    for clip in ["", "overflow: hidden", "flex-shrink: 0; overflow: hidden"] {
        for (size, inside) in [
            ("height: 90px; aspect-ratio: 1", picture),
            ("height: 90px; aspect-ratio: 16/9", picture),
            ("height: 40px; aspect-ratio: 1", "JK"),
            ("height: 48px; aspect-ratio: 1", ""),
        ] {
            for row in ["flex", "grid; grid-template-columns: auto 1fr"] {
                let html = format!(
                    "<div style=\"display: {row}; width: 320px; gap: 12px\"><div id=a style=\"{size}; {clip}\">{inside}</div><div id=b>Wireless noise cancelling headphones with case</div></div>"
                );
                for layout in both_ways(&html, css) {
                    let a = rects(&layout, "a")[0];
                    let b = rects(&layout, "b")[0];
                    assert!((b.x - right(a) - 12.0).abs() < 1.0, "{html}: {a:?} {b:?}");
                }
            }
        }
    }
}

/// A grid column as wide as its content gives way around a box of a ratio,
/// too: its width is of its px height, or no matter of its ratio.
#[test]
fn a_grid_column_around_a_box_of_a_ratio_gives_way() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    let text = "<p>Customer reviews and more things to see</p>";
    let picture = "<img width=400 height=300 style=\"width: 100%; height: 100%\">";
    for thumb in [
        "<div style=\"aspect-ratio: 16/9\"></div>".to_string(),
        "<div style=\"aspect-ratio: 1; height: 80px\"></div>".to_string(),
        format!("<div style=\"aspect-ratio: 1; overflow: hidden\">{picture}</div>"),
    ] {
        let item = |id: &str| format!("<a id={id} style=\"display: block\">{thumb}{text}</a>");
        let long = "<div><p>Wireless noise cancelling headphones with a long case name</p></div>";
        for (columns, items) in [
            ("1fr auto", format!("{long}{}", item("a"))),
            ("auto auto", item("b") + &item("a")),
        ] {
            let html = format!(
                "<div style=\"display: grid; width: 375px; gap: 8px; grid-template-columns: {columns}\">{items}</div>"
            );
            for layout in both_ways(&html, css) {
                let at = rects(&layout, "a")[0];
                assert!(right(at) <= 375.5, "{html}: {at:?}");
            }
        }
    }
}

/// So does one around cards that are columns or grids, and rows with a thumb
/// that says how wide it is.
#[test]
fn a_grid_column_around_cards_with_a_ratio_gives_way() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    let text = "<p>Customer reviews and more things to see</p>";
    let ratio = "<div style=\"aspect-ratio: 16/9\"></div>";
    let facts = "<table><tr><td>Price</td><td>12,900 won</td></tr></table>";
    let row = |thumb: &str| {
        let thumb = format!("<div style=\"aspect-ratio: 1; {thumb}\"></div>");
        (
            "display: flex; gap: 8px",
            format!("{thumb}<div>{text}{facts}</div>"),
        )
    };
    for (style, inside) in [
        (
            "display: flex; flex-direction: column",
            format!("{ratio}{text}"),
        ),
        ("display: grid", format!("{ratio}{text}")),
        (
            "display: grid; grid-template-columns: 64px 1fr; gap: 8px",
            format!("<div style=\"aspect-ratio: 1\"></div><div>{text}</div>"),
        ),
        row("width: 64px; flex-shrink: 0"),
        row("flex: 0 0 64px"),
    ] {
        let card = |id: &str| format!("<a id={id} style=\"{style}\">{inside}</a>");
        let html = format!(
            "<div style=\"display: grid; width: 375px; gap: 8px; grid-template-columns: auto auto\">{}{}</div>",
            card("b"),
            card("a")
        );
        for layout in both_ways(&html, css) {
            let at = rects(&layout, "a")[0];
            assert!(right(at) <= 375.5, "{html}: {at:?}");
        }
    }
}

/// A cell's `width` is what it wants: where the table has no room for it the
/// cell goes down to its words before the table runs over.
#[test]
fn cells_of_a_width_give_way_before_the_table_runs_over() {
    let css = "* { box-sizing: border-box; margin: 0; } table { width: 100%; border-collapse: collapse; font-size: 14px; } td { padding: 8px; }";
    for (width, rows, wide) in [
        (
            375.0,
            "<tr><td style=\"width: 100px\">품명</td><td>Wireless Headphones</td><td style=\"width: 100px\">모델명</td><td>R-R-SOK-WH1000XM5</td></tr>",
            None,
        ),
        (
            320.0,
            "<tr><td id=a style=\"width: 300px\">Left cell</td><td>Center</td></tr>",
            None,
        ),
        // Not below what it says is its least, and all of it where it fits.
        (
            320.0,
            "<tr><td id=a style=\"min-width: 200px; width: 300px\">Left cell</td><td>Center</td></tr>",
            None,
        ),
        (
            600.0,
            "<tr><td id=a style=\"width: 300px\">Left cell</td><td id=b>Center</td></tr>",
            Some(300.0),
        ),
    ] {
        let html = format!("<div style=\"width: {width}px\"><table>{rows}</table></div>");
        for layout in both_ways(&html, css) {
            for (text, at) in texts(&layout) {
                assert!(right(at) <= width + 0.5, "{html}: {text} {at:?}");
            }
            if let Some(wide) = wide {
                let at = rects(&layout, "a")[0];
                assert!((at.width + 16.0 - wide).abs() < 1.0, "{html}: {at:?}");
            }
        }
    }
}

/// A thumb of a ratio with a percentage for its width leaves the least width
/// of its card known, and a row as wide as its `max-width` wraps inside its
/// padding.
#[test]
fn a_row_knows_what_its_items_say_of_their_width() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    for thumb in ["width: 30%", "flex: 0 0 30%", "width: calc(30% - 4px)"] {
        let card = |id: &str| {
            format!(
                "<a id={id} style=\"display: flex; gap: 8px\"><div style=\"{thumb}; aspect-ratio: 1\"></div><div style=\"flex: 1\"><p>Customer reviews and more things to see</p></div></a>"
            )
        };
        for columns in ["1fr auto", "auto auto"] {
            let html = format!(
                "<div style=\"display: grid; width: 375px; gap: 8px; grid-template-columns: {columns}\">{}{}</div>",
                card("b"),
                card("a")
            );
            for layout in both_ways(&html, css) {
                let at = rects(&layout, "a")[0];
                assert!(right(at) <= 375.5, "{html}: {at:?}");
            }
        }
    }
    for outer in ["flex", "grid"] {
        let html = format!(
            "<div style=\"display: {outer}; width: 375px\"><div style=\"display: flex; flex-wrap: wrap; gap: 8px; max-width: 200px; padding: 16px\"><p id=a>Contact us today</p><p id=b>All about us</p><img width=190 height=30></div></div>"
        );
        for layout in both_ways(&html, css) {
            let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
            assert!(b.y > a.y && a.height < 30.0, "{html}: {a:?} {b:?}");
        }
    }
}

/// A row item of `width: 100%` or `max-width: 100%` is no wider than its row,
/// however long what can't wrap in it is (css-flexbox §4.5).
#[test]
fn an_item_as_wide_as_its_row_stays_in_it() {
    let css =
        "* { box-sizing: border-box; margin: 0; } .e { overflow: hidden; white-space: nowrap; }";
    let long = "<p class=e>Wireless noise-cancelling headphones with a very long name that never ends in one line</p>";
    let slides = "<div style=\"flex: 0 0 160px\">A</div>".repeat(6);
    let slides = format!("<div style=\"display: flex; overflow-x: auto; gap: 8px\">{slides}</div>");
    let text = "<p>Free delivery today for you and your friends and everyone else that you know in the city</p>";
    for style in [
        "width: 100%",
        "max-width: 100%",
        "flex: 1; max-width: 100%",
        "flex: 0 0 100%; max-width: 100%",
        "width: 100%; max-width: 512px",
        "width: 100%; max-width: 400px; margin: 0 auto",
    ] {
        for inside in [long, &slides] {
            let html = format!(
                "<div style=\"display: flex; width: 375px\"><div id=a style=\"{style}\">{inside}{text}</div></div>"
            );
            for layout in both_ways(&html, css) {
                let at = rects(&layout, "a")[0];
                assert!((at.width - 375.0).abs() < 0.5, "{html}: {at:?}");
            }
        }
    }
    // In one another, each in its own padding.
    let mut html = long.to_string();
    for id in ["c", "b", "a"] {
        html = format!(
            "<div style=\"display: flex; padding: 8px\"><div id={id} style=\"width: 100%\">{html}</div></div>"
        );
    }
    let html = format!("<div style=\"width: 375px\">{html}</div>");
    for layout in both_ways(&html, css) {
        let all = ["a", "b", "c"].map(|id| rects(&layout, id)[0].width.round());
        assert_eq!(all, [359.0, 343.0, 327.0], "{html}");
    }
}

/// A share of a table is given before a `width` is, where not all fits.
#[test]
fn a_share_is_kept_where_a_width_gives_way() {
    let css = "* { box-sizing: border-box; margin: 0; } table { width: 100%; border-spacing: 0; font-size: 14px; } td { padding: 0; }";
    let html = "<div style=\"width: 375px\"><table><tr><td id=a style=\"width: 20%\">배송 안내 사항</td><td id=b style=\"width: 400px\">주문하신 상품은 2일 안에 도착합니다</td></tr></table></div>";
    for layout in both_ways(html, css) {
        let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
        assert!((a.width - 75.0).abs() < 1.0, "{a:?}");
        assert!((right(b) - 375.0).abs() < 1.0, "{b:?}");
    }
}

/// A box of a px `max-width` in the middle of a column is as wide as what is
/// in it, also where a percentage in that is of the box itself.
#[test]
fn a_centred_box_is_no_wider_than_what_is_in_it() {
    let css = "* { box-sizing: border-box; margin: 0; }";
    for (inside, wide) in [
        (
            "<img width=100 height=100 style=\"width: 100%\"><p>Jane</p>",
            100.0,
        ),
        (
            "<div style=\"width: 100%; padding: 10px\"><img width=60 height=20></div><p>A</p>",
            80.0,
        ),
        (
            "<div style=\"width: 50%\"><img width=60 height=20></div><p>A</p>",
            60.0,
        ),
    ] {
        let card = |id: &str| {
            format!(
                "<div style=\"display: flex; flex-direction: column; align-items: center\"><div id={id} style=\"max-width: 320px\">{inside}</div><span>CEO</span></div>"
            )
        };
        for width in [375.0, 1200.0] {
            let html = format!(
                "<div style=\"display: flex; gap: 16px; width: {width}px\">{}{}</div>",
                card("a"),
                card("b")
            );
            for layout in both_ways(&html, css) {
                let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
                assert!((a.width - wide).abs() < 1.0, "{html}: {a:?}");
                assert!(b.x >= right(a) + 15.0, "{html}: {a:?} {b:?}");
            }
        }
    }
}

/// A row in the middle of a column gives way as any other, and a field of a
/// percentage in it is as wide as one that says no width where there is room.
#[test]
fn a_form_of_fields_as_wide_as_they_can_be() {
    let css = "* { box-sizing: border-box; margin: 0; } input { width: 100%; padding: 0 12px; border: 1px solid; } button { padding: 0 16px; }";
    // (Its label and its button, whatever is between them.)
    for field in [
        "<div><input id=a></div>",
        "<div style=\"position: relative\"><input id=a></div>",
        "<input id=a style=\"display: block\">",
    ] {
        let form = format!(
            "<form id=f style=\"display: flex; gap: 8px\"><label>Email address</label>{field}<button id=b>Subscribe</button></form>"
        );
        let centred = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 320px\">{form}</div>"
        );
        for layout in both_ways(&centred, css) {
            let [f, b] = ["f", "b"].map(|id| rects(&layout, id)[0]);
            assert!(f.x >= -0.5 && right(b) <= 320.5, "{centred}: {f:?} {b:?}");
        }
        let beside = format!(
            "<div style=\"display: flex; justify-content: space-between; width: 1200px\"><h2>Title</h2>{form}</div>"
        );
        for layout in both_ways(&beside, css) {
            let at = rects(&layout, "a")[0];
            assert!(at.width > 149.0, "{beside}: {at:?}");
        }
    }
    // Its padding and border count where it gives way.
    let html = "<div style=\"display: flex; width: 320px\"><form style=\"display: flex; flex: 1\"><input id=a><button id=b style=\"white-space: nowrap\">Search now</button></form><div id=c style=\"width: 190px; flex-shrink: 0\">filters</div></div>";
    for layout in both_ways(html, css) {
        let [b, c] = ["b", "c"].map(|id| rects(&layout, id)[0]);
        assert!(right(b) + 16.0 <= c.x + 0.5, "{b:?} {c:?}");
    }
}

/// What follows a column in the middle of another is under its picture, and
/// a row pulled out by its margins keeps their width.
#[test]
fn a_column_in_the_middle_of_another_is_as_tall_as_its_picture() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; }";
    for style in ["", "max-width: 448px"] {
        for width in [320.0, 1200.0] {
            let html = format!(
                "<div class=c style=\"width: {width}px\"><div class=c style=\"{style}\"><div style=\"width: 100%\"><img id=a width=200 height=100 style=\"display: block; width: 100%; height: auto\"></div><p>Jane Doe, CEO</p></div><p id=b>next</p></div>"
            );
            for layout in both_ways(&html, css) {
                let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
                assert!(b.y >= a.y + a.height, "{html}: {a:?} {b:?}");
            }
        }
    }
    // And as a text that wraps in a row, or in a box that fills the column.
    let text =
        "<p>Your card was declined. Please check the number and try again, or use another one.</p>";
    for row in [
        "display: flex",
        "display: flex; width: 100%",
        "display: flex; box-sizing: content-box; padding: 0 16px",
        "display: flex; flex-wrap: wrap",
        "display: flex; border: 1px solid",
    ] {
        for style in ["", "max-width: 300px", "padding: 16px", "margin: 0 auto"] {
            for width in [320.0, 1200.0] {
                let html = format!(
                    "<div class=c style=\"width: {width}px\"><div class=c style=\"{style}\"><h3>Payment</h3><div style=\"{row}\"><b>!</b><div id=a>{text}</div></div></div><p id=b>next</p></div>"
                );
                for (n, layout) in both_ways(&html, css).iter().enumerate() {
                    let [a, b] = ["a", "b"].map(|id| rects(layout, id)[0]);
                    assert!(b.y >= a.y + a.height - 0.5, "{html}: {a:?} {b:?}");
                    // (The other layout leaves out the padding of the column.)
                    assert!(
                        n > 0 || a.x >= 0.0 && right(a) <= width + 0.5,
                        "{html}: {a:?}"
                    );
                }
            }
        }
    }
    let html = "<div class=c style=\"width: 320px; padding: 16px\"><div id=a style=\"display: flex; flex-wrap: wrap; margin: 0 -16px\"><div style=\"padding: 0 16px; width: 50%\"><p>Item number one, a long one</p></div><div style=\"padding: 0 16px; width: 50%\"><p>Item number two</p></div></div></div>";
    let at = rects(&lay_out(html, css), "a")[0];
    assert!((at.width - 320.0).abs() < 0.5, "{at:?}");
}

/// The same where the inner one clips or says a height that is none, and where
/// what is a percentage wide is in a block, a row or a grid.
#[test]
fn what_follows_a_fitted_box_is_below_what_wraps_in_it() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; } .r { display: flex; }";
    let text = "<div class=r><b>!</b><p id=a>Your card was declined. Please check the number and try again, or use another one.</p></div>";
    let done = "<div style=\"width: 90%\"><h1>Order complete</h1><p id=a>We sent a receipt to your email.</p></div>";
    for inside in [
        format!("<div class=c><div style=\"overflow: hidden\">{text}</div></div>"),
        format!("<div class=c><div style=\"overflow: auto; max-height: 500px\">{text}</div></div>"),
        format!("<div class=c><div style=\"flex: 1; min-height: 0\">{text}</div></div>"),
        format!("<div class=c style=\"height: 100%\">{text}</div>"),
        format!("<div><div class=c style=\"max-width: 90%\">{text}</div></div>"),
        format!("<div>{done}</div>"),
        format!("<div class=r>{done}</div>"),
        format!("<div style=\"display: grid\">{done}</div>"),
        "<div class=r><div style=\"flex: 0 0 33.333%\"><p id=a>We sent a receipt to your email today.</p></div><div style=\"flex: 0 0 33.333%\">x</div></div>".to_string(),
        "<div class=r style=\"flex-wrap: wrap\"><div style=\"flex: 1 0 0%\"><p id=a>We sent a receipt to your email today.</p></div><div style=\"flex: 1 0 0%\">We sent a receipt to your email today.</div></div>".to_string(),
        "<div class=r><button>Sign up</button><div class=r style=\"flex-wrap: wrap; max-width: 200px\"><p>Save 30% today</p><p>Free shipping</p><p id=a>New arrivals</p></div></div>".to_string(),
    ] {
        for width in [340.0, 900.0] {
            let html =
                format!("<div class=c style=\"width: {width}px\">{inside}<p id=b>next</p></div>");
            for layout in both_ways(&html, css) {
                let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
                assert!(b.y >= a.y + a.height - 0.5, "{html}: {a:?} {b:?}");
            }
        }
    }
}

/// Two of those beside each other share the row by what they hold, as two
/// texts do.
#[test]
fn fitted_boxes_in_a_row_keep_their_share_of_it() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; } .r { display: flex; } img { display: block; max-width: 100%; }";
    let text =
        "<p>Lorem ipsum dolor sit amet consectetur adipisicing elit sed do eiusmod tempor</p>";
    let boxed = format!("<div id=a><img width=100 height=50>{text}</div>");
    for outer in [
        "display: flex",
        "display: flex; gap: 16px",
        "display: flex; flex-wrap: nowrap; padding: 0 20px",
        "display: grid; grid-template-columns: auto auto",
    ] {
        for card in [
            format!("<div class=c>{boxed}</div>"),
            format!("<div class=r><div class=c>{boxed}</div></div>"),
            format!("<div><div style=\"width: fit-content; margin: 0 auto\">{boxed}</div></div>"),
        ] {
            let html =
                format!("<div style=\"{outer}; width: 600px\">{card}<div id=b>{text}</div></div>");
            for layout in both_ways(&html, css) {
                let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
                assert!(a.x >= 0.0 && right(a) <= b.x + 0.5, "{html}: {a:?} {b:?}");
                assert!((a.width - b.width).abs() < 1.0, "{html}: {a:?} {b:?}");
            }
        }
    }
}

/// The columns of a grid are what they were before one of their items was
/// found to be wider.
#[test]
fn a_wide_item_in_the_middle_of_its_column_moves_no_other() {
    let css = "* { box-sizing: border-box; margin: 0; } .g { display: grid; grid-template-columns: repeat(2, 1fr); gap: 16px; padding: 16px; width: 375px; } .r { display: flex; gap: 8px; margin: 0 auto; } img { max-width: 100%; }";
    let perk = |id: &str, text: &str| {
        format!("<div class=r id={id}><img width=24 height=24><p>{text}</p></div>")
    };
    let html = format!(
        "<div class=g>{}{}{}</div>",
        perk("a", "Easy returns"),
        perk("b", "24/7 support"),
        perk("c", "Free shipping on orders over $50")
    );
    let layout = lay_out(&html, css);
    let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
    assert!(a.x >= 15.5 && right(a) <= 180.0, "{a:?}");
    assert!(b.x >= 195.0 && right(b) <= 359.5, "{b:?}");
}

/// A percentage in a fitted box is of the width that its content has without
/// it (CSS Sizing 3 §5.2.1), and only once.
#[test]
fn a_percentage_in_a_fitted_box_counts_once() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; }";
    let quote = "<div id=b><p id=q style=\"width: 60%\">We help product teams ship faster with a single place for docs, issues and releases.</p></div>";
    let picture = "<div id=b><img id=q width=300 height=100 style=\"display: block; width: 60%; height: auto\"></div>";
    for inside in [quote, picture] {
        for width in [320.0, 1200.0] {
            for html in [
                format!("<div class=c style=\"width: {width}px\">{inside}</div>"),
                format!(
                    "<div class=c style=\"width: {width}px\"><div class=c>{inside}</div></div>"
                ),
            ] {
                let [ours, theirs] = both_ways(&html, css);
                let [b, q, all] = [(&ours, "b"), (&ours, "q"), (&theirs, "b")]
                    .map(|(layout, id)| rects(layout, id)[0]);
                assert!((b.width - all.width).abs() < 0.5, "{html}: {b:?} {all:?}");
                assert!((q.width - b.width * 0.6).abs() < 0.5, "{html}: {b:?} {q:?}");
            }
        }
    }
}

/// A fitted box is no wider than its container less its margins and those of
/// the fitted ones around it, a row in a column neither.
#[test]
fn a_fitted_box_leaves_room_for_its_margins() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; }";
    let text = "A light, warm jacket for cold days and long evenings by the lake, in black.";
    let parts = format!("<p>{text}</p><button style=\"width: 100%\">Buy now</button>");
    for (html, x, width) in [
        (
            format!(
                "<div class=c><div id=b style=\"margin: 20px; padding: 16px\">{parts}</div></div>"
            ),
            20.0,
            335.0,
        ),
        (
            format!("<div class=c><div id=b style=\"margin-left: 64px\">{parts}</div></div>"),
            64.0,
            311.0,
        ),
        (
            format!(
                "<div class=c style=\"padding: 0 20px\"><div class=c style=\"margin: 0 16px\"><div id=b>{parts}</div></div></div>"
            ),
            36.0,
            303.0,
        ),
        (
            format!(
                "<div class=c><div id=b style=\"display: flex; margin: 0 16px\"><img width=64 height=64><p>{text}</p></div></div>"
            ),
            16.0,
            343.0,
        ),
    ] {
        let page = format!("<div style=\"width: 375px\">{html}</div>");
        let b = rects(&lay_out(&page, css), "b")[0];
        let edge = if html.contains("padding: 16px") {
            16.0
        } else {
            0.0
        };
        assert!((b.x - edge - x).abs() < 0.5, "{html}: {b:?}");
        assert!((b.width + 2.0 * edge - width).abs() < 0.5, "{html}: {b:?}");
    }
}

/// Nor is it wider than what the ones around it say of their own width.
#[test]
fn a_fitted_box_keeps_to_the_limits_around_it() {
    let css = "* { box-sizing: border-box; margin: 0; } .c, .s { display: flex; flex-direction: column; align-items: center; } .s { align-items: flex-start; }";
    let text =
        "We sent a receipt to your email. You can change your order within one hour of placing it.";
    for (width, limit, expected) in [
        (1200, "max-width: 320px", 320.0),
        (375, "max-width: 80%", 300.0),
        (375, "width: 80%", 300.0),
        (375, "max-width: 80%; padding: 0 16px", 268.0),
    ] {
        for around in ["c", "s"] {
            for part in ["button", "img"] {
                let html = format!(
                    "<div style=\"width: {width}px\"><div class={around}><div class={around} style=\"{limit}\"><div id=b><p>{text}</p><{part} style=\"width: 100%\" width=600 height=20></{part}></div></div></div></div>"
                );
                let b = rects(&lay_out(&html, css), "b")[0];
                assert!((b.width - expected).abs() < 0.5, "{html}: {b:?}");
            }
        }
    }
    // A share of the column around it, not of the page.
    let html = "<div class=c style=\"width: 375px\"><div class=c id=c><div id=b style=\"max-width: 50%\"><img style=\"display: block; max-width: 100%\" width=300 height=60></div></div></div>";
    let layout = lay_out(html, css);
    let [c, b] = ["c", "b"].map(|id| rects(&layout, id)[0]);
    assert!(
        (c.width - 300.0).abs() < 0.5 && (b.width - 150.0).abs() < 0.5,
        "{c:?} {b:?}"
    );
}

/// What is around a row that gets as narrow as its margins leave it stays as
/// wide as it was.
#[test]
fn a_row_with_margins_makes_what_is_around_it_no_narrower() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; } .r { display: flex; }";
    let text = "Your card was declined. Please check the number and try again.";
    let row = |margin: &str| {
        format!(
            "<div class=r id=r style=\"margin: {margin}\"><p>Order complete</p><p>{text}</p></div>"
        )
    };
    for margin in ["0 5%", "0 16px"] {
        for html in [
            format!(
                "<div class=c style=\"width: 375px\"><div style=\"padding: 0 5%\"><div class=c id=c style=\"max-width: 80%\">{}</div></div></div>",
                row(margin)
            ),
            format!(
                "<div class=r style=\"width: 375px\"><p>{text}</p><div class=c id=c>{}</div></div>",
                row(margin)
            ),
        ] {
            let layout = lay_out(&html, css);
            let [c, r] = ["c", "r"].map(|id| rects(&layout, id)[0]);
            assert!(
                r.x >= c.x - 0.5 && right(r) <= right(c) + 0.5,
                "{html}: {c:?} {r:?}"
            );
        }
    }
}

/// A row that wraps stays one line where it was one, also in an item of a row
/// that keeps its widths for another one's sake.
#[test]
fn a_menu_beside_a_centred_picture_stays_one_line() {
    let css = "* { box-sizing: border-box; margin: 0; padding: 0; } ul { list-style: none; display: flex; flex-wrap: wrap; gap: 16px; } .c { display: flex; flex-direction: column; align-items: center; } .r { display: flex; flex-wrap: wrap; }";
    let menu = "<ul><li id=a>Home</li><li>Products</li><li id=z>Contact us</li></ul>";
    for beside in [
        "<div class=c><a href=\"/\"><img style=\"max-width: 100%\" width=120 height=40></a></div>",
        "<div class=c><div><h4>Newsletter</h4><button style=\"width: 100%\">Go</button></div></div>",
    ] {
        for menu in [menu.to_string(), format!("<div><h4>Links</h4>{menu}</div>")] {
            let html = format!("<div class=r style=\"width: 1200px\">{menu}{beside}</div>");
            let layout = lay_out(&html, css);
            let [a, z] = ["a", "z"].map(|id| rects(&layout, id)[0]);
            assert!(
                (a.y - z.y).abs() < 0.5 && z.x > right(a),
                "{html}: {a:?} {z:?}"
            );
        }
    }
}

/// A box that gets no room for its px `max-width` keeps to it all the same
/// where its content is measured: the row or the grid around it is as wide as
/// it was.
#[test]
fn a_held_box_keeps_its_own_limit() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; }";
    let text = "We started in a small garage and now ship to forty countries. ".repeat(2);
    let html = format!(
        "<div style=\"display: flex; width: 768px\"><nav id=n>Home and all products</nav><div class=c><div id=b style=\"display: grid; grid-template-columns: 1fr 1fr; max-width: 640px\"><p>{text}</p><p>{text}</p></div></div></div>"
    );
    let [ours, theirs] = both_ways(&html, css);
    let [n, all] = [&ours, &theirs].map(|layout| rects(layout, "n")[0]);
    let b = rects(&ours, "b")[0];
    assert!((n.width - all.width).abs() < 1.0, "{n:?} {all:?}");
    assert!(b.width <= 640.5 && right(b) <= 768.5, "{b:?}");
    let picture = "<div style=\"max-width: 480px\" id=b><img style=\"display: block; max-width: 100%\" width=1200 height=600></div>";
    let html = format!(
        "<div style=\"display: grid; grid-template-columns: 1fr 1fr; gap: 20px; width: 1000px\"><div class=c style=\"width: 90%\">{picture}</div><p id=p>{text}</p></div>"
    );
    let layout = lay_out(&html, css);
    let [b, p] = ["b", "p"].map(|id| rects(&layout, id)[0]);
    assert!(
        b.width <= 480.5 && p.width > 400.0 && right(p) <= 1000.5,
        "{b:?} {p:?}"
    );
}

/// What is in a grid or a row that has to get narrower gets as wide as that
/// leaves it, not as it was first.
#[test]
fn cards_in_a_grid_that_gets_narrower_stay_in_it() {
    let css = "* { box-sizing: border-box; margin: 0; } img { display: block; } .c, .k { display: flex; flex-direction: column; } .c { align-items: center; } .g { display: grid; grid-template-columns: repeat(2, 1fr); }";
    let card = |id: &str| {
        format!(
            "<div class=c><div class=k id={id}><img width=600 height=40 style=\"width: 80%\"></div></div>"
        )
    };
    let cards = card("a") + &card("b");
    for html in [
        format!("<div class=g style=\"margin: 0 16px\">{cards}</div>"),
        format!("<div class=g style=\"max-width: 1000px; margin: 0 16px\">{cards}</div>"),
        format!("<div style=\"padding: 0 16px\"><div class=g>{cards}</div></div>"),
        format!("<div style=\"display: flex; max-width: 1000px; margin: 0 16px\">{cards}</div>"),
    ] {
        let layout = lay_out(
            &format!("<div class=c style=\"width: 375px\">{html}</div>"),
            css,
        );
        let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
        assert!(
            (a.x - 16.0).abs() < 0.5 && (a.width - 171.5).abs() < 0.5,
            "{html}: {a:?}"
        );
        assert!(
            (b.x - 187.5).abs() < 0.5 && (b.width - 171.5).abs() < 0.5,
            "{html}: {b:?}"
        );
    }
}

/// An item in the middle that is wider than its container sticks out of it on
/// both sides (css-align §4.4), one at the end at the start.
#[test]
fn a_centred_item_that_is_too_wide_sticks_out_on_both_sides() {
    let item = "<div style=\"width: 360px; flex-shrink: 0\" id=b>x</div>";
    for (style, expected) in [
        ("flex-direction: column; align-items: center", -30.0),
        ("justify-content: center", -30.0),
        ("flex-direction: column; align-items: flex-end", -60.0),
        ("justify-content: flex-end", -60.0),
        ("justify-content: space-between", 0.0),
    ] {
        let html = format!("<div style=\"display: flex; width: 300px; {style}\">{item}</div>");
        for layout in both_ways(&html, "") {
            let b = rects(&layout, "b")[0];
            assert!((b.x - expected).abs() < 0.5, "{html}: {b:?}");
        }
    }
}

/// The alignment words that aren't of flexbox alone say where items are too, on
/// both paths: clien's settings button is at the `end` of a box that shows only
/// what fits, and was past its right side.
#[test]
fn items_are_where_any_alignment_word_says() {
    // One 50px item in a box of 200 by 100: its x and y.
    for (style, x, y) in [
        ("justify-content: end", 150.0, 0.0),
        ("justify-content: right", 150.0, 0.0),
        ("justify-content: start", 0.0, 0.0),
        ("justify-content: left", 0.0, 0.0),
        ("justify-content: space-around", 75.0, 0.0),
        ("justify-content: space-evenly", 75.0, 0.0),
        ("flex-direction: column; justify-content: end", 0.0, 50.0),
        ("flex-direction: column; justify-content: right", 0.0, 0.0),
        (
            "flex-direction: row-reverse; justify-content: end",
            150.0,
            0.0,
        ),
        (
            "flex-direction: row-reverse; justify-content: start",
            0.0,
            0.0,
        ),
        ("align-items: end", 0.0, 50.0),
        ("align-items: self-end", 0.0, 50.0),
        ("flex-direction: column; align-items: end", 150.0, 0.0),
        ("flex-wrap: wrap-reverse; align-items: start", 0.0, 0.0),
        ("flex-wrap: wrap-reverse; align-items: end", 0.0, 50.0),
        // No room: what is at the end sticks out at the start, and what shares
        // the room is at the start.
        ("width: 20px; justify-content: end", -30.0, 0.0),
        ("width: 20px; justify-content: space-around", 0.0, 0.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 200px; height: 100px; {style}\"><div id=b style=\"flex: none; width: 50px; height: 50px\"></div></div>"
        );
        for layout in both_ways(&html, "") {
            let b = rects(&layout, "b")[0];
            assert!(
                (b.x - x).abs() < 0.5 && (b.y - y).abs() < 0.5,
                "{html}: {b:?}"
            );
        }
    }
    // Three of 20px share the 140 that are left.
    for (word, expected) in [
        ("space-around", [23.3, 90.0, 156.7]),
        ("space-evenly", [35.0, 90.0, 145.0]),
    ] {
        let item = "<div id=b style=\"width: 20px; height: 10px\"></div>";
        let html = format!(
            "<div style=\"display: flex; width: 200px; justify-content: {word}\">{}</div>",
            item.repeat(3)
        );
        for layout in both_ways(&html, "") {
            for (b, x) in rects(&layout, "b").iter().zip(expected) {
                assert!((b.x - x).abs() < 0.5, "{html}: {b:?}");
            }
        }
    }
    // One that is stretched for itself has the width of its column while its
    // own items are laid out.
    let html = "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: start\"><div style=\"display: flex; align-self: stretch; justify-content: space-between\"><i>a</i><div id=b style=\"width: 25px; height: 10px\"></div></div></div>";
    for layout in both_ways(html, "") {
        let b = rects(&layout, "b")[0];
        assert!((b.x - 275.0).abs() < 0.5, "{b:?}");
    }
}

/// An item of a column that isn't stretched is as wide as its content, up to
/// the room there is or its longest word. With taffy a text, a row of buttons
/// and a block of texts filled the column, so nothing centred them, and an
/// alignment in them took them to its other side.
#[test]
fn an_item_of_a_column_is_as_wide_as_its_content() {
    let css = "* { margin: 0 } .r { display: flex; gap: 10px } .b { flex: none; width: 40px; height: 10px }";
    let buttons = "<i class=b></i><i class=b></i>";
    for (item, width) in [
        (format!("<div id=t class=r>{buttons}</div>"), 90.0),
        (
            format!("<div id=t class=r style=\"justify-content: end\">{buttons}</div>"),
            90.0,
        ),
        (
            format!("<div id=t class=r style=\"flex-direction: row-reverse\">{buttons}</div>"),
            90.0,
        ),
        (
            "<div id=t class=r><i class=b></i><i class=b style=\"margin-left: auto\"></i></div>"
                .to_string(),
            90.0,
        ),
        ("<div id=t><img width=70 height=10></div>".to_string(), 70.0),
        (
            "<div id=t><div><div><img width=70 height=10></div></div><p></p></div>".to_string(),
            70.0,
        ),
        (
            "<div id=t style=\"min-width: 100px\"><img width=70 height=10></div>".to_string(),
            100.0,
        ),
        (
            "<div id=t style=\"max-width: 10%\"><img width=20 height=10> a a a a a</div>"
                .to_string(),
            30.0,
        ),
        // What doesn't fit in the column sticks out, clipped or not.
        (
            "<div id=t><img width=400 height=10></div>".to_string(),
            400.0,
        ),
        (
            "<div id=t style=\"overflow: hidden\"><img width=400 height=10></div>".to_string(),
            400.0,
        ),
        // So does one with a wider `min-width`.
        (
            "<div id=t style=\"width: fit-content; min-width: 360px\"><p style=\"width: 100%\">a</p></div>".to_string(),
            360.0,
        ),
    ] {
        for (align, share) in [("flex-start", 0.0), ("center", 0.5), ("end", 1.0)] {
            let html = format!(
                "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: {align}\">{item}</div>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                let x = (300.0 - width) * share;
                assert!(
                    (t.width - width).abs() < 0.5 && (t.x - x).abs() < 0.5,
                    "{html}: {t:?}"
                );
            }
        }
    }
    // Nor is one stretched past its limits, or that is as wide as its content.
    for (item, width) in [
        ("max-width: 150px", 150.0),
        ("max-width: 50%", 150.0),
        ("width: fit-content", 70.0),
        ("width: max-content", 70.0),
        ("", 300.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px\"><div id=t style=\"{item}\"><img width=70 height=10></div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!((t.width - width).abs() < 0.5, "{html}: {t:?}");
        }
    }
    // `width: stretch` fills the room wherever it is aligned.
    for (item, x, width) in [
        ("", 0.0, 300.0),
        ("align-self: flex-end", 0.0, 300.0),
        ("max-width: 200px", 50.0, 200.0),
        ("max-width: 200px; margin: 0 auto", 50.0, 200.0),
        ("margin: 0 10px", 10.0, 280.0),
        ("display: flex", 0.0, 300.0),
        ("display: flex; margin: 0 10px", 10.0, 280.0),
        ("max-width: 200px; margin: 0 10px", 50.0, 200.0),
        ("box-sizing: content-box; padding: 0 10%", 30.0, 240.0),
        (
            "box-sizing: content-box; max-width: 200px; padding: 0 20px",
            50.0,
            200.0,
        ),
        (
            "box-sizing: content-box; max-width: 200px; margin: 0 auto; padding: 0 20px",
            50.0,
            200.0,
        ),
        (
            "box-sizing: content-box; max-width: 50%; padding: 0 20px",
            75.0,
            150.0,
        ),
        (
            "box-sizing: content-box; margin: 0 10px 0 auto; padding: 0 20px",
            20.0,
            250.0,
        ),
        (
            "max-width: 200px; margin: 0 10px; align-self: end",
            90.0,
            200.0,
        ),
    ] {
        for keyword in ["-webkit-fill-available", "stretch", "-moz-available"] {
            let html = format!(
                "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: center\"><div id=t style=\"width: {keyword}; {item}\"><p>hi</p></div></div>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                assert!(
                    (t.width - width).abs() < 0.5 && (t.x - x).abs() < 0.5,
                    "{html}: {t:?}"
                );
            }
        }
    }
    let html = "<div style=\"display: flex; flex-flow: column wrap; align-items: center; width: 300px\"><button id=t style=\"width: stretch\">Pay</button></div>";
    for layout in both_ways(html, css) {
        // (Its text, without the edges.)
        assert!(rects(&layout, "t")[0].width > 270.0);
    }
    // Not as wide as a line that is cut off there.
    let long = "aa bb cc dd ee ff gg hh ii jj kk ll mm nn oo pp qq rr ss tt uu vv ww";
    let html = format!(
        "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px\"><div id=t style=\"width: stretch; margin: 0 10px\"><p style=\"overflow: hidden; white-space: nowrap\">{long}</p></div></div>"
    );
    for layout in both_ways(&html, css) {
        assert!((rects(&layout, "t")[0].width - 280.0).abs() < 0.5);
    }
    // A share of a card in a grid is one of the card as it came out, not of
    // what that was before it knew its room.
    for (card, item) in [
        (
            "max-width: 200px; display: flex; flex-direction: column",
            "width: 100%",
        ),
        (
            "max-width: 200px; display: flex; flex-direction: column",
            "width: 100%; display: flex",
        ),
        ("max-width: 400px", "width: 50%; padding: 0"),
        ("max-width: 400px", "width: 50%; max-width: 100%"),
    ] {
        let html = format!(
            "<div style=\"display: grid; width: 600px\"><div style=\"margin: 0 auto; {card}\"><div id=t style=\"{item}\"><p style=\"padding: 0 5%\">{long}</p></div></div></div>"
        );
        let t = rects(&lay_out(&html, css), "t")[0];
        assert!((t.width - 200.0).abs() < 0.5, "{html}: {t:?}");
    }
    // Nor what is around a part of such a share (a field), or in a column with a
    // line that is cut off.
    let column = "display: flex; flex-direction: column";
    let cut = format!("<p style=\"overflow: hidden; white-space: nowrap\">{long}</p>");
    let field = "<input style=\"width: 100%\">";
    for (card, inside, width) in [
        (
            "max-width: 400px",
            format!("<div style=\"width: 50%\"><div id=t><p>{long}</p>{field}</div></div>"),
            200.0,
        ),
        (
            "max-width: 400px",
            format!("<div style=\"max-width: 50%\"><div id=t><p>{long}</p>{field}</div></div>"),
            200.0,
        ),
        (
            &format!("max-width: 200px; {column}"),
            format!("{cut}<div id=t>{field}</div>"),
            200.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: grid; width: 600px\"><div style=\"margin: 0 auto; {card}\">{inside}</div></div>"
        );
        let t = rects(&lay_out(&html, css), "t")[0];
        assert!((t.width - width).abs() < 0.5, "{html}: {t:?}");
    }
    // One that fills its room holds what is so much of it, and what follows is
    // below all of that.
    let html = format!(
        "<div style=\"{column}; align-items: center; width: 300px\"><div style=\"{column}; width: stretch; margin: 0 10px\"><div style=\"width: 100%; aspect-ratio: 2\"></div></div><p id=t>next</p></div>"
    );
    for layout in both_ways(&html, css) {
        assert!((rects(&layout, "t")[0].y - 140.0).abs() < 0.5);
    }
    let html = format!(
        "<div style=\"{column}; align-items: center; width: 300px\"><div id=t style=\"{column}; align-items: center; width: stretch; max-width: 200px; margin: 0 10px\"><div style=\"{column}; align-items: center; max-width: 80%\"><p id=in style=\"width: 100%\">{long}</p></div></div></div>"
    );
    for layout in both_ways(&html, css) {
        assert!((rects(&layout, "t")[0].width - 200.0).abs() < 0.5);
        assert!((rects(&layout, "in")[0].width - 160.0).abs() < 0.5);
    }
    // Beside its margins, however deep it is, and what is in it is no wider.
    let grid = "display: grid; grid-template-columns: minmax(0, 1fr)";
    let html = format!(
        "<div style=\"{grid}; width: 600px\"><div style=\"{column}; align-items: center; margin: 0 auto; max-width: 300px\"><div style=\"{column}; align-items: center\"><p id=t style=\"width: stretch; margin: 0 10px\">{long} {long}</p></div></div></div>"
    );
    assert!((rects(&lay_out(&html, css), "t")[0].width - 280.0).abs() < 0.5);
    let html = format!(
        "<div style=\"{column}; align-items: center; width: 300px\"><div style=\"box-sizing: content-box; {column}; align-items: center; width: stretch; margin: 0 10px; max-width: 900px\"><div id=t style=\"display: grid; grid-template-columns: max-content 1fr\"><p>a</p><p>{long} {long} {long}</p></div></div></div>"
    );
    for layout in both_ways(&html, css) {
        assert!((rects(&layout, "t")[0].width - 280.0).abs() < 0.5);
    }
    // A percentage of padding counts in a card of a grid, too.
    let html = format!(
        "<div style=\"{grid}; width: 300px\"><div style=\"margin: 0 auto; max-width: 900px\"><div style=\"{column}; align-items: center; padding: 0 10%\"><div id=t style=\"{column}\"><div><p>{long}</p>{field}</div></div></div></div></div>"
    );
    assert!((rects(&lay_out(&html, css), "t")[0].width - 240.0).abs() < 0.5);
    // Of a margin, and of a padding of its own. (The card is 200px.)
    let words = "<span style=\"display: inline-block; width: 50px; height: 9px\"></span>".repeat(4);
    for (item, width) in [("margin: 0 10%", 160.0), ("padding: 0 10%", 160.0)] {
        let html = format!(
            "<div style=\"{grid}; width: 600px\"><div style=\"margin: 0 auto; {column}; align-items: center\"><div id=t style=\"{column}; {item}\"><div style=\"display: flex; align-self: center\"><div>{words}</div></div></div></div></div>"
        );
        let t = rects(&lay_out(&html, css), "t")[0];
        assert!((t.width - width).abs() < 0.5, "{html}: {t:?}");
    }
    // `fit-content` is no wider than a column of so many percent.
    let html = format!(
        "<div style=\"{column}; align-items: center; width: 900px\"><div style=\"{column}; align-items: center\"><div id=k style=\"{column}; align-items: center; max-width: 80%\"><div id=t style=\"width: fit-content\"><p>{long}</p>{field}</div></div></div></div>"
    );
    for layout in both_ways(&html, css) {
        let [k, t] = ["k", "t"].map(|id| rects(&layout, id)[0]);
        assert!((k.width - t.width).abs() < 0.5, "{k:?} {t:?}");
    }
    // The limits of a content box are of what is in it, whatever its padding is
    // of; also where it is stretched.
    let pad = "box-sizing: content-box; padding: 0 10%; max-width: 100px";
    let text = "aa bb cc dd ee ff gg hh ii";
    for (column, item, x, width) in [
        ("align-items: center", pad, 100.0, 100.0),
        (
            "",
            "box-sizing: content-box; padding: 0 10%; max-width: 100px; margin: 0 auto",
            100.0,
            100.0,
        ),
        (
            "",
            "box-sizing: content-box; padding: 0 20px; max-width: 80%",
            20.0,
            240.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; {column}\"><p id=t style=\"{item}\">{text} {text}</p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                (t.width - width).abs() < 0.5 && (t.x - x).abs() < 0.5,
                "{html}: {t:?}"
            );
        }
    }
    // Beside an `auto` margin it isn't stretched either.
    let html = format!(
        "<div style=\"display: flex; flex-direction: column; width: 300px\"><div id=t class=r style=\"margin-right: auto; justify-content: end\">{buttons}</div></div>"
    );
    for layout in both_ways(&html, css) {
        let t = rects(&layout, "t")[0];
        assert!((t.width - 90.0).abs() < 0.5 && t.x.abs() < 0.5, "{t:?}");
    }
    for text in ["Hi there", "<p>Hi</p><p>there</p>"] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: center\"><div id=t>{text}</div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                t.width < 100.0 && (t.x * 2.0 + t.width - 300.0).abs() < 0.5,
                "{html}: {t:?}"
            );
        }
    }
    // Its `%` padding is of the column: 30px on each side.
    let html = "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: center\"><div id=t style=\"padding: 0 10%\"><img width=70 height=10></div></div>";
    for layout in both_ways(html, css) {
        let t = rects(&layout, "t")[0];
        assert!(
            (t.x - 115.0).abs() < 0.5 && (t.width - 70.0).abs() < 0.5,
            "{t:?}"
        );
    }
    // One that clips its content sticks out by all of it, padded or not.
    let html = "<div style=\"display: flex; flex-direction: column; width: 300px\"><div id=t style=\"align-self: center; overflow: hidden; padding: 0 10px\"><img width=400 height=10></div></div>";
    for layout in both_ways(html, css) {
        let t = rects(&layout, "t")[0];
        assert!(
            (t.width - 400.0).abs() < 0.5 && (t.x + 50.0).abs() < 0.5,
            "{t:?}"
        );
    }
    // Negative margins give it more room than the column has.
    for align in ["flex-start", "center", "end"] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: {align}\"><div id=t style=\"margin: 0 -10px\"><img width=600 height=10 style=\"width: 100%\"></div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                (t.x + 10.0).abs() < 0.5 && (t.width - 320.0).abs() < 0.5,
                "{html}: {t:?}"
            );
        }
    }
    // With a ratio, as wide as the height that the column gives it makes it.
    for (item, width, height) in [
        (
            "<div id=t style=\"flex: 1; min-height: 0; aspect-ratio: 1\"></div>",
            200.0,
            200.0,
        ),
        (
            "<div id=t style=\"flex: 0 0 80px; aspect-ratio: 2\"></div>",
            160.0,
            80.0,
        ),
        (
            "<div style=\"flex: 1; min-height: 0\"><div id=t style=\"height: 100%; aspect-ratio: 1\"></div></div>",
            200.0,
            200.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; height: 200px; align-items: center\">{item}</div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                (t.width - width).abs() < 0.5
                    && (t.height - height).abs() < 0.5
                    && (t.x * 2.0 + width - 300.0).abs() < 0.5,
                "{html}: {t:?}"
            );
        }
    }
    // Not as wide as what is out of flow in it, and where the column has no
    // height, not wider than that.
    let long = "a ".repeat(400);
    for (column, item, width) in [
        ("height: 200px", "<div id=t style=\"position: relative; flex: 1; min-height: 0\"><i style=\"position: absolute; height: 100%; aspect-ratio: 1\"></i></div>".to_string(), 0.0),
        ("", format!("<div id=t style=\"aspect-ratio: 2\"><p>{long}</p></div>"), 300.0),
        ("min-height: 200px", "<div id=t style=\"flex: 1; min-height: 0; aspect-ratio: 1\"></div>".to_string(), 200.0),
        ("min-height: 200px", "<div id=t style=\"flex: 1; min-height: 0; aspect-ratio: 2\"><p>a</p></div>".to_string(), 300.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: center; {column}\">{item}</div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!((t.width - width).abs() < 0.5, "{html}: {t:?}");
        }
    }
    // One that fills its room does so whatever its limit, and whatever is in it.
    let fill = "width: -webkit-fill-available";
    for (item, x, width) in [
        (format!("<a id=t style=\"{fill}; max-width: 80%; padding: 0 12px\">a</a>"), 30.0, 240.0),
        (format!("<img id=t width=20 height=10 style=\"{fill}\">"), 0.0, 300.0),
        (format!("<iframe id=t style=\"{fill}; border: 0\"></iframe>"), 0.0, 300.0),
        (
            format!("<div style=\"display: flex; flex-direction: column; align-items: center\"><p style=\"width: 200px; height: 9px\"></p><div id=t style=\"{fill}; margin: 0 16px\"><p style=\"width: 100%\">a</p></div></div>"),
            66.0,
            168.0,
        ),
        (format!("<iframe id=t style=\"{fill}; align-self: stretch; border: 0\"></iframe>"), 0.0, 300.0),
        // (As a minimum it is no limit.)
        ("<div id=t style=\"min-width: -webkit-fill-available\"><p>a</p></div>".to_string(), 0.0, 300.0),
        ("<div id=t style=\"min-width: -webkit-fill-available\"><p style=\"width: 400px\">a</p></div>".to_string(), -50.0, 400.0),
        ("<div id=t style=\"width: max-content; min-width: stretch\"><p style=\"width: 400px\">a</p></div>".to_string(), -50.0, 400.0),
        // A row that fits its content is no wider than its column.
        (
            "<div id=t style=\"display: flex; width: fit-content\"><i class=b></i><p>a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a</p></div>".to_string(),
            0.0,
            300.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 300px; align-items: center\">{item}<div><p>x</p></div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                (t.x - x).abs() < 0.5 && (t.width - width).abs() < 0.5,
                "{html}: {t:?}"
            );
        }
    }
    // What is in it is no wider, in a card of a grid either.
    let html = "<div style=\"display: grid; width: 700px\"><div style=\"display: flex; flex-direction: column; align-items: center; max-width: 400px; margin: 0 auto\"><div style=\"width: -webkit-fill-available; margin: 0 16px\"><div id=t style=\"max-width: 640px\"><p style=\"max-width: 80%\">a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a</p></div></div></div></div>";
    for layout in both_ways(html, css) {
        let t = rects(&layout, "t")[0];
        assert!((t.width - 368.0).abs() < 0.5, "{t:?}");
    }
    // One that a `max-height` cuts off shows its end of a reversed column.
    let html = "<div style=\"display: flex; flex-direction: column-reverse; max-height: 20px; overflow: hidden\"><div id=b style=\"flex: none; height: 10px\"></div><div style=\"flex: none; height: 20px\"></div></div>";
    for layout in both_ways(html, css) {
        let b = rects(&layout, "b")[0];
        assert!((b.y - 10.0).abs() < 0.5, "{b:?}");
    }
}

/// A percentage in a column in a column is of what that is wide, once: how wide
/// it gets is asked before a percentage of it is anything (css-sizing §5.2.1).
#[test]
fn a_percentage_of_a_column_that_fits_its_text_counts_once() {
    let css = "* { margin: 0 } .c { display: flex; flex-direction: column }";
    let text = "some words that go on for a while and then some more ".repeat(4);
    for share in ["width", "max-width"] {
        for inner in ["", "align-items: center", "margin: 0 auto"] {
            for (before, after) in [("", ""), ("<div>", "</div>"), ("<div class=c>", "</div>")] {
                let html = format!(
                    "<div class=c style=\"width: 600px; align-items: center\"><div id=o class=c style=\"{inner}\"><h3>Title</h3>{before}<p id=t style=\"{share}: 80%\">{text}</p>{after}</div></div>"
                );
                let layout = lay_out(&html, css);
                let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
                assert!(
                    close(o.width, 600.0) && close(t.width, 480.0),
                    "{html}: {o:?} {t:?}"
                );
                assert!(
                    o.y + o.height >= t.y + t.height - 0.5,
                    "{html}: {o:?} {t:?}"
                );
            }
        }
    }
    // One as wide as its content is no wider for that.
    let html = format!(
        "<div class=c style=\"width: 600px; align-items: center\"><div id=o class=c><p id=t style=\"width: fit-content; max-width: 80%\">{text}</p><p>hi</p></div></div>"
    );
    let layout = lay_out(&html, css);
    let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
    assert!(
        close(o.width, 600.0) && close(t.width, 480.0),
        "{o:?} {t:?}"
    );
    // Nor is such a container narrower for a part of it.
    for display in ["", "display: flex; flex-direction: column"] {
        for (before, after) in [("", ""), ("<div class=c>", "</div>")] {
            let html = format!(
                "<div class=c style=\"width: 600px; align-items: center\"><div id=o style=\"width: fit-content; {display}\">{before}<canvas id=t width=400 height=100 style=\"width: 30%\"></canvas><p>hi</p>{after}</div></div>"
            );
            for layout in both_ways(&html, css) {
                let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
                assert!(
                    close(o.width, 400.0) && close(t.width, 120.0),
                    "{html}: {o:?} {t:?}"
                );
            }
        }
    }
    for (before, after) in [
        ("<div>", "</div>"),
        ("<a href=x>", "</a>"),
        ("<section><div>", "</div></section>"),
        ("<div class=c><div>", "</div></div>"),
    ] {
        for (outer, end) in [
            ("", ""),
            ("<div class=c style=\"align-items: center\">", "</div>"),
        ] {
            let html = format!(
                "<div class=c style=\"width: 600px; align-items: center\">{outer}<div id=o class=c>{before}<canvas id=t width=400 height=100 style=\"width: 50%\"></canvas>{after}<h3>hi</h3></div>{end}</div>"
            );
            for layout in both_ways(&html, css) {
                let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
                assert!(
                    close(o.width, 400.0) && close(t.width, 200.0),
                    "{html}: {o:?} {t:?}"
                );
            }
        }
    }
    // The edges of a content box are beside such a limit.
    for style in ["", "width: fit-content; align-self: center"] {
        let html = format!(
            "<div class=c style=\"width: 600px; align-items: center\"><div id=o class=c style=\"align-items: center\"><p id=t style=\"max-width: 80%; padding: 0 40px; {style}\">Some short text</p><p>hi</p></div></div>"
        );
        for layout in both_ways(&html, css) {
            let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
            assert!(
                t.height < 25.0 && close(t.x - o.x, o.x + o.width - t.x - t.width),
                "{html}: {o:?} {t:?}"
            );
        }
    }
    // Its percentage edges are part of the room it has.
    let layout = lay_out(
        "<div id=o class=c style=\"position: absolute; right: 0\"><p id=t style=\"margin-left: auto; padding: 0 10%\">Some words here</p></div>",
        css,
    );
    let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
    assert!(
        t.x >= o.x - 0.1 && t.x + t.width <= o.x + o.width + 0.1,
        "{o:?} {t:?}"
    );
    let line = "x".repeat(33);
    for style in ["margin: 0 auto", "align-self: center"] {
        let width = width_of(&line) * 1.05;
        let html = format!(
            "<div class=c style=\"width: {width}px\"><div id=t style=\"padding: 0 5%; {style}\">x {line}</div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                close(t.width, width_of(&line)) && t.height > 30.0,
                "{html}: {t:?}"
            );
        }
    }
}

/// The rows of a menu or a dialog that is cut off stay as tall as their text
/// (css-flexbox §4.5); what scrolls in it gives way. The legacy path squeezed
/// them all, and one of a `min-height` had no room to give.
#[test]
fn a_cut_off_column_squeezes_only_what_scrolls() {
    let column = |style: &str, items: &str| {
        let html = format!(
            "<div style=\"position: relative\"><div style=\"position: absolute; display: flex; flex-direction: column; width: 200px; {style}\">{items}</div></div>"
        );
        lay_out(&html, "p { margin: 0 }")
    };
    let rows = "<div id=r style=\"padding: 4px\">item</div>".repeat(5);
    for height in ["height: 60px", "max-height: 60px"] {
        let layout = column(&format!("{height}; overflow-y: auto"), &rows);
        for (i, r) in rects(&layout, "r").iter().enumerate() {
            let y = 4.0 + i as f32 * (r.height + 8.0);
            assert!(r.height > 19.0 && close(r.y, y), "{height} {i}: {r:?}");
        }
        let layout = column(
            &height.replace("60", "100"),
            "<div id=a style=\"height: 20px\"><p style=\"height: 20px\"></p></div><div id=b style=\"overflow: auto\"><p style=\"height: 300px\"></p></div><div id=c><p style=\"height: 20px\"></p></div>",
        );
        for (id, y, tall) in [("a", 0.0, 20.0), ("b", 20.0, 60.0), ("c", 80.0, 20.0)] {
            let b = rects(&layout, id)[0];
            assert!(
                close(b.y, y) && close(b.height, tall),
                "{height} {id}: {b:?}"
            );
        }
    }
    // One that says its height is no taller for it: what fills it or is
    // spread in it isn't what it needs.
    for (style, inside) in [
        ("", "<p>hi</p>"),
        ("", "<div style=\"height: 100%\">hi</div>"),
        ("display: flex", "<p>a</p><p>b</p>"),
        (
            "display: flex; flex-direction: column; justify-content: space-between",
            "<p>a</p><p>b</p>",
        ),
        ("display: flex; align-items: center", "<p>a</p>"),
    ] {
        for own in ["100%", "300px"] {
            let layout = column(
                "height: 300px",
                &format!(
                    "<div id=a style=\"height: 60px\">Logo</div><div id=b style=\"height: {own}; {style}\">{inside}</div>"
                ),
            );
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(
                close(a.height, 50.0) && close(b.y, 50.0) && close(b.height, 250.0),
                "{own} {style} {inside}: {a:?} {b:?}"
            );
        }
    }
    let layout = column(
        "height: 300px",
        "<canvas id=a width=400 height=200 style=\"width: 100%; height: 100%\"></canvas><div id=b style=\"height: 20px\"><p style=\"height: 20px\"></p></div>",
    );
    let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
    assert!(close(a.height, 280.0) && close(b.y, 280.0), "{a:?} {b:?}");
    // Some fields scroll by themselves.
    for (item, last) in [
        ("<textarea id=a rows=12></textarea>", 20.0),
        (
            "<select id=a multiple><option>a<option>b<option>c<option>d<option>e<option>f</select>",
            20.0,
        ),
    ] {
        let html = format!("{item}<div id=b style=\"height: {last}px; flex: none\"></div>");
        for height in ["height: 100px", "max-height: 100px"] {
            let layout = column(height, &html);
            let b = rects(&layout, "b")[0];
            assert!(close(b.y, 100.0 - last), "{height} {item}: {b:?}");
        }
    }
    // What a ratio makes of its width is what it needs (WPT css-sizing/
    // aspect-ratio/flex-aspect-ratio-046), and so is a player's own height.
    for (item, needs) in [
        (
            "<div id=a style=\"position: relative; width: 60px; aspect-ratio: 1\"></div>",
            60.0,
        ),
        (
            "<div id=a style=\"width: 60px; aspect-ratio: 1\"><p style=\"height: 90px\"></p></div>",
            90.0,
        ),
        (
            "<div id=a style=\"width: 60px; height: 95px; aspect-ratio: 1\"></div>",
            60.0,
        ),
        (
            "<video id=a width=120 height=80 style=\"display: block\"></video>",
            80.0,
        ),
        (
            "<object id=a data=a.svg style=\"display: block; width: 100%; height: 200px\"></object>",
            150.0,
        ),
    ] {
        let html = format!("{item}<div id=b style=\"height: 90px; flex: none\"></div>");
        for height in ["height: 100px", "max-height: 100px"] {
            let layout = column(height, &html);
            let b = rects(&layout, "b")[0];
            assert!(close(b.y, needs), "{height} {item}: {b:?}");
        }
    }
    // A column with a ratio grows with what is in it, wherever it aligns that.
    for align in ["center", "flex-end", "space-between"] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 80px; aspect-ratio: 1; justify-content: {align}\"><p id=a style=\"height: 50px\"></p><p style=\"height: 60px\"></p></div><div id=b></div>"
        );
        for layout in both_ways(&html, "* { margin: 0 }") {
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(close(a.y, 0.0) && close(b.y, 110.0), "{align}: {a:?} {b:?}");
        }
    }
    // (One that wraps, up to its longest line.)
    let html = "<div style=\"display: flex; flex-flow: column wrap; width: 200px; aspect-ratio: 1\"><p style=\"width: 60px; height: 90px\"></p><p style=\"width: 60px; height: 90px\"></p><p style=\"width: 60px; height: 90px\"></p></div><div id=b></div>";
    for layout in both_ways(html, "* { margin: 0 }") {
        assert!(close(rects(&layout, "b")[0].y, 200.0));
    }
    // A share of an item's height makes the item as wide, whatever says that
    // height, and what follows is under it.
    let square = "<i id=a style=\"display: block; height: 100%; aspect-ratio: 1\"></i>";
    let two = "<i id=a style=\"display: block; height: 100%; aspect-ratio: 1\"></i><i style=\"height: 100%; aspect-ratio: 1\"></i>";
    for (item, width, height) in [
        ("height: 50%", 100.0, 100.0),
        ("height: 80px", 80.0, 80.0),
        ("flex: 1; min-height: 0", 180.0, 180.0),
        ("flex: 1", 180.0, 180.0),
        ("display: flex; height: 50%", 200.0, 100.0),
        ("display: flex; flex: 0 0 60px", 120.0, 60.0),
    ] {
        let inside = if item.starts_with("display") {
            two
        } else {
            square
        };
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px; height: 200px\"><div id=t style=\"{item}\">{inside}</div><p id=b style=\"height: 20px; width: 10px\"></p></div>"
        );
        for layout in both_ways(&html, "* { margin: 0 }") {
            let [t, a, b] = ["t", "a", "b"].map(|id| rects(&layout, id)[0]);
            let x = (300.0 - width) / 2.0;
            assert!(close(t.width, width) && close(t.x, x), "{item}: {t:?}");
            assert!(close(a.width, height) && close(a.x, x), "{item}: {a:?}");
            assert!(close(b.y, height), "{item}: {b:?}");
        }
    }
    // So it does where the item has a limit that is a percentage or fits its
    // content, and one that is lower for what is beside it is narrower.
    for (item, below, size) in [
        (
            "flex: 1; max-width: 100%",
            "<p id=b style=\"height: 20px\"></p>",
            180.0,
        ),
        (
            "flex: 1; max-width: 90%; min-height: 0",
            "<p id=b style=\"height: 20px\"></p>",
            180.0,
        ),
        (
            "flex: 1; min-height: 0; width: fit-content",
            "<p id=b style=\"height: 20px\"></p>",
            180.0,
        ),
        (
            "flex: 1; min-height: 0",
            "<div id=b><p style=\"width: 50%\"><i class=s></i> <i class=s></i> <i class=s></i></p></div>",
            140.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px; height: 200px\"><div id=t style=\"{item}\">{square}</div>{below}</div>"
        );
        let css = "* { margin: 0 } .s { display: inline-block; vertical-align: top; width: 100px; height: 20px }";
        let layout = lay_out(&html, css);
        let [t, a, b] = ["t", "a", "b"].map(|id| rects(&layout, id)[0]);
        assert!(
            close(t.width, size) && close(a.width, size),
            "{item}: {t:?} {a:?}"
        );
        assert!(close(b.y, size), "{item}: {b:?}");
    }
    // One that is deeper in the item keeps the room there is, as nothing would
    // be left of it else.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px; height: 200px\"><div id=t style=\"flex: 1\"><div style=\"height: 100%\"><i id=a style=\"display: block; height: 100%; aspect-ratio: 1\"></i></div></div></div>";
    assert!(rects(&lay_out(html, "* { margin: 0 }"), "a")[0].width >= 200.0);
    // Or from what is beside it. In a column that is as tall as what is in it a
    // box is no share of that.
    let tall = "<p style=\"width: 20px; height: 200px\"></p>";
    for (row, beside, size) in [
        ("display: flex", tall, 100.0),
        ("display: flex; flex-wrap: wrap", tall, 100.0),
        ("display: block; max-height: 200px", "", 10.0),
    ] {
        let html = format!(
            "<div style=\"{row}; width: 300px\">{beside}<div style=\"display: flex; flex-direction: column; align-items: center\"><div id=t style=\"height: 50%; aspect-ratio: 1\"><p style=\"width: 10px; height: 10px\"></p></div><p id=b style=\"height: 20px; width: 10px\"></p></div></div>"
        );
        let layout = lay_out(&html, "* { margin: 0 }");
        let (t, b) = (rects(&layout, "t")[0], rects(&layout, "b")[0]);
        assert!(
            close(t.width, size) && close(b.y, size),
            "{row}: {t:?} {b:?}"
        );
    }
    // A `max-height` holds a box that is a share of the column, and a picture in
    // a column with no height of its own is no share of it.
    for (column, item, height) in [
        (
            "height: 200px",
            "<div id=a style=\"height: 80%; max-height: 50px; aspect-ratio: 1\"></div>",
            50.0,
        ),
        (
            "",
            "<canvas id=a width=40 height=40 style=\"display: block; height: 100%\"></canvas>",
            40.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex\"><div style=\"display: flex; flex-direction: column; align-items: center; {column}\">{item}<p id=b style=\"width: 10px; height: 10px\"></p></div></div>"
        );
        let b = rects(&lay_out(&html, "* { margin: 0 }"), "b")[0];
        assert!(close(b.y, height), "{item}: {b:?}");
    }
    // Where only a `max-height` holds the column, an item that is as wide as that
    // is as tall as its square, whatever its content would be by itself.
    let html = format!(
        "<div style=\"display: flex; flex-direction: column; width: 300px; max-height: 200px; overflow: auto\"><div style=\"flex: 1\">{square}</div><p id=b style=\"height: 20px\"></p></div>"
    );
    for layout in both_ways(&html, "* { margin: 0 }") {
        assert!(close(rects(&layout, "b")[0].y, 300.0));
    }
    // The column may have its height from its own, or from a row.
    for (row, column) in [
        (
            "display: flex; flex-direction: column; height: 200px",
            "flex: 1; min-height: 0",
        ),
        ("display: flex; height: 200px", "flex: 1"),
        ("display: flex; min-height: 200px", "flex: 1"),
        ("display: grid; grid-template-rows: 200px", ""),
    ] {
        let html = format!(
            "<div style=\"{row}; width: 300px\"><div style=\"{column}; display: flex; flex-direction: column; align-items: center\"><div id=t style=\"height: 80%; aspect-ratio: 1\"></div><p id=b style=\"height: 20px; width: 10px\"></p></div></div>"
        );
        let layout = lay_out(&html, "* { margin: 0 }");
        let (t, b) = (rects(&layout, "t")[0], rects(&layout, "b")[0]);
        assert!(close(t.width, 160.0) && close(t.x, 70.0), "{row}: {t:?}");
        assert!(close(b.y, 160.0), "{row}: {b:?}");
    }
    // A square that is a share of a height that nothing says makes no card fill
    // the column, whose button has a width of it.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px; height: 200px\"><div id=t><i style=\"display: block; height: 100%; aspect-ratio: 1\"></i><p style=\"width: 90px\"></p><button style=\"width: 100%; box-sizing: border-box\">a</button></div></div>";
    let t = rects(&lay_out(html, "* { margin: 0 }"), "t")[0];
    assert!(close(t.width, 90.0), "{t:?}");
    // One laid out again at the width that its height makes shrinks what is in
    // it as before.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px; height: 200px\"><div style=\"flex: 1; min-height: 0; aspect-ratio: 1/2; display: flex; flex-direction: column\"><div style=\"height: 100%\"></div><p id=a style=\"height: 20px; flex: none\"></p></div></div>";
    assert!(close(
        rects(&legacy(html, "* { margin: 0 }"), "a")[0].y,
        180.0
    ));
    // Those that align what is in them by their height do that by the one they
    // get.
    let layout = column(
        "max-height: 100px",
        "<div style=\"height: 60px; display: flex; align-items: end\"><p id=a style=\"height: 20px\"></p></div><div id=b style=\"height: 90px; flex: none\"></div>",
    );
    assert!(close(rects(&layout, "a")[0].y, 0.0) && close(rects(&layout, "b")[0].y, 20.0));
    // A width that the height made says nothing about how tall a picture needs
    // to be: a `<video>` of 2:1 is 150px by itself.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; height: 300px; width: 900px\"><div id=a style=\"height: 60px\"></div><video id=b style=\"aspect-ratio: 2; height: 100%\"></video><div id=c style=\"height: 40px\"></div></div>";
    let layout = legacy(html, "* { margin: 0 }");
    let heights = ["a", "b", "c"].map(|id| rects(&layout, id)[0].height);
    assert_eq!(heights, [45.0, 225.0, 30.0]);
    // Its height is what they need within their limits.
    let tall = "<p style=\"width: 50px; height: 60px\"></p>";
    for (style, one, other, expected) in [
        (
            "flex-direction: column-reverse",
            "flex: 1 1 0px; min-height: 200px",
            "height: 100px",
            [100.0, 0.0, 300.0],
        ),
        (
            "justify-content: end",
            "flex: 1 1 0px; min-height: 200px",
            "height: 20px",
            [0.0, 200.0, 220.0],
        ),
        (
            "justify-content: space-around",
            "flex: 0 0 300px; max-height: 200px",
            "height: 20px",
            [0.0, 200.0, 220.0],
        ),
        (
            "",
            "flex: 0 0 300px; max-height: 200px",
            "height: 20px; margin-top: auto",
            [0.0, 200.0, 220.0],
        ),
        (
            "max-height: 200px; flex-wrap: wrap; justify-content: flex-end",
            "flex: 0 1 20px",
            "flex: 0 1 20px",
            [0.0, 60.0, 120.0],
        ),
        (
            "height: 100px; flex-wrap: wrap",
            "flex: 1",
            "flex: 1",
            [0.0, 0.0, 100.0],
        ),
    ] {
        let inside = if one.contains("height") { "" } else { tall };
        let html = format!(
            "<div style=\"position: relative\"><div id=o style=\"position: absolute; display: flex; flex-direction: column; width: 200px; {style}\"><div id=a style=\"{one}\">{inside}</div><div id=b style=\"{other}\">{inside}</div></div></div>"
        );
        let layout = lay_out(&html, "p { margin: 0 }");
        let [a, b, o] = ["a", "b", "o"].map(|id| rects(&layout, id)[0]);
        assert!(
            [a.y, b.y, o.height]
                .iter()
                .zip(expected)
                .all(|(is, at)| close(*is, at)),
            "{html}: {a:?} {b:?} {o:?}"
        );
    }
    for (style, y) in [
        ("justify-content: center", 45.0),
        ("justify-content: flex-end", 90.0),
        ("flex-direction: column-reverse", 90.0),
    ] {
        let layout = column(
            &format!("min-height: 100px; {style}"),
            "<div id=a style=\"height: 10px\"></div>",
        );
        let a = rects(&layout, "a")[0];
        assert!(close(a.y, y), "{style}: {a:?}");
    }
}

/// A card that is as wide as what is in it is as tall as that is there, not in
/// all the room it had: what is next was far below it, or on it.
#[test]
fn a_fitted_column_is_as_tall_as_its_content_is_there() {
    let css =
        "* { margin: 0; box-sizing: border-box } .c { display: flex; flex-direction: column }";
    let picture = "<canvas width=300 height=200 style=\"width: 100%\"></canvas>";
    for item in [
        format!("<div>{picture}</div>"),
        format!("<div style=\"position: relative\">{picture}<b style=\"position: absolute; top: 0\">x</b></div>"),
        format!("<div class=c>{picture}</div>"),
        format!("<div style=\"overflow: hidden\"><p style=\"float: left; width: 30%\">{picture}</p>text</div>"),
        "<div style=\"position: relative; padding-top: 56.25%\"></div>".to_string(),
        "<div style=\"aspect-ratio: 16 / 9\"></div>".to_string(),
        "<p style=\"padding: 5%\">text</p>".to_string(),
        "<p style=\"margin: 5% 0\">text</p>".to_string(),
        "<p style=\"margin: 0 10px; padding: 0 5%\">short text</p>".to_string(),
        "<div class=c style=\"align-items: center\"><p style=\"padding: 10px 10%\">Get started</p></div>".to_string(),
    ] {
        let html = format!(
            "<div class=c style=\"width: 600px; align-items: center\"><div id=o class=c>{item}<h3 id=t>Title</h3></div><p id=e>end</p></div>"
        );
        for layout in both_ways(&html, css) {
            let [o, t, e] = ["o", "t", "e"].map(|id| rects(&layout, id)[0]);
            assert!(
                close(o.y + o.height, t.y + t.height) && close(e.y, o.y + o.height),
                "{html}: {o:?} {t:?} {e:?}"
            );
        }
    }
    // Where it is wider than its room, too.
    for wide in [
        "<h3 id=t style=\"white-space: nowrap\">{}</h3>",
        "<div id=t style=\"width: 500px; height: 9px\"></div>",
    ] {
        let text = "some more words ".repeat(12);
        let html = format!(
            "<div class=c style=\"width: 300px; align-items: center\"><div id=o class=c style=\"align-items: center\">{}<p id=p>{text}</p></div><p id=e>end</p></div>",
            wide.replace("{}", &text)
        );
        for layout in both_ways(&html, css) {
            let [o, p, e] = ["o", "p", "e"].map(|id| rects(&layout, id)[0]);
            assert!(
                close(p.y + p.height, o.y + o.height) && close(e.y, o.y + o.height),
                "{html}: {o:?} {p:?} {e:?}"
            );
        }
    }
    // Beside percentage margins it doesn't fill the room.
    let line = "x".repeat(20);
    let html = format!(
        "<div class=c style=\"width: {}px; align-items: center\"><div id=o class=c style=\"align-items: center\"><div id=t style=\"width: fit-content; margin: 0 5%\"><p>{line} {line}</p>{picture}</div></div></div>",
        width_of(&format!("{line} {line}")) * 1.05
    );
    let layout = lay_out(&html, css);
    let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
    assert!(close(t.width, o.width * 0.9), "{o:?} {t:?}");
}

/// A padded box that sticks out of a column by its longest word doesn't make
/// that column narrower in its row.
#[test]
fn a_padded_box_too_wide_for_its_column_leaves_the_column_its_share() {
    let css = "* { margin: 0 } .c { display: flex; flex-direction: column }";
    let row = |inner: &str| {
        format!(
            "<div style=\"display: flex; width: 300px\"><div id=o class=c style=\"min-width: 0; align-items: center\">{inner}</div><div>{}</div></div>",
            "more and more words ".repeat(3)
        )
    };
    let text = "hello worlds settings";
    let width = |html: &str| rects(&lay_out(html, css), "o")[0].width;
    let padded = width(&row(&format!(
        "<div class=c style=\"padding: 0 20px\"><div>{text}</div></div>"
    )));
    let spaced = width(&row(&format!(
        "<div class=c><div style=\"margin: 0 20px\">{text}</div></div>"
    )));
    assert!((padded - spaced).abs() < 1.0, "{padded} {spaced}");
}

/// A `<video>` of a percentage is 300px wide where its container asks how wide
/// what is in it wants to be (css-sizing §5.2.1): it was 0, so it vanished in a
/// fitted column or in an item of a row.
#[test]
fn a_player_of_a_percentage_holds_its_container_open() {
    for sources in ["", "<source src=a><source src=b>"] {
        for outer in ["flex-direction: column; align-items: center", ""] {
            let html = format!(
                "<div style=\"display: flex; width: 600px; {outer}\"><div><video id=t style=\"width: 100%; height: 90px\">{sources}</video><p>Hi</p></div></div>"
            );
            let layout = lay_out(&html, "p { margin: 0 }");
            let t = rects(&layout, "t")[0];
            assert!((t.width - 300.0).abs() < 0.5, "{html}: {t:?}");
        }
    }
    // (One of so many px, up to that, is as wide as it says.)
    let layout = lay_out(
        "<div style=\"display: flex; width: 900px; flex-direction: column; align-items: center\"><div id=o><video id=t width=640 style=\"max-width: 100%\"></video><button>Play</button></div></div>",
        "",
    );
    let (o, t) = (rects(&layout, "o")[0], rects(&layout, "t")[0]);
    assert!(
        (o.width - 640.0).abs() < 0.5 && (t.x - 130.0).abs() < 0.5,
        "{o:?} {t:?}"
    );
    // (One with a ratio, which the legacy layout lays out.)
    for (width, before, after) in [
        ("max-width: 100%", "", ""),
        ("width: 100%", "<div>", "</div>"),
        ("width: 100%", "<div>", "<p>Hi</p></div>"),
        ("max-width: 100%", "<div>", "<p>Hi</p></div>"),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 600px; flex-direction: column; align-items: center\">{before}<video id=t style=\"{width}; aspect-ratio: 2\"></video>{after}</div>"
        );
        let layout = lay_out(&html, "p { margin: 0 }");
        let t = rects(&layout, "t")[0];
        assert!(
            (t.width - 300.0).abs() < 0.5 && (t.height - 150.0).abs() < 0.5,
            "{html}: {t:?}"
        );
    }
}

/// A reversed row or column runs backwards from its end, on both paths: only
/// taffy did. In a box that scrolls, what is too long stays where the scroll
/// reaches.
#[test]
fn a_reversed_container_runs_from_its_end() {
    let items = "<div id=b style=\"flex: none; width: 50px; height: 50px\"></div>".repeat(3);
    for (style, expected) in [
        ("", [150.0, 100.0, 50.0]),
        ("justify-content: flex-end", [100.0, 50.0, 0.0]),
        ("justify-content: start", [100.0, 50.0, 0.0]),
        ("justify-content: end", [150.0, 100.0, 50.0]),
        ("justify-content: center", [125.0, 75.0, 25.0]),
        ("justify-content: space-between", [150.0, 75.0, 0.0]),
        ("gap: 10px", [150.0, 90.0, 30.0]),
    ] {
        for (direction, is_row) in [("row-reverse", true), ("column-reverse", false)] {
            let html = format!(
                "<div style=\"display: flex; flex-direction: {direction}; width: 200px; height: 200px; {style}\">{items}</div>"
            );
            for layout in both_ways(&html, "") {
                for (b, at) in rects(&layout, "b").iter().zip(expected) {
                    let main = if is_row { b.x } else { b.y };
                    assert!((main - at).abs() < 0.5, "{html}: {b:?}");
                }
            }
        }
    }
    for (overflow, last) in [("visible", -50.0), ("auto", 0.0)] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column-reverse; height: 100px; overflow-y: {overflow}\">{items}</div>"
        );
        let b = rects(&legacy(&html, ""), "b")[2];
        assert!((b.y - last).abs() < 0.5, "{html}: {b:?}");
    }
    for word in ["end", "right"] {
        for overflow in ["auto", "scroll", "overlay"] {
            let html = format!(
                "<div style=\"display: flex; flex-direction: row-reverse; justify-content: {word}; width: 100px; overflow: {overflow}\">{items}</div>"
            );
            for layout in both_ways(&html, "") {
                let b = rects(&layout, "b")[2];
                assert!(b.x.abs() < 0.5, "{html}: {b:?}");
            }
        }
    }
}

/// `auto` margins along the main axis take the room that is left, before
/// `justify-content` does (css-flexbox §8.1). The legacy path gave them none.
#[test]
fn auto_margins_along_the_main_axis_take_the_free_space() {
    for (style, margins, expected) in [
        (
            "justify-content: end",
            ["0 auto 0 0", "0", "0"],
            [0.0, 220.0, 260.0],
        ),
        (
            "justify-content: space-around",
            ["0", "0", "0 0 0 auto"],
            [0.0, 40.0, 260.0],
        ),
        (
            "justify-content: center",
            ["0 auto", "0", "0"],
            [90.0, 220.0, 260.0],
        ),
        (
            "flex-direction: row-reverse",
            ["0", "0", "0 auto 0 0"],
            [260.0, 220.0, 0.0],
        ),
        (
            "width: 100px; justify-content: end",
            ["0 auto 0 0", "0", "0"],
            [-20.0, 20.0, 60.0],
        ),
    ] {
        let items: String = margins
            .iter()
            .map(|margin| {
                format!("<div id=b style=\"flex: none; width: 40px; height: 10px; margin: {margin}\"></div>")
            })
            .collect();
        let html = format!("<div style=\"display: flex; width: 300px; {style}\">{items}</div>");
        for layout in both_ways(&html, "") {
            for (b, x) in rects(&layout, "b").iter().zip(expected) {
                assert!((b.x - x).abs() < 0.5, "{html}: {b:?}");
            }
        }
    }
    let html = "<div style=\"display: flex; flex-direction: column; height: 100px\"><div id=b style=\"height: 10px; margin-top: auto\"></div></div>";
    for layout in both_ways(html, "") {
        let b = rects(&layout, "b")[0];
        assert!((b.y - 90.0).abs() < 0.5, "{b:?}");
    }
}

/// `wrap-reverse` turns the lines around, but `start` and `end` stay the sides
/// of the container.
#[test]
fn lines_are_where_align_content_says() {
    let items = "<div id=b style=\"flex: none; width: 80px; height: 20px\"></div>".repeat(3);
    for (style, expected) in [
        ("wrap; align-content: end", [60.0, 60.0, 80.0]),
        ("wrap-reverse; align-content: end", [80.0, 80.0, 60.0]),
        ("wrap-reverse; align-content: start", [20.0, 20.0, 0.0]),
        (
            "wrap-reverse; align-content: flex-start",
            [80.0, 80.0, 60.0],
        ),
        ("wrap-reverse; align-content: flex-end", [20.0, 20.0, 0.0]),
        ("wrap; align-content: space-evenly", [20.0, 20.0, 60.0]),
        // Too many lines stick out at the side they are aligned to.
        (
            "wrap; height: 30px; align-content: end",
            [-10.0, -10.0, 10.0],
        ),
        (
            "wrap; height: 30px; align-content: center",
            [-5.0, -5.0, 15.0],
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 200px; height: 100px; flex-wrap: {style}\">{items}</div>"
        );
        for layout in both_ways(&html, "") {
            for (b, y) in rects(&layout, "b").iter().zip(expected) {
                assert!((b.y - y).abs() < 0.5, "{html}: {b:?}");
            }
        }
    }
}

/// One with an `auto` margin across sticks out at the end only (css-flexbox
/// §8.1), so that the start of a tall dialog can be scrolled to. So does one in
/// a line of its own that could wrap, and those of a reversed row.
#[test]
fn an_item_with_an_auto_margin_that_is_too_big_keeps_its_start() {
    let item = "width: 400px; height: 400px; flex-shrink: 0";
    for (style, margin) in [
        ("align-items: center", "auto"),
        ("align-items: flex-end", "auto 0"),
        ("flex-direction: column; align-items: center", "0 auto"),
        ("flex-direction: column; align-items: flex-end", "0 auto"),
        (
            "flex-flow: column wrap; height: auto; align-items: center",
            "0",
        ),
        (
            "flex-direction: row-reverse; justify-content: flex-end",
            "0",
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; width: 300px; height: 300px; {style}\"><div id=b style=\"{item}; margin: {margin}\">x</div></div>"
        );
        let b = rects(&legacy(&html, ""), "b")[0];
        assert!(b.x.abs() < 0.5 && b.y.abs() < 0.5, "{html}: {b:?}");
    }
}

/// A column that got as narrow as its longest word has its item in the middle
/// of that, not of the nothing it was measured in.
#[test]
fn a_centred_item_of_a_squeezed_column_stays_in_it() {
    let html = "<div style=\"display: flex; flex-direction: column; margin: 0 auto\"><div style=\"display: flex; width: 90%\"><p>Your order is in. We tell you when it is on its way.</p><div id=c style=\"display: flex; flex-direction: column; align-items: center; flex: 1\"><button id=b>Continue</button></div></div></div>";
    let html = format!(
        "<div style=\"width: 320px; display: flex; flex-direction: column; align-items: center\">{html}</div>"
    );
    let layout = lay_out(&html, "* { box-sizing: border-box; }");
    let [b, c] = ["b", "c"].map(|id| rects(&layout, id)[0]);
    assert!(b.x >= c.x && right(b) <= right(c), "{b:?} {c:?}");
}

/// The padding, border and margin of a column's item that is as wide as its
/// text come off the room for that text.
#[test]
fn a_padded_item_of_a_column_stays_in_it() {
    let text = "Your card was declined. Please check the number and try again.";
    for align in ["flex-start", "center", "flex-end"] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; width: 320px; align-items: {align}\"><p id=b style=\"margin: 0 4px; padding: 12px 20px; border: 1px solid\">{text}</p></div>"
        );
        let b = rects(&legacy(&html, ""), "b")[0];
        assert!(
            (b.x - 25.0).abs() < 0.5 && (b.width - 270.0).abs() < 0.5,
            "{html}: {b:?}"
        );
    }
    // Not a percentage of a column that is as wide as the text without it.
    let html = "<div style=\"display: grid; width: 320px\"><div style=\"display: flex; flex-direction: column; align-items: center\"><p id=b style=\"margin: 0 5% 0 0\">Free shipping on all orders</p></div></div>";
    let b = rects(&legacy(html, ""), "b")[0];
    assert!(b.height < 30.0, "{b:?}");
}

/// A grid with columns of so many percent is as wide as what is in them where
/// nothing says how wide it is (css-grid §7.2.1), not as their longest words.
#[test]
fn a_grid_with_percent_columns_is_as_wide_as_its_content() {
    let css = "p { margin: 0; } img { display: block; max-width: 100%; }";
    let text = "<p>The council approved a new budget</p>";
    let grid = |style: &str, inner: &str| {
        format!(
            "<div id=g style=\"display: grid; grid-template-columns: 50% 50%; {style}\">{inner}</div>"
        )
    };
    let two = text.repeat(2);
    let wide = 2.0 * width_of("The council approved a new budget");
    for html in [
        format!("<div style=\"display: flex\">{}</div>", grid("", &two)),
        format!(
            "<div style=\"display: flex\">{}</div>",
            grid("overflow: hidden", &two)
        ),
        format!(
            "<div style=\"display: flex\">{}</div>",
            grid("flex-shrink: 0", &two)
        ),
        format!(
            "<div style=\"display: grid; grid-template-columns: auto 1fr\">{}</div>",
            grid("", &two)
        ),
        format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center\"><div style=\"display: flex\">{}</div></div>",
            grid("flex: 1", &two)
        ),
    ] {
        let html = format!("<div style=\"width: 900px\">{html}</div>");
        for layout in both_ways(&html, css) {
            let g = rects(&layout, "g")[0];
            assert!((g.width - wide).abs() < 1.0, "{html}: {g:?}");
        }
    }
    // And no wider than there is room, beside a picture that gets narrower.
    let html = format!(
        "<div style=\"width: 300px; display: flex\">{}</div>",
        grid("", &format!("<img width=600 height=40>{text}"))
    );
    for layout in both_ways(&html, css) {
        let g = rects(&layout, "g")[0];
        assert!((g.width - 300.0).abs() < 1.0, "{g:?}");
    }
}

/// A picture that says `width: auto` is as wide as its height makes it (CSS 2.1
/// §10.3.2), a percentage of a known height too, with the rest beside it.
#[test]
fn a_picture_as_tall_as_its_row_is_as_wide_as_that_makes_it() {
    let css = "* { box-sizing: border-box; } p { margin: 0; } img, canvas { max-width: 100%; }";
    for (html, width, height) in [
        (
            "<div style=\"display: flex; height: 64px\"><img id=a width=60 height=20 style=\"height: 100%; width: auto\"><p id=t>Products</p></div>",
            192.0,
            64.0,
        ),
        (
            "<div style=\"display: flex; height: 48px; align-items: center\"><img id=a width=32 height=32 style=\"height: 100%; width: auto\"><p id=t>Products</p></div>",
            48.0,
            48.0,
        ),
        (
            "<div style=\"display: flex; align-items: center\"><img id=a width=120 height=80 style=\"height: 120px; width: auto\"><p id=t>Products</p></div>",
            180.0,
            120.0,
        ),
        (
            "<div style=\"display: flex\"><canvas id=a width=60 height=20 style=\"padding: 4px\"></canvas><p id=t>Products</p></div>",
            60.0,
            20.0,
        ),
    ] {
        for layout in both_ways(html, css) {
            let [a, t] = ["a", "t"].map(|id| rects(&layout, id)[0]);
            assert!(
                (a.width - width).abs() < 0.5 && (a.height - height).abs() < 0.5,
                "{html}: {a:?}"
            );
            assert!(
                t.x + 0.5 >= right(a) && t.x < right(a) + 5.0,
                "{html}: {t:?}"
            );
        }
    }
    // In a block too, and so is a box with a ratio.
    for inner in [
        "<img id=a width=60 height=20 style=\"display: block; height: 100%; width: auto\">",
        "<div id=a style=\"aspect-ratio: 3; height: 100%; max-width: 80%\"></div>",
    ] {
        let html = format!("<div style=\"height: 64px\">{inner}</div>");
        for layout in both_ways(&html, css) {
            let a = rects(&layout, "a")[0];
            assert!(
                (a.width - 192.0).abs() < 0.5 && (a.height - 64.0).abs() < 0.5,
                "{html}: {a:?}"
            );
        }
    }
}

/// A row that says how wide a box is has room for all its items in it, in a
/// grid or around one too: what they answer there is rounded up.
#[test]
fn the_last_item_of_a_fitted_row_stays_in_it() {
    let css = "ul { display: flex; flex-wrap: wrap; gap: 16px; list-style: none; margin: 0; padding: 0; } img { max-width: 100%; }";
    let row = "<ul id=u><li>Free shipping</li><li>30-day returns</li><li>24/7 customer support</li><li>Careers</li></ul>";
    let picture = "<img width=300 height=100>";
    for html in [
        format!("<div style=\"display: grid\"><div style=\"margin: 0 auto\">{picture}{row}</div></div>"),
        format!("<div style=\"display: flex; flex-direction: column; align-items: center\"><div><div style=\"display: grid; gap: 8px\">{picture}{row}</div></div></div>"),
        "<div style=\"display: grid\"><div style=\"margin: 0 auto\"><ul id=u><img width=80 height=10><li>Careers</li><li>Contact us</li></ul></div></div>".to_string(),
    ] {
        for layout in both_ways(&html, css) {
            let u = rects(&layout, "u")[0];
            assert!(u.height < 30.0, "{html}: {u:?}");
        }
    }
}

/// The cards of a grid in a page that is as tall as the window stay as far
/// apart as they are tall, though they clip what is in them.
#[test]
fn cards_that_clip_do_not_lie_over_each_other() {
    let css = ".page { display: flex; flex-direction: column; height: 100px; } .g { display: grid; } .g > div { overflow: hidden; }";
    let cards: String = (0..8).map(|i| format!("<div id=c{i}>Line</div>")).collect();
    let html = format!("<div class=page><div class=g>{cards}</div><p id=f>Footer</p></div>");
    let layout = lay_out(&html, css);
    let mut end = 0.0;
    for i in 0..8 {
        let card = rects(&layout, &format!("c{i}"))[0];
        assert!(card.y + 0.5 >= end, "{i}: {card:?} after {end}");
        end = card.y + card.height;
    }
    assert!(rects(&layout, "f")[0].y + 0.5 >= end);
}

/// A picture that a percentage of its row's height limits keeps its width in a
/// grid: the row is as tall as the picture.
#[test]
fn a_picture_in_a_grid_is_not_squeezed_by_its_height() {
    let css = "img { display: block; max-width: 100%; max-height: 100%; width: auto; }";
    for (style, width) in [
        ("height: 80px; place-items: center", 300.0),
        ("height: 300px; place-items: center", 300.0),
        ("height: 300px; grid-template-columns: auto 1fr", 300.0),
    ] {
        let html = format!(
            "<div style=\"width: 768px; display: grid; {style}\"><img id=a width=300 height=400></div>"
        );
        let a = rects(&lay_out(&html, css), "a")[0];
        assert!(
            (a.width - width).abs() < 0.5 && (a.height - 400.0).abs() < 0.5,
            "{html}: {a:?}"
        );
    }
}

/// One that gives way to its row does so in both directions: where the row says
/// how tall it is, or the picture has no height of its own.
#[test]
fn a_picture_in_a_grid_keeps_its_ratio() {
    let css = "img { display: block; max-width: 100%; max-height: 100%; } .a { width: auto; height: auto; } .w { width: auto; } .g { height: 200px; display: grid; justify-items: center; }";
    for (rows, class) in [
        ("minmax(0, 1fr)", "a"),
        ("minmax(0, 1fr)", "w"),
        ("100%", "a"),
        ("100%", "w"),
        ("auto", "a"),
    ] {
        let html = format!(
            "<div class=g style=\"grid-template-rows: {rows}\"><img id=a class={class} width=300 height=400></div>"
        );
        let a = rects(&lay_out(&html, css), "a")[0];
        let right = (a.width - 150.0).abs() < 0.5 && (a.height - 200.0).abs() < 0.5;
        assert!(right, "{html}: {a:?}");
    }
}

/// A picture as tall as its row is so too where the row is in a column.
#[test]
fn a_cover_picture_is_as_tall_as_its_row() {
    let css = ".c { display: flex; flex-direction: column; } .r { height: 300px; display: flex; } img { flex: 1; min-width: 0; height: 100%; }";
    let html = "<div class=c><div class=r><img id=a width=300 height=400><img id=b width=1200 height=800></div><p>Next</p></div>";
    let layout = lay_out(html, css);
    for id in ["a", "b"] {
        let picture = rects(&layout, id)[0];
        assert!((picture.height - 300.0).abs() < 0.5, "{id}: {picture:?}");
    }
}

/// The width of a table cell is what it wants, not what it needs: it doesn't
/// hold the column it is in that wide.
#[test]
fn a_wide_cell_does_not_push_the_next_column_away() {
    let css = ".g { width: 900px; display: grid; grid-template-columns: 1fr 200px; } .m { overflow: hidden; } .l, .b { display: table-cell; } .b { width: 10000px; }";
    let html = "<div class=g><div><div class=m><div class=l>A</div><div class=b>Post</div></div></div><div id=s>Side</div></div>";
    for layout in both_ways(html, css) {
        let side = rects(&layout, "s")[0];
        assert!((side.x - 700.0).abs() < 0.5, "{side:?}");
    }
}

/// A cell in no row is no wider than the box it is in: what is beside that box
/// isn't on it.
#[test]
fn a_cell_beside_text_is_as_wide_as_its_item() {
    let css = "* { box-sizing: border-box; } .f { width: 375px; display: flex; } .c { display: table-cell; width: 150px; height: 80px; } .p { padding: 4px; }";
    let text =
        "A new budget for the harbour, approved on Monday after a long debate in the council";
    for (cell, end) in [("div", "/div"), ("span", "/span")] {
        for class in ["c", "c p"] {
            let html = format!(
                "<div class=f><div><{cell} id=c class='{class}'><img width=48 height=48><{end}></div><p id=p>{text}</p></div>"
            );
            for layout in both_ways(&html, css) {
                let (cell, beside) = (rects(&layout, "c")[0], rects(&layout, "p")[0]);
                assert!(
                    cell.x + cell.width <= beside.x + 0.5,
                    "{html}: {cell:?} {beside:?}"
                );
            }
        }
    }
    let css = ".c { display: table-cell; width: 10000px; }";
    let html = format!("<div style=\"width: 300px\"><div id=c class=c>{text}</div></div>");
    for layout in both_ways(&html, css) {
        assert!((rects(&layout, "c")[0].width - 300.0).abs() < 0.5);
    }
}

/// A column of a grid that a `calc()` or `clamp()` of no percentage says the
/// width of is that wide, whatever is in it.
#[test]
fn a_calculated_column_is_as_wide_as_it_says() {
    let css = ".f { width: 320px; display: flex; } .g { flex: 1; display: grid; } .t { overflow: hidden; white-space: nowrap; }";
    for columns in [
        "minmax(100px, 1fr)",
        "minmax(clamp(100px, 10vw, 200px), 1fr)",
        "calc(5rem + 20px) 1fr",
    ] {
        let html = format!(
            "<div class=f><div id=g class=g style=\"grid-template-columns: {columns}\"><div><div class=t>Wireless noise-cancelling over-ear headphones 2026, black</div></div></div></div>"
        );
        for layout in both_ways(&html, css) {
            let grid = rects(&layout, "g")[0];
            assert!((grid.width - 320.0).abs() < 0.5, "{columns}: {grid:?}");
        }
    }
}

/// A column of less than one share is as wide as what is in it.
#[test]
fn a_column_of_half_a_share_holds_its_item() {
    let css =
        ".g { float: left; display: grid; grid-template-columns: 0.5fr; } #a { width: 100px; }";
    for layout in both_ways("<div id=g class=g><div id=a>x</div></div>", css) {
        assert!((rects(&layout, "g")[0].width - 100.0).abs() < 0.5);
    }
}

/// Gaps are counted however many items there are.
#[test]
fn a_row_of_many_items_counts_all_its_gaps() {
    let items = "<b></b>".repeat(65_537);
    let html = format!("<div id=o style=\"display: flex\"><div id=r class=r>{items}</div></div>");
    let layout = lay_out(&html, ".r { display: flex; gap: 1px; }");
    assert!(rects(&layout, "r")[0].width > 65_535.0);
}

/// The room a cell gives way to counts once: its item is as tall as the cell.
#[test]
fn an_item_is_as_tall_as_the_cell_in_it() {
    let css = ".i { width: 300px; } .c { display: table-cell; }";
    let text = "A new budget for the harbour, approved on Monday after a long debate";
    for style in [
        "display: flex",
        "display: flex; flex-direction: column; align-items: center",
        "display: grid",
    ] {
        for width in [320, 400, 10_000] {
            let html = format!(
                "<div class=i style=\"{style}\"><div id=i><div id=c class=c style=\"width: {width}px\">{text}</div></div></div>"
            );
            for layout in both_ways(&html, css) {
                let (item, cell) = (rects(&layout, "i")[0], rects(&layout, "c")[0]);
                assert!((cell.width - 300.0).abs() < 0.5, "{html}: {cell:?}");
                assert!(
                    (cell.height - item.height).abs() < 0.5,
                    "{html}: {item:?} {cell:?}"
                );
                assert!(item.height < 60.0, "{html}: {item:?}");
            }
        }
    }
}

/// A floated or absolute box is a block, whatever it says: its px width holds.
#[test]
fn a_cell_out_of_the_flow_is_as_wide_as_it_says() {
    let css = ".o { position: relative; width: 24px; height: 24px; } .c { display: table-cell; width: 200px; }";
    for style in ["float: left", "position: absolute", "position: fixed"] {
        let html = format!(
            "<div class=o><div id=c class=c style=\"{style}\">A new budget for the harbour</div></div>"
        );
        for layout in both_ways(&html, css) {
            let cell = rects(&layout, "c")[0];
            assert!((cell.width - 200.0).abs() < 0.5, "{style}: {cell:?}");
        }
    }
}

/// A `fit-content()` column needs no more than its limit.
#[test]
fn a_column_with_a_limit_does_not_widen_its_grid() {
    let css = ".f { width: 375px; display: flex; } #m { flex: 1; } .g { display: grid; grid-template-columns: fit-content(150px) 1fr; } .t { overflow: hidden; white-space: nowrap; }";
    let html = "<div class=f><div id=m><div class=g><div class=t>The council approved a new budget for the city library after a long debate</div><div>12 May</div></div></div></div>";
    for layout in both_ways(html, css) {
        assert!((rects(&layout, "m")[0].width - 375.0).abs() < 0.5);
    }
}

/// The texts of a grid in a centred card stay on their lines beside a button as
/// wide as the card.
#[test]
fn a_grid_in_a_centred_card_keeps_its_texts_on_a_line() {
    let css = ".c { display: flex; flex-direction: column; align-items: center; } .g { display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; } button { width: 100%; }";
    for size in 0..24 {
        let size = 13.0 + size as f32 * 0.2;
        let html = format!(
            "<div class=c style=\"font-size: {size}px\"><div><div class=g><b>Delivery</b><div id=a>All categories</div><b>Total</b><div id=b>12,000 won</div></div><button>OK</button></div></div>"
        );
        for layout in both_ways(&html, css) {
            for id in ["a", "b"] {
                let cell = rects(&layout, id)[0];
                assert!(cell.height < size * 2.0, "{size} {id}: {cell:?}");
            }
        }
    }
}

/// A button with a percentage for its width is no narrower than its word in a
/// row: that would lie over what is beside it.
#[test]
fn a_button_of_so_many_percent_holds_its_word_in_a_row() {
    let css =
        "* { box-sizing: border-box; margin: 0; } .f { display: flex; } button { padding: 0 7px; }";
    let words = ["Home", "Notifications", "Settings", "Me"];
    let buttons: String = (0..4)
        .map(|i| {
            format!(
                "<button id=b{i} style=\"width: 100%\"><span id=w{i}>{}</span></button>",
                words[i]
            )
        })
        .collect();
    let html = format!("<div class=f style=\"width: 320px\">{buttons}<div id=b4>x</div></div>");
    for layout in both_ways(&html, css) {
        for i in 0..4 {
            let (word, next) = (
                rects(&layout, &format!("w{i}"))[0],
                rects(&layout, &format!("b{}", i + 1))[0],
            );
            assert!(
                word.x + word.width <= next.x + 0.5,
                "{i}: {word:?} {next:?}"
            );
        }
    }
    let text = "We use cookies to give you the best experience on our website. By going on to use this site you agree to it.";
    let html = format!(
        "<div class=f style=\"width: 375px\"><p>{text}</p><button id=b style=\"max-width: 100%\"><span id=w>Accept</span></button></div>"
    );
    for layout in both_ways(&html, css) {
        let (word, button) = (rects(&layout, "w")[0], rects(&layout, "b")[0]);
        assert!(
            word.x + word.width <= button.x + button.width + 0.5,
            "{word:?} {button:?}"
        );
        assert!(button.x + button.width <= 375.5, "{button:?}");
    }
    // So many percent of the row are all it keeps.
    let html = format!(
        "<div class=f style=\"width: 300px\"><button id=b style=\"width: 10%\">Notifications</button><p>{text}</p></div>"
    );
    for layout in both_ways(&html, css) {
        assert!(rects(&layout, "b")[0].width < 30.5);
    }
}

/// A name beside a field or a block stays on its line in a grid with columns
/// as wide as what is in them.
#[test]
fn a_name_beside_a_field_stays_on_a_line() {
    let css = "* { box-sizing: border-box; margin: 0; } .f { display: flex; } .g { display: grid; grid-template-columns: auto auto; gap: 8px 12px; }";
    let values = [
        "<select><option>Seoul (GMT+9)</option></select>",
        "<div><p>Seoul (GMT+9)</p></div>",
        "<div><p>OK</p></div>",
    ];
    for size in 0..24 {
        let size = 13.0 + size as f32 * 0.2;
        for value in values {
            let html = format!(
                "<div class=f style=\"font-size: {size}px\"><div class=g><div id=a>Time zone</div>{value}</div></div>"
            );
            for layout in both_ways(&html, css) {
                let name = rects(&layout, "a")[0];
                assert!(name.height < size * 2.0, "{size} {value}: {name:?}");
            }
        }
    }
}

/// A row of only buttons that is wider than its column is as wide as they are
/// and hangs over the side that it is aligned away from, not cut on the right.
#[test]
fn a_row_of_buttons_too_wide_for_its_column_is_aligned() {
    let css = "* { box-sizing: border-box; margin: 0 } button { padding: 8px 16px } \
               .c { display: flex; flex-direction: column; width: 200px } \
               #r { display: flex; border: 1px solid }";
    let names = ["Overview", "Integrations", "Notifications"];
    let buttons = names.map(|it| format!("<button>{it}</button>")).concat();
    let last = "<button id=z>Settings</button>";
    for (align, over) in [("center", 0.5), ("flex-end", 1.0)] {
        let html = format!(
            "<div class=c style=\"align-items: {align}\"><div id=r>{buttons}{last}</div></div>"
        );
        for layout in both_ways(&html, css) {
            let (r, z) = (rects(&layout, "r")[0], rects(&layout, "z")[0]);
            assert!(r.width > 210.0, "{html}: {r:?}");
            // (Both of what is in them.)
            assert!(close(r.x - 1.0, (198.0 - r.width) * over), "{html}: {r:?}");
            assert!(close(right(z) + 17.0, right(r)), "{html}: {z:?} {r:?}");
        }
    }
}

/// The padding of a content box is beside its percentage: a button that wants
/// less than both is as wide as its word needs, and gives way to the text.
#[test]
fn a_padded_percent_button_is_as_wide_as_its_word() {
    let css = "body { margin: 0 } .f { display: flex; width: 320px } p { margin: 0 } \
               button { padding: 8px 24px }";
    let text = "We use cookies to give you the best experience on our website and \
                to see how it is used. By going on you agree to it.";
    for says in ["width: 30%", "max-width: 25%"] {
        let html = format!(
            "<div class=f><p id=p>{text}</p><button style=\"{says}\">\
             <span id=t>Subscribe</span></button></div>"
        );
        let [ours, theirs] = both_ways(&html, css);
        let (p, t) = (rects(&ours, "p")[0], rects(&ours, "t"));
        assert_eq!(t.len(), 1, "{html}: {t:?}");
        assert!(close(right(p) + 25.0, t[0].x), "{html}: {p:?} {t:?}");
        assert!(close(right(t[0]) + 25.0, 320.0), "{html}: {t:?}");
        assert!(
            close(p.width, rects(&theirs, "p")[0].width),
            "{html}: {p:?}"
        );
    }
}

/// What a grid's column is rounded up by is no room beside a float: a box that
/// clips would be there with none of its text to be seen.
#[test]
fn a_grid_column_as_wide_as_its_float_has_no_room_beside_it() {
    let css = "body { margin: 0 } p { margin: 0 } .v { overflow: hidden } td { padding: 0 } \
               table { width: 100%; border-spacing: 0 } b { float: left; white-space: nowrap }";
    let cart = |price: &str| {
        format!(
            "<table><tr><td><img style=\"float: left\" width=100 height=50>\
             <div class=v><span id=v>it</span></div></td>\
             <td style=\"white-space: nowrap\">{price}</td></tr></table>"
        )
    };
    let named =
        |label: &str| format!("<div><b>{label}</b><div class=v><span id=v>it</span></div></div>");
    for size in [12, 13, 14, 15] {
        for text in [
            "1,000",
            "12,900 won",
            "Subtotal amount",
            "Shipping",
            "Total",
        ] {
            for inner in [cart(text), named(text)] {
                let html = format!(
                    "<div style=\"width: 10px; font-size: {size}px\">\
                     <div style=\"display: grid; grid-template-columns: 1fr\">{inner}</div></div>"
                );
                for layout in both_ways(&html, css) {
                    let v = rects(&layout, "v");
                    assert!(v.len() == 1 && close(v[0].x, 0.0), "{html}: {v:?}");
                }
            }
        }
    }
}

/// Between `left` and `right` an absolute box is as wide as the room there
/// (CSS 2.1 §10.3.7), however wide what it clips or scrolls is. (With padding
/// of its own it gets that wider in a flex or grid parent, as before.)
#[test]
fn an_absolute_box_between_two_sides_is_no_wider_than_that() {
    let css = "* { box-sizing: border-box; margin: 0 } .c { position: relative; width: 200px; \
               height: 90px } .a { position: absolute; left: 0; right: 0; overflow: hidden } \
               .n { white-space: nowrap; overflow: hidden }";
    let long = "A very long product name that goes on and on";
    for (inside, own) in [
        ("<img width=1200 height=60>".to_string(), ""),
        (format!("<p class=n>{long}</p>"), "padding: 4px 8px"),
        (format!("<pre>{long}</pre>"), "overflow-x: auto"),
        (
            format!("<p class=n style=\"flex: 1; min-width: 0\">{long}</p><b>9</b>"),
            "display: flex; gap: 8px",
        ),
    ] {
        for parent in ["display: flex", "display: grid", ""] {
            // (After it an inline, so that the last is a line's.)
            let html = format!(
                "<div class=c style=\"{parent}\"><span>x</span>\
                 <div class=a style=\"{own}\">{inside}<i id=in style=\"display: block; \
                 position: absolute; left: 0; width: 100%; height: 1px\"></i></div></div>"
            );
            for layout in both_ways(&html, css) {
                let width = rects(&layout, "in")[0].width;
                assert!(width <= 216.5, "{html}: {width}");
            }
        }
    }
}

/// …and it gets all of that in a parent with side padding.
#[test]
fn a_bar_between_two_sides_reaches_over_its_parents_padding() {
    let css = "* { box-sizing: border-box; margin: 0 } \
               .c { position: relative; display: flex; padding: 0 20px 60px; width: 300px } \
               .a { position: absolute; left: 0; right: 0; bottom: 0; padding: 0 20px }";
    let text = "We use cookies to improve this site and to show you offers.";
    let html = format!("<div class=c><p>Page</p><div class=a><p id=in>{text}</p></div></div>");
    for layout in both_ways(&html, css) {
        let width = rects(&layout, "in")[0].width;
        assert!(close(width, 260.0), "{html}: {width}");
    }
}

/// A percentage height in a box of no height of its own is `auto`, also where
/// it is measured how wide the box around both wants to be.
#[test]
fn a_height_further_up_makes_no_picture_wider() {
    let css = "* { margin: 0 } img { display: block } .c { height: 260px; overflow: hidden } \
               table { border-spacing: 0 } td { padding: 0 }";
    for (picture, size) in [
        ("width: 100%; height: 100%", (240.0, 160.0)),
        ("max-width: 100%; max-height: 100%", (240.0, 160.0)),
        ("width: 100%; min-height: 100%", (240.0, 160.0)),
    ] {
        let inside = format!(
            "<div><img id=i width=240 height=160 style=\"{picture}\"></div><p>Leather bag</p>"
        );
        for html in [
            format!("<div class=c style=\"float: left\">{inside}</div>"),
            format!("<div class=c style=\"display: inline-block\">{inside}</div>"),
            format!("<div style=\"display: flex\"><div class=c>{inside}</div></div>"),
            format!("<table><tr><td class=c>{inside}</td></tr></table>"),
            // …and as the item of a column, a grid, or a row it isn't stretched in.
            format!(
                "<div class=c style=\"float: left; display: flex; flex-direction: column\">{inside}</div>"
            ),
            format!(
                "<div class=c style=\"display: inline-flex; flex-direction: column\">{inside}</div>"
            ),
            format!("<div class=c style=\"float: left; display: grid\">{inside}</div>"),
            format!(
                "<div style=\"display: flex\"><div class=c style=\"display: flex; flex-direction: column\">{inside}</div></div>"
            ),
        ] {
            for layout in both_ways(&html, css) {
                let i = rects(&layout, "i")[0];
                assert!(
                    close(i.width, size.0) && close(i.height, size.1),
                    "{html}: {i:?}"
                );
            }
        }
    }
}

/// A width that isn't read counts as `auto`, with a percentage for its limit too:
/// the box is as wide as its place, and the text in it.
#[test]
fn a_keyword_width_with_a_percent_limit_stays_in_its_place() {
    let css = "* { margin: 0 } .r { display: flex; width: 600px }";
    for (width, inside) in [
        ("width: min-content", "Order"),
        ("width: -webkit-fill-available", "Order"),
        (
            "width: max-content; display: grid",
            "<button>Order</button>",
        ),
        (
            "width: fit-content; display: grid",
            "<button>Order</button>",
        ),
    ] {
        for limit in ["max-width: 100%", "max-width: 50%", "min-width: 1%"] {
            let html = format!(
                "<div class=r><div id=g style=\"{width}; {limit}; text-align: center\">{inside}</div>\
                 <p id=n>Free shipping</p></div>"
            );
            for layout in both_ways(&html, css) {
                let (g, n) = (rects(&layout, "g")[0], rects(&layout, "n")[0]);
                assert!(right(g) <= n.x + 0.5, "{html}: {g:?} {n:?}");
            }
        }
    }
}

/// Items over different columns of a grid need their room side by side.
#[test]
fn items_over_several_columns_add_up() {
    let css = "* { margin: 0 } img { display: block } .r { display: flex; width: 375px } \
               .s { grid-column: span 2 }";
    for (columns, width) in [
        ("repeat(4, auto)", 240.0),
        ("repeat(4, 1fr)", 240.0),
        ("repeat(4, minmax(auto, 1fr))", 240.0),
        ("100px 20px repeat(2, auto)", 240.0),
    ] {
        let html = format!(
            "<div class=r><div id=g style=\"display: grid; grid-template-columns: {columns}\">\
             <div class=s><img width=120 height=40></div><div class=s><img width=120 height=40></div>\
             </div><p>Opening hours and other details of the shop</p></div>"
        );
        for layout in both_ways(&html, css) {
            let g = rects(&layout, "g")[0];
            assert!(close(g.width, width), "{html}: {g:?}");
        }
    }
}

/// A title over `max-content` columns keeps them as wide as all of it.
#[test]
fn an_item_over_max_content_columns_keeps_its_width() {
    let css = "* { margin: 0 } .r { display: flex; width: 375px; gap: 16px } \
               .s { grid-column: 1 / -1 }";
    for columns in [
        "repeat(2, max-content)",
        "auto max-content",
        "minmax(max-content, 1fr) auto",
    ] {
        let html = format!(
            "<div class=r><div id=g style=\"display: grid; grid-template-columns: {columns}\">\
             <div class=s id=t><b style=\"display: block; width: 180px\">Hours</b></div><p>Mon</p><p>9</p></div>\
             <p id=n>We are in the old town, two minutes from the station</p></div>"
        );
        for layout in both_ways(&html, css) {
            let (g, n) = (rects(&layout, "g")[0], rects(&layout, "n")[0]);
            assert!(g.width >= 180.0, "{html}: {g:?}");
            assert!(right(g) + 15.5 <= n.x, "{html}: {g:?} {n:?}");
        }
        // (The words of one that wraps count too, not only the longest.)
        let html = html.replace(
            "<b style=\"display: block; width: 180px\">Hours</b>",
            "Opening hours this week",
        );
        for layout in both_ways(&html, css) {
            let (t, n) = (rects(&layout, "t")[0], rects(&layout, "n")[0]);
            assert!(right(t) <= n.x + 0.5, "{html}: {t:?} {n:?}");
        }
    }
    // …but not beside an `fr` column: that one takes what is left, and the title
    // wraps in it (css-grid §12.5).
    for columns in [
        "max-content 1fr",
        "max-content minmax(0, 1fr)",
        "max-content 1fr max-content",
    ] {
        let html = format!(
            "<div class=r><img width=80 height=80><div id=g style=\"display: grid; grid-template-columns: {columns}\">\
             <div class=s>Free delivery on all orders over fifty dollars this week only</div><p>Mon</p><p>9</p></div></div>"
        );
        for layout in both_ways(&html, css) {
            let g = rects(&layout, "g")[0];
            assert!(close(g.width, 279.0), "{html}: {g:?}");
        }
    }
    // A px limit holds against what is over several columns.
    let html = "<div id=g style=\"float: left; display: grid; grid-template-columns: repeat(2, minmax(0px, 100px))\">\
                <div class=s><img width=1000 height=20></div></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "g")[0].width, 200.0));
    }
}

/// The height that a column gives an item it grows comes after its width.
#[test]
fn a_picture_in_a_grown_item_of_a_column_keeps_its_width() {
    let css = "* { margin: 0 } img { display: block } .g { flex: 1; min-height: 0 } \
               .c { display: flex; flex-direction: column; height: 360px }";
    for picture in [
        "width: 100%; height: 100%",
        "height: 100%",
        "max-height: 100%",
    ] {
        for around in ["float: left", "display: inline-flex", "width: fit-content"] {
            let html = format!(
                "<div class=c id=c style=\"{around}\"><div class=g><img id=i width=240 height=160 style=\"{picture}\"></div>\
                 <b>Name</b><p>12,000</p></div>"
            );
            for layout in both_ways(&html, css) {
                let (c, i) = (rects(&layout, "c")[0], rects(&layout, "i")[0]);
                assert!(
                    close(c.width, 240.0) && close(i.width, 240.0),
                    "{html}: {c:?} {i:?}"
                );
            }
        }
    }
}

/// A box in a phrasing tag that says it is one is as tall as the clamped lines
/// in it, and what follows starts there.
#[test]
fn a_clamped_title_in_a_phrasing_tag_ends_at_its_last_line() {
    let css = "* { margin: 0 } .n { width: 200px; line-height: 24px } \
               .t { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; max-height: 54px }";
    let title =
        "The council approved a new budget for the harbour works on Monday after a long debate";
    for display in ["table-cell", "flex", "grid", "block"] {
        let html = format!(
            "<div class=n><strong id=w style=\"display: {display}; overflow: hidden\"><a class=t id=t>\
             <span>{title}</span></a></strong><p id=n>01:57</p></div>"
        );
        for layout in both_ways(&html, css) {
            let (w, n) = (rects(&layout, "w")[0], rects(&layout, "n")[0]);
            assert!(
                close(w.height, 48.0) && close(n.y, 48.0),
                "{html}: {w:?} {n:?}"
            );
        }
    }
}

/// A label for screen readers in an icon button takes no room: neither one out
/// of the flow, nor what sticks out of a float.
#[test]
fn a_hidden_label_makes_no_button_wider() {
    let css = "* { margin: 0; padding: 0; box-sizing: border-box } li { list-style: none } \
               header { display: flex; justify-content: space-between; width: 375px } ul { display: flex } \
               .sr { position: absolute; width: 1px; height: 1px; overflow: hidden } \
               .ir { float: left; width: 20px; height: 20px; overflow: hidden; text-indent: -9999px } \
               .down { position: absolute; top: 100%; width: 300px }";
    let icon = "<svg width=20 height=20></svg>";
    for (tag, inside) in [
        (
            "button",
            format!("{icon}<span class=sr>Notifications</span>"),
        ),
        ("a", format!("{icon}<span class=sr>Notifications</span>")),
        (
            "a",
            format!("{icon}<span class=down>Notifications and messages</span>"),
        ),
        ("a", "<span class=ir>Notifications</span>".into()),
    ] {
        for display in ["flex", "inline"] {
            let html = format!(
                "<header><b>Logo</b><ul id=u>{}</ul></header>",
                format!("<li><{tag} style=\"display: {display}; border: 0\">{inside}</{tag}></li>")
                    .repeat(3)
            );
            for layout in both_ways(&html, css) {
                let u = rects(&layout, "u")[0];
                assert!(close(u.width, 60.0) && close(u.x, 315.0), "{html}: {u:?}");
            }
        }
    }
}

/// What is in a link or label with `display: flex` are its items: they have the
/// width they say, whatever their words need.
#[test]
fn an_inline_with_a_width_in_a_flex_link_has_it() {
    let css = "* { margin: 0 } .b { width: 300px } .c { overflow: hidden; white-space: nowrap }";
    for tag in ["a", "label"] {
        for (width, px) in [
            ("70%", 210.0),
            ("calc(100% - 100px)", 200.0),
            ("40px", 40.0),
        ] {
            let html = format!(
                "<div class=b><{tag} style=\"display: flex\"><span id=t class=c style=\"width: {width}\">\
                 The council approved a new budget for the harbour works</span><em id=d>11.26.</em></{tag}></div>"
            );
            for layout in both_ways(&html, css) {
                let (t, d) = (rects(&layout, "t")[0], rects(&layout, "d")[0]);
                assert!(close(t.width, px) && close(d.x, px), "{html}: {t:?} {d:?}");
            }
        }
    }
    // A link that is an item itself is a flex box already: what is beside such an
    // inline stays where `align-items` puts it.
    let html = "<div style=\"display: flex; flex-direction: column; width: 300px\">\
                <a style=\"display: flex; flex-direction: column; align-items: center\">\
                <span style=\"width: 64px\"><img width=64 height=64></span><b id=n>Jane Doe</b></a><p>Bio</p></div>";
    for layout in both_ways(html, css) {
        let n = rects(&layout, "n")[0];
        assert!(close(n.x + n.width / 2.0, 150.0), "{n:?}");
    }
    // What an item that grows starts from isn't its width.
    for flex in [
        "flex: 1; width: 0",
        "flex: 1 1 auto; width: 1%",
        "flex: 1; width: 60px",
    ] {
        let html = format!(
            "<div class=b><label style=\"display: flex\"><input type=checkbox>\
             <span id=t style=\"{flex}\">I agree to the terms of use</span></label></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t");
            assert!(t[0].width > 30.0 && t[0].height < 30.0, "{html}: {t:?}");
        }
    }
    let html = "<div class=b><a style=\"display: flex\"><span id=t class=c style=\"flex: 1; width: calc(100% - 80px)\">\
                The council approved a new budget for the harbour works</span><em id=d>11.26.</em></a></div>";
    for layout in both_ways(html, css) {
        let (t, d) = (rects(&layout, "t")[0], rects(&layout, "d")[0]);
        assert!(
            close(t.width + d.width, 300.0) && close(d.x, t.width),
            "{t:?} {d:?}"
        );
    }
    // A share of the row is one.
    let third = |name: &str, id: &str| {
        format!(
            "<span style=\"flex: 1; width: 33%; text-align: center\"><b id={id}>{name}</b></span>"
        )
    };
    let html = format!(
        "<div class=b><a style=\"display: flex\">{}{}{}</a></div>",
        third("Home", "h"),
        third("News", "n"),
        third("Shop", "s")
    );
    for layout in both_ways(&html, css) {
        assert!(rects(&layout, "h")[0].x > 20.0, "{html}");
        assert!(rects(&layout, "s")[0].x > 200.0, "{html}");
    }
    // (In a plain link they are inlines, which have none.)
    let html =
        "<div class=b><a><span id=t style=\"width: 40px\">Internationalization</span></a></div>";
    for layout in both_ways(html, css) {
        assert!(rects(&layout, "t")[0].width > 80.0);
    }
}

/// A picture drawn larger than it is may shrink back to that beside others.
#[test]
fn an_enlarged_picture_shrinks_in_a_row() {
    let css = "* { margin: 0 } .r { display: flex; width: 100px }";
    let html =
        "<div class=r><canvas id=t width=50 height=50 style=\"width: 200px\"></canvas></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "t")[0].width, 100.0));
    }
    let html =
        "<div class=r><canvas id=t width=300 height=50 style=\"width: 200px\"></canvas></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "t")[0].width, 200.0));
    }
}

/// The `width` attribute of a picture says nothing where CSS says a width: it
/// doesn't shrink to that. Nor does one that hasn't loaded, to no size at all.
#[test]
fn a_picture_does_not_shrink_to_its_attribute() {
    let css =
        "* { margin: 0 } .r { display: flex; width: 300px } p { flex: 1; white-space: nowrap }";
    for attributes in ["", "width=0 height=0", "width=64 height=32"] {
        let html = format!(
            "<div class=r><img id=t {attributes} style=\"width: 120px; height: auto\">\
             <p>The council approved a new budget for the harbour works</p></div>"
        );
        for layout in both_ways(&html, css) {
            assert!(close(rects(&layout, "t")[0].width, 120.0), "{html}");
        }
    }
    // A frame is 300px wide by itself.
    let html =
        "<div class=r><iframe id=t width=560 height=315></iframe><p>The council approved</p></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "t")[0].width, 300.0));
    }
}

/// Nor does one of a percentage, and a `<video>` or an `<svg>` keeps its width
/// beside a text as well.
#[test]
fn a_picture_of_a_share_keeps_it_in_a_row() {
    let css =
        "* { margin: 0 } .r { display: flex; width: 400px } p { flex: 1; white-space: nowrap }";
    for (picture, width) in [
        ("<img id=t width=0 height=0 style=\"width: 40%\">", 160.0),
        ("<img id=t style=\"width: 40%\">", 160.0),
        ("<video id=t style=\"width: 160px\"></video>", 160.0),
        ("<video id=t style=\"width: 40%\"></video>", 160.0),
        ("<video id=t style=\"width: 100%\"></video>", 300.0),
        // One that says no width is 300px wide, or as its height makes it.
        ("<video id=t></video>", 300.0),
        (
            "<video id=t style=\"flex: 1; height: 90px\"></video>",
            300.0,
        ),
        (
            "<video id=t style=\"flex: 1; aspect-ratio: 16/9\"></video>",
            300.0,
        ),
        ("<video id=t style=\"flex: 0 1 40%\"></video>", 300.0),
        ("<video id=t style=\"flex: 1; min-width: 0\"></video>", 0.0),
        ("<video id=t style=\"max-width: 40%\"></video>", 160.0),
        ("<video id=t><a href=x>Get it</a></video>", 300.0),
        ("<object id=t data=a.svg style=\"flex: 1\"></object>", 300.0),
        ("<object id=t style=\"flex: 1\"></object>", 0.0),
        ("<object id=t data=\"\" style=\"flex: 1\"></object>", 0.0),
        (
            "<video id=t style=\"flex: 1; height: 360px; aspect-ratio: 16/9\"></video>",
            640.0,
        ),
        (
            "<video id=t style=\"flex: 1; max-height: 90px; aspect-ratio: 16/9\"></video>",
            160.0,
        ),
        (
            "<canvas id=t width=50 height=50 style=\"width: 200px; max-width: 30%; padding: 0 12px\"></canvas>",
            50.0,
        ),
        (
            "<canvas id=t width=300 height=50 style=\"max-width: 30%; padding: 0 12px\"></canvas>",
            120.0,
        ),
        (
            "<video id=t style=\"flex: 1; height: 90px; aspect-ratio: 16/9\"></video>",
            160.0,
        ),
        (
            "<video id=t style=\"flex: 1; max-height: 90px; aspect-ratio: 16/9; padding: 0 12px; box-sizing: border-box\"></video>",
            136.0,
        ),
        (
            "<video id=t style=\"max-height: 200px; aspect-ratio: 16/9; padding: 20px 0; box-sizing: border-box\"></video>",
            300.0,
        ),
        (
            "<video id=t style=\"width: 100%; height: 100%; aspect-ratio: 16/9\"></video>",
            300.0,
        ),
        (
            "<video id=t style=\"width: 40%; max-height: 100%; aspect-ratio: 16/9\"></video>",
            160.0,
        ),
        (
            "<svg id=t width=48 height=24 style=\"width: 200px; height: 50px; aspect-ratio: 1\"></svg>",
            50.0,
        ),
        (
            "<svg id=t width=24 height=24 style=\"width: 200px; height: 40px; min-height: 80px\"></svg>",
            80.0,
        ),
        (
            "<svg id=t width=24 height=24 style=\"width: 200px; max-height: 12px\"></svg>",
            12.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 48 24\" style=\"width: 200px; height: 60px; padding: 12px; box-sizing: border-box\"></svg>",
            72.0,
        ),
        (
            "<video id=t style=\"width: fit-content; max-width: 100%\"></video>",
            300.0,
        ),
        (
            "<video id=t style=\"width: fit-content; max-width: 40%\"></video>",
            160.0,
        ),
        // One drawn larger than it is shrinks to that.
        (
            "<svg id=t viewBox=\"0 0 120 40\" width=120 height=40 style=\"width: 160px; max-width: 50%\"></svg>",
            120.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 24 24\" width=24 height=24 style=\"width: 64px; height: 64px; max-width: 50%\"></svg>",
            64.0,
        ),
        // A percentage limits one of so many px.
        (
            "<img id=t width=300 height=90 style=\"max-width: 40%\">",
            160.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 400 100\" width=400 height=100 style=\"max-width: 40%\"></svg>",
            160.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 24 24\" width=24 height=24 style=\"max-width: 40%\"></svg>",
            24.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 400 100\" width=400 height=100 style=\"width: 40%\"></svg>",
            160.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 120 30\" style=\"width: 100%; max-width: 120px\"></svg>",
            120.0,
        ),
        (
            "<svg id=t viewBox=\"0 0 120 30\" style=\"width: 20%; max-width: 120px\"></svg>",
            80.0,
        ),
    ] {
        let html = format!(
            "<div class=r>{picture}<p>The council approved a new budget for the harbour works and the old town</p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0].width;
            assert!(close(t, width), "{html}: {t}");
        }
    }
}

/// A picture in a row beside one that is held to its share has the room that
/// leaves.
#[test]
fn a_picture_beside_one_held_to_its_share_keeps_its_width() {
    let css = "* { margin: 0 } .r, .r div { display: flex }";
    for (html, width) in [
        (
            r#"<div class=r style="width: 300px"><div><video id=t style="width: 60px; height: 40px; max-width: 100%"></video><b>Shop</b></div><video style="max-width: 50%"></video></div>"#,
            60.0,
        ),
        (
            r#"<div class=r style="width: 400px"><div><svg id=t viewBox="0 0 100 40" width=100 height=40 style="width: 100%; max-width: 100px"></svg><p style="width: 80px; height: 20px"></p></div><svg viewBox="0 0 400 100" width=400 height=100 style="max-width: 40%"></svg></div>"#,
            100.0,
        ),
        (
            r#"<div class=r style="width: 400px"><div><svg id=t viewBox="0 0 100 40" width=100 height=40 style="width: 100%; max-width: 100px"></svg><p style="width: 80px; height: 20px"></p></div><svg viewBox="0 0 400 100" width=400 height=100 style="width: 40%"></svg></div>"#,
            100.0,
        ),
    ] {
        for layout in both_ways(html, css) {
            let t = rects(&layout, "t")[0].width;
            assert!(close(t, width), "{html}: {t}");
        }
    }
}

/// It is no more than its share of a row that got narrower with it.
#[test]
fn a_picture_is_its_share_of_a_row_that_narrows() {
    let css = "* { margin: 0; box-sizing: border-box } .r, .r div { display: flex } h3 { white-space: nowrap; overflow: hidden }";
    let html = r#"<div class=r style="width: 600px"><img width=200 height=150 style="min-width: 0"><div style="flex: 1; display: block"><h3>The council approved a new budget for the harbour works and the old town</h3></div><div id=r style="max-width: 60%"><p style="flex: 1; min-width: 0">More of the words in it</p><video id=t style="max-width: 20%; flex: 2 1 100px"></video><img width=50 height=50 style="width: 50px"></div></div>"#;
    for layout in both_ways(html, css) {
        let [t, row] = ["t", "r"].map(|id| rects(&layout, id)[0].width);
        assert!(t <= row * 0.2 + 0.5, "{t} of {row}");
    }
}

/// What is beside a `<video>`, or around it, has the room that leaves.
#[test]
fn a_player_is_no_wider_than_it_says_in_a_row() {
    let css = "* { margin: 0 } .r, .r div { display: flex }";
    for (html, x) in [
        // Its height is so much of the row's.
        (
            r#"<div style="height: 600px"><div class=r style="height: 200px; width: 800px"><video style="height: 100%; aspect-ratio: 2"></video><p id=t>Hi</p></div></div>"#,
            400.0,
        ),
        (
            r#"<div style="height: 600px"><div class=r style="height: 200px; width: 800px"><div style="height: 100%"><video style="height: 100%; aspect-ratio: 2"></video></div><p id=t>Hi</p></div></div>"#,
            400.0,
        ),
        // It says how wide and how tall it is, and a ratio.
        (
            r#"<div class=r style="width: 800px"><video width=640 height=360 style="max-width: 100%; aspect-ratio: 16/9"></video><p id=t style="width: 400px">Hi</p></div>"#,
            640.0,
        ),
        // The row in the row is as narrow as the other one leaves it.
        (
            r#"<div class=r style="width: 400px"><div><video style="max-width: 100%"></video></div><p id=t style="flex: none; width: 300px">Hi</p></div>"#,
            100.0,
        ),
        (
            r#"<div class=r style="width: 400px"><div><object data=a.svg style="max-width: 100%"></object></div><p id=t style="flex: none; width: 300px">Hi</p></div>"#,
            100.0,
        ),
        (
            r#"<div class=r style="width: 400px"><div style="width: 80%"><video style="max-width: 100%"></video></div><p id=t style="flex: none; width: 300px">Hi</p></div>"#,
            100.0,
        ),
        // Its negative margins draw what is beside it over it.
        (
            r#"<div class=r style="width: 800px"><div><video style="height: 90px; flex: 1; margin: 0 -16px"></video><p style="width: 40px">Hi</p></div><p id=t>Hi</p></div>"#,
            308.0,
        ),
        // It is a border box in a row with room.
        (
            r#"<div class=r style="width: 800px"><canvas width=50 height=50 style="width: 200px; max-width: 50%; padding: 0 12px"></canvas><p id=t>Hi</p></div>"#,
            224.0,
        ),
        (
            r#"<div class=r style="width: 375px"><div><object data=a.svg style="flex-basis: 120px; height: 90px; aspect-ratio: 16/9; max-width: 100%"></object></div><p id=t style="flex: none; width: 300px">Hi</p></div>"#,
            120.0,
        ),
        // How wide the row in the middle is comes from what is in it, or not.
        (
            r#"<div class=r style="width: 600px; flex-direction: column; align-items: center"><div id=t><video style="height: 200px; aspect-ratio: 2; max-width: 50%"></video></div></div>"#,
            100.0,
        ),
        (
            r#"<div class=r style="width: 800px; flex-direction: column; align-items: center"><main style="display: block"><section style="width: 400px"><div><svg viewBox="0 0 400 100" width=400 height=100 style="max-width: 40%"></svg><p id=t style="white-space: nowrap">The council approved a new budget for the harbour works and the old town</p></div></section></main></div>"#,
            360.0,
        ),
        // Its own width is no `max-width` of it.
        (
            r#"<div class=r style="width: 800px"><video style="width: fit-content; flex: 1; max-width: 480px"></video><p id=t>Hi</p></div>"#,
            480.0,
        ),
        // It fills a row narrower than itself, and no more.
        (
            r#"<div class=r style="width: 800px"><div style="width: 180px"><video style="width: -webkit-fill-available; height: 90px"></video></div><p id=t>Hi</p></div>"#,
            180.0,
        ),
        (
            r#"<div class=r style="width: 800px"><div style="width: 180px"><video style="max-width: stretch; height: 90px"></video></div><p id=t>Hi</p></div>"#,
            180.0,
        ),
        // It starts from a basis narrower than itself.
        (
            r#"<div class=r style="width: 600px"><div><video style="flex: 0 0 200px; height: 200px; aspect-ratio: 2; max-width: 50%"></video></div><p id=t>Hi</p></div>"#,
            400.0,
        ),
    ] {
        for layout in both_ways(html, css) {
            let t = rects(&layout, "t")[0].x;
            assert!(close(t, x), "{html}: {t}");
        }
    }
}

/// A percentage of a padding doesn't come out of a picture that is a border box.
#[test]
fn a_share_of_a_padding_leaves_the_picture() {
    let css = "* { margin: 0; box-sizing: border-box } .r { display: flex; width: 400px } p { white-space: nowrap }";
    for picture in [
        "<canvas id=t width=100 height=50 style=\"width: 200px; max-width: 35%; padding: 5%\"></canvas>",
        "<canvas id=t width=100 height=50 style=\"width: 200px; max-width: 100%; padding: 0 12%\"></canvas>",
        "<svg id=t width=100 height=50 style=\"width: 200px; max-width: 35%; padding: 5%\"></svg>",
        "<svg id=t width=100 height=50 style=\"width: 200px; max-width: 100%; padding: 0 5%\"></svg>",
        "<svg id=t width=100 height=50 style=\"width: 200px; padding: 0 5%\"></svg>",
    ] {
        let html = format!(
            "<div class=r>{picture}<p>The council approved a new budget for the harbour works and the old town</p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0].width;
            assert!(t > 99.9, "{picture}: {t}");
        }
    }
}

/// In a grid it is as wide as its column.
#[test]
fn a_player_is_as_wide_as_its_column() {
    let css = "* { margin: 0 } .g { display: grid; grid-template-columns: 1fr 1fr; width: 400px }";
    for style in ["", "max-width: 100%", "width: 100%; max-width: 100%"] {
        let html = format!(
            "<div class=g><video id=t style=\"{style}\"></video><p style=\"height: 90px\">Hi</p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(
                close(t.width, 200.0) && close(t.height, 90.0),
                "{html}: {t:?}"
            );
        }
    }
}

/// A row in a row keeps room for a `<video>` that says no width.
#[test]
fn a_row_keeps_room_for_a_player_in_it() {
    let css = "* { margin: 0 } .r { display: flex; width: 375px } .l { display: flex }";
    let html = "<div class=r><div id=l class=l><b>Hi</b><video id=t></video></div><p>Beside it there is a text of some length</p></div>";
    for layout in both_ways(html, css) {
        let (l, t) = (rects(&layout, "l")[0], rects(&layout, "t")[0]);
        assert!(
            close(t.width, 300.0) && right(t) <= right(l) + 0.5,
            "{l:?} {t:?}"
        );
    }
}

/// A grid in a row keeps room for the columns its items make too.
#[test]
fn a_grid_keeps_room_for_the_columns_its_items_make() {
    let css = "* { margin: 0 } .r { display: flex; width: 150px }
               .g { display: grid; grid-template-columns: auto; gap: 10px } b { display: block; width: 100px }";
    let html = "<div class=r><section id=t class=g><b>a</b><b style=\"grid-column: 2\">b</b></section></div>";
    let layout = &both_ways(html, css)[0];
    assert!(close(rects(layout, "t")[0].width, 210.0));
}

/// An `<svg>` with a `viewBox` alone is as wide as there is room: it leaves
/// what is beside it its own.
#[test]
fn an_svg_without_a_size_gives_way() {
    let css = "* { margin: 0 } .r { display: flex; width: 288px } .l { display: flex }";
    let svg = "<svg id=s viewBox=\"0 0 24 24\"><path d=\"M0 0\"/></svg>";
    for html in [
        format!("<div class=r>{svg}<p id=n>12</p></div>"),
        format!("<div class=r><b>by</b><div class=l>{svg}<p id=n>12</p></div></div>"),
        format!("<div class=r><a style=\"display: block\">{svg}</a><p id=n>12</p></div>"),
    ] {
        for layout in both_ways(&html, css) {
            let (s, n) = (rects(&layout, "s")[0], rects(&layout, "n")[0]);
            assert!(
                right(s) <= n.x + 0.5 && right(n) <= 288.5,
                "{html}: {s:?} {n:?}"
            );
        }
    }
}

/// Only the longest words of a long text are measured, in any order.
#[test]
fn the_longest_word_of_a_long_text_is_found() {
    let css = "* { margin: 0 } .o { width: 1px } .o > * { float: left }";
    let width = |text: &str| {
        let html = format!("<div class=o><p id=t>{text}</p></div>");
        rects(&lay_out(&html, css), "t")[0].width
    };
    for word in [
        "Internationalization",
        "WWWWWWWW",
        "iiiiiiiiiiiiiiiiiiiii",
        "1,234,567,890",
    ] {
        let own = width(word);
        for text in [
            format!("{word} is the longest of these"),
            format!("of these the longest is {word}"),
            format!("a long-debate in 가나다라 주문이 접수되었습니다. {word} is of these"),
        ] {
            assert!(close(width(&text), own), "{text}: {} {own}", width(&text));
        }
    }
    // A line doesn't break at every space.
    let own = width("———— ————");
    assert!(own > 1.5 * width("————"), "{own}");
    let text = "of these ———— ———— is the longest";
    assert!(close(width(text), own), "{} {own}", width(text));
}

/// An item with a percentage height in a row of a known height, in a column
/// that fits its content: taffy looks for how wide that is without the height.
#[test]
fn a_percent_height_holds_in_a_row_of_a_fitted_column() {
    let css = "body { margin: 0 } .c { display: flex; flex-direction: column; align-items: center } \
               .r { display: flex; height: 200px } svg { display: block }";
    for (own, height) in [
        ("height: 100%", 200.0),
        ("height: 60%", 120.0),
        ("min-height: 100%", 200.0),
        ("height: calc(100% - 8px)", 192.0),
    ] {
        for beside in [
            "<svg width=24 height=24 style=\"max-width: 100%\"></svg>",
            "<div style=\"max-width: 50%\">x</div>",
            "<div style=\"width: 50%\">x</div>",
        ] {
            let html = format!(
                "<div class=c><div class=r><div id=in style=\"{own}\">Menu</div>{beside}</div></div>"
            );
            for layout in both_ways(&html, css) {
                let tall = rects(&layout, "in")[0].height;
                assert!(close(tall, height), "{html}: {tall}");
            }
        }
    }
}

/// A percentage counts once in a fitted column too, and in a fitted box whose
/// other parts get narrower.
#[test]
fn a_percentage_in_a_fitted_column_counts_once() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; } button { display: block; width: 100%; }";
    let text = "Your card was declined. Please check the number and try again later.";
    for (part, width) in [("60%", 320.0), ("80%", 448.0)] {
        for html in [
            format!(
                "<div class=c><div class=c style=\"max-width: {width}px\" id=b><p id=q style=\"width: {part}\">{text}</p><div><h3>Order</h3><button>Go on</button></div></div></div>"
            ),
            format!(
                "<div class=c><div style=\"max-width: {width}px\" id=b><p id=q style=\"width: {part}\">{text}</p><div class=c><div style=\"max-width: 100%\"><button>Go on</button></div></div></div></div>"
            ),
        ] {
            let layout = lay_out(&format!("<div style=\"width: 768px\">{html}</div>"), css);
            let [b, q] = ["b", "q"].map(|id| rects(&layout, id)[0]);
            let share = if part == "60%" { 0.6 } else { 0.8 };
            assert!((b.width - width).abs() < 0.5, "{html}: {b:?}");
            assert!((q.width - share * width).abs() < 0.5, "{html}: {q:?}");
        }
    }
}

/// So does one in the middle of its column of a grid, which is no wider than
/// that column.
#[test]
fn a_percentage_in_the_middle_of_a_grid_column_counts_once() {
    let css = "* { box-sizing: border-box; margin: 0; } .g { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; width: 1000px; } .m { margin: 0 auto; }";
    for (style, wide, item, part) in [
        ("width: 75%", 600, 492.0, 369.0),
        ("width: 50%", 300, 300.0, 150.0),
        ("max-width: 100%", 600, 492.0, 492.0),
    ] {
        for limit in ["", "; max-width: 100%"] {
            let html = format!(
                "<div class=g><div class=m id=b style=\"padding: 0{limit}\"><img id=q width={wide} height=100 style=\"display: block; height: auto; {style}\"></div><p>Our story</p></div>"
            );
            let layout = lay_out(&html, css);
            let [b, q] = ["b", "q"].map(|id| rects(&layout, id)[0]);
            assert!((b.width - item).abs() < 0.5, "{html}: {b:?}");
            assert!((q.width - part).abs() < 0.5, "{html}: {q:?}");
        }
    }
}

/// A box that gets as wide as its content in an item of a row leaves the
/// items as wide as they were.
#[test]
fn a_box_that_gets_wider_keeps_the_shares_of_its_row() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: flex-start; }";
    let text = "Your payment could not be processed, please try another card. ".repeat(2);
    let html = format!(
        "<div style=\"display: flex; width: 600px\"><div class=c id=a><div id=b><div id=q style=\"width: 85%\">{text}</div></div></div><div id=d>{text}</div></div>"
    );
    let layout = lay_out(&html, css);
    let [a, b, q, d] = ["a", "b", "q", "d"].map(|id| rects(&layout, id)[0]);
    assert!(
        (a.width - 300.0).abs() < 0.5 && (d.x - 300.0).abs() < 0.5,
        "{a:?} {d:?}"
    );
    assert!(
        (b.width - 300.0).abs() < 0.5 && (q.width - 255.0).abs() < 0.5,
        "{b:?} {q:?}"
    );
}

/// A title that is cut in a block of an `<a>` with `display: flex` is cut at
/// the width of the list, not as wide as its text.
#[test]
fn a_cut_title_in_a_flex_link_is_no_wider_than_its_list() {
    let css = "* { margin: 0; padding: 0; } .f { display: flex; } .t { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; } .m { flex: 1; min-width: 0; }";
    let title = "Lorem ipsum dolor sit amet consectetur adipisicing elit sed do eiusmod tempor";
    for item in [
        format!("<a class=f><div id=t class=t>{title}</div></a>"),
        format!("<a class=f><div class=m><p id=t class=t>{title}</p></div></a>"),
        format!("<label class=f><div id=t class=\"t m\">{title}</div></label>"),
        format!("<a style=\"display: grid\"><div id=t class=t>{title}</div></a>"),
    ] {
        let html = format!("<div style=\"width: 300px\">{item}</div>");
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(t.width <= 300.5, "{html}: {t:?}");
        }
    }
}

/// A row that a column in the middle of another stretches is as wide as that
/// column, whatever is in it: its long title is cut, its tabs scroll.
#[test]
fn a_stretched_row_is_as_wide_as_its_column() {
    let css = "* { box-sizing: border-box; margin: 0; } p, b { white-space: nowrap; }";
    let title = "<b style=\"width: 40px; flex-shrink: 0\">A</b><p id=c style=\"overflow: hidden\">Lorem ipsum dolor sit amet consectetur adipisicing elit. Quisquam voluptatum laborum</p>";
    let tab = "<b style=\"width: 192px; flex-shrink: 0\">A</b>".repeat(4);
    for (inside, style, wide) in [
        (title, "", 448.0),
        (tab.as_str(), "overflow-x: auto", 448.0),
        (title, "margin: 0 -16px", 480.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center\"><div style=\"display: flex; flex-direction: column; max-width: 448px\"><div id=a style=\"display: flex; {style}\">{inside}</div><span>under it</span></div></div>"
        );
        for layout in both_ways(&html, css) {
            let a = rects(&layout, "a")[0];
            assert!((a.width - wide).abs() < 0.5, "{html}: {a:?}");
        }
    }
}

/// A percentage of a photo over an item that holds nothing else is of the box
/// it is placed in, not of that item.
#[test]
fn a_photo_over_an_empty_item_is_as_wide_as_its_box() {
    let css = "* { box-sizing: border-box; margin: 0; } .f { display: flex; } .r { position: relative; width: 270px; height: 200px; } .a { position: absolute; top: 0; left: 0; } .m { max-width: 100%; } .w { width: 100%; }";
    let photo = |class: &str, style: &str| {
        format!("<img id=t class=\"a {class}\" width=600 height=200 style=\"{style}\">")
    };
    for inside in [
        photo("w", "height: 100%"),
        photo("m", ""),
        photo("m", "width: 270px"),
        photo("m", "left: 50%"),
        "<div id=t class=\"a w\">Title</div>".to_string(),
        "<div id=t class=\"a m\" style=\"width: 300px\">Title of it</div>".to_string(),
        "<div id=t class=a style=\"right: 0\">Title of it</div>".to_string(),
    ] {
        for item in ["<a>", "<a style=\"display: block\">", "<div>", "<a> <i>"] {
            for outer in ["r f", "r"] {
                let float = if outer == "r" { "float: left" } else { "" };
                let html =
                    format!("<div class=\"{outer}\"><b style=\"{float}\">{item}{inside}</b></div>");
                for layout in both_ways(&html, css) {
                    let t = rects(&layout, "t")[0];
                    assert!(close(t.width, 270.0), "{html}: {t:?}");
                }
            }
        }
    }
}

/// A box in a column that is as wide as its content is so too, with a picture
/// or a form of percentages in it, and no wider than the page.
#[test]
fn a_block_in_a_fitted_column_fits_what_is_in_it() {
    let css = "* { box-sizing: border-box; margin: 0; } .c { display: flex; flex-direction: column; align-items: center; } .r { display: flex; }";
    let text = "<p>Lorem ipsum dolor sit amet consectetur adipisicing elit.</p>";
    for outer in [
        "display: flex; justify-content: center",
        "display: grid; place-items: center",
    ] {
        for inside in [
            "<div id=t><img style=\"display: block; width: 100%\" width=96 height=96></div>",
            "<div id=t style=\"position: relative\"><img style=\"display: block; width: 100%\" width=96 height=96></div>",
        ] {
            let html = format!(
                "<div style=\"{outer}; width: 1200px\"><div class=c>{inside}<h3>Jane Doe</h3>{text}</div></div>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                assert!(close(t.width, 96.0) && t.height < 97.0, "{html}: {t:?}");
            }
        }
    }
    // Its `%` padding comes on top of that, and a player takes the room.
    let line = "What is in this block";
    for (inside, at_least) in [
        ("<input style=\"display: block; width: 100%\">", 0.0),
        ("<img style=\"max-width: 100%\" width=20 height=20>", 0.0),
        ("<video style=\"width: 100%\"></video>", 300.0),
    ] {
        let html = format!(
            "<div class=c style=\"width: 1200px\"><div id=b style=\"padding: 0 10%\">{inside}<p><span id=t>{line}</span></p></div></div>"
        );
        // (A player has no width of its own in the other layout.)
        for layout in both_ways(&html, css)
            .into_iter()
            .take(if at_least > 0.0 { 1 } else { 2 })
        {
            let (b, t) = (rects(&layout, "b")[0], rects(&layout, "t"));
            assert_eq!(t.len(), 1, "{html}: {t:?}");
            assert!(b.width >= t[0].width.max(at_least) - 0.5, "{html}: {b:?}");
        }
    }
    let field = "<div style=\"flex: 1\"><input style=\"width: 100%; padding: 0 12px\"></div>";
    for (width, block) in [
        (
            375.0,
            format!(
                "<div id=t style=\"max-width: 448px\"><form class=r>{field}{field}<button>Go</button></form></div>"
            ),
        ),
        (
            320.0,
            format!(
                "<form id=t class=r style=\"max-width: 448px\">{field}<button style=\"white-space: nowrap; padding: 0 60px\">Subscribe now</button></form>"
            ),
        ),
        (
            320.0,
            format!(
                "<form id=t class=r style=\"min-width: 0\">{field}<button style=\"white-space: nowrap; padding: 0 60px\">Subscribe now</button></form>"
            ),
        ),
    ] {
        let html = format!(
            "<div class=c style=\"width: {width}px; padding: 0 16px\">{block}<p>next</p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!(t.x >= 15.5 && right(t) <= width - 15.5, "{html}: {t:?}");
        }
    }
}

/// css-flexbox §9.6: `auto` margins of an item that is wider than its column
/// are 0, so its start stays on the page.
#[test]
fn a_box_wider_than_its_column_starts_at_its_edge() {
    for margin in ["0 auto", "0 0 0 auto"] {
        for item in [
            "<p id=t style=\"M; width: 500px\">text</p>",
            "<div id=t style=\"M; min-width: 500px\">text</div>",
            "<div id=t style=\"M; min-width: 500px\"><p>one</p><p>two</p></div>",
            "<img id=t style=\"M; display: block\" width=500 height=20>",
            "<table style=\"M; width: 500px; border-spacing: 0\"><tr><td id=t style=\"padding: 0\">one</table>",
        ] {
            let item = item.replace('M', &format!("margin: {margin}"));
            let html = format!(
                "<div style=\"display: flex; flex-direction: column; width: 320px\">{item}</div>"
            );
            let t = rects(&lay_out(&html, "p { margin: 0 }"), "t")[0];
            assert!(close(t.x, 0.0) && t.width >= 499.0, "{html}: {t:?}");
        }
    }
}

/// CSS 2.1 §10.4: a `%` limit of an absolute box is of its containing block,
/// also between `left` and `right`.
#[test]
fn a_percent_limit_between_two_insets_is_of_the_containing_block() {
    for (css, width) in [
        ("max-width: 80%", 240.0),
        ("max-width: 95%", 268.0),
        (
            "max-width: 80%; box-sizing: border-box; padding: 0 10px",
            220.0,
        ),
        ("max-width: 80%; padding: 0 20px", 228.0),
    ] {
        let html = format!(
            "<div style=\"position: relative; width: 300px; height: 150px\"><a><div id=t style=\"position: absolute; left: 16px; right: 16px; {css}\">Some caption that is quite long to read on one line</div></a></div>"
        );
        let t = rects(&lay_out(&html, ""), "t")[0];
        assert!(close(t.width, width) && t.x >= 15.5, "{html}: {t:?}");
    }
}

/// A row may end after spaces, whatever is before and after them: the
/// shaper's rules hold a bracket to a quote, a colon to a word.
#[test]
fn a_line_ends_at_any_spaces() {
    let css = "* { margin: 0; padding: 0 }";
    for (text, first) in [
        ("\"Stockholm\" (Sweden)", "\"Stockholm\""),
        ("“Casablanca” (Restored)", "“Casablanca”"),
        ("“기생충” 「가」", "“기생충”"),
        ("Recommendation : yes", "Recommendation"),
        ("Documentation / FAQ", "Documentation"),
    ] {
        let width = |text: &str| {
            let html = format!("<div style=\"float: left\"><span id=t>{text}</span></div>");
            rects(&lay_out(&html, css), "t")[0].width
        };
        let room = width(first) + 1.0;
        let html = format!(
            "<div style=\"display: flex; width: {room}px\"><p id=p><span id=t>{text}</span></p></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t");
            assert_eq!(t.len(), 2, "{html}: {t:?}");
            assert!(close(t[0].width, room - 1.0), "{html}: {t:?}");
        }
    }
}

/// A content box of a percentage is that much and its padding: the next item
/// of the row is beside all of it.
#[test]
fn padded_percent_columns_are_beside_each_other() {
    let css = "body { margin: 0 } .r { display: flex } .r > * { padding: 12px 6px }";
    for (columns, share) in [
        ("<div id=a>x</div><div id=b>y</div>", 25.0),
        ("<div id=a>x</div><div id=b>y</div><div>z</div>", 33.0),
        (
            "<div id=a>Internationalization</div><div id=b>y</div>",
            10.0,
        ),
        (
            "<div id=a>x</div><div id=b>y</div><div>z</div><div>w</div>",
            25.0,
        ),
    ] {
        let html = format!("<div class=r style=\"width: 400px\">{columns}</div>");
        let css = format!("{css} .r > * {{ width: {share}% }}");
        let [ours, theirs] =
            both_ways(&html, &css).map(|it| (rects(&it, "a")[0], rects(&it, "b")[0]));
        let (a, b) = ours;
        assert!(close(b.x, right(a) + 12.0), "{html}: {ours:?}");
        assert!(
            close(a.width, theirs.0.width) && close(b.x, theirs.1.x),
            "{html}: {ours:?} {theirs:?}"
        );
    }
}

#[test]
fn a_box_with_lines_and_blocks_is_as_wide_as_they_are() {
    let css = "* { margin: 0; box-sizing: border-box; font-size: 10px } .s { display: inline-block; width: 60px; height: 20px } p { width: 40px; height: 10px } td { padding: 0 } table { border-spacing: 0 }";
    let s = "<i class=s></i>";
    for (content, width) in [
        (format!("{s}<p></p>"), 60.0),
        (format!("<p></p>{s}{s}"), 120.0),
        (format!("{s}<br>{s}{s}<p></p>"), 120.0),
        // Up to the room there is.
        (format!("{}<p></p>", s.repeat(6)), 300.0),
        ("<p></p><input style=\"width: 100%\">".to_string(), 160.0),
        ("<p></p><input style=\"width: auto\">".to_string(), 160.0),
        (
            "<p></p><video style=\"width: 100%; height: 20px\"></video>".to_string(),
            300.0,
        ),
        (
            "<p></p><video style=\"height: 20px\"></video>".to_string(),
            300.0,
        ),
        // (What is in it is for one that can't show it.)
        (
            "<p></p><video style=\"width: 100%; height: 20px\"><source><i class=s></i></video>".to_string(),
            300.0,
        ),
        // (A row counts what is in an item that grows, not what it grows from.)
        (
            "<p></p><div style=\"display: flex; gap: 10px\"><div style=\"flex: 1 1 0; min-width: 0\"><p></p></div><div style=\"flex: 1 1 0; min-width: 0\"><p></p></div></div>".to_string(),
            90.0,
        ),
        (
            "<div style=\"display: flex; gap: 10px\"><div style=\"flex: 1 1 10px\"><p></p></div><div style=\"flex: 1 1 10px\"><p></p></div></div>".to_string(),
            90.0,
        ),
    ] {
        for around in [
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 300px\"><div id=t>",
            "<div style=\"display: flex; flex-direction: column; width: 300px\"><div id=t style=\"margin: 0 auto\">",
        ] {
            let html = format!("{around}{content}</div></div>");
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                let fits = close(t.width, width) && close(t.x, (300.0 - width) / 2.0);
                assert!(fits, "{html}: {t:?}");
            }
        }
    }
    // So is a table, and it is in its place.
    let html = "<div style=\"display: grid; width: 300px\"><div id=t style=\"display: flex; flex-direction: column; align-items: center; margin: 0 auto; max-width: 200px\"><table><tr><td id=a><i class=s></i></td></tr></table><p></p></div></div>";
    let layout = lay_out(html, css);
    let (t, a) = (rects(&layout, "t")[0], rects(&layout, "a")[0]);
    assert!(close(t.x, 120.0) && close(t.width, 60.0), "{t:?}");
    assert!(close(a.x, 120.0), "{a:?}");
}

#[test]
fn a_fitted_box_is_as_tall_as_its_last_width_makes_it() {
    let css = "* { margin: 0; box-sizing: border-box } h2 { width: 100px; height: 20px } .c { height: 10px }";
    let cells = "<div class=c></div>".repeat(4);
    let square = "<div style=\"aspect-ratio: 1\"></div>";
    for (content, height) in [
        (
            format!(
                "<div style=\"display: grid; grid-template-columns: repeat(auto-fill, minmax(100px, 1fr))\">{cells}</div>"
            ),
            60.0,
        ),
        (
            format!(
                "<div style=\"display: grid; grid-template-columns: 1fr 1fr\">{square}{square}</div>"
            ),
            70.0,
        ),
        (
            "<div><div style=\"padding-top: 50%\"></div></div>".to_string(),
            70.0,
        ),
        // (A row whose items share its room: each square is half of it.)
        (
            format!(
                "<div style=\"display: flex\">{0}{0}</div>",
                "<div style=\"flex: 1\"><div style=\"aspect-ratio: 1\"></div></div>"
            ),
            70.0,
        ),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 1000px\"><section id=t style=\"display: flex; flex-direction: column\"><h2></h2>{content}</section><p id=b></p></div>"
        );
        let layout = lay_out(&html, css);
        let (t, b) = (rects(&layout, "t")[0], rects(&layout, "b")[0]);
        assert!(
            close(t.width, 100.0) && close(t.height, height),
            "{html}: {t:?}"
        );
        assert!(close(b.y, height), "{html}: {b:?}");
    }
}

#[test]
fn an_item_that_got_lower_lays_out_what_is_in_it_again() {
    let css = "* { margin: 0; box-sizing: border-box } p { width: 20px; height: 20px }";
    // In a column that is too low, what is centred in its header is still in it.
    let column = |header: &str| {
        format!(
            "<div style=\"display: flex; flex-direction: column; height: 100px\"><div id=h style=\"height: 60px; {header}\"><p id=l></p></div><div id=m><p style=\"height: 200px\"></p></div></div>"
        )
    };
    let layout = legacy(&column("display: flex; align-items: center"), css);
    let at = |id| rects(&layout, id)[0];
    assert!(close(at("h").height, 20.0), "{:?}", at("h"));
    assert!(
        close(at("l").y, 0.0) && close(at("m").y, 20.0),
        "{:?}",
        at("l")
    );
    // A limit that is a share of what is around a box isn't one of the box.
    let html = "<div style=\"height: 600px\"><div style=\"width: 300px; aspect-ratio: 1; max-height: 80%; display: flex; flex-direction: column; justify-content: center\"><p id=t></p></div></div>";
    for layout in both_ways(html, css) {
        let t = rects(&layout, "t")[0];
        assert!(close(t.y, 140.0), "{t:?}");
    }
    // What gets its width from its height has its limits, and the room there is.
    for (column, item, width, height) in [
        (
            "height: 300px",
            "min-height: 0; max-height: 200px",
            200.0,
            200.0,
        ),
        ("height: 300px", "max-height: 50%", 150.0, 150.0),
        ("min-height: 600px", "max-width: 100%", 400.0, 0.0),
    ] {
        let html = format!(
            "<div style=\"display: flex; flex-direction: column; align-items: center; width: 400px; {column}\"><p></p><div id=t style=\"flex: 1; aspect-ratio: 1; {item}\"><p></p></div></div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            let fits = close(t.width, width) && (height == 0.0 || close(t.height, height));
            assert!(fits, "{html}: {t:?}");
        }
    }
    // In a column that is as tall as what is in it an item is as wide as that:
    // at the width of its ratio a picture in it would be taller.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; width: 400px\"><div id=t style=\"flex: 1; aspect-ratio: 2\"><div style=\"width: 20px; height: 10px\"></div><div style=\"padding-top: 100%\"></div></div><p id=l></p></div>";
    for layout in both_ways(html, css) {
        let (t, l) = (rects(&layout, "t")[0], rects(&layout, "l")[0]);
        assert!(close(t.width, 20.0) && close(l.y, 30.0), "{t:?} {l:?}");
    }
    // What got lower is as wide as what is a share of that.
    let html = "<div style=\"display: flex; flex-direction: column; align-items: center; width: 400px; height: 300px\"><div id=t style=\"height: 100%; min-height: 0\"><div style=\"height: 100%; aspect-ratio: 1\"></div></div><p style=\"height: 100px; flex: none\"></p></div>";
    for layout in both_ways(html, css) {
        let t = rects(&layout, "t")[0];
        assert!(close(t.width, 200.0) && close(t.x, 100.0), "{t:?}");
    }
    // Where a row makes it so tall, its place and its edges stay.
    for (around, card, x, width) in [
        (
            "display: flex; height: 100px",
            "position: relative; left: 10%; width: 60px",
            40.0,
            60.0,
        ),
        (
            "display: grid; grid-template-columns: 300px; grid-template-rows: 100px",
            "width: 100px; padding-left: 10%",
            30.0,
            70.0,
        ),
    ] {
        let html = format!(
            "<div style=\"width: 400px; {around}\"><div id=c style=\"display: flex; flex-direction: column; align-items: center; {card}\"><div id=t style=\"flex: 1; min-height: 0; aspect-ratio: 1\"></div></div></div>"
        );
        for layout in both_ways(&html, css) {
            let (c, t) = (rects(&layout, "c")[0], rects(&layout, "t")[0]);
            assert!(close(c.x, x) && close(c.width, width), "{html}: {c:?}");
            assert!(close(t.width, 100.0), "{html}: {t:?}");
        }
    }
    // One that a row makes as tall as the next one knows that height.
    let tall = "<p style=\"height: 120px\"></p>";
    let filling = "<p style=\"width: 100%; height: 100%\"></p>";
    for (around, inside) in [
        ("display: flex", ""),
        ("display: flex", filling),
        ("display: grid; grid-template-columns: 1fr 1fr", ""),
        ("display: grid; grid-template-columns: 1fr 1fr", filling),
    ] {
        let html = format!(
            "<div style=\"{around}\"><div style=\"flex: 1; display: flex; flex-direction: column; align-items: center\"><div id=t style=\"flex: 1; aspect-ratio: 1\">{inside}</div><p></p></div>{tall}</div>"
        );
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            let fits = close(t.width, 100.0) && close(t.height, 100.0);
            assert!(fits, "{html}: {t:?}");
        }
    }
}

/// A link that is a flex or grid box fills its line, as a `<div>` does.
#[test]
fn a_link_that_is_a_flex_box_fills_its_line() {
    let css = "* { margin: 0 } .b { width: 300px } .r { display: flex } li { list-style: none } \
               .c { overflow: hidden; white-space: nowrap; text-overflow: ellipsis }";
    let title = "<b class=c id=c>The council approved a new budget for the harbour works</b>";
    let row = format!("<span id=s style=\"width: 40px\">1</span>{title}<em id=e>Go</em>");
    for display in [
        "flex",
        "grid",
        "flex; flex-direction: column",
        "flex; justify-content: space-between",
        "flex; margin: 0 auto; width: 200px",
        "flex; float: right",
        "grid; grid-template-columns: auto 1fr",
    ] {
        for around in [
            "<div class=b>@@</div>",
            "<ul class=b><li>@</li><li>@</li></ul>",
            "<div class=b>Read <i>this</i> @ and that</div>",
            "<div class=b><span>@</span></div>",
            "<div class=\"b r\"><div>@</div><p>Beside</p></div>",
            "<div style=\"float: left; max-width: 300px\">@</div>",
        ] {
            for inside in [row.as_str(), "News", "<img width=20 height=20> News"] {
                let page = |tag: &str| {
                    let one = format!("<{tag} id=t style=\"display: {display}\">{inside}</{tag}>");
                    around.replace('@', &one)
                };
                let boxes = |tag: &str| {
                    both_ways(&page(tag), css)
                        .map(|layout| ["t", "s", "c", "e"].map(|id| rects(&layout, id).to_vec()))
                };
                // (A text of its own is measured apart from one in a `<div>`.)
                let near = |a: &Rect, b: &Rect| {
                    close(a.x, b.x)
                        && close(a.y, b.y)
                        && close(a.width, b.width)
                        && close(a.height, b.height)
                };
                let flat = |tag: &str| boxes(tag).concat();
                let expected = flat("div");
                for tag in ["a", "span", "label"] {
                    let found = flat(tag);
                    let same = found.len() == expected.len()
                        && found.iter().zip(&expected).all(|(a, b)| {
                            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b))
                        });
                    assert!(same, "{}: {found:?} {expected:?}", page(tag));
                }
            }
        }
    }
    let html = "<div class=b><a id=t style=\"display: flex\">News</a><a id=n style=\"display: flex\">Sport</a></div>";
    for layout in both_ways(html, css) {
        let (t, n) = (rects(&layout, "t")[0], rects(&layout, "n")[0]);
        assert!(
            close(t.width, 300.0) && close(n.x, 0.0) && n.y > 10.0,
            "{t:?} {n:?}"
        );
    }
}

/// The text right in a link that is a flex box is as tall as its line, as one in
/// a `<span>` there is.
#[test]
fn the_text_in_a_flex_link_is_as_tall_as_its_line() {
    let css = "* { margin: 0 } body { line-height: 1.5 } .b { width: 300px }";
    for (inside, height) in [
        ("News", 24.0),
        ("<svg width=16 height=16></svg> News", 24.0),
        ("3<!-- --> items", 24.0),
        ("<span>News</span>", 24.0),
        (
            "The council approved a new budget for the harbour works",
            48.0,
        ),
    ] {
        for display in [
            "flex",
            "flex; align-items: center",
            "flex; line-height: 24px",
        ] {
            let html = format!(
                "<ul class=b><li id=l><a id=t style=\"display: {display}\">{inside}</a></li></ul>"
            );
            for layout in both_ways(&html, css) {
                let (l, t) = (rects(&layout, "l")[0], rects(&layout, "t")[0]);
                assert!(close(l.height, height), "{html}: {l:?}");
                assert!(
                    close(t.height, height) && close(t.width, 300.0),
                    "{html}: {t:?}"
                );
            }
        }
    }
}

/// So is the text in a flex or grid box that is an item of such a link.
#[test]
fn the_text_in_a_box_of_a_flex_link_is_as_tall_as_its_line() {
    let css =
        "* { margin: 0 } button { border: 0; padding: 0 } .b { width: 300px; line-height: 40px }";
    for inside in [
        "<span style=\"display: flex\">News</span>",
        "<span style=\"display: grid\">News</span>",
        "<span style=\"display: inline-flex\"><svg width=16 height=16></svg>News</span>",
        "<div style=\"display: flex\">News</div>",
        "<div><div style=\"display: flex\">News</div></div>",
        "<button style=\"display: flex; line-height: 40px\">News</button>",
        "<button style=\"display: inline-flex; line-height: 40px\">News</button>",
    ] {
        for display in ["flex", "grid", "flex; flex-direction: column"] {
            let html =
                format!("<div class=b><a id=t style=\"display: {display}\">{inside}</a></div>");
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                assert!(close(t.height, 40.0), "{html}: {t:?}");
            }
        }
    }
}

/// The text right in a flex link is where `text-align` puts it, at the top of a
/// box that is stretched, and on two lines around a `<br>`.
#[test]
fn the_text_in_a_flex_link_is_on_lines() {
    let css = "* { margin: 0; box-sizing: border-box } .b { width: 300px; line-height: 24px }";
    let word = width_of("News");
    let middle = |room: f32| (room - word) / 2.0;
    for (style, inside, x, y) in [
        ("display: flex", "News", 0.0, 0.0),
        (
            "display: grid; text-align: center",
            "News",
            middle(300.0),
            0.0,
        ),
        (
            "display: grid; text-align: right",
            "News",
            300.0 - word,
            0.0,
        ),
        (
            "display: flex; flex-direction: column; text-align: center",
            "<svg width=16 height=16></svg>News",
            middle(300.0),
            16.0,
        ),
        (
            "display: flex; width: 60px; height: 60px; align-items: center; justify-content: center",
            "News",
            middle(60.0),
            18.0,
        ),
        ("display: flex; height: 60px", "News", 0.0, 0.0),
        (
            "display: flex; gap: 8px",
            "<img width=60 height=60>News",
            68.0,
            0.0,
        ),
        ("display: flex", "Total<br>News", 0.0, 24.0),
        ("display: grid", " Total <br> News ", 0.0, 24.0),
        ("display: flex", "<i>Total</i> News", width_of("Total"), 0.0),
    ] {
        let html = format!("<div class=b><a style=\"{style}\">{inside}</a></div>");
        for layout in both_ways(&html, css) {
            let found = texts(&layout);
            let news = found
                .iter()
                .find(|(text, _)| text.contains("News"))
                .unwrap()
                .1;
            assert!(close(news.x, x) && close(news.y, y), "{html}: {news:?}");
            assert!(close(news.height, 24.0), "{html}: {news:?}");
        }
    }
}

/// A button that is a flex box is still on a line, no wider than what is in it.
#[test]
fn a_button_that_is_a_flex_box_is_as_wide_as_its_text() {
    let html = "<div><button id=t style=\"display: flex\"><span>Go</span></button></div>";
    for layout in both_ways(html, "* { margin: 0 }") {
        let t = rects(&layout, "t");
        assert!(t[0].width < 100.0, "{html}: {t:?}");
    }
}

/// A link that is an item, and a flex box itself, is as tall as its row and has
/// its share of a padding, as an item that isn't one.
#[test]
fn a_flex_link_that_is_an_item_is_stretched() {
    let css =
        "* { margin: 0; box-sizing: border-box } body { line-height: 24px } a { display: flex }";
    for (html, height) in [
        (
            "<nav style=\"display: flex; height: 50px\"><a id=t><span>News</span></a></nav>",
            50.0,
        ),
        (
            "<nav style=\"display: flex; height: 50px\"><a id=t>News</a> <a>B</a></nav>",
            50.0,
        ),
        (
            "<div style=\"display: grid; grid-template-columns: 1fr 1fr; width: 300px\">\
             <a><img width=50 height=60></a><a id=t style=\"flex-direction: column\"><b>Short</b></a></div>",
            60.0,
        ),
        (
            "<div style=\"display: flex\"><a id=t style=\"align-items: center\">$</a>\
             <input style=\"flex: 1; height: 40px\"></div>",
            40.0,
        ),
        (
            "<div style=\"display: flex\"><a><img width=50 height=60></a><span id=t>x</span></div>",
            60.0,
        ),
        (
            "<div style=\"display: flex; flex-direction: column; height: 200px\">\
             <a style=\"flex: 1\">a</a><a id=t style=\"flex: 1\">b</a></div>",
            100.0,
        ),
        // (So is what is beside a text in one.)
        (
            "<a style=\"height: 60px\"><span id=t>x</span>News</a>",
            60.0,
        ),
    ] {
        for layout in both_ways(html, css) {
            let t = rects(&layout, "t")[0];
            assert!(close(t.height, height), "{html}: {t:?}");
        }
    }
    let html = "<div style=\"display: flex; width: 300px\"><a id=t style=\"padding: 0 5%\"><b>One</b></a></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "t")[0].x, 15.0));
    }
}

/// What makes no box is between two texts of a flex link without parting them,
/// and so is a `<wbr>`.
#[test]
fn a_hidden_child_does_not_part_the_text_of_a_flex_link() {
    let css = "* { margin: 0 } body { line-height: 24px }";
    for (inside, words) in [
        (
            "Total <span style=\"display: none\">1</span>items",
            "Total items",
        ),
        ("Total<script>1</script> items", "Total items"),
        ("super<wbr>califragilistic", "supercalifragilistic"),
    ] {
        for display in [
            "flex",
            "grid",
            "flex; flex-direction: column",
            "flex; width: 400px",
        ] {
            let html = format!(
                "<div><a id=t style=\"display: {display}; justify-content: space-between; \
                 align-items: flex-start\">{inside}</a></div>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                let found = texts(&layout);
                let is_last = |(text, _): &&(String, Rect)| words.ends_with(text.trim());
                let last = found.iter().find(is_last).unwrap().1;
                assert!(close(t.height, 24.0), "{html}: {t:?}");
                let end = right(last);
                assert!((end - width_of(words)).abs() < 1.0, "{html}: {end}");
            }
        }
    }
    // `::before` and `::after` have the id of one element, and two widths.
    let css = "* { margin: 0 } .k::before { content: '1'; display: inline-flex } \
               .k::after { content: 'New arrivals'; display: inline-flex }";
    let html =
        "<div><a style=\"display: flex\"><span id=t class=k>Mid</span><i id=e>End</i></a></div>";
    for layout in both_ways(html, css) {
        let (t, e) = (rects(&layout, "t")[0], rects(&layout, "e")[0]);
        let words = width_of("1") + width_of("Mid") + width_of("New arrivals");
        assert!(
            (t.width - words).abs() < 1.0 && close(e.x, right(t)),
            "{t:?} {e:?}"
        );
    }
}

/// The flex boxes in a button that is one are side by side.
#[test]
fn flex_boxes_in_a_flex_button_are_beside_each_other() {
    let css = "* { margin: 0 } button { border: 0; padding: 0 }";
    for display in ["flex", "grid"] {
        let html = format!(
            "<div><button style=\"display: flex\"><span id=a style=\"display: {display}\">Go</span>\
             <span id=b style=\"display: {display}\">to it</span></button></div>"
        );
        for layout in both_ways(&html, css) {
            let (a, b) = (rects(&layout, "a")[0], rects(&layout, "b")[0]);
            assert!(
                close(b.x, right(a)) && close(a.y, b.y),
                "{html}: {a:?} {b:?}"
            );
            assert!(close(a.width, width_of("Go")), "{html}: {a:?}");
        }
    }
}

/// `align-self` and `justify-self`, or what the grid says of its items, put an
/// item somewhere in its area instead of stretching it over what is there.
#[test]
fn an_item_of_a_grid_link_is_where_it_says() {
    let css = "* { margin: 0 } body { line-height: 20px } .b { width: 300px }";
    let picture = "<img style=\"grid-area: 1/1; width: 300px; height: 100px\">";
    let new = width_of("NEW");
    for (grid, item, [x, y, width, height]) in [
        ("", "align-self: end", [0.0, 80.0, 300.0, 20.0]),
        ("align-items: center", "", [0.0, 40.0, 300.0, 20.0]),
        (
            "place-items: center",
            "",
            [(300.0 - new) / 2.0, 40.0, new, 20.0],
        ),
        ("", "place-self: start", [0.0, 0.0, new, 20.0]),
        ("justify-items: end", "", [300.0 - new, 0.0, new, 100.0]),
        (
            "justify-items: end",
            "justify-self: stretch",
            [0.0, 0.0, 300.0, 100.0],
        ),
        (
            "",
            "align-self: end; height: 30px",
            [0.0, 70.0, 300.0, 30.0],
        ),
        ("", "", [0.0, 0.0, 300.0, 100.0]),
    ] {
        for tag in ["a", "div"] {
            let html = format!(
                "<div class=b><{tag} style=\"display: grid; {grid}\">{picture}\
                 <span id=t style=\"grid-area: 1/1; {item}\">NEW</span></{tag}></div>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                assert!(
                    close(t.x, x)
                        && close(t.y, y)
                        && close(t.width, width)
                        && close(t.height, height),
                    "{html}: {t:?}"
                );
            }
        }
    }
    // What is too long for its columns is as wide as its edges leave of them.
    let text = "Loading it for a long time and more words of it";
    for (edges, x, width) in [
        ("padding: 0 20px", 20.0, 160.0),
        ("margin: 0 20px", 20.0, 160.0),
        ("border: 1px solid", 1.0, 198.0),
        (
            "display: block; box-sizing: border-box; padding: 0 10px",
            10.0,
            180.0,
        ),
        ("display: flex; padding: 0 10px", 10.0, 180.0),
    ] {
        for (tag, item) in [("a", "span"), ("div", "span"), ("div", "div")] {
            let html = format!(
                "<{tag} style=\"display: grid; place-items: center; width: 200px\">\
                 <{item} id=t style=\"{edges}\">{text}</{item}></{tag}>"
            );
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                assert!(close(t.x, x) && close(t.width, width), "{html}: {t:?}");
            }
        }
    }
    let html = "<div class=b style=\"text-align: center\"><a style=\"display: grid; place-items: center\">\
                <img id=t width=40 height=30></a></div>";
    for layout in both_ways(html, css) {
        assert!(close(rects(&layout, "t")[0].x, 130.0));
    }
}

#[test]
fn a_flex_link_that_says_so_is_as_wide_as_its_content_and_where_align_puts_it() {
    let css = "* { margin: 0 } body { line-height: 20px } .b { width: 400px }";
    let (one, more) = (width_of("One"), width_of("One more"));
    for (style, content, width) in [
        ("grid; width: fit-content", "One", one),
        ("grid; width: max-content", "<span>One</span>", one),
        (
            "grid; width: fit-content; grid-auto-flow: column; gap: 4px",
            "<span>One</span><span>One more</span>",
            one + more + 4.0,
        ),
        (
            "grid; width: fit-content; grid-template-columns: 1fr 1fr; gap: 10px",
            "<span>One</span><span>One more</span>",
            2.0 * more + 10.0,
        ),
        ("flex; width: min-content", "One", one),
        ("flex; width: -webkit-fit-content", "One", one),
        ("flex; max-width: max-content", "One", one),
        ("flex; width: 100px", "One", 100.0),
    ] {
        let link = format!("<a id=t style=\"display: {style}\">{content}</a>");
        let table = format!(
            "<table width=400 cellpadding=0 cellspacing=0><tr><td align=center>{link}</td></tr></table>"
        );
        for (html, share) in [
            (link.clone(), 0.0),
            (format!("<div align=center>{link}</div>"), 0.5),
            (format!("<div align=center><p>{link}</p></div>"), 0.5),
            (format!("<div align=RIGHT>{link}</div>"), 1.0),
            (format!("<center><p>{link}</p></center>"), 0.5),
            (table, 0.5),
            (
                format!("<div align=center><div style=\"text-align: left\">{link}</div></div>"),
                0.0,
            ),
            (
                format!("<div style=\"text-align: center\">{link}</div>"),
                0.0,
            ),
        ] {
            let html = format!("<div class=b>{html}</div>");
            for layout in both_ways(&html, css) {
                let t = rects(&layout, "t")[0];
                let x = share * (400.0 - width);
                assert!(
                    (t.x - x).abs() < 0.5 && (t.width - width).abs() < 0.5,
                    "{html}: {t:?}, not {x} {width}"
                );
            }
        }
    }
    // What it says of its margins stays, the room beside them is shared.
    let centred = |link: &str| format!("<div class=b><div align=center>{link}</div></div>");
    for (html, x) in [
        (
            centred("<a id=t style=\"display: flex; width: 100px; margin-left: 30px\">x</a>"),
            165.0,
        ),
        (
            centred("<a id=t style=\"display: flex; width: 50%; margin-right: 10%\">x</a>"),
            80.0,
        ),
        (
            centred(
                "<a id=t style=\"display: flex; max-width: 100px; margin: 0 20px 0 40px\">x</a>",
            ),
            160.0,
        ),
        (
            centred("<a id=t style=\"display: flex; width: 100%; margin: 0 10px\">x</a>"),
            10.0,
        ),
        // One on a line is where the line is.
        (
            centred(
                "<a style=\"display: inline-flex; width: 100px; margin-right: 12px\">x</a><a id=t style=\"display: inline-flex; width: 100px\">x</a>",
            ),
            206.0,
        ),
    ] {
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            assert!((t.x - x).abs() < 0.5, "{html}: {t:?}, not {x}");
        }
    }
}

#[test]
fn what_is_in_a_flex_link_or_button_is_where_it_is_in_its_box() {
    let css = "* { margin: 0 } body { line-height: 20px } .b { width: 300px } \
               button { padding: 0; border: 0 } svg, img { vertical-align: top }";
    let icon = "<img id=t width=20 height=20>";
    let svg = "<svg id=t viewBox=\"0 0 120 40\"></svg>";
    let name = width_of("Name");
    for (html, [x, y, width, height]) in [
        // A percentage is of the button, not of what is around it.
        (
            format!("<button style=\"display: flex; width: 40px; height: 40px\"><span style=\"display: flex; width: 100%; height: 100%; align-items: center; justify-content: center\">{icon}</span></button>"),
            [10.0, 10.0, 20.0, 20.0],
        ),
        (
            format!("<button style=\"display: grid; width: 100px\"><span style=\"display: flex; min-width: 100%; justify-content: space-between\"><i>x</i>{icon}</span></button>"),
            [80.0, 0.0, 20.0, 20.0],
        ),
        // A picture that has a ratio and no size is as wide as its box.
        (
            format!("<div style=\"width: 120px\"><a style=\"display: flex\">{svg}</a></div>"),
            [0.0, 0.0, 120.0, 40.0],
        ),
        (
            format!("<div style=\"width: 120px\"><a style=\"display: grid\">{svg}</a></div>"),
            [0.0, 0.0, 120.0, 40.0],
        ),
        (
            format!("<div style=\"width: 120px\"><a style=\"display: flex; flex-direction: column\">{svg}</a></div>"),
            [0.0, 0.0, 120.0, 40.0],
        ),
        (
            format!("<button style=\"width: 40px\"><span style=\"display: flex; width: 24px\">{svg}</span></button>"),
            [0.0, 0.0, 24.0, 8.0],
        ),
        // The columns of a grid are where `justify-content` puts them.
        (
            format!("<a style=\"display: grid; justify-content: center\">{icon}</a>"),
            [140.0, 0.0, 20.0, 20.0],
        ),
        (
            format!("<a style=\"display: grid; place-content: end\">{icon}</a>"),
            [280.0, 0.0, 20.0, 20.0],
        ),
        (
            format!("<a style=\"display: grid; grid-template-columns: 20px auto; gap: 5px; justify-content: center\">{icon}<span>Name</span></a>"),
            [(275.0 - name) / 2.0, 0.0, 20.0, 20.0],
        ),
        // (Not stretched over the box where they start at its edge.)
        (
            "<a style=\"display: grid; justify-content: start\"><span id=t>Tag</span><b>A</b><i>Name</i></a>".into(),
            [0.0, 0.0, name, 20.0],
        ),
        // Items that flow by column, or say theirs, are beside each other.
        (
            format!("<a style=\"display: grid; grid-auto-flow: column; grid-auto-columns: max-content; gap: 4px\"><i>Name</i>{icon}</a>"),
            [name + 4.0, 0.0, 20.0, 20.0],
        ),
        (
            format!("<a style=\"display: grid; grid-auto-flow: column dense; grid-auto-columns: 1fr; grid-template-rows: auto\"><i>Name</i>{icon}</a>"),
            [150.0, 0.0, 20.0, 20.0],
        ),
        (
            "<a style=\"display: grid\"><i style=\"grid-row: 1\">Name</i><img id=t width=20 height=20 style=\"grid-row: 1; grid-column: 2\"></a>".into(),
            [name, 0.0, 20.0, 20.0],
        ),
        // `auto` margins take the room, `position: relative` moves from there.
        (
            "<a style=\"display: grid\"><img id=t width=20 height=20 style=\"margin: 0 auto\"></a>".into(),
            [140.0, 0.0, 20.0, 20.0],
        ),
        (
            "<a style=\"display: grid; justify-items: end\"><img id=t width=20 height=20 style=\"position: relative; left: 4px; top: -4px\"></a>".into(),
            [284.0, -4.0, 20.0, 20.0],
        ),
        (
            format!("<a style=\"display: grid; place-items: center\">{icon}<div>Name</div></a>"),
            [140.0, 0.0, 20.0, 20.0],
        ),
        // Up and down, too, whatever is in the item.
        (
            "<a style=\"display: grid\"><img height=100 width=300 style=\"grid-area: 1/1\"><div id=t style=\"grid-area: 1/1; place-self: center\"><p>Name</p></div></a>".into(),
            [(300.0 - name) / 2.0, 40.0, name, 20.0],
        ),
        (
            "<a style=\"display: grid; align-items: end; justify-items: right\"><img height=100 width=300 style=\"grid-area: 1/1\"><div id=t style=\"grid-area: 1/1\">Name</div></a>".into(),
            [300.0 - name, 80.0, name, 20.0],
        ),
        // A `<video>` gets no wider than the room there is.
        (
            "<a style=\"display: grid; width: 150px; justify-items: center\"><div id=t><video style=\"width: 100%; height: 20px\"></video><p>x</p></div></a>".into(),
            [0.0, 0.0, 150.0, 40.0],
        ),
        // A block isn't put anywhere by what is said to a grid.
        (
            "<div style=\"justify-items: center\"><div id=t style=\"justify-self: center\"><p>Name</p></div></div>".into(),
            [0.0, 0.0, 300.0, 20.0],
        ),
        // A link that `max-width` makes narrower than its line.
        (
            "<div align=center><a id=t style=\"display: flex; max-width: 80px; margin: 0 10px\">Name</a></div>".into(),
            [110.0, 0.0, 80.0, 20.0],
        ),
        (
            "<div align=right><a id=t style=\"display: flex; max-width: 800px; margin: 0 10px; padding: 0 5px\">Name</a></div>".into(),
            [15.0, 0.0, 270.0, 20.0],
        ),
    ] {
        let html = format!("<div class=b>{html}</div>");
        for layout in both_ways(&html, css) {
            let t = rects(&layout, "t")[0];
            let near = |a: f32, b: f32| (a - b).abs() < 0.5;
            assert!(
                near(t.x, x) && near(t.y, y) && near(t.width, width) && near(t.height, height),
                "{html}: {t:?}"
            );
        }
    }
}

#[test]
fn what_is_in_a_grid_item_goes_by_the_width_its_column_gives_it() {
    let css = "* { margin: 0 } body { line-height: 20px } .g { display: grid; width: 400px } \
               .g > * { padding: 5px 10px }";
    // (Taffy rounds its columns up.)
    let close = |a: f32, b: f32| (a - b).abs() < 0.6;
    let center = |r: Rect| r.x + r.width / 2.0;
    let wide = width_of("Learn more");
    for (grid, item) in [
        // Two buttons above each other, as wide as the longer one.
        (
            "justify-content: center; text-align: center",
            "display: inline-block",
        ),
        (
            "justify-content: center",
            "display: inline-block; text-align: center",
        ),
        (
            "justify-content: center; text-align: center",
            "display: block",
        ),
        ("justify-content: center; text-align: center", ""),
        (
            "justify-content: center",
            "display: flex; justify-content: center",
        ),
        (
            "grid-template-columns: max-content; text-align: center",
            "display: inline-block",
        ),
        (
            "place-content: end; text-align: center",
            "display: inline-block",
        ),
    ] {
        let html = format!(
            "<div class=g style=\"{grid}\"><a id=a style=\"{item}\">Learn more</a>\
             <a id=b style=\"{item}\">Buy</a></div>"
        );
        for layout in both_ways(&html, css) {
            let [a, b] = ["a", "b"].map(|id| rects(&layout, id)[0]);
            assert!(
                close(a.width, wide) && close(b.width, wide),
                "{html}: {a:?} {b:?}"
            );
            assert!(close(a.x, b.x), "{html}: {a:?} {b:?}");
            let buy = text_x(&layout, "Buy") + width_of("Buy") / 2.0;
            assert!(close(buy, center(b)), "{html}: {buy} in {b:?}");
        }
    }
    // One that is put somewhere in its column stays as narrow as it is, and so
    // does a picture.
    for (html, x, width) in [
        (
            "<div class=g style=\"justify-content: start; justify-items: end\"><a>Learn more</a>\
             <a id=t>Buy</a></div>",
            10.0 + wide - width_of("Buy"),
            width_of("Buy"),
        ),
        (
            "<div class=g style=\"justify-content: start\"><a>Learn more</a>\
             <img id=t width=30 height=10></div>",
            10.0,
            30.0,
        ),
        (
            "<div class=g style=\"justify-content: start\"><a>Learn more</a>\
             <a id=t style=\"width: 30px\">Buy</a></div>",
            10.0,
            30.0,
        ),
    ] {
        for layout in both_ways(html, css) {
            let t = rects(&layout, "t")[0];
            assert!(close(t.x, x) && close(t.width, width), "{html}: {t:?}");
        }
    }
}
