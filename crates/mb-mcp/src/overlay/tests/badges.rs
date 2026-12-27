use super::*;

#[test]
fn badges_follow_scroll_and_skip_offscreen_elements() {
    let elements = [element(5, 20.0), element(9, 900.0)];
    let page = page_area(900, 700);
    let top = page_overlay(&elements, None, None, 0.0, page, &[]);
    assert_eq!(badge_texts(&top), vec!["e5"]);
    let scrolled = page_overlay(&elements, None, None, 600.0, page, &[]);
    assert_eq!(badge_texts(&scrolled), vec!["e9"]);
    // e9 at document y 900, scrolled 600 → window y 300 + chrome; with
    // nothing around it the badge sits on its top-left corner, outside.
    let DisplayCommand::RoundedRect(_, badge, _) = &scrolled[0] else {
        panic!("badge background first");
    };
    assert_eq!(badge.x, 10.0);
    assert_eq!(
        badge.y,
        300.0 + CHROME_HEIGHT - BadgeStyle::FULL.height + BADGE_TUCK
    );
}

// ---- badge placement (pure, sizes given) ----

const FULL: (f32, f32) = (28.0, 16.0);

const COMPACT: (f32, f32) = (20.0, 12.0);

fn request(element: Rect) -> BadgeRequest {
    BadgeRequest {
        element,
        outlined: false,
        full: FULL,
        compact: COMPACT,
    }
}

/// `place_badges` where every element is expected to get a badge.
fn place_all(requests: &[BadgeRequest], ink: &[Rect], page: Rect) -> Vec<PlacedBadge> {
    place_badges(requests, ink, page)
        .into_iter()
        .enumerate()
        .map(|(i, b)| b.unwrap_or_else(|| panic!("element {i} got no badge")))
        .collect()
}

/// No badge hides an element (past the tuck), the text, or another badge.
fn assert_nothing_hidden(requests: &[BadgeRequest], ink: &[Rect], placed: &[PlacedBadge]) {
    for (i, badge) in placed.iter().enumerate() {
        let b = badge.rect;
        for (j, r) in requests.iter().enumerate() {
            let keep = if i == j {
                inset(r.element, BADGE_TUCK)
            } else {
                r.element
            };
            assert_eq!(
                overlap(&b, &keep),
                0.0,
                "badge {i} hides element {j}: {b:?}"
            );
        }
        for t in ink {
            assert_eq!(overlap(&b, t), 0.0, "badge {i} hides text {t:?}: {b:?}");
        }
        for other in &placed[i + 1..] {
            assert_eq!(overlap(&b, &other.rect), 0.0, "badges overlap: {b:?}");
        }
        assert!(within(&page(), &b), "badge {i} off the page: {b:?}");
    }
}

/// The badge touches (or nearly touches) its element.
fn assert_next_to(badge: Rect, element: Rect) {
    let gap_x = (element.x - (badge.x + badge.width)).max(badge.x - (element.x + element.width));
    let gap_y = (element.y - (badge.y + badge.height)).max(badge.y - (element.y + element.height));
    assert!(
        gap_x.max(gap_y) <= OUTLINE_REACH,
        "badge {badge:?} too far from {element:?}"
    );
}

#[test]
fn adjacent_inline_links_get_badges_above_without_covering_each_other() {
    // "About this demo · Sign in · Report" on one line, the paragraph
    // gap above it free: every badge goes on top of its link, full size.
    let y = CHROME_HEIGHT + 200.0;
    let links = [
        request(rect(24.0, y, 110.0, 20.0)),
        request(rect(144.0, y, 44.0, 20.0)),
        request(rect(199.0, y, 45.0, 20.0)),
    ];
    let placed = place_all(&links, &[], page());
    assert_nothing_hidden(&links, &[], &placed);
    for (badge, link) in placed.iter().zip(&links) {
        assert!(!badge.compact);
        assert_eq!(badge.rect.x, link.element.x);
        assert!(badge.rect.y < link.element.y, "above: {badge:?}");
    }
}

#[test]
fn links_packed_tighter_than_a_badge_never_stack_badges() {
    // Short links 6 px apart: the full badge above the first one also
    // reaches over the second, so the second must go somewhere else.
    let y = CHROME_HEIGHT + 200.0;
    let links = [
        request(rect(24.0, y, 14.0, 20.0)),
        request(rect(44.0, y, 14.0, 20.0)),
        request(rect(64.0, y, 14.0, 20.0)),
    ];
    let placed = place_all(&links, &[], page());
    assert_nothing_hidden(&links, &[], &placed);
    for (badge, link) in placed.iter().zip(&links) {
        assert_next_to(badge.rect, link.element);
    }
}

