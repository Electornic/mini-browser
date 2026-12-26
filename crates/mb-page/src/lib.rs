// Page orchestrator + JS bridge + IO — one page's state, scripts and
// network. Sits above rendering in the dep graph: drives the per-frame loop
// in `state::BrowserState`, owns the rquickjs runtime and its DOM bridge in
// `js`, and wraps `ureq` for fetch in `net`.
//
// The `pub use` re-exports of mb-dom / mb-style / mb-render give embedders
// (mb-agent, mb-mcp, mb-shell, the integration tests in `tests/`) a single
// `mb_page::*` namespace for the styled-tree primitives, paint commands and
// chrome layout. Inside this crate they double as the short
// `crate::css::Color` / `crate::layout::Rect` paths.
pub use mb_dom::{dom, html, profile};
pub use mb_render::{
    canvas2d, chrome, image_source, input, layout, palette, render, tab_strip, view,
};
pub use mb_style::{css, dom_select, style};

// (First: the modules below print with its macro.)
#[macro_use]
pub mod page_log;

pub mod async_runtime;
pub mod fonts;
pub mod js;
pub mod navigation;
pub mod net;
pub mod recent;
pub mod resource;
pub mod state;
mod woff;
