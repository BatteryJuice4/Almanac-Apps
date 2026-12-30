//! Web text for the Almanac's card apps (Browser, Feeds): no device calls, so it is tested
//! on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! - `doc`: a page as blocks of the text view's light Markdown, links as indexes, parts,
//!   ASCII folding (the device's fonts draw ASCII only)
//! - `html`, `gem`: HTML and Gemtext to a `Doc`; `gopher`: Gopher addresses, menus, text files
//! - `dom`, `css`: a page as a tree, and the CSS that changes its text
//! - `article`: a page's main article (the Browser's Article View)
//! - `url`: addresses typed and resolved (RFC 3986)
//! - `form`: web forms: their fields, their controls in the text (`f:FORM.FIELD`), what is sent
//! - `feed`, `date`: RSS and Atom feeds, their dates
//! - `speak`: a page read aloud: its pieces, and which match a word heard is
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod article;
pub mod date;
pub mod doc;
pub mod feed;
pub mod form;
pub mod gem;
pub mod gopher;
pub mod dom;
pub mod css;
pub mod html;
pub mod speak;
pub mod url;
