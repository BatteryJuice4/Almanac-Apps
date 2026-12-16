//! Dictionaries for the Almanac's Dictionary app, without device calls, so it is tested
//! on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! The file is the one tools/mkdict.py makes from a WordNet (its format is described
//! there). The app reads it in parts through [`Source`]; [`Dict`] keeps only the header
//! and the block index (a key every 64 words) in memory.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const HEADER_LEN: usize = 128;

/// Reads the file: `len` bytes from `off`, fewer at its end; None if it can't be read.
pub trait Source {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>>;
}

impl Source for &[u8] {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        let s = self.get(off as usize..)?;
        Some(s[..len.min(s.len())].to_vec())
    }
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn varint(b: &[u8], i: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    let mut shift = 0;
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        v |= ((c & 0x7F) as u32) << shift;
        if c < 0x80 {
            return Some(v);
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

fn string(b: &[u8], i: &mut usize) -> Option<String> {
    let n = varint(b, i)? as usize;
    let s = b.get(*i..*i + n)?;
    *i += n;
    Some(String::from_utf8_lossy(s).into_owned())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub words: u32,
    pub blocks: u32,
    pub index_off: u32,
    pub index_len: u32,
    pub blocks_off: u32,
    pub entries_off: u32,
    pub synsets_off: u32,
    pub credit_off: u32,
    pub credit_len: u32,
    pub synsets: u32,
    pub title: String,
}

impl Header {
    /// None if it is not a dictionary file (or a newer one).
    pub fn parse(b: &[u8]) -> Option<Header> {
        let version = if b.len() >= 8 { u16::from_le_bytes([b[6], b[7]]) } else { 0 };
        if b.len() < HEADER_LEN || &b[..6] != b"ALDIC\0" || !(version == 1 || version == 2) {
            return None; // 2: text and keys in UTF-8, else the same
        }
        let t = &b[64..104];
        let end = t.iter().position(|c| *c == 0).unwrap_or(t.len());
        Some(Header {
            words: u32_at(b, 12),
            blocks: u32_at(b, 16),
            index_off: u32_at(b, 20),
            index_len: u32_at(b, 24),
            blocks_off: u32_at(b, 28),
            entries_off: u32_at(b, 36),
            synsets_off: u32_at(b, 44),
            credit_off: u32_at(b, 52),
            credit_len: u32_at(b, 56),
            synsets: u32_at(b, 60),
            title: String::from_utf8_lossy(&t[..end]).into_owned(),
        })
    }
}

/// How a word is looked up (tools/mkdict.py's key_of): single spaces ("_" as a space),
/// Latin letters without their accents, lower case. "Café" and "cafe" are both "cafe".
pub fn key_of(s: &str) -> String {
    let mut out = String::new();
    for w in s.split(|c: char| c.is_whitespace() || c == '_').filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        for c in w.chars() {
            if (0xC0..=0x17F).contains(&(c as u32)) && c.is_alphabetic() {
                webtext::doc::plain_into(&mut out, c);
            } else {
                out.push(c);
            }
        }
    }
    let mut k = out.to_lowercase();
    if k.len() > 255 {
        let mut n = 255;
        while !k.is_char_boundary(n) {
            n -= 1;
        }
        k.truncate(n);
    }
    k
}

/// A word of the list: its key and where its entry is.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub key: String,
    pub entry: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryKind {
    /// The offsets of its synsets, commonest sense first.
    Senses(Vec<u32>),
    /// A form ("mice"): the offsets of the entries it is a form of.
    FormOf(Vec<u32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub word: String,
    pub kind: EntryKind,
}

/// One meaning: its part of speech ('n', 'v', 'a', 's', 'r'), its words, definition,
/// examples and related words (kind, word).
#[derive(Clone, Debug, PartialEq)]
pub struct Synset {
    pub pos: char,
    pub words: Vec<String>,
    pub definition: String,
    pub examples: Vec<String>,
    pub related: Vec<(u8, String)>,
}

/// A word looked up: as shown, the form typed if it was one ("mice" for mouse), and its
/// meanings.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub word: String,
    pub typed: Option<String>,
    pub senses: Vec<Synset>,
}

pub struct Dict {
    pub head: Header,
    /// Each block's first key, its offset and its length.
    index: Vec<(String, u32, u32)>,
}

impl Dict {
    /// Reads the header and the block index; None if it is not a dictionary.
    pub fn open(src: &mut dyn Source) -> Option<Dict> {
        let head = Header::parse(&src.read(0, HEADER_LEN)?)?;
        let b = src.read(head.index_off, head.index_len as usize)?;
        let mut index = Vec::with_capacity(head.blocks as usize);
        let mut i = 0;
        while i + 7 <= b.len() {
            let off = u32_at(&b, i);
            let len = u16::from_le_bytes([b[i + 4], b[i + 5]]) as u32;
            let n = b[i + 6] as usize;
            let key = String::from_utf8_lossy(b.get(i + 7..i + 7 + n)?).into_owned();
            index.push((key, off, len));
            i += 7 + n;
        }
        if index.is_empty() {
            return None;
        }
        Some(Dict { head, index })
    }

    pub fn credit(&self, src: &mut dyn Source) -> String {
        src.read(self.head.credit_off, self.head.credit_len as usize)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    fn block(&self, src: &mut dyn Source, n: usize) -> Vec<Word> {
        let mut out = Vec::new();
        let Some(&(_, off, len)) = self.index.get(n) else { return out };
        let Some(b) = src.read(self.head.blocks_off + off, len as usize) else { return out };
        let mut i = 0;
        while i < b.len() {
            let k = b[i] as usize;
            let Some(key) = b.get(i + 1..i + 1 + k) else { break };
            i += 1 + k;
            let Some(entry) = varint(&b, &mut i) else { break };
            out.push(Word { key: String::from_utf8_lossy(key).into_owned(), entry });
        }
        out
    }

    /// The block that would hold a key.
    fn block_of(&self, key: &str) -> usize {
        self.index.partition_point(|(first, _, _)| first.as_str() <= key).saturating_sub(1)
    }

    /// The entry of a key exactly.
    pub fn find(&self, src: &mut dyn Source, key: &str) -> Option<u32> {
        self.block(src, self.block_of(key)).into_iter().find(|w| w.key == key).map(|w| w.entry)
    }

    /// Up to `max` words from the first at or after `prefix` (as a paper dictionary
    /// opens there), and how many of them start with it.
    pub fn words_from(&self, src: &mut dyn Source, prefix: &str, max: usize) -> (Vec<Word>, usize) {
        let key = key_of(prefix);
        let mut n = self.block_of(&key);
        let mut out = Vec::new();
        while out.len() < max && n < self.index.len() {
            out.extend(self.block(src, n).into_iter().filter(|w| w.key >= key));
            n += 1;
        }
        out.truncate(max);
        if out.is_empty() {
            // past the last word: the list ends with the last ones
            let mut n = self.index.len();
            while out.len() < max && n > 0 {
                n -= 1;
                let mut b = self.block(src, n);
                b.extend(out);
                out = b;
            }
            let cut = out.len().saturating_sub(max);
            out.drain(..cut);
            return (out, 0);
        }
        let starting = out.iter().take_while(|w| w.key.starts_with(&key)).count();
        (out, starting)
    }

    /// A word by number (0 to words - 1), for Random Word.
    pub fn nth(&self, src: &mut dyn Source, n: u32) -> Option<Word> {
        let n = (n % self.head.words.max(1)) as usize;
        self.block(src, n / 64).into_iter().nth(n % 64)
    }

    pub fn entry(&self, src: &mut dyn Source, off: u32) -> Option<Entry> {
        let mut want = 256;
        loop {
            let b = src.read(self.head.entries_off + off, want)?;
            let mut i = 0;
            let parsed = (|| {
                let word = string(&b, &mut i)?;
                let flags = *b.get(i)?;
                i += 1;
                let n = varint(&b, &mut i)?;
                let mut list = Vec::new();
                for _ in 0..n {
                    list.push(varint(&b, &mut i)?);
                }
                Some(Entry { word, kind: if flags & 1 != 0 { EntryKind::FormOf(list) } else { EntryKind::Senses(list) } })
            })();
            if parsed.is_some() || b.len() < want || want >= 65536 {
                return parsed;
            }
            want *= 4;
        }
    }

    pub fn synset(&self, src: &mut dyn Source, off: u32) -> Option<Synset> {
        let mut want = 1024;
        loop {
            let b = src.read(self.head.synsets_off + off, want)?;
            let mut i = 0;
            let parsed = (|| {
                let pos = *b.first()? as char;
                i = 1;
                let n = varint(&b, &mut i)?;
                let mut words = Vec::new();
                for _ in 0..n {
                    words.push(string(&b, &mut i)?);
                }
                let definition = string(&b, &mut i)?;
                let n = varint(&b, &mut i)?;
                let mut examples = Vec::new();
                for _ in 0..n {
                    examples.push(string(&b, &mut i)?);
                }
                let n = varint(&b, &mut i)?;
                let mut related = Vec::new();
                for _ in 0..n {
                    let k = *b.get(i)?;
                    i += 1;
                    related.push((k, string(&b, &mut i)?));
                }
                Some(Synset { pos, words, definition, examples, related })
            })();
            if parsed.is_some() || b.len() < want || want >= 65536 {
                return parsed;
            }
            want *= 4;
        }
    }

    fn senses_of(&self, src: &mut dyn Source, e: &Entry) -> Vec<Synset> {
        let mut out = Vec::new();
        if let EntryKind::Senses(list) = &e.kind {
            for off in list.iter().take(64) {
                if let Some(s) = self.synset(src, *off) {
                    out.push(s);
                }
            }
        }
        out
    }

    /// Looks a word up: as typed, else as a listed form ("mice"), else by the usual
    /// endings ("dogs", "running", "faster").
    pub fn lookup(&self, src: &mut dyn Source, typed: &str) -> Option<Found> {
        let key = key_of(typed);
        if key.is_empty() {
            return None;
        }
        let mut tries = alloc::vec![key.clone()];
        tries.extend(base_forms(&key));
        for (n, k) in tries.iter().enumerate() {
            let Some(off) = self.find(src, k) else { continue };
            let Some(e) = self.entry(src, off) else { continue };
            match &e.kind {
                EntryKind::Senses(_) => {
                    let senses = self.senses_of(src, &e);
                    let typed = (n > 0).then(|| key.clone());
                    return Some(Found { word: e.word, typed, senses });
                }
                EntryKind::FormOf(bases) => {
                    let mut found: Option<Found> = None;
                    for b in bases {
                        let Some(be) = self.entry(src, *b) else { continue };
                        let senses = self.senses_of(src, &be);
                        match found.as_mut() {
                            None => found = Some(Found { word: be.word, typed: Some(e.word.clone()), senses }),
                            Some(f) => {
                                f.word = format!("{}, {}", f.word, be.word);
                                f.senses.extend(senses);
                            }
                        }
                    }
                    if found.is_some() {
                        return found;
                    }
                }
            }
        }
        None
    }
}

/// What a word may be a form of, by its ending (WordNet's "morphy" rules), longest
/// endings first; the caller tries each.
pub fn base_forms(key: &str) -> Vec<String> {
    const RULES: [(&str, &str); 19] = [
        ("ies", "y"),
        ("ches", "ch"),
        ("shes", "sh"),
        ("sses", "ss"),
        ("xes", "x"),
        ("zes", "z"),
        ("men", "man"),
        ("ses", "s"),
        ("es", "e"),
        ("es", ""),
        ("s", ""),
        ("ied", "y"),
        ("ed", "e"),
        ("ed", ""),
        ("ing", "e"),
        ("ing", ""),
        ("est", "e"),
        ("est", ""),
        ("er", ""),
    ];
    let mut out: Vec<String> = Vec::new();
    for (end, base) in RULES {
        if let Some(stem) = key.strip_suffix(end) {
            if stem.len() < 2 {
                continue;
            }
            let b = format!("{}{}", stem, base);
            if !out.contains(&b) {
                out.push(b.clone());
            }
            // a doubled last letter: "running", "bigger"
            let sb = stem.as_bytes();
            if base.is_empty() && sb.len() >= 3 && sb[sb.len() - 1] == sb[sb.len() - 2] {
                let one = stem[..stem.len() - 1].to_string();
                if !out.contains(&one) {
                    out.push(one);
                }
            }
        }
    }
    if let Some(stem) = key.strip_suffix("er") {
        if stem.len() >= 2 && !out.contains(&format!("{}e", stem)) {
            out.push(format!("{}e", stem));
        }
    }
    out
}

fn pos_name(p: char) -> &'static str {
    match p {
        'n' => "Noun",
        'v' => "Verb",
        'a' | 's' => "Adjective",
        'r' => "Adverb",
        _ => "Other",
    }
}

fn pos_rank(p: char) -> u8 {
    match p {
        'n' => 0,
        'v' => 1,
        'a' | 's' => 2,
        'r' => 3,
        _ => 4,
    }
}

fn rel_name(k: u8) -> &'static str {
    match k {
        1 => "Kind of",
        2 => "Kinds",
        3 => "Part of",
        4 => "Has parts",
        5 => "Opposite",
        6 => "Similar",
        _ => "See also",
    }
}

