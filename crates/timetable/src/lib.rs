//! Timetables of buses, trains and ferries, without device calls, so it is tested on the PC.
//!
//! The file is the one tools/mktransit.py makes from a GTFS feed (its format is described
//! there). It is read in parts through [`Source`], a few pages of it kept ([`file`]);
//! [`Timetable`] keeps the lines, the days and an index of the words in memory. Journeys are
//! planned in [`plan`].
//!
//! Days are days since 1970 and times whole minutes after the midnight a day starts with:
//! past 1440 for the small hours of the next one, below 0 for the day before.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod file;
pub mod plan;

use alloc::string::String;
use alloc::vec::Vec;

use dict::key_of;
pub use file::Source;
use file::{Pages, Scan};

pub const DAY: i32 = 1440;
const PLACE_LEN: u32 = 12;
/// Places a search looks at before it stops.
const LOOK_MAX: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// "12", "Red"
    pub name: String,
    pub long: String,
    /// GTFS's route_type: 0 tram, 1 metro, 2 train, 3 bus, 4 ferry...
    pub kind: u8,
}

impl Line {
    pub fn kind_word(&self) -> &'static str {
        match self.kind {
            0 | 5 => "Tram",
            1 => "Metro",
            2 | 12 => "Train",
            4 => "Ferry",
            6 => "Cable car",
            7 => "Funicular",
            _ => "Bus",
        }
    }
}

/// A stop or a station: where lines call, and where one can walk from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    /// Minutes to change there.
    pub change: i32,
    pub lines: Vec<u16>,
    /// (pattern, which of its stops)
    pub calls: Vec<(u32, u16)>,
    /// (place, minutes), nearest first
    pub walks: Vec<(u32, i32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub place: u32,
    /// Nobody gets on, nobody gets off.
    pub no_on: bool,
    pub no_off: bool,
    pub platform: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub start: i32,
    pub service: u16,
    pub profile: u16,
}

/// The runs of a line with the same stops, in order; none overtakes another.
#[derive(Clone, Debug, Default)]
pub struct Pattern {
    pub line: u16,
    pub to: String,
    pub stops: Vec<Stop>,
    /// For each profile, each stop's (arrival, departure) after the start.
    times: Vec<(u16, u16)>,
    pub runs: Vec<Run>,
}

impl Pattern {
    pub fn arrive(&self, run: usize, stop: usize) -> i32 {
        let r = &self.runs[run];
        r.start + self.times[r.profile as usize * self.stops.len() + stop].0 as i32
    }

    pub fn leave(&self, run: usize, stop: usize) -> i32 {
        let r = &self.runs[run];
        r.start + self.times[r.profile as usize * self.stops.len() + stop].1 as i32
    }

    /// The first run that leaves a stop at `t` or later, the runs that don't go that day too.
    fn from(&self, stop: usize, t: i32) -> usize {
        let (mut a, mut b) = (0, self.runs.len());
        while a < b {
            let m = (a + b) / 2;
            if self.leave(m, stop) < t {
                a = m + 1;
            } else {
                b = m;
            }
        }
        a
    }
}

/// A run leaving a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Departure {
    /// Minutes after the midnight of the day asked about.
    pub time: i32,
    pub line: u16,
    pub pattern: u32,
    pub run: u16,
    pub stop: u16,
    /// The day the run belongs to, less the day asked about (-1: last night's).
    pub day: i8,
}

pub struct Timetable<S: Source> {
    pages: Pages<S>,
    pub title: String,
    pub credit: String,
    /// The first and the last day it has.
    pub first: i32,
    pub last: i32,
    pub places: u32,
    pub patterns: u32,
    pub runs: u32,
    pub lines: Vec<Line>,
    services: Vec<u8>,
    service_len: usize,
    /// Each block's offset and first word.
    index: Vec<(u32, String)>,
    /// Where each part of the file is: offset and length.
    parts: [(u32, u32); 9],
}

const LINES: usize = 0;
const SERVICES: usize = 1;
const INDEX: usize = 2;
const WORDS: usize = 3;
const PLACES: usize = 4;
const DETAILS: usize = 5;
const TABLE: usize = 6;
const PATTERNS: usize = 7;
const CREDIT: usize = 8;

