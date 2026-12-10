//! The search index at the end of a `.bible` file, and searching with it.
//!
//! Every word of the verses' text (not headings or footnotes), folded (`fold.rs`), with
//! the verses it is in, numbered across the whole file in the file's order.
//!
//! - `IDX1`, u32 word count, u32 block count, u32 directory length.
//! - The directory: per block, u32 offset of the block from the index's start, u8 length
//!   and the bytes of its first word.
//! - Blocks of up to 64 words in sorted order: per word, u8 length, the word, varint
//!   verse count, varint length of its list, then the list: varint differences between
//!   verse numbers (the first from -1, so verse 0 is 1).
//!
//! A search reads the directory (a few KB), one block per word, and the word's list.
//! Every word of the search must be in a verse; a "quoted phrase" is found by its words
//! and then checked against the verse's text.

use alloc::string::String;
use alloc::vec::Vec;

use crate::file::{Bible, Source};
use crate::fold::words;
use crate::markup::verse_text;

pub const BLOCK: usize = 64;

fn varint(o: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        o.push((v as u8) | 0x80);
        v >>= 7;
    }
    o.push(v as u8);
}

fn get_varint(b: &[u8], i: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    let mut shift = 0;
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        v |= ((c & 0x7f) as u32) << shift;
        if c & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

/// A word's verses as the index keeps them: gaps as varints, each verse once.
#[derive(Default, Clone, Debug)]
pub struct Postings {
    pub count: u32,
    pub bytes: Vec<u8>,
    last: i64,
}

impl Postings {
    pub fn new() -> Postings {
        Postings { count: 0, bytes: Vec::new(), last: -1 }
    }

    /// Adds a verse (in increasing order; the same verse again is ignored).
    pub fn push(&mut self, v: u32) {
        if v as i64 == self.last {
            return;
        }
        varint(&mut self.bytes, (v as i64 - self.last) as u32);
        self.last = v as i64;
        self.count += 1;
    }
}

/// Writes the index in passes (`convert.rs`): each pass hands over its words, sorted and
/// after the last pass's, with their verse lists; blocks come back to be appended. The
/// head (`IDX1`, counts and the directory) is made at the end and goes before them.
#[derive(Default)]
pub struct IndexWriter {
    dir: Vec<(u32, String)>, // block offsets from the first block's start
    words: u32,
    pub blocks_len: u32,
}

impl IndexWriter {
    /// One pass's words (sorted) with their verse lists already coded (`Postings`):
    /// their blocks, to append.
    pub fn add(&mut self, entries: &[(String, Postings)]) -> Vec<u8> {
        let mut blocks = Vec::new();
        for chunk in entries.chunks(BLOCK) {
            self.dir.push((self.blocks_len + blocks.len() as u32, chunk[0].0.clone()));
            for (w, p) in chunk {
                blocks.push(w.len() as u8);
                blocks.extend_from_slice(w.as_bytes());
                varint(&mut blocks, p.count);
                varint(&mut blocks, p.bytes.len() as u32);
                blocks.extend_from_slice(&p.bytes);
            }
        }
        self.words += entries.len() as u32;
        self.blocks_len += blocks.len() as u32;
        blocks
    }

    pub fn head(&self) -> Vec<u8> {
        let dir_len: usize = self.dir.iter().map(|(_, w)| 5 + w.len()).sum();
        let base = (16 + dir_len) as u32;
        let mut out = Vec::with_capacity(16 + dir_len);
        out.extend_from_slice(b"IDX1");
        out.extend_from_slice(&self.words.to_le_bytes());
        out.extend_from_slice(&(self.dir.len() as u32).to_le_bytes());
        out.extend_from_slice(&(dir_len as u32).to_le_bytes());
        for (off, w) in &self.dir {
            out.extend_from_slice(&(base + off).to_le_bytes());
            out.push(w.len() as u8);
            out.extend_from_slice(w.as_bytes());
        }
        out
    }

    /// The whole index's length once every pass is in.
    pub fn len(&self) -> u32 {
        16 + self.dir.iter().map(|(_, w)| 5 + w.len() as u32).sum::<u32>() + self.blocks_len
    }
}

/// A verse's words for the index: folded, each once, at most 255 bytes.
pub fn index_words(text: &str) -> impl Iterator<Item = String> + '_ {
    words(text).filter(|w| w.len() <= 255)
}

/// What a search asks for: words that must all be there, and phrases.
#[derive(Debug, Default)]
pub struct Query {
    pub words: Vec<String>,
    pub phrases: Vec<Vec<String>>,
}

