//! USFM (Unified Standard Format Markers), one book a file: the format translators and
//! eBible.org use. Only what the reader shows is kept: chapters, verses, paragraphs,
//! poetry, headings, the words of Jesus and footnotes. Introductions, cross-references
//! (the app has its own), figures and word attributes (Strong's numbers) are left out.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use crate::markup::*;

/// A book as read from a source file.
#[derive(Default, Debug, Clone)]
pub struct Book {
    pub code: String,
    pub name: String,  // \toc1 (or \h, \mt)
    pub short: String, // \toc2 or \h
    pub abbr: String,  // \toc3
    pub chapters: Vec<Chapter>,
}

#[derive(Default, Debug, Clone)]
pub struct Chapter {
    pub number: u16,
    pub text: Vec<u8>, // markup.rs
    pub verses: Vec<Verse>,
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Text,     // chapter text
    Skip,     // an introduction, a figure ... until the next paragraph marker
    Info,     // a book's \h, \toc, \mt: its line goes to `info`
}

struct State {
    book: Book,
    ch: Option<Chapter>,
    notes: Vec<Vec<u8>>,
    mode: Mode,
    info_key: String,
    info: String,
    in_note: bool,   // inside \f ... \f*
    note_caller: bool, // the next word is the footnote's caller ("+"), dropped
    in_xref: bool,   // inside \x ... \x* (dropped)
    in_attr: bool,   // after '|' inside a character span (\w word|strong="..."\w*)
    space: bool,     // a space is owed before the next text
    red: bool,
    ital: bool,
}

/// Reads one USFM book. `None` if it has no \id or no chapters (front matter, a glossary).
pub fn parse(src: &str) -> Option<Book> {
    let mut p = Parser::new();
    p.feed(src);
    p.finish()
}

/// Reads a book in pieces, so a big one needn't be in memory at once (the device's
/// importer): `feed` whole chapters (each piece ending just before a `\c` line, or at the
/// book's end), `take` the chapters finished so far, `finish` for the rest.
pub struct Parser {
    st: State,
    started: bool,
    taken: usize,
}

impl Default for Parser {
    fn default() -> Self {
        Parser::new()
    }
}

impl Parser {
    pub fn new() -> Parser {
        Parser {
            st: State {
                book: Book::default(),
                ch: None,
                notes: Vec::new(),
                mode: Mode::Skip,
                info_key: String::new(),
                info: String::new(),
                in_note: false,
                note_caller: false,
                in_xref: false,
                in_attr: false,
                space: false,
                red: false,
                ital: false,
            },
            started: false,
            taken: 0,
        }
    }

    pub fn feed(&mut self, src: &str) {
        let st = &mut self.st;
        let src = if self.started { src } else { src.strip_prefix('\u{feff}').unwrap_or(src) };
        self.started = true;
        let b = src.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' {
                // a marker: \name, \name*, \+name (nested character style)
                let start = i + 1;
                let mut j = start;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'+' || b[j] == b'-') {
                    j += 1;
                }
                let closing = j < b.len() && b[j] == b'*';
                let name = &src[start..j];
                if closing {
                    j += 1;
                } else if j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                    j += 1; // the space after an opening marker belongs to it
                }
                if name.is_empty() {
                    i += 1; // a lone backslash
                    continue;
                }
                i = marker(st, name.trim_start_matches('+'), closing, src, j);
                continue;
            }
            // text up to the next marker
            let mut j = i;
            while j < b.len() && b[j] != b'\\' {
                j += 1;
            }
            text(st, &src[i..j]);
            i = j;
        }
    }

    /// The chapters finished so far (the one being read stays).
    pub fn take(&mut self) -> Vec<Chapter> {
        self.taken += self.st.book.chapters.len();
        core::mem::take(&mut self.st.book.chapters)
    }

    /// The book's code and names as read so far (a name line still open, such as a
    /// `\toc3` just before the first `\c`, is ended first).
    pub fn header(&mut self) -> Book {
        end_info(&mut self.st);
        let mut b = Book { code: self.st.book.code.clone(), name: self.st.book.name.clone(), short: self.st.book.short.clone(), abbr: self.st.book.abbr.clone(), chapters: Vec::new() };
        if b.short.is_empty() {
            b.short = b.name.clone();
        }
        if b.name.is_empty() {
            b.name = b.short.clone();
        }
        b
    }

    /// The book with the chapters not yet taken; `None` if it has no \id or no chapters.
    pub fn finish(mut self) -> Option<Book> {
        end_info(&mut self.st);
        end_chapter(&mut self.st);
        if self.st.book.code.is_empty() || self.taken + self.st.book.chapters.len() == 0 {
            return None;
        }
        let mut b = self.header();
        b.chapters = self.st.book.chapters;
        Some(b)
    }
}

