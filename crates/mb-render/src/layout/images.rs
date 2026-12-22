// Natural sizes of the page's loaded images, for layout (WPT
// `flex-aspect-ratio-img-*`). Images are fetched by the page (mb-page) and
// handed to the view builder by URL; layout runs on the styled tree only,
// so the view builder lends it each image's pixel size for one layout pass
// — the same URL key paint uses (`display_list`'s `<img>` lookup: an
// absolute `src` as written, else resolved against the page URL).
//
// Without this every `<img>` was laid out at its `width`/`height`
// attributes or 200×150, whatever the picture: an image's natural size and
// ratio (CSS Images 3 §4.1) never reached a box.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::{
    canvas2d::canvas_size, css::media::MediaContext, dom::NodeType, image_source,
    resource::LoadedImage, style::StyledNode, url::Url,
};

struct NaturalSizes {
    /// URL → natural (width, height) in CSS px (a raster pixel is a CSS
    /// px; an SVG's own size, not its raster's).
    sizes: HashMap<String, (f32, f32)>,
    base_url: Option<Url>,
    /// For `srcset` `w` candidates (`image_source::img_source`).
    viewport: MediaContext,
}

std::thread_local! {
    static NATURAL_SIZES: RefCell<Option<NaturalSizes>> = const { RefCell::new(None) };
}

/// Runs `f` (a layout) with the natural sizes of `images` visible to it.
/// `base_url` resolves a relative `src`, and `viewport` picks a `srcset`
/// candidate, as paint does.
pub fn with_natural_image_sizes<R>(
    images: &HashMap<String, LoadedImage>,
    base_url: Option<&Url>,
    viewport: MediaContext,
    f: impl FnOnce() -> R,
) -> R {
    let sizes = images
        .iter()
        .map(|(key, image)| (key.clone(), image.natural_size()))
        .filter(|(_, (width, height))| *width > 0.0 && *height > 0.0)
        .collect();
    let previous = NATURAL_SIZES.with(|cell| {
        cell.replace(Some(NaturalSizes {
            sizes,
            base_url: base_url.cloned(),
            viewport,
        }))
    });
    // Put the outer value back even if layout panics (a nested call, a
    // test harness that catches panics).
    struct Restore(Option<NaturalSizes>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            NATURAL_SIZES.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let _restore = Restore(previous);
    f()
}

/// The natural (width, height) of a replaced box: a `<canvas>`'s bitmap size
/// ([`canvas_size`]), or that of an `<img>` whose picture has loaded: the
/// chosen source's (`srcset` or `src`) over its density — a `2x` picture
/// lays out at half its pixel size. A `data:` picture is decoded here
/// (paint reuses it — `image_source::data_image`).
pub(super) fn natural_size(node: &StyledNode) -> Option<(f32, f32)> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    if element.tag_name == "canvas" {
        let (width, height) = canvas_size(element);
        return (width > 0 && height > 0).then_some((width as f32, height as f32));
    }
    if element.tag_name != "img" {
        return None;
    }
    NATURAL_SIZES.with(|cell| {
        let cell = cell.borrow();
        let natural = cell.as_ref()?;
        let source = image_source::img_source(&element.attributes, &natural.viewport)?;
        let (width, height) = match image_source::data_image(source.url) {
            Some(image) => image.natural_size(),
            None => {
                let key = image_source::image_key(source.url, natural.base_url.as_ref())?;
                *natural.sizes.get(&key)?
            }
        };
        if !(width > 0.0 && height > 0.0) {
            return None;
        }
        let density = if source.density > 0.0 {
            source.density
        } else {
            1.0
        };
        Some((width / density, height / density))
    })
}
