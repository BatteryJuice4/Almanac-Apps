//! The `.bible` file ("ALBIB", version 1): one translation, read in parts.
//!
//! All numbers little-endian. Offsets are from the start of the file unless said.
//!
//! - **Header**, 128 bytes: `ALBIB\0`, u16 version, u32 flags (`F_*`), then u32 pairs:
//!   about (offset, length), books (offset, count), chapters (offset, count), verses
//!   (offset, count), text (offset, length), search index (offset, length; 0 if none).
//!   The rest is zero.
//! - **About**: `key=value` lines in UTF-8 (`title`, `abbr`, `lang`, `dir`, `copyright`,
//!   `source`, `converted`).
//! - **Books**: `count` records of 16 bytes: the USFM code (3 ASCII bytes, a zero),
//!   u8 group (`books::Group`), u8 zero, u16 chapter count, u32 first chapter's index,
//!   u32 offset of its names from the start of the books section. After the records, the
//!   names: long, short and abbreviation, each ended by a zero byte.
//! - **Chapters**: 16 bytes each: u32 text offset (from the text section's start), u32
//!   text length, u16 chapter number, u16 verse count, u32 first verse's index.
//! - **Verses**: 8 bytes each: u16 number, u8 range end less the number (0: none), u8
//!   part letter (0: none), u32 offset of its `VERSE` byte in the chapter's text.
//! - **Text**: the chapters one after another, in `markup.rs`'s form.
//! - **Search index**: `search.rs`.
//!
//! A change needs a new version number; version 1 keeps being read.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::books::{self, Group};
use crate::markup::{Label, Verse, RED_ON};
use crate::usfm;

pub const MAGIC: &[u8; 6] = b"ALBIB\0";
pub const VERSION: u16 = 1;
pub const HEADER: usize = 128;

pub const F_STRONGS: u32 = 1;
pub const F_RED: u32 = 2;
pub const F_RTL: u32 = 4;

/// Somewhere to read a file from: the card on the device, memory on the PC.
pub trait Source {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>>;
}

impl Source for &[u8] {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        let s = self.get(off as usize..)?;
        Some(s[..len.min(s.len())].to_vec())
    }
}

impl Source for Vec<u8> {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        self.as_slice().read(off, len)
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn put16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn put32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// A book in an open file.
#[derive(Clone, Debug)]
pub struct BookInfo {
    pub code: String,
    pub group: Group,
    pub name: String,
    pub short: String,
    pub abbr: String,
    pub chapters: u16,
    pub first: u32,
}

/// A chapter in an open file.
#[derive(Clone, Copy, Debug)]
pub struct ChapterInfo {
    pub text_off: u32,
    pub text_len: u32,
    pub number: u16,
    pub verses: u16,
    pub first_verse: u32,
}

/// An open translation: its header, about lines, books and chapters (all small: about
/// 30 KB for a whole Bible); verses and text are read as needed.
pub struct Bible {
    pub flags: u32,
    pub about: Vec<(String, String)>,
    pub books: Vec<BookInfo>,
    pub chapters: Vec<ChapterInfo>,
    pub verses_off: u32,
    pub verse_count: u32,
    pub text_off: u32,
    pub text_len: u32,
    pub index_off: u32,
    pub index_len: u32,
}

impl Bible {
    pub fn open(src: &mut dyn Source) -> Option<Bible> {
        let h = src.read(0, HEADER)?;
        if h.len() < HEADER || &h[..6] != MAGIC || u16_at(&h, 6) != VERSION {
            return None;
        }
        let f = |i: usize| u32_at(&h, 12 + i * 4);
        let (about_off, about_len, books_off, books_n, ch_off, ch_n) = (f(0), f(1), f(2), f(3), f(4), f(5));
        let (verses_off, verse_count, text_off, text_len, index_off, index_len) = (f(6), f(7), f(8), f(9), f(10), f(11));
        if books_n > 1000 || ch_n > 100_000 {
            return None;
        }
        let about_b = src.read(about_off, about_len as usize)?;
        let about = String::from_utf8_lossy(&about_b)
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
            .collect();
        // the books section's length: up to the chapters section, which follows it
        let books_len = ch_off.checked_sub(books_off)? as usize;
        let bb = src.read(books_off, books_len)?;
        if bb.len() < books_n as usize * 16 {
            return None;
        }
        let mut books = Vec::new();
        for i in 0..books_n as usize {
            let r = &bb[i * 16..i * 16 + 16];
            let code = String::from_utf8_lossy(&r[..3]).to_string();
            let mut names = bb.get(u32_at(r, 12) as usize..).unwrap_or(&[]).split(|&c| c == 0);
            let mut name = || names.next().map(|n| String::from_utf8_lossy(n).to_string()).unwrap_or_default();
            let (name, short, abbr) = (name(), name(), name());
            books.push(BookInfo { code, group: Group::from_u8(r[4]), name, short, abbr, chapters: u16_at(r, 6), first: u32_at(r, 8) });
        }
        let cb = src.read(ch_off, ch_n as usize * 16)?;
        if cb.len() < ch_n as usize * 16 {
            return None;
        }
        let chapters = (0..ch_n as usize)
            .map(|i| {
                let r = &cb[i * 16..];
                ChapterInfo { text_off: u32_at(r, 0), text_len: u32_at(r, 4), number: u16_at(r, 8), verses: u16_at(r, 10), first_verse: u32_at(r, 12) }
            })
            .collect();
        let flags = u32_at(&h, 8);
        Some(Bible { flags, about, books, chapters, verses_off, verse_count, text_off, text_len, index_off, index_len })
    }

