//! Which picture an `<img>` shows, and where its pixels are.
//!
//! - [`img_source`]: HTML's "selecting an image source" from `srcset` /
//!   `sizes` / `src`. Lazy loaders put the real picture in `srcset` and a
//!   1×1 `data:` placeholder in `src`; without this the placeholder was the
//!   picture. The pick is for a device pixel ratio of 1: the smallest
//!   density ≥ 1, else the largest.
//! - [`image_key`]: the image-map key of a chosen URL — what navigation
//!   fetches under, what `js/images.rs` requests, what paint and layout look
//!   up. One function so the four never disagree.
//! - [`data_image`]: a `data:` URL's picture, decoded here on the view's
//!   thread and kept (the fetchers speak http(s) only). `<img>` and
//!   `mask-image` share it.
//!
//! Approximations: `<picture>` / `<source>` aren't read (the `<img>`'s own
//! attributes decide); `sizes` lengths are `px`, `em`/`rem` (16px), `vw`,
//! `vh`, `vmin`, `vmax` — an entry in another unit (`calc()`, `auto`) is
//! skipped, as an invalid one is.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

use crate::css::media::{self, MediaContext, MediaQueryList};
use crate::dom::AttrMap;
use crate::url::Url;

/// The picture an `<img>` asks for: a URL as written and its density (a
/// `2x` candidate's natural size is half its pixel size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageSource<'a> {
    pub url: &'a str,
    pub density: f32,
}

/// The `<img>`'s current source: a `srcset` candidate, else `src`. `None`
/// when it has neither (`src` is returned as written, empty included —
/// callers treat an empty one as they did).
pub fn img_source<'a>(attributes: &'a AttrMap, viewport: &MediaContext) -> Option<ImageSource<'a>> {
    let src = attributes.get("src").map(String::as_str);
    let candidates = attributes
        .get("srcset")
        .map(|srcset| parse_srcset(srcset))
        .unwrap_or_default();
    if candidates.is_empty() {
        return src.map(|url| ImageSource { url, density: 1.0 });
    }
    let has_width = candidates
        .iter()
        .any(|c| matches!(c.descriptor, Descriptor::Width(_)));
    let slot = if has_width {
        let sizes = attributes.get("sizes").map(String::as_str);
        if sizes.is_some_and(reads_viewport_height) {
            HEIGHT_READ.with(|read| read.set(true));
        }
        source_size(sizes, viewport)
    } else {
        viewport.viewport_width
    };
    let mut set: Vec<ImageSource<'a>> = candidates
        .iter()
        .map(|candidate| ImageSource {
            url: candidate.url,
            density: match candidate.descriptor {
                Descriptor::None => 1.0,
                Descriptor::Density(x) => x,
                Descriptor::Width(w) => w / slot.max(1.0),
            },
        })
        .collect();
    // HTML: `src` joins as `1x` when no candidate is `1x` and none has a
    // width.
    if let Some(src) = src.filter(|s| !s.trim().is_empty())
        && !has_width
        && !set.iter().any(|s| s.density == 1.0)
    {
        set.push(ImageSource {
            url: src,
            density: 1.0,
        });
    }
    let at_least_one = set
        .iter()
        .filter(|s| s.density >= 1.0)
        .min_by(|a, b| a.density.total_cmp(&b.density));
    at_least_one
        .or_else(|| set.iter().max_by(|a, b| a.density.total_cmp(&b.density)))
        .copied()
}

