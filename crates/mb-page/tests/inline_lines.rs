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
