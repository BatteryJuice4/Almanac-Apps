//! Melody: a piano and a step sequencer. A tune has four parts (lead, chords, bass, drums) in
//! patterns of one bar, A to H, and an order they play in.
//!
//! Steps: a pattern's part as a grid, time across and pitch up; tap for a note, drag for a longer
//! one, tap a note to take it out. Piano: keys (or drum pads) to play, and Record, which counts a
//! bar in and puts what is played into the looping pattern at the nearest steps. Song: the order.
//!
//! With a speaker (or headphones) a tune is made into a sound file first (`play.tmp`) and heard
//! with every part together; the beeper gives one tone at a time, so chords are played a note
//! after another, very fast. Recording and its clicks always use the beeper, which answers at once.
//!
//! Each tune is a text file in the app's folder (`Ode_to_Joy.tune`, the format in
//! `crates/stepseq/src/song.rs`); `.mid` and `.wav` files are made on request. `melody.state`
//! holds the choice of output. The tunes, sounds and timing are `crates/stepseq`'s.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::spots::{self, Edges, Spot};
use pda::{feature, Feature};
use pda::play::{self, Volume};
use pda::{fs, AlertKind, App, Color, Error, Event, Font, Key};
use stepseq::buzz::{click, hertz, tone};
use stepseq::extra::{self, rhythms, set_rhythm, sound_name, typed};
use stepseq::midi::to_midi;
use stepseq::song::{self, file_name, is_black, letter, note_name, Note, Song, BASS, BPM_MAX, BPM_MIN, DRUMS, HIGH, LEAD, LOW, MAX_ORDER, PARTS, PATTERNS, SOUNDS};
use stepseq::synth::{wav_header, Render, RATE};
use stepseq::time::{self, at, events, length, quantize, step_at, What, MS};

// the list
const LIST: u16 = 1;
const B_NEW: u16 = 2;
const B_EXAMPLE: u16 = 3;
const L_EMPTY: u16 = 4; // and 5
// a tune
const B_BACK: u16 = 10;
const V_STEPS: u16 = 11; // to 13
const B_TEMPO: u16 = 14;
const P_LEAD: u16 = 15; // to 18
const B_PATTERN: u16 = 19;
const B_PLAY: u16 = 20;
const B_UP: u16 = 21;
const B_DOWN: u16 = 22;
const B_ADDS: u16 = 23;
const B_SOUND: u16 = 24;
const B_REC: u16 = 25;
const B_REMOVE: u16 = 26;
const L_TIME: u16 = 27;

const MN_NEW: u16 = 1;
const MN_EXAMPLE: u16 = 2;
const MN_LIST: u16 = 3;
const MN_RENAME: u16 = 4;
const MN_TEMPO: u16 = 5;
const MN_BAR: u16 = 6;
const MN_SWING: u16 = 7;
const MN_WAV: u16 = 8;
const MN_MIDI: u16 = 9;
const MN_UNDO: u16 = 10;
const MN_REDO: u16 = 11;
const MN_COPY: u16 = 12;
const MN_HIGHER: u16 = 13;
const MN_LOWER: u16 = 14;
const MN_RHYTHM: u16 = 15;
const MN_CLEAR_PART: u16 = 16;
const MN_CLEAR: u16 = 17;
const MN_SOUND: u16 = 20;
const MN_VOLUME: u16 = 21;
const MN_OUTPUT: u16 = 22;
const MN_ABOUT: u16 = 23;

const EXT: &str = ".tune";
const STATE: &str = "melody.state";
/// The user stopped a sound being made (no file call gives this one).
const CANCELLED: Error = Error::Exists;
const PLAY_FILE: &str = "play.tmp";
const NOTE_FILE: &str = "note.tmp";

const TOP: i32 = 54;
const LABELS: i32 = 30;
const HEAD: i32 = 8;
const KEY_W: i32 = 30;
const UNDOS: usize = 30;
/// A change is saved this long after the last one.
const SAVE_MS: u32 = 4000;
/// The beeper's longest tone, renewed a little before it ends.
const BEEP_MS: u32 = 2000;

#[derive(Clone, Copy, PartialEq)]
enum View {
    List,
    Steps,
    Piano,
    Order,
}

#[derive(Clone, Copy, PartialEq)]
enum Playing {
    No,
    /// `start`: when its first step was, or will be (the count-in).
    Beeper { start: u32 },
    Speaker,
}

/// What the pen is doing in the grid.
#[derive(Clone, Copy, PartialEq)]
enum Pen {
    Up,
    /// Making a note (or chord) from this step and pitch, this long.
    Drawing { step: u8, pitch: u8, len: u8 },
    /// On a note that was there (`len` long), down in the column `grab`: taken out if the pen
    /// never leaves that column, else longer or shorter by as much as it moves.
    On { step: u8, pitch: u8, len: u8, grab: u8, moved: bool },
    Keys,
}

struct Melody {
    view: View,
    names: Vec<(String, String)>,
    deleted: Option<(u16, String, Vec<u8>)>,
    file: String,
    song: Song,
    changed: bool,
    undo: Vec<Song>,
    redo: Vec<Song>,
    part: usize,
    pattern: usize,
    /// Whether the patterns' list shows this one as having notes.
    starred: bool,
    /// The lowest pitch shown in the grid, for each part, and the piano's lowest C.
    low: [i32; PARTS],
    key_low: i32,
    adds: usize,
    /// The place chosen in the order.
    place: Option<usize>,
    /// The beeper even when there is a speaker.
    beeper: bool,
    playing: Playing,
    what: What,
    events: Vec<time::Event>,
    /// The step shown as playing.
    head: Option<u32>,
    /// What `play.tmp` holds.
    ready: Option<(Song, What)>,
    recording: bool,
    /// The key held, when it went down, and whether the speaker sounds it.
    held: Option<(u8, u32, bool)>,
    pen: Pen,
    // when each is due (pda::time::millis)
    due_sound: Option<u32>,
    due_hold: Option<u32>,
    due_save: Option<u32>,
}

fn now() -> u32 {
    pda::time::millis()
}

/// `a` is at or after `b`, round the clock's wrap.
fn past(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) as i32 >= 0
}

fn bottom() -> i32 {
    pda::screen().height - 20
}

fn area() -> Rect {
    Rect::new(0, TOP, pda::screen().width, bottom() - TOP - 2)
}

fn button(id: u16, x: i32, text: &str, least: i32) -> i32 {
    let w = (pda::text_width(Font::Std, text) + 12).max(least);
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 1, w, 17), text, 0);
    x + w
}

fn push(id: u16, x: i32, y: i32, w: i32, text: &str, group: i32, on: bool) {
    let _ = ctl::add(id, Ctl::Push, Rect::new(x, y, w, 15), text, 0);
    let _ = ctl::set_style(id, style::PUSH_SEGMENT);
    let _ = ctl::set_group(id, group);
    let _ = ctl::set_value(id, on as i32);
}

fn centered(font: Font, r: Rect, text: &str, c: Color) {
    let w = pda::text_width(font, text);
    pda::text(font, r.x + (r.w - w) / 2, r.y + (r.h - font.height()) / 2, text, c);
}

/// "0:17".
fn clock(ms: u32) -> String {
    let s = (ms + 500) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn title_of(file: &str) -> String {
    file.strip_suffix(EXT).unwrap_or(file).replace('_', " ")
}

fn load(file: &str) -> Result<Song, &'static str> {
    let text = fs::read_to_string(file).map_err(|_| "The file could not be read.")?;
    let mut s = Song::parse(&text).ok_or("This file is not a tune this version of Melody can read.")?;
    if s.title.is_empty() {
        s.title = title_of(file);
    }
    Ok(s)
}

// ---- The grid ----

/// How the grid lies on the screen.
#[derive(Clone, Copy)]
struct Grid {
    x: i32,
    y: i32,
    cw: i32,
    ch: i32,
    rows: i32,
    low: i32,
}

