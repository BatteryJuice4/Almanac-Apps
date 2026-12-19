//! The Outliner card app's outlines: items in a tree, each with its text, an optional note,
//! and optionally a check box; kept as Markdown lists (any editor and Memo-like app reads
//! them) and imported from or exported to OPML (what other outliners exchange). The tree is a
//! flat list of items with depths, the way it is written and drawn; the editing here keeps it
//! a tree (an item is never more than one level under the one before it). No device calls.
//!
//! ```text
//! - Garden
//!   - [x] Order seeds
//!   - [ ] Dig the beds
//!     Two by four metres, by the fence.
//! - Kitchen
//! ```
#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// 0 at the top.
    pub depth: usize,
    pub text: String,
    /// Lines under the item (may hold '\n').
    pub note: String,
    /// A check box: `Some(true)` ticked.
    pub task: Option<bool>,
    /// Its children hidden (kept by the app, not in the file).
    pub folded: bool,
}

impl Node {
    pub fn new(depth: usize, text: &str) -> Node {
        Node { depth, text: text.to_string(), ..Node::default() }
    }
}

/// What a delete took away, to put it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub at: usize,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    pub nodes: Vec<Node>,
}

impl Outline {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The index just after item i's branch (it and everything under it).
    pub fn end(&self, i: usize) -> usize {
        let d = self.nodes[i].depth;
        let mut j = i + 1;
        while j < self.nodes.len() && self.nodes[j].depth > d {
            j += 1;
        }
        j
    }

    pub fn has_children(&self, i: usize) -> bool {
        i + 1 < self.nodes.len() && self.nodes[i + 1].depth > self.nodes[i].depth
    }

    pub fn parent(&self, i: usize) -> Option<usize> {
        let d = self.nodes[i].depth;
        (0..i).rev().find(|&j| self.nodes[j].depth < d)
    }

    pub fn prev_sibling(&self, i: usize) -> Option<usize> {
        let d = self.nodes[i].depth;
        for j in (0..i).rev() {
            if self.nodes[j].depth == d {
                return Some(j);
            }
            if self.nodes[j].depth < d {
                return None;
            }
        }
        None
    }

    pub fn next_sibling(&self, i: usize) -> Option<usize> {
        let e = self.end(i);
        (e < self.nodes.len() && self.nodes[e].depth == self.nodes[i].depth).then_some(e)
    }

    /// The items above i, the top one first.
    pub fn path(&self, i: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut k = i;
        while let Some(p) = self.parent(k) {
            out.push(p);
            k = p;
        }
        out.reverse();
        out
    }

    /// The items shown: everything, or the branch under `root` (without root itself), skipping
    /// what folded items hide and, with `hide_done`, ticked items and their branches.
    pub fn visible(&self, root: Option<usize>, hide_done: bool) -> Vec<usize> {
        let (mut i, stop) = match root {
            Some(r) => (r + 1, self.end(r)),
            None => (0, self.nodes.len()),
        };
        let mut out = Vec::new();
        while i < stop {
            let n = &self.nodes[i];
            if hide_done && n.task == Some(true) {
                i = self.end(i);
                continue;
            }
            out.push(i);
            i = if n.folded && self.has_children(i) { self.end(i) } else { i + 1 };
        }
        out
    }

    /// The depth items at the top of the view have.
    pub fn base(&self, root: Option<usize>) -> usize {
        root.map_or(0, |r| self.nodes[r].depth + 1)
    }

    /// A new empty item after i, as Return in an outliner makes one: the first child of an open
    /// item with children, else the next sibling (after i's branch); a check box when i has one.
    /// With no i, the last item of the view (`root`'s branch, or the whole). Its index.
    pub fn add_after(&mut self, i: Option<usize>, root: Option<usize>) -> usize {
        let (at, depth, task) = match i {
            Some(i) => {
                let n = &self.nodes[i];
                let task = n.task.map(|_| false);
                if self.has_children(i) && !n.folded {
                    (i + 1, n.depth + 1, self.nodes[i + 1].task.map(|_| false))
                } else {
                    (self.end(i), n.depth, task)
                }
            }
            None => (root.map_or(self.nodes.len(), |r| self.end(r)), self.base(root), None),
        };
        self.nodes.insert(at, Node { depth, task, ..Node::default() });
        at
    }

