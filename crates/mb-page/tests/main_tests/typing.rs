use super::*;

// ---- Step 6 (#6 in Notion): page input keyboard typing ----

#[test]
fn typed_chars_append_to_focused_input_value_attribute() {
    // <input> wrapped in a div so the input sits at DOM path [0].
    // Setting focused_node directly skips the click+hit-test
    // dance — the typing logic itself is what's under test.
    let mut browser = browser_with_html(r#"<div><input value="ab"/></div>"#);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);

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

/// What is typed in a `<textarea>` goes after the text it came with, and is
/// all it shows.
#[test]
fn typing_goes_on_from_the_text_of_a_textarea() {
    let mut browser = browser_with_html("<div><textarea>one</textarea></div>");
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);
    let shown = |browser: &mut BrowserState| -> Vec<String> {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        let view = browser.current_view().unwrap();
        let texts = view.commands.iter().filter_map(|command| match command {
            render::DisplayCommand::Text(text) => Some(text.text.clone()),
            _ => None,
        });
        texts.collect()
    };
    assert_eq!(shown(&mut browser), ["one"]);
    for (typed, backspace_pressed, now) in [(" two", false, "one two"), ("", true, "one tw")] {
        let input = input::WindowInput {
            typed: typed.into(),
            backspace_pressed,
            ..input::WindowInput::default()
        };
        browser.apply_input(&input, 800, 600);
        assert_eq!(shown(&mut browser), [now]);
    }
}

#[test]
fn backspace_pops_last_char_from_focused_input() {
    let mut browser = browser_with_html(r#"<div><input value="hello"/></div>"#);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);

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
    browser.focused_node = None;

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
    browser.focused_node = browser.node_at_dom_path(&[]);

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
    browser.focused_node = browser.node_at_dom_path(&[0]);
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
    browser.focused_node = browser.node_at_dom_path(&[]);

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

// ---- compat round 7 4e: a keystroke repaints the field, no restyle ----

/// A rule in a shadow tree can match on what a field outside it holds: the
/// field is styled again.
#[test]
fn a_shadow_rule_on_what_is_typed_styles_the_field_again() {
    let mut browser = browser_with_html(
        r#"<main><div id="h"><input id="q"></div><script>
            document.getElementById('h').attachShadow({mode: 'open'}).innerHTML =
              '<style>::slotted([value="ab"]) { background: rgb(1, 2, 3) }</style><slot></slot>';
        </script></main>"#,
    );
    browser.set_progressive_load(true);
    browser.address_bar_focused = false;
    browser
        .js
        .execute("document.getElementById('q').focus()")
        .unwrap();
    let mut is_styled = |typed: &str| {
        let typed = input::WindowInput {
            typed: typed.into(),
            ..input::WindowInput::default()
        };
        let mut found = false;
        render::walk_commands(&browser.display_list(800, 600, &typed), &mut |command| {
            if let render::DisplayCommand::SolidRect(color, _)
            | render::DisplayCommand::RoundedRect(color, ..) = command
            {
                found |= (color.r, color.g, color.b) == (1, 2, 3);
            }
        });
        found
    };
    assert!(!is_styled(""));
    assert!(!is_styled("a"));
    assert!(is_styled("b"));
    assert!(!is_styled("c"));
}

/// The display lists of a frame, three keystrokes and a backspace in the
/// first `<input>` of `html` (styled by `css`), and how many of those
/// frames only repainted the field.
fn typed_frames(html: &str, css: &str, window: bool) -> (Vec<Vec<render::DisplayCommand>>, usize) {
    let mut browser = browser_with_html_and_css(html, css);
    browser.set_progressive_load(window);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);
    let mut lists = vec![browser.display_list(800, 600, &input::WindowInput::default())];
    for ch in ["a", "b", "c"] {
        let typed = input::WindowInput {
            typed: ch.into(),
            ..input::WindowInput::default()
        };
        lists.push(browser.display_list(800, 600, &typed));
    }
    let backspace = input::WindowInput {
        backspace_pressed: true,
        ..input::WindowInput::default()
    };
    lists.push(browser.display_list(800, 600, &backspace));
    (lists, browser.value_repaint_count())
}

#[test]
fn a_keystroke_repaints_the_field_as_a_whole_view_would() {
    let html = r#"<div><input placeholder="search"><p>after</p></div>"#;
    let css = "input { width: 120px; color: rgb(0, 0, 200) } p { color: green }";
    let (window, repaints) = typed_frames(html, css, true);
    let (whole, none) = typed_frames(html, css, false);
    assert_eq!(repaints, 4);
    assert_eq!(none, 0);
    assert_eq!(window, whole);
    // And the value is painted.
    assert!(
        window[3]
            .iter()
            .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text == "abc"))
    );
    assert!(
        window[4]
            .iter()
            .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text == "ab"))
    );
}

#[test]
fn a_selector_on_the_value_or_a_page_change_takes_a_whole_view() {
    // `:placeholder-shown` flips at the first character: restyle.
    let html = r#"<div><input placeholder="search"><p>after</p></div>"#;
    let css = "input:placeholder-shown { color: rgb(200, 0, 0) }";
    let (window, repaints) = typed_frames(html, css, true);
    assert_eq!(repaints, 0);
    assert_eq!(window, typed_frames(html, css, false).0);
    // An `input` listener that changes the page: the revision moved past
    // the keystroke.
    let html = r#"<div><input id=f><p id=echo>after</p><script>
        document.getElementById('f').addEventListener('input', function (e) {
          document.getElementById('echo').textContent = e.target.value;
        });</script></div>"#;
    let (window, repaints) = typed_frames(html, "", true);
    assert_eq!(repaints, 0);
    assert_eq!(window, typed_frames(html, "", false).0);
    assert!(
        window[3]
            .iter()
            .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text == "abc"))
    );
}
