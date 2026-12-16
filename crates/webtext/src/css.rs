//! CSS for a text browser: our own small parser and cascade.
//!
//! Only what changes text is worked out: `display`, `visibility`, `font-weight`,
//! `font-style`, `text-transform`, `white-space`, `list-style(-type)`, `content` on
//! `::before` / `::after`, `color` (red-like colours become the text view's emphasis colour)
//! and inline elements' `background(-color)` (a highlight). Other declarations are dropped
//! as the sheet is read, and rules are found by their last id, class or tag, so big sites'
//! sheets stay small and quick. Selectors: type, `*`, `#id`, `.class`, attributes (`[a]`, `=`, `~=`,
//! `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:root`, `:empty`,
//! `:link`, `:not(...)` of simple selectors; combinators descendant, `>`, `+`, `~`. Other
//! pseudo-classes (`:hover`...) never match. `@media` is judged for a narrow screen
//! (MEDIA_WIDTH pixels); `@supports` is taken as true; other at-rules are left out.
//! Specificity, source order, `!important` and `style=""` follow the standard.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::dom::{Dom, Kind};

/// The width `@media` is judged for, in CSS pixels: a phone's narrow layout.
pub const MEDIA_WIDTH: u32 = 360;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// As the element's own kind (the converter's idea of a paragraph, a list item...).
    Normal,
    None,
    Block,
    Inline,
    ListItem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    None,
    Upper,
    Lower,
    Capitalize,
}

/// What the converter needs of an element's computed style.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub display: Display,
    pub hidden: bool,
    /// Some(true) bold, Some(false) normal, None as the element's own kind.
    pub bold: Option<bool>,
    pub italic: bool,
    pub transform: Transform,
    pub pre: bool,
    /// Some(false): list-style none (no markers); Some(true) a marker; None as the list's kind.
    pub marker: Option<bool>,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Red-like text: the text view's emphasis colour (`{r|...}`).
    pub red: bool,
    /// A coloured background on an inline element: a highlight (`{1|...}`).
    pub mark: bool,
    /// `text-align: center`: the block's lines centred (`{c|`, text-view revision 43).
    pub center: bool,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            display: Display::Normal,
            hidden: false,
            bold: None,
            italic: false,
            transform: Transform::None,
            pre: false,
            marker: None,
            before: None,
            after: None,
            red: false,
            mark: false,
            center: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Simple {
    Tag(String),
    Id(String),
    Class(String),
    Attr(String, char, String), // name, op ('\0' present, '=', '~', '|', '^', '$', '*'), value
    FirstChild,
    LastChild,
    OnlyChild,
    Root,
    Empty,
    Link,
    Not(Vec<Simple>),
    Never,
}

#[derive(Clone, Debug, PartialEq)]
struct Compound {
    parts: Vec<Simple>,
}

#[derive(Clone, Debug, PartialEq)]
struct Selector {
    /// The compounds right to left, each with the combinator to its left (' ', '>', '+', '~').
    chain: Vec<(Compound, char)>,
    pseudo: Pseudo,
    spec: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pseudo {
    None,
    Before,
    After,
}

#[derive(Clone, Debug)]
struct Rule {
    sel: Selector,
    /// Its declarations: an index into `Sheet::decls` (shared by a list's selectors).
    decls: u32,
    order: u32,
}

/// The style sheets of a page, in order.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    /// Every declaration kept, not only those that change text ([`Sheet::keeping_all`]).
    all: bool,
    rules: Vec<Rule>,
    decls: Vec<Vec<(String, String, bool)>>,
    order: u32,
    /// Rules by the key of their last compound (`#id`, `.class`, a tag, or "*").
    index: BTreeMap<String, Vec<u32>>,
}

/// The declarations kept (the rest change nothing in text).
fn wanted(name: &str) -> bool {
    matches!(
        name,
        "display" | "visibility" | "font-weight" | "font" | "font-style" | "text-transform" | "white-space"
            | "list-style" | "list-style-type" | "content" | "color" | "background" | "background-color" | "text-align"
    )
}

