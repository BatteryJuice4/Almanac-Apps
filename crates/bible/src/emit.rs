//! Turning other source formats into USFM text, so one parser (`usfm.rs`) reads them all:
//! `Usfm` collects the text and where each book starts; the books' codes come from OSIS
//! IDs, Zefania's book numbers or names (`code_for`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::books::KNOWN;

/// USFM text being made, with the books' starts (byte offsets from the first text made).
#[derive(Default)]
pub struct Usfm {
    pub text: String,
    /// Bytes handed out by `take` so far.
    pub base: u32,
    pub books: Vec<(String, u32)>,
    /// Inside a verse's text (some text has been written since the last `\v`).
    started: bool,
    /// The last byte handed out by `take`.
    tail: u8,
}

impl Usfm {
    fn at(&self) -> u32 {
        self.base + self.text.len() as u32
    }

    /// Starts a book: `\id` and its names (any may be empty).
    pub fn book(&mut self, code: &str, name: &str, short: &str, abbr: &str) {
        self.line();
        let at = self.at();
        self.books.push((code.to_string(), at));
        self.text.push_str(&format!("\\id {code}\n"));
        let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").replace('\\', "/");
        if !short.trim().is_empty() {
            self.text.push_str(&format!("\\h {}\n\\toc2 {}\n", clean(short), clean(short)));
        }
        if !name.trim().is_empty() {
            self.text.push_str(&format!("\\toc1 {}\n", clean(name)));
        }
        if !abbr.trim().is_empty() {
            self.text.push_str(&format!("\\toc3 {}\n", clean(abbr)));
        }
    }

    /// Ends a line if one is open, so the next marker starts a line.
    fn line(&mut self) {
        if self.last() != 0 && self.last() != b'\n' {
            self.text.push('\n');
        }
    }

    pub fn chapter(&mut self, n: &str) {
        self.line();
        self.text.push_str(&format!("\\c {}\n", n.trim()));
        self.started = false;
    }

    /// A paragraph-like marker on its own line (`p`, `q1`, `s1`, `d`, `m` ...).
    pub fn para(&mut self, marker: &str) {
        self.line();
        self.text.push('\\');
        self.text.push_str(marker);
        self.text.push('\n');
    }

    pub fn verse(&mut self, label: &str) {
        if !matches!(self.last(), 0 | b'\n' | b' ') {
            self.text.push(' ');
        }
        self.text.push_str(&format!("\\v {} ", label.trim()));
        self.started = false;
    }

    /// An opening character marker (`wj`, `f +`, `w` ...).
    pub fn open(&mut self, marker: &str) {
        self.text.push('\\');
        self.text.push_str(marker);
        self.text.push(' ');
    }

    pub fn close(&mut self, marker: &str) {
        self.text.push('\\');
        self.text.push_str(marker);
        self.text.push('*');
    }

    /// Text, with backslashes (which would start markers) as slashes.
    pub fn text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        // a run of spaces (a file's indenting) as one, none after a line's end
        if s.chars().all(|c| c.is_whitespace() && c != '\u{a0}') {
            if !matches!(self.last(), 0 | b'\n' | b' ') {
                self.text.push(' ');
            }
            return;
        }
        if s.contains('\\') {
            self.text.push_str(&s.replace('\\', "/"));
        } else {
            self.text.push_str(s);
        }
        if !s.trim().is_empty() {
            self.started = true;
        }
    }

    /// Whether text has been written since the last verse or chapter began.
    pub fn in_text(&self) -> bool {
        self.started
    }

    /// The text made since the last call.
    pub fn take(&mut self) -> String {
        let t = core::mem::take(&mut self.text);
        self.base += t.len() as u32;
        if let Some(&c) = t.as_bytes().last() {
            self.tail = c;
        }
        t
    }

    /// The last byte written (0 before any).
    fn last(&self) -> u8 {
        self.text.as_bytes().last().copied().unwrap_or(self.tail)
    }
}

