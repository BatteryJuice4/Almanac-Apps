use super::*;
use alloc::vec;

const UNREAD: &[u8] = include_bytes!("../../../tests/data/later/unread.json");
const STARRED: &[u8] = include_bytes!("../../../tests/data/later/starred.json");
const ARCHIVE: &[u8] = include_bytes!("../../../tests/data/later/archive.json");

fn fresh() -> Vec<Entry> {
    let mut v = Vec::new();
    for b in [UNREAD, STARRED, ARCHIVE] {
        v.extend(parse_page(b).unwrap().0.into_iter().map(|(e, _)| e));
    }
    v
}

#[test]
fn addresses_and_sign_in() {
    assert_eq!(tidy_address("wb.example/").as_deref(), Some("https://wb.example"));
    assert_eq!(tidy_address("http://10.0.0.2:8080/wallabag").as_deref(), Some("http://10.0.0.2:8080/wallabag"));
    assert_eq!(tidy_address("http://"), None);
    assert_eq!(tidy_address("a b"), None);
    assert_eq!(
        password_body("1_abc", "s&t", "sam", "p w"),
        "grant_type=password&client_id=1_abc&client_secret=s%26t&username=sam&password=p+w"
    );
    assert!(refresh_body("c", "s", "r").starts_with("grant_type=refresh_token&"));
    let t = parse_token(include_bytes!("../../../tests/data/later/token.json")).unwrap();
    assert_eq!(t, ("acc-1".into(), "ref-1".into(), 3600));
    assert_eq!(refusal(include_bytes!("../../../tests/data/later/bad_login.json")), "Invalid username and password combination");
    assert_eq!(refusal(b"{\"error\": {\"code\": 404, \"message\": \"Not Found\"}}"), "Not Found");
}

#[test]
fn pages() {
    let (v, pages) = parse_page(UNREAD).unwrap();
    assert_eq!((v.len(), pages), (3, 1));
    let (e, html) = &v[0];
    assert_eq!((e.id, e.domain.as_str(), e.minutes, e.starred, e.archived), (41, "garden.example", 6, true, false));
    assert_eq!(e.day, "2026-12-19");
    assert!(html.as_ref().unwrap().starts_with("<p>Beans"));
    assert!(!v[1].0.starred && !v[1].0.archived); // false as well as 0
    let (a, _) = parse_page(ARCHIVE).unwrap();
    assert!(a[0].0.archived && a[0].1.is_none());
    assert!(parse_page(b"{}").is_none());
    assert_eq!(Shelf::Unread.path(2), "/api/entries.json?archive=0&sort=created&order=desc&detail=full&perPage=8&page=2");
    assert!(Shelf::Archive.path(1).contains("detail=metadata&perPage=30"));
}

#[test]
fn library_file() {
    let mut l = Library { server: "https://wb.example".into(), user: "sam".into(), secret: "sealed1:00".into(), ..Default::default() };
    l.merge(fresh());
    l.entry_mut(41).unwrap().place = 120;
    l.entry_mut(41).unwrap().kept = true;
    l.change(Change::Archive(40, true));
    l.change(Change::Add("https://x.example/a b".into()));
    l.other.push("future\tline".into());
    let back = Library::parse(&l.to_text());
    assert_eq!(back, l);
    assert_eq!(back.entries.len(), 4);
    assert_eq!(back.shelf_entries(Shelf::Unread).len(), 2);
    assert_eq!(back.shelf_entries(Shelf::Archive).len(), 2);
    assert_eq!(l.aad(), "almanac-later https://wb.example sam");
}

#[test]
fn changes_queue() {
    let mut l = Library::default();
    l.merge(fresh());
    l.change(Change::Star(40, true));
    l.change(Change::Star(40, false)); // undone: nothing to send
    assert!(l.changes.is_empty());
    l.change(Change::Archive(39, true));
    assert!(l.entry(39).unwrap().archived);
    l.change(Change::Delete(39)); // deleting forgets its other changes
    assert_eq!(l.changes, vec![Change::Delete(39)]);
    assert!(l.entry(39).is_none());
    assert_eq!(Change::Delete(39).request(), ("DELETE", "/api/entries/39.json".to_string(), String::new()));
    assert_eq!(Change::Archive(4, true).request().2, "archive=1");
    assert_eq!(Change::Add("https://a.example/?q=1".into()).request().2, "url=https%3A%2F%2Fa.example%2F%3Fq%3D1");
}

#[test]
fn sync_merge() {
    let mut l = Library::default();
    l.merge(fresh());
    for id in [41, 40, 39] {
        l.entry_mut(id).unwrap().kept = true;
    }
    l.entry_mut(40).unwrap().place = 77;
    // archived here, not yet sent: the server still lists it unread
    l.change(Change::Archive(40, true));
    // the server: 39 is gone (read elsewhere and deleted)
    let mut f = fresh();
    f.retain(|e| e.id != 39);
    let gone = l.merge(f);
    let e = l.entry(40).unwrap();
    assert!(e.archived && e.place == 77);
    // 39's text goes, and 40's (archived now)
    assert!(gone.contains(&39) && gone.contains(&40));
    assert!(l.entry(39).is_none());
    assert!(l.entry(41).unwrap().kept);
}

#[test]
fn rows() {
    let l = {
        let mut l = Library::default();
        l.merge(fresh());
        l
    };
    assert_eq!(row(l.entry(41).unwrap()), "Growing beans in a cold spring\t* 6 min");
    assert_eq!(row(l.entry(39).unwrap()), "Bread without kneading\t3 min");
    assert_eq!(byline(l.entry(41).unwrap()), "garden.example, 6 min, saved 2026-12-19");
    assert_eq!(article_file(41), "a41.html");
}