/// Handles a marker; returns where reading goes on.
fn marker(st: &mut State, name: &str, closing: bool, src: &str, mut at: usize) -> usize {
    let b = src.as_bytes();
    if closing {
        match name {
            "f" | "fe" | "ef" => {
                if st.in_note {
                    st.in_note = false;
                }
            }
            "x" | "ex" => st.in_xref = false,
            "wj" => set_red(st, false),
            "add" | "it" => set_ital(st, false),
            _ => {}
        }
        st.in_attr = false;
        return at;
    }
    if st.in_xref && name != "x" {
        return at; // everything in a cross-reference is dropped
    }
    if st.in_note {
        // footnote parts: \fr (where), \ft (text), \fq, \fqa, \fk, \fl, \fv, \fw, \fp
        if name.starts_with('f') && name != "fig" {
            if !st.notes.is_empty() && !st.notes.last().unwrap().is_empty() {
                st.space = true;
            }
            return at;
        }
        // character styles inside notes (\w, \it, \bk ...) fall through to the text
    }
    st.in_attr = false;
    match name {
        "id" => {
            let line = line_at(src, at);
            st.book.code = line.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
            st.mode = Mode::Skip;
            return skip_line(b, at);
        }
        "h" | "toc1" | "toc2" | "toc3" | "mt" | "mt1" => {
            end_info(st);
            st.mode = Mode::Info;
            st.info_key = name.to_string();
            st.info.clear();
        }
        "mt2" | "mt3" | "mt4" | "ide" | "rem" | "sts" | "usfm" | "cl" | "cp" | "ca" | "va" | "vp" | "toca1" | "toca2" | "toca3" => {
            end_info(st);
            if matches!(name, "ca" | "va" | "vp" | "cp") {
                // their text runs to the closing marker
                return skip_to_close(b, at, name);
            }
            st.mode = Mode::Skip;
            return skip_line(b, at);
        }
        "c" => {
            end_info(st);
            end_chapter(st);
            let line = line_at(src, at);
            let n = line.split_whitespace().next().and_then(|s| s.parse::<u16>().ok()).unwrap_or(0);
            st.ch = Some(Chapter { number: n, ..Default::default() });
            st.mode = Mode::Skip; // until a paragraph or verse
            st.space = false;
            return skip_number(b, at);
        }
        "v" => {
            end_info(st);
            if st.ch.is_none() {
                return skip_number(b, at);
            }
            let line = line_at(src, at);
            let label = line.split_whitespace().next().unwrap_or("");
            let lab = Label::parse(label);
            at = skip_number(b, at);
            let Some(lab) = lab else { return at };
            if st.mode != Mode::Text || !has_block(st) {
                open_block(st, B_PARA);
            }
            let ch = st.ch.as_mut().unwrap();
            let offset = ch.text.len() as u32;
            ch.text.push(VERSE);
            ch.text.extend_from_slice(lab.to_string().as_bytes());
            ch.text.push(END);
            ch.verses.push(Verse { label: lab, offset });
            if st.red {
                // the words of Jesus go on across a verse: nothing to do, the mark stays on
            }
            st.space = false;
        }
        "p" | "pc" | "pr" | "ph" | "ph1" | "lit" => open_block(st, B_PARA),
        "m" | "nb" | "pmo" | "pm" | "pmc" | "pmr" | "mi" | "po" | "cls" => open_block(st, B_FLUSH),
        "pi" | "pi1" | "pi2" | "pi3" | "li" | "li1" | "li2" | "li3" | "li4" | "lh" | "lf" | "lim" | "lim1" | "lim2" => {
            open_block(st, B_INDENT)
        }
        "q" | "q1" | "qr" | "qc" | "qm" | "qm1" | "qd" => open_block(st, B_POETRY1),
        "q2" | "qm2" => open_block(st, B_POETRY2),
        "q3" | "q4" | "qm3" => open_block(st, B_POETRY3),
        "s" | "s1" | "s2" | "s3" | "s4" | "qa" | "sp" | "sd" | "sd1" | "sd2" => open_block(st, B_HEADING),
        "ms" | "ms1" | "ms2" | "ms3" | "mte" | "mte1" => open_block(st, B_MAJOR),
        "d" => open_block(st, B_TITLE),
        "r" | "mr" | "sr" => open_block(st, B_REFS),
        "b" | "ib" => open_block(st, B_BLANK),
        "f" | "fe" | "ef" => {
            if st.ch.is_some() && st.mode == Mode::Text {
                st.in_note = true;
                st.note_caller = true;
                st.notes.push(Vec::new());
                let n = st.notes.len();
                let ch = st.ch.as_mut().unwrap();
                ch.text.push(NOTE);
                ch.text.extend_from_slice(n.to_string().as_bytes());
                ch.text.push(END);
            } else {
                return skip_to_close(b, at, name);
            }
        }
        "x" | "ex" => st.in_xref = true,
        "fig" => return skip_to_close(b, at, "fig"),
        "wj" => set_red(st, true),
        // supplied words (\add, the KJV's italics) and italic (\it)
        "add" | "it" => set_ital(st, true),
        // introductions: their text is dropped
        n if n.starts_with('i') && n != "it" => {
            end_info(st);
            st.mode = Mode::Skip;
        }
        // character styles: their text is kept as it is (\w, \add, \nd, \tl, \k, \bk, \qs,
        // \it, \bd, \em, \sc, \pn, \w with attributes after '|')
        _ => {}
    }
    at
}

