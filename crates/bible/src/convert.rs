//! Making a `.bible` file a step at a time, in little memory: the device's importer (USFM,
//! USX, OSIS, Zefania or VPL files, or zips of them, in the app's folder) and `make` on the
//! PC share it, so both write the same bytes (the index's passes cut its blocks as one pass
//! would).
//!
//! Sources other than USFM are first turned into USFM text in `conv-usfm.tmp`, a piece at
//! a time (a zipped one inflated as it is read, `inflate::Stream`), and their books are
//! then read from there like USFM files.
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

use alloc::boxed::Box;

use crate::books;
use crate::emit::Usfm;
use crate::file::Builder;
use crate::formats::{self, About, Kind, ToUsfm};
use crate::inflate;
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
pub const T_USFM: &str = "conv-usfm.tmp";
const TEMPS: [&str; 6] = [T_VERSES, T_TEXT, T_INDEX, T_SRC, T_OUT, T_USFM];

/// How much is read, copied or inflated at once.
const PIECE: u32 = 64 * 1024;
/// The biggest book source taken (Jeremiah is about 1 MB).
pub const MAX_BOOK: usize = 8 * 1024 * 1024;
/// The biggest whole-Bible source taken (an OSIS file with Strong's numbers is ~30 MB).
pub const MAX_SOURCE: usize = 256 * 1024 * 1024;

/// The file-building half: books in, the finished file out.
pub struct Writer {
    pub b: Builder,
    /// Rough bytes the index's lists take, by a word's `key`, to plan the passes.
    weight: Vec<u32>,
    /// Where each pass's words start (bytes of a word); a pass ends where the next starts.
    passes: Vec<Vec<u8>>,
    idx: IndexWriter,
    map: BTreeMap<String, Postings>,
    /// Words held over to the next pass so blocks are cut as in one pass.
    pending: Vec<(String, Postings)>,
    /// About how much heap the pass's lists take.
    mem: usize,
    ok: bool,
}

impl Writer {
    pub fn new(store: &mut dyn Store, about: &[(&str, &str)]) -> Writer {
        for t in TEMPS {
            store.remove(t);
        }
        Writer { b: Builder::new(about), weight: alloc::vec![0; KEYS], passes: Vec::new(), idx: IndexWriter::default(), map: BTreeMap::new(), pending: Vec::new(), mem: 0, ok: true }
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
                    self.weight[slot(key(&w))] += 7;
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
        self.passes.push(Vec::new());
        let mut sum = 0u32;
        for k in all_keys() {
            let w = self.weight[slot(k)];
            if sum > 0 && sum.saturating_add(w) > budget {
                self.passes.push(key_start(k));
                sum = 0;
            }
            sum = sum.saturating_add(w);
        }
    }

    pub fn passes(&self) -> usize {
        self.passes.len()
    }

