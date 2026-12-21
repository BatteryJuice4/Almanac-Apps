extern crate std;

use super::*;
use alloc::vec;

const FILE: &str = "id,name,quantity,low,place,category,value,bought,warranty,serial,note
3f2a91c0,Paper towels,2,2,Pantry,Household,1.99,,,,
77b0e412,Drill,1,,Garage,Tools,89.00,2025-04-12,2027-04-12,DX-55012,Blue case
aa000001,Coffee beans,0,1,pantry,Food,12.50,,,,\"Dark, whole\"
";

#[test]
fn money() {
    assert_eq!(parse_money("12"), Some(1200));
    assert_eq!(parse_money("12.5"), Some(1250));
    assert_eq!(parse_money("$1,234.50"), Some(123450));
    assert_eq!(parse_money("3,2"), Some(320));
    assert_eq!(parse_money("3,20"), Some(320));
    assert_eq!(parse_money("1,234"), Some(123400));
    for bad in ["", "-3", "1.234", "abc", "1.2.3"] {
        assert_eq!(parse_money(bad), None, "{}", bad);
    }
    assert_eq!(super::money(123450), "1,234.50");
    assert_eq!(plain_money(5), "0.05");
    assert_eq!(parse_quantity(" 7 "), Some(7));
    assert_eq!(parse_quantity("-1"), None);
}

#[test]
fn file() {
    let inv = Inventory::parse(FILE);
    assert_eq!(inv.items.len(), 3);
    let towels = &inv.items[0];
    assert!(towels.is_low());
    assert_eq!(towels.worth(), 398);
    let drill = &inv.items[1];
    assert_eq!(drill.warranty_left(day_of(2027, 4, 2)), Some(10));
    assert_eq!(inv.items[2].note, "Dark, whole");
    assert_eq!(Inventory::parse(&inv.to_text()), inv);
    assert_eq!(inv.to_text(), FILE);
    assert_eq!(inv.places(), vec!["Garage", "Pantry"]);
    assert_eq!(inv.categories(), vec!["Food", "Household", "Tools"]);
}

#[test]
fn other_columns() {
    // moved columns, one of another name, no IDs, a blank line, a row with no name
    let text = "Name,Place,Colour,Quantity\nLamp,Hall,Red,2\n\n,Hall,,1\nRug,Hall,,\n";
    let inv = Inventory::parse(text);
    assert_eq!(inv.extra_columns, vec!["colour"]);
    assert_eq!(inv.items.len(), 2);
    assert_eq!((inv.items[0].quantity, inv.items[0].extra.clone()), (2, vec!["Red".to_string()]));
    assert_eq!(inv.items[1].quantity, 1); // blank: one
    assert!(inv.items.iter().all(|i| i.id.len() == 8));
    assert_ne!(inv.items[0].id, inv.items[1].id);
    let again = Inventory::parse(&inv.to_text());
    assert_eq!(again, inv);
    assert!(inv.to_text().starts_with("id,name,quantity,low,place,category,value,bought,warranty,serial,note,colour\n"));
    // no header: our columns in order
    let bare = Inventory::parse("x1,Kettle,1,,Kitchen\n");
    assert_eq!((bare.items[0].name.as_str(), bare.items[0].place.as_str()), ("Kettle", "Kitchen"));
    // the same ID twice
    let twice = Inventory::parse("id,name\naaaaaaaa,A\naaaaaaaa,B\n");
    assert_ne!(twice.items[0].id, twice.items[1].id);
}

#[test]
fn views() {
    let inv = Inventory::parse(FILE);
    let today = day_of(2027, 4, 2);
    let names = |v: Vec<usize>| v.iter().map(|&k| inv.items[k].name.clone()).collect::<Vec<_>>();
    assert_eq!(names(inv.shown(&View::All, "", today)).len(), 3);
    assert_eq!(names(inv.shown(&View::Low, "", today)), vec!["Paper towels", "Coffee beans"]);
    assert_eq!(names(inv.shown(&View::Place("PANTRY".into()), "", today)), vec!["Paper towels", "Coffee beans"]);
    assert_eq!(names(inv.shown(&View::Warranty, "", today)), vec!["Drill"]);
    assert!(inv.shown(&View::Warranty, "", day_of(2027, 6, 1)).is_empty());
    assert_eq!(names(inv.shown(&View::All, "blue dx", today)), vec!["Drill"]);
    assert_eq!(names(inv.shown(&View::All, "DARK", today)), vec!["Coffee beans"]);
    let (all, by) = inv.totals();
    assert_eq!((all.items, all.pieces, all.worth), (3, 3, 398 + 8900));
    assert_eq!(by[1].0, "Pantry");
    assert_eq!((by[1].1.items, by[1].1.worth), (2, 398));
    assert_eq!(inv.shopping(), vec!["Paper towels (2 left)", "Coffee beans (none left)"]);
    assert_eq!(warranty_words(-3), "ended 3 days ago");
    assert_eq!(fold("Café ÉTÉ"), "cafe ete");
}

#[test]
fn barcodes() {
    // a file from before the column reads the same, and is written the same until an item
    // has a barcode
    let old = Inventory::parse(FILE);
    assert!(old.items.iter().all(|i| i.barcode.is_empty()));
    assert!(old.to_text().starts_with("id,name,quantity,low,place,category,value,bought,warranty,serial,note\n"));
    let mut inv = old.clone();
    inv.items[0].barcode = barcode_key("0 12345 67890 5"); // a UPC-A, spaced
    inv.items[1].barcode = barcode_key("96385074");
    assert_eq!(inv.items[0].barcode, "0012345678905");
    assert!(inv.to_text().starts_with("id,name,quantity,low,place,category,value,bought,warranty,serial,note,barcode\n"));
    let mut again = Inventory::parse(&inv.to_text());
    assert!(again.barcode_column);
    again.barcode_column = false;
    assert_eq!(again, inv);
    // the scanner gives the UPC-A as EAN-13; typed as 12 digits it is the same
    assert_eq!(inv.with_barcode("0012345678905"), vec![0]);
    assert_eq!(inv.with_barcode("012345678905"), vec![0]);
    assert_eq!(inv.with_barcode("96385074"), vec![1]);
    assert!(inv.with_barcode("4006381333931").is_empty());
    assert!(inv.with_barcode("").is_empty());
    // a spreadsheet that turned it into a number with a decimal point still finds it
    let sheet = Inventory::parse("name,barcode\nTea,4006381333931.0\n");
    assert_eq!(sheet.items[0].barcode, "4006381333931");
    // the column stays once there, with no barcodes left
    let mut kept = Inventory::parse("name,barcode\nTea,\n");
    assert!(kept.to_text().starts_with("name") == false && kept.to_text().contains(",barcode\n"));
    kept.items.clear();
    assert!(kept.to_text().ends_with(",note,barcode\n"));
    // found by a search too
    assert_eq!(inv.shown(&View::All, "96385074", 0), vec![1]);
}
