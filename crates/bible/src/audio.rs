//! Audio Bibles: recordings on the card's `PDA/music/Bible/`, one folder each, a file a
//! chapter, matched to books and chapters by their names. Names as the free recordings
//! come ("50_EPH_001.mp3" from eBible.org, "BSB_01_Gen_001_FS.mp3" from openbible.com,
//! "matthew_01_kjv.mp3" from LibriVox) and as people name them ("Genesis 01.mp3",
//! "1 Samuel/Chapter 3.mp3"): a book's USFM code, name or abbreviation, then the first
//! number after it is the chapter. A file of a one-chapter book needs no number.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::books::{self, KNOWN};

/// The folder under `PDA/music/` that holds the recordings.
pub const FOLDER: &str = "Bible";

/// Other spellings recordings use, beside each book's code, name and abbreviation.
const ALIASES: &[(&str, &str)] = &[
    ("psalm", "PSA"), ("song", "SNG"), ("songofsongs", "SNG"), ("canticles", "SNG"), ("eze", "EZK"),
    ("mar", "MRK"), ("mrk", "MRK"), ("joh", "JHN"), ("jud", "JUD"), ("jdg", "JDG"), ("rut", "RUT"),
    ("phi", "PHP"), ("tts", "TIT"), ("phil", "PHP"), ("philemon", "PHM"), ("jam", "JAS"), ("rev", "REV"),
    ("revelations", "REV"), ("apocalypse", "REV"), ("qoheleth", "ECC"), ("ecclesiastes", "ECC"),
    ("1sam", "1SA"), ("2sam", "2SA"), ("1kgs", "1KI"), ("2kgs", "2KI"), ("1chr", "1CH"), ("2chr", "2CH"),
    ("1joh", "1JN"), ("2joh", "2JN"), ("3joh", "3JN"), ("1pet", "1PE"), ("2pet", "2PE"),
    ("jon", "JON"), ("jol", "JOL"), ("nam", "NAM"), ("zep", "ZEP"), ("hag", "HAG"), ("mal", "MAL"),
];

/// Books with one chapter: their file needs no chapter number.
const ONE_CHAPTER: &[&str] = &["OBA", "PHM", "2JN", "3JN", "JUD"];

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The book a run of name parts spells, if any.
fn book_of(word: &str) -> Option<&'static str> {
    if word.len() < 3 || word.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    for k in KNOWN {
        if word == squash(k.code) || word == squash(k.name) || word == squash(k.short) || (k.abbr.len() >= 3 && word == squash(k.abbr)) {
            return Some(k.code);
        }
    }
    ALIASES.iter().find(|(a, _)| *a == word).map(|(_, c)| *c)
}

/// The parts of a name: runs of letters and digits.
fn parts(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(|p| p.to_lowercase()).collect()
}

/// A sound file's book (USFM code) and chapter from its path (folders included).
pub fn chapter_of(path: &str) -> Option<(&'static str, u16)> {
    let lower = path.to_ascii_lowercase();
    let stem = [".mp3", ".opus", ".ogg", ".wav"].iter().find_map(|e| lower.strip_suffix(e))?;
    // the file's own name first, then its folders, nearest first
    let comps: Vec<&str> = stem.split('/').collect();
    let mut book: Option<&'static str> = None;
    let mut chapter: Option<u16> = None;
    for (ci, comp) in comps.iter().enumerate().rev() {
        let p = parts(comp);
        let mut found_at = None;
        if book.is_none() {
            // the longest run of parts that names a book ("1 samuel", "song of songs")
            'find: for i in 0..p.len() {
                for len in (1..=4.min(p.len() - i)).rev() {
                    if let Some(b) = book_of(&p[i..i + len].concat()) {
                        book = Some(b);
                        found_at = Some(i + len);
                        break 'find;
                    }
                }
            }
        }
        if chapter.is_none() {
            // in the file's name: the first number after the book (or the last number when
            // the book is in a folder); in a folder: only after the book
            let from = match found_at {
                Some(i) => Some(i),
                None if ci == comps.len() - 1 => None,
                None => continue,
            };
            let nums = p.iter().enumerate().filter(|(i, s)| from.map_or(true, |f| *i >= f) && s.chars().all(|c| c.is_ascii_digit()));
            let pick = if from.is_some() { nums.map(|(_, s)| s).next() } else { nums.map(|(_, s)| s).last() };
            chapter = pick.and_then(|s| s.parse::<u16>().ok()).filter(|n| *n > 0);
        }
        if book.is_some() {
            break;
        }
    }
    let book = book?;
    match chapter {
        Some(c) => Some((book, c)),
        None if ONE_CHAPTER.contains(&book) => Some((book, 1)),
        None => None,
    }
}

