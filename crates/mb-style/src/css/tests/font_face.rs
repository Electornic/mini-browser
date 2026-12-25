use crate::css::media::MediaContext;
use crate::css::{FontFace, FontFaceRule, FontFaceStyle, FontSource, Stylesheet, parse};

fn rule(body: &str) -> Option<FontFaceRule> {
    let mut sheet = parse(&format!("@font-face {{ {body} }} p {{ color: red }}")).unwrap();
    assert_eq!(sheet.rules.len(), 1, "{body}");
    sheet.font_faces.pop()
}

fn face(body: &str) -> FontFace {
    rule(body).unwrap_or_else(|| panic!("{body}")).face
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
        assert_eq!(rule(body), None, "{body}");
    }
    for keyword in ["monospace", "System-UI", "inherit", "default"] {
        let body = format!("font-family: {keyword}");
        assert_eq!(rule(&body), None, "{keyword}");
        assert_eq!(face(&format!("font-family: '{keyword}'")).family, keyword);
    }
    // The last right one.
    let body = "font-family: a; font-family: b; font-family: c, d";
    assert_eq!(face(body).family, "b");
}

#[test]
fn a_font_face_rule_lists_where_its_font_may_be() {
    let sources = |src: &str| {
        let rule = rule(&format!("font-family: x; {src}")).unwrap();
        let shown = |source: &FontSource| match source {
            FontSource::Local(name) => format!("local {name}"),
            FontSource::Url { url, format: None } => url.clone(),
            FontSource::Url { url, format } => format!("{url} {}", format.as_deref().unwrap()),
        };
        let shown: Vec<_> = rule.sources.iter().map(shown).collect();
        shown.join(" | ")
    };
    for (src, listed) in [
        ("", ""),
        ("src: url(a.ttf)", "a.ttf"),
        (
            "SRC: LOCAL('My Font'), Local( My  Font ), URL( \"../a b.ttf?v=1#x\" ) Format('TrueType')",
            "local My Font | local My Font | ../a b.ttf?v=1#x truetype",
        ),
        (
            "src: url(a) format(woff2) tech(variations), url(b) format('woff2' supports variations)",
            "a woff2 | b woff2",
        ),
        (
            "src: url(data:font/ttf;base64,AA,/+==) format(\"truetype\"), url(b.ttf)",
            "data:font/ttf;base64,AA,/+== truetype | b.ttf",
        ),
        // The last one, with what is right of it.
        (
            "src: url(a.eot); src: url(b.eot?#iefix), url(b.ttf)",
            "b.eot?#iefix | b.ttf",
        ),
        (
            "src: url(a.ttf); src: what(b), url(''), local(), local(a, b), url(c) d, url(d)",
            "d",
        ),
        ("src: url(a.ttf); src: none", "a.ttf"),
        // One with nothing the engine can use is as good as none.
        (
            "src: url(a) format('truetype'); src: url(a.svg) format('svg'), url(a.eot?#iefix)",
            "a truetype",
        ),
        ("src: local(a); src: url(a.eot)", "local a"),
        ("src: url(a.eot); src: url(a.svg)", "a.svg"),
        ("src: url(a.woff2); src: url(a.svg)", "a.woff2"),
        ("src: url(a.ttf); src: url(a.woff)", "a.woff"),
        ("src: url(a.ttf) ,", "a.ttf"),
    ] {
        assert_eq!(sources(src), listed, "{src}");
    }
    // Each list is looked through once.
    let many = "src: url(b.eot);".repeat(30_000);
    let list = "url(a.eot),".repeat(30_000);
    let started = std::time::Instant::now();
    let kept = sources(&format!("src: {list} url(a.ttf); {many}"));
    assert!(kept.ends_with("a.eot | a.ttf"));
    assert!(started.elapsed().as_secs() < 10);
}

#[test]
fn a_font_face_rule_counts_where_the_rules_around_it_do() {
    let sheet = parse(
        "/* @font-face { font-family: no; src: url(no) } */
         @font-face { font-family: a; src: url(a) }
         @media (min-width: 900px) { @media screen { @font-face { font-family: wide } } }
         @media print { @font-face { font-family: paper } }
         @supports (display: grid) { @font-face { font-family: b } }
         @supports (display: nothing) { @font-face { font-family: no } }
         @layer x { @font-face { font-family: c } }
         p { content: '@font-face{font-family:no}' }
         @font-face no { font-family: no }
         @font-face { font-family: d; { } src: url(d) }
         @font-face { font-family: last",
    )
    .unwrap();
    let names = |sheet: &Stylesheet, width: f32| {
        let media = MediaContext::new(width, 600.0);
        let names = sheet.font_faces_for(&media).map(|rule| &*rule.face.family);
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(names(&sheet, 800.0), "a b c d last");
    assert_eq!(names(&sheet, 1000.0), "a wide b c d last");
}

#[test]
fn a_font_face_rule_may_be_for_some_characters() {
    for (range, asked) in [
        ("U+26", vec![(0x26, 0x26)]),
        ("u+0-7f, U+31??", vec![(0, 0x7f), (0x3100, 0x31ff)]),
        // In order, and the ones that touch as one.
        ("U+40-5a, U+20-3f, U+50", vec![(0x20, 0x5a)]),
        ("U+0-10ffff", vec![]),
        // Not a range: as if it weren't there.
        ("U+20, x", vec![]),
        ("U+5a-40", vec![]),
        ("U+110000", vec![]),
        ("", vec![]),
    ] {
        let body = format!("font-family: a; src: url(a.ttf); unicode-range: {range}");
        assert_eq!(face(&body).range, asked, "{range}");
    }
}
