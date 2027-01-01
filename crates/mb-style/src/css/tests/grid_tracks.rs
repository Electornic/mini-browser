use super::*;

// ---- step 5b: grid track functions ----

fn tracks_of(css: &str) -> Option<super::super::TrackList> {
    let sheet = parse(&format!(".g {{ grid-template-columns: {css}; }}")).ok()?;
    match decl(&sheet, "grid-template-columns")? {
        Value::TrackList(list) => Some((**list).clone()),
        _ => None,
    }
}

#[test]
fn grid_repeat_n_expands() {
    use TrackSize as T;
    let px = |v| T::Length(v, Unit::Px);
    assert_eq!(
        tracks_of("repeat(3, 1fr)").unwrap().tracks,
        [T::Fraction(1.0); 3]
    );
    assert_eq!(
        tracks_of("repeat(2, 10px 1fr) 5px").unwrap().tracks,
        [
            px(10.0),
            T::Fraction(1.0),
            px(10.0),
            T::Fraction(1.0),
            px(5.0)
        ]
    );
    assert_eq!(
        tracks_of("REPEAT(2,auto)").unwrap().tracks,
        [T::Auto, T::Auto]
    );
    // A hostile count stops at the grid's 1000 tracks.
    assert_eq!(
        tracks_of("repeat(99999999, 1px)").unwrap().tracks.len(),
        1000
    );
    for bad in [
        "repeat(0, 1px)",
        "repeat(-1, 1px)",
        "repeat(2)",
        "repeat(2, )",
        "repeat(1.5, 1px)",
        "repeat(2, repeat(2, 1px))",
    ] {
        assert_eq!(tracks_of(bad), None, "{bad}");
    }
}

#[test]
fn grid_auto_repeat_and_fit_content_parse() {
    use super::super::TrackBreadth as B;
    use TrackSize as T;
    let list = tracks_of("100px repeat(auto-fit, minmax(10rem, 1fr)) 1fr").unwrap();
    assert_eq!(list.tracks, [T::Length(100.0, Unit::Px), T::Fraction(1.0)]);
    let auto = list.auto_repeat.unwrap();
    assert!(auto.fit);
    assert_eq!(auto.at, 1);
    assert_eq!(
        auto.tracks,
        [T::MinMax(B::Length(10.0, Unit::Rem), B::Fraction(1.0))]
    );
    assert!(
        !tracks_of("repeat(auto-fill, 50px 20%)")
            .unwrap()
            .auto_repeat
            .unwrap()
            .fit
    );
    // One auto repeat per list, with definite sizes only.
    for bad in [
        "repeat(auto-fill, 1px) repeat(auto-fit, 1px)",
        "repeat(auto-fill, auto)",
        "repeat(auto-fill, 1fr)",
        "repeat(auto-fill, minmax(min-content, 1fr))",
    ] {
        assert_eq!(tracks_of(bad), None, "{bad}");
    }
    assert_eq!(
        tracks_of("fit-content(200px) fit-content(20%)")
            .unwrap()
            .tracks,
        [
            T::FitContent(B::Length(200.0, Unit::Px)),
            T::FitContent(B::Length(20.0, Unit::Percent))
        ]
    );
    assert_eq!(tracks_of("fit-content(1fr)"), None);
}

#[test]
fn grid_line_names_are_kept() {
    let list =
        tracks_of("[full-start a] 1fr [content-start] minmax(0, 48rem) [content-end] [x]").unwrap();
    assert_eq!(list.tracks.len(), 2);
    let names: Vec<Vec<&str>> = list
        .names
        .iter()
        .map(|n| n.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        names,
        [
            vec!["full-start", "a"],
            vec!["content-start"],
            vec!["content-end", "x"]
        ]
    );
    // Names inside `repeat()` repeat with the tracks.
    let list = tracks_of("repeat(2, [col] 1px)").unwrap();
    assert_eq!(
        list.names,
        [vec!["col".to_string()], vec!["col".to_string()], vec![]]
    );
    // A list without names keeps none.
    assert!(tracks_of("1px 2px").unwrap().names.is_empty());
    assert_eq!(tracks_of("[a 1px] 1fr"), None);
}

#[test]
fn grid_tracks_take_calc_and_viewport_units() {
    use super::super::TrackBreadth as B;
    use TrackSize as T;
    let list = tracks_of("repeat(2, calc(50% - 16px)) calc(1px + 2px) 10vw").unwrap();
    assert_eq!(list.tracks.len(), 4);
    assert!(matches!(list.tracks[0], T::Calc(_)));
    assert_eq!(list.tracks[0], list.tracks[1]);
    assert_eq!(list.calcs.len(), 1);
    assert_eq!(list.tracks[2], T::Length(3.0, Unit::Px));
    assert_eq!(list.tracks[3], T::Length(10.0, Unit::Vw));
    let list = tracks_of("minmax(calc(10% + 1px), 1fr)").unwrap();
    assert!(matches!(
        list.tracks[0],
        T::MinMax(B::Calc(0), B::Fraction(_))
    ));
}

#[test]
fn grid_template_shorthand_takes_repeat_and_names() {
    let sheet = parse(".g { grid-template: auto 1fr / [a] repeat(2, 1fr) [b]; }").unwrap();
    match decl(&sheet, "grid-template-columns") {
        Some(Value::TrackList(list)) => {
            assert_eq!(list.tracks, [TrackSize::Fraction(1.0); 2]);
            assert_eq!(list.names.len(), 3);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn text_shadow_none_parses() {
    // Was a parse drop (17 in the corpus, step 5r).
    assert_eq!(
        decls("text-shadow: none").get("text-shadow"),
        Some(&Value::Keyword("none".into()))
    );
    assert!(decls("text-shadow: none 1px 1px").is_empty());
}

#[test]
fn repeated_line_names_have_a_limit() {
    // Code audit 2027-01: each repeat copies all the names of its line, so
    // 129 KB of CSS became 1.1 GB.
    let names = "name ".repeat(20_000);
    let list = tracks_of(&format!("repeat(1000, [{names}] 1px)")).unwrap();
    assert_eq!(list.tracks.len(), 1000);
    let kept: usize = list.names.iter().map(Vec::len).sum();
    assert!(kept < 100_000, "{kept} names");
    // What pages write is all there.
    let list = tracks_of("repeat(1000, [first] 1px [last])").unwrap();
    assert_eq!(list.names[500], ["last", "first"]);
    assert_eq!(list.names[1000], ["last"]);
}
