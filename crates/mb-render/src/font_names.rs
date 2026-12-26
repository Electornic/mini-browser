// Which of the installed fonts a `font-family` list and a `font-weight` lead
// to (docs/font-family.md step 4). cosmic-text takes one family, by its exact
// name, and only at a weight the family has: with another it falls back to
// any font of that weight. So the choice is made here, as CSS makes it, and
// cosmic-text gets a name and a weight that are there.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::{
    Attrs, AttrsList, BorrowedWithFontSystem, Buffer, BufferLine, Fallback, FamilyOwned,
    FontSystem, LayoutGlyph, PlatformFallback, ShapeGlyph, ShapeLine, ShapeWord, Shaping,
    fontdb::{FaceInfo, ID, Stretch, Style, Weight},
};
use mb_style::css::{FontFaceStyle, properties::GENERIC_FAMILIES};
use swash::text::{ClusterBreak, Codepoint, JoiningType};

use crate::font_chars::{Chars, in_ranges, machine_chars};
use crate::font_system::{FontFile, PageFont, family_with_bold, fonts_key, hold, machine_names};
use crate::render::raster::text::is_private_use;

/// A `font-family` list as text carries it (`TextCommand::font_family`): the
/// names in order, in lower case, one a line.
pub(crate) fn family_list<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    let names: Vec<String> = names.into_iter().map(|name| name.to_lowercase()).collect();
    names.join("\n")
}

/// What cosmic-text is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Font {
    family: FamilyOwned,
    weight: u16,
}

impl Font {
    pub(crate) fn attrs(&self) -> Attrs<'_> {
        Attrs::new()
            .family(self.family.as_family())
            .weight(Weight(self.weight))
    }
}

/// The names of the installed page's fonts, and the answers so far. Changes
/// with the FontSystem, while that is held.
static INSTALLED: LazyLock<Mutex<Names>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Names {
    /// By name in lower case, in the order of the rules.
    page: HashMap<String, Vec<PageFace>>,
    /// The fonts for each list and weight, the best first. The last one is
    /// there and takes any character.
    found: HashMap<(String, u16), Arc<[Choice]>>,
    /// The characters of the page's fonts.
    chars: HashMap<ID, Option<Arc<Chars>>>,
}

/// The `unicode-range` of a rule, in order. Empty: any character.
type Range = Arc<[(u32, u32)]>;

/// One of the fonts a list leads to, and which characters it is for.
#[derive(Debug, Clone)]
struct Choice {
    font: ChoiceFont,
    range: Range,
}

#[derive(Debug, Clone)]
enum ChoiceFont {
    /// With what the file has.
    There(Font, Arc<Chars>),
    /// This one takes what no other had, and cosmic-text looks further for the
    /// characters it lacks. What it has is for icons ([`font_for`]).
    Last(Font, Option<Arc<Chars>>),
    /// [`FontFile::Unasked`].
    Unasked(Arc<str>),
}

impl Choice {
    /// `chars`: `None` for a file whose characters can't be read. It is asked
    /// for any.
    fn new(font: Font, chars: Option<Arc<Chars>>) -> Self {
        let font = match chars {
            Some(chars) => ChoiceFont::There(font, chars),
            None => ChoiceFont::Last(font, None),
        };
        let range = Range::default();
        Choice { font, range }
    }

    /// `None`: nobody has asked for it.
    fn font(&self) -> Option<&Font> {
        match &self.font {
            ChoiceFont::There(font, _) | ChoiceFont::Last(font, _) => Some(font),
            ChoiceFont::Unasked(_) => None,
        }
    }

    fn is_for(&self, ch: char) -> bool {
        self.range.is_empty() || in_ranges(&self.range, ch)
    }
}

/// The addresses of the [`FontFile::Unasked`] fonts that a page's text had a
/// character for.
pub type WantedFonts = Arc<Mutex<HashSet<Arc<str>>>>;

/// The one of the page whose text is measured now.
static WANTED: LazyLock<Mutex<WantedFonts>> = LazyLock::new(Mutex::default);

/// Addresses of [`FontFile::Unasked`] fonts that some text has a character for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Wants(Option<Arc<[Arc<str>]>>);

impl Wants {
    /// Put them on the list of the page whose text is measured now.
    pub(crate) fn say(&self) {
        if let Some(wants) = &self.0 {
            let list = hold(&WANTED).clone();
            hold(&list).extend(wants.iter().cloned());
        }
    }

    pub(crate) fn and(self, more: Wants) -> Wants {
        match (self.0, more.0) {
            (Some(a), Some(b)) => {
                let new = b.iter().filter(|url| !a.contains(url));
                Wants(Some(a.iter().chain(new).cloned().collect()))
            }
            (a, b) => Wants(a.or(b)),
        }
    }
}

/// Put what the text needs from now on into `list`.
pub fn want_fonts_into(list: &WantedFonts) {
    *hold(&WANTED) = list.clone();
}

/// Far more than a page has; a script can make up names without end.
const MAX_FOUND: usize = 1024;

struct PageFace {
    file: PageFile,
    weight: (u16, u16),
    upright: bool,
    range: Range,
}

enum PageFile {
    /// In the database, by this name.
    There {
        id: ID,
        label: String,
        /// The machine's family that has its bold ([`family_with_bold`]).
        bold: Option<String>,
    },
    Unasked(Arc<str>),
}

/// `fonts`: the page's, in the order of the rules, with the id and the name
/// that each has in the FontSystem.
pub(crate) fn install<'a>(fonts: impl Iterator<Item = (&'a PageFont, Option<ID>, String)>) {
    let mut page: HashMap<String, Vec<PageFace>> = HashMap::new();
    for (font, id, label) in fonts {
        let file = match (id, &font.file) {
            (_, FontFile::Unasked(url)) => PageFile::Unasked(url.clone()),
            (Some(id), _) => PageFile::There {
                id,
                label,
                bold: family_with_bold(font),
            },
            // No font.
            (None, _) => continue,
        };
        let face = PageFace {
            file,
            weight: font.face.weight,
            upright: font.face.style == FontFaceStyle::Normal,
            range: font.face.range.as_slice().into(),
        };
        let name = font.face.family.to_lowercase();
        page.entry(name).or_default().push(face);
    }
    *hold(&INSTALLED) = Names {
        page,
        ..Names::default()
    };
}

