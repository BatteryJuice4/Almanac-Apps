//! Maps: offline maps of OpenStreetMap data on the Almanac (pda.h revision 32).
//!
//! A map file is made on a computer by the Apps repo's `tools/mkmap.py` and copied to the
//! card's `PDA/maps/`; the app reads it a tile at a time (`crates/omap` decodes and draws
//! it). Drag to move, + and - (or the up and down buttons) to zoom, tap a spot for its
//! position. Find searches the map's names; GPS shows where the device is with the GPS
//! module; Show Track draws one of the GPS app's tracks; Places keeps marked spots;
//! Measure adds up a line of taps. Directions finds the quickest way along the roads from
//! the GPS position (or a spot chosen with Start From Here) to the spot tapped, on foot,
//! by bicycle or by car, with its steps (maps made by mkmap.py 1.1 and later: version 3).
//!
//! The app's files:
//! - `state.txt`: the map open, a tab, the middle (world units x and y), a tab, the zoom,
//!   a tab, the travel mode for directions (0 on foot, 1 by bicycle, 2 by car)
//! - `places.txt`: a place a line: latitude and longitude (degrees x 10^7), tabs, its name
#![no_std]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::fs::{self, DocKind};
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key, Location};

use omap::canvas::{Canvas, Fill};
use omap::file::{self, kind, Header, TileRef, HEADER_LEN, INDEX_ENTRY, SEARCH_ENTRY};
use omap::geo;
use omap::render::{self, View, ZOOM_MAX, ZOOM_MIN};
use omap::route::{self, Mode, Roads, Route, RouteError};

const B_IN: u16 = 1;
const B_OUT: u16 = 2;
const B_FIND: u16 = 3;
const B_GPS: u16 = 4;
const STATUS: u16 = 5;
const INFO: u16 = 6;

const M_OPEN: u16 = 1;
const M_FIND: u16 = 2;
const M_MEASURE: u16 = 3;
const M_TRACK: u16 = 4;
const M_HIDE_TRACK: u16 = 5;
const M_MARK: u16 = 6;
const M_PLACES: u16 = 7;
const M_ABOUT: u16 = 8;
const M_DIRECTIONS: u16 = 9;
const M_START: u16 = 10;
const M_STEPS: u16 = 11;
const M_CLEAR_ROUTE: u16 = 12;

/// Tiles kept in memory.
const CACHE: usize = 32;
/// The most read at once for a search or a track.
const BIG: usize = 1024 * 1024;

fn read_doc(kind: DocKind, name: &str, off: u32, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; len];
    let mut got = 0;
    while got < len {
        match fs::read_document(kind, name, off + got as u32, &mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(_) => return None,
        }
    }
    buf.truncate(got);
    Some(buf)
}

/// The open map file, read a piece at a time (for its roads).
struct DocSource<'a>(&'a str);

impl route::Source for DocSource<'_> {
    fn read(&mut self, off: u32, len: u32) -> Option<Vec<u8>> {
        read_doc(DocKind::Map, self.0, off, len as usize)
    }
}

/// The open map's tiles, read from the card and kept for a while.
struct Tiles {
    name: String,
    index: Vec<TileRef>,
    cache: Vec<((u32, u32, bool), Vec<u8>)>,
}

impl render::Tiles for Tiles {
    fn tile(&mut self, x: u32, y: u32, low_only: bool) -> Option<Vec<u8>> {
        let t = file::find_tile(&self.index, x, y)?;
        let key = (x, y, low_only);
        if let Some(i) = self.cache.iter().position(|(k, _)| *k == key) {
            let e = self.cache.remove(i);
            let b = e.1.clone();
            self.cache.push(e);
            return Some(b);
        }
        let b = read_doc(DocKind::Map, &self.name, t.off, if low_only { t.low_len } else { t.len } as usize)?;
        if self.cache.len() >= CACHE {
            self.cache.remove(0);
        }
        self.cache.push((key, b.clone()));
        Some(b)
    }
}

/// The open map's names, read as needed.
struct Names {
    name: String,
    off: u32,
    len: u32,
    cache: BTreeMap<u32, String>,
}

