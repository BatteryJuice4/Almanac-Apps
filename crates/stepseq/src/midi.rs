//! A tune as a standard MIDI file (one track), for music programs.

use crate::song::{Song, Sound, BASS, CHORDS, DRUMS, LEAD};
use crate::time::{at, events, length, What};
use alloc::vec::Vec;

/// Ticks to the beat: a step is 24, and swing's sixths of it are whole.
const TICKS: u32 = 96;

/// The General MIDI instrument nearest each sound (from 0).
fn program(s: Sound) -> u8 {
    match s {
        Sound::Piano => 0,
        Sound::Organ => 16,
        Sound::Flute => 73,
        Sound::Clarinet => 71,
        Sound::Strings => 48,
        Sound::Brass => 61,
        Sound::Chip => 80,
        Sound::Pluck => 24,
        Sound::Bell => 14,
        Sound::Bass => 33,
    }
}

const DRUM_KEYS: [u8; 6] = [36, 38, 42, 46, 39, 45];

fn number(out: &mut Vec<u8>, n: u32) {
    for k in (1..5).rev() {
        if n >> (7 * k) > 0 {
            out.push((n >> (7 * k)) as u8 & 0x7f | 0x80);
        }
    }
    out.push(n as u8 & 0x7f);
}

pub fn to_midi(song: &Song) -> Vec<u8> {
    let mut t: Vec<u8> = Vec::new();
    let name = song.title.as_bytes();
    t.extend([0, 0xff, 3]);
    number(&mut t, name.len() as u32);
    t.extend(name);
    let us = 60_000_000 / song.bpm;
    t.extend([0, 0xff, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8]);
    t.extend([0, 0xff, 0x58, 4, song.steps / 4, 2, 24, 8]);
    for part in [LEAD, CHORDS, BASS] {
        t.extend([0, 0xc0 | part as u8, program(song.parts[part].sound)]);
    }
    // (tick, on, channel, key, strength): what ends at a tick comes before what begins there
    let mut v: Vec<(u32, bool, u8, u8, u8)> = Vec::new();
    let per_min = (TICKS * song.bpm) as u64;
    for e in events(song, What::Tune(0), 1) {
        let part = e.part as usize;
        let (ch, key) = if part == DRUMS { (9, DRUM_KEYS[e.pitch as usize % 6]) } else { (e.part, e.pitch) };
        let strength = [0, 50, 80, 110][song.parts[part].volume as usize & 3];
        v.push((at(song, e.on, per_min), true, ch, key, strength));
        v.push((at(song, e.off, per_min), false, ch, key, 0));
    }
    v.sort();
    let mut last = 0;
    for (tick, on, ch, key, strength) in v {
        number(&mut t, tick - last);
        last = tick;
        t.extend([if on { 0x90 } else { 0x80 } | ch, key, strength]);
    }
    number(&mut t, at(song, length(song, What::Tune(0)), per_min) - last);
    t.extend([0xff, 0x2f, 0]);

    let mut f: Vec<u8> = Vec::new();
    f.extend(b"MThd\0\0\0\x06\0\0\0\x01\0");
    f.push(TICKS as u8);
    f.extend(b"MTrk");
    f.extend((t.len() as u32).to_be_bytes());
    f.extend(t);
    f
}
