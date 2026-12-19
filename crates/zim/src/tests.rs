use super::*;
use alloc::vec::Vec;
use std::string::String;

struct Mem(Vec<u8>, usize);

impl Source for Mem {
    fn read(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        self.1 += 1;
        let s = (off as usize).min(self.0.len());
        Some(self.0[s..(s + len).min(self.0.len())].to_vec())
    }
}

fn data(name: &str) -> Vec<u8> {
    let p = std::format!("{}/../../tests/data/wiki/{}", env!("CARGO_MANIFEST_DIR"), name);
    std::fs::read(&p).unwrap_or_else(|_| panic!("{} (made by tests/data/wiki/mkhedgely.py)", p))
}

fn open(name: &str) -> (Mem, Zim) {
    let mut m = Mem(data(name), 0);
    let z = Zim::open(&mut m).expect(name);
    (m, z)
}

fn html(z: &Zim, m: &mut Mem, e: &Entry) -> String {
    String::from_utf8(z.blob(m, e).unwrap()).unwrap()
}

#[test]
fn every_kind_of_file() {
    for (name, ns) in [("device/hedgely.zim", b'C'), ("device/hedgely_old.zim", b'A'), ("hedgely-plain.zim", b'C')] {
        let (mut m, z) = open(name);
        assert_eq!(z.content_ns, ns, "{}", name);
        assert_eq!(z.metadata(&mut m, "Title").as_deref(), Some("Hedgely Wiki"), "{}", name);
        assert_eq!(z.metadata(&mut m, "Language").as_deref(), Some("eng"));
        assert_eq!(z.article_count(&mut m), Some(8));
        let main = z.main_page(&mut m).unwrap();
        assert_eq!(main.url, "Main_Page");
        assert_eq!(main.title, "Hedgely Wiki");
        assert!(html(&z, &mut m, &main).contains("Welcome to the <b>Hedgely Wiki</b>"), "{}", name);
        // every article reads back, the picture too
        let i = z.find(&mut m, ns, "Hedgely").unwrap();
        let e = z.entry(&mut m, i).unwrap();
        assert_eq!(z.mime_of(&e), "text/html");
        assert!(html(&z, &mut m, &e).contains("planted the avenue of limes"));
        let pic_ns = if ns == b'A' { b'I' } else { b'C' };
        let p = z.lookup(&mut m, pic_ns, "church.png").unwrap();
        assert_eq!(z.mime_of(&p), "image/png");
        assert_eq!(&z.blob(&mut m, &p).unwrap()[..4], b"\x89PNG");
        assert!(z.find(&mut m, ns, "Nowhere").is_none());
    }
}

#[test]
fn search_by_title() {
    // hedgely.zim lists articles only (X/listing/titleOrdered/v1), the others every entry
    for (name, redirects) in [("device/hedgely.zim", false), ("device/hedgely_old.zim", true), ("hedgely-plain.zim", true)] {
        let (mut m, z) = open(name);
        let t: Vec<String> = z.search(&mut m, "he", 10).into_iter().map(|e| e.title).collect();
        let mut want = std::vec!["Hedgely", "Hedgely Town", "Hedgely Wiki", "Hedgerow Lane", "Heron Wood"];
        if !redirects {
            want.remove(1);
        }
        assert_eq!(t, want, "{}", name);
        let t: Vec<String> = z.search(&mut m, "high st", 10).into_iter().map(|e| e.title).collect();
        assert_eq!(t, ["High Street"]);
        let t: Vec<String> = z.search(&mut m, "Café", 10).into_iter().map(|e| e.title).collect();
        assert_eq!(t, ["Café Rose"]);
        assert!(z.search(&mut m, "zebra", 10).is_empty());
        if redirects {
            // the redirect leads to its article
            let r = z.search(&mut m, "Hedgely T", 10).remove(0);
            assert!(matches!(r.content, Content::Redirect(_)));
            assert_eq!(z.resolve(&mut m, r).unwrap().url, "Hedgely");
        }
        // style sheets and pictures are not articles
        assert!(z.search(&mut m, "style", 10).is_empty());
        assert!(z.search(&mut m, "church.png", 10).is_empty());
        // random articles are articles
        for r in [0, 5, 77, 123456] {
            let e = z.random(&mut m, r).unwrap();
            assert_eq!(z.mime_of(&e), "text/html", "{}", e.url);
        }
    }
}

