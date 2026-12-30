//! Listening: a chapter played from a recording (the system's music player, pda.h revision 53)
//! or, where the translation has no recording of it, read aloud with the system's voices
//! (revision 75). While either goes on, the chapter screen shows the player's panel
//! (`crates/player`, as Music's): « back Pause on » and a place slider. For a recording the
//! back and on buttons jump 15 s and 30 s and the slider is the time; read aloud they step a
//! verse back or on and the slider is the verse. The page follows what is heard.
//!
//! A recording is found for a translation by its folder's name (`PDA/music/Bible/WEB` for the
//! WEB), else the one chosen in Listen ▸ Recording... (which also offers reading aloud).
//! Reading aloud uses the voice of the translation's language and stops when the app closes;
//! a recording goes on.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use pda::media::{self, State};
use pda::speech::{self, News};
use pda::{dialog, AlertKind, Error};
use player::{Button, Panel};

use bible::audio::{self, Recording};
use bible::markup::verse_text;

use crate::{BibleApp, Screen};

/// The panel's controls: ids 40 to 48.
pub const PANEL: Panel = Panel::new(40);

/// The recording chosen in Listen ▸ Recording... meaning "read aloud".
pub const READ_ALOUD: &str = "(read aloud)";

/// What is being listened to.
pub enum Listen {
    Off,
    /// The system's player plays `BibleApp::playing`.
    Recording,
    /// Read aloud.
    Speech(Speech),
}

/// A chapter read aloud: its parts (each the verse's place, 0 for the chapter's name or from
/// 1, its words and where they start in the verse's spoken text; a part's tag is the
/// generation and its index), what has been queued and what is heard.
pub struct Speech {
    pub chapter: usize,
    gen: u16,
    parts: Vec<(u16, String, usize)>,
    labels: Vec<u16>,    // the verses' numbers, by place
    offsets: Vec<usize>, // where they start in the chapter's text
    next: usize,
    heard: u16, // a verse's place (0: the chapter's name)
    paused: bool,
}

const RECORDING_BACK_MS: i64 = 15_000;
/// A part's tag: the generation (changed at each jump, so news from before it is ignored)
/// above the part's index.
const PART_BITS: u16 = 10;
const PARTS_MAX: usize = 1 << PART_BITS;
const GENS: u16 = 32;
const RECORDING_ON_MS: i64 = 30_000;

impl Speech {
    /// The index of the part a tag names, if it is of this generation.
    fn part_of(&self, tag: u16) -> Option<usize> {
        let i = (tag & (PARTS_MAX as u16 - 1)) as usize;
        (tag >> PART_BITS == self.gen && i < self.parts.len()).then_some(i)
    }
}

impl BibleApp {
    /// The recordings on the card (`PDA/music/Bible/`).
    pub(crate) fn recordings(&self) -> Vec<Recording> {
        let music = pda::fs::documents(pda::fs::DocKind::Music).unwrap_or_default();
        audio::recordings(&music)
    }

    /// Whether the panel shows: something plays or waits.
    pub(crate) fn panel_on(&self) -> bool {
        match &self.listen {
            Listen::Off => false,
            Listen::Speech(_) => true,
            Listen::Recording => !self.playing.is_empty() && media::status().state != State::Stopped,
        }
    }

    /// The panel's buttons' names.
    pub(crate) fn panel_names(&self) -> (&'static str, &'static str) {
        match self.listen {
            Listen::Speech(_) => ("\u{2039}", "\u{203a}"),
            _ => ("-15s", "+30s"),
        }
    }

