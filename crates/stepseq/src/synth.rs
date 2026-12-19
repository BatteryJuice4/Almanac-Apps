//! A tune as sound: 16-bit samples, one channel, `RATE` a second. Whole numbers only, so it runs
//! alike on every processor and the same tune always gives the same samples.
//!
//! A note is one wave read round and round, made from the sound's overtones that fit under half
//! the sample rate (so high notes stay clean), shaped by attack, decay, sustain and release. The
//! drums are falling sines and noise. All the sounds are our own.

use crate::buzz::centihertz;
use crate::song::{Song, Sound, DRUMS};
use crate::time::{at, events, length, Event, What};
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

pub const RATE: u32 = 16_000;
const PER_MIN: u64 = RATE as u64 * 60;
const WAVE: usize = 256;
/// The envelope moves in straight lines between points this many samples apart.
const BLOCK: u32 = 16;
/// Sounding at once; the oldest gives way.
const VOICES: usize = 24;
/// After the last step, for the last notes to fade.
const TAIL: u32 = RATE * 7 / 10;
const FULL: i32 = 1 << 15;

struct Shape {
    /// The overtones' strengths, the note itself first.
    tones: &'static [u8],
    attack_ms: u32,
    /// Halving time of the part above the sustain level.
    half_ms: u32,
    /// Percent.
    sustain: i32,
    release_ms: u32,
    /// Percent: evens out how loud the sounds seem.
    gain: i32,
}

fn shape(s: Sound) -> Shape {
    let (tones, attack_ms, half_ms, sustain, release_ms, gain): (&'static [u8], u32, u32, i32, u32, i32) = match s {
        Sound::Piano => (&[100, 60, 32, 24, 14, 12, 4, 6, 4, 3], 3, 260, 0, 90, 110),
        Sound::Organ => (&[100, 80, 45, 50, 0, 25, 0, 30], 8, 1, 100, 40, 70),
        Sound::Flute => (&[100, 18, 6, 2], 45, 1, 100, 70, 95),
        Sound::Clarinet => (&[100, 4, 55, 5, 35, 6, 18, 4, 10], 25, 1, 100, 60, 80),
        Sound::Strings => (&[100, 52, 36, 26, 21, 17, 14, 12, 10, 9, 8, 7], 90, 1, 100, 180, 75),
        Sound::Brass => (&[80, 100, 90, 60, 45, 30, 20, 12, 8], 30, 120, 70, 70, 75),
        Sound::Chip => (&[100, 0, 33, 0, 20, 0, 14, 0, 11, 0, 9, 0, 8, 0, 7], 2, 1, 100, 15, 60),
        Sound::Pluck => (&[100, 75, 60, 40, 32, 22, 16, 10, 8, 6], 2, 110, 0, 60, 110),
        Sound::Bell => (&[100, 0, 0, 55, 0, 0, 20, 0, 0, 14], 2, 420, 0, 350, 85),
        Sound::Bass => (&[100, 65, 40, 18, 10, 5], 5, 220, 45, 50, 120),
    };
    Shape { tones, attack_ms, half_ms, sustain, release_ms, gain }
}

/// A sine wave of `WAVE` samples, ±32767.
fn sine() -> Vec<i32> {
    let mut v = vec![0i32; WAVE];
    let q = WAVE / 4;
    for i in 0..=q {
        // sin(x) by its series; x from 0 to a quarter turn, 28 binary places
        const ONE: i64 = 1 << 28;
        let x = 421_657_428 * i as i64 / q as i64;
        let x2 = x * x / ONE;
        let mut t = x;
        let mut s = x;
        for k in 1..6i64 {
            t = -(t * x2 / ONE) / (2 * k * (2 * k + 1));
            s += t;
        }
        let y = (s * 32_767 / ONE).min(32_767) as i32;
        v[i] = y;
        v[(WAVE / 2 - i) % WAVE] = y;
        v[(WAVE / 2 + i) % WAVE] = -y;
        v[(WAVE - i) % WAVE] = -y;
    }
    v[0] = 0;
    v[WAVE / 2] = 0;
    v
}

/// The overtones of `tones` that fit for a note of `chz` hundredths of a hertz.
fn fitting(tones: &[u8], chz: u32) -> usize {
    ((RATE * 47) / chz.max(1)).clamp(1, tones.len() as u32) as usize
}

