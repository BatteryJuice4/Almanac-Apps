//! Tuner: the note that sounds, and how far it is off, by the microphone (pda.h revision 39).
//!
//! Any note, or the strings of an instrument: the nearest string is meant, unless one is
//! tapped. The A can be set (430 to 450 Hz). While it hears something Auto-off waits; after
//! five silent minutes no longer. The choices are kept in the app's `state.txt`:
//! `tuning a4 flats`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::{fs, mic, AlertKind, App, Color, Error, Event, Feature, Font};

use tones::pitch::{cents, full_name, nearest, note, pitch, Steady, TUNINGS, WINDOW};

const P_TUNING: u16 = 1;
const S_A4: u16 = 2;
const C_FLATS: u16 = 3;
const B_GO: u16 = 4;
const L_A4: u16 = 5;
const L_STATUS: u16 = 6;
const M_ABOUT: u16 = 1;

/// New samples between two looks.
const STEP: usize = 1024;
/// Within this many cents it says "In tune".
const GOOD: f32 = 3.0;
const FORGET_MS: u32 = 1500;
const SLEEPY_MS: u32 = 5 * 60_000;

const NOTE_Y: i32 = 48;
const SCALE_Y: i32 = 104;
const STRINGS_Y: i32 = 158;

#[derive(Clone, Copy, PartialEq)]
struct Reading {
    midi: i32,
    cents: f32,
    hz: f32,
}

struct Tuner {
    tuning: usize,
    a4: i32,
    flats: bool,
    /// The string tapped.
    held: Option<usize>,
    listening: bool,
    /// The first look waits for the screen.
    begun: bool,
    sound: Vec<i16>,
    fresh: usize,
    steady: Steady,
    reading: Option<Reading>,
    heard_at: u32,
}

