// Text measurement + glyph rasterisation. The top of the file is the
// measurement API the layout / display-list pipelines call (`measure_*`)
// to size content boxes correctly; the bottom is the paint path swung
// in from `rasterize_command` via the shared `draw_text` entry point.
//
// Two glyph paths run side by side:
//   - cosmic-text shaping + swash rasterisation (the production path,
//     only active once `state::install_fonts` has populated the shared
//     `FontSystem` / `SwashCache` slots)
//   - a deterministic 7×7 bitmap fallback (`draw_text_bitmap`) for the
//     test surface, so pixel-pinned assertions don't depend on host
//     fonts

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use cosmic_text::{Buffer, FontSystem, LayoutGlyph, Metrics, PhysicalGlyph, SwashContent};
use tiny_skia::Pixmap;

use crate::css::Color;
use crate::font_names::{self, Row, Runs, Wants};
use crate::font_system::{fonts_key, hold, one_paragraph};
use crate::layout::Rect;

use super::super::{Affine, TextCommand};
use super::blend::{blend_pixel_bytes, paint_through};
use super::shapes::fill_solid_rect;
use super::{Scissor, device_rect};

/// The height of a shaped glyph row, in font sizes. cosmic-text centres the
/// glyphs in it, and `TextCommand::y` is its top.
const GLYPH_ROW: f32 = 1.2;

/// How tall the glyph row of text this size is.
pub(crate) fn glyph_row(font_size: f32) -> f32 {
    font_size * GLYPH_ROW
}

/// From the top of a line box `height` tall down to the glyph row centred in
/// it (CSS half-leading). Negative when the line is shorter than the row:
/// the glyphs stick out evenly above and below.
pub(crate) fn half_leading(height: f32, font_size: f32) -> f32 {
    (height - glyph_row(font_size)) / 2.0
}

/// From the top of a glyph row to the box one font size tall in its middle.
pub(crate) fn em_box_inset(font_size: f32) -> f32 {
    font_size * (GLYPH_ROW - 1.0) / 2.0
}

// ----- measure cache -----------------------------------------------------
//
// cosmic-text's `Buffer::set_text` + `shape_until_scroll` is the dominant
// cost on text-heavy pages. The same `(text, font_size, wrap_width, family,
// weight)` tuple recurs many times within a single layout (table cells
// measured in Pass C and then laid out in Pass E; arrow glyphs / "hide" /
// "NN comments" repeated per row on HN). Caching the `(width, line_count)`
// return value skips the entire shape path on a hit — no FontSystem lock
// either, since the cache lives in its own mutex.
//
// A key names the fonts it was measured with (`font_system::fonts_key`):
// `install_fonts` swaps the FontSystem, and with it what a font id means.

#[derive(Hash, PartialEq, Eq, Clone)]
struct MeasureKey {
    fonts: u64,
    text: String,
    font_size_bits: u32,
    // `Option::Some(0)` would mean "wrap at 0 px", which differs from
    // "no wrap" — both must hash distinctly. Storing the option as-is
    // is the clearest way to preserve that distinction in the key.
    wrap_width_bits: Option<u32>,
    family: Option<String>,
    weight: u16,
}

// Coarse upper bound so an exotic page (e.g. a 10k-row debug dump) can't
// pin memory. Hitting the limit clears the whole map rather than running
// LRU eviction — simpler, and the per-call cost of a re-fill is a single
// shape pass we'd otherwise be doing anyway.
const MEASURE_CACHE_MAX: usize = 16_384;

/// The most bytes each of these caches keeps: a few texts of a megabyte are
/// few, too.
const KEPT_BYTES: usize = 32 * 1024 * 1024;

/// What is kept of texts, with the fonts each wants: those are asked for again
/// each time it is used.
struct Texts<K, V> {
    map: HashMap<K, (V, Wants)>,
    bytes: usize,
}

type Kept<K, V> = Mutex<Texts<K, V>>;

impl<K: std::hash::Hash + Eq, V: Clone> Texts<K, V> {
    fn slot(capacity: usize) -> Kept<K, V> {
        Mutex::new(Self {
            map: HashMap::with_capacity(capacity),
            bytes: 0,
        })
    }

    fn get(&self, key: &K) -> Option<(V, Wants)> {
        self.map.get(key).cloned()
    }

    /// Keeps `value`, `bytes` large with its text. One that is too large goes
    /// when the next comes.
    fn insert(&mut self, key: K, value: (V, Wants), bytes: usize, most: usize) {
        if self.map.len() >= most || self.bytes + bytes > KEPT_BYTES {
            self.clear();
        }
        self.bytes += bytes;
        self.map.insert(key, value);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }
}

static MEASURE_CACHE: OnceLock<Kept<MeasureKey, (f32, u32)>> = OnceLock::new();

fn measure_cache() -> &'static Kept<MeasureKey, (f32, u32)> {
    MEASURE_CACHE.get_or_init(|| Texts::slot(1024))
}

/// Drop every cached measurement and shaped run.
pub fn clear_measure_cache() {
    if let Some(slot) = MEASURE_CACHE.get()
        && let Ok(mut map) = slot.lock()
    {
        map.clear();
    }
    if let Some(slot) = WRAP_CACHE.get()
        && let Ok(mut map) = slot.lock()
    {
        map.clear();
    }
    if let Some(slot) = SHAPE_CACHE.get()
        && let Ok(mut map) = slot.lock()
    {
        map.clear();
    }
}

// Measures the rendered width of `text` at `font_size`. Callers use this to
// position UI elements that need to align with the *end* of a rendered string
// (caret, link underlines, line packing) without a fixed average glyph width
// — which is always wrong for proportional fonts.
//
// When the shared cosmic-text `FontSystem` is installed, the result reflects
// real shaping (kerning, ligatures, font fallback). Tests that never call
// `state::install_fonts` see the deterministic toy estimate so layout
// assertions don't depend on the host's font set.
/// The size text is shaped and painted at for a computed `font_size`: the
/// size itself, and 0 — nothing painted, nothing measured — below
/// [`MIN_PAINTED_FONT_SIZE`]. Until compat round 7 3a this was never under
/// 8 px (a bitmap-font-era floor), so `font-size: 0` — a common way to
/// hide image-replacement text or the spaces between inline-blocks —
/// painted and measured as 8 px text (docs/live-qa-2026-12-06.md 6). One
/// function so the corpus probe's overlap count (compat round 7 0c)
/// follows whatever the rasterizer does.
pub fn painted_font_size(font_size: f32) -> f32 {
    if font_size >= MIN_PAINTED_FONT_SIZE {
        font_size
    } else {
        0.0
    }
}

