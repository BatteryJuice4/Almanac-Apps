//! Podcast shows and their episodes. `shows.txt` in the app's folder: a show a line, its
//! number, feed address and title, tabs between. Each show's episodes, newest first, in
//! `show<N>.txt`: id, date (seconds, -1 if none), length in seconds (0 if not given), the
//! file's address, its size in bytes, and the title. Downloaded episodes live in the card's
//! `PDA/podcasts/<show>/`, named by [`file_name`].
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::field;

/// The most shows, and the most episodes kept for one.
pub const SHOWS_MAX: usize = 100;
pub const EPISODES_MAX: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Show {
    pub n: u32,
    pub url: String,
    pub title: String,
}

pub fn parse_shows(text: &str) -> Vec<Show> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            Some(Show { n: f.next()?.parse().ok()?, url: f.next()?.to_string(), title: f.next()?.to_string() })
        })
        .take(SHOWS_MAX)
        .collect()
}

pub fn shows_text(shows: &[Show]) -> String {
    shows.iter().map(|s| format!("{}\t{}\t{}\n", s.n, field(&s.url), field(&s.title))).collect()
}

/// A number no show has.
pub fn free_number(shows: &[Show]) -> u32 {
    shows.iter().map(|s| s.n).max().map_or(1, |m| m + 1)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Episode {
    pub id: String,
    pub date: Option<i64>,
    pub seconds: u32,
    pub url: String,
    pub bytes: u64,
    pub title: String,
}

pub fn parse_episodes(text: &str) -> Vec<Episode> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(6, '\t').collect();
            if f.len() < 6 || f[3].is_empty() {
                return None;
            }
            let d: i64 = f[1].parse().unwrap_or(-1);
            Some(Episode {
                id: f[0].to_string(),
                date: if d < 0 { None } else { Some(d) },
                seconds: f[2].parse().unwrap_or(0),
                url: f[3].to_string(),
                bytes: f[4].parse().unwrap_or(0),
                title: f[5].to_string(),
            })
        })
        .collect()
}

pub fn episodes_text(eps: &[Episode]) -> String {
    eps.iter()
        .map(|e| {
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                field(&e.id),
                e.date.unwrap_or(-1),
                e.seconds,
                field(&e.url),
                e.bytes,
                field(&e.title)
            )
        })
        .collect()
}

/// A fresh list from the feed merged with the one kept: the feed's order (newest first),
/// episodes it no longer has kept after them while their file is there (`kept`), at most
/// [`EPISODES_MAX`]. Returns the list and how many are new.
pub fn merge(old: &[Episode], fresh: Vec<Episode>, kept: impl Fn(&Episode) -> bool) -> (Vec<Episode>, usize) {
    let new = fresh.iter().filter(|e| !old.iter().any(|o| o.id == e.id)).count();
    let mut out = fresh;
    out.truncate(EPISODES_MAX);
    for o in old {
        if !out.iter().any(|e| e.id == o.id) && kept(o) {
            out.push(o.clone());
        }
    }
    out.sort_by(|a, b| b.date.unwrap_or(i64::MIN).cmp(&a.date.unwrap_or(i64::MIN)));
    (out, new)
}

/// The player's kind of file from an address's extension or a MIME type: "mp3", "opus",
/// "wav", or None when the Almanac can't play it (AAC in .m4a, for one).
pub fn extension(url: &str, mime: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').next().unwrap_or("");
    if let Some((_, ext)) = last.rsplit_once('.') {
        match ext.to_ascii_lowercase().as_str() {
            "mp3" => return Some("mp3"),
            "opus" | "ogg" | "oga" => return Some("opus"),
            "wav" => return Some("wav"),
            "m4a" | "aac" | "mp4" | "m4b" => return None,
            _ => {}
        }
    }
    match mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/ogg" | "audio/opus" => Some("opus"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        _ => None,
    }
}

/// A part of a file name: characters a name can't hold become '-', spaces joined, no leading
/// dot, at most 60 bytes (on a character's edge).
pub fn name_part(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if out.len() + c.len_utf8() > 60 {
            break;
        }
        out.push(c);
    }
    let t = out.trim().trim_start_matches('.').trim().to_string();
    if t.is_empty() {
        "Untitled".to_string()
    } else {
        t
    }
}

/// Where an episode is kept in the podcasts folder: "<show>/<title>.<ext>"; two episodes with
/// one title are told apart by `id`'s hash.
pub fn file_name(show: &str, ep: &Episode, ext: &str, clash: bool) -> String {
    let mut base = name_part(&ep.title);
    if clash {
        let h = ep.id.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        base = format!("{} {:04x}", base, h & 0xffff);
    }
    format!("{}/{}.{}", name_part(show), base, ext)
}
