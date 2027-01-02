use super::*;

// --------------------------------------------- D2: image byte fuzzing ----

/// docs/compat-round3.md D2: image bytes are untrusted input too. Cheap and
/// structured rather than coverage-guided: the risk worth hunting is a
/// header that *claims* a size (an SVG `width="1e9"`, a PNG IHDR of
/// 2^31 × 2^31) and gets an allocation — an abort, not a panic — or a
/// decode that takes seconds. The raster decoders themselves are the
/// `image` crate's (fuzzed upstream); this checks our glue and its limits.
fn image_case(seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed ^ 0x1_3A6E);
    let is_svg = rng.below(6) < 2;
    let mut bytes = match rng.below(6) {
        _ if is_svg => svg_bytes(&mut rng),
        2 => png_bytes(&mut rng),
        3 => {
            let mut b = b"GIF89a".to_vec();
            b.extend(odd_u16(&mut rng).to_le_bytes());
            b.extend(odd_u16(&mut rng).to_le_bytes());
            b.push(*rng.pick(&[0x00, 0x80, 0xF7, 0xFF]));
            b
        }
        4 => {
            let mut b = b"BM".to_vec();
            b.extend([0u8; 12]);
            b.extend(40u32.to_le_bytes());
            b.extend((odd_u32(&mut rng) as i32).to_le_bytes());
            b.extend((odd_u32(&mut rng) as i32).to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend((*rng.pick(&[1u16, 4, 8, 16, 24, 32, 0, 65535])).to_le_bytes());
            b
        }
        _ => {
            let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
            b.extend(odd_u16(&mut rng).to_be_bytes());
            b.extend(odd_u16(&mut rng).to_be_bytes());
            b.push(3);
            b
        }
    };
    // Noise: random tail, truncation, or a few flipped bytes. Rarer for
    // SVG, where any noise mostly just makes the XML invalid.
    let noise = if is_svg && rng.chance(75) {
        3
    } else {
        rng.below(4)
    };
    add_noise(&mut rng, &mut bytes, noise);
    bytes
}

/// Noise kind `noise` on `bytes`: 0 a random tail, 1 truncation, 2 a few
/// flipped bits, anything else none.
fn add_noise(rng: &mut Rng, bytes: &mut Vec<u8>, noise: usize) {
    match noise {
        0 => {
            for _ in 0..rng.range(0, 256) {
                bytes.push(rng.next() as u8);
            }
        }
        1 => {
            let keep = rng.range(0, bytes.len());
            bytes.truncate(keep);
        }
        2 if !bytes.is_empty() => {
            for _ in 0..rng.range(1, 4) {
                let i = rng.below(bytes.len());
                bytes[i] ^= 1 << rng.below(8);
            }
        }
        _ => {}
    }
}

/// A WebP input (the `image-webp` decoder, behind our budget): a real
/// tiny lossy or lossless file, or a header built to claim odd sizes and
/// features (lossless, lossy, extended with animation/alpha flags and
/// frames) — then the same noise as [`image_case`].
fn webp_case(seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed ^ 0x3EB9);
    let mut bytes = match rng.below(5) {
        0 => LOSSY_WEBP.to_vec(),
        1 => LOSSLESS_WEBP.to_vec(),
        2 => {
            let size = |rng: &mut Rng| *rng.pick(&[0u32, 1, 2, 255, 4096, 16383]);
            let bits = size(&mut rng) | (size(&mut rng) << 14) | ((rng.below(2) as u32) << 28);
            let mut data = vec![0x2F];
            data.extend(bits.to_le_bytes());
            junk(&mut rng, &mut data);
            webp_file(&[(b"VP8L", data)])
        }
        3 => {
            let mut data = vec![*rng.pick(&[0x00, 0x10, 0xB0]), 0x03, 0x00, 0x9D, 0x01, 0x2A];
            data.extend(odd_u16(&mut rng).to_le_bytes());
            data.extend(odd_u16(&mut rng).to_le_bytes());
            junk(&mut rng, &mut data);
            webp_file(&[(b"VP8 ", data)])
        }
        _ => {
            let canvas = |rng: &mut Rng| {
                let [a, b, c, _] = rng
                    .pick(&[0u32, 1, 255, 16383, 1 << 20, 0xFF_FFFF])
                    .to_le_bytes();
                [a, b, c]
            };
            let mut vp8x = vec![*rng.pick(&[0x00, 0x02, 0x10, 0x12, 0x3E]), 0, 0, 0];
            vp8x.extend(canvas(&mut rng));
            vp8x.extend(canvas(&mut rng));
            let mut chunks = vec![(b"VP8X", vp8x)];
            for _ in 0..rng.range(0, 4) {
                let fourcc = *rng.pick(&[b"ANIM", b"ANMF", b"ALPH", b"VP8L", b"VP8 ", b"ICCP"]);
                let mut data = Vec::new();
                if fourcc == b"ANMF" {
                    for _ in 0..5 {
                        data.extend(canvas(&mut rng));
                    }
                    data.push(rng.next() as u8);
                    data.extend(&LOSSLESS_WEBP[12..]);
                }
                junk(&mut rng, &mut data);
                chunks.push((fourcc, data));
            }
            webp_file(&chunks)
        }
    };
    let noise = rng.below(4);
    add_noise(&mut rng, &mut bytes, noise);
    bytes
}

