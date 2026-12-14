use super::*;
use crate::plan::{Failed, Leg};
use std::collections::BTreeSet;
use std::format;
use std::string::ToString;

const HEDGELY: &[u8] = include_bytes!("../../../tests/data/transit/device/hedgely.transit");
const RANDOM: &[u8] = include_bytes!("../../../tests/data/transit/random.transit");
const ANSWERS: &str = include_str!("../../../tests/data/transit/answers.txt");

const MON: i32 = 20794; // 2026-12-07
const FRI: i32 = MON + 4;
const CHRISTMAS: i32 = MON + 18; // a Friday

fn open() -> Timetable<&'static [u8]> {
    Timetable::open(HEDGELY).unwrap()
}

fn find(t: &mut Timetable<&[u8]>, name: &str) -> u32 {
    (0..t.places).find(|i| t.name(*i).as_deref() == Some(name)).unwrap()
}

fn names(t: &mut Timetable<&[u8]>, typed: &str) -> Vec<String> {
    t.search(typed, 9).unwrap().into_iter().map(|i| t.name(i).unwrap()).collect()
}

#[test]
fn opens() {
    let t = open();
    assert_eq!((t.first, t.last), (MON, 20908));
    assert_eq!(t.title, "Hedgely");
    assert_eq!(t.credit, "Timetable data: Hedgely Buses, Wend Valley Railway.");
    let l: Vec<&str> = t.lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(l, ["1", "2", "12", "Ferry", "N1", "Wend Valley Line"]);
    assert_eq!(t.lines[5].kind_word(), "Train");
}

#[test]
fn searches() {
    let mut t = open();
    assert_eq!(names(&mut t, "hed"), ["Hedgely Station", "Upper Hedgely, The Green"]);
    assert_eq!(names(&mut t, "cafe"), ["Café Béa"]);
    assert_eq!(names(&mut t, "Béa"), ["Café Béa"]);
    assert_eq!(names(&mut t, "gre upp"), ["Upper Hedgely, The Green"]);
    assert_eq!(names(&mut t, "stat"), ["Station Road", "Hedgely Station"]);
    assert!(names(&mut t, "zzz").is_empty());
    assert!(names(&mut t, " ").is_empty());
}

#[test]
fn places() {
    let mut t = open();
    // the two sides of the road are one place
    let m = find(&mut t, "Market Place");
    let p = t.place(m).unwrap();
    assert_eq!(p.lines.iter().map(|l| t.lines[*l as usize].name.clone()).collect::<Vec<_>>(), ["1", "2", "12", "N1"]);
    let s = find(&mut t, "Hedgely Station");
    let p = t.place(s).unwrap();
    assert_eq!(p.change, 3); // transfers.txt
    let w: Vec<(String, i32)> = p.walks.iter().map(|w| (t.name(w.0).unwrap(), w.1)).collect();
    assert_eq!(w, [("Station Road".to_string(), 5)]);
    let (lat, lon) = t.position(s).unwrap();
    assert_eq!((lat, lon), (51_752_600, -1_234_000));
    let n = t.nearest(51_752_600, -1_234_000, 3).unwrap();
    assert_eq!(n[0], (s, 0));
    assert_eq!(t.name(n[1].0).unwrap(), "Station Road");
    assert!((220..226).contains(&n[1].1), "{}", n[1].1);
    assert_eq!(t.locate("Hedgely Station", 51_752_000, -1_234_500), Some(s));
    assert_eq!(t.locate("Hedgely Station", 51_952_000, -1_234_500), None);
    assert_eq!(t.locate("Hedgely", 51_752_000, -1_234_500), None);
    assert!(t.place(t.places).is_none() && t.position(t.places).is_none());
}

fn board(t: &mut Timetable<&[u8]>, place: &str, day: i32, at: i32, n: usize) -> Vec<String> {
    let id = find(t, place);
    let d = t.departures(id, day, at, n).unwrap();
    d.iter().map(|d| {
        let p = t.pattern(d.pattern).unwrap();
        format!("{}:{:02} {} {} {}", d.time / 60, d.time % 60, t.lines[d.line as usize].name, p.to, p.stops[d.stop as usize].platform)
    }).collect()
}

#[test]
fn departures() {
    let mut t = open();
    assert_eq!(board(&mut t, "Market Place", MON, 540, 4), ["9:00 1 Station Road ", "9:04 1 Upper Hedgely ", "9:07 2 Café Béa ", "9:08 2 Hospital "]);
    assert_eq!(board(&mut t, "Hedgely Station", MON, 540, 2), ["9:12 Wend Valley Line Wendmouth 1", "10:12 Wend Valley Line Wendmouth 1"]);
    // nothing leaves where the line ends
    assert!(board(&mut t, "Swan Island", MON, 540, 9).iter().all(|d| d.ends_with("Wend Quay ")));
    // Friday's night bus goes on into Saturday, and is Saturday's small hours
    assert_eq!(board(&mut t, "Market Place", FRI, 1430, 2), ["24:30 N1 Hospital ", "25:15 N1 Hospital "]);
    assert_eq!(board(&mut t, "Market Place", FRI + 1, 10, 2), ["0:30 N1 Hospital ", "1:15 N1 Hospital "]);
    // no buses on Christmas Day; Boxing Day's (a Saturday) are within a day of its evening
    assert!(board(&mut t, "Market Place", CHRISTMAS, 600, 1)[0].starts_with("30:34 1 "));
    // past the timetable's end
    let past = t.last + 2;
    assert!(board(&mut t, "Market Place", past, 600, 5).is_empty());
}