impl Names {
    fn get(&mut self, n: u32) -> Option<String> {
        if let Some(s) = self.cache.get(&n) {
            return Some(s.clone());
        }
        if n >= self.len {
            return None;
        }
        let b = read_doc(DocKind::Map, &self.name, self.off + n, 64.min((self.len - n) as usize))?;
        let s = file::name_at(&b, 0).to_string();
        if self.cache.len() > 2000 {
            self.cache.clear();
        }
        self.cache.insert(n, s.clone());
        Some(s)
    }
}

struct MapFile {
    file: String,
    head: Header,
    tiles: Tiles,
    names: Names,
    /// Its roads, read when directions are first asked for.
    roads: Option<Roads>,
}

struct Place {
    lat: f64,
    lon: f64,
    name: String,
}

struct Maps {
    map: Option<MapFile>,
    view: View,
    /// The map area's top.
    top: i32,
    canvas: Canvas,
    over: Canvas,
    /// The pen: where it went down, where it was last, and whether it dragged.
    pen: Option<(i32, i32, i32, i32, bool)>,
    /// A spot tapped or found.
    mark: Option<(i64, i64)>,
    /// The GPS: on, following, and the last position.
    gps: bool,
    follow: bool,
    pos: Option<(i64, i64)>,
    track: Vec<(i64, i64)>,
    measuring: bool,
    measure: Vec<(i64, i64)>,
    places: Vec<Place>,
    query: String,
    /// Directions: the start chosen (else the GPS position), the way found, the mode.
    route_from: Option<(i64, i64)>,
    route: Option<Route>,
    mode: usize,
}

fn measure_text(f: render::Font, s: &str) -> (i32, i32) {
    let font = font_of(f);
    (pda::text_width(font, s), font.height())
}

fn font_of(f: render::Font) -> Font {
    match f {
        render::Font::Small => Font::Small,
        render::Font::Std => Font::Std,
        render::Font::Bold => Font::Bold,
    }
}

