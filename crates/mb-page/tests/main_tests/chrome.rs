use super::*;

#[test]
fn computes_document_height_from_commands() {
    let commands = vec![
        render::DisplayCommand::SolidRect(
            css::Color::BLACK,
            layout::Rect {
                x: 0.0,
                y: 10.0,
                width: 20.0,
                height: 30.0,
            },
        ),
        render::DisplayCommand::Text(render::TextCommand {
            text: "hello".into(),
            x: 0.0,
            y: 60.0,
            color: css::Color::BLACK,
            font_size: 8.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
            line_height: None,
        }),
    ];

    assert_eq!(document_height(&commands), 68.0);
}

#[test]
fn page_step_uses_visible_height() {
    let expected = 400.0 - CHROME_HEIGHT - 24.0;
    assert_eq!(page_step(400), expected);
    assert_eq!(page_step(40), 24.0);
}

#[test]
fn collects_link_targets_from_layout_tree() {
    let document = html::parse(r#"<a href="/next"><span>Hello</span></a>"#).unwrap();
    let node = document.roots()[0];
    let styled = style::style_tree(&document, node, &[]);
    let layout_tree = layout::layout_tree(&styled, 300.0);
    let links = collect_link_targets(&layout_tree, None, false, render::Affine::IDENTITY);

    assert_eq!(links.len(), 2);
    assert_eq!(links[0].href, "/next");
    assert_eq!(links[1].href, "/next");
    assert!(!links[0].underline);
    assert!(links[1].underline);
}

#[test]
fn text_decoration_none_suppresses_link_underline() {
    let document = html::parse(r#"<a href="/next" class="tile">Hello</a>"#).unwrap();
    let node = document.roots()[0];
    let stylesheet = css::parse(".tile { text-decoration: none; }").unwrap();
    let styled = style::style_tree(&document, node, &[stylesheet]);
    let layout_tree = layout::layout_tree(&styled, 300.0);
    let links = collect_link_targets(&layout_tree, None, false, render::Affine::IDENTITY);

    // Both the <a> target and the inherited text target keep their click rects, but the
    // text-decoration declaration on the <a> suppresses the underline that would normally
    // appear on the descendant text node.
    assert!(!links.is_empty());
    assert!(
        links.iter().all(|link| !link.underline),
        "no underline should be emitted when text-decoration is none"
    );
}

#[test]
fn hit_testing_checks_rect_bounds() {
    assert!(point_in_rect(
        10.0,
        20.0,
        layout::Rect {
            x: 5.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
        },
    ));
    assert!(!point_in_rect(
        30.1,
        20.0,
        layout::Rect {
            x: 5.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
        },
    ));
}

#[test]
fn address_bar_rect_matches_chrome_layout() {
    let rect = address_bar_rect(800.0);
    assert_eq!(rect.x, ADDRESS_BOX_X);
    assert_eq!(rect.y, ADDRESS_BOX_Y);
    assert_eq!(rect.height, ADDRESS_BOX_HEIGHT);
    // Address bar reserves space for the menu button on the right edge.
    let expected_width =
        800.0 - ADDRESS_BOX_X - (MENU_BUTTON_RIGHT_PAD + MENU_BUTTON_WIDTH + MENU_BUTTON_GAP);
    assert_eq!(rect.width, expected_width);
}

#[test]
fn collects_image_commands_from_layout_tree() {
    let document = html::parse(r#"<img src="/pixel.png" width="12" height="8" />"#).unwrap();
    let node = document.roots()[0];
    let styled = style::style_tree(&document, node, &[]);
    let layout_tree = layout::layout_tree(&styled, 300.0);
    let mut images = HashMap::new();
    images.insert(
        "http://example.com/pixel.png".into(),
        resource::LoadedImage {
            natural: None,
            url: net::Url::parse("http://example.com/pixel.png").unwrap(),
            width: 1,
            height: 1,
            pixels: resource::Pixels::opaque(1, &[0xFF0000]).unwrap(),
            access: Default::default(),
        },
    );

    let base = net::Url::parse("http://example.com/index.html").unwrap();
    let mut commands = render::build_display_list(
        &layout_tree,
        &render::PaintContext {
            base_url: Some(&base),
            images: &images,
            viewport: Default::default(),
        },
    );
    commands.retain(|command| matches!(command, render::DisplayCommand::Image(_)));

    assert_eq!(
        commands,
        vec![render::DisplayCommand::Image(render::ImageCommand {
            x: 0.0,
            y: 0.0,
            width: 12.0,
            height: 8.0,
            pixels: resource::Pixels::opaque(1, &[0xFF0000]).unwrap(),
            source_x: 0.0,
            source_y: 0.0,
            tile: None,
            tint: None,
            repeat: false,
            opacity: 1.0,
        })]
    );
}

#[test]
fn error_document_escapes_html() {
    let (html, _) = error_document("load failed", "<bad>", "http://a.com?q=<x>");
    assert!(html.contains("&lt;bad&gt;"));
    assert!(html.contains("&lt;x&gt;"));
}

#[test]
fn network_error_messages_are_human_readable() {
    assert_eq!(
        describe_network_error(&net::NetworkError::MissingLocationHeader),
        "redirect missing location"
    );
    assert_eq!(
        describe_network_error(&net::NetworkError::UnexpectedContentType(
            "application/pdf".into()
        )),
        "unsupported content type application/pdf"
    );
}

#[test]
fn text_document_escapes_plain_text() {
    let (html, _) = text_document("a < b", "http://example.com/file.txt");
    assert!(html.contains("a &lt; b"));
    assert!(html.contains("text document"));
}

#[test]
fn link_decoration_underlines_text_targets_and_highlights_hover() {
    let links = vec![
        LinkTarget {
            href: "/a".into(),
            rect: layout::Rect {
                x: 10.0,
                y: 20.0,
                width: 30.0,
                height: 12.0,
            },
            underline: false,
            clip: None,
            node: None,
        },
        LinkTarget {
            href: "/a".into(),
            rect: layout::Rect {
                x: 12.0,
                y: 20.0,
                width: 28.0,
                height: 12.0,
            },
            underline: true,
            clip: None,
            node: None,
        },
    ];

    let commands = link_decoration_commands(&links, Some("/a"));
    assert_eq!(
        commands,
        vec![render::DisplayCommand::SolidRect(
            css::Color {
                r: 180,
                g: 60,
                b: 140,
                a: 255,
            },
            layout::Rect {
                x: 12.0,
                y: 31.0,
                width: 28.0,
                height: 1.0,
            },
        )]
    );
}

#[test]
fn history_navigation_restores_previous_entries() {
    let mut browser = BrowserState::new(
        "http://first.test".into(),
        "<div>first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        net::Url::parse("http://first.test").ok(),
        "loaded",
    );

    browser.commit_navigation(HistoryEntry {
        address_input: "http://second.test/".into(),
        document_html: "<div>second</div>".into(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: mb_page::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: net::Url::parse("http://second.test").ok(),
        status_text: "loaded".into(),
        status_color: mb_page::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });

    browser.go_back();
    assert_eq!(browser.address_input, "http://first.test/");
    assert_eq!(browser.document_html, "<div>first</div>");

    browser.go_forward();
    assert_eq!(browser.address_input, "http://second.test/");
    assert_eq!(browser.document_html, "<div>second</div>");
}

#[test]
fn back_button_hover_requires_history() {
    let mut browser = BrowserState::new(
        "http://first.test".into(),
        "<div>first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );

    let hover = browser.hovered_chrome_action(
        &input::WindowInput {
            mouse_position: Some((BACK_BUTTON_X + 2.0, NAV_BUTTON_Y + 2.0)),
            ..input::WindowInput::default()
        },
        800,
    );
    assert_eq!(hover, None);

    browser.back_stack.push(browser.snapshot());
    let hover = browser.hovered_chrome_action(
        &input::WindowInput {
            mouse_position: Some((back_button_rect().x + 2.0, back_button_rect().y + 2.0)),
            ..input::WindowInput::default()
        },
        800,
    );
    assert_eq!(hover, Some(ChromeAction::Back));
}

#[test]
fn hovered_dom_path_picks_deepest_layout_box_under_mouse() {
    // Build a tiny tree where only one nested element exists; the hit-test should walk
    // down to it. <div id="root"><span class="leaf">x</span></div>
    let html_source = r#"<div id="root"><span class="leaf">hi</span></div>"#;
    let css_source = r#"
            #root { width: 100px; height: 80px; }
            .leaf { width: 40px; height: 20px; }
        "#;
    let document = html::parse(html_source).unwrap();
    let node = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, node, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 800.0);

    // Mouse coordinates: window-space pointer over the leaf, accounting for the
    // chrome strip we subtract inside compute_hovered_dom_path.
    let leaf_window_y = CHROME_HEIGHT + 5.0;
    let path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((10.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );

    // Layout root is #root, its first child is the .leaf span ([0]), and the span's
    // text "hi" is laid out as the next inline child ([0, 0]). The hit-test descends
    // to the deepest containing box, so the text node wins.
    assert_eq!(path, Some(vec![0, 0]));
}

#[test]
fn hovered_dom_path_accounts_for_transform_translate() {
    // The leaf is shifted right by 50px via `transform: translate`. A pointer
    // at the leaf's *original* logical x should now MISS, while a pointer at
    // the post-translate screen x should HIT the leaf.
    let html_source = r#"<div id="root"><span class="leaf">hi</span></div>"#;
    let css_source = r#"
            #root { width: 200px; height: 80px; }
            .leaf { width: 40px; height: 20px; transform: translate(50px, 0); }
        "#;
    let document = html::parse(html_source).unwrap();
    let node = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, node, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 800.0);

    // Logical x = 10 (inside leaf's untransformed box) but cursor is in
    // *screen* space — after the leaf is translated by 50, screen x=10
    // no longer overlaps the leaf, only the root.
    let leaf_window_y = CHROME_HEIGHT + 5.0;
    let logical_path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((10.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );
    // Root still covers the area around (10, 5); leaf does not. The
    // hit-test should pick the root, not the now-shifted leaf.
    assert_eq!(logical_path, Some(vec![]));

    // Cursor at screen x=60 lands on the post-translate leaf box.
    let translated_path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((60.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );
    assert_eq!(translated_path, Some(vec![0, 0]));
}

#[test]
fn hovered_dom_path_accounts_for_transform_scale() {
    // The leaf is scaled 2x around its centre. Its logical box is
    // 40x20 at (0, 0) inside the root's content area; after the scale
    // its visible box becomes 80x40 centered on (20, 10), so screen
    // x ∈ [-20, 60] and y ∈ [-10, 30] all hit it. (Only the part
    // overlapping the root will get hovered, since the deepest hit
    // wins.)
    let html_source = r#"<div id="root"><span class="leaf">hi</span></div>"#;
    let css_source = r#"
            #root { width: 200px; height: 80px; }
            .leaf { width: 40px; height: 20px; transform: scale(2); }
        "#;
    let document = html::parse(html_source).unwrap();
    let node = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, node, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 800.0);

    // Cursor at screen x=55: outside the leaf's *logical* 40-wide box,
    // but well inside the post-scale 80-wide visible box. Hit-test
    // should walk into the leaf (path [0]). The inner text glyph "hi"
    // does not extend to logical x=37.5, so we stop at the leaf and
    // not its text child.
    let leaf_window_y = CHROME_HEIGHT + 5.0;
    let path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((55.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );
    assert_eq!(path, Some(vec![0]));

    // Sanity: with no transform, screen x=55 lies *outside* the
    // unscaled 40-wide leaf, so hit-test returns the root path. This
    // confirms the leaf hit above is genuinely caused by the scale.
    let no_transform_html = r#"<div id="root"><span class="leaf">hi</span></div>"#;
    let no_transform_css = r#"
            #root { width: 200px; height: 80px; }
            .leaf { width: 40px; height: 20px; }
        "#;
    let plain_document = html::parse(no_transform_html).unwrap();
    let plain_node = plain_document.roots()[0];
    let plain_sheet = css::parse(no_transform_css).unwrap();
    let plain_styled = style::style_tree(&plain_document, plain_node, &[plain_sheet]);
    let plain_layout = layout::layout_tree(&plain_styled, 800.0);
    let plain_path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((55.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &plain_layout,
        0.0,
    );
    assert_eq!(plain_path, Some(vec![]));
}

#[test]
fn hovered_dom_path_accounts_for_transform_rotate() {
    // Rotate a 20×20 square leaf 45° around its centre (10, 10). The
    // rotated diamond extends beyond the leaf's logical x range (out
    // to ~24) along the screen axis, so a cursor parked at screen
    // (23, 10) must hit the leaf even though the same cursor would
    // miss the unrotated 20×20 box.
    // Use a div with no text child so the deepest hit is unambiguously
    // the leaf — adding text would introduce an inline-flow child whose
    // own box also picks up the inherited rotation transform, and it is
    // separately interesting to track its post-transform extent.
    let html_source = r#"<div id="root"><div class="leaf"></div></div>"#;
    let css_source = r#"
            #root { width: 200px; height: 80px; }
            .leaf { width: 20px; height: 20px; transform: rotate(45deg); }
        "#;
    let document = html::parse(html_source).unwrap();
    let node = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, node, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 800.0);

    let leaf_window_y = CHROME_HEIGHT + 10.0;
    let path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((23.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );
    assert_eq!(path, Some(vec![0]));

    // Sanity: with no rotation, the same cursor lands outside the leaf
    // and the deepest hit is the root.
    let plain_html = r#"<div id="root"><div class="leaf"></div></div>"#;
    let plain_css = r#"
            #root { width: 200px; height: 80px; }
            .leaf { width: 20px; height: 20px; }
        "#;
    let plain_document = html::parse(plain_html).unwrap();
    let plain_node = plain_document.roots()[0];
    let plain_sheet = css::parse(plain_css).unwrap();
    let plain_styled = style::style_tree(&plain_document, plain_node, &[plain_sheet]);
    let plain_layout = layout::layout_tree(&plain_styled, 800.0);
    let plain_path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((23.0, leaf_window_y)),
            ..input::WindowInput::default()
        },
        &plain_layout,
        0.0,
    );
    assert_eq!(plain_path, Some(vec![]));
}

#[test]
fn hovered_dom_path_returns_none_when_pointer_is_in_chrome() {
    let html_source = r#"<div id="root"><span class="leaf">hi</span></div>"#;
    let document = html::parse(html_source).unwrap();
    let node = document.roots()[0];
    let styled = style::style_tree(&document, node, &[]);
    let layout = layout::layout_tree(&styled, 800.0);

    // Pointer parked above the chrome cutoff — there is no page element to hover.
    let path = compute_hovered_dom_path(
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
            ..input::WindowInput::default()
        },
        &layout,
        0.0,
    );
    assert_eq!(path, None);
}

#[test]
fn refresh_button_is_hover_able_without_current_url() {
    let browser = BrowserState::new(
        String::new(),
        String::new(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    let refresh_rect = refresh_button_rect();
    let hover = browser.hovered_chrome_action(
        &input::WindowInput {
            mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
            ..input::WindowInput::default()
        },
        800,
    );
    assert_eq!(hover, Some(ChromeAction::Refresh));
}

#[test]
fn refresh_without_current_url_sets_status_and_does_not_fetch() {
    // On the NTP there is no document to reload — the click should land cleanly with
    // a status hint rather than triggering an empty-URL network fetch.
    let mut browser = BrowserState::new(
        String::new(),
        "<div>ntp</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    let original_html = browser.document_html.clone();
    let refresh_rect = refresh_button_rect();

    browser.apply_input(
        &input::WindowInput {
            mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    assert_eq!(browser.status_text, "nothing to refresh");
    assert_eq!(browser.document_html, original_html);
}

#[test]
fn menu_button_hover_is_independent_of_history() {
    let browser = BrowserState::new(
        "http://first.test".into(),
        "<div>first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );

    let menu_rect = menu_button_rect(800.0);
    let hover = browser.hovered_chrome_action(
        &input::WindowInput {
            mouse_position: Some((menu_rect.x + 2.0, menu_rect.y + 2.0)),
            ..input::WindowInput::default()
        },
        800,
    );
    assert_eq!(hover, Some(ChromeAction::Menu));
}

#[test]
fn clicking_menu_button_sets_status_and_does_not_navigate() {
    let mut browser = BrowserState::new(
        "http://first.test".into(),
        "<div>first</div>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "loaded",
    );
    let original_html = browser.document_html.clone();
    let menu_rect = menu_button_rect(800.0);

    browser.apply_input(
        &input::WindowInput {
            mouse_position: Some((menu_rect.x + 2.0, menu_rect.y + 2.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        },
        800,
        600,
    );

    // Menu click registers as a chrome action: status flips to the stub label and the
    // current document is left untouched (no fall-through to page link handling).
    assert_eq!(browser.status_text, "menu (todo)");
    assert_eq!(browser.document_html, original_html);
}