fn told(t: &mut Timetable<&[u8]>, from: &str, to: &str, day: i32, at: i32) -> Vec<String> {
    let (a, b) = (find(t, from), find(t, to));
    let js = t.journeys(a, b, day, at, 4, &mut |_| true).unwrap();
    js.iter().map(|j| {
        j.legs.iter().map(|l| match l {
            Leg::Walk { to, leave, arrive, .. } => format!("walk {}-{} {}", leave, arrive, t.name(*to).unwrap()),
            Leg::Ride { pattern, to, leave, arrive, .. } => {
                let p = t.pattern(*pattern).unwrap();
                let to = t.name(*to).unwrap();
                format!("{} {}-{} {}", t.lines[p.line as usize].name, leave, arrive, to)
            }
        }).collect::<Vec<_>>().join(", ")
    }).collect()
}

#[test]
fn journeys() {
    let mut t = open();
    let j = told(&mut t, "Station Road", "Hospital", MON, 545);
    assert_eq!(j[0], "1 570-574 Market Place, 2 578-590 Hospital");
    assert_eq!(j.len(), 4);
    // walk to the station in time for the train
    let j = told(&mut t, "Market Place", "Wendmouth", MON, 600);
    assert_eq!(j[0], "1 600-604 Station Road, walk 604-609 Hedgely Station, Wend Valley Line 612-636 Wendmouth");
    // a walk first leaves in time for the ride
    let j = told(&mut t, "Station Road", "Lower Bramley", MON, 600);
    assert_eq!(j[0], "walk 607-612 Hedgely Station, Wend Valley Line 612-623 Lower Bramley");
    // a walk all the way is kept once, first
    let j = told(&mut t, "Station Road", "Hedgely Station", MON, 600);
    assert_eq!(j, ["walk 600-605 Hedgely Station"]);
    // bus, then ferry
    let j = told(&mut t, "Café Béa", "Swan Island", MON, 600);
    assert!(j[0].ends_with("12 610-631 Wend Quay, Ferry 640-655 Swan Island") || j[0].ends_with("12 670-691 Wend Quay, Ferry 700-715 Swan Island"), "{}", j[0]);
    // over midnight, and nowhere to go
    assert_eq!(told(&mut t, "Station Road", "Hospital", FRI, 1420)[0], "N1 1420-1438 Hospital");
    let past = t.last + 5;
    assert!(told(&mut t, "Station Road", "Hospital", past, 600).is_empty());
    let (a, b) = (find(&mut t, "Café Béa"), find(&mut t, "Wendmouth"));
    assert!(t.journeys(a, a, MON, 600, 4, &mut |_| true).unwrap().is_empty());
    assert!(matches!(t.journeys(a, b, MON, 600, 4, &mut |_| true), Ok(v) if !v.is_empty()));
}

/// Against the plain search over every run in tests/data/transit/mkhedgely.py.
#[test]
fn answers() {
    let mut t = Timetable::open(RANDOM).unwrap();
    let mut asked = 0;
    for line in ANSWERS.lines() {
        let v: Vec<i32> = line.split(' ').map(|x| x.parse().unwrap()).collect();
        let (a, b, day, at) = (v[0] as u32, v[1] as u32, MON + v[2], v[3]);
        let js = t.journeys(a, b, day, at, 1000, &mut |_| true).unwrap();
        for rides in 0..=5 {
            let best = js.iter().filter(|j| j.rides() <= rides).map(|j| j.arrive()).min();
            assert_eq!(best.unwrap_or(-1), v[4 + rides], "{} with {} rides", line, rides);
        }
        for j in &js {
            check(&mut t, j, a, b, at);
        }
        let keys: BTreeSet<_> = js.iter().map(|j| (j.leave(), j.arrive(), j.rides())).collect();
        assert_eq!(keys.len(), js.len());
        asked += 1;
    }
    assert_eq!(asked, 300);
}

