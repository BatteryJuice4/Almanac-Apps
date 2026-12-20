//! Reversi on the screen.

use crate::draw::disc;
use crate::{Act, Color, Level, Pen, Rect, Table, Think};
use alloc::format;
use alloc::string::String;
use tabletop::reversi::{best_move, Board};
use alloc::vec;
use alloc::vec::Vec;
use pda::spots::Spot;
use tabletop::Rng;

pub struct Reversi {
    b: Board,
    /// Who the last turn passed by, as they could not move.
    skipped: Option<usize>,
}

pub fn fresh() -> Reversi {
    Reversi { b: Board::default(), skipped: None }
}

pub fn from_text(t: &str) -> Option<Reversi> {
    Board::from_text(t).map(|b| Reversi { b, skipped: None })
}

fn cell(r: Rect) -> (i32, i32, i32) {
    let n = (r.w.min(r.h) - 1) / 8;
    (r.x + (r.h.min(r.w) - 8 * n) / 2, r.y + (r.h - 8 * n) / 2, n)
}

impl Reversi {
    fn play(&mut self, sq: u8) -> bool {
        let who = self.b.turn;
        let ok = self.b.play(sq);
        self.skipped = (ok && self.b.turn == who && !self.b.over()).then_some(1 - who);
        ok
    }
}

impl Table for Reversi {
    fn text(&self) -> String {
        self.b.to_text()
    }

    fn turn(&self) -> usize {
        self.b.turn
    }

    fn counts(&self) -> Option<[u32; 2]> {
        Some([self.b.count(0), self.b.count(1)])
    }

    fn result(&self) -> Option<(Option<usize>, String)> {
        let (a, b) = (self.b.count(0), self.b.count(1));
        self.b.over().then(|| {
            let how = format!("{} discs to {}", a.max(b), a.min(b));
            (if a == b { None } else { Some((b > a) as usize) }, how)
        })
    }

    fn note(&self) -> Option<&'static str> {
        self.skipped.map(|_| "(no move for the other)")
    }

    fn draw(&self, r: Rect, show: bool) {
        let (x0, y0, n) = cell(r);
        pda::fill_rect(x0, y0, 8 * n + 1, 8 * n + 1, if pda::color_mode() { Color::GREEN } else { Color::WHITE });
        for k in 0..=8 {
            pda::line(x0 + k * n, y0, x0 + k * n, y0 + 8 * n, Color::BLACK);
            pda::line(x0, y0 + k * n, x0 + 8 * n, y0 + k * n, Color::BLACK);
        }
        for (c, d) in [(2, 2), (6, 2), (2, 6), (6, 6)] {
            pda::fill_circle(x0 + c * n, y0 + d * n, 2, Color::BLACK);
        }
        let can = if show { self.b.moves() } else { 0 };
        for sq in 0..64 {
            let (cx, cy) = (x0 + sq % 8 * n + n / 2, y0 + sq / 8 * n + n / 2);
            if let Some(who) = (0..2).find(|w| self.b.discs[*w] >> sq & 1 == 1) {
                disc(cx, cy, n / 2 - 3, who);
                if self.b.last == Some(sq as u8) {
                    pda::fill_circle(cx, cy, 2, crate::draw::on(who));
                }
            } else if can >> sq & 1 == 1 {
                pda::fill_rect(cx - 1, cy - 1, 3, 3, Color::BLACK);
            }
        }
    }

    fn spots(&self, r: Rect) -> Vec<Spot> {
        let (x, y, n) = cell(r);
        vec![Spot::new(x, y, 8 * n, 8 * n).grid(8, 8)]
    }

    fn pen(&mut self, p: Pen, r: Rect, x: i32, y: i32) -> Act {
        let (x0, y0, n) = cell(r);
        let (c, d) = ((x - x0).div_euclid(n), (y - y0).div_euclid(n));
        if p != Pen::Down || !(0..8).contains(&c) || !(0..8).contains(&d) {
            return Act::None;
        }
        if self.play((d * 8 + c) as u8) { Act::Moved } else { Act::Say("A disc must turn others over") }
    }

    fn think(&mut self, level: Level, rng: &mut Rng) -> Think {
        if let Some(m) = best_move(&self.b, level, rng) {
            self.play(m);
        }
        Think::Done
    }
}
