//! Cross-signing, secret storage and verification, end to end between several Crypto
//! instances (Alice's devices, Bob's) through a small pretend homeserver: it keeps the
//! uploaded device keys, one-time keys, cross-signing keys, signatures and account data,
//! answers keys/query and keys/claim, and passes to-device and room events along.
use super::e2ee::*;
use super::keys;
use super::ssss;
use super::verify::{Prompt, Step, EMOJI};
use super::xsign::{parse_uia, password_auth, Trust};
use super::*;
use alloc::collections::BTreeMap;
use alloc::vec;
use std::string::String;

const ALICE: &str = "@alice:matrix.test";
const BOB: &str = "@bob:matrix.test";
const ROOM: &str = "!dm:matrix.test";
const NOW: u64 = 1_766_000_000_000;

/// A signed object: its canonical JSON without signatures, and the signatures.
#[derive(Clone, Default)]
struct Obj {
    json: String,
    sigs: Vec<(String, String, String)>,
}

impl Obj {
    fn read(j: &J) -> Obj {
        let mut sigs = Vec::new();
        for (u, s) in j.get("signatures").members() {
            for (k, v) in s.members() {
                sigs.push((u.clone(), k, v.text()));
            }
        }
        Obj { json: canonical(j, &["signatures", "unsigned"]), sigs }
    }
    fn add(&mut self, j: &J) {
        for s in Obj::read(j).sigs {
            if !self.sigs.contains(&s) {
                self.sigs.push(s);
            }
        }
    }
    fn text(&self) -> String {
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (u, k, v) in &self.sigs {
            by.entry(u.clone()).or_default().push(format!("{}:{}", quote(k), quote(v)));
        }
        let s: Vec<String> = by.iter().map(|(u, v)| format!("{}:{{{}}}", quote(u), v.join(","))).collect();
        format!("{},\"signatures\":{{{}}}}}", &self.json[..self.json.len() - 1], s.join(","))
    }
}

#[derive(Default)]
struct Server {
    /// (user, device) -> device keys
    devices: BTreeMap<(String, String), Obj>,
    /// (user, device) -> one-time keys (id, object)
    otks: BTreeMap<(String, String), Vec<(String, String)>>,
    /// (user, usage) -> cross-signing key
    xkeys: BTreeMap<(String, String), Obj>,
    /// (user, type) -> content
    account_data: BTreeMap<(String, String), String>,
    serial: u32,
    /// Room events so far: (room, event JSON).
    timeline: Vec<(String, String)>,
    /// The key backup's public key, if there is one, and its keys by (room, session).
    backup_public: Option<String>,
    room_keys: BTreeMap<(String, String), String>,
}

impl Server {
    fn upload(&mut self, c: &mut Crypto) {
        let Some(b) = c.upload_body() else { return };
        let j = J::new(b.as_bytes());
        let dk = j.get("device_keys");
        let who = (c.user().to_string(), c.device().to_string());
        if dk.is_object() {
            self.devices.insert(who.clone(), Obj::read(&dk));
        }
        for (id, k) in j.get("one_time_keys").members() {
            self.otks.entry(who.clone()).or_default().push((id, String::from_utf8_lossy(k.bytes()).into_owned()));
        }
        c.uploaded(b"{\"one_time_key_counts\":{\"signed_curve25519\":25}}");
    }

    fn device_signing(&mut self, user: &str, body: &str) {
        let j = J::new(body.as_bytes());
        for (field, usage) in [("master_key", "master"), ("self_signing_key", "self_signing"), ("user_signing_key", "user_signing")] {
            let k = j.get(field);
            if k.is_object() {
                self.xkeys.insert((user.into(), usage.into()), Obj::read(&k));
            }
        }
    }

    fn signatures(&mut self, body: &str) {
        let j = J::new(body.as_bytes());
        for (user, keys) in j.members() {
            for (kid, obj) in keys.members() {
                if let Some(d) = self.devices.get_mut(&(user.clone(), kid.clone())) {
                    d.add(&obj);
                    continue;
                }
                for ((u, _), x) in self.xkeys.iter_mut() {
                    if *u == user && x.json.contains(&format!("\"ed25519:{}\"", kid)) {
                        x.add(&obj);
                    }
                }
            }
        }
    }

    fn query(&self, asker: &str, users: &[&str]) -> String {
        let mut dk = Vec::new();
        let (mut mk, mut sk, mut uk) = (Vec::new(), Vec::new(), Vec::new());
        for u in users {
            let devs: Vec<String> = self.devices.iter().filter(|((uu, _), _)| uu == u).map(|((_, d), o)| format!("{}:{}", quote(d), o.text())).collect();
            dk.push(format!("{}:{{{}}}", quote(u), devs.join(",")));
            if let Some(o) = self.xkeys.get(&(u.to_string(), "master".into())) {
                mk.push(format!("{}:{}", quote(u), o.text()));
            }
            if let Some(o) = self.xkeys.get(&(u.to_string(), "self_signing".into())) {
                sk.push(format!("{}:{}", quote(u), o.text()));
            }
            if *u == asker {
                if let Some(o) = self.xkeys.get(&(u.to_string(), "user_signing".into())) {
                    uk.push(format!("{}:{}", quote(u), o.text()));
                }
            }
        }
        format!(
            "{{\"device_keys\":{{{}}},\"master_keys\":{{{}}},\"self_signing_keys\":{{{}}},\"user_signing_keys\":{{{}}}}}",
            dk.join(","),
            mk.join(","),
            sk.join(","),
            uk.join(",")
        )
    }