#[test]
fn a_line_of_text_above_a_link_pushes_its_badge_to_a_free_spot() {
    // "1 of 2 done" right above "About this demo · Sign in", 12 px
    // gap; the next line holds another link: a full badge fits
    // nowhere around the first link, a compact one fits the gap above.
    let y = CHROME_HEIGHT + 200.0;
    let ink = [
        rect(24.0, y - 30.0, 74.0, 18.0), // "1 of 2 done"
        rect(136.0, y + 2.0, 6.0, 15.0),  // " · "
    ];
    let links = [
        request(rect(24.0, y, 110.0, 20.0)),
        request(rect(144.0, y, 44.0, 20.0)),
        request(rect(24.0, y + 31.0, 130.0, 20.0)),
    ];
    let placed = place_all(&links, &ink, page());
    assert_nothing_hidden(&links, &ink, &placed);
    assert!(placed[0].compact, "{:?}", placed[0]);
    assert!(
        placed[0].rect.y < links[0].element.y,
        "above: {:?}",
        placed[0]
    );
    assert_next_to(placed[0].rect, links[0].element);
}

#[test]
fn checkbox_and_its_label_both_stay_visible() {
    // A list of checkboxes at the 24 px body margin, each followed by
    // its label text, the "New item" row right above: a full badge fits
    // nowhere, a compact one in the margin or the gap between rows.
    let top = CHROME_HEIGHT + 160.0;
    let ink = [
        rect(24.0, top + 4.0, 63.0, 15.0),   // "New item"
        rect(47.0, top + 31.0, 108.0, 15.0), // "Water the plants"
        rect(47.0, top + 54.0, 140.0, 15.0), // "Read the concept doc"
        rect(24.0, top + 81.0, 74.0, 15.0),  // "1 of 2 done"
    ];
    let requests = [
        request(rect(90.0, top, 210.0, 21.0)),       // the textbox
        request(rect(24.0, top + 29.0, 16.0, 16.0)), // checkbox 1
        request(rect(24.0, top + 52.0, 16.0, 16.0)), // checkbox 2
    ];
    let placed = place_all(&requests, &ink, page());
    assert_nothing_hidden(&requests, &ink, &placed);
    for (badge, checkbox) in placed[1..].iter().zip(&requests[1..]) {
        assert!(badge.compact, "{badge:?}");
        assert_next_to(badge.rect, checkbox.element);
    }
}

#[test]
fn element_at_the_top_of_the_viewport_keeps_its_badge_off_the_chrome() {
    // Right under the chrome: "above" would be over the toolbar.
    let flush = [request(rect(200.0, CHROME_HEIGHT, 80.0, 20.0))];
    let placed = place_all(&flush, &[], page());
    assert!(placed[0].rect.y >= CHROME_HEIGHT, "{:?}", placed[0]);
    assert_nothing_hidden(&flush, &[], &placed);
    assert_next_to(placed[0].rect, flush[0].element);

    // Half scrolled under the chrome, at the left edge: every spot
    // around it leaves the page except below.
    let tucked = [request(rect(0.0, CHROME_HEIGHT - 10.0, 80.0, 20.0))];
    let placed = place_all(&tucked, &[], page());
    assert!(placed[0].rect.y >= CHROME_HEIGHT, "{:?}", placed[0]);
    assert!(within(&page(), &placed[0].rect));
}

#[test]
fn nowhere_to_go_falls_back_to_the_inside_corner_on_the_page() {
    // The element fills the whole page area.
    let area = rect(0.0, CHROME_HEIGHT, 100.0, 30.0);
    let full = [request(area)];
    let placed = place_all(&full, &[], area);
    assert!(placed[0].compact);
    assert_eq!((placed[0].rect.x, placed[0].rect.y), (0.0, CHROME_HEIGHT));
}

#[test]
fn a_spot_touching_another_element_is_never_used() {
    // A small button boxed in on every side by other controls, at the
    // page's left edge: every spot around it touches a neighbour, so the
    // badge goes inside its own box rather than on top of a neighbour's.
    let y = CHROME_HEIGHT + 200.0;
    let small = rect(0.0, y, 24.0, 16.0);
    let requests = [
        request(small),
        request(rect(0.0, y - 20.0, 200.0, 19.0)), // above
        request(rect(25.0, y - 2.0, 200.0, 20.0)), // right
        request(rect(0.0, y + 17.0, 200.0, 19.0)), // below
    ];
    let placed = place_badges(&requests, &[], page());
    let badge = placed[0].expect("a badge for the checkbox");
    for other in &requests[1..] {
        assert_eq!(overlap(&badge.rect, &other.element), 0.0, "{badge:?}");
    }
    assert!(badge.compact);
    assert!(overlap(&badge.rect, &small) > 0.0, "touches its own box");
}