/// Text smaller than this neither paints nor takes width (also NaN).
const MIN_PAINTED_FONT_SIZE: f32 = 0.5;

pub fn measure_text_width(text: &str, font_size: f32) -> f32 {
    measure_text_wrap(text, font_size, None).0
}

// Measures `text` shaped by cosmic-text, breaking the run at `wrap_width`
// when it is `Some` so the result reflects how a paragraph would wrap inside
// a content box of that width. Returns `(max_line_width, line_count)` —
// inline layout uses both: max_line_width for line packing, line_count for
// the vertical space the wrapped paragraph reserves.
//
// When no `FontSystem` is installed (every unit test that does not call
// `state::install_fonts`), the toy `font_size * 0.75` per-char estimate
// runs and the caller always sees a single line.
pub fn measure_text_wrap(text: &str, font_size: f32, wrap_width: Option<f32>) -> (f32, u32) {
    measure_text_wrap_with_family(text, font_size, wrap_width, None, 400)
}

/// Family + weight-aware variant of [`measure_text_wrap`]. The
/// `family` is the `font-family` list (`font_names::family_list`);
/// `font_weight` is the resolved
/// CSS numeric scale (1-1000). Inline layout uses this so a `<b>` /
/// `<th>` run measures with the same bold face the paint pass will use,
/// instead of computing shrink-to-fit widths with the regular face and
/// then drawing wider bold glyphs.
pub fn measure_text_wrap_with_family(
    text: &str,
    font_size: f32,
    wrap_width: Option<f32>,
    family: Option<&str>,
    font_weight: u16,
) -> (f32, u32) {
    if painted_font_size(font_size) == 0.0 {
        return (0.0, 1);
    }
    if let Some(metrics) = measure_with_cosmic(text, font_size, wrap_width, family, font_weight) {
        return metrics;
    }
    let scale = (font_size / 8.0).max(1.0).round();
    let width: f32 = text
        .chars()
        .map(|ch| if ch == ' ' { 4.0 * scale } else { 6.0 * scale })
        .sum();
    (width, 1)
}

/// The width the shaper breaks rows at for a box `width` wide. A box shrunk
/// to its text is as wide as it to the last bit of a float, and sums on the
/// way to it (a flex line's) can lose that bit: the text still fits. The
/// same everywhere, so layout counts the rows that paint draws.
fn wrap_limit(width: f32) -> f32 {
    width + WRAP_SLACK
}

const WRAP_SLACK: f32 = 0.01;

/// The width to break text at that is painted `scale` times as large as it was
/// laid out, in a box `width` wide: its rows are the same ones.
pub(crate) fn scaled_wrap_width(width: f32, scale: f32) -> f32 {
    wrap_limit(width) * scale
}

fn measure_with_cosmic(
    text: &str,
    font_size: f32,
    wrap_width: Option<f32>,
    family: Option<&str>,
    font_weight: u16,
) -> Option<(f32, u32)> {
    let size = painted_font_size(font_size);
    // Build the lookup key once. Constructing the key always allocates
    // `text.to_string()` and (when set) `family.to_string()`,
    // even on a cache hit — but a short string copy is orders of
    // magnitude cheaper than the cosmic-text shape we save on hit, so
    // the trade is firmly in our favour.
    let mut key = MeasureKey {
        fonts: fonts_key(),
        text: text.to_string(),
        font_size_bits: size.to_bits(),
        wrap_width_bits: wrap_width.map(f32::to_bits),
        family: family.map(str::to_string),
        weight: font_weight,
    };
    if let Ok(map) = measure_cache().lock()
        && let Some((result, wants)) = map.get(&key)
    {
        wants.say();
        return Some(result);
    }

    let slot = crate::font_system::shared_font_system()?;
    let mut fs = hold(slot);
    // Another page's may have come in while this waited.
    key.fonts = fonts_key();

    // Line height does not affect line_w, but cosmic-text requires a nonzero value.
    let metrics = Metrics::new(size, size * GLYPH_ROW);
    let mut buffer = Buffer::new(&mut fs, metrics);
    let text = &*one_paragraph(text);
    let runs = font_names::runs(&fs, family, font_weight, text);
    // `wrap_width = None` shapes the whole string as one unwrapped line; a
    // `Some(w)` constraint asks cosmic-text to find break opportunities so
    // the longest visual line fits inside `w`.
    let mut width = 0.0_f32;
    let mut lines: u32 = 0;
    shape_rows(&mut fs, &mut buffer, &runs, text, wrap_width, |row| {
        width = width.max(row.width);
        lines += 1;
    });
    let result = (width, lines.max(1));
    // Drop the FontSystem lock before touching the cache to avoid pinning
    // two locks (FontSystem + cache) at the same time; nobody else should
    // be re-entering the measure path while we hold the cosmic-text lock
    // either way, but releasing here makes the lock-order discipline
    // explicit.
    drop(fs);
    let wants = runs.wants();
    wants.say();
    if let Ok(mut map) = measure_cache().lock() {
        let bytes = text.len();
        map.insert(key, (result, wants), bytes, MEASURE_CACHE_MAX);
    }
    Some(result)
}

