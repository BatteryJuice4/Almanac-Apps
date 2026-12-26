//! Encrypted rooms, end to end on the PC: "Bob" is another client made straight from
//! vodozemac (as Element's crypto is), the server is the test passing JSON between them in the
//! shapes the client-server API gives.
use super::e2ee::*;
use super::*;
use alloc::vec;
use std::string::String;
use vodozemac::megolm::{GroupSession, InboundGroupSession, MegolmMessage, SessionConfig as MegolmConfig, SessionKey};
use vodozemac::olm::{Account, OlmMessage, Session, SessionConfig as OlmConfig};
use vodozemac::{base64_decode, base64_encode, Curve25519PublicKey};

const ALICE: &str = "@alice:matrix.test";
const BOB: &str = "@bob:matrix.test";
const ROOM: &str = "!secret:matrix.test";

struct Bob {
    acc: Account,
    olm: Option<Session>,
    out: GroupSession,
    inbound: Vec<InboundGroupSession>,
}

impl Bob {
    fn new() -> Bob {
        Bob { acc: Account::new(), olm: None, out: GroupSession::new(MegolmConfig::version_1()), inbound: Vec::new() }
    }
    fn curve(&self) -> String {
        self.acc.curve25519_key().to_base64()
    }
    fn ed(&self) -> String {
        self.acc.ed25519_key().to_base64()
    }

    /// Bob's device keys as keys/query gives them.
    fn query_answer(&self, tamper: bool) -> String {
        let unsigned = format!(
            "{{\"algorithms\":[\"{OLM}\",\"{MEGOLM}\"],\"device_id\":\"BOBDEV\",\"keys\":{{\"curve25519:BOBDEV\":\"{}\",\"ed25519:BOBDEV\":\"{}\"}},\"user_id\":\"{BOB}\"}}",
            self.curve(),
            self.ed()
        );
        let sig = self.acc.sign(unsigned.as_bytes()).to_base64();
        let shown = if tamper { unsigned.replace("\"user_id\"", "\"extra\":1,\"user_id\"") } else { unsigned.clone() };
        // Spaced and in another order, as a server may send it: canonical JSON puts it right.
        format!(
            "{{\"device_keys\": {{\"{BOB}\": {{\"BOBDEV\": {{\"signatures\": {{\"{BOB}\": {{\"ed25519:BOBDEV\": \"{sig}\"}}}}, \"unsigned\": {{\"device_display_name\": \"Bob's phone\"}}, {}}}}}}}, \"failures\": {{}}}}",
            &shown[1..shown.len() - 1]
        )
    }

    /// One of Bob's one-time keys as keys/claim gives it.
    fn claim_answer(&mut self) -> String {
        self.acc.generate_one_time_keys(1);
        let (id, key) = self.acc.one_time_keys().into_iter().next().unwrap();
        self.acc.mark_keys_as_published();
        let unsigned = format!("{{\"key\":\"{}\"}}", key.to_base64());
        let sig = self.acc.sign(unsigned.as_bytes()).to_base64();
        format!(
            "{{\"one_time_keys\": {{\"{BOB}\": {{\"BOBDEV\": {{\"signed_curve25519:{}\": {{\"key\": \"{}\", \"signatures\": {{\"{BOB}\": {{\"ed25519:BOBDEV\": \"{sig}\"}}}}}}}}}}}}, \"failures\": {{}}}}",
            id.to_base64(),
            key.to_base64()
        )
    }

