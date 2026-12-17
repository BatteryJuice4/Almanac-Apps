//! RSS 2.0, RSS 1.0 (RDF) and Atom feeds: their title and items, each item's id, title,
//! link, date and body (HTML, to be shown with `html::to_doc`). Our own small XML reader:
//! names are matched without their namespace prefix; CDATA, character references and
//! Atom's inline XHTML are handled. Also finds a page's feed (`<link rel="alternate">`).
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{date, html, url};

/// The most items read from one feed.
pub const ITEMS_MAX: usize = 300;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub link: String,
    /// Seconds since 1970, UTC.
    pub date: Option<i64>,
    pub html: String,
    /// A podcast's file: RSS `<enclosure>` or Atom `<link rel="enclosure">` (the first one).
    pub enclosure: Option<Enclosure>,
    /// Its length in seconds (`<itunes:duration>`: seconds, M:S or H:M:S), when given.
    pub duration: Option<u32>,
}

/// An item's attached file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Enclosure {
    /// Its address, resolved against the feed's.
    pub url: String,
    /// Its MIME type ("audio/mpeg"), "" when not given.
    pub kind: String,
    /// Its size in bytes, 0 when not given.
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct Feed {
    pub title: String,
    pub link: String,
    pub items: Vec<Item>,
}

enum Tok<'a> {
    Start(&'a str, Vec<(String, String)>, bool), // local name, attributes, self-closed
    End(&'a str),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The next token of `s` from `*i`.
fn next<'a>(s: &'a str, i: &mut usize) -> Option<Tok<'a>> {
    loop {
        let rest = s.get(*i..)?;
        if rest.is_empty() {
            return None;
        }
        if !rest.starts_with('<') {
            let end = rest.find('<').unwrap_or(rest.len());
            *i += end;
            return Some(Tok::Text(html::entities(&rest[..end])));
        }
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let end = r.find("]]>").unwrap_or(r.len());
            *i += 9 + end + 3.min(r.len() - end);
            return Some(Tok::Text(r[..end].to_string()));
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            *i += 4 + r.find("-->").map_or(r.len(), |e| e + 3);
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            *i += rest.find('>').map_or(rest.len(), |e| e + 1);
            continue;
        }
        let end = rest.find('>')?;
        let inner = &rest[1..end];
        *i += end + 1;
        if let Some(n) = inner.strip_prefix('/') {
            return Some(Tok::End(local(n.trim())));
        }
        let closed = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let ne = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        return Some(Tok::Start(local(&inner[..ne]), html::parse_attrs(&inner[ne..]), closed));
    }
}

fn attr<'a>(a: &'a [(String, String)], n: &str) -> Option<&'a str> {
    a.iter().find(|(k, _)| local(k) == n).map(|(_, v)| v.as_str())
}

