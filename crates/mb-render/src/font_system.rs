// Shaped-text engine + glyph image cache shared across the layout / chrome /
// display-list lanes. The `OnceLock` slots initialise lazily on the first
// `install_fonts` call; later calls put in a FontSystem with another page's
// fonts. A SwashCache goes with the fonts: its keys reference font ids inside
// that database. It is kept for when the page is back (`STORED`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use cosmic_text::skrifa::outline::{DrawSettings, OutlinePen};
use cosmic_text::skrifa::prelude::{LocationRef, Size};
use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag, raw::TableProvider};
use cosmic_text::{
    FontSystem, SwashCache,
    fontdb::{Database, FaceInfo, ID, Language, Source, Stretch, Style, Weight},
};
use mb_style::css::{FontFace, FontFaceStyle};

use crate::font_names::{self, BOLD, PAGE_WEIGHTS, weight_axis};
pub use crate::font_names::{WantedFonts, want_fonts_into};

static SHARED_FONT_SYSTEM: OnceLock<Mutex<FontSystem>> = OnceLock::new();
static SHARED_SWASH_CACHE: OnceLock<Mutex<SwashCache>> = OnceLock::new();
/// The page fonts in [`SHARED_FONT_SYSTEM`], as [`font_set_key`] numbers
/// them; 0 before the first install.
static INSTALLED_FONTS: AtomicU64 = AtomicU64::new(0);
/// The painted glyphs of the page fonts that were installed before, by their
/// key, the ones used last at the end. Painting every visible glyph again
/// costs a text-heavy page's first frame hundreds of milliseconds; the
/// FontSystem itself is built again, in well under one (its font ids come out
/// the same). Kept, it would hold a parsed copy of every font it looked at.
static STORED: Mutex<Vec<(u64, SwashCache)>> = Mutex::new(Vec::new());
/// How many of them to keep, and the most bytes of glyphs in each: past it
/// they are painted again. A page has some 1 MB.
const MAX_STORED: usize = 8;
const MAX_STORED_GLYPHS: usize = 4 * 1024 * 1024;

/// A font of a page, and which text its `@font-face` rule says it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFont {
    pub face: FontFace,
    pub file: FontFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FontFile {
    /// What the page brought.
    Bytes(Arc<Vec<u8>>),
    Machine(MachineFont),
    /// At this address, and nobody has asked for it yet: no text needed a
    /// character of its rule's `unicode-range`. Text that does is drawn in
    /// the next font, and the address is one of the page's [`WantedFonts`].
    Unasked(Arc<str>),
}

/// A font of the machine ([`local_font`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MachineFont(ID);

impl FontFile {
    /// `read` of the file and the number of the font in it.
    fn with_data<T>(&self, index: u32, read: impl FnOnce(&[u8], u32) -> Option<T>) -> Option<T> {
        match self {
            FontFile::Bytes(data) => read(data, index),
            FontFile::Machine(MachineFont(id)) => {
                machine_fonts().fonts.with_face_data(*id, read).flatten()
            }
            FontFile::Unasked(_) => None,
        }
    }
}

impl PageFont {
    /// A font file without a rule: regular upright text. For tests.
    pub fn from_file(data: impl Into<Vec<u8>>) -> Self {
        PageFont {
            face: FontFace {
                family: String::new(),
                weight: (400, 400),
                style: FontFaceStyle::Normal,
                range: Vec::new(),
            },
            file: FontFile::Bytes(Arc::new(data.into())),
        }
    }
}

pub fn shared_font_system() -> Option<&'static Mutex<FontSystem>> {
    SHARED_FONT_SYSTEM.get()
}

pub fn shared_swash_cache() -> Option<&'static Mutex<SwashCache>> {
    SHARED_SWASH_CACHE.get()
}