    /// Bob gives his room key to Alice's device: claims one of her one-time keys from her
    /// upload, opens an Olm session, and sends the to-device event (as a sync shows it).
    fn room_key_to(&mut self, alice: &Crypto, upload: &str) -> String {
        let up = J::new(upload.as_bytes());
        let (_, k) = up.get("one_time_keys").members().next().unwrap();
        let otk = Curve25519PublicKey::from_base64(&k.get("key").text()).unwrap();
        let ik = Curve25519PublicKey::from_base64(&alice.curve_key()).unwrap();
        if self.olm.is_none() {
            self.olm = Some(self.acc.create_outbound_session(OlmConfig::version_1(), ik, otk).unwrap());
        }
        let plain = format!(
            "{{\"type\":\"m.room_key\",\"content\":{{\"algorithm\":\"{MEGOLM}\",\"room_id\":\"{ROOM}\",\"session_id\":\"{}\",\"session_key\":\"{}\"}},\"sender\":\"{BOB}\",\"sender_device\":\"BOBDEV\",\"keys\":{{\"ed25519\":\"{}\"}},\"recipient\":\"{ALICE}\",\"recipient_keys\":{{\"ed25519\":\"{}\"}}}}",
            self.out.session_id(),
            self.out.session_key().to_base64(),
            self.ed(),
            alice.ed_key()
        );
        let (t, body) = self.olm.as_mut().unwrap().encrypt(plain.as_bytes()).unwrap().to_parts();
        format!(
            "{{\"type\":\"m.room.encrypted\",\"sender\":\"{BOB}\",\"content\":{{\"algorithm\":\"{OLM}\",\"sender_key\":\"{}\",\"ciphertext\":{{\"{}\":{{\"type\":{t},\"body\":\"{}\"}}}}}}}}",
            self.curve(),
            alice.curve_key(),
            base64_encode(body)
        )
    }

    /// A line from Bob, Megolm-encrypted, as a timeline event.
    fn says(&mut self, id: &str, text: &str) -> String {
        let plain = format!("{{\"type\":\"m.room.message\",\"content\":{{\"msgtype\":\"m.text\",\"body\":{}}},\"room_id\":\"{ROOM}\"}}", quote(text));
        let m = self.out.encrypt(plain.as_bytes());
        timeline_event(id, &self.curve(), &m.to_base64(), &self.out.session_id())
    }
}

fn timeline_event(id: &str, curve: &str, ct: &str, sid: &str) -> String {
    format!(
        "{{\"type\":\"m.room.encrypted\",\"sender\":\"{BOB}\",\"event_id\":\"{id}\",\"origin_server_ts\":1766000000000,\"content\":{{\"algorithm\":\"{MEGOLM}\",\"sender_key\":\"{curve}\",\"ciphertext\":\"{ct}\",\"session_id\":\"{sid}\",\"device_id\":\"BOBDEV\"}}}}"
    )
}

fn sync(batch: &str, to_device: &[String], timeline: &[String]) -> String {
    format!(
        "{{\"next_batch\":\"{batch}\",\"device_one_time_keys_count\":{{\"signed_curve25519\":20}},\"device_unused_fallback_key_types\":[\"signed_curve25519\"],\"to_device\":{{\"events\":[{}]}},\"rooms\":{{\"join\":{{\"{ROOM}\":{{\"state\":{{\"events\":[{{\"type\":\"m.room.encryption\",\"state_key\":\"\",\"content\":{{\"algorithm\":\"{MEGOLM}\"}}}}]}},\"timeline\":{{\"events\":[{}]}}}}}}}}}}",
        to_device.join(","),
        timeline.join(",")
    )
}

fn texts(s: &State) -> Vec<(What, String)> {
    s.room(ROOM).unwrap().lines.iter().map(|l| (l.what.clone(), l.text.clone())).collect()
}

