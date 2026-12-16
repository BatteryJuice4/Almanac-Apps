//! Chapters, book lists and search results as the OS's text-view Markdown (`pda.h`
//! revision 22: `#`/`##` headings, paragraphs, `**bold**`, `[text](target)` links; and
//! revision 35's `: ` poetry indents, `{s|..}` raised verse numbers, `{r|..}` red
//! letters and `{1|..}`-`{3|..}` marks, used by [`chapter_styled`]).
//!
//! Link targets the app reads back: `v:LABEL` a verse number, `n:N` footnote N (from 1),
//! `m:N` the note on verse N, `b:N` book N of the file, `c:N` chapter N of the file (its index), `r:N` verse N of the
//! file (numbered across it, as the search index numbers them).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::books::Group;
use crate::file::Bible;
use crate::markup::*;

/// Text with the characters the Markdown reads escaped.
pub fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        if matches!(c, '\\' | '*' | '[' | ']' | '_' | '`' | '{' | '}') {
            out.push('\\');
        }
        out.push(c);
    }
}

/// A block's first character must not read as a block mark ("# ", "- ", "1. ", "> ").
fn escape_start(out: &mut String, start: usize) {
    let first = out[start..].chars().next();
    if let Some(c) = first {
        if matches!(c, '#' | '>' | '-' | '+' | ':') || c.is_ascii_digit() {
            out.insert(start, '\\');
        }
    }
}

/// A chapter as Markdown for systems before revision 35 (plain verse links, poetry
/// lines as paragraphs). `heading` goes first as a large heading when not empty.
pub fn chapter(text: &[u8], heading: &str) -> String {
    let body = body(text);
    let mut out = String::with_capacity(body.len() + body.len() / 8);
    if !heading.is_empty() {
        out.push_str("# ");
        escape(&mut out, heading);
        out.push('\n');
    }
    let mut i = 0;
    let mut block_start = out.len();
    let mut run = Vec::new(); // plain text bytes not written yet
    let flush = |out: &mut String, run: &mut Vec<u8>| {
        if !run.is_empty() {
            escape(out, &String::from_utf8_lossy(run));
            run.clear();
        }
    };
    while i < body.len() {
        let b = body[i];
        if is_block(b) {
            flush(&mut out, &mut run);
            if out.len() > block_start {
                escape_start(&mut out, block_start);
            }
            out.push_str("\n\n");
            match b {
                B_MAJOR => out.push_str("# "),
                B_HEADING => out.push_str("## "),
                _ => {}
            }
            block_start = out.len();
            if b == B_BLANK {
                block_start = out.len();
            }
            i += 1;
            continue;
        }
        match b {
            VERSE => {
                flush(&mut out, &mut run);
                let end = skip_to_end(body, i + 1);
                let label = core::str::from_utf8(&body[i + 1..end - 1]).unwrap_or("?");
                if out.len() > block_start && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(&format!("[{label}](v:{label}) "));
                i = end;
                continue;
            }
            NOTE => {
                flush(&mut out, &mut run);
                let end = skip_to_end(body, i + 1);
                let n = core::str::from_utf8(&body[i + 1..end - 1]).unwrap_or("0");
                out.push_str(&format!("[\\*](n:{n})"));
                i = end;
                continue;
            }
            RED_ON | RED_OFF | ITAL_ON | ITAL_OFF => {}
            _ if b < 0x20 => {}
            _ => run.push(b),
        }
        i += 1;
    }
    flush(&mut out, &mut run);
    if out.len() > block_start {
        escape_start(&mut out, block_start);
    }
    tidy(&out)
}

/// How [`chapter_styled`] shows a chapter.
#[derive(Clone, Copy)]
pub struct Style<'a> {
    /// The words of Jesus in the emphasis colour.
    pub red: bool,
    /// Italic words (the KJV's supplied words) slanted: text-view revision 43's `{i|`, which
    /// older systems show plain.
    pub italic: bool,
    /// Marks by verse number: (number, 1..3).
    pub marks: &'a [(u16, u8)],
    /// Verses with a note: a small "note" link (`m:NUMBER`) follows their number.
    pub notes: &'a [u16],
}

/// The spans open in the line being written: they are all closed and opened again in one
/// order (italic outside, then the mark, red inside) whenever one changes, so every `}` closes
/// what it should.
struct Spans {
    mark: u8,
    red: bool,
    ital: bool,
    open: u8,
}

