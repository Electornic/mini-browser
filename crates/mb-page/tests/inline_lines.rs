//! Script geometry of an inline laid out across lines (compat round 7 3g),
//! with real shaping — line breaking needs the shared font system, so this
//! is its own test binary (installing fonts in `main_tests` would change
//! every other test's toy measurements).

use std::collections::HashMap;

use mb_page::{input, state::BrowserState};

#[test]
fn link_across_lines_has_a_client_rect_per_line() {
    mb_page::state::install_fonts(&[]);
    let mut b = BrowserState::new(
        "about:blank".into(),
        r#"<html><body><p id="p">Some words before the link here <a id="l" href="/x">a link whose words run past the end of the line</a> and after.</p></body></html>"#.into(),
        "body { margin: 0; } p { margin: 0; width: 300px; font-size: 16px; }".into(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    // Layout runs after scripts: the second frame's scripts read the
    // first frame's boxes.
    for _ in 0..2 {
        let _ = b.display_list(800, 600, &input::WindowInput::default());
    }
    let read = |b: &mut BrowserState, source: &str| -> Vec<f32> {
        b.js.execute(source)
            .unwrap()
            .trim_matches('"')
            .split(',')
            .map(|v| v.parse().unwrap())
            .collect()
    };
    let lines = read(
        &mut b,
        "var l = document.getElementById('l').getClientRects(); var out = [l.length]; \
         for (var i = 0; i < l.length; i++) out.push(l[i].left, l[i].top, l[i].width, l[i].height); \
         out.join(',')",
    );
    assert_eq!(lines[0], 2.0, "one rect per line: {lines:?}");
    let (first, second) = (&lines[1..5], &lines[5..9]);
    assert_eq!(first[1], 0.0, "{lines:?}");
    assert!(first[0] > 0.0 && first[0] + first[2] <= 300.01, "{lines:?}");
    assert_eq!(second[0], 0.0, "{lines:?}");
    assert!((second[1] - 19.2).abs() < 0.01, "{lines:?}");
    // The bounding rect is their union.
    let bounds = read(
        &mut b,
        "var r = document.getElementById('l').getBoundingClientRect(); \
         [r.left, r.top, r.right, r.bottom].join(',')",
    );
    let right = (first[0] + first[2]).max(second[0] + second[2]);
    let expected = [0.0, 0.0, right, second[1] + second[3]];
    for (got, want) in bounds.iter().zip(expected) {
        assert!((got - want).abs() < 0.01, "{bounds:?} vs {expected:?}");
    }
    // A box on one line keeps one rect.
    let single = read(
        &mut b,
        "document.getElementById('p').getClientRects().length + ''",
    );
    assert_eq!(single, vec![1.0]);
}

#[test]
fn spaces_past_the_end_of_their_line_hang_beside_a_float() {
    // Code audit 2027-01: on a line that the indent had used up, with a float
    // next to the box but not in its way, a row of spaces was broken like a word.
    // Nothing of it went on a line, so it was asked about again: the page
    // never came back.
    mb_page::state::install_fonts(&[]);
    for text in [" word and more", "  \n word", "word   and"] {
        let mut b = BrowserState::new(
            "about:blank".into(),
            format!(r#"<html><body><div id="f"></div><div id="p">{text}</div></body></html>"#),
            "body { margin: 0; } #f { float: left; width: 10px; height: 10px; } \
             #p { margin-left: 50px; white-space: pre-wrap; width: 100px; text-indent: 150px; font-size: 16px; }"
                .into(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        for _ in 0..2 {
            let _ = b.display_list(800, 600, &input::WindowInput::default());
        }
        let height =
            b.js.execute("document.getElementById('p').getBoundingClientRect().height")
                .unwrap();
        let height: f32 = height.parse().unwrap();
        assert!(height > 15.0 && height < 100.0, "{text:?}: {height}");
    }
}
