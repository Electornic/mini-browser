// What a computed value can change downstream (compat round 8 0a).
//
// Round 8 rebuilds only what a style change can reach: a change to a
// property in the paint list leaves every box where it was, so the layout
// can stay and only the display list is drawn again (stage 2). Everything
// else — and any name this table doesn't know — is treated as reaching
// layout: a wrong "paint" would leave boxes where they no longer belong,
// a wrong "layout" only costs time (docs/compat-round8.md D5).

/// What a change to one computed property can reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropertyEffect {
    /// Only how boxes are drawn (or hit): colours, shadows, opacity,
    /// visibility, transforms. Every box keeps its size and place.
    Paint,
    /// Box sizes or places may move — or the table doesn't know.
    Layout,
}

/// What a change to `name` (a longhand, as the style pass stores it) can
/// reach. Conservative: an unknown name is [`PropertyEffect::Layout`].
pub fn property_effect(name: &str) -> PropertyEffect {
    if PAINT_PROPERTIES.contains(&name) || PAINT_PREFIXES.iter().any(|p| name.starts_with(p)) {
        PropertyEffect::Paint
    } else {
        PropertyEffect::Layout
    }
}

/// Whether the style pass hands `name` down to children
/// (`INHERITED_PROPERTIES` — this engine's list, not CSS's whole one).
pub fn is_inherited(name: &str) -> bool {
    super::INHERITED_PROPERTIES.contains(&name)
}

/// Properties that never move a box in this engine. A border's colour is
/// here but its style and width are not (`border-style: none` takes the
/// width away); `visibility: hidden` keeps the box's space. `transform`
/// and `filter` are not: going from `none` to a value makes the box the
/// containing block of its `position: fixed` descendants
/// (`layout::establishes_fixed_containing_block`), and a transformed
/// inline stops splitting across lines (`line_flow::flows_through`) — the
/// transform properties, `filter`, `backdrop-filter` and `will-change`
/// stay layout until a contextual check can tell a value ↔ value change.
const PAINT_PROPERTIES: &[&str] = &[
    "color",
    "background-color",
    "background-image",
    "background-position",
    "background-position-x",
    "background-position-y",
    "background-repeat",
    "background-size",
    "background-clip",
    "background-origin",
    "background-attachment",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "outline-color",
    "outline-style",
    "outline-width",
    "outline-offset",
    "box-shadow",
    // Rounded corners are painted (and clip paint); no layout reads them.
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "border-start-start-radius",
    "border-start-end-radius",
    "border-end-start-radius",
    "border-end-end-radius",
    "text-shadow",
    "opacity",
    "visibility",
    "cursor",
    "pointer-events",
    "caret-color",
    "accent-color",
    "z-index",
    "mix-blend-mode",
    "clip-path",
    "mask-image",
    "-webkit-mask-image",
    "user-select",
    "-webkit-user-select",
];

/// Name prefixes of paint-only families: `text-decoration-*` (the
/// underline sits inside the line box), SVG paint, and the animation
/// properties (this engine doesn't run them).
const PAINT_PREFIXES: &[&str] = &[
    "text-decoration",
    "fill",
    "stroke",
    "transition",
    "animation",
];