impl Spans {
    fn set(&mut self, out: &mut String, mark: u8, red: bool, ital: bool) {
        if self.open > 0 && mark == self.mark && red == self.red && ital == self.ital {
            return;
        }
        self.close(out);
        self.mark = mark;
        self.red = red;
        self.ital = ital;
        if ital {
            out.push_str("{i|"); // text-view revision 43: plain text before it
            self.open += 1;
        }
        if mark > 0 {
            out.push('{');
            out.push((b'0' + mark) as char);
            out.push('|');
            self.open += 1;
        }
        if red {
            out.push_str("{r|");
            self.open += 1;
        }
    }

    fn close(&mut self, out: &mut String) {
        for _ in 0..self.open {
            out.push('}');
        }
        self.open = 0;
    }
}

/// A chapter as Markdown with revision 35's markup: verse numbers small and raised,
/// poetry lines indented by level with their wrapped lines hanging, stanzas apart, the
/// words of Jesus red (if `style.red`) and marked verses.
pub fn chapter_styled(text: &[u8], heading: &str, style: Style) -> String {
    let body = body(text);
    let mut out = String::with_capacity(body.len() + body.len() / 6);
    if !heading.is_empty() {
        out.push_str("# ");
        escape(&mut out, heading);
        out.push('\n');
    }
    let mut sp = Spans { mark: 0, red: false, ital: false, open: 0 };
    let mut red = false;
    let mut ital = false;
    let mut mark = 0u8; // the verse's mark
    let mut block = 0u8; // the block being written
    let mut block_start = out.len();
    let mut run = Vec::new();
    let is_poetry = |b: u8| matches!(b, B_POETRY1 | B_POETRY2 | B_POETRY3);
    let mut i = 0;
    while i < body.len() {
        let b = body[i];
        if is_block(b) {
            if !run.is_empty() {
                sp.set(&mut out, mark, red, ital);
                escape(&mut out, &String::from_utf8_lossy(&run));
                run.clear();
            }
            sp.close(&mut out);
            if out.len() > block_start {
                escape_start(&mut out, block_start);
            }
            red = false; // a block that carries the words of Jesus on starts with RED_ON
            ital = false;
            // poetry lines follow each other with no gap; a stanza break or a change
            // between prose and poetry leaves one
            if is_poetry(b) && is_poetry(block) {
                out.push('\n');
            } else {
                out.push_str("\n\n");
            }
            match b {
                B_MAJOR => out.push_str("# "),
                B_HEADING => out.push_str("## "),
                B_POETRY1 => out.push_str(": "),
                B_POETRY2 => out.push_str(":: "),
                B_POETRY3 => out.push_str("::: "),
                B_INDENT => out.push_str(": "),
                _ => {}
            }
            if matches!(b, B_HEADING | B_MAJOR | B_REFS | B_TITLE | B_BLANK) {
                mark = 0; // headings are not part of a verse's mark
            }
            block = b;
            block_start = out.len();
            i += 1;
            continue;
        }
        match b {
            VERSE => {
                if !run.is_empty() {
                    sp.set(&mut out, mark, red, ital);
                    escape(&mut out, &String::from_utf8_lossy(&run));
                    run.clear();
                }
                sp.close(&mut out);
                let end = skip_to_end(body, i + 1);
                let label = core::str::from_utf8(&body[i + 1..end - 1]).unwrap_or("?");
                if out.len() > block_start && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(&format!("[{{s|{label}}}](v:{label}) "));
                let num = Label::parse(label).map(|l| l.num).unwrap_or(0);
                if style.notes.contains(&num) {
                    out.push_str(&format!("[{{s|note}}](m:{num}) "));
                }
                mark = style.marks.iter().find(|m| m.0 == num).map(|m| m.1).unwrap_or(0);
                i = end;
                continue;
            }
            NOTE => {
                if !run.is_empty() {
                    sp.set(&mut out, mark, red, ital);
                    escape(&mut out, &String::from_utf8_lossy(&run));
                    run.clear();
                }
                sp.close(&mut out);
                let end = skip_to_end(body, i + 1);
                let n = core::str::from_utf8(&body[i + 1..end - 1]).unwrap_or("0");
                out.push_str(&format!("[{{s|\\*}}](n:{n})"));
                i = end;
                continue;
            }
            RED_ON | RED_OFF => {
                if !run.is_empty() {
                    sp.set(&mut out, mark, red, ital);
                    escape(&mut out, &String::from_utf8_lossy(&run));
                    run.clear();
                }
                red = b == RED_ON && style.red;
            }
            ITAL_ON | ITAL_OFF => {
                if !run.is_empty() {
                    sp.set(&mut out, mark, red, ital);
                    escape(&mut out, &String::from_utf8_lossy(&run));
                    run.clear();
                }
                ital = b == ITAL_ON && style.italic;
            }
            _ if b < 0x20 => {}
            _ => {
                if run.is_empty() && (red || ital || mark > 0) && b == b' ' {
                    // a space at a span's start goes outside it
                    sp.close(&mut out);
                    out.push(' ');
                } else {
                    run.push(b);
                }
            }
        }
        i += 1;
    }
    if !run.is_empty() {
        sp.set(&mut out, mark, red, ital);
        escape(&mut out, &String::from_utf8_lossy(&run));
    }
    sp.close(&mut out);
    if out.len() > block_start {
        escape_start(&mut out, block_start);
    }
    tidy(&out)
}

