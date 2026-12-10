//! Making a `.bible` file a step at a time, in little memory: the device's importer (USFM
//! files or a zip of them in the app's folder) and `make` on the PC share it, so both
//! write the same bytes (the index's passes cut its blocks as one pass would).
//!
//! Working files (`conv-*.tmp`, in the store): the verse records, the text and the index's
//! blocks are appended as they are made; a zipped book is inflated to `conv-src.tmp` and
//! read back a few chapters at a time; the finished file is put together in `conv-out.tmp`
//! and renamed. The index is built in passes, each taking the words starting with a range
//! of bytes, so its lists fit the heap (`budget`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::books;
use crate::file::Builder;
use crate::markup::verse_text;
use crate::search::{index_words, IndexWriter, Postings, BLOCK};
use crate::usfm::{self, Parser};
use crate::zip;

/// Files the converter reads and writes: the app's folder on the device, memory on the PC.
pub trait Store {
    fn size(&mut self, name: &str) -> Option<u32>;
    /// Up to `len` bytes at `off` (fewer at the end).
    fn read(&mut self, name: &str, off: u32, len: usize) -> Option<Vec<u8>>;
    /// Makes the file `name` hold `data`.
    fn write(&mut self, name: &str, data: &[u8]) -> bool;
    fn append(&mut self, name: &str, data: &[u8]) -> bool;
    /// Renames, replacing a file called `to`.
    fn rename(&mut self, from: &str, to: &str) -> bool;
    fn remove(&mut self, name: &str);
}

/// Files in memory.
#[derive(Default)]
pub struct MemStore {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Store for MemStore {
    fn size(&mut self, name: &str) -> Option<u32> {
        self.files.get(name).map(|f| f.len() as u32)
    }
    fn read(&mut self, name: &str, off: u32, len: usize) -> Option<Vec<u8>> {
        let f = self.files.get(name)?.get(off as usize..)?;
        Some(f[..len.min(f.len())].to_vec())
    }
    fn write(&mut self, name: &str, data: &[u8]) -> bool {
        self.files.insert(name.to_string(), data.to_vec());
        true
    }
    fn append(&mut self, name: &str, data: &[u8]) -> bool {
        self.files.entry(name.to_string()).or_default().extend_from_slice(data);
        true
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        match self.files.remove(from) {
            Some(f) => {
                self.files.insert(to.to_string(), f);
                true
            }
            None => false,
        }
    }
    fn remove(&mut self, name: &str) {
        self.files.remove(name);
    }
}

pub const T_VERSES: &str = "conv-verses.tmp";
pub const T_TEXT: &str = "conv-text.tmp";
pub const T_INDEX: &str = "conv-index.tmp";
pub const T_SRC: &str = "conv-src.tmp";
pub const T_OUT: &str = "conv-out.tmp";
const TEMPS: [&str; 5] = [T_VERSES, T_TEXT, T_INDEX, T_SRC, T_OUT];

/// How much is read, copied or inflated at once.
const PIECE: u32 = 64 * 1024;
/// The biggest book source taken (Jeremiah is about 1 MB).
pub const MAX_BOOK: usize = 8 * 1024 * 1024;

/// The file-building half: books in, the finished file out.
pub struct Writer {
    pub b: Builder,
    /// Rough bytes the index's lists take, by a word's first byte, to plan the passes.
    weight: [u32; 256],
    passes: Vec<(u8, u8)>,
    idx: IndexWriter,
    map: BTreeMap<String, Postings>,
    /// Words held over to the next pass so blocks are cut as in one pass.
    pending: Vec<(String, Postings)>,
    ok: bool,
}

impl Writer {
    pub fn new(store: &mut dyn Store, about: &[(&str, &str)]) -> Writer {
        for t in TEMPS {
            store.remove(t);
        }
        Writer { b: Builder::new(about), weight: [0; 256], passes: Vec::new(), idx: IndexWriter::default(), map: BTreeMap::new(), pending: Vec::new(), ok: true }
    }

    pub fn start_book(&mut self, header: &usfm::Book) {
        self.b.start_book(header);
    }

    pub fn add_chapters(&mut self, store: &mut dyn Store, chapters: &[usfm::Chapter]) {
        for c in chapters {
            for v in &c.verses {
                for w in index_words(&verse_text(&c.text, v.offset as usize)) {
                    // heap bytes per word in a verse while a pass runs, measured on the
                    // KJV, WEB and BSB (lists growing by doubling, the words' own entries)
                    self.weight[w.as_bytes()[0] as usize] += 7;
                }
            }
        }
        let (vs, text) = self.b.add_chapters(chapters);
        self.ok &= store.append(T_VERSES, &vs) && store.append(T_TEXT, &text);
    }