fn button(id: u16, x: i32, y: i32, w: i32, text: &str) -> i32 {
    let w = w.max(pda::text_width(Font::Std, text) + 12);
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

fn path_length(pts: &[(i64, i64)]) -> f64 {
    pts.windows(2).map(|w| geo::distance(geo::unproject(w[0].0, w[0].1), geo::unproject(w[1].0, w[1].1))).sum()
}

impl Maps {
    fn bottom(&self) -> i32 {
        pda::screen().height - 18
    }

    fn layout(&mut self) {
        ctl::clear();
        let s = pda::screen();
        let y = self.bottom() + 2;
        let mut x = 1;
        x += button(B_IN, x, y, 18, "+") + 3;
        x += button(B_OUT, x, y, 18, "-") + 3;
        x += button(B_FIND, x, y, pda::text_width(Font::Std, "Done") + 12, if self.measuring { "Done" } else { "Find" }) + 3;
        x += button(B_GPS, x, y, 0, "GPS") + 4;
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, y + 2, s.width - x - 1, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 40, s.width - 16, self.bottom() - 44), "", 0);
        let _ = ctl::show(INFO, false);
        self.top = 18;
        let h = self.bottom() - self.top - 1;
        if self.canvas.w != s.width || self.canvas.h != h {
            self.canvas = Canvas::new(s.width, h);
            self.over = Canvas::new(s.width, h);
        }
        self.view.w = s.width;
        self.view.h = h;
    }

    fn status(&self, text: &str) {
        let _ = ctl::set_text(STATUS, text);
        ctl::draw(STATUS);
    }

    fn show_all(&mut self) {
        pda::title(self.map.as_ref().map_or("Maps", |m| if m.head.title.is_empty() { &m.file } else { &m.head.title }));
        pda::form_draw();
        self.draw_map();
    }

    /// Draws the map area: the map, then the track, measuring, the mark and the position
    /// on top (in the accent colour), then the names.
    fn draw_map(&mut self) {
        let (w, h, top) = (self.canvas.w, self.canvas.h, self.top);
        let Some(m) = self.map.as_mut() else {
            return; // the form shows why (no_maps)
        };
        let mut labels = {
            let names = &mut m.names;
            render::draw(&mut m.tiles, &mut |n| names.get(n), &self.view, &mut self.canvas, &measure_text)
        };
        let o = &mut self.over;
        o.clear();
        if let Some(r) = &self.route {
            // along the roads solid, to and from them dotted
            let scr: Vec<(i32, i32)> = r.points.iter().map(|p| self.view.to_screen(*p)).collect();
            let (a, b) = (r.lead_in as usize, scr.len() - r.lead_out as usize);
            if b > a {
                o.polyline(&scr[a..b], 4, Fill::Solid, 0);
            }
            if r.lead_in {
                o.line(scr[0], scr[1], 2, Fill::Solid, 3);
            }
            if r.lead_out && scr.len() >= 2 {
                o.line(scr[scr.len() - 2], scr[scr.len() - 1], 2, Fill::Solid, 3);
            }
        }
        if let Some(p) = self.route_from {
            let (x, y) = self.view.to_screen(p);
            o.disc(x, y, 5, Fill::Solid);
            o.disc(x, y, 3, Fill::Clear);
        }
        let scr: Vec<(i32, i32)> = self.track.iter().map(|p| self.view.to_screen(*p)).collect();
        o.polyline(&scr, 3, Fill::Solid, 0);
        if !self.measure.is_empty() {
            let scr: Vec<(i32, i32)> = self.measure.iter().map(|p| self.view.to_screen(*p)).collect();
            o.polyline(&scr, 2, Fill::Solid, 0);
            for p in &scr {
                o.disc(p.0, p.1, 2, Fill::Solid);
            }
        }
        if let Some(p) = self.mark {
            let (x, y) = self.view.to_screen(p);
            o.ring(x, y, 5, true);
            o.ring(x, y, 6, true);
            o.line((x - 10, y), (x - 4, y), 1, Fill::Solid, 0);
            o.line((x + 4, y), (x + 10, y), 1, Fill::Solid, 0);
            o.line((x, y - 10), (x, y - 4), 1, Fill::Solid, 0);
            o.line((x, y + 4), (x, y + 10), 1, Fill::Solid, 0);
        }
        // the scale, bottom left
        let (px, words) = render::scale_bar(&self.view, w / 3);
        let (tw, th) = measure_text(render::Font::Small, &words);
        let (sx, sy) = (4, h - 5);
        self.canvas.rect(sx - 2, sy - th - 4, px.max(tw) + 5, th + 8, Fill::Clear);
        self.canvas.line((sx, sy), (sx + px, sy), 2, Fill::Solid, 0);
        self.canvas.line((sx, sy - 3), (sx, sy), 1, Fill::Solid, 0);
        self.canvas.line((sx + px, sy - 3), (sx + px, sy), 1, Fill::Solid, 0);
        labels.push(render::Label { x: sx, y: sy - th - 2, text: words, font: render::Font::Small });

        pda::fill_rect(0, top, w, h, Color::BG);
        pda::bitmap(0, top, w, h, &self.canvas.bits, Color::TEXT);
        pda::bitmap(0, top, w, h, &self.over.bits, Color::ACCENT);
        for l in &labels {
            pda::text(font_of(l.font), l.x, top + l.y, &l.text, Color::TEXT);
        }
        // the position on top of everything
        if let Some(p) = self.pos {
            let (x, y) = self.view.to_screen(p);
            if x >= 8 && x < w - 8 && y >= 8 && y < h - 8 {
                pda::fill_circle(x, top + y, 8, Color::BG);
                pda::fill_circle(x, top + y, 7, Color::ACCENT);
                pda::fill_circle(x, top + y, 5, Color::BG);
                pda::fill_circle(x, top + y, 3, Color::ACCENT);
            }
        }
        pda::line(0, top + h, w - 1, top + h, Color::FRAME);
        // with keys the arrows move the map, and OK taps its middle; Back goes to the buttons
        if spots::show(&[Spot::new(0, top, w, h).edges(Edges::ALL)]) {
            let (x, y) = (w / 2, top + h / 2);
            for (c, n) in [(Color::BG, 1), (Color::TEXT, 0)] {
                pda::fill_rect(x - 6 - n, y - n, 13 + 2 * n, 1 + 2 * n, c);
                pda::fill_rect(x - n, y - 6 - n, 1 + 2 * n, 13 + 2 * n, c);
            }
        }
    }

    /// An arrow key on the map.
    fn slide(&mut self, dx: i32, dy: i32) {
        if self.map.is_some() {
            self.view.pan(dx * self.view.w / 4, dy * self.view.h / 4);
            self.follow = false;
            self.draw_map();
            self.save_state();
        }
    }

    fn no_maps(&mut self, msg: &str) {
        self.map = None;
        self.show_all();
        let _ = ctl::set_long_text(INFO, msg); // longer than a label holds
        let _ = ctl::show(INFO, true);
        for b in [B_IN, B_OUT, B_FIND, B_GPS] {
            let _ = ctl::show(b, false);
        }
        pda::form_draw();
    }

    /// Opens a map file of PDA/maps/; false (after saying why) if it can't be read.
    fn open(&mut self, file: &str) -> bool {
        let head = read_doc(DocKind::Map, file, 0, HEADER_LEN).and_then(|b| Header::parse(&b));
        let Some(head) = head else {
            pda::alert(AlertKind::Error, "Maps", &format!("{} is not a map file, or one made for a newer Maps.", file), "OK");
            return false;
        };
        let Some(ib) = read_doc(DocKind::Map, file, head.index_off, head.tiles as usize * INDEX_ENTRY) else {
            pda::alert(AlertKind::Error, "Maps", &format!("{} could not be read.", file), "OK");
            return false;
        };
        let names = Names { name: file.to_string(), off: head.names_off, len: head.names_len, cache: BTreeMap::new() };
        let tiles = Tiles { name: file.to_string(), index: file::parse_index(&ib), cache: Vec::new() };
        let (cx, cy) = head.center();
        self.view.cx = cx;
        self.view.cy = cy;
        self.view.zoom = 15;
        self.map = Some(MapFile { file: file.to_string(), head, tiles, names, roads: None });
        self.mark = None;
        self.measure.clear();
        self.route = None;
        self.route_from = None;
        true
    }

    fn save_state(&self) {
        if let Some(m) = &self.map {
            let _ = fs::write("state.txt", format!("{}\t{}\t{}\t{}\t{}\n", m.file, self.view.cx, self.view.cy, self.view.zoom, self.mode));
        }
    }

    fn choose_map(&mut self) {
        let list = match fs::documents(DocKind::Map) {
            Ok(l) => l,
            Err(_) => return self.no_maps("This system is too old for Maps: update it first."),
        };
        if list.is_empty() {
            return self.no_maps("**No maps on the card yet.**\n\nMake one on a computer from OpenStreetMap data with the Almanac Apps' mkmap tool, and copy it to the card's PDA/maps folder.");
        }
        let cur = self.map.as_ref().and_then(|m| list.iter().position(|n| *n == m.file));
        if let Some(i) = dialog::choose("Open Map", &list, cur) {
            if self.open(&list[i]) {
                self.layout(); // the buttons back, after "no maps"
                self.save_state();
            }
        }
        self.show_all();
    }

    fn zoom(&mut self, by: i32) {
        let z = (self.view.zoom as i32 + by).clamp(ZOOM_MIN as i32, ZOOM_MAX as i32) as u8;
        if z != self.view.zoom {
            self.view.zoom = z;
            self.draw_map();
            self.save_state();
        }
    }

    /// Shows a spot: the middle of the view, marked, at least at a zoom.
    fn go(&mut self, p: (i64, i64), zoom: u8) {
        self.view.cx = p.0;
        self.view.cy = p.1;
        self.view.zoom = self.view.zoom.max(zoom);
        self.mark = Some(p);
        self.follow = false;
        self.draw_map();
        self.save_state();
    }

    fn find(&mut self) {
        let Some(m) = self.map.as_ref() else { return };
        let Some(q) = dialog::prompt("Find", "Name:", &self.query, dialog::Input::Text, 40) else { return };
        self.query = q.clone();
        if q.trim().is_empty() {
            return;
        }
        let h = &m.head;
        if h.names_len as usize + h.search_count as usize * SEARCH_ENTRY > BIG {
            return dialog::status(Some("This map is too big to search on the device."), 0);
        }
        let names = read_doc(DocKind::Map, &m.file, h.names_off, h.names_len as usize);
        let table = read_doc(DocKind::Map, &m.file, h.search_off, h.search_count as usize * SEARCH_ENTRY);
        let (Some(names), Some(table)) = (names, table) else {
            return dialog::status(Some("The map could not be read."), 0);
        };
        let found = file::search(&table, &names, &q, 50);
        let i = match found.len() {
            0 => return dialog::status(Some(&format!("Nothing called \"{}\" on this map.", q.trim())), 0),
            1 => 0,
            _ => {
                let rows: Vec<String> = found.iter().map(|p| format!("{} ({})", p.name, kind::words(p.kind))).collect();
                let Some(i) = dialog::choose("Found", &rows, Some(0)) else { return };
                i
            }
        };
        let p = &found[i];
        let zoom = match p.kind {
            kind::TOWN => 14,
            kind::VILLAGE | kind::HAMLET | kind::WATER | kind::PARK | kind::WOOD => 15,
            kind::POI => 17,
            _ => 16,
        };
        let text = p.name.clone();
        self.go((p.x, p.y), zoom);
        self.status(&text);
    }

    fn gps_button(&mut self) {
        if !self.gps {
            self.gps = true;
            self.follow = true;
            self.status("GPS: starting");
            self.tick();
        } else if !self.follow && self.pos.is_some() {
            self.follow = true;
            self.tick();
        } else {
            self.gps = false;
            self.follow = false;
            self.pos = None;
            pda::set_timer(None);
            self.status("GPS off");
            self.draw_map();
        }
    }

    /// Once a second while the GPS is on.
    fn tick(&mut self) {
        if !self.gps {
            return;
        }
        match pda::location() {
            Location::NoModule => {
                self.gps = false;
                self.follow = false;
                self.status("No GPS module");
                return;
            }
            Location::Searching { heard } => {
                self.status(&format!("Looking for satellites ({} heard)", heard));
            }
            Location::Fix(f) => {
                let p = geo::project(f.lat(), f.lon());
                let moved = self.pos != Some(p);
                self.pos = Some(p);
                self.status(&match f.accuracy_dm {
                    Some(d) => format!("GPS: within {} m", (d as u32 + 5) / 10),
                    None => format!("GPS: {} satellites", f.sats),
                });
                if self.follow && (self.view.cx, self.view.cy) != p {
                    self.view.cx = p.0;
                    self.view.cy = p.1;
                    self.draw_map();
                } else if moved {
                    self.draw_map();
                }
            }
        }
        pda::set_timer(Some(1000));
    }

    fn show_track(&mut self) {
        let mut list = match fs::documents(DocKind::Track) {
            Ok(l) => l,
            Err(pda::Error::Denied) => {
                pda::alert(AlertKind::Error, "Maps", "Maps is not allowed to read GPS tracks. Allow it from the launcher: hold its icon, then Info.", "OK");
                return;
            }
            Err(_) => return dialog::status(Some("GPS tracks can't be read on this system."), 0),
        };
        if list.is_empty() {
            return dialog::status(Some("No GPS tracks on the card."), 0);
        }
        list.sort_by(|a, b| b.cmp(a)); // dated names: the newest first
        let rows: Vec<&str> = list.iter().map(|n| n.strip_suffix(".gpx").unwrap_or(n)).collect();
        let Some(i) = dialog::choose("Show Track", &rows, Some(0)) else { return };
        let size = fs::document_size(DocKind::Track, &list[i]).unwrap_or(0);
        if size > BIG {
            return dialog::status(Some("That track is too big to show."), 0);
        }
        let Some(b) = read_doc(DocKind::Track, &list[i], 0, size) else {
            return dialog::status(Some("The track could not be read."), 0);
        };
        let (pts, name) = omap::gpx::parse(&String::from_utf8_lossy(&b));
        if pts.is_empty() {
            return dialog::status(Some("That track has no points yet."), 0);
        }
        self.track = pts.iter().map(|p| geo::project(p.0, p.1)).collect();
        let track = core::mem::take(&mut self.track);
        self.fit(&track);
        self.track = track;
        self.draw_map();
        self.save_state();
        let len = geo::distance_text(path_length(&self.track));
        self.status(&format!("{}: {}", name.as_deref().unwrap_or("Track"), len));
    }

    /// Moves the view to show a line of points whole.
    fn fit(&mut self, pts: &[(i64, i64)]) {
        let (x0, x1) = (pts.iter().map(|p| p.0).min().unwrap_or(0), pts.iter().map(|p| p.0).max().unwrap_or(0));
        let (y0, y1) = (pts.iter().map(|p| p.1).min().unwrap_or(0), pts.iter().map(|p| p.1).max().unwrap_or(0));
        self.view.cx = (x0 + x1) / 2;
        self.view.cy = (y0 + y1) / 2;
        self.view.zoom = ZOOM_MIN;
        for z in (ZOOM_MIN..=17).rev() {
            let s = 22 - z as u32;
            if (x1 - x0) >> s <= (self.view.w - 24) as i64 && (y1 - y0) >> s <= (self.view.h - 24) as i64 {
                self.view.zoom = z;
                break;
            }
        }
        self.follow = false;
    }

    /// Route ▸ Start From Here: the spot tapped (or the middle) starts the next directions.
    fn start_here(&mut self) {
        if self.map.is_none() {
            return;
        }
        let p = self.mark.unwrap_or((self.view.cx, self.view.cy));
        self.route_from = Some(p);
        self.route = None;
        self.mark = None;
        self.draw_map();
        self.status("Start set");
    }

    /// Route ▸ Directions to Here: the quickest way to the spot tapped.
    fn directions(&mut self) {
        let Some(to) = self.mark else {
            return dialog::status(Some("Choose where to go first."), 0);
        };
        let Some(from) = self.route_from.or(self.pos) else {
            pda::alert(
                AlertKind::Info,
                "Directions",
                "Where from? Turn on the GPS, or choose where to start on the map and choose Route, Start From Here.",
                "OK",
            );
            return;
        };
        let rows: Vec<String> = Mode::ALL.iter().map(|m| {
            let w = m.words();
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
        }).collect();
        let Some(mode) = dialog::choose("Directions", &rows, Some(self.mode)) else { return };
        self.mode = mode;
        let Some(m) = self.map.as_mut() else { return };
        let mut src = DocSource(&m.file);
        if m.roads.is_none() {
            match Roads::open(&m.head, &mut src) {
                Ok(r) => m.roads = Some(r),
                Err(RouteError::NoRoads) => {
                    pda::alert(AlertKind::Error, "Directions", "This map has no roads for directions. Make it again with the newest mkmap tool.", "OK");
                    return;
                }
                Err(_) => return dialog::status(Some("The map could not be read."), 0),
            }
        }
        dialog::status(Some("Finding the way..."), 0);
        let found = m.roads.as_mut().map(|r| r.route(&mut src, from, to, Mode::ALL[mode]));
        dialog::status(None, 0);
        let r = match found {
            Some(Ok(r)) => r,
            Some(Err(e)) => {
                let why = match e {
                    RouteError::NoRoadNear(true) => format!("No road {} near the start.", Mode::ALL[mode].words()),
                    RouteError::NoRoadNear(false) => format!("No road {} near where you want to go.", Mode::ALL[mode].words()),
                    RouteError::NotConnected => format!("No way there {} on this map.", Mode::ALL[mode].words()),
                    RouteError::TooFar => "Too far to work out on the device: try a nearer spot.".to_string(),
                    _ => "The map could not be read.".to_string(),
                };
                return dialog::status(Some(&why), 0);
            }
            None => return,
        };
        let text = format!("{}, {} {}", geo::distance_text(r.metres), route::time_text(r.seconds), Mode::ALL[mode].words());
        self.fit(&r.points);
        self.route = Some(r);
        self.draw_map();
        self.save_state();
        self.status(&text);
    }

    /// Route ▸ Steps: the way in words; choosing one shows where it starts.
    fn steps(&mut self) {
        let Some(r) = self.route.as_ref() else {
            return dialog::status(Some("No directions yet."), 0);
        };
        let steps = r.steps.clone();
        let total = format!("Arrive: {} in all", geo::distance_text(r.metres));
        let Some(m) = self.map.as_mut() else { return };
        let mut rows: Vec<String> = steps
            .iter()
            .map(|s| {
                let name = s.name.and_then(|n| m.names.get(n));
                format!("{}, {}", route::step_text(s, name.as_deref()), geo::distance_text(s.metres))
            })
            .collect();
        rows.push(total);
        let Some(i) = dialog::choose("Steps", &rows, Some(0)) else { return };
        if let Some(s) = steps.get(i) {
            self.view.cx = s.at.0;
            self.view.cy = s.at.1;
            self.view.zoom = self.view.zoom.max(16);
            self.follow = false;
            self.draw_map();
            self.save_state();
            let row = rows[i].clone();
            self.status(&row);
        }
    }

    fn save_places(&self) {
        let mut s = String::new();
        for p in &self.places {
            s += &format!("{}\t{}\t{}\n", (p.lat * 1e7) as i64, (p.lon * 1e7) as i64, p.name.replace(['\t', '\n'], " "));
        }
        let _ = fs::write("places.txt", s);
    }

    fn mark_place(&mut self) {
        let p = self.mark.or(self.pos).unwrap_or((self.view.cx, self.view.cy));
        let Some(name) = dialog::prompt("Mark Place", "Name:", "", dialog::Input::Text, 40) else { return };
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let (lat, lon) = geo::unproject(p.0, p.1);
        self.places.push(Place { lat, lon, name: name.to_string() });
        self.save_places();
        self.mark = Some(p);
        self.draw_map();
        self.status(&format!("Marked {}", name));
    }

    fn places(&mut self) {
        if self.places.is_empty() {
            return dialog::status(Some("No places yet: choose a spot on the map, then Mark Place."), 0);
        }
        let here = geo::unproject(self.view.cx, self.view.cy);
        let mut order: Vec<usize> = (0..self.places.len()).collect();
        let d = |p: &Place| geo::distance(here, (p.lat, p.lon));
        order.sort_by(|a, b| d(&self.places[*a]).total_cmp(&d(&self.places[*b])));
        let rows: Vec<String> = order.iter().map(|i| format!("{} - {}", self.places[*i].name, geo::distance_text(d(&self.places[*i])))).collect();
        let Some(r) = dialog::choose("Places", &rows, Some(0)) else { return };
        let i = order[r];
        let p = &self.places[i];
        match pda::alert(AlertKind::Confirm, &p.name, &geo::degrees_text(p.lat, p.lon), "Go There|Directions|Delete|Cancel") {
            Some(0) => {
                let (name, at) = (p.name.clone(), geo::project(p.lat, p.lon));
                self.go(at, 16);
                self.status(&name);
            }
            Some(1) => {
                self.mark = Some(geo::project(p.lat, p.lon));
                self.directions();
            }
            Some(2) => {
                self.places.remove(i);
                self.save_places();
            }
            _ => {}
        }
    }

    fn set_measuring(&mut self, on: bool) {
        self.measuring = on;
        self.measure.clear();
        let _ = ctl::set_text(B_FIND, if on { "Done" } else { "Find" });
        ctl::draw(B_FIND);
        self.draw_map();
        self.status(if on { "Measure: choose points" } else { "" });
    }

    fn tap(&mut self, x: i32, y: i32) {
        let p = self.view.to_world(x, y);
        if self.measuring {
            self.measure.push(p);
            self.draw_map();
            let n = self.measure.len();
            self.status(&format!("{}, {} point{}", geo::distance_text(path_length(&self.measure)), n, if n == 1 { "" } else { "s" }));
            return;
        }
        self.mark = Some(p);
        self.draw_map();
        let (lat, lon) = geo::unproject(p.0, p.1);
        let mut s = geo::degrees_text(lat, lon);
        if let Some(q) = self.pos {
            s = format!("{} away", geo::distance_text(geo::distance(geo::unproject(q.0, q.1), (lat, lon))));
        }
        self.status(&s);
    }

    fn pen(&mut self, e: &Event) {
        let (in_map, x, y) = match *e {
            Event::PenDown { x, y } | Event::PenMove { x, y } | Event::PenUp { x, y } => {
                (y >= self.top && y < self.top + self.view.h, x, y - self.top)
            }
            _ => return,
        };
        if self.map.is_none() {
            return;
        }
        match *e {
            Event::PenDown { .. } if in_map => self.pen = Some((x, y, x, y, false)),
            Event::PenMove { .. } => {
                if let Some((x0, y0, lx, ly, dragged)) = self.pen {
                    let dragged = dragged || (x - x0).abs() > 3 || (y - y0).abs() > 3;
                    if dragged {
                        self.view.pan(lx - x, ly - y);
                        self.follow = false;
                        self.draw_map();
                        self.pen = Some((x0, y0, x, y, true));
                    }
                }
            }
            Event::PenUp { .. } => {
                if let Some((_, _, lx, ly, dragged)) = self.pen.take() {
                    if dragged {
                        self.view.pan(lx - x, ly - y);
                        self.draw_map();
                        self.save_state();
                    } else {
                        self.tap(x, y);
                    }
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_OPEN => self.choose_map(),
            M_FIND => self.find(),
            M_MEASURE => {
                let on = !self.measuring;
                self.set_measuring(on);
            }
            M_TRACK => self.show_track(),
            M_HIDE_TRACK => {
                self.track.clear();
                self.draw_map();
            }
            M_MARK => self.mark_place(),
            M_DIRECTIONS => self.directions(),
            M_START => self.start_here(),
            M_STEPS => self.steps(),
            M_CLEAR_ROUTE => {
                self.route = None;
                self.route_from = None;
                self.draw_map();
                self.status("");
            }
            M_PLACES => self.places(),
            M_ABOUT => {
                let src = self.map.as_ref().map_or(String::new(), |m| format!("\n\nThis map: {}.", m.file));
                pda::alert(
                    AlertKind::Info,
                    "About Maps",
                    &format!("Maps 1.1, offline maps for the Almanac.\n\nMap data (c) OpenStreetMap contributors, under the Open Database License.{}", src),
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Maps {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Map", M_OPEN, "Open Map...", Some('O')),
            ("Map", M_FIND, "Find...", Some('F')),
            ("Map", M_MEASURE, "Measure Distance", Some('M')),
            ("Map", M_TRACK, "Show Track...", Some('T')),
            ("Map", M_HIDE_TRACK, "Hide Track", None),
            ("Places", M_MARK, "Mark Place...", Some('P')),
            ("Places", M_PLACES, "Places...", Some('L')),
            ("Route", M_DIRECTIONS, "Directions to Here...", Some('D')),
            ("Route", M_START, "Start From Here", Some('S')),
            ("Route", M_STEPS, "Steps...", Some('R')),
            ("Route", M_CLEAR_ROUTE, "Clear Route", None),
            ("Options", M_ABOUT, "About Maps", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let places = fs::read_to_string("places.txt")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let lat: i64 = f.next()?.parse().ok()?;
                let lon: i64 = f.next()?.parse().ok()?;
                Some(Place { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, name: f.next()?.to_string() })
            })
            .collect();
        let mut m = Maps {
            map: None,
            view: View { cx: 0, cy: 0, zoom: 15, w: 0, h: 0 },
            top: 18,
            canvas: Canvas::new(0, 0),
            over: Canvas::new(0, 0),
            pen: None,
            mark: None,
            gps: false,
            follow: false,
            pos: None,
            track: Vec::new(),
            measuring: false,
            measure: Vec::new(),
            places,
            query: String::new(),
            route_from: None,
            route: None,
            mode: 0,
        };
        m.layout();
        // the map open last time, where it was; else the only map, else ask
        let state = fs::read_to_string("state.txt").unwrap_or_default();
        let mut f = state.trim_end().split('\t');
        let list = fs::documents(DocKind::Map);
        match list {
            Err(_) => {
                m.no_maps("This system is too old for Maps: update it first.");
                return m;
            }
            Ok(list) if list.is_empty() => {
                m.no_maps("**No maps on the card yet.**\n\nMake one on a computer from OpenStreetMap data with the Almanac Apps' mkmap tool, and copy it to the card's PDA/maps folder.");
                return m;
            }
            Ok(list) => {
                let last = f.next().unwrap_or("");
                if list.iter().any(|n| n == last) && m.open(last) {
                    if let (Some(x), Some(y), Some(z)) = (f.next().and_then(|v| v.parse().ok()), f.next().and_then(|v| v.parse().ok()), f.next().and_then(|v| v.parse::<u8>().ok())) {
                        m.view.cx = x;
                        m.view.cy = y;
                        m.view.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
                    }
                    m.mode = f.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(Mode::ALL.len() - 1);
                } else if list.len() == 1 {
                    if m.open(&list[0]) {
                        m.save_state();
                    }
                } else {
                    m.choose_map();
                    return m;
                }
            }
        }
        m.show_all();
        m
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.show_all(),
            Event::Timer => self.tick(),
            Event::PenDown { .. } | Event::PenMove { .. } | Event::PenUp { .. } => self.pen(e),
            Event::KeyDown(k) if spots::at().is_some() => match k {
                Key::Up => self.slide(0, -1),
                Key::Down => self.slide(0, 1),
                Key::Left => self.slide(-1, 0),
                Key::Right => self.slide(1, 0),
                _ => {}
            },
            Event::KeyDown(Key::Up) => self.zoom(1),
            Event::KeyDown(Key::Down) => self.zoom(-1),
            Event::Control { id, .. } => match id {
                B_IN => self.zoom(1),
                B_OUT => self.zoom(-1),
                B_FIND if self.measuring => self.set_measuring(false),
                B_FIND => self.find(),
                B_GPS => self.gps_button(),
                _ => {}
            },
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.save_state();
    }
}

pda::app!(Maps);
