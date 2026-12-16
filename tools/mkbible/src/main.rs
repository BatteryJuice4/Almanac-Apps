//! mkbible: a `.bible` file for the Almanac Bible app from a folder of USFM files (one
//! book a file, such as eBible.org's `*_usfm.zip` unpacked), made by the same code the
//! device uses (`crates/bible`), so both write identical files. SRC may also be an OSIS,
//! Zefania, USX or VPL file, a zip, or a folder of such files: those are imported as the
//! device imports them (`convert::Import`), with the title, abbreviation, language and
//! copyright the files give unless the options say otherwise.
//!
//!   mkbible SRC OUT.bible [--title T] [--abbr A] [--lang L] [--copyright C]
//!                         [--source S] [--date YYYY-MM-DD]
//!   mkbible --usfm SRC     prints the USFM text an OSIS, Zefania, USX or VPL source becomes
//!   mkbible --show FILE.bible "John 3"     prints a chapter, to check a file
//!   mkbible --find FILE.bible 'love "one another"'   searches it
//!   mkbible --xref cross_references.txt|.zip xref.bin [--date D] [--only BOOK,BOOK:CH,...]
//!       the cross-references file from OpenBible.info's data (crates/bible/src/xref.rs);
//!       --only keeps references from those books or chapters (the tests' small file)
//!   mkbible --xref-show xref.bin "John 3:16"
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

fn make_xref(args: &[String]) {
    let (src, out) = (&args[0], &args[1]);
    let mut date = String::from("unknown");
    let mut only: Vec<String> = Vec::new();
    let mut i = 2;
    while i + 1 < args.len() {
        match args[i].as_str() {
            "--date" => date = args[i + 1].clone(),
            "--only" => only = args[i + 1].split(',').map(|s| s.trim().to_string()).collect(),
            o => fail(&format!("unknown option {o}")),
        }
        i += 2;
    }
    let data = fs::read(src).unwrap_or_else(|e| fail(&format!("{src}: {e}")));
    let text = if src.ends_with(".zip") {
        use bible::convert::{MemStore, Store};
        let mut st = MemStore::default();
        st.write("x.zip", &data);
        let list = bible::zip::list(&mut st, "x.zip").unwrap_or_else(|| fail("not a zip"));
        let e = list.iter().find(|e| e.name.ends_with(".txt")).unwrap_or_else(|| fail("no .txt in the zip"));
        bible::zip::read(&mut st, "x.zip", e, 64 << 20).unwrap_or_else(|| fail("can't unzip"))
    } else {
        data
    };
    let mut rows = bible::xref::parse_openbible(&String::from_utf8_lossy(&text));
    if !only.is_empty() {
        // "JHN" or "JHN:3", by the USFM codes the file will hold
        rows.retain(|r| {
            let code = bible::xref::code_of(r.0 .0);
            only.iter().any(|o| match o.split_once(':') {
                Some((b, c)) => b == code && c.parse::<u16>().ok() == Some(r.0 .1),
                None => o == code,
            })
        });
    }
    let about = bible::xref::openbible_about(&date);
    let about: Vec<(&str, &str)> = about.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let bin = bible::xref::write(&about, &rows, 0);
    fs::write(out, &bin).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    let mut s = bin.as_slice();
    let x = bible::xref::Xrefs::open(&mut s).unwrap();
    println!("{out}: {} rows read; {} verses, {} references kept; {} KB", rows.len(), x.verses(), x.total(), bin.len() / 1024);
}

fn show_xref(path: &str, r: &str) {
    let data = fs::read(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut src = data.as_slice();
    let x = bible::xref::Xrefs::open(&mut src).unwrap_or_else(|| fail("not an xref.bin"));
    let (book, cv) = r.rsplit_once(' ').unwrap_or_else(|| fail("as \"JHN 3:16\""));
    let (c, v) = cv.split_once(':').unwrap_or_else(|| fail("as \"JHN 3:16\""));
    for x in x.lookup(&mut src, &book.to_uppercase(), c.parse().unwrap_or(0), v.parse().unwrap_or(0)) {
        println!("{x}");
    }
}

/// The files of SRC (a file, or a folder's files) in a store, by name.
fn load(path: &str) -> (bible::convert::MemStore, Vec<String>) {
    use bible::convert::{MemStore, Store};
    let mut st = MemStore::default();
    let mut names = Vec::new();
    let p = std::path::Path::new(path);
    let files: Vec<std::path::PathBuf> = if p.is_dir() {
        let mut v: Vec<_> = fs::read_dir(p).unwrap_or_else(|e| fail(&format!("{path}: {e}"))).filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect();
        v.sort();
        v
    } else {
        vec![p.to_path_buf()]
    };
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        st.write(&name, &fs::read(&f).unwrap_or_else(|e| fail(&format!("{}: {e}", f.display()))));
        names.push(name);
    }
    (st, names)
}

