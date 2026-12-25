// Which characters a font file has (docs/font-family.md step 6a).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::fontdb::{Database, ID};
use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::skrifa::raw::tables::{colr::Colr, glyf::Glyf, glyf::Glyph, loca::Loca};
use cosmic_text::skrifa::{FontRef, GlyphId, MetadataProvider};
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
        let paints = Paints::of(&font);
        let is_blank = |glyph| paints.as_ref().is_some_and(|paints| paints.is_blank(glyph));
        let mut chars: Vec<u32> = mappings(&font)
            .filter(|(_, glyph)| !is_blank(*glyph))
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

/// The characters of a font that it has a glyph for. No more than there are
/// characters: a map that goes over them again and again would never end.
fn mappings<'a>(font: &FontRef<'a>) -> impl Iterator<Item = (u32, GlyphId)> + 'a {
    let all = font.charmap().mappings().take(char::MAX as usize + 1);
    all.filter(|(_, glyph)| glyph.to_u32() != 0)
}

/// A font with the second kind of `COLR` table, as Google's Noto Color Emoji.
/// swash knows the first kind only, and draws the plain outline of a glyph
/// that has just the second: often none, or a line that says how big it is.
struct Paints<'a> {
    colr: Colr<'a>,
    outlines: (Loca<'a>, Glyf<'a>),
}

impl<'a> Paints<'a> {
    fn of(font: &FontRef<'a>) -> Option<Self> {
        let colr = font.colr().ok()?;
        colr.base_glyph_list()?.ok()?;
        // Its pictures are drawn.
        if font.sbix().is_ok() || font.cbdt().is_ok() {
            return None;
        }
        let outlines = (font.loca(None).ok()?, font.glyf().ok()?);
        Some(Paints { colr, outlines })
    }

    /// Whether anything comes out for `glyph`. By how its outline starts: to
    /// draw one takes as long, and as much, as the file says.
    fn draws(&self, glyph: GlyphId) -> bool {
        if matches!(self.colr.v0_base_glyph(glyph), Ok(Some(_))) {
            return true;
        }
        let (loca, glyf) = &self.outlines;
        match loca.get_glyf(glyph, glyf) {
            Ok(Some(Glyph::Simple(outline))) => match outline.number_of_contours() {
                0 => false,
                1 => outline.num_points() > 2,
                _ => true,
            },
            Ok(Some(Glyph::Composite(_))) => true,
            Ok(None) | Err(_) => false,
        }
    }

    fn is_blank(&self, glyph: GlyphId) -> bool {
        let is_painted = || {
            let list = self.colr.base_glyph_list()?.ok()?;
            let painted = list.base_glyph_paint_records();
            let of = |at: &GlyphId| painted.binary_search_by_key(at, |one| one.glyph_id().into());
            of(&glyph).ok()
        };
        is_painted().is_some() && !self.draws(glyph)
    }
}