#[test]
fn links() {
    let (mut m, z) = open("device/hedgely.zim");
    let hs = z.lookup(&mut m, b'C', "High_Street").unwrap();
    assert_eq!(z.follow(&mut m, &hs, "./Caf%C3%A9_Rose").unwrap().title, "Café Rose");
    assert_eq!(z.follow(&mut m, &hs, "Hedgely_Town#History").unwrap().url, "Hedgely");
    assert!(z.follow(&mut m, &hs, "https://example.org/hedgely").is_none());
    assert!(z.follow(&mut m, &hs, "Nowhere").is_none());
    assert_eq!(z.follow(&mut m, &hs, "St_Anne%27s_Church").unwrap().title, "St Anne's Church");

    let (mut m, z) = open("device/hedgely_old.zim");
    let h = z.lookup(&mut m, b'A', "Hedgely").unwrap();
    assert_eq!(z.follow(&mut m, &h, "Mill_Pond").unwrap().title, "Mill Pond");
    assert_eq!(z.follow(&mut m, &h, "../I/church.png").unwrap().url, "church.png");
    assert_eq!(z.follow(&mut m, &h, "../A/Heron_Wood").unwrap().title, "Heron Wood");

    let page = |ns: u8, url: &str| Entry { index: 0, mime: Some(0), ns, url: url.into(), title: String::new(), content: Content::Redirect(0) };
    assert_eq!(link_target(&page(b'C', "a/b"), "../c"), Some((b'C', "c".into())));
    assert_eq!(link_target(&page(b'C', "a/b"), "c d"), Some((b'C', "a/c d".into())));
    assert_eq!(link_target(&page(b'C', "x"), "mailto:a@b"), None);
    assert_eq!(link_target(&page(b'C', "x"), "#top"), None);
    assert_eq!(unescape("Caf%C3%A9%2"), "Café%2");
}

#[test]
fn reads_in_few_parts() {
    // an article found by halving: a few dozen reads, not one per entry
    let (mut m, z) = open("device/hedgely.zim");
    m.1 = 0;
    let i = z.find(&mut m, b'C', "Mill_Pond").unwrap();
    let e = z.entry(&mut m, i).unwrap();
    z.blob(&mut m, &e).unwrap();
    assert!(m.1 < 40, "{} reads", m.1);
}

#[test]
fn room() {
    for name in ["device/hedgely.zim", "device/hedgely_old.zim"] {
        let (mut m, mut z) = open(name);
        let e = z.lookup(&mut m, z.content_ns, "Hedgely").unwrap();
        z.room = 100;
        assert_eq!(z.blob(&mut m, &e).err(), Some(Error::TooBig), "{}", name);
        z.room = 1 << 20;
        assert!(z.blob(&mut m, &e).is_ok());
    }
}

#[test]
fn not_zim() {
    let mut m = Mem(b"hello, this is not a zim file at all, just text to fill eighty bytes........".repeat(2), 0);
    assert_eq!(Zim::open(&mut m).err(), Some(Error::NotZim));
    let mut d = data("device/hedgely.zim");
    d.truncate(200);
    let mut m = Mem(d, 0);
    assert!(Zim::open(&mut m).map(|z| z.main_page(&mut m)).ok().flatten().is_none());
}

/// The text mkhedgely.py's words() makes.
fn words(n: usize) -> Vec<u8> {
    let vocab = ["hedge", "mill", "pond", "lane", "green", "swan", "church", "market", "street", "the", "a", "of", "and", "by", "Hedgely", "café", "wood", "heron", "1890", "\n"];
    let mut x: u64 = 12345;
    let mut out: Vec<&str> = Vec::new();
    for _ in 0..n {
        x = (x * 1103515245 + 12345) & 0x7FFF_FFFF;
        out.push(vocab[((x >> 16) % vocab.len() as u64) as usize]);
    }
    out.join(" ").into_bytes()
}

struct Bytes(Vec<u8>, usize);
impl xz::Input for Bytes {
    fn byte(&mut self) -> Option<u8> {
        self.1 += 1;
        self.0.get(self.1 - 1).copied()
    }
}

