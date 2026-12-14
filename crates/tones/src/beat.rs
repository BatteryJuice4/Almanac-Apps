//! A metronome's ticks by the clock: each tick's time is worked out from the first one's, so
//! small delays never add up, and one that was missed (a dialog was open) is left out.
use alloc::vec::Vec;

pub const BPM_MIN: u32 = 30;
pub const BPM_MAX: u32 = 250;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// The beat in the bar, from 0.
    pub beat: u32,
    /// Its part, from 0: 0 is the beat itself.
    pub part: u32,
    /// How late it is, in milliseconds.
    pub late: u32,
}

#[derive(Clone, Debug)]
pub struct Beats {
    bpm: u32,
    /// Beats in a bar, and parts in a beat.
    beats: u32,
    parts: u32,
    /// The time of tick 0 (a clock of milliseconds that may wrap).
    zero: u32,
    /// The next tick, and the place in the bar of tick 0.
    next: u64,
    shift: u64,
}

impl Beats {
    pub fn new(bpm: u32, beats: u32, parts: u32, now: u32) -> Beats {
        Beats { bpm: bpm.clamp(BPM_MIN, BPM_MAX), beats: beats.max(1), parts: parts.max(1), zero: now, next: 0, shift: 0 }
    }

    /// Tick n's time after tick 0.
    fn at(&self, n: u64) -> u64 {
        n * 60_000 / (self.bpm * self.parts) as u64
    }

    /// The tick due now, if one is, and how long to wait for the next.
    pub fn tick(&mut self, now: u32) -> (Option<Tick>, u32) {
        let gone = now.wrapping_sub(self.zero) as u64;
        let mut t = None;
        if gone >= self.at(self.next) {
            let mut n = self.next;
            while self.at(n + 1) <= gone {
                n += 1;
            }
            let place = (n + self.shift) % (self.beats * self.parts) as u64;
            t = Some(Tick { beat: place as u32 / self.parts, part: place as u32 % self.parts, late: (gone - self.at(n)) as u32 });
            self.next = n + 1;
            if n > 1_000_000 {
                self.rebase(); // long before anything wraps
            }
        }
        (t, (self.at(self.next) - gone) as u32)
    }

    /// The last tick becomes tick 0.
    fn rebase(&mut self) {
        if self.next > 0 {
            let last = self.next - 1;
            self.zero = self.zero.wrapping_add(self.at(last) as u32);
            self.shift = (self.shift + last) % (self.beats * self.parts) as u64;
            self.next = 1;
        }
    }

    /// Another tempo from the last tick on, the place in the bar kept.
    pub fn set_bpm(&mut self, bpm: u32) {
        self.rebase();
        self.bpm = bpm.clamp(BPM_MIN, BPM_MAX);
    }
}

/// Tapping a tempo: the average of the last few gaps.
#[derive(Clone, Debug, Default)]
pub struct Taps(Vec<u32>);

impl Taps {
    /// A tap; the tempo, from the second one on. A long wait starts again.
    pub fn tap(&mut self, now: u32) -> Option<u32> {
        if self.0.last().is_some_and(|l| now.wrapping_sub(*l) > 60_000 / BPM_MIN + 500) {
            self.0.clear();
        }
        self.0.push(now);
        if self.0.len() > 6 {
            self.0.remove(0);
        }
        let n = self.0.len() as u32 - 1;
        let gone = now.wrapping_sub(self.0[0]);
        (n > 0 && gone > 0).then(|| ((60_000 * n + gone / 2) / gone).clamp(BPM_MIN, BPM_MAX))
    }
}

/// The word over a tempo. The bounds are the usual ones; teachers differ by a few beats.
pub fn word(bpm: u32) -> &'static str {
    match bpm {
        0..=39 => "Grave",
        40..=59 => "Largo",
        60..=75 => "Adagio",
        76..=107 => "Andante",
        108..=119 => "Moderato",
        120..=155 => "Allegro",
        156..=175 => "Vivace",
        176..=199 => "Presto",
        _ => "Prestissimo",
    }
}
