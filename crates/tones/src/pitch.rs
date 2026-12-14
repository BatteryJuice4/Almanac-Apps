//! The pitch of a steady sound, from 38 Hz (below a bass's lowest string) to 1600 Hz.
//!
//! A sound with a pitch looks the same one period later. For each shift of the samples the
//! likeness is worked out (McLeod and Wyvill's normalised square difference, "A smarter way to
//! find pitch", 2005): 1 when they match, -1 when they are opposite. The first shift that is
//! nearly as good as the best is the period. It is looked for at half the rate, then measured at
//! the full rate over as many periods as fit, which makes it that many times more exact.
use alloc::string::String;
use alloc::vec::Vec;

pub const RATE: f32 = 16_000.0;
/// Samples looked at: a quarter of a second.
pub const WINDOW: usize = 4096;

const LOW: usize = 5; // shifts at half the rate: 1600 Hz ...
const HIGH: usize = 210; // ... to 38 Hz
const QUIET: f32 = 60.0; // an average size below this is no sound

/// 1 alike, -1 opposite: `n` samples against those `shift` later.
fn alike(s: &[f32], shift: usize, n: usize) -> f32 {
    let (mut r, mut m) = (0.0f32, 0.0f32);
    for (a, b) in s[..n].iter().zip(&s[shift..shift + n]) {
        r += a * b;
        m += a * a + b * b;
    }
    if m > 0.0 {
        2.0 * r / m
    } else {
        0.0
    }
}

/// The top of the curve through three neighbours: its place from the middle one, -0.5..0.5.
fn top(a: f32, b: f32, c: f32) -> f32 {
    let d = a - 2.0 * b + c;
    if d < 0.0 {
        (0.5 * (a - c) / d).clamp(-0.5, 0.5)
    } else {
        0.0
    }
}

/// The pitch in Hz of [`WINDOW`] samples; none when it is quiet or has no one pitch.
pub fn pitch(samples: &[i16]) -> Option<f32> {
    if samples.len() < WINDOW {
        return None;
    }
    let raw = &samples[samples.len() - WINDOW..];
    let mean = raw.iter().map(|v| *v as i32).sum::<i32>() as f32 / WINDOW as f32;
    let s: Vec<f32> = raw.iter().map(|v| *v as f32 - mean).collect();
    if s.iter().map(|v| v * v).sum::<f32>() < QUIET * QUIET * WINDOW as f32 {
        return None;
    }
    let half: Vec<f32> = s.chunks_exact(2).map(|p| (p[0] + p[1]) / 2.0).collect();
    let n = half.len() / 2;
    let like: Vec<f32> = (0..=HIGH + 1).map(|t| alike(&half, t, n)).collect();
    // past the first dip: near 0 every sound is like itself
    let from = (1..=HIGH).find(|t| like[*t] < 0.0)?.max(LOW);
    let tops: Vec<usize> = (from..=HIGH).filter(|t| like[*t] >= like[t - 1] && like[*t] > like[t + 1]).collect();
    // high notes have few shifts to a period, and the curve's top falls between two of them
    let height = |t: usize| {
        let p = top(like[t - 1], like[t], like[t + 1]);
        like[t] - (like[t - 1] - like[t + 1]) * p / 4.0
    };
    let best = tops.iter().map(|t| height(*t)).fold(0.0, f32::max);
    if best < 0.8 {
        return None;
    }
    let t = *tops.iter().find(|t| height(**t) > best * 0.88)?;
    let mut period = 2.0 * (t as f32 + top(like[t - 1], like[t], like[t + 1]));
    // an octave or a twelfth too low is the likely mistake there: is a part of it as good?
    for part in [3.0, 2.0] {
        let mid = libm::roundf(period / part) as usize;
        if mid < 2 * LOW - 1 {
            continue;
        }
        let v: Vec<f32> = (mid - 2..=mid + 2).map(|t| alike(&s, t, WINDOW / 2)).collect();
        let i = (1..4).max_by(|a, b| v[*a].total_cmp(&v[*b]))?;
        let p = top(v[i - 1], v[i], v[i + 1]);
        if v[i] - (v[i - 1] - v[i + 1]) * p / 4.0 > best * 0.88 {
            period = (mid - 2 + i) as f32 + p;
            break;
        }
    }
    // 1, 2, 4... periods later, each measured to a fraction of a sample
    let mut k = 1.0;
    loop {
        let mid = libm::roundf(period * k) as usize;
        let around = if k == 1.0 { 2 } else { 1 };
        if mid + around + 1 + WINDOW / 2 > WINDOW {
            break;
        }
        let v: Vec<f32> = (mid - around - 1..=mid + around + 1).map(|t| alike(&s, t, WINDOW / 2)).collect();
        let i = (1..v.len() - 1).max_by(|a, b| v[*a].total_cmp(&v[*b]))?;
        if v[i] < 0.7 {
            break; // it moves: the shorter measure is the better one
        }
        period = ((mid - around - 1 + i) as f32 + top(v[i - 1], v[i], v[i + 1])) / k;
        k *= 2.0;
    }
    Some(RATE / period)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// 69 is A4, 12 to the octave.
    pub midi: i32,
    /// Hundredths of a semitone from it, -50..=50.
    pub cents: f32,
}