    /// A new empty item as i's last child (i opened). Its index.
    pub fn add_child(&mut self, i: usize) -> usize {
        self.nodes[i].folded = false;
        let at = self.end(i);
        let depth = self.nodes[i].depth + 1;
        self.nodes.insert(at, Node { depth, ..Node::default() });
        at
    }

    /// Makes i (and its branch) the last child of the item before it at its level.
    pub fn indent(&mut self, i: usize) -> bool {
        let Some(p) = self.prev_sibling(i) else { return false };
        let e = self.end(i);
        for n in &mut self.nodes[i..e] {
            n.depth += 1;
        }
        self.nodes[p].folded = false;
        true
    }

    /// Moves i (and its branch) out one level, to just after its parent's branch; not past
    /// `root`. Its new index.
    pub fn outdent(&mut self, i: usize, root: Option<usize>) -> Option<usize> {
        let p = self.parent(i)?;
        if Some(p) == root {
            return None;
        }
        let (e, pe) = (self.end(i), self.end(p));
        let mut block: Vec<Node> = self.nodes.drain(i..e).collect();
        for n in &mut block {
            n.depth -= 1;
        }
        let at = pe - block.len();
        self.nodes.splice(at..at, block);
        Some(at)
    }

    /// Swaps i's branch with the one before it at its level. Its new index.
    pub fn move_up(&mut self, i: usize) -> Option<usize> {
        let p = self.prev_sibling(i)?;
        let e = self.end(i);
        let block: Vec<Node> = self.nodes.drain(i..e).collect();
        self.nodes.splice(p..p, block);
        Some(p)
    }

    /// Swaps i's branch with the one after it. Its new index.
    pub fn move_down(&mut self, i: usize) -> Option<usize> {
        let n = self.next_sibling(i)?;
        let (e, ne) = (self.end(i), self.end(n));
        let block: Vec<Node> = self.nodes.drain(i..e).collect();
        let at = ne - block.len();
        self.nodes.splice(at..at, block);
        Some(at)
    }

    /// Takes i and its branch away.
    pub fn delete(&mut self, i: usize) -> Removed {
        let e = self.end(i);
        Removed { at: i, nodes: self.nodes.drain(i..e).collect() }
    }

    pub fn restore(&mut self, r: Removed) {
        let at = r.at.min(self.nodes.len());
        self.nodes.splice(at..at, r.nodes);
    }

    /// Ticks or unticks i's box; a new box (unticked) when it has none.
    pub fn toggle(&mut self, i: usize) {
        let t = &mut self.nodes[i].task;
        *t = Some(!t.unwrap_or(true));
    }

    /// Ticked and all the check boxes under i, when there are any.
    pub fn progress(&self, i: usize) -> Option<(usize, usize)> {
        let (mut done, mut all) = (0, 0);
        for n in &self.nodes[i + 1..self.end(i)] {
            if let Some(t) = n.task {
                all += 1;
                done += t as usize;
            }
        }
        (all > 0).then_some((done, all))
    }

    /// Opens every item above i, so it shows.
    pub fn reveal(&mut self, i: usize) {
        for p in self.path(i) {
            self.nodes[p].folded = false;
        }
    }

    /// Folds (or opens) every item with children in the view.
    pub fn fold_all(&mut self, folded: bool, root: Option<usize>) {
        let (a, b) = match root {
            Some(r) => (r + 1, self.end(r)),
            None => (0, self.nodes.len()),
        };
        for i in a..b {
            let has = self.has_children(i);
            self.nodes[i].folded = folded && has;
        }
    }

    /// The next item after `after` (from the top when None, round to the start) whose text
    /// or note holds `what`, case ignored.
    pub fn find(&self, what: &str, after: Option<usize>) -> Option<usize> {
        let what = what.trim().to_lowercase();
        if what.is_empty() || self.nodes.is_empty() {
            return None;
        }
        let n = self.nodes.len();
        let start = after.map_or(0, |a| a + 1);
        (0..n).map(|k| (start + k) % n).find(|&i| {
            let node = &self.nodes[i];
            node.text.to_lowercase().contains(&what) || node.note.to_lowercase().contains(&what)
        })
    }

    /// The folded items' indexes, for keeping between visits ("3,7,12").
    pub fn folds(&self) -> String {
        let v: Vec<String> = (0..self.nodes.len()).filter(|&i| self.nodes[i].folded).map(|i| i.to_string()).collect();
        v.join(",")
    }