    /// The panel's words and place set (not drawn), and the clock that moves a recording's.
    pub(crate) fn set_panel(&self) {
        match &self.listen {
            Listen::Speech(sp) => {
                let mark = if sp.paused { "Paused" } else { "Reading aloud" };
                PANEL.set(&format!("{}: {}", mark, self.reference(sp.chapter, None)), !sp.paused);
                let n = sp.labels.len() as u32;
                let v = sp.labels.get((sp.heard as usize).saturating_sub(1)).copied().unwrap_or(1);
                let last = sp.labels.last().copied().unwrap_or(1);
                PANEL.set_place(&format!("v. {}", v), &format!("of {}", last), sp.heard as u32, n);
                pda::set_timer(None);
            }
            Listen::Recording => {
                let st = media::status();
                let here = self.playing.get(st.index).and_then(|&(book, ch)| {
                    let b = self.bible()?;
                    let c = b.book(book).and_then(|bk| b.chapter(bk, ch))?;
                    Some(self.reference(c, None))
                });
                let mark = if st.state == State::Playing { "Playing" } else { "Paused" };
                PANEL.set(&format!("{}: {}", mark, here.unwrap_or_default()), st.state == State::Playing);
                let (pos, left, v, max) = player::time_place(st.position_ms, st.length_ms);
                PANEL.set_place(&pos, &left, v, max);
                pda::set_timer(if st.state == State::Playing { Some(1000) } else { None });
            }
            Listen::Off => pda::set_timer(None),
        }
    }

    /// The panel brought up to date; the chapter screen laid out again if it came or went.
    pub(crate) fn show_panel(&mut self) {
        if self.screen != Screen::Read {
            return;
        }
        if self.panel_on() != self.panel_shown {
            let top = pda::ctl::value(crate::VIEW).unwrap_or(0);
            self.show_read();
            let _ = pda::ctl::set_value(crate::VIEW, top);
            pda::ctl::draw(crate::VIEW);
            return;
        }
        if self.panel_shown {
            self.set_panel();
            PANEL.draw();
        }
    }

    /// Each second while a recording plays: its place moves.
    pub(crate) fn tick(&mut self) {
        if self.screen != Screen::Read || !self.panel_shown || !matches!(self.listen, Listen::Recording) {
            return;
        }
        if media::status().state != State::Playing {
            return self.show_panel();
        }
        self.set_panel();
        PANEL.draw_place();
    }

    /// A recording still playing from before the app was closed: its chapters found again, so
    /// the panel shows and the page follows.
    pub(crate) fn find_recording_playing(&mut self) {
        let st = media::status();
        if st.state == State::Stopped || st.kind != media::Kind::Music || !st.name.starts_with("Bible/") {
            return;
        }
        for r in self.recordings() {
            if let Some(at) = r.files.iter().position(|(_, _, n)| *n == st.name) {
                let first = at.saturating_sub(st.index);
                self.playing = r.files[first..].iter().take(st.count).map(|(b, c, _)| (*b, *c)).collect();
                self.listen = Listen::Recording;
                return;
            }
        }
    }

    /// Listen ▸ Recording...: which folder plays, or reading aloud.
    pub(crate) fn choose_recording(&mut self) -> bool {
        let recs = self.recordings();
        let mut rows: Vec<String> = recs
            .iter()
            .map(|r| {
                let n = r.files.len();
                format!("{} ({} chapter{})", if r.name.is_empty() { "Bible" } else { &r.name }, n, if n == 1 { "" } else { "s" })
            })
            .collect();
        rows.push(String::from("Read aloud (no recording)"));
        let cur = if self.recording == READ_ALOUD { Some(recs.len()) } else { recs.iter().position(|r| r.name == self.recording) };
        let Some(i) = dialog::choose("Recording", &rows, cur.or(Some(0))) else { return false };
        self.recording = if i < recs.len() { recs[i].name.clone() } else { READ_ALOUD.to_string() };
        self.save();
        true
    }