/// Where each visual line of `text` starts when cosmic-text wraps it at
/// `width` (compat round 7 3g — layout breaks a text node into one box per
/// line so the next inline continues on its last line). Byte offsets into
/// `text`, the first always 0, ascending. `words_only` never breaks inside
/// a word: a word wider than `width` overflows its line (the first line of
/// a text placed after other content — it moves to the next line instead);
/// otherwise the default `WordOrGlyph`, the wrap paint used for a whole
/// box. `None` without the shared font system, or for a single-paragraph
/// assumption breach (a preserved newline — callers pass collapsed text).
///
/// A line ends after a hyphen before a digit too, where it is no minus sign
/// (`2026-12-23`, `010-1234-5678`): browsers break there, UAX #14, which
/// cosmic-text goes by, doesn't. So does one at a syllable of a text without
/// spaces between words (`starts_a_syllable`).
pub fn wrap_line_starts(
    text: &str,
    font_size: f32,
    width: f32,
    family: Option<&str>,
    font_weight: u16,
    words_only: bool,
) -> Option<Vec<usize>> {
    let size = painted_font_size(font_size);
    if size == 0.0 || !width.is_finite() || text.contains('\n') {
        return None;
    }
    let mut key = WrapKey {
        fonts: fonts_key(),
        text: text.to_string(),
        font_size_bits: size.to_bits(),
        width_bits: width.to_bits(),
        family: family.map(str::to_string),
        weight: font_weight,
        words_only,
    };
    if let Ok(map) = wrap_cache().lock()
        && let Some((starts, wants)) = map.get(&key)
    {
        wants.say();
        return Some(starts);
    }
    let slot = crate::font_system::shared_font_system()?;
    let mut fs = hold(slot);
    key.fonts = fonts_key();
    let mut starts = vec![0];
    let mut wants = Wants::default();
    // How much more than the text itself may be shaped.
    let mut spare = MAX_RESHAPED;
    loop {
        // From the last line that is known to end where it should.
        let from = starts.pop().unwrap_or(0);
        // What is shaped, not the whole text: how its first paragraph runs may
        // change with where it begins, and its last one with where it ends.
        let rest = one_paragraph(&text[from..]);
        let runs = font_names::runs(&fs, family, font_weight, &rest);
        wants = wants.and(runs.wants());
        // Past the cut the text is not in the fonts its lines will be in.
        let end = runs.cut.map_or(text.len(), |cut| from + cut);
        let known = starts.len();
        starts.push(from);
        let part = |end: usize, starts: &mut Vec<usize>, fs: &mut FontSystem| {
            let mut buffer = Buffer::new(fs, Metrics::new(size, size * GLYPH_ROW));
            if words_only {
                buffer.set_wrap(cosmic_text::Wrap::Word);
            }
            let shaped = one_paragraph(&text[from..end]);
            let width = Some(width.max(0.0));
            shape_rows(fs, &mut buffer, &runs, &shaped, width, |row| {
                // A line starts at its first glyph in text order (an RTL run's
                // glyphs are stored visually); the spaces at a break belong to
                // the line before (they hang). (`one_paragraph` may put a glyph
                // inside a character.)
                let glyphs = row.glyphs.iter().map(|g| from + row.line + g.start);
                let Some(start) = glyphs.filter(|s| text.is_char_boundary(*s)).min() else {
                    return;
                };
                if start > *starts.last().unwrap_or(&0) && start < text.len() {
                    starts.push(start);
                }
            });
        };
        part(end, &mut starts, &mut fs);
        // A line is painted as a text of its own. One that begins within an
        // Arabic word may be in another font then, and has another width.
        let anew = starts
            .iter()
            .skip(known + 1)
            .position(|start| runs.begins_anew(&fs, family, font_weight, &rest, start - from));
        if let Some(line) = anew.map(|line| known + 1 + line)
            && let Some(left) = spare.checked_sub(text.len() - starts[line])
        {
            spare = left;
            starts.truncate(line + 1);
            continue;
        }
        if end == text.len() {
            break;
        }
        if starts.len() - known < 2 {
            // One line of all that. It isn't one anybody reads.
            part(text.len(), &mut starts, &mut fs);
            break;
        }
    }
    drop(fs);
    wants.say();
    if let Ok(mut map) = wrap_cache().lock() {
        let bytes = text.len() + size_of_val(&*starts);
        map.insert(key, (starts.clone(), wants), bytes, MEASURE_CACHE_MAX);
    }
    Some(starts)
}

