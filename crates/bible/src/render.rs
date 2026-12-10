//! Chapters, book lists and search results as the OS's text-view Markdown (`pda.h`
//! revision 22: `#`/`##` headings, paragraphs, `**bold**`, `[text](target)` links).
//!
//! Link targets the app reads back: `v:LABEL` a verse number, `n:N` footnote N (from 1),
//! `b:N` book N of the file, `c:N` chapter N of the file (its index), `r:N` verse N of the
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
        if matches!(c, '\\' | '*' | '[' | ']' | '_' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
}

/// A block's first character must not read as a block mark ("# ", "- ", "1. ", "> ").
fn escape_start(out: &mut String, start: usize) {
    let first = out[start..].chars().next();
    if let Some(c) = first {
        if matches!(c, '#' | '>' | '-' | '+') || c.is_ascii_digit() {
            out.insert(start, '\\');
        }
    }
}

/// A chapter as Markdown. `heading` goes first as a large heading (the book and chapter)
/// when not empty.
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
            RED_ON | RED_OFF => {}
            _ if b < 0x20 => {}
            _ => run.push(b),
        }
        i += 1;
    }
    flush(&mut out, &mut run);
    if out.len() > block_start {
        escape_start(&mut out, block_start);
    }
    // empty blocks (a blank line, a heading with nothing) leave runs of newlines: keep two
    let mut tidy = String::with_capacity(out.len());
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
        tidy.push(c);
    }
    tidy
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
    fn chapter_markdown() {
        let b = usfm::parse("\\id PSA\n\\c 23\n\\d A Psalm of David.\n\\q1\n\\v 1 The LORD is my shepherd;\\f + \\ft Or, *keeper*\\f*\n\\q2 I shall not want.\n\\s1 1. Trust\n\\p\n\\v 2-3 He [leads] me.\n").unwrap();
        let md = chapter(&b.chapters[0].text, "Psalm 23");
        assert_eq!(
            md,
            "# Psalm 23\n\nA Psalm of David.\n\n[1](v:1) The LORD is my shepherd;[\\*](n:1)\n\nI shall not want.\n\n## \\1. Trust\n\n[2-3](v:2-3) He \\[leads\\] me."
        );
    }
}
