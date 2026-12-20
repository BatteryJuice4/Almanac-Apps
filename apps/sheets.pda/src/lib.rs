//! Sheets: CSV files as spreadsheets.
//!
//! Two screens: the sheets in the app's folder (`PDA/appdata/sheets/`, `.csv` and `.tsv`
//! files: Files copies them in and out) and a sheet, drawn by the app as a grid with column
//! letters and row numbers. A tap chooses a cell, its text goes into the field above the
//! grid, OK (or Return) puts it back and moves down; dragging scrolls. Formulas, CSV and
//! the editing are in `crates/sheetcalc`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog::{self, Input};
use pda::fs;
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key};

use sheetcalc::{cell_name, col_name, guess_separator, parse_cell_name, Calc, Sheet, Value, MAX_COLS, MAX_ROWS};

// the list of sheets
const LIST: u16 = 1;
const B_OPEN: u16 = 2;
const B_NEW: u16 = 3;
const INFO: u16 = 4;
// a sheet
const CELL: u16 = 10;
const FIELD: u16 = 11;
const B_OK: u16 = 12;
const STATUS: u16 = 13;

const M_NEW: u16 = 1;
const M_OPEN: u16 = 2;
const M_RENAME: u16 = 3;
const M_DELETE: u16 = 4;
const M_GOTO: u16 = 10;
const M_INS_ROW: u16 = 11;
const M_DEL_ROW: u16 = 12;
const M_INS_COL: u16 = 13;
const M_DEL_COL: u16 = 14;
const M_SORT_UP: u16 = 15;
const M_SORT_DOWN: u16 = 16;
const M_HEADINGS: u16 = 20;
const M_ABOUT: u16 = 21;

const MAX_BYTES: usize = 512 * 1024;
const COL_MIN: i32 = 34;
const COL_MAX: i32 = 110;
const COL_EMPTY: i32 = 48;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Files,
    Sheet,
}

/// A pen stroke on the grid: where it started, the scroll then, whether it is a drag.
struct Stroke {
    x: i32,
    y: i32,
    top: usize,
    left: usize,
    drag: bool,
}

struct Sheets {
    screen: Screen,
    files: Vec<String>,
    /// The sheet open: its file, separator, cells.
    name: String,
    sep: char,
    sheet: Sheet,
    /// Row 1 holds headings: bold, kept in view and out of sorting.
    headings: bool,
    /// The chosen cell, the first row and column in view (rows after the headings).
    sel: (usize, usize),
    top: usize,
    left: usize,
    widths: Vec<i32>,
    /// What each cell shows (worked out after every change).
    shown: Vec<Vec<Value>>,
    pen: Option<Stroke>,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

/// A sheet's name as shown: its file name without the ending, `_` as spaces.
fn title_of(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(t, _)| t).replace('_', " ")
}

/// A file name for a sheet's name. Card apps' file names are up to 31 letters, digits,
/// `.`, `-` and `_`: other characters become `_`.
fn file_name(name: &str, ext: &str) -> String {
    let base: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(26).collect();
    let base = base.trim_matches('_');
    if base.is_empty() {
        String::new()
    } else {
        format!("{}.{}", base, ext)
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {}{}", n, one, if n == 1 { "" } else { "s" })
}

/// `s` cut to fit `w` pixels.
fn fit(f: Font, s: &str, w: i32) -> String {
    let s: String = s.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).collect();
    if pda::text_width(f, &s) <= w {
        return s;
    }
    let mut t = s;
    while !t.is_empty() && pda::text_width(f, &t) > w {
        t.pop();
    }
    t
}

impl Sheets {
    // ---- Layout ----

    fn grid_top(&self) -> i32 {
        18 + Font::Std.height() + 8
    }

    fn row_h(&self) -> i32 {
        Font::Std.height() + 3
    }

    fn head_h(&self) -> i32 {
        Font::Small.height() + 3
    }

    fn rows_w(&self) -> i32 {
        let n = (self.sheet.height().max(self.sel.0 + 1) + 20).to_string();
        pda::text_width(Font::Small, &n) + 6
    }

    fn col_w(&self, c: usize) -> i32 {
        self.widths.get(c).copied().unwrap_or(COL_EMPTY)
    }

    /// The first row that scrolls.
    fn first_row(&self) -> usize {
        if self.headings {
            1
        } else {
            0
        }
    }

