//! Read Aloud (Page menu): the part of the page shown, read with the system's voice (pda.h
//! revision 75; the one chosen in Settings ▸ Voices), the word heard found in the text view
//! (revision 76) so it shows selected. At the end of a part it goes on to the next. Choosing
//! Read Aloud again, or leaving the page, stops it.
use alloc::vec::Vec;

use pda::speech::{self, News};
use pda::{ctl, AlertKind, Error};
use webtext::speak::{self, Piece};

use crate::{Browser, VIEW};

/// A piece's tag: the generation (changed at each start, so news from before is ignored)
/// above its index.
const PIECE_BITS: u16 = 10;
const PIECES_MAX: usize = 1 << PIECE_BITS;
const GENS: u16 = 32;

pub struct Reading {
    part: usize,
    pieces: Vec<Piece>,
    next: usize,
    gen: u16,
}

impl Reading {
    fn piece_of(&self, tag: u16) -> Option<&Piece> {
        let i = (tag & (PIECES_MAX as u16 - 1)) as usize;
        if tag >> PIECE_BITS == self.gen { self.pieces.get(i) } else { None }
    }
}

impl Browser {
    /// Read Aloud chosen: starts, or stops if it reads.
    pub(crate) fn read_aloud(&mut self) {
        if self.reading.is_some() {
            self.stop_reading();
            pda::dialog::status(Some("Stopped reading"), 0);
            return;
        }
        if let Err(e) = speech::open(None) {
            let why = match e {
                Error::NotFound if pda::api_version().1 < 75 => "This system is too old to read aloud.",
                Error::NotFound => "No voice is on the SD card. Download one in Settings > Voices.",
                Error::NoMemory => "Not enough memory to read aloud.",
                _ => "The voice could not be loaded.",
            };
            pda::alert(AlertKind::Error, "Read Aloud", why, "OK");
            pda::form_draw();
            return;
        }
        speech::set_words(true);
        let part = self.page.part;
        self.read_part(part, 0);
    }

    /// Reads part `part` of the page (shown already) from its start.
    fn read_part(&mut self, part: usize, gen: u16) {
        let mut pieces = speak::pieces(&self.page.doc, part, speech::PART_MAX - 40);
        pieces.truncate(PIECES_MAX);
        if pieces.is_empty() {
            self.stop_reading();
            return;
        }
        speech::stop();
        self.reading = Some(Reading { part, pieces, next: 0, gen });
        self.fill();
    }

    fn fill(&mut self) {
        let Some(r) = self.reading.as_mut() else { return };
        while r.next < r.pieces.len() && speech::queued() < 3 {
            match speech::say(&r.pieces[r.next].text, (r.gen << PIECE_BITS) | r.next as u16) {
                Ok(()) => r.next += 1,
                Err(_) => break,
            }
        }
    }

    pub(crate) fn stop_reading(&mut self) {
        if self.reading.take().is_some() {
            speech::stop();
            speech::close();
            let _ = ctl::find_nth(VIEW, "", 1); // an empty search takes the word's mark away
            ctl::draw(VIEW);
        }
    }

    pub(crate) fn speech_news(&mut self, n: News) {
        let Some(r) = self.reading.as_ref() else { return };
        match n {
            News::Now(_) => self.fill(),
            News::Word(_) => {
                let Some((tag, range)) = speech::word() else { return };
                let Some(p) = r.piece_of(tag) else { return };
                let Some(word) = p.text.get(range.clone()) else { return };
                if let Some(nth) = speak::word_nth(&self.page.doc, r.part, p.block, p.at + range.start, word) {
                    let _ = ctl::find_nth(VIEW, word, nth as u32);
                }
            }
            News::Done => {
                if r.next < r.pieces.len() || speech::queued() > 0 {
                    return;
                }
                let (part, gen) = (r.part + 1, (r.gen + 1) % GENS);
                if part < self.page.doc.parts().len() {
                    self.page.part = part; // on to the next part
                    self.show_page();
                    self.read_part(part, gen);
                } else {
                    self.stop_reading();
                }
            }
            News::Stopped => self.stop_reading(),
            News::Other => {}
        }
    }
}