    /// Listen ▸ Play This Chapter: the translation's recording from this chapter on, or the
    /// chapter read aloud where there is none.
    pub(crate) fn listen(&mut self) {
        let recs = if pda::api_version().1 >= 53 { self.recordings() } else { Vec::new() };
        let abbr = self.abbr(&self.file.0);
        let mut rec = audio::for_translation(&recs, &abbr).cloned();
        if rec.is_none() && !recs.is_empty() && self.recording != READ_ALOUD {
            if !recs.iter().any(|r| r.name == self.recording) && !self.choose_recording() {
                return;
            }
            rec = recs.iter().find(|r| r.name == self.recording).cloned();
        }
        let Some(b) = self.bible() else { return };
        let book = b.books[b.book_of(self.chapter)].code.clone();
        let num = b.chapters[self.chapter].number;
        let start = rec.as_ref().and_then(|r| r.find(&book, num));
        match (rec, start) {
            (Some(rec), Some(start)) => self.play_recording(&rec, start),
            (Some(_), None) => {
                let here = self.reference(self.chapter, None);
                if self.speak(self.chapter, 0) {
                    dialog::status(Some(&format!("No recording of {}: reading it aloud", here)), 0);
                }
            }
            (None, _) => {
                self.speak(self.chapter, 0);
            }
        }
    }

    fn play_recording(&mut self, rec: &Recording, start: usize) {
        self.stop_speech();
        let end = rec.files.len().min(start + media::QUEUE_MAX);
        let names: Vec<&str> = rec.files[start..end].iter().map(|(_, _, n)| n.as_str()).collect();
        match media::play(media::Kind::Music, &names, 0, 0) {
            Ok(()) => {
                self.playing = rec.files[start..end].iter().map(|(b, c, _)| (*b, *c)).collect();
                self.listen = Listen::Recording;
                if self.speed != 100 {
                    media::set_speed(self.speed);
                }
                self.save();
                self.show_panel();
            }
            Err(_) => dialog::status(Some("That recording could not be played."), 0),
        }
    }

    /// Listen ▸ Stop Playing.
    pub(crate) fn stop_listening(&mut self) {
        if matches!(self.listen, Listen::Recording) {
            media::stop();
        }
        self.playing.clear();
        self.stop_speech();
        self.listen = Listen::Off;
        self.show_panel();
    }

    fn stop_speech(&mut self) {
        if let Listen::Speech(_) = self.listen {
            speech::stop();
            speech::close();
            self.voice_open = false;
            self.listen = Listen::Off;
        }
    }

    /// Reads `chapter` aloud from the verse at `from` (0: its name first). False if it can't.
    pub(crate) fn speak(&mut self, chapter: usize, from: u16) -> bool {
        if !self.voice_open {
            let lang = self.bible().map(|b| b.about("lang").to_string()).unwrap_or_default();
            let lang = lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
            let r = speech::open(if lang.is_empty() { None } else { Some(&lang) });
            if let Err(e) = r {
                let why = match e {
                    Error::NotFound if pda::api_version().1 < 75 => String::from("This system is too old to read aloud."),
                    Error::NotFound if lang.is_empty() => String::from("No voice is on the SD card. Copy one to PDA/voices."),
                    Error::NotFound => format!("No voice for this Bible's language ({}) is on the SD card. Voices go in PDA/voices.", lang),
                    Error::NoMemory => String::from("Not enough memory to read aloud."),
                    _ => String::from("The voice could not be loaded."),
                };
                pda::alert(AlertKind::Error, "Read Aloud", &why, "OK");
                return false;
            }
            self.voice_open = true;
            speech::set_speed(self.speed);
        }
        speech::set_words(true); // the word heard is highlighted (revision 76)
        if matches!(self.listen, Listen::Recording) {
            media::stop();
            self.playing.clear();
        }
        let gen = match &self.listen {
            Listen::Speech(sp) => (sp.gen + 1) % GENS,
            _ => 0,
        };
        // the chapter's parts: its name, then each verse in parts a sentence or so long
        let mut parts = Vec::new();
        let mut labels = Vec::new();
        let mut offsets = Vec::new();
        parts.push((0u16, format!("{}.", self.reference(chapter, None)), 0));
        let Some(b) = self.bible.as_ref() else { return false };
        let text = if chapter == self.chapter { self.text.clone() } else { b.text(&mut self.file, chapter).unwrap_or_default() };
        let verses = b.verses(&mut self.file, chapter);
        for (i, v) in verses.iter().enumerate() {
            let said = verse_text(&text, v.offset as usize);
            let pieces = audio::speak_parts(&said, speech::PART_MAX - 40);
            if parts.len() + pieces.len() > PARTS_MAX {
                break;
            }
            labels.push(v.label.num);
            offsets.push(v.offset as usize);
            let mut from = 0;
            for p in pieces {
                let at = said[from..].find(p.as_str()).map_or(from, |k| from + k); // each piece is a part of it
                from = at + p.len();
                parts.push((i as u16 + 1, p, at));
            }
        }
        let from = from.min(labels.len() as u16);
        let next = parts.iter().position(|(t, _, _)| *t >= from).unwrap_or(parts.len());
        speech::stop();
        self.listen = Listen::Speech(Speech { chapter, gen, parts, labels, offsets, next, heard: from, paused: false });
        self.fill();
        if self.screen == Screen::Read && self.chapter != chapter {
            self.go(chapter, None);
        }
        self.show_panel();
        true
    }