/// OSIS book names (the OSIS 2.1 manual's list, and common variants) to USFM codes.
static OSIS: &[(&str, &str)] = &[
    ("Gen", "GEN"), ("Exod", "EXO"), ("Lev", "LEV"), ("Num", "NUM"), ("Deut", "DEU"), ("Josh", "JOS"), ("Judg", "JDG"), ("Ruth", "RUT"),
    ("1Sam", "1SA"), ("2Sam", "2SA"), ("1Kgs", "1KI"), ("2Kgs", "2KI"), ("1Chr", "1CH"), ("2Chr", "2CH"), ("Ezra", "EZR"), ("Neh", "NEH"),
    ("Esth", "EST"), ("Job", "JOB"), ("Ps", "PSA"), ("Prov", "PRO"), ("Eccl", "ECC"), ("Song", "SNG"), ("Isa", "ISA"), ("Jer", "JER"),
    ("Lam", "LAM"), ("Ezek", "EZK"), ("Dan", "DAN"), ("Hos", "HOS"), ("Joel", "JOL"), ("Amos", "AMO"), ("Obad", "OBA"), ("Jonah", "JON"),
    ("Mic", "MIC"), ("Nah", "NAM"), ("Hab", "HAB"), ("Zeph", "ZEP"), ("Hag", "HAG"), ("Zech", "ZEC"), ("Mal", "MAL"),
    ("Tob", "TOB"), ("Jdt", "JDT"), ("EsthGr", "ESG"), ("AddEsth", "ESG"), ("Wis", "WIS"), ("Sir", "SIR"), ("Bar", "BAR"), ("EpJer", "LJE"),
    ("PrAzar", "S3Y"), ("Sus", "SUS"), ("Bel", "BEL"), ("1Macc", "1MA"), ("2Macc", "2MA"), ("3Macc", "3MA"), ("4Macc", "4MA"),
    ("1Esd", "1ES"), ("2Esd", "2ES"), ("PrMan", "MAN"), ("AddPs", "PS2"), ("Ps151", "PS2"), ("Odes", "ODA"), ("PssSol", "PSS"),
    ("DanGr", "DAG"), ("AddDan", "DAG"), ("EpLao", "LAO"),
    ("Matt", "MAT"), ("Mark", "MRK"), ("Luke", "LUK"), ("John", "JHN"), ("Acts", "ACT"), ("Rom", "ROM"), ("1Cor", "1CO"), ("2Cor", "2CO"),
    ("Gal", "GAL"), ("Eph", "EPH"), ("Phil", "PHP"), ("Col", "COL"), ("1Thess", "1TH"), ("2Thess", "2TH"), ("1Tim", "1TI"), ("2Tim", "2TI"),
    ("Titus", "TIT"), ("Phlm", "PHM"), ("Heb", "HEB"), ("Jas", "JAS"), ("1Pet", "1PE"), ("2Pet", "2PE"), ("1John", "1JN"), ("2John", "2JN"),
    ("3John", "3JN"), ("Jude", "JUD"), ("Rev", "REV"),
];

/// The USFM code for an OSIS book name ("Gen", "1Cor").
pub fn osis_code(id: &str) -> Option<&'static str> {
    OSIS.iter().find(|(o, _)| o.eq_ignore_ascii_case(id)).map(|(_, c)| *c)
}