    /// One book's words for pass `pass`. If the pass's lists outgrow `budget` (the plan
    /// guesses their size, and a language with many word forms takes more), the pass is
    /// split in two and `false` returned: start it again from the first book.
    pub fn index_book(&mut self, store: &mut dyn Store, pass: usize, book: usize, budget: u32) -> bool {
        let lo = self.passes[pass].clone();
        let hi = self.passes.get(pass + 1).cloned();
        let Some(bm) = self.b.books.get(book) else { return true };
        let first = bm.first as usize;
        for ci in first..first + bm.chapters as usize {
            let c = self.b.chapters[ci].clone();
            let (Some(text), Some(vs)) = (store.read(T_TEXT, c.text_off, c.text_len as usize), store.read(T_VERSES, c.first_verse * 8, c.verses as usize * 8)) else {
                self.ok = false;
                return true;
            };
            for (k, rec) in vs.chunks(8).enumerate() {
                let off = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]) as usize;
                let n = c.first_verse + k as u32;
                for w in index_words(&verse_text(&text, off)) {
                    let wb = w.as_bytes();
                    if wb >= lo.as_slice() && hi.as_ref().is_none_or(|h| wb < h.as_slice()) {
                        // heap use: a new word's entry, its string and list; a list's growth
                        let len = w.len();
                        let p = match self.map.entry(w) {
                            alloc::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                            alloc::collections::btree_map::Entry::Vacant(e) => {
                                self.mem += ENTRY + len;
                                e.insert(Postings::new())
                            }
                        };
                        let cap = p.bytes.capacity();
                        p.push(n);
                        self.mem += p.bytes.capacity() - cap;
                    }
                }
            }
            if self.mem > budget as usize && self.split(pass) {
                self.map.clear();
                self.mem = 0;
                return false;
            }
        }
        true
    }

    /// Splits pass `pass` at the middle of the words it has found; false if it can't be.
    fn split(&mut self, pass: usize) -> bool {
        if self.map.len() < 2 {
            return false;
        }
        let mid = self.map.keys().nth(self.map.len() / 2).unwrap().as_bytes().to_vec();
        if mid.as_slice() <= self.passes[pass].as_slice() {
            return false;
        }
        self.passes.insert(pass + 1, mid);
        true
    }

    /// Ends a pass: its words' blocks go to the index's working file (the last part
    /// block waits for the next pass, unless this is the `last`).
    pub fn end_pass(&mut self, store: &mut dyn Store, last: bool) {
        let mut entries = core::mem::take(&mut self.pending);
        entries.reserve_exact(self.map.len());
        entries.extend(core::mem::take(&mut self.map));
        if !last {
            let keep = entries.len() % BLOCK;
            self.pending = entries.split_off(entries.len() - keep);
        }
        self.mem = 0;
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

/// A word's place for planning the index's passes, in the words' order: its first byte,
/// and for a letter outside ASCII (Greek, Cyrillic ...: their words share a few first
/// bytes) its second byte's low six bits too.
fn key(w: &str) -> u16 {
    let b = w.as_bytes();
    let b0 = b[0] as u16;
    if b0 >= 0xC0 && b.len() > 1 {
        b0 * 64 + (b[1] & 0x3F) as u16
    } else {
        b0 * 64
    }
}

/// Where words with key `k` start.
fn key_start(k: u16) -> Vec<u8> {
    let b0 = (k / 64) as u8;
    if b0 >= 0xC0 {
        alloc::vec![b0, 0x80 | (k % 64) as u8]
    } else {
        alloc::vec![b0]
    }
}

/// Weights kept: one for each ASCII or continuation first byte, 64 for each lead byte.
const KEYS: usize = 0xC0 + 64 * 64;

fn slot(k: u16) -> usize {
    let b0 = (k / 64) as usize;
    if b0 < 0xC0 {
        b0
    } else {
        0xC0 + (b0 - 0xC0) * 64 + (k % 64) as usize
    }
}

/// The keys words can have, in order.
fn all_keys() -> impl Iterator<Item = u16> {
    (0u16..0xC0).map(|b| b * 64).chain(0xC0 * 64..256 * 64)
}

/// Heap a new word's entry takes besides its letters: the map's share of a node, the
/// string's and list's headers and first allocations, and its place in the list the pass
/// ends with.
const ENTRY: usize = 176;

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
        w.index_book(&mut store, 0, book, u32::MAX);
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

/// Where a source is: a file in the app's folder, a file in a zip there, or (once
/// converted) a book's USFM text in `T_USFM`.
#[derive(Clone, Debug)]
pub enum At {
    File(String),
    Zip(String, zip::Entry),
    Part { from: String, code: String, off: u32, len: u32 },
}

/// A source and its format.
#[derive(Clone, Debug)]
pub struct Src {
    pub kind: Kind,
    pub at: At,
}

impl Src {
    /// The name to show (a zip's own file names its entry).
    pub fn name(&self) -> &str {
        match &self.at {
            At::File(n) => n,
            At::Zip(_, e) => &e.name,
            At::Part { from, .. } => from,
        }
    }

    /// The file in the app's folder it comes from.
    pub fn file(&self) -> &str {
        match &self.at {
            At::File(n) | At::Zip(n, _) => n,
            At::Part { from, .. } => from,
        }
    }

    fn size(&self, store: &mut dyn Store) -> u32 {
        match &self.at {
            At::File(n) => store.size(n).unwrap_or(0),
            At::Zip(_, e) => e.size,
            At::Part { len, .. } => *len,
        }
    }

    fn start(&self, store: &mut dyn Store, n: usize) -> Option<Vec<u8>> {
        match &self.at {
            At::File(f) => store.read(f, 0, n),
            At::Zip(z, e) => zip::read_start(store, z, e, n),
            At::Part { off, len, .. } => store.read(T_USFM, *off, n.min(*len as usize)),
        }
    }
}

/// Whether the name alone settles that a file is a USFM book.
fn usfm_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".usfm") || n.ends_with(".sfm") || n.ends_with(".ptx")
}