impl Tuner {
    fn strings(&self) -> &'static [i32] {
        TUNINGS[self.tuning].1
    }

    fn status(&self, text: &str) {
        let _ = ctl::set_text(L_STATUS, text);
        ctl::draw(L_STATUS);
    }

    fn listen(&mut self, on: bool) {
        if on {
            match mic::open() {
                Ok(()) => self.status("Play one note."),
                Err(e) => {
                    self.listening = false;
                    self.status(match e {
                        Error::Denied => "Not allowed: see the app's Info.",
                        Error::NotFound => "There is no microphone.",
                        _ => "The microphone can't be used.",
                    });
                    return;
                }
            }
            self.sound.clear();
            self.fresh = 0;
            self.heard_at = pda::time::millis();
        } else {
            mic::close();
            self.status("");
        }
        self.listening = on;
        pda::stay_awake(on);
        let _ = ctl::set_text(B_GO, if on { "Stop" } else { "Listen" });
        ctl::draw(B_GO);
        self.forget();
    }

    fn forget(&mut self) {
        self.steady.clear();
        if self.reading.take().is_some() {
            self.draw();
        }
    }

    fn hear(&mut self) {
        let mut b = [0i16; 1024];
        loop {
            let n = mic::read(&mut b);
            self.sound.extend_from_slice(&b[..n]);
            self.fresh += n;
            if n < b.len() {
                break;
            }
        }
        if self.sound.len() > WINDOW {
            self.sound.drain(..self.sound.len() - WINDOW);
        }
        if self.sound.len() < WINDOW || self.fresh < STEP {
            return;
        }
        self.fresh = 0;
        let now = pda::time::millis();
        let Some(hz) = pitch(&self.sound) else {
            let quiet = now.wrapping_sub(self.heard_at);
            if quiet > FORGET_MS {
                self.forget();
            }
            if quiet > SLEEPY_MS {
                pda::stay_awake(false);
            }
            return;
        };
        self.heard_at = now;
        pda::stay_awake(true);
        let hz = self.steady.add(hz);
        self.set(hz);
    }

    fn set(&mut self, hz: f32) {
        let a4 = self.a4 as f32;
        let s = self.strings();
        let r = match self.held.or_else(|| nearest(hz, s, a4)) {
            Some(i) => Reading { midi: s[i], cents: cents(hz, s[i], a4), hz },
            None => {
                let n = note(hz, a4);
                Reading { midi: n.midi, cents: n.cents, hz }
            }
        };
        self.reading = Some(r);
        self.draw();
    }

    // ---- Drawing ----

    fn center(f: Font, y: i32, text: &str, c: Color) {
        let w = pda::text_width(f, text);
        pda::text(f, (pda::screen().width - w) / 2, y, text, c);
    }

    fn draw(&self) {
        let w = pda::screen().width;
        pda::fill_rect(0, NOTE_Y, w, STRINGS_Y + 26 - NOTE_Y, Color::BG);
        let mid = w / 2;
        let half = 100;
        if let Some(r) = &self.reading {
            Self::center(Font::Large, NOTE_Y, &full_name(r.midi, self.flats), Color::TEXT);
            let c = round(r.cents);
            let say = if r.cents.abs() <= GOOD {
                "In tune".to_string()
            } else if c.abs() > 999 {
                String::from(if c < 0 { "Much too low" } else { "Much too high" })
            } else {
                format!("{} by {} cents", if c < 0 { "Too low" } else { "Too high" }, c.abs())
            };
            Self::center(Font::Bold, NOTE_Y + 26, &say, Color::TEXT);
            let tenths = round(r.hz * 10.0);
            let hz = format!("{}.{} Hz", tenths / 10, tenths % 10);
            pda::text(Font::Small, w - 8 - pda::text_width(Font::Small, &hz), NOTE_Y + 2, &hz, Color::TEXT);
        } else {
            Self::center(Font::Large, NOTE_Y, "-", Color::TEXT);
        }
        // the scale: a tick for every 10 cents, the middle one the note
        let y = SCALE_Y;
        pda::line(mid - half, y + 20, mid + half, y + 20, Color::FRAME);
        for i in -5..=5 {
            let h = if i == 0 { 14 } else if i == 5 || i == -5 { 10 } else { 6 };
            pda::line(mid + i * 20, y + 20, mid + i * 20, y + 20 + h, Color::FRAME);
        }
        for (t, x) in [("-50", mid - half), ("0", mid), ("+50", mid + half)] {
            pda::text(Font::Small, x - pda::text_width(Font::Small, t) / 2, y + 34, t, Color::TEXT);
        }
        if let Some(r) = &self.reading {
            let x = mid + (r.cents.clamp(-50.0, 50.0) * 2.0) as i32;
            if r.cents.abs() <= GOOD {
                pda::fill_rect(mid - 12, y + 2, 25, 16, if pda::color_mode() { Color::GREEN } else { Color::ACCENT });
            } else {
                for i in 0..12 {
                    pda::line(x - (11 - i) / 2, y + 7 + i, x + (11 - i) / 2, y + 7 + i, Color::ACCENT);
                }
            }
        }
        self.draw_strings();
    }

    fn string_rect(&self, i: usize) -> Rect {
        let n = self.strings().len() as i32;
        let step = 38;
        Rect::new((pda::screen().width - step * n) / 2 + step * i as i32 + 2, STRINGS_Y, step - 4, 22)
    }

    fn draw_strings(&self) {
        let all: Vec<_> = (0..self.strings().len()).map(|i| self.string_rect(i)).map(|r| pda::spots::Spot::new(r.x, r.y, r.w, r.h)).collect();
        pda::spots::show(&all);
        for (i, m) in self.strings().iter().enumerate() {
            let r = self.string_rect(i);
            let on = self.held == Some(i);
            let near = self.held.is_none() && self.reading.is_some_and(|r| r.midi == *m);
            let ink = if on || near {
                pda::fill_round_rect(r.x, r.y, r.w, r.h, 4, Color::SELECT_BG);
                Color::SELECT_TEXT
            } else {
                pda::round_rect(r.x, r.y, r.w, r.h, 4, Color::FRAME);
                Color::TEXT
            };
            let t = full_name(*m, self.flats);
            let x = r.x + (r.w - pda::text_width(Font::Std, &t)) / 2;
            pda::text(Font::Std, x, r.y + (r.h - Font::Std.height()) / 2, &t, ink);
        }
    }
}