/// The USFM code for a book number 1-66 in the Protestant order (Zefania's `bnumber`,
/// many spreadsheets). Higher numbers aren't numbered the same way everywhere, so they
/// are looked up by name instead.
pub fn number_code(n: u32) -> Option<&'static str> {
    const ORDER: [&str; 66] = [
        "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH", "2CH", "EZR", "NEH", "EST", "JOB", "PSA", "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK", "DAN", "HOS", "JOL", "AMO", "OBA", "JON", "MIC",
        "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL", "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH", "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD", "REV",
    ];
    ORDER.get((n as usize).checked_sub(1)?).copied()
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The USFM code for whatever a file calls a book: a USFM code, an OSIS name, a number
/// 1-66, or an English name or abbreviation ("1 Corinthians", "1Cor", "Song of Solomon").
pub fn code_for(s: &str) -> Option<&'static str> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(n) = t.parse::<u32>() {
        return number_code(n);
    }
    let up = t.to_ascii_uppercase();
    if let Some(k) = KNOWN.iter().find(|k| k.code == up) {
        return Some(k.code);
    }
    if let Some(c) = osis_code(t) {
        return Some(c);
    }
    let q = squash(t);
    for k in KNOWN {
        if squash(k.name) == q || squash(k.short) == q || squash(k.abbr) == q {
            return Some(k.code);
        }
    }
    // other English names some files use
    static MORE: &[(&str, &str)] = &[
        ("songofsolomon", "SNG"), ("canticles", "SNG"), ("psalm", "PSA"), ("revelations", "REV"), ("revelationofjohn", "REV"),
        ("apocalypse", "REV"), ("ecclesiasticus", "SIR"), ("wisdom", "WIS"), ("1kingdoms", "1SA"), ("2kingdoms", "2SA"),
        ("3kingdoms", "1KI"), ("4kingdoms", "2KI"), ("prayerofazariah", "S3Y"), ("songofthethreeyoungmen", "S3Y"), ("epistleofjeremiah", "LJE"),
        ("additionstoesther", "ESG"), ("restofesther", "ESG"), ("baruch", "BAR"), ("manasseh", "MAN"), ("psalm151", "PS2"),
        // three-letter codes other than USFM's (eBible.org's VPL files, BibleWorks, SBL)
        ("sol", "SNG"), ("son", "SNG"), ("cant", "SNG"), ("eze", "EZK"), ("joe", "JOL"), ("nah", "NAM"), ("mar", "MRK"), ("mk", "MRK"),
        ("joh", "JHN"), ("jn", "JHN"), ("mt", "MAT"), ("lk", "LUK"), ("phi", "PHP"), ("php", "PHP"), ("jam", "JAS"), ("1jo", "1JN"),
        ("2jo", "2JN"), ("3jo", "3JN"), ("pra", "S3Y"), ("prm", "MAN"), ("4es", "2ES"), ("3es", "1ES"), ("ecl", "ECC"), ("qoh", "ECC"),
        ("obd", "OBA"), ("jnh", "JON"), ("prv", "PRO"), ("ps", "PSA"), ("phlm", "PHM"), ("phile", "PHM"), ("ezk", "EZK"), ("epjer", "LJE"),
        ("esg", "ESG"), ("adde", "ESG"), ("aza", "S3Y"), ("pss", "PSS"), ("lao", "LAO"),
    ];
    MORE.iter().find(|(n, _)| *n == q).map(|(_, c)| *c)
}

/// A code for a book nothing knows: `X` and two characters from its number or name,
/// kept by the file's own names (listed after the known books).
pub fn other_code(n: u32, name: &str) -> String {
    if n > 0 && n < 100 {
        return format!("X{n:02}");
    }
    let s: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).take(2).collect::<String>().to_ascii_uppercase();
    format!("X{:_<2}", s)
}

/// A verse label from the parts of an OSIS ID list: "Gen.1.4 Gen.1.5" is "4-5".
pub fn osis_label(ids: &str) -> Option<String> {
    let mut parts = ids.split_whitespace().filter_map(|id| id.rsplit('.').next());
    let first = parts.next()?;
    let last = parts.last();
    Some(match last {
        Some(l) if l != first => format!("{first}-{l}"),
        _ => first.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(code_for("1Cor"), Some("1CO"));
        assert_eq!(code_for("1 Corinthians"), Some("1CO"));
        assert_eq!(code_for("jhn"), Some("JHN"));
        assert_eq!(code_for("43"), Some("JHN"));
        assert_eq!(code_for("Song of Solomon"), Some("SNG"));
        assert_eq!(code_for("Psalm"), Some("PSA"));
        assert_eq!(code_for("1 Mose"), None);
        assert_eq!(code_for("JOH"), Some("JHN"));
        assert_eq!(code_for("JOE"), Some("JOL"));
        assert_eq!(code_for("1JO"), Some("1JN"));
        assert_eq!(osis_label("Gen.1.4 Gen.1.5"), Some("4-5".to_string()));
        assert_eq!(osis_label("Gen.1.4"), Some("4".to_string()));
        assert_eq!(other_code(85, ""), "X85");
    }

    #[test]
    fn usfm() {
        let mut u = Usfm::default();
        u.book("GEN", "The First Book of Moses", "Genesis", "");
        u.chapter("1");
        u.para("p");
        u.verse("1");
        u.text("In the beginning.");
        u.verse("2");
        u.text("And.");
        assert_eq!(u.text, "\\id GEN\n\\h Genesis\n\\toc2 Genesis\n\\toc1 The First Book of Moses\n\\c 1\n\\p\n\\v 1 In the beginning. \\v 2 And.");
        let b = crate::usfm::parse(&u.text).unwrap();
        assert_eq!(b.short, "Genesis");
        assert_eq!(b.chapters[0].verses.len(), 2);
    }
}
