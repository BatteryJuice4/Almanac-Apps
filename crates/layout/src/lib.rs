//! An experiment, used by no app: a web page laid out graphically, as a graphical browser
//! would before drawing it, so its cost on the device can be measured before the final
//! board's chip is chosen (CLAUDE.md, open decision 4). `tests/bench.rs` times it and counts
//! its memory on a big page; `docs/browser-speed.md` has the figures.
//!
//! What it does: every CSS declaration from webtext's cascade (`css::declared`), inherited
//! font size, weight, line height, alignment and spacing; the browser's own defaults for
//! the common tags; block boxes with margins, borders, padding and widths (px, em, %);
//! inline text broken into lines with a proportional font's widths; inline blocks and
//! pictures as boxes from their width and height; tables as rows of equal cells. Not done:
//! floats, positioning, flex and grid (laid out as blocks), margin collapsing, fonts'
//! real shapes, drawing. Enough to weigh the work, not to show pages.
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use webtext::css::{self, Sheet};
use webtext::dom::{Dom, Kind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Disp {
    None,
    Block,
    Inline,
    InlineBlock,
    ListItem,
    Table,
    Row,
    Cell,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Len {
    Auto,
    Px(f32),
    Pct(f32),
}

#[derive(Clone, Debug)]
struct St {
    disp: Disp,
    font: f32,
    bold: bool,
    /// Line height in pixels.
    line: f32,
    /// 0 left, 1 centre, 2 right.
    align: u8,
    pre: bool,
    margin: [f32; 4],
    padding: [f32; 4],
    border: [f32; 4],
    width: Len,
    height: Len,
}

/// What was laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    /// A run of text on one line: where, how wide, its font size, bold, its letters.
    Text { x: f32, y: f32, w: f32, size: f32, bold: bool, chars: u32 },
    /// A box with a border or a picture's place.
    Rect { x: f32, y: f32, w: f32, h: f32 },
}

#[derive(Default, Debug)]
pub struct Page {
    pub items: Vec<Item>,
    pub height: f32,
    pub boxes: usize,
    pub lines: usize,
    pub glyphs: usize,
}

/// A letter's width in ems: a sans-serif's, near enough to weigh line breaking.
fn advance(c: char, bold: bool) -> f32 {
    let w = match c {
        'i' | 'j' | 'l' | '\'' | '|' | '!' | '.' | ',' | ':' | ';' => 0.25,
        'f' | 't' | 'r' | 'I' | ' ' | '(' | ')' | '[' | ']' | '-' => 0.33,
        'm' | 'w' | 'M' | 'W' => 0.85,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.55,
        _ => 0.52,
    };
    if bold {
        w * 1.08
    } else {
        w
    }
}

fn text_width(t: &str, size: f32, bold: bool) -> f32 {
    t.chars().map(|c| advance(c, bold)).sum::<f32>() * size
}

fn len(v: &str, font: f32) -> Len {
    let v = v.trim();
    if v == "auto" || v.is_empty() {
        return Len::Auto;
    }
    if let Some(p) = v.strip_suffix('%') {
        return p.trim().parse().map(Len::Pct).unwrap_or(Len::Auto);
    }
    let num = |s: &str| s.trim().parse::<f32>().ok();
    let px = if let Some(e) = v.strip_suffix("rem") {
        num(e).map(|x| x * 16.0)
    } else if let Some(e) = v.strip_suffix("em") {
        num(e).map(|x| x * font)
    } else if let Some(e) = v.strip_suffix("px") {
        num(e)
    } else if let Some(e) = v.strip_suffix("pt") {
        num(e).map(|x| x * 4.0 / 3.0)
    } else {
        num(v).filter(|x| *x == 0.0)
    };
    px.map(Len::Px).unwrap_or(Len::Auto)
}

fn px(l: Len, of: f32) -> f32 {
    match l {
        Len::Px(p) => p,
        Len::Pct(p) => of * p / 100.0,
        Len::Auto => 0.0,
    }
}

/// `margin: 1px 2px` and the like: top, right, bottom, left (percentages of 240 px).
fn sides(v: &str, font: f32) -> [f32; 4] {
    let p: Vec<f32> = v.split_ascii_whitespace().map(|t| px(len(t, font), 240.0)).collect();
    match p.len() {
        1 => [p[0]; 4],
        2 => [p[0], p[1], p[0], p[1]],
        3 => [p[0], p[1], p[2], p[1]],
        n if n >= 4 => [p[0], p[1], p[2], p[3]],
        _ => [0.0; 4],
    }
}

/// A border's width from `1px solid #ccc` (thin, medium, thick too); none: 0.
fn border_width(v: &str, font: f32) -> f32 {
    let mut w = None;
    for t in v.split_ascii_whitespace() {
        match t {
            "none" | "hidden" => return 0.0,
            "thin" => w = Some(1.0),
            "medium" => w = Some(3.0),
            "thick" => w = Some(5.0),
            t => {
                if let Len::Px(p) = len(t, font) {
                    w = Some(p);
                }
            }
        }
    }
    w.unwrap_or(if v.contains("solid") || v.contains("dotted") || v.contains("dashed") { 3.0 } else { 0.0 })
}

/// The browser's own sheet, in short: a tag's display and spacing.
fn defaults(tag: &str, st: &mut St) {
    let f = st.font;
    match tag {
        "head" | "script" | "style" | "title" | "meta" | "link" | "template" | "noscript" | "base" => st.disp = Disp::None,
        "html" | "body" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside" | "form"
        | "figure" | "figcaption" | "address" | "fieldset" | "details" | "summary" | "dl" | "dt" | "center" => {
            st.disp = Disp::Block
        }
        "p" | "blockquote" | "dd" => {
            st.disp = Disp::Block;
            st.margin = [f, 0.0, f, 0.0];
            if tag != "p" {
                st.margin[3] = 40.0;
            }
        }
        "ul" | "ol" | "menu" => {
            st.disp = Disp::Block;
            st.margin = [f, 0.0, f, 0.0];
            st.padding[3] = 40.0;
        }
        "li" => st.disp = Disp::ListItem,
        "pre" => {
            st.disp = Disp::Block;
            st.pre = true;
            st.margin = [f, 0.0, f, 0.0];
        }
        "hr" => {
            st.disp = Disp::Block;
            st.border = [1.0, 0.0, 1.0, 0.0];
            st.margin = [8.0, 0.0, 8.0, 0.0];
        }
        "table" => st.disp = Disp::Table,
        "tr" => st.disp = Disp::Row,
        "td" | "th" => {
            st.disp = Disp::Cell;
            st.padding = [1.0; 4];
            st.bold |= tag == "th";
        }
        "thead" | "tbody" | "tfoot" | "caption" => st.disp = Disp::Block,
        "img" | "input" | "button" | "select" | "textarea" | "video" | "canvas" | "svg" | "iframe" => st.disp = Disp::InlineBlock,
        "b" | "strong" => st.bold = true,
        _ => {}
    }
    let h = |k: f32, st: &mut St| {
        st.disp = Disp::Block;
        st.font = f * k;
        st.bold = true;
        st.margin = [st.font * 0.67, 0.0, st.font * 0.67, 0.0];
    };
    match tag {
        "h1" => h(2.0, st),
        "h2" => h(1.5, st),
        "h3" => h(1.17, st),
        "h4" => h(1.0, st),
        "h5" => h(0.83, st),
        "h6" => h(0.67, st),
        "small" | "sub" | "sup" => st.font = f * 0.83,
        "body" => st.margin = [8.0; 4],
        _ => {}
    }
}

/// Each element's style: the parent's inherited properties, the tag's defaults, then its
/// declarations in cascade order.
fn styles(dom: &Dom, sheet: &Sheet) -> Vec<Option<St>> {
    let base = St {
        disp: Disp::Block,
        font: 16.0,
        bold: false,
        line: 16.0 * 1.2,
        align: 0,
        pre: false,
        margin: [0.0; 4],
        padding: [0.0; 4],
        border: [0.0; 4],
        width: Len::Auto,
        height: Len::Auto,
    };
    let mut out: Vec<Option<St>> = alloc::vec![None; dom.nodes.len()];
    for n in dom.descendants(0) {
        let Some(tag) = dom.tag(n) else { continue };
        let inh = out.get(dom.nodes[n].parent).and_then(|s| s.clone()).unwrap_or_else(|| base.clone());
        if inh.disp == Disp::None {
            out[n] = Some(inh);
            continue;
        }
        let mut st = St {
            disp: Disp::Inline,
            margin: [0.0; 4],
            padding: [0.0; 4],
            border: [0.0; 4],
            width: Len::Auto,
            height: Len::Auto,
            ..inh.clone()
        };
        defaults(tag, &mut st);
        if dom.attr(n, "hidden").is_some() {
            st.disp = Disp::None;
        }
        let parent_font = inh.font;
        let mut line_set: Option<String> = None;
        css::declared(dom, sheet, n, &mut |name, v| {
            let v = v.trim();
            match name {
                "display" => {
                    st.disp = match v {
                        "none" => Disp::None,
                        "inline" | "contents" => Disp::Inline,
                        "inline-block" | "inline-flex" | "inline-grid" | "inline-table" => Disp::InlineBlock,
                        "list-item" => Disp::ListItem,
                        "table" => Disp::Table,
                        "table-row" => Disp::Row,
                        "table-cell" => Disp::Cell,
                        _ => Disp::Block,
                    }
                }
                "font-size" => {
                    st.font = match v {
                        "small" | "smaller" => parent_font * 0.83,
                        "large" | "larger" => parent_font * 1.2,
                        "x-large" => 24.0,
                        "medium" => 16.0,
                        _ => match len(v, parent_font) {
                            Len::Pct(p) => parent_font * p / 100.0,
                            Len::Px(p) => p,
                            Len::Auto => st.font,
                        },
                    }
                }
                "font-weight" => st.bold = v == "bold" || v == "bolder" || v.parse::<u32>().is_ok_and(|w| w >= 600),
                "font" => {
                    st.bold |= v.contains("bold");
                    if let Some(sz) = v.split_ascii_whitespace().find_map(|t| match len(t.split('/').next().unwrap_or(""), parent_font) {
                        Len::Px(p) if p > 0.0 => Some(p),
                        _ => None,
                    }) {
                        st.font = sz;
                    }
                }
                "line-height" => line_set = Some(String::from(v)),
                "text-align" => st.align = if v == "center" { 1 } else if v == "right" || v == "end" { 2 } else { 0 },
                "white-space" => st.pre = v.starts_with("pre"),
                "margin" => st.margin = sides(v, st.font),
                "padding" => st.padding = sides(v, st.font),
                "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "padding-top" | "padding-right"
                | "padding-bottom" | "padding-left" => {
                    let i = if name.ends_with("top") { 0 } else if name.ends_with("right") { 1 } else if name.ends_with("bottom") { 2 } else { 3 };
                    let p = px(len(v, st.font), 240.0);
                    if name.starts_with("margin") {
                        st.margin[i] = p;
                    } else {
                        st.padding[i] = p;
                    }
                }
                "border" | "border-width" => st.border = [border_width(v, st.font); 4],
                "border-top" | "border-right" | "border-bottom" | "border-left" => {
                    let i = if name.ends_with("top") { 0 } else if name.ends_with("right") { 1 } else if name.ends_with("bottom") { 2 } else { 3 };
                    st.border[i] = border_width(v, st.font);
                }
                "width" => st.width = len(v, st.font),
                "height" => st.height = len(v, st.font),
                _ => {}
            }
        });
        st.line = match line_set.as_deref().map(str::trim) {
            Some("normal") | None => st.font * 1.2,
            Some(v) => match (v.parse::<f32>(), len(v, st.font)) {
                (Ok(k), _) => st.font * k,
                (_, Len::Px(p)) => p,
                (_, Len::Pct(p)) => st.font * p / 100.0,
                _ => st.font * 1.2,
            },
        };
        if tag == "img" || st.disp == Disp::InlineBlock {
            for (k, slot) in [("width", &mut st.width), ("height", &mut st.height)] {
                if *slot == Len::Auto {
                    if let Some(p) = dom.attr(n, k).and_then(|a| a.trim().trim_end_matches("px").parse::<f32>().ok()) {
                        *slot = Len::Px(p);
                    }
                }
            }
        }
        out[n] = Some(st);
    }
    out
}

/// A word, or a box, waiting to be put on a line.
enum Frag {
    Word { text: String, size: f32, bold: bool, line: f32, space: bool },
    Atom { w: f32, h: f32 },
    Break,
}

struct Ctx<'a> {
    dom: &'a Dom,
    st: Vec<Option<St>>,
    page: Page,
}

