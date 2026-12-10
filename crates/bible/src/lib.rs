//! Bibles for Almanac card apps (no device calls; tested on the PC): the `.bible` file
//! (`file.rs`: reader and writer), the sources it is made from (`usfm.rs`), a chapter's
//! markup (`markup.rs`), references as typed (`refs.rs`), the search index
//! (`search.rs`), folding text for comparing (`fold.rs`) and the reader's bookmarks,
//! highlights and notes (`marks.rs`). The app's design is in the
//! repo's `docs/bible.md`.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod books;
pub mod file;
pub mod fold;
pub mod markup;
pub mod marks;
pub mod refs;
pub mod render;
pub mod search;
pub mod usfm;

use alloc::vec::Vec;

pub use file::{Bible, BookInfo, ChapterInfo, Source};
pub use refs::Ref;

/// A whole `.bible` file from a translation's books, with its search index.
pub fn make(about: &[(&str, &str)], books_in: &[usfm::Book]) -> Vec<u8> {
    let mut sorted: Vec<&usfm::Book> = books_in.iter().filter(|b| !b.chapters.is_empty()).collect();
    sorted.sort_by_key(|b| books::order(&b.code)); // as file::write orders them
    let index = search::build(&sorted);
    file::write(about, books_in, &index)
}
