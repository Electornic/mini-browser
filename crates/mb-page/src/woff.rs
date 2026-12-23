// The font in a `woff` or a `woff2` file (docs/font-family.md step 6b). `wuff`
// unpacks it. The file is whatever a site sent, so nothing in it is believed:
// not the sizes it gives, and not that unpacking it ends well.

use std::collections::HashSet;
use std::error::Error;
use std::panic::catch_unwind;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brotli_decompressor::{
    Allocator, BrotliDecompressStream, BrotliResult, BrotliState, SliceWrapper, SliceWrapperMut,
};
use flate2::{Decompress, FlushDecompress, Status};
use mb_render::font_system::hold;

/// The most that a font may unpack to. The big CJK ones have 20 to 30 MB.
const MAX_FONT: u64 = 32 * 1024 * 1024;

/// What is left of what the packed fonts of one document may cost, together.
/// Clones are the same room.
#[derive(Debug, Clone)]
pub(crate) struct Room(Arc<Mutex<Left>>);

#[derive(Debug)]
struct Left {
    /// What they may unpack to: they stay as long as the document does.
    bytes: u64,
    /// The time to do so. Real ones take a few milliseconds each, but a file
    /// can be made to take seconds.
    time: Duration,
}

impl Default for Room {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Left {
            bytes: 8 * MAX_FONT,
            time: Duration::from_secs(3),
        })))
    }
}

