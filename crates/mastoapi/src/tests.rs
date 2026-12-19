use super::*;
use alloc::vec;

fn when() -> show::When<'static> {
    show::When { now: webtext::date::iso8601("2026-12-19T12:00:00Z").unwrap(), date: &|_| "a date".to_string() }
}

#[test]
fn json_in_place() {
    let j = J::new(br#" {"a": [1, {"b":"x\"}]"}, "two"], "n": 42, "t": true, "z": null, "u": "\u00e9\ud83d\ude00\n\/", "e": {}} "#);
    assert_eq!(j.get("a").items().count(), 3);
    assert_eq!(j.get("a").items().nth(1).unwrap().get("b").text(), "x\"}]");
    assert_eq!(j.get("n").number(), 42);
    assert_eq!(j.get("n").id(), "42");
    assert!(j.get("t").truth() && j.get("z").is_null() && j.get("none").is_null());
    assert_eq!(j.get("u").text(), "é\u{1F600}\n/");
    assert_eq!(j.get("e").items().count(), 0);
}

#[test]
fn damaged_json_never_panics() {
    let whole = include_bytes!("../../../tests/data/mastodon/home.json");
    for n in (0..whole.len()).step_by(7) {
        let _ = posts(&whole[..n]);
        let mut b = whole.to_vec();
        b[n] = b"\"\\{}[],:u"[n % 9];
        let _ = posts(&b);
        let _ = notices(&b);
        let _ = talks(&b);
    }
    for s in ["{", "[", "\"", "\"\\", "{\"a", "{\"a\"", "{\"a\":", "\"\\u12", "\"\\ud83d\\u", "{]", "[}", ""] {
        let j = J::new(s.as_bytes());
        let _ = (j.text(), j.get("a").text(), j.items().count());
    }
    let deep = vec![b'['; 5000];
    assert!(J::new(&deep).is_null());
}

fn markup(html: &str) -> String {
    content::to_markup(&content::read(html, &[], false), 10_000).0
}

#[test]
fn content_as_markup() {
    assert_eq!(markup("<p>One<br>two &amp; *three*</p><p># four</p>"), "One\\\ntwo & \\*three\\*\\\n\\# four");
    assert_eq!(markup("<p>1. not a list</p><ul><li>a</li><li>b</li></ul><ol><li>c</li></ol>"), "1\\. not a list\\\n• a\\\n• b\\\n1\\. c");
    assert_eq!(markup("<p><strong>big</strong> and <em>thin</em></p>"), "**big** and {i|thin}");
    assert_eq!(
        markup(r#"<p>See <a href="https://example.org/a_(b)"><span class="invisible">https://</span><span class="ellipsis">example.org/a</span><span class="invisible">_(b)</span></a></p>"#),
        "See [example.org/a...](https://example.org/a_%28b%29)"
    );
    assert_eq!(markup("Wow \u{1F600}\u{1F389}! \u{2764}\u{FE0F} ok"), "Wow \\[emoji\\]! \\[emoji\\] ok");
    assert_eq!(markup("<p>unclosed <a href='x'>link"), "unclosed");
    assert_eq!(markup("a &lt; b"), "a < b");
}

#[test]
fn dressed_up_names() {
    assert_eq!(content::plain("\u{1D409}\u{1D41E}\u{1D42C}\u{1D42C} \u{1D4D9} \u{1D7D0}"), "Jess J 2");
    let p = Person::read(J::new(r#"{"id":"1","acct":"x@y.example","display_name":"\u16A0\u16A1"}"#.as_bytes()));
    assert_eq!(p.name, "x@y.example"); // letters no font here has
}

#[test]
fn people_and_tags() {
    let named = [("https://other.example/@bob".to_string(), "bob@other.example".to_string())];
    let p = content::read(
        r##"<p><span class="h-card"><a href="https://other.example/@bob" class="u-url mention">@<span>bob</span></a></span> <a href="https://s/tags/Birds" class="mention hashtag" rel="tag">#<span>Birds</span></a></p>"##,
        &named,
        false,
    );
    assert_eq!(content::to_markup(&p, 99).0, "[@bob](user:bob@other.example) [#Birds](tag:Birds)");
}

#[test]
fn long_text_is_cut_at_a_word() {
    let p = content::read("<p>one two three four</p><p>five</p>", &[], false);
    assert_eq!(content::to_markup(&p, 10), ("one two".to_string(), true));
    assert_eq!(content::to_markup(&p, 500).1, false);
}

#[test]
fn lengths() {
    assert_eq!(length("hello"), 5);
    assert_eq!(length("see https://example.org/a/very/long/address/indeed ok"), 4 + 23 + 3);
    assert_eq!(length("@bob@other.example hi"), 4 + 3);
    assert_eq!(length("mail a@b.c é"), 12);
    assert_eq!(length("@"), 1);
}

#[test]
fn servers_as_typed() {
    let f = |s| account::server_from(s);
    assert_eq!(f(" https://Social.Example/@ray ").as_deref(), Some("social.example"));
    assert_eq!(f("@ray@social.example").as_deref(), Some("social.example"));
    assert_eq!(f("localhost"), None);
    assert_eq!(f("a b.c"), None);
    assert_eq!(f("social.example:8443").as_deref(), Some("social.example:8443"));
    assert_eq!(f("social.example:x"), None);
}

#[test]
fn accounts_kept() {
    let a = account::Account { server: "social.example".into(), user: "ray".into(), token: "T0k".into(), max: 1000, ..Default::default() };
    let b = account::Account { server: "b.example".into(), client: "c".into(), secret: "s".into(), max: 500, ..Default::default() };
    assert_eq!(account::parse(&account::text(&[a.clone(), b.clone()])), [a, b.clone()]);
    assert_eq!(b.sign_in_page(), "https://b.example/oauth/authorize?response_type=code&client_id=c&redirect_uri=urn%3Aietf%3Awg%3Aoauth%3A2.0%3Aoob&scope=read+write");
}

#[test]
fn home_page() {
    let list = posts(include_bytes!("../../../tests/data/mastodon/home.json"));
    assert!(list.len() >= 5);
    let boost = list.iter().find(|p| p.boosted_by.is_some()).unwrap();
    assert_ne!(boost.id, boost.place);
    let (s, older) = show::timeline(String::new(), &list, true, false, &when());
    assert_eq!(older.as_deref(), Some(list.last().unwrap().place.as_str()));
    assert!(s.contains("boosted}") && s.ends_with("**[Older](older)**"));
    assert!(!s.contains("secret ending"), "what a warning covers stays covered");
    // too much for a page: it stops, and Older goes on from there
    let many: Vec<Post> = list.iter().cycle().take(400).cloned().collect();
    let (s, older) = show::timeline(String::new(), &many, false, true, &when());
    assert!(s.len() < 32_000 && older.is_some());
}

#[test]
fn threads() {
    let body = include_bytes!("../../../tests/data/mastodon/context.json");
    let r = replies(body, "1101", 50);
    let depths: Vec<u32> = r.iter().map(|x| x.0).collect();
    assert_eq!(depths, [1, 2, 1]);
    assert!(parent(br#"{"ancestors":[],"descendants":[]}"#).is_none());
}

#[test]
fn refusals_and_forms() {
    assert_eq!(refusal(br#"{"error":"Validation failed: Text can't be blank"}"#).as_deref(), Some("Validation failed: Text can't be blank"));
    assert_eq!(refusal(b"<html>"), None);
    assert_eq!(form(&[("status", "a b&c=é"), ("visibility", "direct")]), "status=a%20b%26c%3D%C3%A9&visibility=direct");
    assert!(show::is_newer("100", "99") && !show::is_newer("99", "100") && show::is_newer("1", ""));
}
