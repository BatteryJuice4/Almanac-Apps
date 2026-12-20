//! Crossword: puzzles in the open `.ipuz` format.
//!
//! The list of puzzles (four of our own, and the `.ipuz` files in `PDA/appdata/crossword/`),
//! the grid with the clue under it, written in with the pen or a keyboard, and the clues. The
//! format and the game are in `crates/crossgrid`. The app's files there: `NAME.sav`, a game
//! (`own-NAME.sav` for our own puzzles), and `state.txt`, the puzzle open and the size of its
//! squares.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key};

use crossgrid::{progress, Bad, Game, Mark, Puzzle, Scope, State};

const LIST: u16 = 1;
const STATUS: u16 = 2;
const B_DONE: u16 = 10;
const B_PREV: u16 = 11;
const B_NEXT: u16 = 12;
const VIEW: u16 = 20;

const M_CLUES: u16 = 1;
const M_SIZE: u16 = 2;
const M_AGAIN: u16 = 3;
const M_CHECK: u16 = 4;
const M_CHECK_ALL: u16 = 5;
const M_LETTER: u16 = 6;
const M_WORD: u16 = 7;
const M_SOLUTION: u16 = 8;
const M_ABOUT: u16 = 9;
const M_INFO: u16 = 10;

const OWN: [(&str, &str, &str); 4] = [
    ("mini1", "Mini 1", include_str!("../puzzles/mini1.ipuz")),
    ("mini2", "Mini 2", include_str!("../puzzles/mini2.ipuz")),
    ("week", "A Busy Week", include_str!("../puzzles/week.ipuz")),
    ("safe", "Safe and Sound", include_str!("../puzzles/safe.ipuz")),
];
const MAX_FILES: usize = 300;
const MAX_FILE: usize = 512 * 1024;
/// How long after the last letter the game is written to the card.
const SAVE_MS: u32 = 5000;

const TOP: i32 = 18;
/// The smallest squares a letter fits in, and the bigger ones.
const SMALL: i32 = 12;
const BIG: i32 = 19;
const LARGEST: i32 = 30;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Grid,
    Clues,
}

struct Item {
    /// The file's name without its ending; one of ours has "own-" before it.
    name: String,
    title: String,
}

struct Open {
    item: usize,
    puzzle: Puzzle,
    game: Game,
    state: State,
    /// The first square in view.
    view: (usize, usize),
}

struct Crossword {
    screen: Screen,
    items: Vec<Item>,
    open: Option<Open>,
    big: bool,
    unsaved: bool,
    /// The pen: where it went down, the view then, and whether it has dragged.
    pen: Option<(i32, i32, (usize, usize), bool)>,
}

/// A line at the bottom, or a dialog for more than fits there.
fn say(text: &str) {
    if pda::text_width(Font::Std, text) < pda::screen().width - 10 {
        dialog::status(Some(text), 0);
    } else {
        pda::alert(AlertKind::Info, "Crossword", text, "OK");
    }
}

fn small_button(id: u16, right: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Small, text) + 10;
    let _ = ctl::add(id, Kind::Button, Rect::new(right - w, 1, w, Font::Small.height() + 3), text, 0);
    let _ = ctl::set_style(id, style::BUTTON_SMALL);
    right - w
}

/// Digits 3 x 5 for the squares' numbers, the rows from the top, 3 bits each.
const DIGITS: [u16; 10] = [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71122, 0o75757, 0o75717];

fn number(x: i32, y: i32, label: &str, c: Color) {
    let mut x = x;
    for ch in label.chars() {
        if let Some(d) = ch.to_digit(10) {
            let d = DIGITS[d as usize];
            let bits: Vec<u8> = (0..5).map(|r| ((d >> (12 - 3 * r)) as u8 & 7) << 5).collect();
            pda::bitmap(x, y, 3, 5, &bits, c);
        }
        x += 4;
    }
}