/// A colour as (r, g, b, alpha 0..255); None if not understood.
pub fn parse_color(v: &str) -> Option<(u8, u8, u8, u8)> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let h = h.split_whitespace().next().unwrap_or("");
        let d = |s: &str| u8::from_str_radix(s, 16).ok();
        return match h.len() {
            3 | 4 => {
                let c: Vec<u8> = h.chars().filter_map(|c| c.to_digit(16)).map(|x| (x * 17) as u8).collect();
                Some((c[0], c[1], c[2], *c.get(3).unwrap_or(&255)))
            }
            6 | 8 => Some((d(&h[0..2])?, d(&h[2..4])?, d(&h[4..6])?, if h.len() == 8 { d(&h[6..8])? } else { 255 })),
            _ => None,
        };
    }
    if let Some(inner) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
        let inner = inner.trim_end_matches(')');
        let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
        let num = |p: &str, max: f32| -> Option<u8> {
            let (x, pct) = match p.strip_suffix('%') {
                Some(x) => (x.parse::<f32>().ok()?, true),
                None => (p.parse::<f32>().ok()?, false),
            };
            Some((if pct { x * 2.55 } else { x * max }).clamp(0.0, 255.0) as u8)
        };
        if parts.len() >= 3 {
            // alpha: 0..1, or a percentage
            let a = match parts.get(3) {
                Some(p) if p.ends_with('%') => num(p, 1.0).unwrap_or(255),
                Some(p) => p.parse::<f32>().map(|x| (x * 255.0).clamp(0.0, 255.0) as u8).unwrap_or(255),
                None => 255,
            };
            return Some((num(parts[0], 1.0)?, num(parts[1], 1.0)?, num(parts[2], 1.0)?, a));
        }
        return None;
    }
    Some(match v.as_str() {
        "black" => (0, 0, 0, 255),
        "white" => (255, 255, 255, 255),
        "red" => (255, 0, 0, 255),
        "darkred" | "maroon" => (128, 0, 0, 255),
        "crimson" => (220, 20, 60, 255),
        "firebrick" => (178, 34, 34, 255),
        "orangered" => (255, 69, 0, 255),
        "tomato" => (255, 99, 71, 255),
        "green" => (0, 128, 0, 255),
        "blue" => (0, 0, 255, 255),
        "navy" => (0, 0, 128, 255),
        "gray" | "grey" => (128, 128, 128, 255),
        "silver" => (192, 192, 192, 255),
        "yellow" => (255, 255, 0, 255),
        "orange" => (255, 165, 0, 255),
        "purple" => (128, 0, 128, 255),
        "transparent" => (0, 0, 0, 0),
        _ => return None,
    })
}

/// Red-like: the red channel well above the others.
fn reddish((r, g, b, a): (u8, u8, u8, u8)) -> bool {
    a > 128 && r >= 150 && (r as i32) - (g as i32).max(b as i32) >= 90
}

/// A background that stands out from a white page and from a black one.
fn highlight((r, g, b, a): (u8, u8, u8, u8)) -> bool {
    let lum = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
    let sat = r.max(g).max(b) as i32 - r.min(g).min(b) as i32;
    a > 128 && lum < 245 && lum > 40 && sat > 40
}

/// The most rules kept: big sites' sheets are long, and the device has little memory.
pub const RULES_MAX: usize = 6000;

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find("/*") {
        out.push_str(&rest[..p]);
        rest = rest[p + 2..].find("*/").map_or("", |e| &rest[p + 2 + e + 2..]);
    }
    out.push_str(rest);
    out
}

/// The text up to the `}` matching an opening brace already passed; and what follows.
fn block_end(s: &str) -> (&str, &str) {
    let mut depth = 1;
    let mut q = 0u8;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'"' | b'\'' if q == 0 => q = b,
            x if x == q => q = 0,
            b'{' if q == 0 => depth += 1,
            b'}' if q == 0 => {
                depth -= 1;
                if depth == 0 {
                    return (&s[..i], &s[i + 1..]);
                }
            }
            _ => {}
        }
    }
    (s, "")
}

/// Whether a media query list holds for the device.
pub fn media_matches(q: &str) -> bool {
    let q = q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    q.split(',').any(|one| {
        let one = one.trim();
        let (not, one) = match one.strip_prefix("not ") {
            Some(r) => (true, r.trim()),
            None => (false, one.strip_prefix("only ").unwrap_or(one).trim()),
        };
        let mut ok = true;
        for part in one.split(" and ") {
            let p = part.trim();
            let good = if let Some(f) = p.strip_prefix('(').and_then(|f| f.strip_suffix(')')) {
                let (name, val) = f.split_once(':').map_or((f.trim(), ""), |(a, b)| (a.trim(), b.trim()));
                let px = val.trim_end_matches("px").trim().parse::<f32>().ok().map(|v| {
                    if val.ends_with("em") || val.ends_with("rem") {
                        val.trim_end_matches("rem").trim_end_matches("em").trim().parse::<f32>().unwrap_or(0.0) * 16.0
                    } else {
                        v
                    }
                });
                let px = px.or_else(|| {
                    let v = val.trim_end_matches("rem").trim_end_matches("em").trim();
                    v.parse::<f32>().ok().map(|v| v * 16.0)
                });
                let w = MEDIA_WIDTH as f32;
                match name {
                    "max-width" | "max-device-width" => px.is_some_and(|v| w <= v),
                    "min-width" | "min-device-width" => px.is_some_and(|v| w >= v),
                    "orientation" => val == "portrait",
                    "prefers-color-scheme" => val == "light",
                    "prefers-reduced-motion" => val == "reduce",
                    "hover" | "any-hover" => val == "none",
                    "pointer" | "any-pointer" => val == "coarse",
                    "color" | "monochrome" => true,
                    _ => false,
                }
            } else {
                matches!(p, "all" | "screen" | "handheld")
            };
            ok &= good;
        }
        ok != not
    })
}