/// One recording: a folder of `PDA/music/Bible/` (or the files there themselves).
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// The folder's name ("" for files straight in Bible/).
    pub name: String,
    /// (book code, chapter, the name to play, relative to PDA/music/), in Bible order.
    pub files: Vec<(&'static str, u16, String)>,
}

impl Recording {
    /// The place in `files` of a chapter, if the recording has it.
    pub fn find(&self, book: &str, chapter: u16) -> Option<usize> {
        self.files.iter().position(|(b, c, _)| *b == book && *c == chapter)
    }
}

/// The recordings among the card's music (names relative to `PDA/music/`), by name.
pub fn recordings(music: &[String]) -> Vec<Recording> {
    let mut out: Vec<Recording> = Vec::new();
    for n in music {
        let Some((top, rest)) = n.split_once('/') else { continue };
        if !top.eq_ignore_ascii_case(FOLDER) {
            continue;
        }
        let (name, inner) = match rest.split_once('/') {
            Some((r, i)) => (r.to_string(), i),
            None => (String::new(), rest),
        };
        let Some((book, ch)) = chapter_of(inner) else { continue };
        let i = match out.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                out.push(Recording { name, files: Vec::new() });
                out.len() - 1
            }
        };
        if out[i].find(book, ch).is_none() {
            out[i].files.push((book, ch, n.clone()));
        }
    }
    for r in &mut out {
        r.files.sort_by_key(|(b, c, _)| (books::order(b), *c));
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The recording made for a translation: the folder named as its abbreviation ("WEB"), case
/// ignored.
pub fn for_translation<'a>(recs: &'a [Recording], abbr: &str) -> Option<&'a Recording> {
    recs.iter().find(|r| !r.name.is_empty() && r.name.eq_ignore_ascii_case(abbr))
}

