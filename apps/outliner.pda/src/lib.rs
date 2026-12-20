//! Outliner: outlines of anything (plans, notes, lists of lists). Each outline is a Markdown
//! list in the app's folder (`Garden.md`), so any editor reads it; OPML files dropped there can
//! be imported and every outline exported as OPML for other outliners.
//!
//! An outline shows as a tree: tap an item's arrow to fold or open it, its box to tick it, its
//! text to edit it in the line at the bottom. Return (Add) makes the next item; the arrow
//! buttons move the chosen item out, in, up and down with everything under it. Hold an item for
//! the rest: an item under it, its note, a check box, focusing on its branch, copying, sending,
//! deleting (with Undo). Find looks through texts and notes.
//!
//! The tree and the files are `crates/outlinedoc`'s; this file draws and asks.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use outlinedoc::{free_file_name, name_of, parse_md, parse_opml, split_title, to_opml, with_title, wrap, Outline, Removed};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key};

// the list of outlines
const LIST: u16 = 1;
const B_NEW: u16 = 2;
const B_IMPORT: u16 = 3;
const L_EMPTY: u16 = 4; // and 5
// an outline
const VIEW: u16 = 10;
const SCROLL: u16 = 11;
const F_EDIT: u16 = 12;
const B_ADD: u16 = 13;
const B_OUT: u16 = 14;
const B_IN: u16 = 15;
const B_UP: u16 = 16;
const B_DOWN: u16 = 17;
const B_NOTE: u16 = 18;
const B_BACK: u16 = 19;
// a note
const F_NOTE: u16 = 30;
const B_DONE: u16 = 31;
const L_NOTE: u16 = 32;

const MN_NEW: u16 = 1;
const MN_LIST: u16 = 2;
const MN_RENAME: u16 = 3;
const MN_EXPORT: u16 = 4;
const MN_SEND: u16 = 5;
const MN_DELETE: u16 = 6;
const MN_CHILD: u16 = 10;
const MN_NOTE: u16 = 11;
const MN_BOX: u16 = 12;
const MN_FOCUS: u16 = 13;
const MN_DEL_ITEM: u16 = 14;
const MN_FIND: u16 = 15;
const MN_AGAIN: u16 = 16;
const MN_EXPAND: u16 = 20;
const MN_COLLAPSE: u16 = 21;
const MN_HIDE: u16 = 22;
const MN_ABOUT: u16 = 23;
const MN_IMPORT: u16 = 24;

const ROW_MENU: [&str; 3] = ["Rename...", "Export OPML", "Delete..."];
const STATE: &str = "outliner.state";
/// Pixels a level.
const INDENT: i32 = 12;
/// Lines an item's text may take.
const MAX_LINES: usize = 4;
/// A hold: the pen still this long on an item.
const HOLD_MS: u32 = 600;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Outline,
    Note,
}

/// An item as laid out: its index, its first line (from the top of the whole view) and its
/// text in lines.
struct Row {
    idx: usize,
    line: i32,
    lines: Vec<String>,
}

/// What the view's drawing reads.
#[derive(Default)]
struct Shown {
    doc: Outline,
    rows: Vec<Row>,
    /// The first line shown.
    top: i32,
    sel: Option<usize>,
    base: usize,
}

