//! A tune on a beeper, which gives one tone at a time: the notes sounding together are played one
//! after another, fast enough to hear a chord, and a drum is a click at the start of its step.

use crate::song::{Song, DRUMS};
use crate::time::{at, Event, MS};
use alloc::vec::Vec;

/// How long each note of a chord sounds before the next.
const TURN: u32 = 36;
/// A drum's click, and the silence at a note's end that parts it from the next.
const CLICK: u32 = 18;
const GAP: u32 = 14;
/// Piezos are very quiet below this: lower notes sound octaves higher.
const LOWEST: u32 = 200;

/// Hundredths of a hertz from C8 (note 108) up to B8; the other octaves by halving.
const TOP: [u32; 12] = [418_601, 443_492, 469_864, 497_803, 527_404, 558_765, 591_991, 627_193, 664_488, 704_000, 745_862, 790_213];

/// A note's pitch in hundredths of a hertz.
pub fn centihertz(pitch: u8) -> u32 {
    let down = 9 - (pitch as u32 / 12).min(9);
    (TOP[pitch as usize % 12] + (1 << down >> 1)) >> down
}

/// The tone a beeper plays for a note.
pub fn hertz(pitch: u8) -> u32 {
    let mut f = (centihertz(pitch) + 50) / 100;
    while f < LOWEST {
        f *= 2;
    }
    f
}

/// The click for each drum.
pub fn click(drum: u8) -> u32 {
    [220, 1500, 7000, 5200, 2400, 420][drum as usize % 6]
}

/// What sounds at `ms` of `events` (by start, as `time::events`): the tone (None: silence) and
/// until when at most.
pub fn tone(song: &Song, events: &[Event], ms: u32) -> (Option<u32>, u32) {
    let mut until = ms + 1000;
    let mut notes: Vec<(u8, u8)> = Vec::new();
    let mut drum = None;
    for e in events {
        let on = at(song, e.on, MS);
        if on > ms {
            until = until.min(on);
            break;
        }
        if e.part as usize == DRUMS {
            if ms < on + CLICK {
                drum = Some((click(e.pitch), on + CLICK));
            }
            continue;
        }
        let end = at(song, e.off, MS);
        let off = end.saturating_sub(GAP).max(on + (end - on) / 2);
        if ms < off {
            until = until.min(off);
            if !notes.iter().any(|n| n.1 == e.pitch) {
                notes.push((e.part, e.pitch));
            }
        }
    }
    if let Some((hz, end)) = drum {
        return (Some(hz), until.min(end));
    }
    match notes.len() {
        0 => (None, until),
        1 => (Some(hertz(notes[0].1)), until),
        n => {
            // the part first in the list is the tune: it takes every other turn
            notes.sort_by_key(|n| (n.0, n.1));
            let turn = (ms / TURN) as usize;
            let lead = notes[0].0 == 0 && n > 2;
            let k = if !lead {
                turn % n
            } else if turn % 2 == 0 {
                0
            } else {
                1 + turn / 2 % (n - 1)
            };
            (Some(hertz(notes[k].1)), until.min((ms / TURN + 1) * TURN))
        }
    }
}
