//! Chat: IRC and Mastodon on the Almanac. Mastodon is `mastodon.rs`; the rest of this file is
//! the list of both, and IRC. The networks the user keeps (`networks.txt`), one connected at a
//! time; its windows (the server, channels, private talks) chosen from a popup, each with its
//! lines, topic and people; typing at the bottom, `/commands` too. Mentions and private
//! messages sound and mark their window. Logs, if wanted, go to the app's folder.
//!
//! The protocol and the windows are `crates/ircchat`'s; this file moves the bytes and draws.
//! Chat runs only while it is open: leaving it says goodbye to the network. While open it
//! pings a quiet server, and when the connection breaks it tries again by itself, waiting
//! longer each time.
#![no_std]

extern crate alloc;

mod keys;
mod mastodon;
mod matrix;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use ircchat::{clock, networks_text, parse_networks, render, Effect, Login, Network, Session, WinKind, Window};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Found, Input};
use pda::net::{self, NetError, News};
use pda::{AlertKind, App, Event, Font, Sound};

// the networks
const N_LIST: u16 = 1;
const B_CONNECT: u16 = 2;
const B_NEW: u16 = 3;
const INFO: u16 = 4;
const B_MASTO: u16 = 5;
const B_MATRIX: u16 = 6;
// a network's editor (labels at id + 50)
const F_NAME: u16 = 10;
const F_HOST: u16 = 11;
const F_PORT: u16 = 12;
const C_TLS: u16 = 13;
const F_NICK: u16 = 14;
const F_REAL: u16 = 15;
const P_LOGIN: u16 = 16;
const F_JOIN: u16 = 17;
const B_OK: u16 = 18;
const B_CANCEL: u16 = 19;
const B_DELETE: u16 = 20;
const LABELS: u16 = 50;
// chatting
const P_WIN: u16 = 30;
const B_PEOPLE: u16 = 31;
const L_TOPIC: u16 = 32;
const VIEW: u16 = 33;
const F_SAY: u16 = 34;
const B_SEND: u16 = 35;

const MN_NETWORKS: u16 = 1;
const MN_JOIN: u16 = 2;
const MN_PEOPLE: u16 = 3;
const MN_CLOSE: u16 = 4;
const MN_DISCONNECT: u16 = 5;
const MN_RECONNECT: u16 = 6;
const MN_HELP: u16 = 7;
const MN_ABOUT: u16 = 8;
const MN_LIST: u16 = 9;
const MN_AWAY: u16 = 10;
const MN_FIND: u16 = 11;

/// Waits before trying again after the connection broke, in seconds.
const RETRY_WAIT: [u32; 6] = [5, 15, 30, 60, 120, 300];
/// A server quiet this long is pinged; quiet this much longer, it is given up on (ms).
const QUIET_PING: u32 = 90_000;
const QUIET_LOST: u32 = 150_000;


/// Lines a window shows (the text view's text stays small).
const SHOWN: usize = 120;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Networks,
    Edit(Option<usize>),
    Chat,
    Mastodon,
    Matrix,
}

#[derive(Clone, Copy, PartialEq)]
enum Link {
    Off,
    Opening,
    On,
}

struct Chat {
    screen: Screen,
    networks: Vec<Network>,
    /// The network of the session, by its place in `networks`.
    net: Option<usize>,
    session: Option<Session>,
    conn: i32,
    link: Link,
    /// Bytes waiting to be sent, and bytes of a line still coming.
    out: Vec<u8>,
    partial: Vec<u8>,
    /// The sign-in password for this network (asked at connect, kept only while Chat runs,
    /// for reconnecting), and the network it is for.
    password: Option<(usize, String)>,
    /// NickServ is still to be told the password (after the welcome).
    identify_due: bool,
    /// Lines logged so far, per window name: (name, count).
    logged: Vec<(String, usize)>,
    /// Channels to join again after reconnecting.
    rejoin: Vec<String>,
    /// Trying again by itself: tries so far, and when the next is (millis).
    retries: usize,
    retry_at: Option<u32>,
    /// When the server was last heard from (millis), and whether it was pinged since.
    heard: u32,
    pinged: bool,
    /// The window drawn last and how far its view could scroll: the reading place is kept
    /// while new lines come, unless the user was at the end.
    drawn: Option<String>,
    view_max: i32,
    /// A channel list to offer once drawing is done.
    channels: Option<Vec<(String, u32, String)>>,
    masto: mastodon::Masto,
    mx: matrix::Matrix,
}

fn now_minute() -> i32 {
    (pda::time::now().rem_euclid(86400) / 60) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected.",
        NetError::Dns => "The server's name was not found.",
        NetError::Connect => "The server refused (is the port right?).",
        NetError::Timeout => "The server did not answer.",
        NetError::Tls | NetError::Cert | NetError::CertName | NetError::CertDate | NetError::CertChanged => {
            "The secure connection failed."
        }
        NetError::Closed => "The connection broke.",
        _ => "The connection failed.",
    }
}

/// Bytes as text: UTF-8, else Latin-1 (older clients).
fn text_of(b: &[u8]) -> String {
    match core::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

fn file_part(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '_' }).collect()
}

impl Chat {
    fn save_networks(&self) {
        let _ = pda::fs::write("networks.txt", networks_text(&self.networks));
    }

    fn connected_to(&self, i: usize) -> bool {
        self.net == Some(i) && self.link != Link::Off
    }

    // ---- The networks ----

