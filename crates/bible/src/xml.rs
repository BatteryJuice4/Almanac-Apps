//! A small streaming XML reader for translation files (OSIS, Zefania, USX, VPL's XML):
//! fed pieces of a file of any size, it hands out start tags, end tags and text as they
//! are complete, keeping only an unfinished tag or text run between pieces. No DTDs or
//! namespaces (a prefix is dropped from names: `osis:verse` is `verse`); entities are
//! the five standard ones and numeric references. Latin-1 / Windows-1252 files are read
//! when their declaration says so; UTF-16 isn't.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What the reader found.
#[derive(Debug, PartialEq)]
pub enum Ev<'a> {
    /// A start tag and its attributes (an empty element gives `Start` then `End`).
    Start(&'a str, &'a [(String, String)]),
    End(&'a str),
    Text(&'a str),
}

/// A run of text with no tag in it longer than this is handed out unfinished.
const LONG_TEXT: usize = 256 * 1024;

#[derive(Default)]
pub struct Reader {
    carry: Vec<u8>,
    started: bool,
    latin1: bool,
    attrs: Vec<(String, String)>,
}

impl Reader {
    pub fn new() -> Reader {
        Reader::default()
    }

    /// Reads a piece; `last` for the file's end (anything unfinished is then dropped).
    pub fn feed(&mut self, data: &[u8], last: bool, f: &mut dyn FnMut(Ev)) {
        let mut buf = core::mem::take(&mut self.carry);
        if !self.started {
            // the file's start: wait for its byte-order mark and declaration to be whole
            buf.extend_from_slice(data);
            let head = buf.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&buf);
            let decl_end = head.windows(2).position(|w| w == b"?>");
            let waiting = buf.len() < 3 && b"\xef\xbb\xbf".starts_with(&buf) || head.starts_with(b"<?") && decl_end.is_none() && head.len() < 512 || head.len() < 5 && b"<?xml".starts_with(head);
            if waiting && !last {
                self.carry = buf;
                return;
            }
            self.started = true;
            let d: Vec<u8> = head.to_vec();
            if let Some(end) = decl_end {
                let decl = String::from_utf8_lossy(&d[..end]).to_ascii_lowercase();
                self.latin1 = decl.starts_with("<?xml") && (decl.contains("iso-8859-1") || decl.contains("latin1") || decl.contains("windows-1252") || decl.contains("cp1252"));
            }
            buf = Vec::new();
            self.push(&mut buf, &d);
        } else {
            self.push(&mut buf, data);
        }
        let mut i = 0;
        while i < buf.len() {
            if buf[i] == b'<' {
                match self.tag(&buf, i, f) {
                    Some(next) => i = next,
                    None => {
                        if last {
                            i = buf.len();
                        }
                        break; // unfinished: wait for more
                    }
                }
            } else {
                let end = buf[i..].iter().position(|&c| c == b'<').map(|p| i + p);
                let stop = match end {
                    Some(e) => e,
                    None if last => buf.len(),
                    None if buf.len() - i > LONG_TEXT => {
                        // a long run: hand out all but an unfinished character
                        let mut e = buf.len();
                        while e > i && buf[e - 1] & 0xC0 == 0x80 {
                            e -= 1;
                        }
                        if e > i && buf[e - 1] >= 0xC0 {
                            e -= 1;
                        }
                        // and an unfinished entity
                        if let Some(a) = buf[i..e].iter().rposition(|&c| c == b'&') {
                            if !buf[i + a..e].contains(&b';') {
                                e = i + a;
                            }
                        }
                        e
                    }
                    None => break,
                };
                if stop > i {
                    let t = unescape(&String::from_utf8_lossy(&buf[i..stop]));
                    f(Ev::Text(&t));
                }
                i = stop;
            }
        }
        if i < buf.len() && !last {
            buf.drain(..i);
            self.carry = buf;
        }
    }

    fn push(&self, buf: &mut Vec<u8>, data: &[u8]) {
        if self.latin1 {
            for &b in data {
                let c = match b {
                    0x80..=0x9F => cp1252(b),
                    _ => b as char,
                };
                let mut tmp = [0u8; 4];
                buf.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
            }
        } else {
            buf.extend_from_slice(data);
        }
    }

    /// The tag at `at`; where reading goes on, or `None` if it isn't finished in `buf`.
    fn tag(&mut self, buf: &[u8], at: usize, f: &mut dyn FnMut(Ev)) -> Option<usize> {
        let rest = &buf[at..];
        let find = |pat: &[u8], from: usize| rest.get(from..)?.windows(pat.len()).position(|w| w == pat).map(|p| at + from + p + pat.len());
        if rest.starts_with(b"<!--") {
            return find(b"-->", 4);
        }
        if rest.starts_with(b"<![CDATA[") {
            let end = find(b"]]>", 9)?;
            let t = String::from_utf8_lossy(&buf[at + 9..end - 3]).into_owned();
            f(Ev::Text(&t));
            return Some(end);
        }
        if rest.len() < 9 && (b"<!--".starts_with(rest) || b"<![CDATA[".starts_with(rest)) {
            return None;
        }
        if rest.starts_with(b"<?") {
            return find(b"?>", 2);
        }
        if rest.starts_with(b"<!") {
            // a DOCTYPE, perhaps with an internal subset in [ ]
            let mut depth = 0;
            for (k, &c) in rest.iter().enumerate() {
                match c {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => return Some(at + k + 1),
                    _ => {}
                }
            }
            return None;
        }
        // a start or end tag: up to the '>' outside quotes
        let mut quote = 0u8;
        let mut end = None;
        for (k, &c) in rest.iter().enumerate().skip(1) {
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                end = Some(k);
                break;
            }
        }
        let end = end?;
        let inner = String::from_utf8_lossy(&rest[1..end]);
        let inner = inner.trim();
        if let Some(name) = inner.strip_prefix('/') {
            f(Ev::End(local(name.trim())));
            return Some(at + end + 1);
        }
        let (inner, empty) = match inner.strip_suffix('/') {
            Some(s) => (s, true),
            None => (inner, false),
        };
        let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
        let name = local(&inner[..name_end]).to_string();
        self.attrs.clear();
        parse_attrs(&inner[name_end..], &mut self.attrs);
        f(Ev::Start(&name, &self.attrs));
        if empty {
            f(Ev::End(&name));
        }
        Some(at + end + 1)
    }
}

