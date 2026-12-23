//! `fillText`, `strokeText` and `measureText`.
//!
//! Shaped as the page's own text is (`render::raster::text`: the same faces
//! for a family and weight), but drawn from glyph outlines — a canvas can
//! scale, turn and stroke them. Emoji have no outline: those are drawn as
//! pictures. With no fonts installed (tests) both paths have the 7×7 bitmap
//! font.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use cosmic_text::{Buffer, CacheKey, FontSystem, Metrics, SwashCache, SwashContent};

use super::CanvasStore;
use super::PaintSlot;
use super::path::{CanvasPath, Matrix, joined};
use super::picture::{Rect4, Source, place};
use crate::css::{self, Unit, Value, properties::GENERIC_FAMILIES};
use crate::dom::NodeId;
use crate::font_names;
use crate::font_system::{
    fonts_key, hold, one_paragraph, right_to_left, shared_font_system, shared_swash_cache,
};
use crate::render::raster::text as raster;

/// `ctx.font`, as far as shaping reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// px.
    size: f32,
    /// A `font_names::family_list`.
    family: Option<String>,
    weight: u16,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            size: 10.0,
            family: Some("sans-serif".into()),
            weight: 400,
        }
    }
}

/// The largest `font-size` a canvas shapes at; a bigger one is this one
/// scaled up.
const MAX_SHAPED_SIZE: f32 = 256.0;

impl Font {
    /// A CSS `font` value and what it reads back as; `None` when it isn't
    /// one. `px` is asked for a `font-size` that depends on the element.
    pub fn parse(text: &str, px: impl Fn(&Value) -> f32) -> Option<(Self, String)> {
        // One value, not a declaration block.
        if text.contains([';', '!', '{', '}']) {
            return None;
        }
        let longhands = css::parse_inline_style(&format!("font: {text}"));
        let value = |name: &str| {
            let found = longhands.iter().find(|d| d.name == name)?;
            Some(&found.value)
        };
        let size = match value("font-size")? {
            Value::Unparsed { .. } => return None,
            Value::Length(v, Unit::Px) => *v,
            Value::Length(v, Unit::Pt) => v * 4.0 / 3.0,
            Value::Keyword(keyword) => match keyword.as_str() {
                "xx-small" => 9.0,
                "x-small" => 10.0,
                "small" => 13.0,
                "medium" => 16.0,
                "large" => 18.0,
                "x-large" => 24.0,
                "xx-large" => 32.0,
                "xxx-large" => 48.0,
                "smaller" | "larger" => px(value("font-size")?),
                // `inherit` and the like.
                _ => return None,
            },
            size => px(size),
        };
        let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
        let (weight, weight_text) = match value("font-weight") {
            Some(Value::Number(n)) => match n.round() as u16 {
                400 => (400, None),
                700 => (700, Some("bold".to_string())),
                n => (n, Some(n.to_string())),
            },
            Some(Value::Keyword(k)) if k == "bold" || k == "bolder" => (700, Some("bold".into())),
            _ => (400, None),
        };
        let keyword = |name: &str| match value(name) {
            Some(Value::Keyword(k)) if k != "normal" => Some(k.clone()),
            _ => None,
        };
        let families = match value("font-family")? {
            Value::FontFamilies(families) => families.clone(),
            Value::Keyword(family) => vec![family.clone()],
            _ => return None,
        };
        if families.iter().any(|f| f.eq_ignore_ascii_case("default")) {
            return None;
        }
        let named = families.iter().map(|family| {
            let lower = family.to_ascii_lowercase();
            // Read back in lower case.
            if GENERIC_FAMILIES.contains(&lower.as_str()) {
                return lower;
            }
            let ident = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
            if family.chars().all(ident) && !family.starts_with(|c: char| c.is_ascii_digit()) {
                family.clone()
            } else {
                format!("{family:?}")
            }
        });
        let named = named.collect::<Vec<_>>().join(", ");
        // Six digits, as a CSS number is written.
        let shown = (f64::from(size) * 1e4).round() / 1e4;
        let parts = [
            keyword("font-style"),
            keyword("font-variant"),
            weight_text,
            keyword("font-stretch"),
            Some(format!("{shown}px")),
            Some(named),
        ];
        let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
        Some((
            Self {
                size,
                family: Some(font_names::family_list(&families)),
                weight,
            },
            text,
        ))
    }

