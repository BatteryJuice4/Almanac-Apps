//! Cross-references: `xref.bin` in the app's folder, made on a PC by `mkbible --xref` from
//! OpenBible.info's cross-references (CC BY 4.0: the Treasury of Scripture Knowledge and
//! others, with readers' votes; `tools/getxrefs.sh`).
//!
//! The file ("ALXRF", version 1), little-endian:
//!
//! ```text
//! 0   "ALXRF\0"   6 bytes
//! 6   version     u16 (1)
//! 8   verses      u32  verses with references
//! 12  refs        u32  references in all
//! 16  books       u8   then that many 3-byte USFM book codes
//!     about       u16 length, then key=value lines (title, source, licence)
//!     (zero bytes to a multiple of 4)
//!     index       verses x 8 bytes: from (u32 key), first reference (u32)
//!     references  refs x 6 bytes: start (u24 key), end (u24 key)
//! ```
//!
//! A key is book << 16 | chapter << 8 | verse, the book an index into the file's codes.
//! The index is sorted by key; a verse's references follow each other, most voted first.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::file::Source;

const MAGIC: &[u8; 6] = b"ALXRF\0";

/// How many references a verse keeps at most (the most voted).
pub const PER_VERSE: usize = 20;

fn key(book: u8, ch: u16, v: u16) -> u32 {
    (book as u32) << 16 | (ch.min(255) as u32) << 8 | v.min(255) as u32
}

/// OSIS book names (as OpenBible.info writes them) to USFM codes.
const OSIS: [(&str, &str); 66] = [
    ("Gen", "GEN"), ("Exod", "EXO"), ("Lev", "LEV"), ("Num", "NUM"), ("Deut", "DEU"), ("Josh", "JOS"),
    ("Judg", "JDG"), ("Ruth", "RUT"), ("1Sam", "1SA"), ("2Sam", "2SA"), ("1Kgs", "1KI"), ("2Kgs", "2KI"),
    ("1Chr", "1CH"), ("2Chr", "2CH"), ("Ezra", "EZR"), ("Neh", "NEH"), ("Esth", "EST"), ("Job", "JOB"),
    ("Ps", "PSA"), ("Prov", "PRO"), ("Eccl", "ECC"), ("Song", "SNG"), ("Isa", "ISA"), ("Jer", "JER"),
    ("Lam", "LAM"), ("Ezek", "EZK"), ("Dan", "DAN"), ("Hos", "HOS"), ("Joel", "JOL"), ("Amos", "AMO"),
    ("Obad", "OBA"), ("Jonah", "JON"), ("Mic", "MIC"), ("Nah", "NAM"), ("Hab", "HAB"), ("Zeph", "ZEP"),
    ("Hag", "HAG"), ("Zech", "ZEC"), ("Mal", "MAL"), ("Matt", "MAT"), ("Mark", "MRK"), ("Luke", "LUK"),
    ("John", "JHN"), ("Acts", "ACT"), ("Rom", "ROM"), ("1Cor", "1CO"), ("2Cor", "2CO"), ("Gal", "GAL"),
    ("Eph", "EPH"), ("Phil", "PHP"), ("Col", "COL"), ("1Thess", "1TH"), ("2Thess", "2TH"), ("1Tim", "1TI"),
    ("2Tim", "2TI"), ("Titus", "TIT"), ("Phlm", "PHM"), ("Heb", "HEB"), ("Jas", "JAS"), ("1Pet", "1PE"),
    ("2Pet", "2PE"), ("1John", "1JN"), ("2John", "2JN"), ("3John", "3JN"), ("Jude", "JUD"), ("Rev", "REV"),
];

/// The USFM code of a book index in `Row`s.
pub fn code_of(book: u8) -> &'static str {
    OSIS.get(book as usize).map(|(_, c)| *c).unwrap_or("")
}

/// A place: book index (into `OSIS`), chapter, verse.
type Place = (u8, u16, u16);

fn osis_place(s: &str) -> Option<Place> {
    let mut it = s.split('.');
    let b = it.next()?;
    let book = OSIS.iter().position(|(o, _)| *o == b)? as u8;
    let ch = it.next()?.parse().ok()?;
    let v = it.next()?.parse().ok()?;
    Some((book, ch, v))
}

/// One line of OpenBible.info's file: from, to start, to end, votes.
pub type Row = (Place, Place, Place, i32);