impl Grid {
    fn cell(&self, step: u8, pitch: i32) -> Rect {
        Rect::new(self.x + step as i32 * self.cw, self.y + (self.low + self.rows - 1 - pitch) * self.ch, self.cw, self.ch)
    }
}

impl Melody {
    fn grid(&self) -> Grid {
        let a = area();
        let cw = ((a.w - LABELS - 2) / self.song.steps as i32).min(26);
        let room = a.h - HEAD;
        let (rows, ch, low) = if self.part == DRUMS {
            (6, (room / 6).min(26), 0)
        } else {
            let ch = cw.clamp(11, 14);
            let rows = (room / ch).min(HIGH as i32 - LOW as i32 + 1);
            (rows, ch, self.low[self.part].clamp(LOW as i32, HIGH as i32 + 1 - rows))
        };
        Grid { x: LABELS, y: a.y + HEAD, cw, ch, rows, low }
    }

    fn cell_at(&self, x: i32, y: i32) -> Option<(u8, u8)> {
        let g = self.grid();
        let (i, j) = ((x - g.x).div_euclid(g.cw), (y - g.y).div_euclid(g.ch));
        if i < 0 || j < 0 || i >= self.song.steps as i32 || j >= g.rows {
            return None;
        }
        Some((i as u8, (g.low + g.rows - 1 - j) as u8))
    }

    /// Draws one row of the grid: its label, its cells and its notes.
    fn draw_row(&self, g: &Grid, pitch: i32) {
        let steps = self.song.steps as i32;
        let r = g.cell(0, pitch);
        let (w, h) = (g.cw * steps, g.ch);
        pda::fill_rect(0, r.y, g.x + w + 1, h + 1, Color::BG);
        if self.part == DRUMS {
            let name = ["Kick", "Snare", "Hat", "Open", "Clap", "Tom"][pitch as usize % 6];
            pda::text(Font::Small, 1, r.y + (h - Font::Small.height()) / 2, name, Color::TEXT);
        } else {
            // the labels are a keyboard on its side
            if is_black(pitch as u8) {
                pda::fill_rect(0, r.y + 1, 15, h - 1, Color::TEXT);
            }
            if pitch % 12 == 0 {
                let name = note_name(pitch as u8);
                pda::text(Font::Small, g.x - 2 - pda::text_width(Font::Small, &name), r.y + (h - Font::Small.height()) / 2 + 1, &name, Color::TEXT);
            }
        }
        // solid lines at the beats and the octaves, dots elsewhere
        for s in 0..=steps {
            let x = r.x + s * g.cw;
            if s % 4 == 0 {
                pda::line(x, r.y, x, r.y + h, Color::FRAME);
            } else {
                for y in (r.y..=r.y + h).step_by(3) {
                    pda::pixel(x, y, Color::FRAME);
                }
            }
        }
        for (y, p) in [(r.y, pitch + 1), (r.y + h, pitch)] {
            if self.part != DRUMS && p % 12 != 0 && p != g.low && p != g.low + g.rows {
                for x in (r.x..=r.x + w).step_by(3) {
                    pda::pixel(x, y, Color::FRAME);
                }
            } else {
                pda::line(r.x, y, r.x + w, y, Color::FRAME);
            }
        }
        let bar = |n: &Note| {
            let c = g.cell(n.step, pitch);
            let len = (n.len as i32).min(steps - n.step as i32);
            pda::fill_rect(c.x + 2, c.y + 2, g.cw * len - 3, h - 3, Color::ACCENT);
        };
        for n in self.song.patterns[self.pattern].notes[self.part].iter().filter(|n| n.pitch as i32 == pitch && n.step < self.song.steps) {
            bar(n);
        }
        if let Pen::Drawing { step, pitch: p, len } = self.pen {
            if self.chord(p).any(|q| q as i32 == pitch) {
                bar(&Note { step, len, pitch: p });
            }
        }
    }

    fn draw_grid(&self) {
        let g = self.grid();
        for p in g.low..g.low + g.rows {
            self.draw_row(&g, p);
        }
    }

    /// The pitches a tap on `pitch` puts in.
    fn chord(&self, pitch: u8) -> impl Iterator<Item = u8> {
        let add: &'static [u8] = if self.part == DRUMS { &[0] } else { extra::CHORDS[self.adds].1 };
        add.iter().map(move |a| pitch + a).filter(|p| *p <= HIGH)
    }

    fn draw_rows_of(&self, pitch: u8) {
        let g = self.grid();
        for p in self.chord(pitch).filter(|p| (g.low..g.low + g.rows).contains(&(*p as i32))) {
            self.draw_row(&g, p as i32);
        }
    }

    // ---- The piano ----

    /// Each key shown: its place and note; the white ones first, so the black lie on top.
    fn keys(&self) -> Vec<(Rect, u8)> {
        let a = area();
        let mut v = Vec::new();
        if self.part == DRUMS {
            let (w, h) = ((a.w - 8) / 3, (a.h - 4) / 2);
            for d in 0..6 {
                v.push((Rect::new(4 + (d % 3) * w + 2, a.y + (d / 3) * h + 2, w - 4, h - 4), d as u8));
            }
            return v;
        }
        let whites = (a.w / KEY_W).max(8);
        let w = a.w / whites;
        let x0 = (a.w - w * whites) / 2;
        let h = a.h / 2;
        for black in [false, true] {
            for row in 0..2 {
                let y = a.y + (1 - row) * h;
                let mut pitch = self.key_low + row * 12;
                for k in 0..whites {
                    if !black && pitch <= HIGH as i32 {
                        v.push((Rect::new(x0 + k * w, y, w, h - 4), pitch as u8));
                    }
                    let sharp = is_black((pitch + 1) as u8);
                    if black && sharp && k + 1 < whites && pitch < HIGH as i32 {
                        v.push((Rect::new(x0 + (k + 1) * w - w * 3 / 10, y, w * 6 / 10, (h - 4) * 6 / 10), pitch as u8 + 1));
                    }
                    pitch += if sharp { 2 } else { 1 };
                }
            }
        }
        v
    }

    fn draw_keys(&self) {
        let a = area();
        pda::fill_rect(a.x, a.y, a.w, a.h, Color::BG);
        let down = self.held.map(|h| h.0);
        for (r, p) in self.keys() {
            let on = down == Some(p);
            if self.part == DRUMS {
                let name = ["Kick", "Snare", "Hat", "Open Hat", "Clap", "Tom"][p as usize % 6];
                if on {
                    pda::fill_round_rect(r.x, r.y, r.w, r.h, 6, Color::ACCENT);
                } else {
                    pda::round_rect(r.x, r.y, r.w, r.h, 6, Color::FRAME);
                }
                centered(Font::Bold, r, name, if on { Color::BG } else { Color::TEXT });
            } else if is_black(p) {
                pda::fill_rect(r.x, r.y, r.w, r.h, Color::TEXT);
                if on {
                    pda::fill_rect(r.x + 3, r.y + 3, r.w - 6, r.h - 6, Color::BG);
                    pda::fill_rect(r.x + 5, r.y + 5, r.w - 10, r.h - 10, Color::ACCENT);
                }
            } else {
                pda::rect(r.x, r.y, r.w + 1, r.h, Color::FRAME);
                if on {
                    // below the black keys, which would hide it
                    let y = r.h * 6 / 10 + 3;
                    pda::fill_rect(r.x + 3, r.y + y, r.w - 5, r.h - y - 3, Color::ACCENT);
                }
                if p % 12 == 0 {
                    let name = note_name(p);
                    let c = if on { Color::BG } else { Color::TEXT };
                    centered(Font::Small, Rect::new(r.x, r.y + r.h - 14, r.w + 1, 12), &name, c);
                }
            }
        }
    }