impl Sheet {
    /// A sheet that keeps every declaration: for laying a page out (crates/layout), not for
    /// its text.
    pub fn keeping_all() -> Sheet {
        Sheet { all: true, ..Sheet::default() }
    }

    /// Adds a style sheet's text (its rules come after those already there).
    pub fn add(&mut self, css: &str) {
        let css = strip_comments(css);
        self.add_text(&css);
    }

    fn add_text(&mut self, css: &str) {
        let mut rest = css;
        while self.rules.len() < RULES_MAX {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if rest.starts_with('@') {
                let brace = rest.find('{');
                let semi = rest.find(';');
                match (brace, semi) {
                    (_, Some(s)) if brace.is_none_or(|b| s < b) => {
                        rest = &rest[s + 1..]; // @import, @charset...: left out
                    }
                    (Some(b), _) => {
                        let head = rest[1..b].trim().to_ascii_lowercase();
                        let (body, after) = block_end(&rest[b + 1..]);
                        if let Some(q) = head.strip_prefix("media") {
                            if media_matches(q) {
                                self.add_text(body);
                            }
                        } else if head.starts_with("supports") || head.starts_with("layer") || head.starts_with("container") {
                            self.add_text(body);
                        }
                        rest = after;
                    }
                    _ => break,
                }
                continue;
            }
            let Some(b) = rest.find('{') else {
                break;
            };
            let sels = &rest[..b];
            let (body, after) = block_end(&rest[b + 1..]);
            rest = after;
            let mut decls = parse_decls(body);
            decls.retain(|d| self.all || wanted(&d.0));
            if decls.is_empty() {
                continue;
            }
            let di = self.decls.len() as u32;
            let mut used = false;
            for s in split_top(sels, ',') {
                // a selector that can never match (:hover, :focus...) is not kept
                let Some(sel) = parse_selector(s.trim()).filter(|s| !s.chain.iter().any(|c| c.0.parts.contains(&Simple::Never))) else {
                    continue;
                };
                self.order += 1;
                let key = key_of(&sel);
                self.index.entry(key).or_default().push(self.rules.len() as u32);
                self.rules.push(Rule { sel, decls: di, order: self.order });
                used = true;
            }
            if used {
                decls.shrink_to_fit();
                self.decls.push(decls);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }
}

/// The bucket a rule is found in: its last compound's id, else a class, else its tag.
fn key_of(sel: &Selector) -> String {
    let parts = sel.chain.first().map(|c| c.0.parts.as_slice()).unwrap_or(&[]);
    for p in parts {
        if let Simple::Id(i) = p {
            return alloc::format!("#{}", i);
        }
    }
    for p in parts {
        if let Simple::Class(c) = p {
            return alloc::format!(".{}", c);
        }
    }
    for p in parts {
        if let Simple::Tag(t) = p {
            return t.clone();
        }
    }
    String::from("*")
}

/// Splits at `sep` outside brackets, parentheses and quotes.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut q = '\0';
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '"' | '\'' if q == '\0' => q = c,
            c if c == q => q = '\0',
            '(' | '[' if q == '\0' => depth += 1,
            ')' | ']' if q == '\0' => depth -= 1,
            c if c == sep && depth == 0 && q == '\0' => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// `name: value [!important]` declarations; names in lower case.
pub fn parse_decls(body: &str) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    for d in split_top(body, ';') {
        let Some((n, v)) = d.split_once(':') else {
            continue;
        };
        let n = n.trim().to_ascii_lowercase();
        let mut v = v.trim();
        let mut imp = false;
        if let Some(p) = v.to_ascii_lowercase().rfind("!important") {
            imp = true;
            v = v[..p].trim();
        }
        if !n.is_empty() && !v.is_empty() && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            out.push((n, v.to_string(), imp));
        }
    }
    out
}

fn ident_end(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '\\' || !c.is_ascii())).unwrap_or(s.len())
}