#[test]
fn the_fallback_stays_on_its_own_element_and_off_other_badges() {
    // A big element filling the page with a smaller one nested in its
    // top-left corner: both fall back inside their own boxes, and the
    // nested one takes another corner instead of stacking on the first.
    let area = rect(0.0, CHROME_HEIGHT, 300.0, 60.0);
    let inner = rect(0.0, CHROME_HEIGHT, 80.0, 40.0);
    let placed = place_badges(&[request(area), request(inner)], &[], area);
    let (outer_badge, inner_badge) = (placed[0].unwrap(), placed[1].unwrap());
    assert_eq!(overlap(&outer_badge.rect, &inner_badge.rect), 0.0);
    assert!(within(&inner, &inner_badge.rect), "{inner_badge:?}");
}

#[test]
fn an_element_with_no_on_page_area_gets_no_badge() {
    let below = rect(10.0, 2000.0, 80.0, 20.0);
    let under_chrome = rect(10.0, 10.0, 80.0, 20.0);
    let placed = place_badges(&[request(below), request(under_chrome)], &[], page());
    assert_eq!(placed, [None, None]);
}

#[test]
fn no_corner_free_of_other_badges_means_no_badge() {
    // Two elements with the same box that fills the page: the second
    // has no spot and every corner of its box is taken by the first's.
    let area = rect(0.0, CHROME_HEIGHT, 20.0, 12.0);
    let placed = place_badges(&[request(area), request(area)], &[], area);
    assert!(placed[0].is_some());
    assert_eq!(placed[1], None);
}

#[test]
fn a_crowded_page_draws_at_most_max_badges_but_always_the_target() {
    // 2000 visible links in a grid, the target last in document order.
    let elements: Vec<ElementObservation> = (0..2000)
        .map(|i| {
            let mut e = element(i, (i / 20) as f32 * 6.0);
            e.rect.x = (i % 20) as f32 * 44.0;
            e.rect.width = 40.0;
            e.rect.height = 5.0;
            e
        })
        .collect();
    let target = NodeId::from_raw(1999);
    let commands = page_overlay(&elements, Some(target), None, 0.0, page_area(900, 700), &[]);
    let labels = badge_texts(&commands);
    assert!(labels.len() <= MAX_BADGES + 1, "{}", labels.len());
    assert!(
        labels.contains(&"e1999".to_string()),
        "the target keeps its badge"
    );
}

#[test]
fn text_far_off_the_page_is_skipped_before_measuring() {
    let page = page();
    let run = |y: f32, text: &str, wrap: Option<f32>| TextCommand {
        text: text.into(),
        x: 8.0,
        y,
        color: p::ink(),
        font_size: 16.0,
        wrap_width: wrap,
        font_family: None,
        font_weight: 400,
        line_height: None,
    };
    // Below the page, or one line well above it: never measured.
    assert!(!could_reach(
        &run(page.y + page.height, "below", Some(400.0)),
        &page
    ));
    assert!(!could_reach(&run(page.y - 100.0, "above", None), &page));
    // On the page; or above it but long enough to wrap down into it.
    assert!(could_reach(
        &run(page.y + 10.0, "on it", Some(400.0)),
        &page
    ));
    let long = "word ".repeat(200);
    assert!(could_reach(&run(page.y - 100.0, &long, Some(400.0)), &page));
    // A wrap narrower than a glyph: one character per line at most.
    assert!(!could_reach(&run(page.y - 100.0, "abc", Some(4.0)), &page));
    assert!(could_reach(&run(page.y - 30.0, "abc", Some(4.0)), &page));
}

#[test]
fn row_index_finds_rects_in_the_same_bands_once() {
    let page = page();
    let mut index = RowIndex::new(page);
    let tall = rect(0.0, CHROME_HEIGHT, 10.0, 200.0); // spans several bands
    let far = rect(0.0, CHROME_HEIGHT + 500.0, 10.0, 10.0);
    let off = rect(0.0, 5000.0, 10.0, 10.0);
    index.insert(0, &tall);
    index.insert(1, &far);
    index.insert(2, &off);
    let mut scratch = Vec::new();
    let mut seen = Vec::new();
    let probe = rect(0.0, CHROME_HEIGHT + 60.0, 10.0, 80.0);
    index.for_near(&probe, &mut scratch, |i| seen.push(i));
    assert_eq!(seen, [0]);
    assert!(
        index.rows.iter().all(|row| !row.contains(&2)),
        "off-page rect kept"
    );
}

