//! OSIS XML (CrossWire's and many Bible societies' files) to USFM text, read in pieces.
//! Both styles are taken: verses and chapters as containers (`<verse osisID>text</verse>`)
//! or as milestones (`<verse sID/>text<verse eID/>`), and books found from the verses'
//! IDs when a file has no book divisions. Kept: paragraphs (`p`, `milestone x-p`),
//! poetry (`l level`), headings (`title`), psalm titles, the words of Jesus (`q
//! who="Jesus"`) and footnotes; cross-references, introductions and the header are left
//! out. Files with no paragraphs at all get a verse a line.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::emit::{osis_code, osis_label, other_code, Usfm};
use crate::formats::ToUsfm;
use crate::xml::{attr, Ev, Reader};

#[derive(Clone, Copy, PartialEq)]
enum End {
    Nothing,
    /// Leaving a skipped element.
    Skip,
    Close(&'static str),
    /// A heading ended: the text after it goes back into a paragraph.
    Reopen,
    /// A book's main title ended (its name).
    BookName,
}

#[derive(Default)]
pub struct Osis {
    xml: Reader,
    stack: Vec<End>,
    skip: u32,
    book: String,
    chapter: String,
    /// The book's name being read, and its short form.
    name: Option<String>,
    short: String,
    /// Any paragraph markup seen in the file so far.
    paras: bool,
    /// The last paragraph marker written, to reopen after a heading.
    block: &'static str,
    in_note: u32,
    red: u32,
    /// Whether this book has had a chapter (its titles before one are its names).
    had_chapter: bool,
    /// The book's name from its titles (several "main" titles are joined), written at its
    /// first chapter, and whether its milestones gave the names already.
    title: String,
    has_short: bool,
    has_long: bool,
    /// Milestone quotes of Jesus still open, by their sID.
    red_ids: Vec<String>,
}

impl Osis {
    pub fn new() -> Osis {
        Osis { block: "p", ..Default::default() }
    }

    fn start_book(&mut self, out: &mut Usfm, id: &str) {
        let code = osis_code(id).map(|c| c.to_string()).unwrap_or_else(|| other_code(0, id));
        if code == self.book {
            return;
        }
        self.close_red(out);
        self.book = code.clone();
        self.chapter.clear();
        self.had_chapter = false;
        self.title.clear();
        self.short.clear();
        self.has_short = false;
        self.has_long = false;
        out.book(&code, "", "", "");
    }

    fn start_chapter(&mut self, out: &mut Usfm, n: &str) {
        if n.is_empty() || n == self.chapter {
            return;
        }
        self.close_red(out);
        if !self.had_chapter {
            self.names(out);
        }
        self.chapter = n.to_string();
        self.had_chapter = true;
        out.chapter(n);
    }

    /// The book and chapter from an ID such as "Gen.1.1", when they change.
    fn place(&mut self, out: &mut Usfm, id: &str) {
        let first = id.split_whitespace().next().unwrap_or("");
        let mut parts = first.split('.');
        let (Some(b), Some(c)) = (parts.next(), parts.next()) else { return };
        let code = osis_code(b).map(|c| c.to_string()).unwrap_or_else(|| other_code(0, b));
        if code != self.book {
            self.start_book(out, b);
        }
        if c.chars().all(|ch| ch.is_ascii_digit()) {
            self.start_chapter(out, c);
        }
    }

    fn close_red(&mut self, out: &mut Usfm) {
        if self.red > 0 {
            out.close("wj");
            self.red = 0;
        }
        self.red_ids.clear();
    }

    fn less_red(&mut self, out: &mut Usfm) {
        if self.red > 0 {
            self.red -= 1;
            if self.red == 0 {
                out.close("wj");
            }
        }
    }

