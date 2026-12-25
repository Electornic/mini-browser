// Rendering: layout + paint. Consumes mb-style's styled tree and produces
// paint commands the shell can rasterise. mb-page drives it through
// `view::build_document_view` per frame.
//
//   canvas   = the bitmap a page draws on through `getContext('2d')`
//   layout   = box-tree builder (taffy-backed; legacy block/inline/flex/grid
//              algorithms still cover boundary cases)
//   render   = display-list paint commands + tiny-skia / cosmic-text rasteriser
//                 (`render::display_list` is the LayoutBox -> paint-command
//                  walker; the per-frame view assembler is the sibling `view`
//                  module below)
//   chrome   = address-bar + back/forward UI as paint commands
//   tab_strip = the tabs above it, in a window with tabs
//   palette  = design tokens (role colors, neutrals) shared with mb-mcp
//   view         = per-frame DocumentView assembler (paint commands + link
//                  rects + layout root) and hit testing for hover / clicks
//   font_system  = shared cosmic-text FontSystem + swash glyph cache
//   input        = per-frame WindowInput shape (winit driver lives in the shell)
//
// `pub(crate) use mb_dom::{…}` / `mb_style::{…}` keep the short
// `crate::css::Color` / `crate::dom::NodeType` paths inside this crate.
// They are not re-exported — consumers reach mb-dom / mb-style directly or
// through mb-page's single namespace.
#[cfg(test)]
pub(crate) use mb_dom::html;
pub(crate) use mb_dom::{dom, resource, url};
pub(crate) use mb_style::{css, style};

pub mod canvas2d;
pub mod chrome;
mod font_chars;
mod font_names;
pub mod font_system;
pub mod image_source;
pub mod input;
pub mod layout;
pub mod palette;
pub mod render;
pub mod tab_strip;
pub mod view;