/// Whether a file could be a source (its first bytes say which kind).
fn maybe_source(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".usx", ".xml", ".osis", ".zef", ".txt", ".vpl", ".tsv", ".tab"].iter().any(|e| n.ends_with(e)) && !n.ends_with("metadata.xml")
}

/// The book code on a source's `\id` line.
pub fn id_of(start: &[u8]) -> Option<String> {
    let s = core::str::from_utf8(start).unwrap_or("");
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let i = s.find("\\id ")?;
    let code: String = s[i + 4..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (code.len() == 3).then(|| code.to_ascii_uppercase())
}

/// The sources among `names`: files and zips' files in any format read, all of the one
/// format that comes first (USFM, USX, OSIS, Zefania, VPL, tab-separated), so a zip
/// holding a translation in several forms (eBible.org's VPL zips: text, XML, SQL) gives
/// it once.
pub fn sources(store: &mut dyn Store, names: &[String]) -> Vec<Src> {
    let mut out = Vec::new();
    let look = |store: &mut dyn Store, name: &str, at: At, out: &mut Vec<Src>| {
        let kind = if usfm_name(name) {
            Some(Kind::Usfm)
        } else if maybe_source(name) {
            let src = Src { kind: Kind::Usfm, at: at.clone() };
            src.start(store, 4096).and_then(|st| formats::kind_of(name, &st))
        } else {
            None
        };
        if let Some(kind) = kind {
            out.push(Src { kind, at });
        }
    };
    for n in names {
        if n.to_ascii_lowercase().ends_with(".zip") {
            if let Some(list) = zip::list(store, n) {
                for e in list {
                    let name = e.name.clone();
                    look(store, &name, At::Zip(n.clone(), e), &mut out);
                }
            }
        } else {
            look(store, n, At::File(n.clone()), &mut out);
        }
    }
    if let Some(best) = out.iter().map(|s| s.kind).min() {
        out.retain(|s| s.kind == best);
    }
    out
}

/// What the sources say about their translation (title, abbreviation, language,
/// copyright): an OSIS or Zefania file's header, or a `metadata.xml` beside USX files
/// (in the same zip, or in the folder).
pub fn describe(store: &mut dyn Store, names: &[String], srcs: &[Src]) -> About {
    let mut found = Vec::new();
    for s in srcs.iter().take(4) {
        if let Some(st) = s.start(store, 16384) {
            found.push(formats::about(Some(s.kind), s.name(), &st));
        }
    }
    let meta = |n: &str| n.rsplit('/').next().unwrap_or(n).eq_ignore_ascii_case("metadata.xml");
    let mut zips: Vec<&str> = srcs.iter().filter_map(|s| match &s.at {
        At::Zip(z, _) => Some(z.as_str()),
        _ => None,
    }).collect();
    zips.dedup();
    for z in zips {
        if let Some(list) = zip::list(store, z) {
            if let Some(e) = list.iter().find(|e| meta(&e.name)) {
                if let Some(d) = zip::read(store, z, e, 256 * 1024) {
                    found.push(formats::about(None, &e.name, &d));
                }
            }
        }
    }
    for n in names.iter().filter(|n| meta(n)) {
        if let Some(d) = store.read(n, 0, 256 * 1024) {
            found.push(formats::about(None, n, &d));
        }
    }
    formats::about_all(found)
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
    /// Turning source `i` (not USFM) into USFM text, `off` bytes read.
    Convert { i: usize, off: u32 },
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
    /// The source being read (a file, `T_SRC` for a zipped book, `T_USFM` for a converted
    /// one), where its text starts there, and its size.
    reading: Option<(String, u32, u32)>,
    /// Converting: the format's reader, a zipped source's inflater, the USFM made.
    conv: Option<Box<dyn ToUsfm>>,
    stream: Option<inflate::Stream>,
    usfm: Usfm,
    /// The bytes of sources to convert, and how many are done (for the progress).
    conv_total: u64,
    conv_done: u64,
    /// Where reading books starts in the progress (5, or 20 after converting).
    lo: u32,
    /// The file each converted book came from.
    conv_names: Vec<String>,
    /// The index's progress last shown.
    shown: u32,
    pub skipped: Vec<String>,
    /// How much source is read at once (a step); smaller in tests.
    pub piece: u32,
}

impl Import {
    /// Imports `srcs` into `out` (a file name ending .bible) with these about lines.
    pub fn new(store: &mut dyn Store, srcs: Vec<Src>, about: &[(&str, &str)], out: &str) -> Import {
        let w = Writer::new(store, about);
        let conv_total: u64 = srcs.iter().filter(|s| !s.kind.is_usfm()).map(|s| s.size(store) as u64).sum();
        let converting = srcs.iter().any(|s| !s.kind.is_usfm());
        Import {
            srcs,
            order: Vec::new(),
            stage: if converting { Stage::Convert { i: 0, off: 0 } } else { Stage::Scan(0) },
            w,
            out: out.to_string(),
            parser: None,
            reading: None,
            skipped: Vec::new(),
            piece: PIECE,
            conv: None,
            stream: None,
            usfm: Usfm::default(),
            conv_total,
            conv_done: 0,
            lo: if converting { 20 } else { 5 },
            conv_names: Vec::new(),
            shown: 0,
        }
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

    /// A piece of a source being converted: the bytes, and whether it was the last.
    fn convert_piece(&mut self, store: &mut dyn Store, i: usize, off: u32) -> Result<(Vec<u8>, bool), String> {
        let src = &self.srcs[i];
        let size = src.size(store);
        if size as usize > MAX_SOURCE {
            return Err(format!("{} is too big", src.name()));
        }
        let piece = self.piece as usize;
        match &src.at {
            At::File(n) => {
                let d = store.read(n, off, piece).ok_or_else(|| format!("Couldn't read {}", n))?;
                let last = d.is_empty() || off + d.len() as u32 >= size;
                Ok((d, last))
            }
            At::Zip(z, e) => {
                let (start, packed) = zip::data_range(store, z, e).ok_or_else(|| format!("Couldn't read {} in {}", e.name, z))?;
                if zip::is_stored(e) {
                    let d = store.read(z, start + off, piece.min((packed - off.min(packed)) as usize)).ok_or_else(|| format!("Couldn't read {} in {}", e.name, z))?;
                    let last = d.is_empty() || off + d.len() as u32 >= size;
                    return Ok((d, last));
                }
                let stream = self.stream.get_or_insert_with(inflate::Stream::new);
                let z2 = z.clone();
                let mut fetch = |o: u32| {
                    if o >= packed {
                        return Some(Vec::new());
                    }
                    store.read(&z2, start + o, (PIECE.min(packed - o)) as usize)
                };
                let d = stream.next(&mut fetch, piece, MAX_SOURCE).ok_or_else(|| format!("{} in {} is damaged", e.name, z))?;
                let last = stream.finished();
                if last && stream.total() != e.size as usize {
                    return Err(format!("{} in {} is damaged", e.name, z));
                }
                Ok((d, last))
            }
            At::Part { .. } => Ok((Vec::new(), true)),
        }
    }

    pub fn step(&mut self, store: &mut dyn Store, budget: u32) -> Step {
        match self.stage {
            Stage::Convert { i, off } => {
                if i >= self.srcs.len() {
                    // the books made become sources like USFM files
                    let total = self.usfm.base;
                    let found: Vec<(String, u32)> = core::mem::take(&mut self.usfm.books);
                    let mut srcs: Vec<Src> = self.srcs.iter().filter(|s| s.kind.is_usfm()).cloned().collect();
                    let names = self.conv_names.clone();
                    for (k, (code, at)) in found.iter().enumerate() {
                        let end = found.get(k + 1).map(|b| b.1).unwrap_or(total);
                        srcs.push(Src { kind: Kind::Usfm, at: At::Part { from: names.get(k).cloned().unwrap_or_default(), code: code.clone(), off: *at, len: end - at } });
                    }
                    self.srcs = srcs;
                    self.stage = Stage::Scan(0);
                    return Step::Working(self.lo, "Looking at the books".to_string());
                }
                if self.srcs[i].kind.is_usfm() {
                    self.stage = Stage::Convert { i: i + 1, off: 0 };
                    return self.step(store, budget);
                }
                if self.conv.is_none() {
                    self.conv = Some(formats::converter(self.srcs[i].kind));
                    self.stream = None;
                }
                let (data, last) = match self.convert_piece(store, i, off) {
                    Ok(r) => r,
                    Err(why) => return self.fail(store, why),
                };
                let books_before = self.usfm.books.len();
                self.conv.as_mut().unwrap().feed(&data, last, &mut self.usfm);
                for _ in books_before..self.usfm.books.len() {
                    self.conv_names.push(self.srcs[i].file().to_string());
                }
                let text = self.usfm.take();
                if !store.append(T_USFM, text.as_bytes()) {
                    return self.fail(store, "Couldn't write the working files (is the card full?)".to_string());
                }
                self.conv_done += data.len() as u64;
                let name = self.srcs[i].name().rsplit('/').next().unwrap_or("").to_string();
                if last {
                    self.conv = None;
                    self.stream = None;
                    if self.usfm.books.len() == books_before && off == 0 && data.is_empty() {
                        self.skipped.push(name.clone());
                    }
                    self.stage = Stage::Convert { i: i + 1, off: 0 };
                } else {
                    self.stage = Stage::Convert { i, off: off + data.len() as u32 };
                }
                let p = (20 * self.conv_done / self.conv_total.max(1)).min(19) as u32;
                Step::Working(p, format!("Reading {}", name))
            }
            Stage::Scan(i) => {
                if i >= self.srcs.len() {
                    // in the books' order, each book once
                    self.order.sort_by_key(|(_, c)| books::order(c));
                    self.order.dedup_by(|a, b| a.1 == b.1);
                    if self.order.is_empty() {
                        return self.fail(store, "No books found: copy in a translation's USFM, USX, OSIS, Zefania or VPL files, or a zip of them".to_string());
                    }
                    self.stage = Stage::Book { i: 0, off: 0 };
                    return Step::Working(self.lo, "Reading books".to_string());
                }
                let code = match &self.srcs[i].at {
                    At::Part { code, .. } => Some(code.clone()),
                    _ => self.srcs[i].start(store, 4096).as_deref().and_then(id_of),
                };
                match code {
                    Some(code) => self.order.push((i, code)),
                    None => self.skipped.push(self.srcs[i].name().to_string()),
                }
                self.stage = Stage::Scan(i + 1);
                let p = if self.lo > 5 { self.lo } else { (5 * (i as u32 + 1) / self.srcs.len() as u32).min(5) };
                Step::Working(p, "Looking at the files".to_string())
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
                    match &src.at {
                        At::File(n) => match store.size(n) {
                            Some(sz) => self.reading = Some((n.clone(), 0, sz)),
                            None => return self.fail(store, format!("Couldn't read {}", n)),
                        },
                        At::Part { off, len, .. } => self.reading = Some((T_USFM.to_string(), *off, *len)),
                        At::Zip(z, e) => {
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
                            self.reading = Some((T_SRC.to_string(), 0, e.size));
                        }
                    }
                    self.parser = Some(Parser::new());
                }
                let (name, base, size) = self.reading.clone().unwrap();
                // whole chapters: up to the last "\c" in the piece (more if none)
                let mut len = self.piece;
                let (piece, end) = loop {
                    let Some(mut d) = store.read(&name, base + off, len.min(size - off.min(size)) as usize) else {
                        return self.fail(store, format!("Couldn't read {}", src.name()));
                    };
                    d.truncate((size - off.min(size)) as usize);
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
                Step::Working(self.lo + (50 - self.lo) * i as u32 / self.order.len() as u32, format!("Reading {}", short))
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
                    let p = (50 + 40 * (pass as u32 + 1) / self.w.passes() as u32).max(self.shown);
                    self.shown = p;
                    return Step::Working(p, "Building the search index".to_string());
                }
                let next = if self.w.index_book(store, pass, book, budget) { book + 1 } else { 0 };
                self.stage = Stage::Index { pass, book: next };
                // passes may be split as it goes: never show less done than before
                let done = (pass * nb + book) as u32;
                let p = (50 + 40 * done / (self.w.passes() * nb) as u32).max(self.shown);
                self.shown = p;
                Step::Working(p, "Building the search index".to_string())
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
