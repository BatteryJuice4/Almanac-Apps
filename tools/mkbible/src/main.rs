//! mkbible: a `.bible` file for the Almanac Bible app from a folder of USFM files (one
//! book a file, such as eBible.org's `*_usfm.zip` unpacked), made by the same code the
//! device uses (`crates/bible`), so both write identical files.
//!
//!   mkbible SRC_DIR OUT.bible [--title T] [--abbr A] [--lang L] [--copyright C]
//!                             [--source S] [--date YYYY-MM-DD]
//!   mkbible --show FILE.bible "John 3"     prints a chapter, to check a file
//!   mkbible --find FILE.bible 'love "one another"'   searches it
//!
//! It checks that every `\v` in the sources became a verse, and prints the counts.

use std::{env, fs, process};

use bible::markup::{notes, verse_text};
use bible::{file, refs, search, usfm, Bible};

fn fail(msg: &str) -> ! {
    eprintln!("mkbible: {msg}");
    process::exit(1)
}

fn show(path: &str, r: &str) {
    let data = fs::read(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut src = data.as_slice();
    let b = Bible::open(&mut src).unwrap_or_else(|| fail("not a .bible file"));
    let r = refs::parse(&b.books, r).unwrap_or_else(|| fail("no such reference"));
    let ch = b.chapter(r.book, r.chapter).unwrap_or_else(|| fail("no such chapter"));
    let t = b.text(&mut src, ch).unwrap();
    println!("{} {}", b.books[r.book].name, r.chapter);
    for v in b.verses(&mut src, ch) {
        println!("{} {}", v.label, verse_text(&t, v.offset as usize));
    }
    for (i, n) in notes(&t).iter().enumerate() {
        println!("[{}] {}", i + 1, String::from_utf8_lossy(n));
    }
}

fn find(path: &str, q: &str) {
    let data = fs::read(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut src = data.as_slice();
    let b = Bible::open(&mut src).unwrap_or_else(|| fail("not a .bible file"));
    let ix = search::Index::open(&b, &mut src).unwrap_or_else(|| fail("no search index"));
    let (hits, more) = search::search(&b, &ix, &mut src, &search::Query::parse(q), 0, u32::MAX, 20);
    for v in &hits {
        let (ch, verse) = b.verse_at(&mut src, *v).unwrap();
        let t = b.text(&mut src, ch).unwrap();
        let c = &b.chapters[ch];
        println!("{} {}:{} {}", b.books[b.book_of(ch)].short, c.number, verse.label, verse_text(&t, verse.offset as usize));
    }
    println!("{} found{}", hits.len(), if more { " (and more)" } else { "" });
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 3 && args[0] == "--show" {
        return show(&args[1], &args[2]);
    }
    if args.len() == 3 && args[0] == "--find" {
        return find(&args[1], &args[2]);
    }
    let mut pos = Vec::new();
    let mut about: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(k) = a.strip_prefix("--") {
            let v = args.get(i + 1).unwrap_or_else(|| fail(&format!("{a} needs a value")));
            let key = if k == "date" { "converted" } else { k };
            if !["title", "abbr", "lang", "copyright", "source", "converted", "dir"].contains(&key) {
                fail(&format!("unknown option {a}"));
            }
            about.push((key.to_string(), v.clone()));
            i += 2;
        } else {
            pos.push(a.clone());
            i += 1;
        }
    }
    if pos.len() != 2 {
        fail("usage: mkbible SRC_DIR OUT.bible [--title T] [--abbr A] [--lang L] [--copyright C] [--source S] [--date D]");
    }
    let mut names: Vec<_> = fs::read_dir(&pos[0])
        .unwrap_or_else(|e| fail(&format!("{}: {e}", pos[0])))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "usfm" || x == "sfm" || x == "SFM"))
        .collect();
    names.sort();
    let mut books = Vec::new();
    let mut bad = 0;
    for p in &names {
        let src = fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{}: {e}", p.display())));
        let Some(b) = usfm::parse(&src) else { continue };
        if bible::books::is_peripheral(&b.code) {
            continue;
        }
        let want = src.matches("\\v ").count();
        let got: usize = b.chapters.iter().map(|c| c.verses.len()).sum();
        if want != got {
            eprintln!("{}: {} \\v markers, {} verses", b.code, want, got);
            bad += 1;
        }
        books.push(b);
    }
    if books.is_empty() {
        fail("no books found");
    }
    if !about.iter().any(|(k, _)| k == "converted") {
        about.push(("converted".into(), "mkbible 1.0".into()));
    }
    let about_ref: Vec<(&str, &str)> = about.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let data = bible::make(&about_ref, &books);
    fs::write(&pos[1], &data).unwrap_or_else(|e| fail(&format!("{}: {e}", pos[1])));
    let mut src = data.as_slice();
    let b = Bible::open(&mut src).unwrap_or_else(|| fail("the file written does not read back"));
    // the longest chapter as the app shows it: a text view holds 32,767 bytes
    let (longest, at) = books
        .iter()
        .flat_map(|b| b.chapters.iter().map(move |c| (bible::render::chapter(&c.text, "Psalm 119").len(), format!("{} {}", b.code, c.number))))
        .max()
        .unwrap();
    if longest > 32_000 {
        eprintln!("mkbible: {at} is {longest} bytes shown, more than a text view holds");
    }
    let notes_n: usize = books.iter().flat_map(|b| &b.chapters).map(|c| notes(&c.text).len()).sum();
    println!(
        "{}: {} books, {} chapters, {} verses, {} footnotes; {} KB ({} KB index); longest {} ({} bytes shown){}",
        pos[1],
        b.books.len(),
        b.chapters.len(),
        b.verse_count,
        notes_n,
        data.len() / 1024,
        b.index_len / 1024,
        at,
        longest,
        if b.flags & file::F_RED != 0 { ", red letters" } else { "" }
    );
    if bad > 0 {
        fail(&format!("{bad} books lost verses"));
    }
}
