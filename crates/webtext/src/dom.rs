//! A page as a tree (for CSS and scripts): our own small HTML parser.
//!
//! Not the whole HTML5 tree-building algorithm, but its common cases: void elements, a new
//! block closing an open `<p>`, `<li>` closing `<li>`, `<dt>`/`<dd>`, table rows and cells,
//! `<option>`, and end tags closing what was left open inside them. The text of `<script>`,
//! `<style>`, `<title>`, `<textarea>` and `<xmp>` is kept as it is, entities not replaced
//! (except in title and textarea). Node 0 is the document.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::html::{entities, find_end_tag, parse_attrs};

/// The most nodes a page gets: past it, the rest of the page is left out.
pub const NODES_MAX: usize = 12_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Document,
    Element { tag: String, attrs: Vec<(String, String)> },
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: usize,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Dom {
    pub nodes: Vec<Node>,
    /// True if the page had more than NODES_MAX nodes.
    pub cut: bool,
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];

/// Elements a new one of these closes an open `<p>` for.
fn closes_p(t: &str) -> bool {
    matches!(
        t,
        "address" | "article" | "aside" | "blockquote" | "center" | "details" | "div" | "dl" | "fieldset"
            | "figcaption" | "figure" | "footer" | "form" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header"
            | "hgroup" | "hr" | "main" | "menu" | "nav" | "ol" | "p" | "pre" | "section" | "table" | "ul"
    )
}

fn raw_text(t: &str) -> bool {
    matches!(t, "script" | "style" | "title" | "textarea" | "xmp")
}

impl Dom {
    pub fn new() -> Dom {
        Dom { nodes: alloc::vec![Node { kind: Kind::Document, parent: 0, children: Vec::new() }], cut: false }
    }

    /// A new node under `parent` (the last child); None past NODES_MAX.
    pub fn add(&mut self, parent: usize, kind: Kind) -> Option<usize> {
        if self.nodes.len() >= NODES_MAX {
            self.cut = true;
            return None;
        }
        let id = self.nodes.len();
        self.nodes.push(Node { kind, parent, children: Vec::new() });
        self.nodes[parent].children.push(id);
        Some(id)
    }

    pub fn tag(&self, n: usize) -> Option<&str> {
        match &self.nodes.get(n)?.kind {
            Kind::Element { tag, .. } => Some(tag),
            _ => None,
        }
    }

    pub fn attrs(&self, n: usize) -> &[(String, String)] {
        match self.nodes.get(n).map(|x| &x.kind) {
            Some(Kind::Element { attrs, .. }) => attrs,
            _ => &[],
        }
    }

