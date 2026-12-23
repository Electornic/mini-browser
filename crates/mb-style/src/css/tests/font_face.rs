use crate::css::{FontFace, FontFaceStyle, parse_font_face};

fn face(body: &str) -> FontFace {
    parse_font_face(body).unwrap_or_else(|| panic!("{body}"))
}

#[test]
fn a_font_face_rule_says_which_text_it_is_for() {
    let plain = face("font-family: Open Sans; src: url(a.ttf)");
    assert_eq!(plain.family, "Open Sans");
    assert_eq!(plain.weight, (400, 400));
    assert_eq!(plain.style, FontFaceStyle::Normal);

    let all = face(
        "FONT-FAMILY: \"My; \\46ont\"; /* a; b */ Font-Weight: 100 900; font-style: oblique 0deg 10deg",
    );
    assert_eq!(all.family, "My; Font");
    assert_eq!(all.weight, (100, 900));
    assert_eq!(all.style, FontFaceStyle::Oblique);

    for (weight, range) in [
        ("bold", (700, 700)),
        ("normal bold", (400, 700)),
        ("900 100", (100, 900)),
        ("350.6", (351, 351)),
        ("auto", (400, 400)),
        // Not a weight: the one before it stands.
        ("bolder", (300, 300)),
        ("0", (300, 300)),
        ("400 500 600", (300, 300)),
        ("400 !important", (300, 300)),
    ] {
        let body = format!("font-family: x; font-weight: 300; font-weight: {weight}");
        assert_eq!(face(&body).weight, range, "{weight}");
    }
    for (style, is) in [
        ("italic", FontFaceStyle::Italic),
        ("oblique", FontFaceStyle::Oblique),
        ("normal", FontFaceStyle::Normal),
        ("slanted", FontFaceStyle::Normal),
        ("italic 3deg", FontFaceStyle::Normal),
    ] {
        let body = format!("font-family: x; font-style: {style}");
        assert_eq!(face(&body).style, is, "{style}");
    }
}

#[test]
fn a_font_face_rule_needs_one_name() {
    for body in [
        "",
        "src: url(a.ttf)",
        "font-family: a, b",
        "font-family: 12px",
    ] {
        assert_eq!(parse_font_face(body), None, "{body}");
    }
    for keyword in ["monospace", "System-UI", "inherit", "default"] {
        let body = format!("font-family: {keyword}");
        assert_eq!(parse_font_face(&body), None, "{keyword}");
        assert_eq!(face(&format!("font-family: '{keyword}'")).family, keyword);
    }
    // The last right one.
    let body = "font-family: a; font-family: b; font-family: c, d";
    assert_eq!(face(body).family, "b");
}
