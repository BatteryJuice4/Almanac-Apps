//! A map view drawn into a 1-bit canvas: woods, parks, water and buildings filled with
//! patterns, rivers, railways and paths as lines, roads as white bands with black edges
//! (bigger roads wider and drawn last), dots for places of interest, and labels placed
//! where they don't overlap one another (the caller draws their text, on the paper this
//! leaves behind each one).
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::canvas::{Canvas, Fill};
use crate::file::{self, kind, Feature};
use crate::geo::{self, TILE_SHIFT};

pub const ZOOM_MIN: u8 = 11;
pub const ZOOM_MAX: u8 = 19;

/// What part of the world a canvas shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The middle, in world units.
    pub cx: i64,
    pub cy: i64,
    pub zoom: u8,
    pub w: i32,
    pub h: i32,
}

impl View {
    fn shift(&self) -> u32 {
        22 - self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) as u32
    }

    pub fn to_screen(&self, p: (i64, i64)) -> (i32, i32) {
        let s = self.shift();
        let f = |v: i64, c: i64, half: i32| (((v - c) >> s).clamp(-1_000_000, 1_000_000) as i32) + half;
        (f(p.0, self.cx, self.w / 2), f(p.1, self.cy, self.h / 2))
    }

    pub fn to_world(&self, x: i32, y: i32) -> (i64, i64) {
        let s = self.shift();
        (self.cx + (((x - self.w / 2) as i64) << s), self.cy + (((y - self.h / 2) as i64) << s))
    }

    /// The tiles it shows (first x, first y, last x, last y), with a margin for wide roads.
    pub fn tiles(&self) -> (u32, u32, u32, u32) {
        let (x0, y0) = self.to_world(-16, -16);
        let (x1, y1) = self.to_world(self.w + 16, self.h + 16);
        let t = |v: i64| (v.max(0) >> TILE_SHIFT) as u32;
        (t(x0), t(y0), t(x1), t(y1))
    }

    pub fn meters_per_pixel(&self) -> f64 {
        geo::meters_per_unit(self.cy) * (1u64 << self.shift()) as f64
    }

    /// Moved by a number of pixels.
    pub fn pan(&mut self, dx: i32, dy: i32) {
        let s = self.shift();
        self.cx = (self.cx + ((dx as i64) << s)).clamp(0, geo::WORLD as i64);
        self.cy = (self.cy + ((dy as i64) << s)).clamp(0, geo::WORLD as i64);
    }
}

/// Where the map's tiles come from (the app reads them from the card and keeps a few).
pub trait Tiles {
    /// The tile's bytes (only its first part when `low_only`), or None if the map has no
    /// such tile.
    fn tile(&mut self, x: u32, y: u32, low_only: bool) -> Option<Vec<u8>>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Font {
    Small,
    Std,
    Bold,
}

/// Text for the caller to draw at (x, y), its top left; the canvas is paper under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub x: i32,
    pub y: i32,
    pub text: String,
    pub font: Font,
}

/// A road's (edge, middle) widths at a zoom; middle 0: a plain black line.
fn road_widths(k: u8, z: u8) -> (i32, i32) {
    let big = matches!(k, kind::MOTORWAY | kind::TRUNK | kind::PRIMARY);
    match z {
        0..=11 => (1, 0),
        12 => {
            if big {
                (3, 1)
            } else {
                (1, 0)
            }
        }
        13 => match k {
            kind::MOTORWAY | kind::TRUNK | kind::PRIMARY => (5, 3),
            kind::SECONDARY => (3, 1),
            _ => (1, 0),
        },
        14 | 15 => match k {
            kind::SERVICE => (1, 0),
            kind::TERTIARY | kind::STREET => (5, 3),
            _ => (7, 5),
        },
        16 => match k {
            kind::SERVICE => (3, 1),
            kind::TERTIARY | kind::STREET => (7, 5),
            _ => (9, 7),
        },
        _ => match k {
            kind::SERVICE => (5, 3),
            kind::TERTIARY | kind::STREET => (9, 7),
            _ => (11, 9),
        },
    }
}

