//! Mancala: the six-pit sowing game, against the Almanac or two players on one device.
//!
//! Your pits are the bottom row, your store on the right; the other player's across the
//! top, their store on the left. A tap on one of your pits sows it. The seeds show as
//! dots with their count; the pit last sown from and where its last seed fell are marked.
//! The rules and the engine are in `crates/sowing`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::spots::{self, Spot};
use pda::fs;
use pda::{AlertKind, App, Color, Event, Font};

use sowing::{best_pit, first_pit, Board, Sown, STORE};

const B_NEW: u16 = 1;
const STATUS: u16 = 2;

const M_NEW: u16 = 1;
const M_SEEDS: u16 = 2;
const M_LEVEL: u16 = 3;
const M_RULES: u16 = 4;
const M_ABOUT: u16 = 5;

const LEVELS: [&str; 3] = ["Easy", "Medium", "Hard"];
const DEPTH: [u32; 3] = [1, 3, 6];

struct Mancala {
    board: Board,
    versus: bool,
    level: usize,
    per_pit: u8,
    /// The last turn: the pit sown and what happened.
    last: Option<(usize, Sown)>,
    thinking: bool,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

/// A place's rectangle: (x, y, w, h).
struct Geo {
    x0: i32,
    pit_w: i32,
    pit_h: i32,
    top_y: i32,
    store_w: i32,
}

impl Mancala {
    fn geo(&self) -> Geo {
        let s = pda::screen();
        let store_w = (s.width / 8).max(26);
        let pit_w = (s.width - 2 * store_w - 8) / 6;
        let x0 = (s.width - 6 * pit_w - 2 * store_w) / 2;
        let avail = bottom() - 18 - 2 * (Font::Small.height() + 4) - 8;
        let pit_h = (avail / 2 - 4).min(pit_w * 2).max(24);
        let board_h = 2 * pit_h + 8;
        let top_y = 18 + Font::Small.height() + 6 + (avail - board_h).max(0) / 2;
        Geo { x0, pit_w, pit_h, top_y, store_w }
    }

    fn place_rect(&self, p: usize) -> (i32, i32, i32, i32) {
        let g = self.geo();
        let px0 = g.x0 + g.store_w;
        match p {
            6 => (px0 + 6 * g.pit_w + 2, g.top_y, g.store_w - 4, 2 * g.pit_h + 8),
            13 => (g.x0 + 2, g.top_y, g.store_w - 4, 2 * g.pit_h + 8),
            0..=5 => (px0 + p as i32 * g.pit_w + 2, g.top_y + g.pit_h + 8, g.pit_w - 4, g.pit_h),
            _ => (px0 + (12 - p as i32) * g.pit_w + 2, g.top_y, g.pit_w - 4, g.pit_h),
        }
    }