/// Hold a shared slot, also after a panic while it was held. The slots
/// outlive the browser that panicked: a rebuilt one would otherwise paint
/// every page in the 7x7 test font until the process ends. What a shaping
/// run leaves behind is scratch space the next run clears, and caches.
pub fn hold<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `text` for cosmic-text, which asserts that all paragraphs of a line run
/// the same way: `abc`, U+2029 and Hebrew in one text node panicked. In
/// such a line the separators become characters that don't end a paragraph
/// but let the line break; every other line stays as it is. The stand-ins
/// are as long in UTF-8: glyphs keep their offsets into `text`, except that
/// one may start inside a U+0085 (two spaces).
pub fn one_paragraph(text: &str) -> Cow<'_, str> {
    let ends = |c| matches!(c, '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2029}');
    if !text.contains(ends) || !text.contains(right_to_left) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    // cosmic-text splits lines at CR and LF itself.
    for line in text.split_inclusive(['\n', '\r']) {
        let mut ways = line
            .trim_end_matches(['\n', '\r'])
            .split_terminator(ends)
            .map(runs_right_to_left);
        let first = ways.next();
        if ways.all(|way| way.is_some() && Some(way) == first) {
            out.push_str(line);
            continue;
        }
        for c in line.chars() {
            match c {
                '\u{1c}'..='\u{1e}' => out.push(' '),
                '\u{85}' => out.push_str("  "),
                '\u{2029}' => out.push('\u{2028}'),
                _ => out.push(c),
            }
        }
    }
    Cow::Owned(out)
}

/// Which way a paragraph runs: its first letter's (UAX #9 P2, P3), or left
/// to right without one. `None` when a character this doesn't know comes
/// first: not every one is listed, but a listed one is right.
fn runs_right_to_left(paragraph: &str) -> Option<bool> {
    for c in paragraph.chars() {
        match c {
            '\u{5d0}'..='\u{5ea}' | '\u{620}'..='\u{64a}' | '\u{671}'..='\u{6d3}' | '\u{200f}' => {
                return Some(true);
            }
            'A'..='Z'
            | 'a'..='z'
            | '\u{c0}'..='\u{d6}'
            | '\u{d8}'..='\u{f6}'
            | '\u{f8}'..='\u{2b8}'
            | '\u{388}'..='\u{3f5}'
            | '\u{400}'..='\u{481}'
            | '\u{200e}'
            | '\u{3041}'..='\u{3096}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{ac00}'..='\u{d7a3}' => return Some(false),
            // Digits, spaces, punctuation, embeddings, pictures.
            '\0'..='\u{a9}'
            | '\u{ab}'..='\u{b4}'
            | '\u{b6}'..='\u{b9}'
            | '\u{bb}'..='\u{bf}'
            | '\u{2010}'..='\u{2027}'
            | '\u{202a}'..='\u{202e}'
            | '\u{3001}'..='\u{3004}'
            | '\u{3008}'..='\u{3011}'
            | '\u{1f300}'..='\u{1f64f}' => {}
            _ => return None,
        }
    }
    Some(false)
}

/// Whether `c` can make a paragraph run right to left: the blocks of the
/// right-to-left scripts and U+200F.
pub(crate) fn right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{200f}' | '\u{fb1d}'..='\u{fdff}'
        | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

/// The installed font set, as one number (0 before the first install):
/// text laid out with one set measures differently with another, so a
/// layout cache keyed by the style tree also keys on this (compat round 9
/// 2단계 C1 — a web icon font that came in between two frames).
pub fn fonts_key() -> u64 {
    INSTALLED_FONTS.load(Ordering::Acquire)
}

/// Every family name the machine's own fonts go by (a face can have
/// several). Read by the compat probe only.
pub fn system_families() -> Vec<String> {
    let names = machine_names().values().map(|(name, _)| name.clone());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// A page's fonts as one number, never 0: the same rules and files in the
/// same order have the same key. It reads every byte (10 MB take ~6 ms), so a
/// page makes it once, when its document lands, and frames compare keys.
pub fn font_set_key(fonts: &[PageFont]) -> u64 {
    // Not cryptographic: two sets that happen to share a key would draw
    // one page with the other's glyphs, nothing worse.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for PageFont { face, file } in fonts {
        (&face.family, face.weight, face.style, &face.range, file).hash(&mut hasher);
    }
    hasher.finish().max(1)
}