/// A verse's words in parts of at most `max` bytes for reading aloud: whole if it fits, else cut
/// after a sentence's end, then after a ';', ':' or ',', then at a space.
pub fn speak_parts(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while rest.len() > max {
        let mut win = max;
        while !rest.is_char_boundary(win) {
            win -= 1;
        }
        let mut cut = None;
        for marks in [&['.', '!', '?'][..], &[';', ':'][..], &[','][..], &[' '][..]] {
            cut = rest[..win].char_indices().filter(|(_, c)| marks.contains(c)).map(|(i, c)| i + c.len_utf8()).filter(|&i| i > max / 4).last();
            if cut.is_some() {
                break;
            }
        }
        let at = cut.unwrap_or(win).max(1);
        out.push(rest[..at].trim().to_string());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(chapter_of("50_EPH_001.mp3"), Some(("EPH", 1)));
        assert_eq!(chapter_of("71_MRK_01.mp3"), Some(("MRK", 1)));
        assert_eq!(chapter_of("BSB_01_Gen_001_FS.mp3"), Some(("GEN", 1)));
        assert_eq!(chapter_of("BSB_09_1Sa_017_FS.mp3"), Some(("1SA", 17)));
        assert_eq!(chapter_of("BSB_19_Psa_119_FS.mp3"), Some(("PSA", 119)));
        assert_eq!(chapter_of("matthew_28_kjv.mp3"), Some(("MAT", 28)));
        assert_eq!(chapter_of("Genesis 01.MP3"), Some(("GEN", 1)));
        assert_eq!(chapter_of("1 Samuel 3.opus"), Some(("1SA", 3)));
        assert_eq!(chapter_of("Song of Songs 2.mp3"), Some(("SNG", 2)));
        assert_eq!(chapter_of("Psalm 23.mp3"), Some(("PSA", 23)));
        assert_eq!(chapter_of("1 Samuel/Chapter 3.mp3"), Some(("1SA", 3)));
        assert_eq!(chapter_of("John/07.mp3"), Some(("JHN", 7)));
        assert_eq!(chapter_of("65_JUD.mp3"), Some(("JUD", 1))); // one chapter
        assert_eq!(chapter_of("bible_01a_kjv.mp3"), None); // several chapters a file
        assert_eq!(chapter_of("Genesis 1.txt"), None);
        assert_eq!(chapter_of("Genesis.mp3"), None); // which chapter?
        assert_eq!(chapter_of("notes 3.mp3"), None);
        // openbible.com's BSB names every book this way (its listing, 2026-12-18), in order
        let bsb = "Gen Exo Lev Num Deu Jos Jdg Rut 1Sa 2Sa 1Ki 2Ki 1Ch 2Ch Ezr Neh Est Job Psa Pro Ecc Sng Isa Jer Lam Ezk Dan Hos Jol Amo Oba Jon Mic Nam Hab Zep Hag Zec Mal Mat Mrk Luk Jhn Act Rom 1Co 2Co Gal Eph Php Col 1Th 2Th 1Ti 2Ti Tts Phm Heb Jas 1Pe 2Pe 1Jn 2Jn 3Jn Jud Rev";
        for (i, abc) in bsb.split(' ').enumerate() {
            let name = alloc::format!("BSB_{:02}_{}_001_FS.mp3", i + 1, abc);
            let (book, ch) = chapter_of(&name).unwrap_or_else(|| panic!("{}", name));
            let canon: Vec<&str> = KNOWN.iter().filter(|k| k.group != crate::books::Group::Deutero).map(|k| k.code).collect();
            assert_eq!((canon[i], ch), (book, 1), "{}", name);
        }
    }

    #[test]
    fn listing() {
        let music: Vec<String> = [
            "Bible/WEB/50_EPH_002.mp3",
            "Bible/WEB/50_EPH_001.mp3",
            "Bible/WEB/01_GEN_001.mp3",
            "Bible/WEB/readme.mp3",
            "bible/BSB/BSB_40_Mat_001_FS.mp3",
            "Bible/Genesis 1.mp3",
            "Jazz/Genesis 1.mp3",
            "Bible.mp3",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let r = recordings(&music);
        let names: Vec<&str> = r.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["", "BSB", "WEB"]);
        let web = &r[2];
        let order: Vec<(&str, u16)> = web.files.iter().map(|(b, c, _)| (*b, *c)).collect();
        assert_eq!(order, [("GEN", 1), ("EPH", 1), ("EPH", 2)]);
        assert_eq!(web.find("EPH", 2), Some(2));
        assert_eq!(web.files[0].2, "Bible/WEB/01_GEN_001.mp3");
        assert_eq!(r[0].files[0].2, "Bible/Genesis 1.mp3");
    }

    #[test]
    fn spoken_parts() {
        assert_eq!(speak_parts("  In the beginning.  ", 100), ["In the beginning."]);
        assert!(speak_parts("", 100).is_empty());
        let long = "One two three. Four five six; seven eight, nine ten eleven twelve";
        let p = speak_parts(long, 20);
        assert_eq!(p[0], "One two three.");
        assert!(p.iter().all(|x| x.len() <= 20), "{:?}", p);
        assert_eq!(p.join(" "), long);
        let words = "αβγ δεζ ηθι κλμ"; // cut at a space, never inside a letter
        assert!(speak_parts(words, 8).iter().all(|x| x.len() <= 8));
        let none = "abcdefghijklmnopqrstuvwxyz"; // no place to cut: cut at the limit
        assert_eq!(speak_parts(none, 10), ["abcdefghij", "klmnopqrst", "uvwxyz"]);
    }

    #[test]
    fn recording_for_translation() {
        let recs = alloc::vec![Recording { name: "web".into(), files: Vec::new() }, Recording { name: String::new(), files: Vec::new() }];
        assert_eq!(for_translation(&recs, "WEB").map(|r| r.name.as_str()), Some("web"));
        assert!(for_translation(&recs, "KJV").is_none());
        assert!(for_translation(&recs, "").is_none());
    }
}
