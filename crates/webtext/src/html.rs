//! HTML to a page, our own small converter: no CSS, no scripts, no layout. It keeps what
//! reads well as text: the title, headings, paragraphs, lists, quotes, bold, links,
//! preformatted text, rules, tables a row a line (cells between " | "), images' alt
//! text. Scripts, styles, forms' fields and embedded things are left out.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::doc::{escape_into, fold, guard_start, Doc};
use crate::url;

/// Windows-1252's 0x80..0x9F (ISO-8859-1 labels mean it in practice).
const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039,
    0x152, 0x8D, 0x17D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178,
];

fn charset_in(s: &str) -> Option<String> {
    let l = s.to_ascii_lowercase();
    let p = l.find("charset=")? + 8;
    let v: String = l[p..]
        .trim_start_matches(['"', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

/// The body as text: UTF-8 unless the Content-Type or a <meta> says a Latin-1 family
/// charset.
pub fn decode(body: &[u8], content_type: &str) -> String {
    let cs = charset_in(content_type).or_else(|| {
        let head = &body[..body.len().min(2048)];
        charset_in(&String::from_utf8_lossy(head))
    });
    let latin = matches!(
        cs.as_deref(),
        Some("iso-8859-1" | "latin1" | "latin-1" | "windows-1252" | "cp1252" | "iso-8859-15" | "us-ascii" | "ascii")
    );
    if !latin {
        return String::from_utf8_lossy(body).into_owned();
    }
    body.iter()
        .map(|&b| match b {
            0x80..=0x9F => char::from_u32(CP1252[(b - 0x80) as usize] as u32).unwrap_or('?'),
            b => b as char,
        })
        .collect()
}

const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{A0}"),
    ("copy", "\u{A9}"), ("reg", "\u{AE}"), ("trade", "\u{2122}"), ("hellip", "\u{2026}"),
    ("mdash", "\u{2014}"), ("ndash", "\u{2013}"), ("lsquo", "\u{2018}"), ("rsquo", "\u{2019}"),
    ("ldquo", "\u{201C}"), ("rdquo", "\u{201D}"), ("sbquo", "\u{201A}"), ("bdquo", "\u{201E}"),
    ("laquo", "\u{AB}"), ("raquo", "\u{BB}"), ("bull", "\u{2022}"), ("middot", "\u{B7}"),
    ("deg", "\u{B0}"), ("times", "\u{D7}"), ("divide", "\u{F7}"), ("plusmn", "\u{B1}"),
    ("frac12", "\u{BD}"), ("frac14", "\u{BC}"), ("frac34", "\u{BE}"), ("euro", "\u{20AC}"),
    ("pound", "\u{A3}"), ("yen", "\u{A5}"), ("cent", "\u{A2}"), ("sect", "\u{A7}"),
    ("para", "\u{B6}"), ("shy", "\u{AD}"), ("larr", "\u{2190}"), ("rarr", "\u{2192}"),
    ("le", "\u{2264}"), ("ge", "\u{2265}"), ("ne", "\u{2260}"), ("minus", "\u{2212}"),
    ("prime", "\u{2032}"), ("Prime", "\u{2033}"), ("thinsp", "\u{2009}"), ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"), ("zwnj", ""), ("zwj", ""), ("lrm", ""), ("rlm", ""),
    ("iexcl", "\u{A1}"), ("iquest", "\u{BF}"), ("szlig", "\u{DF}"), ("auml", "\u{E4}"),
    ("ouml", "\u{F6}"), ("uuml", "\u{FC}"), ("Auml", "\u{C4}"), ("Ouml", "\u{D6}"),
    ("Uuml", "\u{DC}"), ("eacute", "\u{E9}"), ("egrave", "\u{E8}"), ("ecirc", "\u{EA}"),
    ("aacute", "\u{E1}"), ("agrave", "\u{E0}"), ("acirc", "\u{E2}"), ("iacute", "\u{ED}"),
    ("oacute", "\u{F3}"), ("uacute", "\u{FA}"), ("ntilde", "\u{F1}"), ("ccedil", "\u{E7}"),
    ("Eacute", "\u{C9}"), ("aring", "\u{E5}"), ("oslash", "\u{F8}"), ("aelig", "\u{E6}"),
];

/// Character references in `s` replaced.
pub fn entities(s: &str) -> String {
    if !s.contains('&') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '#')).map(|e| e + 1);
        let (name, after) = match end {
            Some(e) if e > 1 && e <= 12 => {
                let semi = rest[e..].starts_with(';');
                (&rest[1..e], &rest[e + usize::from(semi)..])
            }
            None if rest.len() > 1 && rest.len() <= 12 => (&rest[1..], ""),
            _ => {
                out.push('&');
                rest = &rest[1..];
                continue;
            }
        };
        let num = if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok()
        } else if let Some(d) = name.strip_prefix('#') {
            d.parse::<u32>().ok()
        } else {
            None
        };
        if let Some(n) = num {
            let n = if (0x80..0xA0).contains(&n) { CP1252[(n - 0x80) as usize] as u32 } else { n };
            out.push(char::from_u32(n).unwrap_or('?'));
            rest = after;
        } else if let Some((_, v)) = ENTITIES.iter().find(|(k, _)| *k == name) {
            out.push_str(v);
            rest = after;
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// Elements whose contents are left out.
fn skipped(t: &str) -> bool {
    matches!(
        t,
        "script" | "style" | "template" | "svg" | "math" | "iframe" | "object" | "select"
            | "textarea" | "canvas" | "audio" | "video" | "map" | "head"
    )
}

/// Elements that end a paragraph where they start and end.
fn block(t: &str) -> bool {
    matches!(
        t,
        "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside"
            | "form" | "fieldset" | "figure" | "figcaption" | "address" | "center" | "details"
            | "summary" | "dl" | "dd" | "table" | "thead" | "tbody" | "tfoot" | "caption"
            | "legend" | "body" | "html" | "noscript" | "hgroup" | "menu"
    )
}

struct Conv {
    base: String,
    d: Doc,
    line: String,
    space: bool,
    skip: Vec<String>,
    pre: u32,
    bold: u32,
    bold_shown: bool,
    link: Option<(usize, usize)>, // link number, where its '[' is in line
    reopen_link: Option<usize>,
    heading: u8,
    quote: u32,
    lists: Vec<(bool, u32)>,
    marker: Option<String>,
    cell: u32,
    title: String,
}

impl Conv {
    fn push_text(&mut self, s: &str) {
        if !self.skip.is_empty() {
            return;
        }
        if self.pre > 0 {
            let mut first = true;
            for part in s.split('\n') {
                if !first {
                    self.flush();
                }
                first = false;
                self.open_pending();
                escape_into(&mut self.line, part.trim_end_matches('\r'));
            }
            return;
        }
        for c in s.chars() {
            if c.is_whitespace() && c != '\u{A0}' {
                self.space = true;
                continue;
            }
            self.open_pending();
            if self.space && !self.line.is_empty() && !self.line.ends_with([' ', '[']) {
                self.line.push(' ');
            }
            self.space = false;
            let mut b = [0u8; 4];
            escape_into(&mut self.line, c.encode_utf8(&mut b));
        }
    }

    /// Bold and a link that a paragraph break cut, opened again before the next text.
    fn open_pending(&mut self) {
        if let Some(n) = self.reopen_link.take() {
            self.link = Some((n, self.line.len()));
            self.line.push('[');
        }
        if self.bold > 0 && !self.bold_shown && self.link.is_none() {
            if self.space && !self.line.is_empty() && !self.line.ends_with(' ') {
                self.line.push(' ');
                self.space = false;
            }
            self.line.push_str("**");
            self.bold_shown = true;
        }
    }

    fn bold_on(&mut self) {
        self.bold += 1;
    }

    fn bold_off(&mut self) {
        if self.bold == 0 {
            return;
        }
        self.bold -= 1;
        if self.bold == 0 && self.bold_shown {
            if self.line.ends_with("**") && self.line.len() >= 2 {
                let l = self.line.len();
                self.line.truncate(l - 2); // nothing between: no marks
            } else {
                self.line.push_str("**");
            }
            self.bold_shown = false;
        }
    }

    fn close_link(&mut self) {
        if let Some((n, at)) = self.link.take() {
            let text = self.line[at + 1..].trim();
            if text.is_empty() {
                self.line.truncate(at);
            } else {
                while self.line.ends_with(' ') {
                    self.line.pop();
                }
                self.line.push_str(&format!("](l:{})", n));
            }
        }
    }

    fn flush(&mut self) {
        if self.link.is_some() {
            let n = self.link.unwrap().0;
            self.close_link();
            self.reopen_link = Some(n);
        }
        if self.bold_shown {
            self.line.push_str("**");
            self.bold_shown = false;
        }
        let t = self.line.trim();
        if !t.is_empty() && t != "****" {
            let mut b = String::new();
            for _ in 0..self.quote.min(1) {
                b.push_str("> ");
            }
            if self.heading > 0 {
                b.push_str(if self.heading == 1 { "# " } else { "## " });
                b.push_str(t);
            } else if let Some(m) = self.marker.take() {
                b.push_str(&m);
                b.push_str(t);
            } else if b.is_empty() {
                b = guard_start(t);
            } else {
                b.push_str(t);
            }
            self.d.blocks.push(b);
        }
        self.line.clear();
        self.space = false;
    }

    fn start(&mut self, t: &str, attrs: &[(String, String)]) {
        if t == "body" {
            self.skip.retain(|s| s != "head");
        }
        if !self.skip.is_empty() || skipped(t) {
            if skipped(t) && !matches!(t, "img") {
                self.skip.push(String::from(t));
            }
            return;
        }
        match t {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = if t == "h1" { 1 } else { 2 };
            }
            "ul" | "ol" => {
                self.flush();
                let start = attr(attrs, "start").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                self.lists.push((t == "ol", start));
            }
            "li" => {
                self.flush();
                let m = match self.lists.last_mut() {
                    Some((true, n)) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    _ => String::from("- "),
                };
                self.marker = Some(m);
            }
            "dt" => {
                self.flush();
                self.bold_on();
            }
            "blockquote" => {
                self.flush();
                self.quote += 1;
            }
            "pre" => {
                self.flush();
                self.pre += 1;
            }
            "br" => self.flush(),
            "hr" => {
                self.flush();
                self.d.blocks.push(String::from("---"));
            }
            "tr" => {
                self.flush();
                self.cell = 0;
            }
            "td" | "th" => {
                if self.cell > 0 {
                    self.space = false;
                    self.line.push_str(" | ");
                }
                self.cell += 1;
                if t == "th" {
                    self.bold_on();
                }
            }
            "b" | "strong" => self.bold_on(),
            "a" => {
                self.close_link();
                self.reopen_link = None;
                let href = attr(attrs, "href").unwrap_or("").trim();
                let sch = url::scheme(href);
                let ok = !href.is_empty()
                    && !href.starts_with('#')
                    && !matches!(sch.as_deref(), Some("javascript" | "mailto" | "tel" | "data"));
                if ok {
                    let n = self.d.link(url::resolve(&self.base, href));
                    if self.space && !self.line.is_empty() && !self.line.ends_with(' ') {
                        self.line.push(' ');
                        self.space = false;
                    }
                    if self.bold_shown {
                        self.line.push_str("**");
                        self.bold_shown = false;
                    }
                    self.link = Some((n, self.line.len()));
                    self.line.push('[');
                }
            }
            "img" => {
                let alt = attr(attrs, "alt").unwrap_or("").trim();
                if !alt.is_empty() {
                    if self.link.is_some() {
                        self.push_text(alt);
                    } else {
                        self.push_text(&format!(" [{}] ", alt));
                    }
                }
            }
            "base" => {
                if let Some(h) = attr(attrs, "href") {
                    self.base = url::resolve(&self.base, h);
                }
            }
            t if block(t) => self.flush(),
            _ => {}
        }
    }

    fn end(&mut self, t: &str) {
        if let Some(i) = self.skip.iter().rposition(|s| s == t) {
            self.skip.truncate(i);
            return;
        }
        if !self.skip.is_empty() {
            return;
        }
        match t {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = 0;
            }
            "ul" | "ol" => {
                self.flush();
                self.lists.pop();
            }
            "li" => self.flush(),
            "dt" => {
                self.bold_off();
                self.flush();
            }
            "blockquote" => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            "pre" => {
                self.flush();
                self.pre = self.pre.saturating_sub(1);
            }
            "tr" => self.flush(),
            "th" => self.bold_off(),
            "b" | "strong" => self.bold_off(),
            "a" => {
                self.close_link();
                self.reopen_link = None;
            }
            t if block(t) => self.flush(),
            _ => {}
        }
    }
}

