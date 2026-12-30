//! A chapter's text in the `.bible` file: UTF-8 with control bytes (never in Bible text)
//! marking blocks, verses, the words of Jesus and footnotes.
//!
//! - A block starts with one of the `B_*` bytes and runs to the next.
//! - `VERSE`, the verse's label in ASCII ("16", "4-5", "12a"), `END`: a verse starts here.
//!   The chapter's verse table points at the `VERSE` byte.
//! - `RED_ON` ... `RED_OFF`: the words of Jesus. A block start ends them; a block that
//!   carries them on starts with `RED_ON` again.
//! - `ITAL_ON` ... `ITAL_OFF`: words in italic, such as the KJV's supplied words (USFM
//!   `\add`), added 2026-12-16 without a new file version: readers before it skip control
//!   bytes they do not know. A block start ends them, as with `RED_ON`.
//! - `NOTE`, the note's number from 1 in ASCII, `END`: a footnote's mark.
//! - After the body, `NOTES` and then each footnote's text followed by `END`, in order.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
pub const B_PARA: u8 = 0x01; // a paragraph
pub const B_FLUSH: u8 = 0x02; // a paragraph with no first-line indent (\m, \nb)
pub const B_POETRY1: u8 = 0x03; // a line of poetry, indent 1
pub const B_POETRY2: u8 = 0x04; // indent 2
pub const B_POETRY3: u8 = 0x05; // indent 3 or more
pub const B_HEADING: u8 = 0x06; // a section heading (\s, \qa, \sp)
pub const B_MAJOR: u8 = 0x07; // a major section ("Book One", \ms)
pub const B_TITLE: u8 = 0x08; // a psalm's title (\d)
pub const B_REFS: u8 = 0x0B; // parallel passages under a heading (\r, \mr)
pub const B_INDENT: u8 = 0x0C; // an indented paragraph or list item (\pi, \li)
pub const B_BLANK: u8 = 0x0E; // a gap (\b)

pub const VERSE: u8 = 0x10;
pub const RED_ON: u8 = 0x11;
pub const RED_OFF: u8 = 0x12;
pub const NOTE: u8 = 0x13;
pub const ITAL_ON: u8 = 0x14;
pub const ITAL_OFF: u8 = 0x15;
pub const NOTES: u8 = 0x1D;
pub const END: u8 = 0x1F;

pub fn is_block(b: u8) -> bool {
    matches!(b, B_PARA | B_FLUSH | B_POETRY1 | B_POETRY2 | B_POETRY3 | B_HEADING | B_MAJOR | B_TITLE | B_REFS | B_INDENT | B_BLANK)
}

/// A verse's label: a number, a range ("4-5": `to` 5) and a part letter ("12a").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Label {
    pub num: u16,
    pub to: u16, // 0: no range
    pub part: u8, // 0 or an ASCII letter
}

impl Label {
    /// "16", "4-5", "12a", "12-13a" (the part of the last).
    pub fn parse(s: &str) -> Option<Label> {
        let b = s.as_bytes();
        let mut i = 0;
        let num = digits(b, &mut i)?;
        let mut to = 0;
        if i < b.len() && (b[i] == b'-' || b[i] == b',') {
            i += 1;
            to = digits(b, &mut i)?;
            if to <= num {
                to = 0;
            }
        }
        let mut part = 0;
        if i < b.len() && b[i].is_ascii_alphabetic() {
            part = b[i].to_ascii_lowercase();
            i += 1;
        }
        (i == b.len() && num > 0).then_some(Label { num, to, part })
    }

    /// Whether verse number n is in it.
    pub fn has(&self, n: u16) -> bool {
        n == self.num || (self.to != 0 && n >= self.num && n <= self.to)
    }

    pub fn last(&self) -> u16 {
        if self.to != 0 { self.to } else { self.num }
    }
}

impl core::fmt::Display for Label {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.num)?;
        if self.to != 0 {
            write!(f, "-{}", self.to)?;
        }
        if self.part != 0 {
            write!(f, "{}", self.part as char)?;
        }
        Ok(())
    }
}

fn digits(b: &[u8], i: &mut usize) -> Option<u16> {
    let start = *i;
    let mut v: u32 = 0;
    while *i < b.len() && b[*i].is_ascii_digit() {
        v = v * 10 + (b[*i] - b'0') as u32;
        if v > 65535 {
            return None;
        }
        *i += 1;
    }
    (*i > start).then_some(v as u16)
}

/// A verse in a chapter: its label and where its `VERSE` byte is in the chapter's text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Verse {
    pub label: Label,
    pub offset: u32,
}

/// The footnotes after a chapter's body, in order (an empty list if none).
pub fn notes(text: &[u8]) -> Vec<&[u8]> {
    match text.iter().position(|&b| b == NOTES) {
        Some(p) => text[p + 1..].split(|&b| b == END).filter(|s| !s.is_empty()).collect(),
        None => Vec::new(),
    }
}