fn parse_compound(s: &str, pseudo: &mut Pseudo) -> Option<Compound> {
    let mut parts = Vec::new();
    let mut rest = s;
    if rest.starts_with('*') {
        rest = &rest[1..];
    } else {
        let e = ident_end(rest);
        if e > 0 {
            parts.push(Simple::Tag(rest[..e].to_ascii_lowercase()));
            rest = &rest[e..];
        }
    }
    while !rest.is_empty() {
        let c = rest.as_bytes()[0];
        match c {
            b'#' | b'.' => {
                let e = ident_end(&rest[1..]);
                if e == 0 {
                    return None;
                }
                let name = rest[1..1 + e].replace('\\', "");
                parts.push(if c == b'#' { Simple::Id(name) } else { Simple::Class(name) });
                rest = &rest[1 + e..];
            }
            b'[' => {
                let end = rest.find(']')?;
                let inner = rest[1..end].trim();
                rest = &rest[end + 1..];
                let op_at = inner.find(['=', '~', '|', '^', '$', '*']);
                let s = match op_at {
                    None => Simple::Attr(inner.to_ascii_lowercase(), '\0', String::new()),
                    Some(p) => {
                        let opc = inner.as_bytes()[p] as char;
                        let (op, vstart) = if opc == '=' { ('=', p + 1) } else { (opc, p + 2) };
                        let v = inner.get(vstart..).unwrap_or("").trim();
                        let v = v.trim_end_matches([' ', 'i', 's']).trim();
                        let v = v.trim_matches(['"', '\'']);
                        Simple::Attr(inner[..p].trim().to_ascii_lowercase(), op, v.to_string())
                    }
                };
                parts.push(s);
            }
            b':' => {
                let double = rest.starts_with("::");
                let r = &rest[if double { 2 } else { 1 }..];
                let e = ident_end(r);
                let name = r[..e].to_ascii_lowercase();
                rest = &r[e..];
                let mut arg = "";
                if rest.starts_with('(') {
                    let (a, after) = paren(rest)?;
                    arg = a;
                    rest = after;
                }
                match name.as_str() {
                    "before" => *pseudo = Pseudo::Before,
                    "after" => *pseudo = Pseudo::After,
                    "first-child" => parts.push(Simple::FirstChild),
                    "last-child" => parts.push(Simple::LastChild),
                    "only-child" => parts.push(Simple::OnlyChild),
                    "root" => parts.push(Simple::Root),
                    "empty" => parts.push(Simple::Empty),
                    "link" | "any-link" => parts.push(Simple::Link),
                    "not" => {
                        let mut ps = Pseudo::None;
                        let inner = split_top(arg, ',');
                        let mut alts = Vec::new();
                        for a in inner {
                            let c = parse_compound(a.trim(), &mut ps)?;
                            alts.extend(c.parts);
                        }
                        parts.push(Simple::Not(alts));
                    }
                    "is" | "where" | "matches" => {
                        // only a single simple compound is understood
                        let mut ps = Pseudo::None;
                        let c = parse_compound(arg.trim(), &mut ps)?;
                        parts.extend(c.parts);
                    }
                    _ => parts.push(Simple::Never), // :hover, :focus, :checked...
                }
            }
            _ => return None,
        }
    }
    Some(Compound { parts })
}

fn paren(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[1..i], &s[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn spec_of(parts: &[Simple]) -> u32 {
    let mut s = 0;
    for p in parts {
        s += match p {
            Simple::Id(_) => 10_000,
            Simple::Class(_) | Simple::Attr(..) | Simple::FirstChild | Simple::LastChild | Simple::OnlyChild
            | Simple::Root | Simple::Empty | Simple::Link | Simple::Never => 100,
            Simple::Not(inner) => spec_of(inner),
            Simple::Tag(_) => 1,
        };
    }
    s
}

fn parse_selector(s: &str) -> Option<Selector> {
    if s.is_empty() {
        return None;
    }
    // compounds and combinators, left to right
    let mut items: Vec<(String, char)> = Vec::new();
    let mut cur = String::new();
    let mut comb = ' ';
    let mut depth = 0;
    let mut dangling = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' | '[' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            '>' | '+' | '~' if depth == 0 => {
                if !cur.is_empty() {
                    items.push((core::mem::take(&mut cur), comb));
                }
                if items.is_empty() || dangling {
                    return None; // "> p", "p > > q"
                }
                comb = c;
                dangling = true;
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    items.push((core::mem::take(&mut cur), comb));
                    comb = ' ';
                }
            }
            c => {
                cur.push(c);
                dangling = false;
            }
        }
    }
    if dangling {
        return None; // "p >"
    }
    if !cur.is_empty() {
        items.push((cur, comb));
    }
    if items.is_empty() {
        return None;
    }
    let mut pseudo = Pseudo::None;
    let mut chain = Vec::new();
    let mut spec = 0;
    let n = items.len();
    for (i, (text, comb)) in items.into_iter().enumerate().rev() {
        let mut p = Pseudo::None;
        let c = parse_compound(&text, &mut p)?;
        if p != Pseudo::None {
            if i + 1 != n {
                return None; // a pseudo-element only at the end
            }
            pseudo = p;
            spec += 1;
        }
        spec += spec_of(&c.parts);
        chain.push((c, comb));
    }
    Some(Selector { chain, pseudo, spec })
}

