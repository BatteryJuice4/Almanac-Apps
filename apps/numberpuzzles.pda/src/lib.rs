//! Number Puzzles: Sudoku (9 x 9 and 6 x 6) and More or Less (5 x 5 and 6 x 6), made on the
//! device from a puzzle number, so two people can solve the same one.
//!
//! Tap a cell, then a number at the right (or write it, or type it; the arrow keys move). With
//! Notes on, the numbers go small into the cell. The puzzles and the reasoning behind Hint are
//! `crates/numgrid`'s.
//!
//! Files: `sudoku9.txt`, `sudoku6.txt`, `more5.txt`, `more6.txt` (each kind's puzzle, the format at
//! `Game::to_text`), `last.txt` (the kind shown last) and `solved.txt` (how many were solved, four
//! kinds by three levels).
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use numgrid::{make, Game, Why, KINDS};
use pda::ctl::{self, style, Kind, Rect};
use pda::spots::{self, Spot};
use pda::{dialog, fs, AlertKind, App, Color, Event, Font, Key};

const B_NEW: u16 = 1;
const B_UNDO: u16 = 2;
const B_HINT: u16 = 3;
const B_NOTES: u16 = 4;
const B_KINDS: u16 = 5;
const STATUS: u16 = 6;

const M_NEW: u16 = 1;
const M_NUMBER: u16 = 2;
const M_AGAIN: u16 = 3;
const M_KINDS: u16 = 4;
const M_UNDO: u16 = 5;
const M_NOTE_ALL: u16 = 6;
const M_CHECK: u16 = 7;
const M_HINT: u16 = 8;
const M_RULES: u16 = 9;
const M_SOLVED: u16 = 10;
const M_ABOUT: u16 = 11;

const LEVELS: [&str; 3] = ["Easy", "Medium", "Hard"];
const NAMES: [&str; 4] = ["Sudoku", "Small Sudoku", "More or Less", "More or Less, 6 x 6"];
const CHOICES: [&str; 4] = ["Sudoku, 9 x 9", "Sudoku, 6 x 6", "More or Less, 5 x 5", "More or Less, 6 x 6"];
const FILES: [&str; 4] = ["sudoku9.txt", "sudoku6.txt", "more5.txt", "more6.txt"];
const LAST: &str = "last.txt";
const SOLVED: &str = "solved.txt";
const NUMBERS: u32 = 9999;

/// The digits 1 to 9 as notes: 3 wide, 5 high, the top row in the high bits.
const TINY: [u16; 9] = [0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71122, 0o75757, 0o75717];

struct Puzzles {
    kind: usize,
    g: Game,
    sel: usize,
    notes: bool,
    changed: bool,
}

/// Where things are.
struct Lie {
    x: i32,
    y: i32,
    pitch: i32,
    cell: i32,
    n: i32,
}

