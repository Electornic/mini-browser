use super::*;
use crate::{html, render::DisplayCommand};

// Builds a layout tree from `html_source` and returns it together with
// the NodeId of the first <input> in document order. Lets the caret
// tests below stay terse: each test only cares about "the input" and
// the helper hides the parse/style/layout boilerplate.
fn setup(html_source: &str) -> (DocumentView, NodeId) {
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let view = view_of_root(&document, &[]);
    let input_id = find_input_node_id(&document, root)
        .expect("test fixtures must contain at least one <input>");
    (view, input_id)
}

/// The first root of `document` laid out 400 wide, with what the caret reads
/// of a view.
fn view_of_root(document: &dom::Document, sheets: &[css::Stylesheet]) -> DocumentView {
    let styled = layout::prepare_owned(style::style_tree(document, document.roots()[0], sheets));
    let layout_root = layout::layout_prepared_tree(&styled, 400.0, None);
    DocumentView {
        transforms: TransformTable::build(&layout_root),
        layout_root,
        styled: Some(styled),
        ..page_view("<p></p>", "")
    }
}

fn find_input_node_id(document: &dom::Document, current: NodeId) -> Option<NodeId> {
    let node = document.get(current)?;
    if let NodeType::Element(elem) = &node.node_type
        && elem.tag_name == "input"
    {
        return Some(current);
    }
    for child in &node.children {
        if let Some(found) = find_input_node_id(document, *child) {
            return Some(found);
        }
    }
    None
}

fn page_view(html_source: &str, css_source: &str) -> DocumentView {
    let document = html::parse(html_source).unwrap();
    let sheet = css::parse(css_source).unwrap();
    build_document_view(
        &document,
        std::slice::from_ref(&sheet),
        400,
        300,
        None,
        &HashMap::new(),
        style::InteractionState::default(),
    )
    .unwrap()
}

fn canvas_rect(view: &DocumentView) -> Option<(css::Color, layout::Rect)> {
    match view.commands.first() {
        Some(DisplayCommand::SolidRect(color, rect)) if rect.x == 0.0 && rect.y == 0.0 => {
            Some((*color, *rect))
        }
        _ => None,
    }
}

const SHORT_PAGE: &str = "<html><body><p>x</p></body></html>";

/// The node under page point (`x`, `y`) with and without the clip table.
fn hit_with_clips(html_source: &str, css_source: &str, x: f32, y: f32) -> [Option<String>; 2] {
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let sheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let layout_root = layout::layout_tree(&styled, 400.0);
    let clips = layout::compute_clips(&layout_root);
    let input = input::WindowInput {
        mouse_position: Some((x, y + CHROME_HEIGHT)),
        ..input::WindowInput::default()
    };
    let id_of = |hit: Option<HoverHit>| {
        let id = hit?.node_id?;
        match &document.get(id)?.node_type {
            NodeType::Element(e) => e.attributes.get("id").cloned(),
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => {
                let parent = document.get(id)?.parent?;
                document.element_data(parent)?.attributes.get("id").cloned()
            }
        }
    };
    [
        id_of(compute_hovered_hit(
            &input,
            &layout_root,
            &layout::ClipTable::default(),
            0.0,
        )),
        id_of(compute_hovered_hit(&input, &layout_root, &clips, 0.0)),
    ]
}

#[test]
fn paint_order_hit_sees_a_higher_z_index_drawn_over_a_later_box() {
    // #top comes first in the document but paints above #later
    // (z-index): the DFS hit test picks #later, the paint-order one
    // #top — the z_order case of compat round 4 P2.
    let css = "#top { position: absolute; left: 0; top: 0; width: 100px; height: 50px; z-index: 5; } \
                   #later { position: relative; width: 100px; height: 50px; }";
    let html = "<div id=page><div id=top></div><div id=later></div></div>";
    let document = html::parse(html).unwrap();
    let root = document.roots()[0];
    let sheet = css::parse(css).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let layout_root = layout::layout_tree(&styled, 400.0);
    let clips = layout::compute_clips(&layout_root);
    let input = input::WindowInput {
        mouse_position: Some((10.0, 10.0 + CHROME_HEIGHT)),
        ..input::WindowInput::default()
    };
    let attr_id = |id: Option<NodeId>| document.element_data(id?)?.attributes.get("id").cloned();
    // Step 1b-z: the hit test itself walks in paint order now.
    let hit = compute_hovered_hit(&input, &layout_root, &clips, 0.0).and_then(|h| h.node_id);
    assert_eq!(attr_id(hit).as_deref(), Some("top"));
    let painted = hit_node_in_paint_order(&input, &layout_root, &clips, 0.0);
    assert_eq!(attr_id(painted).as_deref(), Some("top"));
}

fn texts(commands: &[DisplayCommand]) -> Vec<String> {
    let mut out = Vec::new();
    render::walk_commands(commands, &mut |c| {
        if let DisplayCommand::Text(t) = c {
            out.push(t.text.trim().to_string());
        }
    });
    out
}

fn image_count(commands: &[DisplayCommand]) -> usize {
    let mut n = 0;
    render::walk_commands(commands, &mut |c| {
        if matches!(c, DisplayCommand::Image(_)) {
            n += 1;
        }
    });
    n
}

/// A view with one 2×2 image at `http://t/a.png` (and its base URL).
fn view_with_image(html_source: &str, css_source: &str) -> DocumentView {
    let document = html::parse(html_source).unwrap();
    let sheet = css::parse(css_source).unwrap();
    let base = url::Url::parse("http://t/").unwrap();
    let image = resource::LoadedImage {
        natural: None,
        url: url::Url::parse("http://t/a.png").unwrap(),
        width: 2,
        height: 2,
        pixels: crate::resource::Pixels::opaque(2, &[0x0000_00ff; 4]).unwrap(),
        access: Default::default(),
    };
    let images = HashMap::from([("http://t/a.png".to_string(), image)]);
    build_document_view(
        &document,
        std::slice::from_ref(&sheet),
        400,
        300,
        Some(&base),
        &images,
        style::InteractionState::default(),
    )
    .unwrap()
}

#[test]
fn visibility_hidden_is_not_painted_hit_or_linked() {
    // Compat round 4 step 1a (D5): the hidden menu's background, text,
    // image and link are gone; its `visible` child still paints, is
    // hit and links. The box keeps its space.
    let html = "<html><body><div id=menu><a id=a href=/x>Hidden <img src=a.png></a>\
                    <a id=b href=/y><span id=on>Shown</span></a></div></body></html>";
    let css = "body { margin: 0; } #menu { visibility: hidden; background-color: #ff0000; height: 40px; } \
                   #on { visibility: visible; } img { width: 10px; height: 10px; }";
    let view = view_with_image(html, css);
    assert_eq!(texts(&view.commands), vec!["Shown".to_string()]);
    assert_eq!(image_count(&view.commands), 0, "the hidden link's image");
    let red = css::Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    let mut red_fill = false;
    render::walk_commands(&view.commands, &mut |c| {
        red_fill |= matches!(c, DisplayCommand::SolidRect(color, _) if *color == red);
    });
    assert!(!red_fill, "the hidden box's background");
    let hrefs: Vec<&str> = view.links.iter().map(|l| l.href.as_str()).collect();
    assert_eq!(
        hrefs,
        vec!["/y"],
        "only the visible child links (and underlines)"
    );
    // Without `visibility` the same page paints all of it.
    let shown = view_with_image(
        html,
        "body { margin: 0; } img { width: 10px; height: 10px; }",
    );
    assert_eq!(image_count(&shown.commands), 1);
    assert!(shown.links.iter().any(|l| l.href == "/x"));
}

#[test]
fn hit_test_skips_a_hidden_box_but_not_its_visible_child() {
    let css = "#menu { visibility: hidden; width: 200px; height: 40px; } \
                   #on { visibility: visible; display: block; width: 50px; height: 20px; }";
    let html = "<div id=page><div id=menu><div id=on></div></div></div>";
    // Over the hidden box only: the page under it.
    assert_eq!(
        hit_with_clips(html, css, 150.0, 30.0)[1].as_deref(),
        Some("page")
    );
    // Over its visible child: the child.
    assert_eq!(
        hit_with_clips(html, css, 10.0, 10.0)[1].as_deref(),
        Some("on")
    );
}

#[test]
fn inert_subtree_is_painted_but_not_hit_or_linked() {
    // N4: Chrome paints `inert` content; hit testing passes through it
    // (HTML §6.3, like `pointer-events: none`), so its link can't be
    // followed or hovered.
    let html = "<html><body><div id=page><div inert id=panel><a href=/x>Draft</a></div></div></body></html>";
    let css = "body { margin: 0; } #panel { width: 200px; height: 40px; }";
    let view = page_view(html, css);
    assert_eq!(texts(&view.commands), vec!["Draft".to_string()]);
    assert!(view.links.is_empty());
    assert_eq!(
        hit_with_clips(html, css, 10.0, 10.0)[1].as_deref(),
        Some("page")
    );
}

#[test]
fn visibility_hidden_keeps_layout_space_and_document_height() {
    // Chrome counts hidden boxes in the scroll overflow: the page is as
    // tall as with the box shown — even where only what it paints
    // reaches that far (our height counts painted commands too: here a
    // shadow 500px below the box).
    let html = "<html><body><div id=menu>menu</div><p id=after>after</p></body></html>";
    let base = "body { margin: 0; } #menu { height: 10px; box-shadow: 0 500px 0 0 #000000; } p { margin: 0; }";
    let shown = page_view(html, base);
    let hidden = page_view(html, &format!("{base} #menu {{ visibility: hidden; }}"));
    assert!(shown.document_height > 500.0, "{}", shown.document_height);
    assert_eq!(hidden.document_height, shown.document_height);
    assert_eq!(texts(&hidden.commands), vec!["after".to_string()]);
    // `after` sits where it did.
    let after_y = |view: &DocumentView| {
        let mut y = None;
        render::walk_commands(&view.commands, &mut |c| {
            if let DisplayCommand::Text(t) = c
                && t.text.trim() == "after"
            {
                y = Some(t.y);
            }
        });
        y
    };
    assert_eq!(after_y(&hidden), after_y(&shown));
}

#[test]
fn pointer_events_none_box_is_skipped_but_an_auto_child_is_hit() {
    // Step 1b: a `pointer-events: none` decoration over a button lets
    // the click through; its `auto` child still takes clicks.
    let css = "#b { position: absolute; left: 0; top: 0; width: 200px; height: 40px; } \
                   #deco { position: absolute; left: 0; top: 0; width: 200px; height: 40px; pointer-events: none; } \
                   #grip { position: absolute; left: 150px; top: 0; width: 50px; height: 40px; pointer-events: auto; }";
    let html = "<div id=page><button id=b>Go</button><div id=deco><div id=grip></div></div></div>";
    assert_eq!(
        hit_with_clips(html, css, 10.0, 10.0)[1].as_deref(),
        Some("b")
    );
    assert_eq!(
        hit_with_clips(html, css, 160.0, 10.0)[1].as_deref(),
        Some("grip")
    );
}

#[test]
fn hit_test_follows_paint_order_for_z_index() {
    // Step 1b-z: #top comes first in the document but paints above
    // #later (z-index) — the hit test now agrees with the screen, and
    // its path still names the DOM position of the box it picked.
    let css = "#top { position: absolute; left: 0; top: 0; width: 100px; height: 50px; z-index: 5; } \
                   #later { position: relative; width: 100px; height: 50px; } \
                   #neg { position: absolute; left: 0; top: 60px; width: 100px; height: 50px; z-index: -1; } \
                   #flow { margin-top: 10px; height: 50px; }";
    let html = "<div id=page><div id=top></div><div id=later></div><div id=neg></div><div id=flow></div></div>";
    assert_eq!(
        hit_with_clips(html, css, 10.0, 10.0)[1].as_deref(),
        Some("top")
    );
    // A negative z-index paints under in-flow content.
    assert_eq!(
        hit_with_clips(html, css, 10.0, 75.0)[1].as_deref(),
        Some("flow")
    );
    let document = html::parse(html).unwrap();
    let root = document.roots()[0];
    let sheet = css::parse(css).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let layout_root = layout::layout_tree(&styled, 400.0);
    let input = input::WindowInput {
        mouse_position: Some((10.0, 10.0 + CHROME_HEIGHT)),
        ..input::WindowInput::default()
    };
    let hit =
        compute_hovered_hit(&input, &layout_root, &layout::ClipTable::default(), 0.0).unwrap();
    assert_eq!(hit.path, vec![0], "the layout path of #top");
}

#[test]
fn a_z_index_auto_positioned_box_makes_no_stacking_context() {
    // Step 1b-z′ (CSS 2.1 appendix E): #wrap is positioned with
    // `z-index: auto`, so #btns (z 2) stacks in #sec's context next to
    // #title (z 2) and, coming later in the document, paints on top —
    // yna's carousel buttons. With `z-index: 0` #wrap is a context of
    // its own at 0 and #title (2) covers everything in it.
    let html = "<div id=page><section id=sec><header id=title>Title</header>\
                    <div id=wrap><div id=btns></div></div></section></div>";
    let css = "#sec { position: relative; } \
                   #title { position: relative; z-index: 2; height: 40px; } \
                   #wrap { position: relative; } \
                   #btns { position: absolute; left: 0; top: -40px; width: 100px; height: 40px; z-index: 2; }";
    assert_eq!(
        hit_with_clips(html, css, 10.0, 10.0)[1].as_deref(),
        Some("btns")
    );
    let own_context = format!("{css} #wrap {{ z-index: 0; }}");
    assert_eq!(
        hit_with_clips(html, &own_context, 10.0, 10.0)[1].as_deref(),
        Some("title")
    );
    // The painter agrees: #btns' fill comes after #title's text.
    let view = page_view(
        &format!("<html><body>{html}</body></html>"),
        &format!("{css} #btns {{ background-color: #0000ff; }}"),
    );
    let mut order = Vec::new();
    render::walk_commands(&view.commands, &mut |c| match c {
        DisplayCommand::Text(t) if t.text.trim() == "Title" => order.push("title"),
        DisplayCommand::SolidRect(color, _) if color.b == 255 && color.r == 0 => order.push("btns"),
        _ => {}
    });
    assert_eq!(order, ["title", "btns"]);
}

