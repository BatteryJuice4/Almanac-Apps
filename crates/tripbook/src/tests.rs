use super::*;
extern crate std;

const LISBON: &str = "# Lisbon\nDates: 2027-03-12 to 2027-03-18\nCurrency: EUR\n\n## Plan\n- 2027-03-12 09:40-12:20 Flight: TP 1363 to Lisbon\n  Place: Heathrow, Terminal 2\n  Code: ABC123\n- 2027-03-12 15:00 to 2027-03-18 11:00 Stay: Casa do Rio\n  Event: ev-1\n- 2027-03-14 See: The castle\n\n## Packing\n- [x] Passport\n- [ ] Charger\n\n## Spending\n- 2027-03-12 12.50 Food: Lunch, with \"tea\"\n- 2027-03-13 40.00 Travel: Tram\n\n## Notes\nCall *Ana*.\n\n## Not a section\n- 5\n";

#[test]
fn round_trip() {
    let t = Trip::parse(LISBON, 0);
    assert_eq!(t.text(), LISBON);
    assert_eq!(t.plan.len(), 3);
    assert_eq!((t.plan[0].start, t.plan[0].end), (Some(580), Some(740)));
    assert_eq!((t.plan[1].until, t.plan[1].end), (parse_day("2027-03-18"), Some(660)));
    assert_eq!((t.packing[0].done, t.packing[1].done, t.unpacked()), (true, false, 1));
    assert!(t.notes.ends_with("## Not a section\n- 5"));
}

#[test]
fn nothing_is_lost() {
    let src = "# Oslo\nDates: 2027-02-30\nWith: Sam\n\n## Plan\n- some day: fjord\n  Place: none\n- 2027-01-02 25:00 Walk\n  Seat: 12A\n\n## Ideas\n- skis\n\n## Spending\n- lots\n\n## Notes\nmine\n";
    let t = Trip::parse(src, 100);
    assert_eq!((t.from, t.to), (100, 100));
    assert_eq!(t.plan.len(), 1);
    assert_eq!(t.plan[0].title, "25:00 Walk");
    for l in ["Dates: 2027-02-30", "With: Sam", "some day: fjord", "Place: none", "Seat: 12A", "## Ideas", "- skis", "- lots"] {
        assert!(t.notes.contains(l), "{}", l);
    }
    assert!(t.notes.starts_with("mine\n\n"));
    let again = Trip::parse(&t.text(), 0);
    assert_eq!(again, t);
    assert_eq!(Trip::parse("", 5).name, "Trip");
    assert_eq!(Trip::parse("\u{feff}# A\r\nDates: 2027-03-18 to 2027-03-12\r\n", 5).text(), "# A\nDates: 2027-03-12 to 2027-03-18\n");
}

#[test]
fn dates_and_amounts() {
    assert_eq!(parse_day("1970-01-01"), Some(0));
    assert_eq!(short_day(parse_day("2027-03-12").unwrap()), "Fri 12 Mar");
    for s in ["2027-02-29", "2027-13-01", "2027-00-10", "27-01-01", "2027-03-1é"] {
        assert_eq!(parse_day(s), None, "{}", s);
    }
    let r = |a: &str, b: &str| range_words(parse_day(a).unwrap(), parse_day(b).unwrap());
    assert_eq!(r("2027-03-12", "2027-03-18"), "12-18 Mar 2027");
    assert_eq!(r("2027-02-28", "2027-03-03"), "28 Feb-3 Mar 2027");
    assert_eq!(r("2026-12-30", "2027-01-02"), "30 Dec 2026-2 Jan 2027");
    assert_eq!(r("2027-03-12", "2027-03-12"), "12 Mar 2027");
    for (s, v) in [("12.50", 1250), ("12,5", 1250), ("1200", 120000), (".5", 50), ("-3.20", -320), ("-0.05", -5)] {
        assert_eq!(parse_amount(s), Some(v), "{}", s);
    }
    for s in ["", "-", ".", "1.234", "12a", "1.2.3", "9999999999"] {
        assert_eq!(parse_amount(s), None, "{}", s);
    }
    assert_eq!((amount(-5, true), amount(120000, true), amount(120000, false)), ("-0.05".into(), "1200".into(), "1200.00".into()));
}