/// `text` in two lines of `w` pixels, and whether all of it fitted.
fn wrap(f: Font, text: &str, w: i32) -> (Vec<String>, bool) {
    let mut out: Vec<String> = vec![String::new()];
    for word in text.split(' ') {
        let last = out.len() - 1;
        let joined = if out[last].is_empty() { word.to_string() } else { format!("{} {}", out[last], word) };
        if pda::text_width(f, &joined) <= w {
            out[last] = joined;
        } else if last == 0 && !out[0].is_empty() && pda::text_width(f, word) <= w {
            out.push(word.to_string());
        } else {
            return (out, false);
        }
    }
    (out, true)
}

/// A clue in two lines, in the small font when it needs that, and cut when even that is
/// too long (the clues' page has it whole).
fn wrap_clue(text: &str, w: i32) -> (Font, Vec<String>) {
    for f in [Font::Std, Font::Small] {
        if let (l, true) = wrap(f, text, w) {
            return (f, l);
        }
    }
    let (mut l, _) = wrap(Font::Small, text, w);
    if let Some(last) = l.last_mut() {
        while pda::text_width(Font::Small, &format!("{}...", last)) > w && last.pop().is_some() {}
        last.push_str("...");
    }
    (Font::Small, l)
}

impl Crossword {
    fn load(&mut self) {
        self.items = OWN.iter().map(|(n, t, _)| Item { name: format!("own-{}", n), title: t.to_string() }).collect();
        let mut files: Vec<String> = fs::list().into_iter().filter_map(|f| f.strip_suffix(".ipuz").map(|n| n.to_string())).collect();
        files.sort_by_key(|f| f.to_lowercase());
        files.truncate(MAX_FILES);
        self.items.extend(files.into_iter().map(|f| Item { title: f.replace('_', " "), name: f }));
    }

    fn kept(name: &str) -> Option<String> {
        fs::read_to_string(&format!("{}.sav", name)).ok()
    }

    fn save(&mut self) {
        let Some(o) = self.open.as_ref().filter(|_| self.unsaved) else { return };
        let name = format!("{}.sav", self.items[o.item].name);
        self.unsaved = false;
        if fs::write(&name, o.game.text(&o.puzzle)).is_err() {
            say("The game couldn't be saved: is the card full?");
        }
    }

    fn save_state(&self) {
        let open = self.open.as_ref().map_or("", |o| &self.items[o.item].name);
        let _ = fs::write("state.txt", format!("{}\n{}\n", open, if self.big { "big" } else { "fit" }));
    }

    // ---- The list ----

    fn show_list(&mut self) {
        self.save();
        self.open = None;
        self.screen = Screen::List;
        ctl::clear();
        let s = pda::screen();
        pda::title("Crossword");
        let hint = Font::Small.height() + 3;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, TOP, s.width, s.height - TOP - hint - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let rows: Vec<String> = self.items.iter().map(|i| format!("{}\t{}", i.title, Self::kept(&i.name).and_then(|t| progress(&t)).unwrap_or_default())).collect();
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::set_row_menu(LIST, &["Open", "Start Again", "Delete..."]);
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(3, s.height - hint, s.width - 6, hint), "Add .ipuz files to PDA/appdata/crossword", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        pda::form_draw();
    }

    fn open(&mut self, item: usize) -> bool {
        let Some(i) = self.items.get(item) else { return false };
        let parsed = match OWN.iter().find(|o| i.name.strip_prefix("own-") == Some(o.0)) {
            Some(o) => Puzzle::parse(o.2),
            None => {
                let f = format!("{}.ipuz", i.name);
                if fs::size(&f).is_ok_and(|n| n > MAX_FILE) {
                    Err(Bad::TooBig)
                } else {
                    match fs::read(&f) {
                        Ok(b) => Puzzle::parse(&String::from_utf8_lossy(&b)),
                        Err(_) => {
                            say("The file couldn't be read.");
                            return false;
                        }
                    }
                }
            }
        };
        let puzzle = match parsed {
            Ok(p) => p,
            Err(e) => {
                say(match e {
                    Bad::Format => "This isn't a puzzle Crossword can read: is it an .ipuz file?",
                    Bad::NotCrossword => "This file is another kind of puzzle, not a crossword.",
                    Bad::TooBig => "This puzzle is too big: 40 squares a side at most.",
                });
                return false;
            }
        };
        let game = Self::kept(&i.name).and_then(|t| Game::parse(&t, &puzzle)).unwrap_or_else(|| Game::new(&puzzle));
        let state = game.state(&puzzle);
        self.open = Some(Open { item, puzzle, game, state, view: (0, 0) });
        self.unsaved = false;
        self.save_state();
        self.show_grid();
        true
    }

