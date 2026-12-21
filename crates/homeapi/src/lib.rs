//! Home Assistant for the Almanac's Home Assistant app: no device calls, so it is tested on the
//! PC (`cargo test` here).
//!
//! The app talks to Home Assistant's REST API (developers.home-assistant.io, "REST API"):
//! `GET /api/` to check the address and token, `GET /api/states` for every entity,
//! `POST /api/services/<domain>/<service>` with `{"entity_id": ...}` to do something (the
//! answer lists the states that changed), and `POST /api/template` for the areas (the REST API
//! has no list of them; a template can make one). Every request carries
//! `Authorization: Bearer <token>`, a long-lived access token made in the user's profile.
//!
//! - this file: entities, their state in words, what a tap does
//! - `areas`: the template that lists the areas, and its answer read
//! - `file`: the app's file (`home.txt`): the server, the sealed token, favourites, pins
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod areas;
pub mod file;
#[cfg(test)]
mod tests;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mastoapi::json::J;

/// What an entity is, from the first part of its id ("light.kitchen").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Light,
    Switch,
    Fan,
    Cover,
    Lock,
    Climate,
    MediaPlayer,
    Scene,
    Script,
    Button,
    Sensor,
    BinarySensor,
    Other,
}

impl Kind {
    pub fn of(domain: &str) -> Kind {
        match domain {
            "light" => Kind::Light,
            "switch" | "input_boolean" | "automation" => Kind::Switch,
            "fan" => Kind::Fan,
            "cover" => Kind::Cover,
            "lock" => Kind::Lock,
            "climate" | "water_heater" => Kind::Climate,
            "media_player" => Kind::MediaPlayer,
            "scene" => Kind::Scene,
            "script" => Kind::Script,
            "button" | "input_button" => Kind::Button,
            "sensor" => Kind::Sensor,
            "binary_sensor" => Kind::BinarySensor,
            _ => Kind::Other,
        }
    }

    /// The kinds offered as views, with their names.
    pub const VIEWS: [(Kind, &'static str); 9] = [
        (Kind::Light, "Lights"),
        (Kind::Switch, "Switches"),
        (Kind::Climate, "Climate"),
        (Kind::Cover, "Covers"),
        (Kind::Lock, "Locks"),
        (Kind::Fan, "Fans"),
        (Kind::MediaPlayer, "Media"),
        (Kind::Scene, "Scenes and scripts"),
        (Kind::Sensor, "Sensors"),
    ];

    /// The view an entity of this kind is in (scripts with scenes, binary sensors with
    /// sensors, buttons with switches).
    pub fn view(self) -> Kind {
        match self {
            Kind::Script => Kind::Scene,
            Kind::BinarySensor => Kind::Sensor,
            Kind::Button | Kind::Other => Kind::Switch,
            k => k,
        }
    }
}

/// The picture a tile shows; the app maps it to a system icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Bulb,
    Plug,
    Thermometer,
    Blinds,
    Play,
    Fan,
    Door,
    Lock,
    Power,
    Star,
    Info,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub state: String,
    pub unit: String,
    pub device_class: String,
    /// A light's brightness, 0-255, when it is on and can be dimmed.
    pub brightness: Option<u8>,
    /// A light can be dimmed (its colour modes are more than on/off).
    pub dimmable: bool,
    /// A climate entity's temperatures, as written ("20.5").
    pub current: String,
    pub target: String,
    pub min: String,
    pub max: String,
    pub step: String,
    /// A cover's position, 0 closed to 100 open, if it reports one.
    pub position: Option<u8>,
    /// A media player's title playing.
    pub media_title: String,
    /// When the state last changed (ISO 8601, as written).
    pub changed: String,
}

/// A service call: POST /api/services/<domain>/<service> with `body`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub domain: String,
    pub service: String,
    pub body: String,
}

impl Call {
    pub fn path(&self) -> String {
        format!("/api/services/{}/{}", self.domain, self.service)
    }
}

/// `s` as a JSON string, quotes included.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn literal_or_text(j: J) -> String {
    let l = j.literal();
    if l.is_empty() {
        j.text()
    } else {
        l.to_string()
    }
}

/// A number written in JSON as a whole number, if it is one (0-255).
fn small(j: J) -> Option<u8> {
    let l = j.literal();
    let whole = l.split('.').next().unwrap_or("");
    whole.parse::<u32>().ok().map(|n| n.min(255) as u8)
}

