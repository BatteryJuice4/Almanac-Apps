//! Checkers on the screen.

use crate::draw::{disc, on, shaded};
use crate::{Act, Color, Level, Pen, Rect, Table, Think};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tabletop::checkers::{best_move, kind, player, Board, Move, KING};
use alloc::vec;
use pda::spots::Spot;
use tabletop::Rng;

pub struct Checkers {
    b: Board,
    /// The squares touched so far of the turn being made.
    path: Vec<u8>,
    /// Player 1 at the bottom.
    flip: bool,
}

pub fn fresh(flip: bool) -> Checkers {
    Checkers { b: Board::default(), path: Vec::new(), flip }
}

pub fn from_text(t: &str, flip: bool) -> Option<Checkers> {
    Board::from_text(t).map(|b| Checkers { b, path: Vec::new(), flip })
}

fn cell(r: Rect) -> (i32, i32, i32) {
    let n = (r.w.min(r.h) - 2) / 8;
    (r.x + (r.h.min(r.w) - 8 * n) / 2, r.y + (r.h - 8 * n) / 2, n)
}

const CROWN: [u8; 14] = [0x92, 0x00, 0xd6, 0x00, 0xfe, 0x00, 0xfe, 0x00, 0x7c, 0x00, 0x00, 0x00, 0x7c, 0x00];

impl Checkers {
    fn going(&self) -> Vec<Move> {
        self.b.moves().into_iter().filter(|m| m.path.starts_with(&self.path)).collect()
    }
}

impl Table for Checkers {
    fn text(&self) -> String {
        self.b.to_text()
    }

    fn turn(&self) -> usize {
        self.b.turn
    }

    fn counts(&self) -> Option<[u32; 2]> {
        Some([self.b.count(0) as u32, self.b.count(1) as u32])
    }

    fn result(&self) -> Option<(Option<usize>, String)> {
        self.b.result().map(|w| {
            let how = match w {
                None => "Nobody is getting on",
                Some(w) if self.b.count(1 - w) == 0 => "Every piece is taken",
                Some(_) => "No piece can move",
            };
            (w, how.to_string())
        })
    }

    fn note(&self) -> Option<&'static str> {
        if self.path.len() > 1 {
            Some("(jump again)")
        } else if self.path.is_empty() && self.b.moves().first().is_some_and(|m| m.taken != 0) {
            Some("(must jump)")
        } else {
            None
        }
    }

    fn draw(&self, r: Rect, show: bool) {
        let (x0, y0, n) = cell(r);
        pda::rect(x0 - 1, y0 - 1, 8 * n + 2, 8 * n + 2, Color::BLACK);
        let moves = self.going();
        // while a jump goes on, its piece is where it has got to
        let (from, now) = (self.path.first().copied(), self.path.last().copied());
        for sq in 0..64u8 {
            let (mut c, mut d) = ((sq % 8) as i32, (sq / 8) as i32);
            if self.flip {
                (c, d) = (7 - c, 7 - d);
            }
            let q = Rect::new(x0 + c * n, y0 + d * n, n, n);
            if (sq / 8 + sq % 8) % 2 == 0 {
                pda::fill_rect(q.x, q.y, n, n, Color::WHITE);
                continue;
            }
            shaded(q);
            let (cx, cy) = (q.x + n / 2, q.y + n / 2);
            let p = match (from, now) {
                (Some(f), Some(t)) if sq == t => self.b.at[f as usize],
                (Some(f), _) if sq == f => 0,
                _ => self.b.at[sq as usize],
            };
            if self.b.last.contains(&sq) && self.path.is_empty() {
                pda::rect(q.x, q.y, n, n, Color::BLACK);
            }
            if p != 0 {
                disc(cx, cy, n / 2 - 3, player(p));
                if kind(p) == KING {
                    pda::bitmap(cx - 3, cy - 3, 9, 7, &CROWN, on(player(p)));
                }
                if now == Some(sq) {
                    pda::rect(q.x, q.y, n, n, Color::BLACK);
                    pda::rect(q.x + 1, q.y + 1, n - 2, n - 2, Color::BLACK);
                } else if show && self.path.is_empty() && moves.first().is_some_and(|m| m.taken != 0) && moves.iter().any(|m| m.path[0] == sq) {
                    // the pieces that can jump
                    pda::fill_circle(cx, cy, 2, on(player(p)));
                }
            } else if !self.path.is_empty() && moves.iter().any(|m| m.path.get(self.path.len()) == Some(&sq)) {
                pda::fill_circle(cx, cy, 5, Color::WHITE);
                pda::fill_circle(cx, cy, 3, Color::BLACK);
            }
        }
    }

    fn spots(&self, r: Rect) -> Vec<Spot> {
        let (x, y, n) = cell(r);
        vec![Spot::new(x, y, 8 * n, 8 * n).grid(8, 8)]
    }

    fn pen(&mut self, p: Pen, r: Rect, x: i32, y: i32) -> Act {
        let (x0, y0, n) = cell(r);
        let (mut c, mut d) = ((x - x0).div_euclid(n), (y - y0).div_euclid(n));
        if p != Pen::Down || !(0..8).contains(&c) || !(0..8).contains(&d) {
            return Act::None;
        }
        if self.flip {
            (c, d) = (7 - c, 7 - d);
        }
        let sq = (d * 8 + c) as u8;
        if !self.path.is_empty() {
            self.path.push(sq);
            let left = self.going();
            if let Some(m) = left.iter().find(|m| m.path == self.path) {
                self.b.play(m);
                self.path.clear();
                return Act::Moved;
            }
            if !left.is_empty() {
                return Act::Draw;
            }
            self.path.pop();
            if self.path.len() > 1 {
                return Act::Say("The jump must go on");
            }
            let again = self.path[0] == sq;
            self.path.clear();
            if again {
                return Act::Draw; // put down again
            }
        }
        let p = self.b.at[sq as usize];
        if p == 0 || player(p) != self.b.turn {
            return Act::Draw;
        }
        self.path.push(sq);
        if self.going().is_empty() {
            self.path.clear();
            return Act::Say(if self.b.moves().first().is_some_and(|m| m.taken != 0) { "Another piece must jump" } else { "That piece can't move" });
        }
        Act::Draw
    }

    fn think(&mut self, level: Level, rng: &mut Rng) -> Think {
        if let Some(m) = best_move(&self.b, level, rng) {
            self.b.play(&m);
        }
        Think::Done
    }
}