fn simple_matches(dom: &Dom, n: usize, s: &Simple) -> bool {
    let Kind::Element { tag, .. } = &dom.nodes[n].kind else {
        return false;
    };
    let siblings = || dom.elements(dom.nodes[n].parent).collect::<Vec<_>>();
    match s {
        Simple::Tag(t) => tag == t,
        Simple::Id(i) => dom.attr(n, "id") == Some(i.as_str()),
        Simple::Class(c) => dom.attr(n, "class").is_some_and(|v| v.split_ascii_whitespace().any(|x| x == c)),
        Simple::Attr(name, op, val) => match dom.attr(n, name) {
            None => false,
            Some(v) => match op {
                '\0' => true,
                '=' => v == val,
                '~' => v.split_ascii_whitespace().any(|x| x == val),
                '|' => v == val || v.starts_with(&alloc::format!("{}-", val)),
                '^' => !val.is_empty() && v.starts_with(val.as_str()),
                '$' => !val.is_empty() && v.ends_with(val.as_str()),
                '*' => !val.is_empty() && v.contains(val.as_str()),
                _ => false,
            },
        },
        Simple::FirstChild => siblings().first() == Some(&n),
        Simple::LastChild => siblings().last() == Some(&n),
        Simple::OnlyChild => siblings().len() == 1,
        Simple::Root => dom.nodes[n].parent == 0,
        Simple::Empty => dom.nodes[n].children.is_empty(),
        Simple::Link => tag == "a" && dom.attr(n, "href").is_some(),
        Simple::Not(inner) => !inner.iter().any(|x| simple_matches(dom, n, x)),
        Simple::Never => false,
    }
}

fn compound_matches(dom: &Dom, n: usize, c: &Compound) -> bool {
    matches!(dom.nodes[n].kind, Kind::Element { .. }) && c.parts.iter().all(|s| simple_matches(dom, n, s))
}

fn prev_element(dom: &Dom, n: usize) -> Option<usize> {
    let sib: Vec<usize> = dom.elements(dom.nodes[n].parent).collect();
    let i = sib.iter().position(|&x| x == n)?;
    if i == 0 { None } else { Some(sib[i - 1]) }
}

fn chain_matches(dom: &Dom, n: usize, chain: &[(Compound, char)]) -> bool {
    let Some(((c, comb), rest)) = chain.split_first() else {
        return true;
    };
    if !compound_matches(dom, n, c) {
        return false;
    }
    if rest.is_empty() {
        return true;
    }
    match comb {
        '>' => {
            let p = dom.nodes[n].parent;
            p != 0 && chain_matches(dom, p, rest)
        }
        '+' => prev_element(dom, n).is_some_and(|p| chain_matches(dom, p, rest)),
        '~' => {
            let mut x = n;
            while let Some(p) = prev_element(dom, x) {
                if chain_matches(dom, p, rest) {
                    return true;
                }
                x = p;
            }
            false
        }
        _ => {
            let mut p = dom.nodes[n].parent;
            while p != 0 {
                if chain_matches(dom, p, rest) {
                    return true;
                }
                p = dom.nodes[p].parent;
            }
            false
        }
    }
}

/// The elements under `root` (not `root` itself) that a selector list matches, in document
/// order; None if it could not be read. `:hover` and pseudo-elements never match.
pub fn select(dom: &Dom, root: usize, selectors: &str, first_only: bool) -> Option<Vec<usize>> {
    let mut sels = Vec::new();
    for s in split_top(selectors, ',') {
        let sel = parse_selector(s.trim())?;
        if sel.pseudo == Pseudo::None {
            sels.push(sel);
        }
    }
    let mut out = Vec::new();
    for n in dom.descendants(root).into_iter().skip(1) {
        if sels.iter().any(|s| chain_matches(dom, n, &s.chain)) {
            out.push(n);
            if first_only {
                break;
            }
        }
    }
    Some(out)
}