#[test]
fn click_outside_clip_misses() {
    // (150, 5) is inside the child's box but outside the 100px window.
    let css =
        "#w { width: 100px; height: 20px; overflow: hidden; } #k { width: 300px; height: 20px; }";
    let html = "<div id=page><div id=w><div id=k></div></div></div>";
    assert_eq!(
        hit_with_clips(html, css, 150.0, 5.0),
        [Some("k".to_string()), Some("page".to_string())]
    );
    // Inside the window the child is still hit.
    assert_eq!(
        hit_with_clips(html, css, 50.0, 5.0)[1].as_deref(),
        Some("k")
    );
}

#[test]
fn clipped_parent_still_lets_an_absolute_child_be_hit() {
    // The parent's own record is skipped, its descendants are still
    // tested: an absolute child outside a static overflow box isn't
    // clipped by it.
    let css = "#w { width: 100px; height: 20px; overflow: hidden; } #a { position: absolute; left: 200px; top: 0; width: 50px; height: 20px; }";
    let html = "<div id=page style='position:relative'><div id=w><div id=a></div></div></div>";
    assert_eq!(
        hit_with_clips(html, css, 220.0, 5.0)[1].as_deref(),
        Some("a")
    );
}

#[test]
fn document_height_counts_content_overflowing_a_viewport_tall_root() {
    // `html, body {height: 100%}` makes the root box the viewport (1p);
    // the scrollable height is still the content's — like Chrome's
    // `scrollHeight` (step 1q).
    let view = page_view(
        "<html><body><div class=\"tall\">x</div></body></html>",
        "html, body { height: 100%; margin: 0; } .tall { height: 3000px; }",
    );
    assert_eq!(
        view.layout_root.dimensions.content.height, 300.0,
        "root = viewport"
    );
    assert_eq!(view.document_height, 3000.0);
}

#[test]
fn document_height_of_a_short_page_is_its_root_margin_box() {
    // Not the viewport and not the canvas fill: a short page reports its
    // own height (body margins included), with or without a background.
    for css in ["", "body { background-color: #102030; }"] {
        let view = page_view(SHORT_PAGE, css);
        let root = &view.layout_root.dimensions;
        let bottom = root.content.y
            + root.content.height
            + root.padding.bottom
            + root.border.bottom
            + root.margin.bottom;
        assert_eq!(view.document_height, bottom, "{css:?}");
        assert!(
            view.document_height < 100.0,
            "{css:?}: {}",
            view.document_height
        );
    }
}

#[test]
fn body_background_propagates_to_the_whole_canvas() {
    // CSS Backgrounds 3 §2.11.2: html transparent → body's background
    // paints the canvas (whole viewport, not just the body box).
    let view = page_view(SHORT_PAGE, "body { background-color: #102030; }");
    let (color, rect) = canvas_rect(&view).expect("canvas fill first");
    assert_eq!((color.r, color.g, color.b), (0x10, 0x20, 0x30));
    assert_eq!((rect.width, rect.height), (400.0, 300.0));
}

#[test]
fn html_background_wins_over_body_for_the_canvas() {
    let view = page_view(
        SHORT_PAGE,
        "html { background-color: #ff0000; } body { background-color: #00ff00; }",
    );
    let (color, _) = canvas_rect(&view).expect("canvas fill first");
    assert_eq!((color.r, color.g, color.b), (255, 0, 0));
}

#[test]
fn no_canvas_fill_without_a_root_background() {
    let view = page_view(SHORT_PAGE, "p { background-color: #00ff00; }");
    assert!(canvas_rect(&view).is_none(), "{:?}", view.commands.first());
}