    /// Ends the book last started (left out if it had no chapters).
    pub fn end_book(&mut self) {
        if self.b.books.last().is_some_and(|b| b.chapters == 0) {
            self.b.books.pop();
        }
    }

    /// Plans the index's passes so each one's lists take about `budget` bytes.
    pub fn plan(&mut self, budget: u32) {
        self.passes.clear();
        let mut from = 0usize;
        let mut sum = 0u32;
        for c in 0..256usize {
            let w = self.weight[c];
            if c > from && sum.saturating_add(w) > budget {
                self.passes.push((from as u8, (c - 1) as u8));
                from = c;
                sum = 0;
            }
            sum = sum.saturating_add(w);
        }
        self.passes.push((from as u8, 255));
    }

    pub fn passes(&self) -> usize {
        self.passes.len()
    }

    /// One book's words for pass `pass`.
    pub fn index_book(&mut self, store: &mut dyn Store, pass: usize, book: usize) {
        let (lo, hi) = self.passes[pass];
        let Some(bm) = self.b.books.get(book) else { return };
        let first = bm.first as usize;
        for ci in first..first + bm.chapters as usize {
            let c = self.b.chapters[ci].clone();
            let (Some(text), Some(vs)) = (store.read(T_TEXT, c.text_off, c.text_len as usize), store.read(T_VERSES, c.first_verse * 8, c.verses as usize * 8)) else {
                self.ok = false;
                return;
            };
            for (k, rec) in vs.chunks(8).enumerate() {
                let off = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]) as usize;
                let n = c.first_verse + k as u32;
                for w in index_words(&verse_text(&text, off)) {
                    let f = w.as_bytes()[0];
                    if f >= lo && f <= hi {
                        self.map.entry(w).or_insert_with(Postings::new).push(n);
                    }
                }
            }
        }
    }

    /// Ends a pass: its words' blocks go to the index's working file (the last part
    /// block waits for the next pass, unless this is the `last`).
    pub fn end_pass(&mut self, store: &mut dyn Store, last: bool) {
        let mut entries = core::mem::take(&mut self.pending);
        entries.extend(core::mem::take(&mut self.map));
        if !last {
            let keep = entries.len() % BLOCK;
            self.pending = entries.split_off(entries.len() - keep);
        }
        let blocks = self.idx.add(&entries);
        self.ok &= store.append(T_INDEX, &blocks);
    }

    /// Puts the parts in `T_OUT` (the head, then pieces appended by `copy`).
    pub fn begin_out(&mut self, store: &mut dyn Store) {
        let head = self.b.head(self.idx.len());
        self.ok &= store.write(T_OUT, &head);
    }

    /// The parts after the head, in order: (working file or `None` for the index's head).
    pub fn parts() -> [Option<&'static str>; 4] {
        [Some(T_VERSES), Some(T_TEXT), None, Some(T_INDEX)]
    }

    /// Copies a piece of part `part` from `off`; the next offset, or `None` when the part
    /// is done.
    pub fn copy(&mut self, store: &mut dyn Store, part: usize, off: u32) -> Option<u32> {
        match Self::parts()[part] {
            None => {
                let h = self.idx.head();
                self.ok &= store.append(T_OUT, &h);
                None
            }
            Some(name) => {
                let size = store.size(name).unwrap_or(0);
                if off >= size {
                    return None;
                }
                match store.read(name, off, PIECE as usize) {
                    Some(d) if !d.is_empty() => {
                        self.ok &= store.append(T_OUT, &d);
                        Some(off + d.len() as u32)
                    }
                    _ => {
                        self.ok = false;
                        None
                    }
                }
            }
        }
    }

    /// Whether every write so far worked.
    pub fn ok(&self) -> bool {
        self.ok
    }
}

/// Removes the working files.
pub fn clean(store: &mut dyn Store) {
    for t in TEMPS {
        store.remove(t);
    }
}

/// A whole `.bible` file from books in memory (the PC's `make`).
pub fn make(about: &[(&str, &str)], books_in: &[usfm::Book]) -> Vec<u8> {
    let mut store = MemStore::default();
    let mut w = Writer::new(&mut store, about);
    let mut sorted: Vec<&usfm::Book> = books_in.iter().filter(|b| !b.chapters.is_empty()).collect();
    sorted.sort_by_key(|b| books::order(&b.code));
    for b in &sorted {
        w.start_book(b);
        w.add_chapters(&mut store, &b.chapters);
        w.end_book();
    }
    w.plan(u32::MAX);
    for book in 0..w.b.books.len() {
        w.index_book(&mut store, 0, book);
    }
    w.end_pass(&mut store, true);
    w.begin_out(&mut store);
    for part in 0..4 {
        let mut off = 0;
        while let Some(n) = w.copy(&mut store, part, off) {
            off = n;
        }
    }
    store.files.remove(T_OUT).unwrap_or_default()
}

// ---- importing on the device ----

