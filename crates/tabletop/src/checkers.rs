//! Checkers (English draughts): 8 x 8, men jump forwards, kings both ways one square at a time, a
//! jump must be taken and gone on with, a man reaching the far row is crowned and stops. Player 0
//! (dark) begins and moves up. A square is 0 to 63, row by row from the top left; the dark ones
//! (row + column odd) are played on.

use crate::Rng;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const MAN: u8 = 1;
pub const KING: u8 = 2;

/// Plies without a jump or a man's move before the game is a draw.
const QUIET: u8 = 80;

/// A piece: 0 for none, else its kind (bits 0-1) and its player (bit 2).
pub fn piece(player: usize, kind: u8) -> u8 {
    kind | (player as u8) << 2
}
pub fn kind(p: u8) -> u8 {
    p & 3
}
pub fn player(p: u8) -> usize {
    (p >> 2) as usize
}

/// A whole turn: the squares it touches, from the start, and the pieces it takes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Move {
    pub path: Vec<u8>,
    pub taken: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Board {
    pub at: [u8; 64],
    pub turn: usize,
    pub quiet: u8,
    /// The last turn's squares.
    pub last: Vec<u8>,
    /// Positions since the last jump or man's move, for the draw by coming back a third time.
    seen: Vec<u32>,
}

fn step(sq: u8, dr: i32, dc: i32) -> Option<u8> {
    let (r, c) = (sq as i32 / 8 + dr, sq as i32 % 8 + dc);
    ((0..8).contains(&r) && (0..8).contains(&c)).then_some((r * 8 + c) as u8)
}

/// The directions a piece goes: its two forwards ones, and for a king the two others.
fn ways(p: u8) -> &'static [(i32, i32)] {
    const W: [(i32, i32); 6] = [(-1, -1), (-1, 1), (1, -1), (1, 1), (-1, -1), (-1, 1)];
    match (kind(p), player(p)) {
        (KING, _) => &W[..4],
        (_, 0) => &W[..2],
        _ => &W[2..4],
    }
}

fn crowns(p: u8, sq: u8) -> bool {
    kind(p) == MAN && sq / 8 == if player(p) == 0 { 0 } else { 7 }
}

impl Default for Board {
    fn default() -> Board {
        let mut at = [0; 64];
        for (sq, p) in at.iter_mut().enumerate() {
            if (sq / 8 + sq % 8) % 2 == 1 {
                *p = match sq / 8 {
                    0..=2 => piece(1, MAN),
                    5..=7 => piece(0, MAN),
                    _ => 0,
                };
            }
        }
        Board { at, turn: 0, quiet: 0, last: Vec::new(), seen: Vec::new() }
    }
}

fn jumps(at: &mut [u8; 64], p: u8, path: &mut Vec<u8>, taken: u64, out: &mut Vec<Move>) {
    let from = *path.last().unwrap_or(&0);
    let mut went = false;
    for &(dr, dc) in ways(p) {
        let (Some(over), Some(to)) = (step(from, dr, dc), step(from, 2 * dr, 2 * dc)) else { continue };
        let o = at[over as usize];
        if o == 0 || player(o) == player(p) || taken >> over & 1 == 1 || at[to as usize] != 0 {
            continue;
        }
        went = true;
        path.push(to);
        if crowns(p, to) {
            out.push(Move { path: path.clone(), taken: taken | 1 << over });
        } else {
            jumps(at, p, path, taken | 1 << over, out);
        }
        path.pop();
    }
    if !went && path.len() > 1 {
        out.push(Move { path: path.clone(), taken });
    }
}

