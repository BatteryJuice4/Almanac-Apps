//! Tides: a station's tides worked out on the device from its harmonic constants, with no
//! network once the station is kept (`crates/tidecalc`).
//!
//! Two screens: a day (its curve with the highs and lows, now marked on today, a height and
//! time where the pen touches it) and the kept stations. Stations come from NOAA's list
//! built in (found by name, or nearest the GPS or the home city), downloaded once and kept as
//! `<id>.tide` files in the app's folder; a `.tide` file written by hand or made on a computer
//! (`tools/mktides.py`) works the same when copied to `PDA/appdata/tides/`.
//!
//! Files: `<name>.tide` (the stations, `crates/tidecalc/src/station.rs`), `state.txt` (the
//! station open). Times are shown in the device's time zone.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog::{self, Found};
use pda::fs;
use pda::net::{self, News, Request};
use pda::time::{format as format_time, Form};
use pda::{AlertKind, App, Color, Event, Font, Location};
use tidecalc::index::{self, Entry};
use tidecalc::{Extreme, Station, Tide};

const STATIONS: &str = include_str!("../stations.txt");
const API: &str = "https://api.tidesandcurrents.noaa.gov/mdapi/prod/webapi/stations/";

// the day
const B_PREV: u16 = 1;
const D_DAY: u16 = 2;
const B_NEXT: u16 = 3;
const LIST: u16 = 4;
const B_TODAY: u16 = 5;
const B_STATIONS: u16 = 6;
const STATUS: u16 = 7;
const INFO: u16 = 8;
// the stations
const S_LIST: u16 = 20;
const B_DONE: u16 = 21;
const B_FIND: u16 = 22;
const B_NEAR: u16 = 23;

const M_TODAY: u16 = 1;
const M_STATIONS: u16 = 3;
const M_FIND: u16 = 4;
const M_NEAR: u16 = 5;
const M_ABOUT: u16 = 6;
const M_DETAILS: u16 = 7;

const CHART_TOP: i32 = 34;
const CHART_H: i32 = 104;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Day,
    Stations,
}

/// A download under way: the station and which answer is awaited.
struct Fetch {
    id: String,
    name: String,
    position: (f64, f64),
    req: i32,
    harcon: Option<String>,
}

struct Tides {
    screen: Screen,
    tide: Option<Tide>,
    /// The file it came from.
    file: String,
    /// The local day shown (days since 1970).
    day: i32,
    /// Local time minus UTC, seconds.
    zone: i64,
    feet: bool,
    /// The highs and lows of the day shown.
    extremes: Vec<Extreme>,
    /// The kept stations: (file, name), by name.
    kept: Vec<(String, String)>,
    fetch: Option<Fetch>,
    /// Where the pen touched the curve (UTC seconds).
    pen: Option<i64>,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn local_now() -> i64 {
    pda::time::now()
}

/// Local time minus UTC (0 on a system without UTC: times shown as UTC then).
fn zone() -> i64 {
    match pda::time::utc() {
        Some(u) => pda::time::now() - u,
        None => 0,
    }
}

fn today() -> i32 {
    local_now().div_euclid(86400) as i32
}

impl Tides {
    // ---- Units and times ----

    fn height_text(&self, m: f64) -> String {
        if self.feet {
            format!("{:.1} ft", m / 0.3048)
        } else {
            format!("{:.2} m", m)
        }
    }

    fn short_height(&self, m: f64) -> String {
        if self.feet {
            format!("{:.1}", m / 0.3048)
        } else {
            format!("{:.1}", m)
        }
    }

    /// A UTC time as the device's clock shows it.
    fn clock(&self, t: i64) -> String {
        // to the nearest minute, as tide tables give them
        format_time(Form::Time, (t + 30 + self.zone).rem_euclid(86400) / 60 * 60)
    }

    /// The UTC second the local day `day` starts.
    fn day_start(&self, day: i32) -> i64 {
        day as i64 * 86400 - self.zone
    }

    // ---- Files ----

