use super::*;
use alloc::vec;

const SYNC1: &[u8] = include_bytes!("../../../tests/data/matrix/sync1.json");
const SYNC2: &[u8] = include_bytes!("../../../tests/data/matrix/sync2.json");
const OLDER: &[u8] = include_bytes!("../../../tests/data/matrix/older.json");

#[test]
fn ids_and_addresses() {
    assert_eq!(split_id("@sam:matrix.test"), Some(("sam", "matrix.test")));
    assert_eq!(split_id("sam"), None);
    assert_eq!(well_known_url("matrix.test"), "https://matrix.test/.well-known/matrix/client");
    let wk = include_bytes!("../../../tests/data/matrix/well-known.json");
    assert_eq!(base_from_well_known(wk).as_deref(), Some("https://matrix.test"));
    assert_eq!(encode("!garden:matrix.test"), "%21garden%3Amatrix.test");
    assert_eq!(send_path("!a:b", "t1"), "/_matrix/client/v3/rooms/%21a%3Ab/send/m.room.message/t1");
    assert!(sync_path(None, SYNC_WAIT).ends_with("&timeout=0"));
    assert!(sync_path(Some("s1"), SYNC_WAIT).ends_with("&since=s1&timeout=25000"));
}

#[test]
fn signing_in() {
    let b = login_body("sam", "p\"w", "Almanac");
    assert!(b.contains("\"user\": \"sam\"") && b.contains("\"password\": \"p\\\"w\""));
    let l = parse_login(include_bytes!("../../../tests/data/matrix/login.json")).unwrap();
    assert_eq!(l, ("syt_test_token_42".into(), "@sam:matrix.test".into(), "ALMANAC1".into()));
    let (code, words) = parse_error(b"{\"errcode\": \"M_FORBIDDEN\", \"error\": \"Invalid password\"}");
    assert_eq!((code.as_str(), words.as_str()), ("M_FORBIDDEN", "Invalid password"));
}

#[test]
fn first_sync() {
    let mut s = State::new("@sam:matrix.test");
    let n = s.apply_sync(SYNC1).unwrap();
    assert_eq!(s.next_batch, "s1");
    assert_eq!(n.invites, 1);
    assert_eq!(n.mentions, 0); // the first sync's lines are not news
    let g = s.room("!garden:matrix.test").unwrap();
    assert_eq!(g.title(), "Allotment");
    assert_eq!(g.topic, "Plot 14: who waters what");
    assert_eq!(g.lines.len(), 4); // the reaction is not a line
    assert!(g.lines[1].mention);
    assert_eq!(g.lines[2].what, What::Did);
    assert_eq!(g.lines[3].what, What::Shared("beans.jpg".into()));
    assert_eq!((g.unread, g.highlights), (3, 1));
    assert_eq!(g.older, "p-garden-1");
    let e = s.room("!secret:matrix.test").unwrap();
    assert!(e.encrypted);
    assert_eq!(e.title(), "Robin");
    assert_eq!(e.lines[0].what, What::Sealed);
    let i = s.room("!choir:matrix.test").unwrap();
    assert!(i.invited);
    assert_eq!((i.title().as_str(), i.inviter.as_str()), ("Village choir", "@lee:matrix.test"));
    // invitations first, then mentions
    let order: Vec<&str> = s.order().iter().map(|&k| s.rooms[k].id.as_str()).collect();
    assert_eq!(order, vec!["!choir:matrix.test", "!garden:matrix.test", "!secret:matrix.test"]);
}

#[test]
fn later_syncs() {
    let mut s = State::new("@sam:matrix.test");
    s.apply_sync(SYNC1).unwrap();
    let n = s.apply_sync(SYNC2).unwrap();
    assert_eq!(n.changed, vec!["!garden:matrix.test".to_string()]);
    assert_eq!(n.mentions, 1);
    assert!(!n.idle);
    assert_eq!(s.room("!garden:matrix.test").unwrap().lines.len(), 5);
    // the same answer again (a server that does not wait): nothing new, idle
    let n = s.apply_sync(SYNC2).unwrap();
    assert!(n.idle && n.changed.is_empty() && n.mentions == 0);
    assert_eq!(s.room("!garden:matrix.test").unwrap().lines.len(), 5);
    assert!(s.apply_sync(b"{}").is_none());
}

#[test]
fn older_lines() {
    let mut s = State::new("@sam:matrix.test");
    s.apply_sync(SYNC1).unwrap();
    assert_eq!(s.apply_older("!garden:matrix.test", OLDER), 2);
    let g = s.room("!garden:matrix.test").unwrap();
    assert_eq!(g.lines[0].text, "Ash joined");
    assert_eq!(g.lines[1].text, "Seeds ordered.");
    assert_eq!(g.older, "p-garden-0");
}

#[test]
fn shown_as_markdown() {
    let mut s = State::new("@sam:matrix.test");
    s.apply_sync(SYNC1).unwrap();
    let g = s.room("!garden:matrix.test").unwrap();
    let md = render(g, false, |_| 0);
    let lines: Vec<&str> = md.split("\\\n").collect();
    assert_eq!(lines[0], "**Robin:** The beans are up!");
    assert_eq!(lines[1], "**Ash: Sam, can you water on Tuesday? Rota: [https://plots.example/rota](https://plots.example/rota)**");
    assert_eq!(lines[2], "{i|* Robin waves}");
    assert_eq!(lines[3], "**Ash:** {i|shared beans.jpg}");
    let e = render(s.room("!secret:matrix.test").unwrap(), true, |_| 600);
    assert!(e.starts_with("{s|Messages in this room are encrypted"));
    assert!(e.contains("{s|10:00} **Robin:** {s|(encrypted)}"));
}

#[test]
fn own_lines() {
    let mut s = State::new("@sam:matrix.test");
    s.apply_sync(SYNC1).unwrap();
    s.add_own("!garden:matrix.test", "$sent1", "/me waters the beans", 1798186100000);
    let g = s.room("!garden:matrix.test").unwrap();
    assert_eq!(g.lines.last().unwrap().what, What::Did);
    assert_eq!(g.who("@sam:matrix.test"), "Sam");
    assert_eq!(parse_whoami(b"{\"user_id\": \"@sam:matrix.test\", \"device_id\": \"D\"}"), Some(("@sam:matrix.test".into(), "D".into())));
    assert_eq!(join_alias_path("#choir:matrix.test"), "/_matrix/client/v3/join/%23choir%3Amatrix.test");
}

#[test]
fn sending() {
    assert_eq!(message_body("hi \"all\""), "{\"msgtype\": \"m.text\", \"body\": \"hi \\\"all\\\"\"}");
    assert_eq!(message_body("/me waves"), "{\"msgtype\": \"m.emote\", \"body\": \"waves\"}");
}

#[test]
fn accounts_file() {
    let t = "# x\naccount\t@sam:matrix.test\thttps://matrix.test\tALMANAC1\tsealed1:00\nfuture\tthing\n";
    let (v, other) = account::parse(t);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].server, "https://matrix.test");
    assert_eq!(v[0].token, "sealed1:00");
    let back = account::text(&v, &other);
    assert!(back.ends_with("account\t@sam:matrix.test\thttps://matrix.test\tALMANAC1\tsealed1:00\nfuture\tthing\n"));
}