    pub fn attr(&self, n: usize, name: &str) -> Option<&str> {
        self.attrs(n).iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Sets (or adds) an attribute; None removes it.
    pub fn set_attr(&mut self, n: usize, name: &str, value: Option<&str>) {
        if let Some(Kind::Element { attrs, .. }) = self.nodes.get_mut(n).map(|x| &mut x.kind) {
            let at = attrs.iter().position(|(k, _)| k == name);
            match (at, value) {
                (Some(i), Some(v)) => attrs[i].1 = v.to_string(),
                (None, Some(v)) => attrs.push((name.to_string(), v.to_string())),
                (Some(i), None) => {
                    attrs.remove(i);
                }
                (None, None) => {}
            }
        }
    }

    /// Element children of `n`, in order.
    pub fn elements(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes[n].children.iter().copied().filter(move |&c| matches!(self.nodes[c].kind, Kind::Element { .. }))
    }

    /// `n` and everything under it, in document order.
    pub fn descendants(&self, n: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = alloc::vec![n];
        while let Some(x) = stack.pop() {
            out.push(x);
            for &c in self.nodes[x].children.iter().rev() {
                stack.push(c);
            }
        }
        out
    }

    /// The first element with this tag, in document order.
    pub fn find_tag(&self, tag: &str) -> Option<usize> {
        self.descendants(0).into_iter().find(|&n| self.tag(n) == Some(tag))
    }

    /// All the text under `n`, joined.
    pub fn text_of(&self, n: usize) -> String {
        let mut s = String::new();
        for d in self.descendants(n) {
            if let Kind::Text(t) = &self.nodes[d].kind {
                s.push_str(t);
            }
        }
        s
    }

    /// Takes `n` out of its parent (it stays in the arena, unreachable).
    pub fn detach(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let p = self.nodes[n].parent;
        self.nodes[p].children.retain(|&c| c != n);
    }

    /// Puts `n` under `parent`, before `before` (None: last).
    pub fn insert(&mut self, parent: usize, n: usize, before: Option<usize>) {
        self.detach(n);
        self.nodes[n].parent = parent;
        let ch = &mut self.nodes[parent].children;
        match before.and_then(|b| ch.iter().position(|&c| c == b)) {
            Some(i) => ch.insert(i, n),
            None => ch.push(n),
        }
    }

    /// True if `a` is `n` or one of its ancestors.
    pub fn contains(&self, a: usize, mut n: usize) -> bool {
        loop {
            if n == a {
                return true;
            }
            if n == 0 {
                return false;
            }
            n = self.nodes[n].parent;
        }
    }

    /// Parses `html` and adds its nodes under `parent` (a whole page under the document).
    pub fn parse_into(&mut self, parent: usize, html: &str) {
        let mut stack: Vec<usize> = alloc::vec![parent];
        let top = |s: &Vec<usize>| *s.last().unwrap();
        let mut rest = html;
        while !rest.is_empty() {
            let lt = match rest.find('<') {
                Some(p) => p,
                None => {
                    self.text(top(&stack), &entities(rest));
                    break;
                }
            };
            if lt > 0 {
                self.text(top(&stack), &entities(&rest[..lt]));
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
                self.text(top(&stack), "<");
                rest = &rest[1..];
                continue;
            }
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
                // close up to the nearest open element of that name, if there is one
                if let Some(at) = stack.iter().rposition(|&n| self.tag(n) == Some(name.as_str())) {
                    if at > 0 {
                        stack.truncate(at);
                    }
                } else if name == "p" {
                    // </p> with none open: an empty paragraph (HTML does the same)
                    let _ = self.add(top(&stack), Kind::Element { tag: name, attrs: Vec::new() });
                }
                continue;
            }
            // implied ends
            let open = |stack: &Vec<usize>, dom: &Dom, names: &[&str], stop: &[&str]| -> Option<usize> {
                for (k, &n) in stack.iter().enumerate().rev() {
                    let t = dom.tag(n).unwrap_or("");
                    if names.contains(&t) {
                        return Some(k);
                    }
                    if stop.contains(&t) {
                        return None;
                    }
                }
                None
            };
            let close_at = if closes_p(&name) {
                open(&stack, self, &["p"], &["button", "table", "td", "th", "li", "div", "body"])
            } else {
                None
            }
            .or(match name.as_str() {
                "li" => open(&stack, self, &["li"], &["ul", "ol", "menu"]),
                "dt" | "dd" => open(&stack, self, &["dt", "dd"], &["dl"]),
                "tr" => open(&stack, self, &["tr"], &["table", "tbody", "thead", "tfoot"]),
                "td" | "th" => open(&stack, self, &["td", "th"], &["tr", "table"]),
                "tbody" | "thead" | "tfoot" => open(&stack, self, &["tbody", "thead", "tfoot"], &["table"]),
                "option" => open(&stack, self, &["option"], &["select", "datalist"]),
                _ => None,
            });
            if let Some(k) = close_at {
                if k > 0 {
                    stack.truncate(k);
                }
            }
            let attrs = parse_attrs(&inner[name_end..]);
            let Some(el) = self.add(top(&stack), Kind::Element { tag: name.clone(), attrs }) else {
                return;
            };
            if raw_text(&name) {
                let e = find_end_tag(rest, &name);
                let body = &rest[..e];
                let t = if matches!(name.as_str(), "title" | "textarea") { entities(body) } else { body.to_string() };
                if !t.is_empty() {
                    let _ = self.add(el, Kind::Text(t));
                }
                rest = &rest[e..];
                if let Some(gt) = rest.find('>') {
                    rest = &rest[gt + 1..];
                }
                continue;
            }
            if !VOID.contains(&name.as_str()) && !inner.ends_with('/') {
                stack.push(el);
            }
        }
    }

