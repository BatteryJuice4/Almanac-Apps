extern crate std;

use super::*;
use alloc::vec;

const LOG: &str = "# Workouts (Almanac)

== 2026-12-14 18:05 Push Day
time 48
Bench press: 60x8 60x8 60x7
Push-ups: x20 x18

== 2026-12-11 07:30 Run
note Windy
Run: 5km/27:40
future thing

== 2026-12-18 07:30 Push Day
Bench press: 60x8 62.5x6
Plank: 1:00 45s
";

#[test]
fn sets() {
    let cases = [
        ("60x8", Set { weight: Some(600), reps: Some(8), ..Set::default() }, "60x8", "60×8", 760),
        ("62.5X6", Set { weight: Some(625), reps: Some(6), ..Set::default() }, "62.5x6", "62.5×6", 750),
        ("x20", Set { reps: Some(20), ..Set::default() }, "x20", "×20", 20),
        ("12", Set { reps: Some(12), ..Set::default() }, "x12", "×12", 12),
        ("45s", Set { secs: Some(45), ..Set::default() }, "0:45", "0:45", 45),
        ("1:30", Set { secs: Some(90), ..Set::default() }, "1:30", "1:30", 90),
        ("3.2km/18:40", Set { dist: Some(320), secs: Some(1120), ..Set::default() }, "3.2km/18:40", "3.2 km in 18:40", 320),
        ("2.25mi", Set { dist: Some(225), miles: true, ..Set::default() }, "2.25mi", "2.25 mi", 225),
    ];
    for (t, set, text, show, score) in cases {
        let s = Set::parse(t).unwrap_or_else(|| panic!("{}", t));
        assert_eq!(s, set, "{}", t);
        assert_eq!(s.to_text(), text);
        assert_eq!(s.show(), show);
        assert_eq!(s.score(), score, "{}", t);
        assert_eq!(Set::parse(&s.to_text()), Some(s));
    }
    for t in ["", "x", "60x", "axb", "1:75", "0s", "km", "1.234km", "60.25x5"] {
        assert_eq!(Set::parse(t), None, "{}", t);
    }
    assert_eq!(Set::parse("100x1").unwrap().score(), 1000);
    assert_eq!(clock(3723), "1:02:03");
    assert_eq!(parse_tenths("7,5"), Some(75));
    assert_eq!(tenths(-15), "-1.5");
}

#[test]
fn log_file() {
    let log = Log::parse(LOG);
    let names: Vec<&str> = log.workouts.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, vec!["Run", "Push Day", "Push Day"]); // sorted by date
    let run = &log.workouts[0];
    assert_eq!((run.note.as_str(), run.other.clone()), ("Windy", vec!["future thing".to_string()]));
    let push = &log.workouts[1];
    assert_eq!((push.minutes, push.minute, push.sets()), (Some(48), 18 * 60 + 5, 5));
    assert_eq!(push.volume(), 600 * 8 * 2 + 600 * 7);
    assert_eq!(push.entries[0].show(), "60×8, 60×8, 60×7");
    let again = Log::parse(&log.to_text());
    assert_eq!(again, log);
    assert!(log.to_text().contains("\n== 2026-12-11 07:30 Run\nnote Windy\nRun: 5km/27:40\nfuture thing\n"));
}

#[test]
fn history() {
    let log = Log::parse(LOG);
    assert_eq!(log.exercises(), vec!["Bench press", "Plank", "Push-ups", "Run"]);
    assert_eq!(log.last_for("bench press", 2).unwrap().show(), "60×8, 60×8, 60×7");
    assert!(log.last_for("Bench press", 1).is_none());
    let p = log.progress("Bench press");
    assert_eq!(p.iter().map(|(d, s)| (*d, s.score())).collect::<Vec<_>>(), vec![(day_of(2026, 12, 14), 760), (day_of(2026, 12, 18), 760)]);
    let today = day_of(2026, 12, 18);
    assert_eq!(log.this_week(today), 2); // the 12th to the 18th
    assert_eq!(log.this_week(today + 5), 1);
    assert_eq!(log.week_streak(today), 2); // and the run on the 11th
    assert_eq!(log.week_streak(today + 14), 0);
}

#[test]
fn routines() {
    let text = "== Push Day\nBench press: 60x8 60x8 60x8\nPush-ups: x20 x20\n\n== Run\nRun: 5km\n";
    let list = parse_routines(text);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].body(), "Bench press: 60x8 60x8 60x8\nPush-ups: x20 x20");
    assert_eq!(parse_routines(&routines_text(&list)), list);
    let mut r = Routine { name: "Legs".to_string(), entries: vec![] };
    assert_eq!(r.set_body("Squat: 80x5 80x5\nLunges\nBad: 12y"), vec![3]);
    assert!(r.entries.is_empty());
    assert_eq!(r.set_body("Squat: 80x5 80x5\nLunges\n"), Vec::<usize>::new());
    assert_eq!(r.body(), "Squat: 80x5 80x5\nLunges:");
}

#[test]
fn next_sets() {
    let target = Entry::parse("Bench press: 60x8 60x8 62.5x6").unwrap();
    let last = Entry::parse("Bench press: 57.5x8 57.5x8 57.5x8 57.5x8").unwrap();
    let s = |t: &str| Set::parse(t).unwrap();
    assert_eq!(next_set(&[], Some(&target), Some(&last)), Some(s("60x8")));
    assert_eq!(next_set(&[s("60x8"), s("60x8")], Some(&target), Some(&last)), Some(s("62.5x6")));
    assert_eq!(next_set(&[s("60x8"); 3], Some(&target), Some(&last)), Some(s("57.5x8")));
    assert_eq!(next_set(&[s("60x8"); 4], Some(&target), Some(&last)), Some(s("60x8")));
    assert_eq!(next_set(&[], None, Some(&last)), Some(s("57.5x8")));
    assert_eq!(next_set(&[], None, None), None);
}