    /// The key backup's calls (one backup, version "1", made with `backup_public`).
    fn room_keys_call(&mut self, method: &str, path: &str, body: &str) -> (u16, String) {
        let Some(public) = self.backup_public.clone() else { return (404, "{\"errcode\":\"M_NOT_FOUND\"}".into()) };
        if path == keys::BACKUP_VERSION_PATH {
            return (200, format!("{{\"algorithm\":\"{}\",\"auth_data\":{{\"public_key\":\"{}\"}},\"count\":0,\"etag\":\"1\",\"version\":\"1\"}}", keys::BACKUP_ALGORITHM, public));
        }
        assert!(path.ends_with("?version=1"), "{path}");
        if method == "PUT" {
            let j = J::new(body.as_bytes());
            for (room, r) in j.get("rooms").members() {
                for (sid, d) in r.get("sessions").members() {
                    self.room_keys.insert((room.clone(), sid), String::from_utf8_lossy(d.bytes()).into_owned());
                }
            }
            return (200, "{\"etag\":\"2\",\"count\":1}".into());
        }
        let rest = path.trim_start_matches("/_matrix/client/v3/room_keys/keys/").trim_end_matches("?version=1");
        let (room, sid) = rest.split_once('/').unwrap();
        let room = room.replace("%21", "!").replace("%3A", ":");
        let sid = sid.replace("%2B", "+").replace("%2F", "/");
        match self.room_keys.get(&(room, sid)) {
            Some(d) => (200, d.clone()),
            None => (404, "{\"errcode\":\"M_NOT_FOUND\"}".into()),
        }
    }

    /// Asks about `users` for `c` (and whatever its verifications need).
    fn ask(&self, c: &mut Crypto, users: &[&str]) {
        let me = c.user().to_string();
        let q = self.query(&me, users);
        c.take_query(q.as_bytes());
    }

    fn claim(&mut self, body: &str) -> String {
        let j = J::new(body.as_bytes());
        let mut out = Vec::new();
        for (user, devs) in j.get("one_time_keys").members() {
            let mut ds = Vec::new();
            for (dev, _) in devs.members() {
                if let Some(list) = self.otks.get_mut(&(user.clone(), dev.clone())) {
                    if let Some((id, k)) = list.pop() {
                        ds.push(format!("{}:{{{}:{}}}", quote(&dev), quote(&id), k));
                    }
                }
            }
            out.push(format!("{}:{{{}}}", quote(&user), ds.join(",")));
        }
        format!("{{\"one_time_keys\":{{{}}}}}", out.join(","))
    }

    /// Passes everything the cryptos want sent along until nothing is left.
    fn pump(&mut self, cs: &mut [&mut Crypto]) {
        for _ in 0..20 {
            let mut moved = false;
            for i in 0..cs.len() {
                for o in cs[i].take_out() {
                    moved = true;
                    let from = cs[i].user().to_string();
                    let from_dev = cs[i].device().to_string();
                    match o {
                        Out::ToDevice { kind, body } => {
                            let j = J::new(body.as_bytes());
                            for (user, devs) in j.get("messages").members() {
                                for (dev, content) in devs.members() {
                                    let ev = format!("{{\"type\":{},\"sender\":{},\"content\":{}}}", quote(&kind), quote(&from), String::from_utf8_lossy(content.bytes()));
                                    let sync = format!("{{\"to_device\":{{\"events\":[{}]}}}}", ev);
                                    for c in cs.iter_mut() {
                                        if c.user() == user && (dev == "*" || c.device() == dev) && !(c.user() == from && c.device() == from_dev) {
                                            c.take_sync(&J::new(sync.as_bytes()));
                                        }
                                    }
                                }
                            }
                        }
                        Out::Room { room, kind, content, local } => {
                            self.serial += 1;
                            let id = format!("$ev{}", self.serial);
                            if let Some(l) = local {
                                cs[i].room_request_sent(&l, &id);
                            }
                            let ev = format!("{{\"type\":{},\"sender\":{},\"event_id\":{},\"origin_server_ts\":{},\"content\":{}}}", quote(&kind), quote(&from), quote(&id), NOW, content);
                            self.timeline.push((room.clone(), ev.clone()));
                            for c in cs.iter_mut() {
                                c.room_event(&room, &J::new(ev.as_bytes()));
                            }
                        }
                        Out::Signatures(body) => self.signatures(&body),
                        Out::Http { method, path, body, what } => {
                            let (status, answer) = self.room_keys_call(method, &path, &body);
                            cs[i].answered(what, status, answer.as_bytes());
                        }
                    }
                }
            }
            if !moved {
                return;
            }
        }
        panic!("the cryptos kept talking");
    }
}

fn device(s: &mut Server, user: &str, dev: &str) -> Crypto {
    let mut c = Crypto::new(user, dev);
    c.set_now(NOW);
    s.upload(&mut c);
    c
}

/// Alice's first device sets cross-signing up (the server asking for the password first).
fn alice_with_identity(s: &mut Server) -> Crypto {
    let mut a1 = device(s, ALICE, "A1");
    s.ask(&mut a1, &[ALICE]);
    assert_eq!(a1.has_identity(), Some(false));
    let first = a1.setup_body(None);
    assert!(!first.contains("\"auth\""));
    let uia = br#"{"session":"xyz","flows":[{"stages":["m.login.password"]},{"stages":["m.login.sso"]}],"params":{}}"#;
    let session = parse_uia(uia).unwrap();
    let again = a1.setup_body(Some(&password_auth(ALICE, "pw", &session)));
    let j = J::new(again.as_bytes());
    assert_eq!(j.get("auth").get("session").text(), "xyz");
    // The same keys both times.
    assert_eq!(J::new(first.as_bytes()).get("master_key").bytes(), j.get("master_key").bytes());
    s.device_signing(ALICE, &again);
    a1.setup_done();
    s.pump(&mut [&mut a1]);
    s.ask(&mut a1, &[ALICE]);
    a1
}

