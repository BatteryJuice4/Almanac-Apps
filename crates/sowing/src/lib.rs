//! The Mancala app's game, without device calls, so it is tested on the PC (`cargo test`
//! here; tests/run.sh runs it). The common six-pit game, traditional and free of anyone's
//! rights: each player has six pits and a store; a turn takes all the seeds from one of
//! the player's pits and sows them one by one anticlockwise, into the player's own store
//! but not the other's. The last seed in the player's store: another turn. The last seed
//! in one of the player's own empty pits, opposite a pit with seeds: both go to the store.
//! When one side has no seeds, each player keeps the seeds on their own side; the bigger
//! store wins.
//!
//! Places: 0..6 the first player's pits (left to right, from their side), 6 their store,
//! 7..13 the second player's pits, 13 their store.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const STORE: [usize; 2] = [6, 13];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    pub seeds: [u8; 14],
    /// Whose turn: 0 or 1.
    pub turn: usize,
}

/// What a turn did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sown {
    /// Where the last seed fell.
    pub last: usize,
    /// The pit taken from the other side, if a capture.
    pub captured: Option<usize>,
    /// The player goes again.
    pub again: bool,
}

/// The first place of a player's pits.
pub fn first_pit(player: usize) -> usize {
    player * 7
}

/// The pit across from a pit.
pub fn opposite(pit: usize) -> usize {
    12 - pit
}

impl Board {
    pub fn new(per_pit: u8) -> Board {
        let mut seeds = [per_pit; 14];
        seeds[6] = 0;
        seeds[13] = 0;
        Board { seeds, turn: 0 }
    }

    /// The pits the player to move may sow (those with seeds).
    pub fn moves(&self) -> Vec<usize> {
        let f = first_pit(self.turn);
        (f..f + 6).filter(|p| self.seeds[*p] > 0).collect()
    }

    pub fn side_empty(&self, player: usize) -> bool {
        let f = first_pit(player);
        self.seeds[f..f + 6].iter().all(|s| *s == 0)
    }

    pub fn over(&self) -> bool {
        self.side_empty(0) || self.side_empty(1)
    }

    /// Sows a pit of the player to move (one of [`moves`](Self::moves)).
    pub fn sow(&mut self, pit: usize) -> Sown {
        let me = self.turn;
        let skip = STORE[1 - me];
        let mut n = self.seeds[pit];
        self.seeds[pit] = 0;
        let mut at = pit;
        while n > 0 {
            at = (at + 1) % 14;
            if at == skip {
                continue;
            }
            self.seeds[at] += 1;
            n -= 1;
        }
        let mut captured = None;
        let mine = (first_pit(me)..first_pit(me) + 6).contains(&at);
        if mine && self.seeds[at] == 1 && self.seeds[opposite(at)] > 0 {
            let o = opposite(at);
            self.seeds[STORE[me]] += self.seeds[o] + 1;
            self.seeds[o] = 0;
            self.seeds[at] = 0;
            captured = Some(o);
        }
        let again = at == STORE[me];
        if self.over() {
            // each keeps the seeds on their own side
            for p in 0..2 {
                let f = first_pit(p);
                let rest: u8 = self.seeds[f..f + 6].iter().sum();
                self.seeds[STORE[p]] += rest;
                for s in &mut self.seeds[f..f + 6] {
                    *s = 0;
                }
            }
        } else if !again {
            self.turn = 1 - me;
        }
        Sown { last: at, captured, again: again && !self.over() }
    }

    /// The winner when over: Some(0), Some(1), or None for a draw.
    pub fn winner(&self) -> Option<usize> {
        let (a, b) = (self.seeds[6], self.seeds[13]);
        if a > b {
            Some(0)
        } else if b > a {
            Some(1)
        } else {
            None
        }
    }

    /// The board as text for the saved game: the turn, then the 14 places.
    pub fn to_text(&self) -> String {
        let mut s = format!("{}", self.turn);
        for v in self.seeds {
            s += &format!(" {}", v);
        }
        s
    }

    pub fn from_text(t: &str) -> Option<Board> {
        let v: Vec<u8> = t.split_whitespace().map(|w| w.parse().ok()).collect::<Option<_>>()?;
        if v.len() != 15 || v[0] > 1 {
            return None;
        }
        let mut seeds = [0u8; 14];
        seeds.copy_from_slice(&v[1..]);
        Some(Board { seeds, turn: v[0] as usize })
    }
}