fn area_fill(k: u8) -> Fill {
    match k {
        kind::WATER => Fill::Waves,
        kind::PARK => Fill::Dots,
        kind::WOOD => Fill::Hatch,
        _ => Fill::Half,
    }
}

struct Shape<'a> {
    f: &'a Feature,
    pts: Vec<(i32, i32)>,
}

/// Draws the view into the canvas (cleared first) and returns the labels to write.
/// `measure` gives a text's width and height in a font.
/// `name` gives the name at an offset of the map's names (the app reads them from the
/// card as needed).
pub fn draw(src: &mut dyn Tiles, name: &mut dyn FnMut(u32) -> Option<String>, v: &View, c: &mut Canvas, measure: &dyn Fn(Font, &str) -> (i32, i32)) -> Vec<Label> {
    c.clear();
    let z = v.zoom;
    let (tx0, ty0, tx1, ty1) = v.tiles();
    let mut feats: Vec<Feature> = Vec::new();
    if tx1.saturating_sub(tx0) <= 16 && ty1.saturating_sub(ty0) <= 16 {
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                if let Some(b) = src.tile(tx, ty, z < 14) {
                    feats.extend(file::features(tx, ty, &b, z));
                }
            }
        }
    }
    let shapes: Vec<Shape> = feats
        .iter()
        .map(|f| {
            let mut pts: Vec<(i32, i32)> = Vec::with_capacity(f.points.len());
            for p in &f.points {
                let s = v.to_screen(*p);
                if pts.last() != Some(&s) {
                    pts.push(s);
                }
            }
            Shape { f, pts }
        })
        .collect();

    // areas: woods and parks under water, buildings on top
    for k in [kind::WOOD, kind::PARK, kind::WATER, kind::BUILDING] {
        for s in shapes.iter().filter(|s| s.f.area && s.f.kind == k) {
            c.polygon(&s.pts, area_fill(k));
            if (k == kind::WATER && z >= 14) || (k == kind::BUILDING && z >= 17) {
                let mut ring = s.pts.clone();
                ring.push(s.pts[0]);
                c.polyline(&ring, 1, Fill::Solid, 0);
            }
        }
    }
    // water, railways, paths
    for s in shapes.iter().filter(|s| !s.f.area) {
        match s.f.kind {
            kind::RIVER => c.polyline(&s.pts, match z { 0..=13 => 1, 14 | 15 => 2, 16 => 3, _ => 5 }, Fill::Solid, 0),
            kind::STREAM => c.polyline(&s.pts, if z >= 16 { 2 } else { 1 }, Fill::Solid, 0),
            kind::RAIL => {
                if z >= 15 {
                    c.polyline(&s.pts, 3, Fill::Solid, 0);
                    c.polyline(&s.pts, 1, Fill::Clear, 4);
                } else {
                    c.polyline(&s.pts, 1, Fill::Solid, 0);
                }
            }
            kind::PATH => c.polyline(&s.pts, 1, Fill::Solid, 2),
            _ => {}
        }
    }
    // roads: every edge, then every middle, smaller roads first
    let order = [kind::SERVICE, kind::STREET, kind::TERTIARY, kind::SECONDARY, kind::PRIMARY, kind::TRUNK, kind::MOTORWAY];
    for k in order {
        for s in shapes.iter().filter(|s| s.f.kind == k && !s.f.area) {
            c.polyline(&s.pts, road_widths(k, z).0, Fill::Solid, 0);
        }
    }
    for k in order {
        let core = road_widths(k, z).1;
        if core > 0 {
            for s in shapes.iter().filter(|s| s.f.kind == k && !s.f.area) {
                c.polyline(&s.pts, core, Fill::Clear, 0);
            }
        }
    }
    // places of interest
    if z >= 16 {
        for s in shapes.iter().filter(|s| s.f.kind == kind::POI) {
            if let Some(p) = s.pts.first() {
                c.disc(p.0, p.1, 2, Fill::Solid);
            }
        }
    }

    // labels, most important first; each keeps its box clear
    let mut placed: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut labels = Vec::new();
    let mut seen_ids: Vec<u32> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();
    let mut put = |c: &mut Canvas, text: &str, font: Font, x: i32, y: i32, labels: &mut Vec<Label>| -> bool {
        let (w, h) = measure(font, text);
        let b = (x - 1, y - 1, x + w + 1, y + h + 1);
        if b.0 < 0 || b.1 < 0 || b.2 > c.w || b.3 > c.h || placed.iter().any(|p| b.0 < p.2 && p.0 < b.2 && b.1 < p.3 && p.1 < b.3) {
            return false;
        }
        placed.push(b);
        c.rect(b.0, b.1, b.2 - b.0, b.3 - b.1, Fill::Clear);
        labels.push(Label { x, y, text: text.to_string(), font });
        true
    };
    let mut name = |f: &Feature| f.name.and_then(|n| name(n)).filter(|n| !n.is_empty());
    for k in [kind::TOWN, kind::VILLAGE, kind::HAMLET] {
        let font = match k {
            kind::TOWN => Font::Bold,
            kind::VILLAGE => Font::Std,
            _ => Font::Small,
        };
        for s in shapes.iter().filter(|s| s.f.kind == k) {
            if let (Some(n), Some(p)) = (name(s.f), s.pts.first()) {
                let n = n.as_str();
                if !seen_ids.contains(&s.f.id) {
                    let (w, h) = measure(font, n);
                    if put(c, n, font, p.0 - w / 2, p.1 - h / 2, &mut labels) {
                        seen_ids.push(s.f.id);
                    }
                }
            }
        }
    }
    if z >= 17 {
        for s in shapes.iter().filter(|s| s.f.kind == kind::POI) {
            if let (Some(n), Some(p)) = (name(s.f), s.pts.first()) {
                let (_, th) = measure(Font::Small, &n);
                put(c, &n, Font::Small, p.0 + 5, p.1 - th / 2, &mut labels);
            }
        }
    }
    if z >= 15 {
        for k in [kind::MOTORWAY, kind::TRUNK, kind::PRIMARY, kind::SECONDARY, kind::TERTIARY, kind::STREET] {
            if k >= kind::TERTIARY && z < 16 {
                continue;
            }
            for s in shapes.iter().filter(|s| s.f.kind == k && !s.f.area) {
                let Some(n) = name(s.f) else { continue };
                if seen_names.contains(&n) {
                    continue;
                }
                // along its longest stretches on the screen: the middle, then either side
                let (tw, th) = measure(Font::Small, &n);
                let mut segs: Vec<((i32, i32), (i32, i32))> =
                    s.pts.windows(2).filter_map(|w| crate::canvas::clip(w[0], w[1], 0, 0, c.w - 1, c.h - 1)).collect();
                segs.sort_by_key(|(a, b)| -((a.0 - b.0).abs() + (a.1 - b.1).abs()));
                'seg: for (a, b) in segs.iter().take(4) {
                    for t in [2, 1, 3] {
                        let (mx, my) = (a.0 + (b.0 - a.0) * t / 4, a.1 + (b.1 - a.1) * t / 4);
                        if put(c, &n, Font::Small, mx - tw / 2, my - th / 2, &mut labels) {
                            seen_names.push(n);
                            break 'seg;
                        }
                    }
                }
            }
        }
    }
    if z >= 14 {
        for s in shapes.iter().filter(|s| s.f.area && matches!(s.f.kind, kind::WATER | kind::PARK | kind::WOOD)) {
            let Some(n) = name(s.f) else { continue };
            if seen_names.contains(&n) || s.pts.is_empty() {
                continue;
            }
            let x0 = s.pts.iter().map(|p| p.0).min().unwrap_or(0).max(0);
            let x1 = s.pts.iter().map(|p| p.0).max().unwrap_or(0).min(c.w);
            let y0 = s.pts.iter().map(|p| p.1).min().unwrap_or(0).max(0);
            let y1 = s.pts.iter().map(|p| p.1).max().unwrap_or(0).min(c.h);
            let (tw, th) = measure(Font::Small, &n);
            if x1 - x0 > tw && y1 - y0 > th && put(c, &n, Font::Small, (x0 + x1 - tw) / 2, (y0 + y1 - th) / 2, &mut labels) {
                seen_names.push(n);
            }
        }
    }
    labels
}