impl Board {
    /// Every turn the player to move can take.
    pub fn moves(&self) -> Vec<Move> {
        let mut out = Vec::new();
        let mut at = self.at;
        for sq in 0..64u8 {
            let p = self.at[sq as usize];
            if p != 0 && player(p) == self.turn {
                at[sq as usize] = 0; // it may come back over its own square
                let mut path = Vec::with_capacity(4);
                path.push(sq);
                jumps(&mut at, p, &mut path, 0, &mut out);
                at[sq as usize] = p;
            }
        }
        if !out.is_empty() {
            return out;
        }
        for sq in 0..64u8 {
            let p = self.at[sq as usize];
            if p != 0 && player(p) == self.turn {
                for &(dr, dc) in ways(p) {
                    if let Some(to) = step(sq, dr, dc).filter(|t| self.at[*t as usize] == 0) {
                        out.push(Move { path: [sq, to].to_vec(), taken: 0 });
                    }
                }
            }
        }
        out
    }

    fn apply(&mut self, m: &Move) {
        let (Some(&from), Some(&to)) = (m.path.first(), m.path.last()) else { return };
        let p = core::mem::take(&mut self.at[from as usize]);
        let mut t = m.taken;
        while t != 0 {
            self.at[t.trailing_zeros() as usize] = 0;
            t &= t - 1;
        }
        self.at[to as usize] = if crowns(p, to) { piece(player(p), KING) } else { p };
        self.quiet = if m.taken != 0 || kind(p) == MAN { 0 } else { self.quiet + 1 };
        self.turn = 1 - self.turn;
    }

    fn key(&self) -> u32 {
        self.at.iter().fold(self.turn as u32 + 7, |h, p| (h ^ *p as u32).wrapping_mul(16_777_619))
    }

    pub fn play(&mut self, m: &Move) {
        if self.seen.is_empty() {
            self.seen.push(self.key());
        }
        self.apply(m);
        self.last = m.path.clone();
        if self.quiet == 0 {
            self.seen.clear();
        }
        self.seen.push(self.key());
    }

    pub fn drawn(&self) -> bool {
        self.quiet >= QUIET || self.seen.last().is_some_and(|k| self.seen.iter().filter(|s| *s == k).count() >= 3)
    }

    /// The winner (`Some(None)`: a draw), or None while it goes on. Who cannot move has lost.
    pub fn result(&self) -> Option<Option<usize>> {
        if self.moves().is_empty() {
            Some(Some(1 - self.turn))
        } else if self.drawn() {
            Some(None)
        } else {
            None
        }
    }

    pub fn count(&self, who: usize) -> usize {
        self.at.iter().filter(|p| **p != 0 && player(**p) == who).count()
    }

    /// The dark squares (`.`, `b` `B` for player 0's men and kings, `w` `W` for 1's), the turn, the
    /// quiet plies, the last turn's squares and the positions seen.
    pub fn to_text(&self) -> String {
        let mut s: String = (0..64)
            .filter(|s| (s / 8 + s % 8) % 2 == 1)
            .map(|s| match self.at[s] {
                0 => '.',
                p => ['b', 'B', 'w', 'W'][player(p) * 2 + kind(p) as usize - 1],
            })
            .collect();
        let list = |v: &mut dyn Iterator<Item = u32>| {
            let t: Vec<String> = v.map(|x| x.to_string()).collect();
            if t.is_empty() { "-".to_string() } else { t.join(",") }
        };
        for f in [self.turn.to_string(), self.quiet.to_string(), list(&mut self.last.iter().map(|x| *x as u32)), list(&mut self.seen.iter().copied())] {
            s.push(' ');
            s.push_str(&f);
        }
        s
    }

    pub fn from_text(t: &str) -> Option<Board> {
        let v: Vec<&str> = t.split_whitespace().collect();
        let [squares, turn, quiet, last, seen] = v[..] else { return None };
        if squares.len() != 32 {
            return None;
        }
        let mut b = Board { at: [0; 64], turn: turn.parse().ok().filter(|t| *t < 2)?, quiet: quiet.parse().ok()?, last: Vec::new(), seen: Vec::new() };
        for (k, c) in squares.bytes().enumerate() {
            let sq = k * 2 + if k / 4 % 2 == 0 { 1 } else { 0 };
            b.at[sq] = match c {
                b'.' => 0,
                b'b' => piece(0, MAN),
                b'B' => piece(0, KING),
                b'w' => piece(1, MAN),
                b'W' => piece(1, KING),
                _ => return None,
            };
        }
        let list = |t: &str| if t == "-" { Some(Vec::new()) } else { t.split(',').map(|x| x.parse::<u32>().ok()).collect::<Option<Vec<u32>>>() };
        b.last = list(last)?.into_iter().map(|x| u8::try_from(x).ok().filter(|x| *x < 64)).collect::<Option<_>>()?;
        b.seen = list(seen)?;
        Some(b)
    }
}

