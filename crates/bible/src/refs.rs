//! References as people type them: "jn 3:16", "1 Cor 13:4-7", "Ps 23", "john3.16",
//! "1. Mose 1" (the translation's own book names). Books are matched by the file's
//! names, the English names, USFM codes and common abbreviations; a unique start of a
//! name is enough ("phile"), and an ambiguous one takes the first book in order.

use alloc::string::String;
use alloc::vec::Vec;

use crate::books::KNOWN;
use crate::file::BookInfo;
use crate::fold::fold_char;

/// A place: a book (index in the file), a chapter number and maybe verses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ref {
    pub book: usize,
    pub chapter: u16,
    pub verse: u16, // 0: the whole chapter
    pub to: u16,    // 0: one verse
}

/// Common short forms not found by taking the start of a name.
static ALIASES: &[(&str, &str)] = &[
    ("jn", "JHN"), ("jhn", "JHN"), ("mt", "MAT"), ("mk", "MRK"), ("mr", "MRK"), ("lk", "LUK"),
    ("jg", "JDG"), ("jdg", "JDG"), ("sos", "SNG"), ("song", "SNG"), ("canticles", "SNG"),
    ("qoh", "ECC"), ("pss", "PSA"), ("pslm", "PSA"), ("jude", "JUD"),
    ("phm", "PHM"), ("philem", "PHM"), ("php", "PHP"), ("phil", "PHP"), ("jas", "JAS"),
    ("jm", "JAS"), ("ezk", "EZK"), ("ez", "EZK"), ("jl", "JOL"), ("am", "AMO"),
    ("ob", "OBA"), ("na", "NAM"), ("hb", "HAB"), ("zp", "ZEP"), ("hg", "HAG"),
    ("zc", "ZEC"), ("ml", "MAL"), ("rv", "REV"), ("apoc", "REV"), ("ac", "ACT"),
    ("ro", "ROM"), ("rm", "ROM"), ("ga", "GAL"), ("ep", "EPH"), ("cl", "COL"),
    ("ti", "TIT"), ("hab", "HAB"), ("dt", "DEU"), ("nm", "NUM"), ("lv", "LEV"),
    ("gn", "GEN"), ("ex", "EXO"), ("jos", "JOS"), ("jsh", "JOS"), ("ru", "RUT"),
    ("est", "EST"), ("ne", "NEH"), ("jb", "JOB"), ("pr", "PRO"), ("prv", "PRO"),
    ("ec", "ECC"), ("is", "ISA"), ("jr", "JER"), ("la", "LAM"), ("dn", "DAN"),
    ("ho", "HOS"), ("jon", "JON"), ("mi", "MIC"), ("sir", "SIR"), ("ecclus", "SIR"),
    ("wis", "WIS"), ("tb", "TOB"), ("jdt", "JDT"), ("bar", "BAR"),
];

/// Folded, without spaces and dots: "1 Cor." -> "1cor".
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).map(fold_char).collect()
}

/// "1 Cor" as written with "I", "II", "III", "First", "Second", "Third" first.
fn numbered(k: &str) -> String {
    for (w, d) in [("iii", "3"), ("ii", "2"), ("i", "1"), ("first", "1"), ("second", "2"), ("third", "3"), ("1st", "1"), ("2nd", "2"), ("3rd", "3")] {
        if let Some(rest) = k.strip_prefix(w) {
            // "i" alone at the start of "isaiah" is not a number: needs a book after it
            // that starts with a numbered name
            if !rest.is_empty() {
                let mut s = String::from(d);
                s.push_str(rest);
                return s;
            }
        }
    }
    String::from(k)
}

/// Finds a book from what was typed (no numbers after it).
pub fn find_book(books: &[BookInfo], typed: &str) -> Option<usize> {
    let k = key(typed);
    if k.is_empty() {
        return None;
    }
    let tries = [k.clone(), numbered(&k)];
    for k in &tries {
        // whole names, codes and abbreviations first
        for (i, b) in books.iter().enumerate() {
            let english = KNOWN.iter().find(|x| x.code == b.code);
            let mut names: Vec<String> = Vec::new();
            names.extend([key(&b.name), key(&b.short), key(&b.abbr), key(&b.code)]);
            if let Some(e) = english {
                names.extend([key(e.name), key(e.short), key(e.abbr)]);
            }
            if names.iter().any(|n| n == k) {
                return Some(i);
            }
        }
        if let Some((_, code)) = ALIASES.iter().find(|(a, _)| a == k) {
            if let Some(i) = books.iter().position(|b| b.code == *code) {
                return Some(i);
            }
        }
    }
    for k in &tries {
        // then the start of a name (two letters at least, a digit counting as one)
        if k.chars().filter(|c| c.is_alphabetic()).count() < 2 {
            continue;
        }
        for (i, b) in books.iter().enumerate() {
            let english = KNOWN.iter().find(|x| x.code == b.code);
            let starts = |n: &str| key(n).starts_with(k.as_str());
            if starts(&b.name) || starts(&b.short) || english.map_or(false, |e| starts(e.name) || starts(e.short)) {
                return Some(i);
            }
        }
    }
    None
}

