use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::library::*;
use crate::podcast::*;
use crate::*;

fn song(name: &str, title: &str, artist: &str, album: &str, track: u32) -> Song {
    Song { name: name.into(), size: 10, title: title.into(), artist: artist.into(), album: album.into(), track, length_ms: 1000 }
}

#[test]
fn times() {
    assert_eq!(mmss(0), "0:00");
    assert_eq!(mmss(187_400), "3:07");
    assert_eq!(mmss(3_723_000), "1:02:03");
}

#[test]
fn cache_round_trip() {
    let songs = vec![song("A/1.mp3", "One\tTab", "Ann", "Alpha", 1), song("b.opus", "", "", "", 0)];
    let t = cache_text(&songs);
    let back = parse_cache(&t);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].title, "One Tab");
    assert_eq!(back[1].name, "b.opus");
    assert_eq!(back[1].shown_title(), "b");
    assert!(cached(&back, "b.opus", 10).is_some());
    assert!(cached(&back, "b.opus", 11).is_none());
    assert!(parse_cache("bad line\n\tx\t1\t\t\t\t0\n").is_empty());
}

#[test]
fn groups() {
    let songs = vec![
        song("z.mp3", "Zeta", "Bea", "The Moon", 2),
        song("y.mp3", "alpha", "Ann", "Sun", 0),
        song("x.mp3", "Mid", "Bea", "The Moon", 1),
        song("w.mp3", "", "", "", 0),
    ];
    let t: Vec<&str> = by_title(&songs).iter().map(|&i| songs[i].shown_title()).collect();
    assert_eq!(t, ["alpha", "Mid", "w", "Zeta"]);
    let a = albums(&songs);
    let names: Vec<&str> = a.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["The Moon", "Sun", NO_ALBUM]); // "The" left out when sorting
    assert_eq!(a[0].songs, vec![2, 0]); // by track
    assert_eq!(a[0].detail, "Bea");
    let r = artists(&songs);
    let names: Vec<&str> = r.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bea", NO_ARTIST]);
    assert_eq!(r[1].songs, vec![2, 0]);
    assert_eq!(r[1].detail, "1 album");
}

#[test]
fn shuffled() {
    let mut v: Vec<usize> = (0..20).collect();
    shuffle(&mut v, 42, Some(7));
    assert_eq!(v[0], 7);
    let mut s = v.clone();
    s.sort();
    assert_eq!(s, (0..20).collect::<Vec<_>>());
    assert_ne!(v, (0..20).collect::<Vec<_>>());
}

#[test]
fn shows_and_episodes() {
    let shows = parse_shows("1\thttps://a.test/f.xml\tA Show\nbad\n3\thttps://b.test/\tB\n");
    assert_eq!(shows.len(), 2);
    assert_eq!(free_number(&shows), 4);
    assert_eq!(parse_shows(&shows_text(&shows)), shows);
    let eps = vec![
        Episode { id: "e2".into(), date: Some(200), seconds: 60, url: "https://a.test/2.mp3".into(), bytes: 5, title: "Two".into() },
        Episode { id: "e1".into(), date: None, seconds: 0, url: "https://a.test/1.mp3".into(), bytes: 0, title: "One".into() },
    ];
    assert_eq!(parse_episodes(&episodes_text(&eps)), eps);
    let fresh = vec![
        Episode { id: "e3".into(), date: Some(300), url: "u3".into(), ..Default::default() },
        Episode { id: "e2".into(), date: Some(200), url: "u2".into(), ..Default::default() },
    ];
    let (m, new) = merge(&eps, fresh, |e| e.id == "e1");
    assert_eq!(new, 1);
    let ids: Vec<&str> = m.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["e3", "e2", "e1"]);
}

#[test]
fn names() {
    assert_eq!(extension("https://a.test/ep.MP3?x=1", ""), Some("mp3"));
    assert_eq!(extension("https://a.test/ep.ogg", ""), Some("opus"));
    assert_eq!(extension("https://a.test/ep.m4a", "audio/mpeg"), None);
    assert_eq!(extension("https://a.test/download", "audio/mpeg"), Some("mp3"));
    assert_eq!(extension("https://a.test/download", "video/mp4"), None);
    assert_eq!(name_part("  ..A/B: c?  "), "A-B- c-");
    assert_eq!(name_part("..."), "Untitled");
    let long: String = core::iter::repeat('é').take(50).collect();
    assert_eq!(name_part(&long).len(), 60);
    let ep = Episode { id: "x".into(), title: "Ep 1".into(), ..Default::default() };
    assert_eq!(file_name("My/Show", &ep, "mp3", false), "My-Show/Ep 1.mp3");
    assert!(file_name("S", &ep, "mp3", true).starts_with("S/Ep 1 "));
}
