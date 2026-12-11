//! Importing OSIS, Zefania, VPL and tab-separated sources as the device does, with cuts
//! of real files (tests/data/bible/{osis,zefania,zefania-ru,vpl}, made by tools/getformats.sh):
//! their verses line up with the same chapters from USFM, whatever the step size.

use std::collections::BTreeMap;

use bible::convert::{self, Import, MemStore, Step, Store};
use bible::formats::Kind;
use bible::markup::{notes, verse_text, B_HEADING, B_POETRY1, B_POETRY2, B_TITLE, RED_ON};
use bible::search::{search, Index, Query};
use bible::{file, usfm, Bible};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/bible");
const ABOUT: [(&str, &str); 2] = [("title", "Test"), ("abbr", "TST")];

fn store_with(files: &[(&str, Vec<u8>)]) -> (MemStore, Vec<String>) {
    let mut st = MemStore::default();
    for (n, d) in files {
        st.write(n, d);
    }
    (st, files.iter().map(|(n, _)| n.to_string()).collect())
}

/// Imports `files` with steps of `piece` bytes and an index budget; the file made.
fn import(files: &[(&str, Vec<u8>)], piece: u32, budget: u32) -> (Vec<u8>, Import) {
    let (mut st, names) = store_with(files);
    let srcs = convert::sources(&mut st, &names);
    assert!(!srcs.is_empty(), "no sources in {names:?}");
    let mut imp = Import::new(&mut st, srcs, &ABOUT, "t.bible");
    imp.piece = piece;
    let mut last = 0;
    for _ in 0..200_000 {
        match imp.step(&mut st, budget) {
            Step::Working(p, _) => {
                assert!(p >= last && p <= 100, "progress {p} after {last}");
                last = p;
            }
            Step::Done => {
                assert!(!st.files.keys().any(|k| k.starts_with("conv-")), "working files left: {:?}", st.files.keys());
                return (st.files.remove("t.bible").expect("no file"), imp);
            }
            Step::Failed(why) => panic!("{why}"),
        }
    }
    panic!("never finished");
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}/{path}")).unwrap()
}

/// Chapters by book code and number: verse labels and text.
fn chapters(data: &[u8]) -> BTreeMap<(String, u16), (Vec<String>, Vec<u8>)> {
    let mut s = data;
    let b = Bible::open(&mut s).unwrap();
    let mut m = BTreeMap::new();
    for ci in 0..b.chapters.len() {
        let t = b.text(&mut s, ci).unwrap();
        let labels = b.verses(&mut s, ci).iter().map(|v| v.label.to_string()).collect();
        m.insert((b.books[b.book_of(ci)].code.clone(), b.chapters[ci].number), (labels, t));
    }
    m
}

fn verse(data: &[u8], code: &str, ch: u16, label: &str) -> String {
    let mut s = data;
    let b = Bible::open(&mut s).unwrap();
    let ci = (0..b.chapters.len()).find(|&ci| b.books[b.book_of(ci)].code == code && b.chapters[ci].number == ch).expect("no chapter");
    let t = b.text(&mut s, ci).unwrap();
    let v = b.verses(&mut s, ci).into_iter().find(|v| v.label.to_string() == label).expect("no verse");
    verse_text(&t, v.offset as usize)
}

/// The KJV's test chapters from eBible.org's USFM.
fn kjv_usfm() -> BTreeMap<(String, u16), (Vec<String>, Vec<u8>)> {
    let mut books = Vec::new();
    for e in std::fs::read_dir(format!("{DATA}/usfm/kjv")).unwrap() {
        books.push(usfm::parse(&std::fs::read_to_string(e.unwrap().path()).unwrap()).unwrap());
    }
    chapters(&bible::make(&ABOUT, &books))
}

/// Every chapter `got` has holds the same verses as the USFM KJV's.
fn same_verses(got: &[u8], expect_chapters: usize) {
    let want = kjv_usfm();
    let got = chapters(got);
    assert_eq!(got.len(), expect_chapters, "{:?}", got.keys().collect::<Vec<_>>());
    for (k, (labels, _)) in &got {
        let (w, _) = want.get(k).unwrap_or_else(|| panic!("{k:?} isn't in the USFM"));
        assert_eq!(labels, w, "{k:?}");
    }
}