    pub fn about(&self, key: &str) -> &str {
        self.about.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }

    pub fn book(&self, code: &str) -> Option<usize> {
        self.books.iter().position(|b| b.code == code)
    }

    /// The chapter's index from a book and a chapter number.
    pub fn chapter(&self, book: usize, number: u16) -> Option<usize> {
        let b = self.books.get(book)?;
        let first = b.first as usize;
        (first..first + b.chapters as usize).find(|&i| self.chapters[i].number == number)
    }

    /// The book a chapter index is in.
    pub fn book_of(&self, chapter: usize) -> usize {
        self.books.iter().rposition(|b| (b.first as usize) <= chapter).unwrap_or(0)
    }

    pub fn text(&self, src: &mut dyn Source, chapter: usize) -> Option<Vec<u8>> {
        let c = self.chapters.get(chapter)?;
        src.read(self.text_off + c.text_off, c.text_len as usize)
    }

    pub fn verses(&self, src: &mut dyn Source, chapter: usize) -> Vec<Verse> {
        let Some(c) = self.chapters.get(chapter) else { return Vec::new() };
        let Some(b) = src.read(self.verses_off + c.first_verse * 8, c.verses as usize * 8) else { return Vec::new() };
        b.chunks_exact(8).map(verse_from).collect()
    }

