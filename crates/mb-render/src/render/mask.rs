//! `mask-image` (compat round 7 3f): one `url()` image — SVG or raster,
//! `data:` URLs included — used as an alpha mask over the box's
//! `background-color`. The icon pattern every target uses (enwiki's
//! toolbar and TOC icons, daum's and naver's sprites): a coloured box,
//! the image's shape cut out of it.
//!
//! What is masked is the background colour only: the box's other own
//! paint (border, background image, text) and its descendants paint
//! unmasked — an approximation; the icon boxes have none of those. A
//! gradient mask isn't drawn (the box paints unmasked, as before).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::css::{BackgroundSize, SizeAxis, Value};
use crate::layout::{LayoutBox, Rect};

use super::display_list::{PaintContext, apply_alpha, background_tile_size};
use super::{DisplayCommand, ImageCommand};

/// The mask paint of `layout_box`: `None` when it has no `url()` mask
/// (paint its background as usual), `Some(None)` when the mask leaves
/// nothing (no colour, the image hasn't loaded or doesn't decode — Chrome
/// treats a mask image that failed as transparent), else the tinted image.
pub(super) fn mask_command(
    layout_box: &LayoutBox,
    alpha: f32,
    ctx: &PaintContext,
) -> Option<Option<DisplayCommand>> {
    let node = layout_box.styled_node()?;
    let Some(Value::ImageUrl(raw)) = node.value("mask-image") else {
        return None;
    };
    Some(tinted(layout_box, node, raw, alpha, ctx))
}

fn tinted(
    layout_box: &LayoutBox,
    node: &crate::style::StyledNode,
    raw: &str,
    alpha: f32,
    ctx: &PaintContext,
) -> Option<DisplayCommand> {
    let color = match node.value("background-color") {
        Some(Value::Color(color)) if color.a > 0 => apply_alpha(*color, alpha),
        _ => return None,
    };
    let (width, height, pixels) = mask_image(raw, ctx)?;
    // `mask-origin` / `mask-clip` are `border-box` initially (not the
    // background's padding box).
    let area = layout_box.dimensions.border_box();
    if area.width <= 0.0 || area.height <= 0.0 {
        return None;
    }
    let size = match node.value("mask-size") {
        Some(Value::BackgroundSize(size)) => *size,
        _ => BackgroundSize::Size(SizeAxis::Auto, SizeAxis::Auto),
    };
    let (tile_w, tile_h) =
        background_tile_size(size, area.width, area.height, width as f32, height as f32)?;
    let offset = |name: &str, free: f32| match crate::layout::length_like(node, name) {
        Some(length) => length.resolve(free),
        None => 0.0,
    };
    let tile = Rect {
        x: area.x + offset("mask-position-x", area.width - tile_w),
        y: area.y + offset("mask-position-y", area.height - tile_h),
        width: tile_w,
        height: tile_h,
    };
    let (repeat_x, repeat_y) = match node.value("mask-repeat") {
        Some(Value::Keyword(k)) => match k.as_str() {
            "no-repeat" => (false, false),
            "repeat-x" => (true, false),
            "repeat-y" => (false, true),
            _ => (true, true),
        },
        _ => (true, true),
    };
    // Painted: the border box, cut down to the tile on an axis that
    // doesn't repeat.
    let span = |start: f32, len: f32, tile_start: f32, tile_len: f32, repeat: bool| {
        if repeat {
            (start, len)
        } else {
            let from = start.max(tile_start);
            let to = (start + len).min(tile_start + tile_len);
            (from, to - from)
        }
    };
    let (x, w) = span(area.x, area.width, tile.x, tile.width, repeat_x);
    let (y, h) = span(area.y, area.height, tile.y, tile.height, repeat_y);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(DisplayCommand::Image(ImageCommand {
        x,
        y,
        width: w,
        height: h,
        source_width: width,
        source_height: height,
        pixels,
        source_x: 0.0,
        source_y: 0.0,
        tile: Some(tile),
        tint: Some(color),
        repeat: repeat_x || repeat_y,
        opacity: 1.0,
    }))
}

type Decoded = (usize, usize, Rc<Vec<u32>>);

/// The mask image: a fetched one from the page's image map (keyed like
/// `background-image`), or a `data:` URL decoded here — the fetcher only
/// speaks http(s), and the daum / naver / kakaocorp masks are `data:`
/// SVGs, often behind `var()`.
fn mask_image(raw: &str, ctx: &PaintContext) -> Option<Decoded> {
    if raw.len() > 5 && raw[..5].eq_ignore_ascii_case("data:") {
        return data_image(raw);
    }
    let key = if raw.contains("://") {
        raw.to_string()
    } else {
        ctx.base_url?.resolve(raw).ok()?.to_string()
    };
    let image = ctx.images.get(&key)?;
    Some((image.width, image.height, Rc::new(image.pixels.clone())))
}

/// Decoded `data:` images by URL (hash and length): the display list is
/// rebuilt on every change, and decoding an SVG each time would show in a
/// scroll. Failures are kept too (`None`). Evicted oldest first past
/// `BUDGET_PIXELS`.
struct DataCache {
    entries: HashMap<(u64, usize), Option<Decoded>>,
    order: VecDeque<(u64, usize)>,
    pixels: usize,
}

const BUDGET_PIXELS: usize = 16 * 1024 * 1024; // 64 MB of `u32`s

thread_local! {
    static DATA_IMAGES: RefCell<DataCache> = RefCell::new(DataCache {
        entries: HashMap::new(),
        order: VecDeque::new(),
        pixels: 0,
    });
}

fn data_image(raw: &str) -> Option<Decoded> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    raw.hash(&mut hasher);
    let key = (hasher.finish(), raw.len());
    if let Some(hit) = DATA_IMAGES.with(|cache| cache.borrow().entries.get(&key).cloned()) {
        return hit;
    }
    let decoded = crate::resource::data_url_bytes(raw)
        .and_then(|bytes| crate::resource::decode_image_pixels(&bytes).ok())
        .map(|(w, h, pixels)| (w, h, Rc::new(pixels)));
    DATA_IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let size = decoded.as_ref().map_or(0, |(w, h, _)| w * h);
        while cache.pixels + size > BUDGET_PIXELS {
            let Some(old) = cache.order.pop_front() else {
                break;
            };
            if let Some(Some((w, h, _))) = cache.entries.remove(&old) {
                cache.pixels -= w * h;
            }
        }
        cache.pixels += size;
        cache.order.push_back(key);
        cache.entries.insert(key, decoded.clone());
    });
    decoded
}
