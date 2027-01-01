use super::*;

fn attrs(pairs: &[(&str, &str)]) -> AttrMap {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

const WIDE: MediaContext = MediaContext::new(1000.0, 800.0);

fn pick(pairs: &[(&str, &str)]) -> Option<(String, f32)> {
    let a = attrs(pairs);
    img_source(&a, &WIDE).map(|s| (s.url.to_string(), s.density))
}

#[test]
fn src_alone_is_the_source() {
    assert_eq!(pick(&[("src", "a.png")]), Some(("a.png".into(), 1.0)));
    assert_eq!(pick(&[]), None);
    // Empty `src` stays as written: the caller's "invalid" case.
    assert_eq!(pick(&[("src", "")]), Some((String::new(), 1.0)));
}

#[test]
fn density_candidates_pick_the_smallest_at_least_one() {
    assert_eq!(
        pick(&[("srcset", "b.png 2x, a.png 1x, c.png 3x")]),
        Some(("a.png".into(), 1.0))
    );
    // Only 2x: it is the picture, at half its pixel size.
    assert_eq!(pick(&[("srcset", "b.png 2x")]), Some(("b.png".into(), 2.0)));
    // Below 1 only: the largest.
    assert_eq!(
        pick(&[("srcset", "s.png 0.25x, m.png 0.5x")]),
        Some(("m.png".into(), 0.5))
    );
}

#[test]
fn src_joins_as_1x_unless_a_candidate_is_1x() {
    // The lazy-loader shape: a placeholder `src`, the real picture in `srcset`.
    assert_eq!(
        pick(&[
            ("src", "data:image/gif;base64,R0lG"),
            ("srcset", "real.jpg 2x")
        ]),
        Some(("data:image/gif;base64,R0lG".into(), 1.0))
    );
    assert_eq!(
        pick(&[("src", "fallback.png"), ("srcset", "real.jpg")]),
        Some(("real.jpg".into(), 1.0))
    );
}

#[test]
fn width_candidates_use_sizes() {
    let set = "s.jpg 400w, m.jpg 800w, l.jpg 1600w";
    // No `sizes`: 100vw = 1000px → densities 0.4 / 0.8 / 1.6.
    assert_eq!(
        pick(&[("srcset", set), ("src", "fallback.jpg")]),
        Some(("l.jpg".into(), 1.6))
    );
    assert_eq!(
        pick(&[("srcset", set), ("sizes", "400px")]),
        Some(("s.jpg".into(), 1.0))
    );
    // The first matching condition wins; `50vw` = 500px.
    assert_eq!(
        pick(&[
            ("srcset", set),
            (
                "sizes",
                "(max-width: 600px) 100px, (min-width: 900px) 50vw, 300px"
            )
        ]),
        Some(("m.jpg".into(), 1.6))
    );
    // An unreadable entry is skipped.
    assert_eq!(
        pick(&[("srcset", set), ("sizes", "calc(10px + 5vw), 790px")]),
        Some(("m.jpg".into(), 800.0 / 790.0))
    );
}

#[test]
fn data_urls_keep_their_commas() {
    let url = "data:image/svg+xml,%3Csvg%3E%3C/svg%3E";
    let srcset = format!("{url} 1x, other.png 2x");
    assert_eq!(
        pick(&[("srcset", srcset.as_str())]),
        Some((url.into(), 1.0))
    );
}

#[test]
fn bad_candidates_drop() {
    assert_eq!(
        parse_srcset("a.png 1x 2x, b.png 10w 1x, c.png 5h, d.png 0w"),
        vec![]
    );
    assert_eq!(
        parse_srcset("a.png, b.png 2x,,c.png 100w 50h"),
        vec![
            Candidate {
                url: "a.png",
                descriptor: Descriptor::None
            },
            Candidate {
                url: "b.png",
                descriptor: Descriptor::Density(2.0)
            },
            Candidate {
                url: "c.png",
                descriptor: Descriptor::Width(100.0)
            },
        ]
    );
    // A descriptor ending in a multibyte character is dropped, not split
    // inside it (Codex review on PR #10).
    assert_eq!(
        parse_srcset("a.png \u{2603}, b.png 1x, c.png 2\u{d55c}"),
        vec![Candidate {
            url: "b.png",
            descriptor: Descriptor::Density(1.0)
        }]
    );
    // A comma inside a run of non-space belongs to the URL.
    assert_eq!(
        parse_srcset("a.png,b.png 2x"),
        vec![Candidate {
            url: "a.png,b.png",
            descriptor: Descriptor::Density(2.0)
        }]
    );
    // All bad: `src` decides.
    assert_eq!(
        pick(&[("src", "a.png"), ("srcset", "b.png 1q")]),
        Some(("a.png".into(), 1.0))
    );
}

#[test]
fn keys() {
    let base = Url::parse("https://example.com/dir/page.html").unwrap();
    assert_eq!(
        image_key("img/a.png", Some(&base)).as_deref(),
        Some("https://example.com/dir/img/a.png")
    );
    assert_eq!(
        image_key("https://cdn.test/x.png", None).as_deref(),
        Some("https://cdn.test/x.png")
    );
    assert_eq!(
        image_key("  data:image/png;base64,AAAA ", None).as_deref(),
        Some("data:image/png;base64,AAAA")
    );
    // An address in the query makes it no absolute one; a key is the address
    // the picture was asked for at.
    for (raw, key) in [
        (
            "/i?u=https://cdn.test/x.png",
            "https://example.com/i?u=https://cdn.test/x.png",
        ),
        (" https://CDN.test/가.png", "https://cdn.test/%EA%B0%80.png"),
    ] {
        assert_eq!(image_key(raw, Some(&base)).as_deref(), Some(key));
    }
    assert_eq!(image_key("  ", Some(&base)), None);
    assert!(!is_data_url("한글.png"));
}

#[test]
fn data_images_decode_with_their_natural_size() {
    // 200×400 viewBox, width 50 → natural 50×100.
    let svg = "data:image/svg+xml,%3Csvg viewBox='0 0 200 400' width='50px' xmlns='http://www.w3.org/2000/svg' %3E%3Crect width='100%' height='100%' fill='green' /%3E%3C/svg%3E";
    let image = data_image(svg).expect("decodes");
    assert_eq!(image.natural_size(), (50.0, 100.0));
    assert!(image.width > 0 && image.height > 0);
    // Cached: the same pixels come back.
    let again = data_image(svg).unwrap();
    assert!(std::sync::Arc::ptr_eq(&image.pixels, &again.pixels));
    assert!(data_image("data:image/png;base64,bm90IGFuIGltYWdl").is_none());
    assert!(data_image("https://example.com/a.png").is_none());
}