impl Lie {
    fn rect(&self, c: usize) -> Rect {
        let (r, k) = (c as i32 / self.n, c as i32 % self.n);
        Rect::new(self.x + k * self.pitch, self.y + r * self.pitch, self.cell, self.cell)
    }
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn inside(r: Rect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

fn centered(font: Font, r: Rect, t: &str, c: Color) {
    let w = pda::text_width(font, t);
    pda::text(font, r.x + (r.w - w + 1) / 2, r.y + (r.h - font.height() + 1) / 2, t, c);
}

fn tiny(x: i32, y: i32, v: usize, s: i32, c: Color) {
    for k in 0..15 {
        if TINY[v - 1] >> (14 - k) & 1 == 1 {
            pda::fill_rect(x + k % 3 * s, y + k / 3 * s, s, s, c);
        }
    }
}

fn dots(r: Rect) {
    if pda::color_mode() {
        return pda::fill_rect(r.x, r.y, r.w, r.h, Color::CYAN);
    }
    for y in (r.y..r.y + r.h).step_by(2) {
        for x in ((r.x + (y - r.y) % 4 / 2 * 2)..r.x + r.w).step_by(4) {
            pda::pixel(x, y, Color::BLACK);
        }
    }
}

fn read_solved() -> [u32; 12] {
    let mut v = [0; 12];
    let t = fs::read_to_string(SOLVED).unwrap_or_default();
    v.iter_mut().zip(t.split_whitespace()).for_each(|(v, w)| *v = w.parse().unwrap_or(0));
    v
}

fn random_number() -> u32 {
    let t = pda::time::now() as u32 ^ pda::time::millis().rotate_left(12);
    t.wrapping_mul(2_654_435_769) % NUMBERS + 1
}

impl Puzzles {
    fn lie(&self) -> Lie {
        let s = pda::screen();
        let n = KINDS[self.kind].n() as i32;
        let side = (bottom() - 19).min(s.width - 40);
        let boxes = KINDS[self.kind].boxes().is_some();
        let pitch = (side - 1) / n;
        let cell = if boxes { pitch + 1 } else { pitch - (pitch * 3 / 10).max(8) };
        let wide = if boxes { n * pitch + 1 } else { (n - 1) * pitch + cell };
        Lie { x: 2 + (side - wide) / 2, y: 18 + (bottom() - 19 - wide) / 2, pitch, cell, n }
    }

    /// The numbers at the right, and the rubber (0).
    fn pad(&self, v: usize) -> Rect {
        let s = pda::screen();
        let n = KINDS[self.kind].n() as i32 + 1;
        let h = ((bottom() - 19) / n).min(28);
        let w = 32.min(s.width - 4);
        let k = if v == 0 { n - 1 } else { v as i32 - 1 };
        Rect::new(s.width - w - 1, 18 + (bottom() - 19 - h * n) / 2 + k * h, w, h - 2)
    }

    fn load(kind: usize) -> Puzzles {
        let g = fs::read_to_string(FILES[kind]).ok().and_then(|t| Game::from_text(&t));
        let fresh = g.is_none();
        let g = g.unwrap_or_else(|| Game::new(make(KINDS[kind], 0, random_number())));
        let sel = g.cells.iter().position(|c| *c == 0).unwrap_or(0);
        Puzzles { kind, g, sel, notes: false, changed: fresh }
    }

    fn save(&mut self) {
        if self.changed {
            self.changed = fs::write(FILES[self.kind], self.g.to_text()).is_err();
        }
    }

    // ---- The screen ----

    fn show(&self) {
        ctl::clear();
        let s = pda::screen();
        pda::title(NAMES[self.kind]);
        let bw = pda::text_width(Font::Std, "Puzzles") + 10;
        let _ = ctl::add(B_KINDS, Kind::Button, Rect::new(s.width - bw - 1, 1, bw, 13), "Puzzles", 0);
        let _ = ctl::set_style(B_KINDS, style::BUTTON_SMALL);
        let mut x = 1;
        for (id, t) in [(B_NEW, "New"), (B_UNDO, "Undo"), (B_HINT, "Hint"), (B_NOTES, "Notes")] {
            let w = pda::text_width(Font::Std, t) + 12;
            let kind = if id == B_NOTES { Kind::Push } else { Kind::Button };
            let _ = ctl::add(id, kind, Rect::new(x, bottom() + 1, w, 16), t, 0);
            x += w + 3;
        }
        let _ = ctl::set_value(B_NOTES, self.notes as i32);
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x + 1, bottom() + 4, s.width - x - 2, Font::Small.height() + 1), &self.status(), 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        self.paint();
    }

    fn status(&self) -> String {
        match self.g.cells.iter().filter(|c| **c == 0).count() {
            _ if self.g.solved() => "Solved".to_string(),
            0 => "Not right yet".to_string(),
            n => format!("{} to go", n),
        }
    }

    fn paint(&self) {
        pda::form_draw();
        self.draw();
    }

    fn refresh(&self) {
        self.draw();
        let _ = ctl::set_text(STATUS, &self.status());
        ctl::draw(STATUS);
    }

    fn draw(&self) {
        let l = self.lie();
        let kind = KINDS[self.kind];
        let n = kind.n();
        let wide = (l.n - 1) * l.pitch + l.cell;
        pda::fill_rect(l.x - 1, l.y - 1, wide + 2, wide + 2, Color::WHITE);
        let clash = self.g.clashes();
        let same = self.g.cells[self.sel];
        for c in 0..n * n {
            let r = l.rect(c);
            let v = self.g.cells[c];
            if same > 0 && v == same {
                dots(Rect::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4));
                if !pda::color_mode() {
                    // a clear middle for the number
                    pda::fill_rect(r.x + r.w / 2 - 5, r.y + 4, 11, r.h - 8, Color::WHITE);
                }
            }
            pda::rect(r.x, r.y, r.w, r.h, Color::BLACK);
            if v > 0 {
                let given = self.g.is_given(c);
                let font = if l.cell >= 25 { Font::Large } else if given { Font::Bold } else { Font::Std };
                centered(font, r, &v.to_string(), if given { Color::BLACK } else { Color::BLUE });
                if given && l.cell >= 25 {
                    // a given number has a line under it where the large font has only one weight
                    pda::fill_rect(r.x + r.w / 2 - 5, r.y + r.h - 5, 11, 2, Color::BLACK);
                }
                if clash[c] {
                    for k in 0..6 {
                        pda::line(r.x + r.w - 2 - k, r.y + 1, r.x + r.w - 2, r.y + 1 + k, Color::RED);
                    }
                }
            } else {
                let s = if l.cell >= 33 { 2 } else { 1 };
                let step = (l.cell - 3) / 3;
                let tall = if n > 6 { step } else { (l.cell - 3) / 2 }; // two rows do for 6
                for v in (1..=n).filter(|v| self.g.notes[c] >> v & 1 == 1) {
                    let (k, j) = ((v as i32 - 1) % 3, (v as i32 - 1) / 3);
                    tiny(r.x + 2 + k * step + (step - 3 * s) / 2, r.y + 2 + j * tall + (tall - 5 * s) / 2, v, s, if pda::color_mode() && v as u8 == same { Color::RED } else { Color::BLACK });
                }
            }
        }
        if let Some((w, h)) = kind.boxes() {
            for (k, step, up) in [(0, w, true), (0, h, false)] {
                let mut k: usize = k;
                while k <= n {
                    let at = (k as i32 * l.pitch).min(wide - 1);
                    if up {
                        pda::fill_rect(l.x + at - (k > 0) as i32, l.y, 2 + (k > 0 && k < n) as i32, wide, Color::BLACK);
                    } else {
                        pda::fill_rect(l.x, l.y + at - (k > 0) as i32, wide, 2 + (k > 0 && k < n) as i32, Color::BLACK);
                    }
                    k += step;
                }
            }
        }
        for s in &self.g.puzzle.signs {
            let (a, b) = (l.rect(s.low as usize), l.rect(s.high as usize));
            let gap = l.pitch - l.cell;
            let half = (gap / 2 - 1).clamp(3, 5);
            let (cx, cy) = ((a.x + b.x + l.cell - 1) / 2, (a.y + b.y + l.cell - 1) / 2);
            // the point is at the smaller number
            for t in 0..2 {
                for k in [-1, 1] {
                    if a.y == b.y {
                        let d = if b.x > a.x { half } else { -half };
                        pda::line(cx - d / 2 + t, cy, cx + d - d / 2 + t, cy + k * half, Color::BLACK);
                    } else {
                        let d = if b.y > a.y { half } else { -half };
                        pda::line(cx, cy - d / 2 + t, cx + k * half, cy + d - d / 2 + t, Color::BLACK);
                    }
                }
            }
        }
        let r = l.rect(self.sel);
        // half outside the cell, to leave its notes clear
        for k in -1..2 {
            pda::rect(r.x + k, r.y + k, r.w - 2 * k, r.h - 2 * k, if pda::color_mode() { Color::RED } else { Color::BLACK });
        }
        for v in 0..=n {
            let r = self.pad(v);
            pda::fill_rect(r.x, r.y, r.w, r.h, Color::WHITE);
            pda::round_rect(r.x, r.y, r.w, r.h, 3, Color::FRAME);
            if v == 0 {
                centered(Font::Small, r, "Clear", Color::TEXT);
            } else if self.g.left(v as u8) == 0 {
                // all written: only the small digit
                tiny(r.x + r.w / 2 - 1, r.y + r.h / 2 - 2, v, 1, Color::TEXT);
            } else if self.notes {
                tiny(r.x + r.w / 2 - 3, r.y + r.h / 2 - 5, v, 2, Color::TEXT);
            } else {
                centered(Font::Bold, r, &v.to_string(), Color::TEXT);
            }
        }
        self.places();
    }

