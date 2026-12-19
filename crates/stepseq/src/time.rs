//! When each note sounds. Steps are counted from where the playing starts; `at` turns one into
//! any unit (milliseconds, samples, MIDI ticks), so a long tune never drifts.

use crate::song::{Song, DRUMS};
use alloc::vec::Vec;

/// What to play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// One pattern, again and again.
    Pattern(usize),
    /// The tune from this place in its order.
    Tune(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Event {
    /// The first step and the one after the last.
    pub on: u32,
    pub off: u32,
    pub part: u8,
    pub pitch: u8,
}

/// Where step `k` starts, `rate` units to the minute (60,000 for milliseconds). With swing every
/// second step comes late.
pub fn at(song: &Song, k: u32, rate: u64) -> u32 {
    let beats4 = song.bpm as u64 * 4;
    let late = if k & 1 == 1 { song.swing as u64 } else { 0 }; // sixths of a step
    ((k as u64 * 6 + late) * rate / (beats4 * 6)) as u32
}

pub const MS: u64 = 60_000;

/// The step at `ms`, and when the next one starts.
pub fn step_at(song: &Song, ms: u32) -> (u32, u32) {
    let mut k = (ms as u64 * song.bpm as u64 * 4 / MS) as u32;
    if k > 0 && at(song, k, MS) > ms {
        k -= 1;
    }
    while at(song, k + 1, MS) <= ms {
        k += 1;
    }
    (k, at(song, k + 1, MS))
}

/// The steps `what` has (a pattern's: once through).
pub fn length(song: &Song, what: What) -> u32 {
    let bars = match what {
        What::Pattern(_) => 1,
        What::Tune(from) => song.order.len().saturating_sub(from),
    };
    bars as u32 * song.steps as u32
}

/// Every note of `what` (a pattern `passes` times), parts that are off left out, by start.
pub fn events(song: &Song, what: What, passes: u32) -> Vec<Event> {
    let mut v = Vec::new();
    let steps = song.steps as u32;
    let mut bar = |k: usize, first: u32| {
        for (part, notes) in song.patterns[k].notes.iter().enumerate() {
            if song.parts[part].volume == 0 {
                continue;
            }
            for n in notes.iter().filter(|n| n.step < song.steps) {
                let on = first + n.step as u32;
                let len = if part == DRUMS { 1 } else { n.len as u32 };
                v.push(Event { on, off: (on + len).min(first + steps), part: part as u8, pitch: n.pitch });
            }
        }
    };
    match what {
        What::Pattern(k) => (0..passes).for_each(|i| bar(k, i * steps)),
        What::Tune(from) => song.order.iter().skip(from).enumerate().for_each(|(i, &k)| bar(k as usize, i as u32 * steps)),
    }
    v.sort_by_key(|e| (e.on, e.part, e.pitch));
    v
}

/// A note played by hand from `down` to `up` ms into a looping pattern, as the steps nearest:
/// its first step within the pattern and its length.
pub fn quantize(song: &Song, down: u32, up: u32) -> (u8, u8) {
    let nearest = |ms: u32| {
        let (k, next) = step_at(song, ms);
        if next - ms < ms - at(song, k, MS) { k + 1 } else { k }
    };
    let a = nearest(down);
    let b = nearest(up.max(down)).max(a + 1);
    ((a % song.steps as u32) as u8, (b - a).min(song.steps as u32) as u8)
}