/// Which font each part of a text is in.
pub(crate) struct Runs {
    /// Where each starts; never empty.
    starts: Vec<(usize, Font)>,
    wanted: Vec<Arc<str>>,
    /// Where a line had more of them than [`MAX_LINE_RUNS`]: from here to its
    /// end it is in one font.
    pub(crate) cut: Option<usize>,
}

impl Runs {
    /// The fonts the text could use that nobody has asked for. What is kept of
    /// this text keeps them too, and says them again each time it is used.
    pub(crate) fn wants(&self) -> Wants {
        Wants((!self.wanted.is_empty()).then(|| self.wanted.as_slice().into()))
    }

    /// Whether the character at `at` of the `text` these are of would be in
    /// another font if the text began there: one that is joined to the letter
    /// before it is in the font of that one.
    pub(crate) fn begins_anew(
        &self,
        fonts: &FontSystem,
        list: Option<&str>,
        weight: u16,
        text: &str,
        at: usize,
    ) -> bool {
        let rest = &text[at..];
        let Some(ch) = rest.chars().next() else {
            return false;
        };
        if ch.joining_type() == JoiningType::U {
            return false;
        }
        let after = self.starts.partition_point(|(start, _)| *start <= at);
        let own = runs(fonts, list, weight, &rest[..ch.len_utf8()]);
        own.starts[0].1 != self.starts[after - 1].1
    }

    /// These for the text with `len` bytes more at each of `places`, which are in
    /// order: they are in the font of what is before them.
    pub(crate) fn with_more_at(&self, places: &[usize], len: usize) -> Runs {
        let mut added = 0;
        let mut starts = self.starts.clone();
        for (start, _) in &mut starts {
            added += places[added..].partition_point(|place| place <= start);
            *start += added * len;
        }
        Runs {
            starts,
            wanted: Vec::new(),
            cut: None,
        }
    }

