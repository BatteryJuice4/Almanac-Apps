//! Noise (2026-12-31): pages with scripts, changed at random, run by the Browser's JavaScript;
//! none may panic (Duktape itself is fuzzed upstream; this reaches our page model and natives).
use js::{Engine, Host};
use webtext::dom;

struct Pretend;
impl Host for Pretend {
    fn alert(&mut self, _msg: &str) {}
    fn confirm(&mut self, _msg: &str) -> bool {
        true
    }
    fn prompt(&mut self, _msg: &str, d: &str) -> Option<String> {
        Some(d.to_string())
    }
    fn now_ms(&self) -> f64 {
        1_765_800_000_000.0
    }
    fn ticks(&self) -> u32 {
        0
    }
}

#[test]
fn scripts() {
    let seeds: Vec<&[u8]> = vec![include_bytes!("../../../tests/data/browser/script.html"),
        b"<p id=p>x</p><script>var p=document.getElementById('p');p.textContent='y';p.setAttribute('class','c');document.body.appendChild(document.createElement('div')).innerHTML='<b>z</b>';p.addEventListener('click',function(){alert(p.parentNode.childNodes.length)});setTimeout(function(){document.write('<i>w</i>')},0);JSON.parse('{\"a\":[1,2]}');</script>"];
    let rounds = (std::env::var("NOISE_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(300) / 3).max(1);
    std::env::set_var("NOISE_ROUNDS", rounds.to_string()); // (each run starts an engine: fewer)
    noise("js", &seeds, |b| {
        let mut host = Pretend;
        if let Some(mut e) = Engine::new(dom::parse(&text(b)), "https://www.test/") {
            e.run(&mut host, &|_| None);
            for a in e.actions().into_iter().take(4) {
                e.click(&mut host, a);
            }
            e.run_timers(&mut host);
        }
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
