// Which characters a font file has (docs/font-family.md step 6a).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::fontdb::{Database, ID};
use cosmic_text::skrifa::{FontRef, MetadataProvider};
use swash::text::Codepoint;

use crate::font_system::hold;

/// `ranges`: in order, and none over another.
pub(crate) fn in_ranges(ranges: &[(u32, u32)], ch: char) -> bool {
    let ch = ch as u32;
    // A page may have a hundred of these for a script the text isn't in.
    let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
        return false;
    };
    if ch < first.0 || ch > last.1 {
        return false;
    }
    let after = ranges.partition_point(|(first, _)| *first <= ch);
    ch <= ranges[after - 1].1
}

/// The characters of a font, as ranges in order.
#[derive(Debug, Default)]
pub(crate) struct Chars(Vec<(u32, u32)>);

impl Chars {
    pub(crate) fn has(&self, ch: char) -> bool {
        in_ranges(&self.0, ch)
    }

    /// Whether shaping makes `ch` of the glyphs of this font alone, as
    /// HarfBuzz does: `ế` of a letter and its marks, a wide space of the
    /// ordinary one.
    pub(crate) fn makes(&self, ch: char) -> bool {
        if self.has(ch) {
            return true;
        }
        match ch {
            '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => {
                return self.has(' ');
            }
            '\u{2011}' => return self.has('\u{2010}'),
            _ => {}
        }
        let mut parts = ch.decompose();
        let Some(mut start) = parts.next().filter(|start| *start != ch) else {
            return false;
        };
        let mut rest: Vec<char> = parts.collect();
        // `ế` may be `ê` and one mark.
        while !(self.has(start) && rest.iter().all(|mark| self.has(*mark))) {
            if rest.is_empty() {
                return false;
            }
            match char::compose(start, rest.remove(0)) {
                Some(more) if more != ch => start = more,
                _ => return false,
            }
        }
        true
    }

    /// Of the font `id` of `fonts`; `None` when its file can't be read.
    pub(crate) fn of(fonts: &Database, id: ID) -> Option<Arc<Chars>> {
        fonts.with_face_data(id, Self::read).flatten().map(Arc::new)
    }

    fn read(file: &[u8], index: u32) -> Option<Chars> {
        let font = FontRef::from_index(file, index).ok()?;
        let map = font.charmap();
        if !map.has_map() {
            return None;
        }
        // An old icon font has its characters at U+F000 up, and is asked for
        // them from 0 up as well.
        let old = map.is_symbol();
        // No more than there are characters: one that goes over them again and
        // again would never end.
        let mut chars: Vec<u32> = map
            .mappings()
            .take(char::MAX as usize + 1)
            .filter(|(_, glyph)| glyph.to_u32() != 0)
            .flat_map(|(ch, _)| {
                let low = (old && (0xf000..=0xf0ff).contains(&ch)).then(|| ch - 0xf000);
                [Some(ch), low].into_iter().flatten()
            })
            .collect();
        chars.sort_unstable();
        Some(Self::of_these(&chars))
    }

    /// `chars`: in order.
    pub(crate) fn of_these(chars: &[u32]) -> Self {
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for &ch in chars {
            match ranges.last_mut() {
                Some((_, last)) if ch <= *last + 1 => *last = ch,
                _ => ranges.push((ch, ch)),
            }
        }
        Chars(ranges)
    }
}

/// [`Chars::of`] for a font of the machine. Its file is read once: the ids are
/// the same in every page's database.
pub(crate) fn machine_chars(fonts: &Database, id: ID) -> Option<Arc<Chars>> {
    type Known = HashMap<ID, Option<Arc<Chars>>>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let mut known = hold(&KNOWN);
    known
        .entry(id)
        .or_insert_with(|| Chars::of(fonts, id))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_has_what_its_map_says() {
        let picture = include_bytes!("../../mb-page/tests/fixtures/picture-font.ttf");
        let chars = Chars::read(picture, 0).unwrap();
        assert!(chars.has('\u{fbee5}'));
        assert!(!chars.has('\u{fbee4}') && !chars.has('a') && !chars.has('\0'));
        for end in 0..picture.len() {
            let _ = Chars::read(&picture[..end], 0);
        }
        assert!(Chars::read(b"", 0).is_none());
    }

    #[test]
    fn a_map_that_starts_over_ends() {
        let picture = include_bytes!("../../mb-page/tests/fixtures/picture-font.ttf");
        let at = |tag: &[u8]| {
            let entry = (12..).step_by(16);
            let mut entries = entry.map(|at| (at, &picture[at..at + 4]));
            entries.find(|(_, name)| *name == tag).unwrap().0
        };
        // Its groups: all characters, one, all of them again.
        let pairs = 2000_u32;
        let mut map = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12, 0, 12, 0, 0];
        map.extend((16 + pairs * 24).to_be_bytes());
        map.extend([0, pairs * 2].map(u32::to_be_bytes).concat());
        for _ in 0..pairs {
            map.extend([0, 0xffff, 0, 5, 5, 0].map(u32::to_be_bytes).concat());
        }
        let mut file = picture.to_vec();
        let (start, length) = (file.len() as u32, map.len() as u32);
        let entry = at(b"cmap");
        file[entry + 8..entry + 16]
            .copy_from_slice(&[start, length].map(u32::to_be_bytes).concat());
        let entry = at(b"maxp");
        let glyphs =
            u32::from_be_bytes(file[entry + 8..entry + 12].try_into().unwrap()) as usize + 4;
        file[glyphs..glyphs + 2].copy_from_slice(&[0xff; 2]);
        file.extend(map);
        let started = std::time::Instant::now();
        assert!(Chars::read(&file, 0).unwrap().has('a'));
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn a_font_makes_characters_of_others() {
        let of = |text: &str| {
            let mut chars: Vec<u32> = text.chars().map(u32::from).collect();
            chars.sort_unstable();
            Chars::of_these(&chars)
        };
        let marks = "e\u{301}\u{302}";
        for (font, ch, makes) in [
            ("ab", 'a', true),
            (marks, '\u{1ebf}', true),
            ("\u{ea}\u{301}", '\u{1ebf}', true),
            ("e\u{301}", '\u{1ebf}', false),
            ("\u{ea}", '\u{1ebf}', false),
            (marks, '\u{e8}', false),
            (marks, '\u{1f600}', false),
            // K is a K, by another number.
            ("K", '\u{212a}', true),
            ("\u{1112}\u{1161}", '\u{d558}', true),
            (" ", '\u{3000}', true),
            ("a", '\u{2009}', false),
            ("\u{2010}", '\u{2011}', true),
            ("-", '\u{2011}', false),
        ] {
            assert_eq!(of(font).makes(ch), makes, "{font:?} {ch:?}");
        }
    }

    #[test]
    fn a_fonts_characters_are_those_it_has_a_glyph_for() {
        let system = crate::font_system::machine_font_system();
        let fonts = system.db();
        for face in fonts.faces().take(20) {
            let Some(chars) = machine_chars(fonts, face.id) else {
                continue;
            };
            fonts.with_face_data(face.id, |file, index| {
                let font = FontRef::from_index(file, index).unwrap();
                for ch in (' '..'\u{3000}').step_by(7) {
                    let glyph = font.charmap().map(ch).filter(|glyph| glyph.to_u32() != 0);
                    assert_eq!(chars.has(ch), glyph.is_some(), "{ch:?}");
                }
            });
        }
    }
}