    fn key_at(&self, x: i32, y: i32) -> Option<u8> {
        self.keys().iter().rev().find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|k| k.1)
    }

    fn can_speak(&self) -> bool {
        !self.beeper && feature(Feature::Speaker).is_some()
    }

    /// Plays one note at once; `ms` None: until let go.
    fn sound_note(&mut self, pitch: u8, ms: Option<u32>) -> bool {
        let part = self.part;
        if self.playing == Playing::No && self.can_speak() && self.song.parts[part].volume > 0 {
            let r = Render::note(&self.song, part, pitch, ms.unwrap_or(1800));
            if write_wav(NOTE_FILE, r, None).is_ok() && play::play(NOTE_FILE, Volume::User).is_ok() {
                return true;
            }
        }
        if part == DRUMS {
            pda::beep(click(pitch), 30);
        } else {
            pda::beep(hertz(pitch), ms.unwrap_or(BEEP_MS));
        }
        false
    }

    fn press(&mut self, pitch: u8) {
        if self.held.is_some_and(|h| h.0 == pitch) {
            return;
        }
        self.release();
        let t = now();
        let speaker = self.sound_note(pitch, None);
        self.held = Some((pitch, t, speaker));
        self.due_hold = (!speaker && self.part != DRUMS).then(|| t.wrapping_add(BEEP_MS - 40));
        self.draw_keys();
    }

    fn release(&mut self) {
        let Some((pitch, down, speaker)) = self.held.take() else { return };
        self.due_hold = None;
        if speaker && self.playing == Playing::No {
            if self.part != DRUMS {
                play::stop();
            }
        } else if self.part != DRUMS {
            pda::beep(hertz(pitch), 8); // takes the long tone's place
        }
        if let (true, Playing::Beeper { start }) = (self.recording, self.playing) {
            // a key a little before the first beat still counts
            let (a, b) = (down.wrapping_sub(start) as i32, now().wrapping_sub(start) as i32);
            if b > 0 && a > -200 {
                let (step, len) = quantize(&self.song, a.max(0) as u32, b as u32);
                if self.song.put(self.pattern, self.part, Note { step, len, pitch }) {
                    self.touched();
                    self.events = events(&self.song, self.what, 1);
                }
            }
            self.due_sound = Some(now());
        }
        self.draw_keys();
    }

    // ---- The order ----

    fn place_rect(k: usize) -> Rect {
        let a = area();
        let w = (a.w - 8) / 10;
        let h = ((a.h - 34) / 7).min(22);
        Rect::new(4 + (k as i32 % 10) * w, a.y + 2 + (k as i32 / 10) * h, w - 2, h - 2)
    }

    fn letter_rect(k: usize) -> Rect {
        let a = area();
        let w = (a.w - 8) / 8;
        Rect::new(4 + k as i32 * w, a.y + a.h - 19, w - 2, 18)
    }

    fn draw_order(&self) {
        let a = area();
        pda::fill_rect(a.x, a.y, a.w, a.h, Color::BG);
        let head = self.head.map(|h| (h / self.song.steps as u32) as usize + if let What::Tune(f) = self.what { f } else { 0 });
        for (k, &p) in self.song.order.iter().enumerate() {
            let r = Self::place_rect(k);
            let on = if self.playing == Playing::No { self.place == Some(k) } else { head == Some(k) };
            if on {
                pda::fill_rect(r.x, r.y, r.w, r.h, Color::ACCENT);
            } else {
                pda::rect(r.x, r.y, r.w, r.h, Color::FRAME);
            }
            centered(Font::Bold, r, &letter(p as usize).to_string(), if on { Color::BG } else { Color::TEXT });
        }
        if self.song.order.is_empty() {
            centered(Font::Std, Rect::new(a.x, a.y + 20, a.w, 20), "Choose the patterns below in their order.", Color::TEXT);
        }
        let y = Self::letter_rect(0).y;
        pda::text(Font::Small, 4, y - 12, "Add a pattern:", Color::TEXT);
        for k in 0..PATTERNS {
            let r = Self::letter_rect(k);
            pda::round_rect(r.x, r.y, r.w, r.h, 4, Color::FRAME);
            // a pattern without notes is in small letters' type
            let font = if self.song.patterns[k].is_empty() { Font::Small } else { Font::Bold };
            centered(font, r, &letter(k).to_string(), Color::TEXT);
        }
    }

    fn tap_order(&mut self, x: i32, y: i32) {
        let hit = |r: Rect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
        if let Some(k) = (0..self.song.order.len()).find(|&k| hit(Self::place_rect(k))) {
            self.halt();
            self.place = if self.place == Some(k) { None } else { Some(k) };
        } else if let Some(k) = (0..PATTERNS).find(|&k| hit(Self::letter_rect(k))) {
            if self.song.order.len() >= MAX_ORDER {
                return dialog::status(Some("A tune holds 64 patterns."), 2500);
            }
            self.halt();
            self.snapshot();
            let i = self.place.map_or(self.song.order.len(), |p| p + 1);
            self.song.order.insert(i, k as u8);
            if self.place.is_some() {
                self.place = Some(i);
            }
            self.touched();
        } else {
            return;
        }
        self.show_time();
        self.draw_area();
    }

    fn remove_place(&mut self) {
        if self.song.order.is_empty() {
            return;
        }
        self.halt();
        self.snapshot();
        let i = self.place.unwrap_or(self.song.order.len() - 1);
        self.song.order.remove(i);
        self.place = self.place.and_then(|p| if self.song.order.is_empty() { None } else { Some(p.min(self.song.order.len() - 1)) });
        self.touched();
        self.show_time();
        self.draw_area();
    }

    fn tune_ms(song: &Song) -> u32 {
        at(song, length(song, What::Tune(0)), MS)
    }

    fn show_time(&self) {
        let _ = ctl::set_text(L_TIME, &format!("{} in all", clock(Self::tune_ms(&self.song))));
        ctl::draw(L_TIME);
    }

    // ---- Drawing the screen ----

    fn draw_area(&self) {
        match self.view {
            View::List => {}
            View::Steps => {
                let a = area();
                pda::fill_rect(a.x, a.y, a.w, a.h, Color::BG);
                self.draw_grid();
                self.draw_head(self.head, true);
            }
            View::Piano => self.draw_keys(),
            View::Order => self.draw_order(),
        }
        self.places();
    }

    /// What can be tapped, for a device worked with keys.
    fn places(&self) {
        let v: Vec<Spot> = match self.view {
            View::List => return,
            View::Steps => {
                let g = self.grid();
                let more = |yes: bool| yes && self.part != DRUMS;
                let e = Edges { up: more(g.low + g.rows <= HIGH as i32), down: more(g.low > LOW as i32), ..Edges::default() };
                let steps = self.song.steps as i32;
                vec![Spot::new(g.x, g.y, g.cw * steps, g.ch * g.rows).grid(steps as usize, g.rows as usize).edges(e)]
            }
            View::Piano => self.keys().iter().map(|(r, _)| Spot::new(r.x, r.y, r.w, r.h)).collect(),
            View::Order => {
                // the patterns to add, then the places: the full rows and the last one
                let (a, b) = (Self::letter_rect(0), Self::place_rect(0));
                let (pw, ph) = (b.w + 2, b.h + 2);
                let n = self.song.order.len() as i32;
                let mut v = vec![Spot::new(a.x, a.y, (a.w + 2) * PATTERNS as i32, a.h).grid(PATTERNS, 1)];
                if n >= 10 {
                    v.push(Spot::new(b.x, b.y, pw * 10, n / 10 * ph).grid(10, (n / 10) as usize));
                }
                if n % 10 > 0 {
                    v.push(Spot::new(b.x, b.y + n / 10 * ph, pw * (n % 10), ph).grid((n % 10) as usize, 1));
                }
                v
            }
        };
        spots::show(&v);
    }

    /// A number key in the grid: the note under the keys' frame, that many steps long.
    fn lengthen(&mut self, len: u8) {
        let Some((_, cell)) = spots::at() else { return };
        let g = self.grid();
        let steps = self.song.steps as i32;
        let (col, pitch) = ((cell as i32 % steps) as u8, (g.low + g.rows - 1 - cell as i32 / steps) as u8);
        let step = match self.song.at(self.pattern, self.part, col, pitch) {
            Some(i) => self.song.patterns[self.pattern].notes[self.part][i].step,
            None => col,
        };
        let len = len.min(self.song.steps - step);
        self.snapshot();
        self.song.put(self.pattern, self.part, Note { step, len, pitch });
        self.touched();
        self.draw_row(&g, pitch as i32);
    }

    fn paint(&self) {
        pda::form_draw();
        self.draw_area();
    }

    /// The mark over the step playing, drawn or taken away.
    fn draw_head(&self, head: Option<u32>, on: bool) {
        let Some(h) = head else { return };
        let g = self.grid();
        let x = g.x + (h % self.song.steps as u32) as i32 * g.cw + g.cw / 2;
        for k in 0..5 {
            pda::fill_rect(x - 4 + k, g.y - 7 + k, 9 - 2 * k, 1, if on { Color::TEXT } else { Color::BG });
        }
    }

    fn move_head(&mut self, head: Option<u32>) {
        if head == self.head {
            return;
        }
        let was = core::mem::replace(&mut self.head, head);
        match self.view {
            View::Steps => {
                self.draw_head(was, false);
                self.draw_head(head, true);
            }
            View::Order => {
                let bar = |h: Option<u32>| h.map(|h| h / self.song.steps as u32);
                if bar(was) != bar(head) {
                    self.draw_order();
                }
            }
            _ => {}
        }
    }

    fn menus(&self) {
        pda::menu::clear();
        let add = |m, id, l, s| {
            let _ = pda::menu::add(m, id, l, s);
        };
        if self.view == View::List {
            add("Tune", MN_NEW, "New...", Some('N'));
            add("Tune", MN_EXAMPLE, "Add the Example", None);
        } else {
            add("Tune", MN_RENAME, "Rename...", None);
            add("Tune", MN_TEMPO, "Tempo...", Some('T'));
            add("Tune", MN_BAR, "Beats in a Bar...", None);
            add("Tune", MN_SWING, "Swing...", None);
            add("Tune", MN_WAV, "Save as a Sound File", None);
            add("Tune", MN_MIDI, "Save as a MIDI File", None);
            add("Tune", MN_LIST, "Back to the List", Some('L'));
            add("Pattern", MN_UNDO, "Undo", Some('U'));
            add("Pattern", MN_REDO, "Redo", None);
            add("Pattern", MN_COPY, "Copy to...", None);
            add("Pattern", MN_HIGHER, "Half Step Higher", None);
            add("Pattern", MN_LOWER, "Half Step Lower", None);
            add("Pattern", MN_RHYTHM, "Rhythm...", Some('R'));
            add("Pattern", MN_CLEAR_PART, "Clear This Part", None);
            add("Pattern", MN_CLEAR, "Clear All Parts", None);
            add("Options", MN_SOUND, "Sound...", Some('S'));
            add("Options", MN_VOLUME, "Volume...", Some('V'));
        }
        add("Options", MN_OUTPUT, "Play Through...", None);
        add("Options", MN_ABOUT, "About Melody", None);
    }

    fn show_tune(&mut self, view: View) {
        self.release();
        self.view = view;
        self.pen = Pen::Up;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        let mut title = self.song.title.clone();
        while pda::text_width(Font::Bold, &title) > s.width - 70 && title.pop().is_some() {}
        pda::title(if title.len() < self.song.title.len() { format!("{}...", title.trim_end()) } else { title }.as_str());
        let bw = pda::text_width(Font::Std, "List") + 10;
        let _ = ctl::add(B_BACK, Ctl::Button, Rect::new(s.width - bw - 1, 1, bw, 13), "List", 0);
        let _ = ctl::set_style(B_BACK, style::BUTTON_SMALL);
        for (k, (v, t)) in [(View::Steps, "Steps"), (View::Piano, "Piano"), (View::Order, "Song")].into_iter().enumerate() {
            push(V_STEPS + k as u16, 2 + 46 * k as i32, 19, 46, t, 1, v == view);
        }
        let _ = ctl::add(B_TEMPO, Ctl::Button, Rect::new(s.width - 66, 18, 64, 16), &format!("{} bpm", self.song.bpm), 0);
        if view != View::Order {
            for (k, t) in ["Lead", "Chords", "Bass", "Drums"].into_iter().enumerate() {
                push(P_LEAD + k as u16, 2 + 46 * k as i32, 37, 46, t, 2, k == self.part);
            }
            let w = s.width - 4 - 190;
            let _ = ctl::add(B_PATTERN, Ctl::Popup, Rect::new(194, 37, w, 15), "", 0);
            self.name_patterns();
        }
        let mut x = button(B_PLAY, 2, if self.playing == Playing::No { "Play" } else { "Stop" }, 42) + 4;
        match view {
            View::Order => {
                x = button(B_REMOVE, x, "Remove", 0) + 8;
                let _ = ctl::add(L_TIME, Ctl::Label, Rect::new(x, bottom() + 3, s.width - x - 4, 13), &format!("{} in all", clock(Self::tune_ms(&self.song))), flags::RIGHT);
            }
            _ => {
                if view == View::Piano {
                    x = button(B_REC, x, if self.recording { "Finish" } else { "Record" }, 52) + 4;
                }
                if self.part != DRUMS {
                    for (id, st) in [(B_UP, style::REPEAT_UP), (B_DOWN, style::REPEAT_DOWN)] {
                        let _ = ctl::add(id, Ctl::Repeat, Rect::new(x, bottom() + 1, 17, 17), "", 0);
                        let _ = ctl::set_style(id, st);
                        x += 19;
                    }
                }
                if view == View::Steps {
                    if self.part == DRUMS {
                        button(B_ADDS, x + 2, "Rhythm...", 0);
                    } else {
                        let _ = ctl::add(B_ADDS, Ctl::Popup, Rect::new(x + 3, bottom() + 2, 62, 15), "", 0);
                        let _ = ctl::set_items(B_ADDS, &extra::CHORDS.map(|c| c.0));
                        let _ = ctl::set_value(B_ADDS, self.adds as i32);
                    }
                }
                let t = if self.part == DRUMS { "Volume..." } else { sound_name(&self.song, self.part) };
                let w = pda::text_width(Font::Std, t) + 12;
                button(B_SOUND, s.width - w - 2, t, w);
            }
        }
        self.paint();
    }

    /// The patterns' list, a star at those with notes.
    fn name_patterns(&mut self) {
        let names: Vec<String> =
            (0..PATTERNS).map(|k| format!("{}{}", letter(k), if self.song.patterns[k].is_empty() { "" } else { " *" })).collect();
        let _ = ctl::set_items(B_PATTERN, &names);
        let _ = ctl::set_value(B_PATTERN, self.pattern as i32);
        self.starred = !self.song.patterns[self.pattern].is_empty();
    }

    fn refresh(&mut self) {
        if self.view == View::List {
            self.show_list();
        } else {
            self.show_tune(self.view);
        }
    }

    // ---- Changing the tune ----

    fn snapshot(&mut self) {
        if self.undo.len() >= UNDOS {
            self.undo.remove(0);
        }
        self.undo.push(self.song.clone());
        self.redo.clear();
    }

    /// The tune has changed: it is saved in a moment, and what plays follows.
    fn touched(&mut self) {
        self.changed = true;
        self.due_save = Some(now().wrapping_add(SAVE_MS));
        if matches!(self.view, View::Steps | View::Piano) && self.starred == self.song.patterns[self.pattern].is_empty() {
            self.name_patterns();
            ctl::draw(B_PATTERN);
        }
        if matches!(self.playing, Playing::Beeper { .. }) {
            self.events = events(&self.song, self.what, 1);
        }
    }

    /// One change made by `f`, with Undo; the screen is drawn again.
    fn change(&mut self, f: impl FnOnce(&mut Song)) {
        self.snapshot();
        let (bpm, swing, steps) = (self.song.bpm, self.song.swing, self.song.steps);
        f(&mut self.song);
        self.after(bpm, swing, steps);
    }

    fn after(&mut self, bpm: u32, swing: u8, steps: u8) {
        if (bpm, swing, steps) != (self.song.bpm, self.song.swing, self.song.steps) {
            self.halt(); // its steps are elsewhere now
        }
        self.place = self.place.filter(|p| *p < self.song.order.len());
        self.touched();
        self.refresh();
    }

    fn step_back(&mut self, redo: bool) {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(s) = from.pop() else {
            return dialog::status(Some(if redo { "Nothing to redo." } else { "Nothing to undo." }), 1500);
        };
        let was = core::mem::replace(&mut self.song, s);
        let (bpm, swing, steps) = (was.bpm, was.swing, was.steps);
        to.push(was);
        self.after(bpm, swing, steps);
    }

    /// Scrolls the grid so the part's notes show.
    fn find_notes(&mut self) {
        if self.part == DRUMS {
            return;
        }
        let rows = self.grid().rows;
        let n = &self.song.patterns[self.pattern].notes[self.part];
        let (Some(lo), Some(hi)) = (n.iter().map(|n| n.pitch as i32).min(), n.iter().map(|n| n.pitch as i32).max()) else { return };
        let low = &mut self.low[self.part];
        if hi >= *low + rows {
            *low = (hi + 1 - rows).max(lo - rows / 2);
        }
        if lo < *low {
            *low = lo;
        }
    }

    fn octave(&mut self, up: bool) {
        let d = if up { 12 } else { -12 };
        if self.view == View::Steps && self.part != DRUMS {
            // by halves, so a tune across two octaves can be seen
            let g = self.grid();
            let low = (g.low + d / 2).clamp(LOW as i32, HIGH as i32 + 1 - g.rows);
            if low != g.low {
                self.low[self.part] = low;
                self.draw_area();
            }
        } else if self.view == View::Piano && self.part != DRUMS {
            let low = (self.key_low + d).clamp(LOW as i32, HIGH as i32 - 24);
            if low != self.key_low {
                self.release();
                self.key_low = low;
                self.draw_keys();
            }
        }
    }

    fn pen_down(&mut self, x: i32, y: i32) {
        match self.view {
            View::List => {}
            View::Order => self.tap_order(x, y),
            View::Piano => {
                if let Some(p) = self.key_at(x, y) {
                    self.pen = Pen::Keys;
                    self.press(p);
                }
            }
            View::Steps => {
                let Some((step, pitch)) = self.cell_at(x, y) else { return };
                if let Some(i) = self.song.at(self.pattern, self.part, step, pitch) {
                    let n = self.song.patterns[self.pattern].notes[self.part][i];
                    self.pen = Pen::On { step: n.step, pitch, len: n.len, grab: step, moved: false };
                } else {
                    self.pen = Pen::Drawing { step, pitch, len: 1 };
                    self.draw_rows_of(pitch);
                    if self.playing == Playing::No {
                        self.sound_note(pitch, Some(180));
                    }
                }
            }
        }
    }

    fn pen_move(&mut self, x: i32, y: i32) {
        if self.pen == Pen::Keys {
            match self.key_at(x, y) {
                Some(p) => self.press(p),
                None => self.release(),
            }
            return;
        }
        if self.part == DRUMS {
            return;
        }
        let g = self.grid();
        let col = ((x - g.x).div_euclid(g.cw)).clamp(0, self.song.steps as i32 - 1) as u8;
        match self.pen {
            Pen::Drawing { step, pitch, len } => {
                let l = col.max(step) - step + 1;
                if l != len {
                    self.pen = Pen::Drawing { step, pitch, len: l };
                    self.draw_rows_of(pitch);
                }
            }
            Pen::On { step, pitch, len, grab, moved } => {
                if !moved && col == grab {
                    return;
                }
                if !moved {
                    self.snapshot();
                    self.pen = Pen::On { step, pitch, len, grab, moved: true };
                }
                // from how it was before the drag: a note passed over comes back
                if let Some(was) = self.undo.last() {
                    self.song.patterns[self.pattern] = was.patterns[self.pattern].clone();
                }
                let l = (len as i32 + col as i32 - grab as i32).clamp(1, (self.song.steps - step) as i32) as u8;
                self.song.put(self.pattern, self.part, Note { step, len: l, pitch });
                self.touched();
                self.draw_row(&g, pitch as i32);
            }
            _ => {}
        }
    }

    fn pen_up(&mut self) {
        match core::mem::replace(&mut self.pen, Pen::Up) {
            Pen::Keys => self.release(),
            Pen::Drawing { step, pitch, len } => {
                self.snapshot();
                let mut ok = true;
                for p in self.chord(pitch).collect::<Vec<_>>() {
                    ok &= self.song.put(self.pattern, self.part, Note { step, len, pitch: p });
                }
                self.touched();
                self.draw_rows_of(pitch);
                if !ok {
                    dialog::status(Some("This pattern is full."), 2000);
                }
            }
            Pen::On { step, pitch, moved: false, .. } => {
                if let Some(i) = self.song.at(self.pattern, self.part, step, pitch) {
                    self.snapshot();
                    self.song.remove(self.pattern, self.part, i);
                    self.touched();
                    let g = self.grid();
                    self.draw_row(&g, pitch as i32);
                }
            }
            _ => {}
        }
    }

    // ---- Playing ----

    fn halt(&mut self) {
        if self.playing == Playing::Speaker {
            play::stop();
        } else if self.playing != Playing::No {
            pda::beep(3000, 1); // a long tone stops
        }
        let was = self.playing != Playing::No;
        self.playing = Playing::No;
        self.recording = false;
        self.due_sound = None;
        pda::stay_awake(false);
        self.move_head(None);
        if was {
            self.play_buttons();
        }
    }

    fn play_buttons(&self) {
        let _ = ctl::set_text(B_PLAY, if self.playing == Playing::No { "Play" } else { "Stop" });
        ctl::draw(B_PLAY);
        if self.view == View::Piano {
            let _ = ctl::set_text(B_REC, if self.recording { "Finish" } else { "Record" });
            ctl::draw(B_REC);
        }
        if self.view == View::Order {
            self.draw_order();
        }
    }

    fn go(&mut self) {
        self.release();
        if self.playing != Playing::No {
            return self.halt();
        }
        let what = if self.view == View::Order { What::Tune(self.place.unwrap_or(0)) } else { What::Pattern(self.pattern) };
        if events(&self.song, what, 1).is_empty() {
            let empty = if self.view == View::Order { "There is nothing to play yet." } else { "This pattern is empty." };
            return dialog::status(Some(empty), 2000);
        }
        self.what = what;
        if self.can_speak() {
            match self.speak() {
                Ok(()) => return self.play_buttons(),
                Err(CANCELLED) => return self.paint(),
                Err(Error::NotFound) => {} // no speaker after all: the beeper
                Err(e) => {
                    let why = match e {
                        Error::Busy => "The microphone is in use.",
                        Error::NoMemory => "There is not enough memory.",
                        _ => "The sound could not be made.",
                    };
                    self.paint();
                    return dialog::status(Some(why), 2500);
                }
            }
        } else if feature(Feature::Sound).is_none() {
            return dialog::status(Some("This device has no speaker or beeper."), 2500);
        }
        self.beep_from(now());
    }

    fn beep_from(&mut self, start: u32) {
        self.events = events(&self.song, self.what, 1);
        self.playing = Playing::Beeper { start };
        self.due_sound = Some(now());
        pda::stay_awake(true); // it is heard, not touched
        self.play_buttons();
    }

    /// How often a looping pattern is in its sound file: the file starts again with a tiny gap.
    fn passes(&self) -> u32 {
        (16_000 / at(&self.song, self.song.steps as u32, MS).max(1)).clamp(1, 16)
    }

    fn speak(&mut self) -> pda::Result<()> {
        if !self.ready.as_ref().is_some_and(|(s, w)| *s == self.song && *w == self.what) {
            self.ready = None;
            write_wav(PLAY_FILE, Render::new(&self.song, self.what, self.passes()), Some("Making the sound..."))?;
            self.ready = Some((self.song.clone(), self.what));
        }
        play::play(PLAY_FILE, Volume::User)?;
        self.playing = Playing::Speaker;
        self.due_sound = Some(now());
        pda::stay_awake(true);
        Ok(())
    }

    fn record(&mut self) {
        self.release();
        if self.recording {
            return self.halt();
        }
        self.halt();
        self.snapshot();
        self.what = What::Pattern(self.pattern);
        self.recording = true;
        let bar = at(&self.song, self.song.steps as u32, MS);
        self.beep_from(now().wrapping_add(bar));
    }

    /// Sounds what is due and says when the next thing is.
    fn sound_now(&mut self) {
        let t = now();
        match self.playing {
            Playing::No => self.due_sound = None,
            Playing::Speaker => {
                let Some(ms) = play::position() else {
                    self.due_sound = Some(t.wrapping_add(60)); // the output is still waking
                    return;
                };
                let last = length(&self.song, self.what) * if matches!(self.what, What::Pattern(_)) { self.passes() } else { 1 };
                let (k, next) = step_at(&self.song, ms);
                self.due_sound = Some(t.wrapping_add((next - ms).max(10)));
                let k = (k < last).then_some(k);
                let turn = k.is_some_and(|k| k % self.song.steps as u32 == 0);
                self.move_head(k);
                // a changed pattern is heard from its next time round
                let stale = self.ready.as_ref().is_some_and(|(s, _)| *s != self.song);
                if turn && stale && self.pen == Pen::Up && matches!(self.what, What::Pattern(_)) && ms > 500 {
                    self.again();
                }
            }
            Playing::Beeper { start } => {
                let since = t.wrapping_sub(start) as i32;
                let beat = |s: &Song, ms: u32| {
                    // the beat `ms` is in, and how far in
                    let k = step_at(s, ms).0 / 4;
                    (k, ms - at(s, k * 4, MS))
                };
                let bar = at(&self.song, self.song.steps as u32, MS);
                let looped = matches!(self.what, What::Pattern(_));
                if since < 0 {
                    // the count-in
                    let (k, into) = beat(&self.song, bar.saturating_sub(since.unsigned_abs()));
                    if into < 25 && self.held.is_none() {
                        pda::beep(if k == 0 { 3000 } else { 2000 }, 25);
                    }
                    let next = at(&self.song, (k + 1) * 4, MS) as i32 - bar as i32;
                    self.due_sound = Some(start.wrapping_add(next as u32));
                    return;
                }
                let mut ms = since as u32;
                let all = at(&self.song, length(&self.song, self.what), MS);
                if ms >= all {
                    if !looped {
                        return self.halt();
                    }
                    ms %= all;
                }
                let (k, next) = step_at(&self.song, ms);
                self.move_head(Some(k));
                let (hz, until) = tone(&self.song, &self.events, ms);
                let mut until = until.min(next).min(all);
                let (b, into) = beat(&self.song, ms);
                if self.held.is_none() {
                    if self.recording && into < 20 {
                        until = until.min(ms + 20 - into);
                        pda::beep(if b == 0 { 3000 } else { 2000 }, 20 - into + 4);
                    } else if let Some(hz) = hz {
                        // a little over: the next tone takes its place without a gap
                        pda::beep(hz, until - ms + 4);
                    }
                }
                self.due_sound = Some(t.wrapping_add((until - ms).max(1)));
            }
        }
    }

    /// The speaker's loop: the pattern again, as it is now.
    fn again(&mut self) {
        play::stop();
        if self.speak().is_err() {
            self.halt();
        }
    }

    fn timer(&mut self) {
        let t = now();
        if self.due_hold.is_some_and(|d| past(t, d)) {
            if let Some((p, ..)) = self.held {
                pda::beep(hertz(p), BEEP_MS);
                self.due_hold = Some(t.wrapping_add(BEEP_MS - 40));
            }
        }
        if self.due_sound.is_some_and(|d| past(t, d)) {
            self.sound_now();
        }
        if self.due_save.is_some_and(|d| past(t, d)) {
            // a card write would be heard: not while something plays
            if self.playing == Playing::No && self.held.is_none() && self.pen == Pen::Up {
                self.save();
            } else {
                self.due_save = Some(t.wrapping_add(SAVE_MS));
            }
        }
    }

    /// The system has one timer: the nearest of what is due.
    fn arm(&self) {
        let t = now();
        let wait = [self.due_sound, self.due_hold, self.due_save].into_iter().flatten().map(|d| (d.wrapping_sub(t) as i32).max(1) as u32).min();
        pda::set_timer(wait);
    }

    // ---- The files ----

    fn save(&mut self) {
        self.due_save = None;
        if !self.changed || self.file.is_empty() {
            return;
        }
        if fs::write(&self.file, self.song.to_text()).is_ok() {
            self.changed = false;
        } else {
            dialog::status(Some("The tune could not be saved."), 3000);
        }
    }

    fn tunes() -> Vec<(String, String, String)> {
        let mut v: Vec<(String, String, String)> = fs::list()
            .into_iter()
            .filter(|f| f.ends_with(EXT))
            .map(|f| match load(&f) {
                Ok(s) => (f, s.title.clone(), clock(Self::tune_ms(&s))),
                Err(_) => {
                    let t = title_of(&f);
                    (f, t, "?".to_string())
                }
            })
            .collect();
        v.sort_by_cached_key(|e| (e.1.to_lowercase(), e.0.clone()));
        v
    }

    fn show_list(&mut self) {
        self.view = View::List;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        pda::title("Melody");
        let all = Self::tunes();
        let rows: Vec<String> = all.iter().map(|(_, t, n)| format!("{}\t{}", t, n)).collect();
        self.names = all.into_iter().map(|(f, t, _)| (f, t)).collect();
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::set_row_menu(LIST, &["Rename...", "Copy", "Delete"]);
        let mut x = button(B_NEW, 2, "New", 42) + 5;
        if self.names.is_empty() {
            let _ = ctl::show(LIST, false);
            for (k, t) in ["No tunes yet. New starts one.", "Example adds one to hear and change."].iter().enumerate() {
                let id = L_EMPTY + k as u16;
                let _ = ctl::add(id, Ctl::Label, Rect::new(10, 70 + 24 * k as i32, s.width - 20, 34), t, flags::CENTER);
                let _ = ctl::set_style(id, style::LABEL_WRAP);
            }
            x = button(B_EXAMPLE, x, "Example", 0);
        }
        let _ = x;
        pda::form_draw();
    }

    fn free_file(title: &str, ext: &str, own: Option<&str>) -> String {
        let files = fs::list();
        file_name(title, ext, &|f| Some(f) != own && files.iter().any(|g| g.eq_ignore_ascii_case(f)))
    }

    fn ask_title(start: &str) -> Option<String> {
        let t = dialog::prompt("Tune", "Name:", start, Input::Text, 40)?;
        let t = t.replace(['\n', '\r', '\t'], " ").trim().to_string();
        (!t.is_empty()).then_some(t)
    }

    fn open_song(&mut self, file: String, song: Song, view: View) {
        self.file = file;
        self.song = song;
        self.changed = false;
        self.undo.clear();
        self.redo.clear();
        self.place = None;
        self.part = LEAD;
        self.pattern = self.song.order.first().map_or(0, |p| *p as usize);
        self.low = [60, 48, 36, 0];
        self.key_low = 60;
        self.find_notes();
        self.show_tune(view);
    }

    fn add_song(&mut self, song: Song) {
        let file = Self::free_file(&song.title, EXT, None);
        if fs::write(&file, song.to_text()).is_err() {
            self.refresh();
            return dialog::status(Some("The tune could not be saved."), 3000);
        }
        let view = if song.patterns.iter().all(|p| p.is_empty()) { View::Steps } else { View::Order };
        self.open_song(file, song, view);
    }

    fn rename(&mut self, file: &str) {
        let open = self.view != View::List;
        let song = if open { Ok(self.song.clone()) } else { load(file) };
        let mut song = match song {
            Ok(s) => s,
            Err(why) => {
                pda::alert(AlertKind::Error, "Melody", why, "OK");
                return self.refresh();
            }
        };
        let Some(title) = Self::ask_title(&song.title) else { return self.refresh() };
        song.title = title;
        let to = Self::free_file(&song.title, EXT, Some(file));
        if to != file && fs::rename(file, &to).is_err() {
            self.refresh();
            return dialog::status(Some("It could not be renamed."), 2500);
        }
        let _ = fs::write(&to, song.to_text());
        if open {
            self.file = to;
            self.changed = false;
            // undoing a note does not undo the name
            let t = song.title.clone();
            self.undo.iter_mut().chain(self.redo.iter_mut()).for_each(|s| s.title = t.clone());
            self.song = song;
        }
        self.refresh();
    }

    fn copy(&mut self, file: &str, title: &str) {
        match load(file) {
            Ok(mut s) => {
                s.title = format!("{} copy", title);
                let to = Self::free_file(&s.title, EXT, None);
                if fs::write(&to, s.to_text()).is_err() {
                    dialog::status(Some("The tune could not be saved."), 3000);
                }
            }
            Err(why) => {
                pda::alert(AlertKind::Error, "Melody", why, "OK");
            }
        }
        self.show_list();
    }

    fn delete(&mut self, file: &str) {
        let Ok(data) = fs::read(file) else { return };
        if fs::remove(file).is_err() {
            return dialog::status(Some("It could not be deleted."), 2500);
        }
        self.show_list();
        if let Some(id) = dialog::toast("Tune deleted", Some("Undo"), 0) {
            self.deleted = Some((id, file.to_string(), data));
        }
    }

    fn undelete(&mut self) {
        let Some((_, file, data)) = self.deleted.take() else { return };
        // unless another has taken its name meanwhile
        let to = if fs::size(&file).is_ok() { Self::free_file(&title_of(&file), EXT, None) } else { file };
        let _ = fs::write(&to, data);
        if self.view == View::List {
            self.show_list();
        }
    }

    fn export(&mut self, midi: bool) {
        self.halt();
        if events(&self.song, What::Tune(0), 1).is_empty() {
            return dialog::status(Some("The song's order has no notes yet."), 2500);
        }
        // the same name each time: a later copy takes an earlier one's place
        let stem = self.file.strip_suffix(EXT).unwrap_or(&self.file).to_string();
        let file = format!("{}{}", stem, if midi { ".mid" } else { ".wav" });
        let done = if midi { fs::write(&file, to_midi(&self.song)) } else { write_wav(&file, Render::new(&self.song, What::Tune(0), 1), Some("Saving the sound...")) };
        match done {
            Ok(()) => {
                pda::alert(AlertKind::Info, "Saved", &format!("Saved as {} in the card's PDA/appdata/melody folder.", file), "OK");
                self.paint();
            }
            Err(e) => {
                self.paint();
                if e != CANCELLED {
                    dialog::status(Some("It could not be saved."), 2500);
                }
            }
        }
    }

    // ---- The controls ----

    fn ask_sound(&mut self) {
        if self.part == DRUMS {
            return self.ask_volume();
        }
        let part = self.part;
        let was = SOUNDS.iter().position(|s| s.0 == self.song.parts[part].sound);
        match dialog::choose("Sound", &SOUNDS.map(|s| s.1), was) {
            Some(k) if Some(k) != was => {
                self.change(|s| s.parts[part].sound = SOUNDS[k].0);
                if !self.can_speak() {
                    dialog::status(Some("Sounds differ on a speaker only."), 2500);
                }
            }
            _ => self.paint(),
        }
    }

    fn ask_volume(&mut self) {
        let part = self.part;
        let was = self.song.parts[part].volume;
        let title = ["Lead Volume", "Chords Volume", "Bass Volume", "Drums Volume"][part];
        match dialog::choose(title, &["Off", "Soft", "Medium", "Loud"], Some(was as usize)) {
            Some(k) if k != was as usize => self.change(|s| s.parts[part].volume = k as u8),
            _ => self.paint(),
        }
    }

    fn ask_tempo(&mut self) {
        match dialog::prompt_number("Tempo", "Beats a minute:", self.song.bpm as i32, BPM_MIN as i32, BPM_MAX as i32) {
            Some(n) if n as u32 != self.song.bpm => self.change(|s| s.bpm = n as u32),
            _ => self.paint(),
        }
    }

    fn ask_rhythm(&mut self) {
        let all: Vec<_> = rhythms(self.song.steps).collect();
        match dialog::choose("Rhythm", &all.iter().map(|r| r.0).collect::<Vec<_>>(), None) {
            Some(k) => {
                let p = self.pattern;
                self.part = DRUMS;
                self.change(|s| set_rhythm(s, p, all[k]));
            }
            None => self.paint(),
        }
    }

    fn transpose(&mut self, by: i32) {
        let (p, part) = (self.pattern, self.part);
        if self.view == View::Order || part == DRUMS {
            return dialog::status(Some("Choose Lead, Chords or Bass first."), 2500);
        }
        let mut s = self.song.clone();
        if !s.transpose(p, part, by) {
            return dialog::status(Some("There are no notes past that."), 2500);
        }
        self.change(|song| *song = s);
    }

    fn copy_pattern(&mut self) {
        let from = self.pattern;
        let names: Vec<String> =
            (0..PATTERNS).map(|k| format!("{}{}", letter(k), if k == from { " (this one)" } else if self.song.patterns[k].is_empty() { "" } else { " (replaced)" })).collect();
        match dialog::choose(&format!("Copy {} to", letter(from)), &names, extra::free_pattern(&self.song)) {
            Some(k) if k != from => {
                self.halt();
                self.pattern = k;
                self.change(|s| s.patterns[k] = s.patterns[from].clone());
            }
            _ => self.paint(),
        }
    }

    fn ask_output(&mut self) {
        if let Some(k) = dialog::choose("Play Through", &["Speaker if there is one", "Beeper"], Some(self.beeper as usize)) {
            self.halt();
            self.beeper = k == 1;
            let _ = fs::write(STATE, format!("output {}\n", if k == 1 { "beeper" } else { "auto" }));
        }
        self.refresh();
    }

    fn menu(&mut self, id: u16) {
        // the order's view has no pattern or part on the screen to change
        if self.view == View::Order && matches!(id, MN_COPY | MN_CLEAR_PART | MN_CLEAR | MN_RHYTHM | MN_SOUND | MN_VOLUME) {
            return dialog::status(Some("Choose Steps or Piano first."), 2500);
        }
        let (p, part) = (self.pattern, self.part);
        match id {
            MN_NEW => self.new_tune(),
            MN_EXAMPLE => self.add_song(extra::example()),
            MN_LIST => self.back(),
            MN_RENAME => {
                let f = self.file.clone();
                self.rename(&f);
            }
            MN_TEMPO => self.ask_tempo(),
            MN_BAR => {
                let was = (self.song.steps == 12) as usize;
                match dialog::choose("Beats in a Bar", &["Four (16 steps)", "Three (12 steps)"], Some(was)) {
                    Some(k) if k != was => self.change(|s| s.steps = [16, 12][k]),
                    _ => self.paint(),
                }
            }
            MN_SWING => {
                let was = self.song.swing as usize;
                match dialog::choose("Swing", &["Straight", "A Little", "A Lot"], Some(was)) {
                    Some(k) if k != was => self.change(|s| s.swing = k as u8),
                    _ => self.paint(),
                }
            }
            MN_WAV => self.export(false),
            MN_MIDI => self.export(true),
            MN_UNDO => self.step_back(false),
            MN_REDO => self.step_back(true),
            MN_COPY => self.copy_pattern(),
            MN_HIGHER => self.transpose(1),
            MN_LOWER => self.transpose(-1),
            MN_RHYTHM => self.ask_rhythm(),
            MN_CLEAR_PART => self.change(|s| s.patterns[p].notes[part].clear()),
            MN_CLEAR => self.change(|s| s.patterns[p] = Default::default()),
            MN_SOUND => self.ask_sound(),
            MN_VOLUME => self.ask_volume(),
            MN_OUTPUT => self.ask_output(),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "Melody",
                    "Version 1.0. Make tunes from patterns of one bar: draw the notes in Steps or play them in Piano, then put the patterns in order in Song. Tunes are text files in the card's PDA/appdata/melody folder.",
                    "OK",
                );
                if self.view == View::List {
                    pda::form_draw();
                } else {
                    self.paint();
                }
            }
            _ => {}
        }
    }

    fn new_tune(&mut self) {
        match Self::ask_title("") {
            Some(t) => self.add_song(Song::new(&t)),
            None => self.show_list(),
        }
    }

    fn back(&mut self) {
        self.release();
        self.halt();
        self.save();
        self.show_list();
    }

    fn control(&mut self, id: u16, value: i32) {
        match id {
            LIST => {
                let Some((f, _)) = self.names.get(value.max(0) as usize).cloned() else { return };
                match load(&f) {
                    Ok(s) => self.open_song(f, s, View::Order),
                    Err(why) => {
                        pda::alert(AlertKind::Error, "Melody", why, "OK");
                        pda::form_draw();
                    }
                }
            }
            B_NEW => self.new_tune(),
            B_EXAMPLE => self.add_song(extra::example()),
            B_BACK => self.back(),
            V_STEPS..=13 => {
                let v = [View::Steps, View::Piano, View::Order][(id - V_STEPS) as usize];
                if v != self.view {
                    // the pattern goes on playing between Steps and Piano
                    if v == View::Order || self.view == View::Order || self.recording {
                        self.release();
                        self.halt();
                    }
                    if v != View::Order && self.view == View::Order {
                        if let Some(p) = self.place.and_then(|p| self.song.order.get(p)) {
                            self.pattern = *p as usize;
                        }
                    }
                    if v == View::Steps {
                        self.find_notes();
                    }
                    self.show_tune(v);
                }
            }
            B_TEMPO => self.ask_tempo(),
            P_LEAD..=18 => {
                let part = (id - P_LEAD) as usize;
                if part != self.part {
                    self.release();
                    self.part = part;
                    self.key_low = if part == BASS { 36 } else { 60 };
                    self.find_notes();
                    self.show_tune(self.view);
                }
            }
            B_PATTERN => self.choose_pattern(value.clamp(0, PATTERNS as i32 - 1) as usize),
            B_PLAY => self.go(),
            B_REC => self.record(),
            B_UP | B_DOWN => self.octave(id == B_UP),
            B_ADDS => {
                if self.part == DRUMS {
                    self.ask_rhythm();
                } else {
                    self.adds = value.clamp(0, extra::CHORDS.len() as i32 - 1) as usize;
                }
            }
            B_SOUND => self.ask_sound(),
            B_REMOVE => self.remove_place(),
            _ => {}
        }
    }

    fn choose_pattern(&mut self, k: usize) {
        if k == self.pattern {
            return;
        }
        self.halt();
        self.pattern = k;
        self.find_notes();
        self.show_tune(self.view);
    }

    fn key(&mut self, k: Key) {
        match (k, self.view) {
            (_, View::List) => {}
            (Key::Up | Key::Down, _) => self.octave(k == Key::Up),
            (Key::Left, View::Steps | View::Piano) => self.choose_pattern(self.pattern.saturating_sub(1)),
            (Key::Right, View::Steps | View::Piano) => self.choose_pattern((self.pattern + 1).min(PATTERNS - 1)),
            _ => {}
        }
    }

    fn typed(&mut self, c: char) {
        match c {
            _ if self.view == View::List => {}
            ' ' => self.go(),
            '\u{8}' if self.view == View::Order => self.remove_place(),
            '1'..='9' if self.view == View::Steps && self.part != DRUMS => self.lengthen(c as u8 - b'0'),
            _ if self.view == View::Piano => {
                // a typed letter has no end: a short note
                let Some(n) = typed(c) else { return };
                let pitch = if self.part == DRUMS { n } else { (self.key_low as u8 + n).min(HIGH) };
                if self.part != DRUMS || (n as usize) < song::DRUM_NAMES.len() {
                    self.press(pitch);
                    if let Some(h) = &mut self.held {
                        h.2 = false;
                    }
                    self.due_hold = None;
                    self.release();
                }
            }
            _ => {}
        }
    }

    fn event_in(&mut self, e: &Event) {
        match *e {
            Event::Timer => self.timer(),
            Event::PenDown { x, y } => self.pen_down(x, y),
            Event::PenMove { x, y } => self.pen_move(x, y),
            Event::PenUp { x, y } => {
                self.pen_move(x, y); // where it left may be past the last move
                self.pen_up();
            }
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { id: LIST, row, item, .. } => {
                if let Some((f, t)) = self.names.get(row as usize).cloned() {
                    match item {
                        0 => self.rename(&f),
                        1 => self.copy(&f, &t),
                        _ => self.delete(&f),
                    }
                }
            }
            Event::KeyDown(k) => self.key(k),
            Event::Char(c) => self.typed(c),
            Event::Played(r) => {
                if self.playing == Playing::Speaker {
                    if r.is_ok() && matches!(self.what, What::Pattern(_)) {
                        self.again();
                    } else {
                        self.halt();
                    }
                }
            }
            Event::Toast { id, used } => {
                if self.deleted.as_ref().is_some_and(|d| d.0 == id) {
                    if used {
                        self.undelete();
                    } else {
                        self.deleted = None;
                    }
                }
            }
            Event::Redraw => self.paint(),
            _ => {}
        }
    }
}

