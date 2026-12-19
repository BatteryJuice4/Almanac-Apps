extern crate std;

use super::*;
use alloc::vec;

fn ex(day: &str, cat: &str, amt: &str) -> Expense {
    Expense::parse(&format!(",{},{},{},Card,,", day, cat, amt)).unwrap()
}

#[test]
fn expenses() {
    let e = Expense::parse("3F9A0C21D4E8B765,2026-11-19,Meals,12.50,Card,\"Corner, Cafe\",Lunch").unwrap();
    assert_eq!(e.id, "3f9a0c21d4e8b765");
    assert_eq!(e.day, day_of(2026, 11, 19));
    assert_eq!((e.category.as_str(), e.cents, e.vendor.as_str()), ("Meals", 1250, "Corner, Cafe"));
    assert_eq!(e.to_line(), "3f9a0c21d4e8b765,2026-11-19,Meals,12.50,Card,\"Corner, Cafe\",Lunch");
    let refund = Expense::parse(",2026-12-01,,-5,,,").unwrap();
    assert_eq!((refund.cents, refund.category.as_str()), (-500, "Other"));
    assert_eq!(refund.to_line(), ",2026-12-01,Other,-5.00,,,");
    assert!(Expense::parse("x,2026-13-01,Meals,1").is_none());
    assert!(Expense::parse("x,2026-12-01,Meals,abc").is_none());
}

#[test]
fn amounts() {
    for (s, c) in [("12", 1200), ("12.5", 1250), ("-3,20", -320), ("$1,234.50", 123450), ("0.07", 7), ("1,234", 123400)] {
        assert_eq!(parse_amount(s), Some(c), "{}", s);
    }
    for s in ["", "1.234", "ab", "99999999999"] {
        assert_eq!(parse_amount(s), None, "{}", s);
    }
    assert_eq!(amount(123456789), "1,234,567.89");
    assert_eq!(amount(-320), "-3.20");
    assert_eq!(amount(5), "0.05");
    assert_eq!(round_amount(40000), "400");
    assert_eq!(round_amount(123450), "1,235");
}

#[test]
fn periods() {
    let d = day_of(2026, 12, 18);
    let p = period_of(1, d);
    assert_eq!((p.from, p.to, p.days()), (day_of(2026, 12, 1), day_of(2026, 12, 31), 31));
    assert_eq!(p.label(), "December 2026");
    let q = period_of(15, d);
    assert_eq!((q.from, q.to), (day_of(2026, 12, 15), day_of(2027, 1, 14)));
    assert_eq!(q.label(), "Dec 15 – Jan 14");
    let r = period_of(15, day_of(2027, 1, 3));
    assert_eq!(r, q);
    assert_eq!(period_of(15, day_of(2026, 1, 10)).from, day_of(2025, 12, 15));
    assert_eq!(p.shift(1, 1).label(), "January 2027");
    assert_eq!(p.shift(1, -12).label(), "December 2025");
    assert_eq!(period_of(1, day_of(2028, 2, 10)).days(), 29);
    assert_eq!(elapsed(p, day_of(2026, 12, 15)), 15 * 1000 / 31);
    assert_eq!(elapsed(p, day_of(2027, 1, 2)), 1000);
    assert_eq!(elapsed(p, day_of(2026, 11, 2)), 0);
    assert_eq!(per_day(1700, p, day_of(2026, 12, 15)), Some(100));
    assert_eq!(per_day(-5, p, day_of(2026, 12, 15)), None);
}

#[test]
fn budget_file() {
    let text = "# x\nstart\t15\nlimit\tGroceries\t400.00\nlimit\tMeals\t150\nfuture\tthing\n";
    let mut b = Budget::parse(text);
    assert_eq!(b.start, 15);
    assert_eq!(b.limit("groceries"), Some(40000));
    assert_eq!(b.total_limit(), 55000);
    b.set_limit("Fun", Some(5000));
    b.set_limit("Meals", None);
    b.set_limit("Groceries", Some(42500));
    assert_eq!(
        b.to_text(),
        "# Budget (Almanac): a month's limit for each category of Expenses.\nstart\t15\nlimit\tGroceries\t425.00\nlimit\tFun\t50.00\nfuture\tthing\n"
    );
    assert_eq!(Budget::parse(&b.to_text()), b);
    assert_eq!(Budget::parse("").start, 1);
}

#[test]
fn month_summary() {
    let mut b = Budget::parse("limit\tGroceries\t400\nlimit\tMeals\t150\nlimit\tFuel\t80\n");
    b.start = 1;
    let list = vec![
        ex("2026-12-02", "Groceries", "42.10"),
        ex("2026-12-09", "groceries", "60"),
        ex("2026-12-05", "Meals", "160"),
        ex("2026-12-06", "Fun", "20"),
        ex("2026-12-07", "Gifts", "35"),
        ex("2026-12-08", "Fun", "-5"),
        ex("2026-11-30", "Meals", "99"),
    ];
    let p = b.period_of(day_of(2026, 12, 18));
    let lines = summary(&b, &list, p);
    let got: Vec<(&str, i64, Option<i64>, usize)> = lines.iter().map(|l| (l.category.as_str(), l.spent, l.limit, l.count)).collect();
    assert_eq!(
        got,
        vec![
            ("Groceries", 10210, Some(40000), 2),
            ("Meals", 16000, Some(15000), 1),
            ("Fuel", 0, Some(8000), 0),
            ("Gifts", 3500, None, 1),
            ("Fun", 1500, None, 2),
        ]
    );
    assert_eq!(lines[1].left(), Some(-1000));
    assert_eq!(total(&lines), Total { spent: 31210, budgeted_spent: 26210, limit: 63000 });
    assert_eq!(history(&list, 1, p, 3, Some("Meals")), vec![0, 9900, 16000]);
    assert_eq!(history(&list, 1, p, 2, None), vec![9900, 31210]);
}

#[test]
fn suggestions() {
    let list = vec![
        ex("2026-09-03", "Groceries", "300"),
        ex("2026-10-03", "Groceries", "330"),
        ex("2026-11-03", "Groceries", "345"),
        ex("2026-11-04", "Meals", "61"),
        ex("2026-08-04", "Fun", "500"),
        ex("2026-12-04", "Fuel", "50"),
    ];
    let p = period_of(1, day_of(2026, 12, 18));
    // (300 + 330 + 345) / 3 = 325 -> 330; 61 / 3 = 20.33 -> 30; August and December don't count
    assert_eq!(suggest(&list, 1, p), vec![("Meals".to_string(), 3000), ("Groceries".to_string(), 33000)]);
    let b = Budget::parse("limit\tPets\t20\n");
    let cats = categories(&b, &list);
    assert_eq!(cats.len(), 13);
    assert_eq!(cats[12], "Pets");
}
