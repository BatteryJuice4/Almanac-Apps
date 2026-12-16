//! A page's main article, for the Browser's Article View: the element holding the text
//! worth reading, without the site's menus, sidebars, footers and comments around it.
//!
//! An `<article>` or `<main>` (or `role="main"`) with enough text is taken as it is.
//! Otherwise each paragraph scores for its parent (in full) and grandparent (half): one
//! point, one for each comma, and one for each 100 characters up to three. A candidate's
//! score is cut by the share of its text in links and by names such as "comment" or
//! "sidebar" in its class or id, and raised by names such as "article" or "content". The
//! best wins if it holds at least `MIN_TEXT` characters.
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, Kind};

/// The least text an article has (shorter pages are shown whole).
pub const MIN_TEXT: usize = 250;

/// Elements left out of an article wherever they are inside it.
pub fn left_out(tag: &str) -> bool {
    matches!(tag, "nav" | "aside" | "footer" | "form" | "button" | "select" | "textarea" | "input" | "dialog" | "menu")
}

const BAD: &[&str] = &[
    "comment", "sidebar", "footer", "footnote", "menu", "nav", "share", "social", "related", "promo", "advert",
    "banner", "sponsor", "popup", "cookie", "newsletter", "subscribe", "masthead", "breadcrumb", "widget",
];
const GOOD: &[&str] = &["article", "content", "post", "entry", "story", "body", "main", "text", "blog"];

fn tag_of(dom: &Dom, n: usize) -> Option<&str> {
    match &dom.nodes[n].kind {
        Kind::Element { tag, .. } => Some(tag.as_str()),
        _ => None,
    }
}

/// The words of an element's class and id, in lower case.
fn names(dom: &Dom, n: usize) -> String {
    let mut s = String::new();
    for k in ["class", "id"] {
        if let Some(v) = dom.attr(n, k) {
            s.push_str(&v.to_ascii_lowercase());
            s.push(' ');
        }
    }
    s
}

/// The length of an element's text (spaces run together) and how much of it is in links.
fn text_and_links(dom: &Dom, n: usize) -> (usize, usize) {
    let (mut all, mut links) = (0, 0);
    let mut stack = alloc::vec![(n, false)];
    while let Some((m, in_link)) = stack.pop() {
        match &dom.nodes[m].kind {
            Kind::Text(t) => {
                let len = t.split_whitespace().map(|w| w.len() + 1).sum::<usize>();
                all += len;
                if in_link {
                    links += len;
                }
            }
            Kind::Element { tag, .. } => {
                if matches!(tag.as_str(), "script" | "style" | "template" | "noscript") || left_out(tag) {
                    continue;
                }
                let l = in_link || tag == "a";
                for &c in &dom.nodes[m].children {
                    stack.push((c, l));
                }
            }
            Kind::Document => {
                for &c in &dom.nodes[m].children {
                    stack.push((c, in_link));
                }
            }
        }
    }
    (all, links)
}

/// The element holding the page's article, if it has one.
pub fn find(dom: &Dom) -> Option<usize> {
    // the page says where it is
    let marked: Vec<usize> = (0..dom.nodes.len())
        .filter(|&n| match tag_of(dom, n) {
            Some("article") | Some("main") => true,
            Some(_) => dom.attr(n, "role") == Some("main"),
            None => false,
        })
        .collect();
    let articles: Vec<usize> = marked.iter().copied().filter(|&n| tag_of(dom, n) == Some("article")).collect();
    // one <article> (several are a list of posts: the scores choose), else <main>
    let pick = if articles.len() == 1 { Some(articles[0]) } else { marked.iter().copied().find(|&n| tag_of(dom, n) != Some("article")) };
    if let Some(n) = pick {
        if text_and_links(dom, n).0 >= MIN_TEXT {
            return Some(n);
        }
    }
    // the paragraphs choose
    let mut score: Vec<(usize, f32)> = Vec::new();
    let mut add = |n: usize, s: f32| match score.iter_mut().find(|e| e.0 == n) {
        Some(e) => e.1 += s,
        None => score.push((n, s)),
    };
    for n in 0..dom.nodes.len() {
        if !matches!(tag_of(dom, n), Some("p" | "pre" | "blockquote")) {
            continue;
        }
        let text = dom.text_of(n);
        let len = text.split_whitespace().map(|w| w.len() + 1).sum::<usize>();
        if len < 25 {
            continue;
        }
        let s = 1.0 + text.matches(',').count() as f32 + core::cmp::min(len / 100, 3) as f32;
        let parent = dom.nodes[n].parent;
        if tag_of(dom, parent).is_some() {
            add(parent, s);
            let gp = dom.nodes[parent].parent;
            if tag_of(dom, gp).is_some_and(|t| t != "html") {
                add(gp, s / 2.0);
            }
        }
    }
    let mut best: Option<(usize, f32)> = None;
    for &(n, s) in &score {
        let (all, links) = text_and_links(dom, n);
        if all < MIN_TEXT {
            continue;
        }
        let nm = names(dom, n);
        let mut s = s * (1.0 - links as f32 / all as f32);
        if BAD.iter().any(|b| nm.contains(b)) {
            s *= 0.25;
        }
        if GOOD.iter().any(|g| nm.contains(g)) {
            s *= 1.5;
        }
        if best.is_none_or(|(_, b)| s > b) {
            best = Some((n, s));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dom, html};

    const PARA: &str = "The hedge was laid in the old way, stems cut and bent, staked, and bound along the top, so that it thickens from the base, holds stock, and shelters birds through winter.";

    fn page(body: &str) -> String {
        alloc::format!("<html><head><title>T</title></head><body>{}</body></html>", body)
    }

    #[test]
    fn marked_and_scored() {
        // one <article>: taken whole, its aside and footer left out of the text
        let p = page(&alloc::format!(
            "<nav><a href=/>Home</a> <a href=/a>About</a></nav><article><h1>Laying a hedge</h1><p>{0}</p>\
             <aside>Buy our billhooks</aside><p>{0}</p><footer>Share this</footer></article><footer>(c) 2026</footer>",
            PARA
        ));
        let d = dom::parse(&p);
        let n = find(&d).unwrap();
        assert_eq!(tag_of(&d, n), Some("article"));
        let doc = html::article_doc("https://h.test/", &d, n, None);
        assert_eq!(doc.title, "T");
        assert_eq!(doc.blocks.len(), 3);
        assert_eq!(doc.blocks[0], "# Laying a hedge");
        assert!(doc.blocks.iter().all(|b| !b.contains("billhooks") && !b.contains("Share") && !b.contains("Home")));

        // no marks: the paragraphs' parent, not the link-heavy sidebar or the comments
        let p = page(&alloc::format!(
            "<div id=top><a href=/>Home</a></div><div class=wrap><div class=sidebar><p>{1}</p></div>\
             <div class=story><p>{0}</p><p>{0}</p><p>{0}</p></div><div class=comments><p>{0}</p></div></div>",
            PARA,
            "<a href=/1>One link here</a>, <a href=/2>another link there</a>, <a href=/3>and a third link too</a>"
        ));
        let d = dom::parse(&p);
        let n = find(&d).unwrap();
        assert_eq!(d.attr(n, "class"), Some("story"));

        // too little text: none
        let d = dom::parse(&page("<p>Short page.</p>"));
        assert_eq!(find(&d), None);
    }
}
