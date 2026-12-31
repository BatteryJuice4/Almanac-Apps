//! Noise (2026-12-31): a CalDAV/CardDAV server's answers and calendars, changed at random;
//! none may panic.

#[test]
fn answers() {
    let seeds: Vec<&[u8]> = vec![b"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/c/a%20b.ics</d:href><d:propstat><d:prop><d:getetag>\"1\"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"];
    noise("multistatus", &seeds, |b| {
        let t = text(b);
        let _ = dav::ms::parse(&t);
        let _ = dav::xml::parse(&t);
    });
}

#[test]
fn calendars() {
    let seeds: Vec<&[u8]> = vec![include_bytes!("../../../tests/data/davsync/server/s1.ics"),
        include_bytes!("../../../tests/data/davsync/server/k1.ics")];
    noise("ical", &seeds, |b| {
        let t = text(b);
        let _ = dav::ical::unfold(&t);
        let _ = dav::ical::value(&t, "VEVENT", "SUMMARY");
        let _ = dav::ical::without(&t, "VEVENT", "UID");
        let _ = dav::ical::unescape_text(&t);
    });
}

// ---- the mutator (the same in each crate's tests/noise.rs) ----

/// Rounds per seed: NOISE_ROUNDS, else a few hundred (a quick run inside `cargo test`).
fn rounds() -> usize {
    std::env::var("NOISE_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(300)
}

fn next(r: &mut u64) -> u64 {
    *r ^= *r << 13;
    *r ^= *r >> 7;
    *r ^= *r << 17;
    *r
}

/// A seed changed a few ways at once: bytes flipped, put in, taken out or repeated, cut
/// short, or a piece of markup or a number that readers often get wrong put in.
fn mutate(seed: &[u8], r: &mut u64) -> Vec<u8> {
    const BITS: &[&[u8]] = &[b"<", b">", b"\"", b"&#", b"&amp", b"\\u", b"\\", b"{", b"}", b"[", b"]",
        b":", b",", b"\r\n", b"\0", b"-1", b"99999999999999999999", b"\xff\xfe", b"\xe2\x80", b"%", b"%00",
        b"<!--", b"]]>", b"\t", b"null", b"true", b"1e999", b"\xf0\x9f\x98"];
    let mut v = seed.to_vec();
    for _ in 0..1 + next(r) % 6 {
        let at = if v.is_empty() { 0 } else { (next(r) % (v.len() as u64 + 1)) as usize };
        match next(r) % 7 {
            0 if at < v.len() => v[at] ^= 1 << (next(r) % 8),
            1 => v.insert(at, next(r) as u8),
            2 if at < v.len() => {
                let n = ((next(r) % 16) as usize).min(v.len() - at);
                v.drain(at..at + n);
            }
            3 if at < v.len() => {
                let n = ((next(r) % 64) as usize).min(v.len() - at);
                let piece = v[at..at + n].to_vec();
                for _ in 0..1 + next(r) % 8 {
                    v.splice(at..at, piece.iter().copied());
                }
            }
            4 => v.truncate(at),
            _ => {
                let b = BITS[(next(r) % BITS.len() as u64) as usize];
                v.splice(at..at, b.iter().copied());
            }
        }
    }
    v
}

/// Runs `f` on every seed and on `rounds()` changed copies of each; a panic fails the test
/// with the input that caused it.
fn noise(name: &str, seeds: &[&[u8]], f: impl Fn(&[u8])) {
    let mut r = 0x9E37_79B9_7F4A_7C15u64 ^ name.len() as u64;
    for seed in seeds {
        f(seed);
        for _ in 0..rounds() {
            let input = mutate(seed, &mut r);
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&input))).is_err() {
                panic!("{name}: panicked on {:?}", String::from_utf8_lossy(&input[..input.len().min(600)]));
            }
        }
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}
