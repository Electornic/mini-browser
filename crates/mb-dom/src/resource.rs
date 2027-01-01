// Pure data + decoder half of the resource layer. The fetching half (which
// reaches into `net::*`) lives in `mb-page::resource`. Rendering only ever
// reads `LoadedImage`'s pixel buffer, so keeping the data type in mb-dom
// lets mb-render stay below the page layer.

use crate::url::{NetworkError, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceError {
    MissingHref,
    MissingSrc,
    DecodeImage(String),
    Network(NetworkError),
}

impl From<NetworkError> for ResourceError {
    fn from(value: NetworkError) -> Self {
        Self::Network(value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedImage {
    pub url: Url,
    pub width: usize,
    pub height: usize,
    /// The picture's natural size in CSS px when it isn't `width` ×
    /// `height` — an SVG's own size, which its raster can round up or scale
    /// down to the raster limit. `None`: the pixel size is the natural size.
    /// Layout reads [`LoadedImage::natural_size`].
    pub natural: Option<(f32, f32)>,
    /// Row-major `0xTTRRGGBB`: the colour flattened on white in the low 24
    /// bits, `TT` = 255 − alpha (compat round 7 3f). An opaque pixel is the
    /// plain `0x00RRGGBB` every reader started with, and a reader that
    /// ignores the top byte sees the image on a white page; the painter
    /// recovers the premultiplied colour as `RGB − TT` ([`pixel_alpha`]).
    /// Shared (compat round 8): a paint hands the same buffer to every
    /// display command that draws the picture instead of copying it, and a
    /// view that holds them can be freed on another thread.
    pub pixels: std::sync::Arc<Vec<u32>>,
    pub access: ImageAccess,
}

/// Which pages may read an image's pixels back (a `<canvas>` it is drawn
/// on): what its response said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageAccess {
    /// Where the response came from when redirects led away from the
    /// image's own URL.
    pub redirected_to: Option<Url>,
    /// `Access-Control-Allow-Origin`.
    pub allow_origin: Option<String>,
}

impl LoadedImage {
    /// The natural (width, height) layout sizes an `<img>` by.
    pub fn natural_size(&self) -> (f32, f32) {
        self.natural
            .unwrap_or((self.width as f32, self.height as f32))
    }
}

/// A straight-alpha RGBA sample as a [`LoadedImage`] pixel: flattened on
/// white, transparency in the top byte.
pub fn pack_pixel(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let clear = 255 - u32::from(a);
    // c·a/255 + 255·(1 − a/255), rounded.
    let flat = |c: u8| (u32::from(c) * u32::from(a) + 255 * clear + 127) / 255;
    (clear << 24) | (flat(r) << 16) | (flat(g) << 8) | flat(b)
}

/// A [`LoadedImage`] pixel's alpha (0–255).
pub fn pixel_alpha(pixel: u32) -> u8 {
    255 - (pixel >> 24) as u8
}

/// The longest side an SVG is rasterized at — see [`decode_svg`].
pub const MAX_SVG_RASTER_SIDE: usize = 4096;

/// The deepest element nesting an SVG may have (the HTML parser's DOM cap
/// is the same number) — see [`decode_svg`].
const MAX_SVG_ELEMENT_DEPTH: usize = 256;

/// How far (px, after scaling) SVG content may reach before we refuse to
/// render it — see [`decode_svg`].
const MAX_SVG_CANVAS_COORDINATE: f32 = 1e6;

/// The most pixels an SVG's isolated-group layers (filters, opacity,
/// masks) may add up to: two max-size rasters (~130 MB; a blur that size
/// measured ~0.3 s).
const MAX_SVG_LAYER_PIXELS: f64 = 2.0 * (MAX_SVG_RASTER_SIDE * MAX_SVG_RASTER_SIDE) as f64;

pub fn decode_image(url: Url, bytes: &[u8]) -> Result<LoadedImage, ResourceError> {
    // SVG arrives as a text payload (XML), not an image-crate-compatible
    // raster format, so it has to be sniffed and routed to usvg+resvg
    // before the raster path gets a chance to reject it.
    if looks_like_svg(bytes) {
        return decode_svg(url, bytes);
    }

    // Decode to a simple 0xTTRRGGBB pixel buffer so rendering does not
    // depend on image crate types.
    let (width, height, pixels) = decode_raster(bytes)?;
    Ok(LoadedImage {
        url,
        width: width as usize,
        height: height as usize,
        natural: None,
        pixels: std::sync::Arc::new(pixels),
        access: ImageAccess::default(),
    })
}

/// RGB bytes as a JPEG file, `quality` 1–100 (`canvas.toDataURL`).
pub fn encode_jpeg(rgb: &[u8], width: u32, height: u32, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// [`decode_image`] without a URL — for an image that has none of its own
/// (a `data:` URL, compat round 7 3f): a [`LoadedImage`]'s fields but the
/// URL — `(width, height, pixels, natural)`.
#[allow(clippy::type_complexity)]
pub fn decode_image_pixels(
    bytes: &[u8],
) -> Result<(usize, usize, Vec<u32>, Option<(f32, f32)>), ResourceError> {
    if looks_like_svg(bytes) {
        let (width, height, pixels, natural) = decode_svg_raster(bytes)?;
        return Ok((width as usize, height as usize, pixels, Some(natural)));
    }
    let (width, height, pixels) = decode_raster(bytes)?;
    Ok((width as usize, height as usize, pixels, None))
}

/// An image's natural size in CSS px without keeping its pixels — what
/// [`LoadedImage::natural_size`] would say: an SVG's own size (not its
/// raster's, which is capped), a raster's pixel size. For a `data:` image
/// scripts read (`mb-page` `js/images.rs`).
pub fn decode_image_natural_size(bytes: &[u8]) -> Result<(f32, f32), ResourceError> {
    if looks_like_svg(bytes) {
        let (_, _, _, natural) = decode_svg_raster(bytes)?;
        return Ok(natural);
    }
    let (width, height, _) = decode_raster(bytes)?;
    Ok((width as f32, height as f32))
}

/// The body of a `data:` URL (base64 or percent-encoded), as the WHATWG
/// fetch spec's data: URL processor reads it; `None` for anything else.
/// The `data-url` crate is usvg's own (already in the build).
pub fn data_url_bytes(text: &str) -> Option<Vec<u8>> {
    let url = data_url::DataUrl::process(text.trim()).ok()?;
    url.decode_to_vec().ok().map(|(bytes, _)| bytes)
}

/// Decode a raster image straight into the engine's `Vec<u32>`.
///
/// This used to be `load_from_memory(..).to_rgba8()` and then a third
/// buffer for the packed pixels — two full-size copies alive at once, ~8
/// bytes per pixel at the peak for a 4-byte result (590 MB for an 8000²
/// RGBA PNG). Now the decoder writes its raw 8-bit samples into the start
/// of the final buffer, which is then expanded in place to 0xRRGGBB from
/// the last pixel backwards (a pixel's ≤ 4 source bytes never sit past its
/// own 4-byte slot, so nothing unread is overwritten) — ~4 bytes per pixel
/// (compat round 3 R4). Formats with more than 4 bytes per pixel (16-bit,
/// float) keep the old path. The `image` crate's 512 MB budget still
/// applies: the output buffer is reserved from it before the decoder runs,
/// as `load_from_memory` does — plus, for WebP, the decoder's own
/// full-size scratch ([`WEBP_SCRATCH_BYTES_PER_PIXEL`]), which `image`
/// doesn't count.
fn decode_raster(bytes: &[u8]) -> Result<(u32, u32, Vec<u32>), ResourceError> {
    use image::{ColorType, ImageDecoder, ImageFormat, ImageReader, Limits};

    let decode_error = |error: image::ImageError| ResourceError::DecodeImage(error.to_string());
    let reader = || {
        ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| ResourceError::DecodeImage(error.to_string()))
    };
    let first = reader()?;
    let scratch_per_pixel = match first.format() {
        Some(ImageFormat::WebP) => WEBP_SCRATCH_BYTES_PER_PIXEL,
        _ => 0,
    };
    let (width, height) = first.into_dimensions().map_err(decode_error)?;
    let pixel_count = u64::from(width) * u64::from(height);
    let mut limits = Limits::default();
    limits
        .reserve(pixel_count * (4 + scratch_per_pixel))
        .map_err(decode_error)?;
    let mut reader = reader()?;
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(decode_error)?;
    let bytes_per_pixel = match decoder.color_type() {
        ColorType::L8 => 1,
        ColorType::La8 => 2,
        ColorType::Rgb8 => 3,
        ColorType::Rgba8 => 4,
        _ => return decode_raster_via_rgba8(bytes),
    };
    let pixel_count = usize::try_from(pixel_count)
        .map_err(|_| ResourceError::DecodeImage("image too large".into()))?;
    let raw_len = pixel_count * bytes_per_pixel;
    if decoder.total_bytes() != raw_len as u64 {
        return decode_raster_via_rgba8(bytes);
    }
    let mut pixels = vec![0u32; pixel_count];
    let buffer = as_bytes_mut(&mut pixels);
    decoder
        .read_image(&mut buffer[..raw_len])
        .map_err(decode_error)?;
    for i in (0..pixel_count).rev() {
        let at = i * bytes_per_pixel;
        let (r, g, b, a) = match bytes_per_pixel {
            4 => (buffer[at], buffer[at + 1], buffer[at + 2], buffer[at + 3]),
            3 => (buffer[at], buffer[at + 1], buffer[at + 2], 255),
            2 => (buffer[at], buffer[at], buffer[at], buffer[at + 1]),
            _ => (buffer[at], buffer[at], buffer[at], 255),
        };
        let packed = pack_pixel(r, g, b, a);
        buffer[i * 4..i * 4 + 4].copy_from_slice(&packed.to_ne_bytes());
    }
    Ok((width, height, pixels))
}

/// What the WebP decoder (`image-webp`) allocates on top of the output,
/// per pixel, at its peak — measured with `tests/decode_peak.rs`'s
/// counting allocator on a 1200×900 image: lossy ~1.8 (YUV planes),
/// lossless without alpha 4 (it decodes to RGBA, then drops A), an
/// animation's first frame 8 (a canvas and a frame buffer, both RGBA).
/// Reserved from the 512 MB budget with the output, so the largest WebP
/// we decode is ~44 M pixels (~6,600²) rather than the 128 M of a PNG —
/// a header can claim up to 16,383² for a few bytes.
const WEBP_SCRATCH_BYTES_PER_PIXEL: u64 = 8;

/// The general path for sample formats wider than 8 bits: via the `image`
/// crate's RGBA8 conversion (two copies at the peak — rare on the web).
fn decode_raster_via_rgba8(bytes: &[u8]) -> Result<(u32, u32, Vec<u32>), ResourceError> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|error| ResourceError::DecodeImage(error.to_string()))?
        .into_rgba8();
    let (width, height) = decoded.dimensions();
    let pixels = decoded
        .pixels()
        .map(|pixel| {
            let [r, g, b, a] = pixel.0;
            pack_pixel(r, g, b, a)
        })
        .collect();
    Ok((width, height, pixels))
}

/// The bytes of a `u32` buffer, for a decoder to write into.
fn as_bytes_mut(pixels: &mut [u32]) -> &mut [u8] {
    let len = std::mem::size_of_val(pixels);
    // SAFETY: `u8` has alignment 1 and no invalid bit patterns, every byte
    // of an initialised `[u32]` is initialised, and `len` is exactly the
    // slice's size — the view covers the same memory, and it borrows
    // `pixels` mutably for its whole lifetime, so nothing else can alias.
    unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), len) }
}

