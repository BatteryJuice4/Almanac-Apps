//! Metronome: a steady beat, heard from the buzzer and seen as a row of squares.
//!
//! The tempo by slider, buttons, the Up and Down buttons, or tapping it; beats in a bar, a
//! beat in parts, the first beat higher. While it runs Auto-off waits (pda.h revision 39).
//! The choices are kept in the app's `state.txt`: `bpm beats parts accent`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::ToString;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::{fs, AlertKind, App, Color, Event, Font, Key};

use tones::beat::{word, Beats, Taps, BPM_MAX, BPM_MIN};

const DIGITS: u16 = 1;
const WORD: u16 = 2;
const LESS: u16 = 3;
const MORE: u16 = 4;
const SLIDER: u16 = 5;
const P_BEATS: u16 = 6;
const P_PARTS: u16 = 7;
const C_ACCENT: u16 = 8;
const B_GO: u16 = 9;
const B_TAP: u16 = 10;
const L_BEATS: u16 = 11;
const L_PARTS: u16 = 12;

const M_ABOUT: u16 = 1;

const MAX_BEATS: u32 = 12;
const ROW_Y: i32 = 24;
const ROW_H: i32 = 24;
/// A beat later than this (a dialog was open) is shown, not heard.
const LATE: u32 = 80;

struct Metronome {
    bpm: u32,
    beats: u32,
    parts: u32,
    accent: bool,
    run: Option<Beats>,
    /// The beat shown dark.
    lit: Option<u32>,
    taps: Taps,
}

impl Metronome {
    fn square(&self, beat: u32) {
        let w = pda::screen().width;
        let step = ((w - 16) / self.beats as i32).min(40);
        let x = (w - step * self.beats as i32) / 2 + step * beat as i32 + 2;
        let side = step - 4;
        pda::fill_rect(x, ROW_Y, side, ROW_H, Color::BG);
        let first = self.accent && beat == 0 && self.beats > 1;
        let (y, h) = if first { (ROW_Y, ROW_H) } else { (ROW_Y + 5, ROW_H - 10) };
        if self.lit == Some(beat) {
            pda::fill_rect(x, y, side, h, Color::ACCENT);
        } else {
            pda::rect(x, y, side, h, Color::TEXT);
        }
    }

    fn squares(&self) {
        pda::fill_rect(0, ROW_Y, pda::screen().width, ROW_H, Color::BG);
        for b in 0..self.beats {
            self.square(b);
        }
    }

    fn light(&mut self, beat: Option<u32>) {
        let was = core::mem::replace(&mut self.lit, beat);
        if was != beat {
            for b in [was, beat].into_iter().flatten().filter(|b| *b < self.beats) {
                self.square(b);
            }
        }
    }

    fn set_bpm(&mut self, bpm: u32) {
        self.bpm = bpm.clamp(BPM_MIN, BPM_MAX);
        let _ = ctl::set_text(DIGITS, &self.bpm.to_string());
        let _ = ctl::set_text(WORD, word(self.bpm));
        let _ = ctl::set_value(SLIDER, self.bpm as i32);
        for id in [DIGITS, WORD, SLIDER] {
            ctl::draw(id);
        }
        if let Some(r) = &mut self.run {
            r.set_bpm(self.bpm);
            self.tick();
        }
    }

    fn go(&mut self, on: bool) {
        self.run = on.then(|| Beats::new(self.bpm, self.beats, self.parts, pda::time::millis()));
        pda::stay_awake(on); // it is heard, not touched
        let _ = ctl::set_text(B_GO, if on { "Stop" } else { "Start" });
        ctl::draw(B_GO);
        self.light(None);
        if on {
            self.tick();
        } else {
            pda::set_timer(None);
        }
    }

    fn tick(&mut self) {
        let Some(r) = &mut self.run else { return };
        let (tick, wait) = r.tick(pda::time::millis());
        pda::set_timer(Some(wait.max(1)));
        let Some(t) = tick else { return };
        if t.late < LATE {
            // the first beat high, the others lower, the parts of a beat short and low
            match (t.part, t.beat) {
                (0, 0) if self.accent && self.beats > 1 => pda::beep(3000, 30),
                (0, _) => pda::beep(2000, 25),
                _ => pda::beep(1300, 12),
            }
        }
        if self.beats == 1 {
            self.light((t.part == 0 && self.lit.is_none()).then_some(0)); // one square blinks
        } else {
            self.light(Some(t.beat));
        }
    }

    fn save(&self) {
        let _ = fs::write("state.txt", format!("{} {} {} {}\n", self.bpm, self.beats, self.parts, self.accent as u8));
    }
}

