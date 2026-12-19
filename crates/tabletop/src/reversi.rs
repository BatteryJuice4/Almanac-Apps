//! Reversi. A square is 0 to 63, row by row from the top left; player 0 (the dark discs) begins.

use crate::Rng;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Board {
    /// Each player's discs, a bit a square.
    pub discs: [u64; 2],
    pub turn: usize,
    /// The last disc put down.
    pub last: Option<u8>,
}

const NOT_LEFT: u64 = 0xfefe_fefe_fefe_fefe;
const NOT_RIGHT: u64 = 0x7f7f_7f7f_7f7f_7f7f;

fn shift(b: u64, dir: usize) -> u64 {
    match dir {
        0 => b << 1 & NOT_LEFT,
        1 => b >> 1 & NOT_RIGHT,
        2 => b << 8,
        3 => b >> 8,
        4 => b << 9 & NOT_LEFT,
        5 => b >> 9 & NOT_RIGHT,
        6 => b << 7 & NOT_RIGHT,
        _ => b >> 7 & NOT_LEFT,
    }
}

/// The squares where `me` can put a disc.
pub fn moves(me: u64, other: u64) -> u64 {
    let empty = !(me | other);
    let mut all = 0;
    for d in 0..8 {
        let mut run = shift(me, d) & other;
        for _ in 0..5 {
            run |= shift(run, d) & other;
        }
        all |= shift(run, d) & empty;
    }
    all
}

/// The discs turned over by a disc of `me` on `sq`.
pub fn flips(me: u64, other: u64, sq: u8) -> u64 {
    let mut all = 0;
    for d in 0..8 {
        let mut run = 0;
        let mut at = shift(1 << sq, d);
        while at & other != 0 {
            run |= at;
            at = shift(at, d);
        }
        if at & me != 0 {
            all |= run;
        }
    }
    all
}

impl Default for Board {
    fn default() -> Board {
        Board { discs: [1 << 28 | 1 << 35, 1 << 27 | 1 << 36], turn: 0, last: None }
    }
}

impl Board {
    /// Where the player to move can go; 0 only when the game is over.
    pub fn moves(&self) -> u64 {
        moves(self.discs[self.turn], self.discs[1 - self.turn])
    }

    pub fn over(&self) -> bool {
        self.moves() == 0
    }

    pub fn count(&self, player: usize) -> u32 {
        self.discs[player].count_ones()
    }

    /// Plays on `sq`; false if it is not allowed. The turn passes back at once when the other
    /// player cannot move.
    pub fn play(&mut self, sq: u8) -> bool {
        let (me, other) = (self.discs[self.turn], self.discs[1 - self.turn]);
        if sq > 63 || (me | other) >> sq & 1 == 1 {
            return false;
        }
        let f = flips(me, other, sq);
        if f == 0 {
            return false;
        }
        self.discs[self.turn] = me | f | 1 << sq;
        self.discs[1 - self.turn] = other & !f;
        self.last = Some(sq);
        self.turn = 1 - self.turn;
        if self.moves() == 0 {
            self.turn = 1 - self.turn;
        }
        true
    }

    pub fn to_text(&self) -> String {
        format!("{:016x} {:016x} {} {}", self.discs[0], self.discs[1], self.turn, self.last.map_or(64, |l| l))
    }

    pub fn from_text(t: &str) -> Option<Board> {
        let v: Vec<&str> = t.split_whitespace().collect();
        let [a, b, turn, last] = v[..] else { return None };
        let discs = [u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(b, 16).ok()?];
        let turn = turn.parse().ok().filter(|t| *t < 2)?;
        let last = last.parse::<u8>().ok().filter(|l| *l < 64);
        (discs[0] & discs[1] == 0 && discs[0] | discs[1] != 0).then_some(Board { discs, turn, last })
    }
}

const CORNERS: u64 = 0x8100_0000_0000_0081;
const EDGES: u64 = 0x3c00_8181_8181_003c;

/// How good the position is for `me`.
fn judge(me: u64, other: u64) -> i32 {
    let n = |b: u64| b.count_ones() as i32;
    let empty = !(me | other);
    let mut s = 120 * (n(me & CORNERS) - n(other & CORNERS));
    // the squares beside an empty corner give it away
    for (corner, diagonal, beside) in [
        (1u64, 1u64 << 9, 1u64 << 1 | 1 << 8),
        (1 << 7, 1 << 14, 1 << 6 | 1 << 15),
        (1 << 56, 1 << 49, 1 << 57 | 1 << 48),
        (1 << 63, 1 << 54, 1 << 62 | 1 << 55),
    ] {
        if empty & corner != 0 {
            s -= 50 * (n(me & diagonal) - n(other & diagonal)) + 18 * (n(me & beside) - n(other & beside));
        }
    }
    s += 8 * (n(me & EDGES) - n(other & EDGES));
    s += 9 * (n(moves(me, other)) - n(moves(other, me)));
    // discs with nothing beside them cannot be attacked: few open ones are good
    let mut near = 0;
    for d in 0..8 {
        near |= shift(empty, d);
    }
    s - 5 * (n(me & near) - n(other & near))
}

struct Search {
    nodes: u32,
    budget: u32,
}

impl Search {
    fn best(&mut self, me: u64, other: u64, depth: u32, mut alpha: i32, beta: i32, passed: bool) -> i32 {
        self.nodes += 1;
        let mut m = moves(me, other);
        if m == 0 {
            if passed || moves(other, me) == 0 {
                return 10_000 * (me.count_ones() as i32 - other.count_ones() as i32);
            }
            return -self.best(other, me, depth, -beta, -alpha, true);
        }
        if depth == 0 || self.nodes > self.budget {
            return judge(me, other);
        }
        let mut top = i32::MIN + 1;
        for first in [true, false] {
            let mut part = if first { m & CORNERS } else { m };
            m &= !CORNERS;
            while part != 0 {
                let sq = part.trailing_zeros() as u8;
                part &= part - 1;
                let f = flips(me, other, sq);
                let v = -self.best(other & !f, me | f | 1 << sq, depth - 1, -beta, -alpha, false);
                top = top.max(v);
                alpha = alpha.max(v);
                if alpha >= beta {
                    return top;
                }
            }
        }
        top
    }
}

/// Per level: moves looked ahead, empty squares from which it plays to the end, chance added.
const LEVELS: [(u32, u32, u32); 3] = [(1, 0, 90), (3, 6, 12), (6, 10, 0)];

/// The device's move; None when there is none.
pub fn best_move(b: &Board, level: usize, rng: &mut Rng) -> Option<u8> {
    let (depth, ending, noise) = LEVELS[level.min(2)];
    let (me, other) = (b.discs[b.turn], b.discs[1 - b.turn]);
    let empty = (me | other).count_zeros();
    let depth = if empty <= ending { empty } else { depth };
    let mut s = Search { nodes: 0, budget: 60_000 };
    let mut best = None;
    let mut top = i32::MIN + 1;
    let mut m = b.moves();
    while m != 0 {
        let sq = m.trailing_zeros() as u8;
        m &= m - 1;
        let f = flips(me, other, sq);
        // with chance added, every move needs its own full score
        let floor = if noise > 0 { i32::MIN + 1 } else { top };
        let v = -s.best(other & !f, me | f | 1 << sq, depth - 1, i32::MIN + 1, -floor, false) + rng.below(noise * 2 + 1) as i32;
        if best.is_none() || v > top {
            top = v;
            best = Some(sq);
        }
    }
    best
}
