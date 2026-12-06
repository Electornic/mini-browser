use super::*;

// ---- compat round 4 step 5c-1: `content` ----

#[test]
fn content_parses_strings_attr_counters_quotes_and_alt_text() {
    use super::super::{ContentItem, ContentValue};
    let content = |v: &str| decls(&format!("content: {v}")).get("content").cloned();
    let list = |items: Vec<ContentItem>, alt: Option<Vec<ContentItem>>| {
        Some(Value::Content(Box::new(ContentValue { items, alt })))
    };
    let text = |s: &str| ContentItem::Text(s.into());
    assert_eq!(
        content("\"\\f8ff\"/\"\""),
        list(vec![text("\u{f8ff}")], Some(vec![text("")]))
    );
    assert_eq!(
        content("attr(data-mw-footnote-number) '. '"),
        list(
            vec![
                ContentItem::Attr("data-mw-footnote-number".into()),
                text(". ")
            ],
            None
        )
    );
    assert_eq!(
        content("counter(li) \".\""),
        list(
            vec![
                ContentItem::Counter {
                    name: "li".into(),
                    style: "decimal".into()
                },
                text(".")
            ],
            None
        )
    );
    // Compat round 6 3c: the name keeps its case, the style lower-cased;
    // `counters()` keeps its separator; an unmodelled style is decimal.
    assert_eq!(
        content(
            "counter(Ref, Lower-Alpha) counters(sec, '.') counters(s, '-', symbols(cyclic '*'))"
        ),
        list(
            vec![
                ContentItem::Counter {
                    name: "Ref".into(),
                    style: "lower-alpha".into()
                },
                ContentItem::Counters {
                    name: "sec".into(),
                    separator: ".".into(),
                    style: "decimal".into()
                },
                ContentItem::Counters {
                    name: "s".into(),
                    separator: "-".into(),
                    style: "decimal".into()
                },
            ],
            None
        )
    );
    assert_eq!(content("counters(sec)"), None);
    assert_eq!(
        content("open-quote \"x\" close-quote"),
        list(
            vec![
                ContentItem::Quote(true),
                text("x"),
                ContentItem::Quote(false)
            ],
            None
        )
    );
    // Compat round 5 4a: `url()` is an image item (both spellings).
    assert_eq!(
        content("url(a.png) 'x'"),
        list(vec![ContentItem::Image("a.png".into()), text("x")], None)
    );
    assert_eq!(
        content("url('b.svg')"),
        list(vec![ContentItem::Image("b.svg".into())], None)
    );
    assert_eq!(content("none"), Some(kw("none")));
    assert_eq!(content("normal"), Some(kw("normal")));
    for bad in [
        "content: frob",
        "content: \"a\" /",
        "content: / \"a\"",
        "content: \"a\" / counter(x)",
    ] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
}

// ---- compat round 4 step 5c-2: `outline` ----

#[test]
fn outline_shorthand_sets_width_style_and_color() {
    let d = decls("outline: 1px solid #0000");
    assert_eq!(d["outline-width"], px(1.0));
    assert_eq!(d["outline-style"], kw("solid"));
    assert_eq!(d["outline-color"], rgba(0, 0, 0, 0));
    // Any order; omitted parts reset (medium / none / currentcolor).
    let d = decls("outline: dotted thin #fff");
    assert_eq!(
        (d["outline-width"].clone(), d["outline-style"].clone()),
        (px(1.0), kw("dotted"))
    );
    let d = decls("outline: 0 none");
    assert_eq!(d["outline-color"], kw("currentcolor"));
    let d = decls("outline: auto");
    assert_eq!(
        (d["outline-width"].clone(), d["outline-style"].clone()),
        (px(3.0), kw("auto"))
    );
    assert_eq!(
        decls("outline: 2px solid CanvasText")["outline-color"],
        rgb(0, 0, 0)
    );
    // `hidden` is a border style, not an outline one; one of each part.
    for bad in [
        "outline: hidden",
        "outline: 1px 2px",
        "outline: solid dashed",
        "outline: frob",
    ] {
        assert!(decls(bad).is_empty(), "{bad}");
    }
    // CSS-wide keywords reach each longhand.
    assert_eq!(decls("outline: inherit")["outline-style"], kw("inherit"));
}