    /// The cells for the keys, the frame on the chosen one. Their number keys write.
    fn places(&self) {
        let l = self.lie();
        let side = l.n * l.pitch;
        let gap = (l.pitch - l.cell).max(0); // round the cells, not the signs between them
        if spots::show(&[Spot::new(l.x - gap / 2, l.y - gap / 2, side, side).grid(l.n as usize, l.n as usize)]) && spots::at().is_some() {
            let _ = spots::go(0, self.sel);
        }
    }

    // ---- Playing ----

    fn did(&mut self) {
        self.changed = true;
        pda::set_timer(Some(1500)); // written together a moment later
        self.refresh();
    }

    fn write(&mut self, v: u8) {
        if self.g.solved() {
            return;
        }
        if self.g.is_given(self.sel) {
            return dialog::status(Some("That number is given"), 1200);
        }
        if if self.notes && v > 0 { self.g.note(self.sel, v) } else { self.g.write(self.sel, v) } {
            self.did();
            self.finished();
        }
    }

    fn finished(&mut self) {
        if !self.g.solved() {
            return;
        }
        let mut v = read_solved();
        let at = self.kind * 3 + self.g.puzzle.level;
        v[at] += 1;
        let t: Vec<String> = v.iter().map(|n| n.to_string()).collect();
        let _ = fs::write(SOLVED, t.join(" "));
        self.save();
        let hints = match self.g.hints {
            0 => "without a hint".to_string(),
            1 => "with one hint".to_string(),
            n => format!("with {} hints", n),
        };
        pda::alert(AlertKind::Info, "Solved", &format!("Puzzle {}, {}, {}.\n\nThat makes {} of this kind and level.", self.g.puzzle.seed, LEVELS[self.g.puzzle.level], hints, v[at]), "OK");
        self.paint();
    }