    /// Keeps a few parts queued.
    fn fill(&mut self) {
        let Listen::Speech(sp) = &mut self.listen else { return };
        while !sp.paused && sp.next < sp.parts.len() && speech::queued() < 3 {
            match speech::say(&sp.parts[sp.next].1, (sp.gen << PART_BITS) | sp.next as u16) {
                Ok(()) => sp.next += 1,
                Err(_) => break,
            }
        }
    }

    pub(crate) fn speech_news(&mut self, n: News) {
        let Listen::Speech(sp) = &mut self.listen else { return };
        match n {
            News::Now(tag) => {
                let Some(part) = sp.part_of(tag) else { return }; // from before a jump
                sp.heard = sp.parts[part].0;
                let (ch, heard) = (sp.chapter, sp.heard);
                let label = sp.labels.get((heard as usize).wrapping_sub(1)).copied();
                self.fill();
                // the verse shown, unless its words will be (they come at once)
                if self.screen == Screen::Read && self.chapter == ch && !self.words_shown() {
                    if let Some(v) = label {
                        self.show_verse(v);
                    }
                }
                self.show_panel();
            }
            News::Word(_) => self.show_word(),
            News::Done => {
                if sp.paused || sp.next < sp.parts.len() || speech::queued() > 0 {
                    return;
                }
                let ch = sp.chapter;
                let last = self.bible().map_or(0, |b| b.chapters.len());
                if ch + 1 < last {
                    self.speak(ch + 1, 0); // on to the next chapter
                } else {
                    self.stop_listening();
                }
            }
            News::Stopped => {
                sp.paused = true;
                self.show_panel();
            }
            News::Other => {}
        }
    }

    /// Whether the word heard is highlighted: a system that tells it, one translation shown
    /// (side by side the text view holds both).
    fn words_shown(&self) -> bool {
        pda::api_version().1 >= 76 && self.bible2.is_none()
    }

    /// The word heard highlighted in the chapter (its nth match in the text view).
    fn show_word(&mut self) {
        let Listen::Speech(sp) = &self.listen else { return };
        if self.screen != Screen::Read || self.chapter != sp.chapter || !self.words_shown() {
            return;
        }
        let Some((tag, range)) = speech::word() else { return };
        let Some(part) = sp.part_of(tag) else { return };
        let (place, ref words, start) = sp.parts[part];
        let (Some(word), Some(&offset)) = (words.get(range.clone()), sp.offsets.get((place as usize).wrapping_sub(1))) else {
            return; // the chapter's name
        };
        let found = bible::markup::word_nth(&self.text, offset, start + range.start, word)
            .is_some_and(|nth| pda::ctl::find_nth(crate::VIEW, word, nth as u32));
        if !found {
            if let Some(&v) = sp.labels.get(place as usize - 1) {
                self.show_verse(v); // the verse at least
            }
        }
    }

