// Shaped-text engine + glyph image cache shared across the layout / chrome /
// display-list lanes. The `OnceLock` slots initialise lazily on the first
// `install_fonts` call; later calls swap the inner FontSystem so font
// reloads on navigation propagate. The SwashCache lives as long as the
// FontSystem because its keys reference font ids inside that database.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use cosmic_text::{
    FontSystem, SwashCache,
    fontdb::{Database, FaceInfo, Source},
};

static SHARED_FONT_SYSTEM: OnceLock<Mutex<FontSystem>> = OnceLock::new();
static SHARED_SWASH_CACHE: OnceLock<Mutex<SwashCache>> = OnceLock::new();
// Hash of the most-recently-installed font set (page fonts + macOS
// fallbacks, in order). Lets us skip the FontSystem rebuild when a
// navigation hands us a byte-identical set — keeping the swash glyph
// cache warm across reloads and back/forward moves between same-font
// pages.
static LAST_FONT_HASH: OnceLock<Mutex<Option<u64>>> = OnceLock::new();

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
    LAST_FONT_HASH
        .get()
        .and_then(|slot| *hold(slot))
        .unwrap_or(0)
}

/// Every family name the machine's own fonts go by (a face can have
/// several) — not the page's fonts, which are installed beside them. Empty
/// before the first install. Read by the compat probe only.
pub fn system_families() -> Vec<String> {
    with_system_faces(|face| face.families.iter().map(|(name, _)| name.clone()).collect())
}

/// The PostScript names of the machine's own faces (`local()` finds a face
/// by this or by its full name). Read by the compat probe only.
pub fn system_face_names() -> Vec<String> {
    with_system_faces(|face| vec![face.post_script_name.clone()])
}

fn with_system_faces(names: impl Fn(&FaceInfo) -> Vec<String>) -> Vec<String> {
    let Some(Ok(fs)) = shared_font_system().map(Mutex::lock) else {
        return Vec::new();
    };
    system_names(fs.db(), names)
}

/// `names` of the faces read from files: a page's fonts are installed as
/// bytes. The two macOS fallbacks are too, but the system scan has the same
/// files.
fn system_names(db: &Database, names: impl Fn(&FaceInfo) -> Vec<String>) -> Vec<String> {
    sorted(
        db.faces()
            .filter(|face| !matches!(face.source, Source::Binary(_)))
            .flat_map(names),
    )
}

/// The family names written inside one font file; empty when it isn't a
/// font fontdb reads. Read by the compat probe only — a page asks for a
/// font by its `@font-face` name, which need not be one of these.
pub fn font_file_families(data: &[u8]) -> Vec<String> {
    let mut db = Database::new();
    db.load_font_data(data.to_vec());
    sorted(
        db.faces()
            .flat_map(|face| face.families.iter().map(|(name, _)| name.clone())),
    )
}

fn sorted(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();
    names
}

// Loads `font_data` (web fonts the page declared) plus the macOS system
// fallbacks (one proportional, one monospace) into the shared cosmic-text
// `FontSystem` and rebuilds its swash glyph cache. `main` calls this at
// startup and again whenever navigation brings in new fonts; downstream
// measure / paint paths read the shared slots directly so no font handle
// has to be threaded through.
//
// Two fallbacks are installed because cosmic-text's `Family::Monospace`
// query only finds something useful if the FontSystem's database actually
// contains a font with the monospace OS/2 bit. AppleSDGothicNeo covers
// the proportional sans-serif chain; Menlo is the historically stable
// macOS monospace face (kept around long after SF Mono shipped) and
// satisfies the monospace query that `<pre>` / `<code>` runs go through.
// Missing files are silently skipped — useful for non-macOS hosts and CI
// (the toy fallback path inside `measure_text_wrap` still produces a
// reasonable estimate).
// Stable content hash over the ordered (page fonts then fallbacks)
// byte slices. `DefaultHasher` is fine here: it's not cryptographic
// but its collision probability is wildly below the practical "two
// font sets that happen to hash the same" threshold, and any rare
// false positive would just mean reusing the swash cache against an
// equally-sized but different font set — bad-looking glyphs, not
// memory safety.
fn compute_font_hash(font_data: &[Vec<u8>], macos_fallbacks: &[Vec<u8>]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Hash lengths first so a `[a, ab]` set doesn't collide with
    // `[aab, ]` (concatenation ambiguity).
    font_data.len().hash(&mut hasher);
    for data in font_data {
        data.len().hash(&mut hasher);
        data.hash(&mut hasher);
    }
    macos_fallbacks.len().hash(&mut hasher);
    for data in macos_fallbacks {
        data.len().hash(&mut hasher);
        data.hash(&mut hasher);
    }
    hasher.finish()
}