/// [`install_font_set`] for fonts without a key yet.
pub fn install_fonts(fonts: &[PageFont]) {
    install_font_set(fonts, font_set_key(fonts));
}

/// Puts a page's fonts (`key`: their [`font_set_key`]) beside the machine's
/// in the shared `FontSystem`, which measuring and painting read directly.
/// The set that is already in is left alone: that check is one compare.
pub fn install_font_set(page_fonts: &[PageFont], key: u64) {
    if fonts_key() == key {
        return;
    }
    // One install at a time, or the key could name another thread's fonts.
    let mut stored = hold(&STORED);
    if fonts_key() == key {
        return;
    }
    let (fonts, own) = font_system(page_fonts);
    let own = || {
        page_fonts.iter().enumerate().map(|(k, font)| {
            let id = own.iter().find(|(own, _)| *own == k).map(|(_, id)| *id);
            (font, id, label(k))
        })
    };
    let glyphs = match stored.iter().position(|(of, _)| *of == key) {
        Some(at) => stored.remove(at).1,
        None => SwashCache::new(),
    };
    let (Some(fonts_slot), Some(glyphs_slot)) =
        (SHARED_FONT_SYSTEM.get(), SHARED_SWASH_CACHE.get())
    else {
        font_names::install(own());
        let _ = SHARED_FONT_SYSTEM.set(Mutex::new(fonts));
        let _ = SHARED_SWASH_CACHE.set(Mutex::new(glyphs));
        INSTALLED_FONTS.store(key, Ordering::Release);
        return;
    };
    // Whoever holds the fonts reads the key that goes with them.
    let mut fonts_slot = hold(fonts_slot);
    let mut glyphs_slot = hold(glyphs_slot);
    *fonts_slot = fonts;
    font_names::install(own());
    let glyphs = std::mem::replace(&mut *glyphs_slot, glyphs);
    let key = INSTALLED_FONTS.swap(key, Ordering::AcqRel);
    drop((fonts_slot, glyphs_slot));
    if glyph_bytes(&glyphs) <= MAX_STORED_GLYPHS {
        if stored.len() >= MAX_STORED {
            stored.remove(0);
        }
        stored.push((key, glyphs));
    }
}

fn glyph_bytes(glyphs: &SwashCache) -> usize {
    let images = glyphs.image_cache.values().flatten();
    let outlines = glyphs.outline_command_cache.values().flatten();
    images.map(|image| image.data.len()).sum::<usize>()
        + outlines.map(|path| size_of_val(&**path)).sum::<usize>()
}

/// The machine's fonts and a page's, and which of the page's went in, with
/// their ids.
fn font_system(page_fonts: &[PageFont]) -> (FontSystem, Vec<(usize, ID)>) {
    let Machine {
        locale,
        fonts: machine,
        ..
    } = machine_fonts();
    let mut fonts = FontSystem::new_with_locale_and_db(locale.clone(), machine.clone());
    let faces = page_fonts.iter().enumerate();
    let faces: Vec<_> = faces
        .filter_map(|(k, font)| Some((k, page_face(font, k)?)))
        .collect();
    let db = fonts.db_mut();
    let own = faces.iter().map(|(k, face)| (*k, face.clone()));
    let own = own.map(|(k, face)| (k, db.push_face_info(face))).collect();
    // After all of them: at its own weight a font comes first.
    for (k, face) in faces {
        let axis = page_fonts[k].file.with_data(face.index, weight_axis);
        if axis.is_none() {
            for weight in PAGE_WEIGHTS.map(Weight) {
                if weight != face.weight {
                    let face = face.clone();
                    db.push_face_info(FaceInfo { weight, ..face });
                }
            }
        }
    }
    (fonts, own)
}

#[cfg(test)]
pub(crate) fn machine_font_system() -> FontSystem {
    font_system(&[]).0
}

struct Machine {
    locale: String,
    fonts: Database,
    /// By family name in lower case: the name as it is written, its faces.
    names: HashMap<String, (String, Vec<ID>)>,
}