#[test]
fn device_keys_upload() {
    let mut a = Crypto::new(ALICE, "ALICEDEV");
    let up = a.upload_body().unwrap();
    let j = J::new(up.as_bytes());
    let dk = j.get("device_keys");
    assert_eq!(dk.get("user_id").text(), ALICE);
    assert_eq!(dk.get("keys").get("ed25519:ALICEDEV").text(), a.ed_key());
    let sig = dk.get("signatures").get(ALICE).get("ed25519:ALICEDEV").text();
    assert!(verify(&a.ed_key(), &canonical(&dk, &["signatures"]), &sig));
    let otks: Vec<_> = j.get("one_time_keys").members().collect();
    assert_eq!(otks.len(), 25);
    for (id, k) in &otks {
        assert!(id.starts_with("signed_curve25519:"));
        let sig = k.get("signatures").get(ALICE).get("ed25519:ALICEDEV").text();
        assert!(verify(&a.ed_key(), &canonical(k, &["signatures"]), &sig));
    }
    let (_, fb) = j.get("fallback_keys").members().next().unwrap();
    assert!(fb.get("fallback").truth());
    // Before the first upload: is the device someone else's (a token from another app)?
    assert_eq!(a.own_query_body(), format!("{{\"device_keys\":{{\"{ALICE}\":[]}}}}"));
    assert!(!a.device_taken(format!("{{\"device_keys\":{{\"{ALICE}\":{{}}}}}}").as_bytes()));
    let bob = Bob::new();
    let taken = bob.query_answer(false).replace(BOB, ALICE).replace("BOBDEV", "ALICEDEV");
    assert!(a.device_taken(taken.as_bytes()));
    let own = format!("{{\"device_keys\":{{\"{ALICE}\":{{\"ALICEDEV\":{dk}}}}}}}", dk = core::str::from_utf8(dk.bytes()).unwrap());
    assert!(!a.device_taken(own.as_bytes()));
    a.uploaded(b"{\"one_time_key_counts\":{\"signed_curve25519\":25}}");
    // All there: nothing more to send until the server's count runs low.
    assert_eq!(a.upload_body(), None);
    let low = J::new(b"{\"device_one_time_keys_count\":{\"signed_curve25519\":3},\"device_unused_fallback_key_types\":[\"signed_curve25519\"]}");
    a.take_sync(&low);
    let up = a.upload_body().unwrap();
    let j = J::new(up.as_bytes());
    assert!(j.get("device_keys").is_null());
    assert_eq!(j.get("one_time_keys").members().count(), 22);
}

#[test]
fn reading_a_room() {
    let mut a = Crypto::new(ALICE, "ALICEDEV");
    let up = a.upload_body().unwrap();
    a.uploaded(b"{}");
    let mut bob = Bob::new();
    let mut s = State::new(ALICE);

    // A line comes before its key (sent before it, by another way): it waits.
    let key = bob.room_key_to(&a, &up);
    let early = bob.says("$1", "Is this thing on?");
    let news = s.apply_sync_with(sync("b1", &[], &[early.clone()]).as_bytes(), Some(&mut a)).unwrap();
    assert_eq!(news.room_keys, 0);
    assert_eq!(texts(&s), vec![(What::Waiting, String::new())]);
    assert_eq!(a.waiting(), 1);
    assert!(render(s.room(ROOM).unwrap(), false, |_| 0).contains("waiting for its key"));

    // The key comes (an Olm pre-key message): the waiting line is read, and a new one too.
    let next = bob.says("$2", "Yes, loud and clear.");
    let news = s.apply_sync_with(sync("b2", &[key], &[next]).as_bytes(), Some(&mut a)).unwrap();
    assert_eq!(news.room_keys, 1);
    assert!(news.changed.contains(&ROOM.to_string()));
    assert_eq!(texts(&s), vec![(What::Said, "Is this thing on?".into()), (What::Said, "Yes, loud and clear.".into())]);
    assert_eq!(a.waiting(), 0);
    let shown = render(s.room(ROOM).unwrap(), false, |_| 0);
    assert!(shown.contains("end-to-end encrypted") && shown.contains("loud and clear"));

    // The same ciphertext again under another event id: a replay, refused.
    let again = early.replace("\"$1\"", "\"$9\"");
    s.apply_sync_with(sync("b3", &[], &[again]).as_bytes(), Some(&mut a)).unwrap();
    assert_eq!(s.room(ROOM).unwrap().lines.last().unwrap().what, What::Sealed);

    // Without a Crypto the same room is shown as before.
    let mut plain = State::new(ALICE);
    plain.apply_sync(sync("b1", &[], &[bob.says("$3", "hi")]).as_bytes()).unwrap();
    assert_eq!(texts(&plain), vec![(What::Sealed, String::new())]);
}