/// Runs of empty blocks (a blank line, a heading with nothing) leave runs of newlines:
/// keeps two at most.
fn tidy(out: &str) -> String {
    let mut t = String::with_capacity(out.len());
    let mut nl = 0;
    for c in out.trim().chars() {
        if c == '\n' {
            nl += 1;
            if nl > 2 {
                continue;
            }
        } else {
            nl = 0;
        }
        t.push(c);
    }
    t
}

/// Two translations' chapters verse by verse (side by side on a narrow screen): each
/// verse of the first as a paragraph with its number a link (`v:N`), then the second's
/// verse of the same number indented under it after its abbreviation. `styled` uses
/// revision 35's small raised numbers and indents. Headings and notes are left out.
pub fn parallel(a: &[u8], va: &[Verse], b: &[u8], vb: &[Verse], b_abbr: &str, styled: bool) -> String {
    let mut out = String::new();
    for v in va {
        let n = v.label.num;
        let label = format!("{}", v.label);
        if styled {
            out.push_str(&format!("[{{s|{}}}](v:{}) ", label, n));
        } else {
            out.push_str(&format!("[{}](v:{}) ", label, n));
        }
        escape(&mut out, &verse_text(a, v.offset as usize));
        if let Some(w) = vb.iter().find(|w| w.label.has(n)) {
            let t2 = verse_text(b, w.offset as usize);
            if !t2.is_empty() {
                out.push_str(if styled { "\n: {s|" } else { "\n\n*" });
                escape(&mut out, b_abbr);
                out.push_str(if styled { "} " } else { "* " });
                escape(&mut out, &t2);
            }
        }
        out.push_str("\n\n");
    }
    tidy(&out)
}

/// The books as links, by group.
pub fn book_list(bible: &Bible, group_names: &[&str; 4]) -> String {
    let mut out = String::new();
    let mut last: Option<Group> = None;
    for (i, b) in bible.books.iter().enumerate() {
        if last != Some(b.group) {
            if last.is_some() {
                out.push_str("\n\n");
            }
            out.push_str("## ");
            out.push_str(group_names[b.group as usize]);
            out.push_str("\n\n");
            last = Some(b.group);
        } else {
            out.push_str(" · ");
        }
        out.push('[');
        escape(&mut out, &b.short);
        out.push_str(&format!("](b:{i})"));
    }
    out
}

/// A book's chapters as numbered links.
pub fn chapter_grid(bible: &Bible, book: usize, title: &str) -> String {
    let b = &bible.books[book];
    let mut out = String::from("## ");
    escape(&mut out, title);
    out.push_str("\n\n");
    for i in b.first as usize..(b.first + b.chapters as u32) as usize {
        let n = bible.chapters[i].number;
        out.push_str(&format!("[{n}](c:{i})   "));
    }
    out.trim_end().into()
}