fn wave(sine: &[i32], tones: &[u8], n: usize) -> Rc<[i16]> {
    let mut v = [0i32; WAVE];
    for (h, &a) in tones.iter().take(n).enumerate().filter(|(_, a)| **a > 0) {
        for (i, out) in v.iter_mut().enumerate() {
            *out += sine[i * (h + 1) % WAVE] * a as i32 / 100;
        }
    }
    let peak = v.iter().map(|x| x.abs()).max().unwrap_or(1).max(1);
    v.iter().map(|x| (x * 1024 / peak * 30) as i16).collect()
}

enum Kind {
    Tone { wave: Rc<[i16]>, phase: u32, step: u32 },
    Drum { drum: u8, phase: u32, noise: u32, last: i32 },
}

struct Voice {
    kind: Kind,
    /// Samples since it began, and when it is let go.
    t: u32,
    hold: u32,
    /// `FULL` at its loudest; `level` moves by `slope` (16ths) a sample.
    level: i32,
    /// `level` where this block began.
    base: i32,
    slope: i32,
    attack: u32,
    /// What is left of the decay and of the release each block, out of 65536.
    decay: u32,
    release: u32,
    sustain: i32,
    gain: i32,
}

/// The factor that halves something every `ms`, a block at a time: 65536 * 2^(-BLOCK/samples).
fn halving(ms: u32) -> u32 {
    let n = (ms * RATE / 1000 / BLOCK).max(1);
    // 2^(-1/n) = e^(-ln2/n) by its series
    let x = 45_426 / n;
    65_536 - x + x * x / 131_072 - ((x as u64).pow(3) / (6 * 65_536 * 65_536)) as u32
}

fn scaled(v: i32, f: u32) -> i32 {
    ((v as i64 * f as i64) >> 16) as i32
}

impl Voice {
    /// The envelope's next point; false when it has died away.
    fn block(&mut self) -> bool {
        let want = if self.t >= self.hold {
            scaled(self.level, self.release)
        } else if self.t < self.attack {
            ((self.t + BLOCK).min(self.attack) as i64 * FULL as i64 / self.attack as i64) as i32
        } else {
            self.sustain + scaled(self.level - self.sustain, self.decay)
        };
        self.base = self.level;
        self.slope = (want - self.level) * 16 / BLOCK as i32;
        want > 40 || self.t < self.attack
    }

    /// Adds its samples to `mix`; false when it has ended.
    fn run(&mut self, mix: &mut [i32], sine: &[i32]) -> bool {
        let mut i = 0;
        while i < mix.len() {
            let into = self.t % BLOCK;
            if into == 0 && !self.block() {
                return false;
            }
            let n = ((BLOCK - into) as usize).min(mix.len() - i);
            let (start, gone) = (self.base, into as i32);
            for (j, out) in mix[i..i + n].iter_mut().enumerate() {
                let level = start + self.slope * (gone + j as i32) / 16;
                let s = match &mut self.kind {
                    Kind::Tone { wave, phase, step } => {
                        let k = (*phase >> 24) as usize;
                        let f = (*phase >> 16 & 255) as i32;
                        let (a, b) = (wave[k] as i32, wave[(k + 1) % WAVE] as i32);
                        *phase = phase.wrapping_add(*step);
                        a + ((b - a) * f >> 8)
                    }
                    Kind::Drum { drum, phase, noise, last } => {
                        *noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let hiss = (*noise as i32) >> 17; // ±16384
                        let t = self.t + j as u32;
                        // a sine falling from `hi` to `lo` hertz
                        let mut fall = |hi: u32, lo: u32, quick: u32| {
                            let hz = lo + (hi - lo) * quick / (quick + t);
                            *phase = phase.wrapping_add((u32::MAX / RATE) * hz);
                            sine[(*phase >> 24) as usize]
                        };
                        match drum {
                            0 => fall(260, 45, 260),
                            5 => fall(230, 95, 900),
                            1 => fall(330, 180, 200) / 3 + hiss,
                            4 => {
                                // three quick claps and their echo
                                let ms = t / (RATE / 1000);
                                let dip = if ms < 30 { 10 - ms % 10 } else { 10 };
                                let s = (hiss * 2 + *last) / 2;
                                *last = hiss;
                                s * dip as i32 / 10
                            }
                            _ => {
                                // only the top of the noise
                                let s = hiss - *last;
                                *last = hiss;
                                s
                            }
                        }
                    }
                };
                *out += ((s * (level >> 3)) >> 12) * self.gain >> 8;
            }
            self.level = start + self.slope * (gone + n as i32) / 16;
            self.t += n as u32;
            i += n;
        }
        true
    }
}

/// Makes the samples a part at a time, so the device can show how far it is.
pub struct Render {
    song: Song,
    events: Vec<Event>,
    next: usize,
    voices: Vec<Voice>,
    waves: Vec<(Sound, usize, Rc<[i16]>)>,
    sine: Vec<i32>,
    pos: u32,
    total: u32,
}