    /// Reading aloud: on from the verse at `to` (0: the chapter's name), or there if paused.
    fn speak_at(&mut self, to: u16) {
        let Listen::Speech(sp) = &mut self.listen else { return };
        let to = to.min(sp.labels.len() as u16);
        if sp.paused {
            sp.heard = to;
            let (ch, label) = (sp.chapter, sp.labels.get((to as usize).wrapping_sub(1)).copied());
            if self.screen == Screen::Read && self.chapter == ch {
                if let Some(v) = label {
                    self.show_verse(v);
                }
            }
            self.show_panel();
        } else {
            let ch = sp.chapter;
            self.speak(ch, to);
        }
    }

    /// A panel control: true if it was one.
    pub(crate) fn panel_control(&mut self, id: u16, value: i32) -> bool {
        if id == PANEL.slider() && value >= 0 {
            match self.listen {
                Listen::Speech(_) => self.speak_at(value as u16),
                Listen::Recording => {
                    media::seek(value as u32 * 1000);
                    self.show_panel();
                }
                Listen::Off => {}
            }
            return true;
        }
        let Some(b) = PANEL.button(id) else { return false };
        match &mut self.listen {
            Listen::Speech(sp) => {
                let (ch, heard, paused) = (sp.chapter, sp.heard, sp.paused);
                match b {
                    Button::Previous if heard > 1 => self.speak_at(0),
                    Button::Previous => {
                        if ch > 0 {
                            self.speak(ch - 1, 0);
                        }
                    }
                    Button::Back => self.speak_at(heard.saturating_sub(1).max(1)),
                    Button::On => self.speak_at(heard + 1),
                    Button::PlayPause if paused => {
                        sp.paused = false;
                        self.speak(ch, heard);
                    }
                    Button::PlayPause => {
                        sp.paused = true;
                        speech::stop();
                        self.show_panel();
                    }
                    Button::Next => {
                        if self.bible().is_some_and(|bb| ch + 1 < bb.chapters.len()) {
                            self.speak(ch + 1, 0);
                        }
                    }
                }
            }
            Listen::Recording => {
                match b {
                    Button::Previous => {
                        media::skip(-1);
                    }
                    Button::Next => {
                        media::skip(1);
                    }
                    Button::Back | Button::On => {
                        let st = media::status();
                        let to = st.position_ms as i64 + if b == Button::Back { -RECORDING_BACK_MS } else { RECORDING_ON_MS };
                        if st.length_ms > 0 && to >= st.length_ms as i64 {
                            if st.index + 1 < st.count {
                                media::skip(1);
                            }
                        } else {
                            media::seek(to.max(0) as u32);
                        }
                    }
                    Button::PlayPause => {
                        if media::status().state == State::Playing {
                            media::pause();
                        } else if !media::resume() {
                            dialog::status(Some("It could not go on: is a speaker or headphones there?"), 0);
                        }
                    }
                }
                self.show_panel();
            }
            Listen::Off => {}
        }
        true
    }

    /// Listen ▸ Speed...: for recordings and reading aloud.
    pub(crate) fn choose_speed(&mut self) {
        let names: Vec<String> = player::SPEEDS.iter().map(|&p| player::speed_name(p)).collect();
        let sel = player::SPEEDS.iter().position(|&p| p == self.speed);
        let Some(i) = dialog::choose("Playback Speed", &names, sel) else { return };
        self.speed = player::SPEEDS[i];
        self.save();
        match self.listen {
            Listen::Recording => {
                media::set_speed(self.speed);
            }
            Listen::Speech(_) => speech::set_speed(self.speed),
            Listen::Off => {}
        }
    }
}