    pub fn set_folds(&mut self, list: &str) {
        for k in list.split(',').filter_map(|t| t.trim().parse::<usize>().ok()) {
            if k < self.nodes.len() && self.has_children(k) {
                self.nodes[k].folded = true;
            }
        }
    }

    /// The whole outline as plain text for another app: two spaces a level, boxes as [ ] [x].
    pub fn plain(&self, root: Option<usize>) -> String {
        let (a, b) = match root {
            Some(r) => (r, self.end(r)),
            None => (0, self.nodes.len()),
        };
        let base = if root.is_some() { self.nodes[a].depth } else { 0 };
        let mut s = String::new();
        for n in &self.nodes[a..b] {
            push_spaces(&mut s, 2 * (n.depth - base));
            s.push_str(match n.task {
                Some(true) => "[x] ",
                Some(false) => "[ ] ",
                None => "",
            });
            s.push_str(&n.text);
            s.push('\n');
            for l in n.note.split('\n').filter(|l| !n.note.is_empty() && !l.is_empty()) {
                push_spaces(&mut s, 2 * (n.depth - base) + 2);
                s.push_str(l);
                s.push('\n');
            }
        }
        s
    }
}

fn push_spaces(s: &mut String, n: usize) {
    for _ in 0..n {
        s.push(' ');
    }
}

// ---- Markdown ----

/// The text after a list mark ("- ", "* ", "+ ", "1. ", "1) "), if the line is a list item.
fn list_item(rest: &str) -> Option<&str> {
    for m in ["- ", "* ", "+ "] {
        if let Some(t) = rest.strip_prefix(m) {
            return Some(t);
        }
    }
    if rest == "-" || rest == "*" || rest == "+" {
        return Some("");
    }
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits < 10 {
        let after = &rest[digits..];
        for m in [". ", ") "] {
            if let Some(t) = after.strip_prefix(m) {
                return Some(t);
            }
        }
    }
    None
}

fn task_of(text: &str) -> (Option<bool>, &str) {
    for (mark, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(t) = text.strip_prefix(mark) {
            if t.is_empty() {
                return (Some(done), "");
            }
            if let Some(t) = t.strip_prefix(' ') {
                return (Some(done), t);
            }
        }
    }
    (None, text)
}

fn indent_of(line: &str) -> usize {
    let mut w = 0;
    for c in line.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += 4 - w % 4,
            _ => break,
        }
    }
    w
}

/// Reads a Markdown list (any indentation, `-`, `*`, `+` or numbered; `[ ]`/`[x]` boxes;
/// indented lines under an item are its note). Headings and other lines become items at their
/// place, so any Markdown file opens.
pub fn parse_md(text: &str) -> Outline {
    let mut nodes: Vec<Node> = Vec::new();
    // the indentation of each open item, outermost first
    // (headings count as indented less than anything, # less than ##, so a list under a
    // heading goes inside it)
    let mut stack: Vec<i64> = Vec::new();
    let mut blank = 0;
    for raw in text.lines() {
        let line = raw.trim_end();
        let rest = line.trim_start();
        if rest.is_empty() {
            blank += 1;
            continue;
        }
        let item = list_item(rest);
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        let heading = item.is_none() && (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ');
        let ind = if heading { hashes as i64 - 10 } else { indent_of(line) as i64 };
        let is_note = item.is_none() && !heading && stack.last().is_some_and(|&c| ind > c.max(0)) && !nodes.is_empty();
        if is_note {
            let last = nodes.last_mut().unwrap();
            if !last.note.is_empty() {
                for _ in 0..blank {
                    last.note.push('\n');
                }
                last.note.push('\n');
            }
            last.note.push_str(rest);
        } else {
            while stack.last().is_some_and(|&c| c >= ind) {
                stack.pop();
            }
            let depth = stack.len();
            stack.push(ind);
            let (task, body) = match item {
                Some(t) => task_of(t),
                None => (None, rest.trim_start_matches('#').trim_start()),
            };
            nodes.push(Node { depth, text: body.to_string(), task, ..Node::default() });
        }
        blank = 0;
    }
    Outline { nodes }
}

pub fn to_md(o: &Outline) -> String {
    let mut s = String::new();
    for n in &o.nodes {
        push_spaces(&mut s, 2 * n.depth);
        s.push_str("- ");
        s.push_str(match n.task {
            Some(true) => "[x] ",
            Some(false) => "[ ] ",
            None => "",
        });
        s.push_str(n.text.replace(['\n', '\r'], " ").trim_end());
        // an empty item is "-", which reads back as one
        if n.text.trim().is_empty() && n.task.is_none() {
            s.truncate(s.trim_end().len());
        }
        s.push('\n');
        if !n.note.is_empty() {
            for l in n.note.split('\n') {
                let l = l.trim_end();
                if !l.is_empty() {
                    push_spaces(&mut s, 2 * n.depth + 2);
                    s.push_str(l.trim_start());
                }
                s.push('\n');
            }
        }
    }
    s
}

// ---- OPML ----

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(semi) = rest.find(';').filter(|&k| k < 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => {
                let n = if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    u32::from_str_radix(h, 16).ok()
                } else {
                    name.strip_prefix('#').and_then(|d| d.parse().ok())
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

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(c),
        }
    }
    out
}

