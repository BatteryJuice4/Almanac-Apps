//! Go on the screen. The pen shows a stone with lines to the edges while it is down, and lifting
//! it plays, so a point on 19 lines can be hit. After two passes the dead stones are marked,
//! first by the device, then by tapping.

use crate::draw::{disc, on};
use crate::{Act, Color, Level, Pen, Rect, Table, Think};
use alloc::format;
use alloc::string::{String, ToString};
use tabletop::go::{stars, Game, Thinker, PASS};
use alloc::vec;
use alloc::vec::Vec;
use pda::spots::Spot;
use tabletop::Rng;

pub struct Go {
    g: Game,
    ghost: Option<u16>,
    thinker: Option<Thinker>,
}

pub fn fresh(lines: usize, handicap: usize) -> Go {
    Go { g: Game::new(lines, handicap), ghost: None, thinker: None }
}

pub fn from_text(t: &str) -> Option<Go> {
    Game::from_text(t).map(|g| Go { g, ghost: None, thinker: None })
}

impl Go {
    /// The first lines' place and the cells' size.
    fn lie(&self, r: Rect) -> (i32, i32, i32) {
        let n = self.g.board.n as i32;
        let side = r.w.min(r.h);
        let c = side / n;
        (r.x + (side - c * n) / 2 + c / 2, r.y + (r.h - c * n) / 2 + c / 2, c)
    }

    fn after_pass(&mut self, rng: &mut Rng) {
        if self.g.passed() && !self.g.over() {
            self.g.guess_dead(rng);
        }
    }

    /// "White by 3.5".
    fn margin(&self) -> String {
        let m = self.g.margin2();
        format!("{} by {}{}", if m > 0 { "Black" } else { "White" }, m.abs() / 2, if m % 2 != 0 { ".5" } else { "" })
    }
}

impl Table for Go {
    fn text(&self) -> String {
        self.g.to_text()
    }

    fn turn(&self) -> usize {
        self.g.board.turn
    }

    fn counts(&self) -> Option<[u32; 2]> {
        Some(self.g.board.taken)
    }