impl Entity {
    /// One entity from a state object (`{"entity_id": ..., "state": ..., "attributes": {...}}`).
    pub fn from_json(j: J) -> Option<Entity> {
        let id = j.get("entity_id").text();
        if !id.contains('.') {
            return None;
        }
        let a = j.get("attributes");
        let mut name = a.get("friendly_name").text();
        if name.is_empty() {
            name = id.split('.').nth(1).unwrap_or("").replace('_', " ");
        }
        let modes: Vec<String> = a.get("supported_color_modes").items().map(|m| m.text()).collect();
        Some(Entity {
            name,
            state: j.get("state").text(),
            unit: a.get("unit_of_measurement").text(),
            device_class: a.get("device_class").text(),
            brightness: small(a.get("brightness")),
            dimmable: modes.iter().any(|m| m != "onoff"),
            current: literal_or_text(a.get("current_temperature")),
            target: literal_or_text(a.get("temperature")),
            min: literal_or_text(a.get("min_temp")),
            max: literal_or_text(a.get("max_temp")),
            step: literal_or_text(a.get("target_temp_step")),
            position: small(a.get("current_position")),
            media_title: a.get("media_title").text(),
            changed: j.get("last_changed").text(),
            id,
        })
    }

    pub fn domain(&self) -> &str {
        self.id.split('.').next().unwrap_or("")
    }

    pub fn kind(&self) -> Kind {
        Kind::of(self.domain())
    }

    /// Unavailable or unknown: shown dim, a tap does nothing.
    pub fn gone(&self) -> bool {
        matches!(self.state.as_str(), "unavailable" | "unknown" | "")
    }

    /// Drawn dark: on, open, locked, playing, heating.
    pub fn is_on(&self) -> bool {
        match self.kind() {
            Kind::Cover => matches!(self.state.as_str(), "open" | "opening"),
            Kind::Lock => matches!(self.state.as_str(), "locked" | "locking"),
            Kind::Climate => !matches!(self.state.as_str(), "off" | "unavailable" | "unknown"),
            Kind::MediaPlayer => self.state == "playing",
            Kind::Scene | Kind::Script | Kind::Button | Kind::Sensor => false,
            _ => self.state == "on",
        }
    }

    /// The tile's picture.
    pub fn look(&self) -> Look {
        match self.kind() {
            Kind::Light => Look::Bulb,
            Kind::Switch => {
                if self.domain() == "switch" && self.device_class == "outlet" {
                    Look::Plug
                } else {
                    Look::Power
                }
            }
            Kind::Fan => Look::Fan,
            Kind::Cover => {
                if matches!(self.device_class.as_str(), "door" | "garage" | "gate") {
                    Look::Door
                } else {
                    Look::Blinds
                }
            }
            Kind::Lock => Look::Lock,
            Kind::Climate => Look::Thermometer,
            Kind::MediaPlayer => Look::Play,
            Kind::Scene | Kind::Script | Kind::Button => Look::Star,
            Kind::Sensor => {
                if self.device_class == "temperature" {
                    Look::Thermometer
                } else {
                    Look::Info
                }
            }
            Kind::BinarySensor => {
                if matches!(self.device_class.as_str(), "door" | "window" | "garage_door" | "opening") {
                    Look::Door
                } else if matches!(self.device_class.as_str(), "smoke" | "gas" | "moisture" | "problem" | "safety") {
                    Look::Warning
                } else {
                    Look::Info
                }
            }
            Kind::Other => Look::Info,
        }
    }

    /// The state in a few words, for a tile (at most 15 bytes where it can).
    pub fn state_text(&self) -> String {
        if self.gone() {
            return if self.state == "unavailable" { "Unavailable" } else { "Unknown" }.to_string();
        }
        let s = self.state.as_str();
        match self.kind() {
            Kind::Light => match (s, self.brightness) {
                ("on", Some(b)) => format!("On {}%", (b as u32 * 100 + 127) / 255),
                ("on", None) => "On".into(),
                _ => "Off".into(),
            },
            Kind::Switch | Kind::Fan => if s == "on" { "On" } else { "Off" }.into(),
            Kind::Cover => match (s, self.position) {
                ("open", Some(p)) if p < 100 => format!("Open {}%", p),
                ("open", _) => "Open".into(),
                ("closed", _) => "Closed".into(),
                ("opening", _) => "Opening".into(),
                ("closing", _) => "Closing".into(),
                _ => words(s),
            },
            Kind::Lock => match s {
                "locked" => "Locked".into(),
                "unlocked" => "Unlocked".into(),
                "jammed" => "Jammed".into(),
                _ => words(s),
            },
            Kind::Climate => {
                let unit = "°";
                if s == "off" {
                    if self.current.is_empty() {
                        "Off".into()
                    } else {
                        format!("{}{} off", self.current, unit)
                    }
                } else if !self.current.is_empty() && !self.target.is_empty() {
                    format!("{}{} > {}{}", self.current, unit, self.target, unit)
                } else {
                    words(s)
                }
            }
            Kind::MediaPlayer => words(s),
            Kind::Scene => "Scene".into(),
            Kind::Script => if s == "on" { "Running" } else { "Script" }.into(),
            Kind::Button => "Press".into(),
            Kind::Sensor | Kind::Other => {
                if self.unit.is_empty() {
                    words(s)
                } else {
                    format!("{} {}", short_number(s), self.unit)
                }
            }
            Kind::BinarySensor => binary_words(&self.device_class, s == "on").into(),
        }
    }