    /// Replaces `n`'s children with one text node (none for "").
    pub fn set_text(&mut self, n: usize, t: &str) {
        for c in core::mem::take(&mut self.nodes[n].children) {
            self.nodes[c].parent = c; // unreachable
        }
        if matches!(self.nodes[n].kind, Kind::Text(_)) {
            self.nodes[n].kind = Kind::Text(t.to_string());
            return;
        }
        if !t.is_empty() {
            let _ = self.add(n, Kind::Text(t.to_string()));
        }
    }

    /// Replaces `n`'s children with `html` parsed.
    pub fn set_html(&mut self, n: usize, html: &str) {
        self.set_text(n, "");
        self.parse_into(n, html);
    }

    /// A copy of `n` (with everything under it if `deep`), not yet in the tree.
    pub fn clone_node(&mut self, n: usize, deep: bool) -> Option<usize> {
        let kind = self.nodes[n].kind.clone();
        if self.nodes.len() >= NODES_MAX {
            self.cut = true;
            return None;
        }
        let id = self.nodes.len();
        self.nodes.push(Node { kind, parent: id, children: Vec::new() });
        if deep {
            for c in self.nodes[n].children.clone() {
                let k = self.clone_node(c, true)?;
                self.nodes[k].parent = id;
                self.nodes[id].children.push(k);
            }
        }
        Some(id)
    }

    /// A new node not yet in the tree.
    pub fn create(&mut self, kind: Kind) -> Option<usize> {
        if self.nodes.len() >= NODES_MAX {
            self.cut = true;
            return None;
        }
        let id = self.nodes.len();
        self.nodes.push(Node { kind, parent: id, children: Vec::new() });
        Some(id)
    }

    /// True if `n` is in the document (its parents lead to node 0).
    pub fn attached(&self, mut n: usize) -> bool {
        for _ in 0..self.nodes.len() {
            if n == 0 {
                return true;
            }
            let p = self.nodes[n].parent;
            if p == n || !self.nodes[p].children.contains(&n) {
                return false;
            }
            n = p;
        }
        false
    }

    /// `n` as HTML: its children only, or itself too if `outer`.
    pub fn serialize(&self, n: usize, outer: bool) -> String {
        let mut out = String::new();
        if outer {
            self.write_node(n, &mut out);
        } else {
            for &c in &self.nodes[n].children {
                self.write_node(c, &mut out);
            }
        }
        out
    }