thread_local! {
    /// A pick on this thread read the viewport height (see
    /// [`track_viewport_height_reads`]).
    static HEIGHT_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` (a view's layout and paint) and says whether an `<img>` pick
/// in it depended on the viewport height — a `sizes` with `vh` or a height
/// condition. The view cache keys only the width otherwise, so a
/// height-only resize would keep the old pick (Codex review on PR #10).
pub fn track_viewport_height_reads<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let outer = HEIGHT_READ.with(|read| read.replace(false));
    let result = f();
    let read = HEIGHT_READ.with(|read| read.replace(outer));
    if read {
        HEIGHT_READ.with(|cell| cell.set(true));
    }
    (result, read)
}

/// Whether a `sizes` value can depend on the viewport height (by its text —
/// a conservative look: a match means "maybe").
fn reads_viewport_height(sizes: &str) -> bool {
    let lower = sizes.to_ascii_lowercase();
    [
        "vh",
        "vmin",
        "vmax",
        "height",
        "orientation",
        "aspect-ratio",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// The image-map key of `raw` (a chosen source): a `data:` URL as itself
/// (trimmed), an absolute URL as written, anything else resolved against
/// `base`. `None` for an empty value or one that doesn't resolve.
pub fn image_key(raw: &str, base: Option<&Url>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_data_url(trimmed) {
        return Some(trimmed.to_string());
    }
    if raw.contains("://") {
        return Some(raw.to_string());
    }
    Some(base?.resolve(raw).ok()?.to_string())
}

/// `text` starts with `data:` (any case). By `get`, which is `None` rather
/// than a panic when byte 5 falls inside a character (`한글.png`).
pub fn is_data_url(text: &str) -> bool {
    text.trim_start()
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Descriptor {
    None,
    Density(f32),
    Width(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Candidate<'a> {
    url: &'a str,
    descriptor: Descriptor,
}

/// HTML "parse a srcset attribute": URL = a run of non-space (a `data:`
/// URL's commas are part of it), a trailing comma ends a candidate with no
/// descriptors, else descriptors up to a comma outside parentheses. A
/// candidate with bad descriptors is dropped.
fn parse_srcset(srcset: &str) -> Vec<Candidate<'_>> {
    let bytes = srcset.as_bytes();
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c');
    let mut candidates = Vec::new();
    let mut pos = 0;
    loop {
        while pos < bytes.len() && (is_space(bytes[pos]) || bytes[pos] == b',') {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let start = pos;
        while pos < bytes.len() && !is_space(bytes[pos]) {
            pos += 1;
        }
        let mut url = &srcset[start..pos];
        let descriptors: &str = if url.ends_with(',') {
            url = url.trim_end_matches(',');
            ""
        } else {
            let from = pos;
            let mut depth = 0usize;
            while pos < bytes.len() {
                match bytes[pos] {
                    b'(' => depth += 1,
                    b')' => depth = depth.saturating_sub(1),
                    b',' if depth == 0 => break,
                    _ => {}
                }
                pos += 1;
            }
            &srcset[from..pos]
        };
        if url.is_empty() {
            continue;
        }
        if let Some(descriptor) = parse_descriptors(descriptors) {
            candidates.push(Candidate { url, descriptor });
        }
    }
    candidates
}

/// A candidate's descriptors: at most one `w` or one `x` (an `h` only
/// beside a `w`, and ignored). `None` = invalid.
fn parse_descriptors(text: &str) -> Option<Descriptor> {
    let mut width = None;
    let mut density = None;
    let mut height = None;
    for token in text.split_ascii_whitespace() {
        // By the last *character*: a byte split lands inside `☃`.
        let Some(unit) = token.chars().last() else {
            continue;
        };
        let number = &token[..token.len() - unit.len_utf8()];
        match unit {
            'w' => {
                let value: u32 = number.parse().ok().filter(|&v| v > 0)?;
                if width.replace(value).is_some() || density.is_some() {
                    return None;
                }
            }
            'x' => {
                let value: f32 = number.parse().ok().filter(|v: &f32| v.is_finite())?;
                if value < 0.0 || density.replace(value).is_some() || width.is_some() {
                    return None;
                }
            }
            'h' => {
                let value: u32 = number.parse().ok().filter(|&v| v > 0)?;
                if height.replace(value).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if height.is_some() && width.is_none() {
        return None;
    }
    Some(match (width, density) {
        (Some(w), _) => Descriptor::Width(w as f32),
        (_, Some(x)) => Descriptor::Density(x),
        _ => Descriptor::None,
    })
}

/// `sizes`: the first entry whose media condition matches, as CSS px; the
/// default (and an unreadable list) is `100vw`.
fn source_size(sizes: Option<&str>, viewport: &MediaContext) -> f32 {
    let fallback = viewport.viewport_width;
    let Some(sizes) = sizes else {
        return fallback;
    };
    for entry in split_top_level_commas(sizes) {
        let entry = entry.trim();
        // The size is the last component; anything before is the
        // condition. A size isn't parenthesised, so the split is the last
        // space outside parentheses.
        let (condition, size) = match last_top_level_space(entry) {
            Some(at) => (entry[..at].trim(), entry[at..].trim()),
            None => ("", entry),
        };
        let Some(px) = size_length(size, viewport) else {
            continue;
        };
        if condition.is_empty() || media::evaluate(&MediaQueryList::parse(condition), viewport) {
            return px;
        }
    }
    fallback
}

fn split_top_level_commas(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn last_top_level_space(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut last = None;
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c.is_ascii_whitespace() && depth == 0 => last = Some(at),
            _ => {}
        }
    }
    last
}

/// A `sizes` length in CSS px (non-negative); `None` for anything else.
fn size_length(text: &str, viewport: &MediaContext) -> Option<f32> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f32 = number.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let (w, h) = (viewport.viewport_width, viewport.viewport_height);
    let px = match unit.to_ascii_lowercase().as_str() {
        "px" => value,
        "" if value == 0.0 => 0.0,
        "em" | "rem" => value * 16.0,
        "vw" => value * w / 100.0,
        "vh" => value * h / 100.0,
        "vmin" => value * w.min(h) / 100.0,
        "vmax" => value * w.max(h) / 100.0,
        _ => return None,
    };
    Some(px)
}

/// A decoded `data:` picture: pixel size, pixels (shared — the display list
/// is rebuilt on every change) and the natural size when it isn't the pixel
/// size (an SVG's own).
#[derive(Debug, Clone)]
pub struct DataImage {
    pub width: usize,
    pub height: usize,
    pub pixels: std::sync::Arc<Vec<u32>>,
    pub natural: Option<(f32, f32)>,
}

impl DataImage {
    pub fn natural_size(&self) -> (f32, f32) {
        self.natural
            .unwrap_or((self.width as f32, self.height as f32))
    }
}

/// Decoded `data:` images by URL (hash and length), failures too (`None`):
/// decoding an SVG on every display list would show in a scroll. Evicted
/// oldest first past `BUDGET_PIXELS`.
struct DataCache {
    entries: HashMap<(u64, usize), Option<DataImage>>,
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

/// The picture of the `data:` URL `raw` (`None`: not a `data:` URL, or it
/// doesn't decode).
pub fn data_image(raw: &str) -> Option<DataImage> {
    let raw = raw.trim();
    if !is_data_url(raw) {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    raw.hash(&mut hasher);
    let key = (hasher.finish(), raw.len());
    if let Some(hit) = DATA_IMAGES.with(|cache| cache.borrow().entries.get(&key).cloned()) {
        return hit;
    }
    let decoded = crate::resource::data_url_bytes(raw)
        .and_then(|bytes| crate::resource::decode_image_pixels(&bytes).ok())
        .map(|(width, height, pixels, natural)| DataImage {
            width,
            height,
            pixels: std::sync::Arc::new(pixels),
            natural,
        });
    DATA_IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let size = decoded
            .as_ref()
            .map_or(0, |image| image.width * image.height);
        while cache.pixels + size > BUDGET_PIXELS {
            let Some(old) = cache.order.pop_front() else {
                break;
            };
            if let Some(Some(image)) = cache.entries.remove(&old) {
                cache.pixels -= image.width * image.height;
            }
        }
        cache.pixels += size;
        cache.order.push_back(key);
        cache.entries.insert(key, decoded.clone());
    });
    decoded
}

#[cfg(test)]
mod tests;