    // ---- The grid ----

    fn clue_h() -> i32 {
        2 * Font::Std.height() + 4
    }

    /// The size of a square, how many are in view, and where the first one is.
    fn layout(&self, p: &Puzzle) -> (i32, usize, usize, i32, i32) {
        let s = pda::screen();
        let (aw, ah) = (s.width - 1, s.height - TOP - Self::clue_h() - 3);
        let fit = (aw / p.w as i32).min(ah / p.h as i32).min(LARGEST);
        let cs = fit.max(if self.big { BIG } else { SMALL });
        let (nx, ny) = (p.w.min((aw / cs) as usize), p.h.min((ah / cs) as usize));
        (cs, nx, ny, (aw - nx as i32 * cs) / 2, TOP + (ah - ny as i32 * cs) / 2)
    }

    fn show_grid(&mut self) {
        let Some(o) = &self.open else { return self.show_list() };
        let title = if o.puzzle.title.is_empty() { self.items[o.item].title.clone() } else { o.puzzle.title.clone() };
        self.screen = Screen::Grid;
        ctl::clear();
        let s = pda::screen();
        let x = small_button(B_DONE, s.width - 1, "Done");
        let mut t = title;
        if pda::text_width(Font::Bold, &t) > x - 24 {
            while pda::text_width(Font::Bold, &format!("{}...", t)) > x - 24 && t.pop().is_some() {}
            t += "...";
        }
        pda::title(&t);
        let y = s.height - Self::clue_h();
        for (id, x, st) in [(B_PREV, 0, style::REPEAT_LEFT), (B_NEXT, s.width - 15, style::REPEAT_RIGHT)] {
            let _ = ctl::add(id, Kind::Repeat, Rect::new(x, y + 6, 15, 18), "", 0);
            let _ = ctl::set_style(id, st);
        }
        self.follow();
        pda::form_draw();
        self.draw();
    }

    /// Moves the view so that the place is in it, with the rest of its word if it fits.
    fn follow(&mut self) {
        let Some(o) = &self.open else { return };
        let (_, nx, ny, _, _) = self.layout(&o.puzzle);
        let (w, h) = (o.puzzle.w, o.puzzle.h);
        let mut v = o.view;
        let mut see = |i: usize| {
            let (x, y) = (i % w, i / w);
            v.0 = v.0.min(x).max((x + 1).saturating_sub(nx));
            v.1 = v.1.min(y).max((y + 1).saturating_sub(ny));
        };
        if let Some(k) = o.game.word(&o.puzzle) {
            let c = &o.puzzle.words[k].cells;
            see(c[c.len() - 1]);
            see(c[0]);
        }
        see(o.game.at);
        v = (v.0.min(w - nx), v.1.min(h - ny));
        if let Some(o) = &mut self.open {
            o.view = v;
        }
    }

