//! The value-parser fixes the WPT reftests asked for (docs/wpt-reftest.md
//! "값 파서 세 가지"): absolute units, the `font` shorthand, negative values
//! where none go.

use super::*;

fn close(value: &Value, want: f32) {
    match value {
        Value::Length(v, Unit::Px) => assert!((v - want).abs() < 1e-3, "{v} vs {want}"),
        other => panic!("expected px, got {other:?}"),
    }
}

#[test]
fn absolute_units_are_px() {
    // CSS pins 1in = 96px; the others follow from it.
    let d = decls("width: 1in; height: 2.54cm; min-width: 25.4mm; max-width: 4Q; margin-top: 1pc");
    close(&d["width"], 96.0);
    close(&d["height"], 96.0);
    close(&d["min-width"], 96.0);
    close(&d["max-width"], 3.78);
    close(&d["margin-top"], 16.0);
    // Case-insensitive, and inside shorthands that read lengths.
    let d = decls("padding: 1IN 0; border-left-width: 0.5in");
    close(&d["padding-top"], 96.0);
    close(&d["border-left"], 48.0);
}

#[test]
fn absolute_units_in_calc_and_grid() {
    // A constant calc() folds to px.
    let d = decls("width: calc(1in - 6px); height: calc(1cm + 1%)");
    close(&d["width"], 90.0);
    assert!(matches!(d["height"], Value::Calc(_)), "{:?}", d["height"]);
    let d = decls("grid-template-columns: 1in 1fr");
    let Value::TrackList(list) = &d["grid-template-columns"] else {
        panic!("{:?}", d["grid-template-columns"]);
    };
    assert_eq!(list.tracks[0], TrackSize::Length(96.0, Unit::Px));
}

#[test]
fn font_shorthand_sets_its_longhands() {
    let d = decls("font: italic bold 12px/1.5 Ahem, serif");
    assert_eq!(d["font-style"], kw("italic"));
    assert_eq!(d["font-weight"], kw("bold"));
    assert_eq!(d["font-variant"], kw("normal"));
    assert_eq!(d["font-stretch"], kw("normal"));
    assert_eq!(d["font-size"], px(12.0));
    assert_eq!(d["line-height"], Value::Number(1.5));
    assert_eq!(
        d["font-family"],
        Value::FontFamilies(vec!["Ahem".into(), "serif".into()])
    );
}

#[test]
fn font_shorthand_resets_what_it_omits() {
    // An earlier longhand is overwritten by the shorthand's initial values.
    let d = decls("font-weight: bold; line-height: 3; font: 20px Ahem");
    assert_eq!(d["font-weight"], kw("normal"));
    assert_eq!(d["line-height"], kw("normal"));
    assert_eq!(d["font-size"], px(20.0));
    // Order of the optional parts is free; numbers are weights; keyword
    // and percentage sizes, length line heights.
    let d = decls("font: small-caps 700 normal large/20px 'Times New Roman'");
    assert_eq!(d["font-variant"], kw("small-caps"));
    assert_eq!(d["font-weight"], Value::Number(700.0));
    assert_eq!(d["font-size"], kw("large"));
    assert_eq!(d["line-height"], px(20.0));
    assert_eq!(
        d["font-family"],
        Value::FontFamilies(vec!["Times New Roman".into()])
    );
    let d = decls("font: 1in/normal Ahem");
    close(&d["font-size"], 96.0);
}

#[test]
fn invalid_font_shorthand_drops() {
    // An earlier `font-size` survives each invalid declaration.
    for body in [
        "font: 12px",                    // no family
        "font: bold Ahem",               // no size
        "font: italic italic 12px Ahem", // the same part twice
        "font: normal normal normal normal normal 12px Ahem",
        "font: -12px Ahem",
        "font: 12px/-1 Ahem",
        "font: 12px/ Ahem",
        "font: foo 12px Ahem",
        "font: caption", // system fonts aren't modelled
    ] {
        let d = decls(&format!("font-size: 7px; {body}"));
        assert_eq!(d["font-size"], px(7.0), "{body}");
        assert!(!d.contains_key("font-family"), "{body}");
    }
}

#[test]
fn font_shorthand_with_var_expands_per_longhand() {
    let d = decls("font: var(--f)");
    for name in ["font-size", "font-family", "line-height", "font-weight"] {
        assert!(matches!(d[name], Value::Unparsed { .. }), "{name}");
    }
    let d = decls("font: inherit");
    assert_eq!(d["font-size"], kw("inherit"));
    assert_eq!(d["font-family"], kw("inherit"));
}

#[test]
fn negative_sizes_drop() {
    // The earlier declaration stays, as in Chrome.
    let d = decls(
        "max-height: 10px; max-height: -1px; width: 5px; width: -5px; min-height: 1px; \
         min-height: -1em; padding-left: 2px; padding-left: -2px; font-size: 9px; \
         font-size: -9px; line-height: 2; line-height: -2; flex-basis: 3px; flex-basis: -3px",
    );
    assert_eq!(d["max-height"], px(10.0));
    assert_eq!(d["width"], px(5.0));
    assert_eq!(d["min-height"], px(1.0));
    assert_eq!(d["padding-left"], px(2.0));
    assert_eq!(d["font-size"], px(9.0));
    assert_eq!(d["line-height"], Value::Number(2.0));
    assert_eq!(d["flex-basis"], px(3.0));
    // The padding shorthand drops whole; margins and offsets keep negatives.
    let d = decls("padding: 1px; padding: 1px -1px; margin-top: -4px; top: -3px");
    assert_eq!(d["padding-right"], px(1.0));
    assert_eq!(d["margin-top"], px(-4.0));
    assert_eq!(d["top"], px(-3.0));
    // …but a negative math function in it clamps (Codex review on #52).
    let d = decls(
        "padding: 10px; padding: calc(1px - 2px) 3px; padding-left: 4px; padding-left: calc(1px - 9px)",
    );
    assert_eq!(d["padding-top"], px(0.0));
    assert_eq!(d["padding-right"], px(3.0));
    assert_eq!(d["padding-left"], px(0.0));
    let d = decls("padding: max(-5px, -1%) 1px");
    assert!(
        !matches!(d["padding-top"], Value::Length(n, _) if n < 0.0),
        "{:?}",
        d["padding-top"]
    );
    // Logical sizes go through the physical ones.
    let d = decls("max-block-size: 4px; max-block-size: -4px");
    assert_eq!(d["max-height"], px(4.0));
    // A negative calc() is clamped, not dropped (one with a percentage
    // later, at layout).
    let d = decls("width: calc(10px - 20px); max-height: calc(10% - 20px)");
    assert_eq!(d["width"], px(0.0));
    assert!(matches!(d["max-height"], Value::Calc(_)));
}