    /// How many scrolling rows fit.
    fn rows_fit(&self) -> usize {
        let h = bottom() - 2 - self.grid_top() - self.head_h() - if self.headings { self.row_h() } else { 0 };
        (h / self.row_h()).max(1) as usize
    }

    /// The columns in view from `left`, with their x.
    fn cols_in_view(&self) -> Vec<(usize, i32)> {
        let w = pda::screen().width;
        let mut x = self.rows_w();
        let mut out = Vec::new();
        let mut c = self.left;
        while x < w && c < MAX_COLS {
            out.push((c, x));
            x += self.col_w(c);
            c += 1;
        }
        out
    }

    /// The rows in view, with their y.
    fn rows_in_view(&self) -> Vec<(usize, i32)> {
        let mut y = self.grid_top() + self.head_h();
        let mut out = Vec::new();
        if self.headings {
            out.push((0, y));
            y += self.row_h();
        }
        for i in 0..self.rows_fit() {
            let r = self.top + i;
            if r >= MAX_ROWS {
                break;
            }
            out.push((r, y));
            y += self.row_h();
        }
        out
    }

    /// Works out every cell and the columns' widths.
    fn recalc(&mut self) {
        let mut calc = Calc::new(&self.sheet);
        self.shown = (0..self.sheet.height()).map(|r| (0..self.sheet.rows[r].len()).map(|c| calc.value(r, c)).collect()).collect();
        let w = self.sheet.width();
        self.widths = (0..w)
            .map(|c| {
                let mut m = pda::text_width(Font::Small, &col_name(c));
                for (r, row) in self.shown.iter().enumerate().take(200) {
                    if let Some(v) = row.get(c) {
                        let f = if self.headings && r == 0 { Font::Bold } else { Font::Std };
                        m = m.max(pda::text_width(f, &v.show()));
                    }
                }
                (m + 6).clamp(COL_MIN, COL_MAX)
            })
            .collect();
    }

    fn value(&self, r: usize, c: usize) -> &Value {
        static EMPTY: Value = Value::Empty;
        self.shown.get(r).and_then(|row| row.get(c)).unwrap_or(&EMPTY)
    }

    // ---- Drawing ----

    fn draw_grid(&self) {
        if self.screen != Screen::Sheet {
            return;
        }
        let s = pda::screen();
        let (gt, hh, rh, rw) = (self.grid_top(), self.head_h(), self.row_h(), self.rows_w());
        let gb = bottom() - 2;
        pda::fill_rect(0, gt, s.width, gb - gt, Color::BG);
        let cols = self.cols_in_view();
        let rows = self.rows_in_view();
        let last_y = rows.last().map_or(gt + hh, |r| r.1 + rh);
        // column letters
        for &(c, x) in &cols {
            let w = self.col_w(c);
            let name = col_name(c);
            let f = if c == self.sel.1 { Font::Bold } else { Font::Small };
            let tw = pda::text_width(f, &name);
            pda::text(f, x + (w - tw) / 2, gt + 1, &name, Color::TEXT);
            pda::line(x, gt, x, last_y, Color::FRAME);
        }
        pda::line(0, gt + hh - 1, s.width, gt + hh - 1, Color::FRAME);
        // rows
        for &(r, y) in &rows {
            let num = (r + 1).to_string();
            let f = if r == self.sel.0 { Font::Bold } else { Font::Small };
            let tw = pda::text_width(f, &num);
            pda::text(f, rw - 3 - tw, y + (rh - f.height()) / 2, &num, Color::TEXT);
            for &(c, x) in &cols {
                let w = self.col_w(c).min(s.width - x);
                let selected = (r, c) == self.sel;
                if selected {
                    pda::fill_rect(x + 1, y, w - 1, rh - 1, Color::SELECT_BG);
                }
                let v = self.value(r, c);
                if *v != Value::Empty {
                    let font = if self.headings && r == 0 { Font::Bold } else { Font::Std };
                    let col = if selected { Color::SELECT_TEXT } else { Color::TEXT };
                    let t = v.show();
                    let room = w - 5;
                    let ty = y + (rh - font.height()) / 2;
                    if v.is_num() {
                        // numbers on the right; ### when they don't fit
                        let t = if pda::text_width(font, &t) > room { "#".repeat((room / pda::text_width(font, "#")).max(1) as usize) } else { t };
                        pda::text(font, x + w - 3 - pda::text_width(font, &t), ty, &t, col);
                    } else {
                        pda::text(font, x + 3, ty, &fit(font, &t, room), col);
                    }
                }
            }
            pda::line(0, y + rh - 1, s.width, y + rh - 1, if self.headings && r == 0 { Color::FRAME } else { Color::FIELD_LINE });
        }
        pda::line(rw - 1, gt, rw - 1, last_y, Color::FRAME);
        self.places();
    }

