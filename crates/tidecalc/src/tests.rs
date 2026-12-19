use super::*;
use alloc::string::String;
use alloc::vec::Vec;

fn data(name: &str) -> String {
    let p = std::format!("{}/../../tests/data/tides/{}", env!("CARGO_MANIFEST_DIR"), name);
    std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("{}", p))
}

const STATIONS: [(&str, &str); 4] = [("9447130", "Seattle, WA"), ("8518750", "The Battery, NY"), ("1612340", "Honolulu, HI"), ("9410170", "San Diego, CA")];

fn station(id: &str, name: &str) -> Station {
    Station::from_noaa(id, name, None, &data(&std::format!("harcon_{}.json", id)), &data(&std::format!("datums_{}.json", id))).unwrap()
}

/// "2026-12-18 07:28" as seconds since 1970 UTC.
fn when(s: &str) -> i64 {
    let (d, t) = s.split_once(' ').unwrap();
    let mut p = d.split('-').map(|x| x.parse::<i64>().unwrap());
    let (y, m, dd) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap());
    let (h, mi) = t.split_once(':').unwrap();
    days::day_of(y as i32, m as u32, dd as u32) as i64 * 86400 + h.parse::<i64>().unwrap() * 3600 + mi.parse::<i64>().unwrap() * 60
}

/// NOAA's predictions as (time, value) from their JSON.
fn noaa(text: &str) -> Vec<(i64, f64, Option<bool>)> {
    text.split('{')
        .filter_map(|o| {
            let t = o.split("\"t\":\"").nth(1)?.split('"').next()?;
            let v = o.split("\"v\":\"").nth(1)?.split('"').next()?.parse().ok()?;
            let ty = o.split("\"type\":\"").nth(1).map(|x| x.starts_with('H'));
            Some((when(t), v, ty))
        })
        .collect()
}

#[test]
fn speeds_follow_the_arguments() {
    // σ = Σ multiples × the arguments' speeds (degrees an hour)
    let rates = [15.0, 0.5490165, 0.0410686, 0.0046418, 0.0000020];
    for c in CONSTITUENTS.iter().filter(|c| c.name != "M1") {
        // (M1's speed has the perigee's motion too, which its nodal angle carries)
        let s: f64 = c.args.iter().zip(rates).map(|(m, r)| *m as f64 * r).sum();
        assert!((s - c.speed).abs() < 2e-6, "{} {} {}", c.name, s, c.speed);
    }
}

#[test]
fn heights_agree_with_noaa() {
    // NOAA's hourly predictions about mean sea level, 18-20 December 2026
    for (id, name) in STATIONS {
        let mut t = Tide::new(station(id, name));
        let msl = t.station.msl;
        let mut worst: f64 = 0.0;
        for (at, v, _) in noaa(&data(&std::format!("pred_{}.json", id))) {
            worst = worst.max((t.height(at) - msl - v).abs());
        }
        assert!(worst < 0.003, "{}: {:.4} m", name, worst);
    }
}

#[test]
fn highs_and_lows_agree_with_noaa() {
    for (id, name) in STATIONS {
        let mut t = Tide::new(station(id, name));
        let want = noaa(&data(&std::format!("hilo_{}.json", id)));
        let from = when("2026-12-18 00:00");
        let got = t.extremes(from, from + 3 * 86400);
        assert_eq!(got.len(), want.len(), "{}", name);
        for (g, (wt, wv, wh)) in got.iter().zip(want) {
            assert_eq!(Some(g.high), wh, "{}", name);
            assert!((g.t - wt).abs() <= 90, "{}: {} vs {}", name, g.t, wt); // NOAA gives minutes
            assert!((g.height - wv).abs() < 0.004, "{}: {} vs {}", name, g.height, wv);
        }
    }
}

#[test]
fn across_a_new_year() {
    // the year's arguments change at midnight UTC on 1 January: the curve doesn't jump
    let mut t = Tide::new(station("9447130", "Seattle, WA"));
    let ny = when("2027-01-01 00:00");
    let (a, b) = (t.height(ny - 1), t.height(ny));
    assert!((a - b).abs() < 0.002, "{} {}", a, b);
    // nor where the blending starts and ends, and a day away it is the year's own
    for edge in [ny - BLEND, ny + BLEND] {
        let (a, b) = (t.height(edge - 1), t.height(edge));
        assert!((a - b).abs() < 0.002, "{} {}", a, b);
    }
    let mut far = Tide::new(station("9447130", "Seattle, WA"));
    let day = ny + 86400;
    let own = far.station.msl + far.sum(2027, day, false);
    assert!((t.height(day) - own).abs() < 1e-9);
    // the highs and lows go on through it
    let e = t.extremes(ny - 86400, ny + 86400);
    assert!(e.len() >= 6 && e.windows(2).all(|w| w[0].high != w[1].high), "{:?}", e);
}

#[test]
fn station_files() {
    let s = station("9447130", "Seattle, WA");
    assert_eq!(s.datum, "MLLW");
    assert!((s.msl - 2.024).abs() < 0.001, "{}", s.msl); // NOAA: MSL 4.443, MLLW 2.419 above the station's zero
    assert_eq!(s.constants.len(), 34); // 37, three of them 0
    let text = s.to_text();
    assert!(text.contains("datum: MLLW 2.0"));
    assert!(text.contains("\nM2 1.063 10.8\n"));
    let back = Station::parse(&text).unwrap();
    assert_eq!(back.name, "Seattle, WA");
    assert_eq!(back.constants.len(), 34);
    // the same tides from the file as from NOAA's answers
    let (mut a, mut b) = (Tide::new(s), Tide::new(back));
    let at = when("2026-12-18 07:28");
    assert!((a.height(at) - b.height(at)).abs() < 0.001);

    // written by hand: other names, notes, an unknown constituent, no datum
    let hand = "# from a harbour office\nname: Somewhere\nM2 1.2 100 # the main one\nk1 0.3 200\nRHO1 0.01 5\nZZ9 1 1\nnonsense\n";
    let h = Station::parse(hand).unwrap();
    assert_eq!(h.constants.len(), 3);
    assert_eq!(h.unknown, 1);
    assert_eq!((h.datum.as_str(), h.msl), ("MSL", 0.0));
    assert!(Station::parse("name: Empty\n").is_none());
}

#[test]
fn index() {
    let text = "9447130|Seattle|WA|47.6026|-122.3393\n9446484|Tacoma|WA|47.2667|-122.4133\n8518750|The Battery|NY|40.7006|-74.0142\n9414290|San Francisco|CA|37.8063|-122.4659\n";
    let n: Vec<String> = index::search(text, "sea", 10).iter().map(|e| e.label()).collect();
    assert_eq!(n, ["Seattle, WA"]);
    let n: Vec<String> = index::search(text, "wa", 10).iter().map(|e| e.label()).collect();
    assert_eq!(n, ["Seattle, WA", "Tacoma, WA"]);
    let n: Vec<String> = index::search(text, "battery ny", 10).iter().map(|e| e.label()).collect();
    assert_eq!(n, ["The Battery, NY"]);
    let near = index::nearest(text, 47.5, -122.35, 2);
    assert_eq!(near[0].0.name, "Seattle");
    assert_eq!(near[1].0.name, "Tacoma");
    assert!((near[0].1 - 11.4).abs() < 1.0, "{}", near[0].1);
}