fn run_until_compare(s: &mut Server, cs: &mut [&mut Crypto], asked: usize, users: &[&str]) {
    for c in cs.iter_mut() {
        s.ask(c, users);
    }
    s.pump(cs);
    let Some(Prompt::Asked { id, .. }) = cs[asked].next_prompt() else { panic!("not asked") };
    cs[asked].accept(&id);
    s.pump(cs);
}

#[test]
fn setting_up_and_signing_this_device() {
    let mut s = Server::default();
    let a1 = alice_with_identity(&mut s);
    assert_eq!(a1.has_identity(), Some(true));
    assert!(a1.own_trusted());
    assert_eq!(a1.holds(), (true, true, true));
    assert!(a1.this_device_signed(), "the server has this device signed by the self-signing key");
    let id = a1.identity(ALICE).unwrap();
    assert!(!id.ssk.is_empty() && !id.usk.is_empty());
    // The server also has the master key signed by the device.
    let m = s.xkeys.get(&(ALICE.into(), "master".into())).unwrap();
    assert!(m.sigs.iter().any(|(_, k, _)| k == "ed25519:A1"));
    assert_eq!(parse_uia(br#"{"session":"s","flows":[{"stages":["m.login.sso"]}]}"#), None);
}

#[test]
fn recovery_key_on_a_new_device() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let key = [42u8; 32];
    for (kind, content) in a1.secret_storage_bodies(&key) {
        s.account_data.insert((ALICE.into(), kind), content);
    }
    let shown = ssss::recovery_key(&key);

    let mut a2 = device(&mut s, ALICE, "A2");
    s.ask(&mut a2, &[ALICE]);
    assert_eq!(a2.has_identity(), Some(true));
    assert!(!a2.own_trusted());
    // What Chat does with the recovery key typed in: the default key, its check, the secrets.
    let kid = ssss::parse_default_key(s.account_data[&(ALICE.into(), ssss::DEFAULT_KEY.into())].as_bytes());
    let info = ssss::KeyInfo::parse(&kid, s.account_data[&(ALICE.into(), ssss::key_type(&kid))].as_bytes()).unwrap();
    let typed = ssss::parse_recovery_key(&shown.to_lowercase()).or_else(|| ssss::parse_recovery_key(&shown)).unwrap();
    assert!(info.check(&typed));
    assert!(!info.check(&[1u8; 32]));
    for name in [ssss::MASTER, ssss::SELF_SIGNING, ssss::USER_SIGNING] {
        let sealed = ssss::parse_secret(s.account_data[&(ALICE.into(), name.into())].as_bytes(), &kid).unwrap();
        let secret = ssss::decrypt(&typed, name, &sealed).unwrap();
        assert!(a2.take_secret(name, core::str::from_utf8(&secret).unwrap()));
    }
    // A key that is not ours is refused.
    assert!(!a2.take_secret(ssss::MASTER, "yMnKy8zNzs/Q0dLT1NXW19jZ2tvc3d7f4OHi4+Tl5uc="));
    assert!(a2.own_trusted());
    s.pump(&mut [&mut a2]);
    s.ask(&mut a2, &[ALICE]);
    assert!(a2.this_device_signed());
    // Alice's first device now sees the second as verified (cross-signed by a trusted identity).
    s.ask(&mut a1, &[ALICE]);
    let d = a1.devices_of(ALICE).iter().find(|d| d.id == "A2").unwrap().clone();
    assert!(d.signed);
    assert_eq!(a1.device_trust(&d), Trust::Verified);
}

#[test]
fn verifying_another_device_of_ours() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut a3 = device(&mut s, ALICE, "A3");
    // Olm sessions both ways: A1 claims A3's one-time key (for the secrets later).
    a1.set_members(ROOM, vec![ALICE.into()]);
    s.ask(&mut a1, &[ALICE]);
    let claim = a1.claim_body(ROOM).unwrap();
    let answer = s.claim(&claim);
    a1.take_claim(ROOM, answer.as_bytes());

    let id = a3.verify_own();
    run_until_compare(&mut s, &mut [&mut a3, &mut a1], 1, &[ALICE]);
    let (e3, n3) = a3.sas_of(&id).unwrap();
    let (e1, n1) = a1.sas_of(&id).unwrap();
    assert_eq!((e3, n3), (e1, n1), "both show the same");
    assert!(n1.0 >= 1000 && n1.0 <= 9191);
    assert!(e1.iter().all(|&i| (i as usize) < EMOJI.len()));
    let Some(Prompt::Compare { .. }) = a3.next_prompt() else { panic!() };
    let Some(Prompt::Compare { .. }) = a1.next_prompt() else { panic!() };
    a3.confirm(&id);
    a1.confirm(&id);
    s.pump(&mut [&mut a3, &mut a1]);
    assert_eq!(a3.verifications()[0].step, Step::Done);
    assert_eq!(a1.verifications()[0].step, Step::Done);
    let Some(Prompt::Finished { ok: true, .. }) = a3.next_prompt() else { panic!() };
    // A3 trusts our identity now (A1 vouched for the master key), asked A1 for the secrets,
    // got them by Olm, and signed itself.
    assert!(a3.own_trusted());
    assert_eq!(a3.holds(), (true, true, true));
    s.ask(&mut a3, &[ALICE]);
    assert!(a3.this_device_signed());
    // And A1 signed A3 too, and sees it verified.
    let d = a1.devices_of(ALICE).iter().find(|d| d.id == "A3").unwrap().clone();
    assert!(d.verified);
    s.ask(&mut a1, &[ALICE]);
    let d = a1.devices_of(ALICE).iter().find(|d| d.id == "A3").unwrap().clone();
    assert!(d.signed);
}