pub fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let ns = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        if ns == i {
            i += 1;
            continue;
        }
        let name = s[ns..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vs = i + 1;
                i = vs;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                value = entities(&s[vs..i]);
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = entities(&s[vs..i]);
            }
        }
        if out.len() < 16 {
            out.push((name, value));
        }
    }
    out
}

/// Where `</name` starts in s (any case), or s's length.
fn find_end_tag(s: &str, name: &str) -> usize {
    let b = s.as_bytes();
    let n = name.len();
    let mut i = 0;
    while i + 2 + n <= b.len() {
        if b[i] == b'<' && b[i + 1] == b'/' && s.is_char_boundary(i + 2 + n) && s[i + 2..i + 2 + n].eq_ignore_ascii_case(name) {
            return i;
        }
        i += 1;
    }
    b.len()
}

/// `html` (from `base`) as a page.
pub fn to_doc(base: &str, html: &str) -> Doc {
    let mut c = Conv {
        base: String::from(base),
        d: Doc::default(),
        line: String::new(),
        space: false,
        skip: Vec::new(),
        pre: 0,
        bold: 0,
        bold_shown: false,
        link: None,
        reopen_link: None,
        heading: 0,
        quote: 0,
        lists: Vec::new(),
        marker: None,
        cell: 0,
        title: String::new(),
    };
    let mut rest = html;
    while !rest.is_empty() {
        let lt = match rest.find('<') {
            Some(p) => p,
            None => {
                c.push_text(&entities(rest));
                break;
            }
        };
        if lt > 0 {
            c.push_text(&entities(&rest[..lt]));
        }
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        let b = rest.as_bytes();
        let closing = b.len() > 1 && b[1] == b'/';
        let ns = if closing { 2 } else { 1 };
        if b.len() <= ns || !(b[ns].is_ascii_alphabetic() || b[1] == b'!' || b[1] == b'?') {
            c.push_text("<");
            rest = &rest[1..];
            continue;
        }
        // the tag's end, past quoted values
        let mut i = ns;
        let mut q = 0u8;
        while i < b.len() {
            match b[i] {
                b'"' | b'\'' if q == 0 => q = b[i],
                x if x == q => q = 0,
                b'>' if q == 0 => break,
                _ => {}
            }
            i += 1;
        }
        let inner = &rest[ns..i.min(rest.len())];
        rest = if i < rest.len() { &rest[i + 1..] } else { "" };
        if b[1] == b'!' || b[1] == b'?' {
            continue;
        }
        let name_end = inner.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(inner.len());
        let name = inner[..name_end].to_ascii_lowercase();
        if closing {
            c.end(&name);
            continue;
        }
        let attrs = parse_attrs(&inner[name_end..]);
        if matches!(name.as_str(), "script" | "style" | "textarea" | "title" | "xmp") {
            let e = find_end_tag(rest, &name);
            if name == "title" && c.title.is_empty() {
                c.title = entities(&rest[..e]).split_whitespace().collect::<Vec<_>>().join(" ");
            } else if name == "xmp" {
                c.pre += 1;
                c.push_text(&rest[..e]);
                c.flush();
                c.pre -= 1;
            }
            rest = &rest[e..];
            if let Some(gt) = rest.find('>') {
                rest = &rest[gt + 1..];
            }
            continue;
        }
        c.start(&name, &attrs);
        if inner.ends_with('/') && skipped(&name) {
            c.end(&name);
        }
    }
    c.flush();
    c.d.title = fold(&c.title);
    if c.d.title.is_empty() {
        if let Some(h) = c.d.blocks.iter().find(|b| b.starts_with("# ")) {
            c.d.title = String::from(h[2..].trim());
        }
    }
    c.d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converting() {
        assert_eq!(entities("a &amp; b &lt;c&gt; &#x41;&#66; &eacute; &bogus; &"), "a & b <c> AB \u{E9} &bogus; &");
        let d = to_doc(
            "https://www.test/a/",
            "<title>T&ndash;1</title><script>x()</script><h1>Head</h1><p>One  <b>two</b>\n<a href='b.html'>link</a></p>\
             <ul><li>i [1]</li></ul><ol start=4><li>four</li></ol><table><tr><th>A</th><td>b</td></tr></table>\
             <p># not a heading</p><p><a href='#top'>top</a> <a href='mailto:x'>m</a></p>",
        );
        assert_eq!(d.title, "T\u{2013}1"); // the en dash kept: the fonts draw it
        assert_eq!(d.links, ["https://www.test/a/b.html"]);
        assert_eq!(
            d.blocks,
            ["# Head", "One **two** [link](l:0)", "- i \\[1\\]", "4. four", "**A** | b", "\\# not a heading", "top m"]
        );
        assert_eq!(decode(b"caf\xe9", "text/html; charset=ISO-8859-1"), "caf\u{E9}");
    }
}