impl<S: Source> Timetable<S> {
    /// None if it isn't a timetable (or a newer kind), or can't be read.
    pub fn open(src: S) -> Option<Timetable<S>> {
        let mut pages = Pages::new(src);
        let h = pages.read(0, 128)?;
        if h.len() < 128 || &h[..6] != b"ALTRN\0" || h[6] != 1 || h[7] != 0 {
            return None;
        }
        let u = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
        let mut parts = [(0, 0); 9];
        for (i, p) in parts.iter_mut().enumerate() {
            *p = (u(36 + i * 8), u(40 + i * 8));
            p.0.checked_add(p.1)?;
        }
        let (first, last) = (u(8) as i32, u(12) as i32);
        if last < first || last - first > 4000 || u(16) as u64 * PLACE_LEN as u64 != parts[PLACES].1 as u64 || (u(20) as u64 + 1) * 4 != parts[TABLE].1 as u64 {
            return None;
        }
        let service_len = (last - first + 8) as usize / 8;
        let mut t = Timetable {
            pages,
            title: String::new(),
            credit: String::new(),
            first,
            last,
            places: u(16),
            patterns: u(20),
            runs: u(24),
            lines: Vec::new(),
            services: Vec::new(),
            service_len,
            index: Vec::new(),
            parts,
        };
        if parts[SERVICES].1 as u64 != u(32) as u64 * service_len as u64 {
            return None;
        }
        t.services = t.part(SERVICES)?;
        let b = t.part(CREDIT)?;
        let mut s = Scan::new(&b);
        t.title = s.string()?;
        t.credit = s.string()?;
        let b = t.part(LINES)?;
        let mut s = Scan::new(&b);
        for _ in 0..u(28) {
            t.lines.push(Line { name: s.string()?, long: s.string()?, kind: s.u8()? });
        }
        let b = t.part(INDEX)?;
        let mut s = Scan::new(&b);
        while !s.done() {
            let off = s.u32()?;
            t.index.push((off, s.short()?));
        }
        Some(t)
    }

    fn part(&mut self, i: usize) -> Option<Vec<u8>> {
        let (off, len) = self.parts[i];
        let b = self.pages.read(off, len as usize)?;
        (b.len() == len as usize).then_some(b)
    }

    /// `len` bytes of a part from `off`; None if they aren't all there.
    fn slice(&mut self, part: usize, off: u32, len: u32) -> Option<Vec<u8>> {
        let (at, all) = self.parts[part];
        if off.checked_add(len)? > all {
            return None;
        }
        let b = self.pages.read(at + off, len as usize)?;
        (b.len() == len as usize).then_some(b)
    }

    /// Whether a service runs on a day.
    fn runs_on(&self, service: u16, day: i32) -> bool {
        let d = day - self.first;
        d >= 0 && day <= self.last && self.services.get(service as usize * self.service_len + d as usize / 8).is_some_and(|b| b & 1 << (d % 8) != 0)
    }

    /// A place's details.
    pub fn place(&mut self, id: u32) -> Option<Place> {
        let b = self.details(id)?;
        let mut s = Scan::new(&b);
        let name = s.string()?;
        let change = s.u8()? as i32;
        let mut lines = Vec::new();
        for _ in 0..s.varint()? {
            let l = s.varint()? as u16;
            self.lines.get(l as usize)?;
            lines.push(l);
        }
        let mut calls = Vec::new();
        let mut p = 0u32;
        for _ in 0..s.varint()? {
            p = p.checked_add(s.varint()?)?;
            let k = s.varint()? as u16;
            if p >= self.patterns {
                return None;
            }
            calls.push((p, k));
        }
        let mut walks = Vec::new();
        for _ in 0..s.varint()? {
            let (to, min) = (s.varint()?, s.varint()? as i32);
            if to >= self.places || min > DAY {
                return None;
            }
            walks.push((to, min));
        }
        Some(Place { name, change, lines, calls, walks })
    }