#[test]
fn verifying_someone_in_a_room() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut b1 = device(&mut s, BOB, "B1");
    s.ask(&mut b1, &[BOB]);
    let sb = b1.setup_body(None);
    s.device_signing(BOB, &sb);
    b1.setup_done();
    s.pump(&mut [&mut b1]);

    s.ask(&mut a1, &[ALICE, BOB]);
    assert!(!a1.user_trusted(BOB));
    let b1dev = a1.devices_of(BOB)[0].clone();
    assert_eq!(a1.device_trust(&b1dev), Trust::Signed, "cross-signed by Bob, Bob not verified");

    let local = a1.verify_user(ROOM, BOB);
    assert!(local.starts_with("local:"));
    run_until_compare(&mut s, &mut [&mut a1, &mut b1], 1, &[ALICE, BOB]);
    let id = a1.verifications()[0].id.clone();
    assert!(id.starts_with("$ev"), "the request's event id");
    // The request shows in the room as a line.
    let req = &s.timeline[0].1;
    let mut st = State::new(BOB);
    st.apply_sync(format!("{{\"next_batch\":\"x\",\"rooms\":{{\"join\":{{\"{ROOM}\":{{\"timeline\":{{\"events\":[{req}]}}}}}}}}}}").as_bytes()).unwrap();
    assert_eq!(st.room(ROOM).unwrap().lines[0].text, "alice asked bob to verify");

    assert_eq!(a1.sas_of(&id), b1.sas_of(&id));
    a1.confirm(&id);
    b1.confirm(&id);
    s.pump(&mut [&mut a1, &mut b1]);
    assert_eq!(a1.verifications()[0].step, Step::Done);
    assert_eq!(b1.verifications()[0].step, Step::Done);
    assert!(a1.user_trusted(BOB));
    assert!(b1.user_trusted(ALICE));
    assert_eq!(a1.device_trust(&a1.devices_of(BOB)[0].clone()), Trust::Verified);
    // Alice's user-signing key signed Bob's master key on the server: trusted from that alone.
    let mut a2 = device(&mut s, ALICE, "A2");
    s.ask(&mut a2, &[ALICE]);
    let kid = {
        let key = [3u8; 32];
        for (kind, content) in a1.secret_storage_bodies(&key) {
            s.account_data.insert((ALICE.into(), kind), content);
        }
        key
    };
    let id_ = ssss::parse_default_key(s.account_data[&(ALICE.into(), ssss::DEFAULT_KEY.into())].as_bytes());
    for name in [ssss::MASTER, ssss::SELF_SIGNING, ssss::USER_SIGNING] {
        let sealed = ssss::parse_secret(s.account_data[&(ALICE.into(), name.into())].as_bytes(), &id_).unwrap();
        a2.take_secret(name, core::str::from_utf8(&ssss::decrypt(&kid, name, &sealed).unwrap()).unwrap());
    }
    s.ask(&mut a2, &[ALICE, BOB]);
    assert!(a2.identity(BOB).unwrap().signed_by_us);
    assert!(a2.user_trusted(BOB));

    // Bob makes a new identity: no longer trusted, and the change is noted.
    let mut s2 = s;
    s2.xkeys.retain(|(u, _), _| u != BOB);
    let mut b9 = Crypto::new(BOB, "B1");
    b9.take_query(s2.query(BOB, &[BOB]).as_bytes());
    let nb = b9.setup_body(None);
    s2.device_signing(BOB, &nb);
    s2.ask(&mut a1, &[BOB]);
    assert!(!a1.user_trusted(BOB));
    assert!(a1.identity(BOB).unwrap().changed);
}

#[test]
fn the_emoji_differ() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut a3 = device(&mut s, ALICE, "A3");
    let id = a3.verify_own();
    run_until_compare(&mut s, &mut [&mut a3, &mut a1], 1, &[ALICE]);
    a3.confirm(&id);
    a1.cancel(&id, true);
    s.pump(&mut [&mut a3, &mut a1]);
    assert_eq!(a3.verifications()[0].step, Step::Cancelled);
    assert!(!a3.own_trusted());
    let Some(Prompt::Finished { ok: false, why, .. }) = a3.next_prompt() else { panic!() };
    assert!(why.contains("did not match"));
    // An old request (an hour ago) is not shown.
    let mut a4 = device(&mut s, ALICE, "A4");
    a4.set_now(NOW + 3_600_000);
    let old = format!("{{\"to_device\":{{\"events\":[{{\"type\":\"m.key.verification.request\",\"sender\":\"{ALICE}\",\"content\":{{\"from_device\":\"A1\",\"methods\":[\"m.sas.v1\"],\"timestamp\":{NOW},\"transaction_id\":\"t\"}}}}]}}}}");
    a4.take_sync(&J::new(old.as_bytes()));
    assert!(a4.next_prompt().is_none());
}

