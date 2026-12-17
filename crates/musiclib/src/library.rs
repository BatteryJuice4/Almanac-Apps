//! The songs in the card's music folder, with their tags. Reading every file's tags takes a
//! while, so they are kept in a cache file (`library.txt` in the app's folder), one line a
//! song: name, size, title, artist, album, track, length in ms, tabs between. A song whose
//! size changed is read again.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{field, sort_key};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    /// Its name in the music folder, folders included ("Album/01 Song.mp3").
    pub name: String,
    pub size: u32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track: u32,
    pub length_ms: u32,
}

impl Song {
    /// Its title, or its file name without folders and extension.
    pub fn shown_title(&self) -> &str {
        if !self.title.trim().is_empty() {
            return self.title.trim();
        }
        let base = self.name.rsplit('/').next().unwrap_or(&self.name);
        base.rsplit_once('.').map_or(base, |(b, _)| b)
    }
}

/// The cache file's songs (lines that can't be read are left out).
pub fn parse_cache(text: &str) -> Vec<Song> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 7 || f[0].is_empty() {
                return None;
            }
            Some(Song {
                name: f[0].to_string(),
                size: f[1].parse().ok()?,
                title: f[2].to_string(),
                artist: f[3].to_string(),
                album: f[4].to_string(),
                track: f[5].parse().unwrap_or(0),
                length_ms: f[6].parse().unwrap_or(0),
            })
        })
        .collect()
}

pub fn cache_text(songs: &[Song]) -> String {
    let mut out = String::new();
    for s in songs {
        out.push_str(&alloc::format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            field(&s.name),
            s.size,
            field(&s.title),
            field(&s.artist),
            field(&s.album),
            s.track,
            s.length_ms
        ));
    }
    out
}

/// The cached song for `name` if its size is still `size`.
pub fn cached<'a>(cache: &'a [Song], name: &str, size: u32) -> Option<&'a Song> {
    cache.iter().find(|s| s.name == name && s.size == size)
}

/// A group of songs: an album or an artist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// The album's artist (the first song's), or how many albums an artist has.
    pub detail: String,
    /// Indexes into the songs, in playing order.
    pub songs: Vec<usize>,
}

pub const NO_ALBUM: &str = "(no album)";
pub const NO_ARTIST: &str = "(no artist)";

fn or<'a>(s: &'a str, none: &'a str) -> &'a str {
    if s.trim().is_empty() {
        none
    } else {
        s.trim()
    }
}

/// Every song by title.
pub fn by_title(songs: &[Song]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..songs.len()).collect();
    v.sort_by_cached_key(|&i| (sort_key(songs[i].shown_title()), songs[i].name.clone()));
    v
}

/// A song's place on its album: by track, then by name.
fn album_order(songs: &[Song], v: &mut [usize]) {
    v.sort_by_cached_key(|&i| (songs[i].track == 0, songs[i].track, songs[i].name.to_ascii_lowercase()));
}

/// The albums, by name; each album's songs by track. Songs with no album tag go together
/// under [`NO_ALBUM`], last.
pub fn albums(songs: &[Song]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (i, s) in songs.iter().enumerate() {
        let name = or(&s.album, NO_ALBUM);
        match groups.iter_mut().find(|g| g.name == name) {
            Some(g) => g.songs.push(i),
            None => groups.push(Group { name: name.to_string(), detail: s.artist.trim().to_string(), songs: alloc::vec![i] }),
        }
    }
    for g in groups.iter_mut() {
        album_order(songs, &mut g.songs);
        if let Some(&first) = g.songs.first() {
            g.detail = songs[first].artist.trim().to_string();
        }
    }
    groups.sort_by_cached_key(|g| (g.name == NO_ALBUM, sort_key(&g.name)));
    groups
}

/// The artists, by name; each one's songs by album, then track.
pub fn artists(songs: &[Song]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (i, s) in songs.iter().enumerate() {
        let name = or(&s.artist, NO_ARTIST);
        match groups.iter_mut().find(|g| g.name == name) {
            Some(g) => g.songs.push(i),
            None => groups.push(Group { name: name.to_string(), detail: String::new(), songs: alloc::vec![i] }),
        }
    }
    for g in groups.iter_mut() {
        g.songs.sort_by_cached_key(|&i| {
            let s = &songs[i];
            (sort_key(or(&s.album, "\u{10FFFF}")), s.track == 0, s.track, s.name.to_ascii_lowercase())
        });
        let mut albums: Vec<&str> = g.songs.iter().map(|&i| songs[i].album.trim()).filter(|a| !a.is_empty()).collect();
        albums.dedup();
        g.detail = match albums.len() {
            0 => String::new(),
            1 => String::from("1 album"),
            n => alloc::format!("{} albums", n),
        };
    }
    groups.sort_by_cached_key(|g| (g.name == NO_ARTIST, sort_key(&g.name)));
    groups
}

/// `order` mixed (Fisher–Yates with xorshift from `seed`), `first` kept first if it is in it.
pub fn shuffle(order: &mut [usize], seed: u64, first: Option<usize>) {
    let mut x = seed | 1;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for i in (1..order.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    if let Some(f) = first {
        if let Some(p) = order.iter().position(|&v| v == f) {
            order.swap(0, p);
        }
    }
}
