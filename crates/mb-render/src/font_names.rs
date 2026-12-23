// Which of the installed fonts a `font-family` list and a `font-weight` lead
// to (docs/font-family.md step 4). cosmic-text takes one family, by its exact
// name, and only at a weight the family has: with another it falls back to
// any font of that weight. So the choice is made here, as CSS makes it, and
// cosmic-text gets a name and a weight that are there.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::{
    Attrs, AttrsList, BorrowedWithFontSystem, Buffer, Fallback, FamilyOwned, FontSystem,
    PlatformFallback, Shaping,
    fontdb::{FaceInfo, ID, Stretch, Style, Weight},
};
use mb_style::css::{FontFaceStyle, properties::GENERIC_FAMILIES};

use crate::font_chars::{Chars, in_ranges, machine_chars};
use crate::font_system::{
    FontFile, PageFont, family_with_bold, hold, machine_names, right_to_left,
};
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
    /// Say which fonts the text could use that nobody has asked for. `true`:
    /// there are some, so a later look at this text has to say it again and
    /// what comes of it must not be kept for that.
    pub(crate) fn want(&self) -> bool {
        if self.wanted.is_empty() {
            return false;
        }
        let list = hold(&WANTED).clone();
        hold(&list).extend(self.wanted.iter().cloned());
        true
    }

    /// Give `buffer` the `text` these are of.
    pub(crate) fn set_text(&self, buffer: &mut BorrowedWithFontSystem<'_, Buffer>, text: &str) {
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

/// The most font changes in one line. For each word cosmic-text goes through
/// all of its line's; the rest of such a line is in the last font, and in what
/// cosmic-text finds ([`Runs::cut`]).
const MAX_LINE_RUNS: usize = 4096;

/// The fonts of `text`: `list` ([`family_list`]) at `weight`, each character in
/// the first font of the list that has it.
pub(crate) fn runs(fonts: &FontSystem, list: Option<&str>, weight: u16, text: &str) -> Runs {
    let choices = choices(fonts, list, weight);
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
    // The end of a word that is in one font, and of what was looked at for one.
    let (mut word_end, mut looked) = (0, 0);
    let has_right_to_left = text.contains(right_to_left);
    // Which way the letter before runs, or the first one.
    let mut to_the_left = None;
    for (at, ch) in text.char_indices() {
        if ch == '\n' || ch == '\r' {
            line_start = starts.len();
        }
        if at < word_end || joins(ch) && !starts.is_empty() {
            continue;
        }
        if starts.len() - line_start >= MAX_LINE_RUNS {
            cut = cut.or(Some(at));
            continue;
        }
        let mut word = "";
        if has_right_to_left && at >= looked {
            word = right_to_left_word(&text[at..]);
            looked = at + word.len();
            // Signs go with the letters before them.
            if ch.is_alphabetic() && word.is_empty() {
                to_the_left = Some(false);
            } else if !word.is_empty() {
                to_the_left = direction(word).or(to_the_left);
                to_the_left = to_the_left.or_else(|| direction(&text[at..]));
                word = if to_the_left == Some(true) { word } else { "" };
            }
        }
        let font = if !word.is_empty() {
            word_end = at + word.len();
            word_font(word, &choices, &mut wanted)
        } else if joins(ch) {
            None
        } else {
            // Tab stops are so many spaces apart.
            let ch = if ch == '\t' { ' ' } else { ch };
            font_for(ch, syllable(&text[at..]), &choices, &mut wanted)
        };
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

/// Whether the first letter of `text` runs right to left; `None` without one.
fn direction(text: &str) -> Option<bool> {
    let letter = |ch: &char| right_to_left(*ch) || ch.is_alphabetic();
    text.chars().find(letter).map(right_to_left)
}

/// What `text` begins with of a word that runs right to left, with the signs
/// that touch it (`(שלום).`). Or only signs.
fn right_to_left_word(text: &str) -> &str {
    let ends = |ch: char| {
        ch.is_whitespace() || ch.is_control() || ch.is_alphanumeric() && !right_to_left(ch)
    };
    &text[..text.find(ends).unwrap_or(text.len())]
}

/// One font for all of a word in text that runs right to left: cosmic-text
/// puts the parts of a word that are in different fonts from left to right. It
/// is the one of the first letter; the signs it lacks cosmic-text finds
/// elsewhere and leaves in their place. Of signs alone, the first that has
/// them all, or that of the first.
fn word_font<'a>(
    word: &str,
    choices: &'a [Choice],
    wanted: &mut Vec<&'a Arc<str>>,
) -> Option<&'a Font> {
    let mut chars = word.chars().filter(|ch| !joins(*ch));
    if let Some(letter) = chars.clone().find(|ch| right_to_left(*ch)) {
        return font_for(letter, None, choices, wanted);
    }
    let whole = choices.iter().find(|choice| match &choice.font {
        ChoiceFont::There(_, has) => {
            let mut chars = chars.clone();
            chars.all(|ch| choice.is_for(ch) && has.makes(ch))
        }
        _ => false,
    });
    let first = font_for(chars.next()?, None, choices, wanted);
    whole.and_then(Choice::font).or(first)
}

/// The first of `choices` that has `ch`, or the syllable it begins. The first
/// font before it that may have it goes to `wanted`: the ones after that one
/// are needed only if it hasn't. `None` for an icon that no font has: it is
/// blank, as wide as the first font makes it.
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
    fn a_word_that_runs_right_to_left_is_in_one_font() {
        for (text, word) in [
            ("(שלום). a", "(שלום)."),
            ("של-ום a", "של-ום"),
            ("שלום1", "שלום"),
            (". שלום", "."),
            ("a", ""),
        ] {
            assert_eq!(right_to_left_word(text), word);
        }
        let mut fonts = crate::font_system::machine_font_system();
        let chars = |text: &str| {
            let mut chars: Vec<u32> = text.chars().map(u32::from).collect();
            chars.sort_unstable();
            Chars::of_these(&chars)
        };
        let mut names = Names::default();
        for (name, has) in [("a", ".-(a"), ("b", "שלום-"), ("c", "שלום-.")] {
            let id = page_face(&mut fonts, name, Vec::new());
            names.chars.insert(id, Some(Arc::new(chars(has))));
            let face = PageFace {
                file: PageFile::There {
                    id,
                    label: name.into(),
                    bold: None,
                },
                weight: (400, 400),
                upright: true,
                range: Range::default(),
            };
            names.page.insert(name.into(), vec![face]);
        }
        let choices = find(&fonts, &mut names, "a\nb\nc", 400);
        for (word, name) in [("של-ום", "b"), ("(שלום).", "b"), ("-.", "a"), ("(-", "a")] {
            let font = word_font(word, &choices, &mut Vec::new()).unwrap();
            assert_eq!(font.family, FamilyOwned::Name(name.into()), "{word}");
        }
        for (text, direction_of) in [("1, ש a", Some(true)), ("(a ש", Some(false)), ("1!", None)]
        {
            assert_eq!(direction(text), direction_of);
        }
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