    fn set_notes(&mut self, on: bool) {
        self.notes = on;
        let _ = ctl::set_value(B_NOTES, on as i32);
        self.draw();
    }

    fn undo(&mut self) {
        match self.g.undo() {
            _ if self.g.solved() => {}
            Some(c) => {
                self.sel = c;
                self.did();
            }
            None => dialog::status(Some("Nothing to undo"), 1200),
        }
    }

    fn hint(&mut self) {
        if self.g.solved() {
            return;
        }
        // reasoning from a wrong number leads nowhere: that is the hint then
        if let Some(c) = self.g.wrong().first().copied() {
            self.sel = c;
            self.g.hints += 1;
            self.did();
            pda::alert(AlertKind::Info, "Hint", "This number is not right.", "OK");
            return self.paint();
        }
        let Some((c, v, why, harder)) = self.g.hint() else { return };
        self.sel = c;
        self.g.hints += 1;
        self.did();
        let n = KINDS[self.kind].n();
        let mut t = match why {
            Why::OnlyNumber => format!("Only {} fits in this cell.", v),
            Why::OnlyCell(u) => format!("In this {}, {} fits only here.", ["row", "column", "box"][(u / n).min(2)], v),
        };
        if harder {
            t.push_str(" It takes pairs, or numbers held to one line of a box, to see it.");
        }
        if !self.g.puzzle.signs.is_empty() && !harder {
            t.push_str(" Mind the signs.");
        }
        if pda::alert(AlertKind::Info, "Hint", &t, "OK|Write It") == Some(1) {
            self.g.write(c, v);
            self.changed = true;
            pda::set_timer(Some(1500));
        }
        self.show();
        self.finished();
    }

