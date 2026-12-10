//! Positions: degrees, and Web Mercator world units (the whole world 2^30 across, zoom 22
//! pixels; a zoom-14 tile is 2^16 across), as the map file stores them.
use libm::{atan, cos, log, sin, sinh, sqrt, tan};

pub const WORLD: f64 = (1u64 << 30) as f64;
pub const TILE_SHIFT: u32 = 16;
const PI: f64 = core::f64::consts::PI;
const EARTH_M: f64 = 6_371_008.8;

/// Degrees (latitude, longitude) to world units.
pub fn project(lat: f64, lon: f64) -> (i64, i64) {
    let lat = lat.clamp(-85.05, 85.05);
    let x = (lon + 180.0) / 360.0 * WORLD;
    let r = lat * PI / 180.0;
    let y = (1.0 - log(tan(r) + 1.0 / cos(r)) / PI) / 2.0 * WORLD;
    (round(x), round(y))
}

/// World units to degrees.
pub fn unproject(x: i64, y: i64) -> (f64, f64) {
    let lon = x as f64 / WORLD * 360.0 - 180.0;
    let lat = atan(sinh(PI * (1.0 - 2.0 * y as f64 / WORLD))) * 180.0 / PI;
    (lat, lon)
}

fn round(v: f64) -> i64 {
    if v >= 0.0 {
        (v + 0.5) as i64
    } else {
        (v - 0.5) as i64
    }
}

/// Metres per world unit at a world y.
pub fn meters_per_unit(y: i64) -> f64 {
    let (lat, _) = unproject(0, y);
    40_075_016.686 * cos(lat * PI / 180.0) / WORLD
}

/// The great-circle distance in metres (haversine).
pub fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = PI / 180.0;
    let (la1, la2) = (a.0 * r, b.0 * r);
    let dla = la2 - la1;
    let dlo = (b.1 - a.1) * r;
    let h = sin(dla / 2.0) * sin(dla / 2.0) + cos(la1) * cos(la2) * sin(dlo / 2.0) * sin(dlo / 2.0);
    2.0 * EARTH_M * libm::asin(sqrt(h.min(1.0)))
}

/// A distance in words: "85 m", "1.2 km", "15 km".
pub fn distance_text(m: f64) -> alloc::string::String {
    if m < 1000.0 {
        alloc::format!("{} m", round(m))
    } else if m < 10_000.0 {
        let t = round(m / 100.0);
        alloc::format!("{}.{} km", t / 10, t % 10)
    } else {
        alloc::format!("{} km", round(m / 1000.0))
    }
}

/// Degrees as text: "51.75000 N, 1.25000 W".
pub fn degrees_text(lat: f64, lon: f64) -> alloc::string::String {
    let f = |v: f64| {
        let t = round(v.abs() * 100_000.0);
        alloc::format!("{}.{:05}", t / 100_000, t % 100_000)
    };
    alloc::format!("{} {}, {} {}", f(lat), if lat < 0.0 { 'S' } else { 'N' }, f(lon), if lon < 0.0 { 'W' } else { 'E' })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let (x, y) = project(51.75, -1.25);
        // the same numbers as tools/mkmap.py's project()
        assert_eq!((x, y), (533_142_642, 355_880_908));
        let (lat, lon) = unproject(x, y);
        assert!((lat - 51.75).abs() < 1e-6 && (lon + 1.25).abs() < 1e-6);
        assert!((meters_per_unit(y) - 0.023106).abs() < 0.00001);
        // London to Paris, about 344 km
        let d = distance((51.5074, -0.1278), (48.8566, 2.3522));
        assert!((d - 343_500.0).abs() < 1500.0);
        assert_eq!(distance_text(85.4), "85 m");
        assert_eq!(distance_text(1234.0), "1.2 km");
        assert_eq!(distance_text(15_400.0), "15 km");
        assert_eq!(degrees_text(51.75, -1.25), "51.75000 N, 1.25000 W");
    }
}