/// Whether swash draws any character of the font in `file`: none of one whose
/// characters are all of the second kind of `COLR`.
pub(crate) fn draws_any(file: &[u8]) -> bool {
    let Ok(font) = FontRef::from_index(file, 0) else {
        return false;
    };
    let Some(paints) = Paints::of(&font) else {
        return true;
    };
    mappings(&font).any(|(_, glyph)| paints.draws(glyph))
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

    /// A font whose glyphs, from 1 on, are `outlines`, for `a`, `b` and so on.
    /// The second kind of `COLR` paints those in `painted`; the first, `flat`.
    fn font(outlines: &[Vec<u8>], painted: &[u16], flat: &[u16]) -> Vec<u8> {
        let words = |words: &[u16]| words.iter().flat_map(|w| w.to_be_bytes()).collect();
        let longs = |longs: &[u32]| longs.iter().flat_map(|l| l.to_be_bytes()).collect();
        let bytes = |parts: &[Vec<u8>]| parts.concat();
        let count = outlines.len() as u32;
        let mut ends = vec![0, 0];
        for outline in outlines {
            ends.push(ends[ends.len() - 1] + outline.len() as u32);
        }
        let mut head = vec![0; 54];
        (head[18], head[51]) = (4, 1);
        let mut hhea = vec![0; 36];
        hhea[35] = 1;
        let list = painted.len() as u32;
        let paint = 4 + list * 6;
        let paints = painted.iter().map(|glyph| {
            let record: [Vec<u8>; 2] = [words(&[*glyph]), longs(&[paint])];
            record.concat()
        });
        let flats = flat.iter().map(|glyph| words(&[*glyph, 0, 1]));
        let colr = bytes(&[
            words(&[1, flat.len() as u16]),
            longs(&[34, 34 + flat.len() as u32 * 6]),
            words(&[1]),
            longs(&[38 + flat.len() as u32 * 6, 0, 0, 0, 0]),
            flats.collect::<Vec<Vec<u8>>>().concat(),
            words(&[1, 0]),
            longs(&[list]),
            paints.collect::<Vec<_>>().concat(),
            vec![2, 0, 0, 0x40, 0],
        ]);
        let cmap = bytes(&[
            words(&[0, 1, 3, 10]),
            longs(&[12]),
            words(&[12, 0]),
            longs(&[28, 0, 1, u32::from('a'), u32::from('a') + count - 1, 1]),
        ]);
        let tables: [(&[u8], Vec<u8>); 8] = [
            (b"COLR", colr),
            (b"cmap", cmap),
            (b"glyf", outlines.concat()),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", vec![0; 4 + 2 * count as usize]),
            (b"loca", longs(&ends)),
            (
                b"maxp",
                bytes(&[longs(&[0x5000]), words(&[count as u16 + 1])]),
            ),
        ];
        let (mut file, mut body): (Vec<u8>, Vec<u8>) = (words(&[1, 0, 8, 0, 0, 0]), Vec::new());
        for (tag, table) in tables {
            let at = 12 + 16 * 8 + body.len() as u32;
            file.extend(tag);
            file.extend::<Vec<u8>>(longs(&[0, at, table.len() as u32]));
            body.extend(table);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        file.extend(body);
        file
    }

    /// An outline of one line that comes back to each of its points.
    fn contour(points: u16) -> Vec<u8> {
        let mut outline = vec![0, 1, 0, 0, 0, 0, 0, 1, 0, 1];
        outline.extend((points - 1).to_be_bytes());
        outline.extend([0, 0]);
        // Points in the place of the one before, 256 to a pair of bytes.
        outline.extend([0x39, 0xff].repeat(usize::from(points).div_ceil(256)));
        outline.resize(outline.len().next_multiple_of(4), 0);
        outline
    }

    #[test]
    fn a_glyph_that_is_only_painted_is_none() {
        let (none, line, shape) = (Vec::new(), contour(2), contour(3));
        for (outlines, painted, flat, has) in [
            // Plain outlines are drawn, painted or not.
            ([&shape, &shape, &shape], &[1, 2][..], &[][..], "abc"),
            ([&shape, &line, &shape], &[2], &[], "ac"),
            ([&none, &shape, &line], &[1, 3], &[], "b"),
            // So is the first kind of `COLR`.
            ([&none, &none, &shape], &[1, 2], &[2], "bc"),
            // A space is no paint.
            ([&shape, &none, &line], &[3], &[], "ab"),
            ([&none, &line, &none], &[2], &[], ""),
            ([&none, &line, &none], &[1, 2, 3], &[], ""),
        ] {
            let file = font(&outlines.map(Vec::clone), painted, flat);
            assert_eq!(draws_any(&file), !has.is_empty(), "{has:?}");
            let chars = Chars::read(&file, 0).unwrap();
            if !has.is_empty() {
                let found: String = ('a'..='c').filter(|ch| chars.has(*ch)).collect();
                assert_eq!(found, has);
            }
        }
    }

    #[test]
    fn a_painted_glyph_is_not_drawn_to_look_at_it() {
        // Each of 200 of the next: 8 million times 65,535 points.
        let many = |glyph: u8| {
            let mut outline = vec![0xff, 0xff, 0, 0, 0, 0, 0, 1, 0, 1];
            for k in 0..200 {
                outline.extend([0, if k < 199 { 0x22 } else { 2 }, 0, glyph, 0, 0]);
            }
            outline.resize(outline.len().next_multiple_of(4), 0);
            outline
        };
        let file = font(&[many(2), many(3), many(4), contour(u16::MAX)], &[1], &[]);
        assert!(draws_any(&file));
        assert!(Chars::read(&file, 0).unwrap().has('a'));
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