#[test]
fn caret_is_emitted_for_focused_input_during_blink_on_phase() {
    // In the "on" half of the blink a focused input must produce
    // exactly one SolidRect command —
    // the 1px black caret. Empty fonts make measure_text_width fall
    // back to its fixed-width estimate, so the assertion is determinist.
    let (view, input_id) = setup(r#"<input type="text" value=""/>"#);
    let commands = caret_commands_for_focused_input(&view, Some(input_id), true);

    assert_eq!(commands.len(), 1);
    match &commands[0] {
        DisplayCommand::SolidRect(color, rect) => {
            assert_eq!(*color, css::Color::BLACK);
            assert_eq!(rect.width, 1.0);
            // 16px default font + 1px bleed on each side = 18px tall.
            assert_eq!(rect.height, 18.0);
        }
        other => panic!("expected SolidRect caret, got {other:?}"),
    }
}

#[test]
fn caret_offsets_to_end_of_value_text() {
    // The caret sits at content.x + measure_text_width(value). With
    // the empty-fonts fallback (each char 12px @ 16pt), "ab" is 24px
    // wide, so the caret lands 24px to the right of content.x.
    let (view, input_id) = setup(r#"<input type="text" value="ab"/>"#);
    let commands = caret_commands_for_focused_input(&view, Some(input_id), true);
    let rect = match &commands[0] {
        DisplayCommand::SolidRect(_, rect) => *rect,
        other => panic!("expected caret SolidRect, got {other:?}"),
    };

    // content.x for the input root = padding-left + border-left = 4 + 1 = 5.
    let expected_offset = render::measure_text_width("ab", 16.0);
    assert_eq!(rect.x, 5.0 + expected_offset);
}

#[test]
fn caret_disappears_during_blink_off_phase() {
    // The off half — no SolidRect emitted at all.
    let (view, input_id) = setup(r#"<input type="text"/>"#);
    let commands = caret_commands_for_focused_input(&view, Some(input_id), false);
    assert!(commands.is_empty());

    // And the next on half paints it again.
    let on_again = caret_commands_for_focused_input(&view, Some(input_id), true);
    assert_eq!(on_again.len(), 1);
}

#[test]
fn caret_skips_when_no_focus() {
    let (view, _input_id) = setup(r#"<input type="text"/>"#);
    let commands = caret_commands_for_focused_input(&view, None, true);
    assert!(commands.is_empty());
}

#[test]
fn caret_skips_when_focused_node_is_not_an_input() {
    // Focus pointed at a non-input NodeId → no caret. Uses a fake
    // NodeId guaranteed to not match the input slot.
    let (view, input_id) = setup(r#"<input type="text"/>"#);
    let bogus_id = NodeId::from_raw(input_id.raw().wrapping_add(99));
    let commands = caret_commands_for_focused_input(&view, Some(bogus_id), true);
    assert!(commands.is_empty());
}

// Textarea-side variant of `setup`. The walker mirrors find_input_node_id
// but matches `<textarea>` elements, so multi-line caret tests don't
// accidentally pick up an unrelated `<input>` from the same fixture.
fn setup_textarea(html_source: &str) -> (DocumentView, NodeId) {
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let view = view_of_root(&document, &[]);
    let textarea_id = find_textarea_node_id(&document, root)
        .expect("test fixtures must contain at least one <textarea>");
    (view, textarea_id)
}

fn find_textarea_node_id(document: &dom::Document, current: NodeId) -> Option<NodeId> {
    let node = document.get(current)?;
    if let NodeType::Element(elem) = &node.node_type
        && elem.tag_name == "textarea"
    {
        return Some(current);
    }
    for child in &node.children {
        if let Some(found) = find_textarea_node_id(document, *child) {
            return Some(found);
        }
    }
    None
}

#[test]
fn caret_on_textarea_rides_last_line_when_value_has_newlines() {
    // For a `<textarea value="ab\ncd">` the caret must park at the
    // end of "cd", one font-size row below the content origin.
    // That's the contract that lets a freshly-typed Enter park the
    // caret on a blank trailing row, and a typed char after that
    // appear on the new line rather than the previous one.
    let (view, textarea_id) = setup_textarea("<textarea value=\"ab\ncd\"></textarea>");
    let commands = caret_commands_for_focused_input(&view, Some(textarea_id), true);

    assert_eq!(commands.len(), 1);
    let render::DisplayCommand::SolidRect(_, rect) = &commands[0] else {
        panic!("expected caret SolidRect, got {:?}", commands[0]);
    };
    // x = content.x + measure_text_width("cd")
    let cd_width = render::measure_text_width("cd", 16.0);
    // content.x = padding-left + border-left = 4 + 1 = 5.
    assert_eq!(rect.x, 5.0 + cd_width);
    // Two lines → row index 1 → y offset = font-size * 1 = 16. The
    // -1.0 in the y formula is the visual bleed the chrome caret
    // also uses; matches how the input caret is positioned.
    let content_y = view.layout_root.dimensions.content.y + 3.0; // padding-top
    // We don't pin the absolute y exactly — the test below
    // exercises the *delta* between lines instead.
    let _ = content_y;
}

#[test]
fn caret_y_advances_by_font_size_per_textarea_line() {
    // Adding extra `\n`s pushes the caret further down by exactly
    // font-size each time. This is the property that makes the
    // `caret rides the trailing line` rule observable independently
    // of any specific content-origin math.
    let (one_line_root, one_line_id) = setup_textarea("<textarea value=\"hi\"></textarea>");
    let (two_line_root, two_line_id) = setup_textarea("<textarea value=\"hi\n\"></textarea>");

    let one_caret = caret_commands_for_focused_input(&one_line_root, Some(one_line_id), true);
    let two_caret = caret_commands_for_focused_input(&two_line_root, Some(two_line_id), true);

    let render::DisplayCommand::SolidRect(_, one_rect) = &one_caret[0] else {
        panic!()
    };
    let render::DisplayCommand::SolidRect(_, two_rect) = &two_caret[0] else {
        panic!()
    };
    // Same font-size (16) → second textarea's caret is exactly one
    // row below the first.
    assert_eq!(two_rect.y - one_rect.y, 16.0);
}

#[test]
fn the_caret_of_a_textarea_is_after_the_text_it_came_with() {
    let caret = |html: &str| {
        let (root, id) = setup_textarea(html);
        field_caret_rect(&root, id).unwrap()
    };
    for style in ["", "display: inline", "display: block; width: 60px"] {
        for text in [
            "abc",
            "ab\ncd",
            "ab\n",
            "  ",
            " a  b ",
            "some words that wrap",
        ] {
            let typed = caret(&format!(
                "<div><textarea style=\"{style}\" value=\"{text}\">{text}</textarea></div>"
            ));
            let untouched = caret(&format!(
                "<div><textarea style=\"{style}\">{text}</textarea></div>"
            ));
            assert_eq!(untouched, typed, "{style:?} {text:?}");
        }
    }
}

// --- compat round 5 4a: generated-content boxes --------------------

/// A full-document view plus its document (to find ids).
fn doc_view(html_source: &str, css_source: &str) -> (dom::Document, DocumentView) {
    let document = html::parse(html_source).unwrap();
    let sheet = css::parse(css_source).unwrap();
    let view = build_document_view(
        &document,
        std::slice::from_ref(&sheet),
        400,
        300,
        None,
        &HashMap::new(),
        style::InteractionState::default(),
    )
    .unwrap();
    (document, view)
}

/// The first layout box whose styled node is the text `text`, and its
/// parent box.
fn text_box_and_parent<'a>(
    b: &'a layout::LayoutBox,
    text: &str,
) -> Option<(&'a layout::LayoutBox, &'a layout::LayoutBox)> {
    for child in &b.children {
        if matches!(child.styled_node().map(|n| &n.node_type),
            Some(NodeType::Text(t)) if t.trim() == text)
        {
            return Some((child, b));
        }
        if let Some(found) = text_box_and_parent(child, text) {
            return Some(found);
        }
    }
    None
}

/// The first box of the element whose `id` attribute is `id`.
fn box_with_id<'a>(b: &'a layout::LayoutBox, id: &str) -> Option<&'a layout::LayoutBox> {
    if matches!(b.styled_node().map(|n| &n.node_type),
        Some(NodeType::Element(e)) if e.attributes.get("id").is_some_and(|v| v == id))
    {
        return Some(b);
    }
    b.children.iter().find_map(|c| box_with_id(c, id))
}

/// The innermost clip group around the text command `text` (`None` =
/// painted outside every clip group).
fn clip_around_text(commands: &[DisplayCommand], text: &str) -> Option<Option<layout::Rect>> {
    fn walk(
        commands: &[DisplayCommand],
        text: &str,
        clip: Option<layout::Rect>,
    ) -> Option<Option<layout::Rect>> {
        for command in commands {
            match command {
                DisplayCommand::Text(t) if t.text.trim() == text => return Some(clip),
                DisplayCommand::ClipGroup(rect, inner) => {
                    if let Some(found) = walk(inner, text, Some(*rect)) {
                        return Some(found);
                    }
                }
                DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                    if let Some(found) = walk(inner, text, clip) {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
        None
    }
    walk(commands, text, None)
}

#[test]
fn pseudo_inherits_host_font_and_color() {
    // 4a: `::before` is a box inside its host — it inherits the
    // host's font and colour, and its own lengths go through the same
    // computed-value steps (`em` against the inherited font, `var()`
    // from the host's custom properties).
    let (_, view) = doc_view(
        "<html><body><div id=h>x</div></body></html>",
        "body { margin: 0; } \
             #h { font-size: 20px; color: #ff0000; --gap: 3px; } \
             #h::before { content: 'A'; padding-left: 1em; margin-right: var(--gap); }",
    );
    let (leaf, wrapper) =
        text_box_and_parent(&view.layout_root, "A").expect("the ::before text has a box");
    let leaf_node = leaf.styled_node().unwrap();
    assert_eq!(
        leaf_node.value("font-size"),
        Some(&css::Value::Length(20.0, css::Unit::Px))
    );
    assert!(
        matches!(leaf_node.value("color"), Some(css::Value::Color(c)) if c.r == 255 && c.g == 0),
        "{:?}",
        leaf_node.value("color")
    );
    assert_eq!(
        wrapper.dimensions.padding.left, 20.0,
        "1em of the host's font"
    );
    assert_eq!(wrapper.dimensions.margin.right, 3.0, "var() from the host");
    assert!(texts(&view.commands).contains(&"A".to_string()), "painted");
}

#[test]
fn line_clamp_limits_height_and_hides_overflow_lines() {
    // 4c (compat round 4 S6 — korea-kr's headline titles): `display:
    // -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2`
    // is a block two lines tall, an ellipsis ends the second line, and
    // `overflow: hidden` clips the lines after it (a link there is
    // clipped out, not a false target). Each word span fills a 60px
    // line (4 chars + the space, 12px each without fonts).
    let (_, view) = doc_view(
        "<html><body><div id=c><span>aaaa</span> <span>bbbb</span> <span>cccc</span> \
             <a id=late href=/x>dddd</a></div><p id=after>z</p></body></html>",
        "body { margin: 0; font-size: 16px; } p { margin: 0; } \
             #c { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; \
             overflow: hidden; width: 60px; line-height: 20px; }",
    );
    let c = box_with_id(&view.layout_root, "c").unwrap();
    assert_eq!(c.dimensions.content.height, 40.0, "two 20px lines");
    let after = box_with_id(&view.layout_root, "after").unwrap();
    assert_eq!(
        after.dimensions.content.y, 40.0,
        "the next block follows the clamp"
    );
    let late = box_with_id(&view.layout_root, "late").unwrap();
    let late_id = node_id_for_layout_box(late).unwrap();
    let clip = view.clips.clip_of(late_id).expect("clipped by #c");
    let top = late.dimensions.border_box().y;
    assert!(
        clip.y + clip.height <= top,
        "line 4 ({top}) is below the clip {clip:?}"
    );
    let mut texts = Vec::new();
    crate::render::walk_commands(&view.commands, &mut |command| {
        if let DisplayCommand::Text(text) = command {
            texts.push(text.text.clone());
        }
    });
    assert!(
        texts.iter().any(|t| t == "bbbb\u{2026}"),
        "ellipsis ends line 2: {texts:?}"
    );
    assert!(texts.iter().any(|t| t == "aaaa"), "{texts:?}");
}

#[test]
fn outline_paints_outside_border_box() {
    // 4d: `outline` is a ring outside the border box, `outline-offset`
    // away, following the corners (radius + offset + width). It is
    // paint only — the next block does not move. Styles other than
    // `solid` paint solid (`RoundedBorder` draws solid only);
    // `none` and a zero width paint nothing.
    let (_, view) = doc_view(
        "<html><body><div id=o></div><div id=r></div><div id=d></div>\
             <div id=n></div><div id=z></div><p id=after>z</p></body></html>",
        "body { margin: 0; } p { margin: 0; } div { width: 50px; height: 30px; margin: 20px; } \
             #o { border: 2px solid #000; outline: 3px solid #ff0000; outline-offset: 4px; } \
             #r { border-radius: 5px; outline: 1px solid #0000ff; outline-offset: 2px; } \
             #d { outline: 2px dashed #00ff00; } \
             #n { outline: 3px none #ff00ff; } #z { outline: 0 solid #ffff00; }",
    );
    let mut rings = Vec::new();
    crate::render::walk_commands(&view.commands, &mut |command| {
        if let DisplayCommand::RoundedBorder(ring) = command {
            rings.push(*ring);
        }
    });
    let ring_in = |r: u8, g: u8, b: u8| {
        rings
            .iter()
            .find(|ring| {
                let c = ring.colors[0];
                (c.r, c.g, c.b) == (r, g, b)
            })
            .copied()
    };
    let o = box_with_id(&view.layout_root, "o")
        .unwrap()
        .dimensions
        .border_box();
    let ring = ring_in(255, 0, 0).expect("#o has an outline");
    assert_eq!(
        ring.rect,
        crate::layout::Rect {
            x: o.x - 7.0,
            y: o.y - 7.0,
            width: o.width + 14.0,
            height: o.height + 14.0,
        },
        "border box {o:?} grown by offset 4 + width 3"
    );
    assert_eq!(ring.widths, [3.0; 4]);
    assert_eq!(ring.radii, crate::render::CornerRadii::default());
    let ring = ring_in(0, 0, 255).expect("#r has an outline");
    assert_eq!(
        ring.radii,
        crate::render::CornerRadii::uniform(8.0),
        "radius 5 + offset 2 + width 1"
    );
    let d = box_with_id(&view.layout_root, "d")
        .unwrap()
        .dimensions
        .border_box();
    let ring = ring_in(0, 255, 0).expect("a dashed outline paints (solid)");
    assert_eq!((ring.rect.x, ring.widths), (d.x - 2.0, [2.0; 4]));
    assert!(ring_in(255, 0, 255).is_none(), "outline-style: none");
    assert!(ring_in(255, 255, 0).is_none(), "outline-width: 0");
    let after = box_with_id(&view.layout_root, "after").unwrap();
    // 20 margin, #o 34 tall, four more 20 + 30, then the last 20.
    assert_eq!(after.dimensions.content.y, 274.0, "outlines take no space");
}

#[test]
fn nested_sticky_shift_is_not_exponential() {
    // 4b (layout fuzzer, seed 7969 — `* { position: sticky; overflow-y:
    // hidden; bottom: … }`): a sticky's push reads the shift of the
    // links outside it twice (its place and its scroller's view). Each
    // link must be worked out once per query — redone at every level,
    // a nest of 18 takes 2^18 pushes per box (minutes, not ms).
    const DEPTH: usize = 18;
    let html = format!(
        "<html><body>{}<p id=leaf>x</p>{}</body></html>",
        "<div>".repeat(DEPTH),
        "</div>".repeat(DEPTH)
    );
    let (_, view) = doc_view(
        &html,
        "div { position: sticky; overflow-y: hidden; bottom: calc(100% - 16px); \
             top: 3px; height: 200px; } body { height: 3000px; }",
    );
    let leaf = node_id_for_layout_box(box_with_id(&view.layout_root, "leaf").unwrap()).unwrap();
    assert!(view.scrolls.frame(leaf).is_some(), "the leaf sits in pins");
    let state = ScrollState::default().with_page(500.0, Some((400.0, 300.0)));
    let start = std::time::Instant::now();
    let shift = state.box_shift(&view.scrolls, leaf);
    let _ = state.clip_of(&view.scrolls, &view.clips, leaf);
    let _ = apply_scroll(&view.commands, &state, &view.scrolls);
    let took = start.elapsed();
    assert!(shift.0.is_finite() && shift.1.is_finite());
    assert!(
        took < std::time::Duration::from_secs(1),
        "shift of a {DEPTH}-deep sticky nest took {took:?}"
    );
}

#[test]
fn pseudo_box_does_not_share_host_inline_memo_or_clip() {
    // 4a: the generated box carries its host's `NodeId` (hits, links
    // and the agent go to the host) — but the tables keyed by node
    // must tell the two apart: the inline size memo (else the wrapper
    // gets its host's size) and the clip table (the host is clipped by
    // nothing; its absolute `::after` by the host's overflow clip).
    let (document, view) = doc_view(
        "<html><body><div><span id=s>ab</span></div><div id=h>z</div></body></html>",
        "body { margin: 0; } #s { display: inline-block; } #s::before { content: 'WWWWWWWW'; } \
             #h { position: relative; overflow: hidden; width: 50px; height: 20px; } \
             #h::after { content: 'q'; position: absolute; left: 100px; top: 0; }",
    );
    let host = box_with_id(&view.layout_root, "s").unwrap();
    let (_, wrapper) =
        text_box_and_parent(&view.layout_root, "WWWWWWWW").expect("the ::before box");
    let (host_w, wrapper_w) = (
        host.dimensions.content.width,
        wrapper.dimensions.content.width,
    );
    assert!(
        wrapper_w > 0.0 && wrapper_w < host_w,
        "wrapper {wrapper_w} inside host {host_w}"
    );
    // The host's own text follows the wrapper on its line (the
    // inline-block's line packing read the wrapper's size, not the
    // host's — with the host's it wrapped).
    let (ab, _) = text_box_and_parent(&view.layout_root, "ab").unwrap();
    let wrapper_right = wrapper.dimensions.border_box().x + wrapper.dimensions.border_box().width;
    assert_eq!(
        ab.dimensions.content.y, wrapper.dimensions.content.y,
        "one line"
    );
    assert!(
        (ab.dimensions.border_box().x - wrapper_right).abs() < 0.5,
        "text at {} after the wrapper's right edge {wrapper_right}",
        ab.dimensions.border_box().x
    );
    let h = box_with_id(&view.layout_root, "h").unwrap();
    let h_id = h.styled_node().unwrap().node_id;
    assert_eq!(
        view.clips.clip_of(h_id),
        None,
        "the host itself is unclipped"
    );
    let clip = clip_around_text(&view.commands, "q")
        .expect("the ::after text is painted")
        .expect("under the host's overflow clip");
    assert_eq!((clip.x, clip.width), (0.0, 50.0));
    let _ = document;
}

#[test]
fn content_url_is_an_image_box() {
    // 4a: `content: url()` makes an image box — the `<img>` paint path.
    let view = view_with_image(
        "<html><body><span id=h>x</span></body></html>",
        "#h::before { content: url(a.png); }",
    );
    assert_eq!(image_count(&view.commands), 1);
}

/// Round 7 1d: the box transform table composes ancestors' transforms with
/// the box's own, keeps only non-identity boxes, and a caret under a
/// rotation paints inside a transform group (its IME rect is the bounding
/// box).
#[test]
fn transform_table_composes_nested_transforms() {
    let html_source =
        r#"<div id="o"><div id="i"><input id="q" value="ab"></div><p id="plain">x</p></div>"#;
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let sheet = css::parse(
        "#o { transform: translate(10px, 0); } #i { transform: translate(0, 5px); } \
         #q { display: block; width: 100px; height: 20px; padding: 0; border: 0; }",
    )
    .unwrap();
    let mut view = view_of_root(&document, std::slice::from_ref(&sheet));
    let q = find_input_node_id(&document, root).unwrap();
    let m = view.transforms.matrix(q);
    assert_eq!((m.e, m.f), (10.0, 5.0), "outer then inner translate");
    let caret = field_caret_rect(&view, q).unwrap();
    view.transforms = TransformTable::default();
    let plain = field_caret_rect(&view, q).unwrap();
    assert_eq!((caret.x - plain.x, caret.y - plain.y), (10.0, 5.0));

    let rotated =
        css::parse("#q { display: block; width: 100px; transform: rotate(90deg); }").unwrap();
    let view = view_of_root(&document, std::slice::from_ref(&rotated));
    let commands = caret_commands_for_focused_input(&view, Some(q), true);
    assert!(
        matches!(commands.as_slice(), [DisplayCommand::TransformGroup(..)]),
        "{commands:?}"
    );
    let bar = field_caret_rect(&view, q).unwrap();
    assert!(
        bar.width > bar.height,
        "a vertical bar turned flat: {bar:?}"
    );
}

/// The pixel at (x, y) of `view` drawn on a 400×300 canvas.
fn pixel(view: &DocumentView, x: usize, y: usize) -> u32 {
    render::rasterize(&view.commands, 400, 300)[y * 400 + x] & 0x00ff_ffff
}

const BLUE: u32 = 0x0000ff;
const IMG: &str =
    r#"<!DOCTYPE html><html><body><div class="w"><img src="a.png"></div></body></html>"#;

#[test]
fn an_image_is_painted_where_its_transform_puts_it() {
    // apple's tiles centre each picture with `left: 50%` and
    // `translate(-50%)`: its rect was right, but the pixels were painted at
    // the untransformed place.
    let css = "body { margin: 0; } .w { position: relative; width: 200px; height: 40px; } \
               img { position: absolute; left: 50%; width: 100px; height: 40px; \
                     transform: translate(-50%); }";
    let view = view_with_image(IMG, css);
    assert_eq!(pixel(&view, 55, 20), BLUE, "the left half");
    assert_ne!(pixel(&view, 155, 20), BLUE, "the untransformed right half");

    // An ancestor's transform moves it too, and the clip stays in page space.
    let css = "body { margin: 0; } \
               .w { width: 50px; height: 40px; overflow: hidden; transform: translate(100px, 10px); } \
               img { width: 80px; height: 40px; }";
    let view = view_with_image(IMG, css);
    assert_eq!(pixel(&view, 105, 45), BLUE);
    assert_ne!(pixel(&view, 10, 20), BLUE);
    assert_ne!(pixel(&view, 160, 30), BLUE, "clipped by the moved box");
}

#[test]
fn a_mirrored_or_rotated_image_is_still_painted() {
    // A negative scale baked into the rect made its width negative, and
    // the rasterizer draws nothing then.
    for transform in ["scaleX(-1)", "scale(-1, -1)", "rotate(180deg)"] {
        let css = format!(
            "body {{ margin: 0; }} img {{ width: 100px; height: 40px; transform: {transform}; }}"
        );
        let view = view_with_image(IMG, &css);
        assert_eq!(pixel(&view, 10, 20), BLUE, "{transform}");
        assert_eq!(pixel(&view, 90, 20), BLUE, "{transform}");
        assert_ne!(pixel(&view, 110, 20), BLUE, "{transform}");
    }
    let css = "body { margin: 0; } .w { width: 100px; height: 40px; \
               background: url(a.png); background-size: 100% 100%; transform: scaleX(-1); } \
               img { display: none; }";
    let view = view_with_image(IMG, css);
    assert_eq!(pixel(&view, 50, 20), BLUE, "a mirrored background image");
}

#[test]
fn an_image_takes_its_place_in_paint_order() {
    // apple's tiles: the picture is absolute, the headline over it has a
    // higher `z-index`. Pictures were all painted after the page, so every
    // one covered what should lie on it.
    let html = r#"<!DOCTYPE html><html><body><div class="t"></div><img src="a.png"></body></html>"#;
    let css = |z: i32| {
        format!(
            "body {{ margin: 0; }} img {{ position: absolute; left: 0; top: 0; width: 100px; \
             height: 40px; }} .t {{ position: relative; z-index: {z}; width: 50px; height: 40px; \
             background: #ff0000; }}"
        )
    };
    let over = view_with_image(html, &css(1));
    assert_eq!(pixel(&over, 25, 20), 0xff0000, "the box above the picture");
    assert_eq!(pixel(&over, 75, 20), BLUE);
    let under = view_with_image(html, &css(-1));
    assert_eq!(pixel(&under, 25, 20), BLUE, "the box under the picture");
}

#[test]
fn a_flex_items_z_index_needs_no_position() {
    // apple's tile buttons: `z-index: 3` on a static flex item, beside an
    // absolute picture. Paint and the hit test share one order.
    let html = r#"<!DOCTYPE html><html><body><div class="f"><div class="t" id="t"></div><img src="a.png"></div></body></html>"#;
    let css = |display: &str, z: &str| {
        format!(
            "body {{ margin: 0; }} .f {{ position: relative; display: {display}; }} \
             img {{ position: absolute; left: 0; top: 0; width: 100px; height: 40px; }} \
             .t {{ z-index: {z}; width: 50px; height: 40px; background: #ff0000; }}"
        )
    };
    for (display, z, expected) in [
        ("flex", "3", 0xff0000),
        ("grid", "3", 0xff0000),
        // No integer: not a layer, the positioned picture is above it.
        ("flex", "auto", BLUE),
        ("flex", "-1", BLUE),
        // A block's child: `z-index` doesn't apply.
        ("block", "3", BLUE),
    ] {
        let view = view_with_image(html, &css(display, z));
        assert_eq!(pixel(&view, 25, 20), expected, "{display} {z}");
        let [_, hit] = hit_with_clips(html, &css(display, z), 25.0, 20.0);
        let on_box = hit.as_deref() == Some("t");
        assert_eq!(on_box, expected != BLUE, "hit: {display} {z}");
    }
}

#[test]
fn an_image_takes_its_boxs_opacity() {
    // A lazy loader's `opacity: 0` hides the picture until its `load`
    // (yna); an ancestor's opacity multiplies in, like the box's other
    // paint. Background pictures too.
    let css = |own: &str, parent: &str| {
        format!(
            "body {{ margin: 0; }} .w {{ opacity: {parent}; }} \
             img {{ display: block; width: 100px; height: 40px; opacity: {own}; }}"
        )
    };
    assert_ne!(pixel(&view_with_image(IMG, &css("0", "1")), 50, 20), BLUE);
    assert_eq!(
        pixel(&view_with_image(IMG, &css("0", "1")), 50, 20),
        0xffffff
    );
    assert_eq!(pixel(&view_with_image(IMG, &css("1", "1")), 50, 20), BLUE);
    // Half of half: a quarter of the blue over white.
    let quarter = pixel(&view_with_image(IMG, &css("0.5", "0.5")), 50, 20);
    let (r, b) = ((quarter >> 16) & 0xff, quarter & 0xff);
    assert!((185..=200).contains(&r) && b == 0xff, "{quarter:06x}");

    let html = r#"<!DOCTYPE html><html><body><div class="bg"></div></body></html>"#;
    let css = |opacity: &str| {
        format!(
            "body {{ margin: 0; }} .bg {{ width: 100px; height: 40px; opacity: {opacity}; \
             background-image: url(a.png); background-size: 100% 100%; }}"
        )
    };
    assert_eq!(pixel(&view_with_image(html, &css("1")), 50, 20), BLUE);
    assert_eq!(pixel(&view_with_image(html, &css("0")), 50, 20), 0xffffff);
}

#[test]
fn an_img_srcset_reading_vh_makes_the_view_height_dependent() {
    // `sizes="100vh"` picks by the height: a height-only resize must
    // rebuild the view (Codex review on PR #10). A width-only `sizes`
    // doesn't.
    let html = |sizes: &str| {
        format!(
            r#"<html><body><img srcset="/a.png 400w, /b.png 800w" sizes="{sizes}"></body></html>"#
        )
    };
    assert!(page_view(&html("100vh"), "").reads_viewport_height);
    assert!(page_view(&html("(orientation: portrait) 50vw, 300px"), "").reads_viewport_height);
    assert!(!page_view(&html("50vw"), "").reads_viewport_height);
}

// ---- compat round 8 0a: what a rebuild changed --------------------------

#[test]
fn a_colour_change_is_paint_only() {
    let css = ".a { color: rgb(200, 0, 0) } .b { color: rgb(0, 0, 200) }";
    let before = page_view(r#"<div><p class="a">one</p><p>two</p></div>"#, css);
    let after = page_view(r#"<div><p class="b">one</p><p>two</p></div>"#, css);
    let changes = style_changes(&before, &after);
    assert!(!changes.restyled.is_empty());
    assert!(changes.moved.is_empty());
    assert!(changes.paint_only(), "{changes:?}");
    assert!(
        changes
            .property_counts()
            .iter()
            .any(|(name, _)| name == "color")
    );
    assert!(style_changes(&before, &before).is_empty());
    assert!(before.build_times.total_ms() >= 0.0);
}

#[test]
fn a_size_change_moves_boxes_and_is_not_paint_only() {
    let css = ".a { height: 10px } .b { height: 40px }";
    let before = page_view(r#"<div><p class="a">one</p><p>two</p></div>"#, css);
    let after = page_view(r#"<div><p class="b">one</p><p>two</p></div>"#, css);
    let changes = style_changes(&before, &after);
    assert!(!changes.paint_only());
    // The resized paragraph and the one pushed down below it.
    assert!(changes.moved.len() >= 2, "{changes:?}");
    assert!(
        changes
            .property_counts()
            .iter()
            .any(|(name, _)| name == "height")
    );
}

#[test]
fn a_box_that_goes_away_is_counted() {
    let css = ".gone { display: none }";
    let before = page_view(r#"<div><p>one</p><p>two</p></div>"#, css);
    let after = page_view(r#"<div><p class="gone">one</p><p>two</p></div>"#, css);
    let changes = style_changes(&before, &after);
    assert!(!changes.disappeared.is_empty());
    assert!(!changes.paint_only());
}

// ---- compat round 8 4단계: where a partial layout could start -----------

/// The key of the first box whose element is `tag`.
fn key_of_tag(b: &layout::LayoutBox, tag: &str) -> Option<layout::BoxKey> {
    if let Some(styled) = b.styled_node()
        && matches!(&styled.node_type, NodeType::Element(e) if e.tag_name == tag)
    {
        return Some(layout::BoxKey::of(styled));
    }
    b.children.iter().find_map(|child| key_of_tag(child, tag))
}

fn toc(class: &str) -> String {
    format!(
        r#"<html><body><div class="row"><nav><ul><li class="{class}">one</li><li>two</li></ul></nav>
           <main><p>article</p></main></div></body></html>"#
    )
}

#[test]
fn a_change_inside_a_fixed_size_scroller_stays_inside_it() {
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
               .on { font-weight: bold; padding-left: 12px }";
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on"), css);
    let changes = style_changes(&before, &after);
    assert!(!changes.paint_only());
    let found = &changes.boundaries;
    let nav = key_of_tag(&before.layout_root, "nav").unwrap();
    assert_eq!(found.boundaries, [nav].into(), "{found:?}");
    assert!(found.would_hold(), "{found:?}");
}

#[test]
fn no_boundary_without_a_width_from_outside_and_a_clip() {
    let unbounded = [
        // No clip: its content's minimum reaches the flex row.
        ".row { display: flex } nav { width: 120px; height: 200px; flex: none }",
        // A flex item's content width.
        ".row { display: flex } nav { overflow: auto; height: 200px }",
        // A content-sized grid column.
        ".row { display: grid; grid-template-columns: auto 1fr } nav { overflow: auto; height: 200px }",
        // A fixed box inside is placed against the viewport.
        ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto } \
         li { position: fixed }",
    ];
    for css in unbounded {
        let css = format!("{css} .on {{ font-weight: bold; padding-left: 12px }}");
        let before = page_view(&toc(""), &css);
        let after = page_view(&toc("on"), &css);
        let found = style_changes(&before, &after).boundaries;
        assert!(!found.would_hold(), "{css}: {found:?}");
        assert!(!found.unbounded.is_empty(), "{css}: {found:?}");
    }
    // The boundary's own size changing moves it: outside.
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto } \
               .on { padding-left: 12px } main.wide { width: 300px }";
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on").replace("<main>", r#"<main class="wide">"#), css);
    let found = style_changes(&before, &after).boundaries;
    assert!(!found.would_hold(), "{found:?}");
}

#[test]
fn a_content_tall_scroller_holds_only_when_its_size_stays() {
    // enwiki's sidebar: a grid item in a fixed column, as tall as its
    // contents up to a max-height, clipping both ways.
    let css = ".row { display: grid; grid-template-columns: 120px minmax(0, 1fr) }                nav { overflow: hidden auto; max-height: 200px }                .on { font-weight: bold } .tall { padding-top: 40px }";
    let nav_key = |view: &DocumentView| key_of_tag(&view.layout_root, "nav").unwrap();
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on"), css);
    let found = style_changes(&before, &after).boundaries;
    assert_eq!(found.boundaries, [nav_key(&before)].into(), "{found:?}");
    assert!(found.would_hold(), "{found:?}");
    // The item grows with its content: the scroller moves, the result
    // check fails.
    let after = page_view(&toc("tall"), css);
    let found = style_changes(&before, &after).boundaries;
    assert!(
        found.changed_outside.contains(&nav_key(&before)),
        "{found:?}"
    );
    assert!(!found.would_hold(), "{found:?}");
    // A paint-only restyle needs no boundary at all.
    let css = ".row { display: block } .on { color: rgb(200, 0, 0) }";
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on"), css);
    let found = style_changes(&before, &after).boundaries;
    assert!(
        found.boundaries.is_empty() && found.unbounded.is_empty(),
        "{found:?}"
    );
}

#[test]
fn a_box_that_comes_into_a_boundary_and_one_that_breaks_it() {
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
               .hide { display: none } .out { position: fixed }";
    let page = |class: &str| {
        format!(
            r#"<html><body><div class="row"><nav><ul><li>one</li></ul><p class="{class}">two</p></nav>
               <main><p>article</p></main></div></body></html>"#
        )
    };
    // A direct child of the scroller comes in: the scroller, whose own
    // style stayed, is its boundary.
    let before = page_view(&page("hide"), css);
    let after = page_view(&page(""), css);
    let found = style_changes(&before, &after).boundaries;
    let nav = key_of_tag(&before.layout_root, "nav").unwrap();
    assert_eq!(found.boundaries, [nav].into(), "{found:?}");
    assert!(found.would_hold(), "{found:?}");
    // A box inside becomes fixed: the scroller is no boundary in the new
    // view.
    let after = page_view(&page("out"), css);
    let before = page_view(&page(""), css);
    let found = style_changes(&before, &after).boundaries;
    assert!(!found.broken.is_empty(), "{found:?}");
    assert!(!found.would_hold(), "{found:?}");
}

#[test]
fn a_box_moved_out_of_the_boundary_is_outside_it() {
    fn by_id(document: &dom::Document, node: dom::NodeId, id: &str) -> Option<dom::NodeId> {
        if document
            .element_data(node)
            .is_some_and(|e| e.attributes.get("id").map(String::as_str) == Some(id))
        {
            return Some(node);
        }
        let children = document.get(node)?.children.clone();
        children
            .into_iter()
            .find_map(|child| by_id(document, child, id))
    }
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
               aside { width: 100px; height: 100px; overflow: hidden; flex: none } \
               .on { font-weight: bold; padding-left: 12px }";
    let html = r#"<html><body><div class="row"><nav><ul><li id="li">one</li></ul><p id="mv">moving</p></nav>
                  <aside id="box">x</aside><main><p>article</p></main></div></body></html>"#;
    let mut document = html::parse(html).unwrap();
    let sheet = css::parse(css).unwrap();
    let build = |document: &dom::Document| {
        build_document_view(
            document,
            std::slice::from_ref(&sheet),
            400,
            300,
            None,
            &HashMap::new(),
            style::InteractionState::default(),
        )
        .unwrap()
    };
    let before = build(&document);
    let root = *document.roots().last().unwrap();
    let (li, mv, aside) = (
        by_id(&document, root, "li").unwrap(),
        by_id(&document, root, "mv").unwrap(),
        by_id(&document, root, "box").unwrap(),
    );
    document
        .element_data_mut(li)
        .unwrap()
        .attributes
        .insert("class".into(), "on".into());
    document.detach(mv);
    document.append_child(aside, mv).unwrap();
    let after = build(&document);
    let found = style_changes(&before, &after).boundaries;
    let moved = layout::BoxKey {
        node: mv,
        part: None,
    };
    assert!(found.changed_outside.contains(&moved), "{found:?}");
    assert!(!found.would_hold(), "{found:?}");
}

// ---- compat round 8 1d′: a picture's pixels are shared, not copied ------

#[test]
fn painting_a_picture_shares_its_pixels() {
    let document = html::parse(
        "<html><body><img src=a.png><div style=\"background-image: url(a.png); width: 4px; height: 4px\"></div></body></html>",
    )
    .unwrap();
    let sheet = css::parse("img { width: 10px; height: 10px; }").unwrap();
    let base = url::Url::parse("http://t/").unwrap();
    let pixels = resource::Pixels::opaque(2, &[0x0000_00ff; 4]).unwrap();
    let image = resource::LoadedImage {
        natural: None,
        url: url::Url::parse("http://t/a.png").unwrap(),
        width: 2,
        height: 2,
        pixels: pixels.clone(),
        access: Default::default(),
    };
    let images = HashMap::from([("http://t/a.png".to_string(), image)]);
    let view = build_document_view(
        &document,
        std::slice::from_ref(&sheet),
        400,
        300,
        Some(&base),
        &images,
        style::InteractionState::default(),
    )
    .unwrap();
    let mut shared = 0;
    render::walk_commands(&view.commands, &mut |c| {
        if let DisplayCommand::Image(image) = c {
            assert!(image.pixels.is(&pixels));
            shared += 1;
        }
    });
    // The `<img>` and the background tile.
    assert!(shared >= 2, "{shared}");
}

// Partial layout (compat round 8 4b): the view built from the old one must
// be the whole build's — display list, height, links and every box's
// geometry — whichever way it went.

/// Each box's kind, key and geometry, in tree order.
fn geometry(root: &layout::LayoutBox) -> Vec<(String, Option<layout::BoxKey>, layout::Dimensions)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(b) = stack.pop() {
        let kind = format!("{:?}", std::mem::discriminant(&b.box_type));
        out.push((kind, b.styled_node().map(layout::BoxKey::of), b.dimensions));
        stack.extend(b.children.iter().rev());
    }
    out
}

/// A partial layout's view against a whole build's: the same display list,
/// height, links, clips and boxes, but for the last bits of a coordinate
/// (`same_but_rounding`).
fn assert_same_views(view: &DocumentView, whole: &DocumentView, what: &str) {
    let same = |name: &str, result: Result<(), String>| {
        if let Err(at) = result {
            panic!("{name} differs ({what}): {at}");
        }
    };
    same(
        "display list",
        same_but_rounding(&view.commands, &whole.commands),
    );
    same(
        "height",
        same_but_rounding(&view.document_height, &whole.document_height),
    );
    let links = |v: &DocumentView| {
        v.links
            .iter()
            .map(|l| (l.href.clone(), l.rect, l.clip, l.node))
            .collect::<Vec<_>>()
    };
    same("links", same_but_rounding(&links(view), &links(whole)));
    same(
        "boxes",
        same_but_rounding(&geometry(&view.layout_root), &geometry(&whole.layout_root)),
    );
    // The clip table is a map: by key, every box's.
    let clips = |v: &DocumentView| {
        geometry(&whole.layout_root)
            .into_iter()
            .filter_map(|(_, key, _)| key)
            .map(|key| v.clips.clip_of(key))
            .collect::<Vec<_>>()
    };
    assert_eq!(view.clips.len(), whole.clips.len(), "clips ({what})");
    same("clips", same_but_rounding(&clips(view), &clips(whole)));
    assert_boxes_are_of_the_views_tree(view, what);
}

/// Each element's box has the style its node has in the view's styled tree.
fn assert_boxes_are_of_the_views_tree(view: &DocumentView, what: &str) {
    let nodes = layout::Nodes::of(view.styled.as_ref().unwrap(), |_| true);
    let mut stack = vec![&view.layout_root];
    while let Some(layout_box) = stack.pop() {
        if let Some(own) = layout_box.styled_node()
            && matches!(own.node_type, NodeType::Element(_))
        {
            assert_eq!(nodes.get(own).map(|node| &*node.own), Some(own), "{what}");
        }
        stack.extend(&layout_box.children);
    }
}

#[test]
fn a_views_boxes_share_their_nodes_styles_with_its_tree() {
    let mut view = page_view(
        r#"<div class="row"><p>one <b>two</b></p><input value="a"><div class="abs">three</div></div>"#,
        ".row { display: flex; position: relative } .abs { position: absolute; top: 0; bottom: 0 }",
    );
    let shared = |view: &DocumentView| {
        let nodes = layout::Nodes::of(view.styled.as_ref().unwrap(), |_| true);
        let (mut elements, mut shared) = (0, 0);
        let mut stack = vec![&view.layout_root];
        while let Some(layout_box) = stack.pop() {
            if let Some(own) = layout_box.styled_node()
                && matches!(own.node_type, NodeType::Element(_))
            {
                elements += 1;
                shared += usize::from(std::ptr::eq(own, &*nodes.get(own).unwrap().own));
            }
            stack.extend(&layout_box.children);
        }
        (elements, shared)
    };
    let (elements, all) = shared(&view);
    assert_eq!((elements, all), (5, 5));

    // What is typed goes to the one they share.
    let root = view.styled.as_ref().unwrap();
    let input = {
        let mut stack = vec![root];
        loop {
            let node = stack.pop().unwrap();
            if matches!(&node.node_type, NodeType::Element(e) if e.tag_name == "input") {
                break node.node_id;
            }
            stack.extend(&node.children);
        }
    };
    assert!(repaint_field_value(
        &mut view,
        input,
        Some("ab"),
        400,
        300,
        None,
        &HashMap::new()
    ));
    assert_eq!(shared(&view), (elements, all));
    assert_boxes_are_of_the_views_tree(&view, "typed");
}

/// Builds `before`, then the view of `after` from it, and checks it
/// against a whole build of `after` (400×300, like `page_view`).
fn partial_view(before: &str, after: &str, css_source: &str) -> PartialOutcome {
    let sheet = css::parse(css_source).unwrap();
    let old = page_view(before, css_source);
    let document = html::parse(after).unwrap();
    let Updated {
        view,
        layout: outcome,
        ..
    } = update_document_view(
        old,
        StyleKeep::No,
        &document,
        std::slice::from_ref(&sheet),
        400,
        300,
        None,
        &HashMap::new(),
        style::InteractionState::default(),
    )
    .unwrap();
    let whole = page_view(after, css_source);
    assert_same_views(&view, &whole, &format!("{outcome:?}"));
    outcome
}

/// enwiki's sidebar, as in `a_content_tall_scroller_holds_only_when_its_size_stays`.
const SIDEBAR_CSS: &str = ".row { display: grid; grid-template-columns: 120px minmax(0, 1fr) } \
     nav { overflow: hidden auto; max-height: 200px; position: sticky; top: 0 } \
     .on { font-weight: bold; padding-left: 6px } .tall { padding-top: 40px } \
     .red { color: rgb(200, 0, 0) } .hide { display: none } \
     .pin { position: absolute; top: 4px; left: 4px } .out { position: fixed }";

fn sidebar(first: &str, second: &str) -> String {
    format!(
        r#"<html><body><div class="row"><nav><ul><li class="{first}"><a href="/one">one</a></li>
           <li class="{second}">two</li><li>three</li></ul></nav>
           <main><p>article</p><p><a href="/more">more</a></p></main></div></body></html>"#
    )
}

#[test]
fn a_restyle_inside_the_sidebar_lays_out_only_the_sidebar() {
    let outcome = partial_view(&sidebar("", ""), &sidebar("on", ""), SIDEBAR_CSS);
    assert_eq!(
        outcome,
        PartialOutcome::Partial {
            boundaries: 1,
            patched: 0,
            sites: 1
        }
    );
    // Back again, and a box coming in.
    assert!(partial_view(&sidebar("on", ""), &sidebar("", ""), SIDEBAR_CSS).is_partial());
    assert!(partial_view(&sidebar("", "hide"), &sidebar("", ""), SIDEBAR_CSS).is_partial());
    // An absolute box placed against the sticky sidebar stays inside.
    assert!(partial_view(&sidebar("", ""), &sidebar("", "pin"), SIDEBAR_CSS).is_partial());
}

#[test]
fn a_sidebar_that_changes_size_or_lets_a_box_out_is_laid_out_whole() {
    // Taller than before: the result check sends it whole.
    assert_eq!(
        partial_view(&sidebar("", ""), &sidebar("tall", ""), SIDEBAR_CSS),
        PartialOutcome::Whole("a boundary changed size")
    );
    // A fixed box inside is placed against the viewport.
    assert_eq!(
        partial_view(&sidebar("", ""), &sidebar("", "out"), SIDEBAR_CSS),
        PartialOutcome::Whole("a change with no boundary above it")
    );
}

#[test]
fn a_paint_only_restyle_keeps_the_layout_and_takes_the_new_values() {
    // The first `<li>` (its link keeps the link colour); the second, and
    // the text box that inherits its colour.
    assert_eq!(
        partial_view(&sidebar("", ""), &sidebar("red", "red"), SIDEBAR_CSS),
        PartialOutcome::Partial {
            boundaries: 0,
            patched: 3,
            sites: 3
        }
    );
}

#[test]
fn a_change_outside_every_boundary_is_laid_out_whole() {
    let page = |class: &str| {
        format!(r#"<html><body><p class="{class}">text</p><p>more</p></body></html>"#)
    };
    let css = ".on { padding-top: 10px }";
    assert_eq!(
        partial_view(&page(""), &page("on"), css),
        PartialOutcome::Whole("a change with no boundary above it")
    );
    // Nothing changed: the layout stands.
    assert_eq!(
        partial_view(&page(""), &page(""), css),
        PartialOutcome::Partial {
            boundaries: 0,
            patched: 0,
            sites: 0
        }
    );
}

#[test]
fn a_fixed_size_scroller_takes_new_text_and_boxes() {
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
               .hide { display: none }";
    let page = |text: &str, class: &str| {
        format!(
            r#"<html><body><div class="row"><nav><ul><li>{text}</li><li class="{class}">two</li></ul></nav>
               <main><p>article</p></main></div></body></html>"#
        )
    };
    assert!(
        partial_view(&page("one", ""), &page("a much longer first item", ""), css).is_partial()
    );
    assert!(partial_view(&page("one", "hide"), &page("one", ""), css).is_partial());
}

#[test]
fn a_stretched_sidebar_that_made_its_row_tall_is_laid_out_whole() {
    // The sidebar is the row's tallest item: when its content shrinks, so
    // would the row.
    let css = ".row { display: grid; grid-template-columns: 120px minmax(0, 1fr) } \
               nav { overflow: hidden auto } .gone { display: none }";
    let page = |class: &str| {
        format!(
            r#"<html><body><div class="row"><nav><ul><li>one</li><li class="{class}">two</li><li>three</li></ul></nav>
               <main><p>short</p></main></div></body></html>"#
        )
    };
    assert_eq!(
        partial_view(&page(""), &page("gone"), css),
        PartialOutcome::Whole("a stretched boundary was its row's tallest")
    );
}

/// The views of `pages` in turn, each built from the one before, checked
/// against a whole build every step.
fn partial_steps(pages: &[String], css_source: &str) -> Vec<PartialOutcome> {
    let sheet = css::parse(css_source).unwrap();
    let mut view = page_view(&pages[0], css_source);
    let mut outcomes = Vec::new();
    for page in &pages[1..] {
        let document = html::parse(page).unwrap();
        let Updated {
            view: next,
            layout: outcome,
            ..
        } = update_document_view(
            view,
            StyleKeep::No,
            &document,
            std::slice::from_ref(&sheet),
            400,
            300,
            None,
            &HashMap::new(),
            style::InteractionState::default(),
        )
        .unwrap();
        let whole = page_view(page, css_source);
        assert_same_views(&next, &whole, &format!("{page} ({outcome:?})"));
        outcomes.push(outcome);
        view = next;
    }
    outcomes
}

#[test]
fn partial_layouts_in_a_row_stay_the_whole_builds() {
    // Mostly inside the sidebar, now and then outside it or its size: a
    // view built from a partial one must still be right, its stretched
    // height kept from the step before.
    let classes = [
        ("", ""),
        ("on", ""),
        ("on", "red"),
        ("", "hide"),
        ("red", "on"),
        ("tall", ""),
        ("", ""),
        ("pin", "on"),
        ("", "pin"),
        ("on", "on"),
    ];
    let mut pages: Vec<String> = classes.iter().map(|(a, b)| sidebar(a, b)).collect();
    // A change in the article too (outside the sidebar).
    pages.insert(
        4,
        pages[3].replace("<p>article</p>", "<p class=\"on\">article</p>"),
    );
    let outcomes = partial_steps(&pages, SIDEBAR_CSS);
    let partial = outcomes.iter().filter(|o| o.is_partial()).count();
    assert!(partial >= 6, "{outcomes:?}");
    assert!(outcomes.iter().any(|o| !o.is_partial()), "{outcomes:?}");
}

#[test]
fn same_but_rounding_lets_only_the_last_bits_differ() {
    let at = |x: f32| layout::Rect {
        x,
        y: 2.0,
        width: 3.0,
        height: 4.0,
    };
    assert_eq!(same_but_rounding(&at(1070.2004), &at(1070.2003)), Ok(()));
    assert!(same_but_rounding(&at(1070.2), &at(1070.3)).is_err());
    assert!(same_but_rounding(&at(-1.0), &at(1.0)).is_err());
    assert!(same_but_rounding(&Some("a"), &Some("b")).is_err());
    assert!(same_but_rounding(&vec![1, 2], &vec![1, 2, 3]).is_err());
    // Text and links are compared as they are, digits and all.
    assert!(same_but_rounding(&Some("1.0001"), &Some("1.0002")).is_err());
    assert!(same_but_rounding(&"/item/1.0001", &"/item/1.0002").is_err());
    assert!(same_but_rounding(&("a \"1.0001\" b", 2.0004), &("a \"1.0001\" b", 2.0003)).is_ok());
    // A large coordinate's last unit is more than a thousandth (r9-11:
    // kowiki's link at y = -99,964.44 against -99,964.445).
    assert_eq!(same_but_rounding(&at(-99964.44), &at(-99964.445)), Ok(()));
    assert!(same_but_rounding(&at(-99964.0), &at(-99964.5)).is_err());
}

#[test]
fn a_clamped_box_stays_clamped_when_the_layout_falls_back() {
    // Preparing a tree twice would drop the clamp of a `-webkit-box` the
    // first pass made a block.
    let css = ".clamp { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; \
               overflow: hidden; width: 120px } .on { padding-top: 10px } \
               nav { width: 200px; height: 150px; overflow: auto }";
    let page = |outside: &str, inside: &str| {
        format!(
            r#"<html><body><p class="{outside}">top</p>
               <p class="clamp">one two three four five six seven eight nine ten eleven twelve</p>
               <nav><p class="clamp {inside}">one two three four five six seven eight nine ten</p></nav>
               </body></html>"#
        )
    };
    assert_eq!(
        partial_view(&page("", ""), &page("on", ""), css),
        PartialOutcome::Whole("a change with no boundary above it")
    );
    assert!(partial_view(&page("", ""), &page("", "on"), css).is_partial());
}

#[test]
fn a_button_is_no_boundary_whatever_its_display() {
    // It is on a line, as wide as what is in it.
    for display in ["flow-root", "flex", "inline-block"] {
        let css = format!("button {{ display: {display}; overflow: auto; height: 50px }}");
        let page = |width: u32| {
            format!(
                r#"<html><body><button><label style="width: {width}px">a</label></button></body></html>"#
            )
        };
        assert!(
            !partial_view(&page(20), &page(90), &css).is_partial(),
            "{display}"
        );
    }
}

#[test]
fn no_boundary_in_a_grid_column_its_content_sizes() {
    // An area past the template's one column makes an implicit `auto`
    // column, which the item's content sizes.
    let css = ".row { display: grid; grid-template-columns: 100px; grid-template-areas: \"a b\" } \
               .side { grid-area: b; overflow: hidden; height: 100px }";
    let page = |text: &str| {
        format!(
            r#"<html><body><div class="row"><div style="grid-area: a">left</div>
               <div class="side"><p>{text}</p></div></div></body></html>"#
        )
    };
    assert!(!partial_view(&page("short"), &page("a much longer line of text"), css).is_partial());
    // A line number past the template does the same.
    let css = ".row { display: grid; grid-template-columns: 100px } \
               .side { grid-column: 2; overflow: hidden; height: 100px }";
    let page = |text: &str| {
        format!(
            r#"<html><body><div class="row"><div>left</div>
               <div class="side"><p>{text}</p></div></div></body></html>"#
        )
    };
    assert!(!partial_view(&page("short"), &page("a much longer line of text"), css).is_partial());
}

#[test]
fn overflow_clip_lets_margins_through_so_it_is_no_boundary() {
    let css = "nav { width: 200px; height: 100px; overflow: clip } .on { margin-top: 30px }";
    let page = |class: &str| {
        format!(
            r#"<html><body><p>above</p><nav><p class="{class}">first</p></nav><p>below</p></body></html>"#
        )
    };
    assert!(!partial_view(&page(""), &page("on"), css).is_partial());
}

#[test]
fn a_root_as_wide_as_its_content_is_no_boundary() {
    let css = "html { width: max-content; height: 40px; overflow: hidden }";
    let page = |text: &str| format!(r#"<html><body><p>{text}</p></body></html>"#);
    assert!(
        !partial_view(
            &page("short"),
            &page("a much longer line of text here"),
            css
        )
        .is_partial()
    );
}

#[test]
fn a_percentage_height_is_no_boundary() {
    // Against an auto-height parent the percentage is `auto`: the box
    // grows with its content.
    let css = "nav { width: 100px; height: 50%; overflow: hidden } .tall { height: 40px } .short { height: 20px }";
    let page = |class: &str| {
        format!(r#"<html><body><nav><div class="{class}">x</div></nav><p>below</p></body></html>"#)
    };
    assert!(!partial_view(&page("short"), &page("tall"), css).is_partial());
}

#[test]
fn a_table_cell_is_no_boundary() {
    // The cell is laid out against its own 20px, then grows to its row:
    // alone it would lay its content out against the row's height.
    let css = "td { padding: 0 } .a { width: 100px; height: 20px; overflow: hidden } \
               .b { height: 100px } .half { height: 50%; width: 30px } .wide { width: 60px }";
    let page = |class: &str| {
        format!(
            r#"<html><body><table><tr><td class="a"><div class="half {class}">x</div></td>
               <td class="b">tall</td></tr></table></body></html>"#
        )
    };
    assert!(!partial_view(&page(""), &page("wide"), css).is_partial());
}

/// What is left of a grid's height goes to its rows on top of what is in them.
#[test]
fn a_box_in_a_row_that_gets_a_share_of_what_is_left_holds_no_boundary() {
    let css = ".g { display: grid; grid-template-columns: minmax(0, 1fr); height: 200px } \
               .c { overflow: hidden } .half { height: 100px } .low { height: 40px } p { margin: 0 }";
    let outcome = |rows: &str, class: &str| {
        let grid = |class: &str| {
            format!(
                r#"<html><body><div class="g" style="{rows}"><div class="c"><div class="{class}"><p>x</p></div></div>
                   <div class="c"><p>x</p></div></div></body></html>"#
            )
        };
        partial_view(&grid(""), &grid(class), css)
    };
    for rows in [
        "",
        "align-content: baseline",
        "grid-template-rows: auto auto",
        "grid-template-rows: auto .5fr",
    ] {
        // Also where that is now as tall as the row was.
        for class in ["low", "half"] {
            let PartialOutcome::Whole(reason) = outcome(rows, class) else {
                panic!("{rows} {class}");
            };
            assert!(
                reason.contains("share") || rows.contains("fr"),
                "{rows} {class}: {reason}"
            );
        }
    }
    // One row alone gets all of it, whatever is in it.
    assert!(outcome("grid-template-rows: auto 60px", "low").is_partial());
    assert!(outcome("grid-template-rows: 60px auto; align-content: normal", "").is_partial());
}

#[test]
fn a_width_that_gives_way_to_its_content_holds_no_boundary() {
    let css = ".f { display: flex; width: 200px } .room { width: 700px } .i { width: 300px } \
               .c { overflow: hidden; height: 20px } .x { width: 10px; height: 5px } \
               td { width: 60px } .wide { width: 150px }";
    let row = |room: &str, class: &str| {
        format!(
            r#"<html><body><div class="f {room}"><div class="i"><div class="c"><div class="x {class}"></div></div></div>
               <div class="i">other</div></div></body></html>"#
        )
    };
    // Its row is too narrow: the item shrinks until its content stops it.
    assert!(!partial_view(&row("", ""), &row("", "wide"), css).is_partial());
    // With room for all, it is as wide as it says.
    assert!(partial_view(&row("room", ""), &row("room", "wide"), css).is_partial());
    // A cell holds what is in it, whatever width it says.
    let table = |class: &str| {
        format!(
            r#"<html><body><table><tr><td><div class="c"><div class="x {class}"></div></div></td>
               <td>other</td></tr></table></body></html>"#
        )
    };
    assert!(!partial_view(&table(""), &table("wide"), css).is_partial());
    // Beside an `auto` margin a grid's item is as wide as its content.
    for style in ["margin: 0 auto", "margin-left: auto"] {
        let css = format!(
            "{css} .g {{ display: grid; grid-template-columns: minmax(0, 1fr) }} .g > div {{ {style} }}"
        );
        let grid = |class: &str| {
            format!(
                r#"<html><body><div class="g"><div><div class="c"><div class="x {class}"></div></div><p>x</p></div></div></body></html>"#
            )
        };
        assert!(!partial_view(&grid(""), &grid("wide"), &css).is_partial());
        let css = format!("{css} .g > div {{ width: 100% }}");
        assert!(partial_view(&grid(""), &grid("wide"), &css).is_partial());
    }
    // A box as wide as its height makes it, so much of one that isn't known.
    let column = |class: &str| {
        format!(
            r#"<html><body><div class="k"><div><div class="r"><p>a</p></div><p>Name</p></div><div class="{class}">x</div></div></body></html>"#
        )
    };
    for align in ["align-items: center", "flex-wrap: wrap"] {
        let css = format!(
            "* {{ margin: 0 }} p, .x {{ height: 20px }} .y {{ height: 60px }} .r {{ aspect-ratio: 1; height: 100% }} \
             .k {{ display: flex; flex-direction: column; height: 200px; width: 300px; overflow: auto; {align} }}"
        );
        assert!(partial_view(&column("x"), &column("y"), &css).is_partial());
    }
    // An inline is as wide as its text, whatever width it says.
    for style in [
        "width: 60px; overflow: hidden",
        "width: 100%; overflow: hidden; white-space: nowrap",
        "width: 50%; overflow: hidden",
        "overflow: hidden",
    ] {
        let css = format!(".s {{ {style} }}");
        let views = |text: &str| {
            format!(
                r#"<html><body><p>Views <span class="s">{text}</span> this week</p></body></html>"#
            )
        };
        partial_view(&views("99"), &views("1,234,567,890"), &css);
        partial_view(&views("12,345,678,900"), &views("99"), &css);
    }
    // A link that is a flex or grid box fills its line, a button doesn't.
    let css =
        ".c { overflow: hidden; white-space: nowrap } .c div { height: 20px } li { width: 300px }";
    for display in ["flex", "grid", "flex; flex-direction: column"] {
        for (tag, holds) in [("a", true), ("label", true), ("button", false)] {
            let item = |text: &str| {
                format!(
                    r#"<html><body><ul><li><{tag} style="display: {display}"><i>1</i><div class="c"><div>{text}</div></div></{tag}></li></ul></body></html>"#
                )
            };
            let outcome = partial_view(&item("Loading"), &item("Seoul to Busan by train"), css);
            assert!(
                holds || !outcome.is_partial(),
                "{tag} {display}: {outcome:?}"
            );
            partial_view(&item("Seoul to Busan by train"), &item("Loading"), css);
        }
    }
    // What is in a button or an inline-block is laid out with it.
    let css = "* { box-sizing: border-box } .w { width: 200px; display: inline-block } \
               a, .d { display: flex; overflow: hidden; height: 30px }";
    for (open, close) in [
        ("<button class=w><a>", "</a></button>"),
        ("<div class=w><a>", "</a></div>"),
        ("<div class=w><div class=d>", "</div></div>"),
    ] {
        let item = |text: &str| {
            format!(
                "<html><body><p>x</p>{open}{text}<span>Seoul to Busan</span>{close}</body></html>"
            )
        };
        partial_view(&item("News"), &item("Seoul to Busan express train"), css);
        partial_view(&item("Seoul to Busan express train"), &item("News"), css);
    }
    // The rows of a grid with a height are as tall as what is in them and a
    // share of the rest.
    let css = "* { margin: 0 } a, .g { display: grid; height: 200px; width: 300px; \
               grid-template-columns: minmax(0, 1fr) } .t { overflow: hidden }";
    for (tag, rows) in [
        ("a", ""),
        ("div", ""),
        ("a", "grid-template-rows: auto 1fr"),
    ] {
        let item = |text: &str| {
            format!(
                r#"<html><body><{tag} class="g" style="{rows}"><img width="40" height="40"><div class="t"><h3>{text}</h3><p>x</p></div></{tag}></body></html>"#
            )
        };
        let long = "Seoul to Busan by the express train of this morning, and back again";
        partial_view(&item("Hi"), &item(long), css);
        partial_view(&item(long), &item("Hi"), css);
        assert!(partial_view(&item("Hi"), &item("Ho"), css).is_partial());
    }
    // Where nothing is left to share what is in a card changes only the card.
    let css = "* { margin: 0 } .g { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)) } \
               .t { overflow: hidden }";
    for (around, grid) in [
        ("", ""),
        ("display: grid; grid-template-columns: minmax(0, 1fr)", ""),
        ("", "min-height: 0"),
        ("", "min-height: 50px"),
        ("", "grid-template-rows: 90px 200px"),
        ("height: 400px", "height: 100%; grid-template-rows: 100%"),
        ("", "height: 300px; align-content: start"),
    ] {
        let item = |text: &str| {
            format!(
                r#"<html><body><div style="{around}"><div class="g" style="{grid}"><div class="t"><p>{text}</p></div><div class="t"><p>A</p><p>B</p><p>C</p><p>D</p></div></div></div></body></html>"#
            )
        };
        let two = "Seoul to Busan by the express train of this morning, and back again, and once more \
                   to Seoul before the evening comes";
        let outcome = partial_view(&item("One"), &item(two), css);
        assert!(outcome.is_partial(), "{around} | {grid}: {outcome:?}");
        partial_view(&item(two), &item("One"), css);
    }
    // One that says how many px it is wide holds it.
    let css = ".w { width: 160px } .t { overflow: hidden; white-space: nowrap }";
    for display in ["inline-block", "inline-flex", "inline-grid"] {
        let item = |text: &str| {
            format!(
                r#"<html><body><p>x</p><div class="w" style="display: {display}"><div class="t">{text}</div></div></body></html>"#
            )
        };
        let outcome = partial_view(&item("News"), &item("Seoul to Busan express train"), css);
        assert!(
            display != "inline-block" || outcome.is_partial(),
            "{display}: {outcome:?}"
        );
        partial_view(&item("Seoul to Busan express train"), &item("News"), css);
    }
    // So is what is in a tag that is as wide as what is in it.
    let css = "a { display: flex; overflow: hidden; height: 30px }";
    for display in ["table-cell", "list-item", "flow-root", "table-caption"] {
        for tag in ["span", "button"] {
            let item = |text: &str| {
                format!(
                    r#"<html><body><{tag} style="display: {display}"><a>{text}</a></{tag}></body></html>"#
                )
            };
            partial_view(&item("News"), &item("Seoul to Busan"), css);
            partial_view(&item("Seoul to Busan"), &item("News"), css);
        }
    }
    // Neither a `<br>` that comes nor one that shows changes how wide a link is.
    let css = "a { display: flex; overflow: hidden; height: 60px } .h br { display: none }";
    let link = |class: &str, text: &str| {
        format!(r#"<html><body><div><a class="{class}">{text}</a></div></body></html>"#)
    };
    for (before, after) in [
        (link("", "<b>Total</b>"), link("", "<b>Total</b><br>")),
        (
            link("h", "Total<br>Settings"),
            link("", "Total<br>Settings"),
        ),
        (link("", "Total"), link("", "Total<br>Settings")),
        (link("", "Total"), link("", "Total <b>1</b>")),
    ] {
        partial_view(&before, &after, css);
        partial_view(&after, &before, css);
    }
    // A grid item with a px width makes its column that wide, whatever is in
    // it (in a cell the legacy layout places the grid).
    let css = "td { width: 200px } .g { display: grid; grid-template-columns: 1fr 1fr; width: 200px } \
               .i { width: 130px } .c { overflow: hidden; height: 20px } \
               .x { width: 10px; height: 5px } .wide { width: 120px }";
    let grid = |class: &str| {
        format!(
            r#"<html><body><table><tr><td><div class="g"><div class="i"><div class="c"><div class="x {class}"></div></div></div>
               <div>next</div></div></td></tr></table></body></html>"#
        )
    };
    partial_view(&grid(""), &grid("wide"), css);
}

#[test]
fn a_boundary_under_a_legacy_ancestor_is_laid_out_by_the_legacy_paths() {
    // Inside a table cell taffy hands the subtree to the legacy paths:
    // laid out alone, the scroller must go the same way (the legacy flex
    // doesn't line up baselines).
    let css = ".s { display: flex; align-items: baseline; width: 100px; height: 40px; overflow: hidden } \
               .s div { width: 20px; height: 20px; padding-top: 9px } .s .wide { width: 40px; padding-top: 0 }";
    let page = |class: &str| {
        format!(
            r#"<html><body><table><tr><td><div class="s"><div class="{class}">a</div><div>b</div></div></td>
               <td>other</td></tr></table></body></html>"#
        )
    };
    assert!(partial_view(&page(""), &page("wide"), css).is_partial());
}

#[test]
fn many_scrollers_changed_at_once_each_lay_out_alone() {
    let css = ".s { width: 120px; height: 30px; overflow: hidden } .on { font-weight: bold }";
    let page = |class: &str| {
        let rows: String = (0..40)
            .map(|i| format!(r#"<div class="s"><p class="{class}">row {i}</p></div>"#))
            .collect();
        format!("<html><body>{rows}</body></html>")
    };
    let outcome = partial_view(&page(""), &page("on"), css);
    assert!(
        matches!(outcome, PartialOutcome::Partial { boundaries: 40, .. }),
        "{outcome:?}"
    );
}

#[test]
fn a_flex_item_is_no_boundary() {
    // A column flex shrinks the item's outer height after its content was
    // laid out against its own 200px.
    let css = ".col { display: flex; flex-direction: column; height: 100px } \
               .item { width: 100px; height: 200px; overflow: hidden } \
               .half { height: 50%; width: 30px } .wide { width: 60px }";
    let page = |class: &str| {
        format!(
            r#"<html><body><table><tr><td><div class="col"><div class="item"><div class="half {class}">x</div></div></div></td></tr></table>
               <div class="col"><div class="item"><div class="half {class}">y</div></div></div></body></html>"#
        )
    };
    assert!(!partial_view(&page(""), &page("wide"), css).is_partial());
}

#[test]
fn a_boundary_under_a_line_clamp_is_the_clamping_box() {
    // The clamp rewrites the text boxes of its block descendants (an
    // ellipsis) after they are laid out: a scroller inside it can't be laid
    // out alone.
    let css = ".clamp { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 1; \
               overflow: hidden; width: 150px } .s { width: 120px; height: 60px; overflow: hidden }";
    let page = |text: &str| {
        format!(
            r#"<html><body><div class="clamp"><div class="s"><p>{text}</p><p>second</p><p>third</p></div></div><p>below</p></body></html>"#
        )
    };
    // `partial_view` holds it to the whole build, ellipsis and all.
    partial_view(
        &page("one two three four five six seven"),
        &page("eight nine ten eleven twelve thirteen fourteen"),
        css,
    );
}

#[test]
fn a_legacy_grid_grows_its_item_after_laying_it_out() {
    // A grid with template areas is laid out by the legacy paths, which
    // grow an item to its row after laying it out at its content height:
    // a centred child stays at the top, as there.
    let css = ".g { display: grid; grid-template-columns: 120px 120px; grid-template-areas: \"a b\" } \
               .s { grid-area: a; overflow: hidden; display: flex; align-items: center } \
               .s div { width: 30px; height: 20px } .s .wide { width: 60px } \
               .tall { grid-area: b; height: 100px }";
    let page = |class: &str| {
        format!(
            r#"<html><body><div class="g"><div class="s"><div class="{class}">x</div></div>
               <div class="tall">t</div></div></body></html>"#
        )
    };
    partial_view(&page(""), &page("wide"), css);
}

#[test]
fn a_boundary_far_down_the_page_keeps_its_coordinates_in_bounds() {
    // A whole layout clamps every coordinate to ±MAX_LAYOUT_COORDINATE; a
    // boundary laid out alone and moved there could carry a child past it.
    let css = ".gap { height: 30000000px } .s { width: 100px; height: 100px; overflow: hidden } \
               .s div { position: relative; top: 10000000px; width: 30px } .s .wide { width: 60px }";
    let page = |class: &str| {
        format!(
            r#"<html><body><div class="gap"></div><div class="s"><div class="{class}">x</div></div></body></html>"#
        )
    };
    assert_eq!(
        partial_view(&page(""), &page("wide"), css),
        PartialOutcome::Whole("a boundary reaches toward the coordinate limit")
    );
}

#[test]
fn a_change_inside_a_hidden_subtree_keeps_the_layout() {
    // enwiki's titlebar contents button at 1280: hidden, its label's class
    // flips on scroll — no box anywhere changes.
    let css = ".hide { display: none } .quiet { padding: 4px; font-weight: bold }";
    let page = |class: &str| {
        format!(
            r#"<html><body><header><div class="hide"><label class="{class}">Contents</label></div><h1>Title</h1></header><p>text</p></body></html>"#
        )
    };
    let outcome = partial_view(&page(""), &page("quiet"), css);
    assert!(outcome.is_partial(), "{outcome:?}");
}

// ---- compat round 9 0b: why a change finds no boundary ------------------

/// Every box of `root` with its ancestors, depth first.
fn each_box_with_ancestors<'a>(
    root: &'a layout::LayoutBox,
    visit: &mut dyn FnMut(&'a layout::LayoutBox, &[&'a layout::LayoutBox]),
) {
    fn walk<'a>(
        b: &'a layout::LayoutBox,
        chain: &mut Vec<&'a layout::LayoutBox>,
        visit: &mut dyn FnMut(&'a layout::LayoutBox, &[&'a layout::LayoutBox]),
    ) {
        visit(b, chain);
        chain.push(b);
        for child in &b.children {
            walk(child, chain, visit);
        }
        chain.pop();
    }
    walk(root, &mut Vec::new(), visit);
}

#[test]
fn boundary_misses_are_empty_exactly_where_a_box_is_a_boundary() {
    let pages = [
        toc(""),
        r#"<html><body><div class="row"><nav><ul><li>one</li></ul><p>two</p></nav>
           <main><p>article <span>inline</span></p><table><tr><td>cell</td></tr></table>
           <div class="abs"><p>out</p></div><div class="fl">float</div></main></div></body></html>"#
            .to_string(),
    ];
    let sheets = [
        "",
        ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none }",
        ".row { display: flex } nav { width: 120px; height: 200px; flex: none }",
        // Only the flex can resize it.
        ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto }",
        ".row { display: flex } nav { overflow: auto; height: 200px }",
        ".row { display: grid; grid-template-columns: auto 1fr } nav { overflow: auto; height: 200px }",
        ".row { display: grid; grid-template-columns: 120px minmax(0, 1fr) } \
         nav { overflow: hidden auto; max-height: 200px } main { overflow: hidden }",
        ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
         li { position: fixed }",
        "main { overflow: hidden; min-width: max-content } nav { overflow: hidden }",
        "main { position: relative; overflow: hidden } .abs { position: absolute; overflow: auto } \
         .fl { float: left; overflow: hidden } p { overflow: hidden; width: 50% }",
        "body { overflow: hidden } main { overflow: auto; width: max-content } \
         nav { overflow: clip; height: 50% } p { overflow: scroll; min-height: min-content }",
        ".row { display: grid; grid-template-columns: 100px 100px; justify-items: center } \
         nav, main { overflow: hidden } td { overflow: hidden }",
    ];
    let mut boundaries = 0;
    for page in &pages {
        for css in sheets {
            let view = page_view(page, css);
            let nodes = layout::Nodes::of(view.styled.as_ref().unwrap(), |_| true);
            let mut grids = boundary::Grids::of(&nodes);
            let mut grids_too = boundary::Grids::of(&nodes);
            each_box_with_ancestors(&view.layout_root, &mut |b, ancestors| {
                let is = boundary::is_boundary(b, ancestors, &mut grids);
                let misses = boundary::boundary_misses(b, ancestors, &mut grids_too);
                boundaries += usize::from(is);
                assert_eq!(
                    is,
                    misses.is_empty(),
                    "{css}: {:?} misses {misses:?}",
                    b.styled_node().map(|n| &n.node_type)
                );
            });
        }
    }
    // Not vacuous: some boxes are boundaries, most are not.
    assert!(boundaries > 5, "{boundaries}");
}

#[test]
fn an_unbounded_change_names_what_each_ancestor_misses() {
    // No clip on the sidebar: one rule away from a boundary.
    let css = ".row { display: block } nav { width: 120px } \
               .on { font-weight: bold; padding-left: 12px }";
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on"), css);
    let found = style_changes(&before, &after).boundaries;
    let li = key_of_tag(&before.layout_root, "li").unwrap();
    let nav = key_of_tag(&before.layout_root, "nav").unwrap();
    assert!(found.unbounded.contains(&li), "{found:?}");
    let misses = &found.misses[&li];
    assert!(
        !misses.is_empty() && misses.len() <= MISSES_KEPT,
        "{misses:?}"
    );
    // Nearest first: the list, then the nav.
    let at_nav = misses.iter().find(|m| m.key == nav).expect("nav listed");
    assert_eq!(at_nav.why, ["overflow not clipped both ways"], "{misses:?}");
    // A bounded change lists none.
    let css = ".row { display: flex } nav { width: 120px; height: 200px; overflow: auto; flex: none } \
               .on { font-weight: bold; padding-left: 12px }";
    let before = page_view(&toc(""), css);
    let after = page_view(&toc("on"), css);
    let found = style_changes(&before, &after).boundaries;
    assert!(found.would_hold() && found.misses.is_empty(), "{found:?}");
}

// The layout cache (compat round 9 2단계 C1 — `layout::reuse`): a whole
// layout after a frame that could not lay out partly takes the boxes that
// hold no change from the last frame's view. Each step against a whole
// build.

/// The view of each page from the one before, with the cache on, checked
/// against a whole build; and how many boxes each step took.
fn reused_steps(pages: &[String], css_source: &str) -> Vec<(PartialOutcome, u64)> {
    layout::reuse::force(Some(true));
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            layout::reuse::force(None);
        }
    }
    let _off = Off;
    let sheet = css::parse(css_source).unwrap();
    let mut view = page_view(&pages[0], css_source);
    let mut steps = Vec::new();
    for page in &pages[1..] {
        let document = html::parse(page).unwrap();
        let Updated {
            view: next,
            layout: outcome,
            ..
        } = update_document_view(
            view,
            StyleKeep::No,
            &document,
            std::slice::from_ref(&sheet),
            400,
            300,
            None,
            &HashMap::new(),
            style::InteractionState::default(),
        )
        .unwrap();
        let taken = if outcome.is_partial() {
            0
        } else {
            layout::reuse::last_taken().0
        };
        let whole = page_view(page, css_source);
        assert_same_views(&next, &whole, &format!("{page} ({outcome:?})"));
        steps.push((outcome, taken));
        view = next;
    }
    steps
}

const REUSE_CSS: &str = "body { margin: 8px } section { margin: 12px 0; padding: 4px } \
     .tall { padding-top: 30px } .wide { margin-left: 20px } .hide { display: none } \
     .rel { position: relative; top: 5px; left: 3px } .pin { position: absolute; top: 2px; right: 4px } \
     .fix { position: fixed; bottom: 0; left: 0 } .flt { float: left; width: 50px; height: 20px } \
     .clr { clear: both } .row { display: flex } .row > div { flex: 1 1 auto } \
     .pct { height: 50% } .clamp { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 1; overflow: hidden } \
     .mt { margin-top: 30px } .big { font-size: 24px } .box60 { height: 60px } .short .box60 { height: 30px }";

/// A page of sections with no boundary anywhere: `heads[i]` goes on
/// section `i`'s first paragraph, `outer[i]` on the section itself (its
/// values reach what is under it), `cell` on the first flex item's text
/// (the item beside it takes another width).
fn sections_with(heads: &[&str], outer: &[&str], cell: &str) -> String {
    // A fixed child of the body: the body is a taffy leaf (as on daum,
    // korea-kr and yna), laid out by the legacy block flow.
    let mut body = String::from("<html><body><i class=\"fix\">top</i>");
    let row = format!(
        "<div class=\"row\"><div><p class=\"{cell}\">a</p></div><div><p>b b b b b</p><p>c</p></div></div>"
    );
    let inner = [
        "<p>plain text that wraps around a few times in a narrow box</p><p>second</p>",
        "<div><p>nested <b>bold</b></p><div class=\"rel\"><p>moved</p></div></div>",
        "<div class=\"flt\">f</div><p>beside a float</p><p class=\"clr\">cleared</p>",
        row.as_str(),
        "<div style=\"position: relative\"><p>with a pin</p><i class=\"pin\">x</i></div>",
        "<div class=\"clamp\"><p>one line</p><p>two lines</p></div>",
        "<div class=\"box60\"><div class=\"pct\"><p>half</p></div></div>",
        "<p>last <i class=\"fix\">fixed</i></p>",
    ];
    for (i, html) in inner.iter().enumerate() {
        let head = heads.get(i).copied().unwrap_or("");
        let class = outer.get(i).copied().unwrap_or("");
        body.push_str(&format!(
            "<section id=\"s{i}\" class=\"{class}\"><p class=\"{head}\">head {i}</p>{html}</section>"
        ));
    }
    body.push_str("</body></html>");
    body
}

fn sections(heads: &[&str]) -> String {
    sections_with(heads, &[], "")
}

#[test]
fn a_whole_layout_takes_the_unchanged_sections_from_the_last_frame() {
    let pages = [
        sections(&[]),
        sections(&["tall"]),
        sections(&["tall", "", "", "", "", "", "", "big"]),
    ];
    let steps = reused_steps(&pages, REUSE_CSS);
    for (outcome, taken) in &steps {
        assert!(!outcome.is_partial(), "{steps:?}");
        assert!(*taken >= 5, "{steps:?}");
    }
}

/// A link, button or label with a new look: the blocks in it, on a line, have
/// that look too.
#[test]
fn a_block_in_a_changed_inline_takes_nothing_from_the_last_frame() {
    let css = "p { margin: 0 } .flex { display: flex } .grid { display: grid } \
               .ib { display: inline-block } .big { font-size: 22px } .red { color: red; padding: 4px }";
    let text = "Meet us on the 12th floor of the Finance Center, and call ahead if you are late";
    for look in ["big", "red"] {
        for tag in ["a", "button", "label", "span"] {
            for display in ["flex", "grid"] {
                let page = |look: &str| {
                    format!(
                        "<body><{tag} class=\"{display} {look}\"><div><p>{text}</p></div></{tag}></body>"
                    )
                };
                reused_steps(&[page(""), page(look), page("")], css);
            }
        }
        // (A row and a group of rows have no box of their own.)
        for (row, group) in [(look, ""), ("", look)] {
            let page = |row: &str, group: &str| {
                format!(
                    "<body><table style=\"width: 300px\"><tbody class=\"{group}\"><tr class=\"{row}\">\
                     <td><div><p>{text}</p></div></td></tr></tbody></table></body>"
                )
            };
            reused_steps(&[page("", ""), page(row, group), page("", "")], css);
        }
        let page = |look: &str| {
            format!(
                "<body><div><a class=\"{look}\"><span class=ib><div><p>{text}</p></div></span></a></div></body>"
            )
        };
        reused_steps(&[page(""), page(look), page("")], css);
    }
}

/// An absolute box that is laid out again in its containing block, after the
/// walk of what changed: what is in it has the new text and the new styles.
#[test]
fn an_absolute_box_laid_out_twice_takes_nothing_from_the_last_frame() {
    let css = ".row { position: relative; display: flex; height: 200px } .big { font-size: 24px } \
               .in { width: 260px } .c { display: flex; flex-direction: column; align-items: center } \
               .modal { position: fixed; top: 10px; bottom: 10px; left: 10px; width: 280px }";
    let between = |class: &str, text: &str, more: &str| {
        format!(
            "<body><div class=\"row {class}\"><div><div style=\"position: absolute; left: 0; right: 0\">\
             <div class=in><p>{text}</p></div></div></div>{more}</div></body>"
        )
    };
    let right = |text: &str, more: &str| {
        format!(
            "<body><div class=c><div><div><div style=\"position: absolute; right: 0\">\
             <p>Signed in as somebody.with.a.long.name@example.com today</p>\
             <div class=in><p>{text}</p></div></div></div><p style=\"width: 100%\">Words</p>\
             <img width=100 height=20></div>{more}</div></body>"
        )
    };
    let modal = |text: &str, more: &str| {
        format!(
            "<body><p>Page</p><div class=modal><div class=in><p>{text}</p></div></div>{more}</body>"
        )
    };
    let more = "<p>added</p>";
    for pages in [
        [between("", "Old", ""), between("", "New text", more)],
        [between("", "Old", ""), between("big", "Old", "")],
        [right("Old", ""), right("New text", more)],
        [modal("Old", ""), modal("New text", more)],
    ] {
        reused_steps(&pages, css);
    }
}

#[test]
fn random_frames_with_the_layout_cache_stay_the_whole_builds() {
    // A fixed pseudo-random walk (no rand crate): each step moves one or
    // two classes on the sections, their first paragraphs or the flex
    // item's text.
    let heads = [
        "", "tall", "wide", "hide", "rel", "mt", "big", "clr", "pct", "pin",
    ];
    let outers = ["", "big", "wide", "short", "tall", "rel", "hide"];
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let (mut head, mut outer, mut cell) = (vec![""; 8], vec![""; 8], "");
    let mut pages = vec![sections_with(&head, &outer, cell)];
    for _ in 0..60 {
        for _ in 0..=(next() % 2) {
            let at = (next() % 8) as usize;
            match next() % 3 {
                0 => head[at] = heads[(next() % heads.len() as u64) as usize],
                1 => outer[at] = outers[(next() % outers.len() as u64) as usize],
                _ => cell = ["", "big", "tall"][(next() % 3) as usize],
            }
        }
        pages.push(sections_with(&head, &outer, cell));
    }
    let steps = reused_steps(&pages, REUSE_CSS);
    let taken: u64 = steps.iter().map(|(_, t)| t).sum();
    assert!(taken > 60, "{steps:?}");
}

#[test]
fn random_frames_with_floats_between_the_sections_stay_the_whole_builds() {
    // Floats that leave their section: the boxes after it stand beside them
    // or not, by what the steps before them do to their heights. The cache
    // may take a box only where no float has a say, and has to put the
    // floats it left back.
    let heads = ["", "tall", "wide", "hide", "mt", "big", "clr", "up"];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let page = |heads: &[&str]| {
        let inner = [
            "<div class=\"flt\">f</div>",
            "<p>text <b class=\"ib\"></b> <b class=\"ib\"></b> beside it</p>",
            "<div class=\"own\"><p>a box of its own</p></div>",
            "<ul><li class=\"flt\">1</li><li class=\"flt\">2</li></ul>",
            "<p>more</p><div class=\"flr\">r</div>",
            "<p class=\"clr\">below</p>",
            "<p>plain</p><p>text</p>",
            "<div><div class=\"flr\">deep</div></div><p>x <span><i class=\"flt\">in</i></span> y</p>",
        ];
        let mut body = String::from("<html><body><i class=\"fix\">top</i>");
        for (i, html) in inner.iter().chain(inner.iter()).enumerate() {
            let head = heads[i];
            body.push_str(&format!(
                "<section id=\"s{i}\"><h2 class=\"{head}\">h</h2>{html}</section>"
            ));
        }
        body.push_str("</body></html>");
        body
    };
    let css = format!(
        "{REUSE_CSS} section {{ padding: 0 }} .flt, .flr {{ width: 60px; height: 70px }} \
         .flr {{ float: right }} .own {{ overflow: hidden }} .up {{ margin-top: -40px }} \
         .ib {{ display: inline-block; width: 90px; height: 12px }}"
    );
    let mut head = vec![""; 16];
    let mut pages = vec![page(&head)];
    for _ in 0..80 {
        let at = (next() % 16) as usize;
        head[at] = heads[(next() % heads.len() as u64) as usize];
        pages.push(page(&head));
    }
    let steps = reused_steps(&pages, &css);
    let taken: u64 = steps.iter().map(|(_, t)| t).sum();
    assert!(taken > 80, "{steps:?}");
}

#[test]
fn the_layout_cache_turned_off_keeps_no_records() {
    layout::reuse::force(Some(false));
    let view = page_view(&sections(&[]), REUSE_CSS);
    layout::reuse::force(None);
    assert!(view.layout_records.is_empty());
}

#[test]
fn an_inline_blocks_changed_values_reach_the_blocks_inside_it() {
    // Codex review on PR #45: the change walk stops at the inline-block;
    // its paragraphs (the same nodes) take its new font size.
    let page = |class: &str| {
        format!(
            "<html><body><i class=\"fix\">top</i><span>text <div class=\"ib {class}\"><p>one</p><p>two</p></div> more</span></body></html>"
        )
    };
    let css = format!("{REUSE_CSS} .ib {{ display: inline-block; width: 200px }}");
    reused_steps(&[page(""), page("big"), page("")], &css);
}

#[test]
fn a_box_once_past_the_coordinate_limit_is_laid_out_again() {
    // Codex review on PR #45: past the limit its children were clamped
    // onto one coordinate; moved back, they must come apart again.
    let page = |class: &str| {
        format!(
            "<html><body><i class=\"fix\">top</i><div class=\"{class}\"></div><div class=\"{class}\"></div>\
             <section><p>one</p><p>two</p><p>three</p></section></body></html>"
        )
    };
    let css = format!("{REUSE_CSS} .huge {{ height: 33554431px }}");
    reused_steps(&[page("huge"), page(""), page("huge"), page("")], &css);
}

#[test]
fn boxes_moved_frame_after_frame_stay_the_whole_build() {
    // r9-11: a box taken and moved every frame rounds its coordinates once
    // more each time, so one moved `MAX_MOVES` times is laid out again. A
    // spacer above the sections takes another height every frame for 30
    // frames, far down the page: each frame matches a whole build, and
    // boxes are still taken late in the run.
    let page = |step: usize| {
        let spacer = format!(
            "height: {:.3}px",
            7.3 + (step * 7919 % 31) as f32 * 1234.567
        );
        format!(
            "<html><body><i class=\"fix\">top</i><div style=\"height: 99000.3px\"></div><div style=\"{spacer}\"></div>\
             <section><p>one</p><p>two</p></section><section><p>three</p><div class=\"rel\"><p>four</p></div></section></body></html>"
        )
    };
    let pages: Vec<String> = (0..31).map(page).collect();
    let steps = reused_steps(&pages, REUSE_CSS);
    let late: u64 = steps[20..].iter().map(|(_, t)| t).sum();
    assert!(late > 0, "{steps:?}");
}

#[test]
fn boxes_moved_exactly_frame_after_frame_are_taken_every_frame() {
    // r9-12: every move used to count, so a page-sized box moved every
    // frame (yna's, as its top bar comes and goes) was laid out again
    // every fourth frame. A spacer taking whole pixels moves the sections
    // exactly: each frame takes them.
    let page = |step: usize| {
        format!(
            "<html><body><i class=\"fix\">top</i><div style=\"height: {}px\"></div>\
             <section><p>one</p><p>two</p></section><section><p>three</p></section></body></html>",
            40 + (step * 7) % 50
        )
    };
    let pages: Vec<String> = (0..12).map(page).collect();
    let steps = reused_steps(&pages, REUSE_CSS);
    assert!(steps.iter().all(|(_, taken)| *taken >= 2), "{steps:?}");
}

#[test]
fn a_floated_picture_in_a_link_is_a_link_target() {
    // The link's own box is empty: it doesn't grow to hold the float.
    let document = html::parse(
        r#"<html><body><div><a href="/x"><span class="pic"></span></a></div></body></html>"#,
    )
    .unwrap();
    let sheet = crate::css::parse(".pic { float: left; width: 60px; height: 40px; }").unwrap();
    let styled = style::style_tree(&document, document.roots()[0], &[sheet]);
    let layout_root = layout::layout_tree(&styled, 400.0);
    let links = collect_link_targets(&layout_root, None, false, render::Affine::IDENTITY);
    let picture = links
        .iter()
        .find(|link| link.rect.width == 60.0 && link.rect.height == 40.0)
        .expect("the float is a target");
    assert_eq!(picture.href, "/x");
    assert!(!picture.underline);
}

#[test]
fn an_absolute_box_laid_out_for_its_containing_block_follows_it() {
    // `#abs` is wider than its parent's 60px: sized for the float around it,
    // which the page then changes. The cache took the parent, and the box
    // as wide as it was (Claude review on PR #66).
    let page = |width: u32| {
        format!(
            "<html><body><div style=\"float:left;position:relative\">\
             <div style=\"width:{width}px;height:10px\"></div><div style=\"width:60px\"><div>\
             <div id=abs style=\"position:absolute;left:0\"><b class=w></b><b class=w></b></div>\
             </div></div></div></body></html>"
        )
    };
    let css = "body{margin:0} .w{display:inline-block;width:150px;height:20px}";
    let sheet = css::parse(css).unwrap();
    fn abs(b: &layout::LayoutBox) -> Option<layout::Rect> {
        let hit = b.styled_node().is_some_and(|n| {
            matches!(&n.node_type, NodeType::Element(e)
                if e.attributes.get("id").is_some_and(|v| v == "abs"))
        });
        if hit {
            return Some(b.dimensions.content);
        }
        b.children.iter().find_map(abs)
    }
    for (from, to) in [(400, 200), (200, 400), (400, 180)] {
        layout::reuse::force(Some(true));
        let old = page_view(&page(from), css);
        let document = html::parse(&page(to)).unwrap();
        let Updated { view, .. } = update_document_view(
            old,
            StyleKeep::No,
            &document,
            std::slice::from_ref(&sheet),
            400,
            300,
            None,
            &HashMap::new(),
            style::InteractionState::default(),
        )
        .unwrap();
        layout::reuse::force(None);
        let whole = page_view(&page(to), css);
        assert_eq!(
            abs(&view.layout_root),
            abs(&whole.layout_root),
            "{from} to {to}"
        );
    }
}

#[test]
fn the_line_of_a_link_is_painted_with_its_text() {
    let painted = |css: &str| {
        let css = format!(
            "body {{ margin: 0 }} a {{ font-size: 20px }} {css}
             .over {{ position: fixed; inset: 0; background: red }}"
        );
        let html = "<body><p><a href=/a>link</a></p><div class=over></div></body>";
        let view = page_view(html, &css);
        let mut solid = Vec::new();
        render::walk_commands(&view.commands, &mut |command| {
            if let DisplayCommand::SolidRect(color, rect) = command {
                solid.push((*color, rect.height));
            }
        });
        solid
    };
    let is_line = |(color, height): &(css::Color, f32)| color.b > 200 && *height == 1.0;
    // What is over the link is over its line too.
    let all = painted("");
    assert!(
        all.len() == 2 && is_line(&all[0]) && !is_line(&all[1]),
        "{all:?}"
    );
    assert_eq!(painted("a { opacity: 0.5 }")[0].0.a, 127);
    assert!(
        !painted("p { opacity: 0 }")
            .iter()
            .any(|c| is_line(c) && c.0.a > 0)
    );
    assert!(!painted("a { text-decoration: none }").iter().any(is_line));
}

#[test]
fn a_fixed_box_out_of_sight_scrolls_nothing_into_view() {
    let html = |around: &str| {
        format!(
            "<html><body><div class=p>x</div><div style='{around}'>\
             <div class=f><p>menu</p><b>in it</b></div></div></body></html>"
        )
    };
    let css = "body { margin: 0 } .p { height: 50px }
        .f { position: fixed; top: 900px; height: 100px; width: 50px; background: red;
             visibility: VIS }";
    for visibility in ["visible", "hidden"] {
        let css = css.replace("VIS", visibility);
        assert_eq!(page_view(&html(""), &css).document_height, 50.0);
        // (A box that holds it scrolls with the page.)
        let held = page_view(&html("transform: translateX(0)"), &css);
        assert_eq!(held.document_height, 1050.0);
    }
}

#[test]
fn a_heading_cell_sticks_all_the_way_down_its_table() {
    let html = "<table><thead><tr><th>a</th></tr></thead>\
        <tbody><tr><td><div class=tall>x</div></td></tr></tbody></table><div class=tall>y</div>";
    for sticky in ["th", "tr", "thead"] {
        let css = format!(
            "body {{ margin: 0 }} table {{ border-spacing: 0 }} th {{ height: 20px; padding: 0 }}
             td {{ padding: 0 }} .tall {{ height: 1000px }} tbody tr {{ position: static !important }}
             {sticky} {{ position: sticky; top: 0 }}"
        );
        let view = page_view(&format!("<html><body>{html}</body></html>"), &css);
        let (node, _) = view.scrolls.pins().next().expect("it sticks");
        for (page_y, shift) in [(0.0, 0.0), (500.0, 500.0), (1500.0, 1000.0)] {
            let state = ScrollState::default().with_page(page_y, Some((400.0, 300.0)));
            let (_, moved) = state.box_shift(&view.scrolls, node);
            assert_eq!(moved, -shift, "{sticky} at {page_y}");
        }
    }
}