    /// What a tap does; `None` for what can't be done (sensors, gone ones).
    pub fn tap(&self) -> Option<Call> {
        if self.gone() {
            return None;
        }
        let d = self.domain();
        let (domain, service) = match self.kind() {
            Kind::Light | Kind::Switch | Kind::Fan | Kind::MediaPlayer => {
                if d == "media_player" {
                    (d, "media_play_pause")
                } else {
                    (d, "toggle")
                }
            }
            Kind::Cover => (d, "toggle"),
            Kind::Lock => (d, if self.state == "locked" { "unlock" } else { "lock" }),
            Kind::Climate => (d, if self.state == "off" { "turn_on" } else { "turn_off" }),
            Kind::Scene | Kind::Script => (d, "turn_on"),
            Kind::Button => (d, "press"),
            Kind::Sensor | Kind::BinarySensor | Kind::Other => return None,
        };
        Some(self.call(domain, service, &[]))
    }

    /// A call for this entity, with more fields (already JSON values).
    pub fn call(&self, domain: &str, service: &str, more: &[(&str, String)]) -> Call {
        let mut body = format!("{{\"entity_id\": {}", quote(&self.id));
        for (k, v) in more {
            body.push_str(&format!(", {}: {}", quote(k), v));
        }
        body.push('}');
        Call { domain: domain.into(), service: service.into(), body }
    }

    /// Turns it on or off (the details' switch).
    pub fn switch(&self, on: bool) -> Option<Call> {
        let d = self.domain();
        match self.kind() {
            Kind::Light | Kind::Switch | Kind::Fan | Kind::Climate | Kind::MediaPlayer => {
                Some(self.call(d, if on { "turn_on" } else { "turn_off" }, &[]))
            }
            Kind::Cover => Some(self.call(d, if on { "open_cover" } else { "close_cover" }, &[])),
            Kind::Lock => Some(self.call(d, if on { "lock" } else { "unlock" }, &[])),
            _ => None,
        }
    }

    /// A light at `pct` percent (0 turns it off).
    pub fn brightness_call(&self, pct: u32) -> Call {
        if pct == 0 {
            return self.call("light", "turn_off", &[]);
        }
        self.call("light", "turn_on", &[("brightness_pct", pct.min(100).to_string())])
    }

    /// The target temperature in tenths, as Home Assistant has it.
    pub fn target_tenths(&self) -> Option<i32> {
        tenths(&self.target)
    }

    /// One step up (`up`) or down from the target, kept within min and max; the call and the
    /// new target in tenths.
    pub fn nudge(&self, up: bool) -> Option<(Call, i32)> {
        let t = self.target_tenths()?;
        let step = tenths(&self.step).filter(|&s| s > 0).unwrap_or(5);
        let lo = tenths(&self.min).unwrap_or(50);
        let hi = tenths(&self.max).unwrap_or(350);
        let n = (if up { t + step } else { t - step }).clamp(lo, hi);
        if n == t {
            return None;
        }
        let call = self.call(self.domain(), "set_temperature", &[("temperature", tenths_text(n))]);
        Some((call, n))
    }

    /// The cover's buttons: open, stop, close.
    pub fn cover_call(&self, what: CoverMove) -> Call {
        let service = match what {
            CoverMove::Open => "open_cover",
            CoverMove::Stop => "stop_cover",
            CoverMove::Close => "close_cover",
        };
        self.call("cover", service, &[])
    }

