//! Chat: IRC on the Almanac. The networks the user keeps (`networks.txt`), one connected at a
//! time; its windows (the server, channels, private talks) chosen from a popup, each with its
//! lines, topic and people; typing at the bottom, `/commands` too. Mentions and private
//! messages sound and mark their window. Logs, if wanted, go to the app's folder.
//!
//! The protocol and the windows are `crates/ircchat`'s; this file moves the bytes and draws.
//! Chat runs only while it is open: leaving it says goodbye to the network.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use ircchat::{clock, networks_text, parse_networks, render, Effect, Network, Session, WinKind, Window};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Found, Input};
use pda::net::{self, NetError, News};
use pda::{AlertKind, App, Event, Font, Sound};

// the networks
const N_LIST: u16 = 1;
const B_CONNECT: u16 = 2;
const B_NEW: u16 = 3;
const INFO: u16 = 4;
// a network's editor (labels at id + 50)
const F_NAME: u16 = 10;
const F_HOST: u16 = 11;
const F_PORT: u16 = 12;
const C_TLS: u16 = 13;
const F_NICK: u16 = 14;
const F_REAL: u16 = 15;
const C_IDENT: u16 = 16;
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

/// Lines a window shows (the text view's text stays small).
const SHOWN: usize = 120;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Networks,
    Edit(Option<usize>),
    Chat,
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
    /// NickServ's password for this session (asked, never kept).
    password: Option<String>,
    /// Lines logged so far, per window name: (name, count).
    logged: Vec<(String, usize)>,
    /// Channels to join again after reconnecting.
    rejoin: Vec<String>,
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

    fn show_networks(&mut self) {
        self.screen = Screen::Networks;
        ctl::clear();
        let s = pda::screen();
        pda::title("Chat");
        let _ = ctl::add(N_LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(N_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(N_LIST, &["Connect", "Edit...", "Delete..."]);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let label = if self.link != Link::Off { "Chat" } else { "Connect" };
        if self.networks.is_empty() {
            button(B_NEW, 1, "New");
        } else {
            let x = button(B_CONNECT, 1, label) + 5;
            button(B_NEW, x, "New");
        }
        let items: Vec<String> = self
            .networks
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{}\t{}", n.name, if self.connected_to(i) { "connected" } else { n.host.as_str() }))
            .collect();
        let empty = items.is_empty();
        let _ = ctl::set_items(N_LIST, &items);
        let _ = ctl::set_value(N_LIST, self.net.unwrap_or(0) as i32);
        let _ = ctl::show(N_LIST, !empty);
        let _ = ctl::show(INFO, empty);
        let _ = ctl::set_long_text(
            INFO,
            "**No networks yet.**\n\nTap New and give an IRC network's server, such as irc.libera.chat (port 6697, secure), the nickname to use and the channels to join.\n\nChat stays connected while it is open.",
        );
        pda::form_draw();
    }

    fn chosen_network(&self) -> Option<usize> {
        ctl::value(N_LIST).ok().and_then(|v| usize::try_from(v).ok()).filter(|&v| v < self.networks.len())
    }

    // ---- A network's editor ----

    fn show_edit(&mut self, k: Option<usize>) {
        let n = k.and_then(|k| self.networks.get(k)).cloned().unwrap_or_default();
        self.screen = Screen::Edit(k);
        ctl::clear();
        let s = pda::screen();
        pda::title(if k.is_some() { "Edit Network" } else { "New Network" });
        let fh = Font::Std.height() + 2;
        let step = fh + 6;
        let lw = ["Channels:", "Real name:", "Nickname:"].iter().map(|t| pda::text_width(Font::Bold, t)).max().unwrap_or(60) + 4;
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
        let _ = ctl::add(C_IDENT, Ctl::Check, Rect::new(fx, y, fw, fh), "Identify with NickServ", 0);
        let _ = ctl::set_value(C_IDENT, n.identify as i32);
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
        n.identify = ctl::value(C_IDENT).unwrap_or(0) != 0;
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
            if let Some(n) = self.net {
                self.net = if n == k { None } else if n > k { Some(n - 1) } else { Some(n) };
            }
            self.save_networks();
            self.show_networks();
        }
    }

    // ---- The connection ----

    fn connect(&mut self, k: usize) {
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
        self.password = None;
        if n.identify {
            match dialog::prompt("NickServ", "Password:", "", Input::Password, 60) {
                Some(p) if !p.is_empty() => self.password = Some(p),
                Some(_) => {}
                None => return,
            }
        }
        // the same network again keeps its windows, and joins their channels again
        let mut s = match self.session.take() {
            Some(mut old) if self.net == Some(k) => {
                self.rejoin = old.restart();
                old
            }
            _ => {
                self.rejoin.clear();
                Session::new(&n.name, &n.nick)
            }
        };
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
        match net::connect(&n.host, n.port, n.tls, false) {
            Ok(id) => {
                self.conn = id;
                self.link = Link::Opening;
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

    fn problem(&mut self, t: &str) {
        if let Some(s) = self.session.as_mut() {
            s.minute = now_minute();
            s.add(0, ircchat::What::Problem, t);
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
                let real = self.net.and_then(|n| self.networks.get(n)).map_or(String::new(), |n| n.real_name.clone());
                let lines = self.session.as_ref().map_or(Vec::new(), |s| s.register(&real));
                for l in lines {
                    self.send(&l);
                }
            }
            News::Open(Err(e)) | News::Closed(Some(e)) => self.lost(net_words(e)),
            News::Closed(None) => self.lost("The server closed the connection."),
            News::Sent => self.flush(),
            News::Data => {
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

    fn lost(&mut self, why: &str) {
        net::disconnect(self.conn);
        self.link = Link::Off;
        self.problem(why);
        self.problem("Disconnected: Reconnect is in the Chat menu.");
        self.refresh(true);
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
                    if let Some(pw) = self.password.take() {
                        self.send(&ircchat::line("PRIVMSG", &["NickServ", &format!("IDENTIFY {}", pw)]));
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
            }
        }
        if alert && pda::settings::int("sound") == 0 {
            pda::sound(Sound::Message);
        }
        self.log();
        self.refresh(true); // the title (a new nick), the popup's counts, the topic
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
        self.screen = Screen::Chat;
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
        let Some(s) = self.session.as_mut() else { return };
        let shown = s.shown;
        s.show(shown); // what is seen is read
        let w = &s.windows[shown];
        let times = pda::settings::int("times") == 0;
        let _ = ctl::set_long_text(VIEW, &render(w, SHOWN, times));
        let _ = ctl::set_value(VIEW, 1_000_000);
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
                Link::On if s.welcomed => s.nick.clone(),
                Link::On | Link::Opening => "connecting".to_string(),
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
                self.log();
                let n_after = self.session.as_ref().map_or(0, |s| s.windows.len());
                self.refresh(n_after != n_before || shown != self.session.as_ref().map_or(0, |s| s.shown));
            }
            Err(why) => dialog::status(Some(&why), 2500),
        }
        if self.link == Link::On && text.trim_start().to_ascii_lowercase().starts_with("/quit") {
            self.link = Link::Off;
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
        if let Some(Found::Item(k)) = dialog::choose_find(&title, "Talk privately with...", &people, None) {
            let nick = Window::person_nick(&people[k]).to_string();
            let me = s.nick.clone();
            if ircchat::same_name(&nick, &me) {
                return;
            }
            let s = self.session.as_mut().unwrap();
            let i = s.window(&nick, WinKind::Private);
            s.show(i);
            self.refresh(true);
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
                self.send(&format!("JOIN {}", c));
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
            (Screen::Networks, B_CONNECT) => {
                if self.link != Link::Off {
                    self.show_chat();
                } else if let Some(k) = self.chosen_network() {
                    self.connect(k);
                }
            }
            (Screen::Networks, N_LIST) => {
                if let Some(k) = usize::try_from(value).ok().filter(|&v| v < self.networks.len()) {
                    self.connect(k);
                }
            }
            (Screen::Networks, B_NEW) => self.show_edit(None),
            (Screen::Edit(k), B_OK) => self.finish_edit(k),
            (Screen::Edit(_), B_CANCEL) => self.show_networks(),
            (Screen::Edit(Some(k)), B_DELETE) => self.delete_network(k),
            (Screen::Chat, P_WIN) => {
                if let (Some(s), Ok(i)) = (self.session.as_mut(), usize::try_from(value)) {
                    s.show(i);
                }
                self.refresh(true);
            }
            (Screen::Chat, B_SEND) => self.say(),
            (Screen::Chat, B_PEOPLE) => self.people(),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_NETWORKS => self.show_networks(),
            MN_JOIN => self.join(),
            MN_PEOPLE => self.people(),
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
                        self.connect(k);
                    }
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
                    "Chat 1.0\nIRC: channels, private talks and /commands. It stays connected while it is open. Times, sounds and logs are in Settings > App Settings.",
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
            logged: Vec::new(),
            rejoin: Vec::new(),
        };
        for (menu, id, label, key) in [
            ("Chat", MN_NETWORKS, "Networks", Some('N')),
            ("Chat", MN_JOIN, "Join Channel...", Some('J')),
            ("Chat", MN_PEOPLE, "People...", Some('P')),
            ("Chat", MN_CLOSE, "Close Window", Some('W')),
            ("Chat", MN_RECONNECT, "Reconnect", None),
            ("Chat", MN_DISCONNECT, "Disconnect", None),
            ("Options", MN_HELP, "Commands", None),
            ("Options", MN_ABOUT, "About Chat", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        c.show_networks();
        c
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news } => self.net_news(id, news),
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id: N_LIST, row, item, .. } if self.screen == Screen::Networks => {
                if let Some(k) = usize::try_from(row).ok().filter(|&r| r < self.networks.len()) {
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
        self.disconnect("Almanac Chat closed");
    }
}

pda::app!(Chat);