/// Reads OpenBible.info's `cross_references.txt` (tab-separated: from, to or a range,
/// votes; a heading line). Lines it can't read are left out.
pub fn parse_openbible(text: &str) -> Vec<Row> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        let (Some(from), Some(to), Some(votes)) = (f.next(), f.next(), f.next()) else { continue };
        let Some(from) = osis_place(from.trim()) else { continue };
        let Ok(votes) = votes.trim().parse::<i32>() else { continue };
        let (a, z) = match to.trim().split_once('-') {
            Some((a, z)) => (osis_place(a), osis_place(z)),
            None => (osis_place(to.trim()), osis_place(to.trim())),
        };
        if let (Some(a), Some(z)) = (a, z) {
            if z.0 == a.0 && (z.1, z.2) >= (a.1, a.2) {
                out.push((from, a, z, votes));
            }
        }
    }
    out
}

/// The file from `rows`: references with more than `min_votes` votes, at most
/// `PER_VERSE` a verse, the most voted first.
pub fn write(about: &[(&str, &str)], rows: &[Row], min_votes: i32) -> Vec<u8> {
    let mut rows: Vec<&Row> = rows.iter().filter(|r| r.3 > min_votes).collect();
    rows.sort_by(|a, b| (a.0).cmp(&b.0).then(b.3.cmp(&a.3)).then((a.1).cmp(&b.1)));
    let mut index = Vec::new();
    let mut refs = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let from = rows[i].0;
        let mut j = i;
        while j < rows.len() && rows[j].0 == from {
            j += 1;
        }
        index.push((key(from.0, from.1, from.2), (refs.len() / 6) as u32));
        for r in rows[i..j].iter().take(PER_VERSE) {
            refs.extend_from_slice(&key(r.1 .0, r.1 .1, r.1 .2).to_le_bytes()[..3]);
            refs.extend_from_slice(&key(r.2 .0, r.2 .1, r.2 .2).to_le_bytes()[..3]);
        }
        i = j;
    }
    let mut about_s = String::new();
    for (k, v) in about {
        about_s.push_str(k);
        about_s.push('=');
        about_s.push_str(v);
        about_s.push('\n');
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(index.len() as u32).to_le_bytes());
    out.extend_from_slice(&((refs.len() / 6) as u32).to_le_bytes());
    out.push(OSIS.len() as u8);
    for (_, c) in OSIS {
        out.extend_from_slice(c.as_bytes());
    }
    out.extend_from_slice(&(about_s.len() as u16).to_le_bytes());
    out.extend_from_slice(about_s.as_bytes());
    while out.len() % 4 != 0 {
        out.push(0);
    }
    for (k, f) in index {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&f.to_le_bytes());
    }
    out.extend_from_slice(&refs);
    out
}

/// A reference: a book's code, then a verse or a run of verses.
#[derive(Clone, Debug, PartialEq)]
pub struct XRef {
    pub book: String,
    pub chapter: u16,
    pub verse: u16,
    pub to_chapter: u16,
    pub to_verse: u16,
}

impl core::fmt::Display for XRef {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(f, "{} {}:{}", self.book, self.chapter, self.verse)?;
        if self.to_chapter != self.chapter {
            write!(f, "-{}:{}", self.to_chapter, self.to_verse)
        } else if self.to_verse != self.verse {
            write!(f, "-{}", self.to_verse)
        } else {
            Ok(())
        }
    }
}

/// An open `xref.bin`.
pub struct Xrefs {
    codes: Vec<String>,
    pub about: String,
    verses: u32,
    index_off: u32,
    refs_off: u32,
    refs: u32,
}

impl Xrefs {
    pub fn open(src: &mut dyn Source) -> Option<Xrefs> {
        let h = src.read(0, 17)?;
        if h.len() < 17 || &h[..6] != MAGIC || u16::from_le_bytes([h[6], h[7]]) != 1 {
            return None;
        }
        let verses = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
        let refs = u32::from_le_bytes([h[12], h[13], h[14], h[15]]);
        let nb = h[16] as usize;
        let c = src.read(17, nb * 3 + 2)?;
        if c.len() < nb * 3 + 2 {
            return None;
        }
        let codes = c[..nb * 3].chunks(3).map(|x| String::from_utf8_lossy(x).into_owned()).collect();
        let alen = u16::from_le_bytes([c[nb * 3], c[nb * 3 + 1]]) as usize;
        let at = 17 + nb as u32 * 3 + 2;
        let about = String::from_utf8_lossy(&src.read(at, alen)?).into_owned();
        let index_off = (at + alen as u32).div_ceil(4) * 4;
        let refs_off = index_off + verses * 8;
        Some(Xrefs { codes, about, verses, index_off, refs_off, refs })
    }

