//! Gopher (RFC 1436): `gopher://` addresses, menus and text files to a page.
//!
//! An address is `gopher://host[:port]/<type><selector>[%09<search words>]`; with no path it is
//! the host's main menu (type 1). A menu line is a type character, the text shown, a TAB, the
//! selector, a TAB, the host, a TAB, the port; a line of a single "." ends it. Info lines (`i`)
//! are text, `3` an error; `h` with a selector `URL:...` links to that address; the others link
//! to a gopher address of their type.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::doc::{escape, fold, guard_start, Doc};

/// What a gopher address asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: u16,
    /// The item's type: '1' a menu, '0' a text file, '7' a search...
    pub kind: char,
    pub selector: String,
    /// The words of a search, when the address carries them.
    pub search: Option<String>,
}

impl Target {
    /// The request line sent: the selector, a TAB and the words for a search, CR LF.
    pub fn request(&self) -> String {
        match &self.search {
            Some(q) => format!("{}\t{}\r\n", self.selector, q),
            None => format!("{}\r\n", self.selector),
        }
    }
}

fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode_into(out: &mut String, s: &str) {
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:@!$&'()*+,;=".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
}

/// The parts of a `gopher://` address; None if it is not one or has no host.
pub fn parse(u: &str) -> Option<Target> {
    let rest = u.strip_prefix("gopher://").or_else(|| {
        let p = u.find("://")?;
        u[..p].eq_ignore_ascii_case("gopher").then(|| &u[p + 3..])
    })?;
    let rest = rest.split('#').next().unwrap_or("");
    let (auth, path) = match rest.find('/') {
        Some(p) => (&rest[..p], &rest[p + 1..]),
        None => (rest, ""),
    };
    let (host, port) = match auth.rsplit_once(':') {
        Some((h, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => (h, n.parse().ok()?),
        _ => (auth, 70),
    };
    if host.is_empty() {
        return None;
    }
    let path = decode(path);
    let mut chars = path.chars();
    let kind = chars.next().unwrap_or('1');
    let after = chars.as_str();
    let (selector, search) = match after.split_once('\t') {
        Some((s, q)) => (s.to_string(), Some(q.to_string())),
        None => (after.to_string(), None),
    };
    Some(Target { host: host.to_ascii_lowercase(), port, kind, selector, search })
}

/// The address of an item: its type, selector, host and port.
pub fn url(kind: char, selector: &str, host: &str, port: u16) -> String {
    let mut out = format!("gopher://{}", host);
    if port != 70 {
        out.push_str(&format!(":{}", port));
    }
    out.push('/');
    let mut k = [0u8; 4];
    encode_into(&mut out, kind.encode_utf8(&mut k));
    encode_into(&mut out, selector);
    out
}

/// A search address: `t` with the words added.
pub fn with_search(u: &str, words: &str) -> String {
    let base = u.split("%09").next().unwrap_or(u);
    let mut out = String::from(base);
    out.push_str("%09");
    encode_into(&mut out, words);
    out
}

/// Words added to a link for items that are not pages.
fn kind_note(kind: char) -> &'static str {
    match kind {
        '7' => " (search)",
        '4' | '5' | '6' | '9' | 'g' | 'I' | 's' | 'd' | ';' => " (file)",
        '8' | 'T' => " (Telnet)",
        '2' => " (phone book)",
        _ => "",
    }
}

/// A menu's text (CR LF or LF lines) to a page.
pub fn menu_to_doc(body: &str) -> Doc {
    let mut d = Doc::default();
    let mut info: Vec<String> = Vec::new();
    let flush = |d: &mut Doc, info: &mut Vec<String>| {
        if info.iter().any(|l| !l.trim().is_empty()) {
            // trailing empty lines away, the rest joined with line breaks
            while info.last().is_some_and(|l| l.trim().is_empty()) {
                info.pop();
            }
            let start = info.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
            let lines: Vec<String> = info[start..].iter().map(|l| escape(l.trim_end())).collect();
            d.blocks.push(guard_start(&lines.join("\\\n")));
        }
        info.clear();
    };
    for line in body.lines() {
        let line = line.trim_end_matches('\r');
        if line == "." {
            break;
        }
        let mut chars = line.chars();
        let Some(kind) = chars.next() else {
            continue;
        };
        let mut f = chars.as_str().split('\t');
        let text = f.next().unwrap_or("");
        let selector = f.next().unwrap_or("");
        let host = f.next().unwrap_or("");
        let port = f.next().and_then(|p| p.trim().parse::<u16>().ok()).unwrap_or(70);
        if kind == 'i' {
            info.push(text.to_string());
            continue;
        }
        flush(&mut d, &mut info);
        if d.title.is_empty() && kind != '3' {
            if let Some(first) = d.blocks.first() {
                d.title = fold(first.split("\\\n").next().unwrap_or("").trim_start_matches('\\'));
            }
        }
        if kind == '3' {
            d.blocks.push(format!("**{}**", escape(text.trim())));
            continue;
        }
        let target = if kind == 'h' && selector.starts_with("URL:") {
            selector[4..].to_string()
        } else if kind == '8' || kind == 'T' {
            format!("telnet://{}:{}", host, port)
        } else if host.is_empty() {
            continue; // nowhere to go
        } else {
            url(kind, selector, host, port)
        };
        let n = d.link(target);
        let label = if text.trim().is_empty() { selector } else { text.trim() };
        d.blocks.push(format!("- [{}](l:{}){}", escape(label), n, kind_note(kind)));
    }
    flush(&mut d, &mut info);
    if d.title.is_empty() {
        if let Some(first) = d.blocks.first() {
            if !first.starts_with("- [") {
                d.title = fold(first.split("\\\n").next().unwrap_or("").trim_start_matches('\\'));
            }
        }
    }
    d
}

/// A text file (type 0) to a page: a line a block, its last "." line away.
pub fn text_to_doc(body: &str) -> Doc {
    let mut lines: Vec<&str> = body.lines().map(|l| l.trim_end_matches('\r')).collect();
    if let Some(p) = lines.iter().rposition(|l| *l == ".") {
        lines.truncate(p);
    }
    let mut d = Doc::default();
    for l in lines {
        // ".." at a line's start stands for "." (the dot-stuffing of RFC 1436)
        d.text(if l.starts_with("..") { &l[1..] } else { l });
    }
    if let Some(first) = d.blocks.first() {
        d.title = fold(first.trim_start_matches('\\'));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let t = parse("gopher://Gopher.Test").unwrap();
        assert_eq!((t.host.as_str(), t.port, t.kind, t.selector.as_str()), ("gopher.test", 70, '1', ""));
        assert_eq!(t.request(), "\r\n");
        let t = parse("gopher://gopher.test:7070/0/about%20me.txt").unwrap();
        assert_eq!((t.port, t.kind, t.selector.as_str()), (7070, '0', "/about me.txt"));
        let t = parse("gopher://gopher.test/7/search%09two words").unwrap();
        assert_eq!(t.search.as_deref(), Some("two words"));
        assert_eq!(t.request(), "/search\ttwo words\r\n");
        assert_eq!(url('0', "/about me.txt", "gopher.test", 70), "gopher://gopher.test/0/about%20me.txt");
        assert_eq!(url('1', "", "h", 7070), "gopher://h:7070/1");
        assert_eq!(with_search("gopher://h/7/s", "a b"), "gopher://h/7/s%09a%20b");
        assert!(parse("https://x").is_none());
        assert!(parse("gopher:///1").is_none());
    }

    #[test]
    fn menus() {
        let m = "iWelcome!\t\terror.host\t1\r\ni \t\terror.host\t1\r\niSecond line\t\te\t1\r\n\
                 0About\t/about.txt\tgopher.test\t70\r\n\
                 7Search\t/s\tgopher.test\t70\r\n\
                 hWeb\tURL:https://www.test/\tgopher.test\t70\r\n\
                 3Oops\t\terror.host\t1\r\n\
                 9Prog\t/p.bin\th\t7070\r\n.\r\nignored\r\n";
        let d = menu_to_doc(m);
        assert_eq!(d.title, "Welcome!");
        assert_eq!(d.blocks[0], format!("{}\\\n\\\n{}", escape("Welcome!"), escape("Second line")));
        assert_eq!(d.blocks[1], "- [About](l:0)");
        assert_eq!(d.links[0], "gopher://gopher.test/0/about.txt");
        assert_eq!(d.blocks[2], "- [Search](l:1) (search)");
        assert_eq!(d.links[2], "https://www.test/");
        assert_eq!(d.blocks[4], "**Oops**");
        assert_eq!(d.blocks[5], "- [Prog](l:3) (file)");
        assert_eq!(d.links[3], "gopher://h:7070/9/p.bin");
        assert_eq!(d.blocks.len(), 6);
    }

    #[test]
    fn text_files() {
        let d = text_to_doc("Title here\r\n\r\n..dotted\r\n- not a list\r\n.\r\n");
        assert_eq!(d.title, "Title here");
        assert_eq!(d.blocks, ["Title here", ".dotted", "\\- not a list"]);
    }
}
