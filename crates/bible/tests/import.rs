//! Importing as the device does (`convert::Import` over a store), checked against `make`.

use bible::convert::{self, At, Import, MemStore, Step, Store};
use bible::search::{search, Index, Query};
use bible::{usfm, zip, Bible};

const ABOUT: [(&str, &str); 2] = [("title", "Test"), ("abbr", "TST")];
const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/bible");

fn run(store: &mut MemStore, names: &[String], budget: u32, piece: u32) -> (Vec<u8>, Import) {
    let srcs = convert::sources(store, names);
    let mut imp = Import::new(store, srcs, &ABOUT, "test.bible");
    imp.piece = piece;
    let mut last = 0;
    for _ in 0..100_000 {
        match imp.step(store, budget) {
            Step::Working(p, _) => {
                assert!(p >= last && p <= 100, "progress {p} after {last}");
                last = p;
            }
            Step::Done => break,
            Step::Failed(why) => panic!("{why}"),
        }
    }
    let out = store.files.get("test.bible").expect("no file").clone();
    assert!(!store.files.keys().any(|k| k.starts_with("conv-")), "working files left: {:?}", store.files.keys());
    (out, imp)
}

fn kjv_books() -> Vec<usfm::Book> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(format!("{DATA}/usfm/kjv")).unwrap() {
        let t = std::fs::read_to_string(e.unwrap().path()).unwrap();
        v.push(usfm::parse(&t).unwrap());
    }
    v
}

#[test]
fn zip_in_many_passes_and_pieces() {
    let mut store = MemStore::default();
    store.write("kjv.zip", &std::fs::read(format!("{DATA}/zip/kjv-part.zip")).unwrap());
    store.write("notes.txt", b"not a source");
    let names = vec!["kjv.zip".to_string(), "notes.txt".to_string()];
    let srcs = convert::sources(&mut store, &names);
    assert_eq!(srcs.len(), 6);
    assert!(srcs.iter().all(|s| matches!(s.at, At::Zip(..))));
    let (got, imp) = run(&mut store, &names, 3000, 1500);
    assert_eq!(imp.books(), 6);
    let want = bible::make(&ABOUT, &kjv_books());
    assert!(got == want, "import differs from make ({} / {} bytes)", got.len(), want.len());
    // and it searches
    let mut src = got.clone();
    let b = Bible::open(&mut src).unwrap();
    let idx = Index::open(&b, &mut src).unwrap();
    let (hits, _) = search(&b, &idx, &mut src, &Query::parse("\"so loved\""), 0, u32::MAX, 10);
    assert_eq!(hits.len(), 1);
}

#[test]
fn plain_files() {
    let mut store = MemStore::default();
    let mut names = Vec::new();
    for e in std::fs::read_dir(format!("{DATA}/usfm/kjv")).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_str().unwrap().to_string();
        store.write(&n, &std::fs::read(&p).unwrap());
        names.push(n);
    }
    names.reverse(); // order comes from the books, not the names
    let (got, _) = run(&mut store, &names, u32::MAX, 64 * 1024);
    assert!(got == bible::make(&ABOUT, &kjv_books()));
}

#[test]
fn nothing_to_import() {
    let mut store = MemStore::default();
    store.write("a.usfm", b"\\rem no id here\n");
    let srcs = convert::sources(&mut store, &["a.usfm".to_string()]);
    let mut imp = Import::new(&mut store, srcs, &ABOUT, "x.bible");
    let r = loop {
        match imp.step(&mut store, 1000) {
            Step::Working(..) => continue,
            r => break r,
        }
    };
    assert!(matches!(r, Step::Failed(_)));
    assert_eq!(imp.skipped, vec!["a.usfm".to_string()]);
    assert!(store.files.keys().all(|k| k == "a.usfm"));
}

/// A whole translation's zip, if `BIBLE_ZIP` names one (eBible.org's): as `make` of
/// the same books, with passes of about 300 KB.
#[test]
fn whole_zip() {
    let Ok(path) = std::env::var("BIBLE_ZIP") else { return };
    let mut store = MemStore::default();
    store.write("b.zip", &std::fs::read(&path).unwrap());
    let srcs = convert::sources(&mut store, &["b.zip".to_string()]);
    let mut books = Vec::new();
    for s in &srcs {
        if let At::Zip(z, e) = &s.at {
            let d = zip::read(&mut store, z, e, convert::MAX_BOOK).unwrap();
            if let Some(b) = usfm::parse(&String::from_utf8_lossy(&d)) {
                books.push(b);
            }
        }
    }
    let t = std::time::Instant::now();
    let (got, imp) = run(&mut store, &["b.zip".to_string()], 300 * 1024, 64 * 1024);
    eprintln!("{} books, {} verses, {} bytes in {:?}", imp.books(), imp.verses(), got.len(), t.elapsed());
    assert!(got == bible::make(&ABOUT, &books));
}

/// USX made from the same USFM (by usfm-grammar 3.2.3's `to_usx`) imports to the same file.
#[test]
fn usx_as_usfm() {
    let mut store = MemStore::default();
    store.write("kjv-usx.zip", &std::fs::read(format!("{DATA}/usx/kjv-usx.zip")).unwrap());
    let names = vec!["kjv-usx.zip".to_string()];
    let srcs = convert::sources(&mut store, &names);
    assert_eq!(srcs.len(), 6);
    assert!(srcs.iter().all(|s| s.kind == bible::formats::Kind::Usx));
    let (got, imp) = run(&mut store, &names, 3000, 1500);
    assert_eq!(imp.books(), 6);
    let want = bible::make(&ABOUT, &kjv_books());
    if got != want {
        // which verse differs
        let (a, b) = (got.clone(), want.clone());
        let (ba, bb) = (Bible::open(&mut a.as_slice()).unwrap(), Bible::open(&mut b.as_slice()).unwrap());
        for ci in 0..ba.chapters.len().min(bb.chapters.len()) {
            let (ta, tb) = (ba.text(&mut a.as_slice(), ci).unwrap(), bb.text(&mut b.as_slice(), ci).unwrap());
            if ta != tb {
                panic!("chapter {ci} differs:\n{:?}\n{:?}", String::from_utf8_lossy(&ta), String::from_utf8_lossy(&tb));
            }
        }
        panic!("USX import differs from USFM ({} / {} bytes)", got.len(), want.len());
    }
}