#[test]
fn lines_from_an_unverified_device_are_marked() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut b1 = device(&mut s, BOB, "B1");
    s.ask(&mut b1, &[BOB]);
    let sb = b1.setup_body(None);
    s.device_signing(BOB, &sb);
    b1.setup_done();
    s.pump(&mut [&mut b1]);
    let id = a1.verify_user(ROOM, BOB);
    let _ = id;
    run_until_compare(&mut s, &mut [&mut a1, &mut b1], 1, &[ALICE, BOB]);
    let id = a1.verifications()[0].id.clone();
    a1.confirm(&id);
    b1.confirm(&id);
    s.pump(&mut [&mut a1, &mut b1]);

    // Bob's second device, never signed by Bob, writes to Alice; and the verified first too.
    let mut b2 = device(&mut s, BOB, "B2");
    let mut st = State::new(ALICE);
    for (n, b) in [(1, &mut b1), (2, &mut b2)] {
        b.set_members(ROOM, vec![ALICE.into(), BOB.into()]);
        s.ask(b, &[ALICE, BOB]);
        let claim = b.claim_body(ROOM).unwrap();
        let answer = s.claim(&claim);
        b.take_claim(ROOM, answer.as_bytes());
        let share = b.share_body(ROOM, NOW).unwrap();
        let content = b.encrypt(ROOM, "m.room.message", &message_body(&format!("from B{n}"))).unwrap();
        let to_alice = J::new(share.as_bytes()).get("messages").get(ALICE).get("A1");
        let td = format!("{{\"type\":\"m.room.encrypted\",\"sender\":\"{BOB}\",\"content\":{}}}", String::from_utf8_lossy(to_alice.bytes()));
        let ev = format!("{{\"type\":\"m.room.encrypted\",\"sender\":\"{BOB}\",\"event_id\":\"$m{n}\",\"origin_server_ts\":{NOW},\"content\":{content}}}");
        s.ask(&mut a1, &[BOB]);
        let sync = format!("{{\"next_batch\":\"b{n}\",\"to_device\":{{\"events\":[{td}]}},\"rooms\":{{\"join\":{{\"{ROOM}\":{{\"timeline\":{{\"events\":[{ev}]}}}}}}}}}}");
        st.apply_sync_with(sync.as_bytes(), Some(&mut a1)).unwrap();
    }
    let lines = &st.room(ROOM).unwrap().lines;
    assert_eq!((lines[0].text.as_str(), lines[0].unsure), ("from B1", false));
    assert_eq!((lines[1].text.as_str(), lines[1].unsure), ("from B2", true));
    assert!(render(st.room(ROOM).unwrap(), false, |_| 0).contains("from B2 {s|(unverified device)}"));
}

#[test]
fn kept_across_a_restart() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut b1 = device(&mut s, BOB, "B1");
    s.ask(&mut b1, &[BOB]);
    let sb = b1.setup_body(None);
    s.device_signing(BOB, &sb);
    b1.setup_done();
    s.pump(&mut [&mut b1]);
    a1.verify_user(ROOM, BOB);
    run_until_compare(&mut s, &mut [&mut a1, &mut b1], 1, &[ALICE, BOB]);
    let id = a1.verifications()[0].id.clone();
    a1.confirm(&id);
    b1.confirm(&id);
    s.pump(&mut [&mut a1, &mut b1]);

    let key = [5u8; 32];
    let text = a1.save(&key);
    let back = Crypto::load(&text, &key).unwrap();
    assert_eq!(back.holds(), (true, true, true));
    assert!(back.own_trusted());
    assert!(back.user_trusted(BOB));
    assert!(back.this_device_signed());
    assert!(back.devices_of(BOB)[0].verified);
    assert_eq!(back.device_trust(&back.devices_of(BOB)[0].clone()), Trust::Verified);
    assert!(!text.contains(&a1.identity(ALICE).unwrap().master_json), "the master object is stored encoded");
}

#[test]
fn backup_encryption_matches_python() {
    // tests made with Python's cryptography (the spec's steps; the MAC of an empty string).
    let key: [u8; 32] = core::array::from_fn(|i| i as u8);
    let eph: [u8; 32] = core::array::from_fn(|i| 100 + i as u8);
    let public = keys::backup_public(&key);
    assert_eq!(public, "j0DFrbaPJWJK5bIU6nZ6bslNgp09e14a0bpvPiE4KF8");
    let plain = r#"{"algorithm":"m.megolm.v1.aes-sha2","session_key":"abc"}"#;
    let sealed = keys::seal_for_backup(&public, plain, &eph).unwrap();
    let j = J::new(sealed.as_bytes());
    assert_eq!(j.get("ephemeral").text(), "fZwkMWU5glwYluV/KBl3Rnk85gy+461H2p0HuF+lXio");
    assert_eq!(j.get("ciphertext").text(), "G4o/OXDiK8phpGXPgZg9L31+30y58F6rMlNkHTKIv4OyF/yzrESlHaEUGIgNpsQSdHrWTgMp6B/8tPqMQhoRtA");
    assert_eq!(j.get("mac").text(), "eGhltHhPINU");
    assert_eq!(keys::open_from_backup(&key, &j).as_deref(), Some(plain));
    assert_eq!(keys::open_from_backup(&[9u8; 32], &j), None, "another key fails the MAC");
}