/// A `content:` value as text: strings joined, `attr(x)` read, the rest left out; None for
/// `none` / `normal`.
fn content_text(dom: &Dom, n: usize, v: &str) -> Option<String> {
    let v = v.trim();
    if v == "none" || v == "normal" {
        return None;
    }
    let mut out = String::new();
    let mut rest = v;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            let body = &rest[1..];
            let end = body.find(q).unwrap_or(body.len());
            let s = &body[..end];
            // CSS escapes: \A a line break (a space here), \hex a character
            let mut it = s.chars().peekable();
            while let Some(c) = it.next() {
                if c == '\\' {
                    let mut hex = String::new();
                    while let Some(&h) = it.peek() {
                        if h.is_ascii_hexdigit() && hex.len() < 6 {
                            hex.push(h);
                            it.next();
                        } else {
                            break;
                        }
                    }
                    if hex.is_empty() {
                        if let Some(c) = it.next() {
                            out.push(c);
                        }
                    } else {
                        if it.peek() == Some(&' ') {
                            it.next();
                        }
                        match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            Some('\n') => out.push(' '),
                            Some(c) => out.push(c),
                            None => {}
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            rest = body.get(end + 1..).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("attr(") {
            let end = r.find(')').unwrap_or(r.len());
            out.push_str(dom.attr(n, r[..end].trim()).unwrap_or(""));
            rest = r.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            rest = &rest[end..]; // counters, images, quotes: left out
        }
    }
    Some(out)
}

fn apply(st: &mut Style, inh: &Style, dom: &Dom, n: usize, name: &str, v: &str, pseudo: Pseudo) {
    let lv = v.trim().to_ascii_lowercase();
    let first = lv.split_ascii_whitespace().next().unwrap_or("");
    let inherit = lv == "inherit";
    match name {
        "display" => {
            st.display = match first {
                "none" => Display::None,
                "block" | "flex" | "grid" | "table" | "flow-root" | "table-row" | "table-caption" => Display::Block,
                "inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "table-cell" => Display::Inline,
                "list-item" => Display::ListItem,
                _ => st.display,
            }
        }
        "visibility" => st.hidden = if inherit { inh.hidden } else { first == "hidden" || first == "collapse" },
        "font-weight" => {
            st.bold = if inherit {
                inh.bold
            } else {
                match first {
                    "bold" | "bolder" => Some(true),
                    "normal" | "lighter" => Some(false),
                    w => w.parse::<u32>().ok().map(|w| w >= 600),
                }
            }
        }
        "font" => {
            if lv.split_ascii_whitespace().any(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600 && n <= 1000)) {
                st.bold = Some(true);
            }
            if lv.split_ascii_whitespace().any(|w| w == "italic" || w == "oblique") {
                st.italic = true;
            }
        }
        "font-style" => st.italic = if inherit { inh.italic } else { first == "italic" || first == "oblique" },
        "text-transform" => {
            st.transform = match first {
                "uppercase" => Transform::Upper,
                "lowercase" => Transform::Lower,
                "capitalize" => Transform::Capitalize,
                "none" => Transform::None,
                _ => inh.transform,
            }
        }
        "white-space" => st.pre = if inherit { inh.pre } else { first.starts_with("pre") || first == "break-spaces" },
        "list-style" | "list-style-type" => {
            if lv.split_ascii_whitespace().any(|w| w == "none") {
                st.marker = Some(false);
            } else if name == "list-style-type" || lv.contains("disc") || lv.contains("decimal") || lv.contains("circle") || lv.contains("square") {
                st.marker = Some(true);
            }
        }
        "color" => {
            st.red = if inherit { inh.red } else { parse_color(&lv).is_some_and(reddish) };
        }
        "background" | "background-color" => {
            let c = lv.split_ascii_whitespace().find_map(|w| parse_color(w)).or_else(|| parse_color(&lv));
            if let Some(c) = c {
                st.mark = highlight(c);
            } else if lv == "none" || lv == "transparent" {
                st.mark = false;
            }
        }
        "text-align" => st.center = if inherit { inh.center } else { first == "center" },
        "content" => {
            let t = content_text(dom, n, v);
            match pseudo {
                Pseudo::Before => st.before = t,
                Pseudo::After => st.after = t,
                Pseudo::None => {}
            }
        }
        _ => {}
    }
}

/// Every element's style: the default sheet, the page's sheets, then `style=""`. `None`
/// for nodes that are not elements.
pub fn compute(dom: &Dom, sheet: &Sheet) -> Vec<Option<Style>> {
    let mut out: Vec<Option<Style>> = alloc::vec![None; dom.nodes.len()];
    let order = dom.descendants(0);
    for n in order {
        let Kind::Element { tag, .. } = &dom.nodes[n].kind else {
            continue;
        };
        let p = dom.nodes[n].parent;
        let inh = out.get(p).and_then(|s| s.clone()).unwrap_or_default();
        // inherited properties start from the parent's
        let mut st = Style {
            red: inh.red,
            center: inh.center,
            hidden: inh.hidden,
            bold: inh.bold,
            italic: inh.italic,
            transform: inh.transform,
            pre: inh.pre,
            marker: if matches!(tag.as_str(), "li") { inh.marker } else { None },
            ..Style::default()
        };
        if matches!(tag.as_str(), "ul" | "ol" | "menu") {
            st.marker = None;
        }
        if tag == "mark" {
            st.mark = true; // the browser's own sheet
        }
        if crate::html::italic_tag(tag) {
            st.italic = true;
        }
        if tag == "center" {
            st.center = true;
        }
        if dom.attr(n, "hidden").is_some() {
            st.display = Display::None;
        }
        // matching rules, sorted by (important, specificity, order)
        let mut hits = rule_hits(dom, sheet, n, tag);
        let inline = dom.attr(n, "style").map(parse_decls).unwrap_or_default();
        for (name, v, imp) in &inline {
            hits.push((*imp, 1_000_000, u32::MAX, name, v, Pseudo::None));
        }
        hits.sort_by_key(|h| (h.0, h.1, h.2));
        for (_, _, _, name, v, pseudo) in hits {
            apply(&mut st, &inh, dom, n, name, v, pseudo);
        }
        // a background only marks inline text: a coloured box around a block is left out
        let inline_el = match st.display {
            Display::Inline => true,
            Display::Normal => !matches!(
                tag.as_str(),
                "div" | "p" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside" | "body" | "html"
                    | "ul" | "ol" | "li" | "table" | "tr" | "td" | "th" | "form" | "h1" | "h2" | "h3" | "h4" | "h5"
                    | "h6" | "blockquote" | "pre" | "figure" | "dl" | "dd" | "dt"
            ),
            _ => false,
        };
        if !inline_el {
            st.mark = false;
        }
        // list items under a list whose style said none
        if tag == "li" && st.marker.is_none() {
            st.marker = out.get(p).and_then(|s| s.as_ref()).and_then(|s| s.marker);
        }
        out[n] = Some(st);
    }
    out
}

type Hit<'a> = (bool, u32, u32, &'a str, &'a str, Pseudo);

/// The sheet's declarations for element `n` (its tag `tag`): (important, specificity,
/// order, name, value, pseudo-element), not yet sorted.
fn rule_hits<'a>(dom: &Dom, sheet: &'a Sheet, n: usize, tag: &str) -> Vec<Hit<'a>> {
    let mut hits: Vec<Hit<'a>> = Vec::new();
    let mut keys: Vec<String> = alloc::vec![String::from("*"), String::from(tag)];
    if let Some(i) = dom.attr(n, "id") {
        keys.push(alloc::format!("#{}", i));
    }
    if let Some(cl) = dom.attr(n, "class") {
        for c in cl.split_ascii_whitespace().take(16) {
            keys.push(alloc::format!(".{}", c));
        }
    }
    keys.sort();
    keys.dedup();
    for k in &keys {
        let Some(list) = sheet.index.get(k) else {
            continue;
        };
        for &ri in list {
            let r = &sheet.rules[ri as usize];
            if !chain_matches(dom, n, &r.sel.chain) {
                continue;
            }
            for (name, v, imp) in &sheet.decls[r.decls as usize] {
                hits.push((*imp, r.sel.spec, r.order, name, v, r.sel.pseudo));
            }
        }
    }
    hits
}