fn has_block(st: &State) -> bool {
    st.ch.as_ref().map(|c| !c.text.is_empty()).unwrap_or(false)
}

fn open_block(st: &mut State, code: u8) {
    end_info(st);
    let Some(ch) = st.ch.as_mut() else {
        st.mode = Mode::Skip; // before the first chapter (a book's titles)
        return;
    };
    st.mode = Mode::Text;
    // an empty block before this one (\p then \q1 straight away) is dropped
    if let Some(&last) = ch.text.last() {
        if is_block(last) && last != B_BLANK {
            ch.text.pop();
        }
    }
    ch.text.push(code);
    if st.red && code != B_BLANK {
        // the mark is per block in the file, so a new block starts it again
        ch.text.push(RED_ON);
    }
    if st.ital && code != B_BLANK {
        ch.text.push(ITAL_ON);
    }
    st.space = false;
}

fn set_red(st: &mut State, on: bool) {
    if st.red == on {
        return;
    }
    st.red = on;
    if st.mode != Mode::Text || st.in_note {
        return;
    }
    if let Some(ch) = st.ch.as_mut() {
        if on {
            if st.space {
                ch.text.push(b' ');
                st.space = false;
            }
            ch.text.push(RED_ON);
        } else {
            ch.text.push(RED_OFF);
        }
    }
}

fn set_ital(st: &mut State, on: bool) {
    if st.ital == on {
        return;
    }
    st.ital = on;
    if st.mode != Mode::Text || st.in_note {
        return;
    }
    if let Some(ch) = st.ch.as_mut() {
        if on {
            if st.space {
                ch.text.push(b' ');
                st.space = false;
            }
            ch.text.push(ITAL_ON);
        } else {
            ch.text.push(ITAL_OFF);
        }
    }
}

fn text(st: &mut State, s: &str) {
    match st.mode {
        Mode::Skip => {}
        Mode::Info => {
            st.info.push_str(s);
        }
        Mode::Text => {
            if st.in_xref {
                return;
            }
            let mut s = s;
            if st.in_attr {
                return;
            }
            // \w word|strong="H1234" : the attributes run to the closing marker
            if let Some(p) = s.find('|') {
                s = &s[..p];
                st.in_attr = true;
            }
            if st.in_note {
                let mut s2 = s;
                if st.note_caller {
                    st.note_caller = false;
                    let t = s2.trim_start();
                    let caller_end = t.find(char::is_whitespace).unwrap_or(t.len());
                    s2 = &t[caller_end..];
                }
                let note = st.notes.last_mut().unwrap();
                push_text(note, s2, &mut st.space);
                return;
            }
            let Some(ch) = st.ch.as_mut() else { return };
            push_text(&mut ch.text, s, &mut st.space);
        }
    }
}

