//! Backgammon on the screen: player 0's home is at the bottom right, their men move round to it.

use crate::draw::{centered, die, disc, inside, on};
use crate::{Act, Color, Font, Level, Pen, Rect, Table, Think};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tabletop::backgammon::{best_play, Game, Step, BAR, OFF};
use pda::spots::Spot;
use tabletop::Rng;

pub struct Gammon {
    g: Game,
    /// The man chosen, by the mover's place.
    from: Option<u8>,
    /// The device's steps still to show.
    plan: Vec<Step>,
    planned: bool,
    /// The last turn's roll that nothing could be done with.
    stuck: bool,
    /// Where the men last moved stand, as the board's points.
    moved: Vec<u8>,
}

fn with(g: Game) -> Gammon {
    Gammon { g, from: None, plan: Vec::new(), planned: false, stuck: false, moved: Vec::new() }
}

pub fn fresh(seed: u32, score: [u32; 2]) -> Gammon {
    with(Game::new(seed, score))
}

pub fn from_text(t: &str) -> Option<Gammon> {
    Game::from_text(t).map(with)
}

struct Lie {
    r: Rect,
    w: i32,
    bar: i32,
    h: i32,
}

impl Lie {
    fn of(r: Rect) -> Lie {
        let w = ((r.w - 34) / 12).min(24);
        let bar = w + 2;
        let wide = 12 * w + 2 * bar + 2;
        let r = Rect::new(r.x + (r.w - wide) / 2, r.y, wide, r.h);
        Lie { r, w, bar, h: (r.h - 24) / 2 }
    }

    /// The column of a point (1 to 24, player 0's counting), the bar (25 and `BAR` + player) or
    /// the men off: its place, and whether it hangs from the top.
    fn column(&self, point: i32) -> (Rect, bool) {
        let (k, top) = if point <= 12 { (12 - point, false) } else { (point - 13, true) };
        let x = self.r.x + 1 + k * self.w + if k >= 6 { self.bar } else { 0 };
        (Rect::new(x, if top { self.r.y + 1 } else { self.r.y + self.r.h - 1 - self.h }, self.w, self.h), top)
    }

    fn bar_of(&self, who: usize) -> Rect {
        // each player's men wait in the half they come in from
        let y = if who == 0 { self.r.y + 1 } else { self.r.y + self.r.h - 1 - self.h };
        Rect::new(self.r.x + 1 + 6 * self.w, y, self.bar, self.h)
    }

    fn off_of(&self, who: usize) -> Rect {
        let y = if who == 1 { self.r.y + 1 } else { self.r.y + self.r.h - 1 - self.h };
        Rect::new(self.r.x + 1 + 12 * self.w + self.bar, y, self.bar, self.h)
    }
}

/// The board's point for a player's place.
fn point(who: usize, place: u8) -> i32 {
    if who == 0 { place as i32 } else { 25 - place as i32 }
}

impl Gammon {
    /// After a step: the turn ends when nothing more can be played.
    fn close(&mut self) {
        if self.g.winner().is_none() && self.g.roll.is_some() && self.g.steps().is_empty() {
            self.g.end_turn();
            self.planned = false;
        }
    }

    fn go(&mut self, s: Step) {
        if s.to != OFF {
            self.moved.push(point(self.g.turn, s.to) as u8);
        }
        self.g.step(s);
    }

    /// Throws the dice; says if nothing can be played with them.
    fn throw(&mut self) {
        self.g.throw();
        self.moved.clear();
        self.stuck = self.g.steps().is_empty();
    }

    fn men(&self, c: Rect, top: bool, n: u8, who: usize) {
        let d = c.w.min(17) - 1;
        let rad = d / 2 - (d % 2 == 0) as i32;
        let fit = ((c.h - 2) / (d - 1)).min(5);
        for k in 0..(n as i32).min(fit) {
            let y = if top { c.y + 1 + rad + k * d } else { c.y + c.h - 2 - rad - k * d };
            let x = c.x + c.w / 2;
            disc(x, y, rad, who);
            if k == fit - 1 && n as i32 > fit {
                centered(Font::Small, Rect::new(x - rad, y - rad, 2 * rad + 1, 2 * rad + 2), &n.to_string(), on(who));
            }
        }
    }
}

impl Table for Gammon {
    fn text(&self) -> String {
        self.g.to_text()
    }

    fn turn(&self) -> usize {
        self.g.turn
    }

    fn wide(&self) -> bool {
        true
    }