    /// Verse number `n` of the whole file (the search index counts verses this way):
    /// its chapter and its label.
    pub fn verse_at(&self, src: &mut dyn Source, n: u32) -> Option<(usize, Verse)> {
        let ch = self.chapters.partition_point(|c| c.first_verse <= n).checked_sub(1)?;
        let b = src.read(self.verses_off + n * 8, 8)?;
        (b.len() == 8).then(|| (ch, verse_from(&b)))
    }
}

fn verse_from(r: &[u8]) -> Verse {
    let num = u16_at(r, 0);
    let to = if r[2] != 0 { num + r[2] as u16 } else { 0 };
    Verse { label: Label { num, to, part: r[3] }, offset: u32_at(r, 4) }
}

/// Writes a translation: its about lines and its books (any order: listed in the
/// app's order, unknown books after the known ones, as the file had them).
pub fn write(about: &[(&str, &str)], books_in: &[usfm::Book], index: &[u8]) -> Vec<u8> {
    let mut books: Vec<&usfm::Book> = books_in.iter().filter(|b| !b.chapters.is_empty()).collect();
    books.sort_by_key(|b| books::order(&b.code)); // stable: unknown books keep their order
    let mut flags = 0;
    let mut about_s = String::new();
    for (k, v) in about {
        if !v.is_empty() {
            about_s.push_str(k);
            about_s.push('=');
            about_s.push_str(&v.replace('\n', " "));
            about_s.push('\n');
        }
        if *k == "dir" && *v == "rtl" {
            flags |= F_RTL;
        }
    }
    // books and their names
    let mut recs = Vec::new();
    let mut names = Vec::new();
    let names_base = books.len() * 16;
    let mut ch_index = 0u32;
    for b in &books {
        let mut code = [0u8; 4];
        for (i, c) in b.code.bytes().take(3).enumerate() {
            code[i] = c;
        }
        recs.extend_from_slice(&code);
        let group = books::known(&b.code).map(|(_, k)| k.group).unwrap_or(Group::Other);
        recs.push(group as u8);
        recs.push(0);
        put16(&mut recs, b.chapters.len() as u16);
        put32(&mut recs, ch_index);
        put32(&mut recs, (names_base + names.len()) as u32);
        let k = books::known(&b.code).map(|(_, k)| k);
        let pick = |own: &str, fallback: Option<&str>| if own.is_empty() { fallback.unwrap_or(&b.code).to_string() } else { own.to_string() };
        for n in [pick(&b.name, k.map(|k| k.name)), pick(&b.short, k.map(|k| k.short)), pick(&b.abbr, k.map(|k| k.abbr))] {
            names.extend_from_slice(n.as_bytes());
            names.push(0);
        }
        ch_index += b.chapters.len() as u32;
    }
    // chapters, verses and text
    let mut chs = Vec::new();
    let mut vs = Vec::new();
    let mut text = Vec::new();
    let mut v_index = 0u32;
    for b in &books {
        for c in &b.chapters {
            if c.text.contains(&RED_ON) {
                flags |= F_RED;
            }
            put32(&mut chs, text.len() as u32);
            put32(&mut chs, c.text.len() as u32);
            put16(&mut chs, c.number);
            put16(&mut chs, c.verses.len() as u16);
            put32(&mut chs, v_index);
            for v in &c.verses {
                put16(&mut vs, v.label.num);
                let d = if v.label.to > v.label.num { v.label.to - v.label.num } else { 0 };
                vs.push(if d > 255 { 0 } else { d as u8 });
                vs.push(v.label.part);
                put32(&mut vs, v.offset);
            }
            v_index += c.verses.len() as u32;
            text.extend_from_slice(&c.text);
        }
    }
    let mut out = Vec::with_capacity(HEADER + about_s.len() + recs.len() + names.len() + chs.len() + vs.len() + text.len() + index.len());
    out.extend_from_slice(MAGIC);
    put16(&mut out, VERSION);
    put32(&mut out, flags);
    let about_off = HEADER as u32;
    let books_off = about_off + about_s.len() as u32;
    let ch_off = books_off + (recs.len() + names.len()) as u32;
    let v_off = ch_off + chs.len() as u32;
    let t_off = v_off + vs.len() as u32;
    let i_off = t_off + text.len() as u32;
    for v in [
        about_off,
        about_s.len() as u32,
        books_off,
        books.len() as u32,
        ch_off,
        (chs.len() / 16) as u32,
        v_off,
        v_index,
        t_off,
        text.len() as u32,
        if index.is_empty() { 0 } else { i_off },
        index.len() as u32,
    ] {
        put32(&mut out, v);
    }
    out.resize(HEADER, 0);
    out.extend_from_slice(about_s.as_bytes());
    out.extend_from_slice(&recs);
    out.extend_from_slice(&names);
    out.extend_from_slice(&chs);
    out.extend_from_slice(&vs);
    out.extend_from_slice(&text);
    out.extend_from_slice(index);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::verse_text;

    #[test]
    fn round_trip() {
        let john = usfm::parse("\\id JHN\n\\h John\n\\c 3\n\\p\n\\v 16 For God so loved the world.\n\\v 17 For God sent not.\n").unwrap();
        let gen = usfm::parse("\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning.\n\\c 2\n\\p\n\\v 1-3 Thus.\n").unwrap();
        let odd = usfm::parse("\\id XYZ\n\\toc1 Book of Zed\n\\c 1\n\\p\n\\v 1 Zed.\n").unwrap();
        let data = write(&[("title", "Test Bible"), ("abbr", "TB")], &[john, odd, gen], b"");
        let mut src = data.as_slice();
        let b = Bible::open(&mut src).unwrap();
        assert_eq!(b.about("title"), "Test Bible");
        let codes: Vec<&str> = b.books.iter().map(|b| b.code.as_str()).collect();
        assert_eq!(codes, ["GEN", "JHN", "XYZ"]);
        assert_eq!(b.books[0].name, "Genesis"); // no names in the file: English
        assert_eq!(b.books[1].short, "John");
        assert_eq!(b.books[2].name, "Book of Zed");
        assert_eq!(b.books[2].group, Group::Other);
        let jn3 = b.chapter(1, 3).unwrap();
        let vs = b.verses(&mut src, jn3);
        assert_eq!(vs.len(), 2);
        let t = b.text(&mut src, jn3).unwrap();
        assert_eq!(verse_text(&t, vs[0].offset as usize), "For God so loved the world.");
        let g2 = b.chapter(0, 2).unwrap();
        assert_eq!(b.verses(&mut src, g2)[0].label.to_string(), "1-3");
        let (ch, v) = b.verse_at(&mut src, 3).unwrap();
        assert_eq!((ch, v.label.num), (jn3, 17));
        assert_eq!(b.book_of(jn3), 1);
    }
}
