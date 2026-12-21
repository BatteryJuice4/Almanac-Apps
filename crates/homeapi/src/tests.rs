use super::*;
use alloc::string::ToString;
use alloc::vec;

const STATES: &[u8] = include_bytes!("../../../tests/data/home/states.json");
const AREAS: &str = include_str!("../../../tests/data/home/areas.txt");

fn find<'a>(v: &'a [Entity], id: &str) -> &'a Entity {
    v.iter().find(|e| e.id == id).unwrap()
}

#[test]
fn states_read_and_sorted() {
    let v = parse_states(STATES);
    assert_eq!(v.len(), 18);
    assert_eq!(v[0].name, "Back door");
    let k = find(&v, "light.kitchen");
    assert_eq!(k.brightness, Some(153));
    assert!(k.dimmable && k.is_on());
    assert!(!find(&v, "light.hall").dimmable);
    let h = find(&v, "climate.heating");
    assert_eq!((h.current.as_str(), h.target.as_str(), h.step.as_str()), ("19.5", "21", "0.5"));
    assert_eq!(find(&v, "media_player.radio").media_title, "Morning News");
}

#[test]
fn words_for_states() {
    let v = parse_states(STATES);
    let s = |id| find(&v, id).state_text();
    assert_eq!(s("light.kitchen"), "On 60%");
    assert_eq!(s("light.living_room"), "Off");
    assert_eq!(s("switch.kettle"), "Off");
    assert_eq!(s("climate.heating"), "19.5° > 21°");
    assert_eq!(s("cover.bedroom_blinds"), "Closed");
    assert_eq!(s("lock.front_door"), "Locked");
    assert_eq!(s("media_player.radio"), "Paused");
    assert_eq!(s("scene.movie_night"), "Scene");
    assert_eq!(s("script.good_night"), "Script");
    assert_eq!(s("sensor.outside_temperature"), "3.5 °C");
    assert_eq!(s("sensor.power"), "412 W");
    assert_eq!(s("binary_sensor.back_door"), "Closed");
    assert_eq!(s("light.porch"), "Unavailable");
    assert_eq!(s("sun.sun"), "Above horizon");
    assert!(find(&v, "light.porch").gone());
}

#[test]
fn looks() {
    let v = parse_states(STATES);
    let l = |id| find(&v, id).look();
    assert_eq!(l("switch.kettle"), Look::Plug);
    assert_eq!(l("cover.bedroom_blinds"), Look::Blinds);
    assert_eq!(l("binary_sensor.back_door"), Look::Door);
    assert_eq!(l("sensor.outside_temperature"), Look::Thermometer);
    assert_eq!(l("lock.front_door"), Look::Lock);
}

#[test]
fn taps() {
    let v = parse_states(STATES);
    let t = |id| find(&v, id).tap();
    let c = t("light.living_room").unwrap();
    assert_eq!(c.path(), "/api/services/light/toggle");
    assert_eq!(c.body, "{\"entity_id\": \"light.living_room\"}");
    assert_eq!(t("lock.front_door").unwrap().service, "unlock");
    assert_eq!(t("climate.heating").unwrap().service, "turn_off");
    assert_eq!(t("scene.movie_night").unwrap().service, "turn_on");
    assert_eq!(t("media_player.radio").unwrap().service, "media_play_pause");
    assert_eq!(t("cover.bedroom_blinds").unwrap().service, "toggle");
    assert!(t("sensor.power").is_none());
    assert!(t("light.porch").is_none());
}

#[test]
fn brightness_and_temperature() {
    let v = parse_states(STATES);
    let k = find(&v, "light.kitchen");
    assert_eq!(k.brightness_call(40).body, "{\"entity_id\": \"light.kitchen\", \"brightness_pct\": 40}");
    assert_eq!(k.brightness_call(0).service, "turn_off");
    let h = find(&v, "climate.heating");
    let (c, n) = h.nudge(true).unwrap();
    assert_eq!(n, 215);
    assert_eq!(c.path(), "/api/services/climate/set_temperature");
    assert_eq!(c.body, "{\"entity_id\": \"climate.heating\", \"temperature\": 21.5}");
    let mut top = h.clone();
    top.target = "30".into();
    assert!(top.nudge(true).is_none());
    assert_eq!(tenths("-3.25"), Some(-32));
    assert_eq!(tenths("abc"), None);
    assert_eq!(tenths_text(-5), "-0.5");
}

#[test]
fn merging_changes() {
    let mut v = parse_states(STATES);
    merge(&mut v, parse_states(include_bytes!("../../../tests/data/home/toggled.json")));
    assert_eq!(v.len(), 18);
    let l = find(&v, "light.living_room");
    assert!(l.is_on());
    assert_eq!(l.state_text(), "On 100%");
    let mut new = Entity::default();
    new.id = "light.attic".into();
    new.name = "Attic".into();
    merge(&mut v, vec![new]);
    assert_eq!(v[0].name, "Attic");
}

#[test]
fn areas_read() {
    let a = areas::parse(AREAS);
    assert_eq!(a.len(), 4); // the empty Attic left out
    assert_eq!(a[1].name, "Living room");
    assert_eq!(a[1].entities, vec!["light.living_room", "media_player.radio", "scene.movie_night"]);
    assert!(areas::request_body().starts_with("{\"template\": \"{% for a in areas() %}"));
    assert!(areas::request_body().contains("\\t{{ area_entities(a)"));
}

#[test]
fn settings_round_trip() {
    let text = "almanac-home 1\nserver http://ha.test:8123\ntoken sealed1:00ff\nview Lights\nfav light.kitchen\nfav lock.front_door\npin 2 light.kitchen\ntitleicon 1\nfuture thing\n";
    let mut s = file::Settings::parse(text);
    assert_eq!(s.server, "http://ha.test:8123");
    assert_eq!(s.pins[1].as_deref(), Some("light.kitchen"));
    assert!(s.title_icon && s.is_favourite("lock.front_door"));
    assert_eq!(s.to_text(), text);
    assert_eq!(s.pin("switch.kettle"), Some(1));
    assert_eq!(s.pin("light.kitchen"), Some(2));
    assert_eq!(s.pin("fan.study"), Some(3));
    assert_eq!(s.pin("light.hall"), None);
    assert_eq!(s.unpin("light.kitchen"), Some(2));
    s.set_favourite("light.kitchen", false);
    assert!(!s.is_favourite("light.kitchen"));
    assert_eq!(file::unhex(&file::hex(&[1, 2, 254])), Some(vec![1, 2, 254]));
}

#[test]
fn addresses() {
    assert_eq!(tidy_address("homeassistant.local:8123/").as_deref(), Some("http://homeassistant.local:8123"));
    assert_eq!(tidy_address("https://ha.example.org/api").as_deref(), Some("https://ha.example.org"));
    assert_eq!(tidy_address("  "), None);
    assert_eq!(tidy_address("http://"), None);
    assert_eq!(message(b"{\"message\": \"Invalid authentication\"}"), "Invalid authentication");
    assert_eq!(quote("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    assert_eq!(J::new(b"[21.5]").items().next().unwrap().literal(), "21.5");
    let _ = "x".to_string();
}