#[test]
fn osis_zipped_milestones() {
    let files = [("kjv-osis.zip", read("osis/kjv-osis.zip"))];
    let (mut st, names) = store_with(&files);
    let srcs = convert::sources(&mut st, &names);
    assert_eq!(srcs.len(), 1);
    assert_eq!(srcs[0].kind, Kind::Osis);
    let about = convert::describe(&mut st, &names, &srcs);
    assert_eq!((about.title.as_str(), about.lang.as_str()), ("King James Version", "en"));
    // a step at a time in small pieces, splitting the index into many passes, gives the
    // same file as big steps
    let (small, imp) = import(&files, 1500, 3000);
    let (big, _) = import(&files, 64 * 1024, u32::MAX);
    assert!(small == big, "pieces change the file");
    assert_eq!(imp.books(), 6);
    same_verses(&big, 9);
    let ch = chapters(&big);
    // a psalm's title, poetry, the words of Jesus
    let ps = &ch[&("PSA".to_string(), 23)].1;
    assert_eq!(ps.iter().position(|&b| b == B_TITLE), Some(0));
    assert!(ps.contains(&B_POETRY1));
    assert!(ch[&("MAT".to_string(), 5)].1.contains(&RED_ON));
    let mut s = big.as_slice();
    let b = Bible::open(&mut s).unwrap();
    assert!(b.flags & file::F_RED != 0);
    let names: Vec<(&str, &str)> = b.books.iter().map(|b| (b.short.as_str(), b.name.as_str())).collect();
    assert_eq!(names[0], ("Genesis", "The First Book of Moses, called Genesis"));
    assert!(names.contains(&("Matthew", "The Gospel According to St. Matthew")));
    assert_eq!(verse(&big, "JHN", 3, "16"), "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.");
    let ix = Index::open(&b, &mut s).unwrap();
    // John 1:18, 3:16 and 3:18
    assert_eq!(search(&b, &ix, &mut s, &Query::parse("\"only begotten son\""), 0, u32::MAX, 10).0.len(), 3);
}

#[test]
fn osis_notes_titles_and_milestone_names() {
    let (got, _) = import(&[("oeb.osis.xml", read("osis/oeb.osis.xml"))], 4000, 640 * 1024);
    let mut s = got.as_slice();
    let b = Bible::open(&mut s).unwrap();
    let ps = b.books.iter().find(|b| b.code == "PSA").unwrap();
    // `x-usfm-h` gives the short name; the "main" titles ("The", "Psalms") the long one
    assert_eq!((ps.short.as_str(), ps.name.as_str()), ("Psalms", "The Psalms"));
    let ch = chapters(&got);
    let ruth = &ch[&("RUT".to_string(), 1)].1;
    let n = notes(ruth);
    assert_eq!(n.len(), 1);
    assert!(String::from_utf8_lossy(n[0]).contains("“Naomi” means “pleasant,”"), "{:?}", String::from_utf8_lossy(n[0]));
    let ps1 = &ch[&("PSA".to_string(), 1)].1;
    assert!(ps1.contains(&B_HEADING) && ps1.contains(&B_POETRY2));
    assert!(verse(&got, "RUT", 1, "20").starts_with("“Do not call me Naomi,” she said to them, “call me Mara, for the Almighty"));
}

#[test]
fn zefania() {
    let files = [("kjv.xml", read("zefania/kjv.xml"))];
    let (mut st, names) = store_with(&files);
    let srcs = convert::sources(&mut st, &names);
    assert_eq!(srcs[0].kind, Kind::Zefania);
    let about = convert::describe(&mut st, &names, &srcs);
    assert_eq!((about.title.as_str(), about.abbr.as_str(), about.lang.as_str()), ("KJV+", "KJV", "en"));
    let (small, _) = import(&files, 2000, u32::MAX);
    let (got, _) = import(&files, 64 * 1024, u32::MAX);
    assert!(small == got, "pieces change the file");
    let (passes, _) = import(&files, 64 * 1024, 3000);
    assert!(passes == got, "passes change the file");
    same_verses(&got, 5);
    // Strong's numbers are dropped, words kept; the file's own book names (German here)
    assert_eq!(verse(&got, "GEN", 1, "1"), "In the beginning God created the heaven and the earth.");
    let mut s = got.as_slice();
    let b = Bible::open(&mut s).unwrap();
    assert_eq!(b.books[0].short, "1 Mose");
}