/// The machine's fonts are read once: a page's database is a copy of this
/// list (the files are shared) with the page's own added.
///
/// Two macOS files go in as well: cosmic-text's `Family::Monospace` query
/// needs a face with the monospace OS/2 bit (Menlo; `<pre>` / `<code>`),
/// and AppleSDGothicNeo covers the proportional chain. Elsewhere they are
/// missing and skipped.
fn machine_fonts() -> &'static Machine {
    static MACHINE: OnceLock<Machine> = OnceLock::new();
    MACHINE.get_or_init(|| {
        let (locale, mut db) = FontSystem::new().into_locale_and_db();
        share_system_font_files(&mut db);
        for path in [
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Menlo.ttc",
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                db.load_font_data(bytes);
            }
        }
        let mut names: HashMap<String, (String, Vec<ID>)> = HashMap::new();
        for face in db.faces() {
            for (name, _) in &face.families {
                let (_, faces) = names
                    .entry(name.to_lowercase())
                    .or_insert_with(|| (name.clone(), Vec::new()));
                faces.push(face.id);
            }
        }
        Machine {
            locale,
            fonts: db,
            names,
        }
    })
}

pub(crate) fn machine_names() -> &'static HashMap<String, (String, Vec<ID>)> {
    &machine_fonts().names
}

/// What the `k`th font of a page is called in its database: a name no CSS and
/// no fallback list asks for. The names inside the file aren't the page's for
/// it, and one with "Open Sans" inside would become the default font.
fn label(k: usize) -> String {
    format!("@{k}")
}

/// Whether [`install_font_set`] can use the font file `data`.
pub fn reads_font(data: &Arc<Vec<u8>>) -> bool {
    font_in(data).is_some()
}

/// The first font in a file, for a database. `fontdb` would read all of them
/// and every name in them: too much of a file that lies about how many there
/// are, and nothing of one that a site has taken the names out of.
fn font_in(data: &Arc<Vec<u8>>) -> Option<FaceInfo> {
    let font = FontRef::from_index(data, 0).ok()?;
    let _drawable = (font.head().ok()?, font.maxp().ok()?, font.hhea().ok()?);
    font.cmap().ok()?;
    if is_only_paint(&font) {
        return None;
    }
    let post = font.table_data(Tag::new(b"post"));
    let is_fixed_pitch = post.and_then(|post| post.read_at::<u32>(12).ok());
    Some(FaceInfo {
        id: ID::dummy(),
        source: Source::Binary(data.clone()),
        index: 0,
        families: Vec::new(),
        post_script_name: String::new(),
        style: Style::Normal,
        weight: Weight::NORMAL,
        stretch: Stretch::Normal,
        monospaced: is_fixed_pitch.is_some_and(|fixed| fixed != 0),
    })
}

/// Whether the characters of a font are drawn by the second kind of its `COLR`
/// table alone, as in Google's Noto Color Emoji. swash knows the first kind,
/// so they would be blank. Some have plain outlines too, and do without color.
fn is_only_paint(font: &FontRef) -> bool {
    let Ok(colr) = font.colr() else {
        return false;
    };
    if colr.num_base_glyph_records() > 0 || font.sbix().is_ok() || font.cbdt().is_ok() {
        return false;
    }
    let Some(Ok(painted)) = colr.base_glyph_list() else {
        return false;
    };
    let painted = painted.base_glyph_paint_records();
    painted.first().is_some_and(|first| {
        let glyph = font.outline_glyphs().get(first.glyph_id().into());
        let mut ink = Ink::default();
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        glyph.is_none_or(|glyph| glyph.draw(settings, &mut ink).is_err() || !ink.any)
    })
}

/// Whether an outline has anything in it. A font may give a painted glyph a
/// line with nothing beside it, which only says how big the glyph is.
#[derive(Default)]
struct Ink {
    any: bool,
    lines: usize,
}

impl OutlinePen for Ink {
    fn move_to(&mut self, _: f32, _: f32) {
        self.lines = 0;
    }

    fn line_to(&mut self, _: f32, _: f32) {
        self.lines += 1;
        self.any |= self.lines > 1;
    }

    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.any = true;
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.any = true;
    }

    fn close(&mut self) {}
}

