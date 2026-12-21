//! Home, for Home Assistant: a home's lights, switches, heating, blinds, locks, media and scenes as tiles
//! (pda.h revision 67), from the user's own Home Assistant server over its REST API. A tap
//! switches a tile; holding one shows its details (brightness, the target temperature, a
//! cover's buttons, favourite, a place in the title row). The views: Favourites, All, each area,
//! each kind. Nothing is asked in the background: the states are read when the app opens, on
//! Refresh, and after each change (the server's answer carries the new state).
//!
//! The title row (pda.h revision 42): the app offers its own icon (the number of lights on) if
//! the user turns it on (Options > Title Row Icon), and up to three entities pinned from their
//! details. The user chooses in the launcher's Quick Buttons whether and where they show; when
//! the row is full each side is one folder. A tap on a pinned entity's icon opens the app and
//! switches that entity. The icons are as the app last saw the house.
//!
//! The protocol, the words and the file are `crates/homeapi`'s. The file, `home.txt`, holds
//! the server and the token sealed with the app's own key (pda.h revision 64): a token on the
//! card alone opens nothing. A token can also arrive as `token.txt` in the app's folder (put
//! there over USB, as long tokens are tiresome to write); it is sealed and the file removed.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use homeapi::areas::{self, Area};
use homeapi::file::{self, Settings, MARK, PINS};
use homeapi::{merge, parse_states, tidy_address, Call, CoverMove, Entity, Kind, Look};
use pda::ctl::{self, flags, icon, style, Kind as Ctl, Rect};
use pda::net::{self, NetError, News, Request};
use pda::tiles::{self, Tile};
use pda::title_icon::{self, bits_from_hex, TitleIcon};
use pda::{crypto, dialog, AlertKind, App, Event, Font};

const FILE: &str = "home.txt";
const TOKEN_FILE: &str = "token.txt";
const NAME: &str = "Home";

// the tiles
const P_VIEW: u16 = 1;
const B_REFRESH: u16 = 2;
const TILES: u16 = 3;
const L_STATUS: u16 = 4;
// setting up
const L_SERVER: u16 = 10;
const F_SERVER: u16 = 11;
const L_TOKEN: u16 = 12;
const F_TOKEN: u16 = 13;
const L_HELP: u16 = 14;
const L_HELP2: u16 = 18;
const B_CONNECT: u16 = 15;
const B_CARD: u16 = 16;
const B_CANCEL: u16 = 17;
// details
const L_LINE: u16 = 20; // up to 4 lines: 20-23
const C_SWITCH: u16 = 30;
const S_BRIGHT: u16 = 31;
const L_BRIGHT: u16 = 32;
const B_COLDER: u16 = 33;
const B_WARMER: u16 = 34;
const L_TARGET: u16 = 35;
const B_OPEN: u16 = 36;
const B_STOP: u16 = 37;
const B_CLOSE: u16 = 38;
const C_FAV: u16 = 39;
const C_PIN: u16 = 40;
const B_DONE: u16 = 41;

const MN_REFRESH: u16 = 1;
const MN_SERVER: u16 = 2;
const MN_TITLE: u16 = 3;
const MN_ABOUT: u16 = 4;

/// Tiles in a view, at most (the control's own limit).
const SHOWN: usize = tiles::MAX_TILES;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Setup,
    Tiles,
    Details,
}

#[derive(Clone, PartialEq)]
enum View {
    Favourites,
    All,
    Area(String),
    Kind(Kind),
}

impl View {
    fn name(&self) -> String {
        match self {
            View::Favourites => "Favourites".into(),
            View::All => "All".into(),
            View::Area(a) => a.clone(),
            View::Kind(k) => Kind::VIEWS.iter().find(|v| v.0 == *k).map_or("", |v| v.1).into(),
        }
    }
}

#[derive(Clone, PartialEq)]
enum Want {
    /// GET /api/: the address and token checked, with what was typed.
    Check { server: String, token: String },
    States,
    Areas,
    /// A service call for this entity.
    Call(String),
}

struct Home {
    screen: Screen,
    settings: Settings,
    /// The token, open, only in memory.
    token: String,
    entities: Vec<Entity>,
    areas: Vec<Area>,
    view: View,
    /// The views offered, as in the popup.
    views: Vec<View>,
    /// The entities on the tiles, by index into `entities`.
    shown: Vec<usize>,
    /// The entity whose details are shown.
    detail: String,
    asked: Vec<(i32, Want)>,
    /// Opened by a pinned icon: switch this one once the states are in.
    pinned_tap: Option<String>,
    /// When the states were last read (minutes of the day), for the status line.
    updated: Option<i32>,
}