/// Writes `r`'s samples as a WAV file, a second at a time, with a progress box for a long one.
fn write_wav(file: &str, mut r: Render, message: Option<&str>) -> pda::Result<()> {
    let total = r.total();
    let box_up = total > RATE * 8 && message.is_some_and(|m| dialog::progress_open("Melody", m));
    let mut buf = vec![0i16; RATE as usize / 2];
    let mut bytes: Vec<u8> = Vec::with_capacity(buf.len() * 2 + 44);
    bytes.extend(wav_header(total));
    let mut first = true;
    let done = loop {
        let n = r.fill(&mut buf);
        bytes.extend(buf[..n].iter().flat_map(|s| s.to_le_bytes()));
        let wrote = if first { fs::write(file, &bytes) } else if n == 0 { Ok(()) } else { fs::append(file, &bytes) };
        first = false;
        bytes.clear();
        if wrote.is_err() || n == 0 {
            break wrote;
        }
        if box_up && !dialog::progress_set((r.done() as u64 * 100 / total.max(1) as u64) as u32, None) {
            break Err(CANCELLED);
        }
    };
    if box_up {
        dialog::progress_close();
    }
    if done.is_err() {
        let _ = fs::remove(file);
    }
    done
}

impl App for Melody {
    fn start() -> Self {
        let state = fs::read_to_string(STATE).unwrap_or_default();
        let mut m = Melody {
            view: View::List,
            names: Vec::new(),
            deleted: None,
            file: String::new(),
            song: Song::new(""),
            changed: false,
            undo: Vec::new(),
            redo: Vec::new(),
            part: LEAD,
            pattern: 0,
            starred: false,
            low: [60, 48, 36, 0],
            key_low: 60,
            adds: 0,
            place: None,
            beeper: state.contains("output beeper"),
            playing: Playing::No,
            what: What::Pattern(0),
            events: Vec::new(),
            head: None,
            ready: None,
            recording: false,
            held: None,
            pen: Pen::Up,
            due_sound: None,
            due_hold: None,
            due_save: None,
        };
        m.show_list();
        m
    }

    fn event(&mut self, e: &Event) {
        self.event_in(e);
        self.arm();
    }

    fn stop(&mut self) {
        self.release();
        if self.playing == Playing::Speaker {
            play::stop();
        }
        self.save();
        for f in [PLAY_FILE, NOTE_FILE] {
            let _ = fs::remove(f);
        }
    }
}

pda::app!(Melody);