/// Element `n`'s own declarations (not `::before`/`::after`), the sheet's and its `style`
/// attribute's, given to `f` as (name, value) in cascade order: a later one wins. No
/// inheritance: the caller does it (crates/layout).
pub fn declared(dom: &Dom, sheet: &Sheet, n: usize, f: &mut dyn FnMut(&str, &str)) {
    let Some(tag) = dom.tag(n) else {
        return;
    };
    let mut hits = rule_hits(dom, sheet, n, tag);
    let inline = dom.attr(n, "style").map(parse_decls).unwrap_or_default();
    for (name, v, imp) in &inline {
        hits.push((*imp, 1_000_000, u32::MAX, name, v, Pseudo::None));
    }
    hits.sort_by_key(|h| (h.0, h.1, h.2));
    for (_, _, _, name, v, pseudo) in hits {
        if pseudo == Pseudo::None {
            f(name, v);
        }
    }
}

/// The style sheets in a tree: `<style>` elements' text in order (media allowing) and the
/// addresses of `<link rel=stylesheet>`, resolved against `base`.
pub fn sheets_in(dom: &Dom, base: &str) -> (String, Vec<String>) {
    let mut inline = String::new();
    let mut links = Vec::new();
    for n in dom.descendants(0) {
        match dom.tag(n) {
            Some("style") => {
                if dom.attr(n, "media").is_none_or(media_matches) {
                    inline.push_str(&dom.text_of(n));
                    inline.push('\n');
                }
            }
            Some("link") => {
                let rel = dom.attr(n, "rel").unwrap_or("").to_ascii_lowercase();
                if rel.split_ascii_whitespace().any(|r| r == "stylesheet")
                    && !rel.contains("alternate")
                    && dom.attr(n, "media").is_none_or(media_matches)
                {
                    if let Some(h) = dom.attr(n, "href") {
                        links.push(crate::url::resolve(base, h.trim()));
                    }
                }
            }
            _ => {}
        }
    }
    (inline, links)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom;

    fn style_of(html: &str, css: &str, id: &str) -> Style {
        let d = dom::parse(html);
        let mut s = Sheet::default();
        s.add(css);
        let st = compute(&d, &s);
        let n = d.descendants(0).into_iter().find(|&n| d.attr(n, "id") == Some(id)).unwrap();
        st[n].clone().unwrap()
    }

    #[test]
    fn cascading() {
        let h = "<div class='nav main'><ul id=u><li id=a>x</li><li id=b>y</li></ul></div><p id=p style='font-weight:bold'>t</p>";
        assert_eq!(style_of(h, ".nav { display: none }", "u").display, Display::Normal); // not inherited
        assert_eq!(style_of(h, ".nav ul { display: none }", "u").display, Display::None);
        assert_eq!(style_of(h, "div > ul > li:first-child { display:none }", "a").display, Display::None);
        assert_eq!(style_of(h, "li + li { visibility: hidden }", "b").hidden, true);
        assert_eq!(style_of(h, "li + li { visibility: hidden }", "a").hidden, false);
        assert_eq!(style_of(h, "#u { list-style: none }", "a").marker, Some(false));
        assert_eq!(style_of(h, "p { font-weight: normal }", "p").bold, Some(true)); // style="" wins
        assert_eq!(style_of(h, "p { font-weight: normal !important }", "p").bold, Some(false));
        assert_eq!(style_of(h, "#p { text-transform: uppercase } p { text-transform: none }", "p").transform, Transform::Upper);
        assert_eq!(style_of(h, "@media print { p { display:none } } @media (max-width: 600px) { #p { display:block } }", "p").display, Display::Block);
        assert_eq!(style_of(h, "@media (min-width: 1024px) { #p { display:none } }", "p").display, Display::Normal);
        assert_eq!(style_of(h, "p::before { content: \"\\2192  \" attr(id) }", "p").before.as_deref(), Some("\u{2192} p"));
        assert_eq!(style_of(h, "li:not(#a) { display:none } a:hover{display:none}", "a").display, Display::Normal);
        assert_eq!(style_of(h, "[class~=main] [id^=u] { display:none } /* c */", "u").display, Display::None);
        assert_eq!(style_of("<p id=q hidden>x</p>", "", "q").display, Display::None);
        assert!(style_of(h, "div { color: #c00 }", "a").red); // inherited
        assert!(!style_of(h, "div { color: #333 }", "a").red);
        assert!(style_of("<p>a <span id=s>b</span></p>", "span { background: rgb(255 240 0) }", "s").mark);
        assert!(!style_of("<div id=s>b</div>", "div { background: yellow }", "s").mark);
        assert_eq!(parse_color("rgba(10, 20, 30, 0.5)"), Some((10, 20, 30, 127)));
        assert_eq!(parse_color("#fA0"), Some((255, 170, 0, 255)));
    }

    #[test]
    fn selecting() {
        let d = dom::parse("<div id=m><p class=a>1</p><p>2</p><span class=a>3</span></div><p class=a>4</p>");
        let texts = |v: Vec<usize>| v.into_iter().map(|n| d.text_of(n)).collect::<Vec<_>>();
        assert_eq!(texts(select(&d, 0, "#m .a", false).unwrap()), ["1", "3"]);
        assert_eq!(texts(select(&d, 0, "p.a, span", false).unwrap()), ["1", "3", "4"]);
        assert_eq!(texts(select(&d, 0, "p", true).unwrap()), ["1"]);
        assert!(select(&d, 0, "p >", false).is_none());
        assert!(select(&d, 0, "> p", false).is_none());
        assert_eq!(texts(select(&d, 0, "div>p + p", false).unwrap()), ["2"]);
    }

    #[test]
    fn finding_sheets() {
        let d = dom::parse("<link rel=stylesheet href=a.css><link rel='alternate stylesheet' href=b.css><link rel=stylesheet media=print href=c.css><style>p{}</style>");
        let (inline, links) = sheets_in(&d, "https://x.test/d/");
        assert_eq!(links, ["https://x.test/d/a.css"]);
        assert!(inline.contains("p{}"));
    }
}
