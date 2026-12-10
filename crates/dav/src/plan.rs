//! What one sync of a collection does, from three lists: the last sync's state (which
//! resource held which record, with its ETag and the record's sum then), the device's
//! records now, and the server's resources now (their UIDs known from the state, or read
//! by fetching the new ones first).
//!
//! The rules: a side that changed wins over one that did not; a deletion loses to a change
//! (the changed copy comes back); when both sides changed, both copies are kept (the
//! device's goes to the server, the server's comes to the device as a new record). Locked
//! (private, hidden) device records are left alone. A record met on both sides with no
//! state (the state was lost, or a first sync) is linked, and the newer copy wins.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::ms::encode_segment;

/// One record as the last sync left it.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub uid: String,
    pub href: String,
    pub etag: String,
    pub sum: u32,
}

/// A device record now.
#[derive(Clone, Debug)]
pub struct Dev {
    pub uid: String,
    pub sum: u32,
    pub changed: Option<i64>,
    pub locked: bool,
}

/// A server resource now.
#[derive(Clone, Debug)]
pub struct Srv {
    pub href: String,
    pub etag: String,
    /// None: not known (its text could not be read); it is left alone.
    pub uid: Option<String>,
    /// Its LAST-MODIFIED or REV, for records met on both sides without a state.
    pub changed: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Nothing changed: keep the state.
    Same(Known),
    /// The device's record to `href`: If-Match `etag`, or If-None-Match: * when None.
    Upload { uid: String, href: String, etag: Option<String> },
    /// The server's resource onto the device (it replaces the record with its UID).
    Download { uid: String, href: String },
    /// Both changed: upload the device's record over `href` (If-Match `etag`) and save
    /// the server's text (already fetched) on the device as a new record.
    Both { uid: String, href: String, etag: String },
    DeleteRemote { href: String, etag: String },
    DeleteLocal { uid: String },
    /// Gone on both sides, or locked: forget it / keep its state as it was.
    Forget { uid: String },
    Hold(Known),
}

/// The plan for one collection (`coll` its path, ending in '/'; `ext` ".ics" or ".vcf").
pub fn plan(known: &[Known], dev: &[Dev], srv: &[Srv], coll: &str, ext: &str) -> Vec<Action> {
    let mut out = Vec::new();
    let dev_of = |uid: &str| dev.iter().find(|d| d.uid == uid);
    let srv_of_href = |href: &str| srv.iter().find(|s| s.href == href);
    for k in known {
        let d = dev_of(&k.uid);
        let s = srv_of_href(&k.href);
        if d.is_some_and(|d| d.locked) {
            out.push(Action::Hold(k.clone()));
            continue;
        }
        let dc = d.map(|d| d.sum != k.sum);
        let sc = s.map(|s| s.etag != k.etag);
        out.push(match (dc, sc) {
            (Some(false), Some(false)) => Action::Same(k.clone()),
            (Some(true), Some(false)) => Action::Upload { uid: k.uid.clone(), href: k.href.clone(), etag: Some(k.etag.clone()) },
            (Some(false), Some(true)) | (None, Some(true)) => Action::Download { uid: k.uid.clone(), href: k.href.clone() },
            (Some(true), Some(true)) => Action::Both { uid: k.uid.clone(), href: k.href.clone(), etag: s.unwrap().etag.clone() },
            (None, Some(false)) => Action::DeleteRemote { href: k.href.clone(), etag: k.etag.clone() },
            (Some(false), None) => Action::DeleteLocal { uid: k.uid.clone() },
            (Some(true), None) => Action::Upload { uid: k.uid.clone(), href: k.href.clone(), etag: None },
            (None, None) => Action::Forget { uid: k.uid.clone() },
        });
    }
    // resources new on the server
    for s in srv {
        if known.iter().any(|k| k.href == s.href) {
            continue;
        }
        let Some(uid) = &s.uid else { continue };
        if known.iter().any(|k| &k.uid == uid) {
            continue; // the record moved on the server: its old href is handled above
        }
        match dev_of(uid) {
            Some(d) if d.locked => {}
            Some(d) if d.changed.unwrap_or(0) > s.changed.unwrap_or(0) => {
                out.push(Action::Upload { uid: uid.clone(), href: s.href.clone(), etag: Some(s.etag.clone()) })
            }
            _ => out.push(Action::Download { uid: uid.clone(), href: s.href.clone() }),
        }
    }
    // records new on the device
    for d in dev {
        let seen = known.iter().any(|k| k.uid == d.uid) || srv.iter().any(|s| s.uid.as_deref() == Some(d.uid.as_str()));
        if !seen && !d.locked {
            out.push(Action::Upload { uid: d.uid.clone(), href: format!("{}{}{}", coll, encode_segment(&d.uid), ext), etag: None });
        }
    }
    out
}