#[test]
fn the_target_badge_stays_outside_its_outline() {
    let y = CHROME_HEIGHT + 200.0;
    let mut target = request(rect(300.0, y, 120.0, 20.0));
    target.outlined = true;
    let placed = place_all(&[target], &[], page());
    let ring = inset(target.element, -OUTLINE_REACH);
    assert_eq!(overlap(&placed[0].rect, &ring), 0.0, "{:?}", placed[0]);
    assert_next_to(placed[0].rect, target.element);
}

#[test]
fn text_obstacles_cover_page_text_only_and_skip_the_leading() {
    let page = page();
    let label = |s: &str, y: f32| {
        DisplayCommand::Text(TextCommand {
            text: s.into(),
            x: 24.0,
            y,
            color: p::ink(),
            font_size: 16.0,
            wrap_width: Some(400.0),
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    };
    let commands = [
        label("tab title", 10.0),    // chrome
        label("1 of 2 done", 300.0), // page
        label("   ", 330.0),         // nothing to cover
    ];
    let ink = text_obstacles(&commands, page);
    assert_eq!(ink.len(), 1, "{ink:?}");
    // Inside the 19.2 px line box, off its top and bottom edges.
    assert!(ink[0].y > 300.0 && ink[0].y + ink[0].height < 300.0 + 19.2);
    assert!(ink[0].width > 0.0 && ink[0].width <= 400.0);
}

#[test]
fn text_obstacles_see_grouped_text_only_where_its_clip_shows_it() {
    // Step 3: page text arrives inside `ClipGroup`s; a flat scan missed
    // it (badges covered it), and clipped-away text must not repel.
    let page = page();
    let label = |s: &str, y: f32| {
        DisplayCommand::Text(TextCommand {
            text: s.into(),
            x: 24.0,
            y,
            color: p::ink(),
            font_size: 16.0,
            wrap_width: Some(400.0),
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    };
    let clip = |x: f32, y: f32, inner: DisplayCommand| {
        DisplayCommand::ClipGroup(
            Rect {
                x,
                y,
                width: 50.0,
                height: 30.0,
            },
            vec![inner],
        )
    };
    let commands = [
        clip(24.0, 300.0, label("grouped text", 300.0)),
        // A clip far from its text: nothing of it shows.
        clip(600.0, 500.0, label("hidden text", 400.0)),
    ];
    let ink = text_obstacles(&commands, page);
    assert_eq!(ink.len(), 1, "{ink:?}");
    assert!(
        ink[0].x >= 24.0 && ink[0].x + ink[0].width <= 74.0,
        "{ink:?}"
    );
}

#[test]
fn target_gets_an_outline() {
    let elements = [element(5, 20.0)];
    let page = page_area(900, 700);
    let plain = page_overlay(&elements, None, None, 0.0, page, &[]);
    let targeted = page_overlay(&elements, Some(NodeId::from_raw(5)), None, 0.0, page, &[]);
    assert_eq!(targeted.len(), plain.len() + 4);
}

#[test]
fn panel_lists_recent_actions_with_outcomes() {
    let timeline = vec![
        TimelineEntry {
            label: "click e24".into(),
            error: None,
        },
        TimelineEntry {
            label: "click e30".into(),
            error: Some("approval_denied".into()),
        },
    ];
    let (commands, _) = panel(
        &PanelInfo {
            approve: ApproveMode::Deny,
            paused: None,
            away: None,
            elsewhere: false,
            allow_origins: &[],
            timeline: &timeline,
            waiting: None,
            alone: false,
            card_ready: true,
            waited: Duration::ZERO,
            page_wait: None,
            attach: None,
            copied: false,
            refusal: None,
            status: "",
            no_tab: false,
            recording: None,
        },
        900.0,
        300.0,
        700.0,
    );
    let texts = badge_texts(&commands);
    assert!(texts.contains(&"click e24".to_string()), "{texts:?}");
    assert!(
        texts.contains(&"click e30 · approval_denied".to_string()),
        "{texts:?}"
    );
    // Deny mode reads as chips under the header.
    assert!(texts.contains(&"Refuses POST".to_string()), "{texts:?}");
    assert!(texts.contains(&"Sites: any".to_string()), "{texts:?}");
}
