// Which characters a font file has (docs/font-family.md step 6a).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::fontdb::{Database, ID};
use cosmic_text::skrifa::{FontRef, MetadataProvider};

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
        let mut chars: Vec<u32> = map
            .mappings()
            .filter(|(_, glyph)| glyph.to_u32() != 0)
            .flat_map(|(ch, _)| {
                let low = (old && (0xf000..=0xf0ff).contains(&ch)).then(|| ch - 0xf000);
                [Some(ch), low].into_iter().flatten()
            })
            .collect();
        chars.sort_unstable();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for ch in chars {
            match ranges.last_mut() {
                Some((_, last)) if ch <= *last + 1 => *last = ch,
                _ => ranges.push((ch, ch)),
            }
        }
        Some(Chars(ranges))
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