    fn counting(&self) -> &'static str {
        "taken"
    }

    fn result(&self) -> Option<(Option<usize>, String)> {
        if let Some(r) = self.g.resigned {
            return Some((Some(1 - r), format!("{} gives up", self.names()[r])));
        }
        self.g.settled.then(|| (Some((self.g.margin2() < 0) as usize), format!("By {}", self.margin().split("by ").nth(1).unwrap_or(""))))
    }

    fn note(&self) -> Option<&'static str> {
        (!self.g.passed() && self.g.last() == Some(PASS)).then_some("(the other passed)")
    }

    /// The stones are looked over by people only.
    fn pause(&self) -> Option<String> {
        (self.g.passed() && !self.g.over()).then(|| self.margin())
    }

    fn names(&self) -> [&'static str; 2] {
        ["Black", "White"]
    }

    fn extra(&self) -> Option<&'static str> {
        Some(if self.g.passed() { "Done" } else { "Pass" })
    }

    fn press_extra(&mut self, rng: &mut Rng) -> Act {
        if self.g.passed() {
            self.g.settled = true;
            return Act::Moved;
        }
        self.g.play(PASS);
        self.after_pass(rng);
        Act::Moved
    }

    fn draw(&self, r: Rect, _show: bool) {
        let b = &self.g.board;
        let n = b.n as i32;
        let (x0, y0, c) = self.lie(r);
        let end = c * (n - 1);
        pda::fill_rect(x0 - c / 2, y0 - c / 2, c * n, c * n, if pda::color_mode() { Color::YELLOW } else { Color::WHITE });
        for k in 0..n {
            pda::line(x0 + k * c, y0, x0 + k * c, y0 + end, Color::BLACK);
            pda::line(x0, y0 + k * c, x0 + end, y0 + k * c, Color::BLACK);
        }
        let xy = |p: u16| {
            let (row, col) = b.row_col(p);
            (x0 + col as i32 * c, y0 + row as i32 * c)
        };
        for p in stars(b, if n == 9 { 5 } else { 9 }) {
            let (x, y) = xy(p);
            pda::fill_rect(x - 1, y - 1, 3, 3, Color::BLACK);
        }
        if let Some((x, y)) = self.ghost.map(xy) {
            for k in [-1, 0, 1] {
                pda::line(x + k, y0, x + k, y0 + end, Color::BLACK);
                pda::line(x0, y + k, x0 + end, y + k, Color::BLACK);
            }
        }
        let rad = (c - 1) / 2;
        let over = self.g.passed() || self.g.settled;
        for row in 0..b.n {
            for col in 0..b.n {
                let p = b.point(row, col);
                let Some(who) = b.stone(p) else { continue };
                let (x, y) = xy(p);
                if over && self.g.dead.contains(&p) {
                    // dead: only a ring, the winner's mark in it below
                    pda::fill_circle(x, y, rad, Color::BLACK);
                    pda::fill_circle(x, y, rad - 1, Color::WHITE);
                } else {
                    disc(x, y, rad, who);
                }
                if self.g.last() == Some(p) && !over {
                    pda::fill_rect(x - 1, y - 1, 3, 3, on(who));
                }
            }
        }
        if over {
            for (p, whose) in b.territory(&self.g.dead) {
                if b.stone(p).is_none() || self.g.dead.contains(&p) {
                    if let Some(who) = whose {
                        let (x, y) = xy(p);
                        let s = (c / 5).max(1);
                        pda::fill_rect(x - s - 1, y - s - 1, 2 * s + 3, 2 * s + 3, Color::WHITE);
                        pda::rect(x - s, y - s, 2 * s + 1, 2 * s + 1, Color::BLACK);
                        if who == 0 {
                            pda::fill_rect(x - s, y - s, 2 * s + 1, 2 * s + 1, Color::BLACK);
                        }
                    }
                }
            }
        }
        if let Some(p) = self.ghost {
            let (x, y) = xy(p);
            disc(x, y, rad, b.turn);
        }
    }

    fn spots(&self, r: Rect) -> Vec<Spot> {
        let n = self.g.board.n;
        let (x, y, c) = self.lie(r);
        vec![Spot::new(x - c / 2, y - c / 2, c * n as i32, c * n as i32).grid(n, n)]
    }

    fn pen(&mut self, pen: Pen, r: Rect, x: i32, y: i32) -> Act {
        let n = self.g.board.n as i32;
        let (x0, y0, c) = self.lie(r);
        let (col, row) = ((x - x0 + c / 2).div_euclid(c), (y - y0 + c / 2).div_euclid(c));
        let p = ((0..n).contains(&col) && (0..n).contains(&row)).then(|| self.g.board.point(row as usize, col as usize));
        if self.g.passed() {
            if let (Pen::Down, Some(p)) = (pen, p.filter(|p| self.g.board.stone(*p).is_some())) {
                self.g.toggle_dead(p);
                return Act::Went;
            }
            return Act::None;
        }
        if pen == Pen::Down && p.is_none() {
            return Act::None;
        }
        if pen != Pen::Up {
            if pen == Pen::Move && self.ghost.is_none() && p.is_none() {
                return Act::None;
            }
            let free = p.filter(|p| self.g.board.stone(*p).is_none());
            if free == self.ghost {
                return Act::None;
            }
            self.ghost = free;
            return Act::Draw;
        }
        if self.ghost.take().is_none() {
            return Act::None;
        }
        // sliding off the board takes it back
        let Some(p) = p.filter(|p| self.g.board.stone(*p).is_none()) else { return Act::Draw };
        if self.g.play(p) {
            return Act::Moved;
        }
        Act::Say(if self.g.board.legal(p) { "That would repeat a position" } else { "That stone would have no room" })
    }

    fn think(&mut self, level: Level, rng: &mut Rng) -> Think {
        let mut t = self.thinker.take().unwrap_or_else(|| Thinker::new(&self.g, level, Rng::new(rng.next())));
        if !t.slice((800 / (self.g.board.n * self.g.board.n)).max(1) as u32) {
            let percent = t.percent();
            self.thinker = Some(t);
            return Think::More { ms: 1, draw: false, percent: Some(percent) };
        }
        match t.answer(&self.g) {
            Some(p) => {
                self.g.play(p);
                drop(t);
                self.after_pass(rng);
            }
            None => self.g.resigned = Some(self.g.board.turn),
        }
        Think::Done
    }

    fn about(&self) -> String {
        format!("{} lines, {}", self.g.board.n, if self.g.handicap > 0 { format!("{} handicap stones", self.g.handicap) } else { "White gets 7.5".to_string() })
    }
}
