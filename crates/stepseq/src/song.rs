//! A tune and its file.
//!
//! The file is text, a line for each thing, so it can be read and mended anywhere:
//!
//! ```text
//! tune 1
//! title Ode to Joy
//! tempo 112
//! steps 16
//! swing 0
//! part lead flute 3
//! order A B A C
//! A lead E5@1+4 E5@5+4
//! A drums kick@1 snare@5
//! ```
//!
//! A pattern is one bar of 16 steps (four beats) or 12 (three); a step is a quarter of a beat.
//! `E5@1+4` is the E above middle C (C4) from the pattern's first step, four steps long. A
//! part's line gives its sound and volume (0 off, 1 soft, 2 medium, 3 loud). Lines that cannot
//! be read are kept and written back at the end.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub const LEAD: usize = 0;
pub const CHORDS: usize = 1;
pub const BASS: usize = 2;
pub const DRUMS: usize = 3;
pub const PARTS: usize = 4;
pub const PATTERNS: usize = 8;
pub const MAX_ORDER: usize = 64;
/// Notes in one part of one pattern.
pub const MAX_NOTES: usize = 96;
pub const BPM_MIN: u32 = 40;
pub const BPM_MAX: u32 = 240;
/// The notes there are: C2 to C7 (a MIDI note number; 60 is middle C, C4).
pub const LOW: u8 = 36;
pub const HIGH: u8 = 96;

pub const PART_NAMES: [&str; PARTS] = ["lead", "chords", "bass", "drums"];
/// The drums, by `Note::pitch`, lowest first.
pub const DRUM_NAMES: [&str; 6] = ["kick", "snare", "hat", "open", "clap", "tom"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Piano,
    Organ,
    Flute,
    Clarinet,
    Strings,
    Brass,
    Chip,
    Pluck,
    Bell,
    Bass,
}

pub const SOUNDS: [(Sound, &str); 10] = [
    (Sound::Piano, "Piano"),
    (Sound::Organ, "Organ"),
    (Sound::Flute, "Flute"),
    (Sound::Clarinet, "Clarinet"),
    (Sound::Strings, "Strings"),
    (Sound::Brass, "Brass"),
    (Sound::Chip, "Chip"),
    (Sound::Pluck, "Pluck"),
    (Sound::Bell, "Bell"),
    (Sound::Bass, "Bass"),
];

