//! Mines: find the mines in a field of hidden cells.
//!
//! A tap opens a cell (the first always opens an area); holding a cell, or tapping it with
//! Flag ticked, marks a mine; tapping an open number with all its flags placed opens the
//! cells round it. Three sizes, a clock, best times, numbered deals (play one again), and
//! the game kept between runs. The puzzle is in `crates/minefield`; the drawings are ours.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Color, Event, Font};

use minefield::{Field, State};

const B_NEW: u16 = 1;
const C_FLAG: u16 = 2;
const STATUS: u16 = 3;

const M_NEW: u16 = 1;
const M_AGAIN: u16 = 2;
const M_DEAL: u16 = 3;
const M_SIZE: u16 = 4;
const M_BEST: u16 = 5;
const M_ABOUT: u16 = 6;

/// Sizes: name, columns, rows, mines.
const SIZES: [(&str, usize, usize, usize); 3] = [("Small", 9, 9, 10), ("Medium", 12, 11, 22), ("Large", 15, 12, 36)];
/// A hold this long flags a cell.
const HOLD_MS: u32 = 450;

struct Mines {
    field: Field,
    size: usize,
    /// Seconds played before `since`, and when the clock last started.
    played: u32,
    since: Option<i64>,
    /// The cell under the pen and when it went down.
    down: Option<(usize, u32)>,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn clock(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

impl Mines {
    // ---- Geometry ----

    fn cell(&self) -> i32 {
        let s = pda::screen();
        ((s.width - 4) / self.field.w as i32).min((bottom() - 22) / self.field.h as i32)
    }

    fn origin(&self) -> (i32, i32) {
        let s = pda::screen();
        let c = self.cell();
        let (fw, fh) = (c * self.field.w as i32, c * self.field.h as i32);
        ((s.width - fw) / 2, 18 + (bottom() - 20 - fh) / 2)
    }

    fn cell_at(&self, x: i32, y: i32) -> Option<usize> {
        let (ox, oy) = self.origin();
        let c = self.cell();
        if x < ox || y < oy {
            return None;
        }
        let (cx, cy) = (((x - ox) / c) as usize, ((y - oy) / c) as usize);
        (cx < self.field.w && cy < self.field.h).then_some(cy * self.field.w + cx)
    }

    // ---- Drawing ----

    fn draw_flag(&self, x: i32, y: i32, c: i32) {
        let pole = c * 3 / 5;
        let (mx, top) = (x + c / 2 + c / 8, y + (c - pole) / 2 - 1);
        pda::fill_rect(mx, top, 1, pole, Color::TEXT); // the pole
        // a pennant to the left of it, narrowing to a point
        let (fw, fh) = ((c * 2 / 5).max(4), (c * 2 / 5).max(4));
        let ink = if pda::color_mode() { Color::RED } else { Color::TEXT };
        for i in 0..fw {
            let h = (fh * (fw - i) / fw).max(1);
            pda::fill_rect(mx - 1 - i, top + (fh - h) / 2, 1, h, ink);
        }
    }

    fn draw_mine(&self, x: i32, y: i32, c: i32) {
        let (cx, cy, r) = (x + c / 2, y + c / 2, (c / 4).max(2));
        for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
            let l = r + 2;
            pda::line(cx - dx * l, cy - dy * l, cx + dx * l, cy + dy * l, Color::TEXT);
        }
        pda::fill_circle(cx, cy, r, Color::TEXT);
        pda::fill_rect(cx - r / 2, cy - r / 2, 2, 2, Color::BG); // a glint
    }

    fn draw_cell(&self, i: usize) {
        let f = &self.field;
        let c = self.cell();
        let (ox, oy) = self.origin();
        let (x, y) = (ox + (i % f.w) as i32 * c, oy + (i / f.w) as i32 * c);
        let lost = matches!(f.state, State::Lost(_));
        pda::fill_rect(x, y, c, c, Color::BG);
        if f.open[i] || (lost && f.mine[i] && !f.flag[i]) {
            if f.mine[i] {
                if f.state == State::Lost(i) {
                    // the mine that went off: a dark cell, the mine light on it
                    pda::fill_rect(x + 1, y + 1, c - 1, c - 1, if pda::color_mode() { Color::RED } else { Color::TEXT });
                    let (cx, cy, r) = (x + c / 2, y + c / 2, (c / 4).max(2));
                    pda::fill_circle(cx, cy, r, Color::BG);
                } else {
                    self.draw_mine(x, y, c);
                }
            } else {
                let n = f.count(i);
                if n > 0 {
                    const INK: [Color; 9] = [Color::TEXT, Color::BLUE, Color::GREEN, Color::RED, Color::MAGENTA, Color::RED, Color::CYAN, Color::TEXT, Color::TEXT];
                    let t = n.to_string();
                    let tw = pda::text_width(Font::Bold, &t);
                    let col = if pda::color_mode() { INK[n] } else { Color::TEXT };
                    pda::text(Font::Bold, x + (c - tw) / 2 + 1, y + (c - Font::Bold.height()) / 2 + 1, &t, col);
                }
            }
            // a fine grid between open cells
            pda::line(x, y, x + c, y, Color::FIELD_LINE);
            pda::line(x, y, x, y + c, Color::FIELD_LINE);
        } else {
            // a closed cell: raised, with a light screen in mono
            if pda::color_mode() {
                pda::fill_rect(x + 1, y + 1, c - 2, c - 2, Color::CYAN);
            } else {
                for yy in (y + 2..y + c - 2).step_by(2) {
                    for xx in ((x + 2 + (yy - y) % 4 / 2)..x + c - 2).step_by(2) {
                        pda::pixel(xx, yy, Color::TEXT);
                    }
                }
            }
            pda::rect(x, y, c, c, Color::FRAME);
            pda::line(x + c - 2, y + 2, x + c - 2, y + c - 2, Color::FRAME); // its shadow
            pda::line(x + 2, y + c - 2, x + c - 2, y + c - 2, Color::FRAME);
            if f.flag[i] {
                pda::fill_rect(x + 2, y + 2, c - 4, c - 4, Color::BG);
                self.draw_flag(x, y, c);
                if lost && !f.mine[i] {
                    // a wrong flag: crossed out
                    pda::line(x + 2, y + 2, x + c - 3, y + c - 3, Color::TEXT);
                    pda::line(x + c - 3, y + 2, x + 2, y + c - 3, Color::TEXT);
                }
            }
        }
    }

    fn draw_field(&self) {
        for i in 0..self.field.w * self.field.h {
            self.draw_cell(i);
        }
        let (ox, oy) = self.origin();
        let c = self.cell();
        pda::rect(ox - 1, oy - 1, c * self.field.w as i32 + 2, c * self.field.h as i32 + 2, Color::FRAME);
        let (w, h) = (self.field.w, self.field.h);
        pda::spots::show(&[pda::spots::Spot::new(ox, oy, c * w as i32, c * h as i32).grid(w, h)]);
    }

    fn seconds(&self) -> u32 {
        self.played + self.since.map_or(0, |t| (pda::time::now() - t).max(0) as u32)
    }

    fn show_status(&self) {
        let f = &self.field;
        let t = match f.state {
            State::Won => format!("Cleared in {}!", clock(self.seconds())),
            State::Lost(_) => "A mine! Try New".to_string(),
            _ => format!("{} left   {}", f.mines as i32 - f.flags() as i32, clock(self.seconds())),
        };
        let _ = ctl::set_text(STATUS, &t);
        ctl::draw(STATUS);
    }

    fn show(&mut self) {
        ctl::clear();
        let s = pda::screen();
        pda::title(&format!("Mines {}", self.field.deal));
        let bw = pda::text_width(Font::Std, "New") + 14;
        let _ = ctl::add(B_NEW, Kind::Button, Rect::new(1, bottom() + 2, bw, Font::Std.height() + 4), "New", 0);
        let cw = pda::text_width(Font::Std, "Flag") + 22;
        let _ = ctl::add(C_FLAG, Kind::Check, Rect::new(bw + 6, bottom() + 2, cw, Font::Std.height() + 4), "Flag", 0);
        let x = bw + cw + 10;
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Std.height()), "", 0);
        pda::form_draw();
        self.draw_field();
        self.show_status();
    }

    // ---- Playing ----

    fn save(&self) {
        let _ = fs::write("game.txt", format!("{} {}\n{}", self.size, self.seconds(), self.field.to_text()));
    }

    fn start_clock(&mut self) {
        if self.since.is_none() && self.field.state == State::Playing {
            self.since = Some(pda::time::now());
            pda::set_timer(Some(1000));
        }
    }

    fn stop_clock(&mut self) {
        self.played = self.seconds();
        self.since = None;
        pda::set_timer(None);
    }

    fn new_game(&mut self, deal: u32) {
        let (_, w, h, m) = SIZES[self.size];
        self.stop_clock();
        self.played = 0;
        self.field = Field::new(w, h, m, deal);
        self.save();
        self.show();
    }

    fn random_deal() -> u32 {
        (pda::time::millis() ^ (pda::time::now() as u32).wrapping_mul(2654435761)) % 99_999 + 1
    }

    fn act(&mut self, i: usize, flag: bool) {
        let before = self.field.clone();
        if flag {
            self.field.toggle_flag(i);
        } else {
            self.field.reveal(i);
        }
        if self.field == before {
            return;
        }
        self.start_clock();
        let ended = matches!(self.field.state, State::Won | State::Lost(_));
        if ended {
            self.stop_clock();
        }
        // only the cells that changed
        for j in 0..self.field.open.len() {
            if ended || before.open[j] != self.field.open[j] || before.flag[j] != self.field.flag[j] {
                self.draw_cell(j);
            }
        }
        self.show_status();
        self.save();
        if self.field.state == State::Won {
            self.record_win();
        }
    }

    fn bests(&self) -> [u32; 3] {
        let t = fs::read_to_string("best.txt").unwrap_or_default();
        let mut b = [0u32; 3];
        for (i, v) in t.split_whitespace().take(3).enumerate() {
            b[i] = v.parse().unwrap_or(0);
        }
        b
    }

    fn record_win(&mut self) {
        let mut b = self.bests();
        let t = self.seconds();
        let best = b[self.size] == 0 || t < b[self.size];
        if best {
            b[self.size] = t;
            let _ = fs::write("best.txt", format!("{} {} {}", b[0], b[1], b[2]));
        }
        let msg = if best { format!("Cleared in {}: the best time for {}!", clock(t), SIZES[self.size].0) } else { format!("Cleared in {}. Best: {}.", clock(t), clock(b[self.size])) };
        pda::alert(AlertKind::Info, "Well Done", &msg, "OK");
    }

    fn pen_up(&mut self, x: i32, y: i32) {
        let Some((i, t)) = self.down.take() else { return };
        if self.cell_at(x, y) != Some(i) {
            return;
        }
        let held = pda::time::millis().wrapping_sub(t) >= HOLD_MS;
        let flag_mode = ctl::value(C_FLAG).unwrap_or(0) != 0;
        let open = self.field.open[i];
        // an open number is never flagged: a tap on it opens round it
        self.act(i, !open && (held != flag_mode));
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => self.new_game(Self::random_deal()),
            M_AGAIN => {
                let d = self.field.deal;
                self.new_game(d);
            }
            M_DEAL => {
                if let Some(d) = dialog::prompt_number("Deal Number", "Deal:", self.field.deal as i32, 1, 99_999) {
                    self.new_game(d as u32);
                }
            }
            M_SIZE => {
                let names: Vec<String> = SIZES.iter().map(|s| format!("{}: {} x {}, {} mines", s.0, s.1, s.2, s.3)).collect();
                if let Some(i) = dialog::choose("Size", &names, Some(self.size)) {
                    self.size = i;
                    self.new_game(Self::random_deal());
                }
            }
            M_BEST => {
                let b = self.bests();
                let lines: Vec<String> = SIZES.iter().enumerate().map(|(i, s)| format!("{}: {}", s.0, if b[i] == 0 { "none yet".to_string() } else { clock(b[i]) })).collect();
                pda::alert(AlertKind::Info, "Best Times", &lines.join("\n"), "OK");
            }
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Mines",
                    "Mines 1.0\n\nOpen every cell without a mine. A number tells how many mines touch it. Hold a cell (or tick Flag) to mark a mine.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Mines {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Game", M_NEW, "New Game", Some('N')),
            ("Game", M_AGAIN, "Same Deal Again", None),
            ("Game", M_DEAL, "Deal Number...", None),
            ("Options", M_SIZE, "Size...", None),
            ("Options", M_BEST, "Best Times", None),
            ("Options", M_ABOUT, "About Mines", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let saved = fs::read_to_string("game.txt").unwrap_or_default();
        let (head, rest) = saved.split_once('\n').unwrap_or(("", ""));
        let mut h = head.split_whitespace();
        let size = h.next().and_then(|s| s.parse().ok()).unwrap_or(0usize).min(2);
        let played = h.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let (_, w, hh, m) = SIZES[size];
        let field = Field::from_text(rest).unwrap_or_else(|| Field::new(w, hh, m, Self::random_deal()));
        let mut g = Mines { field, size, played, since: None, down: None };
        g.show();
        g.start_clock();
        g
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.draw_field(),
            Event::Timer => {
                if self.since.is_some() {
                    self.show_status();
                    pda::set_timer(Some(1000));
                }
            }
            Event::PenDown { x, y } => self.down = self.cell_at(x, y).map(|i| (i, pda::time::millis())),
            Event::PenUp { x, y } => self.pen_up(x, y),
            Event::Control { id: B_NEW, .. } => self.new_game(Self::random_deal()),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Mines);
