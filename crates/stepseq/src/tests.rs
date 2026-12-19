use crate::buzz::{centihertz, hertz, tone};
use crate::extra::{example, rhythms, set_rhythm, typed};
use crate::midi::to_midi;
use crate::song::*;
use crate::synth::{wav_header, Render, RATE};
use crate::time::*;
extern crate std;
use std::vec;
use std::vec::Vec;

fn n(step: u8, len: u8, pitch: u8) -> Note {
    Note { step, len, pitch }
}

fn all(mut r: Render, part: usize) -> Vec<i16> {
    let mut v = Vec::new();
    let mut buf = vec![0i16; part];
    loop {
        match r.fill(&mut buf) {
            0 => return v,
            k => v.extend(&buf[..k]),
        }
    }
}

/// The energy at `hz` (Goertzel), for checking pitches.
fn energy(v: &[i16], hz: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * hz / RATE as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for &x in v {
        let c = x as f64 + 2.0 * w.cos() * a - b;
        b = a;
        a = c;
    }
    (a * a + b * b - 2.0 * w.cos() * a * b).sqrt() / v.len() as f64
}

#[test]
fn names() {
    for p in LOW..=HIGH {
        assert_eq!(parse_note(&note_name(p)), Some(p));
    }
    assert_eq!((note_name(60).as_str(), parse_note("Bb4"), parse_note("a4")), ("C4", Some(70), Some(69)));
    for bad in ["", "H4", "C", "C9", "C1", "C#", "4", "é4", "C-1"] {
        assert_eq!(parse_note(bad), None, "{bad}");
    }
    assert_eq!(typed('a'), Some(0));
    assert_eq!(typed('K'), Some(12));
    assert_eq!(typed('y'), Some(8));
    assert_eq!(typed('z'), None);
}

#[test]
fn editing() {
    let mut s = Song::new("x");
    assert!(s.put(0, LEAD, n(2, 4, 60)));
    assert_eq!(s.at(0, LEAD, 5, 60), Some(0));
    assert_eq!(s.at(0, LEAD, 6, 60), None);
    assert!(s.put(0, LEAD, n(4, 20, 60))); // ends the first, and is cut at the bar's end
    assert_eq!(s.patterns[0].notes[LEAD], [n(2, 2, 60), n(4, 12, 60)]);
    assert!(s.put(0, LEAD, n(0, 16, 60))); // swallows both
    assert!(s.put(0, LEAD, n(0, 1, 64)));
    assert_eq!(s.patterns[0].notes[LEAD], [n(0, 16, 60), n(0, 1, 64)]);
    assert!(!s.put(0, LEAD, n(16, 1, 60)) && !s.put(0, LEAD, n(0, 1, 20)) && !s.put(0, DRUMS, n(0, 1, 6)));
    assert!(!s.transpose(0, LEAD, 40) && s.transpose(0, LEAD, -12));
    assert_eq!(s.patterns[0].notes[LEAD][0].pitch, 48);
    for p in LOW..=HIGH {
        for step in 0..16 {
            s.put(1, CHORDS, n(step, 1, p));
        }
    }
    assert_eq!(s.patterns[1].notes[CHORDS].len(), MAX_NOTES);
}

#[test]
fn files() {
    let s = example();
    assert!(s.other.is_empty(), "{:?}", s.other);
    assert_eq!(s.order.len(), 8);
    assert_eq!(Song::parse(&s.to_text()).unwrap(), s);
    // what can't be read is kept, whole lines at a time
    let t = "tune 1\r\ntitle A\nsteps 12\ntempo 900\nA lead C5@1+2 X@3\nA lead C5@13\ncolor red\nB drums kick@1 gong@2\norder A Z\n";
    let s = Song::parse(t).unwrap();
    assert_eq!((s.bpm, s.steps, s.order.as_slice()), (100, 12, &[0u8][..]));
    assert_eq!(s.other, ["tempo 900", "A lead C5@1+2 X@3", "color red", "B drums kick@1 gong@2", "order A Z"]);
    assert_eq!(s.patterns[0].notes[LEAD], [n(12, 1, 72)]); // past the bar: kept, not played
    assert!(events(&s, What::Pattern(0), 1).is_empty());
    assert_eq!(Song::parse(&s.to_text()).unwrap(), s);
    assert!(Song::parse("").is_none() && Song::parse("tune 2\n").is_none());
    let none = |_: &str| false;
    assert_eq!(file_name("Ode to Joy!", ".tune", &none), "Ode_to_Joy.tune");
    assert_eq!(file_name("Été", ".tune", &none), "t.tune");
    assert_eq!(file_name("  ", ".tune", &none), "tune.tune");
    let long = file_name(&"a".repeat(60), ".tune", &|f| !f.contains("-3"));
    assert!(long.len() == 31 && long.ends_with("-3.tune"));
}