/// Lays out `text`, whose fonts are `runs`, in rows `wrap_width` wide (one for
/// each of its paragraphs without it), and looks at them as [`Runs::rows`]
/// does. They may end where the shaper ends none too ([`breaks_of_ours`]): it
/// sees a zero-width space there, `row` doesn't.
fn shape_rows(
    fonts: &mut FontSystem,
    buffer: &mut Buffer,
    runs: &Runs,
    text: &str,
    wrap_width: Option<f32>,
    mut row: impl FnMut(Row<'_>),
) {
    let limit = wrap_width.map(wrap_limit);
    let mut breaks = match limit {
        Some(_) => breaks_of_ours(text),
        None => Vec::new(),
    };
    let mut glyphs = 0;
    let mut runs_left = false;
    if !breaks.is_empty() {
        // Shaped in parts a line can be a little wider than in one: where it
        // fits as it is, it stays so.
        buffer.set_size(None, None);
        let mut lines = Vec::new();
        runs.rows_of_shared(fonts, buffer, text, |row| {
            lines.push((row.line, Some(row.width) > limit));
            glyphs += row.glyphs.len();
            runs_left |= row.glyphs.iter().any(|glyph| glyph.level.is_rtl());
        });
        breaks.retain(|at| {
            let after = lines.partition_point(|(start, _)| start <= at);
            lines[..after].last().is_some_and(|(_, is_wide)| *is_wide)
        });
    }
    buffer.set_size(limit, None);
    let apart = (!breaks.is_empty()).then(|| Apart::new(text, runs, breaks));
    // In a text that runs right to left the shaper may lose glyphs of a part
    // that is wider than a row, or not break it.
    let apart = apart.filter(|apart| {
        if !runs_left || buffer.wrap() == cosmic_text::Wrap::Word {
            return true;
        }
        let mut fits = true;
        apart.rows(fonts, buffer, |row| {
            fits &= Some(row.width) <= limit || row.glyphs.len() == 1;
            glyphs = glyphs.saturating_sub(row.glyphs.len());
        });
        fits && glyphs == 0
    });
    match apart {
        Some(apart) => apart.rows(fonts, buffer, row),
        None => runs.rows_of_shared(fonts, buffer, text, &mut row),
    }
}

/// A text with a zero-width space at some places.
struct Apart {
    text: String,
    runs: Runs,
    /// Where they are in the text without them, in order.
    places: Vec<usize>,
}

impl Apart {
    fn new(text: &str, runs: &Runs, places: Vec<usize>) -> Self {
        let mut apart = String::with_capacity(text.len() + places.len() * ADDED);
        let mut from = 0;
        for &at in &places {
            apart.push_str(&text[from..at]);
            apart.push(ZERO_WIDTH_SPACE);
            from = at;
        }
        apart.push_str(&text[from..]);
        Self {
            text: apart,
            runs: runs.with_more_at(&places, ADDED),
            places,
        }
    }

    /// Where `at` is in the text without them.
    fn without(&self, at: usize) -> usize {
        // (Each is at its place and those before it.)
        let (mut from, mut to) = (0, self.places.len());
        while from < to {
            let middle = (from + to) / 2;
            match self.places[middle] + middle * ADDED < at {
                true => from = middle + 1,
                false => to = middle,
            }
        }
        at - from * ADDED
    }

    /// [`Runs::rows`], but as rows of the text without them.
    fn rows(&self, fonts: &mut FontSystem, buffer: &mut Buffer, mut row: impl FnMut(Row<'_>)) {
        let mut glyphs = Vec::new();
        self.runs.rows_of_shared(fonts, buffer, &self.text, |of| {
            let line = self.without(of.line);
            glyphs.clear();
            glyphs.extend(of.glyphs.iter().filter_map(|glyph| {
                let [start, end] =
                    [glyph.start, glyph.end].map(|at| self.without(of.line + at) - line);
                (start < end).then(|| LayoutGlyph {
                    start,
                    end,
                    ..glyph.clone()
                })
            }));
            row(Row {
                glyphs: &glyphs,
                line,
                ..of
            });
        });
    }
}

const ZERO_WIDTH_SPACE: char = '\u{200b}';
/// How much longer a text is with one more of those.
const ADDED: usize = ZERO_WIDTH_SPACE.len_utf8();

/// Where a row of `text` may end beside where the shaper ends one, in order.
fn breaks_of_ours(text: &str) -> Vec<usize> {
    let of = text.as_bytes().windows(3).enumerate();
    let mut places: Vec<usize> = of
        .filter(|(_, w)| w[0].is_ascii_alphanumeric() && w[1] == b'-' && w[2].is_ascii_digit())
        // (After a hyphen that a letter or digit is before.)
        .map(|(at, _)| at + 2)
        .collect();
    // (A zero-width space is a break after the spaces that follow it.)
    let known = places.len();
    let mut spaces = None;
    let mut before = None;
    for (at, c) in text.char_indices() {
        if c == ' ' {
            spaces = spaces.or(before.map(|before| (at, before)));
            continue;
        }
        if let Some((at, before)) = spaces.take()
            && is_held_over_spaces(before, c)
        {
            places.push(at);
        }
        before = Some(c);
    }
    if places.len() > known {
        places.sort_unstable();
    }
    if !text.is_ascii() {
        let mut before = None;
        for (at, c) in text.char_indices() {
            let after = &text[at + c.len_utf8()..];
            if before.is_some_and(|before| {
                starts_a_syllable(before, c, after) || is_beside_a_wide_bracket(before, c)
            }) {
                places.push(at);
            }
            before = Some(c);
        }
        places.sort_unstable();
    }
    places
}

/// Whether the shaper keeps `c` on the row of `before` though spaces are
/// between them (`"Title" (note)`, `Name : yes`), as UAX #14 LB13 to LB15 did
/// once. Chrome breaks after any spaces.
fn is_held_over_spaces(before: char, c: char) -> bool {
    let opens = |c| {
        matches!(
            c,
            '(' | '[' | '{' | '‘' | '“' | '«' | '‹' | '¡' | '¿' | '‚' | '„' | '〝'
        ) || is_wide_opening_bracket(c)
    };
    let is_quote = matches!(before, '"' | '\'' | '’' | '”' | '»' | '›');
    opens(before)
        || is_quote && opens(c)
        || matches!(
            c,
            ')' | ']' | '}' | '!' | '?' | ',' | '.' | ':' | ';' | '/' | '…'
        )
        || matches!(
            c,
            '、' | '。'
                | '〉'
                | '》'
                | '」'
                | '』'
                | '】'
                | '〕'
                | '〗'
                | '〙'
                | '〛'
                | '〞'
                | '〟'
        )
        || matches!(
            c,
            '！' | '）' | '，' | '．' | '：' | '；' | '？' | '］' | '｝' | '｠'..='｡' | '｣' | '､'
        )
}

/// Whether `c` is an opening bracket of Chinese or Japanese text after a
/// letter or digit (`iPhone（256GB）`): UAX #14 LB30 keeps only the narrow ones
/// to what is before them, the shaper all.
fn is_beside_a_wide_bracket(before: char, c: char) -> bool {
    before.is_alphanumeric() && is_wide_opening_bracket(c)
}

fn is_wide_opening_bracket(c: char) -> bool {
    matches!(
        c,
        '〈' | '《'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〖'
            | '〘'
            | '〚'
            | '〝'
            | '（'
            | '［'
            | '｛'
            | '｟'
            | '｢'
    )
}

/// Whether a syllable starts at `c` in the middle of a Thai, Lao, Khmer or
/// Burmese text. They have no spaces between words, and the shaper no
/// dictionary to find them (UAX #14, class SA): it takes a whole clause for
/// a word. A row may end at any syllable, about: never inside a cluster, nor
/// before a letter that a mark in its cluster (`after`) makes the end of one.
fn starts_a_syllable(before: char, c: char, after: &str) -> bool {
    let (before, c) = (u32::from(before), u32::from(c));
    let mut after = after.chars().map(u32::from);
    match c {
        // Lao is laid out as Thai is. A vowel written first holds on to its
        // consonant, one that isn't said to what is before it.
        0x0E01..=0x0EFF => {
            let place = |c: u32| c & 0x7F;
            let is_same = |other: u32| other & !0x7F == c & !0x7F;
            let mut marks = after.take_while(|c| {
                matches!(c & 0x7F, 0x31 | 0x34..=0x3C | 0x47..=0x4E) && is_same(*c)
            });
            matches!(place(c), 0x01..=0x2E | 0x40..=0x44 | 0x5C..=0x5F)
                && is_same(before)
                && !matches!(place(before), 0x40..=0x44)
                && !marks.any(|mark| place(mark) == 0x4C)
        }
        // A consonant under another (coeng), at the end of a syllable
        // (bantoc) or not said (toandakhiat).
        0x1780..=0x17B3 => {
            matches!(before, 0x1780..=0x17FF)
                && before != 0x17D2
                && !matches!(after.next(), Some(0x17CB | 0x17CD))
        }
        // One under another (virama) or at the end of a syllable (asat, the
        // dot below before it or not).
        0x1000..=0x102A | 0x103F | 0x1050..=0x1055 => {
            matches!(before, 0x1000..=0x109F)
                && before != 0x1039
                && !matches!(after.find(|mark| *mark != 0x1037), Some(0x1039 | 0x103A))
        }
        _ => false,
    }
}

/// Bytes. More of a text is not looked at again for one that has to be broken
/// anew at many lines ([`wrap_line_starts`]).
const MAX_RESHAPED: usize = 256 * 1024;

#[derive(Hash, PartialEq, Eq, Clone)]
struct WrapKey {
    fonts: u64,
    text: String,
    font_size_bits: u32,
    width_bits: u32,
    family: Option<String>,
    weight: u16,
    words_only: bool,
}

static WRAP_CACHE: OnceLock<Kept<WrapKey, Vec<usize>>> = OnceLock::new();

fn wrap_cache() -> &'static Kept<WrapKey, Vec<usize>> {
    WRAP_CACHE.get_or_init(|| Texts::slot(256))
}

/// The largest font size (device px) we rasterize. Glyphs are rendered as
/// bitmaps, so `font-size: 3e7px` (the cascade's ceiling, or a scale-only
/// transform baked into the size) made swash render a 3e7 px glyph —
/// minutes and gigabytes — and overflowed the bitmap fallback's
/// `column * scale`. A glyph this big is larger than any surface we draw
/// (window, screenshot) even at 2× device scale, so it is skipped.
const MAX_RASTER_FONT_SIZE: f32 = 2048.0;

pub(super) fn draw_text(
    pixmap: &mut Pixmap,
    text: &TextCommand,
    transform: Affine,
    scissor: Scissor,
) {
    if !(text.font_size.is_finite() && text.font_size <= MAX_RASTER_FONT_SIZE)
        || painted_font_size(text.font_size) == 0.0
    {
        return;
    }
    if transform.is_identity() {
        draw_text_aligned(pixmap, text, scissor);
    } else {
        draw_text_through(pixmap, text, transform, scissor);
    }
}

fn draw_text_aligned(pixmap: &mut Pixmap, text: &TextCommand, scissor: Scissor) {
    // When no shared FontSystem is installed (tests, or before
    // `state::install_fonts` has run), `each_glyph` returns `None` and
    // we hand off to the 7x7 bitmap fallback so the test surface stays
    // deterministic without loading any host font.
    let drawn = each_glyph(
        text,
        |area| scissor.narrow(area).is_some(),
        |physical, image| match image.content {
            SwashContent::Mask => {
                blit_swash_mask(pixmap, image, physical, text.color, scissor);
            }
            SwashContent::Color => {
                blit_swash_color(pixmap, image, physical, scissor);
            }
            // Subpixel masks would need a different per-channel coverage
            // blend; cosmic-text's default Metrics shaping pipeline does
            // not emit them so this branch is currently unreachable.
            SwashContent::SubpixelMask => {}
        },
    );
    if drawn.is_none() {
        draw_text_bitmap(pixmap, text, Affine::IDENTITY, scissor);
    }
}

fn draw_text_through(pixmap: &mut Pixmap, text: &TextCommand, transform: Affine, scissor: Scissor) {
    // Per-glyph: get the swash alpha image (laid out in its own local
    // coordinates), then for every pixel in the screen-space bbox of the
    // glyph quad, inverse-map back to glyph-local and sample the bitmap.
    // The glyph itself never needs to know about rotation — only the
    // placement does.
    //
    // With no shared FontSystem installed the bitmap font's squares go through
    // the matrix, each as a rectangle.
    let Some(inverse) = transform.inverse() else {
        return;
    };
    let color = text.color;
    let drawn = each_glyph(
        text,
        |area| scissor.narrow(device_rect(area, transform)).is_some(),
        |physical, image| {
            let img_w = image.placement.width as usize;
            let img_h = image.placement.height as usize;
            let dx0 = (physical.x + image.placement.left) as f32;
            let dy0 = (physical.y - image.placement.top) as f32;
            let glyph_bounds = Rect {
                x: dx0,
                y: dy0,
                width: img_w as f32,
                height: img_h as f32,
            };
            // (A picture, an emoji, has colours of its own.)
            let pixels: Vec<Color> = match image.content {
                SwashContent::Mask => Vec::new(),
                SwashContent::Color => color_glyph_pixels(image).collect(),
                SwashContent::SubpixelMask => return,
            };
            let at = |lx: f32, ly: f32| {
                let gx = (lx - dx0).floor() as i32;
                let gy = (ly - dy0).floor() as i32;
                if gx < 0 || gy < 0 || gx as usize >= img_w || gy as usize >= img_h {
                    return None;
                }
                let at = gy as usize * img_w + gx as usize;
                let painted = match image.content {
                    SwashContent::Color => *pixels.get(at)?,
                    _ => Color {
                        a: (u32::from(*image.data.get(at)?) * u32::from(color.a) / 255) as u8,
                        ..color
                    },
                };
                (painted.a > 0).then_some(painted)
            };
            paint_through(pixmap, glyph_bounds, transform, inverse, scissor, at);
        },
    );
    if drawn.is_none() {
        draw_text_bitmap(pixmap, text, transform, scissor);
    }
}

/// Glyphs larger than this (px) are drawn anew each time: one alone is a
/// picture of up to megabytes, and there are never many in sight.
const MAX_KEPT_GLYPH: f32 = 256.0;

/// The most bytes of glyph pictures kept for all texts together. (Looked at
/// every [`GLYPHS_BETWEEN_LOOKS`] new ones, each at most a quarter of a
/// megabyte or so.)
const MAX_GLYPH_BYTES: usize = 64 * 1024 * 1024;
const GLYPHS_BETWEEN_LOOKS: usize = 128;

/// Starts the kept glyph pictures anew when they are too many bytes.
fn bound_glyphs(swash: &mut cosmic_text::SwashCache) {
    static LOOKED_AT: AtomicUsize = AtomicUsize::new(0);
    let (kept, looked_at) = (swash.image_cache.len(), LOOKED_AT.load(Ordering::Relaxed));
    // (Fewer than then: they are another font set's.)
    if (looked_at..looked_at + GLYPHS_BETWEEN_LOOKS).contains(&kept) {
        return;
    }
    let images = swash.image_cache.values().flatten();
    if images.map(|image| image.data.len()).sum::<usize>() > MAX_GLYPH_BYTES {
        swash.image_cache.clear();
    }
    LOOKED_AT.store(swash.image_cache.len(), Ordering::Relaxed);
}

/// Shapes `text` through cosmic-text and hands `draw` the picture of each
/// glyph that may be in sight, one after the other: `in_sight` is asked with
/// an area its picture is within. `None`, drawing nothing, without the shared
/// font system (the caller falls back to the bitmap path). Glyphs without a
/// picture (white space) are left out.
fn each_glyph(
    text: &TextCommand,
    in_sight: impl Fn(Rect) -> bool,
    mut draw: impl FnMut(&PhysicalGlyph, &cosmic_text::SwashImage),
) -> Option<()> {
    let fs_slot = crate::font_system::shared_font_system()?;
    let swash_slot = crate::font_system::shared_swash_cache()?;
    let mut fs = hold(fs_slot);
    let mut swash = hold(swash_slot);
    let size = painted_font_size(text.font_size);
    // (How far a glyph reaches out of its own width and line: accents on
    // accents, swashes. Generous.)
    let reach = 4.0 * size;
    for (physical, width) in shape_to_physicals(&mut fs, text) {
        let area = Rect {
            x: physical.x as f32 - reach,
            y: physical.y as f32 - reach,
            width: width + 2.0 * reach,
            height: 2.0 * reach,
        };
        if !in_sight(area) {
            continue;
        }
        let large;
        let image = if size > MAX_KEPT_GLYPH {
            large = swash.get_image_uncached(&mut fs, physical.cache_key);
            large.as_ref()
        } else {
            bound_glyphs(&mut swash);
            swash.get_image(&mut fs, physical.cache_key).as_ref()
        };
        if let Some(image) = image
            && image.placement.width != 0
            && image.placement.height != 0
        {
            draw(&physical, image);
        }
    }
    Some(())
}

// ----- shape cache (compat round 7 4a) ------------------------------------
//
// Painting reshaped every text command from scratch, every raster: a
// scroll's uncovered band of enwiki (≈300 commands, most of them lines and
// paragraphs reaching into the band) cost ≈8 ms, nearly all of it
// cosmic-text shaping the same runs again. The laid-out glyphs depend only
// on the run (`MeasureKey` — fonts, text, size, wrap width, family, weight), not
// on where it is drawn: the position is applied per draw
// (`LayoutGlyph::physical`, which also picks the subpixel bin), and the CSS
// line height moves rows after shaping. Bounded like the measure cache
// (cleared when full).

/// A shaped run: each kept glyph with its row and the row's baseline in
/// buffer coordinates.
type ShapedRun = std::sync::Arc<Vec<(usize, f32, LayoutGlyph)>>;

const SHAPE_CACHE_MAX: usize = 8_192;

static SHAPE_CACHE: OnceLock<Kept<MeasureKey, ShapedRun>> = OnceLock::new();

fn shape_cache() -> &'static Kept<MeasureKey, ShapedRun> {
    SHAPE_CACHE.get_or_init(|| Texts::slot(1024))
}