    pub fn size(&self) -> f32 {
        self.size
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Start,
    End,
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Baseline {
    Top,
    Hanging,
    Middle,
    #[default]
    Alphabetic,
    Ideographic,
    Bottom,
}

/// The text part of a context's state.
#[derive(Debug, Clone, Default)]
pub struct TextStyle {
    pub font: Rc<Font>,
    align: Align,
    baseline: Baseline,
    /// `direction`; `None` is `inherit`.
    rtl: Option<bool>,
    pub letter_spacing: Spacing,
    pub word_spacing: Spacing,
}

/// `letterSpacing` / `wordSpacing`: px and em, whichever it was written in
/// (an `em` follows a later `font`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Spacing {
    pub px: f32,
    pub em: f32,
}

impl Spacing {
    fn of(self, font: &Font) -> f32 {
        self.px + self.em * font.size
    }
}

impl TextStyle {
    /// `textAlign` (the caller checked the keyword).
    pub fn set_align(&mut self, name: &str) {
        self.align = match name {
            "end" => Align::End,
            "left" => Align::Left,
            "right" => Align::Right,
            "center" => Align::Center,
            _ => Align::Start,
        };
    }

    /// `textBaseline`.
    pub fn set_baseline(&mut self, name: &str) {
        self.baseline = match name {
            "top" => Baseline::Top,
            "hanging" => Baseline::Hanging,
            "middle" => Baseline::Middle,
            "ideographic" => Baseline::Ideographic,
            "bottom" => Baseline::Bottom,
            _ => Baseline::Alphabetic,
        };
    }

    /// `direction`.
    pub fn set_direction(&mut self, name: &str) {
        self.rtl = match name {
            "ltr" => Some(false),
            "rtl" => Some(true),
            _ => None,
        };
    }

    /// Whether the text runs in the element's own direction.
    pub fn inherits_direction(&self) -> bool {
        self.rtl.is_none()
    }

    /// Where a line `width` wide starts, from the point it is drawn at.
    fn start(&self, width: f64, rtl: bool) -> f64 {
        match (self.align, rtl) {
            (Align::Left, _) | (Align::Start, false) | (Align::End, true) => 0.0,
            (Align::Right, _) | (Align::Start, true) | (Align::End, false) => -width,
            (Align::Center, _) => -width / 2.0,
        }
    }

