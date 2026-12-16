//! HTML to a page, our own small converter: no layout. It keeps what reads well as text:
//! the title, headings, paragraphs, lists, quotes, bold, links, preformatted text, rules,
//! tables a row a line (cells between " | "), images' alt text. Scripts, styles, forms'
//! fields and embedded things are left out.
//!
//! Two ways in: `to_doc` reads the page as it goes (any size, no CSS); `tree_to_doc` walks a
//! `dom::Dom`, with the computed styles of `css::compute` if given (CSS's text-relevant
//! rules: hidden elements, display, bold, text-transform, white-space, list markers,
//! `::before` / `::after`, red text and highlighted backgrounds as the text view's spans).
//! Italic (`<em>`, `font-style`) and centred blocks (`<center>`, `text-align`) use the text
//! view's revision-43 spans `{i|` and `{c|`; older systems show them as plain text.
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::css::{Display, Style, Transform};
use crate::doc::{escape_into, fold, guard_start, Doc};
use crate::form::{self, Field, Kind as FieldKind};
use crate::dom::{Dom, Kind};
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
    /// The text view's spans open now ('r' red, '1' a highlight), and how many of them are
    /// written into the line.
    spans: Vec<char>,
    spans_shown: usize,
    /// Scripts ran: `javascript:` links are kept.
    scripting: bool,
    /// Centred blocks open (`<center>`, `text-align: center`).
    center: u32,
    /// Styles were computed: italic and centring come from them, not from the tags.
    css: bool,
    /// The form being read (an index into `d.forms`).
    cur_form: Option<usize>,
    /// A `<button>` whose text is its label: (form, field, text so far).
    button_cap: Option<(usize, usize, String)>,
    /// A `<label>` being read: (its `for`, its text, the field inside it).
    label_cap: Option<(String, String, Option<(usize, usize)>)>,
    /// Labels by the id they are for, and fields by id: matched at the end.
    labels: Vec<(String, String)>,
    field_ids: Vec<(String, usize, usize)>,
}

