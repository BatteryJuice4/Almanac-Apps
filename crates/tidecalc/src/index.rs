//! The list of NOAA's tide stations with harmonic constants, built into the app as text
//! (`apps/tides.pda/stations.txt`, made by `tools/mktides.py stations`): a line a station,
//! `id|name|state|latitude|longitude`.
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub state: &'a str,
    pub lat: f64,
    pub lon: f64,
}

impl Entry<'_> {
    /// "Seattle, WA"
    pub fn label(&self) -> String {
        if self.state.is_empty() {
            String::from(self.name)
        } else {
            alloc::format!("{}, {}", self.name, self.state)
        }
    }
}

pub fn entries(text: &str) -> impl Iterator<Item = Entry<'_>> {
    text.lines().filter_map(|l| {
        let mut f = l.split('|');
        let (id, name, state, lat, lon) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
        Some(Entry { id, name, state, lat: lat.parse().ok()?, lon: lon.parse().ok()? })
    })
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// Stations whose name (or "name, state") holds every word typed, case aside; those whose
/// name starts with the first word first. At most `max`.
pub fn search<'a>(text: &'a str, query: &str, max: usize) -> Vec<Entry<'a>> {
    let words: Vec<String> = query.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).map(lower).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(bool, Entry<'a>)> = entries(text)
        .filter_map(|e| {
            let hay = lower(&e.label());
            words.iter().all(|w| hay.contains(w.as_str())).then(|| (!hay.starts_with(words[0].as_str()), e))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(b.1.name)));
    hits.into_iter().take(max).map(|h| h.1).collect()
}

/// The distance in kilometres between two places (haversine).
pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = core::f64::consts::PI / 180.0;
    let (la1, la2) = (a.0 * r, b.0 * r);
    let dla = la2 - la1;
    let dlo = (b.1 - a.1) * r;
    let h = libm::sin(dla / 2.0) * libm::sin(dla / 2.0) + libm::cos(la1) * libm::cos(la2) * libm::sin(dlo / 2.0) * libm::sin(dlo / 2.0);
    2.0 * 6371.0 * libm::asin(libm::sqrt(h.min(1.0)))
}

/// The `max` stations nearest (lat, lon), nearest first, with their distances.
pub fn nearest(text: &str, lat: f64, lon: f64, max: usize) -> Vec<(Entry<'_>, f64)> {
    let mut all: Vec<(Entry<'_>, f64)> = entries(text).map(|e| {
        let d = km((lat, lon), (e.lat, e.lon));
        (e, d)
    }).collect();
    all.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(core::cmp::Ordering::Equal));
    all.truncate(max);
    all
}