impl Ctx<'_> {
    fn st(&self, n: usize) -> Option<&St> {
        self.st.get(n).and_then(|s| s.as_ref())
    }

    fn is_block(&self, n: usize) -> bool {
        match &self.dom.nodes[n].kind {
            Kind::Element { .. } => self.st(n).is_some_and(|s| !matches!(s.disp, Disp::Inline | Disp::InlineBlock | Disp::None)),
            _ => false,
        }
    }

    /// Lays out element `n` as a block at (x, y), `avail` wide; its height (margins in).
    fn block(&mut self, n: usize, x: f32, y: f32, avail: f32, depth: u32) -> f32 {
        let Some(st) = self.st(n).cloned() else { return 0.0 };
        if st.disp == Disp::None || depth > 200 {
            return 0.0;
        }
        self.page.boxes += 1;
        let [mt, mr, mb, ml] = st.margin;
        let [bt, br, bb, bl] = st.border;
        let [pt, pr, pb, pl] = st.padding;
        let outer = avail - ml - mr;
        let w = match st.width {
            Len::Auto => outer - bl - br - pl - pr,
            l => px(l, avail).min(outer),
        }
        .max(8.0);
        let (cx, mut cy) = (x + ml + bl + pl, y + mt + bt + pt);
        let top = cy;
        if st.disp == Disp::Table {
            cy += self.table(n, cx, cy, w, depth);
        } else {
            let mut run: Vec<usize> = Vec::new();
            let children = self.dom.nodes[n].children.clone();
            for c in children {
                if self.is_block(c) {
                    if !run.is_empty() {
                        cy += self.inline_run(&core::mem::take(&mut run), cx, cy, w, &st);
                    }
                    cy += self.block(c, cx, cy, w, depth + 1);
                } else {
                    run.push(c);
                }
            }
            if !run.is_empty() {
                cy += self.inline_run(&run, cx, cy, w, &st);
            }
        }
        let content = match st.height {
            Len::Px(h) => h,
            _ => cy - top,
        };
        let h = bt + pt + content + pb + bb;
        if bt + br + bb + bl > 0.0 {
            self.page.items.push(Item::Rect { x: x + ml, y: y + mt, w: w + bl + br + pl + pr, h });
        }
        mt + h + mb
    }

    /// A table: each row's cells side by side, equal widths; the row as tall as its tallest.
    fn table(&mut self, n: usize, x: f32, y: f32, w: f32, depth: u32) -> f32 {
        let mut rows = Vec::new();
        for d in self.dom.descendants(n) {
            if self.st(d).is_some_and(|s| s.disp == Disp::Row) {
                rows.push(d);
            }
        }
        let mut cy = y;
        for r in rows {
            let cells: Vec<usize> = self.dom.nodes[r].children.iter().copied().filter(|&c| self.st(c).is_some_and(|s| s.disp == Disp::Cell)).collect();
            if cells.is_empty() {
                continue;
            }
            let cw = w / cells.len() as f32;
            let mut tallest: f32 = 0.0;
            for (i, c) in cells.into_iter().enumerate() {
                tallest = tallest.max(self.block(c, x + cw * i as f32, cy, cw, depth + 1));
            }
            cy += tallest;
        }
        cy - y
    }

    /// Gathers the words and boxes under inline nodes, in order.
    fn gather(&self, n: usize, out: &mut Vec<Frag>, depth: u32) {
        if depth > 200 {
            return;
        }
        match &self.dom.nodes[n].kind {
            Kind::Text(t) => {
                let p = self.dom.nodes[n].parent;
                let Some(st) = self.st(p) else { return };
                if st.disp == Disp::None {
                    return;
                }
                if st.pre {
                    for (i, line) in t.split('\n').enumerate() {
                        if i > 0 {
                            out.push(Frag::Break);
                        }
                        if !line.is_empty() {
                            out.push(Frag::Word { text: String::from(line), size: st.font, bold: st.bold, line: st.line, space: false });
                        }
                    }
                    return;
                }
                let lead = t.starts_with(|c: char| c.is_whitespace());
                for (i, w) in t.split_whitespace().enumerate() {
                    out.push(Frag::Word { text: String::from(w), size: st.font, bold: st.bold, line: st.line, space: i > 0 || lead });
                }
            }
            Kind::Element { tag, .. } => {
                let Some(st) = self.st(n) else { return };
                match st.disp {
                    Disp::None => {}
                    Disp::InlineBlock => {
                        let w = px(st.width, 240.0).max(if tag == "img" { 0.0 } else { 40.0 });
                        let h = px(st.height, 240.0).max(if tag == "img" { 0.0 } else { st.line });
                        out.push(Frag::Atom { w, h });
                    }
                    _ => {
                        if tag == "br" {
                            out.push(Frag::Break);
                        }
                        for &c in &self.dom.nodes[n].children {
                            self.gather(c, out, depth + 1);
                        }
                    }
                }
            }
            Kind::Document => {}
        }
    }

    /// Inline nodes' text broken into lines at (x, y), `w` wide; the lines' height.
    fn inline_run(&mut self, nodes: &[usize], x: f32, y: f32, w: f32, st: &St) -> f32 {
        let mut frags = Vec::new();
        for &n in nodes {
            self.gather(n, &mut frags, 0);
        }
        if frags.is_empty() {
            return 0.0;
        }
        self.page.boxes += 1;
        let mut lines: Vec<(Vec<(f32, &Frag)>, f32, f32)> = Vec::new(); // (items at x, width, height)
        let mut cur: Vec<(f32, &Frag)> = Vec::new();
        let (mut cx, mut lh) = (0.0f32, 0.0f32);
        for f in &frags {
            let (fw, fh, space) = match f {
                Frag::Word { text, size, bold, line, space } => (text_width(text, *size, *bold), *line, if *space { advance(' ', false) * size } else { 0.0 }),
                Frag::Atom { w, h } => (*w, *h, 0.0),
                Frag::Break => {
                    lines.push((core::mem::take(&mut cur), cx, lh.max(st.line)));
                    cx = 0.0;
                    lh = 0.0;
                    continue;
                }
            };
            let gap = if cur.is_empty() { 0.0 } else { space };
            if !cur.is_empty() && cx + gap + fw > w {
                lines.push((core::mem::take(&mut cur), cx, lh));
                cx = 0.0;
                lh = 0.0;
            }
            let at = if cur.is_empty() { 0.0 } else { cx + gap };
            cur.push((at, f));
            cx = at + fw;
            lh = lh.max(fh);
        }
        if !cur.is_empty() {
            lines.push((cur, cx, lh));
        }
        let mut cy = y;
        for (items, lw, lh) in &lines {
            let shift = match st.align {
                1 => (w - lw) / 2.0,
                2 => w - lw,
                _ => 0.0,
            }
            .max(0.0);
            // a run for each stretch of words in one font
            let mut run: Option<(f32, f32, f32, bool, u32)> = None; // x, end, size, bold, letters
            for (at, f) in items {
                match f {
                    Frag::Word { text, size, bold, .. } => {
                        let n = text.chars().count() as u32;
                        let end = at + text_width(text, *size, *bold);
                        self.page.glyphs += n as usize;
                        match &mut run {
                            Some(r) if r.2 == *size && r.3 == *bold => {
                                r.1 = end;
                                r.4 += n;
                            }
                            _ => {
                                if let Some(r) = run.take() {
                                    self.page.items.push(Item::Text { x: x + shift + r.0, y: cy, w: r.1 - r.0, size: r.2, bold: r.3, chars: r.4 });
                                }
                                run = Some((*at, end, *size, *bold, n));
                            }
                        }
                    }
                    Frag::Atom { w: aw, h: ah } => {
                        self.page.items.push(Item::Rect { x: x + shift + at, y: cy, w: *aw, h: *ah });
                    }
                    Frag::Break => {}
                }
            }
            if let Some(r) = run {
                self.page.items.push(Item::Text { x: x + shift + r.0, y: cy, w: r.1 - r.0, size: r.2, bold: r.3, chars: r.4 });
            }
            self.page.lines += 1;
            cy += lh;
        }
        cy - y
    }
}

