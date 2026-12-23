use super::{
    BackgroundSize, BoxShadow, ClipBox, ClipEdge, ClipFunction, Color, GradientDirection,
    GradientKind, GridLine, SizeAxis, Stylesheet, TextShadow, TrackSize, TransformOp, Unit, Value,
    parse,
};

mod colors;
mod colors_units;
mod content_gradients_position;
mod font_face;
mod grid;
mod grid_tracks;
mod important;
mod layout_values;
mod rules_selectors;
mod shadows_transforms;
mod shorthands_media;
mod value_gaps;
mod value_parser_wpt;
mod values_basic;

/// `(name, value, important)` of every declaration in the sheet.
fn flagged(css: &str) -> Vec<(String, Value, bool)> {
    parse(css)
        .unwrap()
        .rules
        .iter()
        .flat_map(|r| &r.declarations)
        .map(|d| (d.name.clone(), d.value.clone(), d.important))
        .collect()
}

/// Every declaration of `.a{…}` as `name → value`, in order (a later
/// duplicate wins, like the cascade).
fn decls(body: &str) -> std::collections::BTreeMap<String, Value> {
    flagged(&format!(".a{{{body}}}"))
        .into_iter()
        .map(|(name, value, _)| (name, value))
        .collect()
}

fn px(v: f32) -> Value {
    Value::Length(v, Unit::Px)
}

fn kw(k: &str) -> Value {
    Value::Keyword(k.into())
}

fn rgb(r: u8, g: u8, b: u8) -> Value {
    Value::Color(Color { r, g, b, a: 255 })
}

fn decl<'a>(sheet: &'a Stylesheet, name: &str) -> Option<&'a Value> {
    sheet.rules[0]
        .declarations
        .iter()
        .find(|d| d.name == name)
        .map(|d| &d.value)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Value {
    Value::Color(Color { r, g, b, a })
}

fn length(v: f32) -> Value {
    Value::Length(v, super::Unit::Px)
}