    fn write_node(&self, n: usize, out: &mut String) {
        match &self.nodes[n].kind {
            Kind::Document => {
                for &c in &self.nodes[n].children {
                    self.write_node(c, out);
                }
            }
            Kind::Text(t) => {
                let raw = self.tag(self.nodes[n].parent).is_some_and(|t| matches!(t, "script" | "style"));
                if raw {
                    out.push_str(t);
                } else {
                    for c in t.chars() {
                        match c {
                            '&' => out.push_str("&amp;"),
                            '<' => out.push_str("&lt;"),
                            '>' => out.push_str("&gt;"),
                            '\u{A0}' => out.push_str("&nbsp;"),
                            c => out.push(c),
                        }
                    }
                }
            }
            Kind::Element { tag, attrs } => {
                out.push('<');
                out.push_str(tag);
                for (k, v) in attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    for c in v.chars() {
                        match c {
                            '&' => out.push_str("&amp;"),
                            '"' => out.push_str("&quot;"),
                            c => out.push(c),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&tag.as_str()) {
                    return;
                }
                for &c in &self.nodes[n].children {
                    self.write_node(c, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }

    fn text(&mut self, parent: usize, t: &str) {
        if t.is_empty() {
            return;
        }
        // joined to a text node just before it
        if let Some(&last) = self.nodes[parent].children.last() {
            if let Kind::Text(s) = &mut self.nodes[last].kind {
                s.push_str(t);
                return;
            }
        }
        let _ = self.add(parent, Kind::Text(t.to_string()));
    }
}

/// `html` as a tree (compacted: [`Dom::compact`]).
pub fn parse(html: &str) -> Dom {
    let mut d = Dom::new();
    // about an element and a text for each tag that opens: room for them at once, so the
    // list does not double (and copy itself) as it grows
    let opens = html.as_bytes().windows(2).filter(|w| w[0] == b'<' && w[1].is_ascii_alphabetic()).count();
    d.nodes.reserve((opens * 9 / 4 + 16).min(NODES_MAX));
    d.parse_into(0, html);
    d.compact();
    d
}

impl Dom {
    /// Gives back the room the tree's lists and texts grew into, and runs of spaces and
    /// line breaks between elements become one space (not under `<pre>` or `<textarea>`).
    /// The tree reads the same; on the device it is about a third smaller.
    pub fn compact(&mut self) {
        let mut keep_space = alloc::vec![false; self.nodes.len()];
        for n in 1..self.nodes.len() {
            let p = self.nodes[n].parent;
            keep_space[n] = keep_space[p] || matches!(self.tag(n), Some("pre" | "textarea" | "listing" | "plaintext" | "xmp"));
        }
        for (n, node) in self.nodes.iter_mut().enumerate() {
            node.children.shrink_to_fit();
            match &mut node.kind {
                Kind::Element { tag, attrs } => {
                    tag.shrink_to_fit();
                    attrs.shrink_to_fit();
                    for (k, v) in attrs.iter_mut() {
                        k.shrink_to_fit();
                        v.shrink_to_fit();
                    }
                }
                Kind::Text(t) => {
                    if t.len() > 1 && !keep_space[n] && t.bytes().all(|b| b.is_ascii_whitespace()) {
                        *t = String::from(" ");
                    }
                    t.shrink_to_fit();
                }
                Kind::Document => {}
            }
        }
        if self.nodes.capacity() > self.nodes.len() + self.nodes.len() / 4 {
            self.nodes.shrink_to_fit(); // only a big slack is worth a copy of the list
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(d: &Dom, n: usize, out: &mut String) {
        match &d.nodes[n].kind {
            Kind::Document => {}
            Kind::Element { tag, .. } => {
                out.push('<');
                out.push_str(tag);
                out.push('>');
            }
            Kind::Text(t) => out.push_str(t),
        }
        for &c in &d.nodes[n].children {
            outline(d, c, out);
        }
        if let Kind::Element { tag, .. } = &d.nodes[n].kind {
            if !VOID.contains(&tag.as_str()) {
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }

    #[test]
    fn trees() {
        let d = parse("<p>one<p>two<div>x</div><ul><li>a<li>b</ul><br><img src=x>t&amp;<script>a<b</script>");
        let mut s = String::new();
        outline(&d, 0, &mut s);
        assert_eq!(s, "<p>one</p><p>two</p><div>x</div><ul><li>a</li><li>b</li></ul><br><img>t&<script>a<b</script>");
        let d = parse("<table><tr><td>1<td>2<tr><td>3</table></b>end");
        let mut s = String::new();
        outline(&d, 0, &mut s);
        assert_eq!(s, "<table><tr><td>1</td><td>2</td></tr><tr><td>3</td></tr></table>end");
        let d = parse("<a href='u' class=\"k l\">x</a>");
        assert_eq!(d.attr(1, "class"), Some("k l"));
        assert_eq!(d.text_of(0), "x");
        let mut d = parse("<div id=a><p class='x'>one &amp; <b>two</b></p><br></div>");
        assert_eq!(d.serialize(1, false), "<p class=\"x\">one &amp; <b>two</b></p><br>");
        let c = d.clone_node(2, true).unwrap();
        d.insert(1, c, None);
        assert_eq!(d.text_of(1), "one & twoone & two");
        d.set_html(c, "<i>new</i>");
        assert_eq!(d.serialize(1, false), "<p class=\"x\">one &amp; <b>two</b></p><br><p class=\"x\"><i>new</i></p>");
        assert!(d.attached(c));
        d.detach(c);
        assert!(!d.attached(c));
    }
}
