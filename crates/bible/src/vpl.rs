//! A verse a line, to USFM text, read in pieces:
//! - VPL: `GEN 1:1 In the beginning...` (eBible.org's `*_vpl.txt`); the book may be any
//!   name `emit::code_for` knows ("1 John 3:16 ...").
//! - Tab-separated: `Book<TAB>Chapter<TAB>Verse<TAB>Text`, as a spreadsheet saves it (a
//!   heading row is skipped).
//! - VPL's XML form: `<v b="GEN" c="1" v="1">text</v>` (eBible.org's `*_vpl.xml`).
//!
//! Each verse starts a line; a leading pilcrow (¶) is dropped.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::emit::{code_for, other_code, Usfm};
use crate::formats::ToUsfm;
use crate::xml::{attr, Ev, Reader};

/// Book and chapter changes, shared by the forms.
#[derive(Default)]
struct Place {
    book: String,
    chapter: String,
}

impl Place {
    fn verse(&mut self, out: &mut Usfm, book: &str, chapter: &str, verse: &str, text: &str) {
        let code = code_for(book).map(|c| c.to_string()).unwrap_or_else(|| other_code(0, book));
        if code != self.book {
            self.book = code.clone();
            self.chapter.clear();
            let known = code_for(book).is_some();
            // a name only when the file's isn't a code or number
            let name = if known && (book.len() <= 4 || book.parse::<u32>().is_ok()) { "" } else { book.trim() };
            out.book(&code, name, name, "");
        }
        if chapter != self.chapter {
            self.chapter = chapter.to_string();
            out.chapter(chapter);
        }
        out.para("m");
        out.verse(verse);
        let t = text.trim();
        let t = t.strip_prefix('¶').unwrap_or(t).trim_start();
        out.text(t);
    }
}

/// VPL or tab-separated lines.
#[derive(Default)]
pub struct Lines {
    carry: Vec<u8>,
    tabs: bool,
    place: Place,
}

impl Lines {
    pub fn new(tabs: bool) -> Lines {
        Lines { tabs, ..Default::default() }
    }

    fn line(&mut self, line: &str, out: &mut Usfm) {
        let line = line.trim_end_matches(['\r', '\n']);
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        if line.trim().is_empty() || line.starts_with('#') {
            return;
        }
        if self.tabs {
            let f: Vec<&str> = line.splitn(4, '\t').collect();
            if f.len() < 4 || f[1].trim().parse::<u16>().is_err() {
                return; // a heading row, or not a verse
            }
            self.place.verse(out, f[0], f[1].trim(), f[2].trim(), f[3]);
            return;
        }
        // "BOOK C:V text": the first word with a colon between digits
        let mut at = 0;
        for w in line.split(' ') {
            if let Some((c, v)) = w.split_once(':') {
                if !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()) && v.bytes().next().is_some_and(|b| b.is_ascii_digit()) && at > 0 {
                    let book = line[..at].trim();
                    let text = line.get(at + w.len() + 1..).unwrap_or("");
                    self.place.verse(out, book, c, v, text);
                    return;
                }
            }
            at += w.len() + 1;
        }
    }
}

impl ToUsfm for Lines {
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm) {
        let mut buf = core::mem::take(&mut self.carry);
        buf.extend_from_slice(data);
        let mut start = 0;
        while let Some(p) = buf[start..].iter().position(|&c| c == b'\n') {
            let l = String::from_utf8_lossy(&buf[start..start + p]).into_owned();
            self.line(&l, out);
            start += p + 1;
        }
        if last {
            if start < buf.len() {
                let l = String::from_utf8_lossy(&buf[start..]).into_owned();
                self.line(&l, out);
            }
        } else {
            buf.drain(..start);
            self.carry = buf;
        }
    }
}

/// VPL's XML form.
#[derive(Default)]
pub struct VplXml {
    xml: Reader,
    place: Place,
    cur: Option<(String, String, String, String)>,
}

impl VplXml {
    pub fn new() -> VplXml {
        VplXml::default()
    }
}

impl ToUsfm for VplXml {
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm) {
        let mut xml = core::mem::take(&mut self.xml);
        xml.feed(data, last, &mut |e| match e {
            Ev::Start("v", a) => self.cur = Some((attr(a, "b").to_string(), attr(a, "c").to_string(), attr(a, "v").to_string(), String::new())),
            Ev::Text(t) => {
                if let Some(c) = self.cur.as_mut() {
                    c.3.push_str(t);
                }
            }
            Ev::End("v") => {
                if let Some((b, c, v, t)) = self.cur.take() {
                    self.place.verse(out, &b, &c, &v, &t);
                }
            }
            _ => {}
        });
        self.xml = xml;
    }
}