#[test]
fn zefania_cyrillic() {
    let files = [("rst.xml", read("zefania-ru/rst.xml"))];
    let (mut st, names) = store_with(&files);
    let srcs = convert::sources(&mut st, &names);
    assert_eq!(convert::describe(&mut st, &names, &srcs).lang, "ru");
    let (small, _) = import(&files, 1000, 2000);
    let (got, _) = import(&files, 64 * 1024, u32::MAX);
    assert!(small == got);
    assert_eq!(verse(&got, "JHN", 1, "1"), "В начале было Слово, и Слово было у Бога, и Слово было Бог.");
    let mut s = got.as_slice();
    let b = Bible::open(&mut s).unwrap();
    let ix = Index::open(&b, &mut s).unwrap();
    let (hits, _) = search(&b, &ix, &mut s, &Query::parse("слово"), 0, u32::MAX, 20);
    assert_eq!(hits.len(), 2); // John 1:1 and 1:14
}

#[test]
fn vpl_zip_takes_one_form() {
    // eBible.org's zip holds the text as VPL, VPL's XML and SQL: one is taken
    let files = [("kjv-vpl.zip", read("vpl/kjv-vpl.zip"))];
    let (mut st, names) = store_with(&files);
    let srcs = convert::sources(&mut st, &names);
    assert_eq!(srcs.len(), 1);
    assert_eq!(srcs[0].kind, Kind::VplXml);
    let (got, _) = import(&files, 1200, 3000);
    same_verses(&got, 9);
    let ch = chapters(&got);
    assert!(!ch.values().any(|(_, t)| String::from_utf8_lossy(t).contains('¶')));
    assert_eq!(verse(&got, "JHN", 3, "16"), "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.");
}

#[test]
fn vpl_text_and_tabs() {
    // eBible.org's own book codes (JOH, 1JO), and a book named in full
    let vpl = "GEN 1:1 In the beginning.\nGEN 1:2 And the earth.\nJOH 3:16 For God so loved.\n1 John 1:1 That which was.\n1JO 1:2 For the life.\n";
    let (got, imp) = import(&[("x_vpl.txt", vpl.as_bytes().to_vec())], 10, u32::MAX);
    assert_eq!(imp.books(), 3);
    assert_eq!(verse(&got, "1JN", 1, "2"), "For the life.");
    assert_eq!(verse(&got, "JHN", 3, "16"), "For God so loved.");
    let tsv = "Book\tChapter\tVerse\tText\nGenesis\t1\t1\tIn the beginning.\nGenesis\t1\t2\tAnd the earth.\nPsalms\t23\t1\tThe LORD is my shepherd.\nPs\t23\t2\tHe maketh me.\n";
    let (got, imp) = import(&[("bible.tsv", tsv.as_bytes().to_vec())], 7, u32::MAX);
    assert_eq!(imp.books(), 2);
    assert_eq!(verse(&got, "PSA", 23, "2"), "He maketh me.");
    let mut s = got.as_slice();
    let b = Bible::open(&mut s).unwrap();
    assert_eq!(b.books[0].short, "Genesis");
}

#[test]
fn latin1_zefania() {
    let src: &[u8] = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<XMLBIBLE biblename=\"Test\"><BIBLEBOOK bnumber=\"43\" bname=\"Johannes\"><CHAPTER cnumber=\"1\"><VERS vnumber=\"1\">Im Anfang war das Wort, und das Wort war bei Gott, und Gott war das Wort. Gr\xfc\xdfe<NOTE>Anm.</NOTE></VERS><VERS vnumber=\"2-3\">Dasselbe</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>";
    let (got, _) = import(&[("de.xml", src.to_vec())], 64 * 1024, u32::MAX);
    assert!(verse(&got, "JHN", 1, "1").ends_with("Grüße"));
    assert_eq!(verse(&got, "JHN", 1, "2-3"), "Dasselbe");
    let ch = chapters(&got);
    assert_eq!(notes(&ch[&("JHN".to_string(), 1)].1), vec![b"Anm.".as_slice()]);
}

#[test]
fn usfm_wins_over_other_forms() {
    // a folder with a translation's USFM files and its VPL: the USFM is taken
    let mut files: Vec<(&str, Vec<u8>)> = vec![("kjv-vpl.zip", read("vpl/kjv-vpl.zip"))];
    let usfm = std::fs::read(format!("{DATA}/usfm/kjv/73-JHNeng-kjv.usfm")).unwrap();
    files.push(("73-JHN.usfm", usfm));
    let (mut st, names) = store_with(&files);
    let srcs = convert::sources(&mut st, &names);
    assert_eq!(srcs.len(), 1);
    assert_eq!(srcs[0].kind, Kind::Usfm);
}
