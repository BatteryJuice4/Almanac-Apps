//! Bibles for Almanac card apps (no device calls; tested on the PC): the `.bible` file
//! (`file.rs`: reader and writer), the sources it is made from (`usfm.rs`), a chapter's
//! markup (`markup.rs`), references as typed (`refs.rs`), the search index
//! (`search.rs`), folding text for comparing (`fold.rs`), the reader's bookmarks,
//! highlights and notes (`marks.rs`), and making files a step at a time in little memory
//! (`convert.rs`, with `zip.rs` and `inflate.rs` for zipped sources). The app's design is in the
//! repo's `docs/bible.md`.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod books;
pub mod convert;
pub mod file;
pub mod fold;
pub mod inflate;
pub mod markup;
pub mod marks;
pub mod plans;
pub mod refs;
pub mod render;
pub mod search;
pub mod usfm;
pub mod xref;
pub mod zip;

pub use convert::make;
pub use file::{Bible, BookInfo, ChapterInfo, Source};
pub use refs::Ref;