    /// The book's names from its titles, before its first chapter.
    fn names(&mut self, out: &mut Usfm) {
        let name = self.title.split_whitespace().collect::<Vec<_>>().join(" ").replace('\\', "/");
        let short = core::mem::take(&mut self.short).replace('\\', "/");
        self.title.clear();
        if name.is_empty() && short.is_empty() {
            return;
        }
        if !self.has_long && !name.is_empty() {
            out.para(&alloc::format!("toc1 {}", name));
        }
        if !self.has_short {
            // a long title ("The Gospel According to St. Matthew") isn't a name for the
            // book list: a known book's English short name is
            let long = name.split_whitespace().count() > 3;
            let s = match (short.is_empty(), crate::books::known(&self.book)) {
                (false, _) => short,
                (true, Some((_, k))) if long => k.short.to_string(),
                _ => name.clone(),
            };
            out.para(&alloc::format!("h {}", s));
            out.para(&alloc::format!("toc2 {}", s));
        }
    }

    fn para(&mut self, out: &mut Usfm, m: &'static str) {
        if self.chapter.is_empty() {
            return;
        }
        self.paras = true;
        self.block = m;
        out.para(m);
    }

    fn start(&mut self, name: &str, a: &[(String, String)], out: &mut Usfm) -> End {
        if self.skip > 0 {
            self.skip += 1;
            return End::Skip;
        }
        let skip = |me: &mut Osis| {
            me.skip = 1;
            End::Skip
        };
        let ty = attr(a, "type");
        match name {
            "header" | "figure" | "index" => skip(self),
            "div" => match ty {
                "book" => {
                    self.start_book(out, attr(a, "osisID"));
                    End::Nothing
                }
                "introduction" | "preface" | "coverPage" | "titlePage" | "glossary" | "index" | "colophon" | "front" | "back" | "outline" | "concordance" => skip(self),
                _ => End::Nothing,
            },
            "chapter" => {
                if !attr(a, "eID").is_empty() {
                    return End::Nothing;
                }
                let id = if attr(a, "osisID").is_empty() { attr(a, "osisRef") } else { attr(a, "osisID") };
                let id = if id.is_empty() { attr(a, "sID") } else { id };
                let mut parts = id.split('.');
                if let (Some(_), Some(_)) = (parts.next(), parts.next()) {
                    self.place(out, id);
                } else if !attr(a, "n").is_empty() {
                    let n = attr(a, "n").to_string();
                    self.start_chapter(out, &n);
                }
                End::Nothing
            }
            "verse" => {
                let id = attr(a, "osisID");
                if id.is_empty() && !attr(a, "eID").is_empty() {
                    return End::Nothing; // a milestone's end
                }
                if !id.is_empty() {
                    self.place(out, id);
                }
                if self.chapter.is_empty() {
                    return End::Nothing;
                }
                let label = osis_label(id).filter(|l| !l.is_empty()).unwrap_or_else(|| attr(a, "n").to_string());
                if label.is_empty() {
                    return End::Nothing;
                }
                if !self.paras {
                    out.para("m");
                }
                out.verse(&label);
                End::Nothing
            }
            "p" => {
                if self.in_note > 0 {
                    return End::Nothing;
                }
                let m = match ty {
                    "x-ms" | "x-mt" => {
                        if !self.chapter.is_empty() {
                            out.para("ms");
                        }
                        return End::Reopen;
                    }
                    "x-noindent" | "x-nb" | "x-m" => "m",
                    "x-indented" | "x-pi" => "pi",
                    _ => "p",
                };
                self.para(out, m);
                End::Nothing
            }
            "l" => {
                if self.in_note > 0 || !attr(a, "eID").is_empty() {
                    return End::Nothing;
                }
                let m = match attr(a, "level") {
                    _ if ty == "selah" => "qr",
                    "2" => "q2",
                    "3" | "4" => "q3",
                    _ => "q1",
                };
                self.para(out, m);
                End::Nothing
            }
            "item" => {
                self.para(out, "li");
                End::Nothing
            }
            "row" => {
                self.para(out, "m");
                End::Nothing
            }
            "speaker" => {
                if self.chapter.is_empty() {
                    return End::Nothing;
                }
                out.para("sp");
                End::Reopen
            }
            "milestone" => {
                // a book's names as USFM gave them (`x-usfm-h`, `x-usfm-toc1`...)
                if let Some(m) = ty.strip_prefix("x-usfm-") {
                    let n = attr(a, "n").replace('\\', "/");
                    if !self.had_chapter && !self.book.is_empty() && !n.trim().is_empty() && matches!(m, "h" | "toc1" | "toc2" | "toc3") {
                        out.para(&alloc::format!("{m} {}", n.trim()));
                        self.has_short |= m == "h" || m == "toc2";
                        self.has_long |= m == "toc1";
                    }
                    return End::Nothing;
                }
                if ty == "x-p" || ty == "x-extra-p" || attr(a, "marker") == "¶" {
                    self.para(out, "p");
                } else if ty == "line" && self.in_note == 0 {
                    out.text(" ");
                }
                End::Nothing
            }
            "lb" | "cell" => {
                out.text(" ");
                End::Nothing
            }
            "title" => {
                if self.in_note > 0 {
                    return End::Nothing;
                }
                if ty == "chapter" || ty == "runningHead" {
                    return skip(self);
                }
                if !self.had_chapter {
                    if !self.book.is_empty() && (ty == "main" || ty.is_empty()) {
                        self.name = Some(String::new());
                        if self.short.is_empty() {
                            self.short = attr(a, "short").to_string();
                        }
                        return End::BookName;
                    }
                    return skip(self);
                }
                let m = match ty {
                    "psalm" => "d",
                    "acrostic" => "qa",
                    "parallel" | "scope" => "r",
                    "sub" => "s2",
                    _ if attr(a, "canonical") == "true" && self.book == "PSA" => "d",
                    _ => "s1",
                };
                out.para(m);
                End::Reopen
            }
            "note" => {
                if ty == "crossReference" || self.in_note > 0 || self.chapter.is_empty() {
                    return skip(self);
                }
                self.in_note += 1;
                out.open("f +");
                End::Close("f")
            }
            "transChange" if ty == "added" && self.in_note == 0 && !self.chapter.is_empty() => {
                out.open("add"); // the KJV's supplied words: italic
                End::Close("add")
            }
            "q" => {
                let eid = attr(a, "eID");
                if !eid.is_empty() {
                    // a milestone's end names its start, not who spoke
                    if let Some(p) = self.red_ids.iter().position(|x| x == eid) {
                        self.red_ids.remove(p);
                        self.less_red(out);
                    }
                    return End::Nothing;
                }
                if attr(a, "who") != "Jesus" || self.in_note > 0 || self.chapter.is_empty() {
                    return End::Nothing;
                }
                if self.red == 0 {
                    out.open("wj");
                }
                self.red += 1;
                let sid = attr(a, "sID");
                if sid.is_empty() {
                    End::Close("wj")
                } else {
                    self.red_ids.push(sid.to_string());
                    End::Nothing
                }
            }
            _ => End::Nothing,
        }
    }