/// Text shown as it is in a text view's Markdown.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '*' | '[' | ']' | '{' | '}') { // braces: the OS's spans (revision 35)
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A link to look a word up (`w:word`); plain text if the word can't be a link target.
pub fn link(word: &str) -> String {
    if word.contains(['(', ')', '[', ']']) {
        escape(word)
    } else {
        format!("[{}](w:{})", escape(word), word)
    }
}

/// An entry as text-view Markdown: the word, then its meanings under their parts of
/// speech, numbered, each with its examples (a quote: lines next to each other join, so
/// each line of a sense is its own block) and its other words and related words as
/// bullets of links.
pub fn render(f: &Found) -> String {
    let mut s = format!("# {}\n\n", escape(&f.word));
    if let Some(t) = &f.typed {
        s += &format!("For \"{}\".\n\n", escape(t));
    }
    let mut senses: Vec<&Synset> = f.senses.iter().collect();
    senses.sort_by_key(|x| pos_rank(x.pos)); // stable: commonest first within each
    let mut last = None;
    let mut n = 0;
    let me = key_of(&f.word);
    for x in senses {
        let name = pos_name(x.pos);
        if last != Some(name) {
            s += &format!("## {}\n\n", name);
            last = Some(name);
            n = 0;
        }
        n += 1;
        s += &format!("{}. {}\n", n, escape(&x.definition));
        for e in &x.examples {
            s += &format!("> \"{}\"\n", escape(e));
        }
        let others: Vec<String> = x.words.iter().filter(|w| key_of(w) != me).map(|w| link(w)).collect();
        if !others.is_empty() {
            s += &format!("- Also: {}\n", others.join(", "));
        }
        let mut k = 0;
        while k < x.related.len() {
            let kind = x.related[k].0;
            let words: Vec<String> = x.related[k..].iter().take_while(|r| r.0 == kind).map(|r| link(&r.1)).collect();
            k += words.len();
            s += &format!("- {}: {}\n", rel_name(kind), words.join(", "));
        }
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/data/dict/tiny-wn.xml through tools/mkdict.py, into build/; the committed
    /// copy the screen tests use must be the same. Made once: the tests run at the same
    /// time, and two writing the one file could read it half written.
    fn tiny() -> Vec<u8> {
        static MADE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        MADE.get_or_init(make_tiny).clone()
    }

    fn make_tiny() -> Vec<u8> {
        let here = env!("CARGO_MANIFEST_DIR");
        let out = std::format!("{}/../../build/tiny-test.dict", here);
        let ok = std::process::Command::new("python3")
            .args([
                &std::format!("{}/../../tools/mkdict.py", here),
                &std::format!("{}/../../tests/data/dict/tiny-wn.xml", here),
                &out,
                "--title",
                "English",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "tools/mkdict.py failed");
        let f = std::fs::read(out).unwrap();
        let kept = std::fs::read(std::format!("{}/../../tests/data/dict/device/english.dict", here)).unwrap();
        assert!(kept == f, "tests/data/dict/device/english.dict is stale: run tools/mkdict.py again");
        f
    }

    #[test]
    fn looking_up() {
        let f = tiny();
        let mut src: &[u8] = &f;
        let d = Dict::open(&mut src).unwrap();
        assert_eq!(d.head.title, "English");
        assert_eq!(d.head.words, 19);
        assert_eq!(d.credit(&mut src), "Tiny WordNet 1.0 (CC BY 4.0)");
        // a word with a noun and a verb meaning
        let dog = d.lookup(&mut src, " Dog ").unwrap();
        assert_eq!((dog.word.as_str(), dog.typed.as_deref(), dog.senses.len()), ("dog", None, 2));
        assert_eq!(dog.senses[0].pos, 'n');
        assert_eq!(dog.senses[0].words, ["dog", "domestic dog", "hound"]);
        assert_eq!(dog.senses[0].related, [(1, "canine".to_string()), (4, "tail".to_string())]);
        assert_eq!(dog.senses[1].examples, ["reporters dogged her every step"]);
        // a listed form, the usual endings, an accent folded, two words
        let mice = d.lookup(&mut src, "mice").unwrap();
        assert_eq!((mice.word.as_str(), mice.typed.as_deref(), mice.senses.len()), ("mouse", Some("mice"), 2));
        assert_eq!(d.lookup(&mut src, "dogs").unwrap().typed.as_deref(), Some("dogs"));
        assert_eq!(d.lookup(&mut src, "running").unwrap().word, "run");
        assert_eq!(d.lookup(&mut src, "ran").unwrap().word, "run");
        assert_eq!(d.lookup(&mut src, "cafe").unwrap().word, "café"); // stored as written
        assert_eq!(d.lookup(&mut src, "CAFÉ").unwrap().word, "café");
        assert_eq!(d.lookup(&mut src, "new_york").unwrap().word, "New York");
        assert!(d.lookup(&mut src, "zebra").is_none());
        assert_eq!(d.lookup(&mut src, "quick").unwrap().senses[0].related, [(5, "slow".to_string())]);
        // the list opens at the first word at or after what was typed
        let (w, starting) = d.words_from(&mut src, "do", 4);
        let keys: Vec<&str> = w.iter().map(|w| w.key.as_str()).collect();
        assert_eq!((keys, starting), (alloc::vec!["dog", "dogged", "domestic dog", "fast"], 3));
        let (w, starting) = d.words_from(&mut src, "zz", 4);
        let keys: Vec<&str> = w.iter().map(|w| w.key.as_str()).collect();
        assert_eq!((keys, starting), (alloc::vec!["ran", "run", "slow", "tail"], 0));
        assert_eq!(d.nth(&mut src, 0).unwrap().key, "animal");
        assert_eq!(d.nth(&mut src, 19).unwrap().key, "animal");
        assert!(Header::parse(b"nope").is_none());
        let mut old = f.clone();
        old[6] = 1; // version 1 files still open
        assert!(Header::parse(&old).is_some());
        old[6] = 3;
        assert!(Header::parse(&old).is_none());
        assert_eq!(key_of("  Straße_Ærø  Łódź "), "strasse aero lodz");
        assert_eq!(key_of("ΟΔΟΣ"), "οδος"); // final sigma, by Unicode's rules
    }

    #[test]
    fn showing() {
        let f = tiny();
        let mut src: &[u8] = &f;
        let d = Dict::open(&mut src).unwrap();
        let t = render(&d.lookup(&mut src, "dog").unwrap());
        assert_eq!(
            t,
            "# dog\n\n## Noun\n\n1. a tame animal kept as a pet or for work, descended from wolves\n> \"the dog barked at the postman\"\n- Also: [domestic dog](w:domestic dog), [hound](w:hound)\n- Kind of: [canine](w:canine)\n- Has parts: [tail](w:tail)\n\n## Verb\n\n1. to go after someone closely and keep at it\n> \"reporters dogged her every step\"\n- Also: [follow](w:follow)\n\n"
        );
        let t = render(&d.lookup(&mut src, "mice").unwrap());
        assert!(t.starts_with("# mouse\n\nFor \"mice\".\n\n## Noun\n\n1. a small animal"));
        assert!(t.contains("2. a hand-held device"));
        assert_eq!(escape("a*b[c]\\"), "a\\*b\\[c\\]\\\\");
        assert_eq!(link("x (y)"), "x (y)");
        assert!(base_forms("bigger").contains(&"big".to_string()));
        assert!(base_forms("ponies").contains(&"pony".to_string()));
    }
}