    fn place_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..14).find(|p| {
            let (px, py, w, h) = self.place_rect(*p);
            x >= px && x < px + w && y >= py && y < py + h
        })
    }

    fn draw_place(&self, p: usize) {
        let (x, y, w, h) = self.place_rect(p);
        pda::fill_rect(x - 1, y - 1, w + 2, h + 2, Color::BG);
        let n = self.board.seeds[p] as i32;
        let marked = self.last.is_some_and(|(from, s)| s.last == p || from == p);
        pda::round_rect(x, y, w, h, 6, Color::FRAME);
        if self.last.is_some_and(|(_, s)| s.last == p) {
            pda::round_rect(x + 1, y + 1, w - 2, h - 2, 5, Color::FRAME);
        } else if self.last.is_some_and(|(from, _)| from == p) {
            // the pit sown from: dotted inside its frame
            for i in (x + 4..x + w - 4).step_by(3) {
                pda::pixel(i, y + 2, Color::TEXT);
                pda::pixel(i, y + h - 3, Color::TEXT);
            }
        }
        let _ = marked;
        // the seeds as dots, as many as fit; the count under them
        let th = Font::Small.height();
        let room_h = h - th - 6;
        let per_row = ((w - 6) / 6).max(1);
        let rows_fit = (room_h / 6).max(1);
        let shown = n.min(per_row * rows_fit);
        let ink = if pda::color_mode() { Color::GREEN } else { Color::TEXT };
        let rows = (shown + per_row - 1) / per_row.max(1);
        let start_y = y + 3 + (room_h - rows * 6) / 2;
        for i in 0..shown {
            let (r, c) = (i / per_row, i % per_row);
            let in_row = if r == rows - 1 { shown - r * per_row } else { per_row };
            let sx = x + (w - in_row * 6) / 2 + c * 6 + 3;
            pda::fill_circle(sx, start_y + r * 6 + 3, 2, ink);
        }
        let t = n.to_string();
        let f = if p == STORE[0] || p == STORE[1] { Font::Bold } else { Font::Small };
        let tw = pda::text_width(f, &t);
        pda::text(f, x + (w - tw) / 2, y + h - f.height() - 2, &t, Color::TEXT);
    }

    fn draw_board(&self) {
        let s = pda::screen();
        let g = self.geo();
        let names = if self.versus { ("Almanac", "You") } else { ("Player 2", "Player 1") };
        let lh = Font::Small.height();
        pda::fill_rect(0, g.top_y - lh - 4, s.width, lh + 2, Color::BG);
        pda::text(Font::Small, g.x0 + 2, g.top_y - lh - 3, &format!("{}  <", names.0), Color::TEXT);
        let by = g.top_y + 2 * g.pit_h + 10;
        pda::fill_rect(0, by, s.width, lh + 2, Color::BG);
        let t = format!(">  {}", names.1);
        pda::text(Font::Small, s.width - g.x0 - 2 - pda::text_width(Font::Small, &t), by + 1, &t, Color::TEXT);
        for p in 0..14 {
            self.draw_place(p);
        }
        // with keys: the pits of whoever's turn it is, from the left
        let f = first_pit(if self.versus { 0 } else { self.board.turn });
        let mut pits: Vec<Spot> = (f..f + 6).map(|p| self.place_rect(p)).map(|(x, y, w, h)| Spot::new(x, y, w, h)).collect();
        if f > 0 {
            pits.reverse();
        }
        spots::show(&pits);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn who(&self, player: usize) -> &'static str {
        match (self.versus, player) {
            (true, 0) => "You",
            (true, _) => "The Almanac",
            (false, 0) => "Player 1",
            (false, _) => "Player 2",
        }
    }

    fn show_state(&self) {
        let b = &self.board;
        let t = if b.over() {
            match b.winner() {
                Some(0) if self.versus => format!("You win, {} to {}", b.seeds[6], b.seeds[13]),
                Some(w) => format!("{} wins, {} to {}", self.who(w), b.seeds[STORE[w]], b.seeds[STORE[1 - w]]),
                None => format!("A draw, {} each", b.seeds[6]),
            }
        } else if self.thinking {
            "Thinking...".to_string()
        } else {
            let again = self.last.is_some_and(|(_, s)| s.again);
            let what = if again { "another turn" } else { "to move" };
            match (self.versus, b.turn) {
                (true, 0) => if again { "Another turn for you".to_string() } else { "Your turn".to_string() },
                _ => format!("{}: {}", self.who(b.turn), what),
            }
        };
        self.status(&t);
    }

    fn show(&mut self) {
        ctl::clear();
        let s = pda::screen();
        pda::title("Mancala");
        let bw = pda::text_width(Font::Std, "New") + 14;
        let _ = ctl::add(B_NEW, Kind::Button, Rect::new(1, bottom() + 2, bw, Font::Std.height() + 4), "New", 0);
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(bw + 6, bottom() + 4, s.width - bw - 8, Font::Std.height()), "", 0);
        pda::form_draw();
        self.draw_board();
        self.show_state();
    }

    fn save(&self) {
        let _ = fs::write("game.txt", format!("{} {} {}\n{}\n", if self.versus { "almanac" } else { "two" }, self.level, self.per_pit, self.board.to_text()));
    }

    fn play(&mut self, pit: usize) {
        let s = self.board.sow(pit);
        self.last = Some((pit, s));
        self.save();
        self.draw_board();
        if self.board.over() {
            self.show_state();
            let msg = match self.board.winner() {
                Some(0) if self.versus => "You win!".to_string(),
                Some(1) if self.versus => "The Almanac wins.".to_string(),
                Some(w) => format!("{} wins!", self.who(w)),
                None => "A draw.".to_string(),
            };
            pda::alert(AlertKind::Info, "Game Over", &format!("{}\n\n{} to {}.", msg, self.board.seeds[6].max(self.board.seeds[13]), self.board.seeds[6].min(self.board.seeds[13])), "OK");
            return;
        }
        if self.versus && self.board.turn == 1 {
            self.thinking = true;
            pda::set_timer(Some(400)); // a moment to see what happened
        }
        self.show_state();
    }

    fn device_move(&mut self) {
        self.thinking = false;
        if !self.versus || self.board.turn != 1 || self.board.over() {
            return self.show_state();
        }
        if let Some(p) = best_pit(&self.board, DEPTH[self.level.min(2)]) {
            self.play(p);
        }
    }

    fn tap(&mut self, x: i32, y: i32) {
        if self.thinking || self.board.over() {
            return;
        }
        let Some(p) = self.place_at(x, y) else { return };
        let me = self.board.turn;
        if self.versus && me != 0 {
            return;
        }
        let f = first_pit(me);
        if !(f..f + 6).contains(&p) {
            return self.status(if p == STORE[0] || p == STORE[1] { "Choose one of your pits" } else if self.versus { "Those are the Almanac's pits" } else { "Not your side" });
        }
        if self.board.seeds[p] == 0 {
            return self.status("That pit is empty");
        }
        self.play(p);
    }

    fn new_game(&mut self) {
        let Some(i) = dialog::choose("New Game", &["Play against the Almanac", "Two players"], Some(if self.versus { 0 } else { 1 })) else { return };
        self.versus = i == 0;
        self.board = Board::new(self.per_pit);
        self.last = None;
        self.thinking = false;
        pda::set_timer(None);
        self.save();
        self.show();
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => self.new_game(),
            M_SEEDS => {
                let opts = ["3 seeds", "4 seeds", "5 seeds", "6 seeds"];
                if let Some(i) = dialog::choose("Seeds per Pit", &opts, Some((self.per_pit.clamp(3, 6) - 3) as usize)) {
                    self.per_pit = i as u8 + 3;
                    self.save();
                    self.status(&format!("{} a pit from the next game", opts[i]));
                }
            }
            M_LEVEL => {
                if let Some(i) = dialog::choose("Level", &LEVELS, Some(self.level)) {
                    self.level = i;
                    self.save();
                    self.status(&format!("Level: {}", LEVELS[i]));
                }
            }
            M_RULES => {
                pda::alert(
                    AlertKind::Info,
                    "Rules",
                    "Choose a pit of yours: its seeds are sown one a pit to the right, into your store, along the other side. Last seed in your store: go again. In an empty pit of yours: take it and the seeds opposite. An empty side ends the game.",
                    "OK",
                );
            }
            M_ABOUT => {
                pda::alert(AlertKind::Info, "About Mancala", "Mancala 1.0\n\nThe traditional six-pit sowing game, against the Almanac at three levels or a friend on the same device.", "OK");
            }
            _ => {}
        }
    }
}

