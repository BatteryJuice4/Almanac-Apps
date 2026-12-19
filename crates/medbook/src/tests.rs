use super::*;
use alloc::vec;

fn med(name: &str, times: &[u16], days: u8) -> Medicine {
    Medicine {
        id: 0,
        name: name.to_string(),
        dose: "1 tablet".to_string(),
        times: times.to_vec(),
        days,
        since: day_of(2026, 12, 1),
        left: None,
        per_dose: 1,
        notes: String::new(),
        stopped: false,
    }
}

fn book() -> Book {
    let mut b = Book::default();
    let mut m = med("Metformin", &[8 * 60, 20 * 60], EVERY_DAY);
    m.left = Some(20);
    m.dose = "500 mg".to_string();
    b.add(m);
    b.add(med("Vitamin D", &[8 * 60], 0x3E)); // weekdays
    b.add(med("Ibuprofen", &[], EVERY_DAY)); // as needed
    b
}

#[test]
fn doses_by_day() {
    let b = book();
    let fri = day_of(2026, 12, 18);
    let sat = fri + 1;
    let d = b.doses_on(fri);
    let names: Vec<(u16, &str)> = d.iter().map(|x| (x.minute, b.find(x.med).unwrap().name.as_str())).collect();
    assert_eq!(names, [(480, "Metformin"), (480, "Vitamin D"), (1200, "Metformin")]);
    assert_eq!(b.doses_on(sat).len(), 2); // no vitamin at the weekend
    assert!(b.doses_on(day_of(2026, 11, 30)).is_empty()); // before they were started
    assert_eq!(b.find(3).unwrap().days_text(), "As needed");
    assert_eq!(b.find(2).unwrap().days_text(), "Weekdays");
}

#[test]
fn marking_counts_what_is_left() {
    let mut b = book();
    let fri = day_of(2026, 12, 18);
    let d = b.doses_on(fri)[0];
    b.mark(&d, Some(Status::Taken), 8 * 60 + 12);
    assert_eq!(b.find(1).unwrap().left, Some(19));
    b.mark(&d, Some(Status::Taken), 8 * 60 + 13); // again: no change
    assert_eq!(b.find(1).unwrap().left, Some(19));
    b.mark(&d, Some(Status::Skipped), 9 * 60);
    assert_eq!(b.find(1).unwrap().left, Some(20));
    assert_eq!(b.status(&d).unwrap().status, Status::Skipped);
    b.mark(&d, None, 0);
    assert!(b.status(&d).is_none());
    // 20 left, two a day: ten days
    assert_eq!(b.find(1).unwrap().days_left(), Some(10));
    b.take_now(3, fri, 13 * 60);
    assert_eq!(b.extra_on(fri).len(), 1);
    let i = b.extra_on(fri)[0].0;
    b.untake(i);
    assert!(b.extra_on(fri).is_empty());
}

#[test]
fn files_round_trip() {
    let mut b = book();
    b.find_mut(2).unwrap().notes = "with food, \"after\" breakfast".to_string();
    let fri = day_of(2026, 12, 18);
    let d = b.doses_on(fri);
    b.mark(&d[0], Some(Status::Taken), 8 * 60 + 12);
    b.mark(&d[1], Some(Status::Skipped), 8 * 60 + 15);
    b.take_now(3, fri, 13 * 60 + 5);
    let (mt, tt) = (b.meds_text(), b.taken_text());
    assert!(mt.starts_with("1\tMetformin\t500 mg\t08:00 20:00\t127\t2026-12-01\t19\t1\t\t-\n"), "{}", mt);
    assert!(tt.contains("2026-12-18,08:00,1,Metformin,taken,08:12\n"), "{}", tt);
    assert!(tt.contains("2026-12-18,,3,Ibuprofen,taken,13:05\n"), "{}", tt);
    let back = Book::parse(&mt, &tt);
    assert_eq!(back, b);
    // a name with a comma survives the CSV
    let mut c = b.clone();
    c.find_mut(3).unwrap().name = "Ibuprofen, 200 mg".to_string();
    assert_eq!(Book::parse(&c.meds_text(), &c.taken_text()).log, c.log);
    // nonsense is skipped
    let n = Book::parse("x\ty\n1\tA\t\t25:00 08:00\t200\tsoon\tmany\t0\t\t-\n", "date,scheduled\n2026-12-18,08:00,1,A,maybe,08:00\nbad\n");
    assert_eq!(n.meds.len(), 1);
    assert_eq!(n.meds[0].times, [480]);
    assert_eq!(n.meds[0].days, 200 & EVERY_DAY);
    assert_eq!((n.meds[0].left, n.meds[0].per_dose), (None, 1));
    assert!(n.log.is_empty());
}

#[test]
fn reminders() {
    let mut b = book();
    let fri = day_of(2026, 12, 18);
    // at 9:00 on Friday: 20:00 Friday, 8:00 Saturday (Metformin only), 20:00 Saturday, ...
    let n = b.next_times(fri, 9 * 60, 4);
    assert_eq!(n, vec![(fri, 1200, vec![1]), (fri + 1, 480, vec![1]), (fri + 1, 1200, vec![1]), (fri + 2, 480, vec![1])]);
    // at 7:00 the 8:00 doses go together; one marked early drops out
    let n = b.next_times(fri, 7 * 60, 2);
    assert_eq!(n[0], (fri, 480, vec![1, 2]));
    let first = b.doses_on(fri)[0];
    b.mark(&first, Some(Status::Taken), 7 * 60 + 30);
    assert_eq!(b.next_times(fri, 7 * 60, 1)[0], (fri, 480, vec![2]));
    assert_eq!(b.reminder_text(&[1, 2]), "Metformin, Vitamin D");
    let mut long = Book::default();
    long.add(med("Something with a very long name indeed", &[60], EVERY_DAY));
    long.add(med("Another", &[60], EVERY_DAY));
    let t = long.reminder_text(&[1, 2]);
    assert!(t.len() <= REMINDER_TEXT && t.ends_with("..."), "{}", t);
    // nothing due: nothing to ring
    assert!(Book::default().next_times(fri, 0, 4).is_empty());
}

#[test]
fn adherence_and_running_low() {
    let mut b = book();
    let fri = day_of(2026, 12, 18);
    for dose in b.doses_on(fri - 1) {
        b.mark(&dose, Some(Status::Taken), dose.minute);
    }
    let first = b.doses_on(fri)[0];
    b.mark(&first, Some(Status::Skipped), 8 * 60);
    // Thursday all taken (3), Friday by noon: 2 due, one skipped
    assert_eq!(b.adherence(None, fri - 1, fri, 12 * 60), (3, 1, 5));
    assert_eq!(b.adherence(Some(1), fri - 1, fri, 12 * 60), (2, 1, 3));
    // at 7:00 the 8:00 doses haven't come, but the one marked counts
    assert_eq!(b.adherence(Some(1), fri, fri, 7 * 60), (0, 1, 1));
    assert_eq!(b.adherence(Some(2), fri, fri, 7 * 60), (0, 0, 0));
    // 18 left at two a day: 9 days, not low yet; at 14 left, 7 days
    assert!(b.running_low().is_empty());
    b.find_mut(1).unwrap().left = Some(14);
    let low = b.running_low();
    assert_eq!((low[0].0.id, low[0].1), (1, 7));
}