// SVG sniff: real-world SVG payloads start with either an XML prologue
// (`<?xml ...`), the root tag (`<svg ...`), or a DOCTYPE — possibly behind
// a UTF-8 BOM and leading whitespace. Anything else falls through to the
// raster decoder and surfaces as a normal `DecodeImage` error.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        .unwrap_or(bytes.len());
    let trimmed = &bytes[start..];
    trimmed.starts_with(b"<?xml")
        || trimmed.starts_with(b"<svg")
        || trimmed.starts_with(b"<!DOCTYPE svg")
        || trimmed.starts_with(b"<!DOCTYPE SVG")
}

fn decode_svg(url: Url, bytes: &[u8]) -> Result<LoadedImage, ResourceError> {
    let (width, height, pixels, natural) = decode_svg_raster(bytes)?;
    Ok(LoadedImage {
        url,
        width: width as usize,
        height: height as usize,
        natural: Some(natural),
        pixels: std::sync::Arc::new(pixels),
        access: ImageAccess::default(),
    })
}

/// An SVG's raster and its own (natural) size.
#[allow(clippy::type_complexity)]
fn decode_svg_raster(bytes: &[u8]) -> Result<(u32, u32, Vec<u32>, (f32, f32)), ResourceError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ResourceError::DecodeImage("svg: not UTF-8".into()))?;
    let tree = parse_svg_tree(text)?;
    // The document's own width/height is page input: `width="1e9"
    // height="1e9"` is a few bytes asking for a ~4e18-byte pixmap, and an
    // allocation failure aborts (tiny-skia only bounds the row width; the
    // raster decoders have `image`'s 512 MB limit, this path had none).
    // Scale uniformly so the longest side is at most MAX_SVG_RASTER_SIDE —
    // paint scales the image to its box anyway, and layout reads the SVG's own size
    // from `LoadedImage::natural`, not the raster's (WPT `wpt-images`).
    let svg_size = tree.size();
    let longest = svg_size.width().max(svg_size.height());
    let scale = if longest > MAX_SVG_RASTER_SIDE as f32 {
        MAX_SVG_RASTER_SIDE as f32 / longest
    } else {
        1.0
    };
    // `ceil` like usvg's `to_int_size`, so small SVGs keep their old size.
    let raster_side =
        |side: f32| ((side * scale).ceil() as u32).clamp(1, MAX_SVG_RASTER_SIDE as u32);
    let (width, height) = (
        raster_side(svg_size.width()),
        raster_side(svg_size.height()),
    );
    let pixmap = render_svg_tree(&tree, width, height, scale, scale)?;

    // tiny-skia hands back premultiplied RGBA: flattened on white (the
    // premultiplied colour plus the uncovered share of white), the
    // transparency in the top byte — see [`LoadedImage::pixels`].
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|p| {
            let clear = 255 - u32::from(p.alpha());
            let flat = |c: u8| (u32::from(c) + clear).min(255);
            (clear << 24) | (flat(p.red()) << 16) | (flat(p.green()) << 8) | flat(p.blue())
        })
        .collect();

    Ok((width, height, pixels, (svg_size.width(), svg_size.height())))
}