/// Reads a reference. A book with no chapter means chapter 1; a one-chapter book takes
/// "Jude 5" as verse 5.
pub fn parse(books: &[BookInfo], typed: &str) -> Option<Ref> {
    let t = typed.trim();
    // the book is everything up to the last letter; the numbers come after it
    let last_letter = t.char_indices().filter(|(_, c)| c.is_alphabetic()).last().map(|(i, c)| i + c.len_utf8())?;
    let (name, nums) = t.split_at(last_letter);
    let book = find_book(books, name)?;
    let n: Vec<u16> = nums.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    let has_colon = nums.contains(':') || nums.contains('.') || nums.contains(',');
    // "Jude 5" is a verse: books of one chapter by their codes (a file holding only part
    // of a book, Psalm 23 say, is not one)
    let code = books[book].code.as_str();
    let known = KNOWN.iter().any(|k| k.code == code);
    let one_chapter = matches!(code, "OBA" | "PHM" | "2JN" | "3JN" | "JUD") || (!known && books[book].chapters == 1);
    let mut r = Ref { book, chapter: 1, verse: 0, to: 0 };
    match n.as_slice() {
        [] => {}
        [c] if one_chapter && !has_colon && *c > 1 => r.verse = *c,
        [c] => r.chapter = *c,
        [a, b] if one_chapter && !has_colon => {
            r.verse = *a;
            r.to = *b;
        }
        [c, v] if has_colon => {
            r.chapter = *c;
            r.verse = *v;
        }
        [c, _] => r.chapter = *c, // "13-14": the first chapter
        [c, v, to, ..] => {
            r.chapter = *c;
            r.verse = *v;
            r.to = if *to > *v { *to } else { 0 };
        }
    }
    (r.chapter > 0).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::Group;
    use alloc::string::ToString;

    fn bk(code: &str, name: &str, chapters: u16) -> BookInfo {
        BookInfo { code: code.to_string(), group: Group::Old, name: name.to_string(), short: name.to_string(), abbr: String::new(), chapters, first: 0 }
    }

    #[test]
    fn references() {
        let b = [
            bk("GEN", "1. Mose", 50),
            bk("JDG", "Judges", 21),
            bk("PSA", "Psalms", 150),
            bk("ISA", "Isaiah", 66),
            bk("JHN", "John", 21),
            bk("1CO", "1 Corinthians", 16),
            bk("PHM", "Philemon", 1),
            bk("JUD", "Jude", 1),
        ];
        let r = |s| parse(&b, s);
        assert_eq!(r("jn 3:16"), Some(Ref { book: 4, chapter: 3, verse: 16, to: 0 }));
        assert_eq!(r("John3.16"), Some(Ref { book: 4, chapter: 3, verse: 16, to: 0 }));
        assert_eq!(r("1 Cor 13:4-7"), Some(Ref { book: 5, chapter: 13, verse: 4, to: 7 }));
        assert_eq!(r("I Corinthians 13"), Some(Ref { book: 5, chapter: 13, verse: 0, to: 0 }));
        assert_eq!(r("Ps 23"), Some(Ref { book: 2, chapter: 23, verse: 0, to: 0 }));
        assert_eq!(r("isa 53"), Some(Ref { book: 3, chapter: 53, verse: 0, to: 0 }));
        assert_eq!(r("Jude 5"), Some(Ref { book: 7, chapter: 1, verse: 5, to: 0 }));
        assert_eq!(r("phile 1:4"), Some(Ref { book: 6, chapter: 1, verse: 4, to: 0 }));
        assert_eq!(r("1. Mose 1"), Some(Ref { book: 0, chapter: 1, verse: 0, to: 0 }));
        assert_eq!(r("genesis 2"), Some(Ref { book: 0, chapter: 2, verse: 0, to: 0 }));
        assert_eq!(r("jud 4"), Some(Ref { book: 7, chapter: 1, verse: 4, to: 0 })); // the USFM code
        assert_eq!(r("judg 4"), Some(Ref { book: 1, chapter: 4, verse: 0, to: 0 }));
        assert_eq!(r("xyz 1"), None);
        assert_eq!(r("john"), Some(Ref { book: 4, chapter: 1, verse: 0, to: 0 }));
        let one = [bk("PSA", "Psalms", 1)]; // a file with only Psalm 23
        assert_eq!(parse(&one, "ps 23"), Some(Ref { book: 0, chapter: 23, verse: 0, to: 0 }));
    }
}
