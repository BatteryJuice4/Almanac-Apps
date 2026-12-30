//! The Almanac's Music app without device calls, so it is tested on the PC (`cargo test`
//! here; tests/run.sh runs it): the library of songs (tags kept in a cache file, grouped by
//! album and artist), podcast shows and their episodes, the names their files get, and
//! audiobooks (books, chapters, where a book goes on).
#![no_std]

extern crate alloc;

pub mod audiobook;
pub mod library;
pub mod podcast;

use alloc::format;
use alloc::string::String;

/// "3:07", or "1:02:03" past an hour.
pub fn mmss(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Text for a field of a tab-separated line: no tabs or line ends.
pub(crate) fn field(s: &str) -> String {
    s.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect()
}

/// Ordering that ignores case (ASCII) and a leading "The ".
pub(crate) fn sort_key(s: &str) -> String {
    let t = s.trim();
    let t = if t.len() > 4 && t[..4].eq_ignore_ascii_case("the ") { &t[4..] } else { t };
    t.to_ascii_lowercase()
}

#[cfg(test)]
mod tests;