    fn draw(&self) {
        let Some(o) = self.open.as_ref().filter(|_| self.screen == Screen::Grid) else { return };
        let (p, g) = (&o.puzzle, &o.game);
        let (cs, nx, ny, x0, y0) = self.layout(p);
        let s = pda::screen();
        pda::fill_rect(0, TOP, s.width, s.height - Self::clue_h() - 2 - TOP, Color::BG);
        let word = g.word(p).map(|k| &p.words[k].cells);
        let color = pda::color_mode();
        // the word's squares: light dots in mono, a colour otherwise
        let side = cs - 1;
        let stride = (side as usize + 7) / 8;
        let mut dots = vec![0u8; stride * side as usize];
        for r in (1..side as usize).step_by(3) {
            for c in (1 + r / 3 % 2 * 2..side as usize).step_by(4) {
                dots[r * stride + c / 8] |= 0x80 >> (c % 8);
            }
        }
        let font = if cs >= BIG { Font::Bold } else { Font::Std };
        for vy in 0..ny {
            for vx in 0..nx {
                let i = (o.view.1 + vy) * p.w + o.view.0 + vx;
                let c = &p.cells[i];
                if c.void {
                    continue;
                }
                let (x, y) = (x0 + vx as i32 * cs, y0 + vy as i32 * cs);
                pda::rect(x, y, cs + 1, cs + 1, Color::FRAME);
                if !c.open {
                    pda::fill_rect(x, y, cs + 1, cs + 1, Color::FRAME);
                    continue;
                }
                let here = i == g.at;
                let mut ink = Color::TEXT;
                if here {
                    // a light edge tells it from a block; a small square's letter needs the height
                    let e = if color { 0 } else { 1 };
                    let ey = if cs >= BIG { e } else { 0 };
                    pda::fill_rect(x + 1 + e, y + 1 + ey, side - 2 * e, side - 2 * ey, Color::SELECT_BG);
                    ink = Color::SELECT_TEXT;
                } else if word.is_some_and(|w| w.contains(&i)) {
                    if color {
                        pda::fill_rect(x + 1, y + 1, side, side, Color::YELLOW);
                    } else {
                        pda::bitmap(x + 1, y + 1, side, side, &dots, Color::FRAME);
                    }
                }
                if c.circle {
                    pda::round_rect(x + 1, y + 1, side, side, side / 2, ink);
                }
                let l = g.letters[i];
                if !c.label.is_empty() && (cs >= BIG || l.is_none()) {
                    number(x + 2, y + 2, &c.label, ink);
                }
                if let Some(l) = l {
                    let mut t = [0u8; 4];
                    let t = l.encode_utf8(&mut t);
                    let low = if cs >= BIG { 2 } else { 0 };
                    let wrong = g.marks[i] == Mark::Wrong;
                    let tw = pda::text_width(font, t);
                    // capitals are 10 pixels high, a pixel under the font's top
                    pda::text(font, x + 1 + (side - tw + 1) / 2, y + (side - 10) / 2 + low, t, if wrong && color && !here { Color::RED } else { ink });
                    if wrong {
                        pda::line(x + 1, y + side, x + side, y + 1, ink);
                    }
                    if g.marks[i] == Mark::Shown {
                        pda::fill_rect(x + side - 2, y + side - 2, 3, 3, ink);
                    }
                }
                if c.bar_left {
                    pda::fill_rect(x - 1, y, 3, cs + 1, Color::FRAME);
                }
                if c.bar_top {
                    pda::fill_rect(x, y - 1, cs + 1, 3, Color::FRAME);
                }
            }
        }
        self.draw_clue();
        // with keys the arrows are the grid's own, as a keyboard's are; Back goes to the buttons
        spots::show(&[Spot::new(x0, y0, nx as i32 * cs + 1, ny as i32 * cs + 1).edges(Edges::ALL)]);
    }

    /// OK on a device worked with keys, whose number keys write no letters here: the whole word
    /// asked for.
    fn ask_word(&mut self) {
        let Some(o) = &self.open else { return };
        let Some(w) = o.game.word(&o.puzzle).map(|k| &o.puzzle.words[k]) else { return };
        let cells = w.cells.clone();
        let title = format!("{} {}, {} letters", w.label, if w.across { "Across" } else { "Down" }, cells.len());
        let clue = webtext::doc::fold(if w.clue.is_empty() { "(no clue)" } else { &w.clue });
        let Some(t) = dialog::prompt(&title, &clue, "", dialog::Input::Text, cells.len() + 8) else { return };
        let Some(o) = &mut self.open else { return };
        let mut at = cells.iter();
        for c in t.chars().filter(|c| c.is_alphanumeric()) {
            let Some(i) = at.next() else { break };
            o.game.at = *i;
            o.game.write(&o.puzzle, c);
        }
        self.changed();
    }