/// A name without its namespace prefix.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn parse_attrs(s: &str, out: &mut Vec<(String, String)>) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let ns = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &s[ns..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if !name.is_empty() {
                out.push((name.to_string(), String::new()));
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let (vs, ve);
        if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
            let q = b[i];
            vs = i + 1;
            i = vs;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            ve = i;
            i += 1;
        } else {
            vs = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            ve = i;
        }
        // xml:lang keeps its prefix; other names lose theirs
        let key = if name.starts_with("xml:") { name } else { local(name) };
        out.push((key.to_string(), unescape(&s[vs..ve.min(s.len())])));
    }
}

/// An attribute's value, or "".
pub fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> &'a str {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str()).unwrap_or("")
}

/// Text with entities replaced.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(semi) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => {
                let n = if let Some(h) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                    u32::from_str_radix(h, 16).ok()
                } else if let Some(d) = ent.strip_prefix('#') {
                    d.parse().ok()
                } else {
                    None
                };
                n.and_then(char::from_u32)
            }
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Windows-1252's characters in 0x80-0x9F (Latin-1's control codes).
fn cp1252(b: u8) -> char {
    const T: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    char::from_u32(T[(b - 0x80) as usize] as u32).unwrap_or('?')
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn events(pieces: &[&[u8]]) -> Vec<String> {
        let mut r = Reader::new();
        let mut out = Vec::new();
        let mut text = String::new();
        for (k, p) in pieces.iter().enumerate() {
            r.feed(p, k + 1 == pieces.len(), &mut |e| match e {
                Ev::Text(t) => text.push_str(t),
                Ev::Start(n, a) => {
                    if !text.is_empty() {
                        out.push(format!("'{}'", core::mem::take(&mut text)));
                    }
                    let a: Vec<String> = a.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    out.push(format!("<{n} {}>", a.join(" ")));
                }
                Ev::End(n) => {
                    if !text.is_empty() {
                        out.push(format!("'{}'", core::mem::take(&mut text)));
                    }
                    out.push(format!("</{n}>"));
                }
            });
        }
        out
    }

    #[test]
    fn tags_text_and_entities() {
        let src = b"\xef\xbb\xbf<?xml version='1.0'?><!DOCTYPE x [<!ENTITY a 'b'>]><!-- c > d --><osis:a x=\"1 &amp; 2\" xml:lang='en'>Tom &amp; Jerry&#8217;s <b/><![CDATA[<raw>]]></osis:a>";
        let want = ["<a x=1 & 2 xml:lang=en>", "'Tom & Jerry\u{2019}s '", "<b >", "</b>", "'<raw>'", "</a>"];
        assert_eq!(events(&[src]), want);
        // the same in pieces of every size
        for n in 1..src.len() {
            let pieces: Vec<&[u8]> = src.chunks(n).collect();
            assert_eq!(events(&pieces), want, "pieces of {n}");
        }
    }

    #[test]
    fn latin1() {
        let src = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>Gr\xfc\xdfe \x93x\x94</a>";
        assert_eq!(events(&[src]), ["<a >", "'Gr\u{fc}\u{df}e \u{201c}x\u{201d}'", "</a>"]);
    }

    #[test]
    fn quoted_gt_in_attribute() {
        assert_eq!(events(&[b"<a t='x>y'>z</a>"]), ["<a t=x>y>", "'z'", "</a>"]);
    }
}
