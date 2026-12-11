//! The source formats a translation can be imported from, told apart by a file's name and
//! first bytes, and what a file says about itself (title, language, copyright). USFM is
//! read straight by `usfm.rs`; the others are turned into USFM text as they are read
//! (`ToUsfm`), so every format goes through the same parser and file writer.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::emit::Usfm;
use crate::xml::{attr, Ev, Reader};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A book a file (`.usfm`, `.sfm`, `.ptx`).
    Usfm,
    /// A book a file (`.usx`).
    Usx,
    /// The rest hold any number of books, usually a whole Bible.
    Osis,
    Zefania,
    VplXml,
    Vpl,
    Tab,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Usfm => "USFM",
            Kind::Usx => "USX",
            Kind::Osis => "OSIS",
            Kind::Zefania => "Zefania",
            Kind::VplXml | Kind::Vpl => "VPL",
            Kind::Tab => "tab-separated",
        }
    }

    /// Whether a file holds one book that `usfm.rs` reads as it is.
    pub fn is_usfm(self) -> bool {
        self == Kind::Usfm
    }
}

/// Reads a format and writes USFM text, a piece at a time.
pub trait ToUsfm {
    /// `last` for the file's end.
    fn feed(&mut self, data: &[u8], last: bool, out: &mut Usfm);
}

pub fn converter(kind: Kind) -> Box<dyn ToUsfm> {
    match kind {
        Kind::Osis => Box::new(crate::osis::Osis::new()),
        Kind::Zefania => Box::new(crate::zefania::Zefania::new()),
        Kind::Usx | Kind::Usfm => Box::new(crate::usx::Usx::new()),
        Kind::VplXml => Box::new(crate::vpl::VplXml::new()),
        Kind::Vpl => Box::new(crate::vpl::Lines::new(false)),
        Kind::Tab => Box::new(crate::vpl::Lines::new(true)),
    }
}

fn ext(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// What a file is, from its name and first few KB; `None` if it isn't a source.
pub fn kind_of(name: &str, start: &[u8]) -> Option<Kind> {
    let e = ext(name);
    let s = String::from_utf8_lossy(&start[..start.len().min(8192)]);
    let low = s.to_ascii_lowercase();
    match e.as_str() {
        "usfm" | "sfm" | "ptx" => Some(Kind::Usfm),
        "usx" => Some(Kind::Usx),
        "xml" | "osis" | "zef" => {
            if low.contains("<osis") || low.contains("<osis:osis") {
                Some(Kind::Osis)
            } else if low.contains("<xmlbible") {
                Some(Kind::Zefania)
            } else if low.contains("<usx") {
                Some(Kind::Usx)
            } else if low.contains("<versefile") || low.contains("<v b=") {
                Some(Kind::VplXml)
            } else {
                None
            }
        }
        "txt" | "vpl" | "tsv" | "tab" => {
            let lines: Vec<&str> = s.lines().map(|l| l.trim_start_matches('\u{feff}')).filter(|l| !l.trim().is_empty() && !l.starts_with('#')).take(6).collect();
            if lines.is_empty() {
                return None;
            }
            let tabbed = lines.iter().filter(|l| l.matches('\t').count() >= 3).count();
            if tabbed * 2 > lines.len() {
                return Some(Kind::Tab);
            }
            let vpl = lines.iter().filter(|l| vpl_line(l)).count();
            (vpl * 2 > lines.len()).then_some(Kind::Vpl)
        }
        _ => None,
    }
}

/// Whether a line looks like "BOOK C:V text".
fn vpl_line(l: &str) -> bool {
    let mut words = l.split(' ');
    let Some(first) = words.next() else { return false };
    if first.is_empty() {
        return false;
    }
    // the book may be two words ("1 John")
    words.take(2).any(|w| match w.split_once(':') {
        Some((c, v)) => !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()) && v.bytes().next().is_some_and(|b| b.is_ascii_digit()),
        None => false,
    })
}

