// The font in a `woff` or a `woff2` file (docs/font-family.md step 6b). `wuff`
// unpacks it. The file is whatever a site sent, so nothing in it is believed:
// not the sizes it gives, and not that unpacking it ends well.

use std::collections::HashSet;
use std::panic::catch_unwind;
use std::sync::{Mutex, PoisonError};

/// The most that a font may unpack to. The big CJK ones have 20 to 30 MB.
const MAX_FONT: u64 = 32 * 1024 * 1024;

/// The font in `file`; the same file when it isn't a packed one. `None` for a
/// broken one, for one that unpacks to more than [`MAX_FONT`], and for a
/// `woff2` with several fonts in it.
pub(crate) fn unpacked(file: Vec<u8>) -> Option<Vec<u8>> {
    let unpack: fn(&[u8]) -> _;
    let tables = match file.get(..4) {
        Some(b"wOFF") => {
            unpack = wuff::decompress_woff1;
            woff_tables(&file)?
        }
        Some(b"wOF2") => {
            unpack = wuff::decompress_woff2;
            woff2_tables(&file)?
        }
        _ => return Some(file),
    };
    // `wuff` makes room for what a table says it has before it looks at it,
    // and puts one that is there many times into the font as often.
    let mut seen = HashSet::new();
    let mut size = 0;
    for table in tables {
        size += u64::from(table.size);
        if size > MAX_FONT || !seen.insert(table.tag) {
            return None;
        }
    }
    // It takes a few times the font for a moment: one after the other.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // No broken file is known to panic it. One that does is a broken file.
    let font = catch_unwind(|| unpack(&file).ok()).ok().flatten();
    font.filter(|font| font.len() as u64 <= MAX_FONT)
}

struct Table {
    tag: [u8; 4],
    /// In the file or in the font, whichever is more.
    size: u32,
}

fn bytes<const N: usize>(file: &[u8], at: usize) -> Option<[u8; N]> {
    file.get(at..at + N)?.try_into().ok()
}

fn woff_tables(file: &[u8]) -> Option<Vec<Table>> {
    let count = usize::from(u16::from_be_bytes(bytes(file, 12)?));
    let table = |k| {
        let at = 44 + 20 * k;
        let size = |at| Some(u32::from_be_bytes(bytes(file, at)?));
        let (packed, size) = (size(at + 8)?, size(at + 12)?);
        // A table that doesn't get smaller is in the file as it is.
        (packed <= size).then_some(Table {
            tag: bytes(file, at)?,
            size,
        })
    };
    (0..count).map(table).collect()
}

/// <https://www.w3.org/TR/WOFF2/#table_dir_format>
fn woff2_tables(file: &[u8]) -> Option<Vec<Table>> {
    if &bytes(file, 4)? == b"ttcf" {
        return None;
    }
    let count = usize::from(u16::from_be_bytes(bytes(file, 12)?));
    let mut at = 48;
    let table = |_| {
        let [flags] = bytes(file, at)?;
        at += 1;
        let tag = match usize::from(flags & 63) {
            63 => {
                at += 4;
                bytes(file, at - 4)?
            }
            number => bytes(TAGS, 4 * number)?,
        };
        let size = base128(file, &mut at)?;
        let packed = if (flags >> 6 == 0) == [b"glyf", b"loca"].contains(&&tag) {
            base128(file, &mut at)?
        } else {
            size
        };
        Some(Table {
            tag,
            size: size.max(packed),
        })
    };
    let tables = (0..count).map(table).collect();
    // What follows is brotli. `wuff` also takes one of its kinds that isn't in
    // the standard, which holds up to 1 GB of what it made while it unpacks.
    let [window] = bytes(file, at)?;
    if window & 127 == 0x11 { None } else { tables }
}