struct Outliner {
    screen: Screen,
    /// The outline's name (its file without ".md").
    name: String,
    shown: Rc<RefCell<Shown>>,
    /// The branch focused on, if any.
    root: Option<usize>,
    hide_done: bool,
    /// An item Add made, taken away again if left empty.
    fresh: Option<usize>,
    /// The pen on the view: where it went down, the first line then, whether it moved.
    pen: Option<(i32, i32, i32, bool)>,
    last_find: String,
    /// What the last delete took, for Undo.
    undo: Option<(u16, Removed)>,
    /// The outlines listed: (file, title).
    names: Vec<(String, String)>,
    changed: bool,
    /// The open outline's file (its title is `name`).
    file: String,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn line_h() -> i32 {
    Font::Std.height() + 1
}

fn view_rect() -> Rect {
    let s = pda::screen();
    let fh = Font::Std.height() + 2;
    Rect::new(0, 16, s.width - 8, bottom() - 16 - fh - 6)
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 12;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

/// `text` cut to `w` pixels with "..." when it is longer.
fn cut(text: &str, w: i32, font: Font) -> String {
    if pda::text_width(font, text) <= w {
        return text.to_string();
    }
    let mut s = text.to_string();
    while !s.is_empty() && pda::text_width(font, &[s.as_str(), "..."].concat()) > w {
        s.pop();
    }
    [s.trim_end(), "..."].concat()
}

/// Where item i starts drawing at depth `dd`: its arrow, then its box (if any), then text.
fn text_x(dd: usize, task: bool) -> (i32, i32, i32) {
    let arrow = 2 + dd as i32 * INDENT;
    let boxx = arrow + 10;
    let text = if task { boxx + 12 } else { boxx };
    (arrow, boxx, text)
}

/// The room on the right of a row for a note mark and a count ("2/5").
fn right_room(doc: &Outline, i: usize) -> (i32, Option<String>) {
    let count = doc.progress(i).map(|(d, a)| format!("{}/{}", d, a));
    let mut w = 2;
    if let Some(c) = &count {
        w += pda::text_width(Font::Small, c) + 3;
    }
    if !doc.nodes[i].note.is_empty() {
        w += 8;
    }
    (w, count)
}

fn draw_view(sh: &Shown, r: Rect) {
    pda::fill_rect(r.x, r.y, r.w, r.h, Color::BG);
    let lh = line_h();
    let first = sh.top;
    let shown_lines = r.h / lh;
    for row in &sh.rows {
        let n = row.lines.len() as i32;
        if row.line + n <= first || row.line >= first + shown_lines + 1 {
            continue;
        }
        let y = r.y + (row.line - first) * lh;
        // only whole lines: a row whose first line does not fit is left out
        if y < r.y || y + lh > r.y + r.h {
            if y + n * lh <= r.y || y + lh > r.y + r.h {
                continue;
            }
        }
        let node = &sh.doc.nodes[row.idx];
        let dd = node.depth - sh.base;
        let (ax, bx, tx) = text_x(dd, node.task.is_some());
        let selected = sh.sel == Some(row.idx);
        let ink = if selected { Color::SELECT_TEXT } else { Color::TEXT };
        let h = n * lh;
        if selected {
            let top = y.max(r.y);
            let bot = (y + h).min(r.y + (r.h / lh) * lh);
            pda::fill_rect(tx - 2, top, r.w - tx + 2, bot - top, Color::SELECT_BG);
        }
        let marks = y >= r.y;
        // the arrow (children) or a dot
        let my = y + lh / 2;
        if !marks {
        } else if sh.doc.has_children(row.idx) {
            if node.folded {
                for k in 0..4 {
                    pda::fill_rect(ax + 1 + k, my - 3 + k, 1, 7 - 2 * k, Color::TEXT);
                }
            } else {
                for k in 0..4 {
                    pda::fill_rect(ax + k, my - 2 + k, 7 - 2 * k, 1, Color::TEXT);
                }
            }
        } else {
            pda::fill_rect(ax + 2, my - 1, 3, 3, Color::TEXT);
        }
        // the box
        if let (Some(done), true) = (node.task, marks) {
            pda::rect(bx, my - 4, 9, 9, Color::TEXT);
            if done {
                pda::line(bx + 2, my, bx + 4, my + 2, Color::TEXT);
                pda::line(bx + 4, my + 2, bx + 7, my - 3, Color::TEXT);
                pda::line(bx + 2, my + 1, bx + 4, my + 3, Color::TEXT);
            }
        }
        // the text, crossed out when ticked
        let done = node.task == Some(true);
        for (k, l) in row.lines.iter().enumerate() {
            let ly = y + k as i32 * lh;
            if ly < r.y || ly + lh > r.y + r.h {
                continue;
            }
            let w = pda::text(Font::Std, tx, ly, l, if done && !selected { Color::FRAME } else { ink });
            if done {
                pda::fill_rect(tx, ly + lh / 2, w, 1, ink);
            }
        }
        // a count of boxes under it, and a mark for a note
        let (_, count) = right_room(&sh.doc, row.idx);
        let mut rx = r.w - 2;
        if !node.note.is_empty() && marks {
            rx -= 7;
            for k in 0..3 {
                pda::fill_rect(rx, y + 3 + 2 * k, 6 - (k == 2) as i32 * 2, 1, ink);
            }
            rx -= 3;
        }
        if let (Some(c), true) = (count, marks) {
            let cw = pda::text_width(Font::Small, &c);
            pda::text(Font::Small, rx - cw, y + 1, &c, ink);
        }
    }
    if sh.rows.is_empty() {
        let t = "Type an item below and press Add.";
        let w = pda::text_width(Font::Small, t);
        pda::text(Font::Small, r.x + (r.w - w) / 2, r.y + 30, t, Color::FRAME);
    }
}

impl Outliner {
    // ---- The list of outlines ----

    /// The outlines: (file, title, items), by title.
    fn outlines() -> Vec<(String, String, usize)> {
        let mut v: Vec<(String, String, usize)> = pda::fs::list()
            .into_iter()
            .filter(|f| name_of(f).is_some())
            .map(|f| {
                let text = pda::fs::read_to_string(&f).unwrap_or_default();
                let (title, rest) = split_title(&text, &f);
                let n = parse_md(rest).len();
                (f, title, n)
            })
            .collect();
        v.sort_by_key(|a| a.1.to_lowercase());
        v
    }

    fn show_list(&mut self) {
        self.screen = Screen::List;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        pda::title("Outliner");
        let all = Self::outlines();
        let items: Vec<String> = all
            .iter()
            .map(|(_, t, n)| format!("{}\t{}", t, if *n == 1 { "1 item".to_string() } else { format!("{} items", n) }))
            .collect();
        self.names = all.into_iter().map(|(f, t, _)| (f, t)).collect();
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_row_menu(LIST, &ROW_MENU);
        if self.names.is_empty() {
            let _ = ctl::show(LIST, false);
            // a label holds 63 bytes: one for each sentence
            for (k, t) in ["No outlines yet. New makes one.", "OPML files put in the app's folder can be imported."].iter().enumerate() {
                let id = L_EMPTY + k as u16;
                let _ = ctl::add(id, Ctl::Label, Rect::new(10, 60 + 24 * k as i32, s.width - 20, 34), t, flags::CENTER);
                let _ = ctl::set_style(id, style::LABEL_WRAP);
            }
        }
        let x = button(B_NEW, 1, "New") + 5;
        button(B_IMPORT, x, "Import...");
        pda::form_draw();
    }

    /// A title asked for: not empty, and no other outline's (`own` is the outline's file).
    fn ask_name(&mut self, title: &str, start: &str, own: Option<&str>) -> Option<String> {
        let t = dialog::prompt(title, "Name:", start, Input::Text, 60)?;
        let t = t.replace(['\n', '\r', '\t'], " ").trim().to_string();
        if t.is_empty() {
            dialog::status(Some("A name is needed."), 2500);
            return None;
        }
        self.names = Self::outlines().into_iter().map(|(f, t, _)| (f, t)).collect();
        if self.names.iter().any(|(f, n)| n.to_lowercase() == t.to_lowercase() && Some(f.as_str()) != own) {
            dialog::status(Some("There is an outline by that name."), 2500);
            return None;
        }
        Some(t)
    }

    fn free_file(&self, title: &str, own: Option<&str>) -> String {
        let files = pda::fs::list();
        free_file_name(title, &|f: &str| Some(f) != own && files.iter().any(|g| g.eq_ignore_ascii_case(f)))
    }

    fn new_outline(&mut self) {
        let Some(title) = self.ask_name("New Outline", "", None) else { return self.redraw_list() };
        let file = self.free_file(&title, None);
        let _ = pda::fs::write(&file, with_title(&title, &Outline::default()));
        self.open(&file);
    }

    fn redraw_list(&mut self) {
        if self.screen == Screen::List {
            pda::form_draw();
        }
    }

    fn rename(&mut self, file: &str) {
        let text = pda::fs::read_to_string(file).unwrap_or_default();
        let (old, rest) = split_title(&text, file);
        let doc = if self.screen == Screen::Outline && self.file == file { self.shown.borrow().doc.clone() } else { parse_md(rest) };
        let Some(title) = self.ask_name("Rename", &old, Some(file)) else { return };
        let new_file = self.free_file(&title, Some(file));
        if new_file != file && pda::fs::rename(file, &new_file).is_err() {
            return dialog::status(Some("It could not be renamed."), 2500);
        }
        let _ = pda::fs::write(&new_file, with_title(&title, &doc));
        let st: Vec<String> = self.state_lines().into_iter().map(|l| if l.split('\t').next() == Some(file) { l.replacen(file, &new_file, 1) } else { l }).collect();
        let _ = pda::fs::write(STATE, st.join("\n"));
        if self.screen == Screen::Outline && self.file == file {
            self.file = new_file;
            self.name = title;
            self.changed = false;
            self.title();
        }
    }

    fn delete_outline(&mut self, file: &str, title: &str) {
        let msg = format!("Delete the outline \"{}\" and everything in it?", title);
        if pda::alert(AlertKind::Confirm, "Delete Outline", &msg, "Delete|Cancel") != Some(0) {
            return self.redraw_list();
        }
        let _ = pda::fs::remove(file);
        self.show_list();
    }

    fn export(&mut self, file: &str, title: &str) {
        let doc = if self.screen == Screen::Outline && self.file == file {
            self.shown.borrow().doc.clone()
        } else {
            let text = pda::fs::read_to_string(file).unwrap_or_default();
            parse_md(split_title(&text, file).1)
        };
        let f = format!("{}.opml", name_of(file).unwrap_or("outline"));
        match pda::fs::write(&f, to_opml(&doc, title)) {
            Ok(()) => {
                pda::alert(AlertKind::Info, "Exported", &format!("Saved as {} in the card's PDA/appdata/outliner folder, for other outliners.", f), "OK");
            }
            Err(_) => dialog::status(Some("It could not be saved."), 2500),
        }
    }

    fn import(&mut self) {
        let mut files: Vec<String> = pda::fs::list().into_iter().filter(|f| f.to_ascii_lowercase().ends_with(".opml")).collect();
        files.sort();
        if files.is_empty() {
            pda::alert(AlertKind::Info, "Import", "Put an OPML file (.opml) in the card's PDA/appdata/outliner folder, then Import.", "OK");
            return self.redraw_list();
        }
        let Some(k) = dialog::choose("Import OPML", &files, Some(0)) else { return self.redraw_list() };
        let text = pda::fs::read_to_string(&files[k]).unwrap_or_default();
        let Some((title, doc)) = parse_opml(&text) else {
            self.redraw_list();
            return dialog::status(Some("That file is not OPML."), 2500);
        };
        let stem = files[k][..files[k].len() - 5].replace(['_', '-'], " ");
        let first = if title.trim().is_empty() { stem } else { title.trim().to_string() };
        let names = Self::outlines();
        let mut title = first.clone();
        let mut n = 2;
        while names.iter().any(|(_, t, _)| t.to_lowercase() == title.to_lowercase()) {
            title = format!("{} {}", first, n);
            n += 1;
        }
        let file = self.free_file(&title, None);
        let _ = pda::fs::write(&file, with_title(&title, &doc));
        self.open(&file);
        dialog::status(Some(&format!("Imported {} items as \"{}\".", doc.len(), title)), 3000);
    }

    // ---- State kept between visits: folds and hiding, per outline file ----

    fn state_lines(&self) -> Vec<String> {
        pda::fs::read_to_string(STATE).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(|l| l.to_string()).collect()
    }

    fn save_state(&self) {
        let mut lines: Vec<String> = self.state_lines().into_iter().filter(|l| l.split('\t').next() != Some(self.file.as_str())).collect();
        let folds = self.shown.borrow().doc.folds();
        if !folds.is_empty() || self.hide_done {
            lines.push(format!("{}\t{}\t{}", self.file, folds, if self.hide_done { "hide" } else { "" }));
        }
        let _ = pda::fs::write(STATE, lines.join("\n"));
    }

    // ---- An outline ----

    fn open(&mut self, file: &str) {
        let text = pda::fs::read_to_string(file).unwrap_or_default();
        let (title, rest) = split_title(&text, file);
        let mut doc = parse_md(rest);
        self.hide_done = false;
        for l in self.state_lines() {
            let mut p = l.split('\t');
            if p.next() == Some(file) {
                doc.set_folds(p.next().unwrap_or(""));
                self.hide_done = p.next() == Some("hide");
            }
        }
        self.file = file.to_string();
        self.name = title;
        self.root = None;
        self.fresh = None;
        self.changed = false;
        {
            let mut sh = self.shown.borrow_mut();
            sh.doc = doc;
            sh.top = 0;
            sh.sel = None;
        }
        self.show_outline();
    }

    fn save(&mut self) {
        if self.changed {
            let text = with_title(&self.name, &self.shown.borrow().doc);
            if pda::fs::write(&self.file, text).is_err() {
                dialog::status(Some("The outline could not be saved."), 3000);
            }
            self.changed = false;
        }
        self.save_state();
    }

    fn title(&self) {
        let sh = self.shown.borrow();
        let t = match self.root {
            Some(r) => sh.doc.nodes[r].text.clone(),
            None => self.name.clone(),
        };
        drop(sh);
        let back = pda::text_width(Font::Std, "Up") + 16;
        pda::title(&cut(&t, pda::screen().width - back - 40, Font::Bold));
    }

    fn show_outline(&mut self) {
        self.screen = Screen::Outline;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        self.title();
        let back = if self.root.is_some() { "Up" } else { "List" };
        let bw = pda::text_width(Font::Std, back) + 10;
        let _ = ctl::add(B_BACK, Ctl::Button, Rect::new(s.width - bw - 1, 1, bw, 13), back, 0);
        let _ = ctl::set_style(B_BACK, style::BUTTON_SMALL);
        let r = view_rect();
        let shown = self.shown.clone();
        let _ = ctl::gadget(VIEW, r, move |_, r| draw_view(&shown.borrow(), r));
        let _ = ctl::add(SCROLL, Ctl::Scroll, Rect::new(s.width - 7, r.y, 7, r.h), "", 0);
        let fh = Font::Std.height() + 2;
        let fy = r.y + r.h + 3;
        let _ = ctl::field(F_EDIT, Rect::new(2, fy, s.width - 4, fh), 400, "", 0);
        let mut x = button(B_ADD, 1, "Add") + 6;
        let a = Font::Std.height() + 4;
        for (id, st) in [(B_OUT, style::REPEAT_LEFT), (B_IN, style::REPEAT_RIGHT), (B_UP, style::REPEAT_UP), (B_DOWN, style::REPEAT_DOWN)] {
            let _ = ctl::add(id, Ctl::Repeat, Rect::new(x, bottom() + 2, a, a), "", 0);
            let _ = ctl::set_style(id, st);
            x += a + 3;
        }
        button(B_NOTE, x + 3, "Note");
        let _ = ctl::set_style(B_ADD, style::BUTTON_DEFAULT);
        self.layout();
        self.load_field();
        pda::form_draw();
        // with keys the arrows go through the items, OK ticks or edits; Back goes to the buttons
        if !spots::show(&[Spot::new(r.x, r.y, r.w, r.h).edges(Edges::ALL)]) || self.shown.borrow().rows.is_empty() {
            let _ = ctl::focus(F_EDIT);
        } else {
            let _ = spots::go(0, 0);
            if self.shown.borrow().sel.is_none() {
                self.walk(Key::Down); // the first item
            }
        }
    }

    /// An arrow key on the items.
    fn walk(&mut self, k: Key) {
        let (at, next, has_kids, folded) = {
            let sh = self.shown.borrow();
            let at = sh.sel.and_then(|s| sh.rows.iter().position(|r| r.idx == s));
            let n = sh.rows.len();
            if n == 0 {
                return;
            }
            let depth = |r: usize| sh.doc.nodes[sh.rows[r].idx].depth;
            let next = match (k, at) {
                (_, None) => 0,
                (Key::Up, Some(a)) => a.saturating_sub(1),
                (Key::Down, Some(a)) => (a + 1).min(n - 1),
                // out to what it is under
                (Key::Left, Some(a)) => (0..a).rev().find(|&b| depth(b) < depth(a)).unwrap_or(a),
                (_, Some(a)) => a,
            };
            let (kids, folded) = at.map_or((false, false), |a| (sh.doc.has_children(sh.rows[a].idx), sh.doc.nodes[sh.rows[a].idx].folded));
            (at, sh.rows[next].idx, kids, folded)
        };
        let here = at.map(|a| self.shown.borrow().rows[a].idx);
        match (k, here) {
            (Key::Left, Some(i)) if has_kids && !folded => self.fold(i),
            (Key::Right, Some(i)) if has_kids && folded => self.fold(i),
            _ => self.choose(Some(next)),
        }
    }

    /// Lays out the items shown and sets the scroll bar.
    fn layout(&mut self) {
        let r = view_rect();
        let lh = line_h();
        let mut sh = self.shown.borrow_mut();
        let vis = sh.doc.visible(self.root, self.hide_done);
        let base = sh.doc.base(self.root);
        let mut rows = Vec::with_capacity(vis.len());
        let mut line = 0;
        for i in vis {
            let n = &sh.doc.nodes[i];
            let (_, _, tx) = text_x(n.depth - base, n.task.is_some());
            let (room, _) = right_room(&sh.doc, i);
            let w = (r.w - tx - room).max(30);
            let lines = wrap(&n.text, w, MAX_LINES, &|s: &str| pda::text_width(Font::Std, s));
            let count = lines.len() as i32;
            rows.push(Row { idx: i, line, lines });
            line += count;
        }
        sh.rows = rows;
        sh.base = base;
        let page = r.h / lh;
        let max = (line - page).max(0);
        sh.top = sh.top.clamp(0, max);
        let top = sh.top;
        drop(sh);
        let _ = ctl::set_range(SCROLL, 0, max, (page - 1).max(1));
        let _ = ctl::set_value(SCROLL, top);
    }

    fn redraw(&mut self) {
        self.layout();
        ctl::draw(SCROLL);
        ctl::draw(VIEW);
    }

    /// Scrolls so the chosen item shows.
    fn keep_in_view(&mut self) {
        let r = view_rect();
        let page = r.h / line_h();
        let mut sh = self.shown.borrow_mut();
        let Some(sel) = sh.sel else { return };
        if let Some(row) = sh.rows.iter().find(|row| row.idx == sel) {
            let (a, b) = (row.line, row.line + row.lines.len() as i32);
            if a < sh.top {
                sh.top = a;
            } else if b > sh.top + page {
                sh.top = b - page;
            }
        }
    }

    fn sel(&self) -> Option<usize> {
        self.shown.borrow().sel
    }

    /// The edit line's text into the chosen item.
    fn commit(&mut self) {
        if self.screen != Screen::Outline {
            return;
        }
        let t = ctl::field_text(F_EDIT).replace(['\n', '\r', '\t'], " ");
        let t = t.trim_end();
        let mut sh = self.shown.borrow_mut();
        match sh.sel {
            Some(i) => {
                if sh.doc.nodes[i].text != t {
                    sh.doc.nodes[i].text = t.to_string();
                    self.changed = true;
                }
            }
            None if !t.trim().is_empty() => {
                // typed with nothing chosen: a new item at the end
                let k = sh.doc.add_after(None, self.root);
                sh.doc.nodes[k].text = t.trim().to_string();
                sh.sel = Some(k);
                self.changed = true;
            }
            None => {}
        }
    }

    fn load_field(&self) {
        let sh = self.shown.borrow();
        let t = sh.sel.map(|i| sh.doc.nodes[i].text.clone()).unwrap_or_default();
        let _ = ctl::set_text(F_EDIT, &t);
        ctl::draw(F_EDIT);
    }

    /// An item Add made and left empty is taken away (unless it is `keep`).
    fn drop_fresh(&mut self, keep: Option<usize>) {
        let Some(f) = self.fresh.take() else { return };
        if Some(f) == keep {
            self.fresh = Some(f);
            return;
        }
        let mut sh = self.shown.borrow_mut();
        let empty = f < sh.doc.len() && sh.doc.nodes[f].text.trim().is_empty() && sh.doc.nodes[f].note.is_empty() && !sh.doc.has_children(f);
        if empty {
            sh.doc.delete(f);
            if let Some(s) = sh.sel {
                if s > f {
                    sh.sel = Some(s - 1);
                } else if s == f {
                    sh.sel = None;
                }
            }
        }
    }

    fn choose(&mut self, i: Option<usize>) {
        self.commit();
        let mut i = i;
        if let (Some(f), Some(k)) = (self.fresh, i) {
            if f != k && k > f {
                // the index moves down if the empty fresh item goes
                let sh = self.shown.borrow();
                let empty = sh.doc.nodes[f].text.trim().is_empty() && sh.doc.nodes[f].note.is_empty() && !sh.doc.has_children(f);
                drop(sh);
                if empty {
                    i = Some(k - 1);
                }
            }
        }
        self.drop_fresh(i);
        self.shown.borrow_mut().sel = i;
        self.load_field();
        self.keep_in_view();
        self.redraw();
    }

    fn add(&mut self) {
        self.commit();
        let sel = self.sel();
        // Add on an empty fresh item does nothing more
        if let (Some(f), Some(s)) = (self.fresh, sel) {
            if f == s && self.shown.borrow().doc.nodes[s].text.trim().is_empty() {
                return;
            }
        }
        self.fresh = None;
        let k = {
            let mut sh = self.shown.borrow_mut();
            let k = sh.doc.add_after(sel, self.root);
            sh.sel = Some(k);
            k
        };
        self.fresh = Some(k);
        self.changed = true;
        self.load_field();
        self.keep_in_view();
        self.redraw();
        let _ = ctl::focus(F_EDIT);
    }

    fn add_child(&mut self) {
        self.commit();
        let Some(i) = self.sel() else { return };
        self.drop_fresh(Some(i));
        self.fresh = None;
        let k = {
            let mut sh = self.shown.borrow_mut();
            let k = sh.doc.add_child(i);
            sh.sel = Some(k);
            k
        };
        self.fresh = Some(k);
        self.changed = true;
        self.load_field();
        self.keep_in_view();
        self.redraw();
        let _ = ctl::focus(F_EDIT);
    }

    /// Moves the chosen item: out, in, up or down.
    fn shift(&mut self, id: u16) {
        self.commit();
        let Some(i) = self.sel() else {
            return dialog::status(Some("Choose an item first."), 2000);
        };
        if Some(i) == self.root {
            return;
        }
        let root = self.root;
        let moved = {
            let mut sh = self.shown.borrow_mut();
            let r = match id {
                B_OUT => sh.doc.outdent(i, root),
                B_IN => sh.doc.indent(i).then_some(i),
                B_UP => sh.doc.move_up(i),
                _ => sh.doc.move_down(i),
            };
            if let Some(k) = r {
                if let Some(f) = self.fresh {
                    if f == i {
                        self.fresh = Some(k);
                    }
                }
                sh.sel = Some(k);
            }
            r.is_some()
        };
        if moved {
            self.changed = true;
            self.layout();
            self.keep_in_view();
            self.redraw();
        }
    }

    fn toggle_box(&mut self, i: usize) {
        self.shown.borrow_mut().doc.toggle(i);
        self.changed = true;
        self.redraw();
    }

    fn fold(&mut self, i: usize) {
        {
            let mut sh = self.shown.borrow_mut();
            let f = &mut sh.doc.nodes[i].folded;
            *f = !*f;
            // a chosen item now hidden: choose the folded one
            if let Some(s) = sh.sel {
                if s > i && s < sh.doc.end(i) && sh.doc.nodes[i].folded {
                    sh.sel = Some(i);
                }
            }
        }
        self.load_field();
        self.redraw();
    }

    fn delete_item(&mut self) {
        self.commit();
        let Some(i) = self.sel() else { return };
        if Some(i) == self.root {
            return dialog::status(Some("Go Up first to delete this item."), 2500);
        }
        self.fresh = None;
        let (removed, next) = {
            let mut sh = self.shown.borrow_mut();
            let r = sh.doc.delete(i);
            let next = if i < sh.doc.len() && self.root.is_none_or(|ro| i < sh.doc.end(ro)) { Some(i) } else { None };
            sh.sel = next.filter(|&k| self.root.is_none_or(|ro| k > ro));
            (r, next)
        };
        let _ = next;
        let n = removed.nodes.len();
        self.changed = true;
        self.load_field();
        self.redraw();
        let msg = if n == 1 { "Item deleted".to_string() } else { format!("{} items deleted", n) };
        if let Some(id) = dialog::toast(&msg, Some("Undo"), 0) {
            self.undo = Some((id, removed));
        }
    }

    fn undo(&mut self, id: u16) {
        let Some((uid, r)) = self.undo.take() else { return };
        if uid != id || self.screen != Screen::Outline {
            return;
        }
        let at = r.at;
        {
            let mut sh = self.shown.borrow_mut();
            sh.doc.restore(r);
            sh.sel = Some(at);
        }
        self.changed = true;
        self.load_field();
        self.keep_in_view();
        self.redraw();
    }

    fn toggle_has_box(&mut self) {
        let Some(i) = self.sel() else { return };
        {
            let mut sh = self.shown.borrow_mut();
            let t = &mut sh.doc.nodes[i].task;
            *t = if t.is_some() { None } else { Some(false) };
        }
        self.changed = true;
        self.redraw();
    }

    fn focus_here(&mut self) {
        self.commit();
        let Some(i) = self.sel() else { return };
        self.drop_fresh(None);
        let i = self.sel().unwrap_or(i);
        self.root = Some(i);
        {
            let mut sh = self.shown.borrow_mut();
            sh.doc.nodes[i].folded = false;
            sh.top = 0;
            sh.sel = None;
        }
        self.show_outline();
    }

    fn go_up(&mut self) {
        self.commit();
        self.drop_fresh(None);
        let Some(r) = self.root else { return };
        self.root = self.shown.borrow().doc.parent(r);
        self.shown.borrow_mut().sel = Some(r);
        self.show_outline();
        self.keep_in_view();
        self.redraw();
    }

    fn find(&mut self, again: bool) {
        self.commit();
        if !again || self.last_find.is_empty() {
            let Some(t) = dialog::prompt("Find", "Find:", &self.last_find, Input::Text, 60) else { return };
            self.last_find = t;
        }
        let what = self.last_find.clone();
        let found = {
            let sh = self.shown.borrow();
            let after = if again { sh.sel } else { None };
            sh.doc.find(&what, after)
        };
        let Some(k) = found else {
            return dialog::status(Some(&format!("\"{}\" is not in this outline.", what)), 2500);
        };
        // outside the branch shown: show the whole outline
        let inside = {
            let sh = self.shown.borrow();
            self.root.is_none_or(|r| k > r && k < sh.doc.end(r))
        };
        {
            let mut sh = self.shown.borrow_mut();
            sh.doc.reveal(k);
        }
        if self.hide_done && self.shown.borrow().doc.nodes[k].task == Some(true) {
            self.hide_done = false;
        }
        if !inside {
            self.root = None;
            self.shown.borrow_mut().sel = Some(k);
            self.show_outline();
        }
        self.drop_fresh(Some(k));
        self.shown.borrow_mut().sel = Some(k);
        self.load_field();
        self.layout();
        self.keep_in_view();
        self.redraw();
        let note = self.shown.borrow().doc.nodes[k].note.to_lowercase().contains(&what.to_lowercase());
        if note && !self.shown.borrow().doc.nodes[k].text.to_lowercase().contains(&what.to_lowercase()) {
            dialog::status(Some("Found in its note."), 2000);
        }
    }

    fn hold_menu(&mut self, i: usize) {
        self.choose(Some(i));
        let (has_box, title) = {
            let sh = self.shown.borrow();
            let n = &sh.doc.nodes[i];
            (n.task.is_some(), if n.text.is_empty() { "Item".to_string() } else { cut(&n.text, 150, Font::Bold) })
        };
        let items = [
            "Add Item Under It",
            "Note...",
            if has_box { "Remove Check Box" } else { "Add Check Box" },
            "Focus on This Branch",
            "Copy",
            "Send To...",
            "Delete",
        ];
        let Some(k) = dialog::choose(&title, &items, None) else { return self.after_dialog() };
        match k {
            0 => self.add_child(),
            1 => self.show_note(),
            2 => self.toggle_has_box(),
            3 => self.focus_here(),
            4 => {
                let t = self.shown.borrow().doc.plain(Some(i));
                dialog::clipboard_set(&t);
                self.after_dialog();
                dialog::status(Some("Copied."), 1500);
            }
            5 => {
                let t = self.shown.borrow().doc.plain(Some(i));
                self.after_dialog();
                let _ = pda::handoff::share(&t);
            }
            _ => self.delete_item(),
        }
    }

    fn after_dialog(&mut self) {
        if self.screen == Screen::Outline {
            pda::form_draw();
        }
    }

    // ---- A note ----

    fn show_note(&mut self) {
        self.commit();
        let Some(i) = self.sel() else {
            return dialog::status(Some("Choose an item first."), 2000);
        };
        self.screen = Screen::Note;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        let (text, note) = {
            let sh = self.shown.borrow();
            (sh.doc.nodes[i].text.clone(), sh.doc.nodes[i].note.clone())
        };
        pda::title("Note");
        let _ = ctl::add(L_NOTE, Ctl::Label, Rect::new(2, 18, s.width - 4, Font::Bold.height() + 2), &cut(&text, s.width - 6, Font::Bold), 0);
        let _ = ctl::set_font(L_NOTE, Font::Bold);
        let top = 20 + Font::Bold.height() + 2;
        let _ = ctl::field(F_NOTE, Rect::new(2, top, s.width - 4, bottom() - top - 2), 4000, &note, flags::MULTILINE);
        button(B_DONE, 1, "Done");
        pda::form_draw();
        let _ = ctl::focus(F_NOTE);
    }

    fn note_done(&mut self) {
        let t = ctl::field_text(F_NOTE).replace('\r', "");
        let t = t.trim_end().to_string();
        if let Some(i) = self.sel() {
            let mut sh = self.shown.borrow_mut();
            if sh.doc.nodes[i].note != t {
                sh.doc.nodes[i].note = t;
                self.changed = true;
            }
        }
        self.show_outline();
        self.keep_in_view();
        self.redraw();
    }

    // ---- The pen on the view ----

    fn row_at(&self, y: i32) -> Option<usize> {
        let r = view_rect();
        let line = self.shown.borrow().top + (y - r.y) / line_h();
        let sh = self.shown.borrow();
        sh.rows.iter().find(|row| line >= row.line && line < row.line + row.lines.len() as i32).map(|row| row.idx)
    }

    fn pen_down(&mut self, x: i32, y: i32) {
        let r = view_rect();
        if self.screen == Screen::Outline && x < r.x + r.w && y >= r.y && y < r.y + r.h {
            self.pen = Some((x, y, self.shown.borrow().top, false));
            pda::set_timer(Some(HOLD_MS));
        }
    }

    fn pen_move(&mut self, _x: i32, y: i32) {
        let Some((x0, y0, top0, moved)) = self.pen else { return };
        let lh = line_h();
        if !moved && (y - y0).abs() < lh / 2 + 2 {
            return;
        }
        self.pen = Some((x0, y0, top0, true));
        let top = top0 - (y - y0) / lh;
        if top != self.shown.borrow().top {
            self.shown.borrow_mut().top = top;
            self.redraw();
        }
    }

    fn pen_up(&mut self, x: i32, y: i32) {
        let Some((x0, y0, _, moved)) = self.pen.take() else { return };
        pda::set_timer(None);
        if moved {
            return;
        }
        if spots::at().is_some() {
            // OK: the chosen item's box, else its text
            let sel = self.sel();
            return match sel.filter(|&i| self.shown.borrow().doc.nodes[i].task.is_some()) {
                Some(i) => {
                    self.commit();
                    self.toggle_box(i)
                }
                None => {
                    let _ = ctl::focus(F_EDIT);
                }
            };
        }
        let Some(i) = self.row_at(y0) else {
            // below the items: nothing chosen, so typing adds at the end
            return self.choose(None);
        };
        let _ = (x, y);
        let (ax, bx, has_kids, task) = {
            let sh = self.shown.borrow();
            let n = &sh.doc.nodes[i];
            let (ax, bx, _) = text_x(n.depth - sh.base, n.task.is_some());
            let first = sh.rows.iter().find(|r| r.idx == i).map(|r| r.line == (sh.top + (y0 - view_rect().y) / line_h())).unwrap_or(false);
            (ax, bx, sh.doc.has_children(i) && first, n.task.is_some() && first)
        };
        if has_kids && x0 >= ax - 3 && x0 < ax + 10 {
            return self.fold(i);
        }
        if task && x0 >= bx - 2 && x0 < bx + 12 {
            self.commit();
            return self.toggle_box(i);
        }
        if self.sel() != Some(i) {
            self.choose(Some(i));
        }
        let _ = ctl::focus(F_EDIT);
    }

    fn timer(&mut self) {
        let Some((_, y0, _, moved)) = self.pen else { return };
        if moved {
            return;
        }
        self.pen = None;
        if let Some(i) = self.row_at(y0) {
            self.hold_menu(i);
        }
    }

    // ---- Menus and events ----

    fn menus(&self) {
        pda::menu::clear();
        let mut m: Vec<(&str, u16, &str, Option<char>)> = Vec::new();
        match self.screen {
            Screen::List => {
                m.push(("Outline", MN_NEW, "New Outline...", Some('N')));
                m.push(("Outline", MN_IMPORT, "Import OPML...", None));
                m.push(("Outline", MN_ABOUT, "About Outliner", None));
            }
            Screen::Outline => {
                m.push(("Outline", MN_LIST, "Outlines", Some('L')));
                m.push(("Outline", MN_NEW, "New Outline...", None));
                m.push(("Outline", MN_RENAME, "Rename...", None));
                m.push(("Outline", MN_EXPORT, "Export OPML", None));
                m.push(("Outline", MN_SEND, "Send To...", None));
                m.push(("Outline", MN_DELETE, "Delete Outline...", None));
                m.push(("Item", MN_CHILD, "Add Item Under It", Some('U')));
                m.push(("Item", MN_NOTE, "Note...", Some('O')));
                m.push(("Item", MN_BOX, "Check Box", Some('K')));
                m.push(("Item", MN_FOCUS, "Focus on This Branch", None));
                m.push(("Item", MN_DEL_ITEM, "Delete Item", Some('D')));
                m.push(("Item", MN_FIND, "Find...", Some('F')));
                m.push(("Item", MN_AGAIN, "Find Again", Some('G')));
                m.push(("View", MN_EXPAND, "Open All", None));
                m.push(("View", MN_COLLAPSE, "Fold All", None));
                m.push(("View", MN_HIDE, if self.hide_done { "Show Ticked Items" } else { "Hide Ticked Items" }, None));
                m.push(("View", MN_ABOUT, "About Outliner", None));
            }
            Screen::Note => {}
        }
        for (menu, id, label, key) in m {
            let _ = pda::menu::add(menu, id, label, key);
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_NEW => {
                if self.screen == Screen::Outline {
                    self.commit();
                    self.drop_fresh(None);
                    self.save();
                }
                self.new_outline();
            }
            MN_IMPORT => self.import(),
            MN_LIST => self.back_to_list(),
            MN_RENAME => {
                self.commit();
                self.save();
                let f = self.file.clone();
                self.rename(&f);
                pda::form_draw();
            }
            MN_EXPORT => {
                self.commit();
                let (f, n) = (self.file.clone(), self.name.clone());
                self.export(&f, &n);
                pda::form_draw();
            }
            MN_SEND => {
                self.commit();
                let t = format!("{}\n\n{}", self.name, self.shown.borrow().doc.plain(None));
                let _ = pda::handoff::share(&t);
            }
            MN_DELETE => {
                let (f, n) = (self.file.clone(), self.name.clone());
                let msg = format!("Delete the outline \"{}\" and everything in it?", n);
                if pda::alert(AlertKind::Confirm, "Delete Outline", &msg, "Delete|Cancel") == Some(0) {
                    self.changed = false;
                    self.fresh = None;
                    let _ = pda::fs::remove(&f);
                    self.show_list();
                } else {
                    pda::form_draw();
                }
            }
            MN_CHILD => self.add_child(),
            MN_NOTE => self.show_note(),
            MN_BOX => self.toggle_has_box(),
            MN_FOCUS => self.focus_here(),
            MN_DEL_ITEM => self.delete_item(),
            MN_FIND => self.find(false),
            MN_AGAIN => self.find(true),
            MN_EXPAND | MN_COLLAPSE => {
                self.commit();
                let root = self.root;
                {
                    let mut sh = self.shown.borrow_mut();
                    sh.doc.fold_all(id == MN_COLLAPSE, root);
                    if id == MN_COLLAPSE {
                        if let Some(s) = sh.sel {
                            // the chosen item, if now hidden: its top folded one
                            let path = sh.doc.path(s);
                            if let Some(&p) = path.iter().find(|&&p| root.is_none_or(|r| p > r) && sh.doc.nodes[p].folded) {
                                sh.sel = Some(p);
                            }
                        }
                    }
                }
                self.load_field();
                self.redraw();
            }
            MN_HIDE => {
                self.commit();
                self.hide_done = !self.hide_done;
                {
                    let mut sh = self.shown.borrow_mut();
                    if self.hide_done && sh.sel.is_some_and(|s| sh.doc.nodes[s].task == Some(true)) {
                        sh.sel = None;
                    }
                }
                self.menus();
                self.load_field();
                self.redraw();
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Outliner",
                    "Outliner 1.0\nOutlines kept as Markdown lists in the app's folder; OPML in and out. Tap an arrow to fold, a box to tick, text to edit; hold an item for more. With keys: up and down, left and right to fold, OK to tick or edit.",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn back_to_list(&mut self) {
        self.commit();
        self.drop_fresh(None);
        self.save();
        self.show_list();
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::List, LIST) => {
                if let Some((f, _)) = self.names.get(value as usize).cloned() {
                    self.open(&f);
                }
            }
            (Screen::List, B_NEW) => self.new_outline(),
            (Screen::List, B_IMPORT) => self.import(),
            (Screen::Outline, B_ADD) => self.add(),
            (Screen::Outline, B_OUT | B_IN | B_UP | B_DOWN) => self.shift(id),
            (Screen::Outline, B_NOTE) => self.show_note(),
            (Screen::Outline, B_BACK) => {
                if self.root.is_some() {
                    self.go_up();
                } else {
                    self.back_to_list();
                }
            }
            (Screen::Outline, SCROLL) => {
                self.shown.borrow_mut().top = value;
                ctl::draw(VIEW);
            }
            (Screen::Note, B_DONE) => self.note_done(),
            _ => {}
        }
    }

    fn key(&mut self, k: Key) {
        if self.screen != Screen::Outline {
            return;
        }
        if spots::at().is_some() {
            return self.walk(k);
        }
        let page = view_rect().h / line_h();
        match k {
            Key::Up | Key::Down => {
                let d = if k == Key::Up { -(page - 1) } else { page - 1 };
                let t = self.shown.borrow().top + d;
                self.shown.borrow_mut().top = t;
                self.redraw();
            }
            _ => {}
        }
    }
}

impl App for Outliner {
    fn start() -> Self {
        let mut o = Outliner {
            screen: Screen::List,
            name: String::new(),
            shown: Rc::new(RefCell::new(Shown::default())),
            root: None,
            hide_done: false,
            fresh: None,
            pen: None,
            last_find: String::new(),
            undo: None,
            names: Vec::new(),
            changed: false,
            file: String::new(),
        };
        o.show_list();
        o
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { id: LIST, row, item, .. } => {
                if let Some((f, t)) = self.names.get(row as usize).cloned() {
                    match item {
                        0 => {
                            self.rename(&f);
                            self.show_list();
                        }
                        1 => {
                            self.export(&f, &t);
                            self.show_list();
                        }
                        _ => self.delete_outline(&f, &t),
                    }
                }
            }
            Event::PenDown { x, y } => self.pen_down(x, y),
            Event::PenMove { x, y } => self.pen_move(x, y),
            Event::PenUp { x, y } => self.pen_up(x, y),
            Event::Timer => self.timer(),
            Event::KeyDown(k) => self.key(k),
            Event::Toast { id, used } => {
                if used {
                    self.undo(id);
                } else if self.undo.as_ref().is_some_and(|(u, _)| *u == id) {
                    self.undo = None;
                }
            }
            Event::Redraw => {
                pda::form_draw();
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        match self.screen {
            Screen::Outline => {
                self.commit();
                self.drop_fresh(None);
                self.save();
            }
            Screen::Note => {
                let t = ctl::field_text(F_NOTE).replace('\r', "");
                if let Some(i) = self.sel() {
                    self.shown.borrow_mut().doc.nodes[i].note = t.trim_end().to_string();
                    self.changed = true;
                }
                self.save();
            }
            Screen::List => {}
        }
    }
}

pda::app!(Outliner);