/// Lays `dom` out `width` pixels wide with `sheet` (made with [`Sheet::keeping_all`]).
pub fn lay_out(dom: &Dom, sheet: &Sheet, width: f32) -> Page {
    let st = styles(dom, sheet);
    let mut c = Ctx { dom, st, page: Page::default() };
    let root = dom.find_tag("html").or_else(|| dom.find_tag("body")).unwrap_or(0);
    let h = if root == 0 {
        let run: Vec<usize> = dom.nodes[0].children.clone();
        let base = St {
            disp: Disp::Block,
            font: 16.0,
            bold: false,
            line: 19.2,
            align: 0,
            pre: false,
            margin: [0.0; 4],
            padding: [0.0; 4],
            border: [0.0; 4],
            width: Len::Auto,
            height: Len::Auto,
        };
        c.inline_run(&run, 0.0, 0.0, width, &base)
    } else {
        c.block(root, 0.0, 0.0, width, 0)
    };
    c.page.height = h;
    c.page
}

#[cfg(test)]
mod tests {
    use super::*;
    use webtext::dom;

    fn page(html: &str, css: &str) -> Page {
        let d = dom::parse(html);
        let mut s = Sheet::keeping_all();
        s.add(css);
        lay_out(&d, &s, 240.0)
    }

    #[test]
    fn blocks_lines_and_tables() {
        // one short paragraph: one line of 16 px text inside body's 8 px margins
        let p = page("<html><body><p>Hedge</p></body></html>", "");
        assert_eq!(p.lines, 1);
        match p.items[0] {
            Item::Text { x, y, size, chars, .. } => assert_eq!((x, y, size, chars), (8.0, 24.0, 16.0, 5)),
            _ => panic!(),
        }
        // long text wraps within 224 px; a bold word starts a new run
        let p = page("<body><p>stake binder stake binder stake binder stake binder <b>laid</b> hedge</p></body>", "");
        assert!(p.lines >= 2);
        assert!(p.items.iter().any(|i| matches!(i, Item::Text { bold: true, .. })));
        assert!(p.items.iter().all(|i| match i { Item::Text { x, w, .. } => x + w <= 232.5, _ => true }));
        // styles: hidden blocks, font size, centring, borders
        let p = page(
            "<body><div class=menu>Home</div><h1 class=t>Title</h1><div class=box>Boxed</div></body>",
            ".menu{display:none} .t{font-size:20px;text-align:center} .box{border:2px solid #000;padding:4px}",
        );
        let texts: Vec<_> = p.items.iter().filter_map(|i| match i { Item::Text { x, size, chars, .. } => Some((*x, *size, *chars)), _ => None }).collect();
        assert_eq!(texts.len(), 2); // Home is not laid out
        assert_eq!(texts[0].1, 20.0);
        assert!(texts[0].0 > 60.0); // centred
        assert!(p.items.iter().any(|i| matches!(i, Item::Rect { w, .. } if *w == 224.0)));
        // a table's cells share its width
        let p = page("<body><table><tr><td>a</td><td>b</td></tr></table></body>", "");
        let xs: Vec<f32> = p.items.iter().filter_map(|i| match i { Item::Text { x, .. } => Some(*x), _ => None }).collect();
        assert_eq!(xs.len(), 2);
        assert!(xs[1] - xs[0] > 100.0);
    }
}