    /// How far below the point it is drawn at the letters' baseline is.
    fn drop(&self, face: &Face) -> f64 {
        match self.baseline {
            Baseline::Alphabetic => 0.0,
            Baseline::Top => face.em_ascent(),
            Baseline::Hanging => face.ascent * HANGING,
            Baseline::Middle => face.em_ascent() - face.em / 2.0,
            Baseline::Ideographic => -face.descent,
            Baseline::Bottom => face.em_ascent() - face.em,
        }
    }
}

/// The hanging baseline as a part of the ascent, for fonts that don't say
/// (what Chrome takes).
const HANGING: f64 = 0.8;

/// A font's vertical extent at a size, px; both positive.
#[derive(Debug, Clone, Copy)]
struct Face {
    ascent: f64,
    descent: f64,
    em: f64,
}

impl Face {
    /// The em box split as the ascent and descent are.
    fn em_ascent(&self) -> f64 {
        self.em * self.ascent / (self.ascent + self.descent).max(1e-6)
    }
}

/// One line of text at the origin, its baseline on y = 0.
#[derive(Debug)]
struct Line {
    outline: CanvasPath,
    /// Emoji: pictures and where they go.
    pictures: Vec<(Source, Rect4)>,
    width: f64,
    /// Left, top, right, bottom of what is drawn.
    ink: Option<[f64; 4]>,
    face: Face,
}

/// `measureText`'s numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMeasure {
    pub width: f64,
    /// `actualBoundingBox` left, right, ascent, descent.
    pub ink: [f64; 4],
    /// `fontBoundingBox` ascent, descent; `emHeight` ascent, descent.
    pub font: [f64; 2],
    pub em: [f64; 2],
    /// `hanging`, `alphabetic`, `ideographic` baselines.
    pub baselines: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LineKey {
    text: String,
    family: Option<String>,
    weight: u16,
    /// Size, letter and word spacing.
    numbers: [u32; 3],
    rtl: bool,
}

/// Lines shaped by earlier calls: a chart draws the same labels each frame.
#[derive(Debug, Default)]
pub(super) struct Lines {
    fonts: u64,
    lines: HashMap<LineKey, Rc<Line>>,
    /// Bytes of text kept: an outline is some 1–2 KB a letter.
    bytes: usize,
    glyphs: ColorGlyphs,
}

const MAX_LINES: usize = 1_024;
const MAX_LINE_BYTES: usize = 16 * 1_024;

/// A colour glyph's picture, with its left and top (y up) from the origin.
type ColorGlyph = (Source, (f64, f64));

/// The pictures of the colour glyphs in [`Lines`], one a glyph and size
/// however often a line repeats it.
#[derive(Debug, Default)]
struct ColorGlyphs {
    /// `None`: it has none, or there was no room.
    pictures: HashMap<CacheKey, Option<ColorGlyph>>,
    pixels: usize,
}

/// The most pixels [`ColorGlyphs`] holds (32 MB): some 100 different emoji of
/// the largest size, thousands at a text's. A glyph past it isn't drawn. Well
/// under what `StagedPictures` keeps, so one line's stay staged together.
const MAX_GLYPH_PIXELS: usize = 8 * 1_024 * 1_024;

impl Lines {
    fn get(&mut self, text: &str, style: &TextStyle, rtl: bool) -> Rc<Line> {
        // Text on a canvas is one line: every kind of space is one.
        let text = text.replace(['\t', '\n', '\x0c', '\r'], " ");
        let fonts = fonts_key();
        // The next line has at least half of the glyphs' room.
        let full = self.lines.len() >= MAX_LINES
            || self.bytes >= MAX_LINE_BYTES
            || self.glyphs.pixels > MAX_GLYPH_PIXELS / 2;
        if fonts != self.fonts || full {
            self.lines.clear();
            self.glyphs = ColorGlyphs::default();
            self.bytes = 0;
            self.fonts = fonts;
        }
        let key = LineKey {
            text,
            family: style.font.family.clone(),
            weight: style.font.weight,
            numbers: [
                style.font.size,
                style.letter_spacing.of(&style.font),
                style.word_spacing.of(&style.font),
            ]
            .map(f32::to_bits),
            rtl,
        };
        if let Some(line) = self.lines.get(&key) {
            return line.clone();
        }
        let line = shape(&key.text, style, rtl, &mut self.glyphs);
        let line = Rc::new(line.unwrap_or_else(|| bitmap(&key.text, style)));
        if key.text.len() <= MAX_LINE_BYTES / 16 {
            self.bytes += key.text.len();
            self.lines.insert(key, line.clone());
        }
        line
    }
}

/// The mark that makes a line's base direction `rtl`, whatever its first
/// letter says (cosmic-text goes by that); "" when it does already.
fn direction_mark(text: &str, rtl: bool) -> &'static str {
    // The blocks of right-to-left scripts, and the controls that turn a line.
    let turns =
        |c| right_to_left(c) || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    match rtl {
        true => "\u{200f}",
        false if text.chars().any(turns) => "\u{200e}",
        false => "",
    }
}