    fn load_kept(&mut self) {
        let mut kept: Vec<(String, String)> = fs::list()
            .into_iter()
            .filter(|f| f.ends_with(".tide"))
            .map(|f| {
                let name = fs::read_to_string(&f)
                    .ok()
                    .and_then(|t| Station::parse(&t))
                    .map(|s| if s.name.is_empty() { f.trim_end_matches(".tide").to_string() } else { s.name })
                    .unwrap_or_else(|| format!("{} (unreadable)", f));
                (f, name)
            })
            .collect();
        kept.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        self.kept = kept;
    }

    fn open_file(&mut self, file: &str) -> bool {
        let Some(st) = fs::read_to_string(file).ok().and_then(|t| Station::parse(&t)) else {
            return false;
        };
        self.tide = Some(Tide::new(st));
        self.file = file.to_string();
        let _ = fs::write("state.txt", format!("{}\n", file));
        true
    }

    // ---- The day ----

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::set_style(STATUS, style::LABEL_MIDDLE);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn show_day(&mut self) {
        self.screen = Screen::Day;
        self.pen = None;
        ctl::clear();
        let s = pda::screen();
        let title = self.tide.as_ref().map(|t| t.station.name.clone()).unwrap_or_else(|| "Tides".to_string());
        pda::title(&title);
        let fh = Font::Std.height() + 2;
        let _ = ctl::add(B_PREV, Kind::Repeat, Rect::new(2, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_PREV, style::REPEAT_LEFT);
        let _ = ctl::add(D_DAY, Kind::Date, Rect::new(20, 17, s.width - 40, fh), "", 0);
        let _ = ctl::add(B_NEXT, Kind::Repeat, Rect::new(s.width - 16, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_NEXT, style::REPEAT_RIGHT);
        let top = CHART_TOP + CHART_H + 4;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let has = self.tide.is_some();
        let mut x = if has { button(B_TODAY, 1, "Today") + 5 } else { 1 };
        x += button(B_STATIONS, x, "Stations");
        self.status_label(x + 6);
        for id in [B_PREV, D_DAY, B_NEXT, LIST] {
            let _ = ctl::show(id, has);
        }
        let _ = ctl::show(INFO, !has);
        if !has {
            let _ = ctl::set_long_text(
                INFO,
                "**No station yet.**\n\nChoose Stations, then Find to choose one of NOAA's tide stations by name, or Nearby for the ones nearest you. A station is downloaded once; after that its tides are worked out here, with no network.\n\nA station file (.tide) from a computer works too: copy it to the card's PDA/appdata/tides folder.",
            );
        }
        pda::form_draw();
        if has {
            self.fill_day();
        }
    }

    fn fill_day(&mut self) {
        let (y, m, d) = days::civil(self.day);
        let _ = ctl::set_date(D_DAY, y, m as i32, d as i32);
        ctl::draw(D_DAY);
        let from = self.day_start(self.day);
        let Some(t) = self.tide.as_mut() else { return };
        self.extremes = t.extremes(from, from + 86400);
        let rows: Vec<String> = self
            .extremes
            .iter()
            .map(|e| format!("{}, {}\t{}", if e.high { "High" } else { "Low" }, self.clock(e.t), self.height_text(e.height)))
            .collect();
        let _ = ctl::set_items(LIST, &rows);
        ctl::draw(LIST);
        self.draw_chart();
        self.now_status();
        // the now line moves: come back each minute while today is shown
        pda::set_timer(if self.day == today() { Some(60_000) } else { None });
    }

    fn now_status(&mut self) {
        let shown = self.day;
        let Some(t) = self.tide.as_mut() else { return };
        if shown != today() {
            return self.status("Touch the curve");
        }
        let now = local_now() - self.zone;
        let (h, r) = (t.height(now), t.rate(now));
        let way = if r.abs() < 0.02 { "turning" } else if r > 0.0 { "rising" } else { "falling" };
        let text = format!("Now {}, {}", self.height_text(h), way);
        self.status(&text);
    }

    /// The day's heights at each pixel column, and the range drawn.
    fn curve(&mut self, w: i32) -> (Vec<f64>, f64, f64) {
        let from = self.day_start(self.day);
        let Some(t) = self.tide.as_mut() else { return (Vec::new(), 0.0, 1.0) };
        let hs: Vec<f64> = (0..=w).map(|x| t.height(from + x as i64 * 86400 / w as i64)).collect();
        let lo = hs.iter().cloned().fold(f64::MAX, f64::min);
        let hi = hs.iter().cloned().fold(f64::MIN, f64::max);
        let pad = ((hi - lo) * 0.12).max(0.05);
        (hs, lo - pad, hi + pad)
    }

    fn draw_chart(&mut self) {
        if self.screen != Screen::Day || self.tide.is_none() {
            return;
        }
        let s = pda::screen();
        let lw = 22; // the heights' column
        let (x0, y0, w, h) = (lw, CHART_TOP, s.width - lw - 3, CHART_H - 12);
        pda::fill_rect(0, CHART_TOP - 1, s.width, CHART_H + 2, Color::BG);
        let (hs, lo, hi) = self.curve(w);
        let ypos = |v: f64| y0 + h - ((v - lo) / (hi - lo) * h as f64) as i32;
        let water = if pda::color_mode() { Color::CYAN } else { Color::TEXT };
        // the water under the curve, a dot every other pixel
        for x in 0..w {
            let top = ypos(hs[x as usize]);
            let mut yy = top + 2;
            while yy < y0 + h {
                if (x + yy) % 2 == 0 && yy % 2 == 0 {
                    pda::pixel(x0 + x, yy, water);
                }
                yy += 1;
            }
        }
        // the chart datum's zero, when it shows
        if lo < 0.0 && hi > 0.0 {
            let zy = ypos(0.0);
            let mut x = 0;
            while x < w {
                pda::pixel(x0 + x, zy, Color::FRAME);
                x += 3;
            }
        }
        let ink = if pda::color_mode() { Color::BLUE } else { Color::TEXT };
        for x in 1..=w {
            let (a, b) = (ypos(hs[x as usize - 1]), ypos(hs[x as usize]));
            pda::line(x0 + x - 1, a, x0 + x, b, ink);
            pda::line(x0 + x - 1, a - 1, x0 + x, b - 1, ink);
        }
        pda::rect(x0 - 1, y0 - 1, w + 2, h + 2, Color::FRAME);
        // hours along the bottom
        let sh = Font::Small.height();
        for hr in [6, 12, 18] {
            let x = x0 + w * hr / 24;
            pda::line(x, y0 + h, x, y0 + h + 2, Color::FRAME);
            let label = format_time(Form::Hour, hr as i64 * 3600);
            let tw = pda::text_width(Font::Small, &label);
            pda::text(Font::Small, x - tw / 2, y0 + h + 3, &label, Color::TEXT);
        }
        // heights at the left: the top and bottom of the range, and its unit
        let unit = if self.feet { "ft" } else { "m" };
        let top_v = self.short_height(hi);
        let bot_v = self.short_height(lo);
        pda::text(Font::Small, lw - 3 - pda::text_width(Font::Small, &top_v), y0, &top_v, Color::TEXT);
        pda::text(Font::Small, lw - 3 - pda::text_width(Font::Small, &bot_v), y0 + h - sh, &bot_v, Color::TEXT);
        pda::text(Font::Small, lw - 3 - pda::text_width(Font::Small, unit), y0 + h / 2 - sh / 2, unit, Color::TEXT);
        // the highs and lows
        let from = self.day_start(self.day);
        for e in &self.extremes {
            let x = x0 + ((e.t - from) * w as i64 / 86400) as i32;
            pda::fill_circle(x, ypos(e.height), 2, ink);
        }
        // now, on today
        if self.day == today() {
            let x = x0 + ((local_now() - self.zone - from) * w as i64 / 86400) as i32;
            let mut yy = y0;
            while yy < y0 + h {
                pda::pixel(x, yy, Color::TEXT);
                yy += 2;
            }
            let i = (x - x0).clamp(0, w) as usize;
            pda::fill_circle(x, ypos(hs[i]), 3, Color::TEXT);
            pda::fill_circle(x, ypos(hs[i]), 1, Color::BG);
        }
        pda::spots::show(&[pda::spots::Spot::new(x0, y0, w, h).grid(48, 1)]);
        // where the pen is
        if let Some(t) = self.pen {
            let x = x0 + ((t - from) * w as i64 / 86400) as i32;
            pda::line(x, y0, x, y0 + h - 1, Color::TEXT);
            let i = (x - x0).clamp(0, w) as usize;
            pda::fill_circle(x, ypos(hs[i]), 2, Color::TEXT);
        }
    }

    /// The keys' frame moved along the chart, in half hours, or left it.
    fn key_at(&mut self, at: Option<(usize, usize)>) {
        match at {
            Some((_, k)) => {
                let w = pda::screen().width - 22 - 3;
                self.pen_at(22 + (2 * k as i32 + 1) * w / 96, CHART_TOP, false);
            }
            None if self.pen.take().is_some() => self.draw_chart(),
            None => {}
        }
    }

    fn pen_at(&mut self, x: i32, y: i32, up: bool) {
        let s = pda::screen();
        let lw = 22;
        let w = s.width - lw - 3;
        if self.screen != Screen::Day || self.tide.is_none() || !(CHART_TOP..CHART_TOP + CHART_H).contains(&y) {
            return;
        }
        let x = (x - lw).clamp(0, w);
        let t = self.day_start(self.day) + x as i64 * 86400 / w as i64;
        self.pen = Some(t);
        self.draw_chart();
        let h = self.tide.as_mut().map(|tt| tt.height(t)).unwrap_or(0.0);
        let text = format!("{}  {}", self.clock(t), self.height_text(h));
        self.status(&text);
        if up && pda::spots::at().is_none() {
            self.pen = None;
        }
    }

    fn go_day(&mut self, day: i32) {
        self.day = day.clamp(days::day_of(1971, 1, 1), days::day_of(2098, 12, 31));
        self.fill_day();
    }

    fn details(&self) {
        let Some(t) = self.tide.as_ref() else { return };
        let st = &t.station;
        let mut text = format!("{}\n", st.name);
        if !st.id.is_empty() {
            text.push_str(&format!("Station {}\n", st.id));
        }
        if !st.source.is_empty() {
            text.push_str(&format!("From {}\n", st.source));
        }
        if let Some((a, b)) = st.position {
            text.push_str(&format!("{:.3}° {}, {:.3}° {}\n", a.abs(), if a < 0.0 { "S" } else { "N" }, b.abs(), if b < 0.0 { "W" } else { "E" }));
        }
        text.push_str(&format!("Heights above {} (mean sea level {})\n{} constituents", st.datum, self.height_text(st.msl), st.constants.len()));
        pda::alert(AlertKind::Info, "Station", &text, "OK");
    }

    // ---- The stations ----

    fn show_stations(&mut self) {
        self.screen = Screen::Stations;
        pda::set_timer(None);
        ctl::clear();
        let s = pda::screen();
        pda::title("Tide Stations");
        let _ = ctl::add(S_LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_row_menu(S_LIST, &["Open", "Delete..."]);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let mut x = button(B_DONE, 1, "Done");
        x += button(B_FIND, x + 5, "Find") + 5;
        x += button(B_NEAR, x + 5, "Nearby") + 5;
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_stations();
    }

    fn fill_stations(&mut self) {
        self.load_kept();
        let names: Vec<&str> = self.kept.iter().map(|k| k.1.as_str()).collect();
        let _ = ctl::set_items(S_LIST, &names);
        let empty = self.kept.is_empty();
        let _ = ctl::show(S_LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(INFO, "**No stations kept.**\n\nFind chooses one of NOAA's 1,374 tide stations by name; Nearby lists those nearest the GPS, or your home city.");
        }
        ctl::draw(S_LIST);
        ctl::draw(INFO);
        self.status("");
    }

    fn find(&mut self) {
        let all: Vec<Entry> = index::entries(STATIONS).collect();
        let labels: Vec<String> = all.iter().map(|e| e.label()).collect();
        if let Some(Found::Item(i)) = dialog::choose_find("Find a Station", "Type a place", &labels, None) {
            let e = all[i].clone();
            self.get(&e);
        }
    }

    fn nearby(&mut self) {
        let here = match pda::location() {
            Location::Fix(f) => Some((f.lat_e7 as f64 / 1e7, f.lon_e7 as f64 / 1e7, "the GPS".to_string())),
            _ => pda::summary::home().map(|p| (p.lat, p.lon, p.city)),
        };
        let Some((lat, lon, from)) = here else {
            return dialog::status(Some("Where you are isn't known: choose a home city in Settings, or use the GPS."), 0);
        };
        let near = index::nearest(STATIONS, lat, lon, 12);
        let rows: Vec<String> = near
            .iter()
            .map(|(e, km)| if *km < 10.0 { format!("{:.1} km  {}", km, e.label()) } else { format!("{:.0} km  {}", km, e.label()) })
            .collect();
        let title = format!("Nearest {}", from);
        if let Some(i) = dialog::choose(&title, &rows, Some(0)) {
            let e = near[i].0.clone();
            self.get(&e);
        }
    }

    /// Downloads a station's constants, then its datums.
    fn get(&mut self, e: &Entry) {
        let file = format!("{}.tide", e.id);
        if self.kept.iter().any(|k| k.0 == file) {
            self.open_file(&file);
            self.day = today();
            return self.show_day();
        }
        if self.fetch.is_some() {
            return;
        }
        let url = format!("{}{}/harcon.json?units=metric", API, e.id);
        match Request::get(&url).max_bytes(64 * 1024).send() {
            Ok(req) => {
                self.fetch = Some(Fetch { id: e.id.to_string(), name: e.label(), position: (e.lat, e.lon), req, harcon: None });
                self.status("Downloading...");
            }
            Err(pda::Error::Denied) => {
                pda::alert(AlertKind::Error, "Tides", "Tides is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
            }
            Err(_) => dialog::status(Some("The station could not be asked for."), 0),
        }
    }

    fn net_done(&mut self, id: i32) {
        let Some(f) = self.fetch.as_mut() else { return net::close(id) };
        if f.req != id {
            return net::close(id);
        }
        let a = net::answer(id);
        net::close(id);
        let body = match a {
            Ok(a) if a.error.is_none() && a.status == 200 => String::from_utf8_lossy(&a.body).into_owned(),
            Ok(a) if a.error.is_some() => return self.fetch_failed("The network failed."),
            Ok(a) => return self.fetch_failed(&format!("NOAA answered {}.", a.status)),
            Err(_) => return self.fetch_failed("The network failed."),
        };
        if f.harcon.is_none() {
            f.harcon = Some(body);
            let url = format!("{}{}/datums.json?units=metric", API, f.id);
            match Request::get(&url).max_bytes(32 * 1024).send() {
                Ok(req) => f.req = req,
                Err(_) => self.fetch_failed("The network failed."),
            }
            return;
        }
        let f = self.fetch.take().unwrap();
        let Some(st) = Station::from_noaa(&f.id, &f.name, Some(f.position), f.harcon.as_deref().unwrap_or(""), &body) else {
            return self.fetch_failed("NOAA has no tide constants for this station.");
        };
        let file = format!("{}.tide", f.id);
        if fs::write(&file, st.to_text()).is_err() {
            return self.fetch_failed("The station could not be saved.");
        }
        self.open_file(&file);
        self.day = today();
        self.show_day();
    }

    fn fetch_failed(&mut self, why: &str) {
        self.fetch = None;
        self.status("");
        pda::alert(AlertKind::Error, "Tides", why, "OK");
    }

    fn station_row(&mut self, row: usize, item: i32) {
        let Some((file, name)) = self.kept.get(row).cloned() else { return };
        match item {
            0 => {
                if self.open_file(&file) {
                    self.day = today();
                    self.show_day();
                } else {
                    dialog::status(Some("This station file can't be read."), 0);
                }
            }
            _ => {
                let q = format!("Delete {}?", name);
                if pda::alert(AlertKind::Confirm, "Delete Station", &q, "Delete|Cancel") == Some(0) {
                    let _ = fs::remove(&file);
                    if self.file == file {
                        self.tide = None;
                        self.file.clear();
                        let _ = fs::remove("state.txt");
                    }
                    self.fill_stations();
                }
            }
        }
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Day, B_PREV) => self.go_day(self.day - 1),
            (Screen::Day, B_NEXT) => self.go_day(self.day + 1),
            (Screen::Day, D_DAY) => {
                if let Ok((y, m, d)) = ctl::date(D_DAY) {
                    self.go_day(days::day_of(y, m as u32, d as u32));
                }
            }
            (Screen::Day, B_TODAY) => self.go_day(today()),
            (Screen::Day, B_STATIONS) => self.show_stations(),
            (Screen::Day, LIST) => {
                if let Some(e) = usize::try_from(value).ok().and_then(|i| self.extremes.get(i)).copied() {
                    self.pen = Some(e.t);
                    self.draw_chart();
                    self.pen = None;
                }
            }
            (Screen::Stations, B_DONE) => self.show_day(),
            (Screen::Stations, B_FIND) => self.find(),
            (Screen::Stations, B_NEAR) => self.nearby(),
            (Screen::Stations, S_LIST) => {
                if let Ok(row) = usize::try_from(value) {
                    self.station_row(row, 0);
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_TODAY => {
                if self.screen != Screen::Day {
                    self.show_day();
                }
                self.go_day(today());
            }
            M_STATIONS => self.show_stations(),
            M_FIND => {
                if self.screen != Screen::Stations {
                    self.show_stations();
                }
                self.find();
            }
            M_NEAR => {
                if self.screen != Screen::Stations {
                    self.show_stations();
                }
                self.nearby();
            }
            M_DETAILS => self.details(),
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Tides",
                    "Tides 1.0\nWorked out on the device from each station's harmonic constants, as NOAA does (Schureman's method). Stations: NOAA CO-OPS, in the public domain. Times in the device's time zone.\nNot for navigation.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Tides {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Tides", M_TODAY, "Go to Today", Some('T')),
            ("Tides", M_DETAILS, "Station Details", Some('I')),
            ("Stations", M_STATIONS, "Kept Stations", Some('S')),
            ("Stations", M_FIND, "Find a Station...", Some('F')),
            ("Stations", M_NEAR, "Nearby Stations...", Some('N')),
            ("Options", M_ABOUT, "About Tides", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut t = Tides {
            screen: Screen::Day,
            tide: None,
            file: String::new(),
            day: today(),
            zone: zone(),
            feet: pda::settings::int("units") == 1,
            extremes: Vec::new(),
            kept: Vec::new(),
            fetch: None,
            pen: None,
        };
        t.load_kept();
        let last = fs::read_to_string("state.txt").unwrap_or_default();
        let last = last.trim();
        if last.is_empty() || !t.open_file(last) {
            // the first kept station, if any
            if let Some(f) = t.kept.first().map(|k| k.0.clone()) {
                t.open_file(&f);
            }
        }
        t.show_day();
        t
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id: S_LIST, row, item, .. } if row >= 0 => self.station_row(row as usize, item),
            Event::Menu(id) => self.menu(id),
            Event::Redraw => self.draw_chart(),
            Event::Spot(at) => self.key_at(at),
            Event::PenDown { x, y } | Event::PenMove { x, y } => self.pen_at(x, y, false),
            Event::PenUp { x, y } => self.pen_at(x, y, true),
            Event::Net { id, news: News::Done(_) } => self.net_done(id),
            Event::Timer => {
                if self.screen == Screen::Day && self.tide.is_some() {
                    self.zone = zone();
                    if self.pen.is_none() {
                        self.draw_chart();
                        self.now_status();
                    }
                    pda::set_timer(if self.day == today() { Some(60_000) } else { None });
                }
            }
            _ => {}
        }
    }
}

pda::app!(Tides);
