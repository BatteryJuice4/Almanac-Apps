//! Kiwix's pages made ready for a small text screen, before the HTML converter sees them:
//! the pictures of "mini" and "nopic" files are placeholders (`data:` addresses) saying their
//! caption again, the main page of a selection is a grid of cards (a link around a picture
//! and a title), reference marks lead to notes the text view can't jump to, and an article
//! opens with its infobox (a table of facts) before its first words.
use alloc::string::String;

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find(name) {
        let at = from + p;
        let before = lower.as_bytes().get(at.wrapping_sub(1)).copied().unwrap_or(b' ');
        let rest = lower[at + name.len()..].trim_start();
        if (before == b' ' || before == b'\t' || before == b'\n') && rest.starts_with('=') {
            let vstart = tag.len() - rest.len() + 1;
            let v = tag[vstart..].trim_start();
            let q = v.chars().next()?;
            return Some(if q == '"' || q == '\'' {
                let v = &v[1..];
                &v[..v.find(q).unwrap_or(v.len())]
            } else {
                &v[..v.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(v.len())]
            });
        }
        from = at + name.len();
    }
    None
}

fn name_of(tag: &str) -> String {
    let t = tag.trim_start_matches('<').trim_start_matches('/');
    t[..t.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(t.len())].to_ascii_lowercase()
}

/// Where the first infobox (a table of facts beside the article) starts and ends.
fn infobox(html: &str) -> Option<(usize, usize)> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    let start = loop {
        let p = from + lower[from..].find("<table")?;
        let end = p + lower[p..].find('>')?;
        if attr(&html[p..end], "class").is_some_and(|c| c.split_whitespace().any(|w| w == "infobox")) {
            break p;
        }
        from = end;
    };
    // its end: the </table> that closes it, tables inside counted
    let mut depth = 0;
    let mut at = start;
    loop {
        let open = lower[at..].find("<table").map(|p| at + p);
        let close = lower[at..].find("</table").map(|p| at + p)?;
        match open {
            Some(o) if o < close => {
                depth += 1;
                at = o + 6;
            }
            _ => {
                depth -= 1;
                at = close + 7;
                if depth == 0 {
                    let end = at + lower[at..].find('>')? + 1;
                    return Some((start, end));
                }
            }
        }
    }
}

/// The first infobox moved to after the paragraph that follows it (the article's opening
/// words first, as Wikipedia's mobile pages have it).
fn infobox_after_lead(html: &str) -> String {
    let Some((a, b)) = infobox(html) else { return String::from(html) };
    let rest = &html[b..];
    let lower = rest.to_ascii_lowercase();
    // the end of the first paragraph with words in it
    let mut from = 0;
    let after = loop {
        let Some(p) = lower[from..].find("<p") else { return String::from(html) };
        let p = from + p;
        let Some(e) = lower[p..].find("</p>") else { return String::from(html) };
        let e = p + e + 4;
        let body = &rest[p..e];
        let words = body.split('<').map(|s| s.split_once('>').map_or(s, |x| x.1)).any(|t| t.chars().any(|c| c.is_alphanumeric()));
        if words {
            break e;
        }
        from = e;
    };
    let mut out = String::with_capacity(html.len());
    out.push_str(&html[..a]);
    out.push_str(&rest[..after]);
    out.push_str(&html[a..b]);
    out.push_str(&rest[after..]);
    out
}

/// The page with the changes above.
pub fn tidy(html: &str) -> String {
    let moved = infobox_after_lead(html);
    let html = moved.as_str();
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    let mut in_a = 0usize; // links open
    let mut item_a = 0usize; // ... of which cards (closed with </li>)
    let mut skip_sup = 0usize; // inside a reference mark
    let mut caption_in_a = false;
    while let Some(lt) = rest.find('<') {
        if skip_sup == 0 {
            out.push_str(&rest[..lt]);
        }
        rest = &rest[lt..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |e| e + 3);
            if skip_sup == 0 {
                out.push_str(&rest[..end]);
            }
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        let tag = &rest[..end];
        rest = &rest[end..];
        let closing = tag.starts_with("</");
        let name = name_of(tag);
        if skip_sup > 0 {
            match (name.as_str(), closing) {
                ("sup", false) => skip_sup += 1,
                ("sup", true) => skip_sup -= 1,
                _ => {}
            }
            continue;
        }
        match (name.as_str(), closing) {
            ("sup", false) if attr(tag, "class").is_some_and(|c| c.contains("reference") || c.contains("mw-ref")) => {
                skip_sup = 1;
            }
            ("a", false) => {
                in_a += 1;
                if attr(tag, "class").is_some_and(|c| c.split_whitespace().any(|w| w == "item")) {
                    item_a = in_a;
                    out.push_str("<li>");
                }
                out.push_str(tag);
            }
            ("a", true) => {
                out.push_str(tag);
                if item_a > 0 && item_a == in_a {
                    out.push_str("</li>");
                    item_a = 0;
                }
                in_a = in_a.saturating_sub(1);
            }
            ("img", false) => {
                let src = attr(tag, "src").unwrap_or("").trim_start();
                if in_a == 0 && !src.starts_with("data:") {
                    out.push_str(tag);
                }
            }
            ("figure", _) => {}
            ("figcaption", false) => {
                caption_in_a = in_a > 0;
                if !caption_in_a {
                    out.push_str("<p><i>");
                }
            }
            ("figcaption", true) => {
                if !caption_in_a {
                    out.push_str("</i></p>");
                }
            }
            _ => out.push_str(tag),
        }
    }
    if skip_sup == 0 {
        out.push_str(rest);
    }
    out
}