/// The font in `file`; the same file when it isn't a packed one. `None` for a
/// broken one, for one that unpacks to more than [`MAX_FONT`] or than there is
/// `room` for, and for a `woff2` with several fonts in it.
pub(crate) fn unpacked(file: Vec<u8>, room: &Room) -> Option<Vec<u8>> {
    let (tables, is_woff2) = match file.get(..4) {
        Some(b"wOFF") => (woff_tables(&file)?, false),
        Some(b"wOF2") => (woff2_tables(&file)?, true),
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
    // Held to the end: it takes a few times the font for a moment, so those of
    // a document go one after the other.
    let mut left = hold(&room.0);
    if left.time.is_zero() {
        return None;
    }
    left.bytes = left.bytes.checked_sub(size)?;
    let started = Instant::now();
    let until = started + left.time;
    let unpack = || {
        if is_woff2 {
            wuff::decompress_woff2_with_custom_brotli(&file, &mut |packed, size| {
                unpack_brotli(packed, size, until)
            })
        } else {
            wuff::decompress_woff1_with_custom_z(&file, &mut |packed, size| {
                unpack_zlib(packed, size, until)
            })
        }
    };
    // No broken file is known to panic it. One that does is a broken file.
    let font = catch_unwind(|| unpack().ok()).ok().flatten();
    left.time = left.time.saturating_sub(started.elapsed());
    font
}

/// How much is unpacked before looking at the clock. Files are made that take
/// two seconds for a megabyte.
const STEP: usize = 64 * 1024;

type Unpacked = Result<Vec<u8>, Box<dyn Error>>;

/// `packed`, which makes `size` bytes. Not the large windows that aren't in
/// the standard: they hold up to 1 GB of what was made, whatever the size.
fn unpack_brotli(packed: &[u8], size: usize, until: Instant) -> Unpacked {
    let mut state = BrotliState::new_strict(Heap, Heap, Heap);
    let mut made = vec![0; size];
    let (mut at, mut total) = (0, 0);
    for step in packed.chunks(STEP) {
        let result = BrotliDecompressStream(
            &mut step.len(),
            &mut 0,
            step,
            &mut (size - at),
            &mut at,
            &mut made,
            &mut total,
            &mut state,
        );
        match result {
            BrotliResult::NeedsMoreInput if Instant::now() < until => {}
            BrotliResult::ResultSuccess if at == size => return Ok(made),
            _ => break,
        }
    }
    Err("no brotli of that size, or too slow".into())
}

/// The same for the tables of a `woff`.
fn unpack_zlib(packed: &[u8], size: usize, until: Instant) -> Unpacked {
    let mut state = Decompress::new(true);
    // One more, or the end of the file wouldn't be read when it is full.
    let mut made = vec![0; size + 1];
    while Instant::now() < until {
        let (read, at) = (state.total_in() as usize, state.total_out() as usize);
        let step = &packed[read..packed.len().min(read + STEP)];
        let status = state.decompress(step, &mut made[at..], FlushDecompress::None)?;
        let moved = (read, at) != (state.total_in() as usize, state.total_out() as usize);
        match status {
            Status::StreamEnd if state.total_out() as usize == size => {
                made.truncate(size);
                return Ok(made);
            }
            Status::Ok if moved => {}
            _ => break,
        }
    }
    Err("no zlib of that size, or too slow".into())
}

/// Where the brotli decoder keeps what it needs.
struct Heap;

struct Cells<T>(Vec<T>);

impl<T> Default for Cells<T> {
    fn default() -> Self {
        Cells(Vec::new())
    }
}

impl<T> SliceWrapper<T> for Cells<T> {
    fn slice(&self) -> &[T] {
        &self.0
    }
}

impl<T> SliceWrapperMut<T> for Cells<T> {
    fn slice_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T: Clone + Default> Allocator<T> for Heap {
    type AllocatedMemory = Cells<T>;

    fn alloc_cell(&mut self, len: usize) -> Cells<T> {
        Cells(vec![T::default(); len])
    }

    fn free_cell(&mut self, _: Cells<T>) {}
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
    (0..count).map(table).collect()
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

    use super::*;

    fn unpacked(file: Vec<u8>) -> Option<Vec<u8>> {
        super::unpacked(file, &Room::default())
    }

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

    #[test]
    fn the_fonts_of_a_document_share_their_room() {
        // The bigger number of the two in the list counts: 44 bytes of `glyf`
        // for the 20 that it says it makes, and 6 of `loca` for none.
        let sizes: Vec<_> = woff2_tables(WOFF2)
            .unwrap()
            .iter()
            .map(|t| t.size)
            .collect();
        assert_eq!(sizes, [96, 80, 44, 54, 36, 8, 6, 32, 207, 32, 146]);
        let size = u64::from(sizes.iter().sum::<u32>());
        let room = |bytes, time| Room(Arc::new(Mutex::new(Left { bytes, time })));
        let second = Duration::from_secs(1);
        let small = room(2 * size - 1, second);
        assert!(super::unpacked(WOFF2.to_vec(), &small).is_some());
        assert!(hold(&small.0).time < second);
        assert!(super::unpacked(WOFF2.to_vec(), &small.clone()).is_none());
        assert!(super::unpacked(FONT.to_vec(), &small).is_some());
    }

    #[test]
    fn unpacking_stops_when_its_time_is_over() {
        // More than one step, packed as it is.
        let data = vec![7; 5 * 65_536];
        let blocks = data.chunks(65_536);
        let brotli = blocks.clone().enumerate().flat_map(|(k, block)| {
            let head = (0xffff_u32 << 3 | 1 << 19) << u32::from(k == 0);
            [&head.to_le_bytes()[..3], block].concat()
        });
        let brotli: Vec<u8> = brotli.chain([3]).collect();
        let zlib = blocks.flat_map(|block| {
            let (one, two) = block.split_at(32_768);
            let stored = |part| [&[0, 0, 0x80, 0xff, 0x7f][..], part].concat();
            [stored(one), stored(two)].concat()
        });
        let sum = data.iter().fold((1, 0), |(a, b), byte| {
            let a = (a + u32::from(*byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        let sum = (sum.1 << 16 | sum.0).to_be_bytes();
        let zlib = [0x78, 1]
            .into_iter()
            .chain(zlib)
            .chain([1, 0, 0, 0xff, 0xff]);
        let zlib: Vec<u8> = zlib.chain(sum).collect();
        let (now, later) = (Instant::now(), Instant::now() + Duration::from_secs(60));
        type Unpack = fn(&[u8], usize, Instant) -> Unpacked;
        for (unpack, packed) in [(unpack_brotli as Unpack, &brotli), (unpack_zlib, &zlib)] {
            assert_eq!(unpack(packed, data.len(), later).unwrap(), data);
            assert!(unpack(packed, data.len(), now).is_err());
            for size in [0, data.len() - 1, data.len() + 1] {
                assert!(unpack(packed, size, later).is_err());
            }
            assert!(unpack(&packed[..packed.len() - 5], data.len(), later).is_err());
        }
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
            file
        };
        let alone = |file: &[u8]| {
            let later = Instant::now() + Duration::from_secs(60);
            wuff::decompress_woff2_with_custom_brotli(file, &mut |packed, size| {
                unpack_brotli(packed, size, later)
            })
            .is_ok()
        };
        assert!(unpacked(file(11, &[0, 1, 0, 0], &[list], brotli)).is_some());
        // Several fonts, each of which can bring its own of the tables that
        // `wuff` makes longer. Here it is one, without glyphs.
        let fonts = [0, 1, 0, 0, 1, 9, 0, 1, 0, 0, 0, 1, 3, 4, 5, 7, 8, 9, 10];
        let several = file(11, b"ttcf", &[list, &fonts], brotli);
        assert!(alone(&several) && unpacked(several).is_none());
        // A table twice, once by its number.
        let twice = file(13, &[0, 1, 0, 0], &[list, &[8, 0, 63], b"cvt \0"], brotli);
        assert!(alone(&twice) && unpacked(twice).is_none());
        // The brotli with large windows.
        let size = (739 - 4 - 1) as u64;
        let head = (0x11 | 24 << 8 | size << 17 | 1 << 33).to_le_bytes();
        let other = [&head[..5], &brotli[3..]].concat();
        assert!(unpacked(file(11, &[0, 1, 0, 0], &[list], &other)).is_none());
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