/// One tag: its name, attributes, and whether it closes (`</x>`) or closes itself (`<x/>`).
struct Tag {
    name: String,
    attrs: Vec<(String, String)>,
    closing: bool,
    empty: bool,
}

impl Tag {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// The tags of an XML text, with the text between them for `<title>`.
fn tags(xml: &str) -> Vec<(Tag, String)> {
    let b = xml.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = xml[i..].find('<') {
        let s = i + p;
        if xml[s..].starts_with("<!--") {
            i = xml[s..].find("-->").map_or(b.len(), |e| s + e + 3);
            continue;
        }
        if xml[s..].starts_with("<?") || xml[s..].starts_with("<!") {
            i = xml[s..].find('>').map_or(b.len(), |e| s + e + 1);
            continue;
        }
        let mut j = s + 1;
        let closing = j < b.len() && b[j] == b'/';
        if closing {
            j += 1;
        }
        let ns = j;
        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
            j += 1;
        }
        let name = xml[ns..j].to_string();
        let mut attrs = Vec::new();
        let mut empty = false;
        loop {
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            if b[j] == b'>' {
                j += 1;
                break;
            }
            if b[j] == b'/' {
                empty = true;
                j += 1;
                continue;
            }
            let an = j;
            while j < b.len() && b[j] != b'=' && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
                j += 1;
            }
            let aname = xml[an..j].to_string();
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut value = String::new();
            if j < b.len() && b[j] == b'=' {
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                    let q = b[j];
                    let vs = j + 1;
                    j = vs;
                    while j < b.len() && b[j] != q {
                        j += 1;
                    }
                    value = unescape(&xml[vs..j.min(b.len())]);
                    j += 1;
                }
            }
            if aname.is_empty() {
                j += 1;
            } else {
                attrs.push((aname, value));
            }
        }
        let next = xml[j.min(b.len())..].find('<').map_or(b.len(), |k| j + k);
        let text = unescape(xml[j.min(b.len())..next].trim());
        out.push((Tag { name, attrs, closing, empty }, text));
        i = j.min(b.len());
    }
    out
}

