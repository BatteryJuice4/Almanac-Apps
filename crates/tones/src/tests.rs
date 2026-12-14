use crate::beat::*;
use crate::pitch::*;
use alloc::vec::Vec;

/// A string's sound: overtones (amplitudes from the 1st), noise and a start in the wave.
fn sound(hz: f32, parts: &[f32], noise: f32, size: f32) -> Vec<i16> {
    let mut seed = 12345u32;
    (0..WINDOW)
        .map(|i| {
            let t = i as f64 / RATE as f64 + 0.0123;
            let mut v = 0.0;
            for (k, a) in parts.iter().enumerate() {
                v += *a as f64 * libm::sin(2.0 * core::f64::consts::PI * hz as f64 * (k + 1) as f64 * t);
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let r = (seed >> 16) as f64 / 32768.0 - 1.0;
            ((v + noise as f64 * r) * size as f64) as i16
        })
        .collect()
}

fn off(got: f32, want: f32) -> f32 {
    libm::fabsf(1200.0 * libm::log2f(got / want))
}

#[test]
fn pitches() {
    for midi in 28..=90 {
        let f = hz(midi, 440.0) * 1.003;
        for (parts, noise) in [
            (&[1.0f32][..], 0.0f32),
            (&[0.6, 0.3, 0.1], 0.02),
            (&[0.2, 0.5, 0.3, 0.2], 0.05), // a guitar's low string: the octave is louder
            (&[0.0, 0.5, 0.4, 0.3], 0.02), // a small microphone hears nothing of the lowest
        ] {
            let got = pitch(&sound(f, parts, noise, 4000.0)).unwrap_or_else(|| panic!("{} Hz: nothing", f));
            assert!(off(got, f) < 2.0, "{} Hz: {} ({} cents)", f, got, off(got, f));
        }
    }
}

#[test]
fn no_pitch() {
    assert_eq!(pitch(&[0; WINDOW]), None);
    assert_eq!(pitch(&[900; WINDOW]), None);
    assert_eq!(pitch(&sound(440.0, &[1.0], 0.0, 40.0)), None); // too quiet
    assert_eq!(pitch(&sound(440.0, &[0.0], 1.0, 4000.0)), None); // noise
    assert_eq!(pitch(&[1; 100]), None);
}

#[test]
fn notes() {
    let n = note(440.0, 440.0);
    assert!(n.midi == 69 && n.cents.abs() < 0.01);
    let n = note(440.0, 442.0);
    assert!(n.midi == 69 && (n.cents + 7.85).abs() < 0.05);
    assert_eq!((full_name(69, false), full_name(40, false), full_name(61, true), full_name(60, false)), ("A4".into(), "E2".into(), "Db4".into(), "C4".into()));
    assert!((hz(40, 440.0) - 82.407).abs() < 0.01);
    let guitar = TUNINGS[1].1;
    assert_eq!((nearest(80.0, guitar, 440.0), nearest(200.0, guitar, 440.0)), (Some(0), Some(3)));
    assert_eq!(nearest(80.0, &[], 440.0), None);
}

#[test]
fn steady() {
    let mut s = Steady::default();
    for _ in 0..5 {
        s.add(110.0);
    }
    assert_eq!(s.add(110.4), 110.0);
    s.add(330.0); // the next string
    assert_eq!(s.add(330.2), 330.0);
    assert_eq!(s.add(330.4), 330.2);
}

#[test]
fn ticks() {
    let mut b = Beats::new(120, 4, 1, 1000);
    let mut seen = Vec::new();
    let mut now = 1000;
    for _ in 0..6 {
        let (t, wait) = b.tick(now);
        seen.push(t.unwrap().beat);
        assert_eq!(wait, 500);
        now += wait;
    }
    assert_eq!(seen, [0, 1, 2, 3, 0, 1]);
    // late by 30 ms: the next is on time again
    let (t, wait) = b.tick(now + 30);
    assert_eq!((t.unwrap(), wait), (Tick { beat: 2, part: 0, late: 30 }, 470));
    assert_eq!(b.tick(now + 31).0, None);
    // three missed: they are left out, the bar goes on
    let (t, wait) = b.tick(now + 2010);
    assert_eq!((t.unwrap().beat, wait), (2, 490));
    // another tempo from the last tick on
    b.set_bpm(60);
    assert_eq!(b.tick(now + 2500).0, None);
    assert_eq!(b.tick(now + 3000).0.unwrap().beat, 3);
    // no drift: 100 in a minute is 600 ms, 90 is 666.67
    let mut b = Beats::new(90, 3, 2, u32::MAX - 5000); // and the clock wraps
    let (mut now, mut n) = (u32::MAX - 5000, 0);
    while n < 1800 {
        let (t, wait) = b.tick(now);
        assert!(t.is_some());
        n += 1;
        now = now.wrapping_add(wait);
    }
    assert_eq!(now.wrapping_sub(u32::MAX - 5000), 600_000);
}

#[test]
fn tapping() {
    let mut t = Taps::default();
    assert_eq!(t.tap(0), None);
    assert_eq!(t.tap(500), Some(120));
    assert_eq!(t.tap(1010), Some(119));
    assert_eq!(t.tap(1500), Some(120));
    assert_eq!(t.tap(9000), None); // again
    assert_eq!(t.tap(9001), Some(BPM_MAX));
    assert_eq!((word(60), word(120), word(250)), ("Adagio", "Allegro", "Prestissimo"));
}