/// The font that `local(name)` means: CSS goes by the full name of a font or
/// its PostScript name. The database has only the second, which is the first
/// without spaces for most (`Fira Sans Medium`, `FiraSans-Medium`), so both
/// are compared without spaces and hyphens; a family's name is the full name
/// of its regular font.
pub fn local_font(name: &str) -> Option<MachineFont> {
    static LOCAL: OnceLock<HashMap<String, ID>> = OnceLock::new();
    let bare = |name: &str| name.to_lowercase().replace([' ', '-'], "");
    let names = LOCAL.get_or_init(|| {
        let mut names = HashMap::new();
        let faces = || machine_fonts().fonts.faces();
        for face in faces() {
            names.entry(bare(&face.post_script_name)).or_insert(face.id);
        }
        let regular = |face: &&FaceInfo| {
            (face.weight, face.style, face.stretch)
                == (Weight::NORMAL, Style::Normal, Stretch::Normal)
        };
        for face in faces().filter(regular) {
            for (family, _) in &face.families {
                names.entry(bare(family)).or_insert(face.id);
            }
        }
        names
    });
    let name = bare(name);
    (!name.is_empty())
        .then(|| names.get(&name).copied().map(MachineFont))
        .flatten()
}

/// The family on the machine, in lower case, that has the bold of a page's
/// `local()` font. `None` for one that is bold itself, whatever its rule says,
/// or in italics or condensed: `font_names` finds plain ones first.
pub(crate) fn family_with_bold(font: &PageFont) -> Option<String> {
    let FontFile::Machine(MachineFont(id)) = font.file else {
        return None;
    };
    let face = machine_fonts().fonts.face(id)?;
    let plain = face.weight < Weight(BOLD)
        && (face.style, face.stretch) == (Style::Normal, Stretch::Normal);
    let (family, _) = face.families.first().filter(|_| plain)?;
    Some(family.to_lowercase())
}

/// The `k`th font of a page for its database; `None` when it can't be read
/// it. It goes by the weight and style of its `@font-face` rule, and by its
/// [`label`]: `font_names` leads there from the rule's name.
fn page_face(font: &PageFont, k: usize) -> Option<FaceInfo> {
    let mut face = match &font.file {
        FontFile::Bytes(data) => font_in(data)?,
        FontFile::Machine(MachineFont(id)) => machine_fonts().fonts.face(*id)?.clone(),
        FontFile::Unasked(_) => return None,
    };
    face.families = vec![(label(k), Language::English_UnitedStates)];
    // cosmic-text tries one with "Emoji" in this name before all others.
    face.post_script_name = label(k);
    // Text of another weight finds a variable font by its `wght` axis.
    let (lightest, heaviest) = font.face.weight;
    face.weight = Weight(Weight::NORMAL.0.clamp(lightest, heaviest));
    face.style = match font.face.style {
        FontFaceStyle::Normal => Style::Normal,
        FontFaceStyle::Italic => Style::Italic,
        FontFaceStyle::Oblique => Style::Oblique,
    };
    Some(face)
}