pub fn note(hz: f32, a4: f32) -> Note {
    let n = 69.0 + 12.0 * libm::log2f(hz / a4);
    let midi = libm::roundf(n);
    Note { midi: midi as i32, cents: (n - midi) * 100.0 }
}

pub fn hz(midi: i32, a4: f32) -> f32 {
    a4 * libm::exp2f((midi - 69) as f32 / 12.0)
}

/// Cents from a note to a pitch.
pub fn cents(pitch: f32, midi: i32, a4: f32) -> f32 {
    1200.0 * libm::log2f(pitch / hz(midi, a4))
}

/// "A", "C#" (or "Db"), without the octave.
pub fn name(midi: i32, flats: bool) -> &'static str {
    const SHARP: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    const FLAT: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
    (if flats { FLAT } else { SHARP })[midi.rem_euclid(12) as usize]
}

/// "A4".
pub fn full_name(midi: i32, flats: bool) -> String {
    alloc::format!("{}{}", name(midi, flats), midi.div_euclid(12) - 1)
}

/// What to tune, and its strings from the lowest (none: any note).
pub const TUNINGS: [(&str, &[i32]); 8] = [
    ("Any note", &[]),
    ("Guitar", &[40, 45, 50, 55, 59, 64]),
    ("Bass", &[28, 33, 38, 43]),
    ("Ukulele", &[67, 60, 64, 69]),
    ("Violin", &[55, 62, 69, 76]),
    ("Viola", &[48, 55, 62, 69]),
    ("Cello", &[36, 43, 50, 57]),
    ("Mandolin", &[55, 62, 69, 76]),
];

/// The string a pitch is meant for: the nearest.
pub fn nearest(pitch: f32, strings: &[i32], a4: f32) -> Option<usize> {
    let d = |m: i32| libm::fabsf(cents(pitch, m, a4));
    (0..strings.len()).min_by(|a, b| d(strings[*a]).total_cmp(&d(strings[*b])))
}

/// Readings made steady: the middle one of the last five, so a wrong one now and then
/// doesn't show; after another note it starts again.
#[derive(Clone, Debug, Default)]
pub struct Steady(Vec<f32>);

impl Steady {
    pub fn add(&mut self, hz: f32) -> f32 {
        if self.0.last().is_some_and(|l| !(0.96..1.04).contains(&(hz / l))) {
            // one stray reading is dropped; the second of them is the new note
            let l = self.0.len();
            self.0.drain(..l - 1);
        }
        self.0.push(hz);
        if self.0.len() > 5 {
            self.0.remove(0);
        }
        let mut v = self.0.clone();
        v.sort_by(f32::total_cmp);
        if v.len() == 2 && v[1] / v[0] > 1.04 {
            return hz;
        }
        v[v.len() / 2]
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}