fn fh() -> i32 {
    Font::Std.height()
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, y, w, fh() + 4), text, 0);
    w
}

fn label(id: u16, x: i32, y: i32, w: i32, text: &str) {
    let _ = ctl::add(id, Ctl::Label, Rect::new(x, y, w, fh()), text, 0);
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected.",
        NetError::Dns => "The server's name was not found.",
        NetError::Connect => "The server refused (is the port right?).",
        NetError::Timeout => "The server did not answer.",
        NetError::Tls | NetError::Cert | NetError::CertName | NetError::CertDate | NetError::CertChanged => {
            "The secure connection failed."
        }
        _ => "The connection failed.",
    }
}

fn icon_of(look: Look) -> i32 {
    match look {
        Look::Bulb => icon::BULB,
        Look::Plug => icon::PLUG,
        Look::Thermometer => icon::THERMOMETER,
        Look::Blinds => icon::BLINDS,
        Look::Play => icon::PLAY,
        Look::Fan => icon::FAN,
        Look::Door => icon::DOOR,
        Look::Lock => icon::LOCK,
        Look::Power => icon::POWER,
        Look::Star => icon::STAR,
        Look::Info => icon::INFO,
        Look::Warning => icon::WARNING,
    }
}

/// The title row's pictures: the system icons' art (os/assets/icons/system.txt).
fn bits_of(look: Option<Look>) -> [u8; 32] {
    let hex = match look {
        None => "018003c006600c301818300c6006ffff2004200423c42244224422443ffc0000", // home
        Some(Look::Bulb) => "03c00c30100820042004200422441188099005a007e0042007e0042003c00000",
        Some(Look::Plug) => "0c300c300c300c303ffc20042004200410080810066001800180018001800180",
        Some(Look::Thermometer) => "01800240025c02400258024003dc03c003d803c007e00ff00ff00ff007e003c0",
        Some(Look::Blinds) => "ffff8001bffd8001bffd8001bffd8001bffd8001bffd8081808181c18001ffff",
        Some(Look::Play) => "000018001e001b8018e01838180c18061806180c183818e01b801e0018000000",
        Some(Look::Fan) => "07800fc00fc007c003c601dec1bffdbffdbffd837b8063c003e003f003f001e0",
        Some(Look::Door) => "1ff8100817e81428142817e8100810681068100817e81428142817e810087ffe",
        Some(Look::Lock) => "000007e00c300810081008103ffc3ffc3e7c3c3c3c3c3e7c3f7c3ffc3ffc0000",
        Some(Look::Power) => "018001801998318c61864182c183c003c003c00340026006300c1c3807e00000",
        Some(Look::Star) => "0180018003c003c007e0ffff7ffe3ffc1ff80ff00ff01e781c38381c300c0000",
        Some(Look::Info) => "07e0181821844182400283818181818181818181418243c22004181807e00000",
        Some(Look::Warning) => "0180018003c00240066005a00db0099019981188300c218461864002ffff0000",
    };
    bits_from_hex(hex).unwrap_or([0; 32])
}

fn now_minute() -> i32 {
    (pda::time::now().rem_euclid(86400) / 60) as i32
}

/// The app's key, or None on a system without one (nothing is then kept on the card).
fn app_key() -> Option<[u8; 32]> {
    crypto::app_key().ok()
}

fn seal(server: &str, token: &str) -> Option<String> {
    let mut key = app_key()?;
    let sealed = crypto::encrypt(&key, token.as_bytes(), file::aad(server).as_bytes()).ok();
    crypto::wipe(&mut key);
    Some(format!("{}{}", MARK, file::hex(&sealed?)))
}

fn unseal(server: &str, sealed: &str) -> Option<String> {
    let bytes = file::unhex(sealed.strip_prefix(MARK)?)?;
    let mut key = app_key()?;
    let open = crypto::decrypt(&key, &bytes, file::aad(server).as_bytes()).ok();
    crypto::wipe(&mut key);
    String::from_utf8(open?).ok()
}

impl Home {
    fn save(&self) {
        let _ = pda::fs::write(FILE, self.settings.to_text());
    }

