// `<iframe>` boxes in paint (docs/iframe.md).

use crate::{css, html, layout, layout::Rect, render, style};

use super::{
    Affine, Color, DisplayCommand, FrameSlot, expand_frames, frame_slots, rasterize, walk_commands,
};

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};

fn display_list(body: &str, css_source: &str) -> Vec<DisplayCommand> {
    let document = html::parse(&format!("<html><body>{body}</body></html>")).unwrap();
    let root = *document.roots().last().unwrap();
    let stylesheet = css::parse(&format!("body {{ margin: 0 }} {css_source}")).unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree_with_viewport(&styled, 400.0, Some(300.0));
    let images = std::collections::HashMap::new();
    let (clips, scrolls) = layout::compute_clips_and_scrolls(&layout);
    let ctx = render::PaintContext::empty(&images);
    render::build_display_list_with_hidden(&layout, &ctx, &clips, &scrolls, &Default::default()).0
}

fn slots(commands: &[DisplayCommand]) -> Vec<FrameSlot> {
    let mut out = Vec::new();
    walk_commands(commands, &mut |c| {
        if let DisplayCommand::Frame(slot) = c {
            out.push(*slot);
        }
    });
    out
}

/// A document far bigger than its frame, all red.
fn all_red(_: crate::dom::NodeId) -> Option<Vec<DisplayCommand>> {
    Some(vec![DisplayCommand::SolidRect(
        RED,
        Rect {
            x: -1000.0,
            y: -1000.0,
            width: 3000.0,
            height: 3000.0,
        },
    )])
}

/// Which pixels of a 100×100 page are red.
fn red_pixels(commands: Vec<DisplayCommand>) -> Vec<(usize, usize)> {
    let pixels = rasterize(&expand_frames(commands, &all_red), 100, 100);
    (0..100 * 100)
        .filter(|&i| pixels[i] == 0x00FF_0000)
        .map(|i| (i % 100, i / 100))
        .collect()
}

#[test]
fn a_frame_box_is_a_slot_with_the_size_of_its_content_area() {
    let size = |attributes: &str, css: &str| {
        let slots = slots(&display_list(
            &format!("<iframe {attributes}></iframe>"),
            css,
        ));
        assert_eq!(slots.len(), 1, "{attributes} {css}");
        (slots[0].width, slots[0].height)
    };
    assert_eq!(size("", ""), (300.0, 150.0));
    assert_eq!(size("width=120 height=60", ""), (120.0, 60.0));
    assert_eq!(size("width=120", "iframe { height: 40px }"), (120.0, 40.0));
    assert_eq!(
        size("width='50%'", "iframe { display: block }"),
        (200.0, 150.0)
    );
    assert_eq!(
        size("", "iframe { width: 100px; height: 50px; padding: 5px }"),
        (100.0, 50.0)
    );
}

#[test]
fn what_stands_inside_the_tag_never_renders() {
    let commands = display_list("<iframe>get a better browser</iframe>", "");
    let mut texts = 0;
    walk_commands(&commands, &mut |c| {
        texts += usize::from(matches!(c, DisplayCommand::Text(_)));
    });
    assert_eq!(texts, 0);
}

#[test]
fn a_frame_nobody_can_see_has_no_slot() {
    for css in [
        "iframe { display: none }",
        "iframe { visibility: hidden }",
        "iframe { opacity: 0 }",
        "iframe { width: 0 }",
        "div { width: 0; height: 0; overflow: hidden }",
    ] {
        let commands = display_list("<div><iframe></iframe></div>", css);
        assert!(slots(&commands).is_empty(), "{css}");
    }
}

#[test]
fn a_frames_document_never_paints_outside_its_box() {
    let css = "iframe { position: absolute; left: 10px; top: 20px; width: 30px; height: 40px }";
    let inside =
        |pixels: &[(usize, usize)], x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            assert_eq!(pixels.len(), x.len() * y.len());
            assert!(
                pixels
                    .iter()
                    .all(|(px, py)| x.contains(px) && y.contains(py))
            );
        };
    let page = |more: &str| display_list("<iframe></iframe>", &format!("{css} {more}"));
    inside(&red_pixels(page("")), 10..40, 20..60);
    // Moved, then scaled about its centre (25, 40).
    inside(
        &red_pixels(page("iframe { transform: translate(5px, 5px) }")),
        15..45,
        25..65,
    );
    inside(
        &red_pixels(page("iframe { transform: scale(2) }")),
        0..55,
        0..80,
    );
    // The page moved as a whole (its scroll).
    let moved = render::translate(page(""), 0.0, -30.0);
    inside(&red_pixels(moved), 10..40, 0..30);
    // Rotated: no scissor can hold it, so nothing.
    assert!(red_pixels(page("iframe { transform: rotate(30deg) }")).is_empty());
    // Cut by the clip around it.
    let cut = display_list(
        "<div><iframe></iframe></div>",
        &format!("{css} div {{ position: relative; width: 20px; height: 30px; overflow: hidden }}"),
    );
    inside(&red_pixels(cut), 10..20, 20..30);
}