    fn details(&mut self, id: u32) -> Option<Vec<u8>> {
        if id >= self.places {
            return None;
        }
        let end = id + 1 == self.places;
        let b = self.slice(PLACES, id * PLACE_LEN, PLACE_LEN * if end { 1 } else { 2 })?;
        let off = Scan::at(&b, 8).u32()?;
        let to = if end { self.parts[DETAILS].1 } else { Scan::at(&b, 20).u32()? };
        self.slice(DETAILS, off, to.checked_sub(off)?)
    }

    pub fn name(&mut self, id: u32) -> Option<String> {
        let b = self.details(id)?;
        Scan::new(&b).string()
    }

    /// Latitude and longitude, in millionths of a degree.
    pub fn position(&mut self, id: u32) -> Option<(i32, i32)> {
        if id >= self.places {
            return None;
        }
        let b = self.slice(PLACES, id * PLACE_LEN, 8)?;
        let mut s = Scan::new(&b);
        Some((s.u32()? as i32, s.u32()? as i32))
    }

    pub fn pattern(&mut self, id: u32) -> Option<Pattern> {
        let mut p = Pattern::default();
        self.read_pattern(id, &mut p)?;
        Some(p)
    }

    fn read_pattern(&mut self, id: u32, p: &mut Pattern) -> Option<()> {
        if id >= self.patterns {
            return None;
        }
        let b = self.slice(TABLE, id * 4, 8)?;
        let mut s = Scan::new(&b);
        let (off, end) = (s.u32()?, s.u32()?);
        let b = self.slice(PATTERNS, off, end.checked_sub(off)?)?;
        let mut s = Scan::new(&b);
        p.stops.clear();
        p.times.clear();
        p.runs.clear();
        p.line = s.varint()? as u16;
        self.lines.get(p.line as usize)?;
        p.to = s.string()?;
        let n = s.varint()?;
        for _ in 0..n {
            let v = s.varint()?;
            let platform = if v & 4 != 0 { s.string()? } else { String::new() };
            if v >> 3 >= self.places {
                return None;
            }
            p.stops.push(Stop { place: v >> 3, no_on: v & 1 != 0, no_off: v & 2 != 0, platform });
        }
        let profiles = s.varint()?;
        if p.stops.is_empty() {
            return None;
        }
        for _ in 0..profiles {
            let mut t = 0u32;
            p.times.push((0, 0));
            for _ in 1..n {
                let v = s.varint()?;
                let a = t.checked_add(v >> 1)?;
                t = a.checked_add(if v & 1 != 0 { s.varint()? } else { 0 })?;
                if t > 20_000 {
                    return None;
                }
                p.times.push((a as u16, t as u16));
            }
        }
        let mut start = 0u32;
        for _ in 0..s.varint()? {
            start = start.checked_add(s.varint()?)?;
            let service = s.varint()? as u16;
            let profile = if profiles > 1 { s.varint()? } else { 0 };
            if profile >= profiles || start > 20_000 {
                return None;
            }
            p.runs.push(Run { start: start as i32, service, profile: profile as u16 });
        }
        Some(())
    }

