//! The reader's own marks, kept by book code and verse so they work in every
//! translation: bookmarks and highlights in `marks.txt`, notes as Markdown.
//!
//! `marks.txt`, one a line, newest last:
//!
//! ```text
//! 2026-12-10 JHN 3:16 bookmark
//! 2026-12-10 PSA 23:1 highlight 2
//! ```
//!
//! Notes: one file a book, `notes-JHN.md` (the app's folder has no subfolders), a heading
//! for each verse with the note under it, readable and editable on a computer:
//!
//! ```text
//! ## 3:16
//!
//! The whole gospel in a verse.
//! ```

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A verse anywhere: a book's code, a chapter and a verse number.
#[derive(Clone, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub struct Place {
    pub book: String,
    pub chapter: u16,
    pub verse: u16,
}

impl Place {
    pub fn new(book: &str, chapter: u16, verse: u16) -> Place {
        Place { book: book.to_string(), chapter, verse }
    }

    /// "JHN 3:16"
    pub fn parse(s: &str) -> Option<Place> {
        let (book, cv) = s.trim().split_once(' ')?;
        let (c, v) = cv.split_once(':')?;
        // a range ("1-6") keeps its first verse
        let v = v.split(|c: char| !c.is_ascii_digit()).next()?;
        Some(Place { book: book.to_string(), chapter: c.parse().ok()?, verse: v.parse().ok()? })
    }
}

impl core::fmt::Display for Place {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} {}:{}", self.book, self.chapter, self.verse)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    Bookmark,
    Highlight(u8),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mark {
    pub date: String,
    pub place: Place,
    pub kind: Kind,
}

/// The bookmarks and highlights.
#[derive(Default, Debug)]
pub struct Marks {
    pub list: Vec<Mark>,
}

impl Marks {
    pub fn parse(text: &str) -> Marks {
        let mut list = Vec::new();
        for line in text.lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.len() < 4 {
                continue;
            }
            let Some(place) = Place::parse(&format!("{} {}", w[1], w[2])) else { continue };
            let kind = match (w[3], w.get(4).and_then(|n| n.parse::<u8>().ok())) {
                ("bookmark", _) => Kind::Bookmark,
                ("highlight", Some(n)) if (1..=3).contains(&n) => Kind::Highlight(n),
                _ => continue, // a later app's kind: dropped on saving
            };
            list.push(Mark { date: w[0].to_string(), place, kind });
        }
        Marks { list }
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for m in &self.list {
            let k = match m.kind {
                Kind::Bookmark => "bookmark".to_string(),
                Kind::Highlight(n) => format!("highlight {}", n),
            };
            out.push_str(&format!("{} {} {}\n", m.date, m.place, k));
        }
        out
    }

    pub fn is_bookmarked(&self, p: &Place) -> bool {
        self.list.iter().any(|m| m.place == *p && m.kind == Kind::Bookmark)
    }

    pub fn set_bookmark(&mut self, p: &Place, on: bool, date: &str) {
        self.list.retain(|m| !(m.place == *p && m.kind == Kind::Bookmark));
        if on {
            self.list.push(Mark { date: date.to_string(), place: p.clone(), kind: Kind::Bookmark });
        }
    }

    /// The verse's highlight, 0 if none.
    pub fn highlight(&self, p: &Place) -> u8 {
        self.list
            .iter()
            .find_map(|m| match m.kind {
                Kind::Highlight(n) if m.place == *p => Some(n),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Sets a verse's highlight (0 takes it off).
    pub fn set_highlight(&mut self, p: &Place, n: u8, date: &str) {
        self.list.retain(|m| !(m.place == *p && matches!(m.kind, Kind::Highlight(_))));
        if n > 0 {
            self.list.push(Mark { date: date.to_string(), place: p.clone(), kind: Kind::Highlight(n) });
        }
    }

    /// A chapter's highlights: (verse, mark), for `render::Style`.
    pub fn chapter_marks(&self, book: &str, chapter: u16) -> Vec<(u16, u8)> {
        self.list
            .iter()
            .filter_map(|m| match m.kind {
                Kind::Highlight(n) if m.place.book == book && m.place.chapter == chapter => Some((m.place.verse, n)),
                _ => None,
            })
            .collect()
    }
}

/// The notes file for a book.
pub fn notes_file(book: &str) -> String {
    format!("notes-{}.md", book)
}

/// A book's notes: (chapter, verse, text), in the file's order.
pub fn parse_notes(text: &str) -> Vec<(u16, u16, String)> {
    let mut out: Vec<(u16, u16, String)> = Vec::new();
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            if let Some((c, v)) = h.trim().split_once(':') {
                if let (Ok(c), Ok(v)) = (c.trim().parse(), v.trim().parse()) {
                    out.push((c, v, String::new()));
                    continue;
                }
            }
        }
        if let Some(last) = out.last_mut() {
            last.2.push_str(line);
            last.2.push('\n');
        }
    }
    for n in &mut out {
        n.2 = n.2.trim().to_string();
    }
    out.retain(|n| !n.2.is_empty());
    out
}

/// Writes a book's notes back, in chapter and verse order.
pub fn notes_text(notes: &[(u16, u16, String)]) -> String {
    let mut sorted: Vec<&(u16, u16, String)> = notes.iter().filter(|n| !n.2.trim().is_empty()).collect();
    sorted.sort_by_key(|n| (n.0, n.1));
    let mut out = String::new();
    for (c, v, t) in sorted {
        out.push_str(&format!("## {}:{}\n\n{}\n\n", c, v, t.trim()));
    }
    out
}

/// Sets (or, when empty, removes) one note in a book's notes.
pub fn set_note(notes: &mut Vec<(u16, u16, String)>, chapter: u16, verse: u16, text: &str) {
    notes.retain(|n| !(n.0 == chapter && n.1 == verse));
    if !text.trim().is_empty() {
        notes.push((chapter, verse, text.trim().to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_round_trip() {
        let mut m = Marks::parse("2026-12-10 JHN 3:16 bookmark\n2026-12-10 PSA 23:1-6 highlight 2\nbad line\n2026-12-10 GEN 1:1 sparkle\n");
        assert_eq!(m.list.len(), 2);
        let jn = Place::new("JHN", 3, 16);
        assert!(m.is_bookmarked(&jn));
        assert_eq!(m.highlight(&Place::new("PSA", 23, 1)), 2);
        m.set_highlight(&jn, 1, "2026-12-11");
        m.set_bookmark(&jn, false, "");
        assert_eq!(m.chapter_marks("JHN", 3), [(16, 1)]);
        assert_eq!(m.to_text(), "2026-12-10 PSA 23:1 highlight 2\n2026-12-11 JHN 3:16 highlight 1\n");
    }

    #[test]
    fn notes_round_trip() {
        let mut n = parse_notes("# John\n\n## 3:16\n\nThe whole gospel.\nIn a verse.\n\n## 1:1\n\nThe Word.\n## 2:1\n\n");
        assert_eq!(n, [(3, 16, "The whole gospel.\nIn a verse.".to_string()), (1, 1, "The Word.".to_string())]);
        set_note(&mut n, 1, 1, "");
        set_note(&mut n, 2, 4, "Water to wine.");
        assert_eq!(notes_text(&n), "## 2:4\n\nWater to wine.\n\n## 3:16\n\nThe whole gospel.\nIn a verse.\n\n");
    }
}
