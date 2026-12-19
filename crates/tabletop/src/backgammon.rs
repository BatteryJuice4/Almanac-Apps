//! Backgammon. Places are counted the mover's way: 1 to 24 from their side of the board (1 to 6
//! is home), 25 is the bar and 0 is off. Player 0's place `p` is point `p`; player 1 sees the same
//! point as `25 - p`. Both dice must be played if they can, else the higher one.

use crate::Rng;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const BAR: u8 = 25;
pub const OFF: u8 = 0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub struct Step {
    pub from: u8,
    pub to: u8,
    pub die: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Men {
    /// Each player's men by place, as they see them; [25] on the bar, [0] off.
    pub at: [[u8; 26]; 2],
}

impl Men {
    /// `who`'s men on their place `p`, and the other's on the same point.
    pub fn there(&self, who: usize, p: u8) -> (u8, u8) {
        (self.at[who][p as usize], self.at[1 - who][25 - p as usize])
    }

    pub fn pips(&self, who: usize) -> u32 {
        self.at[who].iter().enumerate().map(|(p, n)| p as u32 * *n as u32).sum()
    }

    /// Where `die` takes `who`'s man on `from`, if it may go.
    fn goes(&self, who: usize, from: u8, die: u8) -> Option<u8> {
        let a = &self.at[who];
        if a[from as usize] == 0 || (a[BAR as usize] > 0 && from != BAR) {
            return None;
        }
        if from > die {
            let to = from - die;
            return (self.at[1 - who][25 - to as usize] < 2).then_some(to);
        }
        // off: everyone must be home, and a die too high only takes the farthest man
        let farthest = (1..=25).rev().find(|p| a[*p as usize] > 0).unwrap_or(0) as u8;
        (farthest <= 6 && (from == die || from == farthest)).then_some(OFF)
    }

    /// Moves a man; whether it hit one.
    fn go(&mut self, who: usize, s: Step) -> bool {
        self.at[who][s.from as usize] -= 1;
        self.at[who][s.to as usize] += 1;
        if s.to == OFF {
            return false;
        }
        let o = &mut self.at[1 - who];
        let hit = core::mem::take(&mut o[25 - s.to as usize]);
        o[BAR as usize] += hit;
        hit > 0
    }

    fn steps(&self, who: usize, dice: &[u8]) -> Vec<Step> {
        let mut v = Vec::new();
        for (k, &die) in dice.iter().enumerate() {
            if dice[..k].contains(&die) {
                continue;
            }
            for from in (1..=25u8).rev() {
                if let Some(to) = self.goes(who, from, die) {
                    v.push(Step { from, to, die });
                }
            }
        }
        v
    }

    /// How many of `dice` can be played at most.
    fn most(&self, who: usize, dice: &[u8]) -> usize {
        let mut top = 0;
        for s in self.steps(who, dice) {
            let mut n = *self;
            n.go(who, s);
            top = top.max(1 + n.most(who, &without(dice, s.die)));
            if top == dice.len() {
                break;
            }
        }
        top
    }
}

fn without(dice: &[u8], die: u8) -> Vec<u8> {
    let mut v = dice.to_vec();
    if let Some(k) = v.iter().position(|d| *d == die) {
        v.remove(k);
    }
    v
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Game {
    pub men: Men,
    pub turn: usize,
    /// The roll, and what is left of it to play; both empty before rolling.
    pub roll: Option<(u8, u8)>,
    pub dice: Vec<u8>,
    pub rng: Rng,
    /// Games won.
    pub score: [u32; 2],
}

impl Game {
    /// Both throw one die for who begins and plays the two of them.
    pub fn new(seed: u32, score: [u32; 2]) -> Game {
        let mut a = [0; 26];
        for (p, n) in [(24, 2), (13, 5), (8, 3), (6, 5)] {
            a[p] = n;
        }
        let mut g = Game { men: Men { at: [a; 2] }, turn: 0, roll: None, dice: Vec::new(), rng: Rng::new(seed), score };
        loop {
            let (a, b) = (g.die(), g.die());
            if a != b {
                g.turn = (b > a) as usize;
                g.set_roll(a, b);
                return g;
            }
        }
    }

    fn die(&mut self) -> u8 {
        self.rng.below(6) as u8 + 1
    }

    fn set_roll(&mut self, a: u8, b: u8) {
        self.roll = Some((a, b));
        self.dice = if a == b { [a; 4].to_vec() } else { [a.max(b), a.min(b)].to_vec() };
    }

    pub fn throw(&mut self) {
        let (a, b) = (self.die(), self.die());
        self.set_roll(a, b);
    }

    /// The steps the rules allow now; none when the turn is done (or nothing can move).
    pub fn steps(&self) -> Vec<Step> {
        let all = self.men.steps(self.turn, &self.dice);
        let most = self.men.most(self.turn, &self.dice);
        let mut v: Vec<Step> = all
            .into_iter()
            .filter(|s| {
                let mut n = self.men;
                n.go(self.turn, *s);
                1 + n.most(self.turn, &without(&self.dice, s.die)) == most
            })
            .collect();
        if most == 1 && self.dice.len() == 2 {
            // only one can be played: the higher if it can be
            let high = v.iter().map(|s| s.die).max().unwrap_or(0);
            v.retain(|s| s.die == high);
        }
        v
    }

    pub fn step(&mut self, s: Step) -> bool {
        let hit = self.men.go(self.turn, s);
        self.dice = without(&self.dice, s.die);
        hit
    }

    pub fn end_turn(&mut self) {
        self.turn = 1 - self.turn;
        self.roll = None;
        self.dice.clear();
    }

    /// The winner, and what it is worth: 2 if the other has none off, 3 if one of them is still
    /// on the bar or in the winner's home.
    pub fn winner(&self) -> Option<(usize, u32)> {
        let w = (0..2).find(|p| self.men.at[*p][0] == 15)?;
        let o = &self.men.at[1 - w];
        Some((w, if o[0] > 0 { 1 } else if o[19..=25].iter().any(|n| *n > 0) { 3 } else { 2 }))
    }

    /// Both players' 26 places, the turn, the roll, what is left of it, the dice's state, the score.
    pub fn to_text(&self) -> String {
        let side = |a: &[u8; 26]| a.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let (a, b) = self.roll.unwrap_or((0, 0));
        let left: String = if self.dice.is_empty() { "-".to_string() } else { self.dice.iter().map(|d| (b'0' + d) as char).collect() };
        alloc::format!("{} {} {} {}{} {} {} {} {}", side(&self.men.at[0]), side(&self.men.at[1]), self.turn, a, b, left, self.rng.0, self.score[0], self.score[1])
    }

    pub fn from_text(t: &str) -> Option<Game> {
        let v: Vec<&str> = t.split_whitespace().collect();
        let [a, b, turn, roll, left, rng, s0, s1] = v[..] else { return None };
        let side = |t: &str| -> Option<[u8; 26]> {
            let v: Vec<u8> = t.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
            let a: [u8; 26] = v.try_into().ok()?;
            (a.iter().map(|n| *n as u32).sum::<u32>() == 15).then_some(a)
        };
        let men = Men { at: [side(a)?, side(b)?] };
        if (1..=24).any(|p| men.there(0, p).0 > 0 && men.there(0, p).1 > 0) {
            return None;
        }
        let digit = |c: u8| (b'1'..=b'6').contains(&c).then(|| c - b'0');
        let roll = match roll.as_bytes() {
            b"00" => None,
            [a, b] => Some((digit(*a)?, digit(*b)?)),
            _ => return None,
        };
        let dice = if left == "-" { Vec::new() } else { left.bytes().map(digit).collect::<Option<Vec<u8>>>()? };
        let rng = Rng(rng.parse().ok().filter(|r| *r != 0)?);
        (dice.len() <= 4).then_some(Game { men, turn: turn.parse().ok().filter(|t| *t < 2)?, roll, dice, rng, score: [s0.parse().ok()?, s1.parse().ok()?] })
    }
}

/// The chance in 36 of a man `d` places away hitting, the points between left out of account.
const SHOTS: [i32; 25] = [0, 11, 12, 14, 15, 15, 17, 6, 6, 5, 3, 2, 3, 0, 0, 1, 1, 0, 1, 0, 1, 0, 0, 0, 1];

/// How good the men stand for `who`, who has just moved (the other rolls next).
fn judge(m: &Men, who: usize) -> i32 {
    let (me, other) = (&m.at[who], &m.at[1 - who]);
    if me[0] == 15 {
        return 100_000;
    }
    let pips = |a: &[u8; 26]| a.iter().enumerate().map(|(p, n)| p as i32 * *n as i32).sum::<i32>();
    let far = |a: &[u8; 26]| (1..=25).rev().find(|p| a[*p] > 0).unwrap_or(0) as i32;
    let mut s = (pips(other) - pips(me)) * 4 + (me[0] as i32 - other[0] as i32) * 12;
    if far(me) + far(other) < 25 {
        // past each other: a race; gaps and heaps on the low points waste pips
        let waste = |a: &[u8; 26]| a[1] as i32 * 6 + a[2] as i32 * 3 + (1..=6).filter(|p| a[*p] == 0).count() as i32 * 2;
        return s - waste(me) + waste(other);
    }
    for (a, b, sign) in [(me, other, 1), (other, me, -1)] {
        let mut t = 0;
        // points held: those in front of the other's back men are worth most
        const HELD: [i32; 25] = [0, 4, 8, 16, 26, 34, 30, 28, 18, 10, 8, 8, 6, 5, 4, 5, 6, 8, 18, 14, 20, 18, 10, 6, 4];
        let mut run = 0;
        for p in 1..=24 {
            if a[p] >= 2 {
                t += HELD[p] - (a[p] as i32 - 3).max(0) * 5;
                run += 1;
                if run >= 3 {
                    t += 10 * (run - 2);
                }
            } else {
                run = 0;
            }
        }
        // men on the bar against a closed home
        let home = (1..=6).filter(|p| a[*p] >= 2).count() as i32;
        t += b[BAR as usize] as i32 * (18 + home * home * 4);
        t -= (a[24] as i32 + a[23] as i32) * home_of(b) * 2;
        // men alone: what they would lose, by the chance of a hit
        for p in 1..=24usize {
            if a[p] != 1 {
                continue;
            }
            let mut shots = 0;
            for q in (25 - p + 1)..=25 {
                if b[q] > 0 {
                    shots += SHOTS[(q - (25 - p)).min(24)];
                }
            }
            let loss = (25 - p as i32) * 4 + 12 + home_of(b) * 9;
            // the other rolls now; its own men alone are hit only a turn later
            t -= loss * shots.min(30) / if sign > 0 { 36 } else { 80 };
        }
        s += sign * t;
    }
    s
}

fn home_of(a: &[u8; 26]) -> i32 {
    (1..=6).filter(|p| a[*p] >= 2).count() as i32
}

/// Every different place the men can stand after the turn, each with its steps.
pub fn plays(g: &Game) -> Vec<(Vec<Step>, Men)> {
    let mut out: Vec<(Vec<Step>, Men)> = Vec::new();
    fn on(g: &Game, path: &mut Vec<Step>, out: &mut Vec<(Vec<Step>, Men)>) {
        let steps = g.steps();
        if steps.is_empty() {
            if !path.is_empty() && !out.iter().any(|o| o.1 == g.men) {
                out.push((path.clone(), g.men));
            }
            return;
        }
        for s in steps {
            // doubles: the men may go in any order, so only from high to low
            if g.roll.is_some_and(|r| r.0 == r.1) && path.last().is_some_and(|l| s.from > l.from) {
                continue;
            }
            let mut n = g.clone();
            n.step(s);
            path.push(s);
            on(&n, path, out);
            path.pop();
        }
    }
    on(g, &mut Vec::new(), &mut out);
    out
}

/// The device's whole turn: Easy often errs, Medium now and then, Hard never by its own lights and looks at
/// every roll the other could answer with.
pub fn best_play(g: &Game, level: usize, rng: &mut Rng) -> Vec<Step> {
    let mut all = plays(g);
    let noise = [120, 35, 0][level.min(2)];
    let mut v: Vec<(i32, usize)> = all.iter().enumerate().map(|(k, p)| (judge(&p.1, g.turn) + rng.below(noise * 2 + 1) as i32, k)).collect();
    v.sort_by_key(|x| core::cmp::Reverse(x.0));
    if level >= 2 && v.len() > 1 && v[0].0 < 100_000 {
        v.truncate(5);
        let edge = v[0].0 - 120;
        v.retain(|x| x.0 >= edge);
        for x in v.iter_mut() {
            let mut sum = 0;
            for a in 1..=6u8 {
                for b in 1..=a {
                    let mut n = Game { men: all[x.1].1, turn: 1 - g.turn, roll: None, dice: Vec::new(), rng: *rng, score: [0; 2] };
                    n.set_roll(a, b);
                    let reply = plays(&n).iter().map(|p| judge(&p.1, n.turn)).max().unwrap_or_else(|| judge(&n.men, n.turn));
                    sum += reply * if a == b { 1 } else { 2 };
                }
            }
            x.0 = -sum / 36;
        }
        v.sort_by_key(|x| core::cmp::Reverse(x.0));
    }
    v.first().map(|x| core::mem::take(&mut all[x.1].0)).unwrap_or_default()
}