/// The glyphs of `text` where it is drawn, each with its width.
fn shape_to_physicals(fs: &mut FontSystem, text: &TextCommand) -> Vec<(PhysicalGlyph, f32)> {
    let key = MeasureKey {
        fonts: fonts_key(),
        text: text.text.clone(),
        font_size_bits: painted_font_size(text.font_size).to_bits(),
        wrap_width_bits: text.wrap_width.map(f32::to_bits),
        family: text.font_family.clone(),
        weight: text.font_weight,
    };
    let cached = shape_cache().lock().ok().and_then(|map| map.get(&key));
    let (run, wants) = cached.unwrap_or_else(|| {
        let (run, wants) = shape_run(fs, text);
        let shaped = (ShapedRun::new(run), wants);
        if let Ok(mut map) = shape_cache().lock() {
            let bytes = text.text.len() + size_of_val(&**shaped.0);
            map.insert(key, shaped.clone(), bytes, SHAPE_CACHE_MAX);
        }
        shaped
    });
    wants.say();
    let size = painted_font_size(text.font_size);
    // Rows are shaped 1.2 × size apart and moved to the CSS line height:
    // the first row keeps its baseline (`text.y` already holds the
    // half-leading), each later one moves by the difference (3a, N1).
    let row_shift = text
        .line_height
        .filter(|h| h.is_finite())
        .map_or(0.0, |h| h - size * GLYPH_ROW);
    run.iter()
        .map(|(row, line_y, glyph)| {
            // `line_y` is the baseline of the glyph's line in buffer-local
            // coordinates. Offsetting by `(text.x, text.y + line_y)` maps
            // the run to absolute screen coordinates with the baseline
            // aligned where `draw_text_bitmap` would have placed it.
            let baseline = text.y + line_y + *row as f32 * row_shift;
            (glyph.physical((text.x, baseline), 1.0), glyph.w)
        })
        .collect()
}