/// Shape and outline `text`; `None` with no fonts installed.
fn shape(text: &str, style: &TextStyle, rtl: bool, colors: &mut ColorGlyphs) -> Option<Line> {
    let mut fonts = hold(shared_font_system()?);
    let mut glyphs = hold(shared_swash_cache()?);
    let size = style.font.size.min(MAX_SHAPED_SIZE);
    let up = f64::from(style.font.size / size.max(f32::MIN_POSITIVE));
    if raster::painted_font_size(size) == 0.0 {
        return Some(Line {
            outline: CanvasPath::default(),
            pictures: Vec::new(),
            width: 0.0,
            ink: None,
            face: Face {
                ascent: 0.0,
                descent: 0.0,
                em: f64::from(style.font.size),
            },
        });
    }
    let run = |fonts: &mut FontSystem, text: &str, want: bool| {
        let text = &*one_paragraph(text);
        let family = style.font.family.as_deref();
        let runs = font_names::runs(fonts, family, style.font.weight, text);
        if want {
            runs.want();
        }
        let mut buffer = Buffer::new(fonts, Metrics::new(size, size * 1.2));
        let mut buffer = buffer.borrow_with(fonts);
        buffer.set_size(None, None);
        runs.set_text(&mut buffer, text);
        buffer.shape_until_scroll(true);
        let glyphs: Vec<cosmic_text::LayoutGlyph> = buffer
            .layout_runs()
            .flat_map(|run| {
                let mut glyphs = run.glyphs.to_vec();
                font_names::order_right_to_left(&mut glyphs);
                glyphs
            })
            .collect();
        glyphs
    };
    let letter = f64::from(style.letter_spacing.of(&style.font));
    let word = f64::from(style.word_spacing.of(&style.font));
    let mark = direction_mark(text, rtl);
    let text = &format!("{mark}{text}");
    let mut laid = run(&mut fonts, text, true);
    laid.retain(|glyph| glyph.start >= mark.len());
    laid.sort_by(|a, b| a.x.total_cmp(&b.x));
    let face = run(&mut fonts, "x", false)
        .first()
        .and_then(|glyph| face_of(&mut fonts, glyph))
        .unwrap_or(Face {
            ascent: 0.8,
            descent: 0.2,
            em: 1.0,
        });
    let size = f64::from(size);
    let mut outline = CanvasPath::default();
    let mut pictures = Vec::new();
    // Spacing goes after each cluster, from left to right.
    let mut spread = 0.0_f64;
    let mut width = 0.0_f64;
    for (i, glyph) in laid.iter().enumerate() {
        let first = text.get(glyph.start..).and_then(|t| t.chars().next());
        let x = f64::from(glyph.x) + spread;
        let place = (
            x + size * f64::from(glyph.x_offset),
            f64::from(glyph.y) - size * f64::from(glyph.y_offset),
        );
        width = width.max(x + f64::from(glyph.w));
        if laid.get(i + 1).is_none_or(|next| next.start != glyph.start) {
            let extra = letter + if first == Some(' ') { word } else { 0.0 };
            spread += extra / up;
            width += extra / up;
        }
        if first.is_none_or(|ch| raster::skips_missing_glyph(glyph.glyph_id, ch)) {
            continue;
        }
        let (key, ..) = CacheKey::new(
            glyph.font_id,
            glyph.glyph_id,
            glyph.font_size,
            (0.0, 0.0),
            glyph.font_weight,
            glyph.cache_key_flags,
        );
        let at = Matrix([up, 0.0, 0.0, -up, place.0 * up, place.1 * up]);
        // Pictures first, as the page's text has them: such a font may have
        // an outline too, of nothing (Apple Color Emoji: two points a glyph).
        if has_pictures(&mut fonts, glyph)
            && let Some((picture, corner)) = colors.get(&mut glyphs, &mut fonts, key)
        {
            let (x, y) = at.apply(*corner);
            let (width, height) = picture.size();
            pictures.push((picture.clone(), [x, y, width * up, height * up]));
        } else if let Some(commands) = glyphs.get_outline_commands_uncached(&mut fonts, key) {
            add_commands(&mut outline, &commands, &at);
        }
    }
    let boxes = pictures
        .iter()
        .map(|(_, [x, y, w, h])| [*x, *y, x + w, y + h]);
    let ink = outline.bounds().into_iter().chain(boxes).reduce(joined);
    let full = f64::from(style.font.size);
    Some(Line {
        outline,
        pictures,
        width: width.max(0.0) * up,
        ink,
        face: Face {
            ascent: face.ascent * full,
            descent: face.descent * full,
            em: full,
        },
    })
}