    fn draw_clue(&self) {
        let Some(o) = &self.open else { return };
        let s = pda::screen();
        let y = s.height - Self::clue_h();
        pda::line(0, y - 2, s.width, y - 2, Color::FRAME);
        pda::fill_rect(16, y - 1, s.width - 32, Self::clue_h() + 1, Color::BG);
        let Some(w) = o.game.word(&o.puzzle).map(|k| &o.puzzle.words[k]) else { return };
        let label = format!("{}{}", w.label, if w.across { "A" } else { "D" });
        let x = pda::text(Font::Bold, 18, y, &label, Color::TEXT) + 4;
        let text = webtext::doc::fold(if w.clue.is_empty() { "(no clue)" } else { &w.clue });
        let (f, lines) = wrap_clue(&text, s.width - 18 - x);
        for (i, l) in lines.iter().enumerate() {
            pda::text(f, x, y + i as i32 * Font::Std.height(), l, Color::TEXT);
        }
    }

    /// After every change of the letters.
    fn changed(&mut self) {
        self.unsaved = true;
        pda::set_timer(Some(SAVE_MS));
        self.follow();
        self.draw();
        let Some(o) = &mut self.open else { return };
        let was = o.state;
        o.state = o.game.state(&o.puzzle);
        if o.state == was {
            return;
        }
        let shown = o.game.shown();
        match o.state {
            State::Solved => {
                self.save();
                let more = match shown {
                    0 => String::new(),
                    1 => "\n\n1 letter was shown to you.".to_string(),
                    n => format!("\n\n{} letters were shown to you.", n),
                };
                pda::alert(AlertKind::Info, "Solved!", &format!("Every square is right.{}", more), "OK");
            }
            State::Full { wrong: true } => say("Every square is filled, but something isn't right yet."),
            _ => {}
        }
    }

    fn moved(&mut self) {
        self.unsaved = true; // the place is kept too
        self.follow();
        self.draw();
    }

    fn pen_down(&mut self, x: i32, y: i32) {
        let Some(o) = &self.open else { return };
        self.pen = Some((x, y, o.view, false));
    }

    fn pen_move(&mut self, x: i32, y: i32) {
        let Some((px, py, from, dragged)) = self.pen else { return };
        let Some(o) = &self.open else { return };
        let (cs, nx, ny, _, _) = self.layout(&o.puzzle);
        if (nx == o.puzzle.w && ny == o.puzzle.h) || py >= pda::screen().height - Self::clue_h() {
            return;
        }
        let d = ((px - x) / cs, (py - y) / cs);
        if !dragged && d == (0, 0) {
            return;
        }
        let to = |a: usize, d: i32, max: usize| (a as i32 + d).clamp(0, max as i32) as usize;
        let v = (to(from.0, d.0, o.puzzle.w - nx), to(from.1, d.1, o.puzzle.h - ny));
        self.pen = Some((px, py, from, true));
        if v != o.view {
            if let Some(o) = &mut self.open {
                o.view = v;
            }
            self.draw();
        }
    }

    fn pen_up(&mut self) {
        let Some((x, y, _, dragged)) = self.pen.take() else { return };
        if dragged {
            return;
        }
        if spots::at().is_some() {
            return self.ask_word();
        }
        let Some(o) = &mut self.open else { return };
        let s = pda::screen();
        if y >= s.height - Self::clue_h() {
            if (16..s.width - 16).contains(&x) {
                self.show_clues();
            }
            return;
        }
        let view = o.view;
        let (cs, nx, ny, x0, y0) = match &self.open {
            Some(o) => self.layout(&o.puzzle),
            None => return,
        };
        if x < x0 || y < y0 {
            return;
        }
        let (cx, cy) = (((x - x0) / cs) as usize, ((y - y0) / cs) as usize);
        if cx >= nx || cy >= ny {
            return;
        }
        if let Some(o) = &mut self.open {
            let cell = (view.1 + cy) * o.puzzle.w + view.0 + cx;
            if o.game.tap(&o.puzzle, cell) {
                self.moved();
            }
        }
    }

    // ---- The clues ----