    /// A value from the about lines ("source", "licence").
    pub fn about(&self, k: &str) -> &str {
        self.about.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('='))).unwrap_or("")
    }

    fn entry(&self, src: &mut dyn Source, i: u32) -> Option<(u32, u32)> {
        let b = src.read(self.index_off + i * 8, 8)?;
        (b.len() == 8).then(|| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u32::from_le_bytes([b[4], b[5], b[6], b[7]])))
    }

    fn place(&self, k: u32) -> (String, u16, u16) {
        let book = self.codes.get((k >> 16) as usize).cloned().unwrap_or_default();
        (book, ((k >> 8) & 0xFF) as u16, (k & 0xFF) as u16)
    }

    /// The references from a verse (a book's USFM code), most voted first.
    pub fn lookup(&self, src: &mut dyn Source, book: &str, chapter: u16, verse: u16) -> Vec<XRef> {
        let Some(b) = self.codes.iter().position(|c| c == book) else { return Vec::new() };
        let want = key(b as u8, chapter, verse);
        let (mut lo, mut hi) = (0u32, self.verses);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.entry(src, mid) {
                Some((k, _)) if k < want => lo = mid + 1,
                Some(_) => hi = mid,
                None => return Vec::new(),
            }
        }
        let Some((k, first)) = self.entry(src, lo) else { return Vec::new() };
        if k != want {
            return Vec::new();
        }
        let end = if lo + 1 < self.verses { self.entry(src, lo + 1).map(|e| e.1).unwrap_or(self.refs) } else { self.refs };
        let n = end.saturating_sub(first);
        let Some(data) = src.read(self.refs_off + first * 6, n as usize * 6) else { return Vec::new() };
        data.chunks(6)
            .filter(|c| c.len() == 6)
            .map(|c| {
                let a = u32::from_le_bytes([c[0], c[1], c[2], 0]);
                let z = u32::from_le_bytes([c[3], c[4], c[5], 0]);
                let (book, ch, v) = self.place(a);
                let (_, ch2, v2) = self.place(z);
                XRef { book, chapter: ch, verse: v, to_chapter: ch2, to_verse: v2 }
            })
            .collect()
    }

    pub fn verses(&self) -> u32 {
        self.verses
    }

    pub fn total(&self) -> u32 {
        self.refs
    }
}

/// The about lines `mkbible --xref` writes.
pub fn openbible_about(date: &str) -> Vec<(String, String)> {
    alloc::vec![
        ("title".to_string(), "Cross-references".to_string()),
        ("source".to_string(), "OpenBible.info cross-references (www.openbible.info)".to_string()),
        ("licence".to_string(), "CC BY 4.0: the Treasury of Scripture Knowledge and others, with readers' votes".to_string()),
        ("date".to_string(), date.to_string()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "From Verse\tTo Verse\tVotes\t#www.openbible.info CC-BY\n\
Gen.1.1\tMatt.11.25\t18\n\
Gen.1.1\tProv.3.19\t90\n\
Gen.1.1\tProv.8.22-Prov.8.30\t79\n\
Gen.1.1\tJohn.1.1\t-3\n\
John.3.16\tRom.5.8\t200\n\
John.3.16\tGen.22.2-Gen.22.18\t40\n\
John.3.16\t1John.4.9-1John.4.10\t150\n\
Bad.1.1\tGen.1.1\t5\n";

    #[test]
    fn round_trip() {
        let rows = parse_openbible(SAMPLE);
        assert_eq!(rows.len(), 7);
        let data = write(&[("title", "T"), ("licence", "CC BY 4.0")], &rows, 0);
        let mut src = data.as_slice();
        let x = Xrefs::open(&mut src).unwrap();
        assert_eq!((x.verses(), x.total()), (2, 6));
        assert_eq!(x.about("licence"), "CC BY 4.0");
        let g = x.lookup(&mut src, "GEN", 1, 1);
        let s: Vec<String> = g.iter().map(|r| r.to_string()).collect();
        assert_eq!(s, ["PRO 3:19", "PRO 8:22-30", "MAT 11:25"]);
        let j = x.lookup(&mut src, "JHN", 3, 16);
        assert_eq!(j[0].to_string(), "ROM 5:8");
        assert_eq!(j[1].to_string(), "1JN 4:9-10");
        assert!(x.lookup(&mut src, "JHN", 3, 17).is_empty());
        assert!(x.lookup(&mut src, "TOB", 1, 1).is_empty());
    }
}