/// A scale bar's length in pixels and its words, for a bar of at most `max` pixels.
pub fn scale_bar(v: &View, max: i32) -> (i32, String) {
    let mpp = v.meters_per_pixel();
    let mut best = (1, String::new());
    for m in [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0] {
        let px = (m / mpp) as i32;
        if px <= max {
            best = (px.max(1), geo::distance_text(m));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{self, find_tile, parse_index, Header, TileRef, INDEX_ENTRY};

    struct Mem {
        f: Vec<u8>,
        idx: Vec<TileRef>,
        reads: usize,
    }

    impl Tiles for Mem {
        fn tile(&mut self, x: u32, y: u32, low_only: bool) -> Option<Vec<u8>> {
            let t = find_tile(&self.idx, x, y)?;
            self.reads += 1;
            let len = if low_only { t.low_len } else { t.len };
            Some(self.f[t.off as usize..(t.off + len) as usize].to_vec())
        }
    }

    fn measure(f: Font, s: &str) -> (i32, i32) {
        (s.chars().count() as i32 * if f == Font::Small { 4 } else { 6 }, if f == Font::Small { 7 } else { 10 })
    }

    #[test]
    fn hedgely() {
        let f = file::tests_support::hedgely();
        let h = Header::parse(&f).unwrap();
        let idx = parse_index(&f[h.index_off as usize..h.index_off as usize + h.tiles as usize * INDEX_ENTRY]);
        let names = f[h.names_off as usize..(h.names_off + h.names_len) as usize].to_vec();
        let mut name = |n: u32| Some(file::name_at(&names, n).to_string());
        let mut m = Mem { f: f.clone(), idx, reads: 0 };
        let (cx, cy) = geo::project(51.7600, -1.2340);
        let mut v = View { cx, cy, zoom: 16, w: 240, h: 200 };
        let mut c = Canvas::new(240, 200);
        let labels = draw(&mut m, &mut name, &v, &mut c, &measure);
        let texts: Vec<&str> = labels.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"Hedgely"), "{:?}", texts);
        assert!(texts.contains(&"High Street"), "{:?}", texts);
        let ink = c.bits.iter().map(|b| b.count_ones()).sum::<u32>();
        assert!(ink > 500, "{}", ink);
        // the picture, to look at: build/omap-hedgely.pbm
        let mut pbm = std::format!("P1\n{} {}\n", c.w, c.h).into_bytes();
        for y in 0..c.h {
            for x in 0..c.w {
                pbm.push(if c.get(x, y) { b'1' } else { b'0' });
            }
            pbm.push(b'\n');
        }
        let _ = std::fs::write(std::format!("{}/../../build/omap-hedgely.pbm", env!("CARGO_MANIFEST_DIR")), pbm);
        // the screen and the world agree
        let (sx, sy) = v.to_screen(v.to_world(30, 40));
        assert_eq!((sx, sy), (30, 40));
        // zoomed out: only the first parts are read, and less is drawn
        v.zoom = 12;
        m.reads = 0;
        let labels = draw(&mut m, &mut name, &v, &mut c, &measure);
        assert!(m.reads > 0);
        assert!(labels.iter().all(|l| l.text != "High Street"));
        let (px, words) = scale_bar(&View { zoom: 16, ..v }, 80);
        assert!(px > 20 && px <= 80, "{}", px);
        assert_eq!(words, "100 m");
        // far from the map: nothing, and no reads of tiles that aren't there
        let away = View { cx: 0, cy: 0, zoom: 16, w: 240, h: 200 };
        assert!(draw(&mut m, &mut name, &away, &mut c, &measure).is_empty());
    }
}
