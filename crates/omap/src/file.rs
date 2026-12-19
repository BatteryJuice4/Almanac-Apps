//! The map file tools/mkmap.py writes (its format is described there): the header, the
//! tile index, a tile's features, the names and the search table. The app reads the parts
//! it needs from the card; this module only decodes bytes.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::geo::TILE_SHIFT;

/// The header's length in version 3 (versions 1 and 2: 96 bytes; read 128, files are bigger).
pub const HEADER_LEN: usize = 128;
const HEADER_LEN_V2: usize = 96;
pub const INDEX_ENTRY: usize = 20;
pub const SEARCH_ENTRY: usize = 16;

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn i32_at(b: &[u8], i: usize) -> i32 {
    u32_at(b, i) as i32
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub version: u16,
    /// South, west, north, east in degrees.
    pub bbox: [f64; 4],
    pub tiles: u32,
    pub index_off: u32,
    pub names_off: u32,
    pub names_len: u32,
    pub search_off: u32,
    pub search_count: u32,
    /// The first and last tiles (x, y).
    pub tile_min: (u32, u32),
    pub tile_max: (u32, u32),
    pub title: String,
    /// The road graph for routes (version 3; zero before): the directory's offset and
    /// entries, the nodes in all, and the road shapes' offset and length.
    pub road_dir_off: u32,
    pub road_tiles: u32,
    pub road_nodes: u32,
    pub shapes_off: u32,
    pub shapes_len: u32,
}

impl Header {
    /// None if it is not a map file (or a newer one).
    pub fn parse(b: &[u8]) -> Option<Header> {
        if b.len() < HEADER_LEN_V2 || &b[..6] != b"ALMAP\0" {
            return None;
        }
        let version = u16::from_le_bytes([b[6], b[7]]);
        // 2: names and title in UTF-8; 3: the road graph too
        if !(1..=3).contains(&version) || (version == 3 && b.len() < HEADER_LEN) {
            return None;
        }
        let road = |i| if version >= 3 { u32_at(b, i) } else { 0 };
        let deg = |i| i32_at(b, i) as f64 / 1e7;
        let t = &b[68..96];
        let end = t.iter().position(|c| *c == 0).unwrap_or(t.len());
        Some(Header {
            version,
            bbox: [deg(12), deg(16), deg(20), deg(24)],
            tiles: u32_at(b, 28),
            index_off: u32_at(b, 32),
            names_off: u32_at(b, 36),
            names_len: u32_at(b, 40),
            search_off: u32_at(b, 44),
            search_count: u32_at(b, 48),
            tile_min: (u32_at(b, 52), u32_at(b, 56)),
            tile_max: (u32_at(b, 60), u32_at(b, 64)),
            title: String::from_utf8_lossy(&t[..end]).into_owned(),
            road_dir_off: road(96),
            road_tiles: road(100),
            road_nodes: road(104),
            shapes_off: road(108),
            shapes_len: road(112),
        })
    }

    /// The middle of the map in world units.
    pub fn center(&self) -> (i64, i64) {
        let (x0, y0) = crate::geo::project(self.bbox[2], self.bbox[1]);
        let (x1, y1) = crate::geo::project(self.bbox[0], self.bbox[3]);
        ((x0 + x1) / 2, (y0 + y1) / 2)
    }
}

/// Where a tile's bytes are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileRef {
    pub x: u32,
    pub y: u32,
    pub off: u32,
    pub len: u32,
    /// The length of its first part: the features shown below zoom 14.
    pub low_len: u32,
}

/// The tile index (`tiles` entries read from `index_off`).
pub fn parse_index(b: &[u8]) -> Vec<TileRef> {
    b.chunks_exact(INDEX_ENTRY)
        .map(|e| TileRef { x: u32_at(e, 0), y: u32_at(e, 4), off: u32_at(e, 8), len: u32_at(e, 12), low_len: u32_at(e, 16) })
        .collect()
}

/// The tile at (x, y) in an index sorted by (y, x).
pub fn find_tile(index: &[TileRef], x: u32, y: u32) -> Option<TileRef> {
    index.binary_search_by(|t| (t.y, t.x).cmp(&(y, x))).ok().map(|i| index[i])
}