/// Text with any tags taken away and spaces joined (titles).
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    html::entities(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The feed in `xml` (from address `base`), or None if it is not one.
pub fn parse(xml: &str, base: &str) -> Option<Feed> {
    let mut f = Feed::default();
    let mut stack: Vec<&str> = Vec::new();
    let mut item: Option<Item> = None;
    let mut content = String::new(); // the item's fuller body (content:encoded, Atom content)
    let mut text = String::new();
    let mut capture: Option<(usize, String)> = None; // Atom XHTML: depth, HTML so far
    let mut text_type = String::new();
    let mut kind = "";
    let mut i = 0;
    while let Some(t) = next(xml, &mut i) {
        if let Some((depth, ref mut h)) = capture {
            match t {
                Tok::Start(n, a, closed) => {
                    h.push('<');
                    h.push_str(n);
                    for (k, v) in &a {
                        h.push_str(&format!(" {}=\"{}\"", k, v.replace('"', "&quot;")));
                    }
                    h.push_str(if closed { "/>" } else { ">" });
                    if !closed {
                        stack.push(n);
                    }
                }
                Tok::End(n) => {
                    if stack.len() == depth {
                        let h = core::mem::take(h);
                        capture = None;
                        text = h;
                        // fall through to the element's end below
                        stack.pop();
                        end_element(n, &mut f, &mut item, &mut content, &mut text, &text_type, &stack, base);
                        continue;
                    }
                    h.push_str(&format!("</{}>", n));
                    stack.pop();
                }
                Tok::Text(s) => h.push_str(&escape_html(&s)),
            }
            continue;
        }
        match t {
            Tok::Start(n, a, closed) => {
                if kind.is_empty() {
                    kind = match n {
                        "rss" | "RDF" | "channel" => "rss",
                        "feed" => "atom",
                        _ => return None,
                    };
                }
                text.clear();
                match n {
                    "item" | "entry" => {
                        item = Some(Item::default());
                        content.clear();
                    }
                    "enclosure" if attr(&a, "url").is_some() => {
                        if let Some(it) = item.as_mut().filter(|it| it.enclosure.is_none()) {
                            it.enclosure = Some(enclosure(base, attr(&a, "url"), &a));
                        }
                    }
                    "link" if attr(&a, "rel") == Some("enclosure") && attr(&a, "href").is_some() => {
                        if let Some(it) = item.as_mut().filter(|it| it.enclosure.is_none()) {
                            it.enclosure = Some(enclosure(base, attr(&a, "href"), &a));
                        }
                    }
                    "link" if attr(&a, "href").is_some() => {
                        let rel = attr(&a, "rel").unwrap_or("alternate");
                        if rel == "alternate" {
                            let href = url::resolve(base, attr(&a, "href").unwrap_or(""));
                            match item.as_mut() {
                                Some(it) if it.link.is_empty() => it.link = href,
                                None if f.link.is_empty() && stack.last() == Some(&"feed") => f.link = href,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                text_type = attr(&a, "type").unwrap_or("").to_string();
                if !closed {
                    stack.push(n);
                    if text_type == "xhtml" && matches!(n, "content" | "summary" | "title") {
                        capture = Some((stack.len(), String::new()));
                    }
                }
            }
            Tok::Text(s) => text.push_str(&s),
            Tok::End(n) => {
                if stack.last() == Some(&n) {
                    stack.pop();
                } else if let Some(p) = stack.iter().rposition(|x| *x == n) {
                    stack.truncate(p);
                }
                end_element(n, &mut f, &mut item, &mut content, &mut text, &text_type, &stack, base);
                text_type.clear();
            }
        }
        if f.items.len() >= ITEMS_MAX {
            break;
        }
    }
    if kind.is_empty() {
        return None;
    }
    f.title = crate::doc::fold(&f.title);
    Some(f)
}

#[allow(clippy::too_many_arguments)]
fn end_element(
    n: &str,
    f: &mut Feed,
    item: &mut Option<Item>,
    content: &mut String,
    text: &mut String,
    text_type: &str,
    stack: &[&str],
    base: &str,
) {
    let parent = stack.last().copied().unwrap_or("");
    let body = if text_type == "text" { escape_html(text.trim()) } else { text.trim().to_string() };
    if let Some(it) = item.as_mut() {
        match n {
            "item" | "entry" => {
                let mut it = item.take().unwrap();
                if !content.is_empty() {
                    it.html = core::mem::take(content);
                }
                if it.id.is_empty() {
                    it.id = if it.link.is_empty() { format!("{}|{}", it.title, it.date.unwrap_or(0)) } else { it.link.clone() };
                }
                f.items.push(it);
            }
            "title" if matches!(parent, "item" | "entry") => it.title = crate::doc::fold(&plain(&body)),
            "link" if matches!(parent, "item" | "entry") && it.link.is_empty() && !text.trim().is_empty() => {
                it.link = url::resolve(base, text.trim())
            }
            "guid" | "id" if matches!(parent, "item" | "entry") => it.id = text.trim().to_string(),
            "pubDate" | "date" | "published" | "issued" => {
                if let Some(d) = date::parse(text) {
                    it.date = Some(d);
                }
            }
            "updated" | "modified" if it.date.is_none() => it.date = date::parse(text),
            "description" | "summary" if matches!(parent, "item" | "entry") => it.html = body,
            "encoded" | "content" if matches!(parent, "item" | "entry") => *content = body,
            "duration" if matches!(parent, "item" | "entry") => it.duration = duration(text.trim()),
            _ => {}
        }
    } else {
        match n {
            "title" if matches!(parent, "channel" | "feed") && f.title.is_empty() => f.title = plain(&body),
            "link" if parent == "channel" && f.link.is_empty() && !text.trim().is_empty() => {
                f.link = url::resolve(base, text.trim())
            }
            _ => {}
        }
    }
    text.clear();
}

fn enclosure(base: &str, href: Option<&str>, a: &[(String, String)]) -> Enclosure {
    Enclosure {
        url: url::resolve(base, href.unwrap_or("").trim()),
        kind: attr(a, "type").unwrap_or("").trim().to_string(),
        bytes: attr(a, "length").and_then(|l| l.trim().parse().ok()).unwrap_or(0),
    }
}

/// `<itunes:duration>`: "3600", "59:30" or "1:02:03" (seconds).
fn duration(s: &str) -> Option<u32> {
    let mut total: u32 = 0;
    let mut parts = 0;
    for p in s.split(':') {
        let v: u32 = p.trim().split('.').next()?.parse().ok()?;
        total = total.checked_mul(60)?.checked_add(v)?;
        parts += 1;
    }
    if parts == 0 || parts > 3 {
        None
    } else {
        Some(total)
    }
}

/// A web page's feed address (its first `<link rel="alternate">` of an RSS or Atom type).
pub fn discover(page: &str, base: &str) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<link") {
        let start = from + p + 5;
        let end = start + lower[start..].find('>')?;
        let a = html::parse_attrs(&page[start..end]);
        let get = |n: &str| a.iter().find(|(k, _)| k == n).map(|(_, v)| v.to_ascii_lowercase());
        let rel = get("rel").unwrap_or_default();
        let ty = get("type").unwrap_or_default();
        if rel.split_whitespace().any(|r| r == "alternate") && (ty.contains("rss+xml") || ty.contains("atom+xml")) {
            if let Some((_, h)) = a.iter().find(|(k, _)| k == "href") {
                return Some(url::resolve(base, h));
            }
        }
        from = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/">
<channel><title>Hedge &amp; Field</title><link>https://www.test/</link>
<item><title>Winter wrens</title><link>/wrens.html</link><guid isPermaLink="false">w1</guid>
<pubDate>Wed, 09 Dec 2026 10:00:00 GMT</pubDate>
<description>&lt;p&gt;Short.&lt;/p&gt;</description>
<content:encoded><![CDATA[<p>Long <b>body</b>.</p>]]></content:encoded></item>
<item><title><![CDATA[Haws & hips]]></title><link>https://www.test/haws</link>
<description>Plain text</description></item>
</channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom">
<title type="text">Atom Notes</title><link href="https://www.test/atom/"/>
<link rel="self" href="https://www.test/atom.xml"/>
<entry><title type="html">A &lt;i&gt;first&lt;/i&gt; entry</title>
<link rel="alternate" href="first.html"/><id>tag:test,2026:1</id>
<updated>2026-12-08T09:00:00Z</updated><published>2026-12-07T09:00:00+01:00</published>
<content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p>Hello <a href="x.html">there</a> &amp; all.</p></div></content>
</entry>
<entry><title>Text</title><id>2</id><summary type="text">1 &lt; 2</summary></entry>
</feed>"#;

    #[test]
    fn rss() {
        let f = parse(RSS, "https://www.test/feed.xml").unwrap();
        assert_eq!(f.title, "Hedge & Field");
        assert_eq!(f.link, "https://www.test/");
        assert_eq!(f.items.len(), 2);
        let a = &f.items[0];
        assert_eq!(a.title, "Winter wrens");
        assert_eq!(a.link, "https://www.test/wrens.html");
        assert_eq!(a.id, "w1");
        assert_eq!(a.date, Some(1796810400));
        assert_eq!(a.html, "<p>Long <b>body</b>.</p>");
        let b = &f.items[1];
        assert_eq!(b.title, "Haws & hips");
        assert_eq!(b.id, "https://www.test/haws");
        assert_eq!(b.html, "Plain text");
    }

    #[test]
    fn atom() {
        let f = parse(ATOM, "https://www.test/atom.xml").unwrap();
        assert_eq!(f.title, "Atom Notes");
        assert_eq!(f.link, "https://www.test/atom/");
        assert_eq!(f.items.len(), 2);
        let a = &f.items[0];
        assert_eq!(a.title, "A first entry");
        assert_eq!(a.link, "https://www.test/first.html");
        assert_eq!(a.id, "tag:test,2026:1");
        assert_eq!(a.date, Some(1796630400)); // published (2026-12-07T08:00Z) wins
        assert!(a.html.contains("<p>Hello <a href=\"x.html\">there</a> &amp; all.</p>"), "{}", a.html);
        assert_eq!(f.items[1].html, "1 &lt; 2");
    }

    #[test]
    fn rdf_and_not_a_feed() {
        let rdf = r#"<rdf:RDF xmlns:rdf="r" xmlns="http://purl.org/rss/1.0/" xmlns:dc="d">
<channel><title>RDF feed</title></channel>
<item rdf:about="https://www.test/1"><title>One</title><link>https://www.test/1</link>
<dc:date>2026-12-09T10:00:00Z</dc:date></item></rdf:RDF>"#;
        let f = parse(rdf, "https://www.test/").unwrap();
        assert_eq!(f.title, "RDF feed");
        assert_eq!(f.items[0].date, Some(1796810400));
        assert!(parse("<html><body>no</body></html>", "https://www.test/").is_none());
        assert!(parse("just text", "https://www.test/").is_none());
    }

    #[test]
    fn discovering() {
        let page = r#"<html><head><link rel="stylesheet" href="s.css">
<LINK REL="alternate" TYPE="application/rss+xml" HREF="/feed.xml" title="x"></head></html>"#;
        assert_eq!(discover(page, "https://www.test/blog/").as_deref(), Some("https://www.test/feed.xml"));
        assert_eq!(discover("<html></html>", "https://www.test/"), None);
    }

    #[test]
    fn podcasts() {
        let rss = r#"<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel><title>Field Notes</title>
<item><title>One</title><guid>e1</guid>
<enclosure url="/audio/one.mp3" length="1234567" type="audio/mpeg"/>
<enclosure url="/audio/other.mp3" type="audio/mpeg"/>
<itunes:duration>1:02:03</itunes:duration></item>
<item><title>Two</title><guid>e2</guid><itunes:duration>59:30</itunes:duration></item>
<item><title>Three</title><guid>e3</guid><itunes:duration>bad</itunes:duration></item>
</channel></rss>"#;
        let f = parse(rss, "https://pod.test/feed.xml").unwrap();
        let e = f.items[0].enclosure.as_ref().unwrap();
        assert_eq!(e.url, "https://pod.test/audio/one.mp3");
        assert_eq!(e.kind, "audio/mpeg");
        assert_eq!(e.bytes, 1234567);
        assert_eq!(f.items[0].duration, Some(3723));
        assert_eq!(f.items[1].enclosure, None);
        assert_eq!(f.items[1].duration, Some(3570));
        assert_eq!(f.items[2].duration, None);
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>A</title>
<entry><title>E</title><id>1</id><link rel="alternate" href="page.html"/>
<link rel="enclosure" type="audio/ogg" href="e.opus" length="99"/></entry></feed>"#;
        let f = parse(atom, "https://pod.test/a/").unwrap();
        let it = &f.items[0];
        assert_eq!(it.link, "https://pod.test/a/page.html");
        assert_eq!(it.enclosure.as_ref().unwrap().url, "https://pod.test/a/e.opus");
        assert_eq!(it.enclosure.as_ref().unwrap().bytes, 99);
    }
}
