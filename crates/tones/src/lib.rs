//! Beats and pitch, for the Almanac's Metronome and Tuner, without device calls, so they are
//! tested on the PC (`cargo test` here; tests/run.sh runs it).
#![no_std]

extern crate alloc;

pub mod beat;
pub mod pitch;

#[cfg(test)]
mod tests;