/// A journey holds together: each leg starts where and no earlier than the last one ended.
fn check(t: &mut Timetable<&[u8]>, j: &crate::plan::Journey, a: u32, b: u32, at: i32) {
    let (mut place, mut now, mut rode) = (a, at, false);
    for l in &j.legs {
        match l {
            Leg::Walk { from, to, leave, arrive } => {
                let walks = t.place(*from).unwrap().walks;
                assert!(*from == place && *leave >= now && walks.contains(&(*to, arrive - leave)));
                (place, now, rode) = (*to, *arrive, false);
            }
            Leg::Ride { pattern, run, day, on, off, from, to, leave, arrive } => {
                let p = t.pattern(*pattern).unwrap();
                let d = *day as i32 * DAY;
                assert!(*from == place && *leave >= now + if rode { t.place(*from).unwrap().change } else { 0 });
                assert_eq!((p.stops[*on as usize].place, p.stops[*off as usize].place), (*from, *to));
                assert_eq!((p.leave(*run as usize, *on as usize) + d, p.arrive(*run as usize, *off as usize) + d), (*leave, *arrive));
                assert!(on < off);
                (place, now, rode) = (*to, *arrive, true);
            }
        }
    }
    assert_eq!(place, b);
}

#[test]
fn can_be_stopped() {
    let mut t = Timetable::open(RANDOM).unwrap();
    assert_eq!(t.journeys(0, 23, MON, 600, 4, &mut |_| false), Err(Failed::Stopped));
}

/// A damaged file may give wrong answers but never a crash.
#[test]
fn damaged() {
    assert!(Timetable::open(&b"ALTRN\0\x02\0"[..]).is_none());
    let mut x = 12345u32;
    for n in 0..400 {
        let mut b = HEDGELY.to_vec();
        for _ in 0..6 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = if n % 4 == 0 { (x >> 8) as usize % 128 } else { (x >> 8) as usize % b.len() };
            b[i] = (x >> 24) as u8;
        }
        if n % 3 == 0 {
            b.truncate((x >> 4) as usize % b.len());
        }
        let Some(mut t) = Timetable::open(&b[..]) else { continue };
        t.search("hed", 9);
        t.nearest(51_752_600, -1_234_000, 3);
        for p in 0..t.places.min(20) {
            t.departures(p, MON, 600, 9);
        }
        let _ = t.journeys(0, 3, MON, 600, 2, &mut |_| true);
    }
}

/// How much a big timetable costs: BIG=file cargo test --release -- --ignored --nocapture big
#[test]
#[ignore]
fn big() {
    struct Counted<'a>(&'a [u8], &'a std::cell::Cell<(u32, u32)>);
    impl Source for Counted<'_> {
        fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
            let (n, b) = self.1.get();
            self.1.set((n + 1, b + len as u32));
            self.0.read(off, len)
        }
    }
    let b = std::fs::read(std::env::var("BIG").unwrap()).unwrap();
    let c = std::cell::Cell::new((0, 0));
    let mut t = Timetable::open(Counted(&b, &c)).unwrap();
    std::println!("open: {:?}", c.replace((0, 0)));
    t.search("pl", 40);
    std::println!("search: {:?}", c.replace((0, 0)));
    t.nearest(51_752_600, -1_234_000, 20);
    std::println!("nearest: {:?}", c.replace((0, 0)));
    t.departures(5, t.first, 600, 20);
    std::println!("departures: {:?}", c.replace((0, 0)));
    for i in 0..5 {
        let at = std::time::Instant::now();
        let (a, z) = (i * 331 % t.places, (i * 997 + 1700) % t.places);
        let r = t.journeys(a, z, t.first, 600, 4, &mut |_| true);
        std::println!("{:?}: {:?} reads, {:?} ms", r.map(|j| j.len()), c.replace((0, 0)), at.elapsed().as_millis());
    }
}

/// The files in tests/data are what today's tools make, from a folder and from a zip.
#[test]
fn files_are_fresh() {
    use std::process::Command;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("timetable-{}", std::process::id()));
    let py = |args: &[&str]| match Command::new("python3").args(args).current_dir(root).output() {
        Ok(o) => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            true
        }
        Err(_) => false, // no python3 here
    };
    let d = dir.to_str().unwrap();
    let (feed, zip, out) = (format!("{}/feed", d), format!("{}/feed.zip", d), format!("{}/out.transit", d));
    for (kind, args, kept) in [("hedgely", &["--from", "2026-12-07", "--title", "Hedgely"][..], HEDGELY), ("random", &["--from", "2026-12-06"][..], RANDOM)] {
        if !py(&["tests/data/transit/mkhedgely.py", kind, &feed]) {
            return;
        }
        assert!(kind != "random" || std::fs::read_to_string(format!("{}/answers.txt", feed)).unwrap() == ANSWERS);
        py(&["-c", "import shutil, sys; shutil.make_archive(sys.argv[1], 'zip', sys.argv[1])", &feed]);
        for from in [&feed, &zip] {
            let mut a = std::vec!["tools/mktransit.py", from, &out];
            a.extend(args);
            py(&a);
            assert!(std::fs::read(&out).unwrap() == kept, "tests/data/transit: {}'s file is stale: run tools/mktransit.py again", kind);
        }
        let _ = std::fs::remove_dir_all(&feed);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