/// An SVG drawn to premultiplied RGBA bytes (tiny-skia's pixmap layout,
/// row-major, `width * height * 4`) — [`rasterize_svg_markup`].
#[derive(Debug, Clone, PartialEq)]
pub struct SvgRaster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draw an SVG document (an inline `<svg>` serialized by the style pass,
/// compat round 7 3e) into a `width` × `height` pixel raster: the
/// document's own size (its root `width`/`height`) is stretched to fill
/// it, so a caller passes the device-pixel size of the box it paints. The
/// same parser and guards as `<img src=*.svg>` ([`decode_image`]): nesting
/// depth, the reachable canvas range, the isolated-layer budget and a
/// caught renderer panic. A side past [`MAX_SVG_RASTER_SIDE`] is scaled
/// down (both sides, keeping the ratio) — the caller draws the raster at
/// its box size anyway.
pub fn rasterize_svg_markup(
    markup: &str,
    width: u32,
    height: u32,
) -> Result<SvgRaster, ResourceError> {
    if width == 0 || height == 0 {
        return Err(ResourceError::DecodeImage("svg: zero-sized pixmap".into()));
    }
    let tree = parse_svg_tree(markup)?;
    let size = tree.size();
    let longest = width.max(height) as f32;
    let fit = if longest > MAX_SVG_RASTER_SIDE as f32 {
        MAX_SVG_RASTER_SIDE as f32 / longest
    } else {
        1.0
    };
    let side = |v: u32| ((v as f32 * fit).round() as u32).clamp(1, MAX_SVG_RASTER_SIDE as u32);
    let (width, height) = (side(width), side(height));
    let scale_x = width as f32 / size.width();
    let scale_y = height as f32 / size.height();
    let pixmap = render_svg_tree(&tree, width, height, scale_x, scale_y)?;
    Ok(SvgRaster {
        width,
        height,
        rgba: pixmap.take(),
    })
}

/// Parse SVG text into a usvg tree, refusing documents nested deeper than
/// [`MAX_SVG_ELEMENT_DEPTH`].
fn parse_svg_tree(text: &str) -> Result<resvg::usvg::Tree, ResourceError> {
    use resvg::usvg;

    // An `<image href>` that is no `data:` URL is a file path to usvg, and its
    // own resolver opens it: a page's SVG would read this computer's files
    // (`/dev/zero` never ends, a named pipe never answers, `/dev/stdin` is
    // the agent's channel under stdio).
    let opts = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            ..Default::default()
        },
        ..Default::default()
    };
    // Parse the XML ourselves first (same options as `Tree::from_data`) to
    // bound the nesting: usvg's converter and resvg's renderer recurse per
    // element, and 1 000 nested `<svg>` viewports overflowed the 2 MB stack
    // of the image loader's threads at ~630 levels — an abort, below usvg's
    // own 1 024-level limit (compat round 3 0c). roxmltree itself is
    // iterative.
    let xml = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|error| {
        ResourceError::DecodeImage(format!("SVG data parsing failed cause {error}"))
    })?;
    if xml_depth(&xml) > MAX_SVG_ELEMENT_DEPTH {
        return Err(ResourceError::DecodeImage(
            "svg: elements nested too deep".into(),
        ));
    }
    usvg::Tree::from_xmltree(&xml, &opts)
        .map_err(|error| ResourceError::DecodeImage(error.to_string()))
}