impl Render {
    /// A pattern `passes` times (cut at the end, to be played again at once) or the tune to its
    /// end (with the last notes' fading).
    pub fn new(song: &Song, what: What, passes: u32) -> Render {
        let steps = length(song, what) * if matches!(what, What::Pattern(_)) { passes } else { 1 };
        let tail = if matches!(what, What::Tune(_)) { TAIL } else { 0 };
        let mut light = Song { patterns: Default::default(), ..song.clone() }; // only its tempo and sounds
        light.order.clear();
        Render {
            events: events(song, what, passes),
            total: at(song, steps, PER_MIN) + tail,
            song: light,
            next: 0,
            voices: Vec::new(),
            waves: Vec::new(),
            sine: sine(),
            pos: 0,
        }
    }

    /// One note by itself, `ms` long, for the piano.
    pub fn note(song: &Song, part: usize, pitch: u8, ms: u32) -> Render {
        let mut r = Render::new(song, What::Pattern(0), 0);
        let hold = ms * (RATE / 1000);
        r.total = hold + TAIL / 4;
        r.start(part, pitch, hold);
        r
    }

    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn done(&self) -> u32 {
        self.pos
    }

    fn start(&mut self, part: usize, pitch: u8, hold: u32) {
        let vol = [0, 90, 160, 256][self.song.parts[part].volume as usize & 3];
        let v = if part == DRUMS {
            // how fast each dies away, and how loud it is
            let (half, gain) = [(55, 75), (38, 46), (11, 26), (85, 24), (42, 46), (80, 58)][pitch as usize % 6];
            Voice {
                kind: Kind::Drum { drum: pitch, phase: 0, noise: 22_222, last: 0 },
                t: 0,
                hold: u32::MAX,
                level: FULL,
                base: FULL,
                slope: 0,
                attack: 0,
                decay: halving(half),
                release: 0,
                sustain: 0,
                gain: gain * vol / 100,
            }
        } else {
            let sound = self.song.parts[part].sound;
            let s = shape(sound);
            let chz = centihertz(pitch);
            let n = fitting(s.tones, chz);
            let wave = match self.waves.iter().find(|w| w.0 == sound && w.1 == n) {
                Some(w) => w.2.clone(),
                None => {
                    let w = wave(&self.sine, s.tones, n);
                    self.waves.push((sound, n, w.clone()));
                    w
                }
            };
            Voice {
                kind: Kind::Tone { wave, phase: 0, step: ((chz as u64) << 32).div_euclid(RATE as u64 * 100) as u32 },
                t: 0,
                hold,
                level: 0,
                base: 0,
                slope: 0,
                attack: s.attack_ms * (RATE / 1000),
                decay: halving(s.half_ms),
                release: halving(s.release_ms / 4),
                sustain: FULL * s.sustain / 100,
                gain: s.gain * vol * 32 / 10_000,
            }
        };
        if self.voices.len() >= VOICES {
            self.voices.remove(0);
        }
        self.voices.push(v);
    }

    /// The next samples; how many, 0 at the end.
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
        let n = out.len().min((self.total - self.pos) as usize);
        let mut mix = vec![0i32; n];
        let mut i = 0;
        while i < n {
            while let Some(&e) = self.events.get(self.next) {
                let on = at(&self.song, e.on, PER_MIN);
                if on > self.pos {
                    break;
                }
                let end = at(&self.song, e.off, PER_MIN);
                self.next += 1;
                self.start(e.part as usize, e.pitch, (end - on).saturating_sub(RATE / 100));
            }
            let until = self.events.get(self.next).map_or(self.total, |e| at(&self.song, e.on, PER_MIN));
            let m = ((until - self.pos) as usize).min(n - i);
            let sine = &self.sine;
            self.voices.retain_mut(|v| v.run(&mut mix[i..i + m], sine));
            i += m;
            self.pos += m as u32;
        }
        for (o, m) in out.iter_mut().zip(&mix) {
            // loud moments are pressed down rather than cut
            let a = m.abs();
            let a = if a > 18_000 { 18_000 + (a - 18_000) * 14_000 / (a - 18_000 + 14_000) } else { a };
            *o = if *m < 0 { -a } else { a } as i16;
        }
        n
    }
}

/// The header of a WAV file of `samples` 16-bit samples, one channel.
pub fn wav_header(samples: u32) -> [u8; 44] {
    let bytes = samples * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&bytes.to_le_bytes());
    h
}
