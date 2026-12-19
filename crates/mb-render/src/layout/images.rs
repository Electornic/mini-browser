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

use crate::{dom::NodeType, resource::LoadedImage, style::StyledNode, url::Url};

struct NaturalSizes {
    /// URL → natural (width, height) in CSS px (a raster pixel is a CSS
    /// px; an SVG's own size, not its raster's).
    sizes: HashMap<String, (f32, f32)>,
    base_url: Option<Url>,
}

std::thread_local! {
    static NATURAL_SIZES: RefCell<Option<NaturalSizes>> = const { RefCell::new(None) };
}

/// Runs `f` (a layout) with the natural sizes of `images` visible to it.
/// `base_url` resolves a relative `src`, as paint does.
pub fn with_natural_image_sizes<R>(
    images: &HashMap<String, LoadedImage>,
    base_url: Option<&Url>,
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

/// The natural (width, height) of an `<img>` whose picture has loaded.
pub(super) fn natural_size(node: &StyledNode) -> Option<(f32, f32)> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    if element.tag_name != "img" {
        return None;
    }
    let raw = element.attributes.get("src")?.as_str();
    if raw.trim().is_empty() {
        return None;
    }
    NATURAL_SIZES.with(|cell| {
        let cell = cell.borrow();
        let natural = cell.as_ref()?;
        if raw.contains("://") {
            return natural.sizes.get(raw).copied();
        }
        let key = natural.base_url.as_ref()?.resolve(raw).ok()?.to_string();
        natural.sizes.get(&key).copied()
    })
}