    fn show_clues(&mut self) {
        let Some(o) = &self.open else { return };
        let mut t = String::new();
        for across in [true, false] {
            t += if across { "## Across\n\n" } else { "## Down\n\n" };
            for (i, w) in o.puzzle.words.iter().enumerate().filter(|w| w.1.across == across) {
                let clue = webtext::doc::escape(if w.clue.is_empty() { "(no clue)" } else { &w.clue });
                let tick = if o.game.word_full(w) { " \u{2713}" } else { "" };
                t += &format!(": **{}** [{}](w:{}){}\n", webtext::doc::escape(&w.label), clue, i, tick);
            }
            t.push('\n');
        }
        t.truncate(t.char_indices().map(|c| c.0).take_while(|i| *i <= 32_000).last().unwrap_or(0));
        self.screen = Screen::Clues;
        ctl::clear();
        let s = pda::screen();
        pda::title("Clues");
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, TOP, s.width - 6, s.height - TOP - 20), "", 0);
        let _ = ctl::set_long_text(VIEW, &t);
        let w = pda::text_width(Font::Std, "Done") + 14;
        let _ = ctl::add(B_DONE, Kind::Button, Rect::new(1, s.height - 16, w, Font::Std.height() + 2), "Done", 0);
        pda::form_draw();
    }

    // ---- What is tapped ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::List, LIST) if value >= 0 => {
                self.open(value as usize);
            }
            (Screen::Grid, B_DONE) => {
                self.show_list();
                self.save_state();
            }
            (Screen::Grid, B_PREV | B_NEXT) => {
                if let Some(o) = &mut self.open {
                    o.game.next_word(&o.puzzle, id == B_PREV);
                    self.moved();
                }
            }
            (Screen::Clues, B_DONE) => self.show_grid(),
            (Screen::Clues, VIEW) if value > 0 => {
                if let Some(n) = ctl::link(VIEW, value).and_then(|l| l.strip_prefix("w:").and_then(|n| n.parse().ok())) {
                    if let Some(o) = &mut self.open {
                        o.game.go(&o.puzzle, n);
                        self.unsaved = true;
                    }
                    self.show_grid();
                }
            }
            _ => {}
        }
    }

    fn typed(&mut self, c: char) {
        if self.screen != Screen::Grid {
            return;
        }
        let Some(o) = &mut self.open else { return };
        match c {
            '\u{8}' => o.game.erase(&o.puzzle),
            '\n' | '\t' => {
                o.game.next_word(&o.puzzle, false);
                return self.moved();
            }
            ' ' => {
                o.game.turn(&o.puzzle);
                return self.moved();
            }
            c => {
                if !o.game.write(&o.puzzle, c) {
                    return;
                }
            }
        }
        self.changed();
    }

    fn key(&mut self, k: Key) {
        if self.screen != Screen::Grid {
            return;
        }
        let (dx, dy) = match k {
            Key::Left => (-1, 0),
            Key::Right => (1, 0),
            Key::Up => (0, -1),
            Key::Down => (0, 1),
            _ => return,
        };
        if let Some(o) = &mut self.open {
            o.game.arrow(&o.puzzle, dx, dy);
            self.moved();
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        let Some(i) = self.items.get(row.max(0) as usize).filter(|_| row >= 0) else { return };
        let (name, title) = (i.name.clone(), i.title.clone());
        match item {
            0 => {
                self.open(row as usize);
            }
            1 => {
                if Self::kept(&name).is_some() && pda::alert(AlertKind::Confirm, "Start Again", &format!("Empty the squares of \"{}\"?", title), "Empty|Cancel") == Some(0) {
                    let _ = fs::remove(&format!("{}.sav", name));
                    self.show_list();
                }
            }
            2 => {
                if name.starts_with("own-") {
                    return say("This puzzle is part of Crossword.");
                }
                if pda::alert(AlertKind::Confirm, "Delete Puzzle", &format!("Delete \"{}\" from the card?", title), "Delete|Cancel") == Some(0) {
                    if fs::remove(&format!("{}.ipuz", name)).is_err() {
                        return say("It couldn't be deleted.");
                    }
                    let _ = fs::remove(&format!("{}.sav", name));
                    self.load();
                    self.show_list();
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        if id == M_ABOUT {
            pda::alert(
                AlertKind::Info,
                "About Crossword",
                "Crossword 1.0\n\nWrite a letter in the square. Choose the square again to go the other way, or the clue for all of them. Copy .ipuz puzzles to the card's PDA/appdata/crossword.",
                "OK",
            );
            return;
        }
        let Some(o) = &mut self.open else { return say("Open a puzzle first.") };
        let on_grid = self.screen == Screen::Grid;
        if matches!(id, M_CHECK | M_CHECK_ALL | M_LETTER | M_WORD | M_SOLUTION) && !o.puzzle.has_solution() {
            return say("This puzzle's file doesn't have its solution.");
        }
        match id {
            M_CLUES => return self.show_clues(),
            M_INFO => {
                let mut t = if o.puzzle.title.is_empty() { self.items[o.item].title.clone() } else { o.puzzle.title.clone() };
                if !o.puzzle.author.is_empty() {
                    t += &format!("\nBy {}", o.puzzle.author);
                }
                if !o.puzzle.copyright.is_empty() {
                    t += &format!("\n{}", o.puzzle.copyright);
                }
                t += &format!("\n\n{} by {}, {} words, {} of {} squares filled.", o.puzzle.w, o.puzzle.h, o.puzzle.words.len(), o.game.filled(&o.puzzle), o.puzzle.squares());
                pda::alert(AlertKind::Info, "About This Puzzle", &t.lines().map(webtext::doc::fold).collect::<Vec<_>>().join("\n"), "OK");
                return;
            }
            M_SIZE => {
                self.big = !self.big;
                self.save_state();
                return self.show_grid();
            }
            M_AGAIN => {
                if pda::alert(AlertKind::Confirm, "Start Again", "Empty every square?", "Empty|Cancel") != Some(0) {
                    return;
                }
                o.game = Game::new(&o.puzzle);
            }
            M_CHECK | M_CHECK_ALL => {
                let s = if id == M_CHECK { Scope::Word } else { Scope::All };
                let n = o.game.check(&o.puzzle, s);
                let t = match n {
                    0 => "No wrong letters.".to_string(),
                    1 => "1 letter is wrong.".to_string(),
                    n => format!("{} letters are wrong.", n),
                };
                if on_grid {
                    self.changed();
                }
                return dialog::status(Some(&t), 1500);
            }
            M_LETTER => o.game.reveal(&o.puzzle, Scope::Square),
            M_WORD => o.game.reveal(&o.puzzle, Scope::Word),
            M_SOLUTION => {
                if pda::alert(AlertKind::Confirm, "Show Solution", "Fill in the whole puzzle?", "Show|Cancel") != Some(0) {
                    return;
                }
                o.game.reveal(&o.puzzle, Scope::All);
                o.state = State::Solved; // no congratulations for that
            }
            _ => return,
        }
        if !on_grid {
            self.show_grid();
        }
        self.changed();
    }
}

impl App for Crossword {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Puzzle", M_CLUES, "Clues", Some('L')),
            ("Puzzle", M_SIZE, "Bigger or Smaller", Some('B')),
            ("Puzzle", M_INFO, "About This Puzzle", None),
            ("Puzzle", M_AGAIN, "Start Again...", None),
            ("Help", M_CHECK, "Check Word", Some('K')),
            ("Help", M_CHECK_ALL, "Check Everything", None),
            ("Help", M_LETTER, "Show Letter", None),
            ("Help", M_WORD, "Show Word", None),
            ("Help", M_SOLUTION, "Show Solution...", None),
            ("Options", M_ABOUT, "About Crossword", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let state = fs::read_to_string("state.txt").unwrap_or_default();
        let mut l = state.lines();
        let (last, big) = (l.next().unwrap_or("").to_string(), l.next() == Some("big"));
        let mut a = Crossword { screen: Screen::List, items: Vec::new(), open: None, big, unsaved: false, pen: None };
        a.load();
        let at = a.items.iter().position(|i| i.name == last);
        if !at.is_some_and(|i| a.open(i)) {
            a.show_list();
        }
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { row, item, .. } => self.row_menu(row, item),
            Event::PenDown { x, y } if self.screen == Screen::Grid => self.pen_down(x, y),
            Event::PenMove { x, y } => self.pen_move(x, y),
            Event::PenUp { .. } => self.pen_up(),
            Event::Char(c) => self.typed(c),
            Event::KeyDown(k) => self.key(k),
            Event::Timer => self.save(),
            Event::Redraw => self.draw(),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.save();
    }
}

pda::app!(Crossword);