#[test]
fn plan_text() {
    let mut t = Trip::parse(LISBON, 0);
    let d = t.from;
    assert_eq!(t.when_words(d - 12), "In 12 days");
    assert_eq!(t.when_words(d - 1), "Tomorrow");
    assert_eq!(t.when_words(d + 2), "Day 3 of 7");
    assert_eq!(t.when_words(d + 7), "");
    let r = t.render(d - 12);
    assert!(r.starts_with("## Fri 12 Mar, day 1\n\n- **09:40-12:20** Flight: [TP 1363 to Lisbon](e:0)\\\n  Heathrow, Terminal 2\\\n  Code: ABC123\n- **15:00** Stay: [Casa do Rio](e:1), 6 nights\n"), "{}", r);
    assert!(r.contains("## Thu 18 Mar, day 7\n\n- **11:00** Leave [Casa do Rio](e:1)\n"));
    assert!(!r.contains("Earlier"));
    let r = t.render(d + 2);
    assert!(r.starts_with("## Today: Sun 14 Mar, day 3\n\n- See: [The castle](e:2)\n"), "{}", r);
    assert!(r.contains("# Earlier\n\n## Fri 12 Mar, day 1"));
    t.plan.truncate(1);
    assert!(t.render(d + 2).starts_with("Nothing more is planned.\n\n# Earlier"));
    t.plan[0].end = Some(30);
    assert!(t.render(d).contains("**09:40-00:30** (+1) "));
    t.plan[0].title = "a [b](c) *d*".into();
    assert!(t.render(d).contains("[a \\[b\\](c) \\*d\\*](e:0)"));
    assert!(Trip::parse(LISBON, 0).plain().contains("\nFri 12 Mar\n09:40-12:20 Flight: TP 1363 to Lisbon, Heathrow, Terminal 2, ABC123\n15:00 Stay: Casa do Rio\n"));
}

#[test]
fn packing_and_money() {
    let mut t = Trip::parse(LISBON, 0);
    assert_eq!(t.add_packing("passport\n\nTent\n  Warm   hat \nTent\n"), 2);
    assert_eq!(t.packing.last().unwrap().text, "Warm hat");
    assert_eq!(t.total(), 5250);
    assert_eq!(t.by_kind()[0], ("Travel".to_string(), 4000));
    assert!(!t.whole());
    assert!(t.csv().contains("2027-03-12,12.50,EUR,Food,\"Lunch, with \"\"tea\"\"\"\r\n"));
}

#[test]
fn events() {
    let t = Trip::parse(LISBON, 0);
    let e = t.plan[0].event("Lisbon", None);
    assert!(e.contains("BEGIN:VEVENT\r\nDTSTART:20270312T094000\r\nDTEND:20270312T122000\r\nSUMMARY:Flight: TP 1363 to Lisbon\r\nLOCATION:Heathrow\\, Terminal 2\r\nDESCRIPTION:Heathrow\\, Terminal 2\\nCode: ABC123\\nTrip: Lisbon\r\nEND:VEVENT"), "{}", e);
    assert!(t.plan[1].event("Lisbon", None).contains("UID:ev-1\r\nDTSTART:20270312T150000\r\nDTEND:20270312T150000\r\n"));
    assert!(t.plan[2].event("Lisbon", None).contains("DTSTART;VALUE=DATE:20270314\r\nDTEND;VALUE=DATE:20270315\r\n"));
    let mut late = t.plan[0].clone();
    late.end = Some(30);
    assert!(late.event("L", None).contains("DTEND:20270313T003000"));
    let old = "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:X\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:ev-1\r\nSUMMARY:old na\r\n me\r\nCLASS:PRIVATE\r\nX-LONG:ab\r\n cd\r\nBEGIN:VALARM\r\nTRIGGER:-PT2H\r\nDESCRIPTION:ring\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nX-SECOND:1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let e = t.plan[1].event("Lisbon", Some(old));
    assert!(e.contains("\r\nCLASS:PRIVATE\r\nX-LONG:ab\r\n cd\r\nBEGIN:VALARM\r\nTRIGGER:-PT2H\r\nDESCRIPTION:ring\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"), "{}", e);
    assert!(!e.contains("TZID") && !e.contains("X-SECOND") && !e.contains("old na") && !e.contains("\r\n me"));
}