fn search(b: &Board, depth: u32, mut alpha: i32, beta: i32, nodes: &mut u32) -> i32 {
    *nodes += 1;
    let me = b.turn;
    if b.over() || depth == 0 {
        // the stores' difference, for the player to move
        let d = b.seeds[STORE[me]] as i32 - b.seeds[STORE[1 - me]] as i32;
        return if b.over() { d * 100 } else { d };
    }
    let mut best = i32::MIN + 1;
    for p in b.moves() {
        let mut n = *b;
        n.sow(p);
        // still the same player's turn (another turn, or the game over): the score keeps
        // its sign
        let v = if n.turn == me { search(&n, depth, alpha, beta, nodes) } else { -search(&n, depth - 1, -beta, -alpha, nodes) };
        best = best.max(v);
        alpha = alpha.max(v);
        if alpha >= beta || *nodes > 400_000 {
            break;
        }
    }
    best
}

/// The engine's pit for the player to move, looking `depth` turns ahead (extra turns
/// don't count). Ties go to the pit nearest the store.
pub fn best_pit(b: &Board, depth: u32) -> Option<usize> {
    let mut best = None;
    let mut alpha = i32::MIN + 1;
    let mut nodes = 0;
    let mut moves = b.moves();
    moves.reverse(); // nearest the store first
    for p in moves {
        let mut n = *b;
        n.sow(p);
        let v = if n.turn == b.turn { search(&n, depth.max(1), alpha, i32::MAX, &mut nodes) } else { -search(&n, depth.saturating_sub(1), i32::MIN + 1, -alpha, &mut nodes) };
        if best.is_none() || v > alpha {
            alpha = v;
            best = Some(p);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sowing() {
        let mut b = Board::new(4);
        // pit 2's four seeds: 3, 4, 5 and the store: another turn
        let s = b.sow(2);
        assert_eq!(s, Sown { last: 6, captured: None, again: true });
        assert_eq!(b.seeds, [4, 4, 0, 5, 5, 5, 1, 4, 4, 4, 4, 4, 4, 0]);
        assert_eq!(b.turn, 0);
        // pit 5's five: the store, then four on the other side
        let s = b.sow(5);
        assert_eq!((s.last, s.again, b.turn), (10, false, 1));
        // the other player's store is skipped
        let mut b = Board::from_text("0 0 0 0 0 0 13 0 1 1 1 1 1 1 0").unwrap();
        let s = b.sow(5);
        assert_eq!(b.seeds[13], 0);
        // round again: the 13th seed falls in its own emptied pit, across from pit 7
        assert_eq!((s.last, s.captured), (5, Some(7)));
        assert_eq!(b.seeds[6], 1 + 2 + 1);
        // a capture: the last seed in an empty pit of one's own, seeds across
        let mut b = Board::from_text("0 1 0 0 0 0 0 0 0 0 0 0 7 0 0").unwrap();
        b.seeds[3] = 0;
        b.seeds[9] = 5; // across from pit 3
        b.seeds[2] = 1;
        let s = b.sow(2);
        assert_eq!(s.captured, Some(9));
        assert_eq!(b.seeds[6], 6);
        assert_eq!(b.to_text(), Board::from_text(&b.to_text()).unwrap().to_text());
    }

    #[test]
    fn ending() {
        // the first player's last seed: their side is empty, the other keeps theirs
        let mut b = Board::from_text("0 0 0 0 0 0 1 20 1 2 0 0 0 0 10").unwrap();
        let s = b.sow(5);
        assert!(b.over() && !s.again);
        assert_eq!((b.seeds[6], b.seeds[13]), (21, 13));
        assert_eq!(b.winner(), Some(0));
    }

    #[test]
    fn engine() {
        // a free extra turn and a capture beat a plain move
        let b = Board::new(4);
        assert_eq!(best_pit(&b, 1), Some(2)); // lands in the store
        let mut b = Board::new(0);
        b.seeds[0] = 1;
        b.seeds[3] = 1;
        b.seeds[8] = 9; // across from pit 4
        b.seeds[12] = 1;
        assert_eq!(best_pit(&b, 2), Some(3)); // into empty pit 4: takes the 9
        // full games end, at every depth
        for d in [1, 3, 6] {
            let mut b = Board::new(4);
            let mut turns = 0;
            while !b.over() {
                let p = best_pit(&b, d).unwrap();
                b.sow(p);
                turns += 1;
                assert!(turns < 200);
            }
            assert_eq!(b.seeds[6] + b.seeds[13], 48);
        }
    }
}