// ---- compat round 4 step 5c-3: gradients and background layers ----

#[test]
fn gradients_take_angles_corners_length_stops_and_radial_preludes() {
    use super::super::{GradientCenter, GradientDirection, GradientKind, StopPosition};
    let gradient = |v: &str| match decls(&format!("background-image: {v}")).get("background-image")
    {
        Some(Value::Gradient(g)) => Some(g.clone()),
        _ => None,
    };
    let g = gradient("linear-gradient(180deg, rgba(0, 0, 0, 0.00) 50%, #000 100%)").unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Linear(GradientDirection::Angle(180.0))
    );
    assert_eq!(g.stops[0].position, Some(StopPosition::Fraction(0.5)));
    let g = gradient("linear-gradient(0.25turn, #fff 0, red 20px)").unwrap();
    assert_eq!(g.kind, GradientKind::Linear(GradientDirection::Angle(90.0)));
    assert_eq!(g.stops[0].position, Some(StopPosition::Px(0.0)));
    assert_eq!(g.stops[1].position, Some(StopPosition::Px(20.0)));
    let g = gradient("linear-gradient(to top right, red, blue)").unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Linear(GradientDirection::Corner {
            right: true,
            bottom: false
        })
    );
    // Two positions = two stops; a colour hint is accepted.
    let g = gradient("linear-gradient(red 10% 20%, 30%, blue)").unwrap();
    assert_eq!(g.stops.len(), 3);
    let g = gradient("radial-gradient(100% 33% at left bottom, red 0%, blue 100%)").unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Radial {
            at: GradientCenter {
                x: (0.0, 0.0),
                y: (1.0, 0.0)
            }
        }
    );
    let g = gradient("radial-gradient(circle at 10px 25%, red, blue)").unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Radial {
            at: GradientCenter {
                x: (0.0, 10.0),
                y: (0.25, 0.0)
            }
        }
    );
    assert!(gradient("radial-gradient(farthest-corner, red, blue)").is_some());
    // Chrome drops these too (old unprefixed syntax), and a bad unit.
    assert!(gradient("linear-gradient(top, red, blue)").is_none());
    assert!(gradient("linear-gradient(10px, red, blue)").is_none());
    assert!(gradient("linear-gradient(to top bottom, red, blue)").is_none());
}

#[test]
fn background_layers_keep_the_top_image_and_the_final_colour() {
    let d = decls("background: linear-gradient(#34b75926,#2ea44f00),#2ea44f");
    assert!(matches!(d["background-image"], Value::Gradient(_)));
    assert_eq!(d["background-color"], rgb(0x2e, 0xa4, 0x4f));
    let d =
        decls("background: url(\"t.svg\"), linear-gradient(transparent, transparent) no-repeat");
    assert_eq!(d["background-image"], Value::ImageUrl("t.svg".into()));
    // A colour before the final layer: invalid.
    assert!(decls("background: red, url(a.png)").is_empty());
    let d = decls(
        "background-image: linear-gradient(#fdecff,#fbefff), linear-gradient(to right,#ffde00,#fff)",
    );
    assert!(matches!(d["background-image"], Value::Gradient(_)));
    assert_eq!(
        decls("background-image: none, url(b.png)")["background-image"],
        Value::ImageUrl("b.png".into())
    );
    assert!(decls("background-image: url(a.png), red").is_empty());
    assert_eq!(
        decls("background: currentColor")["background-color"],
        kw("currentcolor")
    );
}

// ---- compat round 7 3f: `mask` ----

