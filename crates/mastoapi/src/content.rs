//! A post's text: the HTML that servers send (paragraphs, breaks, links, lists, quotes and a
//! little emphasis) as pieces, and those as the text view's markup or plain text.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text { text: String, bold: bool, italic: bool },
    /// Where it leads: an address, "user:ray@other.example" or "tag:birds".
    Link { text: String, to: String },
    Break,
    Para,
}

/// Japanese is drawn by the device's own font for it, which `webtext` does not count on.
fn japanese(c: char) -> bool {
    matches!(c as u32, 0x3001..=0x30FF | 0x4E00..=0x9FFF | 0xFF01..=0xFF9F)
}

fn pictograph(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE00..=0xFE0F | 0x20E3 | 0xE0020..=0xE007F) && !webtext::doc::drawn(c)
}

/// Text as the device can show it: emoji, which its fonts lack, as "[emoji]" (several in a
/// row once), the rest as `webtext` does.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut emoji = false;
    for c in s.chars() {
        if pictograph(c) {
            if !emoji && c as u32 & 0xFFF0 != 0xFE00 {
                out.push_str("[emoji]");
                emoji = true;
            }
            continue;
        }
        if c != '\u{200D}' {
            emoji = false;
        }
        let u = c as u32;
        if japanese(c) {
            out.push(c);
        } else if (0x1D400..0x1D6A4).contains(&u) {
            // letters dressed up as mathematics, popular in names: bold, script...
            let k = ((u - 0x1D400) % 52) as u8;
            out.push(if k < 26 { b'A' + k } else { b'a' + k - 26 } as char);
        } else if (0x1D7CE..0x1D800).contains(&u) {
            out.push((b'0' + ((u - 0x1D7CE) % 10) as u8) as char);
        } else {
            webtext::doc::fold_into(&mut out, c);
        }
    }
    out
}

/// What a link's address is inside the app, if it names a person or a tag.
fn target(href: &str, classes: &str, shown: &str, named: &[(String, String)]) -> String {
    if let Some((_, acct)) = named.iter().find(|(u, a)| u == href && !a.is_empty()) {
        return format!("user:{}", acct);
    }
    let tag = shown.trim().trim_start_matches('#');
    if classes.split_whitespace().any(|c| c == "hashtag") && shown.trim().starts_with('#') && !tag.is_empty() {
        return format!("tag:{}", tag);
    }
    href.to_string()
}

/// Reads the HTML. `named` gives the post's mentions (address, acct); `quoted` leaves out the
/// "RE: address" line that servers add for readers that cannot show quotes.
pub fn read(html: &str, named: &[(String, String)], quoted: bool) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let (mut bold, mut italic) = (0u32, 0u32);
    let mut link: Option<(String, String, String)> = None; // address, classes, text
    // spans open now: 0 shown, 1 hidden, 2 cut short with "..."
    let mut spans: Vec<u8> = Vec::new();
    let mut lists: Vec<Option<u32>> = Vec::new();
    let mut skipping = false;
    let mut pre = 0u32;
    let mut rest = html;
    let space = |out: &mut Vec<Piece>, p: Piece| match out.last() {
        None | Some(Piece::Para) => {}
        Some(Piece::Break) if p == Piece::Para => {
            out.pop();
            out.push(p);
        }
        _ => out.push(p),
    };
    while !rest.is_empty() {
        let lt = rest.find('<').unwrap_or(rest.len());
        if lt > 0 {
            let raw = webtext::html::entities(&rest[..lt]);
            rest = &rest[lt..];
            if skipping || spans.contains(&1) {
                continue;
            }
            if let Some(l) = link.as_mut() {
                l.2.push_str(&raw);
                continue;
            }
            for (k, line) in raw.split('\n').enumerate() {
                if k > 0 && pre > 0 {
                    space(&mut out, Piece::Break);
                }
                let mut t = plain(line);
                if pre == 0 && k > 0 {
                    t.insert(0, ' ');
                }
                if matches!(out.last(), None | Some(Piece::Para) | Some(Piece::Break)) && pre == 0 {
                    t = t.trim_start().to_string();
                }
                if !t.is_empty() {
                    out.push(Piece::Text { text: t, bold: bold > 0, italic: italic > 0 });
                }
            }
            continue;
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(gt) = tag_end(rest) else { break };
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        let closing = inner.starts_with('/');
        let body = inner.trim_start_matches('/');
        let nend = body.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(body.len());
        let name = body[..nend].to_ascii_lowercase();
        let attr = |key: &str| -> String {
            webtext::html::parse_attrs(&body[nend..]).into_iter().find(|(k, _)| k == key).map_or(String::new(), |(_, v)| v)
        };
        match (name.as_str(), closing) {
            ("p" | "div" | "blockquote" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6", _) => {
                if name == "pre" {
                    pre = if closing { pre.saturating_sub(1) } else { pre + 1 };
                }
                if name.starts_with('h') {
                    bold = if closing { bold.saturating_sub(1) } else { bold + 1 };
                }
                if closing {
                    skipping = false;
                } else if quoted && attr("class").split_whitespace().any(|c| c == "quote-inline") {
                    skipping = true;
                }
                space(&mut out, Piece::Para);
            }
            ("br", _) => match link.as_mut() {
                Some(l) => l.2.push(' '),
                None => space(&mut out, Piece::Break),
            },
            ("ul" | "ol", false) => {
                let from = attr("start").parse().unwrap_or(1);
                lists.push(if name == "ol" { Some(from) } else { None });
                space(&mut out, Piece::Break);
            }
            ("ul" | "ol", true) => {
                lists.pop();
                if lists.is_empty() {
                    space(&mut out, Piece::Para);
                }
            }
            ("li", false) => {
                space(&mut out, Piece::Break);
                let mark = match lists.last_mut() {
                    Some(Some(n)) => {
                        *n = n.saturating_add(1);
                        format!("{}. ", *n - 1)
                    }
                    _ => "\u{2022} ".to_string(),
                };
                out.push(Piece::Text { text: mark, bold: false, italic: false });
            }
            ("span", false) => {
                let c = attr("class");
                let has = |k: &str| c.split_whitespace().any(|x| x == k);
                spans.push(if has("invisible") { 1 } else if has("ellipsis") { 2 } else { 0 });
            }
            ("span", true) => {
                if spans.pop() == Some(2) && !spans.contains(&1) {
                    if let Some(l) = link.as_mut() {
                        l.2.push_str("...");
                    }
                }
            }
            ("a", false) => link = Some((attr("href"), attr("class"), String::new())),
            ("a", true) => {
                if let Some((href, classes, shown)) = link.take() {
                    if skipping {
                        continue;
                    }
                    let text = plain(shown.trim());
                    let to = target(&href, &classes, &shown, named);
                    if !text.is_empty() {
                        out.push(Piece::Link { text, to });
                    }
                }
            }
            ("strong" | "b", _) => bold = if closing { bold.saturating_sub(1) } else { bold + 1 },
            ("em" | "i", _) => italic = if closing { italic.saturating_sub(1) } else { italic + 1 },
            _ => {}
        }
    }
    while matches!(out.last(), Some(Piece::Para) | Some(Piece::Break)) {
        out.pop();
    }
    out
}

