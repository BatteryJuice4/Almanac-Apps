//! The rules of four traditional board games and players for them, for the Almanac's Board Games,
//! without device calls, so it is all tested on the PC (`cargo test --release` here; tests/run.sh
//! runs it).
//!
//! - `reversi`: bitboards and alpha-beta, the last squares played out to the end.
//! - `checkers`: the 8 x 8 game with forced jumps; alpha-beta that never stops in mid-exchange.
//! - `go`: 9, 13 or 19 lines, area scoring; Monte Carlo tree search a slice at a time.
//! - `backgammon`: every legal play of a roll, judged by a hand-made evaluation.
//!
//! Everything here is worked out from the rules. Players are 0 and 1; 0 sits at the bottom. Every
//! game is kept as a line of text (`to_text`, `from_text`).
#![no_std]

extern crate alloc;

pub mod backgammon;
pub mod checkers;
pub mod go;
pub mod reversi;

#[cfg(test)]
mod tests;

/// Random numbers (xorshift); the same seed always gives the same ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rng(pub u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        let mut r = Rng(seed.wrapping_mul(2_654_435_769) ^ 0x5bd1_e995);
        if r.0 == 0 {
            r.0 = 1;
        }
        r.next();
        r.next();
        r
    }

    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// 0 to n - 1.
    pub fn below(&mut self, n: u32) -> u32 {
        ((self.next() as u64 * n as u64) >> 32) as u32
    }
}