#[test]
fn keys_meant_for_someone_else_are_refused() {
    let mut a = Crypto::new(ALICE, "ALICEDEV");
    let up = a.upload_body().unwrap();
    a.uploaded(b"{}");
    let mut bob = Bob::new();
    // The server says Carol sent it, but the plaintext says Bob: refused.
    let key = bob.room_key_to(&a, &up).replace(&format!("\"sender\":\"{BOB}\""), "\"sender\":\"@carol:matrix.test\"");
    let took = a.take_sync(&J::new(sync("b1", &[key], &[]).as_bytes()));
    assert_eq!(took, Took { room_keys: 0, bad: 1 });
}

#[test]
fn writing_to_a_room() {
    let mut a = Crypto::new(ALICE, "ALICEDEV");
    a.upload_body();
    a.uploaded(b"{}");
    let mut bob = Bob::new();
    a.set_members(ROOM, parse_members(format!("{{\"joined\":{{\"{ALICE}\":{{}},\"{BOB}\":{{\"display_name\":\"Bob\"}}}}}}").as_bytes()));

    // Which devices: Alice's own other devices and Bob's.
    let q = a.query_body(ROOM).unwrap();
    assert!(q.contains(BOB) && q.contains(ALICE));
    // A device whose signature doesn't match is left out...
    a.take_query(bob.query_answer(true).as_bytes());
    assert!(a.devices_of(BOB).is_empty());
    a.take_query(bob.query_answer(false).as_bytes());
    assert_eq!(a.devices_of(BOB).len(), 1);
    // ... and so is one whose keys change later.
    let other = Bob::new();
    a.take_query(other.query_answer(false).as_bytes());
    assert!(a.devices_of(BOB).is_empty());
    a.take_query(bob.query_answer(false).as_bytes());
    assert_eq!(a.devices_of(BOB).len(), 1);

    // An Olm session with Bob's device from one of its one-time keys.
    let c = a.claim_body(ROOM).unwrap();
    assert!(c.contains("BOBDEV") && c.contains("signed_curve25519"));
    // A claim with nothing for Bob's device: not asked again (so a send can go on).
    assert_eq!(a.take_claim(ROOM, b"{\"one_time_keys\":{},\"failures\":{}}"), 0);
    assert_eq!(a.claim_body(ROOM), None);
    a.take_query(bob.query_answer(false).as_bytes());
    assert!(a.claim_body(ROOM).is_some());
    assert_eq!(a.take_claim(ROOM, bob.claim_answer().as_bytes()), 1);
    assert_eq!(a.claim_body(ROOM), None);

    // The room's key to Bob, by to-device.
    let share = a.share_body(ROOM, 1_000).unwrap();
    let ev = J::new(share.as_bytes()).get("messages").get(BOB).get("BOBDEV");
    assert_eq!(ev.get("algorithm").text(), OLM);
    let ct = ev.get("ciphertext").get(&bob.curve());
    assert_eq!(ct.get("type").literal(), "0");
    let msg = OlmMessage::from_parts(0, &base64_decode(ct.get("body").text()).unwrap()).unwrap();
    let OlmMessage::PreKey(pre) = &msg else { panic!() };
    let ik = Curve25519PublicKey::from_base64(&a.curve_key()).unwrap();
    let made = bob.acc.create_inbound_session(OlmConfig::version_1(), ik, pre).unwrap();
    let p = J::new(&made.plaintext);
    assert_eq!(p.get("type").text(), "m.room_key");
    assert_eq!(p.get("recipient").text(), BOB);
    assert_eq!(p.get("recipient_keys").get("ed25519").text(), bob.ed());
    assert_eq!(p.get("keys").get("ed25519").text(), a.ed_key());
    let key = SessionKey::from_base64(&p.get("content").get("session_key").text()).unwrap();
    bob.inbound.push(InboundGroupSession::new(&key, MegolmConfig::version_1()));
    // Already given: nothing more to send for the next line.
    assert_eq!(a.share_body(ROOM, 2_000), None);

    // The line, which Bob reads.
    let content = a.encrypt(ROOM, "m.room.message", &message_body("Meet at noon")).unwrap();
    let c = J::new(content.as_bytes());
    assert_eq!(c.get("algorithm").text(), MEGOLM);
    assert_eq!(c.get("device_id").text(), "ALICEDEV");
    let m = MegolmMessage::from_base64(&c.get("ciphertext").text()).unwrap();
    let d = bob.inbound[0].decrypt(&m).unwrap();
    let p = J::new(&d.plaintext);
    assert_eq!(p.get("room_id").text(), ROOM);
    assert_eq!(p.get("content").get("body").text(), "Meet at noon");

    // Alice reads her own line when the sync brings it back.
    let own = format!(
        "{{\"type\":\"m.room.encrypted\",\"sender\":\"{ALICE}\",\"event_id\":\"$own\",\"origin_server_ts\":1,\"content\":{}}}",
        content
    );
    let mut s = State::new(ALICE);
    s.apply_sync_with(sync("b1", &[], &[own]).as_bytes(), Some(&mut a)).unwrap();
    assert_eq!(texts(&s), vec![(What::Said, "Meet at noon".into())]);

    // Bob leaves: the next line gets a new key.
    let sid = c.get("session_id").text();
    a.set_members(ROOM, vec![ALICE.to_string()]);
    assert_eq!(a.share_body(ROOM, 3_000), None);
    let next = a.encrypt(ROOM, "m.room.message", &message_body("Alone now")).unwrap();
    assert_ne!(J::new(next.as_bytes()).get("session_id").text(), sid);
    // And after a week, a new one too.
    let wk = a.encrypt(ROOM, "m.room.message", &message_body("x")).unwrap();
    a.share_body(ROOM, 3_000 + 8 * 24 * 3600 * 1000);
    let later = a.encrypt(ROOM, "m.room.message", &message_body("y")).unwrap();
    assert_ne!(J::new(later.as_bytes()).get("session_id").text(), J::new(wk.as_bytes()).get("session_id").text());
}

