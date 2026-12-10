//! Web text for the Almanac's card apps (Browser, Feeds): no device calls, so it is tested
//! on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! - `doc`: a page as blocks of the text view's light Markdown, links as indexes, parts,
//!   ASCII folding (the device's fonts draw ASCII only)
//! - `html`, `gem`: HTML and Gemtext to a `Doc`
//! - `url`: addresses typed and resolved (RFC 3986)
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod doc;
pub mod gem;
pub mod html;
pub mod url;