#[test]
fn xz_streams() {
    let want = words(20000);
    for name in ["words.xz", "words2.xz"] {
        let mut d = xz::XzDec::new();
        let mut inp = Bytes(data(name), 0);
        // asked for in pieces, as the reader does
        d.fill(&mut inp, 1000).unwrap();
        assert!(d.out.len() >= 1000);
        d.fill(&mut inp, usize::MAX).unwrap();
        assert!(d.done(), "{}", name);
        assert_eq!(d.out.len(), want.len(), "{}", name);
        assert!(d.out == want, "{}", name);
    }
    // damaged: an error, never a panic
    let mut bad = data("words.xz");
    for i in (40..bad.len()).step_by(97) {
        bad[i] ^= 0x55;
    }
    let mut d = xz::XzDec::new();
    let _ = d.fill(&mut Bytes(bad, 0), usize::MAX);
    let mut d = xz::XzDec::new();
    assert!(d.fill(&mut Bytes(b"not xz".to_vec(), 0), 10).is_err());
}

/// A real file from Kiwix's library, when ZIM_FILE names one: every article in the title
/// list (up to 3000) is found and read, and searches work.
#[test]
fn real_file() {
    let Ok(path) = std::env::var("ZIM_FILE") else { return };
    let mut m = Mem(std::fs::read(&path).unwrap(), 0);
    let z = Zim::open(&mut m).unwrap();
    std::println!("version {}.{}, {} entries, {} clusters, ns {}", z.head.major, z.head.minor, z.head.entries, z.head.clusters, z.content_ns as char);
    std::println!("title {:?}, {:?} articles, mimes {:?}", z.metadata(&mut m, "Title"), z.article_count(&mut m), z.mimes);
    let main = z.main_page(&mut m).unwrap();
    std::println!("main page {} ({} bytes)", main.url, z.blob(&mut m, &main).unwrap().len());
    let hits: Vec<String> = z.search(&mut m, "wat", 8).into_iter().map(|e| e.title).collect();
    std::println!("wat: {:?}", hits);
    let (mut read, mut biggest) = (0, 0);
    let step = (z.head.entries / 3000).max(1);
    let mut i = 0;
    while i < z.head.entries {
        let e = z.entry(&mut m, i).unwrap();
        if z.is_article(&e) {
            let r = z.resolve(&mut m, e.clone());
            if let Ok(r) = r {
                let b = z.blob(&mut m, &r).unwrap_or_else(|err| panic!("{} {:?}", r.url, err));
                biggest = biggest.max(b.len());
                read += 1;
                if read == 1 {
                    let h = String::from_utf8_lossy(&b);
                    let a = h.find("<a ").unwrap_or(0);
                    std::println!("{}: {}", r.url, &h[a..(a + 300).min(h.len())]);
                }
            }
        }
        i += step;
    }
    std::println!("{} articles read, biggest {} bytes", read, biggest);
    assert!(read > 0);
}

#[test]
fn tidying() {
    use tidy::tidy;
    // a card of a selection's main page: a list item, its picture gone
    assert_eq!(
        tidy(r#"<a class="item" href="-ol"><figure><img src="./_assets_/a.png"><figcaption>-ol</figcaption></figure></a>"#),
        r#"<li><a class="item" href="-ol">-ol</a></li>"#
    );
    // a placeholder picture gone, its caption a line of its own
    assert_eq!(
        tidy(r#"<figure><span><img src="data:image/svg+xml,%3Csvg" alt="A molecule"></span><figcaption>A molecule</figcaption></figure>"#),
        "<span></span><p><i>A molecule</i></p>"
    );
    // a real picture kept
    assert_eq!(tidy(r#"<p><img src="church.png" alt="Church"> text</p>"#), r#"<p><img src="church.png" alt="Church"> text</p>"#);
    // reference marks gone, nested ones too
    assert_eq!(
        tidy(r##"Water<sup class="mw-ref reference" id="r1"><a href="#cite_note-1"><span>[1]</span></a></sup> is wet<sup>2</sup>."##),
        "Water is wet<sup>2</sup>."
    );
    assert_eq!(tidy("a <!-- <img src=x> --> b"), "a <!-- <img src=x> --> b");
    // the infobox (with a table inside) after the first paragraph with words
    assert_eq!(
        tidy(r#"<h1>W</h1><table class="infobox ib"><tr><td><table><tr><td>x</td></tr></table></td></tr></table><p class="e"> </p><p>Water is wet.</p><p>More.</p>"#),
        r#"<h1>W</h1><p class="e"> </p><p>Water is wet.</p><table class="infobox ib"><tr><td><table><tr><td>x</td></tr></table></td></tr></table><p>More.</p>"#
    );
}