    fn menus(&self) {
        pda::menu::clear();
        for (menu, id, label, key) in [
            ("Chat", MN_NETWORKS, "Networks", Some('N')),
            ("Chat", MN_JOIN, "Join Channel...", Some('J')),
            ("Chat", MN_LIST, "Channel List...", Some('L')),
            ("Chat", MN_PEOPLE, "People...", Some('P')),
            ("Chat", MN_FIND, "Find...", Some('F')),
            ("Chat", MN_CLOSE, "Close Window", Some('W')),
            ("Chat", MN_AWAY, "Away...", None),
            ("Chat", MN_RECONNECT, "Reconnect", None),
            ("Chat", MN_DISCONNECT, "Disconnect", None),
            ("Options", MN_HELP, "Commands", None),
            ("Options", MN_ABOUT, "About Chat", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
    }

    fn show_networks(&mut self) {
        self.masto.leave();
        self.mx.leave();
        self.screen = Screen::Networks;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        pda::title("Chat");
        let _ = ctl::add(N_LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(N_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(N_LIST, &["Connect", "Edit...", "Delete..."]);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let label = if self.link != Link::Off { "Chat" } else { "Connect" };
        let mut x = 1;
        if !self.networks.is_empty() || !self.masto.accounts.is_empty() || !self.mx.accounts.is_empty() {
            x += button(B_CONNECT, x, label) + 4;
        }
        x += button(B_NEW, x, "New") + 4;
        x += button(B_MASTO, x, "Mastodon...") + 4;
        button(B_MATRIX, x, "Matrix...");
        // the networks first, then the Mastodon accounts
        let mut items: Vec<String> = self
            .networks
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{}\t{}", n.name, if self.connected_to(i) { "connected" } else { n.host.as_str() }))
            .collect();
        items.extend(self.masto.accounts.iter().map(|a| format!("{}\t{}", a.title(), if a.token.is_empty() { "to sign in" } else { "Mastodon" })));
        items.extend(self.mx.accounts.iter().map(|a| format!("{}\t{}", a.title(), if a.token.is_empty() { "to sign in" } else { "Matrix" })));
        let empty = items.is_empty();
        let _ = ctl::set_items(N_LIST, &items);
        let _ = ctl::set_value(N_LIST, self.net.unwrap_or(0) as i32);
        let _ = ctl::show(N_LIST, !empty);
        let _ = ctl::show(INFO, empty);
        let _ = ctl::set_long_text(
            INFO,
            "**Nothing here yet.**\n\n**For IRC,** tap New and give an IRC network's server, such as irc.libera.chat (port 6697, secure), the nickname to use and the channels to join. Chat stays connected while it is open.\n\n**Or Mastodon:** tap Mastodon and give your account's server. **Or Matrix:** tap Matrix and give your Matrix ID.",
        );
        pda::form_draw();
    }

    fn chosen_network(&self) -> Option<usize> {
        ctl::value(N_LIST).ok().and_then(|v| usize::try_from(v).ok()).filter(|&v| v < self.networks.len())
    }

    /// The Mastodon account on a row of the list.
    fn account_at(&self, row: i32) -> Option<usize> {
        usize::try_from(row).ok()?.checked_sub(self.networks.len()).filter(|&k| k < self.masto.accounts.len())
    }

    /// The Matrix account on a row of the list (after the networks and Mastodon's).
    fn matrix_at(&self, row: i32) -> Option<usize> {
        usize::try_from(row)
            .ok()?
            .checked_sub(self.networks.len() + self.masto.accounts.len())
            .filter(|&k| k < self.mx.accounts.len())
    }

    fn open_matrix(&mut self, k: usize) {
        self.masto.leave();
        if self.mx.open(k, &mut self.masto) {
            self.screen = Screen::Matrix;
        }
        self.arm();
    }

    fn open_account(&mut self, k: usize) {
        if self.masto.open(k) {
            self.screen = Screen::Mastodon;
        }
        self.arm();
    }

    // ---- A network's editor ----

    fn show_edit(&mut self, k: Option<usize>) {
        let n = k.and_then(|k| self.networks.get(k)).cloned().unwrap_or_default();
        self.masto.leave();
        self.mx.leave();
        self.screen = Screen::Edit(k);
        ctl::clear();
        let s = pda::screen();
        pda::title(if k.is_some() { "Edit Network" } else { "New Network" });
        let fh = Font::Std.height() + 2;
        let step = fh + 6;
        let lw = ["Channels:", "Real name:", "Nickname:", "Sign in:"].iter().map(|t| pda::text_width(Font::Bold, t)).max().unwrap_or(60) + 4;
        let fx = lw + 6;
        let fw = s.width - fx - 4;
        let label = |id: u16, y: i32, text: &str| {
            let _ = ctl::add(id + LABELS, Ctl::Label, Rect::new(2, y, lw, fh), text, flags::RIGHT);
            let _ = ctl::set_font(id + LABELS, Font::Bold);
        };
        let mut y = 22;
        label(F_NAME, y, "Name:");
        let _ = ctl::field(F_NAME, Rect::new(fx, y, fw, fh), 30, &n.name, 0);
        y += step;
        label(F_HOST, y, "Server:");
        let _ = ctl::field(F_HOST, Rect::new(fx, y, fw, fh), 80, &n.host, 0);
        y += step;
        label(F_PORT, y, "Port:");
        let _ = ctl::field(F_PORT, Rect::new(fx, y, 44, fh), 5, &n.port.to_string(), flags::NUMBER);
        let _ = ctl::add(C_TLS, Ctl::Check, Rect::new(fx + 54, y, 80, fh), "Secure", 0);
        let _ = ctl::set_value(C_TLS, n.tls as i32);
        y += step;
        label(F_NICK, y, "Nickname:");
        let _ = ctl::field(F_NICK, Rect::new(fx, y, fw, fh), 30, &n.nick, 0);
        y += step;
        label(F_REAL, y, "Real name:");
        let _ = ctl::field(F_REAL, Rect::new(fx, y, fw, fh), 50, &n.real_name, 0);
        y += step;
        label(F_JOIN, y, "Channels:");
        let _ = ctl::field(F_JOIN, Rect::new(fx, y, fw, fh), 120, &n.join.join(" "), 0);
        let _ = ctl::set_hint(F_JOIN, "#one #two");
        y += step;
        label(P_LOGIN, y, "Sign in:");
        let _ = ctl::add(P_LOGIN, Ctl::Popup, Rect::new(fx, y, fw, fh), "", 0);
        let logins = ["No", "With NickServ", "With SASL"];
        let k_login = match n.login {
            Login::None => 0,
            Login::NickServ => 1,
            Login::Sasl => 2,
        };
        let _ = ctl::set_items(P_LOGIN, &logins);
        let _ = ctl::set_value(P_LOGIN, k_login);
        let _ = ctl::set_text(P_LOGIN, logins[k_login as usize]);
        for f in [F_HOST, F_PORT, F_NICK, F_JOIN] {
            let _ = ctl::set_words(f, false);
        }
        let mut x = button(B_OK, 1, "OK") + 5;
        x += button(B_CANCEL, x, "Cancel") + 5;
        if k.is_some() {
            button(B_DELETE, x, "Delete...");
        }
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_NAME);
    }

    fn finish_edit(&mut self, k: Option<usize>) {
        let one = |id: u16| ctl::field_text(id).trim().replace(['\n', '\r'], " ");
        let name = one(F_NAME).replace("==", "=");
        let host = one(F_HOST).replace(' ', "");
        let nick = one(F_NICK).replace(' ', "");
        if name.is_empty() || host.is_empty() {
            return dialog::status(Some("Give a name and a server."), 0);
        }
        let Some(port) = one(F_PORT).parse::<u16>().ok().filter(|p| *p > 0) else {
            return dialog::status(Some("The port: a number, such as 6697."), 0);
        };
        if nick.is_empty() || nick.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '#') {
            return dialog::status(Some("A nickname starts with a letter."), 0);
        }
        let mut n = k.and_then(|k| self.networks.get(k)).cloned().unwrap_or_default();
        n.name = name;
        n.host = host;
        n.port = port;
        n.tls = ctl::value(C_TLS).unwrap_or(0) != 0;
        n.nick = nick;
        n.real_name = one(F_REAL);
        n.login = match ctl::value(P_LOGIN).unwrap_or(0) {
            1 => Login::NickServ,
            2 => Login::Sasl,
            _ => Login::None,
        };
        if self.password.as_ref().is_some_and(|(p, _)| Some(*p) == k) {
            self.password = None; // asked again: the sign-in may have changed
        }
        n.join = one(F_JOIN)
            .split([' ', ','])
            .filter(|c| !c.is_empty())
            .map(|c| if ircchat::is_channel(c) { c.to_string() } else { format!("#{}", c) })
            .collect();
        match k {
            Some(k) => self.networks[k] = n,
            None => self.networks.push(n),
        }
        self.save_networks();
        self.show_networks();
    }

    fn delete_network(&mut self, k: usize) {
        let q = format!("Delete the network {}?", self.networks[k].name);
        if pda::alert(AlertKind::Confirm, "Delete Network", &q, "Delete|Cancel") == Some(0) {
            if self.connected_to(k) {
                self.disconnect("Leaving");
            }
            self.networks.remove(k);
            self.password = None;
            if let Some(n) = self.net {
                self.net = if n == k { None } else if n > k { Some(n - 1) } else { Some(n) };
            }
            self.save_networks();
            self.show_networks();
        }
    }

    // ---- The connection ----

    fn connect(&mut self, k: usize) {
        self.retry_at = None;
        if self.connected_to(k) {
            return self.show_chat();
        }
        if self.link != Link::Off {
            let other = self.net.and_then(|n| self.networks.get(n)).map_or(String::new(), |n| n.name.clone());
            let q = format!("Leave {} to connect to {}?", other, self.networks[k].name);
            if pda::alert(AlertKind::Confirm, "Connect", &q, "Connect|Cancel") != Some(0) {
                return;
            }
            self.disconnect("Leaving");
        }
        let n = self.networks[k].clone();
        if self.password.as_ref().is_some_and(|(p, _)| *p != k) || n.login == Login::None {
            self.password = None;
        }
        if n.login != Login::None && self.password.is_none() {
            let title = if n.login == Login::Sasl { "Sign In" } else { "NickServ" };
            match dialog::prompt(title, "Password:", "", Input::Password, 60) {
                Some(p) if !p.is_empty() => self.password = Some((k, p)),
                Some(_) => {}
                None => return,
            }
        }
        self.identify_due = n.login == Login::NickServ && self.password.is_some();
        // the same network again keeps its windows, and joins their channels again
        let mut s = match self.session.take() {
            Some(mut old) if self.net == Some(k) => {
                self.rejoin = old.restart();
                old
            }
            _ => {
                self.rejoin.clear();
                self.retries = 0;
                Session::new(&n.name, &n.nick)
            }
        };
        s.ignore = n.ignore.clone();
        s.minute = now_minute();
        let tls = if n.tls { "securely" } else { "" };
        let t = format!("Connecting to {} port {} {}", n.host, n.port, tls);
        s.add(0, ircchat::What::Info, t.trim_end());
        self.session = Some(s);
        self.net = Some(k);
        self.out.clear();
        self.partial.clear();
        if self.rejoin.is_empty() {
            self.logged.clear();
        }
        match net::connect(&n.host, n.port, n.tls, n.tls && n.trust) {
            Ok(id) => {
                self.conn = id;
                self.link = Link::Opening;
                self.heard = pda::time::millis();
                self.pinged = false;
                self.arm();
            }
            Err(pda::Error::Denied) => {
                self.problem("Chat may not use the network: allow it in the launcher's Info.");
                self.link = Link::Off;
            }
            Err(_) => {
                self.problem("The connection could not be started.");
                self.link = Link::Off;
            }
        }
        self.show_chat();
    }

    /// A problem with the connection: in the server's window, and the one being read.
    fn problem(&mut self, t: &str) {
        if let Some(s) = self.session.as_mut() {
            s.minute = now_minute();
            s.add(0, ircchat::What::Problem, t);
            let i = s.shown;
            if i != 0 {
                s.add(i, ircchat::What::Problem, t);
            }
        }
    }

    fn disconnect(&mut self, why: &str) {
        if self.link == Link::On {
            self.send(&format!("QUIT :{}", why));
        }
        if self.link != Link::Off {
            net::disconnect(self.conn);
        }
        self.link = Link::Off;
        self.out.clear();
        self.retry_at = None;
        self.arm();
    }

    fn send(&mut self, line: &str) {
        if self.link != Link::On {
            return;
        }
        self.out.extend_from_slice(line.as_bytes());
        self.out.extend_from_slice(b"\r\n");
        self.flush();
    }

    fn flush(&mut self) {
        while !self.out.is_empty() {
            match net::write(self.conn, &self.out) {
                Ok(0) => break,
                Ok(n) => {
                    self.out.drain(..n);
                }
                Err(_) => {
                    self.out.clear();
                    break;
                }
            }
        }
    }

    fn net_news(&mut self, id: i32, news: News) {
        if id != self.conn || self.link == Link::Off {
            return;
        }
        match news {
            News::Open(Ok(())) => {
                self.link = Link::On;
                let (real, sasl) = self
                    .net
                    .and_then(|n| self.networks.get(n))
                    .map_or((String::new(), false), |n| (n.real_name.clone(), n.login == Login::Sasl && self.password.is_some()));
                let lines = self.session.as_mut().map_or(Vec::new(), |s| s.register(&real, sasl));
                for l in lines {
                    self.send(&l);
                }
            }
            News::Open(Err(e @ (NetError::Cert | NetError::CertName | NetError::CertDate))) => self.untrusted(e),
            News::Open(Err(NetError::CertChanged)) => self.cert_changed(),
            News::Open(Err(e)) | News::Closed(Some(e)) => self.lost(net_words(e)),
            News::Closed(None) => self.lost("The server closed the connection."),
            News::Sent => self.flush(),
            News::Data => {
                self.heard = pda::time::millis();
                self.pinged = false;
                let mut buf = [0u8; 1024];
                let mut lines = Vec::new();
                while let Ok(n @ 1..) = net::read(id, &mut buf) {
                    for &b in &buf[..n] {
                        if b == b'\n' {
                            lines.push(text_of(&self.partial));
                            self.partial.clear();
                        } else if self.partial.len() < 4096 {
                            self.partial.push(b);
                        }
                    }
                }
                self.handle_lines(&lines);
            }
            _ => {}
        }
    }

    /// The connection broke: tried again by itself after a wait, a few times.
    fn lost(&mut self, why: &str) {
        net::disconnect(self.conn);
        self.link = Link::Off;
        self.problem(why);
        match RETRY_WAIT.get(self.retries) {
            Some(&wait) => {
                self.retries += 1;
                self.retry_at = Some(pda::time::millis().wrapping_add(wait * 1000));
                self.problem(&format!("Trying again in {} seconds (or Reconnect in the Chat menu).", wait));
            }
            None => {
                self.retry_at = None;
                self.problem("Disconnected: Reconnect is in the Chat menu.");
            }
        }
        self.arm();
        self.refresh(true);
    }

    /// A certificate the device does not trust: the user may trust the server's own.
    fn untrusted(&mut self, e: NetError) {
        net::disconnect(self.conn);
        self.link = Link::Off;
        let Some(k) = self.net else { return };
        let why = match e {
            NetError::CertName => "is for another name",
            NetError::CertDate => "is out of date",
            _ => "is not from an authority the Almanac trusts",
        };
        self.problem(&format!("The server's certificate {}.", why));
        self.refresh(true);
        let q = format!(
            "{}'s certificate {}. Small servers often make their own. Trust this one, and warn if it ever changes?",
            self.networks[k].host, why
        );
        if pda::alert(AlertKind::Confirm, "Certificate", &q, "Trust|Cancel") == Some(0) {
            self.networks[k].trust = true;
            self.save_networks();
            self.connect(k);
        } else {
            self.problem("Not connected.");
            self.refresh(false);
        }
    }

    fn cert_changed(&mut self) {
        net::disconnect(self.conn);
        self.link = Link::Off;
        let Some(k) = self.net else { return };
        self.problem("The server's certificate is not the one trusted before.");
        self.refresh(true);
        let q = "The certificate changed since you trusted it. Servers renew them, but it can also mean someone is listening in. Trust the new one?";
        if pda::alert(AlertKind::Warning, "Certificate Changed", q, "Cancel|Trust") == Some(1) {
            let n = &self.networks[k];
            net::forget_cert(&n.host, n.port);
            self.connect(k);
        }
    }

    /// The one timer: the next try, or the keepalive's look while connected.
    fn arm(&self) {
        // Auto-off waits while connected, when the user chose so (a day or two of battery)
        let busy = self.link != Link::Off || self.retry_at.is_some();
        pda::stay_awake(busy && pda::settings::int("awake") == 1);
        let now = pda::time::millis();
        let mut next = None;
        if let Some(at) = self.retry_at {
            next = Some(at.wrapping_sub(now).min(u32::MAX / 2));
        }
        if self.link != Link::Off {
            // the keepalive's next deadline: the ping, or giving up
            let quiet = now.wrapping_sub(self.heard);
            let limit = if self.pinged { QUIET_LOST } else { QUIET_PING };
            let until = limit.saturating_sub(quiet).max(500);
            next = Some(next.map_or(until, |n: u32| n.min(until)));
        }
        if let Some(d) = self.masto.due() {
            next = Some(next.map_or(d, |n: u32| n.min(d)));
        }
        if let Some(d) = self.mx.due() {
            next = Some(next.map_or(d, |n: u32| n.min(d)));
        }
        pda::set_timer(next);
    }

    fn timer(&mut self) {
        self.masto.timer();
        self.mx.timer();
        let now = pda::time::millis();
        if let Some(at) = self.retry_at {
            if (now.wrapping_sub(at) as i32) >= 0 {
                self.retry_at = None;
                if let (Some(k), Link::Off) = (self.net, self.link) {
                    if self.networks.get(k).is_some() {
                        return self.connect(k);
                    }
                }
            }
        }
        if self.link != Link::Off {
            let quiet = now.wrapping_sub(self.heard);
            if quiet >= QUIET_LOST {
                return self.lost("The server stopped answering.");
            }
            if quiet >= QUIET_PING && !self.pinged && self.link == Link::On {
                self.pinged = true;
                self.send("PING :almanac");
            }
        }
        self.arm();
    }

    fn handle_lines(&mut self, lines: &[String]) {
        let Some(s) = self.session.as_mut() else { return };
        s.minute = now_minute();
        let mut effects = Vec::new();
        for l in lines {
            effects.extend(s.handle(l));
        }
        let mut alert = false;
        for fx in effects {
            match fx {
                Effect::Send(l) => self.send(&l),
                Effect::Welcomed => {
                    self.retries = 0;
                    if self.identify_due {
                        self.identify_due = false;
                        if let Some((_, pw)) = self.password.clone() {
                            self.send(&ircchat::line("PRIVMSG", &["NickServ", &format!("IDENTIFY {}", pw)]));
                        }
                    }
                    let mut join = self.net.and_then(|n| self.networks.get(n)).map_or(Vec::new(), |n| n.join.clone());
                    for c in core::mem::take(&mut self.rejoin) {
                        if !join.iter().any(|j| ircchat::same_name(j, &c)) {
                            join.push(c);
                        }
                    }
                    if !join.is_empty() {
                        self.send(&format!("JOIN {}", join.join(",")));
                    }
                }
                Effect::Alert(..) => alert = true,
                Effect::Closing(_) => {}
                Effect::SaslReady => {
                    let account = self.net.and_then(|n| self.networks.get(n)).map_or(String::new(), |n| n.nick.clone());
                    if let Some((_, pw)) = self.password.clone() {
                        for l in ircchat::sasl_plain(&account, &pw) {
                            self.send(&l);
                        }
                    } else {
                        self.send("AUTHENTICATE *");
                    }
                }
                Effect::Channels(list) => self.channels = Some(list),
            }
        }
        if alert && pda::settings::int("sound") == 0 {
            pda::sound(Sound::Message);
        }
        self.log();
        self.refresh(true); // the title (a new nick), the popup's counts, the topic
        if let Some(list) = self.channels.take() {
            self.offer_channels(list);
        }
    }

    /// The server's channels, the busiest first: one chosen is joined.
    fn offer_channels(&mut self, list: Vec<(String, u32, String)>) {
        if list.is_empty() {
            return dialog::status(Some("The server lists no channels."), 2500);
        }
        let items: Vec<String> = list
            .iter()
            .map(|(c, n, t)| if t.is_empty() { format!("{} ({})", c, n) } else { format!("{} ({}) {}", c, n, t) })
            .collect();
        let title = format!("Channels: {}", list.len());
        let chosen = dialog::choose_find(&title, "Find a channel", &items, None);
        // "Asking..." goes after the dialog (its own loop would take the redraw)
        dialog::status(None, 0);
        pda::form_draw();
        if let Some(Found::Item(k)) = chosen {
            self.join_channel(&list[k].0);
        }
    }

    /// Joins a channel, or shows its window when already in it.
    fn join_channel(&mut self, c: &str) {
        let Some(s) = self.session.as_mut() else { return };
        if let Some(i) = s.find(c).filter(|&i| s.windows[i].joined) {
            s.show(i);
            return self.refresh(true);
        }
        if self.link != Link::On {
            return dialog::status(Some("Not connected."), 2500);
        }
        self.send(&format!("JOIN {}", c));
    }

    /// The session's ignore list kept with the network when it changed.
    fn keep_ignore(&mut self) {
        let (Some(k), Some(s)) = (self.net, self.session.as_ref()) else { return };
        if let Some(n) = self.networks.get_mut(k) {
            if n.ignore != s.ignore {
                n.ignore = s.ignore.clone();
                self.save_networks();
            }
        }
    }

    /// Appends new lines to the logs, when the setting is on.
    fn log(&mut self) {
        if pda::settings::int("logs") != 1 {
            return;
        }
        let Some(s) = self.session.as_ref() else { return };
        let net: String = file_part(&s.network).chars().take(8).collect();
        let day = ircchat::iso(pda::time::now().div_euclid(86400) as i32);
        for w in &s.windows {
            let done = self.logged.iter().find(|(n, _)| n == &w.name).map_or(0, |(_, c)| *c);
            let total = w.added;
            if total <= done {
                continue;
            }
            let fresh = (total - done).min(w.lines.len());
            let mut text = String::new();
            for l in &w.lines[w.lines.len() - fresh..] {
                let who = match &l.what {
                    ircchat::What::Said { nick, .. } => format!("<{}> ", nick),
                    ircchat::What::Did { nick } => format!("* {} ", nick),
                    ircchat::What::Notice { nick } => format!("-{}- ", nick),
                    _ => "-- ".to_string(),
                };
                text.push_str(&format!("{} {} {}{}\n", day, clock(l.minute), who, l.text));
            }
            // a file a month (names are at most 31 characters): "testnet-almanac-2612.txt"
            let win: String = file_part(w.name.trim_start_matches(['#', '&'])).chars().take(12).collect();
            let name = format!("{}-{}-{}{}.txt", net, win, &day[2..4], &day[5..7]);
            let _ = pda::fs::append(&name, text.as_bytes());
            match self.logged.iter_mut().find(|(n, _)| n == &w.name) {
                Some(e) => e.1 = total,
                None => self.logged.push((w.name.clone(), total)),
            }
        }
    }

    // ---- Chatting ----

    fn show_chat(&mut self) {
        if self.session.is_none() {
            return self.show_networks();
        }
        self.masto.leave();
        self.mx.leave();
        self.screen = Screen::Chat;
        self.menus();
        self.drawn = None;
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        let pw = pda::text_width(Font::Std, "People") + 14;
        let _ = ctl::add(P_WIN, Ctl::Popup, Rect::new(2, 19, s.width - pw - 10, fh), "", 0);
        let _ = ctl::add(B_PEOPLE, Ctl::Button, Rect::new(s.width - pw - 2, 18, pw, fh + 2), "People", 0);
        let sh = Font::Small.height() + 1;
        let _ = ctl::add(L_TOPIC, Ctl::Label, Rect::new(3, 20 + fh + 2, s.width - 6, sh), "", 0);
        let _ = ctl::set_font(L_TOPIC, Font::Small);
        let _ = ctl::set_style(L_TOPIC, style::LABEL_MIDDLE);
        let top = 20 + fh + 2 + sh + 2;
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(2, top, s.width - 4, bottom() - top - 2), "", 0);
        let sw = pda::text_width(Font::Std, "Send") + 14;
        let _ = ctl::field(F_SAY, Rect::new(3, bottom() + 4, s.width - sw - 12, fh), 400, "", 0);
        let _ = ctl::set_hint(F_SAY, "Say something, or /help");
        let _ = ctl::add(B_SEND, Ctl::Button, Rect::new(s.width - sw - 2, bottom() + 2, sw, fh + 2), "Send", 0);
        let _ = ctl::set_style(B_SEND, style::BUTTON_DEFAULT); // Return sends
        pda::form_draw();
        self.refresh(true);
        let _ = ctl::focus(F_SAY);
    }

    /// The shown window drawn again; with `all`, the popup, title and topic too.
    fn refresh(&mut self, all: bool) {
        if self.screen != Screen::Chat {
            return;
        }
        let link = self.link;
        let waiting = self.retry_at.is_some();
        let Some(s) = self.session.as_mut() else { return };
        let shown = s.shown;
        s.show(shown); // what is seen is read
        let w = &s.windows[shown];
        let times = pda::settings::int("times") == 0;
        // the reading place stays while new lines come, unless the user was at the end
        let same = self.drawn.as_deref() == Some(w.name.as_str());
        let place = ctl::value(VIEW).unwrap_or(0);
        let at_end = place >= self.view_max - 4;
        let _ = ctl::set_long_text(VIEW, &render(w, SHOWN, times));
        let _ = ctl::set_value(VIEW, 1_000_000);
        self.view_max = ctl::value(VIEW).unwrap_or(0);
        if same && !at_end {
            let _ = ctl::set_value(VIEW, place);
        }
        self.drawn = Some(w.name.clone());
        ctl::draw(VIEW);
        let items: Vec<String> = s
            .windows
            .iter()
            .map(|w| {
                if w.mentioned {
                    format!("{} (!{})", w.name, w.unread)
                } else if w.unread > 0 {
                    format!("{} ({})", w.name, w.unread)
                } else {
                    w.name.clone()
                }
            })
            .collect();
        let _ = ctl::set_items(P_WIN, &items);
        let _ = ctl::set_value(P_WIN, shown as i32);
        let _ = ctl::set_text(P_WIN, &items[shown]);
        ctl::draw(P_WIN);
        if all {
            let state = match link {
                Link::On if s.welcomed && s.away => format!("{} (away)", s.nick),
                Link::On if s.welcomed => s.nick.clone(),
                Link::On | Link::Opening => "connecting".to_string(),
                Link::Off if waiting => "waiting".to_string(),
                Link::Off => "offline".to_string(),
            };
            pda::title(&format!("{}: {}", s.network, state));
            let topic = match w.kind {
                WinKind::Channel if !w.joined => "Not in this channel".to_string(),
                WinKind::Channel if w.topic.is_empty() => format!("{} people", w.people.len()),
                WinKind::Channel => w.topic.clone(),
                WinKind::Private => format!("Talking with {}", w.name),
                WinKind::Server => "The server's messages".to_string(),
            };
            let _ = ctl::set_text(L_TOPIC, &topic);
            ctl::draw(L_TOPIC);
        }
    }

    fn say(&mut self) {
        dialog::status(None, 0); // an old message goes when the user goes on
        let text = ctl::field_text(F_SAY);
        if text.trim().is_empty() {
            return;
        }
        let Some(s) = self.session.as_mut() else { return };
        s.minute = now_minute();
        let shown = s.shown;
        let n_before = s.windows.len();
        match s.input(shown, &text) {
            Ok(lines) => {
                let needs_link = !lines.is_empty();
                if needs_link && self.link != Link::On {
                    return dialog::status(Some("Not connected: Reconnect is in the menu."), 2500);
                }
                for l in &lines {
                    self.send(l);
                }
                let _ = ctl::set_text(F_SAY, "");
                ctl::draw(F_SAY);
                self.keep_ignore();
                self.log();
                let n_after = self.session.as_ref().map_or(0, |s| s.windows.len());
                self.refresh(n_after != n_before || shown != self.session.as_ref().map_or(0, |s| s.shown));
            }
            Err(why) => dialog::status(Some(&why), 2500),
        }
        if self.link == Link::On && text.trim_start().to_ascii_lowercase().starts_with("/quit") {
            self.link = Link::Off;
            self.retry_at = None;
            self.arm();
            net::disconnect(self.conn);
            self.problem("You left the network.");
            self.refresh(true);
        }
    }

    fn people(&mut self) {
        let Some(s) = self.session.as_ref() else { return };
        let w = &s.windows[s.shown];
        if w.kind != WinKind::Channel || w.people.is_empty() {
            return dialog::status(Some("People are listed in a channel."), 2500);
        }
        let people = w.people.clone();
        let title = format!("{}: {}", w.name, people.len());
        if let Some(Found::Item(k)) = dialog::choose_find(&title, "Find someone", &people, None) {
            let nick = Window::person_nick(&people[k]).to_string();
            let me = s.nick.clone();
            if ircchat::same_name(&nick, &me) {
                return;
            }
            self.person(&nick);
        }
    }

    /// What to do with someone: talk privately, mention them, ask who they are, ignore.
    fn person(&mut self, nick: &str) {
        let ignored = self.session.as_ref().is_some_and(|s| s.ignored(nick));
        let what = ["Talk Privately", "Mention", "Who Is", if ignored { "Show Again" } else { "Ignore" }];
        let Some(k) = dialog::choose(nick, &what, Some(0)) else { return };
        let Some(s) = self.session.as_mut() else { return };
        match k {
            0 => {
                let i = s.window(nick, WinKind::Private);
                s.show(i);
                self.refresh(true);
            }
            1 => {
                dialog::status(None, 0);
                let t = ctl::field_text(F_SAY);
                let t = if t.trim().is_empty() { format!("{}: ", nick) } else { format!("{} {} ", t.trim_end(), nick) };
                let _ = ctl::set_text(F_SAY, &t);
                ctl::draw(F_SAY);
                let _ = ctl::focus(F_SAY);
            }
            2 => self.send(&format!("WHOIS {}", nick)),
            _ => {
                let i = s.shown;
                let cmd = if ignored { format!("/unignore {}", nick) } else { format!("/ignore {}", nick) };
                let _ = s.input(i, &cmd);
                self.keep_ignore();
                self.refresh(false);
            }
        }
    }

    fn join(&mut self) {
        if self.link != Link::On {
            return dialog::status(Some("Not connected."), 2500);
        }
        if let Some(c) = dialog::prompt("Join", "Channel:", "#", Input::Text, 50) {
            let c = c.trim().replace(' ', "");
            if c.len() > 1 {
                let c = if ircchat::is_channel(&c) { c } else { format!("#{}", c) };
                self.join_channel(&c);
            }
        }
    }

    fn close_window(&mut self) {
        let Some(s) = self.session.as_mut() else { return };
        let i = s.shown;
        if i == 0 {
            return dialog::status(Some("The server's window stays."), 2500);
        }
        let leave = s.windows[i].kind == WinKind::Channel && s.windows[i].joined;
        let name = s.windows[i].name.clone();
        s.close(i);
        if leave {
            self.send(&format!("PART {}", name));
        }
        self.refresh(true);
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Mastodon, _) => {
                if self.masto.control(id, value) {
                    self.show_networks();
                }
                self.arm();
            }
            (Screen::Matrix, _) => {
                if self.mx.control(id, value) {
                    self.show_networks();
                }
                self.arm();
            }
            (Screen::Networks, B_MASTO) => self.masto.new_account(),
            (Screen::Networks, B_MATRIX) => {
                self.mx.new_account(&mut self.masto);
                self.arm();
            }
            (Screen::Networks, B_CONNECT) => {
                if let Some(k) = self.matrix_at(ctl::value(N_LIST).unwrap_or(-1)) {
                    self.open_matrix(k);
                } else if let Some(k) = self.account_at(ctl::value(N_LIST).unwrap_or(-1)) {
                    self.open_account(k);
                } else if self.link != Link::Off {
                    self.show_chat();
                } else if let Some(k) = self.chosen_network() {
                    self.connect(k);
                }
            }
            (Screen::Networks, N_LIST) => {
                if let Some(k) = self.matrix_at(value) {
                    return self.open_matrix(k);
                }
                if let Some(k) = self.account_at(value) {
                    return self.open_account(k);
                }
                if let Some(k) = usize::try_from(value).ok().filter(|&v| v < self.networks.len()) {
                    self.connect(k);
                }
            }
            (Screen::Networks, B_NEW) => self.show_edit(None),
            (Screen::Edit(k), B_OK) => self.finish_edit(k),
            (Screen::Edit(_), B_CANCEL) => self.show_networks(),
            (Screen::Edit(Some(k)), B_DELETE) => self.delete_network(k),
            (Screen::Edit(_), P_LOGIN) => {
                let t = ["No", "With NickServ", "With SASL"].get(value as usize).copied().unwrap_or("No");
                let _ = ctl::set_text(P_LOGIN, t);
                ctl::draw(P_LOGIN);
            }
            (Screen::Chat, P_WIN) => {
                dialog::status(None, 0);
                if let (Some(s), Ok(i)) = (self.session.as_mut(), usize::try_from(value)) {
                    s.show(i);
                }
                self.refresh(true);
            }
            (Screen::Chat, B_SEND) => self.say(),
            (Screen::Chat, VIEW) => {
                if let Some(target) = ctl::link(VIEW, value) {
                    if ircchat::is_channel(&target) {
                        self.join_channel(&target);
                    } else if let Ok(false) | Err(_) = pda::handoff::open(&target) {
                        dialog::status(Some("No app here opens that link."), 2500);
                    }
                }
            }
            (Screen::Chat, B_PEOPLE) => self.people(),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        if self.screen == Screen::Matrix {
            if self.mx.menu(id) {
                self.show_networks();
            }
            return self.arm();
        }
        if self.screen == Screen::Mastodon {
            if self.masto.menu(id) {
                self.show_networks();
            }
            return self.arm();
        }
        match id {
            MN_NETWORKS => self.show_networks(),
            MN_JOIN => self.join(),
            MN_PEOPLE => self.people(),
            MN_FIND => {
                if self.screen == Screen::Chat {
                    let _ = ctl::find_bar(VIEW); // the window's lines, from the newest back
                }
            }
            MN_CLOSE => self.close_window(),
            MN_DISCONNECT => {
                if self.link != Link::Off {
                    self.disconnect("Leaving");
                    self.problem("You left the network.");
                    self.refresh(true);
                }
            }
            MN_RECONNECT => {
                if let Some(k) = self.net {
                    if self.link == Link::Off {
                        self.retries = 0;
                        self.connect(k);
                    }
                }
            }
            MN_LIST => {
                if self.link != Link::On {
                    return dialog::status(Some("Not connected."), 2500);
                }
                dialog::status(Some("Asking for the channels..."), 2000);
                self.send("LIST");
            }
            MN_AWAY => {
                if self.link != Link::On {
                    return dialog::status(Some("Not connected."), 2500);
                }
                if self.session.as_ref().is_some_and(|s| s.away) {
                    self.send("AWAY");
                } else if let Some(why) = dialog::prompt("Away", "Why:", "Away", Input::Text, 100) {
                    let why = if why.trim().is_empty() { "Away".to_string() } else { why };
                    self.send(&ircchat::line("AWAY", &[why.trim()]));
                }
            }
            MN_HELP => {
                if let Some(s) = self.session.as_mut() {
                    let i = s.shown;
                    s.add(i, ircchat::What::Info, ircchat::HELP);
                    self.refresh(false);
                }
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Chat",
                    "Chat 1.5\nIRC: channels, private talks and /commands, connected while Chat is open and again by itself when the connection breaks. Mastodon: reading, writing, editing and private talks. Times, sounds, logs and staying on are in Settings > App Settings.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Chat {
    fn start() -> Self {
        let networks = parse_networks(&pda::fs::read_to_string("networks.txt").unwrap_or_default());
        let mut c = Chat {
            screen: Screen::Networks,
            networks,
            net: None,
            session: None,
            conn: -1,
            link: Link::Off,
            out: Vec::new(),
            partial: Vec::new(),
            password: None,
            identify_due: false,
            logged: Vec::new(),
            rejoin: Vec::new(),
            retries: 0,
            retry_at: None,
            heard: 0,
            pinged: false,
            drawn: None,
            view_max: 0,
            channels: None,
            masto: mastodon::Masto::load(),
            mx: matrix::Matrix::load(),
        };
        c.show_networks();
        c
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news } => match self.masto.net(id, news) {
                Some(()) => {
                    if self.masto.shown() && self.screen != Screen::Mastodon {
                        self.screen = Screen::Mastodon; // a sign-in went on to its page
                    }
                    self.arm();
                }
                None => match self.mx.net(id, news, &mut self.masto) {
                    Some(()) => {
                        if self.mx.shown() && self.screen != Screen::Matrix {
                            self.screen = Screen::Matrix; // signed in: its rooms
                        }
                        self.arm();
                    }
                    None => self.net_news(id, news),
                },
            },
            Event::Timer => self.timer(),
            Event::Redraw => pda::form_draw(), // a status line went away
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id: N_LIST, row, item, .. } if self.screen == Screen::Networks => {
                if let Some(k) = self.matrix_at(row) {
                    match item {
                        0 => self.open_matrix(k),
                        1 => dialog::status(Some("Nothing to change: Delete signs out."), 2500),
                        _ => {
                            if self.mx.sign_out(k) {
                                self.show_networks();
                            }
                        }
                    }
                } else if let Some(k) = self.account_at(row) {
                    match item {
                        0 => self.open_account(k),
                        1 => dialog::status(Some("Nothing to change: Delete signs out."), 2500),
                        _ => {
                            if self.masto.sign_out(k) {
                                self.show_networks();
                            }
                        }
                    }
                } else if let Some(k) = usize::try_from(row).ok().filter(|&r| r < self.networks.len()) {
                    match item {
                        0 => self.connect(k),
                        1 => self.show_edit(Some(k)),
                        _ => self.delete_network(k),
                    }
                }
            }
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.masto.leave();
        self.mx.leave();
        self.disconnect("Almanac Chat closed");
    }
}

pda::app!(Chat);