fn round(v: f32) -> i32 {
    (if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i32
}

impl App for Tuner {
    fn start() -> Self {
        let text = fs::read_to_string("state.txt").unwrap_or_default();
        let mut v = text.split_whitespace().map(|n| n.parse::<i32>().unwrap_or(-1));
        let mut get = |lo: i32, hi: i32, or: i32| v.next().filter(|n| (lo..=hi).contains(n)).unwrap_or(or);
        let t = Tuner {
            tuning: get(0, TUNINGS.len() as i32 - 1, 0) as usize,
            a4: get(430, 450, 440),
            flats: get(0, 1, 0) == 1,
            held: None,
            listening: false,
            begun: false,
            sound: Vec::with_capacity(2 * WINDOW),
            fresh: 0,
            steady: Steady::default(),
            reading: None,
            heard_at: 0,
        };
        let _ = pda::menu::add("Options", M_ABOUT, "About Tuner", None);
        pda::title("Tuner");
        let s = pda::screen();
        let fh = Font::Std.height();
        let _ = ctl::add(P_TUNING, Kind::Popup, Rect::new(4, 24, 90, fh), "", 0);
        let _ = ctl::set_items(P_TUNING, &TUNINGS.iter().map(|t| t.0).collect::<Vec<_>>());
        let _ = ctl::set_value(P_TUNING, t.tuning as i32);
        let _ = ctl::add(L_A4, Kind::Label, Rect::new(s.width - 134, 24, 56, fh), "A4 (Hz):", flags::RIGHT);
        let _ = ctl::add(S_A4, Kind::Stepper, Rect::new(s.width - 74, 23, 70, fh + 2), "", 0);
        let _ = ctl::set_range(S_A4, 430, 450, 1);
        let _ = ctl::set_value(S_A4, t.a4);
        let _ = ctl::set_style(S_A4, style::STEPPER_INLINE);
        let by = s.height - 24;
        let _ = ctl::add(L_STATUS, Kind::Label, Rect::new(8, by - 24, s.width - 16, fh), "", flags::CENTER);
        let _ = ctl::add(B_GO, Kind::Button, Rect::new(8, by, 70, 20), "Listen", 0);
        let _ = ctl::add(C_FLATS, Kind::Check, Rect::new(94, by + 2, 140, fh), "Flats (Bb, not A#)", 0);
        let _ = ctl::set_value(C_FLATS, t.flats as i32);
        pda::form_draw();
        t.draw();
        pda::set_timer(Some(10));
        t
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Timer if !self.begun => {
                self.begun = true;
                self.listen(true);
            }
            Event::Redraw => self.draw(),
            Event::Mic(Ok(_)) => self.hear(),
            Event::Mic(Err(_)) => {
                self.listen(false);
                self.status("The microphone is gone.");
            }
            Event::Feature { feature: Feature::Microphone, source: Some(_) } if self.begun && !self.listening => {
                self.listen(true)
            }
            Event::PenDown { x, y } => {
                let hit = (0..self.strings().len()).find(|i| {
                    let r = self.string_rect(*i);
                    (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
                });
                if let Some(i) = hit {
                    self.held = if self.held == Some(i) { None } else { Some(i) };
                    match self.reading {
                        Some(r) => self.set(r.hz),
                        None => self.draw(),
                    }
                }
            }
            Event::Control { id, value, .. } => {
                match id {
                    P_TUNING => {
                        self.tuning = value.clamp(0, TUNINGS.len() as i32 - 1) as usize;
                        self.held = None;
                    }
                    S_A4 => self.a4 = value.clamp(430, 450),
                    C_FLATS => self.flats = value != 0,
                    B_GO => return self.listen(!self.listening),
                    _ => return,
                }
                match self.reading {
                    Some(r) => self.set(r.hz),
                    None => self.draw(),
                }
            }
            Event::Menu(M_ABOUT) => {
                pda::alert(
                    AlertKind::Info,
                    "About Tuner",
                    "Tuner 1.0\n\nPlay one string at a time. The string nearest to the sound is shown; choose a string to keep to it, for one that is far out. While it hears something the Almanac stays on.",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        let _ = fs::write("state.txt", format!("{} {} {}\n", self.tuning, self.a4, self.flats as u8));
    }
}

pda::app!(Tuner);