/// Prints the USFM text a source becomes.
fn to_usfm(path: &str) {
    use bible::convert::{self, At, Store};
    let (mut st, names) = load(path);
    let srcs = convert::sources(&mut st, &names);
    if srcs.is_empty() {
        fail("no source found");
    }
    for s in &srcs {
        let data = match &s.at {
            At::File(n) => st.read(n, 0, usize::MAX).unwrap(),
            At::Zip(z, e) => bible::zip::read(&mut st, z, e, convert::MAX_SOURCE).unwrap_or_else(|| fail("can't unzip")),
            At::Part { .. } => continue,
        };
        if s.kind.is_usfm() {
            print!("{}", String::from_utf8_lossy(&data));
            continue;
        }
        let mut out = bible::emit::Usfm::default();
        bible::formats::converter(s.kind).feed(&data, true, &mut out);
        print!("{}", out.take());
    }
}

/// Makes OUT from sources the device imports (OSIS, Zefania, USX, VPL, zips).
fn make_other(path: &str, out: &str, mut about: Vec<(String, String)>) {
    use bible::convert::{self, Import, Step};
    let (mut st, names) = load(path);
    let srcs = convert::sources(&mut st, &names);
    if srcs.is_empty() {
        fail("no source found: USFM, USX, OSIS, Zefania or VPL files, or a zip of them");
    }
    let kind = srcs[0].kind;
    let found = convert::describe(&mut st, &names, &srcs);
    let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    for (k, v) in [("title", found.title.clone()), ("abbr", found.abbr.clone()), ("lang", found.lang.clone()), ("copyright", found.copyright.clone()), ("title", stem)] {
        if !v.is_empty() && !about.iter().any(|(a, _)| a == k) {
            about.push((k.to_string(), v));
        }
    }
    if !about.iter().any(|(k, _)| k == "converted") {
        about.push(("converted".into(), "mkbible 1.0".into()));
    }
    let about_ref: Vec<(&str, &str)> = about.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut imp = Import::new(&mut st, srcs, &about_ref, "out.bible");
    loop {
        match imp.step(&mut st, u32::MAX) {
            Step::Working(..) => {}
            Step::Done => break,
            Step::Failed(why) => fail(&why),
        }
    }
    let data = st.files.remove("out.bible").unwrap();
    fs::write(out, &data).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    let mut src = data.as_slice();
    let b = Bible::open(&mut src).unwrap_or_else(|| fail("the file written does not read back"));
    println!(
        "{out}: from {}, {} books, {} chapters, {} verses; {} KB ({} KB index){}{}; title \"{}\"",
        kind.name(),
        b.books.len(),
        b.chapters.len(),
        b.verse_count,
        data.len() / 1024,
        b.index_len / 1024,
        if b.flags & file::F_RED != 0 { ", red letters" } else { "" },
        if b.flags & file::F_ITALIC != 0 { ", italics" } else { "" },
        b.about("title")
    );
    if !imp.skipped.is_empty() {
        println!("left out: {}", imp.skipped.join(", "));
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--usfm" {
        return to_usfm(&args[1]);
    }
    if args.len() >= 3 && args[0] == "--xref" {
        return make_xref(&args[1..]);
    }
    if args.len() == 3 && args[0] == "--xref-show" {
        return show_xref(&args[1], &args[2]);
    }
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
        fail("usage: mkbible SRC OUT.bible [--title T] [--abbr A] [--lang L] [--copyright C] [--source S] [--date D]");
    }
    // anything but a folder of USFM files goes through the device's importer
    let src_path = std::path::Path::new(&pos[0]);
    let usfm_dir = src_path.is_dir()
        && fs::read_dir(src_path).map(|d| d.filter_map(|e| e.ok()).any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("usfm") || x.eq_ignore_ascii_case("sfm")))).unwrap_or(false);
    if !usfm_dir {
        return make_other(&pos[0], &pos[1], about);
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
        "{}: {} books, {} chapters, {} verses, {} footnotes; {} KB ({} KB index); longest {} ({} bytes shown){}{}",
        pos[1],
        b.books.len(),
        b.chapters.len(),
        b.verse_count,
        notes_n,
        data.len() / 1024,
        b.index_len / 1024,
        at,
        longest,
        if b.flags & file::F_RED != 0 { ", red letters" } else { "" },
        if b.flags & file::F_ITALIC != 0 { ", italics" } else { "" }
    );
    if bad > 0 {
        fail(&format!("{bad} books lost verses"));
    }
}