/// Shape `text`'s run (position-free): the glyphs to paint, each with its
/// row and the row's baseline.
fn shape_run(fs: &mut FontSystem, text: &TextCommand) -> (Vec<(usize, f32, LayoutGlyph)>, Wants) {
    let size = painted_font_size(text.font_size);
    let metrics = Metrics::new(size, size * GLYPH_ROW);
    let mut buffer = Buffer::new(fs, metrics);
    let shaped = one_paragraph(&text.text);
    let runs = font_names::runs(fs, text.font_family.as_deref(), text.font_weight, &shaped);
    // `wrap_width` mirrors the layout-time wrap decision so the rendered
    // glyphs land on the same lines layout reserved space for. `None` means
    // the caller wants the whole string as one unwrapped line (chrome,
    // single-line input values).
    let mut out = Vec::new();
    let mut row = 0;
    let width = text.wrap_width;
    shape_rows(fs, &mut buffer, &runs, &shaped, width, |of| {
        for glyph in of.glyphs {
            let first = text.text.get(of.line + glyph.start..);
            let first = first.and_then(|text| text.chars().next());
            if first.is_some_and(|ch| skips_missing_glyph(glyph.glyph_id, ch)) {
                continue;
            }
            out.push((row, of.baseline, glyph.clone()));
        }
        row += 1;
    });
    (out, runs.wants())
}