/// Whether a glyph's font has colour glyphs, in one of the tables swash
/// reads. Asked first: making a picture of every letter to find out is slow.
fn has_pictures(fonts: &mut FontSystem, glyph: &cosmic_text::LayoutGlyph) -> bool {
    fonts
        .get_font(glyph.font_id, glyph.font_weight)
        .is_some_and(|font| {
            let has = |tag: &[u8; 4]| font.as_swash().table(u32::from_be_bytes(*tag)).is_some();
            [b"sbix", b"CBDT", b"COLR"].into_iter().any(has)
        })
}

/// A glyph's font, per em.
fn face_of(fonts: &mut FontSystem, glyph: &cosmic_text::LayoutGlyph) -> Option<Face> {
    let font = fonts.get_font(glyph.font_id, glyph.font_weight)?;
    let metrics = font.metrics();
    let em = f64::from(metrics.units_per_em).max(1.0);
    Some(Face {
        ascent: f64::from(metrics.ascent) / em,
        descent: f64::from(metrics.descent).abs() / em,
        em: 1.0,
    })
}

fn add_commands(path: &mut CanvasPath, commands: &[cosmic_text::Command], at: &Matrix) {
    use cosmic_text::Command as C;
    macro_rules! point {
        ($p:expr) => {
            (f64::from($p.x), f64::from($p.y))
        };
    }
    for command in commands {
        match command {
            C::MoveTo(p) => path.move_to(at, point!(p)),
            C::LineTo(p) => path.line_to(at, point!(p)),
            C::QuadTo(c, p) => path.quad_to(at, point!(c), point!(p)),
            C::CurveTo(a, b, p) => path.cubic_to(at, point!(a), point!(b), point!(p)),
            C::Close => path.close(),
        }
    }
}

impl ColorGlyphs {
    /// A colour glyph as a picture, and its top left corner in glyph space
    /// (y up).
    fn get(
        &mut self,
        glyphs: &mut SwashCache,
        fonts: &mut FontSystem,
        key: CacheKey,
    ) -> Option<&ColorGlyph> {
        let pixels = &mut self.pixels;
        let picture = self.pictures.entry(key).or_insert_with(|| {
            let image = glyphs.get_image_uncached(fonts, key)?;
            let (width, height) = (
                image.placement.width as usize,
                image.placement.height as usize,
            );
            let room = MAX_GLYPH_PIXELS - *pixels;
            if image.content != SwashContent::Color || width * height > room {
                return None;
            }
            let packed = raster::color_glyph_pixels(&image)
                .map(|p| crate::resource::pack_pixel(p.r, p.g, p.b, p.a));
            let source = Source::picture(
                Arc::new(packed.collect()),
                (width, height),
                (width as f64, height as f64),
                true,
            )?;
            *pixels += width * height;
            let corner = (image.placement.left, image.placement.top);
            Some((source, (f64::from(corner.0), f64::from(corner.1))))
        });
        picture.as_ref()
    }
}

