//! Zefania XML (`XMLBIBLE`, a common download format) to USFM text, read in pieces:
//! books by number (1-66) or, past those, by name; chapters; a verse a line; headings
//! (`CAPTION`); footnotes (`NOTE`, `REMARK`); red text (`STYLE` coloured red) as the
//! words of Jesus. Cross-references (`XREF`), prologues and pictures are left out.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::emit::{code_for, number_code, other_code, Usfm};
use crate::formats::ToUsfm;
use crate::xml::{attr, Ev, Reader};

#[derive(Clone, Copy, PartialEq)]
enum End {
    Nothing,
    Skip,
    Note,
    Red,
    Caption,
    Verse,
}

#[derive(Default)]
pub struct Zefania {
    xml: Reader,
    stack: Vec<End>,
    skip: u32,
    in_chapter: bool,
    in_verse: bool,
    in_note: u32,
    red: u32,
}

/// Whether a `STYLE` element's look is red.
fn is_red(a: &[(String, String)]) -> bool {
    let css = attr(a, "css").to_ascii_lowercase().replace(' ', "");
    let fs = attr(a, "fs").to_ascii_lowercase();
    css.contains("color:#ff0000") || css.contains("color:#f00;") || css.ends_with("color:#f00") || css.contains("color:red") || fs == "x-red" || attr(a, "id") == "x-red"
}

impl Zefania {
    pub fn new() -> Zefania {
        Zefania::default()
    }

    fn start(&mut self, name: &str, a: &[(String, String)], out: &mut Usfm) -> End {
        if self.skip > 0 {
            self.skip += 1;
            return End::Skip;
        }
        let n = name.to_ascii_uppercase();
        match n.as_str() {
            "INFORMATION" | "XREF" | "PROLOG" | "MEDIA" => {
                self.skip = 1;
                End::Skip
            }
            "BIBLEBOOK" | "BOOK" => {
                let num: u32 = attr(a, "bnumber").trim().parse().unwrap_or(0);
                let (bname, bsname) = (attr(a, "bname"), attr(a, "bsname"));
                let code = (if num <= 66 { number_code(num) } else { None })
                    .or_else(|| code_for(bname))
                    .or_else(|| code_for(bsname))
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| other_code(num, bname));
                out.book(&code, bname, bname, bsname);
                self.in_chapter = false;
                End::Nothing
            }
            "CHAPTER" => {
                out.chapter(attr(a, "cnumber"));
                self.in_chapter = true;
                End::Nothing
            }
            "CAPTION" if self.in_chapter && !self.in_verse => {
                out.para("s1");
                End::Caption
            }
            "VERS" | "VERSE" if self.in_chapter => {
                let v = attr(a, "vnumber");
                if v.is_empty() {
                    self.skip = 1;
                    return End::Skip;
                }
                out.para("m");
                out.verse(v);
                self.in_verse = true;
                End::Verse
            }
            "NOTE" | "REMARK" if self.in_verse && self.in_note == 0 => {
                self.in_note += 1;
                out.open("f +");
                End::Note
            }
            "STYLE" if self.in_verse && self.in_note == 0 && is_red(a) => {
                if self.red == 0 {
                    out.open("wj");
                }
                self.red += 1;
                End::Red
            }
            "BR" => {
                out.text(" ");
                End::Nothing
            }
            _ => End::Nothing,
        }
    }

    fn end(&mut self, out: &mut Usfm) {
        match self.stack.pop().unwrap_or(End::Nothing) {
            End::Skip => self.skip -= 1,
            End::Note => {
                self.in_note -= 1;
                out.close("f");
            }
            End::Red => {
                self.red -= 1;
                if self.red == 0 {
                    out.close("wj");
                }
            }
            End::Verse => {
                self.in_verse = false;
                if self.red > 0 {
                    out.close("wj");
                    self.red = 0;
                }
            }
            End::Caption | End::Nothing => {}
        }
    }
}

impl ToUsfm for Zefania {
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm) {
        let mut xml = core::mem::take(&mut self.xml);
        xml.feed(data, last, &mut |e| match e {
            Ev::Start(n, a) => {
                let r = self.start(n, a, out);
                self.stack.push(r);
            }
            Ev::End(_) => self.end(out),
            Ev::Text(t) => {
                let in_caption = self.stack.last() == Some(&End::Caption) || self.stack.contains(&End::Caption);
                if self.skip == 0 && (self.in_verse || in_caption) {
                    out.text(t);
                }
            }
        });
        self.xml = xml;
    }
}