/// Where a book's source is.
#[derive(Clone, Debug)]
pub enum Src {
    File(String),
    Zip(String, zip::Entry),
}

impl Src {
    pub fn name(&self) -> &str {
        match self {
            Src::File(n) => n,
            Src::Zip(_, e) => &e.name,
        }
    }
}

fn is_usfm(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".usfm") || n.ends_with(".sfm") || n.ends_with(".ptx")
}

/// The book code on a source's `\id` line.
pub fn id_of(start: &[u8]) -> Option<String> {
    let s = core::str::from_utf8(start).unwrap_or("");
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let i = s.find("\\id ")?;
    let code: String = s[i + 4..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (code.len() == 3).then(|| code.to_ascii_uppercase())
}

/// The sources among `names` (USFM files, and USFM files in zips).
pub fn sources(store: &mut dyn Store, names: &[String]) -> Vec<Src> {
    let mut out = Vec::new();
    for n in names {
        if is_usfm(n) {
            out.push(Src::File(n.clone()));
        } else if n.to_ascii_lowercase().ends_with(".zip") {
            if let Some(list) = zip::list(store, n) {
                for e in list {
                    if is_usfm(&e.name) {
                        out.push(Src::Zip(n.clone(), e));
                    }
                }
            }
        }
    }
    out
}

/// What a step did.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Still working: about how far (0-100) and on what.
    Working(u32, String),
    /// Finished: the file is in place.
    Done,
    Failed(String),
}

enum Stage {
    Scan(usize),
    /// A book (an index into `order`); `off` into its source, or the start.
    Book { i: usize, off: u32 },
    Index { pass: usize, book: usize },
    Copy { part: usize, off: u32 },
    Done,
}

/// Imports a translation a step at a time (call `step` until it isn't `Working`).
pub struct Import {
    srcs: Vec<Src>,
    /// Sources by book order, with their codes.
    order: Vec<(usize, String)>,
    stage: Stage,
    w: Writer,
    out: String,
    parser: Option<Parser>,
    /// The source being read (a file, or `T_SRC` for a zipped book) and its size.
    reading: Option<(String, u32)>,
    pub skipped: Vec<String>,
    /// How much source is read at once (a step); smaller in tests.
    pub piece: u32,
}

impl Import {
    /// Imports `srcs` into `out` (a file name ending .bible) with these about lines.
    pub fn new(store: &mut dyn Store, srcs: Vec<Src>, about: &[(&str, &str)], out: &str) -> Import {
        let w = Writer::new(store, about);
        Import { srcs, order: Vec::new(), stage: Stage::Scan(0), w, out: out.to_string(), parser: None, reading: None, skipped: Vec::new(), piece: PIECE }
    }

    pub fn books(&self) -> usize {
        self.w.b.books.len()
    }

    pub fn verses(&self) -> u32 {
        self.w.b.verses
    }

    fn fail(&mut self, store: &mut dyn Store, why: String) -> Step {
        clean(store);
        self.stage = Stage::Done;
        Step::Failed(why)
    }