/// Reads an OPML file: its title and its outline (`text`; notes from `_note`; boxes from
/// `_status` "checked"/"unchecked" or `_complete`). None when it is not OPML.
pub fn parse_opml(xml: &str) -> Option<(String, Outline)> {
    let mut title = String::new();
    let mut nodes = Vec::new();
    let mut depth = 0usize;
    let mut in_body = false;
    let mut seen_opml = false;
    for (t, text) in tags(xml) {
        let name = t.name.to_ascii_lowercase();
        match (name.as_str(), t.closing) {
            ("opml", false) => seen_opml = true,
            ("title", false) if title.is_empty() => title = text,
            ("body", false) => in_body = true,
            ("body", true) => in_body = false,
            ("outline", false) if in_body => {
                let task = match (t.attr("_status"), t.attr("_complete")) {
                    (Some("checked"), _) | (_, Some("true")) => Some(true),
                    (Some("unchecked"), _) | (_, Some("false")) => Some(false),
                    _ => None,
                };
                let text = t.attr("text").or_else(|| t.attr("title")).unwrap_or("").replace(['\n', '\r'], " ");
                nodes.push(Node { depth, text, note: t.attr("_note").unwrap_or("").replace('\r', ""), task, folded: false });
                if !t.empty {
                    depth += 1;
                }
            }
            ("outline", true) if in_body => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    seen_opml.then_some((title, Outline { nodes }))
}

pub fn to_opml(o: &Outline, title: &str) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head>\n    <title>");
    s.push_str(&escape(title));
    s.push_str("</title>\n  </head>\n  <body>\n");
    for (i, n) in o.nodes.iter().enumerate() {
        push_spaces(&mut s, 4 + 2 * n.depth);
        s.push_str("<outline text=\"");
        s.push_str(&escape(&n.text));
        s.push('"');
        if let Some(t) = n.task {
            s.push_str(if t { " _status=\"checked\"" } else { " _status=\"unchecked\"" });
        }
        if !n.note.is_empty() {
            s.push_str(" _note=\"");
            s.push_str(&escape(&n.note));
            s.push('"');
        }
        let next = o.nodes.get(i + 1).map_or(0, |m| m.depth);
        if next > n.depth {
            s.push_str(">\n");
        } else {
            s.push_str("/>\n");
            // close the items this one ends
            for d in (next..n.depth).rev() {
                push_spaces(&mut s, 4 + 2 * d);
                s.push_str("</outline>\n");
            }
        }
    }
    s.push_str("  </body>\n</opml>\n");
    s
}

// ---- Names and text ----

/// An outline's file from its title: the letters, digits, `-` and `_` an app's file name may
/// hold, spaces as `_`, other letters left out, at most 28 bytes, + ".md"; "outline.md" when
/// nothing is left. The title itself is kept in the file ([`with_title`]).
pub fn file_name(title: &str) -> String {
    let mut s = String::new();
    for c in title.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            s.push(c);
        } else if c == ' ' && !s.ends_with('_') {
            s.push('_');
        }
        if s.len() >= 28 {
            break;
        }
    }
    let s = s.trim_matches('_');
    let mut f = if s.is_empty() { "outline".to_string() } else { s.to_string() };
    f.push_str(".md");
    f
}

/// The same with "-2", "-3"... before ".md" until `taken` says no.
pub fn free_file_name(title: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let f = file_name(title);
    if !taken(&f) {
        return f;
    }
    let stem = &f[..f.len() - 3];
    let mut n = 2;
    loop {
        let suffix = alloc::format!("-{}", n);
        let mut st = stem.to_string();
        while st.len() + suffix.len() > 28 {
            st.pop();
        }
        let g = alloc::format!("{}{}.md", st, suffix);
        if !taken(&g) {
            return g;
        }
        n += 1;
    }
}

/// The stem of an outline's file, or None for other files.
pub fn name_of(file: &str) -> Option<&str> {
    file.strip_suffix(".md").filter(|n| !n.is_empty() && !n.starts_with('.'))
}

/// A file's title (its first line when that is a `# ` heading) and the rest; without one, the
/// file's stem with `_` as spaces.
pub fn split_title<'a>(text: &'a str, file: &str) -> (String, &'a str) {
    let t = text.trim_start_matches('\u{feff}');
    let first = t.lines().next().unwrap_or("");
    if let Some(h) = first.strip_prefix("# ") {
        let rest = &t[first.len()..];
        return (h.trim().to_string(), rest.strip_prefix('\n').unwrap_or(rest));
    }
    (name_of(file).unwrap_or(file).replace('_', " "), t)
}

/// An outline's file text: its title as a heading, then the list.
pub fn with_title(title: &str, o: &Outline) -> String {
    let mut s = String::from("# ");
    s.push_str(title.replace(['\n', '\r'], " ").trim());
    s.push_str("\n\n");
    s.push_str(&to_md(o));
    s
}

/// `text` in lines no wider than `width` (by `measure`), broken between words where it can;
/// at most `max` lines, the last ending "..." when there was more.
pub fn wrap(text: &str, width: i32, max: usize, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let try_line = if cur.is_empty() { word.to_string() } else { [cur.as_str(), " ", word].concat() };
        if measure(&try_line) <= width {
            cur = try_line;
            continue;
        }
        if !cur.is_empty() {
            lines.push(core::mem::take(&mut cur));
        }
        // a word wider than a line: in pieces
        let mut piece = String::new();
        for c in word.chars() {
            piece.push(c);
            if measure(&piece) > width && piece.chars().count() > 1 {
                piece.pop();
                lines.push(core::mem::take(&mut piece));
                piece.push(c);
            }
        }
        cur = piece;
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max.max(1) {
        lines.truncate(max.max(1));
        let last = lines.last_mut().unwrap();
        loop {
            let t = [last.as_str(), "..."].concat();
            if measure(&t) <= width || last.is_empty() {
                *last = t;
                break;
            }
            last.pop();
            let t = last.trim_end().len();
            last.truncate(t);
        }
    }
    lines
}
