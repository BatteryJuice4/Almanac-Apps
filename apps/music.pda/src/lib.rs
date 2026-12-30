//! Music: the card's songs and podcasts played on the Almanac (pda.h revision 53).
//!
//! Five tabs: Songs (every song by title), Albums and Artists (a tap opens one, its songs in
//! order), Shows: podcasts (shows whose feeds are read with the Apps repo's `crates/webtext`,
//! episodes downloaded to the card's `PDA/podcasts/` and played from where they were left), and
//! Books: audiobooks (the card's `PDA/audiobooks/`, a folder a book, played on from where they
//! were left, at a speed chosen: pda.h revision 74).
//! The system's player plays them: the music goes on when the app closes, and the note in
//! the launcher's title row opens Now Playing. The library and the podcast lists are kept by
//! `crates/musiclib`, whose comments describe the app's files (`library.txt`, `shows.txt`,
//! `show<N>.txt`).
#![no_std]

extern crate alloc;

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::Cell;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs::{self, DocKind};
use pda::media::{self, News as MediaNews, State};
use pda::net::{self, NetError, News, Request};
use pda::{AlertKind, App, Event, Font};

use musiclib::audiobook::{self, Book, Place};
use musiclib::library::{self, Group, Song};
use musiclib::podcast::{self, Episode, Show};
use musiclib::mmss;
use webtext::{feed, html, url};

const TABS: u16 = 1;
const LIST: u16 = 2;
const B_BACK: u16 = 3;
const B_ADD: u16 = 4;
const B_CHECK: u16 = 5;
const B_PLAY: u16 = 6;
const B_NEXT: u16 = 7;
const NOW: u16 = 8;
const STATUS: u16 = 9;
const INFO: u16 = 10;
const B_SPEED: u16 = 11;
const B_PREV: u16 = 12;
const B_RW: u16 = 13;
const B_FF: u16 = 14;
const SLIDER: u16 = 15;
const T_POS: u16 = 16;
const T_LEFT: u16 = 17;
const B_CHAPTERS: u16 = 18;

const M_SHUFFLE: u16 = 1;
const M_RESCAN: u16 = 2;
const M_ADD: u16 = 3;
const M_CHECK: u16 = 4;
const M_ABOUT: u16 = 5;
const M_SPEED: u16 = 6;

const FEED_MAX: u32 = 1024 * 1024;
/// The player's panel under the list: a line, the place, the buttons.
const PANEL_H: i32 = 52;
const TAB_NAMES: [&str; 5] = ["Songs", "Albums", "Artists", "Shows", "Books"]; // podcasts, audiobooks (too wide)

#[derive(Clone, Copy, PartialEq, Debug)]
enum Screen {
    Songs,
    Albums,
    Artists,
    Group(bool, usize), // (an album?, which)
    Shows,
    Episodes(usize),
    Books,
    Chapters(usize),
}

enum Job {
    Add { discovered: bool },
    Check(u32),
}

struct Download {
    id: i32,
    show: u32,
    ep: String, // the episode's id
    name: String,
    percent: Option<u8>,
}

struct Music {
    screen: Screen,
    songs: Vec<Song>,
    order: Vec<usize>, // what the list shows (songs)
    albums: Vec<Group>,
    artists: Vec<Group>,
    shows: Vec<Show>,
    eps: Vec<Episode>,
    files: BTreeSet<String>, // the podcasts folder's files
    loading: Option<(i32, Job, String)>,
    checks: Vec<u32>,
    found: usize,
    dl: Option<Download>,
    dl_queue: Vec<(u32, String)>,
    now_on: Cell<bool>, // the player's buttons are shown
    books: Vec<Book>,
    places: Vec<Option<Vec<Place>>>, // each book's chapters' places, read when first needed
    speed: u32,                      // audiobooks', percent
    last_book: Option<usize>,        // the book last started (its places change as it plays)
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 16;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

fn one_line(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected. Turn it on in Settings, Wi-Fi.",
        NetError::Dns => "There is no site with that name.",
        NetError::Connect => "The site refused the connection or could not be reached.",
        NetError::Timeout => "The site did not answer in time.",
        NetError::TooBig => "It is too big.",
        _ => "Something went wrong with the connection.",
    }
}