/// The test font, as `raster::text` draws it: a square per pixel, the top of
/// the letters 7 rows over the baseline.
fn bitmap(text: &str, style: &TextStyle) -> Line {
    let scale = f64::from((style.font.size / 8.0).max(1.0).round());
    let letter = f64::from(style.letter_spacing.of(&style.font));
    let word = f64::from(style.word_spacing.of(&style.font));
    let mut outline = CanvasPath::default();
    let mut x = 0.0;
    for ch in text.chars() {
        if ch != ' ' && !raster::is_private_use(ch) {
            for (row, pixels) in raster::glyph_pattern(ch).iter().enumerate() {
                for (column, _) in pixels.chars().enumerate().filter(|(_, p)| *p != ' ') {
                    let corner = (x + column as f64 * scale, (row as f64 - 7.0) * scale);
                    outline.rect(&Matrix::IDENTITY, corner, (scale, scale));
                }
            }
        }
        x += letter
            + if ch == ' ' {
                4.0 * scale + word
            } else {
                6.0 * scale
            };
    }
    Line {
        ink: outline.bounds(),
        outline,
        pictures: Vec::new(),
        width: x.max(0.0),
        face: Face {
            ascent: 7.0 * scale,
            descent: scale,
            em: 8.0 * scale,
        },
    }
}

impl CanvasStore {
    /// `fillText` / `strokeText` at `at`, squeezed to `max_width`; `rtl`: the
    /// element's direction.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        node: NodeId,
        slot: PaintSlot,
        text: &str,
        at: (f64, f64),
        max_width: Option<f64>,
        rtl: bool,
    ) {
        if max_width.is_some_and(|w| w <= 0.0 || w.is_nan()) {
            return;
        }
        let Some(style) = self.get(node).map(|canvas| canvas.state.text.clone()) else {
            return;
        };
        let rtl = style.rtl.unwrap_or(rtl);
        let line = self.lines.get(text, &style, rtl);
        let squeeze = max_width.map_or(1.0, |max| (max / line.width).min(1.0));
        let onto = Matrix([
            squeeze,
            0.0,
            0.0,
            1.0,
            at.0 + style.start(line.width * squeeze, rtl),
            at.1 + style.drop(&line.face),
        ]);
        let Some((m, smooth)) = self
            .get(node)
            .map(|canvas| (canvas.state.matrix, canvas.state.smooth))
        else {
            return;
        };
        let glyphs: Vec<_> = line
            .pictures
            .iter()
            .filter_map(|(picture, [x, y, w, h])| {
                let (left, top) = onto.apply((*x, *y));
                let whole = [0.0, 0.0, picture.size().0, picture.size().1];
                let to = [left, top, w * squeeze, *h];
                place(&mut self.pictures, picture, whole, to, &m, smooth)
            })
            .collect();
        let Some(canvas) = self.surface(node) else {
            return;
        };
        let mut path = CanvasPath::default();
        path.add(&line.outline, &m.then(onto));
        canvas.paint_text(&path, slot, &glyphs);
    }

    /// `measureText`.
    pub fn measure_text(&mut self, node: NodeId, text: &str, rtl: bool) -> Option<TextMeasure> {
        let style = self.get(node)?.state.text.clone();
        let rtl = style.rtl.unwrap_or(rtl);
        let line = self.lines.get(text, &style, rtl);
        let start = style.start(line.width, rtl);
        let drop = style.drop(&line.face);
        let [left, top, right, bottom] = line.ink.unwrap_or_default();
        let face = &line.face;
        Some(TextMeasure {
            width: line.width,
            ink: [-(start + left), start + right, -(drop + top), drop + bottom],
            font: [face.ascent - drop, face.descent + drop],
            em: [face.em_ascent() - drop, face.em - face.em_ascent() + drop],
            baselines: [face.ascent * HANGING - drop, -drop, -face.descent - drop],
        })
    }
}