fn blit_swash_mask(
    pixmap: &mut Pixmap,
    image: &cosmic_text::SwashImage,
    physical: &PhysicalGlyph,
    color: Color,
    scissor: Scissor,
) {
    let img_w = image.placement.width as usize;
    let img_h = image.placement.height as usize;
    // `placement.left` is the bearing from the glyph origin to the image's
    // left edge; `placement.top` is bearing UP from the baseline to the
    // image's top edge (so we subtract to get screen y).
    let dx0 = physical.x + image.placement.left;
    let dy0 = physical.y - image.placement.top;

    let stride = pixmap.width() as usize;
    let data = pixmap.data_mut();
    for row in 0..img_h {
        for col in 0..img_w {
            let alpha = image.data[row * img_w + col];
            if alpha == 0 {
                continue;
            }
            let px = dx0 + col as i32;
            let py = dy0 + row as i32;
            if px < scissor.x0 || py < scissor.y0 || px >= scissor.x1 || py >= scissor.y1 {
                continue;
            }
            // Compose glyph coverage with text color's alpha so opacity (or
            // any pre-multiplied alpha on the color) attenuates the visible
            // glyph, not just AA edges.
            let coverage = (alpha as u32 * color.a as u32) / 255;
            if coverage == 0 {
                continue;
            }
            let blended = Color {
                r: color.r,
                g: color.g,
                b: color.b,
                a: coverage as u8,
            };
            blend_pixel_bytes(data, (py as usize * stride + px as usize) * 4, blended);
        }
    }
}

/// The pixels of a swash colour glyph (`SwashContent::Color`), row by row.
/// They are RGBA. A picture's (`sbix`, `CBDT`) are as its PNG has them; one
/// drawn from layers (`COLR`) comes with the alpha multiplied in, which is
/// undone here.
pub(crate) fn color_glyph_pixels(image: &cosmic_text::SwashImage) -> impl Iterator<Item = Color> {
    // cosmic-text doesn't export the type of `source` to match on.
    let layers = format!("{:?}", image.source).starts_with("ColorOutline");
    image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(move |&[r, g, b, a]| {
            let plain = |c: u8| match a {
                1..=254 if layers => (u32::from(c) * 255 / u32::from(a)).min(255) as u8,
                _ => c,
            };
            Color {
                r: plain(r),
                g: plain(g),
                b: plain(b),
                a,
            }
        })
}

// Paint a swash color glyph (e.g. emoji from CBDT/sbix/COLR-CPAL tables).
// The TextCommand's `color` is intentionally ignored: a colored glyph carries
// its own pixel colors, and tinting it would drain the chroma that makes the
// emoji recognisable.
fn blit_swash_color(
    pixmap: &mut Pixmap,
    image: &cosmic_text::SwashImage,
    physical: &PhysicalGlyph,
    scissor: Scissor,
) {
    let img_w = image.placement.width as i32;
    if img_w == 0 {
        return;
    }
    let dx0 = physical.x + image.placement.left;
    let dy0 = physical.y - image.placement.top;

    let stride = pixmap.width() as usize;
    let data = pixmap.data_mut();
    for (i, pixel) in (0..).zip(color_glyph_pixels(image)) {
        let px = dx0 + i % img_w;
        let py = dy0 + i / img_w;
        let shown = px >= scissor.x0 && py >= scissor.y0 && px < scissor.x1 && py < scissor.y1;
        if pixel.a > 0 && shown {
            blend_pixel_bytes(data, (py as usize * stride + px as usize) * 4, pixel);
        }
    }
}

/// A private-use character no font has (glyph 0, `.notdef`) is left
/// blank — its advance stays — rather than drawn as a placeholder box
/// (compat round 5 4a): icon fonts put their glyphs there, and a page's
/// icon without its font shows as nothing in practice. Other missing
/// characters still draw `.notdef`.
pub(crate) fn skips_missing_glyph(glyph_id: u16, ch: char) -> bool {
    glyph_id == 0 && is_private_use(ch)
}