impl Sound {
    pub fn name(self) -> &'static str {
        SOUNDS.iter().find(|s| s.0 == self).map_or("", |s| s.1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Note {
    /// From 0.
    pub step: u8,
    /// In steps, at least 1.
    pub len: u8,
    /// A MIDI note number, or for the drums an index into `DRUM_NAMES`.
    pub pitch: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    pub sound: Sound,
    /// 0 off, 1 soft, 2 medium, 3 loud.
    pub volume: u8,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Pattern {
    /// Sorted by step, then pitch.
    pub notes: [Vec<Note>; PARTS],
}

impl Pattern {
    pub fn is_empty(&self) -> bool {
        self.notes.iter().all(|n| n.is_empty())
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Song {
    pub title: String,
    pub bpm: u32,
    /// 16 or 12.
    pub steps: u8,
    /// 0 straight, 1 a little, 2 a lot (as triplets).
    pub swing: u8,
    pub parts: [Part; PARTS],
    pub patterns: [Pattern; PATTERNS],
    pub order: Vec<u8>,
    /// Lines of the file not understood.
    pub other: Vec<String>,
}

pub fn letter(pattern: usize) -> char {
    (b'A' + pattern as u8) as char
}

const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// "F#4".
pub fn note_name(pitch: u8) -> String {
    format!("{}{}", KEYS[pitch as usize % 12], pitch as i32 / 12 - 1)
}

pub fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// "F#4", "Gb4" or "f#4" as a note number.
pub fn parse_note(s: &str) -> Option<u8> {
    let mut c = s.chars();
    let base = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = c.as_str();
    let (shift, octave) = match rest.as_bytes().first()? {
        b'#' => (1, &rest[1..]),
        b'b' => (-1, &rest[1..]),
        _ => (0, rest),
    };
    let n = (octave.parse::<u8>().ok()?.min(9) as i32 + 1) * 12 + base + shift;
    (LOW as i32..=HIGH as i32).contains(&n).then_some(n as u8)
}

impl Song {
    pub fn new(title: &str) -> Song {
        let part = |sound, volume| Part { sound, volume };
        Song {
            title: title.to_string(),
            bpm: 100,
            steps: 16,
            swing: 0,
            parts: [part(Sound::Piano, 3), part(Sound::Strings, 2), part(Sound::Bass, 3), part(Sound::Chip, 3)],
            patterns: Default::default(),
            order: vec![0],
            other: Vec::new(),
        }
    }

    /// The note of `part` sounding at (step, pitch).
    pub fn at(&self, pattern: usize, part: usize, step: u8, pitch: u8) -> Option<usize> {
        self.patterns[pattern].notes[part].iter().position(|n| n.pitch == pitch && n.step <= step && step < n.step + n.len)
    }

    /// Puts a note in, cut at the pattern's end. Others of its pitch give way: one it starts in
    /// ends there, those starting within it go. False if it cannot be (no room, no such note).
    pub fn put(&mut self, pattern: usize, part: usize, note: Note) -> bool {
        let ok = if part == DRUMS { (note.pitch as usize) < DRUM_NAMES.len() } else { (LOW..=HIGH).contains(&note.pitch) };
        if !ok || note.step >= self.steps || note.len == 0 {
            return false;
        }
        let len = if part == DRUMS { 1 } else { note.len.min(self.steps - note.step) };
        let note = Note { len, ..note };
        let notes = &mut self.patterns[pattern].notes[part];
        let end = note.step + note.len;
        notes.retain(|n| n.pitch != note.pitch || n.step < note.step || n.step >= end);
        for n in notes.iter_mut().filter(|n| n.pitch == note.pitch && n.step < note.step) {
            n.len = n.len.min(note.step - n.step);
        }
        if notes.len() >= MAX_NOTES {
            return false;
        }
        let k = notes.partition_point(|n| (n.step, n.pitch) < (note.step, note.pitch));
        notes.insert(k, note);
        true
    }

    pub fn remove(&mut self, pattern: usize, part: usize, index: usize) -> Note {
        self.patterns[pattern].notes[part].remove(index)
    }

    /// Moves a pattern's notes (not the drums) up or down. False, with nothing changed, if one
    /// would leave the range.
    pub fn transpose(&mut self, pattern: usize, part: usize, by: i32) -> bool {
        let notes = &mut self.patterns[pattern].notes[part];
        if part == DRUMS || notes.iter().any(|n| !(LOW as i32..=HIGH as i32).contains(&(n.pitch as i32 + by))) {
            return false;
        }
        for n in notes {
            n.pitch = (n.pitch as i32 + by) as u8;
        }
        true
    }

    pub fn to_text(&self) -> String {
        let mut s = format!("tune 1\ntitle {}\ntempo {}\nsteps {}\nswing {}\n", self.title, self.bpm, self.steps, self.swing);
        for (p, name) in self.parts.iter().zip(PART_NAMES) {
            s.push_str(&format!("part {} {} {}\n", name, p.sound.name().to_lowercase(), p.volume));
        }
        s.push_str("order");
        for &o in &self.order {
            s.push(' ');
            s.push(letter(o as usize));
        }
        s.push('\n');
        for (k, p) in self.patterns.iter().enumerate() {
            for (part, notes) in p.notes.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                s.push_str(&format!("{} {}", letter(k), PART_NAMES[part]));
                for n in notes {
                    if part == DRUMS {
                        s.push_str(&format!(" {}@{}", DRUM_NAMES[n.pitch as usize], n.step + 1));
                    } else {
                        s.push_str(&format!(" {}@{}+{}", note_name(n.pitch), n.step + 1, n.len));
                    }
                }
                s.push('\n');
            }
        }
        for l in &self.other {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    /// None if the text is not a tune (its first line is not "tune" and a version we know).
    pub fn parse(text: &str) -> Option<Song> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next()?.trim() != "tune 1" {
            return None;
        }
        let mut s = Song::new("");
        for l in lines {
            let l = l.trim_end();
            if !l.is_empty() && s.line(l).is_none() {
                s.other.push(l.to_string());
            }
        }
        Some(s)
    }

    /// Takes one line in; None, with nothing changed, if any of it is not understood.
    fn line(&mut self, l: &str) -> Option<()> {
        let (key, rest) = l.split_once(' ').unwrap_or((l, ""));
        let number = |lo: u32, hi: u32| rest.trim().parse::<u32>().ok().filter(|n| (lo..=hi).contains(n));
        match key {
            "title" => self.title = rest.trim().to_string(),
            "tempo" => self.bpm = number(BPM_MIN, BPM_MAX)?,
            "steps" => self.steps = number(12, 16).filter(|n| *n != 13 && *n != 14 && *n != 15)? as u8,
            "swing" => self.swing = number(0, 2)? as u8,
            "part" => {
                let mut w = rest.split_whitespace();
                let name = w.next()?;
                let part = PART_NAMES.iter().position(|p| *p == name)?;
                let sound = w.next()?;
                let sound = SOUNDS.iter().find(|s| s.1.eq_ignore_ascii_case(sound))?.0;
                let volume = w.next()?.parse::<u8>().ok().filter(|v| *v <= 3)?;
                self.parts[part] = Part { sound, volume };
            }
            "order" => {
                let o: Option<Vec<u8>> = rest.split_whitespace().map(pattern_of).collect();
                self.order = o.filter(|o| o.len() <= MAX_ORDER)?;
            }
            _ => {
                let k = pattern_of(key)? as usize;
                let (name, notes) = rest.split_once(' ').unwrap_or((rest, ""));
                let part = PART_NAMES.iter().position(|p| *p == name)?;
                let notes: Option<Vec<Note>> = notes.split_whitespace().map(|w| parse_step(w, part == DRUMS)).collect();
                let notes = notes?;
                let was = self.steps;
                self.steps = 16; // a bar cut to 12 steps keeps its other notes
                let before = self.patterns[k].clone();
                let ok = notes.into_iter().all(|n| self.put(k, part, n));
                self.steps = was;
                if !ok {
                    self.patterns[k] = before;
                    return None;
                }
            }
        }
        Some(())
    }
}

fn pattern_of(s: &str) -> Option<u8> {
    match s.as_bytes() {
        [c @ b'A'..=b'H'] => Some(c - b'A'),
        _ => None,
    }
}

/// `E5@1+4`, `kick@5`.
fn parse_step(w: &str, drums: bool) -> Option<Note> {
    let (name, at) = w.split_once('@')?;
    let (at, len) = at.split_once('+').unwrap_or((at, "1"));
    let step = at.parse::<u8>().ok().filter(|s| (1..=16).contains(s))? - 1;
    let len = len.parse::<u8>().ok().filter(|s| (1..=16).contains(s))?;
    let pitch = if drums { DRUM_NAMES.iter().position(|d| *d == name)? as u8 } else { parse_note(name)? };
    Some(Note { step, len, pitch })
}

/// A file name for a title: letters, digits, "-" and "_" (the system's rules), at most 31 with
/// its ending, with "-2", "-3"... until `taken` says no.
pub fn file_name(title: &str, ext: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut s = String::new();
    for c in title.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            s.push(c);
        } else if c == ' ' && !s.ends_with('_') {
            s.push('_');
        }
    }
    let s = s.trim_matches('_');
    let s = if s.is_empty() { "tune" } else { s };
    let mut n = 1;
    loop {
        let suffix = if n == 1 { String::new() } else { format!("-{}", n) };
        let room = 31 - ext.len() - suffix.len();
        let f = format!("{}{}{}", &s[..s.len().min(room)], suffix, ext);
        if !taken(&f) {
            return f;
        }
        n += 1;
    }
}