/// Render `tree` scaled by (`scale_x`, `scale_y`) into a fresh `width` ×
/// `height` pixmap, after the range and layer checks.
fn render_svg_tree(
    tree: &resvg::usvg::Tree,
    width: u32,
    height: u32,
    scale_x: f32,
    scale_y: f32,
) -> Result<resvg::tiny_skia::Pixmap, ResourceError> {
    use resvg::tiny_skia;

    if !(scale_x.is_finite() && scale_y.is_finite() && scale_x > 0.0 && scale_y > 0.0) {
        return Err(ResourceError::DecodeImage("svg: zero-sized pixmap".into()));
    }
    let scale = scale_x.max(scale_y);
    // tiny-skia only rejects paths beyond f32's range; past ~1e9 px its
    // fixed-point scan converter indexes out of bounds, and for some shapes
    // the panic repeats in `SuperBlitter`'s `Drop` while unwinding — a
    // double panic, i.e. an abort no `catch_unwind` stops (release builds;
    // debug hits a `debug_assert` first). Measured: fine at 1e8, broken at
    // 1e9–1e10. Refuse content reaching past MAX_SVG_CANVAS_COORDINATE (100×
    // under that, 244× the raster side) before tiny-skia sees it. The root
    // group's stroke / layer boxes cover every descendant, strokes and
    // filter regions included. usvg 0.50 returns `None` for "no such box":
    // an empty root has neither. A path whose box can't be computed (a
    // non-finite transform, e.g. a 3e38 size over a tiny viewBox) is left
    // out of the unions — usvg 0.49 dropped such a path at parse time, 0.50
    // keeps it and tiny-skia draws nothing for it (same blank pixels; the
    // image fuzzer's decoded count is unchanged). Any finite extent, however
    // large, is in the root box and checked here.
    let root = tree.root();
    let extents = [
        root.abs_stroke_bounding_box(),
        root.abs_layer_bounding_box().map(|r| r.to_rect()),
    ];
    let within = |v: f32| v.is_finite() && (v * scale).abs() <= MAX_SVG_CANVAS_COORDINATE;
    if !extents
        .iter()
        .flatten()
        .all(|r| within(r.left()) && within(r.top()) && within(r.right()) && within(r.bottom()))
    {
        return Err(ResourceError::DecodeImage(
            "svg: content reaches outside the renderable range".into(),
        ));
    }
    // Every isolating group (filter, opacity, mask, clip) renders into its
    // own layer pixmap, sized from its layer box but clipped only to resvg's
    // `max_filter_bbox` — 5× the canvas per side, 25× its area, ~1.7 GB on a
    // 4096² raster. A blurred 9×9-unit rect on a `viewBox="0 0 1 1"` 4096²
    // image took 3 GB and 13 s (compat round 3 D2 fuzzer). Bound the sum
    // of those layers (an upper bound: nested layers are alive at once).
    let raster_area = f64::from(width) * f64::from(height);
    if isolated_layer_pixels(root, scale, raster_area) > MAX_SVG_LAYER_PIXELS {
        return Err(ResourceError::DecodeImage(
            "svg: content needs larger layers than allowed".into(),
        ));
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| ResourceError::DecodeImage("svg: zero-sized pixmap".into()))?;
    // Second line of defence for the same upstream bugs (compat round 3 D2
    // fuzzer) when the bounds check above doesn't predict them: a panic
    // that *does* unwind makes the SVG an image that failed to decode, like
    // any other bad image, instead of a panic in navigation. Unwind
    // safety: on a panic the half-drawn pixmap is dropped unread.
    let rendered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        resvg::render(
            tree,
            tiny_skia::Transform::from_scale(scale_x, scale_y),
            &mut pixmap.as_mut(),
        );
    }));
    if rendered.is_err() {
        return Err(ResourceError::DecodeImage("svg: renderer panicked".into()));
    }
    Ok(pixmap)
}

/// The deepest element nesting in `doc`, iteratively.
fn xml_depth(doc: &resvg::usvg::roxmltree::Document) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(doc.root(), 0usize)];
    while let Some((node, depth)) = stack.pop() {
        deepest = deepest.max(depth);
        for child in node.children().filter(|c| c.is_element()) {
            stack.push((child, depth + 1));
        }
    }
    deepest
}

