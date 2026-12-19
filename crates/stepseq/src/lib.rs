//! Tunes made of short patterns, for the Almanac's Melody, without device calls, so it is all
//! tested on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! - `song`: a tune (four parts, patterns A to H, the order they play in), its editing and its
//!   text file (the format is at the top of `song.rs`).
//! - `time`: which notes sound when, with swing; used by everything that plays or saves.
//! - `synth`: a tune as 16-bit samples, every part together (our own sounds), and the WAV header.
//! - `buzz`: the same tune on one beeper: the notes of a chord one after another, very fast.
//! - `midi`: a tune as a standard MIDI file.
//! - `extra`: rhythms to start from, the example tune, typing notes on a keyboard.
#![no_std]

extern crate alloc;

pub mod buzz;
pub mod extra;
pub mod midi;
pub mod song;
pub mod synth;
pub mod time;

#[cfg(test)]
mod tests;