/// Alice's first device writes a line in an encrypted room before her second exists; then the
/// second is verified with the recovery key. Returns (A1, A2, the line's event).
fn line_from_before(s: &mut Server) -> (Crypto, Crypto, String) {
    let mut a1 = alice_with_identity(s);
    let key = [42u8; 32];
    for (kind, content) in a1.secret_storage_bodies(&key) {
        s.account_data.insert((ALICE.into(), kind), content);
    }
    a1.set_members(ROOM, vec![ALICE.into()]);
    a1.share_body(ROOM, NOW);
    let content = a1.encrypt(ROOM, "m.room.message", &message_body("Seeds are in the shed")).unwrap();
    let ev = format!("{{\"type\":\"m.room.encrypted\",\"sender\":\"{ALICE}\",\"event_id\":\"$old\",\"origin_server_ts\":{NOW},\"content\":{content}}}");

    let mut a2 = device(s, ALICE, "A2");
    s.ask(&mut a2, &[ALICE]);
    let kid = ssss::parse_default_key(s.account_data[&(ALICE.into(), ssss::DEFAULT_KEY.into())].as_bytes());
    for name in [ssss::MASTER, ssss::SELF_SIGNING, ssss::USER_SIGNING] {
        let sealed = ssss::parse_secret(s.account_data[&(ALICE.into(), name.into())].as_bytes(), &kid).unwrap();
        assert!(a2.take_secret(name, core::str::from_utf8(&ssss::decrypt(&key, name, &sealed).unwrap()).unwrap()));
    }
    s.pump(&mut [&mut a2]);
    s.ask(&mut a2, &[ALICE]);
    s.ask(&mut a1, &[ALICE]);
    assert!(a2.own_trusted());
    let j = J::new(ev.as_bytes());
    assert_eq!(a2.decrypt(ROOM, &j), Err(Unread::NoKey));
    a2.wait(ROOM, &j);
    (a1, a2, ev)
}

#[test]
fn an_older_key_from_another_device() {
    let mut s = Server::default();
    let (mut a1, mut a2, ev) = line_from_before(&mut s);
    // A1 has an Olm session with A2 (as after any shared room key).
    let claim = a1.claim_body(ROOM).unwrap();
    let answer = s.claim(&claim);
    a1.take_claim(ROOM, answer.as_bytes());

    a2.keys_tick();
    let asked = a2.take_out();
    assert!(matches!(&asked[..], [Out::ToDevice { kind, .. }] if kind == "m.room_key_request"));
    for o in asked {
        a2.out.push(o);
    }
    s.pump(&mut [&mut a2, &mut a1]);
    let read = a2.retry();
    assert_eq!(read.len(), 1);
    assert!(read[0].1.contains("Seeds are in the shed"));
    assert!(read[0].1.contains("\"almanac_backup\":false"));
    assert_eq!(a2.waiting(), 0);
    // Asked once only.
    a2.wait(ROOM, &J::new(ev.as_bytes()));
    a2.keys_tick();
    assert!(a2.take_out().is_empty());

    // An unverified device of ours asking gets nothing.
    let mut a9 = device(&mut s, ALICE, "A9");
    s.ask(&mut a9, &[ALICE]);
    s.ask(&mut a1, &[ALICE]);
    let j = J::new(ev.as_bytes());
    a9.wait(ROOM, &j);
    a9.keys_tick();
    assert!(a9.take_out().is_empty(), "an unverified device does not ask");
}

#[test]
fn keys_through_the_backup() {
    let mut s = Server::default();
    let (mut a1, mut a2, _) = line_from_before(&mut s);
    // A backup, its key in secret storage (as another app would make it).
    let bkey = [7u8; 32];
    s.backup_public = Some(keys::backup_public(&bkey));
    // A1 learns the backup key and uploads what it has.
    assert!(a1.take_secret(keys::BACKUP_SECRET, &vodozemac::base64_encode(bkey)));
    s.pump(&mut [&mut a1]);
    assert!(a1.has_backup());
    a1.keys_tick();
    s.pump(&mut [&mut a1]);
    assert_eq!(s.room_keys.len(), 1);
    a1.keys_tick();
    assert!(a1.take_out().is_empty(), "nothing sent twice");

    // A2 gets the backup key (as from secret storage) and reads the old line from the backup.
    assert!(!a2.take_secret(keys::BACKUP_SECRET, "short"));
    assert!(a2.take_secret(keys::BACKUP_SECRET, &vodozemac::base64_encode(bkey)));
    s.pump(&mut [&mut a2]);
    a2.keys_tick();
    s.pump(&mut [&mut a2]);
    let read = a2.retry();
    assert_eq!(read.len(), 1);
    assert!(read[0].1.contains("Seeds are in the shed"));
    assert!(read[0].1.contains("\"almanac_backup\":true"), "marked: a backup can't show who made a key");

    // A backup key that is not the current backup's is dropped.
    let mut a3 = device(&mut s, ALICE, "A3");
    a3.take_secret(keys::BACKUP_SECRET, &vodozemac::base64_encode([8u8; 32]));
    s.pump(&mut [&mut a3]);
    assert!(!a3.has_backup());

    // Kept across a restart.
    let saved = a2.save(&[1u8; 32]);
    let back = Crypto::load(&saved, &[1u8; 32]).unwrap();
    assert!(back.has_backup());
}