#[test]
fn mask_shorthand_and_longhands_feed_the_painted_mask() {
    use super::super::{BackgroundSize, SizeAxis};
    let pct = |v: f32| Value::Length(v, Unit::Percent);
    let d = decls("-webkit-mask: url(i.svg) no-repeat center / 20px 10px");
    assert_eq!(d["mask-image"], Value::ImageUrl("i.svg".into()));
    assert_eq!(d["mask-position-x"], pct(50.0));
    assert_eq!(d["mask-position-y"], pct(50.0));
    assert_eq!(
        d["mask-size"],
        Value::BackgroundSize(BackgroundSize::Size(
            SizeAxis::Length(20.0, Unit::Px),
            SizeAxis::Length(10.0, Unit::Px)
        ))
    );
    assert_eq!(d["mask-repeat"], kw("no-repeat"));
    // What the shorthand leaves out resets; mask-only keywords parse.
    let d = decls("mask: url(a.png) alpha add");
    assert_eq!(d["mask-position-x"], pct(0.0));
    assert_eq!(d["mask-repeat"], kw("repeat"));
    assert_eq!(
        d["mask-size"],
        Value::BackgroundSize(BackgroundSize::Size(SizeAxis::Auto, SizeAxis::Auto))
    );
    // No colour in a mask layer.
    assert!(decls("mask: red url(a.png)").is_empty());
    // Longhands, the `-webkit-` spellings included.
    let d = decls(
        "-webkit-mask-image: url(b.svg); mask-position: right 2px top; -webkit-mask-repeat: repeat no-repeat; mask-size: contain",
    );
    assert_eq!(d["mask-image"], Value::ImageUrl("b.svg".into()));
    assert!(matches!(d["mask-position-x"], Value::Calc(_)));
    assert_eq!(d["mask-position-y"], pct(0.0));
    assert_eq!(d["mask-repeat"], kw("repeat-x"));
    assert_eq!(
        d["mask-size"],
        Value::BackgroundSize(BackgroundSize::Contain)
    );
    assert!(decls("mask-repeat: repeat-x repeat-y").is_empty());
}

// ---- compat round 4 step 5c-4: position values ----

#[test]
fn positions_take_keywords_in_either_order_and_edge_offsets() {
    let pct = |v: f32| Value::Length(v, Unit::Percent);
    let axes = |v: &str| {
        let d = decls(&format!("background-position: {v}"));
        (
            d.get("background-position-x").cloned(),
            d.get("background-position-y").cloned(),
        )
    };
    let some = |x: Value, y: Value| (Some(x), Some(y));
    assert_eq!(axes("top"), some(pct(50.0), pct(0.0)));
    assert_eq!(axes("right"), some(pct(100.0), pct(50.0)));
    assert_eq!(axes("10px"), some(px(10.0), pct(50.0)));
    assert_eq!(axes("top left"), some(pct(0.0), pct(0.0)));
    assert_eq!(axes("center bottom"), some(pct(50.0), pct(100.0)));
    assert_eq!(axes("-10px -20px"), some(px(-10.0), px(-20.0)));
    // Edge offsets: `right 8px` = calc(100% - 8px); `top 50%` = 50%.
    let (x, y) = axes("top 50% right 20px");
    assert_eq!(y, Some(pct(50.0)));
    assert!(matches!(x, Some(Value::Calc(_))), "{x:?}");
    let (x, y) = axes("right 8px center");
    assert!(matches!(x, Some(Value::Calc(_))));
    assert_eq!(y, Some(pct(50.0)));
    assert_eq!(axes("left 10px top 25%"), some(px(10.0), pct(25.0)));
    // A list keeps the first layer.
    assert_eq!(axes("left top, right bottom"), some(pct(0.0), pct(0.0)));
    for bad in [
        "top 10px",
        "left right",
        "10px left",
        "center 10px top",
        "top 1px bottom 2px",
        "a b",
    ] {
        assert_eq!(axes(bad), (None, None), "{bad}");
    }
    // In the shorthand too.
    let d = decls("background: url(a.png) no-repeat right 8px center / 4px");
    assert!(matches!(d["background-position-x"], Value::Calc(_)));
    // Parsed only (5c-4): validated, kept as text.
    assert_eq!(
        decls("object-position: center top")["object-position"],
        kw("center top")
    );
    assert_eq!(
        decls("transform-origin: top left")["transform-origin"],
        kw("top left")
    );
    assert_eq!(
        decls("transform-origin: 0 0 10px")["transform-origin"],
        kw("0 0 10px")
    );
    assert_eq!(
        decls("perspective-origin: 49% 50%")["perspective-origin"],
        kw("49% 50%")
    );
    assert!(
        decls("object-position: right 10px top").is_empty(),
        "3 values: background only"
    );
    assert!(decls("transform-origin: left 10px top 5px").is_empty());
    assert!(decls("transform-origin: 1px 2px 3%").is_empty());
}

