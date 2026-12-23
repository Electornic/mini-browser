// The font in a `woff` or a `woff2` file (docs/font-family.md step 6b). `wuff`
// unpacks it. The file is whatever a site sent, so nothing in it is believed:
// not the sizes it gives, and not that unpacking it ends well.

use std::panic::catch_unwind;

/// The most that a font may unpack to. The big CJK ones have 20 to 30 MB.
const MAX_FONT: usize = 64 * 1024 * 1024;

/// The font in `file`; the same file when it isn't a packed one. `None` for a
/// broken one, and for one that unpacks to more than [`MAX_FONT`].
pub(crate) fn unpacked(file: Vec<u8>) -> Option<Vec<u8>> {
    let unpack = match file.get(..4) {
        Some(b"wOFF") if tables_size(&file)? <= MAX_FONT as u64 => wuff::decompress_woff1,
        Some(b"wOFF") => return None,
        // `wuff` itself goes no further than 100 times the file and 128 MB.
        Some(b"wOF2") => wuff::decompress_woff2,
        _ => return Some(file),
    };
    // No broken file is known to panic it. One that does is a broken file.
    let font = catch_unwind(|| unpack(&file).ok()).ok().flatten();
    font.filter(|font| font.len() <= MAX_FONT)
}

/// What the tables of a `woff` say they unpack to. `wuff` makes room for as
/// much before it looks at them: up to 4 GB for each.
fn tables_size(file: &[u8]) -> Option<u64> {
    let tables = u16::from_be_bytes(file.get(12..14)?.try_into().ok()?);
    let sizes = (0..usize::from(tables)).map(|k| {
        let at = 44 + 20 * k + 12;
        let size = file.get(at..at + 4)?.try_into().ok()?;
        Some(u64::from(u32::from_be_bytes(size)))
    });
    sizes.sum()
}

#[cfg(test)]
mod tests {
    use mb_render::font_system::reads_font;
    use std::sync::Arc;

    use super::*;

    const FONT: &[u8] = include_bytes!("../tests/fixtures/picture-font.ttf");
    /// [`FONT`] packed; the tables of the first with zlib, `glyf` and `loca`
    /// of the second in the form of their own that `woff2` has for them.
    const WOFF: &[u8] = include_bytes!("../tests/fixtures/picture-font.woff");
    const WOFF2: &[u8] = include_bytes!("../tests/fixtures/picture-font.woff2");

    fn table<'a>(font: &'a [u8], tag: &[u8]) -> &'a [u8] {
        let u32_at = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
        let mut entries = (12..).step_by(16).take(font[5].into());
        let entry = entries.find(|at| &font[*at..at + 4] == tag).unwrap();
        &font[u32_at(entry + 8)..][..u32_at(entry + 12)]
    }

    #[test]
    fn a_packed_font_is_the_font_in_it() {
        for packed in [WOFF, WOFF2] {
            let font = unpacked(packed.to_vec()).unwrap();
            for tag in [b"cmap", b"hmtx", b"maxp", b"name", b"sbix", b"loca"] {
                if tag != b"loca" || packed == WOFF {
                    assert_eq!(table(&font, tag), table(FONT, tag));
                }
            }
            assert!(reads_font(&Arc::new(font)));
        }
        // What isn't packed is left alone, a font or not.
        for file in [FONT, b"<html>", b"", b"wOF"] {
            assert_eq!(unpacked(file.to_vec()).unwrap(), file);
        }
    }

    #[test]
    fn a_file_that_breaks_off_is_no_font() {
        for packed in [WOFF, WOFF2] {
            for end in 4..packed.len() {
                let mut file = packed[..end].to_vec();
                // (The last byte only fills up.)
                assert!(unpacked(file.clone()).is_none() || end + 4 > packed.len());
                // The same, but the file says that this is all of it.
                if end >= 12 {
                    file[8..12].copy_from_slice(&(end as u32).to_be_bytes());
                    let _ = unpacked(file);
                }
            }
        }
    }

    #[test]
    fn a_file_that_lies_about_its_sizes_is_no_font() {
        let started = std::time::Instant::now();
        let sizes = [0xffff_ffff_u32, 0x7fff_ffff, 0x1000_0000, 70 << 20];
        for size in sizes {
            for table in 0..usize::from(WOFF[13]) {
                let mut file = WOFF.to_vec();
                let at = 44 + 20 * table + 12;
                file[at..at + 4].copy_from_slice(&size.to_be_bytes());
                assert!(unpacked(file).is_none());
            }
        }
        // In a `woff2` a size is written in groups of seven bits.
        let mut lies = 0;
        for at in 48..WOFF2.len().min(48 + 11 * 8) {
            for size in [
                &[0x8f, 0xff, 0xff, 0xff, 0x7f][..],
                &[0x84, 0x80, 0x80, 0x00],
            ] {
                let mut file = WOFF2.to_vec();
                file.splice(at..=at, size.iter().copied());
                while !file.len().is_multiple_of(4) {
                    file.push(0);
                }
                let length = file.len() as u32;
                file[8..12].copy_from_slice(&length.to_be_bytes());
                lies += usize::from(unpacked(file).is_none());
            }
        }
        assert!(lies > 100, "{lies}");
        // None of them made room for what they said.
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn a_file_with_wrong_bytes_does_no_harm() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize % below
        };
        for round in 0..20_000 {
            let mut file = if round % 2 == 0 { WOFF } else { WOFF2 }.to_vec();
            for _ in 0..=random(4) {
                let at = 4 + random(file.len() - 4);
                file[at] = [0, 0x7f, 0xff, random(256) as u8][random(4)];
            }
            if let Some(font) = unpacked(file) {
                reads_font(&Arc::new(font));
            }
        }
    }
}