    /// Lay out the `text` these are of in `buffer`, and look at its rows.
    pub(crate) fn rows(
        &self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        text: &str,
        row: impl FnMut(Row<'_>),
    ) {
        self.set_text(&mut buffer.borrow_with(fonts), text);
        rows(fonts, buffer, row);
    }

    /// [`rows`](Self::rows) in the shared FontSystem. A text is shaped once for
    /// all the widths that are asked in turn: the whole of it, its longest
    /// word, the rows in its box.
    pub(crate) fn rows_of_shared(
        &self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        text: &str,
        row: impl FnMut(Row<'_>),
    ) {
        let key = fonts_key();
        let size = buffer.metrics().font_size.to_bits();
        let is_it = |kept: &Shaped| {
            (kept.key, kept.size) == (key, size) && kept.text == text && kept.starts == self.starts
        };
        let (wrap, (width, height)) = (buffer.wrap(), buffer.size());
        let kept = SHAPED.with_borrow_mut(|shaped| {
            let at = shaped.iter().position(is_it)?;
            shaped.remove(at)
        });
        let mut shaped = match kept {
            Some(mut kept) => {
                kept.buffer.set_wrap(wrap);
                kept.buffer.set_size(width, height);
                kept
            }
            None => {
                let mut none = Buffer::new_empty(buffer.metrics());
                none.set_wrap(wrap);
                none.set_size(width, height);
                let mut buffer = std::mem::replace(buffer, none);
                self.set_text(&mut buffer.borrow_with(fonts), text);
                Shaped {
                    key,
                    size,
                    text: text.to_string(),
                    starts: self.starts.clone(),
                    buffer,
                }
            }
        };
        rows(fonts, &mut shaped.buffer, row);
        if text.len() <= MAX_SHAPED_TEXT {
            SHAPED.with_borrow_mut(|kept| {
                kept.truncate(MAX_SHAPED - 1);
                kept.push_front(shaped);
            });
        }
    }

    fn set_text(&self, buffer: &mut BorrowedWithFontSystem<'_, Buffer>, text: &str) {
        let first = self.starts[0].1.attrs();
        buffer.set_text(text, &first, Shaping::Advanced, None);
        if self.starts.len() == 1 {
            return;
        }
        // (`set_rich_text` has other lines: it ends them at U+2029 too, and
        // drops an empty last one.)
        let ends = self.starts.iter().skip(1).map(|(start, _)| *start);
        let mut fonts = self.starts.iter().zip(ends.chain([text.len()])).peekable();
        let mut start = 0;
        for line in &mut buffer.lines {
            let end = start + line.text().len();
            let mut attrs = AttrsList::new(&first);
            while let Some(((from, font), to)) = fonts.peek() {
                attrs.add_span(
                    from.max(&start) - start..end.min(*to).max(start) - start,
                    &font.attrs(),
                );
                // It may go on in the next line.
                if *to > end {
                    break;
                }
                fonts.next();
            }
            line.set_attrs_list(attrs);
            start = end + line.ending().as_str().len();
        }
    }
}

/// A text that [`Runs::rows_of_shared`] shaped, in the fonts `starts` at the
/// `size`, when the page's were `key`.
struct Shaped {
    key: u64,
    size: u32,
    text: String,
    starts: Vec<(usize, Font)>,
    buffer: Buffer,
}

/// How many of them are kept, the last first, and how long they may be.
const MAX_SHAPED: usize = 32;
const MAX_SHAPED_TEXT: usize = 4096;

thread_local! {
    static SHAPED: std::cell::RefCell<std::collections::VecDeque<Shaped>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// One row of a text that is laid out.
pub(crate) struct Row<'r> {
    pub(crate) glyphs: &'r [LayoutGlyph],
    /// Where in the text the line starts that the row is of. The glyphs have
    /// their places in that line.
    pub(crate) line: usize,
    pub(crate) width: f32,
    pub(crate) baseline: f32,
}

/// The most font changes in one line. For each word cosmic-text goes through
/// all of its line's; the rest of such a line is in the last font, and in what
/// cosmic-text finds ([`Runs::cut`]).
const MAX_LINE_RUNS: usize = 4096;

/// The fonts of `text`: `list` ([`family_list`]) at `weight`, each character in
/// the first font of the list that has it.
pub(crate) fn runs(fonts: &FontSystem, list: Option<&str>, weight: u16, text: &str) -> Runs {
    in_choices(&choices(fonts, list, weight), text)
}

fn in_choices(choices: &[Choice], text: &str) -> Runs {
    let first = choices.iter().find_map(Choice::font);
    let first = first.expect("the last one is there");
    if choices.len() == 1 {
        return Runs {
            starts: vec![(0, first.clone())],
            wanted: Vec::new(),
            cut: None,
        };
    }
    let mut starts: Vec<(usize, &Font)> = Vec::new();
    let mut wanted = Vec::new();
    let mut line_start = 0;
    let mut cut = None;
    let mut last = JoiningType::U;
    for (at, ch) in text.char_indices() {
        if ch == '\n' || ch == '\r' {
            line_start = starts.len();
        }
        // One before the first letter gives it its joined form.
        let leads = (ch == ZWJ && last == JoiningType::U)
            .then(|| first_joined(&text[at..]))
            .flatten();
        let is_joined = joined(ch, &mut last);
        let within = !begins_cluster(text, at, ch);
        if leads.is_some() {
            last = JoiningType::D;
        }
        if (joins(ch) && (leads.is_none() || within)) && !starts.is_empty() {
            continue;
        }
        if starts.len() - line_start >= MAX_LINE_RUNS {
            cut = cut.or(Some(at));
            continue;
        }
        let font = if let Some(letter) = leads {
            font_for(letter, None, choices, &mut wanted)
        } else if joins(ch) {
            None
        } else {
            // Tab stops are so many spaces apart.
            let ch = if ch == '\t' { ' ' } else { ch };
            font_for(ch, syllable(&text[at..]), choices, &mut wanted)
        };
        // Letters in two fonts would not be joined. What the font of the first
        // one hasn't cosmic-text finds, and joins it: in a font that was asked
        // for here, if it is in no other.
        if (is_joined || within) && !starts.is_empty() {
            continue;
        }
        let font = font.unwrap_or(first);
        if starts.last().is_none_or(|(_, last)| *last != font) {
            starts.push((at, font));
        }
    }
    if starts.is_empty() {
        starts.push((0, first));
    }
    let starts = starts.into_iter().map(|(at, font)| (at, font.clone()));
    Runs {
        starts: starts.collect(),
        wanted: wanted.into_iter().cloned().collect(),
        cut,
    }
}

/// The first of `choices` that has `ch`, or the syllable it begins. The first
/// font before it that may have it goes to `wanted`: the ones after that one
/// are needed only if it hasn't. `None` for an icon that no font has: the first
/// font is asked, and what cosmic-text finds nowhere is blank.
fn font_for<'a>(
    ch: char,
    whole: Option<char>,
    choices: &'a [Choice],
    wanted: &mut Vec<&'a Arc<str>>,
) -> Option<&'a Font> {
    let mut waits = false;
    let either = |has: &dyn Fn(char) -> bool| has(ch) || whole.is_some_and(has);
    for choice in choices
        .iter()
        .filter(|choice| either(&|ch| choice.is_for(ch)))
    {
        match &choice.font {
            ChoiceFont::There(font, chars) if either(&|ch| chars.makes(ch)) => {
                return Some(font);
            }
            ChoiceFont::There(..) => {}
            ChoiceFont::Last(font, chars) => {
                let has = chars.as_ref().is_some_and(|chars| chars.has(ch));
                return (has || !is_private_use(ch)).then_some(font);
            }
            ChoiceFont::Unasked(url) => {
                if !waits && !wanted.contains(&url) {
                    wanted.push(url);
                }
                waits = true;
            }
        }
    }
    None
}

/// The Hangul syllable that `text` begins with in letters (`한` as `ㅎㅏㄴ`,
/// how a Mac writes file names). A font has it whole.
fn syllable(text: &str) -> Option<char> {
    let mut chars = text.chars().map(u32::from);
    let mut letter = |first: u32, count: u32| {
        let at = chars.next()?.checked_sub(first)?;
        (at < count).then_some(at)
    };
    let (lead, vowel) = (letter(0x1100, 19)?, letter(0x1161, 21)?);
    let tail = letter(0x11a7, 28).unwrap_or(0);
    char::from_u32(0xac00 + (lead * 21 + vowel) * 28 + tail)
}