    fn end(&mut self, out: &mut Usfm) {
        match self.stack.pop().unwrap_or(End::Nothing) {
            End::Skip => self.skip = self.skip.saturating_sub(1),
            End::Close("f") => {
                self.in_note -= 1;
                out.close("f");
            }
            End::Close(_) => self.less_red(out),
            End::Reopen => {
                if self.paras {
                    let b = self.block;
                    self.para(out, b);
                } else if !self.chapter.is_empty() {
                    out.para("m");
                }
            }
            End::BookName => {
                let t = self.name.take().unwrap_or_default();
                if !t.trim().is_empty() {
                    if !self.title.is_empty() {
                        self.title.push(' ');
                    }
                    self.title.push_str(t.trim());
                }
            }
            End::Nothing => {}
        }
    }

    fn text(&mut self, t: &str, out: &mut Usfm) {
        if self.skip > 0 {
            return;
        }
        if let Some(n) = self.name.as_mut() {
            if self.stack.contains(&End::BookName) {
                n.push_str(t);
                return;
            }
        }
        if self.chapter.is_empty() {
            return;
        }
        out.text(t);
    }
}

impl ToUsfm for Osis {
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm) {
        let mut xml = core::mem::take(&mut self.xml);
        xml.feed(data, last, &mut |e| match e {
            Ev::Start(n, a) => {
                let r = self.start(n, a, out);
                self.stack.push(r);
            }
            Ev::End(_) => self.end(out),
            Ev::Text(t) => self.text(t, out),
        });
        self.xml = xml;
        if last {
            self.close_red(out);
        }
    }
}