/// Upper bound on the pixels resvg allocates for isolated-group layers:
/// each layer box (scaled to the raster), capped like resvg caps it at 25×
/// the raster area. A group without a layer box (usvg 0.50 `None` — empty
/// or zero-sized) gets no layer: resvg skips it. Iterative — group nesting
/// is page input.
fn isolated_layer_pixels(root: &resvg::usvg::Group, scale: f32, raster_area: f64) -> f64 {
    let per_layer_cap = 25.0 * raster_area;
    let mut total = 0.0;
    let mut stack = vec![root];
    while let Some(group) = stack.pop() {
        if let (true, Some(layer)) = (group.should_isolate(), group.abs_layer_bounding_box()) {
            let area = f64::from(layer.width() * scale) * f64::from(layer.height() * scale);
            total += if area.is_finite() {
                area.min(per_layer_cap)
            } else {
                per_layer_cap
            };
        }
        for node in group.children() {
            if let resvg::usvg::Node::Group(child) = node {
                stack.push(child);
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_url() -> Url {
        Url::parse("http://example.com/logo.svg").unwrap()
    }

    #[test]
    fn looks_like_svg_accepts_common_prologues() {
        assert!(looks_like_svg(b"<svg></svg>"));
        assert!(looks_like_svg(b"<?xml version=\"1.0\"?><svg/>"));
        assert!(looks_like_svg(b"\n  <svg/>"));
        assert!(looks_like_svg(b"\xEF\xBB\xBF<svg/>"));
    }

    #[test]
    fn looks_like_svg_rejects_raster() {
        // PNG signature.
        assert!(!looks_like_svg(b"\x89PNG\r\n\x1A\n"));
        // Plain text that is not XML.
        assert!(!looks_like_svg(b"not an image"));
    }

    #[test]
    fn decodes_solid_red_svg() {
        // 2x2 red square — every pixel should land on 0xFF0000 with no
        // alpha bleed once flattened against white.
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="#ff0000"/></svg>"##;
        let img = decode_image(fake_url(), svg).expect("svg decode");
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        assert_eq!(*img.pixels, vec![0xFF0000; 4]);
    }

    #[test]
    fn flattens_transparent_svg_against_white() {
        // 1x1 fully transparent rect — the fill is meaningless, the alpha
        // is zero, so flattening over white must produce 0xFFFFFF, and the
        // top byte says "fully clear" (compat round 7 3f).
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1" fill="#ff0000" fill-opacity="0"/></svg>"##;
        let img = decode_image(fake_url(), svg).expect("svg decode");
        assert_eq!(*img.pixels, vec![0xFF_FFFFFF]);
        assert_eq!(pixel_alpha(img.pixels[0]), 0);
        // Half-covered red: half red over white, half clear.
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let pixel = decode_image(fake_url(), svg).expect("svg decode").pixels[0];
        assert!((127..=128).contains(&pixel_alpha(pixel)), "{pixel:08x}");
        assert_eq!(pixel & 0xFF0000, 0xFF0000);
        assert!((0x7F..=0x80).contains(&(pixel & 0xFF)), "{pixel:08x}");
    }

    #[test]
    fn pixels_keep_alpha_and_data_urls_decode() {
        // Opaque stays plain 0xRRGGBB; clear is white with TT = 0xFF.
        assert_eq!(pack_pixel(0x12, 0x34, 0x56, 255), 0x123456);
        assert_eq!(pack_pixel(0, 0, 0, 0), 0xFF_FFFFFF);
        assert_eq!(pack_pixel(0, 0, 0, 51), 0xCC_CCCCCC);
        // base64 and percent-encoded `data:` SVGs (daum / naver masks).
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1"><rect width="1" height="1"/></svg>"#;
        let encoded = svg
            .replace('<', "%3C")
            .replace('>', "%3E")
            .replace('"', "%22");
        let bytes = data_url_bytes(&format!("data:image/svg+xml,{encoded}")).unwrap();
        assert_eq!(bytes, svg.as_bytes());
        let base64 = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyIiBoZWlnaHQ9IjEiPjxyZWN0IHdpZHRoPSIxIiBoZWlnaHQ9IjEiLz48L3N2Zz4=";
        assert_eq!(data_url_bytes(base64).unwrap(), svg.as_bytes());
        let (w, h, pixels, _) = decode_image_pixels(&bytes).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(pixels, vec![0x000000, 0xFF_FFFFFF]);
        assert_eq!(data_url_bytes("http://example.com/a.svg"), None);
    }

    #[test]
    fn surfaces_invalid_svg_as_decode_error() {
        // Bytes start with `<svg` so they route to the SVG path, but the
        // payload is not parseable XML — must surface as DecodeImage, not
        // panic and not silently fall back to the raster decoder.
        let bogus = b"<svg xmlns=";
        let err = decode_image(fake_url(), bogus).expect_err("must error");
        assert!(matches!(err, ResourceError::DecodeImage(_)));
    }

    #[test]
    fn huge_svg_is_rasterized_within_the_size_cap() {
        // The pixmap used to be sized straight from the SVG's width/height:
        // a few bytes of `width="1e9" height="1e9"` asked for ~4e18 bytes —
        // an allocation failure is an abort, not a panic. Rasterize at most
        // MAX_SVG_RASTER_SIDE per side, scaled uniformly (paint scales the
        // image to its box anyway).
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="12000" height="6000"><rect width="100%" height="100%" fill="#ff0000"/></svg>"##;
        let img = decode_image(fake_url(), svg).expect("svg decode");
        assert_eq!(
            (img.width, img.height),
            (MAX_SVG_RASTER_SIDE, MAX_SVG_RASTER_SIDE / 2)
        );
        assert_eq!(img.pixels.len(), img.width * img.height);
        assert!(
            img.pixels.iter().all(|p| *p == 0xFF0000),
            "content is scaled, not cropped"
        );

        let bomb = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e9"/>"##;
        let img = decode_image(fake_url(), bomb).expect("svg decode");
        assert_eq!(
            (img.width, img.height),
            (MAX_SVG_RASTER_SIDE, MAX_SVG_RASTER_SIDE)
        );
        let sliver = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1"/>"##;
        let img = decode_image(fake_url(), sliver).expect("svg decode");
        assert_eq!((img.width, img.height), (MAX_SVG_RASTER_SIDE, 1));
    }

    #[test]
    fn svg_with_absurd_geometry_fails_to_decode_instead_of_panicking() {
        // tiny-skia's path filler indexes out of range / unwraps `None` on
        // coordinates past ~1e9 (release too), and with some shapes the
        // panic repeats in a `Drop` while unwinding — a double panic, i.e.
        // an abort `catch_unwind` can't stop. That's upstream; here such an
        // SVG is just an image that didn't load.
        for svg in [
            // A blur's filter canvas is sized from the filter region, not
            // clipped to the pixmap: 9× overflow on a 4096² raster was a
            // ~37 000² px canvas — 3 GB and 13 s for 250 bytes of SVG.
            &br##"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="4096" viewBox="0 0 1 1"><filter id="f"><feGaussianBlur stdDeviation="1"/></filter><rect width="9" height="9" filter="url(#f)"/></svg>"##[..],
            &br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="100%" viewBox="0 0 50000 100%"><g transform="scale(1e30) rotate(1e9)"><rect width="1" height="1"/></g></svg>"##[..],
            &br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 1 1"><g transform="scale(1e30) rotate(1e9)"><rect width="1" height="1"/></g></svg>"##[..],
            &br##"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="16" viewBox="0 0 50000 16"><circle r="1e30" stroke-width="1e30" stroke="blue"/></svg>"##[..],
        ] {
            // Rejected before rendering — debug builds hit a `debug_assert`
            // that unwinds cleanly, release builds abort, so "didn't panic
            // here" would prove nothing about release.
            let result = std::panic::catch_unwind(|| decode_image(fake_url(), svg));
            match result {
                Ok(Err(ResourceError::DecodeImage(message))) => {
                    assert!(message.starts_with("svg: content"), "{message}: {}", String::from_utf8_lossy(svg))
                }
                other => panic!("{:?} for {}", other.map(|r| r.map(|i| (i.width, i.height))), String::from_utf8_lossy(svg)),
            }
        }
        // Big but sane content still renders.
        let big = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle r="50000" fill="red"/></svg>"##;
        assert!(decode_image(fake_url(), big).is_ok());
    }

    #[test]
    fn an_svg_never_opens_a_file_of_this_computer() {
        // usvg takes any `<image href>` but a `data:` URL for a file path.
        let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>"#;
        let file = std::env::temp_dir().join(format!("mb-dom-svg-{}.svg", std::process::id()));
        std::fs::write(&file, red).unwrap();
        let draws_red = |href: &str| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><image width="2" height="2" href="{href}"/></svg>"##
            );
            let image = decode_image(fake_url(), svg.as_bytes()).expect("decodes without it");
            image.pixels[0] & 0x00FF_FFFF == 0x00FF_0000
        };
        let inline = draws_red(&format!(
            "data:image/svg+xml,{}",
            red.replace('<', "%3C").replace('"', "%22")
        ));
        let opened = draws_red(&file.display().to_string());
        std::fs::remove_file(&file).unwrap();
        assert!(inline, "a picture inside the document is drawn");
        assert!(!opened, "one on this computer isn't read");
    }

    #[test]
    fn deeply_nested_svg_is_refused_not_a_stack_overflow() {
        // usvg/resvg recurse per element; 1 000 nested `<svg>` viewports
        // overflowed a 2 MB stack (the image loader's scoped threads) at
        // ~630 levels — an abort, below usvg's own 1 024 limit.
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\">{}<rect width=\"9\" height=\"9\"/>{}</svg>",
            "<svg>".repeat(1000),
            "</svg>".repeat(1000)
        );
        let result = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || decode_image(fake_url(), svg.as_bytes()).map(|_| ()))
            .unwrap()
            .join()
            .expect("no panic");
        match result {
            Err(ResourceError::DecodeImage(message)) => {
                assert!(message.contains("deep"), "{message}")
            }
            other => panic!("{other:?}"),
        }
        // Ordinary nesting still decodes.
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\">{}<rect width=\"9\" height=\"9\" fill=\"red\"/>{}</svg>",
            "<g>".repeat(100),
            "</g>".repeat(100)
        );
        let image = decode_image(fake_url(), svg.as_bytes()).expect("100 levels decode");
        assert_eq!(image.pixels[0], 0xFF0000);
    }

    /// The pre-R4 conversion, kept as the reference: decode to the `image`
    /// crate's buffer, `to_rgba8`, pack each pixel ([`pack_pixel`] since
    /// compat round 7 3f — alpha kept).
    fn reference_pixels(bytes: &[u8]) -> (usize, usize, Vec<u32>) {
        let rgba = image::load_from_memory(bytes).unwrap().to_rgba8();
        let (w, h) = rgba.dimensions();
        let pixels = rgba
            .pixels()
            .map(|p| pack_pixel(p.0[0], p.0[1], p.0[2], p.0[3]))
            .collect();
        (w as usize, h as usize, pixels)
    }

    #[test]
    fn raster_decode_matches_the_reference_conversion_for_every_format() {
        use image::{DynamicImage, ImageBuffer, ImageFormat, Luma, LumaA, Rgb, Rgba};
        let (w, h) = (37, 23); // odd sizes: no row padding assumptions
        let rgba = ImageBuffer::from_fn(w, h, |x, y| {
            Rgba([
                (x * 7) as u8,
                (y * 11) as u8,
                ((x ^ y) * 5) as u8,
                (x * y) as u8,
            ])
        });
        let images = [
            DynamicImage::ImageLuma8(ImageBuffer::from_fn(w, h, |x, y| Luma([(x * 3 + y) as u8]))),
            DynamicImage::ImageLumaA8(ImageBuffer::from_fn(w, h, |x, y| {
                LumaA([(x * 5) as u8, (y * 9) as u8])
            })),
            DynamicImage::ImageRgb8(ImageBuffer::from_fn(w, h, |x, y| {
                Rgb([(x * 7) as u8, (y * 11) as u8, (x + y) as u8])
            })),
            DynamicImage::ImageRgba8(rgba.clone()),
            DynamicImage::ImageRgba8(rgba).into_rgb16().into(), // 16-bit: the fallback path
        ];
        let mut cases = Vec::new();
        for image in &images {
            let mut png = std::io::Cursor::new(Vec::new());
            image.write_to(&mut png, ImageFormat::Png).unwrap();
            cases.push((format!("png {:?}", image.color()), png.into_inner()));
        }
        for format in [ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::Bmp] {
            let mut out = std::io::Cursor::new(Vec::new());
            let image = if format == ImageFormat::Jpeg {
                images[2].clone()
            } else {
                images[3].clone()
            };
            image.write_to(&mut out, format).unwrap();
            cases.push((format!("{format:?}"), out.into_inner()));
        }
        // WebP (lossless — the encoder `image` has): RGB takes the decoder's
        // no-alpha path, RGBA the alpha one.
        for image in &images[2..4] {
            cases.push((format!("webp {:?}", image.color()), webp_lossless(image)));
        }
        for (name, bytes) in cases {
            let decoded =
                decode_image(fake_url(), &bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let (rw, rh, reference) = reference_pixels(&bytes);
            assert_eq!((decoded.width, decoded.height), (rw, rh), "{name}");
            assert!(
                *decoded.pixels == reference,
                "{name}: pixels differ from the reference conversion"
            );
        }
    }

    #[test]
    fn raster_header_claiming_too_many_pixels_hits_the_512_mb_budget() {
        // The output buffer is reserved from `image`'s default budget before
        // anything is allocated: a 20000² PNG (1.6 GB of pixels) is a decode
        // error, not an allocation.
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in bytes {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend(20_000u32.to_be_bytes());
        ihdr.extend(20_000u32.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]); // 8-bit RGBA
        let mut chunk = |data: &[u8]| {
            png.extend(((data.len() - 4) as u32).to_be_bytes());
            png.extend(data);
            png.extend(crc32(data).to_be_bytes());
        };
        chunk(&ihdr);
        chunk(b"IDAT\x78\x9c\x03\x00\x00\x00\x00\x01");
        chunk(b"IEND");
        match decode_image(fake_url(), &png) {
            Err(ResourceError::DecodeImage(message)) => {
                assert!(
                    message.to_lowercase().contains("limit") || message.contains("memory"),
                    "{message}"
                )
            }
            other => panic!("{:?}", other.map(|i| (i.width, i.height))),
        }
    }

    /// `image` encoded as a lossless WebP file (`RIFF … WEBP VP8L …`).
    fn webp_lossless(image: &image::DynamicImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::WebP).unwrap();
        out.into_inner()
    }

    /// An 8×8 lossy WebP (`VP8 ` chunk, no alpha): left half red, right
    /// half blue. Made for this test (libwebp via Pillow, quality 100).
    const LOSSY_WEBP: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0x62, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x20, 0x56, 0x00, 0x00, 0x00, 0xB0, 0x03, 0x00, 0x9D, 0x01, 0x2A, 0x08, 0x00, 0x08, 0x00,
        0x00, 0x00, 0x00, 0x25, 0xA8, 0x02, 0x74, 0xBA, 0x01, 0xF8, 0x01, 0xFA, 0x81, 0xFC, 0x02,
        0x94, 0x07, 0xE0, 0x05, 0x77, 0xFE, 0xE0, 0x00, 0x23, 0x03, 0xB9, 0x59, 0x80, 0x00, 0xFE,
        0xFF, 0xFE, 0xC1, 0x1B, 0xFF, 0xF4, 0x28, 0x46, 0x17, 0xFF, 0x95, 0x83, 0x93, 0x17, 0xAB,
        0x9F, 0x72, 0x1C, 0xD7, 0x3B, 0xF9, 0x39, 0x0C, 0x5F, 0xFF, 0xC6, 0x1B, 0x7F, 0xFD, 0xAB,
        0x26, 0x48, 0xBB, 0xC8, 0x95, 0xCF, 0x5F, 0x8D, 0x3E, 0x7A, 0x9E, 0xDF, 0xFB, 0x42, 0x00,
        0x00,
    ];

    /// An 8×8 lossy WebP with alpha (`VP8X` + `ALPH` + `VP8 `): green, the
    /// left half opaque, the right half transparent. Made like
    /// [`LOSSY_WEBP`].
    const LOSSY_ALPHA_WEBP: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0x68, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x58, 0x0A, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x07, 0x00, 0x00,
        0x41, 0x4C, 0x50, 0x48, 0x0B, 0x00, 0x00, 0x00, 0x01, 0x0F, 0x30, 0xFF, 0x11, 0x11, 0xA2,
        0x0F, 0x11, 0xFD, 0x0F, 0x00, 0x56, 0x50, 0x38, 0x20, 0x36, 0x00, 0x00, 0x00, 0x50, 0x02,
        0x00, 0x9D, 0x01, 0x2A, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00, 0x00, 0x25, 0xA0, 0x02, 0x74,
        0xBA, 0x01, 0xF8, 0x01, 0xFA, 0x01, 0xFC, 0x00, 0x07, 0x90, 0x00, 0xFE, 0xFF, 0x78, 0xF9,
        0x7F, 0xFC, 0x90, 0x7A, 0xF2, 0x79, 0xF9, 0xFF, 0x92, 0x11, 0xFF, 0xF6, 0x67, 0x9B, 0x7F,
        0xF2, 0x65, 0xFF, 0xD9, 0x6C, 0x00, 0x00,
    ];

    /// `(r, g, b, a)` of a packed pixel.
    fn unpack(pixel: u32) -> (u8, u8, u8, u8) {
        let [_, r, g, b] = pixel.to_be_bytes();
        (r, g, b, pixel_alpha(pixel))
    }

    #[test]
    fn decodes_lossy_webp_with_and_without_alpha() {
        // Lossy: colours land near, not on, the source — and the column
        // next to the red/blue edge blends, so read the outer columns.
        let opaque = decode_image(fake_url(), LOSSY_WEBP).expect("lossy decodes");
        assert_eq!((opaque.width, opaque.height), (8, 8));
        let (r, g, b, a) = unpack(opaque.pixels[3 * 8]);
        assert!(
            r > 240 && g < 16 && b < 16 && a == 255,
            "{:?}",
            (r, g, b, a)
        );
        let (r, g, b, a) = unpack(opaque.pixels[3 * 8 + 7]);
        assert!(
            r < 16 && g < 16 && b > 240 && a == 255,
            "{:?}",
            (r, g, b, a)
        );

        let alpha = decode_image(fake_url(), LOSSY_ALPHA_WEBP).expect("lossy+alpha decodes");
        assert_eq!((alpha.width, alpha.height), (8, 8));
        let (r, g, b, a) = unpack(alpha.pixels[3 * 8]);
        assert!(r < 16 && (112..144).contains(&g) && b < 16 && a == 255);
        assert_eq!(pixel_alpha(alpha.pixels[3 * 8 + 7]), 0);
        // The data: and size-only entries read the same bytes.
        let (w, h, pixels, natural) = decode_image_pixels(LOSSY_ALPHA_WEBP).unwrap();
        assert_eq!((w, h, natural), (8, 8, None));
        assert_eq!(pixels, *alpha.pixels);
        assert_eq!(decode_image_natural_size(LOSSY_WEBP).unwrap(), (8.0, 8.0));
    }

    /// RIFF `chunks` (`(fourcc, data)`) as a WebP file, each padded to even.
    fn webp_file(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        for (fourcc, data) in chunks {
            body.extend(*fourcc);
            body.extend((data.len() as u32).to_le_bytes());
            body.extend(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut file = b"RIFF".to_vec();
        file.extend((body.len() as u32).to_le_bytes());
        file.extend(body);
        file
    }

    fn u24(value: u32) -> [u8; 3] {
        let [a, b, c, _] = value.to_le_bytes();
        [a, b, c]
    }

    #[test]
    fn animated_webp_decodes_its_first_frame() {
        use image::{DynamicImage, ImageBuffer, Rgb};
        let (w, h) = (6u32, 4u32);
        // A frame = the `VP8L` chunk (header + data) of a lossless file.
        let frame = |colour: [u8; 3]| {
            let file = webp_lossless(&DynamicImage::ImageRgb8(ImageBuffer::from_pixel(
                w,
                h,
                Rgb(colour),
            )));
            file[12..].to_vec()
        };
        let anmf = |colour| {
            let mut data = Vec::new();
            data.extend(u24(0)); // x / 2
            data.extend(u24(0)); // y / 2
            data.extend(u24(w - 1));
            data.extend(u24(h - 1));
            data.extend(u24(100)); // duration, ms
            data.push(0); // blend, no dispose
            data.extend(frame(colour));
            data
        };
        let mut vp8x = vec![0x02, 0, 0, 0]; // animation flag
        vp8x.extend(u24(w - 1));
        vp8x.extend(u24(h - 1));
        let anim = vec![0, 0, 0, 0, 0, 0]; // background, loop forever
        let file = webp_file(&[
            (b"VP8X", vp8x),
            (b"ANIM", anim),
            (b"ANMF", anmf([255, 0, 0])),
            (b"ANMF", anmf([0, 0, 255])),
        ]);
        let image = decode_image(fake_url(), &file).expect("animated decodes");
        assert_eq!((image.width, image.height), (6, 4));
        assert!(
            image.pixels.iter().all(|&p| unpack(p) == (255, 0, 0, 255)),
            "first frame is red: {:?}",
            unpack(image.pixels[0])
        );
    }

    #[test]
    fn webp_header_claiming_too_many_pixels_hits_the_budget() {
        // A 7000² lossless header: 196 MB of output would pass the PNG
        // budget, but with the WebP decoder's own scratch it doesn't —
        // a decode error before anything that size is allocated. Then
        // junk where the lossless data would be: no panic either way.
        let (w, h) = (7000u32, 7000u32);
        let bits = (w - 1) | ((h - 1) << 14) | (1 << 28); // alpha hint, version 0
        let mut vp8l = vec![0x2F];
        vp8l.extend(bits.to_le_bytes());
        vp8l.extend([0xA5; 16]);
        match decode_image(fake_url(), &webp_file(&[(b"VP8L", vp8l.clone())])) {
            Err(ResourceError::DecodeImage(message)) => {
                assert!(
                    message.to_lowercase().contains("limit") || message.contains("memory"),
                    "{message}"
                )
            }
            other => panic!("{:?}", other.map(|i| (i.width, i.height))),
        }
        let small = (15u32) | (15 << 14) | (1 << 28);
        vp8l[1..5].copy_from_slice(&small.to_le_bytes());
        assert!(decode_image(fake_url(), &webp_file(&[(b"VP8L", vp8l)])).is_err());
    }
}
