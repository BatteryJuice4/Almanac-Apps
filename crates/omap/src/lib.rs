//! Offline maps for the Almanac's Maps app, without device calls, so it is tested on the
//! PC (`cargo test` here; tests/run.sh runs it).
//!
//! - `geo`: Web Mercator "world units" (2^30 for the world, as tools/mkmap.py writes them),
//!   degrees, distances
//! - `file`: the map file's header, tile index, features, names and search table
//! - `canvas`: a 1-bit picture with thick lines, patterned areas and dots
//! - `render`: a map view drawn into a canvas, with labels placed so they don't overlap
//! - `gpx`: the points of a GPX track
//! - `route`: the quickest way along the roads on foot, by bicycle or by car, with steps
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod canvas;
pub mod file;
pub mod geo;
pub mod gpx;
pub mod render;
pub mod route;