    fn result(&self) -> Option<(Option<usize>, String)> {
        self.g.winner().map(|(w, worth)| {
            let how = ["All men off", "A gammon: the other had none off", "A backgammon: the other was far from home"][worth as usize - 1];
            (Some(w), how.to_string())
        })
    }

    fn next_game(&self) -> Option<String> {
        let (w, worth) = self.g.winner()?;
        let mut s = self.g.score;
        s[w] += worth;
        Some(format!("{} {}", s[0], s[1]))
    }

    fn note(&self) -> Option<&'static str> {
        if self.g.roll.is_none() {
            None
        } else if self.stuck {
            Some("(no move with that)")
        } else if self.from.is_none() && self.g.men.at[self.g.turn][BAR as usize] > 0 {
            Some("(come in first)")
        } else {
            None
        }
    }

    fn extra(&self) -> Option<&'static str> {
        if self.g.winner().is_some() {
            None
        } else if self.g.roll.is_none() {
            Some("Roll")
        } else if self.stuck {
            Some("Go On")
        } else {
            None
        }
    }

    fn press_extra(&mut self, _rng: &mut Rng) -> Act {
        self.from = None;
        if self.stuck {
            self.stuck = false;
            self.g.end_turn();
            return Act::Went;
        }
        if self.g.roll.is_none() {
            self.throw();
        }
        Act::Went
    }

    fn draw(&self, r: Rect, show: bool) {
        let l = Lie::of(r);
        pda::fill_rect(l.r.x, l.r.y, l.r.w, l.r.h, Color::WHITE);
        pda::rect(l.r.x, l.r.y, l.r.w, l.r.h, Color::BLACK);
        let bar = l.bar_of(0);
        pda::rect(bar.x, l.r.y, bar.w, l.r.h, Color::BLACK);
        pda::line(l.off_of(0).x, l.r.y, l.off_of(0).x, l.r.y + l.r.h - 1, Color::BLACK);
        for p in 1..=24 {
            let (c, top) = l.column(p);
            let tall = c.h - 4;
            for k in 0..tall {
                let half = (c.w - 2) * (tall - k) / tall / 2;
                let y = if top { c.y + k } else { c.y + c.h - 1 - k };
                let x = c.x + c.w / 2;
                if p % 2 == 0 && pda::color_mode() {
                    pda::fill_rect(x - half, y, 2 * half + 1, 1, Color::CYAN);
                } else if p % 2 == 0 {
                    // every other point in dots
                    let mut q = x - half + (x - half + y) % 2;
                    while y % 2 == 0 && q <= x + half {
                        pda::pixel(q, y, Color::BLACK);
                        q += 2;
                    }
                }
                pda::pixel(x - half, y, Color::BLACK);
                pda::pixel(x + half, y, Color::BLACK);
            }
        }
        let m = &self.g.men;
        for p in 1..=24u8 {
            let (c, top) = l.column(p as i32);
            let (a, b) = m.there(0, p);
            if a > 0 {
                self.men(c, top, a, 0);
            } else if b > 0 {
                self.men(c, top, b, 1);
            }
            if self.moved.contains(&p) {
                // a short line at the edge under the men just moved
                let y = if top { c.y + c.h } else { c.y - 2 };
                pda::fill_rect(c.x + 3, y, c.w - 5, 2, Color::BLACK);
            }
        }
        for who in 0..2 {
            if m.at[who][BAR as usize] > 0 {
                self.men(l.bar_of(who), who == 0, m.at[who][BAR as usize], who);
            }
            if m.at[who][0] > 0 {
                // the men off lie flat
                let c = l.off_of(who);
                for k in 0..m.at[who][0] as i32 {
                    let y = if who == 1 { c.y + 1 + k * 5 } else { c.y + c.h - 5 - k * 5 };
                    pda::rect(c.x + 3, y, c.w - 5, 4, Color::BLACK);
                    if who == 0 {
                        pda::fill_rect(c.x + 3, y, c.w - 5, 4, Color::BLACK);
                    }
                }
            }
        }
        let mid = l.r.y + l.r.h / 2;
        // the pips to go, each player's on the left, at their own side of the middle
        pda::text(Font::Small, l.r.x + 4, mid - Font::Small.height() + 1, &format!("{} to go", m.pips(1)), Color::BLACK);
        pda::text(Font::Small, l.r.x + 4, mid + 1, &format!("{} to go", m.pips(0)), Color::BLACK);
        if let Some((a, b)) = self.g.roll {
            let s = 19;
            let x = l.r.x + 1 + 6 * l.w + l.bar + 3 * l.w;
            let mut left = self.g.dice.clone();
            let shown: Vec<u8> = if a == b { [a; 4].to_vec() } else { [a, b].to_vec() };
            let wide = shown.len() as i32 * (s + 3) - 3;
            for (k, n) in shown.into_iter().enumerate() {
                let have = left.iter().position(|d| *d == n);
                if let Some(h) = have {
                    left.remove(h);
                }
                die(x - wide / 2 + k as i32 * (s + 3), mid - s / 2, s, n, have.is_none());
            }
        }
        if show {
            let steps = self.g.steps();
            let who = self.g.turn;
            let mark = |r: Rect, top: bool, big: bool| {
                let (x, y) = (r.x + r.w / 2, if top { r.y + r.h - 5 } else { r.y + 4 });
                if big {
                    pda::fill_circle(x, y, 5, Color::WHITE);
                    pda::fill_circle(x, y, 4, Color::BLACK);
                } else {
                    pda::fill_rect(x - 1, y - 1, 3, 3, Color::BLACK);
                }
            };
            let place = |p: u8| match p {
                BAR => (l.bar_of(who), who == 0),
                OFF => (l.off_of(who), who == 1),
                p => l.column(point(who, p)),
            };
            if let Some(f) = self.from {
                let (c, _) = place(f);
                pda::rect(c.x, c.y, c.w, c.h, Color::BLACK);
                for s in steps.iter().filter(|s| s.from == f) {
                    let (c, top) = place(s.to);
                    mark(c, top, true);
                }
            } else {
                for s in &steps {
                    let (c, top) = place(s.from);
                    mark(c, top, false);
                }
            }
        }
    }

    fn spots(&self, r: Rect) -> Vec<Spot> {
        // the points from the top left, so a place keeps its number
        let l = Lie::of(r);
        let who = self.g.turn;
        (13..=24).chain((1..=12).rev()).map(|p| l.column(p).0).chain([l.bar_of(who), l.off_of(who)]).map(|r| Spot::new(r.x, r.y, r.w, r.h)).collect()
    }

    fn pen(&mut self, p: Pen, r: Rect, x: i32, y: i32) -> Act {
        if p != Pen::Down {
            return Act::None;
        }
        if self.g.roll.is_none() {
            if pda::spots::at().is_some() {
                self.throw(); // with keys OK rolls, wherever the frame is
                return Act::Went;
            }
            return Act::Say("Roll the dice first");
        }
        if self.stuck {
            return Act::Say("Nothing can move: Go On");
        }
        let l = Lie::of(r);
        let who = self.g.turn;
        let hit = (1..=24u8)
            .find(|p| inside(l.column(point(who, *p)).0, x, y))
            .or_else(|| inside(l.bar_of(who), x, y).then_some(BAR))
            .or_else(|| (x >= l.off_of(0).x && x < l.off_of(0).x + l.bar).then_some(OFF));
        let Some(p) = hit else { return Act::None };
        let steps = self.g.steps();
        if let Some(f) = self.from {
            // off with the lowest die that does it
            if let Some(s) = steps.iter().filter(|s| s.from == f && s.to == p).min_by_key(|s| s.die) {
                self.go(*s);
                self.from = None;
                self.close();
                return Act::Moved;
            }
            self.from = None;
            if f == p {
                return Act::Draw;
            }
        }
        if steps.iter().any(|s| s.from == p) {
            self.from = Some(p);
            return Act::Draw;
        }
        if p != OFF && self.g.men.at[who][p as usize] > 0 {
            return Act::Say(if self.g.men.at[who][BAR as usize] > 0 { "The man on the bar goes first" } else { "Those can't move now" });
        }
        Act::Draw
    }

    fn think(&mut self, level: Level, rng: &mut Rng) -> Think {
        let more = |ms| Think::More { ms, draw: true, percent: None };
        if self.g.roll.is_none() {
            self.throw();
            return more(700);
        }
        if self.stuck {
            self.stuck = false;
            self.g.end_turn();
            return Think::Done;
        }
        if !self.planned {
            self.plan = best_play(&self.g, level, rng);
            self.plan.reverse();
            self.planned = true;
        }
        if let Some(s) = self.plan.pop() {
            self.go(s);
        }
        if self.g.winner().is_some() {
            return Think::Done;
        }
        if self.plan.is_empty() {
            // the dice stay on show a moment
            if self.g.steps().is_empty() {
                let moved = core::mem::take(&mut self.moved);
                self.close();
                self.moved = moved;
                return Think::Done;
            }
            self.planned = false;
        }
        more(600)
    }

    fn about(&self) -> String {
        format!("{} : {} so far", self.g.score[0], self.g.score[1])
    }
}