impl Conv {
    fn push_text(&mut self, s: &str) {
        if !self.skip.is_empty() {
            return;
        }
        if let Some((_, _, t)) = self.button_cap.as_mut() {
            t.push_str(s); // a button's text is its label, not page text
            return;
        }
        if let Some((_, t, _)) = self.label_cap.as_mut() {
            if t.len() < 200 {
                t.push_str(s);
            }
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

    /// Bold, spans and a link that a paragraph break cut, opened again before the next text.
    fn open_pending(&mut self) {
        while self.spans_shown < self.spans.len() {
            if self.space && !self.line.is_empty() && !self.line.ends_with(' ') {
                self.line.push(' ');
                self.space = false;
            }
            self.line.push('{');
            self.line.push(self.spans[self.spans_shown]);
            self.line.push('|');
            self.spans_shown += 1;
        }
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

    fn span_on(&mut self, k: char) {
        if self.spans.len() < 4 {
            self.spans.push(k);
        }
    }

    fn span_off(&mut self) {
        if self.spans.pop().is_some() && self.spans_shown > self.spans.len() {
            self.spans_shown -= 1;
            if self.line.ends_with('|') && self.line.len() >= 3 && self.line.as_bytes()[self.line.len() - 3] == b'{' {
                let l = self.line.len();
                self.line.truncate(l - 3); // nothing inside: no marks
            } else {
                self.line.push('}');
            }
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

    /// Starts a link's text (`[`); `close_link` ends it.
    fn open_link(&mut self, target: String) {
        let n = self.d.link(target);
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
        for _ in 0..self.spans_shown {
            self.line.push('}');
        }
        self.spans_shown = 0;
        // preformatted lines keep their indent: the text view's indent marks, about two
        // spaces a level (it drops spaces at a line's start)
        let lead = if self.pre > 0 { self.line.len() - self.line.trim_start_matches(' ').len() } else { 0 };
        let t = self.line.trim();
        if !t.is_empty() && t != "****" {
            let mut b = String::new();
            for _ in 0..self.quote.min(1) {
                b.push_str("> ");
            }
            let centred = self.center > 0 && self.pre == 0;
            let ct;
            let t = if centred {
                ct = format!("{{c|{}}}", t); // revision 43: the whole block centred
                ct.as_str()
            } else {
                t
            };
            if self.heading > 0 {
                b.push_str(if self.heading == 1 { "# " } else { "## " });
                b.push_str(t);
            } else if let Some(m) = self.marker.take() {
                b.push_str(&m);
                b.push_str(t);
            } else if b.is_empty() && lead > 0 {
                for _ in 0..lead.div_ceil(2).min(3) {
                    b.push(':');
                }
                b.push(' ');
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

    /// Adds a field to the form being read; its place, or None outside a form.
    fn add_field(&mut self, f: Field, attrs: &[(String, String)]) -> Option<(usize, usize)> {
        let fi = self.cur_form?;
        let fields = &mut self.d.forms[fi].fields;
        if fields.len() >= form::FIELDS_MAX {
            return None;
        }
        fields.push(f);
        let ii = fields.len() - 1;
        if let Some(id) = attr(attrs, "id").filter(|i| !i.is_empty()) {
            self.field_ids.push((String::from(id), fi, ii));
        }
        if let Some((for_id, _, inner)) = self.label_cap.as_mut() {
            if for_id.is_empty() && inner.is_none() {
                *inner = Some((fi, ii));
            }
        }
        Some((fi, ii))
    }

    /// Writes field (fi, ii)'s control into the line: a link to `f:FI.II`.
    fn put_control(&mut self, fi: usize, ii: usize) {
        if self.link.is_some() || !self.skip.is_empty() || self.button_cap.is_some() {
            return; // never a link inside a link
        }
        let s = form::shown(&self.d.forms[fi].fields[ii]);
        if s.is_empty() {
            return;
        }
        self.open_pending();
        if !self.line.is_empty() && !self.line.ends_with(' ') {
            self.line.push(' '); // a control is a box: always apart from the text before it
        }
        self.line.push('[');
        escape_into(&mut self.line, &s);
        self.line.push_str(&format!("](f:{}.{})", fi, ii));
        self.space = true;
    }

    fn field_label(attrs: &[(String, String)], fallback: &str) -> String {
        for k in ["placeholder", "aria-label", "title"] {
            if let Some(v) = attr(attrs, k).map(str::trim).filter(|v| !v.is_empty()) {
                return String::from(v);
            }
        }
        // a name such as "region": "Region"
        let mut c = fallback.chars();
        match c.next() {
            Some(f) => f.to_uppercase().chain(c).collect(),
            None => String::new(),
        }
    }

    fn input(&mut self, attrs: &[(String, String)]) {
        let ty = attr(attrs, "type").unwrap_or("text").trim().to_ascii_lowercase();
        let kind = match ty.as_str() {
            "hidden" => FieldKind::Hidden,
            "password" => FieldKind::Password,
            "checkbox" => FieldKind::Check,
            "radio" => FieldKind::Radio,
            "submit" | "image" => FieldKind::Submit,
            "button" | "reset" | "file" | "color" | "range" => return,
            _ => FieldKind::Text,
        };
        let name = String::from(attr(attrs, "name").unwrap_or(""));
        let mut value = String::from(attr(attrs, "value").unwrap_or(""));
        let label = match kind {
            FieldKind::Submit => {
                if value.is_empty() {
                    value = String::from(attr(attrs, "alt").filter(|a| !a.is_empty()).unwrap_or("Submit"));
                }
                value.clone()
            }
            FieldKind::Check | FieldKind::Radio => {
                Self::field_label(attrs, if name.is_empty() { "Choice" } else { &name })
            }
            _ => Self::field_label(attrs, if name.is_empty() { "Text" } else { &name }),
        };
        let checked = attr(attrs, "checked").is_some();
        let f = Field { kind, name, value, label, options: Vec::new(), checked };
        if let Some((fi, ii)) = self.add_field(f, attrs) {
            self.put_control(fi, ii);
        }
    }

    /// A `<textarea>` and its text.
    fn textarea(&mut self, attrs: &[(String, String)], text: &str) {
        if !self.skip.is_empty() {
            return;
        }
        let name = String::from(attr(attrs, "name").unwrap_or(""));
        let label = Self::field_label(attrs, if name.is_empty() { "Text" } else { &name });
        let f = Field { kind: FieldKind::Area, name, value: String::from(text.trim_start_matches('\n')), label, options: Vec::new(), checked: false };
        if let Some((fi, ii)) = self.add_field(f, attrs) {
            self.put_control(fi, ii);
        }
    }

    /// A `<select>` and its options: (shown, value, selected).
    fn select(&mut self, attrs: &[(String, String)], opts: Vec<(String, String, bool)>) {
        if !self.skip.is_empty() || opts.is_empty() {
            return;
        }
        let name = String::from(attr(attrs, "name").unwrap_or(""));
        let value = opts.iter().find(|o| o.2).unwrap_or(&opts[0]).1.clone();
        let label = Self::field_label(attrs, if name.is_empty() { "Choice" } else { &name });
        let options = opts.into_iter().take(200).map(|(s, v, _)| (s, v)).collect();
        let f = Field { kind: FieldKind::Select, name, value, label, options, checked: false };
        if let Some((fi, ii)) = self.add_field(f, attrs) {
            self.put_control(fi, ii);
        }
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
            "form" => {
                self.flush();
                self.cur_form = None;
                if self.d.forms.len() < form::FORMS_MAX {
                    let action = form::action_url(&self.base, attr(attrs, "action").unwrap_or(""));
                    let post = attr(attrs, "method").is_some_and(|m| m.trim().eq_ignore_ascii_case("post"));
                    self.d.forms.push(form::Form { action, post, fields: Vec::new() });
                    self.cur_form = Some(self.d.forms.len() - 1);
                }
            }
            "input" => self.input(attrs),
            "button" => {
                let ty = attr(attrs, "type").unwrap_or("submit").trim().to_ascii_lowercase();
                if ty == "submit" && self.button_cap.is_none() {
                    let name = String::from(attr(attrs, "name").unwrap_or(""));
                    let value = String::from(attr(attrs, "value").unwrap_or(""));
                    let f = Field { kind: FieldKind::Submit, name, value, label: String::new(), options: Vec::new(), checked: false };
                    if let Some((fi, ii)) = self.add_field(f, attrs) {
                        self.button_cap = Some((fi, ii, String::new()));
                    }
                }
            }
            "label" => {
                let for_id = String::from(attr(attrs, "for").unwrap_or(""));
                self.label_cap = Some((for_id, String::new(), None));
            }
            "b" | "strong" => self.bold_on(),
            t if italic_tag(t) && !self.css => self.span_on('i'),
            "center" if !self.css => {
                self.flush();
                self.center += 1;
            }
            "a" => {
                self.close_link();
                self.reopen_link = None;
                let href = attr(attrs, "href").unwrap_or("").trim();
                let sch = url::scheme(href);
                if self.scripting && sch.as_deref() == Some("javascript") {
                    self.open_link(String::from(href));
                    return;
                }
                let ok = !href.is_empty()
                    && !href.starts_with('#')
                    && !matches!(sch.as_deref(), Some("javascript" | "mailto" | "tel" | "data"));
                if ok {
                    let u = url::resolve(&self.base, href);
                    self.open_link(u);
                }
            }
            "img" => {
                let alt = attr(attrs, "alt").unwrap_or("").trim();
                // a picture worth offering: a real address, not a tracking pixel, not marked
                // as decoration (alt="", aria-hidden), not inside a link (the link wins)
                let src = attr(attrs, "src").filter(|s| !s.trim().is_empty()).or_else(|| attr(attrs, "data-src")).unwrap_or("").trim();
                let size = |k| attr(attrs, k).and_then(|v| v.trim().trim_end_matches("px").parse::<u32>().ok());
                let tiny = size("width").is_some_and(|w| w <= 2) || size("height").is_some_and(|h| h <= 2);
                let decor = attr(attrs, "alt").is_some_and(|a| a.trim().is_empty()) || attr(attrs, "aria-hidden") == Some("true");
                let sch = url::scheme(src);
                let offer = !src.is_empty() && !tiny && !decor && self.link.is_none() && self.button_cap.is_none()
                    && matches!(sch.as_deref(), None | Some("http" | "https"));
                if offer {
                    let label = if alt.is_empty() { String::from("Picture") } else { format!("Picture: {}", form::short(alt, 40)) };
                    self.space = true; // a box: apart from the text before it
                    self.open_link(format!("img:{}", url::resolve(&self.base, src)));
                    self.push_text(&label);
                    self.close_link();
                    self.space = true;
                } else if !alt.is_empty() && !tiny {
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
            "form" => {
                self.flush();
                self.cur_form = None;
            }
            "button" => {
                if let Some((fi, ii, text)) = self.button_cap.take() {
                    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let f = &mut self.d.forms[fi].fields[ii];
                    f.label = if !t.is_empty() { t } else if !f.value.is_empty() { f.value.clone() } else { String::from("Submit") };
                    self.put_control(fi, ii);
                }
            }
            "label" => {
                if let Some((for_id, text, inner)) = self.label_cap.take() {
                    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !t.is_empty() {
                        if !for_id.is_empty() {
                            self.labels.push((for_id, t));
                        } else if let Some((fi, ii)) = inner {
                            self.d.forms[fi].fields[ii].label = t;
                        }
                    }
                }
            }
            "b" | "strong" => self.bold_off(),
            t if italic_tag(t) && !self.css => self.span_off(),
            "center" if !self.css => {
                self.flush();
                self.center = self.center.saturating_sub(1);
            }
            "a" => {
                self.close_link();
                self.reopen_link = None;
            }
            t if block(t) => self.flush(),
            _ => {}
        }
    }
}

/// Elements shown in italic by their kind.
pub fn italic_tag(t: &str) -> bool {
    matches!(t, "em" | "i" | "cite" | "dfn" | "var")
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

/// A `<select>`'s options in its inner HTML: (shown, value, selected).
fn options_in(s: &str) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let low = s.to_ascii_lowercase();
    let mut at = 0;
    while let Some(p) = low[at..].find("<option") {
        let start = at + p + 7;
        let Some(gt) = s[start..].find('>') else { break };
        let attrs = parse_attrs(&s[start..start + gt]);
        let text_at = start + gt + 1;
        let end = s[text_at..].find('<').map_or(s.len(), |e| text_at + e);
        let text: String = entities(&s[text_at..end]).split_whitespace().collect::<Vec<_>>().join(" ");
        let value = attr(&attrs, "value").map(String::from).unwrap_or_else(|| text.clone());
        out.push((text, value, attr(&attrs, "selected").is_some()));
        at = end;
    }
    out
}

/// Where `</name` starts in s (any case), or s's length.
pub fn find_end_tag(s: &str, name: &str) -> usize {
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

fn conv(base: &str) -> Conv {
    Conv {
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
        spans: Vec::new(),
        spans_shown: 0,
        scripting: false,
        center: 0,
        css: false,
        cur_form: None,
        button_cap: None,
        label_cap: None,
        labels: Vec::new(),
        field_ids: Vec::new(),
    }
}

/// `html` (from `base`) as a page.
pub fn to_doc(base: &str, html: &str) -> Doc {
    let mut c = conv(base);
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
        if name == "select" {
            let e = find_end_tag(rest, "select");
            c.select(&attrs, options_in(&rest[..e]));
            rest = &rest[e..];
            if let Some(gt) = rest.find('>') {
                rest = &rest[gt + 1..];
            }
            continue;
        }
        if matches!(name.as_str(), "script" | "style" | "textarea" | "title" | "xmp") {
            let e = find_end_tag(rest, &name);
            if name == "textarea" {
                c.textarea(&attrs, &entities(&rest[..e]));
            }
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
    finish(c)
}

fn finish(mut c: Conv) -> Doc {
    c.flush();
    for (id, fi, ii) in core::mem::take(&mut c.field_ids) {
        if let Some((_, t)) = c.labels.iter().find(|(f, _)| *f == id) {
            c.d.forms[fi].fields[ii].label = t.clone();
        }
    }
    c.d.title = fold(&c.title);
    if c.d.title.is_empty() {
        if let Some(h) = c.d.blocks.iter().find(|b| b.starts_with("# ")) {
            c.d.title = String::from(h[2..].trim());
        }
    }
    c.d
}

/// Elements whose own kind is a block or a list item, or a table's part.
fn blockish(t: &str) -> bool {
    block(t) || matches!(t, "p" | "li" | "dt" | "ul" | "ol" | "blockquote" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// The element as the converter should take it, by its display; None to leave it out.
fn as_tag<'a>(t: &'a str, st: Option<&Style>) -> Option<&'a str> {
    let Some(st) = st else {
        return Some(t);
    };
    if st.display == Display::None || st.hidden {
        return None;
    }
    let table = matches!(t, "table" | "tr" | "td" | "th" | "thead" | "tbody" | "tfoot" | "caption" | "br" | "hr" | "img");
    Some(match st.display {
        Display::Block if !blockish(t) && !table && t != "a" => "div",
        Display::Inline if blockish(t) && !table => "span",
        Display::ListItem if t != "li" => "li",
        _ => t,
    })
}

fn transformed(s: &str, tr: Transform) -> String {
    match tr {
        Transform::None => String::from(s),
        Transform::Upper => s.to_uppercase(),
        Transform::Lower => s.to_lowercase(),
        Transform::Capitalize => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                start = c.is_whitespace() || c == '-' || c == '(' || c == '"';
            }
            out
        }
    }
}

fn is_bold_tag(t: &str) -> bool {
    matches!(t, "b" | "strong" | "th" | "dt")
}

/// What an element opened, to close at its end.
#[derive(Clone, Copy, Default)]
struct Opened {
    bold: bool,
    center: bool,
    pre: bool,
    spans: u8,
    gap: bool,
    link: bool,
}

/// A tree (from `base`) as a page: `styles` from `css::compute` (None: no CSS); `scripting`
/// true when scripts ran, so `<noscript>` is left out and `javascript:` links kept; elements
/// in `actions` (those with click handlers) become links to `js:N`, N the node.
pub fn tree_to_doc(
    base: &str,
    dom: &Dom,
    styles: Option<&[Option<Style>]>,
    scripting: bool,
    actions: Option<&BTreeSet<usize>>,
) -> Doc {
    walk_tree(base, dom, 0, styles, scripting, actions, false)
}

/// The article at element `root` (`article::find`) as a document: the page's title, the
/// article's text, without menus, asides, footers and forms inside it, and without
/// scripts' buttons.
pub fn article_doc(base: &str, dom: &Dom, root: usize, styles: Option<&[Option<Style>]>) -> Doc {
    walk_tree(base, dom, root, styles, false, None, true)
}

fn walk_tree(
    base: &str,
    dom: &Dom,
    root: usize,
    styles: Option<&[Option<Style>]>,
    scripting: bool,
    actions: Option<&BTreeSet<usize>>,
    article: bool,
) -> Doc {
    let mut c = conv(base);
    if article {
        // the page's <base> still counts for the article's links
        if let Some(b) = dom.find_tag("base").and_then(|n| dom.attr(n, "href")) {
            c.base = url::resolve(base, b);
        }
    }
    c.scripting = scripting;
    c.css = styles.is_some();
    if let Some(t) = dom.find_tag("title") {
        c.title = dom.text_of(t).split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let style = |n: usize| styles.and_then(|s| s.get(n)).and_then(|s| s.as_ref());
    // (node, entering, the tag taken, what was opened)
    let mut stack: Vec<(usize, bool, &str, Opened)> = alloc::vec![(root, true, "", Opened::default())];
    while let Some((n, enter, tag, opened)) = stack.pop() {
        match &dom.nodes[n].kind {
            Kind::Document => {
                for &ch in dom.nodes[n].children.iter().rev() {
                    stack.push((ch, true, "", Opened::default()));
                }
            }
            Kind::Text(t) => {
                let parent = style(dom.nodes[n].parent);
                match parent.map(|s| s.transform) {
                    Some(tr) if tr != Transform::None => c.push_text(&transformed(t, tr)),
                    _ => c.push_text(t),
                }
            }
            Kind::Element { tag: t, attrs } if enter => {
                let st = style(n);
                let Some(tag) = as_tag(t, st) else {
                    continue;
                };
                if article && crate::article::left_out(t) {
                    continue;
                }
                if tag == "select" {
                    let mut opts = Vec::new();
                    for d in dom.descendants(n) {
                        if let Kind::Element { tag: ot, attrs: oa } = &dom.nodes[d].kind {
                            if ot == "option" {
                                let text: String = dom.text_of(d).split_whitespace().collect::<Vec<_>>().join(" ");
                                let value = attr(oa, "value").map(String::from).unwrap_or_else(|| text.clone());
                                opts.push((text, value, attr(oa, "selected").is_some()));
                            }
                        }
                    }
                    c.select(attrs, opts);
                    continue;
                }
                if tag == "textarea" {
                    c.textarea(attrs, &dom.text_of(n));
                    continue;
                }
                if skipped(tag) || tag == "title" || (tag == "noscript" && scripting) {
                    continue;
                }
                let tag = if tag == "xmp" { "pre" } else { tag };
                let act = actions.is_some_and(|a| a.contains(&n));
                let tag = if act && tag == "a" { "span" } else { tag };
                let pst = style(dom.nodes[n].parent);
                let tag = match st.and_then(|s| s.bold) {
                    Some(false) if matches!(tag, "b" | "strong") => "span",
                    _ => tag,
                };
                let mut o = Opened::default();
                if tag == "span" && blockish(t) {
                    c.space = true; // blocks laid in a row (menus): words apart
                    o.gap = true;
                }
                c.start(tag, attrs);
                if act {
                    c.close_link();
                    c.reopen_link = None;
                    c.open_link(format!("js:{}", n));
                    o.link = true;
                    let ty = dom.attr(n, "type").unwrap_or("").to_ascii_lowercase();
                    if tag == "input" && matches!(ty.as_str(), "button" | "submit" | "reset" | "image") {
                        let v = dom.attr(n, "value").unwrap_or(if ty == "submit" { "Submit" } else { "Button" });
                        c.push_text(v);
                    }
                }
                if let Some(st) = st {
                    if tag == "li" && st.marker == Some(false) {
                        c.marker = None;
                    }
                    if st.bold == Some(true) && !is_bold_tag(tag) && pst.and_then(|p| p.bold) != Some(true) {
                        c.bold_on();
                        o.bold = true;
                    }
                    if st.center && !pst.is_some_and(|p| p.center) {
                        c.flush();
                        c.center += 1;
                        o.center = true;
                    }
                    if st.pre && !pst.is_some_and(|p| p.pre) && tag != "pre" {
                        c.flush();
                        c.pre += 1;
                        o.pre = true;
                    }
                    let italic = st.italic && !pst.is_some_and(|p| p.italic);
                    for k in [st.red.then_some('r'), st.mark.then_some('1'), italic.then_some('i')].into_iter().flatten() {
                        c.span_on(k);
                        o.spans += 1;
                    }
                    if let Some(b) = &st.before {
                        c.push_text(&transformed(b, st.transform));
                    }
                } else if tag == "mark" {
                    c.span_on('1');
                    o.spans += 1;
                }
                stack.push((n, false, tag, o));
                for &ch in dom.nodes[n].children.iter().rev() {
                    stack.push((ch, true, "", Opened::default()));
                }
            }
            Kind::Element { .. } => {
                if let Some(a) = style(n).and_then(|s| s.after.as_ref()) {
                    c.push_text(&transformed(a, style(n).map_or(Transform::None, |s| s.transform)));
                }
                for _ in 0..opened.spans {
                    c.span_off();
                }
                if opened.pre {
                    c.flush();
                    c.pre -= 1;
                }
                if opened.bold {
                    c.bold_off();
                }
                if opened.center {
                    c.flush();
                    c.center -= 1;
                }
                if opened.link {
                    c.close_link();
                    c.reopen_link = None;
                }
                c.end(tag);
                if opened.gap {
                    c.space = true;
                }
            }
        }
    }
    finish(c)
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

    #[test]
    fn trees_as_text() {
        use crate::{css, dom};
        let page = "<title>T&ndash;1</title><script>x()</script><h1>Head</h1><p>One  <b>two</b>\n<a href='b.html'>link</a></p>\
             <ul><li>i [1]</li></ul><ol start=4><li>four</li></ol><table><tr><th>A</th><td>b</td></tr></table>\
             <p># not a heading</p><p><a href='#top'>top</a> <a href='mailto:x'>m</a></p>";
        // the tree without CSS reads as the page does, and so do the Browser's test pages
        for page in [
            page,
            include_str!("../../../tests/data/browser/article.html"),
            include_str!("../../../tests/data/browser/page2.html"),
            include_str!("../../../tests/data/browser/long.html"),
        ] {
            let a = to_doc("https://www.test/a/", page);
            let t = tree_to_doc("https://www.test/a/", &dom::parse(page), None, false, None);
            assert_eq!(a.blocks, t.blocks);
            assert_eq!(a.title, t.title);
            assert_eq!(a.links, t.links);
        }
        let styled = |html: &str, sheet: &str| {
            let d = dom::parse(html);
            let mut s = css::Sheet::default();
            s.add(sheet);
            let (inline, _) = css::sheets_in(&d, "https://www.test/");
            s.add(&inline);
            let st = css::compute(&d, &s);
            tree_to_doc("https://www.test/", &d, Some(&st), false, None).blocks
        };
        assert_eq!(
            styled(
                "<style>.ad{display:none} nav li{display:inline} nav ul{list-style:none} .k{font-weight:700}\
                 .up{text-transform:uppercase} .warn{color:red} .note::before{content:'Note: '} code{white-space:pre}</style>\
                 <div class=ad>Buy</div><nav><ul><li>Home</li><li>About</li></ul></nav><p class=k>key <span class=up>loud</span></p>\
                 <p>a <span class=warn>hot</span> <mark>m</mark></p><p class=note>x</p><ul style='list-style:none'><li>plain</li></ul>",
                ""
            ),
            ["Home About", "**key LOUD**", "a {r|hot} {1|m}", "Note: x", "plain"]
        );
    }

    #[test]
    fn pictures() {
        let page = "<p>A wren <img src='/w.jpg' alt='The wren on a post'> sings.\
                    <img src='p.gif' width=1 height=1 alt='x'><img src='/logo.png' alt=''>\
                    <img data-src='lazy.png'> <a href='/big'><img src='t.png' alt='Bigger'></a>\
                    <img src='data:image/png;base64,AAAA' alt='Dot'></p>";
        let d = to_doc("https://b.test/n/", page);
        assert_eq!(
            d.blocks,
            ["A wren [Picture: The wren on a post](l:0) sings. [Picture](l:1) [Bigger](l:2) \\[Dot\\]"]
        );
        assert_eq!(d.links, ["img:https://b.test/w.jpg", "img:https://b.test/n/lazy.png", "https://b.test/big"]);
    }

    #[test]
    fn forms() {
        use crate::{dom, form::Kind as K};
        let page = "<form action='/find' method=get><input type=hidden name=lang value=en>\
                    <label for=q>Search the site</label> <input id=q name=q placeholder='Words'>\
                    <button>Go <b>now</b></button></form>\
                    <form method=POST><p><label><input type=checkbox name=keep checked> Remember me</label>\
                    <input type=password name=pw> <select name=size><option value=s>Small<option value=l selected>Large</select>\
                    <textarea name=note>Hi [there]</textarea> <input type=submit value='Sign in'></p></form>\
                    <input name=loose>";
        for d in [to_doc("https://s.test/a/", page), tree_to_doc("https://s.test/a/", &dom::parse(page), None, false, None)] {
            assert_eq!(
                d.blocks,
                [
                    "Search the site [\\[ Words \\]](f:0.1) [\\[ Go now \\]](f:0.2)",
                    "[\\[x\\]](f:1.0) Remember me [\\[ Pw \\]](f:1.1) [\\[ Large v \\]](f:1.2) [\\[ Hi \\[there\\] \\]](f:1.3) [\\[ Sign in \\]](f:1.4)"
                ]
            );
            assert_eq!(d.forms.len(), 2);
            let f = &d.forms[0];
            assert_eq!((f.action.as_str(), f.post), ("https://s.test/find", false));
            assert_eq!(f.fields[1].label, "Search the site");
            assert_eq!(f.single_text(), Some(1));
            let g = &d.forms[1];
            assert_eq!((g.action.as_str(), g.post), ("https://s.test/a/", true));
            let kinds: Vec<K> = g.fields.iter().map(|x| x.kind).collect();
            assert_eq!(kinds, [K::Check, K::Password, K::Select, K::Area, K::Submit]);
            assert!(g.fields[0].checked && g.fields[0].label == "Remember me");
            assert_eq!(g.fields[2].value, "l");
            assert_eq!(g.submission(Some(4)).1.unwrap(), "keep=on&pw=&size=l&note=Hi+%5Bthere%5D");
        }
    }

    #[test]
    fn italic_and_centred() {
        use crate::{css, dom};
        let page = "<center><h1>Hi</h1><p>to <em>all</em></p></center><p>a <i>b</i> c</p>";
        let want = ["# {c|Hi}", "{c|to {i|all}}", "a {i|b} c"];
        assert_eq!(to_doc("https://www.test/", page).blocks, want);
        let d = dom::parse(page);
        assert_eq!(tree_to_doc("https://www.test/", &d, None, false, None).blocks, want);
        // with CSS: the same from the browser's own sheet, and from the page's rules
        let st = css::compute(&d, &css::Sheet::default());
        assert_eq!(tree_to_doc("https://www.test/", &d, Some(&st), false, None).blocks, want);
        let page = "<style>.t{text-align:center} .s{font-style:italic} em{font-style:normal}</style>\
                    <div class=t>Title <span class=s>sub <b>x</b></span></div><p><em>plain</em></p>";
        let d = dom::parse(page);
        let mut sh = css::Sheet::default();
        let (inline, _) = css::sheets_in(&d, "https://www.test/");
        sh.add(&inline);
        let st = css::compute(&d, &sh);
        assert_eq!(
            tree_to_doc("https://www.test/", &d, Some(&st), false, None).blocks,
            ["{c|Title {i|sub **x**}}", "plain"]
        );
    }
}