/// cosmic-text puts the parts of a word that are in different fonts from left
/// to right, in a word that runs right to left too. There they are put in
/// order before it looks where the rows end.
fn rows(fonts: &mut FontSystem, buffer: &mut Buffer, mut row: impl FnMut(Row<'_>)) {
    buffer.shape_until_scroll(fonts, true);
    let mut moved = Vec::new();
    for (at, line) in buffer.lines.iter().enumerate() {
        if let Some(mut shape) = line.shape_opt().and_then(in_order) {
            set_tabs(fonts, line, &mut shape, buffer.tab_width());
            let (width, _) = buffer.size();
            let (size, wrap) = (buffer.metrics().font_size, buffer.wrap());
            let rows = shape.layout(size, width, wrap, None, None, buffer.hinting());
            moved.push((at, rows));
        }
    }
    let mut next = 0;
    let lines = buffer.lines.iter().map(|line| {
        let start = next;
        next += line.text().len() + line.ending().as_str().len();
        start
    });
    let lines: Vec<usize> = lines.collect();
    if moved.is_empty() {
        for run in buffer.layout_runs() {
            row(Row {
                glyphs: run.glyphs,
                line: lines[run.line_i],
                width: run.line_w,
                baseline: run.line_y,
            });
        }
        return;
    }
    let mut moved = moved.into_iter().peekable();
    let height = buffer.metrics().line_height;
    let mut top = 0.0;
    for (at, line) in buffer.lines.iter().enumerate() {
        let own = moved.next_if(|(line, _)| *line == at).map(|(_, rows)| rows);
        let rows = own.as_ref().or(line.layout_opt());
        for line in rows.into_iter().flatten() {
            // As `layout_runs` has it.
            let spare = height - line.max_ascent - line.max_descent;
            row(Row {
                glyphs: &line.glyphs,
                line: lines[at],
                width: line.w,
                baseline: top + spare / 2.0 + line.max_ascent,
            });
            top += height;
        }
    }
}

/// `line` with the glyphs of its words that run right to left in their order;
/// `None` when they are.
fn in_order(line: &ShapeLine) -> Option<ShapeLine> {
    // The words of a line that runs right to left have theirs from the right.
    let rtl = line.rtl;
    let follows = |a: &ShapeGlyph, b: &ShapeGlyph| match rtl {
        true => a.start.cmp(&b.start),
        false => b.start.cmp(&a.start),
    };
    let ordered = |word: &ShapeWord| word.glyphs.is_sorted_by(|a, b| follows(a, b).is_le());
    let mut spans = line.spans.iter().filter(|span| span.level.is_rtl());
    if spans.all(|span| span.words.iter().all(ordered)) {
        return None;
    }
    let mut line = line.clone();
    for span in line.spans.iter_mut().filter(|span| span.level.is_rtl()) {
        for word in &mut span.words {
            // (The glyphs of one character stay as they are to each other.)
            word.glyphs.sort_by(follows);
        }
    }
    Some(line)
}

/// Make the tabs of `line`, whose glyphs `shape` has in another order now, end
/// at their stops, as cosmic-text does: every `width` spaces of their font.
fn set_tabs(fonts: &mut FontSystem, line: &BufferLine, shape: &mut ShapeLine, width: u16) {
    let mut spaces: HashMap<(ID, u16), f32> = HashMap::new();
    let mut x = 0.0;
    let words = shape.spans.iter_mut().flat_map(|span| &mut span.words);
    for glyph in words.flat_map(|word| &mut word.glyphs) {
        if line.text().get(glyph.start..glyph.end) == Some("\t") {
            // (The glyph is that of a space, but is no longer as wide.)
            let space = spaces
                .entry((glyph.font_id, glyph.glyph_id))
                .or_insert_with(|| {
                    let attrs = AttrsList::new(&line.attrs_list().get_span(glyph.start));
                    let space = ShapeLine::new(fonts, " ", &attrs, Shaping::Advanced, width);
                    let glyphs = space.spans.iter().flat_map(|span| &span.words);
                    glyphs.flat_map(|w| &w.glyphs).map(|g| g.x_advance).sum()
                });
            let stop = f32::from(width) * *space;
            if stop > 0.0 {
                glyph.x_advance = ((x / stop).floor() + 1.0) * stop - x;
            }
        }
        x += glyph.x_advance;
    }
}

const ZWJ: char = '\u{200d}';

/// The letter that the [`ZWJ`] at the start of `text` joins to, if any.
fn first_joined(text: &str) -> Option<char> {
    // (There may be marks between, but no text has this many.)
    let mut rest = text.chars().take(8);
    let next = rest.find(|ch| *ch != ZWJ && ch.joining_type() != JoiningType::T)?;
    (!matches!(next.joining_type(), JoiningType::U | JoiningType::L)).then_some(next)
}

/// Whether `ch`, at `at`, is not a mark or a joiner of the character before it.
/// Those can't be in two fonts: what cosmic-text puts in one is what a reader
/// takes for one character. (A letter that a [`ZWJ`] joins to it stays too.)
fn begins_cluster(text: &str, at: usize, ch: char) -> bool {
    use ClusterBreak::{CN, CR, EX, LF, SM};
    if !matches!(ch.cluster_break(), EX | SM | ClusterBreak::ZWJ) {
        return true;
    }
    let before = text[..at].chars().next_back();
    // (After a space there is a new word.)
    before.is_none_or(|ch| ch == ' ' || matches!(ch.cluster_break(), CN | CR | LF))
}

/// Whether `ch` is written joined to the letter before it, as in Arabic.
/// `last`: how that one joins; `ch` takes its place.
fn joined(ch: char, last: &mut JoiningType) -> bool {
    use JoiningType::{D, L, T, U};
    // (`D` joins to both sides.)
    let kind = match ch.joining_type() {
        T => return matches!(last, D | L),
        // It joins such letters; in an emoji it has nothing to join.
        D if ch == ZWJ && *last == U => return false,
        kind => kind,
    };
    let before = std::mem::replace(last, kind);
    matches!(before, D | L) && !matches!(kind, U | L)
}

/// Characters that are drawn with the one before them, or not at all: they
/// don't look for a font of their own.
fn joins(ch: char) -> bool {
    matches!(ch as u32,
        0..=0x8 | 0xa..=0x1f | 0x7f..=0x9f | 0xad | 0x300..=0x36f | 0x1160..=0x11ff | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff | 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f
        | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0xfeff
        | 0x1f3fb..=0x1f3ff | 0xe0000..=0xe0fff)
}

fn choices(fonts: &FontSystem, list: Option<&str>, weight: u16) -> Arc<[Choice]> {
    let list = list.unwrap_or_default();
    let mut names = hold(&INSTALLED);
    let key = (list.to_string(), weight);
    if let Some(choices) = names.found.get(&key) {
        return choices.clone();
    }
    let choices: Arc<[Choice]> = find(fonts, &mut names, list, weight).into();
    if names.found.len() >= MAX_FOUND {
        names.found.clear();
    }
    names.found.insert(key, choices.clone());
    choices
}

/// The browser's own text (`palette::MONO`, or no name) comes here too, so no
/// name of a page may stand in for a generic one or for none: with a font of
/// its own there, a page could write another address in the address bar. A
/// page's `@font-face` for `"monospace"`, quotes and all, is not found.
fn find(fonts: &FontSystem, names: &mut Names, list: &str, weight: u16) -> Vec<Choice> {
    let machine = |names: &[&'static str]| {
        let mut names = names.iter();
        let name = names.find(|name| machine_names().contains_key(**name));
        name.map(|name| machine_font(fonts, name, weight))
    };
    let default = || default_font(fonts, weight);
    // cosmic-text looks for a monospace font among the page's fonts too.
    let monospace = || {
        machine(MONOSPACE).unwrap_or_else(|| {
            let family = FamilyOwned::Monospace;
            (Font { family, weight }, None)
        })
    };
    let mut choices = Vec::new();
    let mut last = None;
    let mut list_left = list.split('\n').filter(|name| !name.is_empty()).peekable();
    while let Some(name) = list_left.next() {
        let generic = match name {
            "monospace" => monospace(),
            "serif" => machine(SERIF).unwrap_or_else(default),
            _ if GENERIC_FAMILIES.contains(&name) => default(),
            // A page's own name comes before the machine's.
            _ if names.page.contains_key(name) => {
                let faces = &names.page[name];
                choices.extend(page_fonts(fonts, faces, &mut names.chars, weight));
                continue;
            }
            _ if machine_names().contains_key(name) => {
                choices.push(machine_choice(fonts, machine_font(fonts, name, weight)));
                continue;
            }
            // Two more names of `system-ui`, on a Mac only.
            "-apple-system" | "blinkmacsystemfont" if cfg!(target_os = "macos") => default(),
            _ => continue,
        };
        // The names after it are for what it lacks, and the first one takes
        // what none has.
        let first = last.is_none();
        last.get_or_insert_with(|| generic.clone());
        if generic.1.is_some() && (!first || list_left.peek().is_some()) {
            choices.push(machine_choice(fonts, generic));
        }
    }
    let last = last.unwrap_or_else(|| {
        // None of them says. Code still lines up.
        let mono = |name: &str| {
            name.contains("mono")
                || name.contains("courier")
                || matches!(name, "menlo" | "consolas" | "monaco")
        };
        if list.split('\n').any(mono) {
            monospace()
        } else {
            default()
        }
    });
    let (last, face) = last;
    // Alone, it is asked for anything (`runs`).
    let face = face.filter(|_| !choices.is_empty());
    let chars = face.and_then(|id| machine_chars(fonts.db(), id));
    choices.push(Choice {
        font: ChoiceFont::Last(last, chars),
        range: Range::default(),
    });
    choices
}

/// `serif`: the first the machine has (Chrome's on a Mac is Times).
const SERIF: &[&str] = &["times", "dejavu serif", "liberation serif", "freeserif"];

/// `monospace`: the same (Chrome's on a Mac is Menlo).
const MONOSPACE: &[&str] = &[
    "menlo",
    "noto sans mono",
    "dejavu sans mono",
    "liberation mono",
    "freemono",
];

/// The weights a page's font of one weight (not a variable one) is in the
/// database at besides its own (`font_system`). cosmic-text looks for the characters it lacks at the
/// weight it was asked for, and few fonts have a 300 or a 900: digits came out
/// of the emoji font.
pub(crate) const PAGE_WEIGHTS: [u16; 2] = [400, 700];

/// From here on text is bold, and a lighter font is made bold for it (CSS
/// Fonts 4 §2.5).
pub(crate) const BOLD: u16 = 600;

/// The page's faces for `weight`, the best first. Of the rules that are as
/// good the later one counts, for the characters it is for.
fn page_fonts(
    fonts: &FontSystem,
    faces: &[PageFace],
    chars: &mut HashMap<ID, Option<Arc<Chars>>>,
    weight: u16,
) -> Vec<Choice> {
    // Text is never asked for in italics here (`font-style` isn't shaped).
    let far = |face: &PageFace| (!face.upright, distance(weight, face.weight));
    let nearest = faces.iter().map(far).min();
    let best = faces.iter().rev().filter(|face| Some(far(face)) == nearest);
    best.map(|face| {
        let choice = match &face.file {
            PageFile::There { id, label, bold } => {
                page_choice(fonts, face, (*id, label, bold.as_deref()), chars, weight)
            }
            PageFile::Unasked(url) => Choice {
                font: ChoiceFont::Unasked(url.clone()),
                range: Range::default(),
            },
        };
        let range = face.range.clone();
        Choice { range, ..choice }
    })
    .collect()
}

fn page_choice(
    fonts: &FontSystem,
    face: &PageFace,
    (id, label, bold): (ID, &str, Option<&str>),
    chars: &mut HashMap<ID, Option<Arc<Chars>>>,
    weight: u16,
) -> Choice {
    // A browser makes a bold of a font that has none. This one doesn't, but
    // the machine may have the real one: `local("Arial")` is the regular.
    if weight >= BOLD
        && face.weight.1 < BOLD
        && let Some(family) = bold
    {
        let bold = machine_choice(fonts, machine_font(fonts, family, weight));
        if bold.font().is_some_and(|font| font.weight >= BOLD) {
            return bold;
        }
    }
    let chars = chars.entry(id).or_insert_with(|| Chars::of(fonts.db(), id));
    let family = FamilyOwned::Name(label.into());
    let weight = page_weight(fonts, id, face.weight, weight);
    Choice::new(Font { family, weight }, chars.clone())
}

/// The weight that the page's font `id` is in the database at, for text of
/// `weight`. `range`: its rule's.
fn page_weight(fonts: &FontSystem, id: ID, range: (u16, u16), weight: u16) -> u16 {
    if let Some((lightest, heaviest)) = fonts.db().with_face_data(id, weight_axis).flatten() {
        return weight.clamp(range.0, range.1).clamp(lightest, heaviest);
    }
    // It looks the same at each.
    let others = default_font(fonts, weight).0.weight;
    let own = fonts.db().face(id).map(|face| face.weight.0);
    let there = PAGE_WEIGHTS.into_iter().chain(own);
    there
        .min_by_key(|own| distance(others, (*own, *own)))
        .unwrap_or(weight)
}

/// The font `name` of the machine at the weight it has that is best for
/// `weight`, and one of its faces.
fn machine_font(fonts: &FontSystem, name: &str, weight: u16) -> (Font, Option<ID>) {
    let (exact, ids) = &machine_names()[name];
    let (face, weight) = nearest_weight(fonts, ids, weight);
    let family = FamilyOwned::Name(exact.as_str().into());
    (Font { family, weight }, face)
}

fn machine_choice(fonts: &FontSystem, (font, face): (Font, Option<ID>)) -> Choice {
    Choice::new(font, face.and_then(|id| machine_chars(fonts.db(), id)))
}

/// cosmic-text's default font. It has no name of its own: "Open Sans", or
/// the first of the fallback fonts that has the character, and only at a
/// weight they have. With one of the faces it leads to.
fn default_font(fonts: &FontSystem, weight: u16) -> (Font, Option<ID>) {
    let first = ["Open Sans"]
        .iter()
        .chain(PlatformFallback.common_fallback())
        .find_map(|name| machine_names().get(&name.to_lowercase()));
    let (face, weight) = first.map_or((None, weight), |(_, ids)| {
        nearest_weight(fonts, ids, weight)
    });
    let family = FamilyOwned::SansSerif;
    (Font { family, weight }, face)
}

fn nearest_weight(fonts: &FontSystem, ids: &[ID], weight: u16) -> (Option<ID>, u16) {
    let faces = || ids.iter().filter_map(|&id| fonts.db().face(id));
    let plain = |face: &FaceInfo| face.style == Style::Normal && face.stretch == Stretch::Normal;
    // A family of condensed or italic faces only is taken as it is.
    let some_plain = faces().any(plain);
    let faces = || faces().filter(|face| plain(face) == some_plain);
    if let Some(face) = faces().find(|face| face.weight.0 == weight) {
        return (Some(face.id), weight);
    }
    faces()
        .filter_map(|face| Some((face.id, weights(fonts, face.id)?)))
        .min_by_key(|(_, range)| distance(weight, *range))
        .map_or((None, weight), |(id, (lightest, heaviest))| {
            (Some(id), weight.clamp(lightest, heaviest))
        })
}

/// The weights a font can be: its own, or the ends of its `wght` axis when it
/// is a variable one. Read from the file, not through `FontSystem::get_font`,
/// which takes 50 ms for a big CJK font.
fn weights(fonts: &FontSystem, id: ID) -> Option<(u16, u16)> {
    let own = fonts.db().face(id)?.weight.0;
    let axis = fonts.db().with_face_data(id, weight_axis).flatten();
    Some(axis.unwrap_or((own, own)))
}

/// The ends of the `wght` axis of the `index`th font in `file` (OpenType
/// `fvar`).
pub(crate) fn weight_axis(file: &[u8], index: u32) -> Option<(u16, u16)> {
    let u32_at = |at: usize| Some(u32::from_be_bytes(*file.get(at..)?.first_chunk()?));
    let u16_at = |at: usize| Some(u16::from_be_bytes(*file.get(at..)?.first_chunk()?) as usize);
    let font = match file.get(..4)? {
        b"ttcf" => u32_at(12 + 4 * index as usize)? as usize,
        _ => 0,
    };
    let fvar = (0..u16_at(font + 4)?)
        .map(|table| font + 12 + 16 * table)
        .find(|&at| file.get(at..at + 4) == Some(b"fvar"))?;
    let fvar = u32_at(fvar + 8)? as usize;
    let (axes, count, size) = (u16_at(fvar + 4)?, u16_at(fvar + 8)?, u16_at(fvar + 10)?);
    let axis = (0..count)
        .map(|axis| fvar + axes + size * axis)
        .find(|&at| file.get(at..at + 4) == Some(b"wght"))?;
    let fixed = |at: usize| Some(u32_at(at)? as i32 as f32 / 65536.0);
    let ends = (
        fixed(axis + 4)?.ceil() as u16,
        fixed(axis + 12)?.floor() as u16,
    );
    (ends.0 <= ends.1).then_some(ends)
}

/// How far `weight` is from a face that is for the weights `lightest` to
/// `heaviest`, less is better (CSS Fonts 4 §5.2): 400 to 500 looks up to 500
/// first, then lighter, then heavier; lighter text looks lighter first and
/// heavier text heavier.
fn distance(weight: u16, (lightest, heaviest): (u16, u16)) -> (u8, u16) {
    let (heavier, by) = if weight < lightest {
        (true, lightest - weight)
    } else {
        (false, weight.saturating_sub(heaviest))
    };
    let later = match weight {
        _ if by == 0 => 0,
        400..=500 if heavier => 1 + 2 * u8::from(lightest > 500),
        400..=500 => 2,
        ..400 => 1 + u8::from(heavier),
        _ => 1 + u8::from(!heavier),
    };
    (later, by)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cosmic_text::fontdb::{Language, Source};

    use super::*;

    fn font(choice: &Choice) -> Font {
        choice.font().unwrap().clone()
    }

    fn first(fonts: &FontSystem, list: &str, weight: u16) -> Font {
        font(&choices(fonts, Some(list), weight)[0])
    }

    #[test]
    fn the_first_name_that_is_there_counts() {
        let fonts = crate::font_system::machine_font_system();
        let family = |list: &str| first(&fonts, list, 400).family;
        let default = FamilyOwned::SansSerif;
        assert_eq!(family(""), default);
        assert_eq!(family("no such font"), default);
        let monospace = family("monospace");
        assert_ne!(monospace, default);
        assert_eq!(family("no such font\nmonospace"), monospace);
        assert_eq!(family("sans-serif\nmonospace"), default);
        // The second one is for what the first lacks, last in the list too.
        for list in ["monospace\nsans-serif", "monospace\nsans-serif\nx"] {
            assert_eq!(choices(&fonts, Some(list), 400).len(), 3, "{list}");
        }
        // An icon is in the last one, when that has it.
        let icon = '\u{f6c5}';
        let choices = choices(&fonts, Some("no such font\nmonospace\nserif"), 400);
        let found = font_for(icon, None, &choices, &mut Vec::new());
        let there = choices.iter().any(|choice| match &choice.font {
            ChoiceFont::There(_, chars) | ChoiceFont::Last(_, Some(chars)) => chars.has(icon),
            _ => false,
        });
        assert_eq!(found.is_some(), there);
        // Chrome knows no such generic name.
        assert_eq!(family("ui-serif\nemoji\nmonospace"), monospace);
        // None is here, but one says what it would look like.
        assert_eq!(family("no such font\nno such mono"), monospace);
        for (name, (exact, _)) in machine_names() {
            let named = FamilyOwned::Name(exact.as_str().into());
            assert_eq!(family(&format!("no such font\n{name}\nmonospace")), named);
        }
    }

    /// A file of one table with two axes: 14 to 32 (opsz), 300 to 800.
    fn variable_file() -> Vec<u8> {
        let fixed = |value: i32| (value << 16).to_be_bytes();
        let mut file = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        file.extend(*b"fvar");
        file.extend([0_u32, 28, 56].iter().flat_map(|n| n.to_be_bytes()));
        let header: [u16; 8] = [1, 0, 16, 2, 2, 20, 0, 0];
        file.extend(header.iter().flat_map(|n| n.to_be_bytes()));
        for (tag, min, max) in [(*b"opsz", 14, 32), (*b"wght", 300, 800)] {
            file.extend(tag);
            file.extend([fixed(min), fixed(min), fixed(max), [0; 4]].concat());
        }
        file
    }

    #[test]
    fn a_variable_font_says_which_weights_it_can_be() {
        let file = variable_file();
        assert_eq!(weight_axis(&file, 0), Some((300, 800)));
        for end in 0..file.len() - 8 {
            assert_eq!(weight_axis(&file[..end], 0), None);
        }
    }

    /// A page's font in `fonts`, for the weights 100 to 900.
    fn page_face(fonts: &mut FontSystem, label: &str, file: Vec<u8>) -> ID {
        fonts.db_mut().push_face_info(FaceInfo {
            id: ID::dummy(),
            source: Source::Binary(Arc::new(file)),
            index: 0,
            families: vec![(label.into(), Language::English_UnitedStates)],
            post_script_name: label.into(),
            style: Style::Normal,
            weight: Weight(400),
            stretch: Stretch::Normal,
            monospaced: true,
        })
    }

    #[test]
    fn a_page_font_goes_no_further_than_its_file_can() {
        let mut fonts = crate::font_system::machine_font_system();
        let variable = page_face(&mut fonts, "@0", variable_file());
        let of_one = page_face(&mut fonts, "@1", Vec::new());
        let all = (100, 900);
        for (weight, variable_weight) in [(100, 300), (350, 350), (900, 800)] {
            let found = page_weight(&fonts, variable, all, weight);
            assert_eq!(found, variable_weight);
            let found = page_weight(&fonts, of_one, all, weight);
            assert!(PAGE_WEIGHTS.contains(&found));
        }
        let ids = [variable];
        assert_eq!(nearest_weight(&fonts, &ids, 900).1, 800);
        assert_eq!(nearest_weight(&fonts, &ids, 200).1, 300);
    }

    #[test]
    fn the_browsers_own_text_is_in_no_font_of_the_page() {
        // An address in a font whose letters look like others.
        let mut fonts = crate::font_system::machine_font_system();
        let own = ["", "monospace", "sans-serif", "serif"];
        let mut names = Names::default();
        let before = own.map(|list| font(&find(&fonts, &mut names, list, 600)[0]));
        for (k, name) in own.into_iter().chain(["one"]).enumerate() {
            let label = format!("@{k}");
            let id = page_face(&mut fonts, &label, Vec::new());
            let bold = None;
            let face = PageFace {
                file: PageFile::There { id, label, bold },
                weight: (100, 900),
                upright: true,
                range: Range::default(),
            };
            names.page.insert(name.into(), vec![face]);
        }
        let after = own.map(|list| font(&find(&fonts, &mut names, list, 600)[0]));
        assert_eq!(before, after);
        let one = font(&find(&fonts, &mut names, "one", 600)[0]);
        assert_eq!(one.family, FamilyOwned::Name("@4".into()));
    }

    #[test]
    fn letters_that_are_written_joined_are_known() {
        let joins = |text: &str| {
            let mut last = JoiningType::U;
            let mut found = text.chars().filter(|ch| joined(*ch, &mut last));
            found.by_ref().map(u32::from).collect::<Vec<_>>()
        };
        // `بدب`: the second letter has nothing on its left side.
        assert_eq!(joins("\u{628}\u{62f}\u{628}"), [0x62f]);
        assert_eq!(joins("\u{628}\u{64e}\u{628}"), [0x64e, 0x628]);
        assert_eq!(joins("\u{62f}\u{200d}\u{628}"), [0x628]);
        assert_eq!(joins("\u{628}\u{200c}\u{628} \u{628}."), []);
        assert_eq!(joins("ab\u{301}\u{200d}\u{628}\u{5d0}한"), []);

        // They stay in the font of the first one.
        let font = |name: &str| Font {
            family: FamilyOwned::Name(name.into()),
            weight: 400,
        };
        let has = |letters: &[u32]| Arc::new(Chars::of_these(letters));
        let choices = [
            ChoiceFont::There(font("a"), has(&[0x5e9, 0x628, 0x62f])),
            ChoiceFont::There(font("b"), has(&[0x5d0, 0x633])),
            ChoiceFont::Last(font("last"), None),
        ]
        .map(|font| Choice {
            font,
            range: Range::default(),
        });
        let starts = |text: &str| {
            let runs = in_choices(&choices, text).starts;
            runs.iter().map(|(start, _)| *start).collect::<Vec<_>>()
        };
        assert_eq!(starts("\u{628}\u{633}\u{628}"), [0]);
        assert_eq!(starts("\u{633}\u{628} \u{628}"), [0, 4, 5]);
        assert_eq!(starts("\u{62f}\u{633}"), [0, 2]);
        assert_eq!(starts("\u{5e9}\u{5d0}\u{5e9}"), [0, 2, 4]);
        // The joiner is with the letter it is for, if there is one.
        assert_eq!(starts("\u{5e9} \u{200d}\u{633}\u{200d}"), [0, 2, 3]);
        assert_eq!(starts("\u{200d}\u{633}"), [0]);
        assert_eq!(starts("\u{5e9}\u{200f}\u{200d}\u{633}"), [0, 5]);
        assert_eq!(starts("\u{5e9}\u{200d}\u{633}"), [0]);
        // A mark that is in another font is not in the way.
        assert_eq!(starts("\u{62f}\u{64e}\u{200d}\u{628}"), [0]);
        assert_eq!(starts("\u{62f}\u{64e}\u{5d0}"), [0, 4]);
        let many = "\u{200d}\u{628} \u{200d}\u{633} ".repeat(MAX_LINE_RUNS);
        assert_eq!(starts(&many).len(), MAX_LINE_RUNS);
        assert_eq!(starts("\u{5e9}\u{200d}\u{5d0}"), [0, 5]);
    }

    #[test]
    fn a_word_in_two_fonts_runs_right_to_left() {
        let mut fonts = crate::font_system::machine_font_system();
        let two = [FamilyOwned::SansSerif, FamilyOwned::Monospace].map(|family| Font {
            family,
            weight: 400,
        });
        // The rows of `text` in `width`, each character in the one of the two
        // fonts that `font` says: which characters from left to right, and how wide.
        let mut laid = |text: &str, width: Option<f32>, font: &dyn Fn(usize, char) -> usize| {
            let starts = text.char_indices().enumerate();
            let runs = Runs {
                starts: starts
                    .map(|(k, (at, ch))| (at, two[font(k, ch)].clone()))
                    .collect(),
                wanted: Vec::new(),
                cut: None,
            };
            let mut buffer = Buffer::new(&mut fonts, cosmic_text::Metrics::new(20.0, 24.0));
            buffer.set_size(width, None);
            let mut found = Vec::new();
            runs.rows(&mut fonts, &mut buffer, text, |row| {
                let mut glyphs: Vec<_> = row.glyphs.iter().filter(|glyph| glyph.w > 0.0).collect();
                glyphs.sort_by(|a, b| a.x.total_cmp(&b.x));
                let starts: Vec<usize> = glyphs.iter().map(|glyph| glyph.start).collect();
                found.push((starts, row.width, row.baseline));
            });
            found
        };
        let order = |rows: &[(Vec<usize>, f32, f32)]| {
            rows.iter().map(|row| row.0.clone()).collect::<Vec<_>>()
        };
        let turns = |k: usize, _: char| k % 2;
        let word = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
        assert_eq!(order(&laid(word, None, &turns)), [[6, 4, 2, 0]]);
        // In a line that runs left to right, with a mark that has no width,
        // and next to a space that no line ends at.
        assert_eq!(
            order(&laid(&format!("a{word}"), None, &turns)),
            [[0, 7, 5, 3, 1]]
        );
        let marked = laid("\u{5e9}\u{5dc}.\u{200e}", None, &turns);
        assert_eq!(order(&marked), [[4, 2, 0]]);
        let spaced = laid("\u{5e9}\u{a0}\u{5dc}", None, &turns);
        assert_eq!(order(&spaced), [[4, 2, 0]]);
        // A tab ends at the same place after one letter and after four.
        let tab = |ch| usize::from(ch == '\t');
        let after = |word: &str| format!("{word}\t\u{5d1}");
        let one = laid(&after("\u{5d0}"), None, &|_, ch| tab(ch));
        let four = laid(&after("\u{5d0}\u{5d1}\u{5d2}\u{5d3}"), None, &|_, ch| {
            tab(ch)
        });
        assert!((one[0].1 - four[0].1).abs() < 0.01, "{one:?} {four:?}");
        // A word that is too wide ends its rows where they are full.
        let narrow = laid(&word.repeat(3), Some(40.0), &turns);
        assert!(narrow.len() > 2);
        let mut next = 0;
        for (k, (row, width, baseline)) in narrow.iter().enumerate() {
            assert!(*width <= 40.0, "{width}");
            assert_eq!(row.last(), Some(&next));
            assert!(row.is_sorted_by(|a, b| a > b));
            next = row[0] + 2;
            assert_eq!(baseline - narrow[0].2, 24.0 * k as f32);
        }
        assert_eq!(next, word.len() * 3);
    }

    #[test]
    fn a_weight_is_one_the_font_has() {
        let fonts = crate::font_system::machine_font_system();
        for (name, (_, ids)) in machine_names() {
            for weight in [1, 100, 350, 400, 500, 700, 1000] {
                let found = first(&fonts, name, weight).weight;
                let has = |&id: &ID| {
                    let (lightest, heaviest) = weights(&fonts, id).unwrap();
                    (lightest..=heaviest).contains(&found)
                };
                assert!(ids.iter().any(has), "{name} {weight} -> {found}");
            }
        }
    }

    #[test]
    fn a_missing_weight_goes_where_css_says() {
        let pick = |weight: u16, faces: &[u16]| {
            *faces
                .iter()
                .min_by_key(|own| distance(weight, (**own, **own)))
                .unwrap()
        };
        assert_eq!(pick(400, &[300, 500, 700]), 500);
        assert_eq!(pick(450, &[400, 600]), 400);
        assert_eq!(pick(500, &[400, 600]), 400);
        assert_eq!(pick(400, &[600, 900]), 600);
        assert_eq!(pick(350, &[100, 400]), 100);
        assert_eq!(pick(300, &[400, 700]), 400);
        assert_eq!(pick(600, &[400, 900]), 900);
        assert_eq!(pick(900, &[300, 400]), 400);
        // A range has every weight in it.
        assert_eq!(distance(350, (100, 900)), (0, 0));
    }
}