    /// With keys the arrows move through the cells (and scroll), OK writes in the chosen one, and
    /// Back goes to the line above and the buttons.
    fn places(&self) -> bool {
        let gt = self.grid_top();
        spots::show(&[Spot::new(0, gt, pda::screen().width, bottom() - 2 - gt).edges(Edges::ALL)])
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    /// The chosen cell in full on the status line.
    fn status_cell(&self) {
        let (r, c) = self.sel;
        let v = self.value(r, c);
        let t = match v {
            Value::Empty => format!("{}, {}", plural(self.sheet.height(), "row"), plural(self.sheet.width(), "column")),
            v if self.sheet.get(r, c).starts_with('=') => format!("= {}", v.show()),
            _ => String::new(),
        };
        self.status(&t);
    }

    // ---- The list of sheets ----

    fn load_files(&mut self) {
        let mut f: Vec<String> = fs::list().into_iter().filter(|n| n.ends_with(".csv") || n.ends_with(".tsv")).collect();
        f.sort_by_key(|n| n.to_lowercase());
        self.files = f;
    }

    fn show_files(&mut self) {
        if self.screen == Screen::Sheet {
            self.commit();
        }
        self.screen = Screen::Files;
        self.load_files();
        ctl::clear();
        let s = pda::screen();
        pda::title("Sheets");
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let items: Vec<String> = self.files.iter().map(|f| title_of(f)).collect();
        let _ = ctl::set_items(LIST, &items);
        if let Some(i) = self.files.iter().position(|f| *f == self.name) {
            let _ = ctl::set_value(LIST, i as i32);
        }
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 30, s.width - 16, bottom() - 40), "", 0);
        let empty = self.files.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(
                INFO,
                "**No sheets yet.**\n\nNew starts one. Or copy CSV files (named with letters, digits, - and _) into the card's PDA/appdata/sheets folder.",
            );
        }
        if empty {
            button(B_NEW, 1, bottom() + 2, "New");
        } else {
            let x = 1 + button(B_OPEN, 1, bottom() + 2, "Open") + 4;
            button(B_NEW, x, bottom() + 2, "New");
        }
        pda::form_draw();
    }

    // ---- A sheet ----

    fn open(&mut self, file: &str) -> bool {
        if fs::size(file).unwrap_or(0) > MAX_BYTES {
            dialog::status(Some("That file is too big to open (512 KB at most)."), 0);
            return false;
        }
        let text = match fs::read(file) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(_) => {
                dialog::status(Some("The sheet couldn't be read."), 0);
                return false;
            }
        };
        self.sep = if file.ends_with(".tsv") { '\t' } else { guess_separator(&text) };
        self.sheet = Sheet::from_csv(&text, self.sep);
        self.name = file.to_string();
        self.headings = self.heading_files().iter().any(|f| f == file);
        self.sel = (self.first_row(), 0);
        self.top = self.first_row();
        self.left = 0;
        self.recalc();
        let _ = fs::write("state.txt", file);
        true
    }

    /// The cell at a place in the file (quoted cells may hold separators and line ends).
    fn cell_of(&self, file: &str, offset: usize) -> (usize, usize) {
        let text = fs::read(file).unwrap_or_default();
        let (mut r, mut c, mut quoted) = (0, 0, false);
        for &b in &text[..offset.min(text.len())] {
            match b {
                b'"' => quoted = !quoted,
                b'\n' if !quoted => (r, c) = (r + 1, 0),
                _ if !quoted && b == self.sep as u8 => c += 1,
                _ => {}
            }
        }
        (r.min(MAX_ROWS - 1), c.min(MAX_COLS - 1))
    }

    fn save(&self) {
        if fs::write(&self.name, self.sheet.to_csv(self.sep)).is_err() {
            dialog::status(Some("The sheet couldn't be saved."), 0);
        }
    }

    fn heading_files(&self) -> Vec<String> {
        fs::read_to_string("headings.txt").unwrap_or_default().lines().map(|l| l.to_string()).collect()
    }

    fn show_sheet(&mut self) {
        self.screen = Screen::Sheet;
        ctl::clear();
        let s = pda::screen();
        pda::title(&title_of(&self.name));
        let cw = pda::text_width(Font::Bold, "AA999") + 4;
        let fy = 19;
        let _ = ctl::add(CELL, Kind::Label, Rect::new(2, fy + 2, cw, Font::Std.height() + 2), "", 0);
        let _ = ctl::set_font(CELL, Font::Bold);
        let ok_w = pda::text_width(Font::Std, "OK") + 14;
        let _ = ctl::field(FIELD, Rect::new(2 + cw, fy + 2, s.width - cw - ok_w - 8, Font::Std.height() + 2), 255, "", 0);
        let _ = ctl::add(B_OK, Kind::Button, Rect::new(s.width - ok_w - 2, fy, ok_w, Font::Std.height() + 4), "OK", 0);
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(3, bottom() + 4, s.width - 6, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        pda::form_draw();
        self.show_cell();
        self.draw_grid();
        let _ = spots::go(0, 0); // with keys, the arrows begin on the cells
    }

    /// The chosen cell into the label and field.
    fn show_cell(&self) {
        let (r, c) = self.sel;
        let _ = ctl::set_text(CELL, &cell_name(r, c));
        ctl::draw(CELL);
        let _ = ctl::set_text(FIELD, self.sheet.get(r, c));
        ctl::draw(FIELD);
        if !self.places() {
            let _ = ctl::focus(FIELD);
        }
        self.status_cell();
    }

    /// The field's text into the chosen cell, if it changed.
    fn commit(&mut self) -> bool {
        let t = ctl::field_text(FIELD);
        let (r, c) = self.sel;
        if t == self.sheet.get(r, c) {
            return false;
        }
        self.sheet.set(r, c, &t);
        self.save();
        self.recalc();
        true
    }

    /// Scrolls so the chosen cell is in view.
    fn reveal(&mut self) {
        let (r, c) = self.sel;
        let first = self.first_row();
        if r >= first {
            if r < self.top {
                self.top = r;
            } else if r >= self.top + self.rows_fit() {
                self.top = r + 1 - self.rows_fit();
            }
        }
        if c < self.left {
            self.left = c;
        } else {
            let w = pda::screen().width;
            loop {
                let x: i32 = self.rows_w() + (self.left..=c).map(|i| self.col_w(i)).sum::<i32>();
                if x <= w || self.left >= c {
                    break;
                }
                self.left += 1;
            }
        }
    }

    fn select(&mut self, r: usize, c: usize) {
        self.commit();
        self.sel = (r.min(MAX_ROWS - 1), c.min(MAX_COLS - 1));
        self.reveal();
        self.show_cell();
        self.draw_grid();
    }

    fn move_sel(&mut self, dr: i32, dc: i32) {
        let r = (self.sel.0 as i32 + dr).max(0) as usize;
        let c = (self.sel.1 as i32 + dc).max(0) as usize;
        self.select(r, c);
    }

    /// The cell under a point of the grid.
    fn cell_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let rh = self.row_h();
        let r = self.rows_in_view().into_iter().find(|(_, ry)| y >= *ry && y < ry + rh)?.0;
        let c = self.cols_in_view().into_iter().find(|(c, cx)| x >= *cx && x < cx + self.col_w(*c))?.0;
        Some((r, c))
    }

    fn pen(&mut self, e: &Event) {
        if self.screen != Screen::Sheet {
            return;
        }
        let (x, y) = match *e {
            Event::PenDown { x, y } | Event::PenMove { x, y } | Event::PenUp { x, y } => (x, y),
            _ => return,
        };
        match e {
            Event::PenDown { .. } => {
                if spots::at().is_some() {
                    let _ = ctl::focus(FIELD); // OK: the chosen cell's text
                } else if y >= self.grid_top() && y < bottom() - 2 {
                    self.pen = Some(Stroke { x, y, top: self.top, left: self.left, drag: false });
                }
            }
            Event::PenMove { .. } => {
                let rh = self.row_h();
                let first = self.first_row();
                let Some(p) = self.pen.as_mut() else { return };
                let (dx, dy) = (x - p.x, y - p.y);
                if !p.drag && (dx.abs() > 6 || dy.abs() > 6) {
                    p.drag = true;
                }
                if p.drag {
                    let top = (p.top as i32 - dy / rh).max(first as i32) as usize;
                    let left = (p.left as i32 - dx / COL_EMPTY).clamp(0, MAX_COLS as i32 - 1) as usize;
                    if (top, left) != (self.top, self.left) {
                        self.top = top.min(MAX_ROWS - 1);
                        self.left = left;
                        self.draw_grid();
                    }
                }
            }
            Event::PenUp { .. } => {
                if let Some(p) = self.pen.take() {
                    if !p.drag {
                        if let Some((r, c)) = self.cell_at(x, y) {
                            self.select(r, c);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ---- Commands ----

    fn new_sheet(&mut self) {
        let Some(name) = dialog::prompt("New Sheet", "Name:", "", Input::Text, 26) else { return };
        let file = file_name(&name, "csv");
        if file.is_empty() {
            return;
        }
        if fs::size(&file).is_ok() {
            return dialog::status(Some("There's a sheet of that name already."), 0);
        }
        if fs::write(&file, "").is_err() {
            return dialog::status(Some("The sheet couldn't be made."), 0);
        }
        if self.open(&file) {
            self.show_sheet();
        }
    }

    fn open_row(&mut self) {
        let Ok(i) = ctl::value(LIST) else { return };
        if let Some(f) = self.files.get(i.max(0) as usize).cloned() {
            if self.open(&f) {
                self.show_sheet();
            }
        }
    }

    fn rename(&mut self) {
        let old = self.name.clone();
        let Some(name) = dialog::prompt("Rename Sheet", "Name:", &title_of(&old), Input::Text, 26) else { return };
        let ext = if old.ends_with(".tsv") { "tsv" } else { "csv" };
        let file = file_name(&name, ext);
        if file.is_empty() || file == old {
            return;
        }
        if fs::size(&file).is_ok() {
            return dialog::status(Some("There's a sheet of that name already."), 0);
        }
        self.commit();
        self.name = file.clone();
        self.save();
        let _ = fs::remove(&old);
        if self.headings {
            self.set_headings(true, Some(&old));
        }
        let _ = fs::write("state.txt", &file);
        pda::title(&title_of(&file));
    }

    fn delete(&mut self) {
        let q = format!("Delete the sheet \"{}\"?", title_of(&self.name));
        if pda::alert(AlertKind::Confirm, "Delete Sheet", &q, "Delete|Cancel") != Some(0) {
            return;
        }
        let _ = fs::remove(&self.name);
        let old = self.name.clone();
        self.set_headings(false, Some(&old));
        self.name.clear();
        let _ = fs::remove("state.txt");
        self.screen = Screen::Files;
        self.show_files();
    }

    /// Records whether the sheet has a headings row (`old`: a name it had before).
    fn set_headings(&mut self, on: bool, old: Option<&str>) {
        let mut list: Vec<String> = self.heading_files().into_iter().filter(|f| *f != self.name && Some(f.as_str()) != old).collect();
        if on && !self.name.is_empty() {
            list.push(self.name.clone());
        }
        let _ = fs::write("headings.txt", list.join("\n"));
        self.headings = on;
    }

    fn goto(&mut self) {
        let Some(t) = dialog::prompt("Go To Cell", "Cell:", &cell_name(self.sel.0, self.sel.1), Input::Text, 8) else { return };
        match parse_cell_name(&t) {
            Some((r, c)) if r < MAX_ROWS && c < MAX_COLS => self.select(r, c),
            _ => dialog::status(Some("Type a cell such as B12."), 0),
        }
    }

    fn edit(&mut self, id: u16) {
        self.commit();
        let (r, c) = self.sel;
        let what = match id {
            M_INS_ROW => {
                self.sheet.insert_row(r);
                format!("Row {} added", r + 1)
            }
            M_DEL_ROW => {
                self.sheet.delete_row(r);
                format!("Row {} deleted", r + 1)
            }
            M_INS_COL => {
                self.sheet.insert_col(c);
                format!("Column {} added", col_name(c))
            }
            M_DEL_COL => {
                self.sheet.delete_col(c);
                format!("Column {} deleted", col_name(c))
            }
            M_SORT_UP | M_SORT_DOWN => {
                self.sheet.sort(c, id == M_SORT_DOWN, self.first_row());
                format!("Sorted by column {}{}", col_name(c), if self.headings { ", below the headings" } else { "" })
            }
            _ => return,
        };
        self.save();
        self.recalc();
        self.show_cell();
        self.draw_grid();
        self.status(&what);
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => return self.new_sheet(),
            M_OPEN => return self.show_files(),
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Sheets",
                    "Sheets 1.0\n\nCSV files as spreadsheets. Formulas start with =, such as =SUM(B2:B9) or =B2*C2; they're kept in the file as typed.",
                    "OK",
                );
                return;
            }
            _ => {}
        }
        if self.screen != Screen::Sheet {
            return dialog::status(Some("Open a sheet first."), 0);
        }
        match id {
            M_RENAME => self.rename(),
            M_DELETE => self.delete(),
            M_GOTO => self.goto(),
            M_HEADINGS => {
                self.commit();
                let on = !self.headings;
                self.set_headings(on, None);
                self.top = self.top.max(self.first_row());
                if on && self.sel.0 == 0 {
                    self.sel.0 = 1;
                }
                self.recalc();
                self.reveal();
                self.show_cell();
                self.draw_grid();
                self.status(if on { "Row 1 holds headings: kept in view" } else { "Row 1 is an ordinary row" });
            }
            _ => self.edit(id),
        }
    }

    fn control(&mut self, id: u16) {
        match (self.screen, id) {
            (Screen::Files, LIST) | (Screen::Files, B_OPEN) => self.open_row(),
            (Screen::Files, B_NEW) => self.new_sheet(),
            (Screen::Sheet, B_OK) => {
                self.commit();
                self.move_sel(1, 0);
                let _ = spots::go(0, 0);
            }
            _ => {}
        }
    }
}

impl App for Sheets {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Sheet", M_NEW, "New Sheet...", Some('N')),
            ("Sheet", M_OPEN, "Open Sheet...", Some('O')),
            ("Sheet", M_RENAME, "Rename Sheet...", None),
            ("Sheet", M_DELETE, "Delete Sheet...", None),
            ("Cells", M_GOTO, "Go To Cell...", Some('G')),
            ("Cells", M_INS_ROW, "Insert Row", None),
            ("Cells", M_DEL_ROW, "Delete Row", None),
            ("Cells", M_INS_COL, "Insert Column", None),
            ("Cells", M_DEL_COL, "Delete Column", None),
            ("Cells", M_SORT_UP, "Sort A to Z", None),
            ("Cells", M_SORT_DOWN, "Sort Z to A", None),
            ("Options", M_HEADINGS, "Row 1 Holds Headings", None),
            ("Options", M_ABOUT, "About Sheets", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut s = Sheets {
            screen: Screen::Files,
            files: Vec::new(),
            name: String::new(),
            sep: ',',
            sheet: Sheet::default(),
            headings: false,
            sel: (0, 0),
            top: 0,
            left: 0,
            widths: Vec::new(),
            shown: Vec::new(),
            pen: None,
        };
        // opened from a cell the Find button found
        if let Some(t) = pda::find_target() {
            if s.open(&t.file) {
                s.sel = s.cell_of(&t.file, t.offset as usize);
                s.reveal();
                s.show_sheet();
                return s;
            }
        }
        let last = fs::read_to_string("state.txt").unwrap_or_default();
        if !last.is_empty() && fs::size(&last).is_ok() && s.open(&last) {
            s.show_sheet();
        } else {
            s.show_files();
        }
        s
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => {
                if self.screen == Screen::Sheet {
                    self.draw_grid();
                }
            }
            Event::PenDown { .. } | Event::PenMove { .. } | Event::PenUp { .. } => self.pen(e),
            Event::KeyDown(Key::Left) if self.screen == Screen::Sheet => self.move_sel(0, -1),
            Event::KeyDown(Key::Right) if self.screen == Screen::Sheet => self.move_sel(0, 1),
            Event::KeyDown(Key::Up) if self.screen == Screen::Sheet => self.move_sel(-1, 0),
            Event::KeyDown(Key::Down) if self.screen == Screen::Sheet => self.move_sel(1, 0),
            Event::Control { id, .. } => self.control(id),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Sheets);