#[test]
fn a_page_box_over_a_frame_stays_over_it() {
    let commands = display_list(
        "<iframe></iframe><div></div>",
        "iframe { position: absolute; left: 0; top: 0; width: 100px; height: 100px; z-index: 1 }
         div { position: absolute; left: 0; top: 0; width: 100px; height: 50px; z-index: 2;
               background: #0000ff }",
    );
    let red = red_pixels(commands);
    assert_eq!(red.len(), 100 * 50);
    assert!(red.iter().all(|&(_, y)| y >= 50));
}

#[test]
fn a_frame_without_a_document_paints_nothing() {
    let commands = display_list("<iframe></iframe>", "");
    let expanded = expand_frames(commands.clone(), &|_| None);
    assert!(slots(&expanded).is_empty());
    assert_eq!(
        rasterize(&expanded, 50, 50),
        rasterize(&commands, 50, 50),
        "a list nobody expanded draws the same empty box"
    );
    let slot = slots(&commands)[0];
    assert_eq!(slot.matrix, Affine::IDENTITY);
}

/// Where a slot says the frame is counts the groups around it.
#[test]
fn a_slots_matrix_goes_all_the_way_to_the_page() {
    let commands = display_list(
        "<iframe></iframe>",
        "iframe { position: absolute; left: 0; top: 0; width: 100px; height: 40px;
                  transform: translate(200px, 50px) rotate(90deg) }",
    );
    let (slot, _) = frame_slots(&commands)[0];
    // Turned about its centre (50, 20), then moved.
    let (x, y) = slot.matrix.apply_point(100.0, 40.0);
    assert!(
        (x - 230.0).abs() < 0.1 && (y - 120.0).abs() < 0.1,
        "{x} {y}"
    );
}

#[test]
fn how_much_of_a_frame_can_show() {
    let shows = |body: &str, css: &str| {
        let slots = frame_slots(&display_list(body, css));
        assert!(slots.len() <= 1);
        slots.first().map(|(_, size)| *size)
    };
    let css = "iframe { display: block; width: 200px; height: 100px }";
    let boxed = "<div><iframe></iframe></div>";
    let with = |extra: &str| shows(boxed, &format!("{css} {extra}"));
    assert_eq!(with(""), Some((200.0, 100.0)));
    assert_eq!(
        with("div { width: 1px; height: 1px; overflow: hidden }"),
        Some((1.0, 1.0))
    );
    assert_eq!(
        with("iframe { transform: scale(0.5) }"),
        Some((100.0, 50.0))
    );
    assert_eq!(
        with("iframe { position: absolute; left: -500px }"),
        Some((0.0, 100.0))
    );
    // Below the fold of a scroll box: it can be scrolled to, so its port's
    // size counts, not where it is now.
    assert_eq!(
        with("div { width: 150px; height: 80px; overflow: auto } iframe { margin-top: 400px }"),
        Some((150.0, 80.0))
    );
}

#[test]
fn a_frame_beside_a_float_paints_once_and_where_a_picture_would_be() {
    const CSS: &str = ".f { float: left; width: 100px; height: 50px; } \
         iframe { border: 0; width: 60px; height: 30px; }";
    for (style, corner) in [
        ("", (100.0, 0.0)),
        ("display: block", (100.0, 0.0)),
        ("float: left", (100.0, 0.0)),
        ("float: right", (340.0, 0.0)),
        // No room beside the float.
        ("display: block; width: 100%", (0.0, 50.0)),
        ("display: block; clear: both", (0.0, 50.0)),
    ] {
        for (before, after) in [("", ""), ("<div>", "</div>")] {
            let body =
                format!(r#"{before}<div class="f"></div>{after}<iframe style="{style}"></iframe>"#);
            let slots = slots(&display_list(&body, CSS));
            assert_eq!(slots.len(), 1, "{body}");
            let rect = slots[0].rect();
            assert_eq!((rect.x, rect.y), corner, "{body}");
        }
    }
}