    fn status(&self, text: &str) {
        if self.screen == Screen::Tiles {
            let _ = ctl::set_text(L_STATUS, text);
            ctl::draw(L_STATUS);
        } else {
            dialog::status(Some(text), 2500);
        }
    }

    fn updated_text(&self) -> String {
        match self.updated {
            Some(m) => format!("Updated {}.", pda::time::format(pda::time::Form::Time, m as i64 * 60)),
            None => String::new(),
        }
    }

    // ---- requests ----

    fn ask(&mut self, method: &str, path: &str, body: &str, want: Want) -> bool {
        let (server, token) = match &want {
            Want::Check { server, token } => (server.clone(), token.clone()),
            _ => (self.settings.server.clone(), self.token.clone()),
        };
        let url = format!("{}{}", server, path);
        let auth = format!("Bearer {}", token);
        let mut req = Request::new(method, &url).header("Authorization", &auth).max_bytes(net::BODY_MAX);
        if !body.is_empty() {
            req = req.header("Content-Type", "application/json").body(body.as_bytes());
        }
        match req.send() {
            Ok(id) => {
                self.asked.push((id, want));
                true
            }
            Err(pda::Error::Denied) => {
                pda::alert(
                    AlertKind::Error,
                    NAME,
                    "Home is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.",
                    "OK",
                );
                false
            }
            Err(_) => {
                self.status("The request could not be sent.");
                false
            }
        }
    }

    fn refresh(&mut self) {
        if self.asked.iter().any(|a| a.1 == Want::States) {
            return;
        }
        if self.ask("GET", "/api/states", "", Want::States) {
            self.status("Asking Home Assistant...");
            if self.areas.is_empty() {
                self.ask("POST", "/api/template", &areas::request_body(), Want::Areas);
            }
        }
    }

    fn send(&mut self, call: Call, id: &str) {
        self.ask("POST", &call.path(), &call.body, Want::Call(id.to_string()));
    }

    fn net_done(&mut self, id: i32) {
        let Some(at) = self.asked.iter().position(|a| a.0 == id) else { return net::close(id) };
        let (_, want) = self.asked.remove(at);
        let a = net::answer(id);
        net::close(id);
        let a = match a {
            Ok(a) => a,
            Err(_) => return self.status("The connection failed."),
        };
        if let Some(e) = a.error {
            if want != Want::Areas {
                self.status(net_words(e));
            }
            if let Want::Call(id) = &want {
                self.redraw_entity(id);
            }
            return;
        }
        let ok = (200..300).contains(&a.status);
        if !ok && want != Want::Areas {
            let why = match a.status {
                401 | 403 => "Home Assistant refused the token.".to_string(),
                404 => "No Home Assistant at that address.".to_string(),
                s => {
                    let m = homeapi::message(&a.body);
                    if m.is_empty() { format!("Home Assistant answered {}.", s) } else { m }
                }
            };
            if let Want::Call(id) = &want {
                self.redraw_entity(id);
            }
            return self.status(&why);
        }
        match want {
            Want::Check { server, token } => self.connected(server, token),
            Want::States => {
                self.entities = parse_states(&a.body);
                self.updated = Some(now_minute());
                self.update_title_icons();
                if self.screen == Screen::Tiles {
                    self.fill_views();
                    self.fill_tiles();
                    self.status(&self.updated_text());
                }
                if let Some(id) = self.pinned_tap.take() {
                    self.tap_entity(&id);
                }
            }
            Want::Areas => {
                if ok {
                    self.areas = areas::parse(&String::from_utf8_lossy(&a.body));
                    if self.screen == Screen::Tiles {
                        self.fill_views();
                    }
                }
            }
            Want::Call(id) => {
                let changed = parse_states(&a.body);
                let had = changed.iter().any(|e| e.id == id);
                merge(&mut self.entities, changed);
                self.update_title_icons();
                let name = self.entity(&id).map(|e| (e.name.clone(), e.state_text()));
                match self.screen {
                    Screen::Tiles => {
                        self.fill_tiles();
                        if let Some((n, s)) = name {
                            self.status(&if had { format!("{}: {}.", n, s) } else { format!("{}: done.", n) });
                        }
                    }
                    Screen::Details if self.detail == id => self.show_details(),
                    _ => {}
                }
            }
        }
    }

