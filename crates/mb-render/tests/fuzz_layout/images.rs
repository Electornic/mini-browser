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
    bytes
}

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

fn judge_image(seed: u64, cap: Duration) -> (ImageVerdict, Duration) {
    let bytes = image_case(seed);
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
            Ok(Ok(image)) if image.pixels.len() != image.width * image.height => Err(Failure {
                kind: Kind::NonFinite,
                detail: format!(
                    "{}×{} image with {} pixels",
                    image.width,
                    image.height,
                    image.pixels.len()
                ),
            }),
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

fn run_images(first: u64, count: u64, hard: Duration, slow: Option<Duration>) -> ImageReport {
    install_quiet_panic_hook();
    let mut report = ImageReport {
        failures: Vec::new(),
        decoded: 0,
        largest: (0, 0),
        slowest: Duration::ZERO,
    };
    for seed in first..first + count {
        let (mut verdict, took) = judge_image(seed, hard);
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
    let report = run_images(1, 300, Duration::from_secs(5), None);
    fail_css(&report.failures, 300);
    assert!(
        report.decoded >= 30,
        "only {} of 300 images decoded",
        report.decoded
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn image_bytes_fuzz_long_run() {
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let started = Instant::now();
    let report = run_images(
        first,
        count,
        Duration::from_secs(5),
        Some(Duration::from_secs(1)),
    );
    eprintln!(
        "[fuzz] images: {count} inputs, {:.1}s, {} decoded (largest {}×{}), slowest {:?}, {} failure(s)",
        started.elapsed().as_secs_f64(),
        report.decoded,
        report.largest.0,
        report.largest.1,
        report.slowest,
        report.failures.len()
    );
    fail_css(&report.failures, count);
}