/// Adds text with runs of whitespace as one space, none at a block's start.
fn push_text(out: &mut Vec<u8>, s: &str, space: &mut bool) {
    for c in s.chars() {
        if c.is_whitespace() && c != '\u{a0}' {
            *space = true;
            continue;
        }
        if (c as u32) < 0x20 || c == '\u{7f}' {
            continue;
        }
        if *space {
            let at_start = out.last().map(|&b| is_block(b) || b == RED_ON || b == ITAL_ON || b == NOTES).unwrap_or(true);
            let after_space = out.last() == Some(&b' ');
            if !at_start && !after_space {
                out.push(b' ');
            }
            *space = false;
        }
        let mut buf = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
}

fn end_info(st: &mut State) {
    if st.mode != Mode::Info {
        return;
    }
    let v = st.info.split_whitespace().collect::<Vec<_>>().join(" ");
    let bk = &mut st.book;
    match st.info_key.as_str() {
        "toc1" => bk.name = v,
        "toc2" => bk.short = v,
        "toc3" => bk.abbr = v,
        "h" => {
            if bk.short.is_empty() {
                bk.short = v.clone();
            }
        }
        _ => {
            if bk.name.is_empty() {
                bk.name = v;
            }
        }
    }
    st.mode = Mode::Skip;
}

fn end_chapter(st: &mut State) {
    let Some(mut ch) = st.ch.take() else { return };
    if st.red {
        st.red = false; // a chapter never carries it on
    }
    st.ital = false;
    // trailing spaces and empty blocks off the end
    while let Some(&last) = ch.text.last() {
        if last == b' ' || is_block(last) || last == RED_ON || last == ITAL_ON {
            ch.text.pop();
        } else {
            break;
        }
    }
    if !st.notes.is_empty() {
        ch.text.push(NOTES);
        for n in st.notes.drain(..) {
            let t = String::from_utf8_lossy(&n).trim().to_string();
            ch.text.extend_from_slice(if t.is_empty() { b"-" } else { t.as_bytes() });
            ch.text.push(END);
        }
    }
    st.in_note = false;
    if !ch.verses.is_empty() {
        st.book.chapters.push(ch);
    }
}

fn line_at(src: &str, at: usize) -> &str {
    let rest = &src[at.min(src.len())..];
    let end = rest.find(['\n', '\r', '\\']).unwrap_or(rest.len());
    &rest[..end]
}

fn skip_line(b: &[u8], mut at: usize) -> usize {
    while at < b.len() && b[at] != b'\n' && b[at] != b'\\' {
        at += 1;
    }
    at
}

/// Past the number after \c or \v (and one space after it).
fn skip_number(b: &[u8], mut at: usize) -> usize {
    while at < b.len() && (b[at] == b' ' || b[at] == b'\t') {
        at += 1;
    }
    while at < b.len() && !b[at].is_ascii_whitespace() && b[at] != b'\\' {
        at += 1;
    }
    if at < b.len() && (b[at] == b' ' || b[at] == b'\t') {
        at += 1;
    }
    at
}

/// Past the closing marker `\name*` (or the end).
fn skip_to_close(b: &[u8], at: usize, name: &str) -> usize {
    let pat = format!("\\{name}*");
    let rest = &b[at.min(b.len())..];
    match rest.windows(pat.len()).position(|w| w == pat.as_bytes()) {
        Some(p) => at + p + pat.len(),
        None => b.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verses_and_words() {
        let src = "\\id JHN test\n\\h John\n\\toc1 The Gospel of John\n\\toc2 John\n\\toc3 Jhn\n\\mt1 JOHN\n\\c 1\n\\s1 The Word\n\\p\n\\v 1 \\w In|strong=\"G1722\"\\w* the beginning\\f + \\fr 1:1 \\ft Or, \\fq origin\\f* was the Word.\n\\v 2 The same\n\\q1 was with God.\n\\c 2\n\\p\n\\v 1 \\wj Follow me.\\wj* He said.\n";
        let b = parse(src).unwrap();
        assert_eq!(b.code, "JHN");
        assert_eq!(b.name, "The Gospel of John");
        assert_eq!(b.short, "John");
        assert_eq!(b.abbr, "Jhn");
        assert_eq!(b.chapters.len(), 2);
        let c = &b.chapters[0];
        assert_eq!(c.verses.len(), 2);
        assert_eq!(verse_text(&c.text, c.verses[0].offset as usize), "In the beginning was the Word.");
        assert_eq!(verse_text(&c.text, c.verses[1].offset as usize), "The same was with God.");
        assert_eq!(notes(&c.text), alloc::vec![b"1:1 Or, origin".as_slice()]);
        assert_eq!(c.text[0], B_HEADING);
        let c2 = &b.chapters[1];
        assert!(c2.text.contains(&RED_ON) && c2.text.contains(&RED_OFF));
        assert_eq!(verse_text(&c2.text, c2.verses[0].offset as usize), "Follow me. He said.");
    }

    #[test]
    fn in_pieces() {
        let src = "\\id PSA test\n\\h Psalms\n\\c 1\n\\q1\n\\v 1 Blessed \\wj is\\wj* the man\\f + \\ft note\\f*\n\\c 2\n\\p\n\\v 1 Why\n\\c 3\n\\v 1 Lord\n";
        let whole = parse(src).unwrap();
        let mut p = Parser::new();
        let mut got = Vec::new();
        let cuts = [0, src.find("\\c 2").unwrap(), src.find("\\c 3").unwrap(), src.len()];
        for w in cuts.windows(2) {
            p.feed(&src[w[0]..w[1]]);
            got.extend(p.take());
        }
        assert_eq!(p.header().short, "Psalms");
        let rest = p.finish().unwrap();
        got.extend(rest.chapters);
        assert_eq!(got.len(), 3);
        for (a, b) in got.iter().zip(whole.chapters.iter()) {
            assert_eq!((a.number, &a.text, a.verses.len()), (b.number, &b.text, b.verses.len()));
        }
    }

    #[test]
    fn snippets() {
        let b = parse("\\id MAT\n\\c 5\n\\p\n\\v 3 \\wj Blessed are the poor,\n\\q1 for theirs\\wj*\n\\v 4 Blessed are\\f + \\ft Or\\f* those\n").unwrap();
        let c = &b.chapters[0];
        assert_eq!(verse_snippet(&c.text, c.verses[0].offset as usize, 40), ("Blessed are the poor,".to_string(), 0));
        assert_eq!(verse_snippet(&c.text, c.verses[1].offset as usize, 40), ("Blessed are".to_string(), 1));
        assert_eq!(verse_snippet(&c.text, c.verses[0].offset as usize, 12), ("Blessed are".to_string(), 0));
    }

    #[test]
    fn spoken_words_found() {
        use crate::markup::{verse_text, verse_text_source, word_nth};
        let b = parse("\\id MAT\n\\c 5\n\\s1 The Blessed\n\\p\n\\v 3 \\wj Blessed are the poor,\n\\q1 for theirs\\wj*\n\\v 4 Blessed are\\f + \\ft Or\\f* those\n").unwrap();
        let c = &b.chapters[0];
        let (v3, v4) = (c.verses[0].offset as usize, c.verses[1].offset as usize);
        let t3 = verse_text(&c.text, v3);
        assert_eq!(t3, "Blessed are the poor, for theirs");
        let t4 = verse_text(&c.text, v4);
        assert_eq!(t4, "Blessed are those");
        // each word of the spoken text maps back to the same word in the chapter
        for (off, t) in [(v3, &t3), (v4, &t4)] {
            for (at, _) in t.match_indices(|c: char| c.is_alphabetic()) {
                let src = verse_text_source(&c.text, off, at).unwrap();
                assert_eq!(c.text[src], t.as_bytes()[at], "{} at {}", t, at);
            }
        }
        // "Blessed" is in the heading, then verse 3, then verse 4
        assert_eq!(word_nth(&c.text, v3, 0, "Blessed"), Some(2));
        assert_eq!(word_nth(&c.text, v4, 0, "Blessed"), Some(3));
        assert_eq!(word_nth(&c.text, v4, 12, "those"), Some(1));
        assert_eq!(word_nth(&c.text, v4, 99, "those"), None);
    }

    #[test]
    fn labels() {
        assert_eq!(Label::parse("16"), Some(Label { num: 16, to: 0, part: 0 }));
        assert_eq!(Label::parse("4-5"), Some(Label { num: 4, to: 5, part: 0 }));
        assert_eq!(Label::parse("12a"), Some(Label { num: 12, to: 0, part: b'a' }));
        assert_eq!(Label::parse("x"), None);
        assert_eq!(Label::parse("4-5").unwrap().to_string(), "4-5");
    }

    #[test]
    fn front_matter_is_none() {
        assert!(parse("\\id FRT\n\\p Preface text\n").is_none());
    }
}