/// Makes the Chat simulator test's data (tests/chat_matrix_backup.txt): Sam's identity, secret
/// storage (recovery key from bytes 0..31), a backup (key 7s) holding the key of a line Sam's
/// "ELEMENT" device wrote. Run by hand: PDA_FIXTURE_DIR=<dir> cargo test -- --ignored make_chat_backup
#[test]
#[ignore]
fn make_chat_backup_fixture() {
    const SAM: &str = "@sam:matrix.test";
    const GARDEN: &str = "!garden:matrix.test";
    let dir = std::env::var("PDA_FIXTURE_DIR").expect("PDA_FIXTURE_DIR");
    let w = |name: &str, text: &str| std::fs::write(format!("{dir}/{name}"), text).unwrap();
    let mut s = Server::default();
    let mut e = device(&mut s, SAM, "ELEMENT");
    s.ask(&mut e, &[SAM]);
    let body = e.setup_body(None);
    s.device_signing(SAM, &body);
    e.setup_done();
    s.pump(&mut [&mut e]);
    s.ask(&mut e, &[SAM]);
    assert!(e.this_device_signed());
    let key: [u8; 32] = core::array::from_fn(|i| i as u8);
    let mut kid = String::new();
    for (kind, content) in e.secret_storage_bodies(&key) {
        let name = match kind.as_str() {
            ssss::DEFAULT_KEY => {
                kid = ssss::parse_default_key(content.as_bytes());
                "ss_default.json"
            }
            ssss::MASTER => "ss_master.json",
            ssss::SELF_SIGNING => "ss_ssk.json",
            ssss::USER_SIGNING => "ss_usk.json",
            _ => "ss_key.json",
        };
        w(name, &content);
    }
    let bkey = [7u8; 32];
    w("ss_backup.json", &ssss::secret_content(&kid, &key, keys::BACKUP_SECRET, &vodozemac::base64_encode(bkey), [3u8; 16]));
    s.backup_public = Some(keys::backup_public(&bkey));
    assert!(e.take_secret(keys::BACKUP_SECRET, &vodozemac::base64_encode(bkey)));
    s.pump(&mut [&mut e]);
    e.set_members(GARDEN, vec![SAM.into()]);
    e.share_body(GARDEN, NOW);
    let content = e.encrypt(GARDEN, "m.room.message", &message_body("Plant the garlic before the frost")).unwrap();
    e.keys_tick();
    s.pump(&mut [&mut e]);
    assert_eq!(s.room_keys.len(), 1);
    let ((_, sid), data) = s.room_keys.iter().next().map(|(k, v)| (k.clone(), v.clone())).unwrap();
    w("backup_session.json", &data);
    w("backup_version.json", &s.room_keys_call("GET", keys::BACKUP_VERSION_PATH, "").1);
    w("backup_query.json", &s.query(SAM, &[SAM]));
    let counts = "\"device_one_time_keys_count\":{\"signed_curve25519\":25},\"device_unused_fallback_key_types\":[\"signed_curve25519\"]";
    let ev = format!("{{\"type\":\"m.room.encrypted\",\"sender\":\"{SAM}\",\"event_id\":\"$old1\",\"origin_server_ts\":1797681600000,\"content\":{content}}}");
    let state = "{\"type\":\"m.room.name\",\"state_key\":\"\",\"sender\":\"@sam:matrix.test\",\"content\":{\"name\":\"Allotment\"}},{\"type\":\"m.room.encryption\",\"state_key\":\"\",\"sender\":\"@sam:matrix.test\",\"content\":{\"algorithm\":\"m.megolm.v1.aes-sha2\"}}";
    w("backup_sync.json", &format!("{{\"next_batch\":\"w1\",{counts},\"rooms\":{{\"join\":{{\"{GARDEN}\":{{\"state\":{{\"events\":[{state}]}},\"timeline\":{{\"events\":[{ev}]}}}}}}}}}}"));
    std::println!("key id {kid}\nsession {sid}\nrecovery key {}", ssss::recovery_key(&key));
}

/// A to-device event from Alice's device A1, as a sync brings it.
fn from_a1(c: &mut Crypto, kind: &str, content: &str) {
    let sync = format!("{{\"to_device\":{{\"events\":[{{\"type\":\"{kind}\",\"sender\":\"{ALICE}\",\"content\":{content}}}]}}}}");
    c.take_sync(&J::new(sync.as_bytes()));
}