pub(crate) fn is_private_use(ch: char) -> bool {
    matches!(ch as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

fn draw_text_bitmap(pixmap: &mut Pixmap, text: &TextCommand, transform: Affine, scissor: Scissor) {
    let mut cursor_x = text.x;
    // The bitmap glyphs are drawn down from the top of the em box.
    let y = text.y + em_box_inset(text.font_size);

    for ch in text.text.chars() {
        // The bitmap font has no private-use glyphs (see
        // `skips_missing_glyph`): advance, draw nothing.
        if is_private_use(ch) {
            let scale = (text.font_size / 8.0).max(1.0).round();
            cursor_x += 6.0 * scale;
            continue;
        }
        draw_bitmap_char(pixmap, ch, (cursor_x, y), text, transform, scissor);
        let scale = (text.font_size / 8.0).max(1.0).round();
        cursor_x += if ch == ' ' { 4.0 * scale } else { 6.0 * scale };
    }
}

fn draw_bitmap_char(
    pixmap: &mut Pixmap,
    ch: char,
    (x, y): (f32, f32),
    text: &TextCommand,
    transform: Affine,
    scissor: Scissor,
) {
    // f32 throughout: a far-off position (`text-shadow: 1e30px …`)
    // saturates `as i32` and then overflowed the additions below. The rect
    // fill clips to the canvas anyway.
    let scale = (text.font_size / 8.0).max(1.0).round();
    let cursor_x = x.round();
    let baseline_y = y.round();

    if ch == ' ' {
        return;
    }

    let glyph = glyph_pattern(ch);
    for (row_index, row) in glyph.iter().enumerate() {
        for (column_index, pixel) in row.chars().enumerate() {
            if pixel == ' ' {
                continue;
            }
            let px = cursor_x + column_index as f32 * scale;
            let py = baseline_y + row_index as f32 * scale;
            fill_solid_rect(
                pixmap,
                text.color,
                Rect {
                    x: px,
                    y: py,
                    width: scale,
                    height: scale,
                },
                transform,
                scissor,
            );
        }
    }
}

pub(crate) fn glyph_pattern(ch: char) -> [&'static str; 7] {
    match ch.to_ascii_lowercase() {
        '0' => [
            " ### ", "#   #", "#  ##", "# # #", "##  #", "#   #", " ### ",
        ],
        '1' => [
            "  #  ", " ##  ", "# #  ", "  #  ", "  #  ", "  #  ", "#####",
        ],
        '2' => [
            " ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####",
        ],
        '3' => [
            " ### ", "#   #", "    #", " ### ", "    #", "#   #", " ### ",
        ],
        '4' => [
            "   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # ",
        ],
        '5' => [
            "#####", "#    ", "#    ", "#### ", "    #", "#   #", " ### ",
        ],
        '6' => [
            " ### ", "#   #", "#    ", "#### ", "#   #", "#   #", " ### ",
        ],
        '7' => [
            "#####", "    #", "   # ", "  #  ", " #   ", " #   ", " #   ",
        ],
        '8' => [
            " ### ", "#   #", "#   #", " ### ", "#   #", "#   #", " ### ",
        ],
        '9' => [
            " ### ", "#   #", "#   #", " ####", "    #", "#   #", " ### ",
        ],
        'a' => [
            " ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #",
        ],
        'b' => [
            "#### ", "#   #", "#   #", "#### ", "#   #", "#   #", "#### ",
        ],
        'c' => [
            " ####", "#    ", "#    ", "#    ", "#    ", "#    ", " ####",
        ],
        'd' => [
            "#### ", "#   #", "#   #", "#   #", "#   #", "#   #", "#### ",
        ],
        'e' => [
            "#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#####",
        ],
        'f' => [
            "#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#    ",
        ],
        'g' => [
            " ####", "#    ", "#    ", "#  ##", "#   #", "#   #", " ####",
        ],
        'h' => [
            "#   #", "#   #", "#   #", "#####", "#   #", "#   #", "#   #",
        ],
        'i' => [
            "#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "#####",
        ],
        'j' => [
            "#####", "   # ", "   # ", "   # ", "   # ", "#  # ", " ##  ",
        ],
        'k' => [
            "#   #", "#  # ", "# #  ", "##   ", "# #  ", "#  # ", "#   #",
        ],
        'l' => [
            "#    ", "#    ", "#    ", "#    ", "#    ", "#    ", "#####",
        ],
        'm' => [
            "#   #", "## ##", "# # #", "#   #", "#   #", "#   #", "#   #",
        ],
        'n' => [
            "#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #",
        ],
        'o' => [
            " ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### ",
        ],
        'p' => [
            "#### ", "#   #", "#   #", "#### ", "#    ", "#    ", "#    ",
        ],
        'q' => [
            " ### ", "#   #", "#   #", "#   #", "# # #", "#  # ", " ## #",
        ],
        'r' => [
            "#### ", "#   #", "#   #", "#### ", "# #  ", "#  # ", "#   #",
        ],
        's' => [
            " ####", "#    ", "#    ", " ### ", "    #", "    #", "#### ",
        ],
        't' => [
            "#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ",
        ],
        'u' => [
            "#   #", "#   #", "#   #", "#   #", "#   #", "#   #", " ### ",
        ],
        'v' => [
            "#   #", "#   #", "#   #", "#   #", "#   #", " # # ", "  #  ",
        ],
        'w' => [
            "#   #", "#   #", "#   #", "# # #", "# # #", "## ##", "#   #",
        ],
        'x' => [
            "#   #", "#   #", " # # ", "  #  ", " # # ", "#   #", "#   #",
        ],
        'y' => [
            "#   #", "#   #", " # # ", "  #  ", "  #  ", "  #  ", "  #  ",
        ],
        'z' => [
            "#####", "    #", "   # ", "  #  ", " #   ", "#    ", "#####",
        ],
        '.' => [
            "     ", "     ", "     ", "     ", "     ", " ### ", " ### ",
        ],
        ':' => [
            "     ", " ### ", " ### ", "     ", " ### ", " ### ", "     ",
        ],
        '!' => [
            " ### ", " ### ", " ### ", " ### ", " ### ", "     ", " ### ",
        ],
        '?' => [
            " ### ", "#   #", "    #", "   # ", "  #  ", "     ", "  #  ",
        ],
        '-' => [
            "     ", "     ", "     ", "#####", "     ", "     ", "     ",
        ],
        '<' => [
            "   # ", "  #  ", " #   ", "#    ", " #   ", "  #  ", "   # ",
        ],
        '>' => [
            " #   ", "  #  ", "   # ", "    #", "   # ", "  #  ", " #   ",
        ],
        '/' => [
            "    #", "   # ", "   # ", "  #  ", " #   ", " #   ", "#    ",
        ],
        _ => [
            "#####", "#   #", "   # ", "  #  ", "  #  ", "     ", "  #  ",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_of_texts_is_bounded_by_bytes_too() {
        let slot = Texts::slot(0);
        let mut texts = slot.lock().unwrap();
        let most = 1000;
        for n in 0..100_u32 {
            texts.insert(n, (n, Wants::default()), KEPT_BYTES / 10, most);
            assert!(texts.bytes <= KEPT_BYTES);
        }
        assert!(texts.map.len() <= 10 && texts.get(&99).is_some());
        // One that is too large alone is there until the next one.
        texts.insert(100, (100, Wants::default()), 2 * KEPT_BYTES, most);
        assert!(texts.map.len() == 1 && texts.get(&100).is_some());
        for n in 0..5000 {
            texts.insert(n, (n, Wants::default()), 1, most);
        }
        assert!(texts.map.len() <= most && texts.get(&4999).is_some());
    }
}