/// Map every font file under `/System/` once, for the life of the
/// FontSystem (round 5.5 stage 6, Q2). cosmic-text's `get_font_matches`
/// visits every face in the database for each new (family, weight, style,
/// stretch) it is asked about, and for a face whose weight differs it
/// reads the face's `wght` axis through `with_face_data` — which, for a
/// `Source::File`, opens, maps and unmaps the file each time (916 faces in
/// 429 files on a stock macOS: 60 new combinations took ~500 ms, ~6 ms
/// once shared). A shared face hands its bytes over without touching the
/// file. Only `/System/` (the sealed, read-only system volume — 913 of
/// the 916 faces): a font a person installs elsewhere could be replaced
/// or truncated while mapped, which a mapping must never see. Returns the
/// number of faces now shared.
fn share_system_font_files(db: &mut Database) -> usize {
    let ids: Vec<_> = db
        .faces()
        .filter(|face| matches!(&face.source, Source::File(path) if path.starts_with("/System/")))
        .map(|face| face.id)
        .collect();
    let mut shared = 0;
    for id in ids {
        // SAFETY: fontdb requires that the file not change while mapped.
        // Files under `/System/` live on macOS's sealed read-only system
        // volume — only an OS update replaces them, and that swaps the
        // whole volume (a running process keeps the old one).
        if unsafe { db.make_shared_face_data(id) }.is_some() {
            shared += 1;
        }
    }
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_font_needs_no_names_and_countless_fonts_are_none() {
        let font = include_bytes!("../../mb-page/tests/fixtures/picture-font.ttf");
        let reads = |file: Vec<u8>| reads_font(&Arc::new(file));
        assert!(reads(font.to_vec()));
        // The same with another table in the place of one.
        let without = |tag: &[u8]| {
            let mut file = font.to_vec();
            let at = (12..)
                .step_by(16)
                .find(|at| &file[*at..at + 4] == tag)
                .unwrap();
            file[at + 3] += 1;
            file
        };
        assert!(reads(without(b"name")));
        assert!(!reads(without(b"cmap")) && !reads(without(b"head")));
        // The last table, `sbix`, as a `COLR` that paints glyph 1, whose outline
        // is one line.
        let mut painted = font.to_vec();
        let list = 12 + 16 * usize::from(font[5]);
        let at = u32::from_be_bytes(font[list - 8..list - 4].try_into().unwrap()) as usize;
        painted[12..list].rotate_right(16);
        painted[12..16].copy_from_slice(b"COLR");
        painted[at..at + 49].fill(0);
        for (byte, value) in [(1, 1), (17, 34), (37, 1), (39, 1), (43, 10), (44, 2)] {
            painted[at + byte] = value;
        }
        assert!(!reads(painted.clone()));
        // With glyphs of the first kind, and of that kind only.
        painted[at + 3] = 1;
        assert!(reads(painted.clone()));
        painted[at + 1] = 0;
        assert!(reads(painted));
        assert!(!reads(b"<html>".to_vec()) && !reads(Vec::new()));
        for count in [u32::MAX, 1 << 26, 256, 1] {
            assert!(!reads(
                [&b"ttcf\0\x01\0\0"[..], &count.to_be_bytes()].concat()
            ));
        }
    }

    #[test]
    fn a_local_name_is_a_full_or_a_postscript_name() {
        let fonts = &machine_fonts().fonts;
        // By its PostScript name, however it is spaced.
        for face in fonts.faces() {
            let name = &face.post_script_name;
            let bare = |name: &str| name.to_lowercase().replace(['-', ' '], "");
            if bare(name).is_empty() {
                continue;
            }
            let spaced = name.to_uppercase().replace('-', " ");
            let found = [name.as_str(), &spaced].map(|name| local_font(name).unwrap().0);
            for id in found {
                let found = &fonts.face(id).unwrap().post_script_name;
                assert_eq!(bare(found), bare(name));
            }
        }
        for name in ["", " ", "no such font"] {
            assert_eq!(local_font(name), None);
        }
    }

    #[test]
    fn system_font_files_are_mapped_once_and_others_left_alone() {
        let mut db = Database::new();
        db.load_system_fonts();
        let system = db
            .faces()
            .filter(|f| matches!(&f.source, Source::File(p) if p.starts_with("/System/")))
            .count();
        let elsewhere = db
            .faces()
            .filter(|f| matches!(&f.source, Source::File(p) if !p.starts_with("/System/")))
            .count();
        assert_eq!(share_system_font_files(&mut db), system);
        for face in db.faces() {
            match &face.source {
                Source::SharedFile(path, _) => assert!(path.starts_with("/System/")),
                Source::File(path) => assert!(!path.starts_with("/System/")),
                Source::Binary(_) => {}
            }
        }
        // Faces outside `/System/` keep reading their file.
        let still_files = db
            .faces()
            .filter(|f| matches!(f.source, Source::File(_)))
            .count();
        assert_eq!(still_files, elsewhere);
    }
}