/// How good the position is for the player to move.
fn judge(b: &Board) -> i32 {
    let mut s = [0i32; 2];
    let mut n = [0i32; 2];
    for sq in 0..64usize {
        let p = b.at[sq];
        if p == 0 {
            continue;
        }
        let who = player(p);
        let (r, c) = (sq as i32 / 8, sq as i32 % 8);
        let ahead = if who == 0 { 7 - r } else { r };
        let middle = if (2..=5).contains(&c) && (2..=5).contains(&r) { 5 } else { 0 };
        n[who] += 1;
        s[who] += if kind(p) == KING {
            155 + middle * 2 - if (1..=6).contains(&c) && (1..=6).contains(&r) { 0 } else { 6 }
        } else {
            // the back row keeps kings out
            100 + ahead * 3 + middle + if ahead == 0 { 12 } else { 0 }
        };
    }
    let me = b.turn;
    let d = s[me] - s[1 - me];
    // ahead in pieces: exchanges help
    d + (n[me] - n[1 - me]) * (24 - n[0] - n[1]) * 3
}

struct Search {
    nodes: u32,
    budget: u32,
}

impl Search {
    fn best(&mut self, b: &Board, depth: i32, ply: i32, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        let mut moves = b.moves();
        if moves.is_empty() {
            return ply - 10_000;
        }
        if b.quiet >= QUIET {
            return 0;
        }
        let quiet = moves[0].taken == 0;
        if (quiet && (depth <= 0 || self.nodes > self.budget)) || ply > 40 {
            return judge(b);
        }
        if !quiet {
            moves.sort_by_key(|m| core::cmp::Reverse(m.taken.count_ones()));
        }
        // a forced move costs nothing to look past
        let next = if moves.len() == 1 && ply < 20 { depth } else { depth - 1 };
        let mut top = i32::MIN + 1;
        for m in &moves {
            let mut n = Board { at: b.at, turn: b.turn, quiet: b.quiet, last: Vec::new(), seen: Vec::new() };
            n.apply(m);
            let v = -self.best(&n, next, ply + 1, -beta, -alpha);
            top = top.max(v);
            alpha = alpha.max(v);
            if alpha >= beta {
                break;
            }
        }
        top
    }
}

/// Per level: moves looked ahead, positions looked at, chance added.
const LEVELS: [(i32, u32, u32); 3] = [(1, 400, 40), (4, 5_000, 8), (7, 15_000, 2)];

pub fn best_move(b: &Board, level: usize, rng: &mut Rng) -> Option<Move> {
    let (depth, budget, noise) = LEVELS[level.min(2)];
    let mut moves = b.moves();
    if moves.len() < 2 {
        return moves.pop();
    }
    let mut s = Search { nodes: 0, budget };
    let mut best = 0;
    // deeper and deeper, the best so far first, while the budget lasts
    for d in 1..=depth {
        let mut top = i32::MIN + 1;
        let mut pick = best;
        let order: Vec<usize> = core::iter::once(best).chain((0..moves.len()).filter(|k| *k != best)).collect();
        for k in order {
            let mut n = b.clone();
            n.play(&moves[k]);
            let chance = rng.below(noise * 2 + 1) as i32;
            let v = if n.drawn() { 0 } else { -s.best(&n, d - 1, 1, i32::MIN + 1, (-top).saturating_add(noise as i32 * 2)) + chance };
            if v > top {
                top = v;
                pick = k;
            }
            if s.nodes > budget {
                return Some(moves.swap_remove(if top > i32::MIN + 1 && d == 1 { pick } else { best }));
            }
        }
        best = pick;
    }
    Some(moves.swap_remove(best))
}