impl App for Mancala {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Game", M_NEW, "New Game...", Some('N')),
            ("Game", M_RULES, "Rules", None),
            ("Options", M_SEEDS, "Seeds per Pit...", None),
            ("Options", M_LEVEL, "Level...", None),
            ("Options", M_ABOUT, "About Mancala", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let saved = fs::read_to_string("game.txt").unwrap_or_default();
        let mut lines = saved.lines();
        let head: alloc::vec::Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        let versus = head.first() != Some(&"two");
        let level = head.get(1).and_then(|s| s.parse().ok()).unwrap_or(1usize).min(2);
        let per_pit = head.get(2).and_then(|s| s.parse().ok()).unwrap_or(4u8).clamp(3, 6);
        let board = lines.next().and_then(Board::from_text).unwrap_or_else(|| Board::new(per_pit));
        let mut m = Mancala { board, versus, level, per_pit, last: None, thinking: false };
        m.show();
        if m.versus && m.board.turn == 1 && !m.board.over() {
            m.thinking = true;
            pda::set_timer(Some(400));
            m.show_state();
        }
        m
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.draw_board(),
            Event::Timer => self.device_move(),
            Event::PenDown { x, y } => self.tap(x, y),
            Event::Control { id: B_NEW, .. } => self.new_game(),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Mancala);
