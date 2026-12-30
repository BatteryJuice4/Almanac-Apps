//! Audiobooks: the card's `PDA/audiobooks/`, a folder a book and its files the chapters
//! ("A Book/01 Chapter One.mp3"; a file by itself at the top is a book of one chapter). The
//! system's player keeps each chapter's place (pda.h revision 74); [`resume`] works out
//! where a book goes on from. The speed chosen is kept in the app's `books.txt`.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::sort_key;

/// The most books listed.
pub const BOOKS_MAX: usize = 500;

/// The speeds offered, in percent, and their names.
pub const SPEEDS: [u32; 6] = [75, 100, 125, 150, 175, 200];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    pub title: String,
    /// The files' names under `PDA/audiobooks/`, in reading order.
    pub chapters: Vec<String>,
}

/// Where a chapter was left (the player's saved place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Never,
    At(u32),
    Finished,
}

/// The books in a listing of the folder (names with folders, as `pda_doc_list` gives them),
/// by title; chapters in natural order ("2" before "10").
pub fn books(names: &[String]) -> Vec<Book> {
    let mut out: Vec<Book> = Vec::new();
    for n in names {
        let title = match n.split_once('/') {
            Some((folder, _)) => folder.to_string(),
            None => strip_ext(n).to_string(),
        };
        match out.iter().position(|b| b.title == title) {
            Some(i) => out[i].chapters.push(n.clone()),
            None if out.len() < BOOKS_MAX => out.push(Book { title, chapters: alloc::vec![n.clone()] }),
            None => {}
        }
    }
    for b in out.iter_mut() {
        b.chapters.sort_by(|a, c| natural_cmp(a, c));
    }
    out.sort_by(|a, b| natural_cmp(&sort_key(&a.title), &sort_key(&b.title)));
    out
}

/// A chapter's name to show: the file's name without its folders and ending.
pub fn chapter_title(name: &str) -> &str {
    strip_ext(name.rsplit('/').next().unwrap_or(name))
}

fn strip_ext(n: &str) -> &str {
    const ENDS: [&str; 4] = ["mp3", "opus", "ogg", "wav"];
    match n.rfind('.') {
        Some(i) if i > 0 && ENDS.iter().any(|e| n[i + 1..].eq_ignore_ascii_case(e)) => &n[..i],
        _ => n,
    }
}

/// Compares names with runs of digits taken as numbers, case ignored.
pub fn natural_cmp(a: &str, b: &str) -> core::cmp::Ordering {
    use core::cmp::Ordering;
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    loop {
        match (x.first(), y.first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let dx = x.iter().take_while(|c| c.is_ascii_digit()).count();
                let dy = y.iter().take_while(|c| c.is_ascii_digit()).count();
                let nx = trim_zeros(&x[..dx]);
                let ny = trim_zeros(&y[..dy]);
                let o = nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny));
                if o != Ordering::Equal {
                    return o;
                }
                x = &x[dx..];
                y = &y[dy..];
            }
            (Some(p), Some(q)) => {
                let o = p.to_ascii_lowercase().cmp(&q.to_ascii_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x = &x[1..];
                y = &y[1..];
            }
        }
    }
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let z = d.iter().take_while(|&&c| c == b'0').count();
    &d[z.min(d.len().saturating_sub(1))..]
}

/// Where a book goes on: the chapter after the last one heard to its end or left part way,
/// and the place in it (ms). `None` when every chapter has been heard (start again).
pub fn resume(places: &[Place]) -> Option<(usize, u32)> {
    let last = places.iter().rposition(|p| *p != Place::Never);
    match last {
        None => (!places.is_empty()).then_some((0, 0)),
        Some(i) => match places[i] {
            Place::At(ms) => Some((i, ms)),
            _ if i + 1 < places.len() => Some((i + 1, 0)),
            _ => None,
        },
    }
}

/// A book's line: how far it has got ("new", "3 of 12", "finished").
pub fn progress(places: &[Place]) -> String {
    if places.iter().all(|p| *p == Place::Never) {
        return String::from("new");
    }
    match resume(places) {
        None => String::from("finished"),
        Some(_) if places.len() == 1 => String::from("started"),
        Some((i, _)) => format!("{} of {}", i + 1, places.len()),
    }
}

/// "1x", "1.25x", "0.75x".
pub fn speed_name(percent: u32) -> String {
    let whole = percent / 100;
    let part = percent % 100;
    if part == 0 {
        format!("{}x", whole)
    } else if part % 10 == 0 {
        format!("{}.{}x", whole, part / 10)
    } else {
        format!("{}.{:02}x", whole, part)
    }
}

/// The speed kept in `books.txt` ("speed 125"), 100 if none or not one offered.
pub fn parse_speed(text: &str) -> u32 {
    text.lines()
        .find_map(|l| l.strip_prefix("speed ").and_then(|v| v.trim().parse::<u32>().ok()))
        .filter(|s| SPEEDS.contains(s))
        .unwrap_or(100)
}

pub fn speed_text(percent: u32) -> String {
    format!("speed {}\n", percent)
}
