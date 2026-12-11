//! USX (the XML form of USFM; the Digital Bible Library's bundles, a book a file) back to
//! USFM text, read in pieces: each `para`, `char` and `note` becomes its marker, `chapter`
//! and `verse` milestones their `\c` and `\v`. Figures, sidebars and the book line's
//! description are left out.

use alloc::string::String;
use alloc::vec::Vec;

use crate::emit::Usfm;
use crate::formats::ToUsfm;
use crate::xml::{attr, Ev, Reader};

#[derive(Clone, PartialEq)]
enum End {
    Nothing,
    Skip,
    Close(String),
}

#[derive(Default)]
pub struct Usx {
    xml: Reader,
    stack: Vec<End>,
    skip: u32,
}

/// A style as a marker name (letters, digits and '-').
fn style(a: &[(String, String)]) -> String {
    attr(a, "style").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

impl Usx {
    pub fn new() -> Usx {
        Usx::default()
    }

    fn start(&mut self, name: &str, a: &[(String, String)], out: &mut Usfm) -> End {
        if self.skip > 0 {
            self.skip += 1;
            return End::Skip;
        }
        let skip = |me: &mut Usx| {
            me.skip = 1;
            End::Skip
        };
        match name {
            "book" => {
                let code: String = attr(a, "code").trim().to_ascii_uppercase();
                out.book(&code, "", "", "");
                skip(self) // its text is a description
            }
            "para" => {
                let s = style(a);
                // these markers' text runs to a closing marker in USFM, which USX hasn't
                if matches!(s.as_str(), "cl" | "cp" | "cd" | "rem" | "restore") || s.is_empty() {
                    return skip(self);
                }
                out.para(&s);
                End::Nothing
            }
            "chapter" => {
                let n = attr(a, "number");
                if !n.is_empty() {
                    out.chapter(n);
                }
                End::Nothing
            }
            "verse" => {
                let n = attr(a, "number");
                if !n.is_empty() {
                    out.verse(n);
                }
                End::Nothing
            }
            "char" => {
                let s = style(a);
                if matches!(s.as_str(), "va" | "vp" | "ca" | "cp") || s.is_empty() {
                    return skip(self);
                }
                out.open(&s);
                End::Close(s)
            }
            "note" => {
                let s = style(a);
                let s = if s.is_empty() { String::from("f") } else { s };
                let caller = attr(a, "caller");
                let caller = if caller.trim().is_empty() { "+" } else { caller.trim() };
                out.open(&alloc::format!("{s} {caller}"));
                End::Close(s)
            }
            "figure" | "sidebar" | "periph" => skip(self),
            "row" => {
                out.para("m");
                End::Nothing
            }
            "cell" | "optbreak" => {
                out.text(" ");
                End::Nothing
            }
            _ => End::Nothing, // usx, table, ref, link, ms, wg ...: their text is kept
        }
    }
}

impl ToUsfm for Usx {
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm) {
        let mut xml = core::mem::take(&mut self.xml);
        xml.feed(data, last, &mut |e| match e {
            Ev::Start(n, a) => {
                let r = self.start(n, a, out);
                self.stack.push(r);
            }
            Ev::End(_) => match self.stack.pop().unwrap_or(End::Nothing) {
                End::Skip => self.skip -= 1,
                End::Close(s) => out.close(&s),
                End::Nothing => {}
            },
            Ev::Text(t) => {
                if self.skip == 0 {
                    out.text(t);
                }
            }
        });
        self.xml = xml;
    }
}