/// The state as a file: "uid\thref\tetag\tsum" lines.
pub fn state_to_text(known: &[Known]) -> String {
    let mut s = String::new();
    for k in known {
        s.push_str(&format!("{}\t{}\t{}\t{:08x}\n", k.uid, k.href, k.etag, k.sum));
    }
    s
}

pub fn state_from_text(text: &str) -> Vec<Known> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (uid, href, etag, sum) = (f.next()?, f.next()?, f.next()?, f.next()?);
            Some(Known { uid: uid.to_string(), href: href.to_string(), etag: etag.to_string(), sum: u32::from_str_radix(sum, 16).ok()? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn k(uid: &str, sum: u32) -> Known {
        Known { uid: uid.into(), href: format!("/c/{uid}.ics"), etag: format!("e-{uid}"), sum }
    }
    fn d(uid: &str, sum: u32) -> Dev {
        Dev { uid: uid.into(), sum, changed: Some(100), locked: false }
    }
    fn s(uid: &str, etag: &str) -> Srv {
        Srv { href: format!("/c/{uid}.ics"), etag: etag.into(), uid: Some(uid.into()), changed: Some(50) }
    }

    #[test]
    fn rules() {
        let known = vec![k("same", 1), k("dev", 1), k("srv", 1), k("both", 1), k("devgone", 1), k("srvgone", 1), k("gone", 1), k("chgone", 1), k("lock", 1)];
        let mut lock = d("lock", 9);
        lock.locked = true;
        let dev = vec![d("same", 1), d("dev", 2), d("srv", 1), d("both", 2), d("srvgone", 1), d("chgone", 2), lock, d("new", 5), d("met", 5)];
        let srv = vec![s("same", "e-same"), s("dev", "e-dev"), s("srv", "x"), s("both", "y"), s("devgone", "e-devgone"), s("lock", "z"), s("fresh", "f"), s("met", "m")];
        let p = plan(&known, &dev, &srv, "/c/", ".ics");
        assert_eq!(p[0], Action::Same(k("same", 1)));
        assert_eq!(p[1], Action::Upload { uid: "dev".into(), href: "/c/dev.ics".into(), etag: Some("e-dev".into()) });
        assert_eq!(p[2], Action::Download { uid: "srv".into(), href: "/c/srv.ics".into() });
        assert_eq!(p[3], Action::Both { uid: "both".into(), href: "/c/both.ics".into(), etag: "y".into() });
        assert_eq!(p[4], Action::DeleteRemote { href: "/c/devgone.ics".into(), etag: "e-devgone".into() });
        assert_eq!(p[5], Action::DeleteLocal { uid: "srvgone".into() });
        assert_eq!(p[6], Action::Forget { uid: "gone".into() });
        assert_eq!(p[7], Action::Upload { uid: "chgone".into(), href: "/c/chgone.ics".into(), etag: None });
        assert_eq!(p[8], Action::Hold(k("lock", 1)));
        assert_eq!(p[9], Action::Download { uid: "fresh".into(), href: "/c/fresh.ics".into() });
        // met on both sides without a state: the device's is newer (100 > 50)
        assert_eq!(p[10], Action::Upload { uid: "met".into(), href: "/c/met.ics".into(), etag: Some("m".into()) });
        assert_eq!(p[11], Action::Upload { uid: "new".into(), href: "/c/new.ics".into(), etag: None });
        assert_eq!(p.len(), 12);
        let t = state_to_text(&known);
        assert_eq!(state_from_text(&t), known);
    }
}
