//! Gemtext (text/gemini) to a page: headings, list items, quotes, preformatted lines and
//! one link a line.
use alloc::format;

use crate::doc::{escape, guard_start, Doc};
use crate::url;

pub fn to_doc(base: &str, body: &str) -> Doc {
    let mut d = Doc::default();
    let mut pre = false;
    for line in body.lines() {
        if line.starts_with("```") {
            pre = !pre;
            continue;
        }
        if pre {
            if !line.trim().is_empty() {
                d.blocks.push(guard_start(&escape(line.trim_end())));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("=>") {
            let rest = rest.trim();
            if rest.is_empty() {
                continue;
            }
            let (target, label) = match rest.find(char::is_whitespace) {
                Some(p) => (&rest[..p], rest[p..].trim()),
                None => (rest, ""),
            };
            let n = d.link(url::resolve(base, target));
            let label = if label.is_empty() { target } else { label };
            d.blocks.push(format!("- [{}](l:{})", escape(label), n));
        } else if let Some(h) = line.strip_prefix("###").or_else(|| line.strip_prefix("##")) {
            d.blocks.push(format!("## {}", escape(h.trim())));
        } else if let Some(h) = line.strip_prefix('#') {
            let h = h.trim();
            if d.title.is_empty() {
                d.title = crate::doc::fold(h);
            }
            d.blocks.push(format!("# {}", escape(h)));
        } else if let Some(i) = line.strip_prefix("* ") {
            d.blocks.push(format!("- {}", escape(i.trim())));
        } else if let Some(q) = line.strip_prefix('>') {
            if !q.trim().is_empty() {
                d.blocks.push(format!("> {}", escape(q.trim())));
            }
        } else {
            d.text(line);
        }
    }
    d
}