pub mod kind {
    pub const MOTORWAY: u8 = 1;
    pub const TRUNK: u8 = 2;
    pub const PRIMARY: u8 = 3;
    pub const SECONDARY: u8 = 4;
    pub const TERTIARY: u8 = 5;
    pub const STREET: u8 = 6;
    pub const SERVICE: u8 = 7;
    pub const PATH: u8 = 8;
    pub const RAIL: u8 = 9;
    pub const RIVER: u8 = 10;
    pub const STREAM: u8 = 11;
    pub const WATER: u8 = 20;
    pub const PARK: u8 = 21;
    pub const WOOD: u8 = 22;
    pub const BUILDING: u8 = 23;
    pub const TOWN: u8 = 40;
    pub const VILLAGE: u8 = 41;
    pub const HAMLET: u8 = 42;
    pub const POI: u8 = 50;

    /// What a kind is called, for search results.
    pub fn words(k: u8) -> &'static str {
        match k {
            1..=8 => "road",
            RAIL => "railway",
            RIVER | STREAM => "river",
            WATER => "water",
            PARK => "park",
            WOOD => "wood",
            TOWN => "town",
            VILLAGE => "village",
            HAMLET => "place",
            _ => "place of interest",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: u8,
    pub min_zoom: u8,
    pub area: bool,
    pub id: u32,
    pub name: Option<u32>,
    /// World units.
    pub points: Vec<(i64, i64)>,
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        v |= ((c & 0x7F) as u64) << shift;
        if c < 0x80 {
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

fn zigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// The features of a tile's bytes (all of them, or its first part only), those shown at
/// `zoom` (min zoom <= zoom).
pub fn features(tx: u32, ty: u32, b: &[u8], zoom: u8) -> Vec<Feature> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        let (kind, min_zoom, flags) = (b[i], b[i + 1], b[i + 2]);
        i += 3;
        let Some(id) = varint(b, &mut i) else { break };
        let name = if flags & 1 != 0 {
            match varint(b, &mut i) {
                Some(n) => Some(n as u32),
                None => break,
            }
        } else {
            None
        };
        let Some(n) = varint(b, &mut i) else { break };
        let (mut x, mut y) = ((tx as i64) << TILE_SHIFT, (ty as i64) << TILE_SHIFT);
        let mut points = Vec::with_capacity(if min_zoom <= zoom { n as usize } else { 0 });
        let mut bad = false;
        for _ in 0..n {
            match (varint(b, &mut i), varint(b, &mut i)) {
                (Some(dx), Some(dy)) => {
                    x += zigzag(dx);
                    y += zigzag(dy);
                    if min_zoom <= zoom {
                        points.push((x, y));
                    }
                }
                _ => {
                    bad = true;
                    break;
                }
            }
        }
        if bad {
            break;
        }
        if min_zoom <= zoom {
            out.push(Feature { kind, min_zoom, area: flags & 2 != 0, id: id as u32, name, points });
        }
    }
    out
}

/// The name at an offset of the names (`names_len` bytes read from `names_off`).
pub fn name_at(names: &[u8], off: u32) -> &str {
    let s = names.get(off as usize..).unwrap_or(&[]);
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    core::str::from_utf8(&s[..end]).unwrap_or("")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub kind: u8,
    pub x: i64,
    pub y: i64,
}

/// The search table's entries whose names hold `query` (case and accents ignored: "cafe"
/// finds "Café"), those starting with it first, then by name; at most `max`.
pub fn search(table: &[u8], names: &[u8], query: &str, max: usize) -> Vec<Place> {
    let q = webtext::doc::search_key(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut starts = Vec::new();
    let mut inside = Vec::new();
    for e in table.chunks_exact(SEARCH_ENTRY) {
        let name = name_at(names, u32_at(e, 0));
        let lower = webtext::doc::search_key(name);
        let hit = if lower.starts_with(&q) || lower.split([' ', '-', '\'']).any(|w| w.starts_with(&q)) {
            &mut starts
        } else if lower.contains(&q) {
            &mut inside
        } else {
            continue;
        };
        hit.push(Place { name: name.to_string(), kind: e[12], x: u32_at(e, 4) as i64, y: u32_at(e, 8) as i64 });
    }
    starts.extend(inside);
    starts.truncate(max);
    starts
}

#[cfg(test)]
pub mod tests_support {
    use alloc::vec::Vec;

    /// tests/data/maps/hedgely.osm through tools/mkmap.py, into build/.
    pub fn hedgely() -> Vec<u8> {
        let here = env!("CARGO_MANIFEST_DIR");
        let out = std::format!("{}/../../build/hedgely-test.map", here);
        let ok = std::process::Command::new("python3")
            .args([&std::format!("{}/../../tools/mkmap.py", here), &std::format!("{}/../../tests/data/maps/hedgely.osm", here), &out, "--title", "Hedgely"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "tools/mkmap.py failed");
        std::fs::read(out).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::hedgely;
    use super::*;

    #[test]
    fn reading() {
        let f = hedgely();
        // the apps' screen tests use a copy: it must be what mkmap.py makes now
        let here = env!("CARGO_MANIFEST_DIR");
        let kept = std::fs::read(std::format!("{}/../../tests/data/maps/device/maps/hedgely.map", here)).unwrap();
        assert!(kept == f, "tests/data/maps/device/maps/hedgely.map is stale: run tools/mkmap.py again");
        let h = Header::parse(&f).unwrap();
        assert_eq!(h.title, "Hedgely");
        assert_eq!(h.version, 3);
        assert!(h.road_tiles > 0 && h.road_nodes > 0 && h.shapes_len > 0);
        let mut old = f.clone();
        old[6] = 2; // version 2 files (no roads) still open, with only 96 bytes of header
        assert_eq!(Header::parse(&old[..96]).map(|h| (h.version, h.road_tiles)), Some((2, 0)));
        old[6] = 1; // and version 1 files (ASCII names)
        assert_eq!(Header::parse(&old).map(|h| h.version), Some(1));
        old[6] = 3;
        assert!(Header::parse(&old[..96]).is_none()); // version 3 needs its whole header
        old[6] = 4; // a newer one does not
        assert!(Header::parse(&old).is_none());
        assert!((h.bbox[0] - 51.75).abs() < 1e-6 && (h.bbox[1] + 1.25).abs() < 1e-6);
        let idx = parse_index(&f[h.index_off as usize..h.index_off as usize + h.tiles as usize * INDEX_ENTRY]);
        assert_eq!(idx.len(), h.tiles as usize);
        let names = &f[h.names_off as usize..(h.names_off + h.names_len) as usize];
        // High Street crosses the middle of the town
        let (cx, cy) = crate::geo::project(51.7600, -1.2340);
        let t = find_tile(&idx, (cx >> 16) as u32, (cy >> 16) as u32).unwrap();
        let all = features(t.x, t.y, &f[t.off as usize..(t.off + t.len) as usize], 18);
        let high = all.iter().find(|x| x.name.map(|n| name_at(names, n)) == Some("High Street")).unwrap();
        assert_eq!((high.kind, high.min_zoom, high.area), (kind::PRIMARY, 11, false));
        assert!(high.points.len() >= 2);
        // the first part holds only what is shown below zoom 14; zoom 11 hides the rest
        let low = features(t.x, t.y, &f[t.off as usize..(t.off + t.low_len) as usize], 18);
        assert!(low.iter().all(|x| x.min_zoom <= 13) && low.len() < all.len());
        assert!(features(t.x, t.y, &f[t.off as usize..(t.off + t.len) as usize], 11).iter().all(|x| x.min_zoom <= 11));
        assert!(Header::parse(b"nope").is_none());
        // search: word starts first, then inside
        let table = &f[h.search_off as usize..h.search_off as usize + h.search_count as usize * SEARCH_ENTRY];
        let r: Vec<String> = search(table, names, "hedg", 10).into_iter().map(|p| p.name).collect();
        assert_eq!(r, ["Hedgely", "Hedgely Park", "Hedgely Station", "Upper Hedgely"]);
        let r: Vec<String> = search(table, names, "CAFE", 10).into_iter().map(|p| p.name).collect();
        assert_eq!(r, ["Café Béa"]);
        let r: Vec<String> = search(table, names, "Café", 10).into_iter().map(|p| p.name).collect();
        assert_eq!(r, ["Café Béa"]); // an accent typed
        let r: Vec<String> = search(table, names, "ley", 10).into_iter().map(|p| p.name).collect();
        assert_eq!(r, ["Wend Valley Line"]); // inside a word
    }
}