impl Query {
    pub fn parse(s: &str) -> Query {
        let mut q = Query::default();
        let s = s.replace(['“', '”', '„'], "\"");
        for (i, part) in s.split('"').enumerate() {
            let ws: Vec<String> = words(part).collect();
            if i % 2 == 1 && ws.len() > 1 {
                q.phrases.push(ws.clone());
            }
            for w in ws {
                if !q.words.contains(&w) {
                    q.words.push(w);
                }
            }
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// A file's open index: its directory.
pub struct Index {
    off: u32,
    len: u32,
    dir: Vec<(u32, String)>,
}

impl Index {
    pub fn open(bible: &Bible, src: &mut dyn Source) -> Option<Index> {
        if bible.index_len < 16 {
            return None;
        }
        let h = src.read(bible.index_off, 16)?;
        if h.len() < 16 || &h[..4] != b"IDX1" {
            return None;
        }
        let nblocks = u32::from_le_bytes([h[8], h[9], h[10], h[11]]) as usize;
        let dir_len = u32::from_le_bytes([h[12], h[13], h[14], h[15]]) as usize;
        let d = src.read(bible.index_off + 16, dir_len)?;
        let mut dir = Vec::with_capacity(nblocks);
        let mut i = 0;
        while i + 5 <= d.len() && dir.len() < nblocks {
            let off = u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
            let l = d[i + 4] as usize;
            let w = String::from_utf8_lossy(d.get(i + 5..i + 5 + l)?).into_owned();
            dir.push((off, w));
            i += 5 + l;
        }
        Some(Index { off: bible.index_off, len: bible.index_len, dir })
    }

    /// The verses a word is in (sorted), empty if none.
    pub fn lookup(&self, src: &mut dyn Source, word: &str) -> Vec<u32> {
        let b = self.dir.partition_point(|(_, w)| w.as_str() <= word);
        if b == 0 {
            return Vec::new();
        }
        let start = self.dir[b - 1].0;
        let end = self.dir.get(b).map(|d| d.0).unwrap_or(self.len);
        let Some(blk) = src.read(self.off + start, (end - start) as usize) else { return Vec::new() };
        let mut i = 0;
        while i < blk.len() {
            let l = blk[i] as usize;
            let w = &blk[i + 1..(i + 1 + l).min(blk.len())];
            i += 1 + l;
            let (Some(count), Some(bytes)) = (get_varint(&blk, &mut i), get_varint(&blk, &mut i)) else { break };
            if w == word.as_bytes() {
                let mut out = Vec::with_capacity(count as usize);
                let mut j = i;
                let mut prev: i64 = -1;
                while j < i + bytes as usize {
                    let Some(d) = get_varint(&blk, &mut j) else { break };
                    prev += d as i64;
                    out.push(prev as u32);
                }
                return out;
            }
            i += bytes as usize;
        }
        Vec::new()
    }
}

fn intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] < b[j] {
            i += 1;
        } else if a[i] > b[j] {
            j += 1;
        } else {
            out.push(a[i]);
            i += 1;
            j += 1;
        }
    }
    out
}

/// Whether a verse's words hold the phrase.
pub fn has_phrase(text: &str, phrase: &[String]) -> bool {
    let ws: Vec<String> = words(text).collect();
    ws.windows(phrase.len()).any(|w| w == phrase)
}

/// The verses (numbered across the file) between `from` and `to` (inclusive) holding
/// every word of the query and its phrases, up to `max`. `more` says whether there were
/// more than that.
pub fn search(bible: &Bible, index: &Index, src: &mut dyn Source, q: &Query, from: u32, to: u32, max: usize) -> (Vec<u32>, bool) {
    if q.is_empty() {
        return (Vec::new(), false);
    }
    let mut lists: Vec<Vec<u32>> = q.words.iter().map(|w| index.lookup(src, w)).collect();
    lists.sort_by_key(|l| l.len());
    let mut hits: Vec<u32> = lists[0].iter().copied().filter(|&v| v >= from && v <= to).collect();
    for l in &lists[1..] {
        if hits.is_empty() {
            break;
        }
        hits = intersect(&hits, l);
    }
    if q.phrases.is_empty() {
        let more = hits.len() > max;
        hits.truncate(max);
        return (hits, more);
    }
    // phrases: check each verse's text, a chapter read once for its verses
    let mut out = Vec::new();
    let mut cached: Option<(usize, Vec<u8>)> = None;
    for v in hits {
        let Some((ch, verse)) = bible.verse_at(src, v) else { continue };
        if cached.as_ref().map(|c| c.0) != Some(ch) {
            cached = bible.text(src, ch).map(|t| (ch, t));
        }
        let Some((_, t)) = cached.as_ref() else { continue };
        let text = verse_text(t, verse.offset as usize);
        if q.phrases.iter().all(|p| has_phrase(&text, p)) {
            if out.len() == max {
                return (out, true);
            }
            out.push(v);
        }
    }
    (out, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usfm;

    #[test]
    fn finds_words_and_phrases() {
        let gen = usfm::parse("\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning God created the heaven.\n\\v 2 And the earth was without form.\n").unwrap();
        let jhn = usfm::parse("\\id JHN\n\\c 1\n\\p\n\\v 1 In the beginning was the Word.\n\\v 2 The same was in the beginning with God.\n").unwrap();
        let data = crate::make(&[("title", "T")], &[gen, jhn]);
        let mut src = data.as_slice();
        let b = Bible::open(&mut src).unwrap();
        let ix = Index::open(&b, &mut src).unwrap();
        assert_eq!(ix.lookup(&mut src, "beginning"), [0, 2, 3]);
        assert_eq!(ix.lookup(&mut src, "zebra"), Vec::<u32>::new());
        let s = |q: &str| search(&b, &ix, &mut data.as_slice(), &Query::parse(q), 0, u32::MAX, 10).0;
        assert_eq!(s("God beginning"), [0, 3]);
        assert_eq!(s("\"the beginning God\""), [0]);
        assert_eq!(s("“beginning with”"), [3]);
        assert_eq!(s("EARTH"), [1]);
        assert_eq!(search(&b, &ix, &mut src, &Query::parse("the"), 2, 3, 1), (alloc::vec![2], true));
    }
}