/// Up to 64 random bytes onto `data`.
fn junk(rng: &mut Rng, data: &mut Vec<u8>) {
    for _ in 0..rng.range(0, 64) {
        data.push(rng.next() as u8);
    }
}

/// RIFF `chunks` as a WebP file, each chunk padded to even.
fn webp_file(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    for (fourcc, data) in chunks {
        body.extend(*fourcc);
        body.extend((data.len() as u32).to_le_bytes());
        body.extend(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend((body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

/// An 8×8 lossy WebP (`VP8 `), made for these tests (libwebp via Pillow).
const LOSSY_WEBP: &[u8] = &[
    0x52, 0x49, 0x46, 0x46, 0x62, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x20,
    0x56, 0x00, 0x00, 0x00, 0xB0, 0x03, 0x00, 0x9D, 0x01, 0x2A, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00,
    0x00, 0x25, 0xA8, 0x02, 0x74, 0xBA, 0x01, 0xF8, 0x01, 0xFA, 0x81, 0xFC, 0x02, 0x94, 0x07, 0xE0,
    0x05, 0x77, 0xFE, 0xE0, 0x00, 0x23, 0x03, 0xB9, 0x59, 0x80, 0x00, 0xFE, 0xFF, 0xFE, 0xC1, 0x1B,
    0xFF, 0xF4, 0x28, 0x46, 0x17, 0xFF, 0x95, 0x83, 0x93, 0x17, 0xAB, 0x9F, 0x72, 0x1C, 0xD7, 0x3B,
    0xF9, 0x39, 0x0C, 0x5F, 0xFF, 0xC6, 0x1B, 0x7F, 0xFD, 0xAB, 0x26, 0x48, 0xBB, 0xC8, 0x95, 0xCF,
    0x5F, 0x8D, 0x3E, 0x7A, 0x9E, 0xDF, 0xFB, 0x42, 0x00, 0x00,
];

/// A 3×2 lossless WebP with alpha (`VP8L`), made like [`LOSSY_WEBP`].
const LOSSLESS_WEBP: &[u8] = &[
    0x52, 0x49, 0x46, 0x46, 0x22, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x4C,
    0x16, 0x00, 0x00, 0x00, 0x2F, 0x02, 0x40, 0x00, 0x10, 0x0F, 0x30, 0xC8, 0x5F, 0xF8, 0x1F, 0x8F,
    0x07, 0xFE, 0x87, 0x16, 0x6E, 0x70, 0x10, 0xD1, 0xFF, 0x10,
];

fn odd_u16(rng: &mut Rng) -> u16 {
    *rng.pick(&[0, 1, 2, 255, 4096, 32767, 65535])
}

fn odd_u32(rng: &mut Rng) -> u32 {
    *rng.pick(&[
        0,
        1,
        3,
        4096,
        65535,
        1 << 20,
        0x7FFF_FFFF,
        0x8000_0000,
        u32::MAX,
    ])
}

fn svg_bytes(rng: &mut Rng) -> Vec<u8> {
    const SIZES: &[&str] = &[
        "1", "16.5", "4097", "50000", "1e9", "3e38", "1e39", "1", "16", "300", "0", "-1", "100%",
        "NaN", "abc",
    ];
    const BODIES: &[&str] = &[
        "",
        "<rect width=\"100%\" height=\"100%\" fill=\"red\"/>",
        "<circle r=\"1e30\" stroke-width=\"1e30\" stroke=\"blue\"/>",
        "<g transform=\"scale(1e30) rotate(1e9)\"><rect width=\"1\" height=\"1\"/></g>",
        "<path d=\"M0 0 L1e39 1e39 Z M NaN 1 C\"/>",
        "<filter id=\"f\"><feGaussianBlur stdDeviation=\"1e6\"/></filter><rect width=\"9\" height=\"9\" filter=\"url(#f)\"/>",
        "<use href=\"#u\" id=\"u\"/>",
        "<text font-size=\"1e9\">안녕</text>",
        "<image width=\"1e9\" height=\"1e9\" href=\"data:image/png;base64,AAAA\"/>",
    ];
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}</svg>",
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(BODIES)
    )
    .into_bytes()
}

/// A PNG signature + IHDR with odd dimensions and a *correct* CRC (so the
/// decoder gets as far as the size check) + a junk IDAT.
fn png_bytes(rng: &mut Rng) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend(odd_u32(rng).to_be_bytes());
    ihdr.extend(odd_u32(rng).to_be_bytes());
    ihdr.push(*rng.pick(&[1, 8, 16]));
    ihdr.push(*rng.pick(&[0, 2, 3, 4, 6]));
    ihdr.extend([0, 0, *rng.pick(&[0, 1])]);
    push_chunk(&mut b, &ihdr);
    let mut idat = b"IDAT".to_vec();
    idat.extend([0x78, 0x9C]);
    for _ in 0..rng.range(0, 64) {
        idat.push(rng.next() as u8);
    }
    push_chunk(&mut b, &idat);
    push_chunk(&mut b, b"IEND");
    b
}

fn push_chunk(out: &mut Vec<u8>, type_and_data: &[u8]) {
    out.extend(((type_and_data.len() - 4) as u32).to_be_bytes());
    out.extend(type_and_data);
    out.extend(crc32(type_and_data).to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// One image case on a capped thread: panic, time, and the decoded
/// buffer's consistency.
/// Ok(Some(size)) = decoded, Ok(None) = rejected cleanly.
type ImageVerdict = Result<Option<(usize, usize)>, Failure>;

fn judge_image(case: fn(u64) -> Vec<u8>, seed: u64, cap: Duration) -> (ImageVerdict, Duration) {
    let bytes = case(seed);
    // An abort (allocation failure, a panic that can't unwind) kills the
    // process before any report: `MB_FUZZ_DUMP=1` prints each input first.
    if std::env::var_os("MB_FUZZ_DUMP").is_some() {
        eprintln!(
            "[fuzz] image seed {seed}: {:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let url = mb_dom::url::Url::parse("http://fuzz.test/i").expect("static url");
        let outcome = quietly(|| mb_dom::resource::decode_image(url, &bytes));
        let verdict = match outcome {
            Err(payload) => Err(Failure {
                kind: Kind::Panic,
                detail: format!(
                    "{} — bytes {:?}",
                    panic_message(payload.as_ref()),
                    String::from_utf8_lossy(&bytes)
                ),
            }),
            Ok(Ok(image)) if image.pixels.pixels().len() != image.width * image.height => {
                Err(Failure {
                    kind: Kind::NonFinite,
                    detail: format!(
                        "{}×{} image with {} pixels",
                        image.width,
                        image.height,
                        image.pixels.pixels().len()
                    ),
                })
            }
            Ok(Ok(image)) => Ok(Some((image.width, image.height))),
            Ok(Err(_)) => Ok(None),
        };
        let _ = tx.send(verdict);
    });
    match rx.recv_timeout(cap) {
        Ok(verdict) => (verdict, started.elapsed()),
        Err(_) => (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("image seed {seed}: no result within {cap:?}"),
            }),
            started.elapsed(),
        ),
    }
}

struct ImageReport {
    failures: Vec<(u64, Failure)>,
    decoded: usize,
    largest: (usize, usize),
    slowest: Duration,
}

fn run_images(
    case: fn(u64) -> Vec<u8>,
    first: u64,
    count: u64,
    hard: Duration,
    slow: Option<Duration>,
) -> ImageReport {
    install_quiet_panic_hook();
    let mut report = ImageReport {
        failures: Vec::new(),
        decoded: 0,
        largest: (0, 0),
        slowest: Duration::ZERO,
    };
    for seed in first..first + count {
        let (mut verdict, took) = judge_image(case, seed, hard);
        report.slowest = report.slowest.max(took);
        if verdict.is_ok()
            && let Some(limit) = slow
            && took > limit
        {
            verdict = Err(Failure {
                kind: Kind::Slow,
                detail: format!("image seed {seed} took {took:?}"),
            });
        }
        match verdict {
            Ok(Some((w, h))) => {
                report.decoded += 1;
                if w * h > report.largest.0 * report.largest.1 {
                    report.largest = (w, h);
                }
            }
            Ok(None) => {}
            Err(failure) => {
                report.failures.push((seed, failure));
                if report.failures.len() >= 10 {
                    break;
                }
            }
        }
    }
    report
}

#[test]
fn image_bytes_fuzz_never_panics_or_balloons() {
    let report = run_images(image_case, 1, 300, Duration::from_secs(5), None);
    fail_css(&report.failures, 300);
    assert!(
        report.decoded >= 30,
        "only {} of 300 images decoded",
        report.decoded
    );
}

#[test]
fn webp_bytes_fuzz_never_panics_or_balloons() {
    let report = run_images(webp_case, 1, 300, Duration::from_secs(5), None);
    fail_css(&report.failures, 300);
    assert!(
        report.decoded >= 30,
        "only {} of 300 WebP inputs decoded",
        report.decoded
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn image_bytes_fuzz_long_run() {
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    for (name, case) in [
        ("images", image_case as fn(u64) -> Vec<u8>),
        ("webp", webp_case),
    ] {
        let started = Instant::now();
        let report = run_images(
            case,
            first,
            count,
            Duration::from_secs(5),
            Some(Duration::from_secs(1)),
        );
        eprintln!(
            "[fuzz] {name}: {count} inputs, {:.1}s, {} decoded (largest {}×{}), slowest {:?}, {} failure(s)",
            started.elapsed().as_secs_f64(),
            report.decoded,
            report.largest.0,
            report.largest.1,
            report.slowest,
            report.failures.len()
        );
        fail_css(&report.failures, count);
    }
}