#[test]
fn timing() {
    let mut s = Song::new("x");
    s.bpm = 120;
    assert_eq!((at(&s, 1, MS), at(&s, 16, MS), at(&s, 16 * 64, MS)), (125, 2000, 128_000));
    s.bpm = 97;
    s.swing = 2;
    for ms in 0..20_000 {
        let (k, next) = step_at(&s, ms);
        assert!(at(&s, k, MS) <= ms && ms < next && next == at(&s, k + 1, MS));
    }
    s.swing = 0;
    s.bpm = 120;
    assert_eq!(quantize(&s, 130, 380), (1, 2));
    assert_eq!(quantize(&s, 1990, 2010), (0, 1)); // just before the bar: its first step
    assert_eq!(quantize(&s, 2240, 2245), (2, 1));
    s.put(0, LEAD, n(14, 2, 60));
    s.put(0, BASS, n(0, 4, 40));
    s.order = vec![0, 1, 0];
    let e = events(&s, What::Tune(0), 1);
    assert_eq!(e.iter().map(|e| (e.on, e.off)).collect::<Vec<_>>(), [(0, 4), (14, 16), (32, 36), (46, 48)]);
    s.parts[BASS].volume = 0;
    assert_eq!(events(&s, What::Tune(1), 1).len(), 1);
    assert_eq!(events(&s, What::Pattern(0), 3).len(), 3);
}

#[test]
fn pitches() {
    assert_eq!((centihertz(69), centihertz(60), centihertz(36)), (44_000, 26_163, 6_541));
    assert_eq!((hertz(69), hertz(36)), (440, 260));
    for p in LOW..=HIGH {
        let want = 440.0 * 2f64.powf((p as f64 - 69.0) / 12.0);
        assert!((centihertz(p) as f64 / 100.0 / want - 1.0).abs() < 1e-3, "{p}");
    }
    // every sound sounds its note, and not its neighbours
    for (sound, name) in SOUNDS {
        for p in [40u8, 57, 69, 84, 96] {
            let mut s = Song::new("x");
            s.parts[LEAD].sound = sound;
            let v = all(Render::note(&s, LEAD, p, 500), 500);
            let f = centihertz(p) as f64 / 100.0;
            let part = &v[800..6400];
            let here = energy(part, f);
            assert!(here > 250.0, "{name} {p}: {here}");
            for other in [f * 1.0595, f / 1.0595] {
                assert!(energy(part, other) < here * 0.35, "{name} {p}");
            }
        }
    }
}

#[test]
fn rendering() {
    let s = example();
    let v = all(Render::new(&s, What::Tune(0), 1), 1000);
    assert!(v == all(Render::new(&s, What::Tune(0), 1), 4096)); // the parts' size doesn't matter
    let end = at(&s, 128, RATE as u64 * 60) as usize;
    assert_eq!(v.len(), end + RATE as usize * 7 / 10);
    let peak = v.iter().map(|x| x.unsigned_abs()).max().unwrap();
    assert!((9_000..32_000).contains(&peak), "{peak}");
    assert!(v[v.len() - 200..].iter().all(|x| x.abs() < 150), "faded out");
    // no clicks: a jump bigger than the drums' hiss would be one
    assert!(v.windows(2).all(|w| (w[0] as i32 - w[1] as i32).abs() < 14_000));
    let once = all(Render::new(&s, What::Pattern(0), 1), 1000).len();
    assert_eq!(all(Render::new(&s, What::Pattern(0), 4), 1000).len(), at(&s, 64, RATE as u64 * 60) as usize);
    assert_eq!(once, at(&s, 16, RATE as u64 * 60) as usize);
    // everything at once, loud: pressed down, never wrapped round
    let mut s = Song::new("x");
    for p in 0..12 {
        s.put(0, LEAD, n(0, 16, 60 + p));
        s.put(0, CHORDS, n(0, 16, 48 + p));
    }
    (0..6).for_each(|d| assert!(s.put(0, DRUMS, n(0, 1, d))));
    let v = all(Render::new(&s, What::Pattern(0), 1), 1000);
    assert!(v.iter().any(|x| x.abs() > 18_000) && v.windows(2).all(|w| (w[0] as i32 - w[1] as i32).abs() < 45_000));
    let h = wav_header(10);
    assert_eq!((&h[..4], h[40], h[4]), (&b"RIFF"[..], 20, 56));
}