pub fn install_fonts(font_data: &[Vec<u8>]) {
    let macos_fallbacks: Vec<Vec<u8>> = [
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/System/Library/Fonts/Menlo.ttc",
    ]
    .iter()
    .filter_map(|path| std::fs::read(path).ok())
    .collect();
    install_shared_font_system(font_data, &macos_fallbacks);
}

fn install_shared_font_system(font_data: &[Vec<u8>], macos_fallbacks: &[Vec<u8>]) {
    // Hash the page-fonts-plus-fallbacks byte set so a navigation
    // whose fonts are content-identical to the previous install
    // (reload, back/forward to a same-font page, intra-site nav
    // sharing the same `<link rel="stylesheet">` chain) can keep the
    // existing FontSystem + SwashCache. The SwashCache contains
    // already-rasterised glyph images; throwing it away forces every
    // visible glyph through swash again on the first frame after the
    // swap — a multi-hundred-ms first-paint cost on text-heavy pages.
    let new_hash = compute_font_hash(font_data, macos_fallbacks);
    let last_hash_slot = LAST_FONT_HASH.get_or_init(|| Mutex::new(None));
    if *hold(last_hash_slot) == Some(new_hash) && SHARED_FONT_SYSTEM.get().is_some() {
        // Identical content + FontSystem already initialised →
        // nothing to do. Skip the FontSystem rebuild and leave
        // the swash glyph cache untouched.
        return;
    }

    let mut fs = FontSystem::new();
    share_system_font_files(fs.db_mut());
    for data in font_data {
        fs.db_mut().load_font_data(data.clone());
    }
    for bytes in macos_fallbacks {
        fs.db_mut().load_font_data(bytes.clone());
    }
    *hold(last_hash_slot) = Some(new_hash);
    match SHARED_FONT_SYSTEM.get() {
        Some(slot) => {
            *hold(slot) = fs;
        }
        None => {
            let _ = SHARED_FONT_SYSTEM.set(Mutex::new(fs));
        }
    }
    // Glyph image cache keys reference font ids inside the new FontSystem, so
    // any reload that swaps the FontSystem must drop the cached images that
    // pointed at the previous one. Re-create the cache rather than mutating in
    // place — SwashCache exposes no `clear` API.
    match SHARED_SWASH_CACHE.get() {
        Some(slot) => {
            *hold(slot) = SwashCache::new();
        }
        None => {
            let _ = SHARED_SWASH_CACHE.set(Mutex::new(SwashCache::new()));
        }
    }
    // The text-measure cache stores `(width, line_count)` results indexed
    // by (text, params). Those values were produced against the previous
    // FontSystem; after a swap they're stale because the underlying font
    // ids no longer match. Clear here so the cache repopulates from the
    // new fonts on the next measure call.
    crate::render::clear_measure_cache();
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
    fn a_font_file_names_its_families_and_other_bytes_name_none() {
        assert!(font_file_families(b"not a font").is_empty());
        let mut db = Database::new();
        db.load_system_fonts();
        // No font on the host: nothing more to check.
        let Some((path, name)) = db.faces().find_map(|face| match &face.source {
            Source::File(path) => Some((path.clone(), face.families[0].0.clone())),
            _ => None,
        }) else {
            return;
        };
        let data = std::fs::read(path).unwrap();
        assert!(font_file_families(&data).contains(&name));

        // The same file as a page's font is no font of the machine.
        let families = |face: &FaceInfo| vec![face.families[0].0.clone()];
        assert!(system_names(&db, families).contains(&name));
        let mut page_only = Database::new();
        page_only.load_font_data(data);
        assert!(system_names(&page_only, families).is_empty());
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