impl App for Metronome {
    fn start() -> Self {
        let text = fs::read_to_string("state.txt").unwrap_or_default();
        let mut v = text.split_whitespace().map(|n| n.parse::<u32>().unwrap_or(0));
        let mut get = |lo: u32, hi: u32, or: u32| v.next().filter(|n| (lo..=hi).contains(n)).unwrap_or(or);
        let m = Metronome {
            bpm: get(BPM_MIN, BPM_MAX, 100),
            beats: get(1, MAX_BEATS, 4),
            parts: get(1, 4, 1),
            accent: get(0, 1, 1) == 1,
            run: None,
            lit: None,
            taps: Taps::default(),
        };
        let _ = pda::menu::add("Options", M_ABOUT, "About Metronome", None);
        pda::title("Metronome");
        let s = pda::screen();
        let fh = Font::Std.height();
        let _ = ctl::add(DIGITS, Kind::Label, Rect::new(60, 56, s.width - 120, 44), &m.bpm.to_string(), flags::CENTER);
        let _ = ctl::set_style(DIGITS, style::LABEL_DIGITS);
        let _ = ctl::add(WORD, Kind::Label, Rect::new(40, 104, s.width - 80, fh + 2), word(m.bpm), flags::CENTER);
        let _ = ctl::set_font(WORD, Font::Bold);
        let y = 128;
        let _ = ctl::add(LESS, Kind::Repeat, Rect::new(6, y, 22, 20), "-", 0);
        let _ = ctl::add(MORE, Kind::Repeat, Rect::new(s.width - 28, y, 22, 20), "+", 0);
        let _ = ctl::add(SLIDER, Kind::Slider, Rect::new(34, y, s.width - 68, 20), "", 0);
        let _ = ctl::set_range(SLIDER, BPM_MIN as i32, BPM_MAX as i32, 1);
        let _ = ctl::set_value(SLIDER, m.bpm as i32);
        let y = 158;
        let _ = ctl::add(L_BEATS, Kind::Label, Rect::new(8, y, 64, fh), "In a bar:", 0);
        let _ = ctl::add(P_BEATS, Kind::Popup, Rect::new(74, y, 40, fh), "", 0);
        let _ = ctl::set_items(P_BEATS, &(1..=MAX_BEATS).map(|n| n.to_string()).collect::<alloc::vec::Vec<_>>());
        let _ = ctl::set_value(P_BEATS, m.beats as i32 - 1);
        let _ = ctl::add(L_PARTS, Kind::Label, Rect::new(134, y, 62, fh), "Each beat:", 0);
        let _ = ctl::add(P_PARTS, Kind::Popup, Rect::new(198, y, 38, fh), "", 0);
        let _ = ctl::set_items(P_PARTS, &["1", "2", "3", "4"]);
        let _ = ctl::set_value(P_PARTS, m.parts as i32 - 1);
        let _ = ctl::add(C_ACCENT, Kind::Check, Rect::new(8, y + 22, 180, fh), "Higher first beat", 0);
        let _ = ctl::set_value(C_ACCENT, m.accent as i32);
        let by = s.height - 28;
        let _ = ctl::add(B_GO, Kind::Button, Rect::new(8, by, 108, 22), "Start", 0);
        let _ = ctl::set_style(B_GO, style::BUTTON_DEFAULT);
        let _ = ctl::add(B_TAP, Kind::Button, Rect::new(124, by, 108, 22), "Tap the Beat", 0);
        pda::form_draw();
        m.squares();
        m
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Timer => self.tick(),
            Event::Redraw => self.squares(),
            Event::KeyDown(Key::Up) => self.set_bpm(self.bpm + 1),
            Event::KeyDown(Key::Down) => self.set_bpm(self.bpm - 1),
            Event::Char(' ' | '\n') => self.go(self.run.is_none()),
            Event::Control { id, value, .. } => match id {
                LESS => self.set_bpm(self.bpm - 1),
                MORE => self.set_bpm(self.bpm + 1),
                SLIDER => self.set_bpm(value.max(0) as u32),
                P_BEATS | P_PARTS | C_ACCENT => {
                    match id {
                        P_BEATS => self.beats = value.clamp(0, MAX_BEATS as i32 - 1) as u32 + 1,
                        P_PARTS => self.parts = value.clamp(0, 3) as u32 + 1,
                        _ => self.accent = value != 0,
                    }
                    self.lit = None;
                    self.squares();
                    if self.run.is_some() {
                        self.go(true); // from the first beat
                    }
                }
                B_GO => self.go(self.run.is_none()),
                B_TAP => {
                    if let Some(bpm) = self.taps.tap(pda::time::millis()) {
                        self.set_bpm(bpm);
                    }
                }
                _ => {}
            },
            Event::Menu(M_ABOUT) => {
                pda::alert(
                    AlertKind::Info,
                    "About Metronome",
                    "Metronome 1.0\n\nUp and Down change the tempo too. While it runs the Almanac stays on, which uses the battery: stop it when you are done. It is silent while sounds are off or Do Not Disturb is on.",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.save();
    }
}

pda::app!(Metronome);