    fn entity(&self, id: &str) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }

    // ---- setting up ----

    fn connected(&mut self, server: String, token: String) {
        self.settings.server = server.clone();
        self.token = token.clone();
        match seal(&server, &token) {
            Some(s) => self.settings.token = s,
            None => {
                self.settings.token.clear();
                pda::alert(
                    AlertKind::Warning,
                    NAME,
                    "This system can't seal the token, so it is kept only until Home closes.",
                    "OK",
                );
            }
        }
        self.save();
        self.show_tiles();
        self.refresh();
    }

    fn show_setup(&mut self) {
        self.screen = Screen::Setup;
        ctl::clear();
        pda::title(NAME);
        let s = pda::screen();
        let w = s.width - 8;
        let mut y = 22;
        label(L_SERVER, 4, y, w, "Server address:");
        y += fh() + 2;
        let _ = ctl::field(F_SERVER, Rect::new(4, y, w, fh()), 120, &self.settings.server, 0);
        let _ = ctl::set_hint(F_SERVER, "homeassistant.local:8123");
        y += fh() + 8;
        label(L_TOKEN, 4, y, w, "Access token:");
        y += fh() + 2;
        let _ = ctl::field(F_TOKEN, Rect::new(4, y, w, fh()), 300, &self.token, flags::PASSWORD);
        y += fh() + 8;
        // two labels: a label holds 63 bytes
        let help = ["The token: in Home Assistant, your profile, Security tab.", "Or put it in token.txt in this app's folder on the card."];
        for (i, t) in help.iter().enumerate() {
            let id = if i == 0 { L_HELP } else { L_HELP2 };
            let _ = ctl::add(id, Ctl::Label, Rect::new(4, y, w, 2 * fh()), t, 0);
            let _ = ctl::set_style(id, style::LABEL_WRAP);
            y += 2 * fh() + 4;
        }
        let by = bottom() + 2;
        let mut x = 4;
        x += button(B_CONNECT, x, by, "Connect") + 4;
        x += button(B_CARD, x, by, "From Card") + 4;
        if !self.token.is_empty() {
            button(B_CANCEL, x, by, "Cancel");
        }
        pda::form_draw();
        let _ = ctl::focus(F_SERVER);
    }

    fn connect(&mut self) {
        let Some(server) = tidy_address(&ctl::field_text(F_SERVER)) else {
            return self.status("Write the server's address, such as homeassistant.local:8123.");
        };
        let token: String = ctl::field_text(F_TOKEN).chars().filter(|c| !c.is_whitespace()).collect();
        if token.is_empty() {
            return self.status("Write the access token, or put it in token.txt.");
        }
        if self.ask("GET", "/api/", "", Want::Check { server, token }) {
            self.status("Connecting...");
        }
    }

    fn token_from_card(&mut self) {
        match pda::fs::read_to_string(TOKEN_FILE) {
            Ok(t) => {
                let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
                let _ = pda::fs::remove(TOKEN_FILE);
                let _ = ctl::set_text(F_TOKEN, &t);
                ctl::draw(F_TOKEN);
                self.status("Token read; token.txt removed.");
            }
            Err(_) => self.status("There is no token.txt in this app's folder."),
        }
    }

    // ---- the tiles ----

    fn in_view(&self, e: &Entity) -> bool {
        match &self.view {
            View::Favourites => self.settings.is_favourite(&e.id),
            View::All => e.kind() != Kind::Other,
            View::Area(name) => self.areas.iter().any(|a| a.name == *name && a.entities.iter().any(|x| *x == e.id)),
            View::Kind(k) => e.kind() != Kind::Other && e.kind().view() == *k,
        }
    }

    fn fill_views(&mut self) {
        let mut v = Vec::new();
        if !self.settings.favourites.is_empty() {
            v.push(View::Favourites);
        }
        v.push(View::All);
        for a in &self.areas {
            v.push(View::Area(a.name.clone()));
        }
        for (k, _) in Kind::VIEWS {
            if self.entities.iter().any(|e| e.kind() != Kind::Other && e.kind().view() == k) {
                v.push(View::Kind(k));
            }
        }
        if !v.contains(&self.view) {
            self.view = v[0].clone();
        }
        let names: Vec<String> = v.iter().map(|x| x.name()).collect();
        let at = v.iter().position(|x| *x == self.view).unwrap_or(0);
        self.views = v;
        let _ = ctl::set_items(P_VIEW, &names);
        let _ = ctl::set_value(P_VIEW, at as i32);
        let _ = ctl::set_text(P_VIEW, &names[at]);
        ctl::draw(P_VIEW);
    }

    fn tile_of(e: &Entity, busy: bool) -> Tile {
        Tile {
            name: e.name.clone(),
            state: if busy { "...".to_string() } else { e.state_text() },
            icon: Some(icon_of(e.look())),
            on: e.is_on(),
            dim: e.gone(),
        }
    }

    fn fill_tiles(&mut self) {
        let wanted: Vec<usize> =
            (0..self.entities.len()).filter(|&i| self.in_view(&self.entities[i])).take(SHOWN).collect();
        if wanted != self.shown {
            let _ = tiles::clear(TILES);
            for &i in &wanted {
                let _ = tiles::push(TILES, &Self::tile_of(&self.entities[i], false));
            }
            self.shown = wanted;
        } else {
            for (t, &i) in self.shown.iter().enumerate() {
                let tile = Self::tile_of(&self.entities[i], false);
                if tiles::get(TILES, t as i32).ok().as_ref() != Some(&tile) {
                    let _ = tiles::set(TILES, t as i32, &tile);
                }
            }
        }
        let empty = self.shown.is_empty() && !self.entities.is_empty();
        if empty && self.view == View::Favourites {
            self.status("No favourites yet: hold a tile, then Favourite.");
        }
    }

    /// Draws one entity's tile again as it is (after a failed change).
    fn redraw_entity(&mut self, id: &str) {
        if self.screen != Screen::Tiles {
            return;
        }
        if let Some(t) = self.shown.iter().position(|&i| self.entities[i].id == id) {
            let _ = tiles::set(TILES, t as i32, &Self::tile_of(&self.entities[self.shown[t]], false));
        }
    }

    fn show_tiles(&mut self) {
        self.screen = Screen::Tiles;
        ctl::clear();
        pda::title(NAME);
        let s = pda::screen();
        let bt = "Refresh";
        let bw = pda::text_width(Font::Std, bt) + 14;
        let _ = ctl::add(P_VIEW, Ctl::Popup, Rect::new(2, 19, s.width - bw - 10, fh()), "", 0);
        let _ = ctl::add(B_REFRESH, Ctl::Button, Rect::new(s.width - bw - 2, 18, bw, fh() + 2), bt, 0);
        let top = 20 + fh() + 4;
        let cols = if s.width >= 320 { 3 } else { 2 };
        let _ = tiles::add(TILES, Rect::new(0, top, s.width, bottom() - top), cols);
        label(L_STATUS, 2, bottom() + 3, s.width - 4, &self.updated_text());
        self.shown.clear();
        self.fill_views();
        self.fill_tiles();
        pda::form_draw();
    }

    fn tap_entity(&mut self, id: &str) {
        let Some(e) = self.entity(id) else { return };
        let Some(call) = e.tap() else {
            let what = format!("{}: {}.", e.name, e.state_text());
            return self.status(&what);
        };
        if self.screen == Screen::Tiles {
            if let Some(t) = self.shown.iter().position(|&i| self.entities[i].id == id) {
                let _ = tiles::set(TILES, t as i32, &Self::tile_of(&self.entities[self.shown[t]], true));
            }
        }
        let id = id.to_string();
        self.send(call, &id);
    }

    // ---- details ----

    fn show_details(&mut self) {
        let Some(e) = self.entity(&self.detail).cloned() else { return self.show_tiles() };
        self.screen = Screen::Details;
        ctl::clear();
        pda::title(&e.name);
        let s = pda::screen();
        let w = s.width - 8;
        let mut y = 20;
        for (i, line) in e.detail_lines().iter().take(4).enumerate() {
            label(L_LINE + i as u16, 4, y, w, line);
            y += fh() + 1;
        }
        y += 4;
        let k = e.kind();
        if e.switch(true).is_some() && !e.gone() {
            let words = match k {
                Kind::Cover => "Open",
                Kind::Lock => "Locked",
                _ => "On",
            };
            let _ = ctl::add(C_SWITCH, Ctl::Check, Rect::new(4, y, 120, fh() + 2), words, 0);
            let _ = ctl::set_style(C_SWITCH, style::CHECK_SWITCH);
            let _ = ctl::set_value(C_SWITCH, e.is_on() as i32);
            y += fh() + 8;
        }
        if k == Kind::Light && e.dimmable && !e.gone() {
            label(L_BRIGHT, 4, y, 80, "Brightness:");
            let pct = e.brightness.map_or(0, |b| (b as i32 * 100 + 127) / 255);
            let _ = ctl::add(S_BRIGHT, Ctl::Slider, Rect::new(84, y, w - 84, fh()), "", 0);
            let _ = ctl::set_range(S_BRIGHT, 0, 100, 10);
            let _ = ctl::set_value(S_BRIGHT, pct);
            y += fh() + 8;
        }
        if k == Kind::Climate && e.target_tenths().is_some() {
            let t = format!("Target: {}°", e.target);
            label(L_TARGET, 4, y + 2, 100, &t);
            let x = 108;
            let bw = button(B_COLDER, x, y, "Colder");
            button(B_WARMER, x + bw + 4, y, "Warmer");
            y += fh() + 10;
        }
        if k == Kind::Cover && !e.gone() {
            let mut x = 4;
            x += button(B_OPEN, x, y, "Open") + 4;
            x += button(B_STOP, x, y, "Stop") + 4;
            button(B_CLOSE, x, y, "Close");
            y += fh() + 10;
        }
        let _ = ctl::add(C_FAV, Ctl::Check, Rect::new(4, y, w, fh() + 2), "Favourite", 0);
        let _ = ctl::set_value(C_FAV, self.settings.is_favourite(&e.id) as i32);
        y += fh() + 6;
        let _ = ctl::add(C_PIN, Ctl::Check, Rect::new(4, y, w, fh() + 2), "In the title row", 0);
        let _ = ctl::set_value(C_PIN, self.settings.pin_of(&e.id).is_some() as i32);
        button(B_DONE, 4, bottom() + 2, "Done");
        pda::form_draw();
    }

    fn details_control(&mut self, id: u16, value: i32) {
        let Some(e) = self.entity(&self.detail).cloned() else { return };
        let call = match id {
            C_SWITCH => e.switch(value != 0),
            S_BRIGHT => Some(e.brightness_call(value.max(0) as u32)),
            B_COLDER | B_WARMER => match e.nudge(id == B_WARMER) {
                Some((c, n)) => {
                    let t = format!("Target: {}°", homeapi::tenths_text(n));
                    let _ = ctl::set_text(L_TARGET, &t);
                    ctl::draw(L_TARGET);
                    Some(c)
                }
                None => {
                    self.status("That is as far as it goes.");
                    None
                }
            },
            B_OPEN => Some(e.cover_call(CoverMove::Open)),
            B_STOP => Some(e.cover_call(CoverMove::Stop)),
            B_CLOSE => Some(e.cover_call(CoverMove::Close)),
            C_FAV => {
                self.settings.set_favourite(&e.id, value != 0);
                self.save();
                None
            }
            C_PIN => {
                self.pin(&e, value != 0);
                None
            }
            B_DONE => {
                self.show_tiles();
                None
            }
            _ => None,
        };
        if let Some(c) = call {
            self.send(c, &e.id);
        }
    }

    // ---- the title row ----

    fn pin(&mut self, e: &Entity, on: bool) {
        if !on {
            if let Some(n) = self.settings.unpin(&e.id) {
                title_icon::clear(n as i32);
                self.save();
            }
            return;
        }
        let Some(n) = self.settings.pin(&e.id) else {
            let _ = ctl::set_value(C_PIN, 0);
            ctl::draw(C_PIN);
            return self.status(&format!("{} are in the title row already: take one out first.", PINS));
        };
        if self.set_pin_icon(n, e) {
            self.save();
            self.status("In the title row: see Quick Buttons.");
        } else {
            self.settings.unpin(&e.id);
            let _ = ctl::set_value(C_PIN, 0);
            ctl::draw(C_PIN);
            self.status("Icons in the title row were not allowed.");
        }
    }

    fn set_pin_icon(&self, n: usize, e: &Entity) -> bool {
        let icon = TitleIcon { bits: bits_of(Some(e.look())), label: &e.name, text: "", on: e.is_on() };
        title_icon::set(n as i32, &icon)
    }

    fn set_own_icon(&self) -> bool {
        let lights = self.entities.iter().filter(|e| e.kind() == Kind::Light && e.is_on()).count();
        let text = if lights > 0 { format!("{}", lights) } else { String::new() };
        let icon = TitleIcon { bits: bits_of(None), label: NAME, text: &text, on: lights > 0 };
        title_icon::set(0, &icon)
    }

    fn update_title_icons(&mut self) {
        if self.settings.title_icon && !self.set_own_icon() {
            self.settings.title_icon = false;
            self.save();
        }
        for n in 1..=PINS {
            let Some(id) = self.settings.pins[n - 1].clone() else { continue };
            if let Some(e) = self.entity(&id) {
                self.set_pin_icon(n, e);
            }
        }
    }

    fn toggle_own_icon(&mut self) {
        if self.settings.title_icon {
            self.settings.title_icon = false;
            title_icon::clear(0);
            self.save();
            return self.status("The title row icon is taken away.");
        }
        if self.set_own_icon() {
            self.settings.title_icon = true;
            self.save();
            self.status("In the title row: see Quick Buttons.");
        } else {
            self.status("Icons in the title row were not allowed.");
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Setup, B_CONNECT) => self.connect(),
            (Screen::Setup, B_CARD) => self.token_from_card(),
            (Screen::Setup, B_CANCEL) => {
                self.show_tiles();
                if self.entities.is_empty() {
                    self.refresh();
                }
            }
            (Screen::Tiles, B_REFRESH) => self.refresh(),
            (Screen::Tiles, P_VIEW) => {
                if let Some(v) = self.views.get(value.max(0) as usize).cloned() {
                    self.view = v;
                    self.settings.view = self.view.name();
                    self.save();
                    self.fill_tiles();
                    if !self.shown.is_empty() {
                        self.status(&self.updated_text());
                    }
                }
            }
            (Screen::Details, _) => self.details_control(id, value),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_REFRESH if self.screen != Screen::Setup => self.refresh(),
            MN_SERVER => self.show_setup(),
            MN_TITLE => self.toggle_own_icon(),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Home",
                    "Your home's lights, switches, heating and more, from your own Home Assistant server (a free, open-source home automation server). Home is made for the Almanac and is not made or endorsed by Home Assistant's authors.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Home {
    fn start() -> Self {
        if pda::api_version().1 < 67 {
            pda::alert(AlertKind::Error, NAME, "Home needs a newer system (revision 67, for its tiles). Update the Almanac first.", "OK");
        }
        for (m, id, label, key) in [
            ("Home", MN_REFRESH, "Refresh", Some('R')),
            ("Home", MN_SERVER, "Server...", None),
            ("Options", MN_TITLE, "Title Row Icon", None),
            ("Options", MN_ABOUT, "About Home", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let settings = Settings::parse(&pda::fs::read_to_string(FILE).unwrap_or_default());
        let token = if settings.token.is_empty() { None } else { unseal(&settings.server, &settings.token) };
        let mut h = Home {
            screen: Screen::Setup,
            view: View::All,
            token: token.clone().unwrap_or_default(),
            entities: Vec::new(),
            areas: Vec::new(),
            views: Vec::new(),
            shown: Vec::new(),
            detail: String::new(),
            asked: Vec::new(),
            pinned_tap: None,
            updated: None,
            settings,
        };
        if !h.settings.view.is_empty() {
            let v = &h.settings.view;
            h.view = if v == "Favourites" {
                View::Favourites
            } else if let Some(k) = Kind::VIEWS.iter().find(|k| k.1 == v) {
                View::Kind(k.0)
            } else if v == "All" {
                View::All
            } else {
                View::Area(v.clone())
            };
        }
        if let Some(n) = title_icon::tapped().filter(|&n| n >= 1 && n as usize <= PINS) {
            h.pinned_tap = h.settings.pins[n as usize - 1].clone();
        }
        if h.settings.server.is_empty() || token.is_none() {
            if !h.settings.token.is_empty() {
                dialog::status(Some("The saved token can't be opened here: write it again."), 3000);
            }
            h.show_setup();
        } else {
            h.show_tiles();
            h.refresh();
        }
        h
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Tile { id: TILES, tile, held } => {
                let Some(&i) = self.shown.get(tile as usize) else { return };
                let id = self.entities[i].id.clone();
                if held {
                    self.detail = id;
                    self.show_details();
                } else {
                    self.tap_entity(&id);
                }
            }
            Event::Menu(id) => self.menu(id),
            Event::Net { id, news: News::Done(_) } => self.net_done(id),
            _ => {}
        }
    }
}

pda::app!(Home);