    /// The details' lines: the state, and what more there is.
    pub fn detail_lines(&self) -> Vec<String> {
        let mut v = Vec::new();
        v.push(format!("State: {}", self.state_text()));
        if self.kind() == Kind::Climate && !self.current.is_empty() {
            v.push(format!("Now: {}°", self.current));
        }
        if !self.media_title.is_empty() {
            v.push(format!("Playing: {}", self.media_title));
        }
        v.push(format!("Entity: {}", self.id));
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverMove {
    Open,
    Stop,
    Close,
}

/// "21.5" as 215; None if it is not a number.
pub fn tenths(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let mut parts = s.splitn(2, '.');
    let whole: i32 = parts.next()?.parse().ok()?;
    let frac = match parts.next() {
        Some(f) if !f.is_empty() => {
            let d = f.as_bytes()[0];
            if !d.is_ascii_digit() || !f.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            (d - b'0') as i32
        }
        Some(_) => return None,
        None => 0,
    };
    let v = whole * 10 + frac;
    Some(if neg { -v } else { v })
}

/// 215 as "21.5", 210 as "21".
pub fn tenths_text(t: i32) -> String {
    let sign = if t < 0 { "-" } else { "" };
    let a = t.abs();
    if a % 10 == 0 {
        format!("{}{}", sign, a / 10)
    } else {
        format!("{}{}.{}", sign, a / 10, a % 10)
    }
}

/// A sensor's number kept short: "21.4567" as "21.5"; anything else as it is.
fn short_number(s: &str) -> String {
    match s.split_once('.') {
        Some((w, f)) if f.len() > 1 && w.bytes().all(|c| c.is_ascii_digit() || c == b'-') && f.bytes().all(|c| c.is_ascii_digit()) => {
            // rounded to one place
            let first = (f.as_bytes()[0] - b'0') as i32;
            let up = f.as_bytes()[1] >= b'5';
            let neg = w.starts_with('-');
            let whole: i32 = w.trim_start_matches('-').parse().unwrap_or(0);
            let mut t = whole * 10 + first + up as i32;
            if neg {
                t = -t;
            }
            tenths_text(t)
        }
        _ => s.to_string(),
    }
}

/// "heat_cool" as "Heat cool".
fn words(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        let c = if c == '_' { ' ' } else { c };
        if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A binary sensor's state in its device class's words.
fn binary_words(class: &str, on: bool) -> &'static str {
    match (class, on) {
        ("door" | "window" | "opening" | "garage_door", true) => "Open",
        ("door" | "window" | "opening" | "garage_door", false) => "Closed",
        ("motion" | "occupancy" | "presence", true) => "Detected",
        ("motion" | "occupancy" | "presence", false) => "Clear",
        ("moisture", true) => "Wet",
        ("moisture", false) => "Dry",
        ("smoke" | "gas" | "problem" | "safety", true) => "Alert",
        ("smoke" | "gas" | "problem" | "safety", false) => "OK",
        ("battery", true) => "Low",
        ("battery", false) => "Normal",
        ("connectivity", true) => "Connected",
        ("connectivity", false) => "Disconnected",
        ("lock", true) => "Unlocked",
        ("lock", false) => "Locked",
        (_, true) => "On",
        (_, false) => "Off",
    }
}

/// Every entity in an answer of `GET /api/states` (or a service call's: the states it
/// changed), sorted by name.
pub fn parse_states(body: &[u8]) -> Vec<Entity> {
    let mut v: Vec<Entity> = J::new(body).items().filter_map(Entity::from_json).collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    v
}

/// Puts changed states in place (or adds them), keeping the order by name.
pub fn merge(all: &mut Vec<Entity>, changed: Vec<Entity>) {
    for e in changed {
        match all.iter_mut().find(|x| x.id == e.id) {
            Some(x) => *x = e,
            None => {
                let at = all.iter().position(|x| x.name.to_lowercase() > e.name.to_lowercase()).unwrap_or(all.len());
                all.insert(at, e);
            }
        }
    }
}

/// The server's message on an error (`{"message": "..."}`), if it gave one.
pub fn message(body: &[u8]) -> String {
    J::new(body).get("message").text()
}

/// The address made tidy: a scheme added when there is none (http, as Home Assistant at home
/// usually is), no slash at the end, no "/api" either. None if it can't be an address.
pub fn tidy_address(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    let s = s.strip_suffix("/api").unwrap_or(s);
    if s.is_empty() || s.contains(' ') {
        return None;
    }
    let full = if s.starts_with("http://") || s.starts_with("https://") { s.to_string() } else { format!("http://{}", s) };
    let host = full.split("://").nth(1).unwrap_or("");
    if host.is_empty() || host.starts_with('/') || host.starts_with(':') || host.ends_with(':') {
        return None;
    }
    Some(full)
}
