use super::*;
use alloc::vec;

fn entry(mood: u8, bed: i32, up: i32, tags: &[&str]) -> Entry {
    Entry { mood, bed: Some(bed), up: Some(up), tags: tags.iter().map(|t| t.to_string()).collect(), ..Entry::default() }
}

#[test]
fn file() {
    let t = "date,mood,bed,up,quality,tags,note\n2026-12-18,,,,,,\"Rain, \"\"again\"\"\"\n2026-12-19,4,23:10,06:45,3,Exercise; Friends,Snow\n";
    let b = Book::parse(t);
    assert_eq!(b.text(), t);
    let day = days::parse_day("2026-12-19").unwrap();
    let e = b.get(day);
    assert_eq!((e.mood, e.slept(), e.quality, e.tags.len()), (4, Some(455), 3, 2));
    assert_eq!(b.get(day - 1).note, "Rain, \"again\"");
    assert!(b.get(day + 1).is_empty());
    // what is not understood stays
    let odd = "2026-12-20,9,,,,,\nhello\n";
    let b = Book::parse(odd);
    assert!(b.days.is_empty() && b.text().ends_with(odd));
    // emptied days go, a note is one line
    let mut b = Book::parse(t);
    b.set(day, Entry::default());
    b.set(day - 1, Entry { note: " a\nb ".into(), ..Entry::default() });
    assert_eq!((b.days.len(), b.get(day - 1).note.as_str()), (1, "a b"));
}

#[test]
fn nights() {
    assert_eq!(entry(0, 60, 480, &[]).slept(), Some(420));
    assert_eq!(entry(0, 60, 60, &[]).slept(), None);
    let mut b = Book::default();
    b.set(1, entry(3, 23 * 60 + 30, 7 * 60, &[]));
    b.set(2, entry(4, 30, 8 * 60, &[]));
    let s = b.summary(0, 9);
    // either side of midnight: the middle is midnight, not noon
    assert_eq!((s.bed, s.up, s.slept, s.mood10, s.quality10, s.days), (Some(0), Some(450), Some(450), Some(35), None, 2));
    assert_eq!(b.summary(5, 9), Summary::default());
    assert_eq!(b.points(1, 4, 2), vec![(Some(35), Some(450)), (None, None)]);
    assert_eq!(b.points(1, 4, 4)[0], (Some(30), Some(450)));
}

#[test]
fn patterns() {
    let mut b = Book::default();
    for d in 0..12 {
        let walk = d % 2 == 0;
        b.set(d, entry(if walk { 5 } else { 3 }, 0, if walk { 480 } else { 360 }, if walk { &["Walk", "Work"] } else { &["Work"] }));
    }
    let p = b.patterns(0, 11);
    // work is there every day: nothing to compare it with
    assert_eq!(p.len(), 2);
    assert_eq!(p[0], Pattern { tag: Some("Walk".into()), with10: 50, with_days: 6, without10: 30, without_days: 6 });
    assert_eq!(p[1].tag, None);
    // too few days say nothing
    assert!(b.patterns(0, 8).is_empty());
}

#[test]
fn tags() {
    assert_eq!(parse_tags(None).len(), 8);
    assert_eq!(parse_tags(Some("Walk\n\nWalk\na;b\n")), ["Walk", "a b"]);
    assert!(parse_tags(Some("")).is_empty());
    let mut b = Book::default();
    b.set(1, entry(3, 0, 1, &["Run", "Walk"]));
    b.set(2, entry(3, 0, 1, &["Run"]));
    b.rename_tag("Run", "Walk");
    assert_eq!((b.get(1).tags, b.get(2).tags), (vec!["Walk".into()], vec!["Walk".into()]));
    let mut e = b.get(1);
    e.toggle("Walk");
    assert!(e.tags.is_empty());
}
