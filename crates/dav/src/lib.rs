//! CalDAV (RFC 4791) and CardDAV (RFC 6352) for the Almanac's sync app, without device
//! calls, so it is tested on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! - `xml`: a small XML reader into a tree (names without their namespace prefix)
//! - `ms`: WebDAV multistatus answers (RFC 4918): each resource's href and properties
//! - `ical`: iCalendar and vCard lines; the device's to-dos as VTODOs and back
//! - `plan`: what a sync does, from the last sync's state, the server and the device
//! - `b64`: Base64 for HTTP Basic authentication
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod b64;
pub mod ical;
pub mod ms;
pub mod plan;
pub mod xml;