/// How far -/+ jump (ms): spoken word further on than songs.
fn jumps(kind: media::Kind) -> (u32, u32) {
    match kind {
        media::Kind::Audiobook | media::Kind::Podcast => (15_000, 30_000),
        _ => (10_000, 10_000),
    }
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

impl Music {
    // ---- The library -----------------------------------------------------------------

    /// The music folder read: tags from the cache, files new or changed read again.
    fn scan(&mut self) {
        let cache = library::parse_cache(&fs::read_to_string("library.txt").unwrap_or_default());
        let names = fs::documents(DocKind::Music).unwrap_or_default();
        let mut songs = Vec::with_capacity(names.len());
        let mut fresh = 0;
        let mut shown = false;
        for (i, n) in names.iter().enumerate() {
            let size = fs::document_size(DocKind::Music, n).unwrap_or(0) as u32;
            if let Some(s) = library::cached(&cache, n, size) {
                songs.push(s.clone());
                continue;
            }
            if !shown && names.len() - i > 20 {
                shown = dialog::progress_open("Music", "Reading the songs...");
            }
            if shown && i % 10 == 0 {
                dialog::progress_set((i * 100 / names.len()) as u32, None);
            }
            fresh += 1;
            let t = media::tags(media::Kind::Music, n).ok();
            songs.push(Song {
                name: n.clone(),
                size,
                title: t.as_ref().map_or(String::new(), |t| one_line(&t.title)),
                artist: t.as_ref().map_or(String::new(), |t| one_line(&t.artist)),
                album: t.as_ref().map_or(String::new(), |t| one_line(&t.album)),
                track: t.as_ref().map_or(0, |t| t.track),
                length_ms: t.as_ref().map_or(0, |t| t.length_ms),
            });
        }
        if shown {
            dialog::progress_close();
        }
        if fresh > 0 || songs.len() != cache.len() {
            let _ = fs::write("library.txt", library::cache_text(&songs));
        }
        self.order = library::by_title(&songs);
        self.albums = library::albums(&songs);
        self.artists = library::artists(&songs);
        self.songs = songs;
    }

    fn play_songs(&mut self, list: &[usize], at: usize, shuffle: bool) {
        let mut list: Vec<usize> = list.to_vec();
        let mut at = at.min(list.len().saturating_sub(1));
        if shuffle {
            library::shuffle(&mut list, pda::time::now() as u64, None);
            at = 0;
        }
        if list.len() > media::QUEUE_MAX {
            list = list.split_off(at); // the player takes 1000: from the song tapped
            list.truncate(media::QUEUE_MAX);
            at = 0;
        }
        let names: Vec<&str> = list.iter().map(|&i| self.songs[i].name.as_str()).collect();
        if let Err(e) = media::play(media::Kind::Music, &names, at, 0) {
            self.play_failed(e);
        }
    }

    fn play_failed(&self, e: pda::Error) {
        let why = match e {
            pda::Error::Format => "It can't be played (MP3, Opus and WAV can).",
            pda::Error::NotFound => "The file is not on the card any more.",
            _ => "It could not be played.",
        };
        dialog::status(Some(why), 3000);
    }

    // ---- Screens ---------------------------------------------------------------------

    fn base(&mut self, title: &str, tab: Option<usize>) {
        ctl::clear();
        pda::title(title);
        let s = pda::screen();
        let top = if let Some(t) = tab {
            let _ = ctl::add(TABS, Kind::Tabs, Rect::new(0, 16, s.width, 16), "", 0);
            let _ = ctl::set_style(TABS, style::TABS_SEGMENT);
            let _ = ctl::set_items(TABS, &TAB_NAMES);
            let _ = ctl::set_value(TABS, t as i32);
            34
        } else {
            18
        };
        // While something plays (or waits paused) the player's panel sits under the list.
        let st = media::status();
        let on = st.state != State::Stopped;
        self.now_on.set(on);
        let list_end = if on { bottom() - 4 - PANEL_H } else { bottom() - 4 };
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, list_end - top), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        if on {
            self.player_panel(list_end + 2, st.kind);
        }
    }

    /// The player: what plays, its place (a slider between the time heard and the time
    /// left) and its buttons, from `y` down.
    fn player_panel(&self, y: i32, kind: media::Kind) {
        let s = pda::screen();
        let sh = Font::Small.height();
        let _ = ctl::add(NOW, Kind::Label, Rect::new(2, y, s.width - 4, sh), "", 0);
        let _ = ctl::set_font(NOW, Font::Small);
        let ty = y + sh + 1;
        let _ = ctl::add(T_POS, Kind::Label, Rect::new(2, ty + 1, 40, sh), "", 0);
        let _ = ctl::set_font(T_POS, Font::Small);
        let _ = ctl::add(SLIDER, Kind::Slider, Rect::new(44, ty, s.width - 90, sh + 2), "", 0);
        let _ = ctl::add(T_LEFT, Kind::Label, Rect::new(s.width - 42, ty + 1, 40, sh), "", 0);
        let _ = ctl::set_font(T_LEFT, Font::Small);
        let (back, fwd) = jumps(kind);
        let (rw, ff) = (format!("-{}s", back / 1000), format!("+{}s", fwd / 1000));
        let buttons: [(u16, &str); 5] = [(B_PREV, "\u{ab}"), (B_RW, &rw), (B_PLAY, "Pause"), (B_FF, &ff), (B_NEXT, "\u{bb}")];
        let play_w = pda::text_width(Font::Std, "Pause").max(pda::text_width(Font::Std, "Play")) + 12;
        let width = |id: u16, l: &str| if id == B_PLAY { play_w } else { (pda::text_width(Font::Std, l) + 12).max(30) };
        let total: i32 = buttons.iter().map(|&(id, l)| width(id, l)).sum::<i32>() + 4 * (buttons.len() as i32 - 1);
        let mut x = (s.width - total) / 2;
        let by = ty + sh + 4;
        for &(id, l) in buttons.iter() {
            let w = width(id, l);
            let k = if id == B_RW || id == B_FF { Kind::Repeat } else { Kind::Button };
            let _ = ctl::add(id, k, Rect::new(x, by, w, Font::Std.height() + 4), l, 0);
            x += w + 4;
        }
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 2, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    /// A note where the list is empty (a label holds 63 bytes).
    fn info(&self, text: &str) {
        let s = pda::screen();
        let _ = ctl::add(INFO, Kind::Label, Rect::new(12, 70, s.width - 24, 90), text, 0);
        let _ = ctl::set_style(INFO, style::LABEL_WRAP);
    }

    /// The player's line, place and buttons set (not drawn), and the clock that moves them.
    fn set_now(&self) {
        let st = media::status();
        if st.state == State::Stopped {
            pda::set_timer(None);
            return;
        }
        let _ = ctl::set_text(B_PLAY, if st.state == State::Playing { "Pause" } else { "Play" });
        let t = if st.tags.title.is_empty() { audiobook::chapter_title(&st.name).to_string() } else { st.tags.title.clone() };
        let mark = if st.state == State::Playing { "Playing" } else { "Paused" };
        let text = if st.tags.artist.is_empty() { format!("{}: {}", mark, t) } else { format!("{}: {} - {}", mark, t, st.tags.artist) };
        let _ = ctl::set_text(NOW, &text);
        self.set_place(&st);
        pda::set_timer(if st.state == State::Playing { Some(1000) } else { None });
    }

    fn set_place(&self, st: &media::Status) {
        let len = st.length_ms.max(st.position_ms);
        let _ = ctl::set_text(T_POS, &mmss(st.position_ms));
        let _ = ctl::set_text(T_LEFT, &if len > 0 { format!("-{}", mmss(len - st.position_ms + 999)) } else { String::new() });
        let _ = ctl::set_range(SLIDER, 0, (len / 1000).max(1) as i32, 1);
        let _ = ctl::set_value(SLIDER, (st.position_ms / 1000) as i32);
    }

    /// The panel brought up to date; the screen laid out again if it came or went.
    fn show_now(&mut self) {
        let on = media::status().state != State::Stopped;
        if on != self.now_on.get() {
            return self.redraw();
        }
        self.set_now();
        if on {
            for id in [B_PLAY, NOW, T_POS, SLIDER, T_LEFT] {
                ctl::draw(id);
            }
        }
    }

    /// Each second while it plays: the place moves.
    fn tick(&mut self) {
        let st = media::status();
        if st.state != State::Playing || !self.now_on.get() {
            return self.show_now();
        }
        self.set_place(&st);
        for id in [T_POS, SLIDER, T_LEFT] {
            ctl::draw(id);
        }
        pda::set_timer(Some(1000));
    }

    /// Back or on by `ms` in what plays (past its end: the next one).
    fn jump(&mut self, ms: i64) {
        let st = media::status();
        if st.state == State::Stopped {
            return;
        }
        let to = st.position_ms as i64 + ms;
        if st.length_ms > 0 && to >= st.length_ms as i64 {
            if st.index + 1 < st.count {
                media::skip(1);
            }
            return;
        }
        media::seek(to.max(0) as u32);
        self.show_now();
    }

    fn show(&mut self, screen: Screen, sel: Option<usize>) {
        self.screen = screen;
        let rows: Vec<String> = match screen {
            Screen::Songs => {
                self.base("Music", Some(0));
                self.order.iter().map(|&i| self.song_row(i, false)).collect()
            }
            Screen::Albums => {
                self.base("Music", Some(1));
                self.albums.iter().map(|g| format!("{}\t{}", g.name, g.detail)).collect()
            }
            Screen::Artists => {
                self.base("Music", Some(2));
                self.artists.iter().map(|g| format!("{}\t{}", g.name, g.detail)).collect()
            }
            Screen::Group(album, g) => {
                let grp = if album { &self.albums[g] } else { &self.artists[g] };
                let title = grp.name.clone();
                let list = grp.songs.clone();
                self.base(&title, None);
                list.iter().map(|&i| self.song_row(i, album)).collect()
            }
            Screen::Shows => {
                self.base("Music", Some(3));
                self.shows.iter().map(|s| format!("{}\t{}", s.title, self.show_count(s))).collect()
            }
            Screen::Episodes(i) => {
                let t = self.shows[i].title.clone();
                self.base(&t, None);
                self.eps = podcast::parse_episodes(&fs::read_to_string(&format!("show{}.txt", self.shows[i].n)).unwrap_or_default());
                (0..self.eps.len()).map(|k| self.episode_row(i, k)).collect()
            }
            Screen::Books => {
                self.base("Music", Some(4));
                self.book_rows()
            }
            Screen::Chapters(i) => {
                let t = self.books[i].title.clone();
                self.base(&t, None);
                self.chapter_rows(i)
            }
        };
        let _ = ctl::set_items(LIST, &rows);
        if let Some(r) = sel.filter(|r| *r < rows.len()) {
            let _ = ctl::set_value(LIST, r as i32);
        }
        let x = match screen {
            Screen::Group(..) | Screen::Episodes(_) => button(B_BACK, 4, bottom(), "Back") + 8,
            Screen::Books => {
                let _ = ctl::set_row_menu(LIST, &["Play", "Chapters", "Start Over"]);
                let ws = button(B_SPEED, 4, bottom(), &audiobook::speed_name(self.speed));
                let wc = if self.books.is_empty() { 0 } else { button(B_CHAPTERS, 8 + ws, bottom(), "Chapters") + 4 };
                8 + ws + wc
            }
            Screen::Chapters(_) => {
                let _ = ctl::set_row_menu(LIST, &["Play", "Play from Start"]);
                let wb = button(B_BACK, 4, bottom(), "Back");
                let ws = button(B_SPEED, 8 + wb, bottom(), &audiobook::speed_name(self.speed));
                12 + wb + ws
            }
            Screen::Shows => {
                let _ = ctl::set_row_menu(LIST, &["Open", "Check", "Delete..."]);
                let wa = button(B_ADD, 4, bottom(), "Add...");
                let wc = button(B_CHECK, 8 + wa, bottom(), "Check");
                12 + wa + wc
            }
            _ => 4,
        };
        if let Screen::Episodes(_) = screen {
            let _ = ctl::set_row_menu(LIST, &["Play", "Download", "Delete File"]);
        }
        self.status_label(x);
        if rows.is_empty() {
            match screen {
                Screen::Shows => self.info("No podcasts yet. Choose Add and type a podcast's address."),
                Screen::Episodes(_) => self.info("No episodes the Almanac can play in this feed."),
                Screen::Books | Screen::Chapters(_) => self.info("No audiobooks yet. Copy each book's folder to PDA/audiobooks."),
                _ => self.info("No music yet. Copy MP3, Opus or WAV files to PDA/music."),
            }
        }
        self.set_now();
        self.set_download();
        pda::form_draw();
    }

    fn song_row(&self, i: usize, track: bool) -> String {
        let s = &self.songs[i];
        let t = if track && s.track > 0 { format!("{}. {}", s.track, s.shown_title()) } else { s.shown_title().to_string() };
        let len = if s.length_ms > 0 { mmss(s.length_ms) } else { String::new() };
        format!("{}\t{}", t, len)
    }

    fn show_count(&self, s: &Show) -> String {
        let prefix = format!("{}/", podcast::name_part(&s.title));
        match self.files.iter().filter(|f| f.starts_with(&prefix)).count() {
            0 => String::new(),
            1 => String::from("1 kept"),
            n => format!("{} kept", n),
        }
    }

    // ---- Podcasts --------------------------------------------------------------------

    fn read_files(&mut self) {
        self.files = fs::documents(DocKind::Podcast).unwrap_or_default().into_iter().collect();
    }

    fn ep_file(&self, show: usize, k: usize) -> Option<String> {
        let e = &self.eps[k];
        let ext = podcast::extension(&e.url, "")?;
        let clash = self.eps.iter().enumerate().any(|(j, o)| j != k && podcast::name_part(&o.title) == podcast::name_part(&e.title));
        Some(podcast::file_name(&self.shows[show].title, e, ext, clash))
    }

    fn episode_row(&self, show: usize, k: usize) -> String {
        let e = &self.eps[k];
        let info = match self.ep_file(show, k) {
            None => String::from("can't play"),
            Some(f) => {
                if self.dl.as_ref().is_some_and(|d| d.name == f) {
                    match self.dl.as_ref().and_then(|d| d.percent) {
                        Some(p) => format!("{}%", p),
                        None => String::from("getting"),
                    }
                } else if self.dl_queue.iter().any(|(n, id)| *n == self.shows[show].n && *id == e.id) {
                    String::from("waiting")
                } else if !self.files.contains(&f) {
                    if e.seconds >= 60 {
                        format!("{} min", (e.seconds + 30) / 60)
                    } else if e.seconds > 0 {
                        mmss(e.seconds * 1000)
                    } else {
                        String::from("not kept")
                    }
                } else {
                    match media::saved_position(media::Kind::Podcast, &f) {
                        media::Saved::Finished => String::from("played"),
                        media::Saved::At(ms) if e.seconds > 0 && ms / 1000 < e.seconds => {
                            format!("{} left", mmss((e.seconds - ms / 1000) * 1000))
                        }
                        media::Saved::At(ms) if ms > 0 => format!("at {}", mmss(ms)),
                        _ => String::from("kept"),
                    }
                }
            }
        };
        let t = if e.title.is_empty() { "(no title)" } else { &e.title };
        format!("{}\t{}", t, info)
    }

    fn play_episode(&mut self, show: usize, k: usize) {
        let Some(f) = self.ep_file(show, k) else {
            return dialog::status(Some("The Almanac can't play this kind of file."), 0);
        };
        if !self.files.contains(&f) {
            return self.download(show, k);
        }
        let from = match media::saved_position(media::Kind::Podcast, &f) {
            media::Saved::At(ms) => ms.saturating_sub(3000), // a little before
            _ => 0,
        };
        if let Err(e) = media::play(media::Kind::Podcast, &[f.as_str()], 0, from) {
            self.play_failed(e);
        }
    }

    fn download(&mut self, show: usize, k: usize) {
        let n = self.shows[show].n;
        let id = self.eps[k].id.clone();
        if self.dl.as_ref().is_some_and(|d| d.show == n && d.ep == id) || self.dl_queue.iter().any(|(s, e)| *s == n && *e == id) {
            return;
        }
        self.dl_queue.push((n, id));
        self.next_download();
        self.refresh_row(show, k);
    }

    fn next_download(&mut self) {
        while self.dl.is_none() && !self.dl_queue.is_empty() {
            let (n, id) = self.dl_queue.remove(0);
            let Some(si) = self.shows.iter().position(|s| s.n == n) else { continue };
            let eps = podcast::parse_episodes(&fs::read_to_string(&format!("show{}.txt", n)).unwrap_or_default());
            let Some(e) = eps.iter().find(|e| e.id == id) else { continue };
            let ext = podcast::extension(&e.url, "").unwrap_or("mp3");
            let clash = eps.iter().any(|o| o.id != e.id && podcast::name_part(&o.title) == podcast::name_part(&e.title));
            let name = podcast::file_name(&self.shows[si].title, e, ext, clash);
            match net::download(&e.url, media::Kind::Podcast, &name, true) {
                Ok(did) => self.dl = Some(Download { id: did, show: n, ep: id, name, percent: None }),
                Err(pda::Error::Denied) => {
                    self.dl_queue.clear();
                    pda::alert(AlertKind::Error, "Music", "Music is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
                }
                Err(_) => dialog::status(Some("The episode could not be asked for."), 0),
            }
        }
        self.show_download();
    }

    fn show_download(&self) {
        self.set_download();
        ctl::draw(STATUS);
    }

    fn set_download(&self) {
        let text = match &self.dl {
            Some(d) => {
                let more = if self.dl_queue.is_empty() { String::new() } else { format!(" (+{})", self.dl_queue.len()) };
                match d.percent {
                    Some(p) => format!("Getting {}%{}", p, more),
                    None => format!("Getting...{}", more),
                }
            }
            None => String::new(),
        };
        let _ = ctl::set_text(STATUS, &text);
    }

    /// The row of the episode being shown, drawn again.
    fn refresh_row(&mut self, show: usize, k: usize) {
        if self.screen == Screen::Episodes(show) && k < self.eps.len() {
            let rows: Vec<String> = (0..self.eps.len()).map(|j| self.episode_row(show, j)).collect();
            let sel = ctl::value(LIST).ok();
            let _ = ctl::set_items(LIST, &rows);
            if let Some(s) = sel.filter(|s| *s >= 0) {
                let _ = ctl::set_value(LIST, s);
            }
            ctl::draw(LIST);
        }
    }

    fn refresh_episodes(&mut self) {
        if let Screen::Episodes(i) = self.screen {
            self.refresh_row(i, 0);
        }
    }

    fn download_news(&mut self, id: i32, news: News) {
        let Some(d) = self.dl.as_mut().filter(|d| d.id == id) else { return };
        match news {
            News::Progress(p) => {
                if d.percent != p {
                    d.percent = p;
                    self.show_download();
                    self.refresh_episodes();
                }
            }
            News::Done(r) => {
                let a = net::answer(id);
                net::close(id);
                let d = self.dl.take().unwrap();
                let err = match (&r, &a) {
                    (Err(e), _) => Some(net_words(*e)),
                    (_, Ok(a)) if a.status >= 400 => Some("The site has no such episode."),
                    (_, Err(_)) => Some("Something went wrong."),
                    _ => None,
                };
                if let Some(e) = err {
                    dialog::status(Some(e), 3000);
                } else {
                    self.files.insert(d.name);
                }
                self.next_download();
                self.refresh_episodes();
            }
            _ => {}
        }
    }

    fn add(&mut self) {
        if self.shows.len() >= podcast::SHOWS_MAX {
            return dialog::status(Some("100 podcasts: delete one first."), 0);
        }
        let Some(t) = dialog::prompt("Add Podcast", "Address:", "", dialog::Input::Text, 400) else {
            return;
        };
        let Some(u) = url::from_typed(t.trim()) else {
            return dialog::status(Some("Type an address, such as example.org/podcast.xml"), 0);
        };
        self.request(&u, Job::Add { discovered: false });
    }

    fn request(&mut self, u: &str, job: Job) {
        match Request::get(u).max_bytes(FEED_MAX).send() {
            Ok(id) => {
                self.loading = Some((id, job, u.to_string()));
                let _ = ctl::set_text(STATUS, "Checking...");
                ctl::draw(STATUS);
            }
            Err(pda::Error::Denied) => {
                self.checks.clear();
                pda::alert(AlertKind::Error, "Music", "Music is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
            }
            Err(_) => {
                self.checks.clear();
                dialog::status(Some("The feed could not be asked for."), 0);
            }
        }
    }

    fn check(&mut self, which: Vec<u32>) {
        if self.loading.is_some() {
            return dialog::status(Some("Already checking."), 0);
        }
        if which.is_empty() {
            return dialog::status(Some("No podcasts yet: tap Add."), 0);
        }
        self.checks = which;
        self.found = 0;
        self.next_check();
    }

    fn next_check(&mut self) {
        while let Some(n) = (!self.checks.is_empty()).then(|| self.checks.remove(0)) {
            if let Some(s) = self.shows.iter().find(|s| s.n == n) {
                let u = s.url.clone();
                return self.request(&u, Job::Check(n));
            }
        }
        let msg = match self.found {
            0 => String::from("No new episodes"),
            1 => String::from("1 new episode"),
            k => format!("{} new episodes", k),
        };
        self.redraw();
        dialog::status(Some(&msg), 2000);
    }

    /// A feed's episodes kept: those with a file the Almanac can play.
    fn store(&mut self, n: u32, title: &str, items: Vec<feed::Item>) -> usize {
        let fresh: Vec<Episode> = items
            .into_iter()
            .filter_map(|it| {
                let e = it.enclosure?;
                podcast::extension(&e.url, &e.kind)?;
                Some(Episode { id: it.id, date: it.date, seconds: it.duration.unwrap_or(0), url: e.url, bytes: e.bytes, title: one_line(&it.title) })
            })
            .collect();
        let old = podcast::parse_episodes(&fs::read_to_string(&format!("show{}.txt", n)).unwrap_or_default());
        let prefix = format!("{}/", podcast::name_part(title));
        let files = &self.files;
        let (list, new) = podcast::merge(&old, fresh, |e| files.iter().any(|f| f.starts_with(&prefix) && f.contains(&podcast::name_part(&e.title))));
        let _ = fs::write(&format!("show{}.txt", n), podcast::episodes_text(&list));
        new
    }

    fn feed_done(&mut self, id: i32) {
        let Some((lid, job, u)) = self.loading.take() else {
            return net::close(id);
        };
        if lid != id {
            self.loading = Some((lid, job, u));
            return net::close(id);
        }
        let a = net::answer(id);
        let final_url = net::url(id);
        net::close(id);
        let u = if final_url.is_empty() { u } else { final_url };
        let err = match &a {
            Err(_) => Some("Something went wrong."),
            Ok(a) if a.error.is_some() => Some(net_words(a.error.unwrap())),
            Ok(a) if a.status >= 400 => Some("The site has no such page."),
            _ => None,
        };
        let text = a.as_ref().map(|a| html::decode(&a.body, &a.content_type)).unwrap_or_default();
        let _ = ctl::set_text(STATUS, "");
        ctl::draw(STATUS);
        match job {
            Job::Check(n) => {
                let title = self.shows.iter().find(|s| s.n == n).map(|s| s.title.clone()).unwrap_or_default();
                match err.map(|e| e.to_string()).or_else(|| match feed::parse(&text, &u) {
                    Some(f) => {
                        self.found += self.store(n, &title, f.items);
                        None
                    }
                    None => Some("It is not a feed any more.".to_string()),
                }) {
                    Some(e) => dialog::status(Some(&format!("{}: {}", title, e)), 3000),
                    None => {}
                }
                self.next_check();
            }
            Job::Add { discovered } => {
                if let Some(e) = err {
                    return dialog::status(Some(e), 3000);
                }
                let Some(f) = feed::parse(&text, &u) else {
                    if !discovered {
                        if let Some(fu) = feed::discover(&text, &u) {
                            return self.request(&fu, Job::Add { discovered: true });
                        }
                    }
                    pda::alert(AlertKind::Error, "Add Podcast", "No podcast feed was found at that address.", "OK");
                    return;
                };
                if self.shows.iter().any(|x| x.url == u) {
                    return dialog::status(Some("That podcast is already here."), 0);
                }
                let n = podcast::free_number(&self.shows);
                let title = if f.title.is_empty() { url::short(&u).to_string() } else { one_line(&f.title) };
                self.shows.push(Show { n, url: u, title: title.clone() });
                self.save_shows();
                let count = self.store(n, &title, f.items);
                let i = self.shows.len() - 1;
                self.show(Screen::Episodes(i), Some(0));
                dialog::status(Some(&format!("Added, {} episode{}", count, if count == 1 { "" } else { "s" })), 2000);
            }
        }
    }

    fn save_shows(&self) {
        let _ = fs::write("shows.txt", podcast::shows_text(&self.shows));
    }

    fn delete_show(&mut self, i: usize) {
        let q = format!("Delete the podcast \"{}\"? Its downloaded episodes stay on the card until you delete them.", self.shows[i].title);
        if pda::alert(AlertKind::Confirm, "Delete Podcast", &q, "Delete|Cancel") != Some(0) {
            return;
        }
        let s = self.shows.remove(i);
        let _ = fs::remove(&format!("show{}.txt", s.n));
        self.dl_queue.retain(|(n, _)| *n != s.n);
        self.save_shows();
        self.show(Screen::Shows, Some(i.saturating_sub(1)));
    }

    fn delete_file(&mut self, show: usize, k: usize) {
        let Some(f) = self.ep_file(show, k) else { return };
        if !self.files.contains(&f) {
            return dialog::status(Some("It is not on the card."), 0);
        }
        match fs::remove_document(DocKind::Podcast, &f) {
            Ok(()) => {
                self.files.remove(&f);
                self.refresh_row(show, k);
            }
            Err(_) => dialog::status(Some("It could not be deleted."), 0),
        }
    }

    // ---- Audiobooks -------------------------------------------------------------------

    fn read_books(&mut self) {
        self.books = audiobook::books(&fs::documents(DocKind::Audiobook).unwrap_or_default());
        self.places = alloc::vec![None; self.books.len()];
        self.speed = audiobook::parse_speed(&fs::read_to_string("books.txt").unwrap_or_default());
    }

    fn read_places(&self, b: usize) -> Vec<Place> {
        self.books[b]
            .chapters
            .iter()
            .map(|c| match media::saved_position(media::Kind::Audiobook, c) {
                media::Saved::Never => Place::Never,
                media::Saved::At(ms) => Place::At(ms),
                media::Saved::Finished => Place::Finished,
            })
            .collect()
    }

    fn places(&mut self, b: usize) -> &[Place] {
        if self.places[b].is_none() {
            self.places[b] = Some(self.read_places(b));
        }
        self.places[b].as_deref().unwrap_or(&[])
    }

    fn book_rows(&mut self) -> Vec<String> {
        let now = self.book_playing();
        (0..self.books.len())
            .map(|b| {
                let p = if now == Some(b) { String::from("\u{2022} now") } else { audiobook::progress(self.places(b)) };
                format!("{}\t{}", self.books[b].title, p)
            })
            .collect()
    }

    fn chapter_rows(&mut self, b: usize) -> Vec<String> {
        let places = self.places(b).to_vec();
        let st = media::status();
        let now = (st.state != State::Stopped && st.kind == media::Kind::Audiobook).then_some(st.name);
        self.books[b]
            .chapters
            .iter()
            .zip(places)
            .map(|(c, p)| {
                let info = match p {
                    _ if now.as_deref() == Some(c.as_str()) => String::from("\u{2022} now"),
                    Place::Never => String::new(),
                    Place::At(ms) => format!("at {}", mmss(ms)),
                    Place::Finished => String::from("played"),
                };
                format!("{}\t{}", audiobook::chapter_title(c), info)
            })
            .collect()
    }

    /// The book playing now, if one is.
    fn book_playing(&self) -> Option<usize> {
        let st = media::status();
        if st.state == State::Stopped || st.kind != media::Kind::Audiobook {
            return None;
        }
        self.books.iter().position(|b| b.chapters.contains(&st.name))
    }

    /// Plays book `b` from chapter `ch` at `from` ms, or from where it was left.
    fn play_book(&mut self, b: usize, at: Option<(usize, u32)>) {
        let (ch, from) = match at {
            Some(a) => a,
            None => match audiobook::resume(self.places(b)) {
                Some((ch, ms)) => (ch, ms.saturating_sub(3000)), // a little before
                None => {
                    if pda::alert(AlertKind::Confirm, "Audiobooks", "You've finished this book. Start it again?", "Start Over|Cancel") != Some(0) {
                        return;
                    }
                    (0, 0)
                }
            },
        };
        let names = self.books[b].chapters.clone();
        self.last_book = Some(b);
        match media::play(media::Kind::Audiobook, &names, ch.min(names.len().saturating_sub(1)), from) {
            Ok(()) => {
                if self.speed != 100 {
                    media::set_speed(self.speed);
                }
            }
            Err(e) => self.play_failed(e),
        }
    }

    fn play_chapter(&mut self, b: usize, ch: usize, from_start: bool) {
        let from = match self.places(b).get(ch) {
            Some(Place::At(ms)) if !from_start => ms.saturating_sub(3000),
            _ => 0,
        };
        self.play_book(b, Some((ch, from)));
    }

    fn choose_speed(&mut self) {
        let names: Vec<String> = audiobook::SPEEDS.iter().map(|&p| audiobook::speed_name(p)).collect();
        let sel = audiobook::SPEEDS.iter().position(|&p| p == self.speed);
        let Some(i) = dialog::choose("Playback Speed", &names, sel) else { return };
        self.speed = audiobook::SPEEDS[i];
        let _ = fs::write("books.txt", &audiobook::speed_text(self.speed));
        if self.book_playing().is_some() {
            media::set_speed(self.speed);
        }
        if matches!(self.screen, Screen::Books | Screen::Chapters(_)) {
            self.redraw();
        }
    }

    /// The places of the book playing (or last played) read again (one was saved), and its
    /// rows if shown.
    fn refresh_book(&mut self) {
        let Some(b) = self.book_playing().or(self.last_book) else { return };
        self.places[b] = Some(self.read_places(b));
        let rows = match self.screen {
            Screen::Books => self.book_rows(),
            Screen::Chapters(i) if i == b => self.chapter_rows(b),
            _ => return,
        };
        let sel = ctl::value(LIST).ok();
        let _ = ctl::set_items(LIST, &rows);
        if let Some(s) = sel.filter(|s| *s >= 0) {
            let _ = ctl::set_value(LIST, s);
        }
        ctl::draw(LIST);
    }

    // ---- Controls and menus ----------------------------------------------------------

    fn redraw(&mut self) {
        let sel = ctl::value(LIST).ok().filter(|v| *v >= 0).map(|v| v as usize);
        self.show(self.screen, sel);
    }

    fn back(&mut self) {
        match self.screen {
            Screen::Group(true, g) => self.show(Screen::Albums, Some(g)),
            Screen::Group(false, g) => self.show(Screen::Artists, Some(g)),
            Screen::Episodes(i) => self.show(Screen::Shows, Some(i)),
            Screen::Chapters(i) => self.show(Screen::Books, Some(i)),
            _ => {}
        }
    }

    fn tap(&mut self, row: usize) {
        match self.screen {
            Screen::Songs if row < self.order.len() => {
                let list = self.order.clone();
                self.play_songs(&list, row, false);
            }
            Screen::Albums if row < self.albums.len() => self.show(Screen::Group(true, row), None),
            Screen::Artists if row < self.artists.len() => self.show(Screen::Group(false, row), None),
            Screen::Group(album, g) => {
                let list = if album { self.albums[g].songs.clone() } else { self.artists[g].songs.clone() };
                if row < list.len() {
                    self.play_songs(&list, row, false);
                }
            }
            Screen::Shows if row < self.shows.len() => self.show(Screen::Episodes(row), None),
            Screen::Episodes(i) if row < self.eps.len() => self.play_episode(i, row),
            Screen::Books if row < self.books.len() => self.play_book(row, None),
            Screen::Chapters(b) if row < self.books[b].chapters.len() => self.play_chapter(b, row, false),
            _ => {}
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match id {
            TABS => {
                let s = [Screen::Songs, Screen::Albums, Screen::Artists, Screen::Shows, Screen::Books];
                if let Some(&sc) = s.get(value.max(0) as usize) {
                    self.show(sc, None);
                }
            }
            LIST if value >= 0 => self.tap(value as usize),
            B_BACK => self.back(),
            B_ADD => self.add(),
            B_CHECK => self.check(self.shows.iter().map(|s| s.n).collect()),
            B_PREV => {
                media::skip(-1); // this one's start, or past its first 3 s the one before
            }
            B_RW | B_FF => {
                let (back, fwd) = jumps(media::status().kind);
                self.jump(if id == B_RW { -(back as i64) } else { fwd as i64 });
            }
            SLIDER if value >= 0 => {
                media::seek(value as u32 * 1000);
                self.show_now();
            }
            B_CHAPTERS => {
                // the book chosen in the list, else the one playing, else the first
                let row = ctl::value(LIST).ok().filter(|r| *r >= 0).map(|r| r as usize);
                if let Some(b) = row.filter(|r| *r < self.books.len()).or(self.book_playing()).or((!self.books.is_empty()).then_some(0)) {
                    self.show(Screen::Chapters(b), None);
                }
            }
            B_PLAY => {
                if media::status().state == State::Playing {
                    media::pause();
                } else if !media::resume() {
                    dialog::status(Some("It could not go on: is a speaker or headphones there?"), 0);
                }
            }
            B_NEXT => {
                media::skip(1);
            }
            B_SPEED => self.choose_speed(),
            _ => {}
        }
    }

    fn row_menu(&mut self, row: usize, item: i32) {
        match self.screen {
            Screen::Shows if row < self.shows.len() => match item {
                0 => self.show(Screen::Episodes(row), None),
                1 => self.check(alloc::vec![self.shows[row].n]),
                2 => self.delete_show(row),
                _ => {}
            },
            Screen::Episodes(i) if row < self.eps.len() => match item {
                0 => self.play_episode(i, row),
                1 => self.download(i, row),
                2 => self.delete_file(i, row),
                _ => {}
            },
            Screen::Books if row < self.books.len() => match item {
                0 => self.play_book(row, None),
                1 => self.show(Screen::Chapters(row), None),
                2 => self.play_book(row, Some((0, 0))),
                _ => {}
            },
            Screen::Chapters(b) if row < self.books[b].chapters.len() => self.play_chapter(b, row, item == 1),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_SHUFFLE => {
                let list = match self.screen {
                    Screen::Group(true, g) => self.albums[g].songs.clone(),
                    Screen::Group(false, g) => self.artists[g].songs.clone(),
                    _ => self.order.clone(),
                };
                if list.is_empty() {
                    return dialog::status(Some("No songs to play."), 0);
                }
                self.play_songs(&list, 0, true);
            }
            M_RESCAN => {
                let _ = fs::remove("library.txt");
                self.scan();
                self.show(Screen::Songs, None);
            }
            M_ADD => self.add(),
            M_CHECK => self.check(self.shows.iter().map(|s| s.n).collect()),
            M_SPEED => self.choose_speed(),
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Music",
                    "Music 1.2 plays MP3, Opus and WAV files from the card's PDA/music folder, podcasts, and audiobooks from PDA/audiobooks (a folder for each book). It keeps playing when you close it: the note at the top of the app list opens Now Playing.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Music {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Music", M_SHUFFLE, "Shuffle", Some('S')),
            ("Music", M_RESCAN, "Read the Songs Again", None),
            ("Podcasts", M_ADD, "Add Podcast...", Some('A')),
            ("Podcasts", M_CHECK, "Check for New", Some('R')),
            ("Options", M_SPEED, "Audiobook Speed...", None),
            ("Options", M_ABOUT, "About Music", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut m = Music {
            screen: Screen::Songs,
            songs: Vec::new(),
            order: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            shows: podcast::parse_shows(&fs::read_to_string("shows.txt").unwrap_or_default()),
            eps: Vec::new(),
            files: BTreeSet::new(),
            loading: None,
            checks: Vec::new(),
            found: 0,
            dl: None,
            dl_queue: Vec::new(),
            now_on: Cell::new(false),
            books: Vec::new(),
            places: Vec::new(),
            speed: 100,
            last_book: None,
        };
        m.scan();
        m.read_files();
        m.read_books();
        // What plays now, if it is a podcast: opened on its show.
        let st = media::status();
        let start = if st.state != State::Stopped && st.kind == media::Kind::Podcast {
            let show = st.name.split('/').next().unwrap_or("");
            m.shows.iter().position(|s| podcast::name_part(&s.title) == show).map(Screen::Episodes)
        } else {
            m.book_playing().map(Screen::Chapters) // an audiobook: opened on its chapters
        };
        m.show(start.unwrap_or(Screen::Songs), None);
        m
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news } if self.dl.as_ref().is_some_and(|d| d.id == id) => self.download_news(id, news),
            Event::Net { id, news: News::Done(_) } => self.feed_done(id),
            Event::Media(n) => {
                self.show_now();
                if matches!(n, MediaNews::State(State::Paused | State::Stopped) | MediaNews::Track(_)) {
                    self.refresh_episodes(); // a place was saved
                    self.refresh_book();
                }
            }
            Event::Timer => self.tick(),
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { row, item, .. } if row >= 0 => self.row_menu(row as usize, item),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }

    fn stop(&mut self) {
        // The music goes on; a download stops (its .part is kept and continued next time).
        if let Some(d) = self.dl.take() {
            net::close(d.id);
        }
        if let Some((id, ..)) = self.loading.take() {
            net::close(id);
        }
    }
}

pda::app!(Music);