    fn check(&mut self) {
        match self.g.wrong()[..] {
            [] => {
                pda::alert(AlertKind::Info, "Check", "Everything so far is right.", "OK");
            }
            [c, ..] => {
                let n = self.g.wrong().len();
                self.sel = c;
                self.draw();
                let t = if n == 1 { "One number is not right.".to_string() } else { format!("{} numbers are not right.", n) };
                pda::alert(AlertKind::Info, "Check", &format!("{} The first is chosen.", t), "OK");
            }
        }
        self.paint();
    }

    fn begin(&mut self, level: usize, number: u32) {
        if level == 2 {
            dialog::status(Some("Making a puzzle..."), 0);
        }
        self.g = Game::new(make(KINDS[self.kind], level, number));
        dialog::status(None, 0);
        self.sel = self.g.cells.iter().position(|c| *c == 0).unwrap_or(0);
        self.changed = true;
        self.save();
        self.show();
    }

    fn pick_level(&mut self) -> Option<usize> {
        let pick = dialog::choose("New Puzzle", &LEVELS, Some(self.g.puzzle.level));
        if pick.is_none() {
            self.paint();
        }
        pick
    }

    fn kinds(&mut self) {
        let Some(k) = dialog::choose("Puzzles", &CHOICES, Some(self.kind)).filter(|k| *k != self.kind) else { return self.paint() };
        self.save();
        self.open(k);
    }

    fn open(&mut self, k: usize) {
        let new = fs::size(FILES[k]).is_err();
        *self = Puzzles::load(k);
        self.save();
        let _ = fs::write(LAST, k.to_string());
        self.show();
        if new {
            self.rules();
        }
    }

    fn rules(&self) {
        let t = match KINDS[self.kind].boxes() {
            Some(_) => format!("Every row, every column and every box has each number from 1 to {} once.", KINDS[self.kind].n()),
            None => format!("Every row and every column has each number from 1 to {} once. A sign between two cells points at the smaller number.", KINDS[self.kind].n()),
        };
        pda::alert(AlertKind::Info, NAMES[self.kind], &format!("{}\n\nChoose a cell, then a number. With Notes on, numbers go in small, to remember what may fit.", t), "OK");
        self.paint();
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => {
                if let Some(l) = self.pick_level() {
                    self.begin(l, random_number());
                }
            }
            M_NUMBER => {
                let n = dialog::prompt_number("Puzzle Number", "The same number and level always give the same puzzle:", self.g.puzzle.seed as i32, 1, NUMBERS as i32);
                let Some(n) = n else { return self.paint() };
                if let Some(l) = self.pick_level() {
                    self.begin(l, n as u32);
                }
            }
            M_AGAIN => {
                if pda::alert(AlertKind::Confirm, "Start Again", "Rub out everything you wrote in this puzzle?", "Start Again|Cancel") == Some(0) {
                    self.g = Game::new(self.g.puzzle.clone());
                    self.changed = true;
                    self.save();
                }
                self.show();
            }
            M_KINDS => self.kinds(),
            M_UNDO => self.undo(),
            M_NOTE_ALL => {
                if !self.g.solved() {
                    self.g.note_all();
                    self.did();
                }
            }
            M_CHECK => self.check(),
            M_HINT => self.hint(),
            M_RULES => self.rules(),
            M_SOLVED => {
                let v = read_solved();
                let mut t = String::from("Easy, Medium, Hard:");
                for (k, name) in CHOICES.iter().enumerate() {
                    t.push_str(&format!("\n{}: {}, {}, {}", name, v[k * 3], v[k * 3 + 1], v[k * 3 + 2]));
                }
                pda::alert(AlertKind::Info, "Puzzles Solved", &t, "OK");
                self.paint();
            }
            M_ABOUT => {
                let p = &self.g.puzzle;
                pda::alert(AlertKind::Info, "About Number Puzzles", &format!("Number Puzzles 1.0\n\nEvery puzzle has one answer and can be found by reasoning.\n\nThis one: number {}, {}.", p.seed, LEVELS[p.level]), "OK");
                self.paint();
            }
            _ => {}
        }
    }

    fn pen(&mut self, x: i32, y: i32) {
        let n = KINDS[self.kind].n();
        if let Some(v) = (0..=n).find(|v| inside(self.pad(*v), x, y)) {
            return self.write(v as u8);
        }
        let l = self.lie();
        if spots::at().is_some() {
            return self.set_notes(!self.notes); // OK on the cell chosen already
        }
        if let Some(c) = (0..n * n).find(|c| inside(l.rect(*c), x, y)) {
            self.sel = c;
            self.draw();
        }
    }

    fn step(&mut self, dr: usize, dc: usize) {
        let n = KINDS[self.kind].n();
        self.sel = (self.sel / n + dr) % n * n + (self.sel % n + dc) % n;
        self.draw();
    }
}

