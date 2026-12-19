//! A tide station: our own plain-text file (`*.tide` in the Tides app's folder), so a station
//! can come from NOAA (the app downloads it, or `tools/mktides.py` makes it on a computer) or
//! be written by hand from another office's published constants:
//!
//! ```text
//! # Tides station: heights in metres, phases in degrees (Greenwich, UTC)
//! name: Seattle, WA
//! id: 9447130
//! source: NOAA CO-OPS
//! position: 47.6026 -122.3393
//! datum: MLLW 2.006
//! M2 1.063 10.8
//! S2 0.268 36.8
//! ```
//!
//! `datum` names the chart datum heights are given above and says how far mean sea level is
//! above it; without it heights are about mean sea level ("MSL 0"). Each constituent line is
//! its name, amplitude (metres) and Greenwich phase lag κ (degrees); unknown names are
//! skipped. Lines starting with `#` are notes.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub struct Constant {
    /// An index into the crate's constituents.
    pub index: usize,
    pub amplitude: f64,
    pub phase: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub name: String,
    pub id: String,
    pub source: String,
    pub position: Option<(f64, f64)>,
    /// The chart datum's name ("MLLW", "LAT", "CD", "MSL").
    pub datum: String,
    /// Mean sea level above the chart datum (metres).
    pub msl: f64,
    pub constants: Vec<Constant>,
    /// Constituent lines whose names aren't known (skipped).
    pub unknown: usize,
}

impl Station {
    pub fn parse(text: &str) -> Option<Station> {
        let mut s = Station {
            name: String::new(),
            id: String::new(),
            source: String::new(),
            position: None,
            datum: "MSL".to_string(),
            msl: 0.0,
            constants: Vec::new(),
            unknown: 0,
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let v = v.trim();
                match k.trim().to_ascii_lowercase().as_str() {
                    "name" => s.name = v.to_string(),
                    "id" => s.id = v.to_string(),
                    "source" => s.source = v.to_string(),
                    "position" => {
                        let mut w = v.split_whitespace().map(|x| x.parse::<f64>());
                        if let (Some(Ok(a)), Some(Ok(b))) = (w.next(), w.next()) {
                            s.position = Some((a, b));
                        }
                    }
                    "datum" => {
                        let mut w = v.split_whitespace();
                        if let Some(n) = w.next() {
                            s.datum = n.to_string();
                        }
                        s.msl = w.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                    }
                    _ => {}
                }
                continue;
            }
            let mut w = line.split_whitespace();
            let (Some(n), Some(a), Some(p)) = (w.next(), w.next(), w.next()) else { continue };
            let (Ok(a), Ok(p)) = (a.parse::<f64>(), p.parse::<f64>()) else { continue };
            match crate::constituent(n) {
                Some(index) if a.is_finite() && p.is_finite() => {
                    if a != 0.0 {
                        s.constants.push(Constant { index, amplitude: a, phase: p });
                    }
                }
                _ => s.unknown += 1,
            }
        }
        (!s.constants.is_empty()).then_some(s)
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from("# Tides station: heights in metres, phases in degrees (Greenwich, UTC)\n");
        out.push_str(&format!("name: {}\n", self.name));
        if !self.id.is_empty() {
            out.push_str(&format!("id: {}\n", self.id));
        }
        if !self.source.is_empty() {
            out.push_str(&format!("source: {}\n", self.source));
        }
        if let Some((a, b)) = self.position {
            out.push_str(&format!("position: {:.4} {:.4}\n", a, b));
        }
        out.push_str(&format!("datum: {} {:.3}\n", self.datum, self.msl));
        for c in &self.constants {
            out.push_str(&format!("{} {:.3} {:.1}\n", crate::constituent_name(c.index), c.amplitude, c.phase));
        }
        out
    }

    /// A station from NOAA CO-OPS's answers (metric): `harcon.json` (its harmonic
    /// constants) and `datums.json` (heights of its datums, for MLLW).
    pub fn from_noaa(id: &str, name: &str, position: Option<(f64, f64)>, harcon: &str, datums: &str) -> Option<Station> {
        let mut s = Station {
            name: name.to_string(),
            id: id.to_string(),
            source: "NOAA CO-OPS".to_string(),
            position,
            datum: "MSL".to_string(),
            msl: 0.0,
            constants: Vec::new(),
            unknown: 0,
        };
        if json_text(harcon, "units").is_some_and(|u| !u.starts_with("meter")) {
            return None; // asked in metres
        }
        for obj in objects(harcon) {
            let (Some(n), Some(a), Some(p)) = (json_text(obj, "name"), json_num(obj, "amplitude"), json_num(obj, "phase_GMT")) else { continue };
            match crate::constituent(n) {
                Some(index) => {
                    if a != 0.0 {
                        s.constants.push(Constant { index, amplitude: a, phase: p });
                    }
                }
                None => s.unknown += 1,
            }
        }
        // the datums' heights above the station's own zero
        let mut msl = None;
        let mut mllw = None;
        for obj in objects(datums) {
            match json_text(obj, "name") {
                Some("MSL") => msl = json_num(obj, "value"),
                Some("MLLW") => mllw = json_num(obj, "value"),
                _ => {}
            }
        }
        if let (Some(m), Some(l)) = (msl, mllw) {
            s.datum = "MLLW".to_string();
            s.msl = m - l;
        }
        (!s.constants.is_empty()).then_some(s)
    }
}

/// The innermost `{...}` objects of a JSON text (NOAA's lists of flat objects).
fn objects(json: &str) -> impl Iterator<Item = &str> {
    let mut rest = json;
    core::iter::from_fn(move || loop {
        let open = rest.find('{')?;
        let close = open + rest[open..].find('}')?;
        let inner = &rest[open + 1..close];
        match inner.rfind('{') {
            Some(p) => {
                // a nested object starts later: go on from it
                rest = &rest[open + 1 + p..];
            }
            None => {
                rest = &rest[close + 1..];
                return Some(inner);
            }
        }
    })
}

fn json_raw<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{}\"", key);
    let p = obj.find(&k)? + k.len();
    let v = obj[p..].trim_start().strip_prefix(':')?.trim_start();
    Some(v)
}

fn json_text<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let v = json_raw(obj, key)?.strip_prefix('"')?;
    Some(&v[..v.find('"')?])
}

fn json_num(obj: &str, key: &str) -> Option<f64> {
    let v = json_raw(obj, key)?;
    let v = v.strip_prefix('"').unwrap_or(v);
    let end = v.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E')).unwrap_or(v.len());
    v[..end].parse().ok()
}