/// The chapter's body, without its footnotes.
pub fn body(text: &[u8]) -> &[u8] {
    match text.iter().position(|&b| b == NOTES) {
        Some(p) => &text[..p],
        None => text,
    }
}

/// The plain words of the verse starting at `offset` (to the next verse or the end of the
/// body): no headings, marks or notes; spaces between blocks.
pub fn verse_text(text: &[u8], offset: usize) -> String {
    let body = body(text);
    let mut out = Vec::new();
    let mut i = offset;
    if i < body.len() && body[i] == VERSE {
        i = skip_to_end(body, i + 1);
    }
    let mut in_heading = false;
    while i < body.len() {
        let b = body[i];
        match b {
            VERSE => break,
            NOTE => {
                i = skip_to_end(body, i + 1);
                continue;
            }
            RED_ON | RED_OFF | ITAL_ON | ITAL_OFF => {}
            _ if is_block(b) => {
                in_heading = matches!(b, B_HEADING | B_MAJOR | B_REFS | B_TITLE);
                if !in_heading && !out.is_empty() && *out.last().unwrap() != b' ' {
                    out.push(b' ');
                }
            }
            _ if b < 0x20 => {}
            _ => {
                if !in_heading {
                    out.push(b);
                }
            }
        }
        i += 1;
    }
    let s = String::from_utf8_lossy(&out);
    s.trim().to_string()
}

/// Where the byte `at` of [`verse_text`]`(text, offset)` comes from in `text` (None past its
/// end): to find a word of the spoken text in the chapter.
pub fn verse_text_source(text: &[u8], offset: usize, at: usize) -> Option<usize> {
    let body = body(text);
    let mut n = 0usize; // bytes of the untrimmed out
    let mut lead: Option<usize> = None; // its leading spaces (trimmed by verse_text)
    let mut last_space = false;
    let mut i = offset;
    if i < body.len() && body[i] == VERSE {
        i = skip_to_end(body, i + 1);
    }
    let mut in_heading = false;
    while i < body.len() {
        let b = body[i];
        match b {
            VERSE => break,
            NOTE => {
                i = skip_to_end(body, i + 1);
                continue;
            }
            RED_ON | RED_OFF | ITAL_ON | ITAL_OFF => {}
            _ if is_block(b) => {
                in_heading = matches!(b, B_HEADING | B_MAJOR | B_REFS | B_TITLE);
                if !in_heading && n > 0 && !last_space {
                    n += 1; // the space verse_text puts between blocks (no source byte)
                    last_space = true;
                }
            }
            _ if b < 0x20 => {}
            _ if !in_heading => {
                if lead.is_none() && !b.is_ascii_whitespace() {
                    lead = Some(n);
                }
                if lead.map_or(false, |l| n == l + at) {
                    return Some(i);
                }
                n += 1;
                last_space = b == b' ';
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Which match a word of a verse's spoken text is, counting as the chapter's text view finds
/// it (case and accents ignored): `at` its place in [`verse_text`]`(text, offset)`. For
/// `pda::ctl::find_nth`. None if it is not found there.
pub fn word_nth(text: &[u8], offset: usize, at: usize, word: &str) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    let src = verse_text_source(text, offset, at)?;
    let w = crate::fold::fold(word);
    let before = crate::fold::fold(&plain(text, src)).matches(&w).count();
    Some(before + 1)
}

/// The chapter's body as the reader sees it without marks: each block on its own line,
/// footnote marks and verse numbers left out. `upto` stops at that offset.
fn plain(text: &[u8], upto: usize) -> String {
    let body = body(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len().min(upto) {
        let b = body[i];
        if b == VERSE || b == NOTE {
            i = skip_to_end(body, i + 1);
            continue;
        }
        if is_block(b) {
            out.push(b'\n');
        } else if b >= 0x20 {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What to search a text view for to find a verse: its first words up to the end of its
/// first line (a block's end or a footnote), at most about `max` bytes, and how many
/// times those words come earlier in the chapter (so the search goes on to the right one).
pub fn verse_snippet(text: &[u8], offset: usize, max: usize) -> (String, usize) {
    let body = body(text);
    let mut i = offset;
    if i < body.len() && body[i] == VERSE {
        i = skip_to_end(body, i + 1);
    }
    let mut run = Vec::new();
    while i < body.len() {
        let b = body[i];
        if is_block(b) || b == VERSE || b == NOTE {
            if !run.iter().all(|c: &u8| *c == b' ') {
                break;
            }
            if b == VERSE || b == NOTE {
                break;
            }
        } else if b >= 0x20 {
            run.push(b);
        }
        i += 1;
    }
    let s = String::from_utf8_lossy(&run).trim().to_string();
    let mut end = s.len();
    if end > max {
        end = s[..max].rfind(' ').unwrap_or(max);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
    }
    let snip = s[..end].trim_end().to_string();
    let before = if snip.is_empty() { 0 } else { plain(text, offset).to_lowercase().matches(&snip.to_lowercase()).count() };
    (snip, before)
}

pub(crate) fn skip_to_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] != END {
        i += 1;
    }
    i + 1
}