impl App for Puzzles {
    fn start() -> Self {
        for (m, id, l, s) in [
            ("Puzzle", M_NEW, "New...", Some('N')),
            ("Puzzle", M_NUMBER, "By Number...", Some('B')),
            ("Puzzle", M_AGAIN, "Start Again...", None),
            ("Puzzle", M_KINDS, "Other Puzzles...", Some('O')),
            ("Puzzle", M_SOLVED, "Puzzles Solved", None),
            ("Solve", M_UNDO, "Undo", Some('U')),
            ("Solve", M_HINT, "Hint", Some('H')),
            ("Solve", M_CHECK, "Check", Some('K')),
            ("Solve", M_NOTE_ALL, "Write All Notes", Some('W')),
            ("Options", M_RULES, "Rules", Some('R')),
            ("Options", M_ABOUT, "About Number Puzzles", None),
        ] {
            let _ = pda::menu::add(m, id, l, s);
        }
        let k = fs::read_to_string(LAST).ok().and_then(|t| t.trim().parse().ok()).filter(|k| *k < 4).unwrap_or(0);
        let new = fs::size(FILES[k]).is_err();
        let mut p = Puzzles::load(k);
        p.save();
        p.show();
        if new {
            p.rules();
        }
        p
    }

    fn event(&mut self, e: &Event) {
        let n = KINDS[self.kind].n();
        match *e {
            Event::Redraw => self.paint(),
            Event::Timer => self.save(),
            Event::PenDown { x, y } => self.pen(x, y),
            Event::Spot(Some((_, c))) if c != self.sel && c < n * n => {
                self.sel = c;
                self.draw();
            }
            Event::Char(c) => match c {
                '0' | ' ' | '\u{8}' => self.write(0),
                'n' | 'N' => self.set_notes(!self.notes),
                _ => {
                    if let Some(v) = c.to_digit(10).filter(|v| *v as usize <= n) {
                        self.write(v as u8);
                    }
                }
            },
            Event::KeyDown(k) => match k {
                Key::Up => self.step(n - 1, 0),
                Key::Down => self.step(1, 0),
                Key::Left => self.step(0, n - 1),
                Key::Right => self.step(0, 1),
                _ => {}
            },
            Event::Control { id, value, .. } => match id {
                B_NEW => self.menu(M_NEW),
                B_UNDO => self.undo(),
                B_HINT => self.hint(),
                B_NOTES => {
                    let _ = value;
                    self.set_notes(!self.notes);
                }
                B_KINDS => self.kinds(),
                _ => {}
            },
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.save();
    }
}

pda::app!(Puzzles);