/// The tables that a `woff2` calls by number, from 0 on.
const TAGS: &[u8] = b"cmapheadhheahmtxmaxpnameOS/2postcvt fpgmglyflocaprepCFF VORGEBDT\
    EBLCgasphdmxkernLTSHPCLTVDMXvheavmtxBASEGDEFGPOSGSUBEBSCJSTFMATH\
    CBDTCBLCCOLRCPALSVG sbixacntavarbdatblocbslncvarfdscfeatfmtxfvar\
    gvarhstyjustlcarmortmorxopbdproptrakZapfSilfGlatGlocFeatSill";

/// A number in groups of seven bits, all but the last with the eighth set.
fn base128(file: &[u8], at: &mut usize) -> Option<u32> {
    let mut number = 0_u32;
    for _ in 0..5 {
        let [byte] = bytes(file, *at)?;
        *at += 1;
        if number >> 25 != 0 {
            return None;
        }
        number = number << 7 | u32::from(byte & 127);
        if byte < 128 {
            return Some(number);
        }
    }
    None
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
        // A table that is in the file as it is, but longer than it says, and
        // one that is there many times: each comes to 20 times the square of
        // how many there are.
        let tables = |count: u32, table: &dyn Fn(u32) -> [u32; 5]| {
            let length = 44 + 20 * count;
            let mut file = [b"wOFF\0\x01\0\0", &length.to_be_bytes()[..]].concat();
            file.extend((count as u16).to_be_bytes());
            file.resize(44, 0);
            for number in (0..count).flat_map(table) {
                file.extend(number.to_be_bytes());
            }
            unpacked(file)
        };
        assert!(tables(1, &|_| [1, 44, 20, 20, 0]).is_some());
        assert!(tables(1, &|_| [1, 44, 20, 0, 0]).is_none());
        assert!(tables(2, &|k| [k, 44, 20, 20, 0]).is_some());
        assert!(tables(2, &|_| [1, 44, 20, 20, 0]).is_none());
        assert!(tables(20_000, &|k| [k, 0, 400_000, 400_000, 0]).is_none());
        // None of them made room for what they said.
        assert!(started.elapsed().as_secs() < 5);
    }

    /// Files that `wuff` unpacks, but only with more than they are worth.
    #[test]
    fn a_woff2_that_makes_much_of_little_is_no_font() {
        // The list of tables ends at 118. The brotli after it is three bytes,
        // the tables as they are, and one more.
        let (list, brotli) = (&WOFF2[48..118], &WOFF2[118..118 + 739]);
        let file = |tables: u8, flavor: &[u8], list: &[&[u8]], brotli: &[u8]| {
            let list = list.concat();
            let length = (48 + list.len() + brotli.len()).next_multiple_of(4);
            let mut file = [
                b"wOF2",
                flavor,
                &(length as u32).to_be_bytes(),
                &[0, tables],
            ]
            .concat();
            file.extend(&WOFF2[14..20]);
            file.extend((brotli.len() as u32).to_be_bytes());
            file.extend(&WOFF2[24..48]);
            file.extend([&list, brotli].concat());
            file.resize(length, 0);
            assert!(wuff::decompress_woff2(&file).is_ok());
            unpacked(file)
        };
        assert!(file(11, &[0, 1, 0, 0], &[list], brotli).is_some());
        // Several fonts, each of which can bring its own of the tables that
        // `wuff` makes longer. Here it is one, without glyphs.
        let fonts = [0, 1, 0, 0, 1, 9, 0, 1, 0, 0, 0, 1, 3, 4, 5, 7, 8, 9, 10];
        assert!(file(11, b"ttcf", &[list, &fonts], brotli).is_none());
        // A table twice, once by its number.
        assert!(file(13, &[0, 1, 0, 0], &[list, &[8, 0, 63], b"cvt \0"], brotli).is_none());
        // The other brotli, with the least that it can hold: 16 MB.
        let size = (739 - 4 - 1) as u64;
        let head = (0x11 | 24 << 8 | size << 17 | 1 << 33).to_le_bytes();
        let other = [&head[..5], &brotli[3..]].concat();
        assert!(file(11, &[0, 1, 0, 0], &[list], &other).is_none());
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