#[test]
fn saved_and_loaded() {
    let key = [7u8; 32];
    let mut a = Crypto::new(ALICE, "ALICEDEV");
    let up = a.upload_body().unwrap();
    a.uploaded(b"{}");
    let mut bob = Bob::new();
    let mut s = State::new(ALICE);
    let k = bob.room_key_to(&a, &up);
    let waiting = Bob::new().says("$w", "never keyed");
    s.apply_sync_with(sync("b1", &[k], &[bob.says("$1", "one"), waiting]).as_bytes(), Some(&mut a)).unwrap();
    a.take_query(bob.query_answer(false).as_bytes());

    let text = a.save(&key);
    assert!(text.starts_with("almanac-matrix-e2ee 1\n"));
    assert!(Crypto::load(&text, &[8u8; 32]).is_none(), "a wrong key must not load");
    let mut b = Crypto::load(&text, &key).unwrap();
    assert_eq!(b.ed_key(), a.ed_key());
    assert_eq!(b.curve_key(), a.curve_key());
    assert_eq!(b.devices_of(BOB).len(), 1);
    assert_eq!(b.waiting(), 1);
    // Still published: only one-time keys would go up, not the device keys again.
    assert!(b.upload_body().map_or(true, |u| !u.contains("device_keys")));
    // Bob's room key came through: his next line is read by the loaded copy.
    let mut s2 = State::new(ALICE);
    s2.apply_sync_with(sync("b2", &[], &[bob.says("$2", "two")]).as_bytes(), Some(&mut b)).unwrap();
    assert_eq!(texts(&s2), vec![(What::Said, "two".into())]);
    assert_eq!(b.fingerprint().split(' ').count(), 11);
}

#[test]
fn canonical_json() {
    let j = J::new(b"{ \"b\": [1, true, null, {\"y\": \"\\u00e9\", \"x\": \"a\\\"b\"}], \"a\": \"\\n\", \"skip\": 1 }");
    assert_eq!(canonical(&j, &["skip"]), "{\"a\":\"\\n\",\"b\":[1,true,null,{\"x\":\"a\\\"b\",\"y\":\"é\"}]}");
}