    /// The places with every word typed at the start of a word of theirs, those that start
    /// with the first one first, then by name.
    pub fn search(&mut self, typed: &str, max: usize) -> Option<Vec<u32>> {
        let key = key_of(typed);
        let words: Vec<&str> = words_of(&key).collect();
        // the longest word is in the fewest places
        let Some(&by) = words.iter().max_by_key(|w| w.len()) else { return Some(Vec::new()) };
        let mut found: Vec<u32> = Vec::new();
        let from = self.index.partition_point(|b| b.1.as_str() < by).saturating_sub(1);
        'blocks: for i in from..self.index.len() {
            let off = self.index[i].0;
            let end = self.index.get(i + 1).map_or(self.parts[WORDS].1, |b| b.0);
            let b = self.slice(WORDS, off, end.checked_sub(off)?)?;
            let mut s = Scan::new(&b);
            while !s.done() {
                let w = s.short()?;
                let place = s.varint()?;
                if w.starts_with(by) {
                    if !found.contains(&place) {
                        found.push(place);
                    }
                    if found.len() >= LOOK_MAX {
                        break 'blocks;
                    }
                } else if w.as_str() > by {
                    break 'blocks;
                }
            }
        }
        let mut out: Vec<(bool, u32)> = Vec::new();
        for id in found {
            let name = key_of(&self.name(id)?);
            if words.iter().all(|w| words_of(&name).any(|n| n.starts_with(w))) {
                out.push((!name.starts_with(words[0]), id));
            }
        }
        out.sort_unstable();
        Some(out.into_iter().take(max).map(|o| o.1).collect())
    }

    /// A place kept by its name and position, in a newer file too: the nearest of that name,
    /// within 2 km or so.
    pub fn locate(&mut self, name: &str, lat: i32, lon: i32) -> Option<u32> {
        let mut best: Option<(u32, u32)> = None;
        for id in self.search(name, LOOK_MAX)? {
            let (y, x) = self.position(id)?;
            let d = y.abs_diff(lat).saturating_add(x.abs_diff(lon));
            if d < 20_000 && best.is_none_or(|b| d < b.0) && self.name(id)? == name {
                best = Some((d, id));
            }
        }
        best.map(|b| b.1)
    }

    /// The places nearest to a position (millionths of a degree), with the metres to each.
    pub fn nearest(&mut self, lat: i32, lon: i32, max: usize) -> Option<Vec<(u32, u32)>> {
        // a degree is 111.32 km; the longitude's narrow with the cosine (a parabola is near enough)
        let c = cos_deg(lat as f32 / 1e6);
        let mut best: Vec<(u32, u32)> = Vec::new(); // (metres, place)
        let mut id = 0;
        while id < self.places {
            let n = (self.places - id).min(512);
            let b = self.slice(PLACES, id * PLACE_LEN, n * PLACE_LEN)?;
            for i in 0..n {
                let mut s = Scan::at(&b, (i * PLACE_LEN) as usize);
                let dy = (s.u32()? as i32).wrapping_sub(lat) as f32 * 0.11132;
                let dx = (s.u32()? as i32).wrapping_sub(lon) as f32 * 0.11132 * c;
                let d = root(dx * dx + dy * dy) as u32;
                if best.len() < max || d < best[best.len() - 1].0 {
                    let at = best.partition_point(|b| b.0 <= d);
                    best.insert(at, (d, id + i));
                    best.truncate(max);
                }
            }
            id += n;
        }
        Some(best.into_iter().map(|(d, p)| (p, d)).collect())
    }

    /// The next `max` runs to leave a place from `t` on, within a day.
    pub fn departures(&mut self, place: u32, day: i32, t: i32, max: usize) -> Option<Vec<Departure>> {
        let calls = self.place(place)?.calls;
        let mut out: Vec<Departure> = Vec::new();
        let mut p = Pattern::default();
        for (pattern, stop) in calls {
            self.read_pattern(pattern, &mut p)?;
            let k = stop as usize;
            if k + 1 >= p.stops.len() || p.stops[k].no_on {
                continue;
            }
            for off in -1..=1 {
                let shift = off * DAY;
                for run in p.from(k, t - shift)..p.runs.len() {
                    let time = p.leave(run, k) + shift;
                    if time >= t + DAY || (out.len() >= max && time >= out[max - 1].time) {
                        break;
                    }
                    if self.runs_on(p.runs[run].service, day + off) {
                        let d = Departure { time, line: p.line, pattern, run: run as u16, stop, day: off as i8 };
                        let at = out.partition_point(|o| (o.time, o.line) <= (time, p.line));
                        out.insert(at, d);
                        out.truncate(max);
                    }
                }
            }
        }
        Some(out)
    }
}

fn words_of(key: &str) -> impl Iterator<Item = &str> {
    key.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

fn cos_deg(d: f32) -> f32 {
    let x = d * 0.017_453_292;
    let x2 = x * x; // good to 0.001 up to 80 degrees
    (1.0 - x2 / 2.0 + x2 * x2 / 24.0 - x2 * x2 * x2 / 720.0).max(0.02)
}

/// Newton's square root: no_std has none.
fn root(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut r = f32::from_bits((v.to_bits() >> 1) + 0x1fbd_1df5);
    for _ in 0..3 {
        r = 0.5 * (r + v / r);
    }
    r
}

#[cfg(test)]
mod tests;