/// A search result: its reference in bold as a link, then the verse.
pub fn result(out: &mut String, reference: &str, verse: u32, text: &str) {
    out.push_str("[**");
    escape(out, reference);
    out.push_str(&format!("**](r:{verse}) "));
    escape(out, text);
    out.push_str("\n\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usfm;

    #[test]
    fn side_by_side() {
        let a = crate::usfm::parse("\\id JHN\n\\c 3\n\\p\n\\v 16 For God so loved\n\\v 17 For God sent\n\\v 18 He that\n").unwrap();
        let b = crate::usfm::parse("\\id JHN\n\\c 3\n\\p\n\\v 16 For this is how\n\\v 17-18 For God did not\n").unwrap();
        let (ca, cb) = (&a.chapters[0], &b.chapters[0]);
        let md = parallel(&ca.text, &ca.verses, &cb.text, &cb.verses, "WEB", true);
        assert_eq!(
            md,
            "[{s|16}](v:16) For God so loved\n: {s|WEB} For this is how\n\n[{s|17}](v:17) For God sent\n: {s|WEB} For God did not\n\n[{s|18}](v:18) He that\n: {s|WEB} For God did not"
        );
        assert!(parallel(&ca.text, &ca.verses, &cb.text, &cb.verses, "WEB", false).starts_with("[16](v:16) For God so loved\n\n*WEB* For this is how"));
    }

    #[test]
    fn styled_markdown() {
        let b = usfm::parse("\\id MAT\n\\c 5\n\\s1 Blessed\n\\p\n\\v 1 He said, \\wj Blessed {are}\n\\q1 the poor\\wj*\\f + \\ft Or, humble\\f* in spirit.\n\\q2 \\v 2 Then \\wj the meek.\\wj*\n\\b\n\\q1 \\v 3 Last.\n").unwrap();
        let t = &b.chapters[0].text;
        let md = chapter_styled(t, "", Style { red: true, italic: true, marks: &[(2, 1)], notes: &[3] });
        assert_eq!(
            md,
            "## Blessed\n\n[{s|1}](v:1) He said, {r|Blessed \\{are\\}}\n\n: {r|the poor}[{s|\\*}](n:1) in spirit.\n:: [{s|2}](v:2) {1|Then }{1|{r|the meek.}}\n\n: [{s|3}](v:3) [{s|note}](m:3) Last."
        );
        let plain = chapter_styled(t, "", Style { red: false, italic: false, marks: &[], notes: &[] });
        assert!(!plain.contains("{r|") && plain.contains(": the poor"));
    }

    #[test]
    fn supplied_words() {
        // the KJV's \add words in italic, inside and outside the words of Jesus; a block ends them
        let b = usfm::parse("\\id JHN\n\\c 1\n\\p\n\\v 1 There \\add was\\add* a man\n\\v 2 \\wj I \\add am\\add* he\\wj*\n\\v 3 Also \\add this\n\\p\n\\v 4 That\\add*\n").unwrap();
        let c = &b.chapters[0];
        assert!(c.text.contains(&ITAL_ON) && c.text.contains(&ITAL_OFF));
        let md = chapter_styled(&c.text, "", Style { red: true, italic: true, marks: &[], notes: &[] });
        assert_eq!(
            md,
            "[{s|1}](v:1) There {i|was} a man [{s|2}](v:2) {r|I }{i|{r|am}} {r|he} [{s|3}](v:3) Also {i|this}\n\n[{s|4}](v:4) {i|That}"
        );
        let plain = chapter_styled(&c.text, "", Style { red: false, italic: false, marks: &[], notes: &[] });
        assert!(!plain.contains("{i|") && plain.contains("There was a man"));
        assert!(chapter(&c.text, "").contains("There was a man"));
    }

    #[test]
    fn chapter_markdown() {
        let b = usfm::parse("\\id PSA\n\\c 23\n\\d A Psalm of David.\n\\q1\n\\v 1 The LORD is my shepherd;\\f + \\ft Or, *keeper*\\f*\n\\q2 I shall not want.\n\\s1 1. Trust\n\\p\n\\v 2-3 He [leads] me.\n").unwrap();
        let md = chapter(&b.chapters[0].text, "Psalm 23");
        assert_eq!(
            md,
            "# Psalm 23\n\nA Psalm of David.\n\n[1](v:1) The LORD is my shepherd;[\\*](n:1)\n\nI shall not want.\n\n## \\1. Trust\n\n[2-3](v:2-3) He \\[leads\\] me."
        );
    }
}