/// The '>' that ends a tag, not one inside a quoted value.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = 0u8;
    for (i, &c) in s.as_bytes().iter().enumerate() {
        match c {
            b'"' | b'\'' if quote == 0 => quote = c,
            c if quote != 0 && c == quote => quote = 0,
            b'>' if quote == 0 => return Some(i),
            _ => {}
        }
    }
    s.find('>')
}

/// Text with the text view's marks shown as they are. (The text is already as the device
/// shows it.)
pub fn escape(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '[' | ']' | '{' | '}' | '_' | '`') {
            s.push('\\');
        }
        s.push(if c == '\n' { ' ' } else { c });
    }
    s
}

/// A link of the text view, or just the text when the address is too long for one.
pub fn link(text: &str, to: &str) -> String {
    let to = to.replace('(', "%28").replace(')', "%29").replace([' ', '\n'], "%20");
    if to.is_empty() || to.len() > 900 {
        return escape(text);
    }
    format!("[{}]({})", escape(text), to)
}

/// A line that starts like a block's mark (a heading, a list, a quote) is kept as text.
fn guard(line: &str) -> String {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if line.starts_with(['#', '>', '-', '+', ':']) {
        format!("\\{}", line)
    } else if digits > 0 && line[digits..].starts_with(['.', ')']) {
        format!("{}\\{}", &line[..digits], &line[digits..])
    } else {
        line.to_string()
    }
}

/// The pieces as the text view's markup, one block: lines joined with its line break. At most `max` characters; the flag says whether
/// some were left out.
pub fn to_markup(pieces: &[Piece], max: usize) -> (String, bool) {
    let mut lines: Vec<String> = Vec::from([String::new()]);
    let mut left = max;
    let mut cut = false;
    for p in pieces {
        if left == 0 {
            cut = true;
            break;
        }
        let last = lines.len() - 1;
        match p {
            Piece::Break | Piece::Para => lines.push(String::new()),
            Piece::Text { text, bold, italic } => {
                let n = text.chars().count();
                let t: String = if n > left {
                    cut = true;
                    let t: String = text.chars().take(left).collect();
                    // not in the middle of a word
                    t.rfind(' ').map_or(t.clone(), |e| t[..e].to_string())
                } else {
                    text.clone()
                };
                left = left.saturating_sub(n);
                let e = escape(&t);
                let e = if *bold && !e.trim().is_empty() { format!("**{}**", e) } else { e };
                lines[last].push_str(&if *italic && !e.trim().is_empty() { format!("{{i|{}}}", e) } else { e });
                if cut {
                    break;
                }
            }
            Piece::Link { text, to } => {
                left = left.saturating_sub(text.chars().count());
                lines[last].push_str(&link(text, to));
            }
        }
    }
    let shown: Vec<String> = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| guard(l.trim())).collect();
    (shown.join("\\\n"), cut)
}

pub fn to_plain(pieces: &[Piece]) -> String {
    let mut s = String::new();
    for p in pieces {
        match p {
            Piece::Text { text, .. } => s.push_str(text),
            // an address in full, since its text is cut short
            Piece::Link { text, to } => s.push_str(if to.starts_with("http") && text.ends_with("...") { to } else { text }),
            Piece::Break => s.push('\n'),
            Piece::Para => s.push_str("\n\n"),
        }
    }
    s
}