// ---- compat round 6 3c: counters and `list-style` ----

#[test]
fn counter_properties_parse_names_numbers_and_reversed() {
    use super::super::CounterChange;
    let change = |name: &str, value: i32, reversed: bool, explicit: bool| CounterChange {
        name: name.into(),
        value,
        reversed,
        explicit,
    };
    let get = |body: &str, name: &str| decls(body).get(name).cloned();
    assert_eq!(
        get("counter-reset: a 1 B", "counter-reset"),
        Some(Value::CounterChanges(vec![
            change("a", 1, false, true),
            change("B", 0, false, false)
        ]))
    );
    assert_eq!(
        get("counter-increment: a b -2", "counter-increment"),
        Some(Value::CounterChanges(vec![
            change("a", 1, false, false),
            change("b", -2, false, true)
        ]))
    );
    assert_eq!(
        get("counter-reset: reversed(list-item) x", "counter-reset"),
        Some(Value::CounterChanges(vec![
            change("list-item", 0, true, false),
            change("x", 0, false, false)
        ]))
    );
    assert_eq!(
        get("counter-set: none", "counter-set"),
        Some(Value::Keyword("none".into()))
    );
    // A number with no name, `none` as a name, `reversed()` outside
    // `counter-reset`, two numbers in a row: dropped.
    for body in [
        "counter-reset: 1",
        "counter-increment: none 2",
        "counter-set: reversed(a)",
        "counter-reset: a 1 2",
        "counter-reset: a 1.5",
    ] {
        let name = body.split(':').next().unwrap();
        assert_eq!(get(body, name), None, "{body}");
    }
}

#[test]
fn list_style_shorthand_sets_all_three_longhands() {
    let kw = |k: &str| Value::Keyword(k.into());
    let longhands = |body: &str| {
        let d = decls(body);
        (
            d.get("list-style-position").cloned(),
            d.get("list-style-image").cloned(),
            d.get("list-style-type").cloned(),
        )
    };
    assert_eq!(
        longhands("list-style: none"),
        (Some(kw("outside")), Some(kw("none")), Some(kw("none")))
    );
    assert_eq!(
        longhands("list-style: none outside"),
        (Some(kw("outside")), Some(kw("none")), Some(kw("none")))
    );
    assert_eq!(
        longhands("list-style: Inside"),
        (Some(kw("inside")), Some(kw("none")), Some(kw("disc")))
    );
    assert_eq!(
        longhands("list-style: square inside"),
        (Some(kw("inside")), Some(kw("none")), Some(kw("square")))
    );
    assert_eq!(
        longhands("list-style: url(a.png) none"),
        (
            Some(kw("outside")),
            Some(Value::ImageUrl("a.png".into())),
            Some(kw("none"))
        )
    );
    assert_eq!(
        longhands("list-style: decimal none"),
        (Some(kw("outside")), Some(kw("none")), Some(kw("decimal")))
    );
    for body in [
        "list-style: disc circle",
        "list-style: inside outside",
        "list-style: none none none",
        "list-style: url(a.png) disc none",
        "list-style: 3",
    ] {
        assert_eq!(longhands(body), (None, None, None), "{body}");
    }
    assert_eq!(
        decls("list-style-type: Lower-Roman").get("list-style-type"),
        Some(&kw("lower-roman"))
    );
}
