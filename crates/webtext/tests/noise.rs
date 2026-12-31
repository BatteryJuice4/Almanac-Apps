//! Noise (2026-12-31): web pages, Gemini and Gopher pages, feeds, style sheets and addresses
//! from anywhere, changed at random; none may panic. NOISE_ROUNDS=20000 for a long run.
use webtext::{css, dom, feed, gem, gopher, html, url};

const BASE: &str = "https://www.test/dir/page.html";

#[test]
fn pages() {
    let seeds: Vec<&[u8]> = vec![
        include_bytes!("../../../tests/data/browser/news.html"),
        include_bytes!("../../../tests/data/browser/forms.html"),
        include_bytes!("../../../tests/data/browser/styled.html"),
        include_bytes!("../../../tests/data/browser/article.html"),
        b"<table><tr><td>a<td>b</table><ul><li>x<ol><li>y</ul><pre>p</pre><img src=a.gif alt=x>",
    ];
    noise("html", &seeds, |b| {
        let t = html::decode(b, "text/html; charset=utf-8");
        let _ = html::to_doc(BASE, &t);
        let d = dom::parse(&t);
        let (sheet, _) = css::sheets_in(&d, BASE);
        let _ = css::parse_decls(&sheet);
        let _ = feed::discover(&t, BASE);
        let _ = html::entities(&t);
    });
}

#[test]
fn styles() {
    let seeds: Vec<&[u8]> = vec![include_bytes!("../../../tests/data/browser/site.css"),
        b"a{color:#f0f8} p > b.c:first-child, #x[y=z]{margin:1em 2px !important} @media (max-width:300px){b{x:y}}"];
    noise("css", &seeds, |b| {
        let t = text(b);
        let _ = css::parse_decls(&t);
        let _ = css::parse_color(&t);
        let _ = css::media_matches(&t);
        let d = dom::parse("<div id=x><p class=c><b>t</b></p></div>");
        let _ = css::select(&d, 0, &t, false);
    });
}

#[test]
fn feeds() {
    let seeds: Vec<&[u8]> = vec![include_bytes!("../../../tests/data/feeds/hedge.xml"),
        include_bytes!("../../../tests/data/feeds/notes.atom")];
    noise("feed", &seeds, |b| {
        let _ = feed::parse(&text(b), BASE);
    });
}

#[test]
fn small_web() {
    let seeds: Vec<&[u8]> = vec![b"# Title\n=> gemini://a.test/b Link\n* item\n\x60\x60\x60\npre\n\x60\x60\x60\n> quote",
        b"iWelcome\tfake\t(NULL)\t0\r\n1Menu\t/m\tgopher.test\t70\r\n0Text\t/t.txt\tgopher.test\t70\r\n.\r\n"];
    noise("gem/gopher", &seeds, |b| {
        let t = text(b);
        let _ = gem::to_doc("gemini://a.test/", &t);
        let _ = gopher::menu_to_doc(&t);
        let _ = gopher::text_to_doc(&t);
        let _ = gopher::parse(&t);
    });
}

#[test]
fn addresses() {
    let seeds: Vec<&[u8]> = vec![b"https://user@www.test:8080/a/../b?c=d#e", b"../x/./y?q", b"gemini://h/p", b"[::1]:99"];
    noise("url", &seeds, |b| {
        let t = text(b);
        let _ = url::resolve(BASE, &t);
        let _ = url::from_typed(&t);
        let _ = url::host_port(&t);
        let _ = url::scheme(&t);
        let _ = url::short(&t);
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