/// What a file says about its translation (any may be empty).
#[derive(Default, Debug, Clone, PartialEq)]
pub struct About {
    pub title: String,
    pub abbr: String,
    pub lang: String,
    pub copyright: String,
}

impl About {
    fn merge(&mut self, o: About) {
        for (a, b) in [(&mut self.title, o.title), (&mut self.abbr, o.abbr), (&mut self.lang, o.lang), (&mut self.copyright, o.copyright)] {
            if a.is_empty() {
                *a = b;
            }
        }
    }
}

/// A language as a short tag: ISO 639-2/3 codes some files give ("ENG", "ger") become
/// the two-letter ones where there are.
pub fn lang_tag(s: &str) -> String {
    let t = s.trim().to_ascii_lowercase().replace('_', "-");
    const MAP: &[(&str, &str)] = &[
        ("eng", "en"), ("deu", "de"), ("ger", "de"), ("rus", "ru"), ("spa", "es"), ("fra", "fr"), ("fre", "fr"), ("ita", "it"), ("por", "pt"),
        ("nld", "nl"), ("dut", "nl"), ("ell", "el"), ("gre", "el"), ("ukr", "uk"), ("pol", "pl"), ("ces", "cs"), ("cze", "cs"), ("hun", "hu"),
        ("fin", "fi"), ("swe", "sv"), ("nor", "no"), ("nob", "nb"), ("dan", "da"), ("heb", "he"), ("lat", "la"), ("ron", "ro"), ("rum", "ro"),
        ("bul", "bg"), ("srp", "sr"), ("hrv", "hr"), ("slk", "sk"), ("slo", "sk"), ("slv", "sl"), ("tur", "tr"), ("ara", "ar"), ("zho", "zh"),
        ("chi", "zh"), ("jpn", "ja"), ("kor", "ko"), ("vie", "vi"), ("tgl", "tl"), ("swa", "sw"), ("afr", "af"), ("ind", "id"),
    ];
    let (head, rest) = t.split_once('-').unwrap_or((t.as_str(), ""));
    let head = MAP.iter().find(|(k, _)| *k == head).map(|(_, v)| *v).unwrap_or(head);
    if rest.is_empty() {
        head.to_string()
    } else {
        alloc::format!("{head}-{rest}")
    }
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a source's first few KB say about it: OSIS's header, Zefania's `INFORMATION`, a
/// DBL bundle's `metadata.xml`.
pub fn about(kind: Option<Kind>, name: &str, start: &[u8]) -> About {
    let base = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    let mut a = About::default();
    let dbl = base == "metadata.xml";
    if !dbl && !matches!(kind, Some(Kind::Osis) | Some(Kind::Zefania)) {
        return a;
    }
    let mut r = Reader::new();
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    r.feed(start, true, &mut |e| match e {
        Ev::Start(n, at) => {
            if n == "osisText" {
                a.lang = lang_tag(attr(at, "xml:lang"));
            }
            if n.eq_ignore_ascii_case("XMLBIBLE") && a.title.is_empty() {
                a.title = clean(attr(at, "biblename"));
            }
            path.push(n.to_string());
            text.clear();
        }
        Ev::Text(t) => text.push_str(t),
        Ev::End(n) => {
            let t = clean(&text);
            let parent = path.len().checked_sub(2).map(|i| path[i].as_str()).unwrap_or("");
            if !t.is_empty() {
                let set = |f: &mut String, v: &str| {
                    if f.is_empty() {
                        *f = v.to_string();
                    }
                };
                match (parent, n) {
                    // OSIS: the first <work> is the translation's
                    ("work", "title") => set(&mut a.title, &t),
                    ("work", "rights") => set(&mut a.copyright, &t),
                    ("work", "language") => set(&mut a.lang, &lang_tag(&t)),
                    ("work", "identifier") if a.abbr.is_empty() && t.len() <= 8 => set(&mut a.abbr, &t.to_ascii_uppercase()),
                    // Zefania
                    ("INFORMATION", "title") => a.title = t.clone(),
                    ("INFORMATION", "identifier") if t.len() <= 8 => set(&mut a.abbr, &t),
                    ("INFORMATION", "language") => set(&mut a.lang, &lang_tag(&t)),
                    ("INFORMATION", "rights") => set(&mut a.copyright, &t),
                    // DBL metadata
                    ("identification", "name") | ("identification", "nameLocal") => set(&mut a.title, &t),
                    ("identification", "abbreviationLocal") | ("identification", "abbreviation") => set(&mut a.abbr, &t),
                    ("language", "iso") | ("language", "ldml") => set(&mut a.lang, &lang_tag(&t)),
                    ("statement", "p") | ("statementContent", "p") | ("copyright", "statement") | ("copyright", "fullStatement") => set(&mut a.copyright, &t),
                    _ => {}
                }
            }
            path.pop();
            text.clear();
        }
    });
    a
}

/// What several sources say, the first that says each thing winning.
pub fn about_all(list: impl IntoIterator<Item = About>) -> About {
    let mut a = About::default();
    for o in list {
        a.merge(o);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_of("a.usfm", b""), Some(Kind::Usfm));
        assert_eq!(kind_of("GEN.usx", b"<usx>"), Some(Kind::Usx));
        assert_eq!(kind_of("kjv.xml", b"<?xml version='1.0'?><osis xmlns='x'>"), Some(Kind::Osis));
        assert_eq!(kind_of("kjv.xml", b"<XMLBIBLE biblename='KJV'>"), Some(Kind::Zefania));
        assert_eq!(kind_of("x_vpl.xml", b"<verseFile>\n<v b=\"GEN\" c=\"1\" v=\"1\">"), Some(Kind::VplXml));
        assert_eq!(kind_of("x_vpl.txt", b"GEN 1:1 In the beginning\nGEN 1:2 And\n"), Some(Kind::Vpl));
        assert_eq!(kind_of("x.txt", b"1 John 1:1 That which\n1 John 1:2 For\n"), Some(Kind::Vpl));
        assert_eq!(kind_of("x.tsv", b"Book\tChapter\tVerse\tText\nGen\t1\t1\tIn\n"), Some(Kind::Tab));
        assert_eq!(kind_of("notes.txt", b"not a source"), None);
        assert_eq!(kind_of("metadata.xml", b"<DBLMetadata>"), None);
    }

    #[test]
    fn abouts() {
        let osis = b"<osis><osisText xml:lang='en'><header><work osisWork='kjv'><title>King James Version</title><identifier type='OSIS'>kjv</identifier><rights>Public Domain</rights></work></header>";
        let a = about(Some(Kind::Osis), "kjv.xml", osis);
        assert_eq!(a, About { title: "King James Version".into(), abbr: "KJV".into(), lang: "en".into(), copyright: "Public Domain".into() });
        let zef = b"<XMLBIBLE biblename='KJV+'><INFORMATION><title>King James</title><identifier>KJV</identifier><language>ENG</language><rights>\n</rights></INFORMATION>";
        let a = about(Some(Kind::Zefania), "k.xml", zef);
        assert_eq!(a, About { title: "King James".into(), abbr: "KJV".into(), lang: "en".into(), copyright: String::new() });
        let dbl = b"<DBLMetadata><identification><name>World English Bible</name><abbreviationLocal>WEB</abbreviationLocal></identification><language><iso>eng</iso></language><copyright><fullStatement><statementContent><p>Public domain</p></statementContent></fullStatement></copyright></DBLMetadata>";
        let a = about(None, "release/metadata.xml", dbl);
        assert_eq!((a.title.as_str(), a.abbr.as_str(), a.lang.as_str()), ("World English Bible", "WEB", "en"));
        assert_eq!(lang_tag("ger"), "de");
        assert_eq!(lang_tag("pt_BR"), "pt-br");
    }
}
