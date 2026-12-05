#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mb_runtime::{
        chrome::{
            ADDRESS_BOX_HEIGHT, ADDRESS_BOX_X, ADDRESS_BOX_Y, BACK_BUTTON_X, CHROME_HEIGHT,
            ChromeAction, MENU_BUTTON_GAP, MENU_BUTTON_RIGHT_PAD, MENU_BUTTON_WIDTH, NAV_BUTTON_Y,
            address_bar_rect, back_button_rect, menu_button_rect, refresh_button_rect,
        },
        css, html, input, layout,
        navigation::{describe_network_error, error_document, text_document},
        net, render, resource,
        state::{BrowserState, HistoryEntry, page_step},
        style,
        view::{
            LinkTarget, collect_image_commands, collect_link_targets, compute_hovered_dom_path,
            document_height, link_decoration_commands, point_in_rect,
        },
    };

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
                url: net::Url::parse("http://example.com/pixel.png").unwrap(),
                width: 1,
                height: 1,
                pixels: vec![0xFF0000],
            },
        );

        let commands = collect_image_commands(
            &layout_tree,
            Some(&net::Url::parse("http://example.com/index.html").unwrap()),
            &images,
        );

        assert_eq!(
            commands,
            vec![render::DisplayCommand::Image(render::ImageCommand {
                x: 0.0,
                y: 0.0,
                width: 12.0,
                height: 8.0,
                source_width: 1,
                source_height: 1,
                pixels: std::rc::Rc::new(vec![0xFF0000]),
                source_x: 0.0,
                source_y: 0.0,
                tile: None,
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
            None,
            "loaded",
        );

        browser.commit_navigation(HistoryEntry {
            address_input: "http://second.test".into(),
            document_html: "<div>second</div>".into(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: "loaded".into(),
            status_color: mb_runtime::palette::Tone::Ink,
            content_language: None,
        });

        browser.go_back();
        assert_eq!(browser.address_input, "http://first.test");
        assert_eq!(browser.document_html, "<div>first</div>");

        browser.go_forward();
        assert_eq!(browser.address_input, "http://second.test");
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

    fn browser_with_html(html: &str) -> BrowserState {
        BrowserState::new(
            "about:blank".into(),
            html.into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        )
    }

    #[test]
    fn inline_script_runs_during_construction() {
        let mut browser = browser_with_html("<script>var phase2 = 42;</script>");
        assert_eq!(browser.js.execute("phase2").unwrap(), "42");
    }

    #[test]
    fn inline_scripts_execute_in_document_order() {
        let mut browser =
            browser_with_html("<script>var n = 1;</script><div><script>n = n + 5;</script></div>");
        assert_eq!(browser.js.execute("n").unwrap(), "6");
    }

    #[test]
    fn navigation_resets_js_runtime() {
        let mut browser = browser_with_html("<script>var leaked = 'first';</script>");
        assert_eq!(browser.js.execute("leaked").unwrap(), "\"first\"");
        // install_document funnels every navigation/back-forward; it must clear
        // page-defined globals so the next document starts clean.
        browser.install_document("<p>second</p>".into(), String::new(), HashMap::new());
        assert!(browser.js.execute("leaked").is_err());
    }

    fn console_errors(browser: &BrowserState) -> Vec<String> {
        browser
            .js
            .take_console_messages()
            .into_iter()
            .filter(|m| m.level == "error")
            .map(|m| m.text)
            .collect()
    }

    #[test]
    fn install_document_reports_top_level_script_error_with_location() {
        // Top-level errors used to go to stderr only, as a bare `not a
        // function`; now the agent's console gets where and what.
        let browser = browser_with_html("<div><script>document.nope()</script></div>");
        let errors = console_errors(&browser);
        assert_eq!(errors.len(), 1, "{errors:?}");
        let text = &errors[0];
        assert!(
            text.starts_with("Uncaught in script: not a function"),
            "{text}"
        );
        assert!(text.contains("near \"document.nope\""), "{text}");
        assert!(text.contains("#inline-0:1:"), "{text}");
    }

    #[test]
    fn error_near_survives_non_ascii_text_before_the_call() {
        // quickjs-ng reports columns as UTF-8 byte offsets; with Hangul
        // before the failing call the excerpt used to land on a later
        // token (daum: `this.ws.removeEventListener` for `getContext`).
        let browser = browser_with_html(
            "<div><script>var t = \"가나다라마바사아자차카타파하\"; var c = {}; c.getContext('2d'); this.ws.removeEventListener('x')</script></div>",
        );
        let errors = console_errors(&browser);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("near \"c.getContext\""), "{}", errors[0]);
    }

    #[test]
    fn cannot_read_property_error_names_the_undefined_member() {
        // Round 5 P4: `near` on quickjs-ng's `cannot read property` — the
        // excerpt `a.X.b` names `X`, the member that was undefined. Top
        // level, inside a function, a property read with no call, and one
        // inside a call's arguments.
        let browser = browser_with_html(
            "<div><script>var o = {}; var p = o.platform.replace(/x/, '');</script>\
             <script>function f(a) { return a.pathname.charAt(0); } f({});</script>\
             <script>var g = function () {}; var n = g.args.length;</script>\
             <script>var q = {}; var u = 'os/'.concat(q.platform.replace(/ /g, '_'));</script></div>",
        );
        let errors = console_errors(&browser);
        assert_eq!(errors.len(), 4, "{errors:?}");
        assert!(
            errors[0].contains("cannot read property 'replace' of undefined"),
            "{}",
            errors[0]
        );
        assert!(
            errors[0].contains("near \"o.platform.replace\""),
            "{}",
            errors[0]
        );
        assert!(
            errors[1].contains("near \"a.pathname.charAt\""),
            "{}",
            errors[1]
        );
        assert!(
            errors[2].contains("near \"g.args.length\""),
            "{}",
            errors[2]
        );
        // The column is the read's start, past `concat(`: not `concat`.
        assert!(
            errors[3].contains("near \"q.platform.replace\""),
            "{}",
            errors[3]
        );
    }

    #[test]
    fn script_survey_stats_count_classic_scripts_run_and_completed() {
        // Probe-only, process-wide (compat round 4 P4): other tests run
        // scripts in parallel, so only lower bounds hold.
        let before = mb_runtime::js::script_survey_stats();
        let _browser = browser_with_html(
            "<div><script>var ok = 1;</script><script>document.nope()</script><script type=\"application/json\">{}</script></div>",
        );
        let after = mb_runtime::js::script_survey_stats();
        assert!(after.run >= before.run + 2, "{before:?} → {after:?}");
        assert!(after.completed > before.completed, "{before:?} → {after:?}");
        assert!(
            after.run - before.run > after.completed - before.completed,
            "the throwing script did not complete: {before:?} → {after:?}"
        );
    }

    #[test]
    fn script_survey_counts_dynamic_scripts_per_insertion_method() {
        // Round 5 P1 (probe only, per thread): a script made by
        // createElement counts once when an insertion method connects it —
        // appendChild, insertBefore (the GA snippet), append, before. Not
        // innerHTML's, not JSON-LD, not an empty one, not a move.
        let before = mb_runtime::js::script_survey_stats();
        let _browser = browser_with_html(
            "<div id=host><p id=first>x</p><script>\
             var host = document.getElementById('host');\
             function make(src) { var s = document.createElement('script'); s.src = src; return s; }\
             var a = make('/a.js'); host.appendChild(a);\
             host.insertBefore(make('/b.js'), document.getElementById('first'));\
             host.append(make('/c.js'));\
             document.getElementById('first').before(make('/d.js'));\
             host.appendChild(a);\
             var json = document.createElement('script'); json.type = 'application/ld+json'; json.textContent = '{}';\
             host.appendChild(json);\
             host.appendChild(document.createElement('script'));\
             var detached = document.createElement('div'); detached.appendChild(make('/e.js'));\
             host.insertAdjacentHTML('beforeend', '<script src=/f.js></scr' + 'ipt>');\
             host.innerHTML += '<script>var z = 1;</scr' + 'ipt>';\
             </script></div>",
        );
        let after = mb_runtime::js::script_survey_stats();
        assert_eq!(after.dynamic - before.dynamic, 4, "{before:?} → {after:?}");
        assert_eq!(
            after.dynamic_completed, before.dynamic_completed,
            "none runs yet"
        );
        // The parser's own script is classic, not dynamic.
        assert_eq!(after.run - before.run, 1);
    }

    #[test]
    fn script_survey_counts_detached_subtree_scripts_when_connected() {
        let before = mb_runtime::js::script_survey_stats();
        let _browser = browser_with_html(
            "<div id=host><script>\
             var box = document.createElement('div');\
             var s = document.createElement('script'); s.textContent = 'var y = 2;';\
             box.appendChild(s);\
             var t = document.createElement('script'); t.type = 'module'; t.src = '/m.js';\
             box.appendChild(t);\
             document.getElementById('host').appendChild(box);\
             </script></div>",
        );
        let after = mb_runtime::js::script_survey_stats();
        assert_eq!(after.dynamic - before.dynamic, 2, "classic + module");
    }

    #[test]
    fn script_survey_counts_modules_and_nomodule_apart() {
        // The document's module scripts (counted; neither completes here —
        // `/app.js` and `/x.js` aren't served), nomodule classics (skipped
        // since modules run — round 5 3d), JSON-LD in neither.
        let before = mb_runtime::js::script_survey_stats();
        let _browser = browser_with_html(
            "<div><script type=module src=/app.js></script><script type=module>import x from '/x.js';</script>\
             <script type=module></script><script nomodule>var legacy = 1;</script>\
             <script nomodule>document.nope()</script><script type=application/ld+json>{}</script>\
             <script>var plain = 1;</script></div>",
        );
        let after = mb_runtime::js::script_survey_stats();
        assert_eq!(
            after.modules - before.modules,
            2,
            "external + inline with text"
        );
        assert_eq!(after.modules_completed, before.modules_completed);
        assert_eq!(after.nomodule_run, before.nomodule_run);
        assert_eq!(after.nomodule_completed, before.nomodule_completed);
        assert_eq!(after.run - before.run, 1);
        assert_eq!(after.completed - before.completed, 1);
    }

    #[test]
    fn listener_error_has_location() {
        // The listener is defined by the top-level run and throws later —
        // same locator, source found again by the script label.
        let mut browser = browser_with_html_and_css(
            "<script>var a = 1;</script><script>document.getElementById('host').addEventListener('click', function () {\n  window.nope();\n});</script><div id=\"host\"></div>",
            "#host { width: 200px; height: 100px; }",
        );
        assert!(console_errors(&browser).is_empty());
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        let errors = console_errors(&browser);
        assert_eq!(
            errors,
            vec![
                "Uncaught in click listener: TypeError: not a function (near \"window.nope\") at about:blank#inline-1:2:10"
                    .to_string()
            ]
        );
    }

    fn browser_with_externals(html: &str, externals: HashMap<String, String>) -> BrowserState {
        BrowserState::new(
            "about:blank".into(),
            html.into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            externals,
            None,
            "",
        )
    }

    #[test]
    fn external_script_body_runs_when_present_in_externals_map() {
        let externals = HashMap::from([("lib.js".to_string(), "var lib = 7;".to_string())]);
        let mut browser = browser_with_externals(r#"<script src="lib.js"></script>"#, externals);
        assert_eq!(browser.js.execute("lib").unwrap(), "7");
    }

    #[test]
    fn external_script_with_missing_body_is_silently_skipped() {
        // Empty externals map simulates a fetch failure — `missing.js` simply has
        // no entry. The browser must not error; later inline scripts must still run.
        let mut browser = browser_with_externals(
            r#"<script src="missing.js"></script><script>var still_ran = 1;</script>"#,
            HashMap::new(),
        );
        assert_eq!(browser.js.execute("still_ran").unwrap(), "1");
    }

    #[test]
    fn inline_script_can_read_dom_via_document_get_element_by_id() {
        // Run a <script> that depends on `document.getElementById` resolving
        // against the page's parsed DOM. Confirms the browser-level wiring
        // (BrowserState::run_scripts → js.bind_document → js.execute) hands
        // the engine the document it just installed, not an empty tree.
        let mut browser = browser_with_html(
            r#"<div id="hero">welcome</div><script>var greeting = document.getElementById('hero').textContent;</script>"#,
        );
        assert_eq!(browser.js.execute("greeting").unwrap(), "\"welcome\"");
    }

    #[test]
    fn navigation_rebinds_dom_for_next_document() {
        // After install_document a new page, the same JS APIs must resolve
        // against the new DOM. Catches a regression where bind_document is
        // forgotten on the second-and-later install path.
        let mut browser = browser_with_html(r#"<p id="x">first</p>"#);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('x').textContent")
                .unwrap(),
            "\"first\""
        );
        browser.install_document(
            r#"<p id="y">second</p>"#.into(),
            String::new(),
            HashMap::new(),
        );
        assert_eq!(
            browser.js.execute("document.getElementById('x')").unwrap(),
            "null"
        );
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('y').textContent")
                .unwrap(),
            "\"second\""
        );
    }

    #[test]
    fn inline_and_external_scripts_execute_in_document_order() {
        // The order must be: inline 'a' → external 'b' → inline 'c'. If externals
        // were appended after all inlines (or vice versa), `seq` would not be "abc".
        let externals = HashMap::from([("b.js".to_string(), r#"seq += "b";"#.to_string())]);
        let mut browser = browser_with_externals(
            r#"<script>var seq = "a";</script><script src="b.js"></script><script>seq += "c";</script>"#,
            externals,
        );
        assert_eq!(browser.js.execute("seq").unwrap(), "\"abc\"");
    }

    #[test]
    fn inline_script_text_content_mutation_persists_in_browser_dom() {
        // Step 5.1 contract: BrowserState's `parsed_document` Rc and the
        // JsRuntime's Rc point at the same arena. A script that mutates the
        // DOM at install time must therefore be observable by BrowserState
        // post-construction — that's what feeds the next frame's layout.
        let browser = browser_with_html(
            r#"<div id="host"><div id="x"></div><script>document.getElementById('x').textContent='hi';</script></div>"#,
        );
        let document = browser.parsed_document.borrow();
        let host = document.roots()[0];
        let host_kids = &document.get(host).unwrap().children;
        // host has [div#x, script]; div#x is the first child after parsing.
        let target = host_kids[0];
        let target_kids = &document.get(target).unwrap().children;
        assert_eq!(target_kids.len(), 1);
        assert_eq!(document.text(target_kids[0]), Some("hi"));
    }

    #[test]
    fn inline_script_insert_before_persists_in_browser_dom() {
        // Step 5.2: insertBefore must reach the same arena as appendChild
        // does. Builds a list with two preexisting <li>s and threads a third
        // one between them at install time.
        let browser = browser_with_html(
            r#"<ul id="list"><li id="a">a</li><li id="c">c</li></ul><script>
                 var list = document.getElementById('list');
                 var c = document.getElementById('c');
                 var b = document.createElement('li');
                 b.textContent = 'b';
                 list.insertBefore(b, c);
               </script>"#,
        );
        let document = browser.parsed_document.borrow();
        let ul = document.roots()[0];
        let kids = &document.get(ul).unwrap().children;
        assert_eq!(kids.len(), 3);
        // Final order is a, b, c — so kids[1] is the freshly inserted <li>.
        let li_b = kids[1];
        let li_b_kids = &document.get(li_b).unwrap().children;
        assert_eq!(li_b_kids.len(), 1);
        assert_eq!(document.text(li_b_kids[0]), Some("b"));
    }

    #[test]
    fn inline_script_create_text_node_appended_persists_in_browser_dom() {
        // The other half of the Step 5.2 surface: createTextNode produces a
        // Text node whose NodeId is appendable into the same arena. Without
        // this, scripts wanting to insert plain text would have to resort to
        // textContent= replacement, which clobbers any pre-existing children.
        let browser = browser_with_html(
            r#"<p id="host">existing </p><script>
                 var host = document.getElementById('host');
                 host.appendChild(document.createTextNode('appended'));
               </script>"#,
        );
        let document = browser.parsed_document.borrow();
        let host = document.roots()[0];
        let kids = &document.get(host).unwrap().children;
        // Two text-node siblings: the parser-produced "existing " and the
        // script-appended "appended". The element survives intact.
        assert_eq!(kids.len(), 2);
        assert_eq!(document.text(kids[0]), Some("existing "));
        assert_eq!(document.text(kids[1]), Some("appended"));
    }

    #[test]
    fn inline_script_append_child_persists_in_browser_dom() {
        // Same arena-sharing contract, exercised through createElement +
        // appendChild + textContent setter chained together — a regression
        // here means the mutation API isn't really mutating BrowserState's
        // arena, even if it round-trips through the JS bridge alone.
        let browser = browser_with_html(
            r#"<ul id="list"></ul><script>
                 var list = document.getElementById('list');
                 var li = document.createElement('li');
                 li.textContent = 'one';
                 list.appendChild(li);
               </script>"#,
        );
        let document = browser.parsed_document.borrow();
        // <ul> is the first root; after the script, it should have exactly
        // one <li> child with text "one".
        let ul = document.roots()[0];
        let kids = &document.get(ul).unwrap().children;
        assert_eq!(kids.len(), 1);
        let li_kids = &document.get(kids[0]).unwrap().children;
        assert_eq!(li_kids.len(), 1);
        assert_eq!(document.text(li_kids[0]), Some("one"));
    }

    // ---- Step 6 events: page-area click → JS dispatch_event ----

    fn browser_with_html_and_css(html: &str, css: &str) -> BrowserState {
        BrowserState::new(
            "about:blank".into(),
            html.into(),
            css.into(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        )
    }

    #[test]
    fn page_click_dispatches_click_event_to_target_element() {
        // The script registers a listener at install time; the layout
        // root is the trailing div (build_document_view picks
        // roots().last()), so a press at (50, CHROME+10) lands on it
        // and bubbles into the click handler.
        let mut browser = browser_with_html_and_css(
            r#"<script>var clicks = 0; document.getElementById('kid').addEventListener('click', function() { clicks = clicks + 1; });</script><div id="kid">x</div>"#,
            r#"#kid { width: 200px; height: 100px; }"#,
        );
        assert_eq!(browser.js.execute("clicks").unwrap(), "0");
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((50.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("clicks").unwrap(), "1");
    }

    #[test]
    fn click_above_the_chrome_cutoff_does_not_fire_page_listeners() {
        // Clicks above CHROME_HEIGHT belong to the address bar / nav
        // buttons; the page-area dispatch must skip them so chrome
        // interactions don't double-fire as DOM clicks underneath.
        let mut browser = browser_with_html_and_css(
            r#"<script>var clicks = 0; document.getElementById('kid').addEventListener('click', function() { clicks = clicks + 1; });</script><div id="kid">x</div>"#,
            r#"#kid { width: 200px; height: 100px; }"#,
        );
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((50.0, CHROME_HEIGHT - 1.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("clicks").unwrap(), "0");
    }

    #[test]
    fn page_click_bubbles_into_ancestor_listener_via_browser_pipeline() {
        // End-to-end: layout box for `inner` is the deepest hit, dispatch
        // promotes the bubble up to outer. Confirms compute_hovered_hit
        // and dispatch_event line up with each other when funnelled
        // through display_list.
        let mut browser = browser_with_html_and_css(
            r#"<script>var trace = ''; document.getElementById('outer').addEventListener('click', function() { trace += 'outer:'; }); document.getElementById('inner').addEventListener('click', function() { trace += 'inner:'; });</script><div id="outer"><div id="inner">x</div></div>"#,
            r#"#outer { width: 200px; height: 100px; } #inner { width: 100px; height: 50px; }"#,
        );
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("trace").unwrap(), "\"inner:outer:\"");
    }

    #[test]
    fn click_handler_dom_mutation_is_visible_to_browser_state() {
        // Step 6 keeps the same Rc<RefCell<Document>> sharing contract
        // Step 5.x set up: a handler that calls appendChild during dispatch
        // mutates the same arena BrowserState reads back here.
        let mut browser = browser_with_html_and_css(
            r#"<script>document.getElementById('host').addEventListener('click', function() { var p = document.createElement('p'); p.textContent = 'inserted'; document.getElementById('host').appendChild(p); });</script><div id="host"></div>"#,
            r#"#host { width: 200px; height: 100px; }"#,
        );
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        let document = browser.parsed_document.borrow();
        // Two roots: the leading <script> and the trailing <div id=host>.
        // The host is the second one — the handler should have appended
        // a single <p> child.
        let host = *document.roots().last().unwrap();
        let host_kids = &document.get(host).unwrap().children;
        assert_eq!(host_kids.len(), 1);
        let p_kids = &document.get(host_kids[0]).unwrap().children;
        assert_eq!(p_kids.len(), 1);
        assert_eq!(document.text(p_kids[0]), Some("inserted"));
    }

    #[test]
    fn click_on_link_with_prevent_default_skips_navigation() {
        // The first "JS suppresses a default browser action" path — a
        // handler on the click bubble calls e.preventDefault(), and
        // BrowserState's display_list must skip the link follow-through.
        // Without the suppress path, navigate_to_link tries to resolve
        // "/next" against the (None) current_url, fails, and shows an
        // error page; document_html would change. With preventDefault
        // honoured, the original document survives the click intact.
        let mut browser = browser_with_html_and_css(
            r#"<script>document.getElementById('outer').addEventListener('click', function(e) { e.preventDefault(); });</script><div id="outer"><a id="lnk" href="/next">go</a></div>"#,
            r#"#outer { width: 200px; height: 100px; }"#,
        );
        let original_html = browser.document_html.clone();
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 5.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.document_html, original_html);
    }

    #[test]
    fn page_click_fires_focus_on_target_and_blur_on_previously_focused_element() {
        // First click: a fresh focus lands on `a`. Second click on `b`:
        // blur fires on `a` first (the previously-focused path), then
        // focus on `b`. Tracing the order pins the contract end-to-end:
        // focused_dom_path tracking + non-bubbling dispatch + ordering.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('a').addEventListener('focus', function() { trace += 'a-focus;'; });",
                "document.getElementById('a').addEventListener('blur',  function() { trace += 'a-blur;'; });",
                "document.getElementById('b').addEventListener('focus', function() { trace += 'b-focus;'; });",
                "document.getElementById('b').addEventListener('blur',  function() { trace += 'b-blur;'; });",
                "</script>",
                r#"<div><div id="a">a</div><div id="b">b</div></div>"#,
            ),
            r#"#a { width: 200px; height: 50px; } #b { width: 200px; height: 50px; }"#,
        );
        // First press over the `a` box: a single focus, no blur (nothing was focused yet).
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("trace").unwrap(), "\"a-focus;\"");
        // Second press over the `b` box: blur on `a` then focus on `b`.
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 60.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(
            browser.js.execute("trace").unwrap(),
            "\"a-focus;a-blur;b-focus;\""
        );
    }

    #[test]
    fn click_above_chrome_clears_focus_and_fires_blur_on_previously_focused() {
        // Mouse press over the chrome (y < CHROME_HEIGHT) sets the new
        // focus to None; the previously-focused element should still
        // see a blur, but no focus event fires (no new target).
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('x').addEventListener('focus', function() { trace += 'focus;'; });",
                "document.getElementById('x').addEventListener('blur',  function() { trace += 'blur;'; });",
                "</script>",
                r#"<div id="x">x</div>"#,
            ),
            r#"#x { width: 200px; height: 100px; }"#,
        );
        // Step 1: focus the page element.
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("trace").unwrap(), "\"focus;\"");
        // Step 2: click in the chrome band — focus clears, only blur fires.
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(browser.js.execute("trace").unwrap(), "\"focus;blur;\"");
    }

    // ---- Step 7 async: timers + rAF pumped per frame by display_list ----

    #[test]
    fn set_timeout_zero_fires_during_next_display_list_frame() {
        // setTimeout(fn, 0) lands with a now-aligned deadline (StdClock).
        // The first display_list call after install_document drains the
        // job queue at the top of the frame, firing the handler before
        // any layout happens.
        let mut browser = browser_with_html_and_css(
            r#"<script>var hits = 0; setTimeout(function () { hits = hits + 1; }, 0);</script>"#,
            "",
        );
        // The script's own microtask drain inside execute already fires
        // the timer (deadline == now), so the page already saw the tick.
        // Confirm here, then verify the next frame doesn't double-fire.
        assert_eq!(browser.js.execute("hits").unwrap(), "1");
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        assert_eq!(browser.js.execute("hits").unwrap(), "1");
    }

    #[test]
    fn request_animation_frame_callback_runs_during_next_display_list_frame() {
        // requestAnimationFrame doesn't fire inside `execute` — the
        // callback queues for the per-frame `run_animation_frame_callbacks`
        // call. The first display_list after install drains it.
        let mut browser = browser_with_html_and_css(
            r#"<script>var hits = 0; requestAnimationFrame(function () { hits = hits + 1; });</script>"#,
            "",
        );
        assert_eq!(browser.js.execute("hits").unwrap(), "0");
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        assert_eq!(browser.js.execute("hits").unwrap(), "1");
        // Snapshot-then-fire: re-rAF inside the handler would queue for
        // next frame, but this handler doesn't, so a second frame is a
        // no-op.
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        assert_eq!(browser.js.execute("hits").unwrap(), "1");
    }

    // ---- Step 6 (#6 in Notion): page input keyboard typing ----

    #[test]
    fn typed_chars_append_to_focused_input_value_attribute() {
        // <input> wrapped in a div so the input sits at DOM path [0].
        // Setting focused_dom_path directly skips the click+hit-test
        // dance — the typing logic itself is what's under test.
        let mut browser = browser_with_html(r#"<div><input value="ab"/></div>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                typed: "cd".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        let document = browser.parsed_document.borrow();
        let input_id = document.get(document.roots()[0]).unwrap().children[0];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(
            elem.attributes.get("value").map(String::as_str),
            Some("abcd")
        );
    }

    #[test]
    fn backspace_pops_last_char_from_focused_input() {
        let mut browser = browser_with_html(r#"<div><input value="hello"/></div>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        let document = browser.parsed_document.borrow();
        let input_id = document.get(document.roots()[0]).unwrap().children[0];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(
            elem.attributes.get("value").map(String::as_str),
            Some("hell")
        );
    }

    #[test]
    fn typing_with_no_focus_does_not_mutate_dom() {
        // Nothing focused → keystrokes are silently dropped. Input attribute
        // stays exactly as parsed; no panic on the missing focus path.
        let mut browser = browser_with_html(r#"<input value="frozen"/>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = None;

        browser.apply_input(
            &input::WindowInput {
                typed: "abc".into(),
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        let document = browser.parsed_document.borrow();
        let input_id = document.roots()[0];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(
            elem.attributes.get("value").map(String::as_str),
            Some("frozen")
        );
    }

    #[test]
    fn typing_into_focused_non_input_element_is_no_op() {
        // Focus on a <div> (e.g. a future tabbable surface) — typing must
        // not corrupt arbitrary attributes on it. The protective tag check
        // inside `dispatch_typed_keys`'s default-action helpers is what
        // locks this contract.
        let mut browser = browser_with_html(r#"<div id="host"></div>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "x".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        let document = browser.parsed_document.borrow();
        let div_id = document.roots()[0];
        let elem = document.element_data(div_id).unwrap();
        // Only `id` should be present — no rogue `value` attribute appeared.
        assert_eq!(elem.attributes.get("value"), None);
    }

    #[test]
    fn address_bar_focus_takes_priority_over_page_input() {
        // Both flags set → address bar wins (matches the order in
        // apply_input). This is what makes Cmd+L "rescue" navigation
        // even when a page input had keyboard focus.
        let mut browser = browser_with_html(r#"<div><input value=""/></div>"#);
        browser.address_bar_focused = true;
        browser.address_bar_selected = false;
        browser.focused_dom_path = Some(vec![0]);
        // Reset the seeded "about:blank" address so we can pin the typed
        // suffix exactly. Real users would already be typing into a fresh
        // bar after Cmd+L (which sets selected=true and clears on first key).
        browser.address_input.clear();

        browser.apply_input(
            &input::WindowInput {
                typed: "y".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // Address bar absorbed the keystroke …
        assert_eq!(browser.address_input, "y");
        // … the page input value attribute stayed empty.
        let document = browser.parsed_document.borrow();
        let input_id = document.get(document.roots()[0]).unwrap().children[0];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(elem.attributes.get("value").map(String::as_str), Some(""));
    }

    // ---- Step 6 integration: typing ↔ JS round-trip ----

    #[test]
    fn page_input_keyboard_typing_is_visible_to_javascript() {
        // Closes the Step 6 loop: a real keyboard event lands in the
        // `value` attribute (Step 6.3), and a JS read via the new
        // `.value` accessor (Step 6.4) sees the up-to-date string. This
        // is what would make a `oninput` handler (still TODO in #9)
        // observe the same text the user just typed.
        let mut browser = browser_with_html(r#"<input id="q" value="hi"/>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: " world".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(
            browser
                .js
                .execute("document.getElementById('q').value")
                .unwrap(),
            "\"hi world\""
        );
    }

    #[test]
    fn js_set_value_is_visible_to_browser_state_layout_pass() {
        // The reverse direction: JS-driven `.value =` lands in the same
        // arena BrowserState reads on the next display_list frame, so the
        // input re-paints with the new text without any explicit
        // invalidation hop. Mirrors how class_list_mutations land.
        let mut browser = browser_with_html(r#"<input id="q" value="initial"/>"#);
        browser
            .js
            .execute("document.getElementById('q').value = 'changed';")
            .unwrap();

        let document = browser.parsed_document.borrow();
        let input_id = document.roots()[0];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(
            elem.attributes.get("value").map(String::as_str),
            Some("changed")
        );
    }

    // ---- Step 5 (#5 in Notion): keydown / keyup dispatch ----

    #[test]
    fn typing_fires_keydown_then_keyup_on_focused_input() {
        // A typed character should fire `keydown` first, then run the
        // default text-insert action, then fire `keyup` — the same
        // ordering real browsers expose. Tracing the order pins both
        // events as actually wired in.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('q').addEventListener('keydown', function(e) { trace += 'down:' + e.key + ';'; });",
            "document.getElementById('q').addEventListener('keyup',   function(e) { trace += 'up:'   + e.key + ';'; });",
            "</script>",
            r#"<input id="q"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "x".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"down:x;up:x;\"");
    }

    #[test]
    fn backspace_dispatches_keydown_with_backspace_key() {
        // event.key for the Backspace key must be the spec string
        // "Backspace" — handlers commonly switch on it.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var seen = '';",
            "document.getElementById('q').addEventListener('keydown', function(e) { seen = e.key; });",
            "</script>",
            r#"<input id="q" value="ab"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("seen").unwrap(), "\"Backspace\"");
    }

    #[test]
    fn enter_dispatches_keydown_with_enter_key_even_without_default_action() {
        // Enter has no default action yet (#7 will own form-submit), but
        // the keydown/keyup events must still fire so listeners can react.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var seen = '';",
            "document.getElementById('q').addEventListener('keydown', function(e) { seen = e.key; });",
            "</script>",
            r#"<input id="q"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("seen").unwrap(), "\"Enter\"");
    }

    #[test]
    fn keydown_prevent_default_suppresses_typing_into_value() {
        // A `keydown` handler that calls `preventDefault()` must block
        // the default text-insert action — the input's `value`
        // attribute stays untouched, mirroring how preventDefault on a
        // link click suppresses navigation.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "document.getElementById('q').addEventListener('keydown', function(e) { e.preventDefault(); });",
            "</script>",
            r#"<input id="q" value=""/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "abc".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // The script root is roots()[0]; the input is roots()[1].
        let document = browser.parsed_document.borrow();
        let input_id = document.roots()[1];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(elem.attributes.get("value").map(String::as_str), Some(""));
    }

    #[test]
    fn keydown_prevent_default_suppresses_backspace_pop() {
        // Same suppression contract on the Backspace path: preventDefault
        // on `keydown` blocks the value-pop default action.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "document.getElementById('q').addEventListener('keydown', function(e) { e.preventDefault(); });",
            "</script>",
            r#"<input id="q" value="hello"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // The script root is roots()[0]; the input is roots()[1].
        let document = browser.parsed_document.borrow();
        let input_id = document.roots()[1];
        let elem = document.element_data(input_id).unwrap();
        assert_eq!(
            elem.attributes.get("value").map(String::as_str),
            Some("hello")
        );
    }

    #[test]
    fn keydown_bubbles_to_ancestor_listener() {
        // Same bubble contract `click` proved out: a `keydown` on the
        // focused <input> walks up to the surrounding <div>'s listener.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('outer').addEventListener('keydown', function() { trace += 'outer;'; });",
                "document.getElementById('inner').addEventListener('keydown', function() { trace += 'inner;'; });",
                "</script>",
                r#"<div id="outer"><input id="inner"/></div>"#,
            ),
            "",
        );
        browser.address_bar_focused = false;
        // last root is the <div>, whose first child (index 0) is the input.
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                typed: "x".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"inner;outer;\"");
    }

    #[test]
    fn keydown_event_target_is_the_focused_element() {
        // The Event object's `target` must point at the focused input,
        // even when the handler that reads it lives on an ancestor.
        // `tagName` (uppercase per the HTML spec) is the only Element
        // accessor reliably exposed today, so we read that to identify
        // the target — `INPUT` proves the bubble-aware retarget worked.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var seen = '';",
                "document.getElementById('outer').addEventListener('keydown', function(e) { seen = e.target.tagName; });",
                "</script>",
                r#"<div id="outer"><input id="inner"/></div>"#,
            ),
            "",
        );
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                typed: "y".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("seen").unwrap(), "\"INPUT\"");
    }

    #[test]
    fn address_bar_focus_suppresses_page_keydown_dispatch() {
        // When the address bar owns keyboard focus (Cmd+L state) the
        // page-side keydown path must not fire — typing rescues
        // navigation, it doesn't double-deliver to a stale page input.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('q').addEventListener('keydown', function() { hits = hits + 1; });",
            "</script>",
            r#"<input id="q"/>"#,
        ));
        browser.address_bar_focused = true;
        browser.address_bar_selected = false;
        browser.focused_dom_path = Some(vec![]);
        browser.address_input.clear();

        browser.apply_input(
            &input::WindowInput {
                typed: "z".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // Address bar absorbed the keystroke …
        assert_eq!(browser.address_input, "z");
        // … the page-side keydown listener saw nothing.
        assert_eq!(browser.js.execute("hits").unwrap(), "0");
    }

    #[test]
    fn keydown_fires_on_focused_non_input_without_value_mutation() {
        // Focus on a non-input element (a future tabbable surface):
        // keyboard events must still dispatch so handlers can react,
        // but the default text-insert is gated by the input tag check
        // and must not invent a `value` attribute on a `<div>`.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('host').addEventListener('keydown', function() { hits = hits + 1; });",
            "</script>",
            r#"<div id="host"></div>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "k".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "1");
        // The script root is roots()[0]; the host div is roots()[1].
        let document = browser.parsed_document.borrow();
        let div_id = document.roots()[1];
        let elem = document.element_data(div_id).unwrap();
        assert_eq!(elem.attributes.get("value"), None);
    }

    // ---- Step 5b (#9 in Notion): input / change event dispatch ----

    #[test]
    fn typing_into_focused_input_fires_input_event_with_updated_value() {
        // The `input` event fires after the value is updated, so a
        // handler reading `event.target.value` sees the new string,
        // not the pre-keydown string. That's the contract real
        // frameworks build on (controlled-input bindings, etc.).
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('q').addEventListener('input', function(e) { trace += 'in:' + e.target.value + ';'; });",
            "</script>",
            r#"<input id="q" value="ab"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "c".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"in:abc;\"");
    }

    #[test]
    fn backspace_on_non_empty_value_fires_input_event() {
        // Successful pop is "real input" too — fires the event.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('q').addEventListener('input', function() { hits = hits + 1; });",
            "</script>",
            r#"<input id="q" value="x"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "1");
    }

    #[test]
    fn backspace_on_empty_value_does_not_fire_input_event() {
        // Pop on an already-empty value isn't a value change, so the
        // `input` event must stay silent — matches real-browser
        // semantics where `input` fires only on actual changes.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('q').addEventListener('input', function() { hits = hits + 1; });",
            "</script>",
            r#"<input id="q" value=""/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                backspace_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "0");
    }

    #[test]
    fn keydown_prevent_default_also_suppresses_input_event() {
        // No value mutation → no `input`. The same preventDefault
        // path that gates the value-edit also gates the event.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('q').addEventListener('keydown', function(e) { e.preventDefault(); });",
            "document.getElementById('q').addEventListener('input',   function() { hits = hits + 1; });",
            "</script>",
            r#"<input id="q"/>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "abc".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "0");
    }

    #[test]
    fn js_value_assignment_does_not_fire_input_event() {
        // Per the HTML spec, programmatic `.value = ...` does not fire
        // `input` — only user-driven changes do. This is the contract
        // that lets frameworks set the value during a render without
        // re-entering their own change handler.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('q').addEventListener('input', function() { hits = hits + 1; });",
            "</script>",
            r#"<input id="q"/>"#,
        ));

        browser
            .js
            .execute("document.getElementById('q').value = 'set';")
            .unwrap();

        assert_eq!(browser.js.execute("hits").unwrap(), "0");
    }

    #[test]
    fn change_event_fires_on_blur_after_user_typed() {
        // End-to-end: type into a focused input, then click outside the
        // page. `change` fires before `blur` and bubbles per the modern
        // spec — both contracts pinned by trace ordering.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('q').addEventListener('change', function() { trace += 'change;'; });",
                "document.getElementById('q').addEventListener('blur',   function() { trace += 'blur;'; });",
                "</script>",
                r#"<input id="q"/>"#,
            ),
            "",
        );
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        // Type a character — sets the dirty flag.
        browser.apply_input(
            &input::WindowInput {
                typed: "a".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // Click in the chrome band: new_focus = None, focus changes,
        // change-then-blur fires on the previously-focused input.
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"change;blur;\"");
    }

    #[test]
    fn change_event_silent_when_no_user_edit_during_focus() {
        // Same focus session as the previous test — but no typing, so
        // the dirty flag is never set and `change` must stay silent
        // even though `blur` fires on the focus move.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('q').addEventListener('change', function() { trace += 'change;'; });",
                "document.getElementById('q').addEventListener('blur',   function() { trace += 'blur;'; });",
                "</script>",
                r#"<input id="q"/>"#,
            ),
            "",
        );
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"blur;\"");
    }

    #[test]
    fn js_value_assignment_does_not_dirty_focused_input_for_change() {
        // The focused input's value is set programmatically — that
        // must not arm the dirty flag, so the subsequent blur fires
        // alone with no `change` event.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('q').addEventListener('change', function() { trace += 'change;'; });",
                "document.getElementById('q').addEventListener('blur',   function() { trace += 'blur;'; });",
                "</script>",
                r#"<input id="q"/>"#,
            ),
            "",
        );
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser
            .js
            .execute("document.getElementById('q').value = 'set';")
            .unwrap();

        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT - 1.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"blur;\"");
    }

    // ---- Step 5c (#7 in Notion): <button> + <form> submit ----

    #[test]
    fn enter_in_input_inside_form_dispatches_submit_event_on_the_form() {
        // Pressing Enter on a focused input that lives inside a form
        // is the classic "submit by keyboard" path. The submit handler
        // calls preventDefault so the browser doesn't try to navigate
        // (the action is relative + no current_url, which would land
        // on the error page and disturb subsequent assertions).
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
            "</script>",
            r#"<form id="f" action="/search"><input id="q" name="q" value="hi"/></form>"#,
        ));
        browser.address_bar_focused = false;
        // last root = form, child 0 = input
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );
        // The submission leaves in the frame's activation drain (compat
        // round 5 1a).
        let _ = browser.display_list(800, 600, &input::WindowInput::default());

        assert_eq!(browser.js.execute("hits").unwrap(), "1");
    }

    #[test]
    fn submit_event_target_is_the_form_not_the_input() {
        // The Event object's `target` must point at the <form>, not
        // at the input that triggered the submit. Real-world handlers
        // read e.target to read the form's attributes (action,
        // method) — this is the contract that lets them work.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var seen = '';",
            "document.getElementById('f').addEventListener('submit', function(e) { seen = e.target.tagName; e.preventDefault(); });",
            "</script>",
            r#"<form id="f"><input name="q"/></form>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );
        // The submission leaves in the frame's activation drain (compat
        // round 5 1a).
        let _ = browser.display_list(800, 600, &input::WindowInput::default());

        assert_eq!(browser.js.execute("seen").unwrap(), "\"FORM\"");
    }

    #[test]
    fn enter_in_input_outside_form_does_not_attempt_navigation() {
        // No enclosing form → Enter is just keydown/keyup, no submit
        // is dispatched, no navigation attempted. The document HTML
        // stays exactly as parsed at construction time.
        let mut browser = browser_with_html(r#"<input id="q" value="hi"/>"#);
        let original_html = browser.document_html.clone();
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // No form means no navigation: the document stayed the same.
        assert_eq!(browser.document_html, original_html);
    }

    #[test]
    fn submit_prevent_default_blocks_form_navigation() {
        // The "JS suppresses a default browser action" path, applied
        // to form submit: the handler calls preventDefault and the
        // browser must not navigate. Without this, a relative action
        // + no current_url would replace the document with an error
        // page, mutating `document_html`.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "document.getElementById('f').addEventListener('submit', function(e) { e.preventDefault(); });",
            "</script>",
            r#"<form id="f" action="/search"><input id="q" name="q" value="hi"/></form>"#,
        ));
        let original_html = browser.document_html.clone();
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.document_html, original_html);
    }

    #[test]
    fn keydown_prevent_default_on_enter_blocks_form_submit_dispatch() {
        // The earlier preventDefault gate (on `keydown`) must also
        // suppress the form submit — otherwise the same key press
        // would still trigger the form even though the script said
        // "don't act on this key".
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var trace = '';",
            "document.getElementById('q').addEventListener('keydown', function(e) { e.preventDefault(); });",
            "document.getElementById('f').addEventListener('submit',  function() { trace += 'submit;'; });",
            "</script>",
            r#"<form id="f"><input id="q" name="q"/></form>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("trace").unwrap(), "\"\"");
    }

    #[test]
    fn button_click_inside_form_dispatches_submit() {
        // A `<button>` with no explicit type defaults to type="submit"
        // per the HTML spec. Clicking it inside a form must fire the
        // submit event on that form. preventDefault keeps the test
        // off the navigation path.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var hits = 0;",
                "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
                "</script>",
                r#"<form id="f" action="/go"><button id="b">Submit</button></form>"#,
            ),
            r#"#b { display: block; width: 200px; height: 50px; }"#,
        );

        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "1");
    }

    fn click_at(browser: &mut BrowserState, x: f32, y: f32) {
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((x, CHROME_HEIGHT + y)),
                left_mouse_pressed: true,
                left_mouse_held: true,
                ..input::WindowInput::default()
            },
        );
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((x, CHROME_HEIGHT + y)),
                ..input::WindowInput::default()
            },
        );
    }

    #[test]
    fn click_focus_lands_on_the_right_element_when_head_and_scripts_precede_it() {
        // Layout drops <head> and <script>; the focus path used to be built
        // from layout child indices and resolved against the DOM, which put
        // focus on a sibling. Typing then went nowhere.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<html><head><title>t</title><style>p{}</style></head><body>",
                "<script>var x = 1;</script><p>intro</p>",
                r#"<input id="name" style="display:block">"#,
                "</body></html>",
            ),
            "",
        );
        // Find the input's box via JS geometry, then click its middle.
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        let y: f32 = browser
            .js
            .execute("var r = document.getElementById('name').getBoundingClientRect(); r.top + r.height / 2")
            .unwrap()
            .parse()
            .unwrap();
        click_at(&mut browser, 20.0, y);
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                typed: "hi".into(),
                ..input::WindowInput::default()
            },
        );
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('name').getAttribute('value')")
                .unwrap(),
            "\"hi\""
        );
    }

    #[test]
    fn inline_onclick_attribute_runs_with_this_and_can_return_false() {
        let mut browser = browser_with_html_and_css(
            concat!(
                r#"<div><a id="l" href="/elsewhere" style="display:block" "#,
                r#"onclick="window.who = this.id + ':' + event.type; return false">go</a></div>"#,
            ),
            "",
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(browser.js.execute("window.who").unwrap(), "\"l:click\"");
        // `return false` prevented the link navigation.
        assert!(!browser.has_pending_navigation());
    }

    #[test]
    fn clicking_a_checkbox_toggles_checked_and_fires_change() {
        let mut browser = browser_with_html_and_css(
            concat!(
                r#"<div><input id="c" type="checkbox">"#,
                "<script>var changes = 0;",
                "document.getElementById('c').addEventListener('change', function() { changes = changes + 1; });",
                "</script></div>",
            ),
            "#c { display: block; margin: 0; }",
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('c').getAttribute('checked') !== null")
                .unwrap(),
            "true"
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('c').getAttribute('checked') !== null")
                .unwrap(),
            "false"
        );
        assert_eq!(browser.js.execute("changes").unwrap(), "2");
    }

    #[test]
    fn clicking_a_label_toggles_its_checkbox() {
        let mut browser = browser_with_html_and_css(
            r#"<div><label id="l" for="c">Agree</label><input id="c" type="checkbox"></div>"#,
            "#l { display: block; width: 200px; height: 30px; }",
        );
        click_at(&mut browser, 20.0, 10.0);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('c').getAttribute('checked') !== null")
                .unwrap(),
            "true"
        );
    }

    #[test]
    fn selecting_a_radio_clears_the_rest_of_its_group() {
        let mut browser = browser_with_html_and_css(
            concat!(
                r#"<div><form><input id="a" type="radio" name="p" checked>"#,
                r#"<input id="b" type="radio" name="p"></form>"#,
                r#"<input id="other" type="radio" name="p" checked></div>"#,
            ),
            "input { display: block; margin: 0; }",
        );
        // #b is the second 13px box.
        click_at(&mut browser, 5.0, 18.0);
        let mut checked = |id: &str| {
            browser
                .js
                .execute(&format!(
                    "document.getElementById('{id}').getAttribute('checked') !== null"
                ))
                .unwrap()
        };
        assert_eq!(checked("a"), "false");
        assert_eq!(checked("b"), "true");
        // Same name but outside the form: a different group.
        assert_eq!(checked("other"), "true");
    }

    // ---- compat round 3 step 4b: state pseudo-classes in the frame ----

    /// The current frame's computed `prop` of the element with `id`
    /// (`None` = no such styled element, or the property is unset).
    fn frame_value(browser: &BrowserState, id: &str, prop: &str) -> Option<css::Value> {
        fn find<'a>(node: &'a style::StyledNode, id: &str) -> Option<&'a style::StyledNode> {
            if let mb_runtime::dom::NodeType::Element(e) = &node.node_type
                && e.attributes.get("id").is_some_and(|v| v == id)
            {
                return Some(node);
            }
            node.children.iter().find_map(|c| find(c, id))
        }
        fn walk<'a>(b: &'a layout::LayoutBox, id: &str) -> Option<&'a style::StyledNode> {
            let own = match &b.box_type {
                layout::BoxType::BlockNode(n)
                | layout::BoxType::FlexNode(n)
                | layout::BoxType::GridNode(n)
                | layout::BoxType::TableNode(n) => find(n, id),
                layout::BoxType::AnonymousBlock => None,
            };
            own.or_else(|| b.children.iter().find_map(|c| walk(c, id)))
        }
        let view = browser.current_view()?;
        walk(&view.layout_root, id).and_then(|n| n.value(prop).cloned())
    }

    fn frame(browser: &mut BrowserState) {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
    }

    fn press_tab(browser: &mut BrowserState) {
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                tab_pressed: true,
                ..input::WindowInput::default()
            },
        );
        frame(browser);
    }

    const RING: css::Value = css::Value::Color(css::Color {
        r: 0,
        g: 0,
        b: 1,
        a: 255,
    });

    #[test]
    fn focus_visible_true_for_text_input_click() {
        let mut browser = browser_with_html_and_css(
            r#"<div><input id="i"></div>"#,
            "#i { display: block; margin: 0; width: 100px; height: 20px } #i:focus-visible { color: #000001 }",
        );
        click_at(&mut browser, 5.0, 5.0);
        frame(&mut browser);
        assert_eq!(frame_value(&browser, "i", "color"), Some(RING));
    }

    #[test]
    fn focus_visible_false_for_button_click() {
        // GitHub-style `:focus:not(:focus-visible) { outline: none }`: a
        // clicked button is focused but shows no ring, as in Chrome.
        let mut browser = browser_with_html_and_css(
            r#"<div><button id="b">Go</button></div>"#,
            "#b { display: block; margin: 0; width: 100px; height: 20px }
             #b:focus { background-color: #000002 } #b:focus-visible { color: #000001 }",
        );
        click_at(&mut browser, 5.0, 5.0);
        frame(&mut browser);
        assert_eq!(
            frame_value(&browser, "b", "background-color"),
            Some(css::Value::Color(css::Color {
                r: 0,
                g: 0,
                b: 2,
                a: 255
            })),
            "focused"
        );
        assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
    }

    #[test]
    fn focus_visible_true_after_tab() {
        let mut browser = browser_with_html_and_css(
            r#"<div><button id="a">A</button><button id="b">B</button></div>"#,
            "button { display: block; margin: 0; width: 100px; height: 20px }
             button:focus-visible { color: #000001 }",
        );
        frame(&mut browser);
        press_tab(&mut browser);
        assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
        // A click afterwards moves focus by pointer: no ring on `b`, and
        // `a` lost focus.
        click_at(&mut browser, 5.0, 25.0);
        frame(&mut browser);
        assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
        assert_ne!(frame_value(&browser, "a", "color"), Some(RING));
        // Tab again: keyboard again.
        press_tab(&mut browser);
        assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
    }

    /// The rings (`RoundedBorder`) the current frame paints whose rect
    /// strictly contains the border box of the element with `id`.
    fn rings_around(browser: &BrowserState, id: &str) -> Vec<render::RoundedBorderCommand> {
        fn find(b: &layout::LayoutBox, id: &str) -> Option<layout::Rect> {
            let own = match &b.box_type {
                layout::BoxType::BlockNode(n)
                | layout::BoxType::FlexNode(n)
                | layout::BoxType::GridNode(n)
                | layout::BoxType::TableNode(n) => match &n.node_type {
                    mb_runtime::dom::NodeType::Element(e)
                        if e.attributes.get("id").is_some_and(|v| v == id) =>
                    {
                        let d = &b.dimensions;
                        Some(layout::Rect {
                            x: d.content.x - d.padding.left - d.border.left,
                            y: d.content.y - d.padding.top - d.border.top,
                            width: d.content.width
                                + d.padding.left
                                + d.padding.right
                                + d.border.left
                                + d.border.right,
                            height: d.content.height
                                + d.padding.top
                                + d.padding.bottom
                                + d.border.top
                                + d.border.bottom,
                        })
                    }
                    _ => None,
                },
                layout::BoxType::AnonymousBlock => None,
            };
            own.or_else(|| b.children.iter().find_map(|c| find(c, id)))
        }
        let view = browser.current_view().expect("a view");
        let target = find(&view.layout_root, id).expect("a box");
        let mut rings = Vec::new();
        render::walk_commands(&view.commands, &mut |command| {
            if let render::DisplayCommand::RoundedBorder(ring) = command
                && ring.rect.x < target.x
                && ring.rect.y < target.y
                && ring.rect.x + ring.rect.width > target.x + target.width
                && ring.rect.y + ring.rect.height > target.y + target.height
            {
                rings.push(*ring);
            }
        });
        rings
    }

    #[test]
    fn focus_visible_draws_ring() {
        // 4d: the UA rule `:focus-visible { outline: auto }` — a keyboard
        // focus paints a blue ring outside the element; a pointer focus on
        // a button doesn't (Chrome's heuristic, round 3 4b); a text field
        // always does; an author `outline: none` wins over the UA rule.
        let mut browser = browser_with_html_and_css(
            r#"<div><button id="a">A</button><button id="b">B</button><input id="i"><input id="j"></div>"#,
            "button, input { display: block; margin: 10px; width: 100px; height: 20px; border: 0; padding: 0 }
             #j:focus-visible { outline: none }",
        );
        frame(&mut browser);
        assert!(rings_around(&browser, "a").is_empty(), "nothing focused");
        press_tab(&mut browser);
        let rings = rings_around(&browser, "a");
        assert_eq!(rings.len(), 1, "a keyboard focus ring on #a: {rings:?}");
        let ring = rings[0];
        assert_eq!(ring.widths, [2.0; 4], "auto = a 2px ring");
        let c = ring.colors[0];
        assert!(c.b > c.r && c.b > c.g && c.a == 255, "blue: {c:?}");
        // Pointer focus on a button: no ring anywhere.
        click_at(&mut browser, 30.0, 45.0);
        frame(&mut browser);
        assert!(rings_around(&browser, "a").is_empty(), "#a lost focus");
        assert!(
            rings_around(&browser, "b").is_empty(),
            "clicked button: no ring"
        );
        // A clicked text field shows it.
        click_at(&mut browser, 30.0, 75.0);
        frame(&mut browser);
        assert_eq!(rings_around(&browser, "i").len(), 1, "text entry: ring");
        // The author turns it off.
        click_at(&mut browser, 30.0, 105.0);
        frame(&mut browser);
        assert!(
            rings_around(&browser, "j").is_empty(),
            "author outline: none"
        );
        assert!(rings_around(&browser, "i").is_empty());
    }

    #[test]
    fn focus_visible_restyles_when_only_the_cause_changes() {
        // One focusable: click it (pointer, no ring), then Tab wraps onto
        // the same element — same focus path, so the view cache must key
        // on the cause too.
        let mut browser = browser_with_html_and_css(
            r#"<div><button id="b">B</button></div>"#,
            "#b { display: block; margin: 0; width: 100px; height: 20px }
             #b:focus-visible { color: #000001 }",
        );
        // The mouse stays over the button throughout, so nothing but the
        // focus cause differs between frames.
        let still = Some((5.0, CHROME_HEIGHT + 5.0));
        click_at(&mut browser, 5.0, 5.0);
        let rest = input::WindowInput {
            mouse_position: still,
            ..input::WindowInput::default()
        };
        let _ = browser.display_list(800, 600, &rest);
        assert_ne!(frame_value(&browser, "b", "color"), Some(RING));
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: still,
                tab_pressed: true,
                ..input::WindowInput::default()
            },
        );
        let _ = browser.display_list(800, 600, &rest);
        assert_eq!(frame_value(&browser, "b", "color"), Some(RING));
    }

    /// The `id` attribute of the focused page element.
    fn focused_id(browser: &BrowserState) -> Option<String> {
        let id = browser.focused_element()?;
        let document = browser.parsed_document.borrow();
        document.element_data(id)?.attributes.get("id").cloned()
    }

    #[test]
    fn hidden_and_inert_controls_are_skipped_by_tab() {
        // Compat round 4 step 1a: Tab walks past `visibility: hidden` and
        // `inert` controls (Chrome doesn't focus them); a `visible` child
        // of a hidden box is still a stop.
        let mut browser = browser_with_html_and_css(
            r#"<div><button id="a">A</button><div class="menu"><a id="hid" href="/x">X</a><a id="on" href="/y">Y</a></div><div inert><button id="inert">I</button></div><button id="b">B</button></div>"#,
            ".menu { visibility: hidden } #on { visibility: visible }",
        );
        frame(&mut browser);
        let mut stops = Vec::new();
        for _ in 0..4 {
            press_tab(&mut browser);
            stops.push(focused_id(&browser).unwrap_or_default());
        }
        assert_eq!(stops, ["a", "on", "b", "a"]);
    }

    #[test]
    fn hidden_link_does_not_navigate() {
        // A click over a `visibility: hidden` (or inert) link lands on what
        // is under it — nothing follows the link. Navigating here would
        // resolve "/next" against no URL and show an error page.
        for (css, navigates) in [
            ("", true),
            ("#lnk { visibility: hidden }", false),
            (
                "#outer { visibility: hidden } #lnk { visibility: visible }",
                true,
            ),
        ] {
            let mut browser = browser_with_html_and_css(
                r#"<div id="outer"><a id="lnk" href="/next">go</a></div>"#,
                &format!("#outer {{ width: 200px; height: 100px; }} {css}"),
            );
            let original_html = browser.document_html.clone();
            click_at(&mut browser, 5.0, 5.0);
            assert_eq!(browser.document_html != original_html, navigates, "{css:?}");
        }
        let mut browser = browser_with_html_and_css(
            r#"<div id="outer" inert><a id="lnk" href="/next">go</a></div>"#,
            "#outer { width: 200px; height: 100px; }",
        );
        let original_html = browser.document_html.clone();
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(browser.document_html, original_html, "inert");
    }

    /// Click at page (`x`, `y`) on a page at `http://t/p` and return the
    /// fragment of the same-document link that was followed (`a`, `b`,
    /// `next`), or `None` when nothing navigated.
    fn followed_link(html: &str, css: &str, x: f32, y: f32) -> Option<String> {
        let mut browser = browser_with_html_and_css(html, css);
        browser.current_url = Some(mb_runtime::net::Url::parse("http://t/p").unwrap());
        click_at(&mut browser, x, y);
        let url = browser.current_url.as_ref()?.to_string();
        url.split_once('#')
            .map(|(_, fragment)| fragment.to_string())
    }

    /// The Vector 2022 language dropdown (compat round 3 4b finding, round 4
    /// step 1d): a checkbox hack whose closed list is `height: 0; overflow:
    /// hidden auto; visibility: hidden`, opened by `:checked ~`.
    const CLOSED_DROPDOWN_HTML: &str = r##"<div class="dd"><input type="checkbox" id="cb" class="dd-cb"><label for="cb" class="dd-label">145 languages</label><div class="dd-content"><a href="#afrikaans">Afrikaans</a></div></div>"##;
    const CLOSED_DROPDOWN_CSS: &str = "body { margin: 0 } .dd { position: relative } \
        .dd-cb { position: absolute; left: 0; top: 0; width: 120px; height: 30px; margin: 0; opacity: 0 } \
        .dd-label { display: block; width: 120px; height: 30px } \
        .dd-content { position: absolute; top: 30px; left: 0; width: 200px; height: 0; overflow: hidden auto; visibility: hidden } \
        .dd-content a { display: block; height: 20px } \
        .dd-cb:checked ~ .dd-content { height: auto; visibility: visible }";

    #[test]
    fn closed_dropdown_link_does_not_navigate_until_the_label_opens_it() {
        // Round 3 saw a click on the closed list's link do nothing silently
        // (and the link was observed). Now it isn't hit at all; once the
        // toggle opens the list the same point follows the link.
        let mut browser = browser_with_html_and_css(CLOSED_DROPDOWN_HTML, CLOSED_DROPDOWN_CSS);
        browser.current_url = Some(mb_runtime::net::Url::parse("http://t/p").unwrap());
        click_at(&mut browser, 10.0, 40.0);
        assert_eq!(
            browser
                .current_url
                .as_ref()
                .map(|u| u.to_string())
                .as_deref(),
            Some("http://t/p"),
            "closed: the link under the toggle isn't followed"
        );
        click_at(&mut browser, 10.0, 10.0);
        click_at(&mut browser, 10.0, 40.0);
        assert_eq!(
            browser
                .current_url
                .as_ref()
                .map(|u| u.to_string())
                .as_deref(),
            Some("http://t/p#afrikaans"),
            "open: the same point follows the link"
        );
    }

    #[test]
    fn pointer_events_none_link_does_not_navigate() {
        // Compat round 4 step 1b: the click goes through the link to the box
        // under it.
        let html = r##"<div id="outer"><a id="lnk" href="#next">go</a></div>"##;
        let css = "#outer { width: 200px; height: 100px; }";
        assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("next"));
        assert_eq!(
            followed_link(
                html,
                &format!("{css} #lnk {{ pointer-events: none }}"),
                5.0,
                5.0
            ),
            None
        );
    }

    #[test]
    fn pointer_events_auto_child_of_none_receives_the_click() {
        let html = r##"<div id="outer"><a id="lnk" href="#next">go</a></div>"##;
        let css = "#outer { width: 200px; height: 100px; pointer-events: none } #lnk { pointer-events: auto }";
        assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("next"));
    }

    #[test]
    fn overlay_blocks_link_navigation_for_people_and_agents() {
        // Step 1b-link: a covered link doesn't navigate — the click lands
        // on the cover, as in Chrome (it used to follow the link's
        // geometry under any cover).
        let html = r##"<div><a id="lnk" href="#next">go</a><div id="cover"></div></div>"##;
        let css = "#cover { position: absolute; left: 0; top: 0; width: 400px; height: 300px; }";
        assert_eq!(followed_link(html, css, 5.0, 5.0), None);
        // A `pointer-events: none` cover lets it through.
        assert_eq!(
            followed_link(
                html,
                &format!("{css} #cover {{ pointer-events: none }}"),
                5.0,
                5.0
            )
            .as_deref(),
            Some("next")
        );
    }

    #[test]
    fn link_navigation_follows_the_hit_node_ancestor_href() {
        // The link a click follows is the hit node's nearest `<a href>`
        // ancestor: here a later absolute link sits over the first one, and
        // a `z-index` puts the first back on top (paint order, 1b-z).
        let html = r##"<div><a id="first" href="#a"><span>one</span></a><a id="second" href="#b">two</a></div>"##;
        let css = "a { display: block; width: 100px; height: 30px; } \
                   #second { position: absolute; left: 0; top: 0; }";
        assert_eq!(followed_link(html, css, 5.0, 5.0).as_deref(), Some("b"));
        let raised = format!("{css} #first {{ position: relative; z-index: 2 }}");
        assert_eq!(followed_link(html, &raised, 5.0, 5.0).as_deref(), Some("a"));
    }

    #[test]
    fn label_ancestor_of_the_hit_activates_its_checkbox() {
        // The checkbox hack under z-index: the label paints above a later
        // box (1b-z), so a click there toggles the checkbox through it.
        let mut browser = browser_with_html_and_css(
            r#"<div><input id="c" type="checkbox"><label id="lab" for="c"><span>Menu</span></label><div id="later"></div></div>"#,
            "#c { position: absolute; left: 300px; top: 0; } \
             #lab { position: absolute; left: 0; top: 0; width: 100px; height: 30px; z-index: 3; } \
             #later { position: relative; width: 100px; height: 30px; }",
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('c').getAttribute('checked') !== null")
                .unwrap(),
            "true"
        );
    }

    #[test]
    fn radio_click_unchecks_group() {
        // `selecting_a_radio_clears_the_rest_of_its_group` pins the
        // attributes; this pins the restyle that follows.
        let mut browser = browser_with_html_and_css(
            r#"<div><input id="a" type="radio" name="p" checked><input id="b" type="radio" name="p"></div>"#,
            "input { display: block; margin: 0; } input:checked { color: #000001 }",
        );
        frame(&mut browser);
        assert_eq!(frame_value(&browser, "a", "color"), Some(RING));
        click_at(&mut browser, 5.0, 18.0);
        frame(&mut browser);
        assert_eq!(frame_value(&browser, "b", "color"), Some(RING));
        assert_ne!(frame_value(&browser, "a", "color"), Some(RING));
    }

    #[test]
    fn label_click_toggles_checked_style() {
        // The wiki dropdown in miniature (docs/compat-round3.md step 4):
        // the agent clicks the label; the label activates the hidden
        // checkbox; the attribute changes; the next frame restyles
        // `:checked ~ .m` and the menu shows.
        let mut browser = browser_with_html_and_css(
            r#"<div><input type="checkbox" id="t"><label id="l" for="t">Menu</label><div class="m" id="m">Docs</div></div>"#,
            "#t { position: absolute; left: -9999px } #l { display: block; width: 200px; height: 30px; margin: 0 }
             .m { display: none } #t:checked ~ .m { display: block }",
        );
        let none = css::Value::Keyword("none".into());
        frame(&mut browser);
        assert_eq!(
            frame_value(&browser, "m", "display"),
            Some(none.clone()),
            "collapsed"
        );
        click_at(&mut browser, 20.0, 10.0);
        frame(&mut browser);
        assert_eq!(
            frame_value(&browser, "m", "display"),
            Some(css::Value::Keyword("block".into())),
            "expanded"
        );
        click_at(&mut browser, 20.0, 10.0);
        frame(&mut browser);
        assert_eq!(
            frame_value(&browser, "m", "display"),
            Some(none),
            "collapsed again"
        );
    }

    #[test]
    fn prevent_default_on_click_keeps_checkbox_unchanged() {
        let mut browser = browser_with_html_and_css(
            concat!(
                r#"<div><input id="c" type="checkbox">"#,
                "<script>document.getElementById('c').addEventListener('click', function(e) { e.preventDefault(); });</script></div>",
            ),
            "#c { display: block; margin: 0; }",
        );
        click_at(&mut browser, 5.0, 5.0);
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('c').getAttribute('checked') !== null")
                .unwrap(),
            "false"
        );
    }

    #[test]
    fn button_with_explicit_type_button_does_not_submit() {
        // type="button" opts out of the default-submit behaviour.
        // Clicking it must NOT fire the submit event on the form,
        // matching real browsers — `<button type="button">` is the
        // standard "non-submitting button" used for plain JS hooks.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var hits = 0;",
                "document.getElementById('f').addEventListener('submit', function() { hits = hits + 1; });",
                "</script>",
                r#"<form id="f"><button id="b" type="button">Click</button></form>"#,
            ),
            r#"#b { display: block; width: 200px; height: 50px; }"#,
        );

        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        assert_eq!(browser.js.execute("hits").unwrap(), "0");
    }

    #[test]
    fn button_outside_any_form_does_not_dispatch_submit() {
        // A bare `<button>` with no enclosing form has nothing to
        // submit; the click runs through dispatch_event for the click
        // event itself (handled elsewhere) but the form-submit lookup
        // returns None and does nothing.
        let mut browser = browser_with_html_and_css(
            concat!(
                "<script>",
                "var trace = '';",
                "document.getElementById('b').addEventListener('click',  function() { trace += 'click;'; });",
                "document.getElementById('b').addEventListener('submit', function() { trace += 'submit;'; });",
                "</script>",
                r#"<button id="b">Lonely</button>"#,
            ),
            r#"#b { display: block; width: 200px; height: 50px; }"#,
        );

        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );

        // Click fired (proves the button was hit), submit didn't.
        assert_eq!(browser.js.execute("trace").unwrap(), "\"click;\"");
    }

    // ---- Step 8 (#8 in Notion): <textarea> multi-line text field ----
    //
    // <textarea> reuses the entire <input> typing path: the same
    // dispatch_typed_keys handler routes typed chars into the same
    // `value` attribute. The two divergences live behind tag checks:
    //   * Enter inserts `\n` into the value instead of submitting the
    //     enclosing form.
    //   * Form data collection picks up textareas alongside inputs so
    //     a multi-line message lands in the GET query string.

    #[test]
    fn typing_into_focused_textarea_appends_to_value_attribute() {
        // Smoke check that the Step 6/Step 9 typing pipeline routes
        // characters into <textarea> the same way it does into <input>.
        let mut browser = browser_with_html(r#"<textarea id="t" value="hi"></textarea>"#);
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                typed: "!".into(),
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(
            browser
                .js
                .execute("document.getElementById('t').value")
                .unwrap(),
            "\"hi!\""
        );
    }

    #[test]
    fn enter_in_focused_textarea_inserts_newline_instead_of_submitting() {
        // Inside a <form>, an <input> Enter triggers a submit. A
        // <textarea> Enter inserts `\n` into the value buffer — the
        // tag check in dispatch_typed_keys's enter branch is what
        // splits the two paths. The form's submit handler must NOT
        // fire, otherwise authors couldn't type multi-paragraph
        // messages without accidentally posting.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var hits = 0;",
            "document.getElementById('f').addEventListener('submit', function(e) { hits = hits + 1; e.preventDefault(); });",
            "</script>",
            r#"<form id="f"><textarea id="t" name="msg" value="line1"></textarea></form>"#,
        ));
        browser.address_bar_focused = false;
        // last root = form, child 0 = textarea
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        // Submit handler stayed silent.
        assert_eq!(browser.js.execute("hits").unwrap(), "0");
        // Value gained a trailing newline so the next typed char will
        // land on a new line.
        assert_eq!(
            browser
                .js
                .execute("document.getElementById('t').value")
                .unwrap(),
            "\"line1\\n\""
        );
    }

    #[test]
    fn enter_in_textarea_fires_input_event_on_dirty_mutation() {
        // The newline insertion is a real value mutation, so the
        // `input` event must fire (same contract as a typed printable
        // character). A handler reading the new value should see the
        // trailing `\n` already there.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var seen = '';",
            "document.getElementById('t').addEventListener('input', function(e) { seen = e.target.value; });",
            "</script>",
            r#"<textarea id="t" value="ab"></textarea>"#,
        ));
        browser.address_bar_focused = false;
        browser.focused_dom_path = Some(vec![]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert_eq!(browser.js.execute("seen").unwrap(), "\"ab\\n\"");
    }

    #[test]
    fn form_submit_collects_textarea_value_alongside_inputs() {
        // collect_form_data treats textareas the same as inputs: any
        // named field with a value lands in the URL-encoded query
        // string when the form GETs. This is what lets a contact form
        // with a name input and a message textarea actually submit
        // both fields.
        let mut browser = browser_with_html(concat!(
            "<script>",
            "var url = '';",
            "document.getElementById('f').addEventListener('submit', function(e) { url = 'submitted'; e.preventDefault(); });",
            "</script>",
            r#"<form id="f" action="/x"><input name="n" value="Alice"/><textarea name="m" value="hi"></textarea></form>"#,
        ));
        browser.address_bar_focused = false;
        // Focus the input and press Enter to trigger a submit (the
        // input path keeps its form-submit default action).
        browser.focused_dom_path = Some(vec![0]);

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );
        // The submission leaves in the frame's activation drain (compat
        // round 5 1a).
        let _ = browser.display_list(800, 600, &input::WindowInput::default());

        // The handler ran (proves the form heard the submit) and the
        // textarea-bearing form is the one we configured. Empirically
        // proving the textarea's value rode along is a per-pair check
        // on the unit-test side (collect_form_data); here we only need
        // the integration smoke.
        assert_eq!(browser.js.execute("url").unwrap(), "\"submitted\"");
    }

    #[test]
    fn refresh_dispatches_load_off_main_thread_and_commits_on_a_later_frame() {
        // 5.8a: clicking refresh hands the blocking `load_remote_document`
        // call to the tokio spawn_blocking pool. The first click only flips
        // the browser into a `pending` state with a "loading…" status —
        // the new document only lands when a subsequent `display_list`
        // call observes the worker's result on the channel and commits it
        // through the same install_document funnel restore_entry uses.
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let body = "<div id=\"reloaded\">second</div>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let mut browser = BrowserState::new(
            url.to_string(),
            "<div id=\"first\">first</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );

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

        // The click only spawned the worker — document is still the old one.
        assert!(browser.has_pending_navigation());
        assert_eq!(browser.status_text, "loading…");
        assert!(browser.document_html.contains("first"));

        // Drive display_list frames until the pending slot clears. The
        // worker thread is on tokio's blocking pool so the resolve time
        // is bounded by the mock server's accept/respond — well under
        // the 1s budget below even on a loaded CI box.
        let mut frames = 0;
        while browser.has_pending_navigation() && frames < 200 {
            let _ = browser.display_list(800, 600, &input::WindowInput::default());
            if browser.has_pending_navigation() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            frames += 1;
        }

        assert!(
            !browser.has_pending_navigation(),
            "pending navigation should have resolved within {frames} frames"
        );
        assert!(
            browser.document_html.contains("reloaded"),
            "expected document to reflect server body, got: {}",
            browser.document_html
        );
        assert_eq!(browser.status_text, "loaded");

        server.join().unwrap();
    }

    #[test]
    fn refresh_click_while_pending_does_not_restart_loader() {
        // Reentrancy guard: a second refresh click while a worker is in
        // flight is a no-op. Without the guard the receiver field would
        // be replaced and the original worker's send would silently drop
        // its document; we'd also waste a network request.
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::mpsc,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // The server sits on the connection until told to release, so
        // the test owns the timing window where `pending_navigation`
        // stays `Some` regardless of host load.
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let _ = release_rx.recv();
            let body = "<div id=\"reloaded\">second</div>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let mut browser = BrowserState::new(
            url.to_string(),
            "<div id=\"first\">first</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );

        let refresh_rect = refresh_button_rect();
        let refresh_input = input::WindowInput {
            mouse_position: Some((refresh_rect.x + 2.0, refresh_rect.y + 2.0)),
            left_mouse_pressed: true,
            ..input::WindowInput::default()
        };

        browser.apply_input(&refresh_input, 800, 600);
        assert!(browser.has_pending_navigation());
        assert_eq!(browser.status_text, "loading…");

        // Second click while the worker is still parked on the channel.
        // The status text is still "loading…" — the click is dropped
        // without touching state, so the assertion below is the same
        // value we observed after the first click.
        browser.apply_input(&refresh_input, 800, 600);
        assert!(browser.has_pending_navigation());
        assert_eq!(browser.status_text, "loading…");

        // Release the server so the worker can finish; drive frames
        // until the pending slot clears.
        release_tx.send(()).unwrap();
        let mut frames = 0;
        while browser.has_pending_navigation() && frames < 200 {
            let _ = browser.display_list(800, 600, &input::WindowInput::default());
            if browser.has_pending_navigation() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            frames += 1;
        }

        assert!(!browser.has_pending_navigation());
        assert!(browser.document_html.contains("reloaded"));
        server.join().unwrap();
    }

    #[test]
    fn link_click_dispatches_load_off_main_thread_and_commits_on_a_later_frame() {
        // 5.8b: link click should behave like 5.8a's refresh — flip the
        // browser into pending+loading… on the click frame, then commit
        // the new document on a later frame once the worker finishes.
        // Successful loads push to the back/forward stack, matching the
        // pre-async funnel.
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let body = "<div id=\"target\">linked</div>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        // The current page hosts a single link to the same origin.
        let mut browser = BrowserState::new(
            url.to_string(),
            r#"<a id="lnk" href="/next">go</a>"#.into(),
            r#"#lnk { display: block; width: 200px; height: 50px; }"#.into(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );

        // Build the layout once so the link rect is known to hit testing.
        let _ = browser.display_list(800, 600, &input::WindowInput::default());

        // Click somewhere inside the link's rect — the link sits at the
        // top of the page (CHROME_HEIGHT below it), 200×50 with the test CSS.
        // Click dispatch lives inside `display_list` (it needs the layout
        // to do hit testing), so the click input has to be passed there
        // rather than to `apply_input`.
        let click_y = CHROME_HEIGHT + 10.0;
        let _ = browser.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((20.0, click_y)),
                left_mouse_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert!(
            browser.has_pending_navigation(),
            "click on /next should have spawned a worker"
        );
        assert_eq!(browser.status_text, "loading…");

        // Drive frames until the worker resolves.
        let mut frames = 0;
        while browser.has_pending_navigation() && frames < 200 {
            let _ = browser.display_list(800, 600, &input::WindowInput::default());
            if browser.has_pending_navigation() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            frames += 1;
        }

        assert!(!browser.has_pending_navigation());
        assert!(
            browser.document_html.contains("linked"),
            "expected linked document after async commit, got: {}",
            browser.document_html
        );
        assert_eq!(browser.status_text, "loaded");
        // History gained the previous page.
        assert_eq!(browser.back_stack.len(), 1);
        server.join().unwrap();
    }

    #[test]
    fn url_bar_enter_dispatches_load_off_main_thread() {
        // The URL-bar path mirrors the link-click path: typing + Enter
        // spawns a worker, status flips to "loading…", document only
        // updates after `poll_pending_navigation` drains the result.
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let body = "<div id=\"typed\">typed</div>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let mut browser = BrowserState::new(
            String::new(),
            "<div>blank</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        // Simulate a typed URL and Enter on the address bar.
        browser.address_input = format!("http://127.0.0.1:{port}/");
        browser.address_bar_focused = true;
        browser.address_bar_selected = false;

        browser.apply_input(
            &input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
            800,
            600,
        );

        assert!(browser.has_pending_navigation());
        assert_eq!(browser.status_text, "loading…");
        assert_eq!(
            browser.document_html, "<div>blank</div>",
            "document must not change before the worker reports back"
        );

        let mut frames = 0;
        while browser.has_pending_navigation() && frames < 200 {
            let _ = browser.display_list(800, 600, &input::WindowInput::default());
            if browser.has_pending_navigation() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            frames += 1;
        }

        assert!(!browser.has_pending_navigation());
        assert!(browser.document_html.contains("typed"));
        assert_eq!(browser.status_text, "loaded");
        server.join().unwrap();
    }

    #[test]
    fn https_url_paints_padlock_in_address_bar_and_indents_text() {
        // 5.9a: when the active page is https:// the chrome paints a
        // padlock at the left edge of the address pill and shifts the
        // address text right so the glyphs do not overlap the icon.
        let url = net::Url::parse("https://example.com/").unwrap();
        let mut browser = BrowserState::new(
            url.to_string(),
            "<div>secure</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );

        let commands = browser.display_list(800, 600, &input::WindowInput::default());
        let lock_color = mb_runtime::palette::muted();
        let lock_paints = commands
            .iter()
            .filter(|cmd| match cmd {
                // Icon-sized only: the focused field's border shares the color.
                render::DisplayCommand::SolidRect(color, r) => {
                    *color == lock_color && r.width <= 12.0
                }
                render::DisplayCommand::RoundedRect(color, r, _) => {
                    *color == lock_color && r.width <= 12.0
                }
                _ => false,
            })
            .count();
        // body (RoundedRect) + 3 shackle bars (SolidRect) — see lock_icon_commands.
        assert_eq!(
            lock_paints, 4,
            "expected the padlock's 4 paints, got {lock_paints}"
        );

        let address_text = commands
            .iter()
            .find_map(|cmd| match cmd {
                render::DisplayCommand::Text(t) if t.text == "https://example.com/" => Some(t),
                _ => None,
            })
            .expect("address-bar text command");
        assert_eq!(
            address_text.x,
            mb_runtime::chrome::HTTPS_ADDRESS_TEXT_X,
            "https URL must use the indented text origin"
        );
    }

    #[test]
    fn http_url_omits_padlock_and_keeps_default_text_origin() {
        // Insecure pages (and about:blank / file://) leave the padlock
        // off and fall back to the unindented text origin so we do not
        // pay a half-icon worth of left pad on every non-secure page.
        let url = net::Url::parse("http://example.com/").unwrap();
        let mut browser = BrowserState::new(
            url.to_string(),
            "<div>plain</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );

        let commands = browser.display_list(800, 600, &input::WindowInput::default());
        let lock_color = mb_runtime::palette::muted();
        let lock_paints = commands
            .iter()
            .filter(|cmd| match cmd {
                // Icon-sized only: the focused field's border shares the color.
                render::DisplayCommand::SolidRect(color, r) => {
                    *color == lock_color && r.width <= 12.0
                }
                render::DisplayCommand::RoundedRect(color, r, _) => {
                    *color == lock_color && r.width <= 12.0
                }
                _ => false,
            })
            .count();
        assert_eq!(lock_paints, 0, "http URL must not paint the lock");

        let address_text = commands
            .iter()
            .find_map(|cmd| match cmd {
                render::DisplayCommand::Text(t) if t.text == "http://example.com/" => Some(t),
                _ => None,
            })
            .expect("address-bar text command");
        assert_eq!(
            address_text.x,
            mb_runtime::chrome::ADDRESS_TEXT_X,
            "http URL must use the default text origin"
        );
    }

    #[test]
    fn wants_continuous_redraw_is_true_for_focused_address_bar() {
        // Caret blink animates only while the address bar owns focus
        // and isn't in select-all mode — a freshly built BrowserState
        // matches that, so it must drive the shell to keep redrawing.
        let browser = BrowserState::new(
            "about:blank".into(),
            "<div></div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        // BrowserState::new defaults to focused & not selected.
        assert!(browser.address_bar_focused);
        assert!(!browser.address_bar_selected);
        assert!(browser.wants_continuous_redraw());
    }

    #[test]
    fn wants_continuous_redraw_is_false_for_idle_unfocused_state() {
        // No caret animation, no pending navigation → the shell
        // should drop into `ControlFlow::Wait` and burn no idle CPU.
        let mut browser = BrowserState::new(
            "http://example.com".into(),
            "<div>idle</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "loaded",
        );
        browser.address_bar_focused = false;
        browser.address_bar_selected = false;
        assert!(!browser.has_pending_navigation());
        assert!(!browser.wants_continuous_redraw());
    }

    #[test]
    fn wants_continuous_redraw_is_false_when_address_bar_is_selected() {
        // `address_bar_selected` is the select-all-on-focus mode that
        // suppresses the blinking caret in favour of a static highlight,
        // so even with focus the shell should not animate.
        let mut browser = BrowserState::new(
            "about:blank".into(),
            "<div></div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        browser.address_bar_focused = true;
        browser.address_bar_selected = true;
        assert!(!browser.wants_continuous_redraw());
    }

    #[test]
    fn pending_navigation_wakes_via_hook_not_continuous_redraw() {
        // The async navigation worker no longer rides
        // `wants_continuous_redraw` — that used to force a 60 fps poll
        // for the full duration of a network load. Instead the shell
        // installs a wake hook (an `EventLoopProxy::send_event`
        // closure) that the worker invokes after the `mpsc::Sender`
        // lands, so the next frame fires exactly once. This test
        // exercises both halves of that contract.
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{
                Arc,
                atomic::{AtomicUsize, Ordering},
                mpsc,
            },
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Hold the connection until the test releases it, so the
        // pending state is observable for the full assertion below.
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let _ = release_rx.recv();
            let body = "<div>x</div>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = net::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let mut browser = BrowserState::new(
            url.to_string(),
            "<div>old</div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            Some(url),
            "loaded",
        );
        // Move address focus off so no caret-blink hides the
        // wants_continuous_redraw signal we're inspecting.
        browser.address_bar_focused = false;

        // Install a recorder so we can verify the worker fires the
        // hook on completion.
        let wake_calls = Arc::new(AtomicUsize::new(0));
        let counter = wake_calls.clone();
        browser.set_navigation_wake(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));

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
        assert!(browser.has_pending_navigation());
        // Critical: pending nav must NOT trigger continuous redraw —
        // that's what makes the shell drop to 0% CPU during a load.
        assert!(!browser.wants_continuous_redraw());
        // The worker hasn't completed yet (server is blocked on
        // `release_rx`), so no wake should have fired.
        assert_eq!(wake_calls.load(Ordering::SeqCst), 0);

        // Release the server. Spin the polling loop ourselves — the
        // shell would normally wake on `user_event` instead, but this
        // test has no winit loop to bind to.
        release_tx.send(()).unwrap();
        let mut frames = 0;
        while browser.has_pending_navigation() && frames < 200 {
            let _ = browser.display_list(800, 600, &input::WindowInput::default());
            if browser.has_pending_navigation() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            frames += 1;
        }
        // Document committed, idle resumes.
        assert!(!browser.wants_continuous_redraw());
        // And the worker must have pinged the hook at least once on
        // its way out — that's the signal a real winit shell would
        // observe through `user_event`.
        assert!(
            wake_calls.load(Ordering::SeqCst) >= 1,
            "navigation worker should have invoked the wake hook"
        );
        server.join().unwrap();
    }

    #[test]
    fn favicon_paints_in_tab_strip_and_indents_title() {
        // 5.9c: when `BrowserState.favicon` is set, the chrome emits
        // an `Image` command at the favicon's tab-strip rect and the
        // tab title shifts right to leave room.
        let mut browser = BrowserState::new(
            "http://example.com".into(),
            "<div></div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "loaded",
        );
        // Inject a 1x1 sentinel favicon. The actual pixels do not matter
        // for the test — we only assert that the chrome built an Image
        // command of the right shape.
        browser.favicon = Some(resource::LoadedImage {
            url: net::Url::parse("http://example.com/icon.png").unwrap(),
            width: 1,
            height: 1,
            pixels: vec![0xC0FFEE],
        });
        let commands = browser.display_list(800, 600, &input::WindowInput::default());

        let favicon_cmd = commands
            .iter()
            .find_map(|cmd| match cmd {
                render::DisplayCommand::Image(image)
                    if image.width == mb_runtime::chrome::TAB_FAVICON_SIZE
                        && image.height == mb_runtime::chrome::TAB_FAVICON_SIZE
                        && image.x == mb_runtime::chrome::TAB_FAVICON_X
                        && image.y == mb_runtime::chrome::TAB_FAVICON_Y =>
                {
                    Some(image)
                }
                _ => None,
            })
            .expect("tab favicon Image command");
        assert_eq!(favicon_cmd.source_width, 1);
        assert_eq!(favicon_cmd.source_height, 1);
        assert_eq!(*favicon_cmd.pixels, vec![0xC0FFEE]);

        // Tab title shifts right when a favicon is present.
        let tab_title_x = commands
            .iter()
            .find_map(|cmd| match cmd {
                render::DisplayCommand::Text(text)
                    if text.font_size == mb_runtime::chrome::TAB_TITLE_FONT_SIZE =>
                {
                    Some(text.x)
                }
                _ => None,
            })
            .expect("tab title text command");
        assert_eq!(tab_title_x, mb_runtime::chrome::TAB_TITLE_X_WITH_FAVICON);
    }

    #[test]
    fn no_favicon_keeps_default_tab_title_origin() {
        // With no favicon the chrome leaves the favicon area empty and
        // the title sits at the unshifted `TAB_TITLE_X` origin — no
        // gap of nothing on plain pages.
        let mut browser = BrowserState::new(
            "http://example.com".into(),
            "<div></div>".into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "loaded",
        );
        assert!(browser.favicon.is_none());
        let commands = browser.display_list(800, 600, &input::WindowInput::default());

        // No Image command in the tab favicon rect.
        let favicon_paints = commands
            .iter()
            .filter(|cmd| match cmd {
                render::DisplayCommand::Image(image) => {
                    image.x == mb_runtime::chrome::TAB_FAVICON_X
                        && image.y == mb_runtime::chrome::TAB_FAVICON_Y
                }
                _ => false,
            })
            .count();
        assert_eq!(favicon_paints, 0);

        let tab_title_x = commands
            .iter()
            .find_map(|cmd| match cmd {
                render::DisplayCommand::Text(text)
                    if text.font_size == mb_runtime::chrome::TAB_TITLE_FONT_SIZE =>
                {
                    Some(text.x)
                }
                _ => None,
            })
            .expect("tab title text command");
        assert_eq!(tab_title_x, mb_runtime::chrome::TAB_TITLE_X);
    }

    #[test]
    fn raf_callback_dom_mutation_lands_in_browser_state_arena() {
        // rAF runs *before* the frame's layout pass, so any DOM mutation
        // it performs is visible to BrowserState's parsed_document arena
        // and therefore to whatever the layout/render pipeline reads next.
        let mut browser = browser_with_html_and_css(
            r#"<div id="host"></div><script>requestAnimationFrame(function () { var p = document.createElement('p'); p.textContent = 'rafted'; document.getElementById('host').appendChild(p); });</script>"#,
            "",
        );
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        let document = browser.parsed_document.borrow();
        let host = document.roots()[0];
        let host_kids = &document.get(host).unwrap().children;
        assert_eq!(host_kids.len(), 1);
        let p_kids = &document.get(host_kids[0]).unwrap().children;
        assert_eq!(p_kids.len(), 1);
        assert_eq!(document.text(p_kids[0]), Some("rafted"));
    }

    // ---- compat round 5 step 1a: activation (docs/compat-round5.md 1a) ----

    const ACT_BASE: &str = "http://127.0.0.1:9/page";

    /// A page with `html`, its URL set (fragment links stay same-document,
    /// so nothing touches the network) and one frame laid out.
    fn act_page(html: &str) -> BrowserState {
        act_page_css(html, "")
    }

    fn act_page_css(html: &str, css: &str) -> BrowserState {
        let css = format!(
            "a, button, input, summary, label, p {{ display: block; height: 20px; margin: 0; }} {css}"
        );
        // One root: Tab walks the last root of a fragment.
        let mut b = browser_with_html_and_css(&format!("<div>{html}</div>"), &css);
        b.current_url = Some(net::Url::parse(ACT_BASE).unwrap());
        b.address_bar_focused = false;
        frame(&mut b);
        b
    }

    fn act_js(b: &mut BrowserState, source: &str) -> String {
        b.js.execute(source).unwrap()
    }

    fn act_focused_id(b: &BrowserState) -> Option<String> {
        let id = b.focused_element()?;
        let document = b.parsed_document.borrow();
        document.element_data(id)?.attributes.get("id").cloned()
    }

    /// Tab until the element with `id` has focus.
    fn act_focus(b: &mut BrowserState, id: &str) {
        for _ in 0..20 {
            if act_focused_id(b).as_deref() == Some(id) {
                return;
            }
            press_tab(b);
        }
        panic!("Tab never reached #{id}");
    }

    /// One frame carrying `input` (no settle frame after it).
    fn act_key(b: &mut BrowserState, input: input::WindowInput) {
        let _ = b.display_list(800, 600, &input);
    }

    fn act_enter(b: &mut BrowserState) {
        act_key(
            b,
            input::WindowInput {
                enter_pressed: true,
                ..input::WindowInput::default()
            },
        );
    }

    fn act_space(b: &mut BrowserState) {
        act_key(
            b,
            input::WindowInput {
                typed: " ".into(),
                ..input::WindowInput::default()
            },
        );
    }

    /// A mouse press + release on the middle of `#id`.
    fn act_click(b: &mut BrowserState, id: &str) {
        let at = act_js(
            b,
            &format!(
                "var r = document.getElementById('{id}').getBoundingClientRect(); \
                 (r.left + 4) + ',' + (r.top + r.height / 2)"
            ),
        );
        let (x, y) = at.trim_matches('"').split_once(',').unwrap();
        click_at(b, x.parse().unwrap(), y.parse().unwrap());
    }

    fn act_url(b: &BrowserState) -> String {
        b.current_url
            .as_ref()
            .map(|u| u.to_string())
            .unwrap_or_default()
    }

    fn act_checked(b: &mut BrowserState, id: &str) -> bool {
        act_js(
            b,
            &format!("document.getElementById('{id}').getAttribute('checked') !== null"),
        ) == "true"
    }

    /// Counts `submit` on `#f` (prevented — no navigation) and `click` on
    /// every element with an id, into `log`.
    const ACT_LOG: &str = "<script>var log = []; var submits = 0; \
        var f = document.getElementById('f'); \
        if (f) f.addEventListener('submit', function (e) { submits++; e.preventDefault(); }); \
        document.querySelectorAll('[id]').forEach(function (el) { \
          if (el.id !== 'f') el.addEventListener('click', function (e) { \
            if (e.currentTarget === e.target) log.push(el.id); }); });</script>";

    #[test]
    fn enter_on_focused_link_navigates() {
        let mut b = act_page(r##"<a id="l" href="#next">Next</a>"##);
        act_focus(&mut b, "l");
        act_enter(&mut b);
        assert!(act_url(&b).ends_with("#next"), "{}", act_url(&b));
    }

    #[test]
    fn enter_on_type_button_does_not_submit() {
        let mut b = act_page(&format!(
            r#"<form id="f"><button id="b" type="button">B</button></form>{ACT_LOG}"#
        ));
        act_focus(&mut b, "b");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "submits"), "0");
        assert_eq!(act_js(&mut b, "log.join()"), "\"b\"", "Enter clicks it");
    }

    #[test]
    fn enter_in_text_field_uses_form_default_button() {
        let mut b = act_page(&format!(
            concat!(
                r#"<form id="f"><input id="q" name="q"><input id="t" name="t">"#,
                r#"<button id="x" type="button">X</button><button id="s">Go</button></form>{}"#
            ),
            ACT_LOG
        ));
        act_focus(&mut b, "q");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"s\"");
        assert_eq!(act_js(&mut b, "submits"), "1");
        assert_eq!(act_focused_id(&b).as_deref(), Some("q"));
    }

    #[test]
    fn enter_on_checkbox_submits_implicitly() {
        let mut b = act_page(&format!(
            r#"<form id="f"><input id="c" type="checkbox"><button id="s">Go</button></form>{ACT_LOG}"#
        ));
        act_focus(&mut b, "c");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "submits"), "1");
        assert!(!act_checked(&mut b, "c"), "Enter doesn't tick it");
    }

    #[test]
    fn mouse_click_on_input_submit_submits() {
        let mut b = act_page(&format!(
            r#"<form id="f"><input id="s" type="submit" value="Go"></form>{ACT_LOG}"#
        ));
        act_click(&mut b, "s");
        assert_eq!(act_js(&mut b, "submits"), "1");
    }

    #[test]
    fn disabled_default_button_blocks_implicit_submission() {
        let mut b = act_page(&format!(
            concat!(
                r#"<form id="f"><input id="q"><button id="a" disabled>A</button>"#,
                r#"<button id="z">Z</button></form>{}"#
            ),
            ACT_LOG
        ));
        act_focus(&mut b, "q");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "submits"), "0");
        assert_eq!(act_js(&mut b, "log.join()"), "\"\"", "no next button");
    }

    #[test]
    fn form_attribute_control_is_default_button() {
        let mut b = act_page(&format!(
            concat!(
                r#"<button id="s" form="f">Go</button>"#,
                r#"<form id="f"><input id="q"><input id="r"><button id="late">Late</button></form>{}"#
            ),
            ACT_LOG
        ));
        act_focus(&mut b, "q");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"s\"");
        assert_eq!(act_js(&mut b, "submits"), "1");
    }

    #[test]
    fn space_toggles_focused_checkbox_without_editing_value() {
        let mut b = act_page(concat!(
            r#"<input id="c" type="checkbox" value="yes">"#,
            "<script>var changes = 0; document.getElementById('c')",
            ".addEventListener('change', function () { changes++; });</script>"
        ));
        act_focus(&mut b, "c");
        act_space(&mut b);
        assert!(act_checked(&mut b, "c"));
        assert_eq!(
            act_js(&mut b, "document.getElementById('c').value"),
            "\"yes\""
        );
        assert_eq!(act_js(&mut b, "changes"), "1");
    }

    #[test]
    fn typed_text_does_not_edit_checkbox_value() {
        let mut b = act_page(
            r#"<input id="c" type="checkbox" value="yes"><input id="s" type="submit" value="Go">"#,
        );
        for id in ["c", "s"] {
            act_focus(&mut b, id);
            act_key(
                &mut b,
                input::WindowInput {
                    typed: "ab".into(),
                    ..input::WindowInput::default()
                },
            );
        }
        assert_eq!(
            act_js(&mut b, "document.getElementById('c').value"),
            "\"yes\""
        );
        assert_eq!(
            act_js(&mut b, "document.getElementById('s').value"),
            "\"Go\""
        );
    }

    #[test]
    fn keyup_prevent_default_blocks_space_activation() {
        let mut b = act_page(concat!(
            r#"<input id="c" type="checkbox">"#,
            "<script>document.getElementById('c').addEventListener('keyup', ",
            "function (e) { e.preventDefault(); });</script>"
        ));
        act_focus(&mut b, "c");
        act_space(&mut b);
        assert!(!act_checked(&mut b, "c"));
    }

    #[test]
    fn keypress_prevent_default_blocks_enter_activation() {
        let mut b = act_page(concat!(
            r##"<a id="l" href="#next">Next</a>"##,
            "<script>var presses = 0; document.getElementById('l').addEventListener('keypress', ",
            "function (e) { presses++; if (e.key === 'Enter') e.preventDefault(); });</script>"
        ));
        act_focus(&mut b, "l");
        act_enter(&mut b);
        assert_eq!(act_js(&mut b, "presses"), "1", "keypress fires for Enter");
        assert!(!act_url(&b).contains('#'), "{}", act_url(&b));
    }

    #[test]
    fn keyboard_activation_does_not_move_focus() {
        let mut b = act_page(concat!(
            r#"<label id="lab" for="c">Agree</label><input id="c" type="checkbox">"#,
            r#"<button id="b">B</button>"#,
            "<script>var seen = ''; document.getElementById('b').addEventListener('click', ",
            "function (e) { seen = e.detail + ',' + e.clientX + ',' + e.clientY; });</script>"
        ));
        act_focus(&mut b, "b");
        act_space(&mut b);
        assert_eq!(act_focused_id(&b).as_deref(), Some("b"));
        assert_eq!(act_js(&mut b, "seen"), "\"0,0,0\"");
    }

    #[test]
    fn checkbox_click_handler_sees_new_checked_and_cancel_reverts() {
        let mut b = act_page(concat!(
            r#"<input id="c" type="checkbox">"#,
            "<script>var seen = null; var changes = 0; var c = document.getElementById('c');",
            "c.addEventListener('click', function (e) { seen = this.checked; e.preventDefault(); });",
            "c.addEventListener('change', function () { changes++; });</script>"
        ));
        act_click(&mut b, "c");
        assert_eq!(act_js(&mut b, "seen"), "true", "toggled before the click");
        assert!(!act_checked(&mut b, "c"), "the cancel reverted it");
        assert_eq!(act_js(&mut b, "changes"), "0");
    }

    #[test]
    fn element_click_runs_sync_part_in_js_and_navigates_after_return() {
        let mut b = act_page(r##"<a id="l" href="#next">Next</a>"##);
        let log = act_js(
            &mut b,
            "var log = []; var a = document.getElementById('l'); \
             a.addEventListener('click', function () { log.push('click:' + location.hash); }); \
             a.click(); log.push('after:' + location.hash); log.join()",
        );
        assert_eq!(log, "\"click:,after:\"", "the click ran inside the call");
        assert!(!act_url(&b).contains('#'), "nothing moved yet");
        frame(&mut b);
        assert!(act_url(&b).ends_with("#next"), "{}", act_url(&b));
    }

    #[test]
    fn element_click_inside_script_does_not_reenter_runtime() {
        let mut b = act_page(concat!(
            r#"<input id="c" type="checkbox"><label id="lab" for="c">Agree</label>"#,
            "<script>var clicks = 0; var changes = 0; var c = document.getElementById('c');",
            // A handler that clicks its own element again (ignored — the
            // click is in progress) and one that clicks a label.
            "c.addEventListener('click', function () { clicks++; c.click(); });",
            "c.addEventListener('change', function () { changes++; });</script>"
        ));
        act_js(&mut b, "document.getElementById('lab').click()");
        assert_eq!(act_js(&mut b, "clicks"), "1");
        assert_eq!(act_js(&mut b, "changes"), "1");
        assert!(act_checked(&mut b, "c"));
        frame(&mut b);
    }

    #[test]
    fn script_click_navigation_outside_allowlist_is_blocked_in_person_frame() {
        let mut b = act_page(r#"<a id="away" href="http://elsewhere.test/">Away</a>"#);
        b.agent_policy.allow_origins = vec!["http://127.0.0.1:9".into()];
        act_js(
            &mut b,
            "requestAnimationFrame(function () { document.getElementById('away').click(); })",
        );
        b.take_policy_events();
        let address = b.address_input.clone();
        // A person's frame (from_agent false): the page's rAF clicks the link.
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((400.0, CHROME_HEIGHT + 300.0)),
                ..input::WindowInput::default()
            },
        );
        let events = b.take_policy_events();
        assert!(
            events
                .iter()
                .any(|e| e.action.target.host == "elsewhere.test"
                    && e.decision == mb_runtime::state::policy::PolicyDecision::Blocked),
            "{events:?}"
        );
        assert_eq!(b.address_input, address, "no load started");
    }

    #[test]
    fn radio_click_cancel_restores_previous() {
        let mut b = act_page(concat!(
            r#"<input id="a" type="radio" name="p" checked><input id="r" type="radio" name="p">"#,
            "<script>var seen = null; document.getElementById('r').addEventListener('click', ",
            "function (e) { seen = this.checked + ',' + document.getElementById('a').checked; ",
            "e.preventDefault(); });</script>"
        ));
        act_click(&mut b, "r");
        assert_eq!(act_js(&mut b, "seen"), "\"true,false\"");
        assert!(act_checked(&mut b, "a"), "restored");
        assert!(!act_checked(&mut b, "r"));
    }

    #[test]
    fn label_click_fires_second_click_on_control() {
        let mut b = act_page(&format!(
            r#"<label id="lab" for="c">Agree</label><input id="c" type="checkbox">{ACT_LOG}"#
        ));
        act_click(&mut b, "lab");
        assert_eq!(act_js(&mut b, "log.join()"), "\"lab,c\"");
        assert!(act_checked(&mut b, "c"));
    }

    fn act_has_box(b: &BrowserState, id: &str) -> bool {
        frame_value(b, id, "display").is_some() || {
            fn walk(bx: &layout::LayoutBox, id: &str) -> bool {
                let own = match &bx.box_type {
                    layout::BoxType::BlockNode(n)
                    | layout::BoxType::FlexNode(n)
                    | layout::BoxType::GridNode(n)
                    | layout::BoxType::TableNode(n) => matches!(
                        &n.node_type,
                        mb_runtime::dom::NodeType::Element(e)
                            if e.attributes.get("id").is_some_and(|v| v == id)
                    ),
                    layout::BoxType::AnonymousBlock => false,
                };
                own || bx.children.iter().any(|c| walk(c, id))
            }
            b.current_view().is_some_and(|v| walk(&v.layout_root, id))
        }
    }

    #[test]
    fn details_hides_content_until_summary_activates() {
        let mut b = act_page(
            r##"<details id="d"><summary id="s">More</summary>Loose text<a id="adv" href="#adv">Advanced</a></details>"##,
        );
        assert!(act_has_box(&b, "s"));
        assert!(!act_has_box(&b, "adv"), "closed: only the summary");
        act_click(&mut b, "s");
        assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "true");
        frame(&mut b);
        assert!(act_has_box(&b, "adv"));
        // The summary is focusable; Enter on it closes the details again.
        act_focus(&mut b, "s");
        act_enter(&mut b);
        frame(&mut b);
        assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "false");
        assert!(!act_has_box(&b, "adv"));
    }

    #[test]
    fn details_content_stays_hidden_against_author_display() {
        let b = act_page_css(
            r##"<details id="d"><summary id="s">More</summary><a id="adv" href="#adv">Advanced</a></details>"##,
            "#adv { display: block !important; } details > * { display: block !important; }",
        );
        assert!(act_has_box(&b, "s"));
        assert!(!act_has_box(&b, "adv"));
    }

    #[test]
    fn toggle_event_coalesces_and_fires_on_attribute_change() {
        let mut b = act_page(concat!(
            r#"<details id="d"><summary>More</summary><p>Body</p></details>"#,
            "<script>var log = []; document.getElementById('d').addEventListener('toggle', ",
            "function (e) { log.push(e.oldState + '>' + e.newState); });</script>"
        ));
        let during = act_js(
            &mut b,
            "var d = document.getElementById('d'); d.open = true; d.removeAttribute('open'); \
             d.setAttribute('open', ''); log.length",
        );
        assert_eq!(during, "0", "a later task");
        frame(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"closed>open\"");
        act_js(&mut b, "document.getElementById('d').open = false");
        frame(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"closed>open,open>closed\"");
    }

    #[test]
    fn link_inside_summary_does_not_toggle() {
        let mut b = act_page(
            r##"<details id="d"><summary id="s"><a id="in" href="#in">Inner</a></summary><p>Body</p></details>"##,
        );
        act_click(&mut b, "in");
        assert_eq!(act_js(&mut b, "document.getElementById('d').open"), "false");
        assert!(act_url(&b).ends_with("#in"), "{}", act_url(&b));
    }

    // ---- compat round 5 step 1b: pointer events, release-frame click ----

    /// Three stacked 40px boxes: `#o` holds `#a` and `#b`; `#c` sits below
    /// it. Every pointer / mouse / click event at its own target is logged
    /// as `type:id`.
    const PTR_PAGE: &str = concat!(
        r#"<div id="o"><div id="a">A</div><div id="b">B</div></div><div id="c">C</div>"#,
        "<script>var log = []; var types = ['pointerover','pointerenter','pointermove',",
        "'pointerdown','pointerup','pointerout','pointerleave','mouseover','mouseenter',",
        "'mousemove','mousedown','mouseup','mouseout','mouseleave','click'];",
        "['o','a','b','c'].forEach(function (id) { var el = document.getElementById(id);",
        "types.forEach(function (t) { el.addEventListener(t, function (e) {",
        "if (e.target === e.currentTarget) log.push(t + ':' + id); }); }); });",
        "function take() { var out = log.join(' '); log = []; return out; }</script>"
    );
    const PTR_CSS: &str = "#a, #b, #c { height: 40px; margin: 0; }";

    fn ptr_page(extra: &str) -> BrowserState {
        act_page_css(&format!("{PTR_PAGE}{extra}"), PTR_CSS)
    }

    /// The viewport point (page area) in the middle of `#id`.
    fn ptr_point(b: &mut BrowserState, id: &str) -> (f32, f32) {
        let at = act_js(
            b,
            &format!(
                "var r = document.getElementById('{id}').getBoundingClientRect(); \
                 (r.left + 10) + ',' + (r.top + r.height / 2)"
            ),
        );
        let (x, y) = at.trim_matches('"').split_once(',').unwrap();
        (x.parse().unwrap(), y.parse().unwrap())
    }

    /// One frame with the pointer at page point `at` (`None` = no pointer).
    fn ptr_frame(
        b: &mut BrowserState,
        at: Option<(f32, f32)>,
        pressed: bool,
        held: bool,
        from_agent: bool,
    ) {
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: at.map(|(x, y)| (x, y + CHROME_HEIGHT)),
                left_mouse_pressed: pressed,
                left_mouse_held: held,
                from_agent,
                ..input::WindowInput::default()
            },
        );
    }

    fn take_log(b: &mut BrowserState) -> String {
        act_js(b, "take()").trim_matches('"').to_string()
    }

    #[test]
    fn pointer_and_mouse_events_fire_in_spec_order() {
        let mut b = ptr_page("");
        let (a, bb) = (ptr_point(&mut b, "a"), ptr_point(&mut b, "b"));
        ptr_frame(&mut b, Some(a), false, false, false);
        assert_eq!(
            take_log(&mut b),
            "pointerover:a mouseover:a pointerenter:o mouseenter:o pointerenter:a mouseenter:a \
             pointermove:a mousemove:a"
        );
        ptr_frame(&mut b, Some(bb), false, false, false);
        assert_eq!(
            take_log(&mut b),
            "pointerout:a mouseout:a pointerleave:a mouseleave:a pointerover:b mouseover:b \
             pointerenter:b mouseenter:b pointermove:b mousemove:b"
        );
        ptr_frame(&mut b, Some(bb), true, true, false);
        assert_eq!(take_log(&mut b), "pointerdown:b mousedown:b");
        ptr_frame(&mut b, Some(bb), false, false, false);
        assert_eq!(take_log(&mut b), "pointerup:b mouseup:b click:b");
        // No move, nothing new: no events.
        ptr_frame(&mut b, Some(bb), false, false, false);
        assert_eq!(take_log(&mut b), "");
        // Off the page (over the chrome): out / leave all the way up.
        ptr_frame(&mut b, Some((10.0, -20.0)), false, false, false);
        assert_eq!(
            take_log(&mut b),
            "pointerout:b mouseout:b pointerleave:b mouseleave:b pointerleave:o mouseleave:o"
        );
    }

    #[test]
    fn mouseleave_does_not_bubble() {
        let mut b = ptr_page(concat!(
            "<script>var leaves = 0; document.getElementById('o')",
            ".addEventListener('mouseleave', function () { leaves++; });</script>"
        ));
        let (a, bb, c) = (
            ptr_point(&mut b, "a"),
            ptr_point(&mut b, "b"),
            ptr_point(&mut b, "c"),
        );
        ptr_frame(&mut b, Some(a), false, false, false);
        ptr_frame(&mut b, Some(bb), false, false, false);
        assert_eq!(act_js(&mut b, "leaves"), "0", "a's leave stays on a");
        ptr_frame(&mut b, Some(c), false, false, false);
        assert_eq!(act_js(&mut b, "leaves"), "1", "leaving o itself");
    }

    #[test]
    fn pointerdown_prevent_default_suppresses_mouse_events_not_click() {
        let mut b = ptr_page(concat!(
            r#"<button id="btn">Go</button>"#,
            "<script>var btn = document.getElementById('btn');",
            "['pointerdown','mousedown','mouseup','click'].forEach(function (t) {",
            "btn.addEventListener(t, function (e) { log.push(t + ':btn');",
            "if (t === 'pointerdown') e.preventDefault(); }); });</script>"
        ));
        let at = ptr_point(&mut b, "btn");
        ptr_frame(&mut b, Some(at), false, false, false);
        take_log(&mut b);
        ptr_frame(&mut b, Some(at), true, true, false);
        ptr_frame(&mut b, Some(at), false, false, false);
        assert_eq!(take_log(&mut b), "pointerdown:btn click:btn");
        // Focus still moves (to the hit — the button's text, as a click
        // always focused the hit path).
        let focused = b.focused_element().expect("focus moved");
        let document = b.parsed_document.borrow();
        let element = match document.element_data(focused) {
            Some(_) => focused,
            None => document.get(focused).and_then(|n| n.parent).unwrap(),
        };
        assert_eq!(
            document
                .element_data(element)
                .and_then(|e| e.attributes.get("id"))
                .map(String::as_str),
            Some("btn")
        );
    }

    #[test]
    fn mousedown_prevent_default_keeps_focus() {
        let mut b = ptr_page(concat!(
            r#"<input id="t"><button id="btn">Go</button>"#,
            "<script>var clicks = 0; var btn = document.getElementById('btn');",
            "btn.addEventListener('mousedown', function (e) { e.preventDefault(); });",
            "btn.addEventListener('click', function () { clicks++; });</script>"
        ));
        act_focus(&mut b, "t");
        let at = ptr_point(&mut b, "btn");
        ptr_frame(&mut b, Some(at), true, true, false);
        ptr_frame(&mut b, Some(at), false, false, false);
        assert_eq!(act_focused_id(&b).as_deref(), Some("t"));
        assert_eq!(act_js(&mut b, "clicks"), "1");
    }

    #[test]
    fn click_goes_to_common_ancestor_when_mousedown_moves_dom() {
        let mut b = ptr_page(concat!(
            "<script>document.getElementById('a').addEventListener('mousedown', ",
            "function () { this.style.display = 'none'; });</script>"
        ));
        let a = ptr_point(&mut b, "a");
        ptr_frame(&mut b, Some(a), false, false, false);
        ptr_frame(&mut b, Some(a), true, true, false);
        take_log(&mut b);
        // #b moved up under the pointer: mouseup there, click on #o.
        ptr_frame(&mut b, Some(a), false, false, false);
        let log = take_log(&mut b);
        assert!(log.ends_with("pointerup:b mouseup:b click:o"), "{log}");
    }

    #[test]
    fn click_fires_on_release_frame() {
        let mut b = ptr_page("");
        let a = ptr_point(&mut b, "a");
        ptr_frame(&mut b, Some(a), false, false, false);
        take_log(&mut b);
        ptr_frame(&mut b, Some(a), true, true, false);
        assert!(!take_log(&mut b).contains("click"), "not on the press");
        ptr_frame(&mut b, Some(a), false, true, false);
        assert!(!take_log(&mut b).contains("click"), "not while held");
        ptr_frame(&mut b, Some(a), false, false, false);
        assert_eq!(take_log(&mut b), "pointerup:a mouseup:a click:a");
    }

    #[test]
    fn drag_release_on_other_element_clicks_common_ancestor() {
        let mut b = ptr_page("");
        let (a, bb) = (ptr_point(&mut b, "a"), ptr_point(&mut b, "b"));
        ptr_frame(&mut b, Some(a), true, true, false);
        ptr_frame(&mut b, Some(bb), false, true, false);
        take_log(&mut b);
        ptr_frame(&mut b, Some(bb), false, false, false);
        assert_eq!(take_log(&mut b), "pointerup:b mouseup:b click:o");
    }

    #[test]
    fn cross_provenance_release_does_not_click() {
        let mut b = ptr_page("");
        let a = ptr_point(&mut b, "a");
        ptr_frame(&mut b, Some(a), true, true, false);
        take_log(&mut b);
        // An agent frame while the person holds the button: the press is
        // dropped — mouseup on its target, no click.
        ptr_frame(&mut b, Some(a), false, false, true);
        let log = take_log(&mut b);
        assert!(!log.contains("click"), "{log}");
        assert!(log.contains("mouseup:a"), "{log}");
        // The person's own release afterwards doesn't click either.
        ptr_frame(&mut b, Some(a), false, false, false);
        assert!(!take_log(&mut b).contains("click"));
    }

    #[test]
    fn release_outside_page_does_not_click() {
        let mut b = ptr_page("");
        let a = ptr_point(&mut b, "a");
        for release in [Some((10.0, -20.0)), None] {
            ptr_frame(&mut b, Some(a), true, true, false);
            ptr_frame(&mut b, release, false, false, false);
            let log = take_log(&mut b);
            assert!(!log.contains("click"), "{release:?}: {log}");
        }
    }

    #[test]
    fn chrome_buttons_still_act_on_press() {
        let mut b = ptr_page("");
        let menu = menu_button_rect(800.0);
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((menu.x + 4.0, menu.y + 4.0)),
                left_mouse_pressed: true,
                left_mouse_held: true,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(b.status_text, "menu (todo)", "acted on the press frame");
    }

    // ---- compat round 5 step 1c: element scrolling ----

    /// `#outer` (100px, auto) holds 280px of content (range 180): `#inner`
    /// (60px, auto, 200px of content with `#deep` at 150px) after 20px,
    /// then `#mid` at 240px. `#hid` (50px, hidden) below; then 2000px of page.
    const SCR_PAGE: &str = concat!(
        r#"<div id="outer"><div id="pad"></div>"#,
        r##"<div id="inner"><div id="gap"></div><a id="deep" href="#deep">Deep</a></div>"##,
        r##"<a id="mid" href="#mid">Mid</a></div>"##,
        r#"<div id="hid"><div id="hidfill">x</div></div><div id="tail"></div>"#
    );
    const SCR_CSS: &str = concat!(
        "#outer { height: 100px; overflow: auto; } #pad { height: 20px; } ",
        "#inner { height: 60px; overflow: auto; } #gap { height: 150px; } ",
        "#deep { height: 50px; } #mid { margin-top: 160px; height: 40px; } ",
        "#hid { height: 50px; overflow: hidden; } #hidfill { height: 200px; } ",
        "#tail { height: 2000px; }"
    );

    fn scr_page(extra: &str) -> BrowserState {
        act_page_css(&format!("{SCR_PAGE}{extra}"), SCR_CSS)
    }

    fn scr_node(b: &BrowserState, id: &str) -> mb_runtime::dom::NodeId {
        let document = b.parsed_document.borrow();
        let mut stack = document.roots().to_vec();
        while let Some(n) = stack.pop() {
            if document
                .element_data(n)
                .is_some_and(|e| e.attributes.get("id").is_some_and(|v| v == id))
            {
                return n;
            }
            if let Some(node) = document.get(n) {
                stack.extend(node.children.iter().copied());
            }
        }
        panic!("no #{id}")
    }

    fn scr_top(b: &mut BrowserState, id: &str) -> f32 {
        act_js(b, &format!("document.getElementById('{id}').scrollTop"))
            .parse()
            .unwrap()
    }

    fn wheel_at(b: &mut BrowserState, at: (f32, f32), ticks: f32) {
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                mouse_position: Some((at.0, at.1 + CHROME_HEIGHT)),
                scroll_y: -ticks,
                ..input::WindowInput::default()
            },
        );
    }

    #[test]
    fn wheel_scrolls_innermost_container_and_latches() {
        let mut b = scr_page("");
        let at = ptr_point(&mut b, "inner");
        wheel_at(&mut b, at, 1.0);
        assert_eq!(scr_top(&mut b, "inner"), 24.0);
        assert_eq!(scr_top(&mut b, "outer"), 0.0);
        assert_eq!(b.scroll_offset, 0.0);
        // inner's range is 200 - 60 = 140: it ends, and only then the next
        // wheel goes outward — one box per frame.
        for _ in 0..5 {
            wheel_at(&mut b, at, 1.0);
        }
        assert_eq!(scr_top(&mut b, "inner"), 140.0);
        assert_eq!(scr_top(&mut b, "outer"), 0.0);
        wheel_at(&mut b, at, 1.0);
        assert_eq!(scr_top(&mut b, "inner"), 140.0);
        assert_eq!(scr_top(&mut b, "outer"), 24.0);
        assert_eq!(b.scroll_offset, 0.0);
    }

    #[test]
    fn wheel_does_not_scroll_overflow_hidden() {
        let mut b = scr_page("");
        let at = ptr_point(&mut b, "hid");
        wheel_at(&mut b, at, 1.0);
        assert_eq!(scr_top(&mut b, "hid"), 0.0);
        assert_eq!(b.scroll_offset, 24.0, "the page took it");
        // A script still scrolls it (CSSOM View: hidden is a scroll box).
        act_js(&mut b, "document.getElementById('hid').scrollTop = 30");
        assert_eq!(scr_top(&mut b, "hid"), 30.0);
    }

    #[test]
    fn scroll_does_not_rebuild_style_or_layout() {
        let mut b = scr_page("");
        frame(&mut b);
        let before = b.current_view().unwrap();
        // A script's scroll, then an agent scroll move: no pointer, so
        // nothing else (`:hover`) can ask for a rebuild.
        act_js(&mut b, "document.getElementById('outer').scrollTop = 80");
        frame(&mut b);
        let outer = scr_node(&b, "outer");
        let generation = b.document_generation();
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                scroll_moves: vec![input::ScrollMove {
                    target: input::ScrollMoveTarget::Box(outer),
                    y: 150.0,
                }],
                scroll_moves_generation: generation,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(b.element_scroll().offset(outer), (0.0, 150.0));
        let after = b.current_view().unwrap();
        assert!(
            std::rc::Rc::ptr_eq(&before, &after),
            "the cached view (style + layout + paint) was reused"
        );
    }

    #[test]
    fn scroll_top_is_clamped_and_fires_scroll_before_raf() {
        let mut b = scr_page(concat!(
            "<script>var log = []; var o = document.getElementById('outer');",
            "o.addEventListener('scroll', function (e) { log.push('scroll:' + e.bubbles); });",
            "document.addEventListener('scroll', function () { log.push('doc'); });</script>"
        ));
        let read = act_js(
            &mut b,
            "o.scrollTop = 9999; requestAnimationFrame(function () { log.push('raf'); }); \
             o.scrollTop",
        );
        assert_eq!(read, "180", "clamped to 280 - 100 at once");
        assert_eq!(act_js(&mut b, "log.join()"), "\"\"", "the event is async");
        frame(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"scroll:false,raf\"");
        frame(&mut b);
        assert_eq!(act_js(&mut b, "log.join()"), "\"scroll:false,raf\"", "once");
    }

    #[test]
    fn hit_test_and_link_follow_container_scroll() {
        let mut b = scr_page("");
        // #mid sits at 240px inside a 100px box: out of view until scrolled.
        act_js(&mut b, "document.getElementById('outer').scrollTop = 180");
        frame(&mut b);
        let at = ptr_point(&mut b, "mid");
        let outer_top = act_js(
            &mut b,
            "document.getElementById('outer').getBoundingClientRect().top",
        )
        .parse::<f32>()
        .unwrap();
        assert!(at.1 > outer_top && at.1 < outer_top + 100.0, "{at:?}");
        ptr_frame(&mut b, Some(at), true, true, false);
        ptr_frame(&mut b, Some(at), false, false, false);
        assert!(act_url(&b).ends_with("#mid"), "{}", act_url(&b));
    }

    #[test]
    fn bounding_client_rect_follows_container_scroll() {
        let mut b = scr_page("");
        let top = |b: &mut BrowserState, id: &str| -> f32 {
            act_js(
                b,
                &format!("document.getElementById('{id}').getBoundingClientRect().top"),
            )
            .parse()
            .unwrap()
        };
        let (deep, mid) = (top(&mut b, "deep"), top(&mut b, "mid"));
        act_js(&mut b, "document.getElementById('outer').scrollTop = 30");
        act_js(&mut b, "document.getElementById('inner').scrollTop = 40");
        assert_eq!(top(&mut b, "mid"), mid - 30.0, "read right after the write");
        assert_eq!(top(&mut b, "deep"), deep - 70.0, "both containers");
        frame(&mut b);
        assert_eq!(top(&mut b, "deep"), deep - 70.0);
    }

    #[test]
    fn window_scroll_to_moves_page() {
        let mut b = scr_page(concat!(
            "<script>var pageScrolls = 0; window.addEventListener('scroll', ",
            "function () { pageScrolls++; });</script>"
        ));
        act_js(&mut b, "window.scrollTo(0, 300)");
        assert_eq!(act_js(&mut b, "window.scrollY"), "300");
        frame(&mut b);
        assert_eq!(b.scroll_offset, 300.0);
        assert_eq!(act_js(&mut b, "pageScrolls"), "1");
        act_js(&mut b, "window.scrollBy(0, -100)");
        frame(&mut b);
        assert_eq!(b.scroll_offset, 200.0);
        assert_eq!(act_js(&mut b, "window.pageYOffset"), "200");
        // (`documentElement.scrollTop` is the page too — this fragment
        // page has no `<html>`; the agent test page checks it.)
    }

    #[test]
    fn scroll_plan_is_applied_in_one_frame() {
        let mut b = scr_page(
            "<script>var frames = 0; function tick() { frames++; requestAnimationFrame(tick); } requestAnimationFrame(tick);</script>",
        );
        let (outer, inner) = (scr_node(&b, "outer"), scr_node(&b, "inner"));
        let moves = vec![
            input::ScrollMove {
                target: input::ScrollMoveTarget::Box(inner),
                y: 100.0,
            },
            input::ScrollMove {
                target: input::ScrollMoveTarget::Box(outer),
                y: 50.0,
            },
            input::ScrollMove {
                target: input::ScrollMoveTarget::Viewport,
                y: 40.0,
            },
        ];
        // A plan for another document is dropped.
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                scroll_moves: moves.clone(),
                scroll_moves_generation: b.document_generation() + 1,
                ..input::WindowInput::default()
            },
        );
        assert_eq!(b.element_scroll().offset(inner), (0.0, 0.0));
        let frames = act_js(&mut b, "frames");
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                scroll_moves: moves,
                scroll_moves_generation: b.document_generation(),
                ..input::WindowInput::default()
            },
        );
        assert_eq!(b.element_scroll().offset(inner), (0.0, 100.0));
        assert_eq!(b.element_scroll().offset(outer), (0.0, 50.0));
        assert_eq!(b.scroll_offset, 40.0);
        let one = frames.parse::<u32>().unwrap() + 1;
        assert_eq!(act_js(&mut b, "frames"), one.to_string(), "one frame");
    }

    #[test]
    fn scroll_state_resets_on_new_document() {
        let mut b = scr_page("");
        act_js(&mut b, "document.getElementById('outer').scrollTop = 50");
        frame(&mut b);
        assert!(!b.element_scroll().is_empty());
        let html = b.document_html.clone();
        b.install_document(html, SCR_CSS.into(), HashMap::new());
        assert!(b.element_scroll().is_empty());
        frame(&mut b);
        assert_eq!(scr_top(&mut b, "outer"), 0.0);
    }

    #[test]
    fn scroll_offset_is_clamped_after_relayout() {
        let mut b = scr_page("");
        act_js(&mut b, "document.getElementById('outer').scrollTop = 180");
        frame(&mut b);
        assert_eq!(scr_top(&mut b, "outer"), 180.0);
        // The content shrinks to 150px: the range is 50 now.
        act_js(
            &mut b,
            "document.getElementById('mid').style.display = 'none'; \
             document.getElementById('inner').style.height = '60px'; \
             document.getElementById('pad').style.height = '90px'",
        );
        frame(&mut b);
        frame(&mut b);
        assert_eq!(scr_top(&mut b, "outer"), 50.0);
        let outer = scr_node(&b, "outer");
        assert_eq!(b.element_scroll().offset(outer), (0.0, 50.0));
        // A box that stops being a scroll container loses its offset.
        act_js(
            &mut b,
            "document.getElementById('outer').style.overflow = 'visible'",
        );
        frame(&mut b);
        frame(&mut b);
        assert_eq!(b.element_scroll().offset(outer), (0.0, 0.0));
    }

    #[test]
    fn non_finite_scroll_top_is_ignored() {
        let mut b = scr_page("");
        act_js(
            &mut b,
            "var o = document.getElementById('outer'); o.scrollTop = 50",
        );
        for bad in ["NaN", "Infinity", "-Infinity", "'x'"] {
            act_js(&mut b, &format!("o.scrollTop = {bad}"));
            assert_eq!(scr_top(&mut b, "outer"), 50.0, "{bad}");
        }
        act_js(&mut b, "o.scrollTo({ top: NaN }); window.scrollTo(0, NaN)");
        frame(&mut b);
        assert_eq!(scr_top(&mut b, "outer"), 50.0);
        assert_eq!(b.scroll_offset, 0.0);
    }

    // ---- compat round 5 step 4b: `position: fixed` / `sticky` (D6) ----

    /// The painted rects (window coordinates) of `color`'s solid fills in
    /// a frame's display list, groups included.
    fn painted_rects(commands: &[render::DisplayCommand], rgb: (u8, u8, u8)) -> Vec<layout::Rect> {
        let mut out = Vec::new();
        render::walk_commands(commands, &mut |c| {
            if let render::DisplayCommand::SolidRect(color, rect) = c
                && (color.r, color.g, color.b) == rgb
            {
                out.push(*rect);
            }
        });
        out
    }

    fn frame_list(b: &mut BrowserState) -> Vec<render::DisplayCommand> {
        b.display_list(800, 600, &input::WindowInput::default())
    }

    /// A click (press + release frames) at page point `at`, then what the
    /// document's click listener logged.
    fn click_log(b: &mut BrowserState, at: (f32, f32)) -> String {
        ptr_frame(b, Some(at), true, true, false);
        ptr_frame(b, Some(at), false, false, false);
        take_log(b)
    }

    const LOG_SCRIPT: &str = concat!(
        "<script>var log = []; function take() { var s = log.join(); log = []; return s; }",
        "document.addEventListener('click', function (e) { log.push(e.target.id); ",
        "e.preventDefault(); });</script>"
    );

    #[test]
    fn fixed_header_stays_on_screen_after_scroll() {
        let mut b = act_page_css(
            r#"<div id="hdr"></div><div id="tail"></div>"#,
            "#hdr { position: fixed; top: 0; left: 0; width: 800px; height: 40px; \
             background: #ff0000; } #tail { height: 3000px; }",
        );
        act_js(&mut b, "window.scrollTo(0, 500)");
        frame(&mut b);
        assert_eq!(b.scroll_offset, 500.0);
        let rects = painted_rects(&frame_list(&mut b), (255, 0, 0));
        assert_eq!(rects.len(), 1, "{rects:?}");
        assert_eq!(rects[0].y, CHROME_HEIGHT, "pinned to the page area's top");
        assert_eq!(rects[0].height, 40.0);
        // And `getBoundingClientRect` agrees (the viewport, not the page).
        let top = act_js(
            &mut b,
            "document.getElementById('hdr').getBoundingClientRect().top",
        );
        assert_eq!(top, "0");
    }

    #[test]
    fn fixed_cover_intercepts_click_after_scroll() {
        let mut b = act_page_css(
            &format!(
                r##"<div id="pad"></div><a id="t" href="#t">Target</a><div id="tail"></div>
                   <div id="cover"></div>{LOG_SCRIPT}"##
            ),
            "#pad { height: 1000px; } #tail { height: 3000px; } \
             #cover { position: fixed; top: 300px; left: 0; width: 800px; height: 300px; }",
        );
        // #t is at page y 1000. Scrolled to 500 it sits at viewport y 500 —
        // under the cover (viewport 300–600), wherever the page is.
        act_js(&mut b, "window.scrollTo(0, 500)");
        frame(&mut b);
        assert_eq!(click_log(&mut b, (20.0, 510.0)), "cover");
        // Scrolled to 800 it is at viewport 200, above the cover.
        act_js(&mut b, "window.scrollTo(0, 800)");
        frame(&mut b);
        assert_eq!(click_log(&mut b, (20.0, 210.0)), "t");
    }

    #[test]
    fn fixed_under_transform_scrolls_with_ancestor() {
        let mut b = act_page_css(
            r#"<div id="wrap"><div id="f"></div></div><div id="tail"></div>"#,
            "#wrap { margin-top: 100px; height: 50px; transform: translateX(0px); } \
             #f { position: fixed; top: 10px; left: 0; width: 100px; height: 20px; \
             background: #00ff00; } #tail { height: 3000px; }",
        );
        // The transformed #wrap is #f's containing block (CSS Transforms):
        // #f sits 10px into it (page y 110) and scrolls with the page.
        let rects = painted_rects(&frame_list(&mut b), (0, 255, 0));
        assert_eq!(rects.len(), 1, "{rects:?}");
        assert_eq!(rects[0].y, CHROME_HEIGHT + 110.0);
        act_js(&mut b, "window.scrollTo(0, 50)");
        frame(&mut b);
        let rects = painted_rects(&frame_list(&mut b), (0, 255, 0));
        assert_eq!(rects[0].y, CHROME_HEIGHT + 60.0, "moved with the page");
    }

    #[test]
    fn fixed_escapes_ancestor_overflow_clip() {
        let mut b = act_page_css(
            r#"<div id="clip"><div id="f"></div></div>
               <div id="tclip"><div id="g"></div></div><div id="tail"></div>"#,
            "#clip { overflow: hidden; width: 50px; height: 50px; position: relative; } \
             #f { position: fixed; top: 300px; left: 200px; width: 100px; height: 20px; \
             background: #0000ff; } \
             #tclip { overflow: hidden; width: 50px; height: 50px; transform: scale(1); } \
             #g { position: fixed; top: 300px; left: 400px; width: 100px; height: 20px; \
             background: #ff00ff; } #tail { height: 3000px; }",
        );
        act_js(&mut b, "window.scrollTo(0, 700)");
        frame(&mut b);
        let commands = frame_list(&mut b);
        // Viewport-fixed: out of #clip's overflow clip, at viewport y 300.
        let f = painted_rects(&commands, (0, 0, 255));
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!((f[0].x, f[0].y), (200.0, CHROME_HEIGHT + 300.0));
        // Under a transformed overflow box: that box is its containing
        // block, so its clip applies — #g lies outside it and doesn't show.
        let mut visible = Vec::new();
        render::walk_commands(&commands, &mut |c| {
            if let render::DisplayCommand::ClipGroup(clip, inner) = c {
                for r in painted_rects(inner, (255, 0, 255)) {
                    if layout::clip::intersect(r, *clip).is_some() {
                        visible.push(r);
                    }
                }
            }
        });
        assert!(visible.is_empty(), "#g is clipped: {visible:?}");
    }

    #[test]
    fn fixed_keeps_z_order_with_siblings() {
        let mut b = act_page_css(
            &format!(
                r#"<div id="hdr"></div><div id="low"></div><div id="high"></div>
                   <div id="tail"></div>{LOG_SCRIPT}"#
            ),
            "#hdr { position: fixed; top: 0; left: 0; width: 800px; height: 40px; z-index: 1; } \
             #low { position: relative; margin-top: 200px; width: 300px; height: 60px; } \
             #high { position: relative; z-index: 2; margin-top: -60px; margin-left: 400px; \
             width: 300px; height: 60px; } #tail { height: 3000px; }",
        );
        // Scrolled to 200, #low and #high (page 200–260) sit under the
        // header's band (viewport 0–40): the header covers #low (z auto)
        // and #high (z 2) covers the header — the painter's order, kept in
        // place (no separate top layer).
        act_js(&mut b, "window.scrollTo(0, 200)");
        frame(&mut b);
        assert_eq!(click_log(&mut b, (100.0, 20.0)), "hdr");
        assert_eq!(click_log(&mut b, (500.0, 20.0)), "high");
        assert_eq!(click_log(&mut b, (100.0, 50.0)), "low", "below the header");
    }

    const STICKY_CSS: &str = "#sc { height: 100px; overflow: auto; } \
        #pre { height: 30px; } #st { position: sticky; top: 0; height: 20px; \
        background: #123456; } #post { height: 300px; } \
        #sec { height: 80px; } #st2 { position: sticky; top: 0; height: 20px; \
        background: #654321; } #after { height: 400px; } #tail { height: 2000px; }";

    fn sticky_page(inner: &str) -> BrowserState {
        act_page_css(
            &format!(r#"<div id="sc">{inner}</div><div id="tail"></div>{LOG_SCRIPT}"#),
            STICKY_CSS,
        )
    }

    fn sc_top(b: &mut BrowserState) -> f32 {
        act_js(
            b,
            "document.getElementById('sc').getBoundingClientRect().top",
        )
        .parse()
        .unwrap()
    }

    #[test]
    fn sticky_sticks_within_scroll_container() {
        let mut b = sticky_page(r#"<div id="pre"></div><div id="st"></div><div id="post"></div>"#);
        let top = sc_top(&mut b);
        // At rest: in flow, 30px into the box.
        let rects = painted_rects(&frame_list(&mut b), (0x12, 0x34, 0x56));
        assert_eq!(rects[0].y, CHROME_HEIGHT + top + 30.0);
        act_js(&mut b, "document.getElementById('sc').scrollTop = 100");
        frame(&mut b);
        let rects = painted_rects(&frame_list(&mut b), (0x12, 0x34, 0x56));
        assert_eq!(rects.len(), 1, "{rects:?}");
        assert_eq!(rects[0].y, CHROME_HEIGHT + top, "stuck to the box's top");
        assert_eq!(click_log(&mut b, (20.0, top + 10.0)), "st");
        let st_top = act_js(
            &mut b,
            "document.getElementById('st').getBoundingClientRect().top",
        );
        assert_eq!(st_top.parse::<f32>().unwrap(), top);
    }

    #[test]
    fn sticky_is_clamped_to_containing_block() {
        let mut b =
            sticky_page(r#"<div id="sec"><div id="st2"></div></div><div id="after"></div>"#);
        let top = sc_top(&mut b);
        // Scrolled 40: the section (content 0–80) still holds the sticky.
        act_js(&mut b, "document.getElementById('sc').scrollTop = 40");
        frame(&mut b);
        let rects = painted_rects(&frame_list(&mut b), (0x65, 0x43, 0x21));
        assert_eq!(rects[0].y, CHROME_HEIGHT + top, "stuck");
        // Scrolled 150: it stops at the section's bottom (content 60–80),
        // i.e. 90px above the box's top — out of view, not a false cover.
        act_js(&mut b, "document.getElementById('sc').scrollTop = 150");
        frame(&mut b);
        let rects = painted_rects(&frame_list(&mut b), (0x65, 0x43, 0x21));
        assert_eq!(rects[0].y, CHROME_HEIGHT + top - 90.0, "clamped");
        assert_eq!(click_log(&mut b, (20.0, top + 10.0)), "after");
    }

    #[test]
    fn page_scroll_with_fixed_does_not_rebuild_layout() {
        let mut b = act_page_css(
            r#"<div id="hdr"></div><div id="tail"></div>"#,
            "#hdr { position: fixed; top: 0; height: 40px; width: 800px; } \
             #side { position: sticky; top: 0; } #tail { height: 3000px; }",
        );
        frame(&mut b);
        let before = b.current_view().unwrap();
        act_js(&mut b, "window.scrollTo(0, 300)");
        frame(&mut b);
        let _ = frame_list(&mut b);
        assert_eq!(b.scroll_offset, 300.0);
        let after = b.current_view().unwrap();
        assert!(
            std::rc::Rc::ptr_eq(&before, &after),
            "the cached view (style + layout + paint) was reused"
        );
    }

    // ---- compat round 5 step 1e: IME (D8) ----

    /// A search form: `#q` (text), `#pw` (password), a submit button, and
    /// every keyboard / composition / input event on `#q` / `#pw` logged as
    /// `type[:data]`, plus `submits`.
    const IME_PAGE: &str = concat!(
        r#"<form id="f"><input id="q" name="q"><input id="pw" type="password">"#,
        r#"<button id="go">Go</button></form>"#,
        "<script>var log = []; var submits = 0; ['q','pw'].forEach(function (id) {",
        "var el = document.getElementById(id);",
        "el.addEventListener('keydown', function (e) { log.push('keydown:' + e.key + ':' + e.keyCode + ':' + e.isComposing); });",
        "['compositionstart','compositionupdate','compositionend'].forEach(function (t) {",
        "el.addEventListener(t, function (e) { log.push(t + ':' + e.data); }); });",
        "['beforeinput','input'].forEach(function (t) {",
        "el.addEventListener(t, function (e) { log.push(t + ':' + (e.data == null ? '' : e.data) + ':' + e.isComposing); }); });",
        "}); document.getElementById('f').addEventListener('submit', function (e) { submits++; e.preventDefault(); });",
        "function take() { var out = log.join(' '); log = []; return out; }</script>"
    );

    fn ime_page() -> BrowserState {
        let mut b = act_page(IME_PAGE);
        act_focus(&mut b, "q");
        b
    }

    fn ime_frame(b: &mut BrowserState, ime: Vec<input::ImeEvent>, enter: bool) {
        act_key(
            b,
            input::WindowInput {
                ime,
                enter_pressed: enter,
                ..input::WindowInput::default()
            },
        );
    }

    fn pre(text: &str) -> input::ImeEvent {
        input::ImeEvent::Preedit(text.into(), Some((text.len(), text.len())))
    }

    fn commit(text: &str) -> input::ImeEvent {
        input::ImeEvent::Commit(text.into())
    }

    fn q_value(b: &mut BrowserState) -> String {
        act_js(b, "document.getElementById('q').value")
            .trim_matches('"')
            .to_string()
    }

    #[test]
    fn ime_preedit_enters_value_with_composition_events() {
        let mut b = ime_page();
        take_log(&mut b);
        ime_frame(&mut b, vec![pre("ㅇ")], false);
        assert_eq!(q_value(&mut b), "ㅇ", "the composing text is in the value");
        assert_eq!(
            take_log(&mut b),
            "keydown:Process:229:false compositionstart: compositionupdate:ㅇ \
             beforeinput:ㅇ:true input:ㅇ:true"
        );
        ime_frame(&mut b, vec![pre("아")], false);
        assert_eq!(q_value(&mut b), "아", "replaced, not appended");
        assert_eq!(
            take_log(&mut b),
            "keydown:Process:229:true compositionupdate:아 beforeinput:아:true input:아:true"
        );
    }

    #[test]
    fn ime_commit_and_preedit_in_one_frame_are_both_applied() {
        // Korean: the key after "안" commits it and starts "ㄴ" — one frame.
        let mut b = ime_page();
        ime_frame(&mut b, vec![pre("안")], false);
        take_log(&mut b);
        ime_frame(&mut b, vec![commit("안"), pre("ㄴ")], false);
        assert_eq!(q_value(&mut b), "안ㄴ");
        assert_eq!(
            take_log(&mut b),
            "keydown:Process:229:true beforeinput:안:true input:안:true compositionend:안 \
             compositionstart: compositionupdate:ㄴ beforeinput:ㄴ:true input:ㄴ:true"
        );
    }

    #[test]
    fn one_keydown_229_per_ime_batch() {
        let mut b = ime_page();
        take_log(&mut b);
        ime_frame(&mut b, vec![pre("ㅎ"), pre("하"), pre("한")], false);
        let log = take_log(&mut b);
        assert_eq!(log.matches("keydown:").count(), 1, "{log}");
        // An empty preedit alone (nothing composing) is no key at all.
        ime_frame(&mut b, vec![commit("한"), pre("")], false);
        take_log(&mut b);
        ime_frame(&mut b, vec![pre("")], false);
        assert_eq!(take_log(&mut b), "");
    }

    #[test]
    fn ime_commit_ends_composition() {
        let mut b = ime_page();
        for frame in [
            vec![pre("ㅇ")],
            vec![pre("아")],
            vec![pre("안")],
            vec![commit("안"), pre("ㄴ")],
            vec![pre("녀")],
            vec![pre("녕")],
            vec![commit("녕")],
        ] {
            ime_frame(&mut b, frame, false);
        }
        assert_eq!(q_value(&mut b), "안녕");
        let log = take_log(&mut b);
        assert!(log.ends_with("input:녕:true compositionend:녕"), "{log}");
        // A typed character after it is plain typing again.
        act_key(
            &mut b,
            input::WindowInput {
                typed: "!".into(),
                ..input::WindowInput::default()
            },
        );
        assert_eq!(q_value(&mut b), "안녕!");
    }

    #[test]
    fn ime_consumed_enter_does_not_submit() {
        // An Enter that arrives while a composition is still open belongs
        // to the input method: it ends the composition, no submit.
        let mut b = ime_page();
        ime_frame(&mut b, vec![pre("한")], true);
        assert_eq!(act_js(&mut b, "submits"), "0");
        assert_eq!(q_value(&mut b), "한");
        assert!(take_log(&mut b).ends_with("compositionend:한"));
    }

    #[test]
    fn enter_after_commit_submits_once() {
        // Korean IMEs commit, then hand the Enter on: one submit.
        let mut b = ime_page();
        ime_frame(&mut b, vec![pre("한")], false);
        ime_frame(&mut b, vec![commit("한")], true);
        frame(&mut b);
        assert_eq!(act_js(&mut b, "submits"), "1");
        assert_eq!(q_value(&mut b), "한");
    }

    #[test]
    fn ime_is_disabled_in_password_field() {
        let mut b = ime_page();
        let request = b.ime_request();
        assert!(request.allowed, "a text field asks for the IME");
        assert!(request.cursor.is_some(), "with a caret to place it by");
        act_focus(&mut b, "pw");
        assert!(!b.ime_request().allowed, "a password field turns it off");
        // And if one arrives anyway, nothing composes into the password.
        ime_frame(&mut b, vec![pre("ㅎ"), commit("한")], false);
        assert_eq!(
            act_js(&mut b, "document.getElementById('pw').value"),
            "\"\""
        );
        // The address bar asks for it too; nothing focused doesn't.
        b.address_bar_focused = true;
        assert!(b.ime_request().allowed);
        b.address_bar_focused = false;
        let _ = b.display_list(
            800,
            600,
            &input::WindowInput {
                escape_pressed: true,
                ..input::WindowInput::default()
            },
        );
        assert!(!b.ime_request().allowed);
    }

    #[test]
    fn address_bar_composes_without_events() {
        let mut b = ime_page();
        b.address_bar_focused = true;
        b.address_bar_selected = true;
        ime_frame(&mut b, vec![pre("ㄴ")], false);
        assert_eq!(b.address_input, "ㄴ", "the selection is replaced");
        ime_frame(&mut b, vec![pre("나")], false);
        ime_frame(&mut b, vec![commit("나"), pre("ㅁ")], false);
        assert_eq!(b.address_input, "나ㅁ");
        let before = b.address_input.clone();
        // Enter while composing belongs to the IME: no navigation.
        ime_frame(&mut b, vec![pre("무")], true);
        assert_eq!(b.address_input, "나무");
        assert!(b.address_bar_focused, "{before}");
    }

    // ---- compat round 5: idle frames stay idle (1e window check, freeze) ----

    #[test]
    fn idle_frames_with_a_resting_pointer_reuse_the_view() {
        // A page with every round-5 path armed — a scrolled container, a
        // focused text field (IME request every frame), a resting person's
        // pointer over a box with pointer listeners — must not rebuild the
        // view or ask for continuous redraws once it is quiet.
        let mut b = scr_page(concat!(
            r#"<input id="q"><details><summary>More</summary><p>Body</p></details>"#,
            "<script>var moves = 0; document.getElementById('outer').addEventListener(",
            "'mousemove', function () { moves++; });</script>"
        ));
        act_js(&mut b, "document.getElementById('outer').scrollTop = 40");
        act_focus(&mut b, "q");
        let at = ptr_point(&mut b, "outer");
        for _ in 0..3 {
            ptr_frame(&mut b, Some(at), false, false, false);
        }
        let view = b.current_view().unwrap();
        let revision = b.parsed_document.borrow().revision();
        let moves = act_js(&mut b, "moves");
        for _ in 0..20 {
            ptr_frame(&mut b, Some(at), false, false, false);
            let _ = b.ime_request();
        }
        assert!(
            std::rc::Rc::ptr_eq(&view, &b.current_view().unwrap()),
            "idle frames reuse the view"
        );
        assert_eq!(b.parsed_document.borrow().revision(), revision);
        assert_eq!(act_js(&mut b, "moves"), moves, "no move events at rest");
        assert!(!b.wants_continuous_redraw(), "nothing asks for frames");
    }
}