#[test]
fn drums() {
    for d in 0..6 {
        let s = Song::new("x");
        let v = all(Render::note(&s, DRUMS, d, 400), 333);
        let loud = v[..800].iter().map(|x| x.unsigned_abs()).max().unwrap();
        assert!(loud > 2500, "{d}: {loud}");
        assert!(v[v.len() - 100..].iter().all(|x| x.abs() < 1500), "{d}");
    }
    for steps in [12, 16] {
        for r in rhythms(steps) {
            let mut s = Song::new("x");
            s.steps = steps;
            set_rhythm(&mut s, 0, r);
            let want: usize = r.2.iter().map(|l| l.matches('x').count()).sum();
            assert_eq!(s.patterns[0].notes[DRUMS].len(), want, "{}", r.0);
            assert!(r.2.iter().all(|l| l.is_empty() || l.len() == steps as usize), "{}", r.0);
        }
    }
}

#[test]
fn beeper() {
    let mut s = Song::new("x");
    s.bpm = 120;
    s.put(0, LEAD, n(0, 4, 69));
    s.put(0, DRUMS, n(4, 1, 0));
    let e = events(&s, What::Pattern(0), 1);
    assert_eq!(tone(&s, &e, 0), (Some(440), 486));
    assert_eq!(tone(&s, &e, 486), (None, 500));
    assert_eq!(tone(&s, &e, 500), (Some(220), 518));
    assert_eq!(tone(&s, &e, 518), (None, 1518));
    s.put(0, CHORDS, n(0, 4, 72));
    s.put(0, CHORDS, n(0, 4, 76));
    let e = events(&s, What::Pattern(0), 1);
    let mut ms = 0;
    let mut heard = Vec::new();
    while ms < 486 {
        let (hz, until) = tone(&s, &e, ms);
        assert!(until > ms);
        heard.push(hz.unwrap());
        ms = until;
    }
    assert_eq!(heard[..4], [440, 523, 440, 659]); // the tune every other turn
}

#[test]
fn midi() {
    let mut s = Song::new("Hi");
    s.bpm = 120;
    s.put(0, LEAD, n(0, 4, 60));
    s.put(0, LEAD, n(4, 4, 60));
    s.put(0, DRUMS, n(0, 1, 1));
    let m = to_midi(&s);
    assert_eq!(&m[..14], b"MThd\0\0\0\x06\0\0\0\x01\0\x60");
    assert_eq!(u32::from_be_bytes([m[18], m[19], m[20], m[21]]) as usize, m.len() - 22);
    let tail = &m[22 + 6 + 7 + 8 + 9..];
    assert_eq!(
        tail,
        [0, 0x90, 60, 110, 0, 0x99, 38, 110, 24, 0x89, 38, 0, 72, 0x80, 60, 0, 0, 0x90, 60, 110, 96, 0x80, 60, 0, 0x81, 0x40, 0xff, 0x2f, 0]
    );
}

/// `WAV=/path/out.wav cargo test --release wav_out`: the example as a file, to listen to.
#[test]
fn wav_out() {
    let Ok(path) = std::env::var("WAV") else { return };
    let v = all(Render::new(&example(), What::Tune(0), 1), 4096);
    let mut f = wav_header(v.len() as u32).to_vec();
    v.iter().for_each(|x| f.extend(x.to_le_bytes()));
    std::fs::write(path, f).unwrap();
}