    pub fn step(&mut self, store: &mut dyn Store, budget: u32) -> Step {
        match self.stage {
            Stage::Scan(i) => {
                if i >= self.srcs.len() {
                    // in the books' order, each book once
                    self.order.sort_by_key(|(_, c)| books::order(c));
                    self.order.dedup_by(|a, b| a.1 == b.1);
                    if self.order.is_empty() {
                        return self.fail(store, "No books found: copy in USFM files (.usfm or .sfm) or a zip of them".to_string());
                    }
                    self.stage = Stage::Book { i: 0, off: 0 };
                    return Step::Working(5, "Reading books".to_string());
                }
                let start = match &self.srcs[i] {
                    Src::File(n) => store.read(n, 0, 4096),
                    Src::Zip(z, e) => zip::read_start(store, z, e, 4096),
                };
                match start.as_deref().and_then(id_of) {
                    Some(code) => self.order.push((i, code)),
                    None => self.skipped.push(self.srcs[i].name().to_string()),
                }
                self.stage = Stage::Scan(i + 1);
                Step::Working((5 * (i as u32 + 1) / self.srcs.len() as u32).min(5), "Looking at the files".to_string())
            }
            Stage::Book { i, off } => {
                if i >= self.order.len() {
                    if self.w.b.books.is_empty() {
                        return self.fail(store, "No chapters found in the files".to_string());
                    }
                    self.w.plan(budget);
                    self.stage = Stage::Index { pass: 0, book: 0 };
                    return Step::Working(50, "Building the search index".to_string());
                }
                if !self.w.ok() {
                    return self.fail(store, "Couldn't write the working files (is the card full?)".to_string());
                }
                let src = self.srcs[self.order[i].0].clone();
                if self.reading.is_none() {
                    // the source as a file to read in pieces
                    match &src {
                        Src::File(n) => match store.size(n) {
                            Some(sz) => self.reading = Some((n.clone(), sz)),
                            None => return self.fail(store, format!("Couldn't read {}", n)),
                        },
                        Src::Zip(z, e) => {
                            if e.size as usize > MAX_BOOK {
                                return self.fail(store, format!("{} is too big", e.name));
                            }
                            let Some(packed) = zip::packed(store, z, e) else {
                                return self.fail(store, format!("Couldn't read {} in {}", e.name, z));
                            };
                            store.write(T_SRC, &[]);
                            let mut ok = true;
                            let n = if zip::is_stored(e) {
                                ok = store.append(T_SRC, &packed);
                                Some(packed.len())
                            } else {
                                inflate_into(store, &packed, &mut ok)
                            };
                            if n != Some(e.size as usize) || !ok {
                                return self.fail(store, format!("{} in {} is damaged", e.name, z));
                            }
                            self.reading = Some((T_SRC.to_string(), e.size));
                        }
                    }
                    self.parser = Some(Parser::new());
                }
                let (name, size) = self.reading.clone().unwrap();
                // whole chapters: up to the last "\c" in the piece (more if none)
                let mut len = self.piece;
                let (piece, end) = loop {
                    let Some(d) = store.read(&name, off, len as usize) else {
                        return self.fail(store, format!("Couldn't read {}", src.name()));
                    };
                    if off + d.len() as u32 >= size {
                        let n = d.len() as u32;
                        break (d, off + n);
                    }
                    if let Some(p) = d.windows(3).rposition(|w| w == b"\n\\c").filter(|&p| p > 0) {
                        let mut d = d;
                        d.truncate(p + 1);
                        let n = d.len() as u32;
                        break (d, off + n);
                    }
                    if len as usize >= MAX_BOOK {
                        return self.fail(store, format!("{} has a chapter too long", src.name()));
                    }
                    len *= 2;
                };
                let text = String::from_utf8_lossy(&piece);
                let p = self.parser.as_mut().unwrap();
                p.feed(&text);
                let started = off == 0;
                if started {
                    let h = p.header();
                    self.w.start_book(&h);
                }
                let chapters = p.take();
                self.w.add_chapters(store, &chapters);
                if end >= size {
                    let p = self.parser.take().unwrap();
                    if let Some(rest) = p.finish() {
                        self.w.add_chapters(store, &rest.chapters);
                    }
                    self.w.end_book();
                    self.reading = None;
                    store.remove(T_SRC);
                    self.stage = Stage::Book { i: i + 1, off: 0 };
                } else {
                    self.stage = Stage::Book { i, off: end };
                }
                let short = self.w.b.books.last().map(|b| b.names[1].clone()).unwrap_or_default();
                Step::Working(5 + 45 * i as u32 / self.order.len() as u32, format!("Reading {}", short))
            }
            Stage::Index { pass, book } => {
                let nb = self.w.b.books.len();
                if book >= nb {
                    let last = pass + 1 >= self.w.passes();
                    self.w.end_pass(store, last);
                    if last {
                        if !self.w.ok() {
                            return self.fail(store, "Couldn't write the working files (is the card full?)".to_string());
                        }
                        self.w.begin_out(store);
                        self.stage = Stage::Copy { part: 0, off: 0 };
                    } else {
                        self.stage = Stage::Index { pass: pass + 1, book: 0 };
                    }
                    return Step::Working(50 + 40 * (pass as u32 + 1) / self.w.passes() as u32, "Building the search index".to_string());
                }
                self.w.index_book(store, pass, book);
                self.stage = Stage::Index { pass, book: book + 1 };
                let done = (pass * nb + book) as u32;
                Step::Working(50 + 40 * done / (self.w.passes() * nb) as u32, "Building the search index".to_string())
            }
            Stage::Copy { part, off } => {
                if part >= 4 {
                    if !self.w.ok() {
                        return self.fail(store, "Couldn't write the file (is the card full?)".to_string());
                    }
                    if !store.rename(T_OUT, &self.out) {
                        return self.fail(store, format!("Couldn't make {}", self.out));
                    }
                    clean(store);
                    self.stage = Stage::Done;
                    return Step::Done;
                }
                self.stage = match self.w.copy(store, part, off) {
                    Some(n) => Stage::Copy { part, off: n },
                    None => Stage::Copy { part: part + 1, off: 0 },
                };
                Step::Working(90 + 2 * part as u32, "Writing the file".to_string())
            }
            Stage::Done => Step::Done,
        }
    }
}

fn inflate_into(store: &mut dyn Store, packed: &[u8], ok: &mut bool) -> Option<usize> {
    crate::inflate::inflate_to(packed, MAX_BOOK, &mut |piece: &[u8]| {
        *ok &= store.append(T_SRC, piece);
        *ok
    })
}