/// A new device (A2) verifies itself with A1 (which scans): the code it shows, mode 0x02.
fn new_device_shows_qr(s: &mut Server) -> (Crypto, Crypto, String, Vec<u8>) {
    let a1 = alice_with_identity(s);
    let mut a2 = device(s, ALICE, "A2");
    s.ask(&mut a2, &[ALICE]);
    a2.set_can_show_qr(true);
    let id = a2.verify_own();
    let req = a2.take_out();
    assert!(matches!(&req[..], [Out::ToDevice { body, .. }] if body.contains("m.qr_code.show.v1") && body.contains("m.reciprocate.v1")));
    from_a1(&mut a2, "m.key.verification.ready", &format!(r#"{{"from_device":"A1","methods":["m.sas.v1","m.qr_code.scan.v1","m.reciprocate.v1"],"transaction_id":"{id}"}}"#));
    assert!(a2.take_out().is_empty(), "no emoji start while a code is offered");
    let Some(Prompt::Qr { data, .. }) = a2.next_prompt() else { panic!("no code") };
    (a1, a2, id, data)
}

#[test]
fn a_qr_code_for_a_new_device() {
    let mut s = Server::default();
    let (a1, mut a2, id, data) = new_device_shows_qr(&mut s);
    // The spec's layout.
    assert_eq!(&data[..6], b"MATRIX");
    assert_eq!((data[6], data[7]), (0x02, 0x02));
    let n = u16::from_be_bytes([data[8], data[9]]) as usize;
    assert_eq!(&data[10..10 + n], id.as_bytes());
    let k1 = &data[10 + n..42 + n];
    let k2 = &data[42 + n..74 + n];
    assert_eq!(vodozemac::base64_encode(k1), a2.ed_key(), "this device's key");
    assert_eq!(vodozemac::base64_encode(k2), a1.identity(ALICE).unwrap().master, "the master key as told");
    let secret = &data[74 + n..];
    assert_eq!(secret.len(), 16);
    assert!(!a2.own_trusted());

    // A1 scanned it and sends the secret back; the user says A1 reports success.
    from_a1(&mut a2, "m.key.verification.start", &format!(r#"{{"from_device":"A1","method":"m.reciprocate.v1","secret":"{}","transaction_id":"{id}"}}"#, vodozemac::base64_encode(secret)));
    assert!(!a2.own_trusted(), "not before the user says so");
    a2.qr_scanned(&id);
    assert!(a2.own_trusted());
    let out = a2.take_out();
    assert!(out.iter().any(|o| matches!(o, Out::ToDevice { kind, .. } if kind == "m.key.verification.done")));
    assert!(out.iter().any(|o| matches!(o, Out::ToDevice { kind, .. } if kind == "m.secret.request")), "the keys are asked of A1");
    let Some(Prompt::Finished { ok: true, .. }) = a2.next_prompt() else { panic!() };
}

#[test]
fn a_qr_code_scanned_wrong() {
    let mut s = Server::default();
    let (_a1, mut a2, id, _data) = new_device_shows_qr(&mut s);
    a2.qr_scanned(&id); // said first: finished when the secret comes, if it matches
    from_a1(&mut a2, "m.key.verification.start", &format!(r#"{{"from_device":"A1","method":"m.reciprocate.v1","secret":"AAAAAAAAAAAAAAAAAAAAAA","transaction_id":"{id}"}}"#));
    assert!(!a2.own_trusted());
    let Some(Prompt::Finished { ok: false, .. }) = a2.next_prompt() else { panic!() };
    assert!(a2.take_out().iter().any(|o| matches!(o, Out::ToDevice { kind, body } if kind == "m.key.verification.cancel" && body.contains("m.key_mismatch"))));
}

#[test]
fn emoji_instead_of_the_qr_code() {
    let mut s = Server::default();
    let (_a1, mut a2, id, _data) = new_device_shows_qr(&mut s);
    a2.use_emoji(&id);
    assert!(a2.take_out().iter().any(|o| matches!(o, Out::ToDevice { kind, body } if kind == "m.key.verification.start" && body.contains("m.sas.v1"))));
    // Without Chat saying it can show codes, none is offered and emoji start at once.
    let mut a3 = device(&mut s, ALICE, "A3");
    s.ask(&mut a3, &[ALICE]);
    let id3 = a3.verify_own();
    assert!(!format!("{:?}", a3.take_out()).contains("qr_code"));
    from_a1(&mut a3, "m.key.verification.ready", &format!(r#"{{"from_device":"A1","methods":["m.sas.v1","m.qr_code.scan.v1","m.reciprocate.v1"],"transaction_id":"{id3}"}}"#));
    assert!(a3.take_out().iter().any(|o| matches!(o, Out::ToDevice { kind, .. } if kind == "m.key.verification.start")));
}

#[test]
fn a_qr_code_for_another_person() {
    let mut s = Server::default();
    let mut a1 = alice_with_identity(&mut s);
    let mut b1 = device(&mut s, BOB, "B1");
    s.ask(&mut b1, &[BOB]);
    let sb = b1.setup_body(None);
    s.device_signing(BOB, &sb);
    b1.setup_done();
    s.pump(&mut [&mut b1]);
    s.ask(&mut a1, &[ALICE, BOB]);
    a1.set_can_show_qr(true);
    let local = a1.verify_user(ROOM, BOB);
    a1.take_out();
    a1.room_request_sent(&local, "$req");
    let ready = format!(r#"{{"type":"m.key.verification.ready","sender":"{BOB}","event_id":"$r1","origin_server_ts":{NOW},"content":{{"from_device":"B1","methods":["m.sas.v1","m.qr_code.scan.v1","m.reciprocate.v1"],"m.relates_to":{{"rel_type":"m.reference","event_id":"$req"}}}}}}"#);
    a1.room_event(ROOM, &J::new(ready.as_bytes()));
    let Some(Prompt::Qr { data, .. }) = a1.next_prompt() else { panic!("no code") };
    assert_eq!(data[7], 0x00);
    let n = u16::from_be_bytes([data[8], data[9]]) as usize;
    assert_eq!(&data[10..10 + n], b"$req");
    assert_eq!(vodozemac::base64_encode(&data[42 + n..74 + n]), a1.identity(BOB).unwrap().master);
    let secret = vodozemac::base64_encode(&data[74 + n..]);
    a1.qr_scanned("$req");
    let start = format!(r#"{{"type":"m.key.verification.start","sender":"{BOB}","event_id":"$s1","origin_server_ts":{NOW},"content":{{"from_device":"B1","method":"m.reciprocate.v1","secret":"{secret}","m.relates_to":{{"rel_type":"m.reference","event_id":"$req"}}}}}}"#);
    a1.room_event(ROOM, &J::new(start.as_bytes()));
    assert!(a1.user_trusted(BOB));
    assert!(a1.take_out().iter().any(|o| matches!(o, Out::Signatures(_))), "Bob's master key signed with our user-signing key");
}
